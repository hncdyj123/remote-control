use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    ShowMainWindow,
    CopyDeviceId,
    DisconnectIncoming,
    ExitApplication,
}

fn build_icon_rgba_with_palette(top_rgb: (f32, f32, f32), bot_rgb: (f32, f32, f32)) -> (Vec<u8>, u32, u32) {
    let size = 32usize;
    let mut rgba = vec![0u8; size * size * 4];

    for y in 0..size {
        for x in 0..size {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let idx = (y * size + x) * 4;

            // Rounded square background: [2..30] with corner radius 6.5
            let half = 14.0f32;
            let cx = (fx - 16.0).abs();
            let cy = (fy - 16.0).abs();
            let r = 6.5f32;
            let qx = (cx - (half - r)).max(0.0);
            let qy = (cy - (half - r)).max(0.0);
            let dist = (qx * qx + qy * qy).sqrt() - r;

            if dist <= 0.5 {
                let alpha = (0.5 - dist).clamp(0.0, 1.0);
                let t = (fy / 32.0).clamp(0.0, 1.0);
                let mut red = (top_rgb.0 * (1.0 - t) + bot_rgb.0 * t) as u8;
                let mut green = (top_rgb.1 * (1.0 - t) + bot_rgb.1 * t) as u8;
                let mut blue = (top_rgb.2 * (1.0 - t) + bot_rgb.2 * t) as u8;

                // Inner crisp white monitor outline: x in [7..24], y in [8..19], border 2px
                let on_monitor_outer = x >= 7 && x <= 24 && y >= 8 && y <= 19;
                let in_monitor_inner = x >= 9 && x <= 22 && y >= 10 && y <= 17;
                // Monitor stand
                let on_stand = (x >= 14 && x <= 17 && y >= 20 && y <= 22)
                    || (x >= 11 && x <= 20 && y >= 22 && y <= 23);
                // Small active link dot inside screen
                let dot_dx = fx - 16.0;
                let dot_dy = fy - 14.0;
                let on_dot = (dot_dx * dot_dx + dot_dy * dot_dy) <= 4.2;

                if (on_monitor_outer && !in_monitor_inner) || on_stand || on_dot {
                    red = 255;
                    green = 255;
                    blue = 255;
                }

                rgba[idx] = red;
                rgba[idx + 1] = green;
                rgba[idx + 2] = blue;
                rgba[idx + 3] = (alpha * 255.0) as u8;
            }
        }
    }

    (rgba, size as u32, size as u32)
}

/// Generates a crisp 32x32 RGBA rose-pink remote control icon matching the desktop & mobile theme (#E03B56 -> #CA2E48).
pub fn build_app_icon_rgba() -> (Vec<u8>, u32, u32) {
    build_icon_rgba_with_palette((224.0, 59.0, 86.0), (202.0, 46.0, 72.0))
}

/// Generates a vivid amber-orange 32x32 RGBA tray alert icon used when this PC is actively being controlled.
pub fn build_controlled_icon_rgba() -> (Vec<u8>, u32, u32) {
    build_icon_rgba_with_palette((245.0, 158.0, 11.0), (217.0, 119.0, 6.0))
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::collections::hash_map::DefaultHasher;
    use std::ffi::OsStr;
    use std::hash::{Hash, Hasher};
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, POINT,
        WPARAM,
    };
    use windows_sys::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
        DWMWCP_ROUND,
    };
    use windows_sys::Win32::Graphics::Gdi::{
        CreateBitmap, CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
        DIB_RGB_COLORS,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateMutexW(
            lp_mutex_attributes: *const core::ffi::c_void,
            b_initial_owner: i32,
            lp_name: *const u16,
        ) -> HANDLE;
    }
    use windows_sys::Win32::UI::Shell::{
        Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_WARNING, NIM_ADD,
        NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
        DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, EnumThreadWindows, FindWindowW,
        GetCursorPos, GetParent, GetWindowTextW, PostMessageW, PostQuitMessage, RegisterClassW,
        RegisterWindowMessageW, SetForegroundWindow, ShowWindow, TrackPopupMenu, TranslateMessage,
        HICON, ICONINFO, MF_SEPARATOR, MF_STRING, MSG, SW_HIDE, SW_RESTORE, SW_SHOW,
        TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RIGHTBUTTON, WM_CLOSE, WM_COMMAND, WM_DESTROY,
        WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_RBUTTONUP, WM_USER, WNDCLASSW,
    };

    const WM_TRAY_ICON: u32 = WM_USER + 42;
    const WM_SHOW_EXISTING_INSTANCE: u32 = WM_USER + 43;
    const MENU_ID_SHOW: usize = 1001;
    const MENU_ID_COPY_ID: usize = 1002;
    const MENU_ID_EXIT: usize = 1003;
    const MENU_ID_DISCONNECT_INCOMING: usize = 1004;

    static INSTANCE_TRAY_WINDOW_NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    static WM_TASKBAR_CREATED: std::sync::atomic::AtomicU32 =
        std::sync::atomic::AtomicU32::new(0);

    pub struct SingleInstanceGuard {
        handle: HANDLE,
    }

    impl Drop for SingleInstanceGuard {
        fn drop(&mut self) {
            if !self.handle.is_null() {
                unsafe {
                    let _ = CloseHandle(self.handle);
                }
                self.handle = std::ptr::null_mut();
            }
        }
    }

    fn build_instance_keys(custom_data_dir: Option<&Path>) -> (String, String) {
        if let Some(dir) = custom_data_dir {
            let normalized = dir
                .canonicalize()
                .unwrap_or_else(|_| dir.to_path_buf())
                .to_string_lossy()
                .to_lowercase();
            let mut hasher = DefaultHasher::new();
            normalized.hash(&mut hasher);
            let hash = hasher.finish();
            (
                format!("Local\\RemoteControlClient_SingleInstance_{hash:016x}"),
                format!("RemoteControlClient_TrayHost_{hash:016x}"),
            )
        } else {
            (
                "Local\\RemoteControlClient_SingleInstance".to_string(),
                "RemoteControlClient_TrayHost".to_string(),
            )
        }
    }

    /// Acquires a per-machine (or per-custom-data-dir) single-instance mutex.
    /// If another instance is already running, notifies it to restore/focus its window and returns `None`.
    pub fn acquire_single_instance(custom_data_dir: Option<&Path>) -> Option<SingleInstanceGuard> {
        let (mutex_name, tray_win_name) = build_instance_keys(custom_data_dir);
        let wide_mutex = to_wide_null(&mutex_name);
        unsafe {
            let handle = CreateMutexW(std::ptr::null(), 1, wide_mutex.as_ptr());
            if handle.is_null() {
                return Some(SingleInstanceGuard {
                    handle: std::ptr::null_mut(),
                });
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(handle);
                activate_existing_instance(&tray_win_name);
                return None;
            }
            let _ = INSTANCE_TRAY_WINDOW_NAME.set(tray_win_name);
            Some(SingleInstanceGuard { handle })
        }
    }

    fn activate_existing_instance(tray_win_name: &str) {
        unsafe {
            let wide_tray = to_wide_null(tray_win_name);
            let tray_hwnd = FindWindowW(std::ptr::null(), wide_tray.as_ptr());
            if !tray_hwnd.is_null() {
                let _ = PostMessageW(tray_hwnd, WM_SHOW_EXISTING_INSTANCE, 0, 0);
                return;
            }
            let wide_main = to_wide_null("远程控制");
            let main_hwnd = FindWindowW(std::ptr::null(), wide_main.as_ptr());
            if !main_hwnd.is_null() {
                native_show_window(main_hwnd as isize);
            }
        }
    }

    struct TraySharedState {
        pending_events: Mutex<Vec<TrayEvent>>,
        repaint_ctx: Mutex<Option<egui::Context>>,
        copy_text_provider: Mutex<Option<Box<dyn Fn() -> String + Send + Sync>>>,
        exit_callback: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
        main_hwnd: AtomicIsize,
        tray_hwnd: AtomicIsize,
        normal_hicon: AtomicIsize,
        controlled_hicon: AtomicIsize,
        normal_tooltip: Mutex<String>,
        incoming_status: Mutex<Option<(String, String)>>,
        shutting_down: AtomicBool,
    }

    static GLOBAL_TRAY_STATE: std::sync::OnceLock<Arc<TraySharedState>> =
        std::sync::OnceLock::new();

    fn to_wide_null(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }

    fn copy_wide_into(dst: &mut [u16], text: &str) {
        dst.fill(0);
        if dst.is_empty() || text.is_empty() {
            return;
        }
        let wide = to_wide_null(text);
        let max_copy = dst.len().saturating_sub(1).min(wide.len().saturating_sub(1));
        dst[..max_copy].copy_from_slice(&wide[..max_copy]);
    }

    fn apply_tray_icon_state(hwnd: HWND, st: &TraySharedState, show_balloon: bool) {
        if hwnd.is_null() {
            return;
        }
        let incoming = st.incoming_status.lock().unwrap().clone();
        let normal_tip = st.normal_tooltip.lock().unwrap().clone();
        let normal_icon = st.normal_hicon.load(Ordering::Relaxed) as HICON;
        let controlled_icon = st.controlled_hicon.load(Ordering::Relaxed) as HICON;

        unsafe {
            let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
            nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = hwnd;
            nid.uID = 1;

            if let Some((ctrl_name, mode_lbl)) = incoming {
                nid.hIcon = if !controlled_icon.is_null() {
                    controlled_icon
                } else {
                    normal_icon
                };
                let tip = format!("远程控制 - 正在被 {} 控制", ctrl_name);
                copy_wide_into(&mut nid.szTip, &tip);
                if show_balloon {
                    nid.uFlags = NIF_ICON | NIF_TIP | NIF_INFO;
                    copy_wide_into(&mut nid.szInfoTitle, "远程控制提醒");
                    let info_msg = format!(
                        "本机正在被「{}」远程控制（{}），可通过托盘右键菜单随时断开。",
                        ctrl_name, mode_lbl
                    );
                    copy_wide_into(&mut nid.szInfo, &info_msg);
                    nid.dwInfoFlags = NIIF_WARNING;
                } else {
                    nid.uFlags = NIF_ICON | NIF_TIP;
                }
            } else {
                nid.hIcon = normal_icon;
                copy_wide_into(&mut nid.szTip, &normal_tip);
                // Empty NIF_INFO clears any previously displayed balloon notification
                nid.uFlags = NIF_ICON | NIF_TIP | NIF_INFO;
            }

            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    fn create_hicon_from_rgba(rgba: &[u8], width: u32, height: u32) -> HICON {
        unsafe {
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width as i32,
                    biHeight: -(height as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    biSizeImage: 0,
                    biXPelsPerMeter: 0,
                    biYPelsPerMeter: 0,
                    biClrUsed: 0,
                    biClrImportant: 0,
                },
                bmiColors: [std::mem::zeroed()],
            };

            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let hbm_color = CreateDIBSection(
                std::ptr::null_mut(),
                &bmi,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            if hbm_color.is_null() || bits.is_null() {
                return std::ptr::null_mut();
            }

            let pixel_count = (width as usize) * (height as usize);
            let dst = std::slice::from_raw_parts_mut(bits as *mut u8, pixel_count * 4);
            for i in 0..pixel_count {
                let o = i * 4;
                dst[o] = rgba[o + 2];
                dst[o + 1] = rgba[o + 1];
                dst[o + 2] = rgba[o];
                dst[o + 3] = rgba[o + 3];
            }

            let hbm_mask = CreateBitmap(width as i32, height as i32, 1, 1, std::ptr::null());
            let icon_info = ICONINFO {
                fIcon: 1,
                xHotspot: 0,
                yHotspot: 0,
                hbmMask: hbm_mask,
                hbmColor: hbm_color,
            };
            let hicon = CreateIconIndirect(&icon_info);
            let _ = DeleteObject(hbm_color);
            if !hbm_mask.is_null() {
                let _ = DeleteObject(hbm_mask);
            }
            hicon
        }
    }

    unsafe extern "system" fn enum_thread_win_proc(hwnd: HWND, lparam: LPARAM) -> i32 {
        if !GetParent(hwnd).is_null() {
            return 1;
        }
        let mut buf = [0u16; 128];
        let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if len > 0 {
            let title = String::from_utf16_lossy(&buf[..len as usize]);
            if title == "远程控制" {
                let out_ptr = lparam as *mut isize;
                *out_ptr = hwnd as isize;
                return 0;
            }
        }
        1
    }

    pub fn find_current_thread_main_hwnd() -> isize {
        unsafe {
            let mut found: isize = 0;
            let tid = GetCurrentThreadId();
            let _ = EnumThreadWindows(
                tid,
                Some(enum_thread_win_proc),
                (&mut found as *mut isize) as LPARAM,
            );
            found
        }
    }

    pub fn apply_windows_fluent_frame(hwnd_raw: isize) {
        if hwnd_raw == 0 {
            return;
        }
        unsafe {
            let hwnd = hwnd_raw as HWND;
            let pref: u32 = DWMWCP_ROUND as u32;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&pref as *const u32) as *const core::ffi::c_void,
                std::mem::size_of::<u32>() as u32,
            );
        }
    }

    pub fn apply_windows_dark_mode(hwnd_raw: isize, dark: bool) {
        if hwnd_raw == 0 {
            return;
        }
        unsafe {
            let val: i32 = if dark { 1 } else { 0 };
            let _ = DwmSetWindowAttribute(
                hwnd_raw as HWND,
                DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                (&val as *const i32) as *const core::ffi::c_void,
                std::mem::size_of::<i32>() as u32,
            );
        }
    }

    pub fn native_hide_window(hwnd_raw: isize) {
        if hwnd_raw != 0 {
            unsafe {
                let _ = ShowWindow(hwnd_raw as HWND, SW_HIDE);
            }
        }
    }

    pub fn native_show_window(hwnd_raw: isize) {
        if hwnd_raw != 0 {
            unsafe {
                let hwnd = hwnd_raw as HWND;
                let _ = ShowWindow(hwnd, SW_SHOW);
                let _ = ShowWindow(hwnd, SW_RESTORE);
                let _ = SetForegroundWindow(hwnd);
            }
        }
    }

    fn emit_tray_event(ev: TrayEvent) {
        if let Some(st) = GLOBAL_TRAY_STATE.get() {
            if ev == TrayEvent::ShowMainWindow {
                let hwnd = st.main_hwnd.load(Ordering::Relaxed);
                native_show_window(hwnd);
            }
            if let Ok(mut queue) = st.pending_events.lock() {
                queue.push(ev);
            }
            if let Ok(guard) = st.repaint_ctx.lock() {
                if let Some(ctx) = guard.as_ref() {
                    ctx.request_repaint();
                }
            }
        }
    }

    unsafe extern "system" fn tray_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_TRAY_ICON => {
                let mouse_msg = (lparam as u32) & 0xFFFF;
                match mouse_msg {
                    WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
                        emit_tray_event(TrayEvent::ShowMainWindow);
                    }
                    WM_RBUTTONUP => {
                        let hmenu = CreatePopupMenu();
                        if !hmenu.is_null() {
                            if let Some(st) = GLOBAL_TRAY_STATE.get() {
                                let incoming = st.incoming_status.lock().unwrap().clone();
                                if let Some((ctrl_name, _)) = incoming {
                                    let disc_txt =
                                        to_wide_null(&format!("断开远控 ({})", ctrl_name));
                                    let _ = AppendMenuW(
                                        hmenu,
                                        MF_STRING,
                                        MENU_ID_DISCONNECT_INCOMING,
                                        disc_txt.as_ptr(),
                                    );
                                    let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null());
                                }
                            }
                            let show_txt = to_wide_null("显示主界面");
                            let copy_txt = to_wide_null("复制识别码和验证码");
                            let exit_txt = to_wide_null("退出程序");
                            let _ = AppendMenuW(hmenu, MF_STRING, MENU_ID_SHOW, show_txt.as_ptr());
                            let _ =
                                AppendMenuW(hmenu, MF_STRING, MENU_ID_COPY_ID, copy_txt.as_ptr());
                            let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null());
                            let _ = AppendMenuW(hmenu, MF_STRING, MENU_ID_EXIT, exit_txt.as_ptr());

                            let mut pt = POINT { x: 0, y: 0 };
                            let _ = GetCursorPos(&mut pt);
                            let _ = SetForegroundWindow(hwnd);
                            let _ = TrackPopupMenu(
                                hmenu,
                                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON,
                                pt.x,
                                pt.y,
                                0,
                                hwnd,
                                std::ptr::null(),
                            );
                            let _ = PostMessageW(hwnd, 0, 0, 0);
                            let _ = DestroyMenu(hmenu);
                        }
                    }
                    _ => {}
                }
                0
            }
            WM_SHOW_EXISTING_INSTANCE => {
                emit_tray_event(TrayEvent::ShowMainWindow);
                0
            }
            WM_COMMAND => {
                let cmd_id = wparam & 0xFFFF;
                match cmd_id {
                    MENU_ID_SHOW => emit_tray_event(TrayEvent::ShowMainWindow),
                    MENU_ID_DISCONNECT_INCOMING => emit_tray_event(TrayEvent::DisconnectIncoming),
                    MENU_ID_COPY_ID => {
                        if let Some(st) = GLOBAL_TRAY_STATE.get() {
                            if let Ok(guard) = st.copy_text_provider.lock() {
                                if let Some(provider) = guard.as_ref() {
                                    let text = provider();
                                    if !text.is_empty() {
                                        let _ = crate::clipboard_win::write_clipboard_text(&text);
                                    }
                                }
                            }
                        }
                        emit_tray_event(TrayEvent::CopyDeviceId);
                    }
                    MENU_ID_EXIT => {
                        let _ = PostMessageW(hwnd, WM_CLOSE, 0, 0);
                        emit_tray_event(TrayEvent::ExitApplication);
                        std::thread::spawn(|| {
                            if let Some(st) = GLOBAL_TRAY_STATE.get() {
                                if let Ok(guard) = st.exit_callback.lock() {
                                    if let Some(cb) = guard.as_ref() {
                                        cb();
                                    }
                                }
                            }
                            std::thread::sleep(std::time::Duration::from_millis(250));
                            std::process::exit(0);
                        });
                    }
                    _ => {}
                }
                0
            }
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                0
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => {
                let tb_msg = WM_TASKBAR_CREATED.load(Ordering::Relaxed);
                if tb_msg != 0 && msg == tb_msg {
                    if let Some(st) = GLOBAL_TRAY_STATE.get() {
                        let hicon = st.normal_hicon.load(Ordering::Relaxed) as HICON;
                        let tip = st.normal_tooltip.lock().unwrap().clone();
                        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
                        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
                        nid.hWnd = hwnd;
                        nid.uID = 1;
                        nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
                        nid.uCallbackMessage = WM_TRAY_ICON;
                        nid.hIcon = hicon;
                        copy_wide_into(&mut nid.szTip, &tip);
                        let _ = Shell_NotifyIconW(NIM_ADD, &nid);
                        apply_tray_icon_state(hwnd, st, false);
                    }
                    return 0;
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
    }

    pub struct TrayController {
        state: Arc<TraySharedState>,
    }

    impl TrayController {
        pub fn start(tooltip: String) -> Self {
            let state = GLOBAL_TRAY_STATE
                .get_or_init(|| {
                    Arc::new(TraySharedState {
                        pending_events: Mutex::new(Vec::new()),
                        repaint_ctx: Mutex::new(None),
                        copy_text_provider: Mutex::new(None),
                        exit_callback: Mutex::new(None),
                        main_hwnd: AtomicIsize::new(0),
                        tray_hwnd: AtomicIsize::new(0),
                        normal_hicon: AtomicIsize::new(0),
                        controlled_hicon: AtomicIsize::new(0),
                        normal_tooltip: Mutex::new(tooltip.clone()),
                        incoming_status: Mutex::new(None),
                        shutting_down: AtomicBool::new(false),
                    })
                })
                .clone();
            if let Ok(mut t) = state.normal_tooltip.lock() {
                *t = tooltip.clone();
            }

            let state_bg = state.clone();
            std::thread::spawn(move || {
                unsafe {
                    let hinst = GetModuleHandleW(std::ptr::null());
                    let class_name =
                        to_wide_null(&format!("RcTrayWindowClass_{}", std::process::id()));
                    let wc = WNDCLASSW {
                        style: 0,
                        lpfnWndProc: Some(tray_wnd_proc),
                        cbClsExtra: 0,
                        cbWndExtra: 0,
                        hInstance: hinst,
                        hIcon: std::ptr::null_mut(),
                        hCursor: std::ptr::null_mut(),
                        hbrBackground: std::ptr::null_mut(),
                        lpszMenuName: std::ptr::null(),
                        lpszClassName: class_name.as_ptr(),
                    };
                    let _ = RegisterClassW(&wc);

                    let win_title = INSTANCE_TRAY_WINDOW_NAME
                        .get()
                        .map(|s| s.as_str())
                        .unwrap_or("RemoteControlClient_TrayHost");
                    let wide_title = to_wide_null(win_title);
                    let hwnd = CreateWindowExW(
                        0,
                        class_name.as_ptr(),
                        wide_title.as_ptr(),
                        0,
                        0,
                        0,
                        0,
                        0,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        hinst,
                        std::ptr::null(),
                    );
                    if hwnd.is_null() {
                        return;
                    }
                    state_bg.tray_hwnd.store(hwnd as isize, Ordering::Relaxed);

                    let (rgba, w, h) = build_app_icon_rgba();
                    let hicon = create_hicon_from_rgba(&rgba, w, h);
                    let (ctrl_rgba, cw, ch) = build_controlled_icon_rgba();
                    let ctrl_hicon = create_hicon_from_rgba(&ctrl_rgba, cw, ch);
                    state_bg
                        .normal_hicon
                        .store(hicon as isize, Ordering::Relaxed);
                    state_bg
                        .controlled_hicon
                        .store(ctrl_hicon as isize, Ordering::Relaxed);

                    let tb_name = to_wide_null("TaskbarCreated");
                    WM_TASKBAR_CREATED
                        .store(RegisterWindowMessageW(tb_name.as_ptr()), Ordering::Relaxed);

                    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
                    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
                    nid.hWnd = hwnd;
                    nid.uID = 1;
                    nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
                    nid.uCallbackMessage = WM_TRAY_ICON;
                    nid.hIcon = hicon;
                    copy_wide_into(&mut nid.szTip, &tooltip);

                    let _ = Shell_NotifyIconW(NIM_ADD, &nid);

                    let mut msg: MSG = std::mem::zeroed();
                    while windows_sys::Win32::UI::WindowsAndMessaging::GetMessageW(
                        &mut msg,
                        std::ptr::null_mut(),
                        0,
                        0,
                    ) > 0
                    {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }

                    let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
                    if !hicon.is_null() {
                        let _ = DestroyIcon(hicon);
                    }
                    if !ctrl_hicon.is_null() {
                        let _ = DestroyIcon(ctrl_hicon);
                    }
                    state_bg.normal_hicon.store(0, Ordering::Relaxed);
                    state_bg.controlled_hicon.store(0, Ordering::Relaxed);
                    state_bg.tray_hwnd.store(0, Ordering::Relaxed);
                }
            });

            Self { state }
        }

        pub fn attach_egui_ctx(&self, ctx: egui::Context) {
            if let Ok(mut g) = self.state.repaint_ctx.lock() {
                *g = Some(ctx);
            }
        }

        pub fn set_copy_text_provider<F>(&self, provider: F)
        where
            F: Fn() -> String + Send + Sync + 'static,
        {
            if let Ok(mut g) = self.state.copy_text_provider.lock() {
                *g = Some(Box::new(provider));
            }
        }

        pub fn set_exit_callback<F>(&self, cb: F)
        where
            F: Fn() + Send + Sync + 'static,
        {
            if let Ok(mut g) = self.state.exit_callback.lock() {
                *g = Some(Box::new(cb));
            }
        }

        pub fn set_main_hwnd(&self, hwnd: isize) {
            if hwnd != 0 {
                self.state.main_hwnd.store(hwnd, Ordering::Relaxed);
            }
        }

        pub fn main_hwnd(&self) -> isize {
            self.state.main_hwnd.load(Ordering::Relaxed)
        }

        pub fn set_incoming_status(&self, incoming: Option<(&str, &str)>) {
            let next = incoming.map(|(c, m)| (c.to_string(), m.to_string()));
            let changed = {
                let mut guard = self.state.incoming_status.lock().unwrap();
                if *guard == next {
                    false
                } else {
                    *guard = next.clone();
                    true
                }
            };
            if changed {
                let tray_hwnd = self.state.tray_hwnd.load(Ordering::Relaxed);
                if tray_hwnd != 0 {
                    apply_tray_icon_state(tray_hwnd as HWND, &self.state, next.is_some());
                }
            }
        }

        pub fn poll_events(&self) -> Vec<TrayEvent> {
            if let Ok(mut q) = self.state.pending_events.lock() {
                std::mem::take(&mut *q)
            } else {
                Vec::new()
            }
        }

        pub fn shutdown(&self) {
            if self.state.shutting_down.swap(true, Ordering::SeqCst) {
                return;
            }
            let tray_hwnd = self.state.tray_hwnd.load(Ordering::Relaxed);
            if tray_hwnd != 0 {
                unsafe {
                    let _ = PostMessageW(tray_hwnd as HWND, WM_CLOSE, 0, 0);
                }
            }
        }
    }

    impl Drop for TrayController {
        fn drop(&mut self) {
            self.shutdown();
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    use std::path::Path;

    pub struct SingleInstanceGuard;

    pub fn acquire_single_instance(_custom_data_dir: Option<&Path>) -> Option<SingleInstanceGuard> {
        Some(SingleInstanceGuard)
    }

    pub fn find_current_thread_main_hwnd() -> isize {
        0
    }
    pub fn apply_windows_fluent_frame(_hwnd_raw: isize) {}
    pub fn apply_windows_dark_mode(_hwnd_raw: isize, _dark: bool) {}
    pub fn native_hide_window(_hwnd_raw: isize) {}
    pub fn native_show_window(_hwnd_raw: isize) {}

    pub struct TrayController;

    impl TrayController {
        pub fn start(_tooltip: String) -> Self {
            Self
        }
        pub fn attach_egui_ctx(&self, _ctx: egui::Context) {}
        pub fn set_copy_text_provider<F>(&self, _provider: F)
        where
            F: Fn() -> String + Send + Sync + 'static,
        {
        }
        pub fn set_exit_callback<F>(&self, _cb: F)
        where
            F: Fn() + Send + Sync + 'static,
        {
        }
        pub fn set_main_hwnd(&self, _hwnd: isize) {}
        pub fn main_hwnd(&self) -> isize {
            0
        }
        pub fn set_incoming_status(&self, _incoming: Option<(&str, &str)>) {}
        pub fn poll_events(&self) -> Vec<TrayEvent> {
            Vec::new()
        }
        pub fn shutdown(&self) {}
    }
}

pub use imp::*;
