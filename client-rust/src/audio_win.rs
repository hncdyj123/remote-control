//! Windows WASAPI Loopback system audio capturer (host side) + `winmm` waveOut PCM player (controller side).

#[cfg(windows)]
mod imp {
    use rc_core::audio::{AUDIO_CHANNELS, AUDIO_SAMPLE_RATE};
    use rc_core::platform::AudioCapturer;
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, Arc, Mutex};
    use std::time::Duration;
    use windows::Win32::Media::Audio::{
        eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator,
        MMDeviceEnumerator, AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_LOOPBACK, WAVEFORMATEX,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
        COINIT_MULTITHREADED,
    };

    const CHUNK_SAMPLES: usize = 480; // 20ms @ 24kHz mono

    pub struct WasapiLoopbackCapturer {
        stop_flag: Arc<AtomicBool>,
        queue: Arc<Mutex<VecDeque<Vec<i16>>>>,
    }

    impl WasapiLoopbackCapturer {
        pub fn start() -> Option<Self> {
            let stop_flag = Arc::new(AtomicBool::new(false));
            let queue = Arc::new(Mutex::new(VecDeque::<Vec<i16>>::new()));
            let stop_c = stop_flag.clone();
            let queue_c = queue.clone();

            std::thread::Builder::new()
                .name("rc-wasapi-loopback".to_string())
                .spawn(move || {
                    let _ = run_wasapi_loopback_thread(stop_c, queue_c);
                })
                .ok()?;

            Some(Self { stop_flag, queue })
        }
    }

    impl Drop for WasapiLoopbackCapturer {
        fn drop(&mut self) {
            self.stop_flag.store(true, Ordering::Release);
        }
    }

    impl AudioCapturer for WasapiLoopbackCapturer {
        fn poll_pcm_chunk(&mut self) -> Option<Vec<i16>> {
            self.queue.lock().ok()?.pop_front()
        }
    }

    fn run_wasapi_loopback_thread(
        stop_flag: Arc<AtomicBool>,
        queue: Arc<Mutex<VecDeque<Vec<i16>>>>,
    ) -> Result<(), String> {
        unsafe {
            let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
            let need_uninit = hr.is_ok();
            let result = (|| -> Result<(), String> {
                let enumerator: IMMDeviceEnumerator =
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                        .map_err(|e| format!("CoCreateInstance MMDeviceEnumerator 失败: {e}"))?;
                let device = enumerator
                    .GetDefaultAudioEndpoint(eRender, eConsole)
                    .map_err(|e| format!("GetDefaultAudioEndpoint 失败: {e}"))?;
                let audio_client: IAudioClient = device
                    .Activate(CLSCTX_ALL, None)
                    .map_err(|e| format!("Activate IAudioClient 失败: {e}"))?;
                let mix_fmt_ptr: *mut WAVEFORMATEX = audio_client
                    .GetMixFormat()
                    .map_err(|e| format!("GetMixFormat 失败: {e}"))?;

                let mix_fmt = *mix_fmt_ptr;
                let src_rate = mix_fmt.nSamplesPerSec.max(8000);
                let src_channels = mix_fmt.nChannels.max(1) as usize;
                let bits_per_sample = mix_fmt.wBitsPerSample;
                let format_tag = mix_fmt.wFormatTag;

                // 100ns units: 100ms ring buffer
                let buffer_duration: i64 = 1_000_000;
                let init_res = audio_client.Initialize(
                    AUDCLNT_SHAREMODE_SHARED,
                    AUDCLNT_STREAMFLAGS_LOOPBACK,
                    buffer_duration,
                    0,
                    mix_fmt_ptr,
                    None,
                );
                CoTaskMemFree(Some(mix_fmt_ptr as *const core::ffi::c_void));
                init_res.map_err(|e| format!("IAudioClient::Initialize 失败: {e}"))?;

                let capture_client: IAudioCaptureClient = audio_client
                    .GetService()
                    .map_err(|e| format!("GetService IAudioCaptureClient 失败: {e}"))?;
                audio_client
                    .Start()
                    .map_err(|e| format!("IAudioClient::Start 失败: {e}"))?;

                let is_float = format_tag == 3 || (format_tag == 0xFFFE && bits_per_sample == 32);
                let ratio = src_rate as f64 / AUDIO_SAMPLE_RATE as f64;
                let mut resample_pos: f64 = 0.0;
                let mut mono_buf: Vec<f32> = Vec::with_capacity(2048);
                let mut out_chunk: Vec<i16> = Vec::with_capacity(CHUNK_SAMPLES);

                while !stop_flag.load(Ordering::Acquire) {
                    let mut packet_len = capture_client.GetNextPacketSize().unwrap_or(0);
                    if packet_len == 0 {
                        std::thread::sleep(Duration::from_millis(8));
                        continue;
                    }
                    while packet_len > 0 && !stop_flag.load(Ordering::Acquire) {
                        let mut data_ptr: *mut u8 = std::ptr::null_mut();
                        let mut num_frames: u32 = 0;
                        let mut flags: u32 = 0;
                        if capture_client
                            .GetBuffer(&mut data_ptr, &mut num_frames, &mut flags, None, None)
                            .is_err()
                        {
                            break;
                        }

                        mono_buf.clear();
                        let frames = num_frames as usize;
                        if (flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0 || data_ptr.is_null() {
                            mono_buf.resize(frames, 0.0);
                        } else if is_float && bits_per_sample == 32 {
                            let fslice = std::slice::from_raw_parts(
                                data_ptr as *const f32,
                                frames * src_channels,
                            );
                            for ch_frame in fslice.chunks_exact(src_channels) {
                                let sum: f32 = ch_frame.iter().copied().sum();
                                mono_buf.push((sum / src_channels as f32).clamp(-1.0, 1.0));
                            }
                        } else if bits_per_sample == 16 {
                            let islice = std::slice::from_raw_parts(
                                data_ptr as *const i16,
                                frames * src_channels,
                            );
                            for ch_frame in islice.chunks_exact(src_channels) {
                                let sum: f32 = ch_frame.iter().map(|&s| s as f32 / 32768.0).sum();
                                mono_buf.push((sum / src_channels as f32).clamp(-1.0, 1.0));
                            }
                        } else {
                            mono_buf.resize(frames, 0.0);
                        }

                        let _ = capture_client.ReleaseBuffer(num_frames);

                        // Linear resample from src_rate -> 24 kHz mono
                        while (resample_pos as usize) < mono_buf.len() {
                            let idx = resample_pos as usize;
                            let frac = (resample_pos - idx as f64) as f32;
                            let s0 = mono_buf[idx];
                            let s1 = if idx + 1 < mono_buf.len() {
                                mono_buf[idx + 1]
                            } else {
                                s0
                            };
                            let sample = ((s0 + (s1 - s0) * frac) * 32767.0)
                                .round()
                                .clamp(-32768.0, 32767.0)
                                as i16;
                            out_chunk.push(sample);
                            if out_chunk.len() >= CHUNK_SAMPLES {
                                let ready = std::mem::replace(
                                    &mut out_chunk,
                                    Vec::with_capacity(CHUNK_SAMPLES),
                                );
                                if let Ok(mut q) = queue.lock() {
                                    while q.len() >= 16 {
                                        q.pop_front();
                                    }
                                    q.push_back(ready);
                                }
                            }
                            resample_pos += ratio;
                        }
                        resample_pos -= mono_buf.len() as f64;
                        if resample_pos < 0.0 {
                            resample_pos = 0.0;
                        }

                        packet_len = capture_client.GetNextPacketSize().unwrap_or(0);
                    }
                }

                let _ = audio_client.Stop();
                Ok(())
            })();

            if need_uninit {
                CoUninitialize();
            }
            result
        }
    }

    // ---- Desktop Viewer Audio Playback via winmm waveOut ----
    #[repr(C)]
    #[allow(non_snake_case)]
    struct WaveFormatExWinmm {
        wFormatTag: u16,
        nChannels: u16,
        nSamplesPerSec: u32,
        nAvgBytesPerSec: u32,
        nBlockAlign: u16,
        wBitsPerSample: u16,
        cbSize: u16,
    }

    #[repr(C)]
    #[allow(non_snake_case)]
    struct WaveHdr {
        lpData: *mut u8,
        dwBufferLength: u32,
        dwBytesRecorded: u32,
        dwUser: usize,
        dwFlags: u32,
        dwLoops: u32,
        lpNext: *mut WaveHdr,
        reserved: usize,
    }

    const WAVE_MAPPER: u32 = u32::MAX;
    const WHDR_DONE: u32 = 0x0000_0001;

    #[link(name = "winmm")]
    extern "system" {
        fn waveOutOpen(
            phwo: *mut isize,
            u_device_id: u32,
            pwfx: *const WaveFormatExWinmm,
            dw_callback: usize,
            dw_instance: usize,
            fdw_open: u32,
        ) -> u32;
        fn waveOutPrepareHeader(hwo: isize, pwh: *mut WaveHdr, cbwh: u32) -> u32;
        fn waveOutUnprepareHeader(hwo: isize, pwh: *mut WaveHdr, cbwh: u32) -> u32;
        fn waveOutWrite(hwo: isize, pwh: *mut WaveHdr, cbwh: u32) -> u32;
        fn waveOutReset(hwo: isize) -> u32;
        fn waveOutClose(hwo: isize) -> u32;
    }

    pub struct WaveOutAudioPlayer {
        tx: Option<mpsc::SyncSender<Vec<i16>>>,
    }

    impl WaveOutAudioPlayer {
        pub fn new() -> Self {
            Self { tx: None }
        }

        pub fn ensure_started(&mut self) {
            if self.tx.is_some() {
                return;
            }
            let (tx, rx) = mpsc::sync_channel::<Vec<i16>>(14);
            if std::thread::Builder::new()
                .name("rc-waveout-player".to_string())
                .spawn(move || run_waveout_thread(rx))
                .is_ok()
            {
                self.tx = Some(tx);
            }
        }

        pub fn push_pcm(&mut self, samples: Vec<i16>) {
            if samples.is_empty() {
                return;
            }
            self.ensure_started();
            if let Some(tx) = &self.tx {
                let _ = tx.try_send(samples);
            }
        }

        pub fn stop(&mut self) {
            self.tx = None;
        }
    }

    struct InFlightWaveBuf {
        hdr: Box<WaveHdr>,
        _bytes: Vec<u8>,
    }

    fn run_waveout_thread(rx: mpsc::Receiver<Vec<i16>>) {
        unsafe {
            let block_align = AUDIO_CHANNELS * 2;
            let wfx = WaveFormatExWinmm {
                wFormatTag: 1, // WAVE_FORMAT_PCM
                nChannels: AUDIO_CHANNELS,
                nSamplesPerSec: AUDIO_SAMPLE_RATE,
                nAvgBytesPerSec: AUDIO_SAMPLE_RATE * block_align as u32,
                nBlockAlign: block_align,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            let mut hwo: isize = 0;
            if waveOutOpen(&mut hwo, WAVE_MAPPER, &wfx, 0, 0, 0) != 0 || hwo == 0 {
                return;
            }

            let mut in_flight: VecDeque<InFlightWaveBuf> = VecDeque::new();
            let hdr_size = std::mem::size_of::<WaveHdr>() as u32;

            while let Ok(samples) = rx.recv() {
                // Reclaim completed wave buffers
                while let Some(front) = in_flight.front_mut() {
                    if (front.hdr.dwFlags & WHDR_DONE) != 0 {
                        let mut done = in_flight.pop_front().unwrap();
                        let _ = waveOutUnprepareHeader(hwo, &mut *done.hdr, hdr_size);
                    } else {
                        break;
                    }
                }

                let mut bytes = Vec::with_capacity(samples.len() * 2);
                for s in samples {
                    bytes.extend_from_slice(&s.to_le_bytes());
                }
                let mut hdr = Box::new(WaveHdr {
                    lpData: bytes.as_mut_ptr(),
                    dwBufferLength: bytes.len() as u32,
                    dwBytesRecorded: 0,
                    dwUser: 0,
                    dwFlags: 0,
                    dwLoops: 0,
                    lpNext: std::ptr::null_mut(),
                    reserved: 0,
                });
                if waveOutPrepareHeader(hwo, &mut *hdr, hdr_size) == 0 {
                    if waveOutWrite(hwo, &mut *hdr, hdr_size) == 0 {
                        in_flight.push_back(InFlightWaveBuf { hdr, _bytes: bytes });
                    } else {
                        let _ = waveOutUnprepareHeader(hwo, &mut *hdr, hdr_size);
                    }
                }
            }

            let _ = waveOutReset(hwo);
            while let Some(mut item) = in_flight.pop_front() {
                let _ = waveOutUnprepareHeader(hwo, &mut *item.hdr, hdr_size);
            }
            let _ = waveOutClose(hwo);
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use rc_core::platform::AudioCapturer;

    pub struct WasapiLoopbackCapturer;
    impl WasapiLoopbackCapturer {
        pub fn start() -> Option<Self> {
            None
        }
    }
    impl AudioCapturer for WasapiLoopbackCapturer {
        fn poll_pcm_chunk(&mut self) -> Option<Vec<i16>> {
            None
        }
    }

    pub struct WaveOutAudioPlayer;
    impl WaveOutAudioPlayer {
        pub fn new() -> Self {
            Self
        }
        pub fn push_pcm(&mut self, _samples: Vec<i16>) {}
        pub fn stop(&mut self) {}
    }
}

pub use imp::{WasapiLoopbackCapturer, WaveOutAudioPlayer};
