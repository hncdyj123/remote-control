//! Windows DXGI Desktop Duplication (`IDXGIOutputDuplication`) hardware-accelerated screen capturer.
//! Falls back cleanly to GDI whenever DXGI is unavailable (e.g. Winlogon secure desktop or combined virtual screen).

#[cfg(windows)]
mod imp {
    use windows::core::Interface;
    use windows::Win32::Foundation::{POINT, RECT};
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
    use windows::Win32::Graphics::Direct3D11::{
        D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
        D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ,
        D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
    };
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory1, IDXGIOutput1, IDXGIOutputDuplication,
        IDXGIResource, DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;

    pub enum DxgiCaptureOutcome {
        Frame { width: u32, height: u32, rgb: Vec<u8> },
        Unchanged,
    }

    pub struct DxgiMonitorCapturer {
        device: ID3D11Device,
        context: ID3D11DeviceContext,
        duplication: IDXGIOutputDuplication,
        staging: Option<ID3D11Texture2D>,
        staging_w: u32,
        staging_h: u32,
        desktop_rect: RECT,
        monitor_key: (i32, i32, u32, u32),
    }

    // SAFETY: DxgiMonitorCapturer is only ever owned and accessed sequentially by a single capture task.
    unsafe impl Send for DxgiMonitorCapturer {}

    impl DxgiMonitorCapturer {
        pub fn new_for_rect(left: i32, top: i32, width: u32, height: u32) -> Result<Self, String> {
            unsafe {
                let factory: IDXGIFactory1 =
                    CreateDXGIFactory1().map_err(|e| format!("CreateDXGIFactory1 失败: {e}"))?;

                let mut adapter_idx = 0u32;
                while let Ok(adapter) = factory.EnumAdapters1(adapter_idx) {
                    adapter_idx += 1;
                    let mut out_idx = 0u32;
                    while let Ok(output) = adapter.EnumOutputs(out_idx) {
                        out_idx += 1;
                        let Ok(desc) = output.GetDesc() else {
                            continue;
                        };
                        let r = desc.DesktopCoordinates;
                        let rw = (r.right - r.left).max(0) as u32;
                        let rh = (r.bottom - r.top).max(0) as u32;
                        if r.left == left && r.top == top && rw == width && rh == height {
                            let adapter_base: windows::Win32::Graphics::Dxgi::IDXGIAdapter =
                                adapter.cast().map_err(|e| format!("Adapter cast 失败: {e}"))?;
                            let mut device: Option<ID3D11Device> = None;
                            let mut context: Option<ID3D11DeviceContext> = None;
                            D3D11CreateDevice(
                                &adapter_base,
                                D3D_DRIVER_TYPE_UNKNOWN,
                                None,
                                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                                None,
                                D3D11_SDK_VERSION,
                                Some(&mut device),
                                None,
                                Some(&mut context),
                            )
                            .map_err(|e| format!("D3D11CreateDevice 失败: {e}"))?;

                            let device = device.ok_or_else(|| "D3D11Device 为空".to_string())?;
                            let context =
                                context.ok_or_else(|| "D3D11DeviceContext 为空".to_string())?;
                            let output1: IDXGIOutput1 = output
                                .cast()
                                .map_err(|e| format!("IDXGIOutput1 cast 失败: {e}"))?;
                            let duplication = output1
                                .DuplicateOutput(&device)
                                .map_err(|e| format!("DuplicateOutput 失败: {e}"))?;

                            return Ok(Self {
                                device,
                                context,
                                duplication,
                                staging: None,
                                staging_w: 0,
                                staging_h: 0,
                                desktop_rect: r,
                                monitor_key: (left, top, width, height),
                            });
                        }
                    }
                }
                let _ = std::marker::PhantomData::<IDXGIAdapter1>;
                Err("未找到匹配该显示器的 DXGI 输出".to_string())
            }
        }

        pub fn matches_rect(&self, left: i32, top: i32, width: u32, height: u32) -> bool {
            self.monitor_key == (left, top, width, height)
        }

        pub fn capture_rgb(
            &mut self,
            max_width: u32,
            show_cursor_dot: bool,
            timeout_ms: u32,
        ) -> Result<DxgiCaptureOutcome, String> {
            unsafe {
                let mut frame_info = DXGI_OUTDUPL_FRAME_INFO::default();
                let mut resource: Option<IDXGIResource> = None;
                let res = self
                    .duplication
                    .AcquireNextFrame(timeout_ms, &mut frame_info, &mut resource);

                if let Err(err) = res {
                    if err.code() == DXGI_ERROR_WAIT_TIMEOUT {
                        return Ok(DxgiCaptureOutcome::Unchanged);
                    }
                    if err.code() == DXGI_ERROR_ACCESS_LOST {
                        return Err("DXGI_ACCESS_LOST".to_string());
                    }
                    return Err(format!("AcquireNextFrame 失败: {err}"));
                }

                let outcome = (|| -> Result<DxgiCaptureOutcome, String> {
                    let res_obj = resource.ok_or_else(|| "DXGI 资源为空".to_string())?;
                    let src_tex: ID3D11Texture2D = res_obj
                        .cast()
                        .map_err(|e| format!("ID3D11Texture2D cast 失败: {e}"))?;
                    let mut desc = D3D11_TEXTURE2D_DESC::default();
                    src_tex.GetDesc(&mut desc);
                    let src_w = desc.Width.max(1);
                    let src_h = desc.Height.max(1);

                    if self.staging.is_none() || self.staging_w != src_w || self.staging_h != src_h {
                        let mut st_desc = desc;
                        st_desc.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
                        st_desc.Usage = D3D11_USAGE_STAGING;
                        st_desc.BindFlags = 0;
                        st_desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                        st_desc.MiscFlags = 0;
                        st_desc.MipLevels = 1;
                        st_desc.ArraySize = 1;
                        let mut st_tex: Option<ID3D11Texture2D> = None;
                        self.device
                            .CreateTexture2D(&st_desc, None, Some(&mut st_tex))
                            .map_err(|e| format!("CreateTexture2D staging 失败: {e}"))?;
                        self.staging = st_tex;
                        self.staging_w = src_w;
                        self.staging_h = src_h;
                    }

                    let staging = self
                        .staging
                        .as_ref()
                        .ok_or_else(|| "Staging 纹理未初始化".to_string())?;
                    self.context.CopyResource(staging, &src_tex);

                    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                    self.context
                        .Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                        .map_err(|e| format!("DXGI Map 失败: {e}"))?;

                    let row_pitch = mapped.RowPitch as usize;
                    let total_bytes = row_pitch.saturating_mul(src_h as usize);
                    let bgra_slice =
                        std::slice::from_raw_parts(mapped.pData as *const u8, total_bytes);

                    let (dst_w, dst_h) = if src_w > max_width && max_width > 0 {
                        let ratio = max_width as f64 / src_w as f64;
                        let h = ((src_h as f64) * ratio).round().max(1.0) as u32;
                        (max_width, h)
                    } else {
                        (src_w, src_h)
                    };

                    let mut rgb = vec![0u8; (dst_w as usize) * (dst_h as usize) * 3];
                    if dst_w == src_w && dst_h == src_h {
                        for y in 0..dst_h as usize {
                            let src_row = &bgra_slice[y * row_pitch..y * row_pitch + (src_w as usize) * 4];
                            let dst_row = &mut rgb[y * (dst_w as usize) * 3..(y + 1) * (dst_w as usize) * 3];
                            for (i, px) in src_row.chunks_exact(4).enumerate() {
                                let o = i * 3;
                                dst_row[o] = px[2];
                                dst_row[o + 1] = px[1];
                                dst_row[o + 2] = px[0];
                            }
                        }
                    } else {
                        for y in 0..dst_h {
                            let sy = ((y as u64 * src_h as u64) / dst_h as u64) as usize;
                            let src_row = sy * row_pitch;
                            let dst_row = (y as usize) * (dst_w as usize) * 3;
                            for x in 0..dst_w {
                                let sx = ((x as u64 * src_w as u64) / dst_w as u64) as usize;
                                let s_idx = src_row + sx * 4;
                                let d_idx = dst_row + (x as usize) * 3;
                                rgb[d_idx] = bgra_slice[s_idx + 2];
                                rgb[d_idx + 1] = bgra_slice[s_idx + 1];
                                rgb[d_idx + 2] = bgra_slice[s_idx];
                            }
                        }
                    }

                    self.context.Unmap(staging, 0);

                    if show_cursor_dot {
                        let mut pt = windows_sys::Win32::Foundation::POINT { x: -1, y: -1 };
                        let _ = GetCursorPos(&mut pt);
                        let rel_x = pt.x - self.desktop_rect.left;
                        let rel_y = pt.y - self.desktop_rect.top;
                        if rel_x >= 0
                            && rel_y >= 0
                            && (rel_x as u32) < src_w
                            && (rel_y as u32) < src_h
                        {
                            let cx = ((rel_x as u64 * dst_w as u64) / src_w.max(1) as u64) as i32;
                            let cy = ((rel_y as u64 * dst_h as u64) / src_h.max(1) as u64) as i32;
                            draw_cursor_dot_rgb(&mut rgb, dst_w, dst_h, cx, cy);
                        }
                        let _ = POINT::default();
                    }

                    Ok(DxgiCaptureOutcome::Frame {
                        width: dst_w,
                        height: dst_h,
                        rgb,
                    })
                })();

                let _ = self.duplication.ReleaseFrame();
                outcome
            }
        }
    }

    pub fn draw_cursor_dot_rgb(rgb: &mut [u8], dst_w: u32, dst_h: u32, cx: i32, cy: i32) {
        for dy in -4..=4i32 {
            for dx in -4..=4i32 {
                let dist2 = dx * dx + dy * dy;
                if dist2 <= 16 {
                    let px = cx + dx;
                    let py = cy + dy;
                    if px >= 0 && py >= 0 && (px as u32) < dst_w && (py as u32) < dst_h {
                        let idx = ((py as usize) * (dst_w as usize) + (px as usize)) * 3;
                        if dist2 >= 9 {
                            rgb[idx] = 255;
                            rgb[idx + 1] = 255;
                            rgb[idx + 2] = 255;
                        } else {
                            rgb[idx] = 255;
                            rgb[idx + 1] = 75;
                            rgb[idx + 2] = 50;
                        }
                    }
                }
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub enum DxgiCaptureOutcome {
        Frame { width: u32, height: u32, rgb: Vec<u8> },
        Unchanged,
    }

    pub struct DxgiMonitorCapturer;

    impl DxgiMonitorCapturer {
        pub fn new_for_rect(
            _left: i32,
            _top: i32,
            _width: u32,
            _height: u32,
        ) -> Result<Self, String> {
            Err("DXGI 仅支持 Windows".to_string())
        }

        pub fn matches_rect(&self, _left: i32, _top: i32, _width: u32, _height: u32) -> bool {
            false
        }

        pub fn capture_rgb(
            &mut self,
            _max_width: u32,
            _show_cursor_dot: bool,
            _timeout_ms: u32,
        ) -> Result<DxgiCaptureOutcome, String> {
            Err("DXGI 仅支持 Windows".to_string())
        }
    }

    pub fn draw_cursor_dot_rgb(_rgb: &mut [u8], _dst_w: u32, _dst_h: u32, _cx: i32, _cy: i32) {}
}

pub use imp::{draw_cursor_dot_rgb, DxgiCaptureOutcome, DxgiMonitorCapturer};
