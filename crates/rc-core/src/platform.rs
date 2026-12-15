use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::config::ImageQualityPreset;
use crate::protocol::{MonitorInfo, VideoTile};

/// Current UNIX epoch timestamp in milliseconds.
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Decoded RGBA8888 video frame shared across desktop (egui) and mobile (Flutter) renderers.
#[derive(Debug, Clone)]
pub struct DecodedFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Encoded screen frame produced by a host platform capturer.
pub enum CapturedFrame {
    Full {
        width: u32,
        height: u32,
        jpeg_bytes: Vec<u8>,
    },
    Tiles {
        frame_width: u32,
        frame_height: u32,
        tiles: Vec<VideoTile>,
    },
    H264 {
        width: u32,
        height: u32,
        is_keyframe: bool,
        annex_b: Vec<u8>,
    },
}

/// Optional system loopback audio capturer producing 24 kHz mono 16-bit PCM chunks.
pub trait AudioCapturer: Send {
    fn poll_pcm_chunk(&mut self) -> Option<Vec<i16>>;
}

/// Capturer instance created per incoming remote-control host session.
pub trait FrameCapturer: Send {
    fn capture_frame(
        &mut self,
        preset: ImageQualityPreset,
        force_keyframe: bool,
    ) -> Result<Option<CapturedFrame>, String>;

    fn set_monitor(&mut self, _monitor_index: i32) {}

    fn set_cursor_overlay(&mut self, _show_dot: bool) {}

    fn set_prefer_h264(&mut self, _prefer: bool) {}

    /// Adaptive quality penalty under network congestion (0 = full quality, up to 25 = compressed).
    fn set_quality_penalty(&mut self, _penalty: u8) {}

    /// Returns `(capture_backend, codec_name)` e.g. `("DXGI", "H.264")` or `("DXGI", "Tile-JPEG")`.
    fn backend_info(&self) -> (&'static str, &'static str) {
        ("GDI", "Tile-JPEG")
    }
}

/// Platform abstraction for host-side screen capture and input injection.
/// Desktop clients provide a full OS implementation; controller-only clients (Android/iOS)
/// use [`ControllerOnlyHostPlatform`].
pub trait HostPlatform: Send + Sync + 'static {
    fn os_name(&self) -> String;
    fn supports_incoming_host(&self) -> bool;
    fn screen_dimensions(&self) -> (u32, u32);
    fn list_monitors(&self) -> Vec<MonitorInfo> {
        let (w, h) = self.screen_dimensions();
        if w == 0 || h == 0 {
            return Vec::new();
        }
        vec![MonitorInfo {
            index: 0,
            name: "主显示器 1".to_string(),
            left: 0,
            top: 0,
            width: w,
            height: h,
            is_primary: true,
        }]
    }
    fn set_active_monitor_rect(&self, _left: i32, _top: i32, _width: u32, _height: u32) {}
    fn create_capturer(&self) -> Box<dyn FrameCapturer>;
    fn create_audio_capturer(&self) -> Option<Box<dyn AudioCapturer>> {
        None
    }
    fn poll_local_user_activity(&self, hold_ms: u64) -> bool;
    fn apply_pointer_move(&self, norm_x: f32, norm_y: f32);
    fn apply_pointer_button(&self, norm_x: f32, norm_y: f32, button: u8, pressed: bool);
    fn apply_pointer_wheel(&self, delta_y: i32);
    fn apply_key_action(&self, vk_code: u16, pressed: bool);
    fn apply_text_input(&self, text: &str);
    fn trigger_ctrl_alt_del(&self) -> Result<(), String>;
    fn lock_screen(&self) -> Result<(), String> {
        Ok(())
    }
    /// Enumerates all active non-loopback local interface IPs (physical Wi-Fi/Ethernet first).
    fn enumerate_local_ips(&self) -> Vec<IpAddr> {
        Vec::new()
    }
}

struct NoopFrameCapturer;

impl FrameCapturer for NoopFrameCapturer {
    fn capture_frame(
        &mut self,
        _preset: ImageQualityPreset,
        _force_keyframe: bool,
    ) -> Result<Option<CapturedFrame>, String> {
        Ok(None)
    }
}

/// Host platform stub for mobile / controller-only clients.
/// Incoming remote-control requests are rejected cleanly without touching OS host APIs.
pub struct ControllerOnlyHostPlatform {
    os_label: String,
    local_ips: Arc<Mutex<Vec<IpAddr>>>,
}

impl ControllerOnlyHostPlatform {
    pub fn new(os_label: impl Into<String>) -> Self {
        let label = os_label.into();
        Self {
            os_label: if label.trim().is_empty() {
                "Mobile".to_string()
            } else {
                label
            },
            local_ips: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn set_local_ips(&self, ips: Vec<IpAddr>) {
        if let Ok(mut guard) = self.local_ips.lock() {
            *guard = ips;
        }
    }
}

impl HostPlatform for ControllerOnlyHostPlatform {
    fn os_name(&self) -> String {
        self.os_label.clone()
    }

    fn supports_incoming_host(&self) -> bool {
        false
    }

    fn screen_dimensions(&self) -> (u32, u32) {
        (0, 0)
    }

    fn create_capturer(&self) -> Box<dyn FrameCapturer> {
        Box::new(NoopFrameCapturer)
    }

    fn poll_local_user_activity(&self, _hold_ms: u64) -> bool {
        false
    }

    fn apply_pointer_move(&self, _norm_x: f32, _norm_y: f32) {}

    fn apply_pointer_button(&self, _norm_x: f32, _norm_y: f32, _button: u8, _pressed: bool) {}

    fn apply_pointer_wheel(&self, _delta_y: i32) {}

    fn apply_key_action(&self, _vk_code: u16, _pressed: bool) {}

    fn apply_text_input(&self, _text: &str) {}

    fn trigger_ctrl_alt_del(&self) -> Result<(), String> {
        Err("当前设备不支持被控".to_string())
    }

    fn enumerate_local_ips(&self) -> Vec<IpAddr> {
        self.local_ips
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardPayload {
    Text(String),
    Files(Vec<PathBuf>),
}

/// Platform abstraction for clipboard polling and writing inside a session.
pub trait ClipboardWatcherAdapter: Send {
    fn poll_change(&mut self) -> Option<ClipboardPayload>;
    fn write_text(&mut self, text: &str) -> bool;
    fn write_files(&mut self, paths: &[PathBuf]) -> bool;
}

pub trait ClipboardFactory: Send + Sync + 'static {
    fn create_watcher(&self) -> Box<dyn ClipboardWatcherAdapter>;
}

/// In-memory text clipboard bridge used by mobile FFI clients:
/// - UI pushes local mobile clipboard text via [`MemoryClipboardBridge::push_local_text`]
/// - Core writes incoming remote PC clipboard text into the outbox, readable via [`MemoryClipboardBridge::take_remote_text`]
#[derive(Clone, Default)]
pub struct MemoryClipboardBridge {
    inner: Arc<Mutex<MemoryClipboardState>>,
}

#[derive(Default)]
struct MemoryClipboardState {
    pending_to_remote: Option<String>,
    latest_from_remote: Option<String>,
    remote_seq: u64,
}

impl MemoryClipboardBridge {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_local_text(&self, text: String) {
        if text.is_empty() {
            return;
        }
        if let Ok(mut st) = self.inner.lock() {
            st.pending_to_remote = Some(text);
        }
    }

    pub fn take_remote_text(&self) -> Option<(u64, String)> {
        if let Ok(mut st) = self.inner.lock() {
            let text = st.latest_from_remote.take()?;
            return Some((st.remote_seq, text));
        }
        None
    }

    pub fn peek_remote_seq(&self) -> u64 {
        self.inner.lock().map(|st| st.remote_seq).unwrap_or(0)
    }
}

struct MemoryClipboardWatcher {
    bridge: MemoryClipboardBridge,
}

impl ClipboardWatcherAdapter for MemoryClipboardWatcher {
    fn poll_change(&mut self) -> Option<ClipboardPayload> {
        let mut st = self.bridge.inner.lock().ok()?;
        let text = st.pending_to_remote.take()?;
        Some(ClipboardPayload::Text(text))
    }

    fn write_text(&mut self, text: &str) -> bool {
        if let Ok(mut st) = self.bridge.inner.lock() {
            st.remote_seq = st.remote_seq.wrapping_add(1).max(1);
            st.latest_from_remote = Some(text.to_string());
            true
        } else {
            false
        }
    }

    fn write_files(&mut self, _paths: &[PathBuf]) -> bool {
        false
    }
}

impl ClipboardFactory for MemoryClipboardBridge {
    fn create_watcher(&self) -> Box<dyn ClipboardWatcherAdapter> {
        Box::new(MemoryClipboardWatcher {
            bridge: self.clone(),
        })
    }
}

pub fn clipboard_stage_dir(seq: u32) -> PathBuf {
    std::env::temp_dir()
        .join("RemoteControlClip")
        .join(format!("clip_{seq}"))
}

pub fn sanitize_file_name(name: &str) -> String {
    let base = Path::new(name)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file.bin");
    let cleaned: String = base
        .chars()
        .map(|c| match c {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' => '_',
            _ => c,
        })
        .collect();
    if cleaned.trim().is_empty() || cleaned == "." || cleaned == ".." {
        "file.bin".to_string()
    } else {
        cleaned
    }
}
