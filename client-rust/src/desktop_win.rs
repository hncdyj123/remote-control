use egui::Key;
use image::codecs::jpeg::JpegEncoder;
use image::{ColorType, ImageEncoder};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use rc_core::config::ImageQualityPreset;
pub use rc_core::platform::{now_ms, CapturedFrame};
use rc_core::protocol::{MonitorInfo, VideoTile};

use crate::capture_dxgi::{draw_cursor_dot_rgb, DxgiCaptureOutcome, DxgiMonitorCapturer};

static LAST_LOCAL_ACTIVITY_MS: AtomicU64 = AtomicU64::new(0);
static LAST_PHYS_MOUSE_X: AtomicI32 = AtomicI32::new(i32::MIN);
static LAST_PHYS_MOUSE_Y: AtomicI32 = AtomicI32::new(i32::MIN);
static FULLSCREEN_WIN_CAPTURE_ENABLED: AtomicBool = AtomicBool::new(false);
static ACTIVE_MON_LEFT: AtomicI32 = AtomicI32::new(0);
static ACTIVE_MON_TOP: AtomicI32 = AtomicI32::new(0);
static ACTIVE_MON_WIDTH: AtomicI32 = AtomicI32::new(0);
static ACTIVE_MON_HEIGHT: AtomicI32 = AtomicI32::new(0);

const RC_SYNTHETIC_EXTRA_INFO: usize = 0x5243_5359;
const VK_TAB: u16 = 0x09;
const VK_L: u16 = 0x4C;
const VK_LWIN: u16 = 0x5B;
const VK_RWIN: u16 = 0x5C;
const VK_LMENU: u16 = 0xA4;
const VK_RMENU: u16 = 0xA5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FullscreenSystemEvent {
    Key { vk_code: u16, pressed: bool },
    LockScreen,
}

type FullscreenWinKeyHandler = Arc<dyn Fn(FullscreenSystemEvent) + Send + Sync>;

#[derive(Debug, PartialEq, Eq)]
struct WinKeyDecision {
    swallow: bool,
    events: Vec<FullscreenSystemEvent>,
}

#[derive(Default)]
struct WinKeyInterceptTracker {
    lwin_swallowed: bool,
    rwin_swallowed: bool,
    lwin_remote_held: bool,
    rwin_remote_held: bool,
    lalt_phys_held: bool,
    ralt_phys_held: bool,
    /// `(vk_code, remote_still_held)` for non-Win keys whose physical KEYDOWN was swallowed
    /// while Win or Alt+Tab was captured, so their matching KEYUP is also swallowed cleanly.
    combo_vks: Vec<(u16, bool)>,
}

impl WinKeyInterceptTracker {
    fn on_key_event(
        &mut self,
        vk: u16,
        is_down: bool,
        is_up: bool,
        capture_active: bool,
    ) -> WinKeyDecision {
        let is_win = vk == VK_LWIN || vk == VK_RWIN;
        let is_alt = vk == VK_LMENU || vk == VK_RMENU;
        if is_down {
            if is_win {
                if capture_active {
                    let (swallowed, remote_held) = if vk == VK_LWIN {
                        (&mut self.lwin_swallowed, &mut self.lwin_remote_held)
                    } else {
                        (&mut self.rwin_swallowed, &mut self.rwin_remote_held)
                    };
                    *swallowed = true;
                    let already_remote = *remote_held;
                    *remote_held = true;
                    return WinKeyDecision {
                        swallow: true,
                        events: if already_remote {
                            Vec::new()
                        } else {
                            vec![FullscreenSystemEvent::Key {
                                vk_code: vk,
                                pressed: true,
                            }]
                        },
                    };
                }
            } else if (self.lwin_remote_held || self.rwin_remote_held) && capture_active {
                // Dedicated Win+L handler: triggers PeerMessage::LockScreen on remote PC
                // while keeping local PC unlocked and preventing stuck Win keys.
                if vk == VK_L {
                    if !self.combo_vks.iter().any(|(k, _)| *k == VK_L) {
                        self.combo_vks.push((VK_L, false));
                    }
                    let mut events = Vec::new();
                    if self.rwin_remote_held {
                        self.rwin_remote_held = false;
                        events.push(FullscreenSystemEvent::Key {
                            vk_code: VK_RWIN,
                            pressed: false,
                        });
                    }
                    if self.lwin_remote_held {
                        self.lwin_remote_held = false;
                        events.push(FullscreenSystemEvent::Key {
                            vk_code: VK_LWIN,
                            pressed: false,
                        });
                    }
                    events.push(FullscreenSystemEvent::LockScreen);
                    return WinKeyDecision {
                        swallow: true,
                        events,
                    };
                }
                if let Some((_, remote_held)) =
                    self.combo_vks.iter_mut().find(|(k, _)| *k == vk)
                {
                    *remote_held = true;
                } else {
                    self.combo_vks.push((vk, true));
                }
                return WinKeyDecision {
                    swallow: true,
                    events: vec![FullscreenSystemEvent::Key {
                        vk_code: vk,
                        pressed: true,
                    }],
                };
            } else if is_alt {
                if vk == VK_LMENU {
                    self.lalt_phys_held = true;
                } else {
                    self.ralt_phys_held = true;
                }
            } else if vk == VK_TAB && (self.lalt_phys_held || self.ralt_phys_held) && capture_active
            {
                // Intercept Alt+Tab in fullscreen so remote PC switches windows instead of local OS
                if let Some((_, remote_held)) =
                    self.combo_vks.iter_mut().find(|(k, _)| *k == VK_TAB)
                {
                    *remote_held = true;
                } else {
                    self.combo_vks.push((VK_TAB, true));
                }
                return WinKeyDecision {
                    swallow: true,
                    events: vec![FullscreenSystemEvent::Key {
                        vk_code: VK_TAB,
                        pressed: true,
                    }],
                };
            }
        } else if is_up {
            if is_alt {
                if vk == VK_LMENU {
                    self.lalt_phys_held = false;
                } else {
                    self.ralt_phys_held = false;
                }
            }
            if is_win {
                let (swallowed, remote_held) = if vk == VK_LWIN {
                    (&mut self.lwin_swallowed, &mut self.lwin_remote_held)
                } else {
                    (&mut self.rwin_swallowed, &mut self.rwin_remote_held)
                };
                if *swallowed {
                    *swallowed = false;
                    let emit_up = *remote_held;
                    *remote_held = false;
                    return WinKeyDecision {
                        swallow: true,
                        events: if emit_up {
                            vec![FullscreenSystemEvent::Key {
                                vk_code: vk,
                                pressed: false,
                            }]
                        } else {
                            Vec::new()
                        },
                    };
                }
            } else if let Some(pos) = self.combo_vks.iter().position(|(k, _)| *k == vk) {
                let (_, remote_held) = self.combo_vks.remove(pos);
                return WinKeyDecision {
                    swallow: true,
                    events: if remote_held {
                        vec![FullscreenSystemEvent::Key {
                            vk_code: vk,
                            pressed: false,
                        }]
                    } else {
                        Vec::new()
                    },
                };
            }
        }

        WinKeyDecision {
            swallow: false,
            events: Vec::new(),
        }
    }

    fn release_all_remote(&mut self) -> Vec<u16> {
        let mut released = Vec::new();
        for (vk, remote_held) in self.combo_vks.iter_mut().rev() {
            if *remote_held {
                *remote_held = false;
                released.push(*vk);
            }
        }
        if self.rwin_remote_held {
            self.rwin_remote_held = false;
            released.push(VK_RWIN);
        }
        if self.lwin_remote_held {
            self.lwin_remote_held = false;
            released.push(VK_LWIN);
        }
        self.lalt_phys_held = false;
        self.ralt_phys_held = false;
        released
    }
}

#[derive(Default)]
struct WinKeyInterceptState {
    handler: Option<FullscreenWinKeyHandler>,
    tracker: WinKeyInterceptTracker,
}

static WIN_INTERCEPT_STATE: OnceLock<Mutex<WinKeyInterceptState>> = OnceLock::new();

fn win_intercept_state() -> &'static Mutex<WinKeyInterceptState> {
    WIN_INTERCEPT_STATE.get_or_init(|| Mutex::new(WinKeyInterceptState::default()))
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::sync::Once;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, EnumDisplayMonitors,
        GetDC, GetMonitorInfoW, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
        CAPTUREBLT, DIB_RGB_COLORS, HDC, HMONITOR, MONITORINFO, SRCCOPY,
    };
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
        HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_SZ,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::HiDpi::{
        SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT,
        KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC,
        MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN,
        MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
        MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEINPUT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, GetCursorPos, GetForegroundWindow, GetMessageW,
        GetSystemMetrics, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId,
        SetWindowsHookExW, SystemParametersInfoW, TranslateMessage, KBDLLHOOKSTRUCT,
        LLKHF_INJECTED, LLKHF_LOWER_IL_INJECTED, LLMHF_INJECTED, LLMHF_LOWER_IL_INJECTED,
        MSLLHOOKSTRUCT, MSG, SM_CXSCREEN, SM_CXVIRTUALSCREEN, SM_CYSCREEN, SM_CYVIRTUALSCREEN,
        SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SPI_GETWORKAREA, WH_KEYBOARD_LL, WH_MOUSE_LL,
        WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL,
        WM_RBUTTONDOWN, WM_SYSKEYDOWN, WM_SYSKEYUP,
    };

    const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    const RUN_VALUE_NAME: &str = "RemoteControlClient";

    fn to_wide_null(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }

    pub fn init_dpi_awareness() {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
    }

    pub fn screen_dimensions() -> (u32, u32) {
        unsafe {
            let w = GetSystemMetrics(SM_CXSCREEN).max(1) as u32;
            let h = GetSystemMetrics(SM_CYSCREEN).max(1) as u32;
            (w, h)
        }
    }

    pub fn virtual_screen_rect() -> (i32, i32, u32, u32) {
        unsafe {
            let l = GetSystemMetrics(SM_XVIRTUALSCREEN);
            let t = GetSystemMetrics(SM_YVIRTUALSCREEN);
            let w = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1) as u32;
            let h = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1) as u32;
            (l, t, w, h)
        }
    }

    pub fn list_monitors() -> Vec<MonitorInfo> {
        unsafe extern "system" fn enum_proc(
            hmon: HMONITOR,
            _hdc: HDC,
            _rect: *mut RECT,
            lparam: LPARAM,
        ) -> i32 {
            let out = &mut *(lparam as *mut Vec<(RECT, bool)>);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                rcMonitor: RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                },
                rcWork: RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                },
                dwFlags: 0,
            };
            if GetMonitorInfoW(hmon, &mut mi) != 0 {
                let is_primary = (mi.dwFlags & 1) != 0; // MONITORINFOF_PRIMARY
                out.push((mi.rcMonitor, is_primary));
            }
            1
        }

        let mut raw: Vec<(RECT, bool)> = Vec::new();
        unsafe {
            let _ = EnumDisplayMonitors(
                std::ptr::null_mut(),
                std::ptr::null(),
                Some(enum_proc),
                (&mut raw as *mut Vec<(RECT, bool)>) as LPARAM,
            );
        }
        if raw.is_empty() {
            let (w, h) = screen_dimensions();
            return vec![MonitorInfo {
                index: 0,
                name: "主显示器 1".to_string(),
                left: 0,
                top: 0,
                width: w,
                height: h,
                is_primary: true,
            }];
        }
        // Sort primary monitor first, then left-to-right
        raw.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.left.cmp(&b.0.left)));
        raw.into_iter()
            .enumerate()
            .map(|(idx, (rc, is_primary))| {
                let w = (rc.right - rc.left).max(1) as u32;
                let h = (rc.bottom - rc.top).max(1) as u32;
                MonitorInfo {
                    index: idx as u32,
                    name: if is_primary {
                        format!("主显示器 {}", idx + 1)
                    } else {
                        format!("显示器 {}", idx + 1)
                    },
                    left: rc.left,
                    top: rc.top,
                    width: w,
                    height: h,
                    is_primary,
                }
            })
            .collect()
    }

    pub fn set_active_monitor_rect(left: i32, top: i32, width: u32, height: u32) {
        ACTIVE_MON_LEFT.store(left, Ordering::Release);
        ACTIVE_MON_TOP.store(top, Ordering::Release);
        ACTIVE_MON_WIDTH.store(width as i32, Ordering::Release);
        ACTIVE_MON_HEIGHT.store(height as i32, Ordering::Release);
    }

    #[link(name = "user32")]
    extern "system" {
        fn LockWorkStation() -> i32;
    }

    pub fn lock_workstation() -> Result<(), String> {
        unsafe {
            if LockWorkStation() != 0 {
                Ok(())
            } else {
                Err("调用 LockWorkStation 锁屏失败".to_string())
            }
        }
    }

    /// Returns the primary monitor's usable desktop work area `(left, top, right, bottom)`
    /// in physical pixels (automatically excluding the Windows taskbar).
    #[allow(dead_code)]
    pub fn desktop_work_area() -> (i32, i32, i32, i32) {
        unsafe {
            let mut rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            if SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                &mut rc as *mut RECT as *mut core::ffi::c_void,
                0,
            ) != 0
                && rc.right > rc.left
                && rc.bottom > rc.top
            {
                return (rc.left, rc.top, rc.right, rc.bottom);
            }
            let (w, h) = screen_dimensions();
            (0, 0, w as i32, (h as i32 - 48).max(200))
        }
    }

    pub fn get_autostart_enabled() -> bool {
        unsafe {
            let subkey = to_wide_null(RUN_SUBKEY);
            let val_name = to_wide_null(RUN_VALUE_NAME);
            let mut hkey: HKEY = std::ptr::null_mut();
            if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
                return false;
            }
            let status = RegQueryValueExW(
                hkey,
                val_name.as_ptr(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
            let _ = RegCloseKey(hkey);
            status == 0
        }
    }

    pub fn set_autostart_enabled(enable: bool) -> Result<(), String> {
        unsafe {
            let subkey = to_wide_null(RUN_SUBKEY);
            let val_name = to_wide_null(RUN_VALUE_NAME);
            let mut hkey: HKEY = std::ptr::null_mut();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                KEY_SET_VALUE,
                &mut hkey,
            ) != 0
            {
                return Err("无法打开 Windows 注册表启动项".to_string());
            }

            let res = if enable {
                let exe_path = std::env::current_exe()
                    .map_err(|e| format!("获取程序路径失败: {e}"))?;
                let cmd = format!("\"{}\" --autostart", exe_path.display());
                let wide_cmd = to_wide_null(&cmd);
                let byte_len = (wide_cmd.len() * 2) as u32;
                let code = RegSetValueExW(
                    hkey,
                    val_name.as_ptr(),
                    0,
                    REG_SZ,
                    wide_cmd.as_ptr() as *const u8,
                    byte_len,
                );
                if code == 0 {
                    Ok(())
                } else {
                    Err(format!("写入注册表自启动失败 (code={code})"))
                }
            } else {
                let _ = RegDeleteValueW(hkey, val_name.as_ptr());
                Ok(())
            };

            let _ = RegCloseKey(hkey);
            res
        }
    }

    fn is_foreground_local_viewer() -> bool {
        unsafe {
            let hwnd: HWND = GetForegroundWindow();
            if hwnd.is_null() {
                return false;
            }
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid != GetCurrentProcessId() {
                return false;
            }
            let mut buf = [0u16; 128];
            let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            if len <= 0 {
                return false;
            }
            let title = String::from_utf16_lossy(&buf[..len as usize]);
            title.starts_with("远控视窗 - ")
        }
    }

    static INPUT_HOOKS_INIT: Once = Once::new();

    unsafe extern "system" fn mouse_ll_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 && lparam != 0 {
            let info = &*(lparam as *const MSLLHOOKSTRUCT);
            let is_injected = (info.flags & (LLMHF_INJECTED | LLMHF_LOWER_IL_INJECTED)) != 0
                || info.dwExtraInfo == RC_SYNTHETIC_EXTRA_INFO;
            if !is_injected && !is_foreground_local_viewer() {
                let msg = wparam as u32;
                let triggered = if msg == WM_MOUSEMOVE {
                    let prev_x = LAST_PHYS_MOUSE_X.swap(info.pt.x, Ordering::Relaxed);
                    let prev_y = LAST_PHYS_MOUSE_Y.swap(info.pt.y, Ordering::Relaxed);
                    if prev_x == i32::MIN || prev_y == i32::MIN {
                        false
                    } else {
                        (info.pt.x - prev_x).abs() >= 3 || (info.pt.y - prev_y).abs() >= 3
                    }
                } else {
                    matches!(
                        msg,
                        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_MOUSEWHEEL
                    )
                };
                if triggered {
                    LAST_LOCAL_ACTIVITY_MS.store(now_ms(), Ordering::Relaxed);
                }
            }
        }
        CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
    }

    unsafe extern "system" fn keyboard_ll_proc(
        code: i32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if code >= 0 && lparam != 0 {
            let info = &*(lparam as *const KBDLLHOOKSTRUCT);
            let is_injected = (info.flags & (LLKHF_INJECTED | LLKHF_LOWER_IL_INJECTED)) != 0
                || info.dwExtraInfo == RC_SYNTHETIC_EXTRA_INFO;
            if !is_injected {
                let msg = wparam as u32;
                let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
                let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
                let viewer_fg = is_foreground_local_viewer();
                let capture_active =
                    FULLSCREEN_WIN_CAPTURE_ENABLED.load(Ordering::Acquire) && viewer_fg;

                let (decision, handler_opt) = {
                    let mut st = win_intercept_state().lock().unwrap();
                    let decision = st
                        .tracker
                        .on_key_event(info.vkCode as u16, is_down, is_up, capture_active);
                    let h = if !decision.events.is_empty() {
                        st.handler.clone()
                    } else {
                        None
                    };
                    (decision, h)
                };

                if let Some(handler) = handler_opt {
                    for ev in decision.events {
                        handler(ev);
                    }
                }
                if decision.swallow {
                    return 1;
                }

                if !viewer_fg && is_down {
                    LAST_LOCAL_ACTIVITY_MS.store(now_ms(), Ordering::Relaxed);
                }
            }
        }
        CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
    }

    fn ensure_local_input_hooks_started() {
        INPUT_HOOKS_INIT.call_once(|| {
            std::thread::spawn(|| unsafe {
                let _h_mouse = SetWindowsHookExW(
                    WH_MOUSE_LL,
                    Some(mouse_ll_proc),
                    std::ptr::null_mut(),
                    0,
                );
                let _h_kbd = SetWindowsHookExW(
                    WH_KEYBOARD_LL,
                    Some(keyboard_ll_proc),
                    std::ptr::null_mut(),
                    0,
                );
                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            });
        });
    }

    /// Checks whether genuine local physical mouse/keyboard input occurred within `hold_ms`.
    /// Uses WH_MOUSE_LL / WH_KEYBOARD_LL with LLMHF_INJECTED / LLKHF_INJECTED & dwExtraInfo filtering
    /// so synthetic remote-control SendInput events NEVER trigger false local-priority lockouts.
    pub fn poll_local_user_activity(hold_ms: u64) -> bool {
        ensure_local_input_hooks_started();
        let last_ms = LAST_LOCAL_ACTIVITY_MS.load(Ordering::Relaxed);
        last_ms > 0 && now_ms().saturating_sub(last_ms) < hold_ms
    }

    pub fn set_fullscreen_win_key_handler<F>(handler: F)
    where
        F: Fn(FullscreenSystemEvent) + Send + Sync + 'static,
    {
        let mut st = win_intercept_state().lock().unwrap();
        st.handler = Some(Arc::new(handler));
    }

    pub fn release_intercepted_win_keys() {
        let (released, handler_opt) = {
            let mut st = win_intercept_state().lock().unwrap();
            let released = st.tracker.release_all_remote();
            let h = if released.is_empty() {
                None
            } else {
                st.handler.clone()
            };
            (released, h)
        };
        if let Some(handler) = handler_opt {
            for vk in released {
                handler(FullscreenSystemEvent::Key {
                    vk_code: vk,
                    pressed: false,
                });
            }
        }
    }

    pub fn set_fullscreen_win_key_capture(enabled: bool) {
        let prev = FULLSCREEN_WIN_CAPTURE_ENABLED.swap(enabled, Ordering::AcqRel);
        if enabled {
            ensure_local_input_hooks_started();
        } else if prev {
            release_intercepted_win_keys();
        }
    }

    pub fn apply_pointer_move_direct(norm_x: f32, norm_y: f32) {
        let clamped_x = norm_x.clamp(0.0, 1.0);
        let clamped_y = norm_y.clamp(0.0, 1.0);

        let mon_w = ACTIVE_MON_WIDTH.load(Ordering::Acquire);
        let mon_h = ACTIVE_MON_HEIGHT.load(Ordering::Acquire);
        let (abs_x, abs_y, flags) = if mon_w > 0 && mon_h > 0 {
            let mon_l = ACTIVE_MON_LEFT.load(Ordering::Acquire);
            let mon_t = ACTIVE_MON_TOP.load(Ordering::Acquire);
            let (vl, vt, vw, vh) = virtual_screen_rect();
            let target_px = mon_l as f64 + (clamped_x as f64) * (mon_w.saturating_sub(1) as f64);
            let target_py = mon_t as f64 + (clamped_y as f64) * (mon_h.saturating_sub(1) as f64);
            let vnx = ((target_px - vl as f64) / (vw.saturating_sub(1).max(1) as f64)).clamp(0.0, 1.0);
            let vny = ((target_py - vt as f64) / (vh.saturating_sub(1).max(1) as f64)).clamp(0.0, 1.0);
            (
                (vnx * 65535.0).round() as i32,
                (vny * 65535.0).round() as i32,
                MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
            )
        } else {
            (
                (clamped_x * 65535.0).round() as i32,
                (clamped_y * 65535.0).round() as i32,
                MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE,
            )
        };

        unsafe {
            let input = INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dx: abs_x,
                        dy: abs_y,
                        mouseData: 0,
                        dwFlags: flags,
                        time: 0,
                        dwExtraInfo: RC_SYNTHETIC_EXTRA_INFO,
                    },
                },
            };
            let _ = SendInput(1, &input, std::mem::size_of::<INPUT>() as i32);
        }
    }

    pub fn apply_pointer_button_direct(norm_x: f32, norm_y: f32, button: u8, pressed: bool) {
        apply_pointer_move_direct(norm_x, norm_y);
        let flag = match (button, pressed) {
            (0, true) => MOUSEEVENTF_LEFTDOWN,
            (0, false) => MOUSEEVENTF_LEFTUP,
            (1, true) => MOUSEEVENTF_RIGHTDOWN,
            (1, false) => MOUSEEVENTF_RIGHTUP,
            (2, true) => MOUSEEVENTF_MIDDLEDOWN,
            (2, false) => MOUSEEVENTF_MIDDLEUP,
            _ => return,
        };
        unsafe {
            let input = INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dx: 0,
                        dy: 0,
                        mouseData: 0,
                        dwFlags: flag,
                        time: 0,
                        dwExtraInfo: RC_SYNTHETIC_EXTRA_INFO,
                    },
                },
            };
            let _ = SendInput(1, &input, std::mem::size_of::<INPUT>() as i32);
        }
    }

    pub fn apply_pointer_wheel_direct(delta_y: i32) {
        unsafe {
            let input = INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dx: 0,
                        dy: 0,
                        mouseData: delta_y as u32,
                        dwFlags: MOUSEEVENTF_WHEEL,
                        time: 0,
                        dwExtraInfo: RC_SYNTHETIC_EXTRA_INFO,
                    },
                },
            };
            let _ = SendInput(1, &input, std::mem::size_of::<INPUT>() as i32);
        }
    }

    fn is_extended_vk(vk_code: u16) -> bool {
        matches!(
            vk_code,
            0x21..=0x28 // PageUp, PageDown, End, Home, Left, Up, Right, Down
                | 0x2D  // Insert
                | 0x2E  // Delete
                | 0x5B  // LWin
                | 0x5C  // RWin
                | 0x5D  // Apps
                | 0xA3  // RControl
                | 0xA5  // RMenu
                | 0x6F  // Divide
        )
    }

    pub fn apply_key_action_direct(vk_code: u16, pressed: bool) {
        if vk_code == 0 {
            return;
        }
        unsafe {
            let scan = MapVirtualKeyW(vk_code as u32, MAPVK_VK_TO_VSC) as u16;
            let mut flags = if pressed { 0 } else { KEYEVENTF_KEYUP };
            if is_extended_vk(vk_code) {
                flags |= KEYEVENTF_EXTENDEDKEY;
            }
            let input = INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: vk_code,
                        wScan: scan,
                        dwFlags: flags,
                        time: 0,
                        dwExtraInfo: RC_SYNTHETIC_EXTRA_INFO,
                    },
                },
            };
            let _ = SendInput(1, &input, std::mem::size_of::<INPUT>() as i32);
        }
    }

    pub fn apply_text_input_direct(text: &str) {
        if text.is_empty() {
            return;
        }
        let mut inputs: Vec<INPUT> = Vec::with_capacity(text.len() * 2);
        for unit in text.encode_utf16() {
            inputs.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: 0,
                        wScan: unit,
                        dwFlags: KEYEVENTF_UNICODE,
                        time: 0,
                        dwExtraInfo: RC_SYNTHETIC_EXTRA_INFO,
                    },
                },
            });
            inputs.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: 0,
                        wScan: unit,
                        dwFlags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
                        time: 0,
                        dwExtraInfo: RC_SYNTHETIC_EXTRA_INFO,
                    },
                },
            });
        }
        if !inputs.is_empty() {
            unsafe {
                let _ = SendInput(
                    inputs.len() as u32,
                    inputs.as_ptr(),
                    std::mem::size_of::<INPUT>() as i32,
                );
            }
        }
    }

    pub fn capture_screen_rgb_direct(max_width: u32) -> Result<(u32, u32, Vec<u8>), String> {
        let (src_w, src_h) = screen_dimensions();
        capture_screen_rgb_rect_direct(0, 0, src_w, src_h, max_width, true)
    }

    pub fn capture_screen_rgb_rect_direct(
        src_left: i32,
        src_top: i32,
        src_w: u32,
        src_h: u32,
        max_width: u32,
        show_cursor_dot: bool,
    ) -> Result<(u32, u32, Vec<u8>), String> {
        let src_w = src_w.max(1);
        let src_h = src_h.max(1);
        unsafe {
            let hdc_screen = GetDC(std::ptr::null_mut());
            if hdc_screen.is_null() {
                return Err("获取屏幕 DC 失败".to_string());
            }
            let hdc_mem = CreateCompatibleDC(hdc_screen);
            if hdc_mem.is_null() {
                let _ = ReleaseDC(std::ptr::null_mut(), hdc_screen);
                return Err("创建内存 DC 失败".to_string());
            }

            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: src_w as i32,
                    biHeight: -(src_h as i32), // top-down DIB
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

            let mut bits_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
            let hbm = CreateDIBSection(
                hdc_mem,
                &bmi,
                DIB_RGB_COLORS,
                &mut bits_ptr,
                std::ptr::null_mut(),
                0,
            );
            if hbm.is_null() || bits_ptr.is_null() {
                let _ = DeleteDC(hdc_mem);
                let _ = ReleaseDC(std::ptr::null_mut(), hdc_screen);
                return Err("创建位图缓冲失败".to_string());
            }

            let old_obj = SelectObject(hdc_mem, hbm);
            let ok = BitBlt(
                hdc_mem,
                0,
                0,
                src_w as i32,
                src_h as i32,
                hdc_screen,
                src_left,
                src_top,
                SRCCOPY | CAPTUREBLT,
            );

            let mut cursor_pt = POINT { x: -1, y: -1 };
            let _ = GetCursorPos(&mut cursor_pt);
            let _ = GetWindowRect(GetForegroundWindow(), &mut RECT { left: 0, top: 0, right: 0, bottom: 0 });

            let res = if ok != 0 {
                let byte_len = (src_w as usize) * (src_h as usize) * 4;
                let bgra = std::slice::from_raw_parts(bits_ptr as *const u8, byte_len);

                let (dst_w, dst_h) = if src_w > max_width && max_width > 0 {
                    let ratio = max_width as f64 / src_w as f64;
                    let h = ((src_h as f64) * ratio).round().max(1.0) as u32;
                    (max_width, h)
                } else {
                    (src_w, src_h)
                };

                let mut rgb = vec![0u8; (dst_w as usize) * (dst_h as usize) * 3];
                if dst_w == src_w && dst_h == src_h {
                    for (i, px) in bgra.chunks_exact(4).enumerate() {
                        let o = i * 3;
                        rgb[o] = px[2];
                        rgb[o + 1] = px[1];
                        rgb[o + 2] = px[0];
                    }
                } else {
                    for y in 0..dst_h {
                        let sy = ((y as u64 * src_h as u64) / dst_h as u64) as usize;
                        let src_row = sy * (src_w as usize) * 4;
                        let dst_row = (y as usize) * (dst_w as usize) * 3;
                        for x in 0..dst_w {
                            let sx = ((x as u64 * src_w as u64) / dst_w as u64) as usize;
                            let s_idx = src_row + sx * 4;
                            let d_idx = dst_row + (x as usize) * 3;
                            rgb[d_idx] = bgra[s_idx + 2];
                            rgb[d_idx + 1] = bgra[s_idx + 1];
                            rgb[d_idx + 2] = bgra[s_idx];
                        }
                    }
                }

                // Draw remote cursor dot only when enabled (hidden on mobile trackpad mode to avoid dual cursors)
                if show_cursor_dot {
                    let rel_x = cursor_pt.x - src_left;
                    let rel_y = cursor_pt.y - src_top;
                    if rel_x >= 0
                        && rel_y >= 0
                        && (rel_x as u32) < src_w
                        && (rel_y as u32) < src_h
                    {
                        let cx = ((rel_x as u64 * dst_w as u64) / src_w.max(1) as u64) as i32;
                        let cy = ((rel_y as u64 * dst_h as u64) / src_h.max(1) as u64) as i32;
                        draw_cursor_dot_rgb(&mut rgb, dst_w, dst_h, cx, cy);
                    }
                }

                Ok((dst_w, dst_h, rgb))
            } else {
                Err("屏幕图像采样失败".to_string())
            };

            let _ = SelectObject(hdc_mem, old_obj);
            let _ = DeleteObject(hbm);
            let _ = DeleteDC(hdc_mem);
            let _ = ReleaseDC(std::ptr::null_mut(), hdc_screen);
            res
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn init_dpi_awareness() {}
    pub fn screen_dimensions() -> (u32, u32) {
        (1920, 1080)
    }
    pub fn virtual_screen_rect() -> (i32, i32, u32, u32) {
        (0, 0, 1920, 1080)
    }
    pub fn list_monitors() -> Vec<MonitorInfo> {
        vec![MonitorInfo {
            index: 0,
            name: "主显示器 1".to_string(),
            left: 0,
            top: 0,
            width: 1920,
            height: 1080,
            is_primary: true,
        }]
    }
    pub fn set_active_monitor_rect(_left: i32, _top: i32, _width: u32, _height: u32) {}
    pub fn desktop_work_area() -> (i32, i32, i32, i32) {
        (0, 0, 1920, 1032)
    }
    pub fn get_autostart_enabled() -> bool {
        false
    }
    pub fn set_autostart_enabled(_enable: bool) -> Result<(), String> {
        Err("当前仅支持 Windows 10+ 注册表开机启动".to_string())
    }
    pub fn poll_local_user_activity(_hold_ms: u64) -> bool {
        false
    }
    pub fn set_fullscreen_win_key_handler<F>(_handler: F)
    where
        F: Fn(FullscreenSystemEvent) + Send + Sync + 'static,
    {
    }
    pub fn release_intercepted_win_keys() {}
    pub fn set_fullscreen_win_key_capture(_enabled: bool) {}
    pub fn apply_pointer_move_direct(_norm_x: f32, _norm_y: f32) {}
    pub fn apply_pointer_button_direct(_norm_x: f32, _norm_y: f32, _button: u8, _pressed: bool) {}
    pub fn apply_pointer_wheel_direct(_delta_y: i32) {}
    pub fn apply_key_action_direct(_vk_code: u16, _pressed: bool) {}
    pub fn apply_text_input_direct(_text: &str) {}
    pub fn capture_screen_rgb_direct(_max_width: u32) -> Result<(u32, u32, Vec<u8>), String> {
        Err("当前仅实现 Windows 桌面采集".to_string())
    }
    pub fn capture_screen_rgb_rect_direct(
        _src_left: i32,
        _src_top: i32,
        _src_w: u32,
        _src_h: u32,
        _max_width: u32,
        _show_cursor_dot: bool,
    ) -> Result<(u32, u32, Vec<u8>), String> {
        Err("当前仅实现 Windows 桌面采集".to_string())
    }
    pub fn lock_workstation() -> Result<(), String> {
        Ok(())
    }
}

pub use imp::{
    apply_key_action_direct, apply_pointer_button_direct, apply_pointer_move_direct,
    apply_pointer_wheel_direct, apply_text_input_direct, capture_screen_rgb_direct,
    capture_screen_rgb_rect_direct, get_autostart_enabled, init_dpi_awareness, list_monitors,
    lock_workstation, poll_local_user_activity, release_intercepted_win_keys, screen_dimensions,
    set_active_monitor_rect, set_autostart_enabled, set_fullscreen_win_key_capture,
    set_fullscreen_win_key_handler, virtual_screen_rect,
};

/// Captures the active desktop (delegating to the LocalSystem Winlogon agent when running,
/// and falling back seamlessly to direct GDI capture in portable mode).
pub fn capture_screen_rgb(max_width: u32) -> Result<(u32, u32, Vec<u8>), String> {
    if let Some(res) = crate::service_win::try_capture_screen_rgb(max_width) {
        return res;
    }
    capture_screen_rgb_direct(max_width)
}

pub fn apply_pointer_move(norm_x: f32, norm_y: f32) {
    if !crate::service_win::try_pointer_move(norm_x, norm_y) {
        apply_pointer_move_direct(norm_x, norm_y);
    }
}

pub fn apply_pointer_button(norm_x: f32, norm_y: f32, button: u8, pressed: bool) {
    if !crate::service_win::try_pointer_button(norm_x, norm_y, button, pressed) {
        apply_pointer_button_direct(norm_x, norm_y, button, pressed);
    }
}

pub fn apply_pointer_wheel(delta_y: i32) {
    if !crate::service_win::try_pointer_wheel(delta_y) {
        apply_pointer_wheel_direct(delta_y);
    }
}

pub fn apply_key_action(vk_code: u16, pressed: bool) {
    if !crate::service_win::try_key_action(vk_code, pressed) {
        apply_key_action_direct(vk_code, pressed);
    }
}

pub fn apply_text_input(text: &str) {
    if !crate::service_win::try_text_input(text) {
        apply_text_input_direct(text);
    }
}

pub fn trigger_ctrl_alt_del() -> Result<(), String> {
    crate::service_win::try_send_sas()
}

const TILE_SIZE: u32 = 128;

pub struct FrameCapturePipeline {
    prev_w: u32,
    prev_h: u32,
    prev_tile_hashes: Vec<u64>,
    unchanged_streak: u32,
    monitor_index: i32,
    show_cursor_dot: bool,
    prefer_h264: bool,
    quality_penalty: u8,
    dxgi: Option<DxgiMonitorCapturer>,
    dxgi_cooldown_ticks: u8,
    active_backend: &'static str,
}

impl FrameCapturePipeline {
    pub fn new() -> Self {
        Self {
            prev_w: 0,
            prev_h: 0,
            prev_tile_hashes: Vec::new(),
            unchanged_streak: 0,
            monitor_index: 0,
            show_cursor_dot: true,
            prefer_h264: false,
            quality_penalty: 0,
            dxgi: None,
            dxgi_cooldown_ticks: 0,
            active_backend: "DXGI",
        }
    }

    pub fn set_monitor(&mut self, monitor_index: i32) {
        if self.monitor_index != monitor_index {
            self.monitor_index = monitor_index;
            self.dxgi = None;
            self.dxgi_cooldown_ticks = 0;
            self.prev_tile_hashes.clear();
        }
    }

    pub fn set_cursor_overlay(&mut self, show_dot: bool) {
        self.show_cursor_dot = show_dot;
    }

    pub fn set_prefer_h264(&mut self, prefer: bool) {
        self.prefer_h264 = prefer;
    }

    pub fn set_quality_penalty(&mut self, penalty: u8) {
        self.quality_penalty = penalty.min(25);
    }

    pub fn backend_info(&self) -> (&'static str, &'static str) {
        (self.active_backend, "Tile-JPEG")
    }

    fn hash_tile(rgb: &[u8], frame_w: u32, x0: u32, y0: u32, tw: u32, th: u32) -> u64 {
        let mut hasher = DefaultHasher::new();
        let stride = (frame_w as usize) * 3;
        let row_len = (tw as usize) * 3;
        for dy in 0..th {
            let row = ((y0 + dy) as usize) * stride + (x0 as usize) * 3;
            rgb[row..row + row_len].hash(&mut hasher);
        }
        hasher.finish()
    }

    fn encode_rgb_rect_jpeg(
        rgb: &[u8],
        frame_w: u32,
        x0: u32,
        y0: u32,
        rw: u32,
        rh: u32,
        quality: u8,
        scratch: &mut Vec<u8>,
    ) -> Result<Vec<u8>, String> {
        let row_bytes = (rw as usize) * 3;
        let frame_stride = (frame_w as usize) * 3;
        scratch.clear();
        scratch.reserve(row_bytes * (rh as usize));
        for dy in 0..rh {
            let src_start = ((y0 + dy) as usize) * frame_stride + (x0 as usize) * 3;
            scratch.extend_from_slice(&rgb[src_start..src_start + row_bytes]);
        }
        let mut jpeg_buf = Vec::with_capacity(8 * 1024);
        let encoder = JpegEncoder::new_with_quality(&mut jpeg_buf, quality);
        encoder
            .write_image(scratch, rw, rh, ColorType::Rgb8.into())
            .map_err(|e| format!("图块 JPEG 编码失败: {e}"))?;
        Ok(jpeg_buf)
    }

    /// Captures the screen (DXGI Desktop Duplication first for single-monitor low-CPU capture,
    /// with seamless fallback to multi-monitor GDI / Winlogon agent) and emits either a full keyframe
    /// (`CapturedFrame::Full`) or compact row-merged dirty tiles (`CapturedFrame::Tiles`).
    pub fn capture_frame(
        &mut self,
        preset: ImageQualityPreset,
        force_keyframe: bool,
    ) -> Result<Option<CapturedFrame>, String> {
        let max_w = preset.max_width();
        let eff_quality = preset.jpeg_quality().saturating_sub(self.quality_penalty).max(38);

        // 1. Try DXGI Desktop Duplication for single-monitor capture (fast GPU staging, 0 CPU when idle)
        if self.monitor_index >= 0 && self.dxgi_cooldown_ticks == 0 {
            let monitors = list_monitors();
            if let Some(mon) = monitors
                .iter()
                .find(|m| m.index as i32 == self.monitor_index)
                .or_else(|| monitors.first())
            {
                let need_new = self
                    .dxgi
                    .as_ref()
                    .map(|d| !d.matches_rect(mon.left, mon.top, mon.width, mon.height))
                    .unwrap_or(true);
                if need_new {
                    match DxgiMonitorCapturer::new_for_rect(mon.left, mon.top, mon.width, mon.height) {
                        Ok(cap) => {
                            self.dxgi = Some(cap);
                        }
                        Err(_) => {
                            self.dxgi = None;
                            self.dxgi_cooldown_ticks = 60;
                        }
                    }
                }
                if let Some(cap) = self.dxgi.as_mut() {
                    let timeout = if force_keyframe { 16 } else { 0 };
                    match cap.capture_rgb(max_w, self.show_cursor_dot, timeout) {
                        Ok(DxgiCaptureOutcome::Frame { width, height, rgb }) => {
                            self.active_backend = "DXGI";
                            return self.encode_rgb_frame(width, height, &rgb, eff_quality, force_keyframe);
                        }
                        Ok(DxgiCaptureOutcome::Unchanged) => {
                            self.active_backend = "DXGI";
                            if !force_keyframe {
                                return Ok(None);
                            }
                            // Force keyframe requested while DXGI had no new desktop dirty frame:
                            // fall through once to GDI to grab an immediate keyframe.
                        }
                        Err(_) => {
                            self.dxgi = None;
                            self.dxgi_cooldown_ticks = 45;
                        }
                    }
                }
            }
        } else if self.dxgi_cooldown_ticks > 0 {
            self.dxgi_cooldown_ticks = self.dxgi_cooldown_ticks.saturating_sub(1);
        }

        // 2. Fallback: Multi-monitor / combined virtual desktop GDI (or Winlogon agent for primary)
        self.active_backend = "GDI";
        let (w, h, rgb) = if self.monitor_index < 0 {
            let (vl, vt, vw, vh) = virtual_screen_rect();
            capture_screen_rgb_rect_direct(vl, vt, vw, vh, max_w, self.show_cursor_dot)?
        } else if self.monitor_index > 0 {
            let monitors = list_monitors();
            if let Some(mon) = monitors.iter().find(|m| m.index as i32 == self.monitor_index) {
                capture_screen_rgb_rect_direct(
                    mon.left,
                    mon.top,
                    mon.width,
                    mon.height,
                    max_w,
                    self.show_cursor_dot,
                )?
            } else {
                capture_screen_rgb(max_w)?
            }
        } else if !self.show_cursor_dot {
            let (sw, sh) = screen_dimensions();
            capture_screen_rgb_rect_direct(0, 0, sw, sh, max_w, false)?
        } else {
            capture_screen_rgb(max_w)?
        };
        self.encode_rgb_frame(w, h, &rgb, eff_quality, force_keyframe)
    }

    pub fn encode_rgb_frame(
        &mut self,
        w: u32,
        h: u32,
        rgb: &[u8],
        quality: u8,
        force_keyframe: bool,
    ) -> Result<Option<CapturedFrame>, String> {
        let cols = (w + TILE_SIZE - 1) / TILE_SIZE;
        let rows = (h + TILE_SIZE - 1) / TILE_SIZE;
        let total_tiles = (cols * rows) as usize;

        let mut cur_hashes = Vec::with_capacity(total_tiles);
        for ty in 0..rows {
            let y0 = ty * TILE_SIZE;
            let th = (h - y0).min(TILE_SIZE);
            for tx in 0..cols {
                let x0 = tx * TILE_SIZE;
                let tw = (w - x0).min(TILE_SIZE);
                cur_hashes.push(Self::hash_tile(rgb, w, x0, y0, tw, th));
            }
        }

        let need_full = force_keyframe
            || w != self.prev_w
            || h != self.prev_h
            || self.prev_tile_hashes.len() != total_tiles;

        if !need_full {
            let mut dirty_count = 0usize;
            for i in 0..total_tiles {
                if cur_hashes[i] != self.prev_tile_hashes[i] {
                    dirty_count += 1;
                }
            }
            if dirty_count == 0 {
                if self.unchanged_streak < 25 {
                    self.unchanged_streak += 1;
                    return Ok(None);
                }
                self.unchanged_streak = 0;
                return Ok(None);
            }

            // If < 55% of tiles changed, send compact row-merged dirty tiles (huge bandwidth savings)
            if dirty_count * 100 < total_tiles * 55 {
                let mut tiles = Vec::new();
                let mut scratch = Vec::new();
                for ty in 0..rows {
                    let y0 = ty * TILE_SIZE;
                    let th = (h - y0).min(TILE_SIZE);
                    let mut tx = 0u32;
                    while tx < cols {
                        let idx = (ty * cols + tx) as usize;
                        if cur_hashes[idx] == self.prev_tile_hashes[idx] {
                            tx += 1;
                            continue;
                        }
                        let run_start = tx;
                        while tx < cols && cur_hashes[(ty * cols + tx) as usize] != self.prev_tile_hashes[(ty * cols + tx) as usize] {
                            tx += 1;
                        }
                        let x0 = run_start * TILE_SIZE;
                        let x1 = (tx * TILE_SIZE).min(w);
                        let rw = x1 - x0;
                        let jpeg_bytes = Self::encode_rgb_rect_jpeg(
                            rgb,
                            w,
                            x0,
                            y0,
                            rw,
                            th,
                            quality,
                            &mut scratch,
                        )?;
                        tiles.push(VideoTile {
                            x: x0 as u16,
                            y: y0 as u16,
                            w: rw as u16,
                            h: th as u16,
                            jpeg_bytes,
                        });
                    }
                }
                self.prev_tile_hashes = cur_hashes;
                self.unchanged_streak = 0;
                return Ok(Some(CapturedFrame::Tiles {
                    frame_width: w,
                    frame_height: h,
                    tiles,
                }));
            }
        }

        // Full keyframe
        self.prev_w = w;
        self.prev_h = h;
        self.prev_tile_hashes = cur_hashes;
        self.unchanged_streak = 0;

        let mut jpeg_buf = Vec::with_capacity(64 * 1024);
        let encoder = JpegEncoder::new_with_quality(&mut jpeg_buf, quality);
        encoder
            .write_image(rgb, w, h, ColorType::Rgb8.into())
            .map_err(|e| format!("JPEG 编码失败: {e}"))?;

        Ok(Some(CapturedFrame::Full {
            width: w,
            height: h,
            jpeg_bytes: jpeg_buf,
        }))
    }
}

pub fn egui_key_to_win_vk(key: Key) -> Option<u16> {
    let vk = match key {
        Key::Backspace => 0x08,
        Key::Tab => 0x09,
        Key::Enter => 0x0D,
        Key::Escape => 0x1B,
        Key::Space => 0x20,
        Key::PageUp => 0x21,
        Key::PageDown => 0x22,
        Key::End => 0x23,
        Key::Home => 0x24,
        Key::ArrowLeft => 0x25,
        Key::ArrowUp => 0x26,
        Key::ArrowRight => 0x27,
        Key::ArrowDown => 0x28,
        Key::Insert => 0x2D,
        Key::Delete => 0x2E,
        Key::Num0 => 0x30,
        Key::Num1 => 0x31,
        Key::Num2 => 0x32,
        Key::Num3 => 0x33,
        Key::Num4 => 0x34,
        Key::Num5 => 0x35,
        Key::Num6 => 0x36,
        Key::Num7 => 0x37,
        Key::Num8 => 0x38,
        Key::Num9 => 0x39,
        Key::A => 0x41,
        Key::B => 0x42,
        Key::C => 0x43,
        Key::D => 0x44,
        Key::E => 0x45,
        Key::F => 0x46,
        Key::G => 0x47,
        Key::H => 0x48,
        Key::I => 0x49,
        Key::J => 0x4A,
        Key::K => 0x4B,
        Key::L => 0x4C,
        Key::M => 0x4D,
        Key::N => 0x4E,
        Key::O => 0x4F,
        Key::P => 0x50,
        Key::Q => 0x51,
        Key::R => 0x52,
        Key::S => 0x53,
        Key::T => 0x54,
        Key::U => 0x55,
        Key::V => 0x56,
        Key::W => 0x57,
        Key::X => 0x58,
        Key::Y => 0x59,
        Key::Z => 0x5A,
        Key::F1 => 0x70,
        Key::F2 => 0x71,
        Key::F3 => 0x72,
        Key::F4 => 0x73,
        Key::F5 => 0x74,
        Key::F6 => 0x75,
        Key::F7 => 0x76,
        Key::F8 => 0x77,
        Key::F9 => 0x78,
        Key::F10 => 0x79,
        Key::F11 => 0x7A,
        Key::F12 => 0x7B,
        Key::Minus => 0xBD,
        Key::Equals | Key::Plus => 0xBB,
        Key::OpenBracket => 0xDB,
        Key::CloseBracket => 0xDD,
        Key::Backslash | Key::Pipe => 0xDC,
        Key::Semicolon | Key::Colon => 0xBA,
        Key::Quote => 0xDE,
        Key::Comma => 0xBC,
        Key::Period => 0xBE,
        Key::Slash | Key::Questionmark => 0xBF,
        Key::Backtick => 0xC0,
        _ => return None,
    };
    Some(vk)
}

/// 从 Windows Shell 获取原生文件/文件夹/盘符小图标（16x16 RGBA8），
/// 支持按扩展名虚拟查询（无需文件存在于本机，远程被控端文件也能显示原生图标）。
#[cfg(windows)]
pub fn load_windows_shell_icon_rgba(
    is_drive: bool,
    is_dir: bool,
    ext_with_dot: &str,
) -> Option<(usize, usize, Vec<u8>)> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DestroyIcon, DrawIconEx, DI_NORMAL, HICON,
    };

    #[repr(C)]
    #[allow(non_snake_case)]
    struct ShFileInfoW {
        hIcon: HICON,
        iIcon: i32,
        dwAttributes: u32,
        szDisplayName: [u16; 260],
        szTypeName: [u16; 80],
    }

    #[link(name = "shell32")]
    extern "system" {
        fn SHGetFileInfoW(
            psz_path: *const u16,
            dw_file_attributes: u32,
            psfi: *mut ShFileInfoW,
            cb_file_info: u32,
            u_flags: u32,
        ) -> usize;
    }

    const SHGFI_ICON: u32 = 0x0000_0100;
    const SHGFI_SMALLICON: u32 = 0x0000_0001;
    const SHGFI_USEFILEATTRIBUTES: u32 = 0x0000_0010;
    const FILE_ATTRIBUTE_DIRECTORY_CONST: u32 = 0x0000_0010;
    const FILE_ATTRIBUTE_NORMAL_CONST: u32 = 0x0000_0080;
    const ICON_SIZE: i32 = 16;

    let (query_str, file_attrs, flags) = if is_drive {
        (
            "C:\\".to_string(),
            FILE_ATTRIBUTE_DIRECTORY_CONST,
            SHGFI_ICON | SHGFI_SMALLICON,
        )
    } else if is_dir {
        (
            "folder".to_string(),
            FILE_ATTRIBUTE_DIRECTORY_CONST,
            SHGFI_ICON | SHGFI_SMALLICON | SHGFI_USEFILEATTRIBUTES,
        )
    } else {
        let name = if ext_with_dot.is_empty() {
            "file".to_string()
        } else {
            format!("file{ext_with_dot}")
        };
        (
            name,
            FILE_ATTRIBUTE_NORMAL_CONST,
            SHGFI_ICON | SHGFI_SMALLICON | SHGFI_USEFILEATTRIBUTES,
        )
    };

    let wide: Vec<u16> = OsStr::new(&query_str)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let mut sfi: ShFileInfoW = std::mem::zeroed();
        let ret = SHGetFileInfoW(
            wide.as_ptr(),
            file_attrs,
            &mut sfi,
            std::mem::size_of::<ShFileInfoW>() as u32,
            flags,
        );
        if ret == 0 || sfi.hIcon.is_null() {
            return None;
        }

        let hdc = CreateCompatibleDC(std::ptr::null_mut());
        if hdc.is_null() {
            DestroyIcon(sfi.hIcon);
            return None;
        }

        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = ICON_SIZE;
        bmi.bmiHeader.biHeight = -ICON_SIZE; // top-down DIB
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;

        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let hbm = CreateDIBSection(
            hdc,
            &bmi,
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        );
        if hbm.is_null() || bits.is_null() {
            DeleteDC(hdc);
            DestroyIcon(sfi.hIcon);
            return None;
        }

        let pixel_count = (ICON_SIZE * ICON_SIZE) as usize;
        std::ptr::write_bytes(bits as *mut u8, 0, pixel_count * 4);
        let old_obj = SelectObject(hdc, hbm as _);
        let drawn = DrawIconEx(
            hdc,
            0,
            0,
            sfi.hIcon,
            ICON_SIZE,
            ICON_SIZE,
            0,
            std::ptr::null_mut(),
            DI_NORMAL,
        );

        let bgra = std::slice::from_raw_parts(bits as *const u8, pixel_count * 4);
        let mut rgba = vec![0u8; pixel_count * 4];
        let mut any_alpha = false;
        for i in 0..pixel_count {
            let b = bgra[i * 4];
            let g = bgra[i * 4 + 1];
            let r = bgra[i * 4 + 2];
            let a = bgra[i * 4 + 3];
            if a > 0 {
                any_alpha = true;
            }
            rgba[i * 4] = r;
            rgba[i * 4 + 1] = g;
            rgba[i * 4 + 2] = b;
            rgba[i * 4 + 3] = a;
        }
        if !any_alpha {
            for i in 0..pixel_count {
                if rgba[i * 4] != 0 || rgba[i * 4 + 1] != 0 || rgba[i * 4 + 2] != 0 {
                    rgba[i * 4 + 3] = 255;
                }
            }
        }

        SelectObject(hdc, old_obj);
        DeleteObject(hbm as _);
        DeleteDC(hdc);
        DestroyIcon(sfi.hIcon);

        if drawn == 0 {
            return None;
        }
        Some((ICON_SIZE as usize, ICON_SIZE as usize, rgba))
    }
}

#[cfg(not(windows))]
pub fn load_windows_shell_icon_rgba(
    _is_drive: bool,
    _is_dir: bool,
    _ext_with_dot: &str,
) -> Option<(usize, usize, Vec<u8>)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_pipeline_full_and_tiles_work() {
        let mut pipe = FrameCapturePipeline::new();
        let (w, h) = (512u32, 256u32);
        let mut rgb = vec![40u8; (w * h * 3) as usize];

        // 1. First frame must be Full
        let f1 = pipe.encode_rgb_frame(w, h, &rgb, 75, true).unwrap();
        assert!(matches!(f1, Some(CapturedFrame::Full { width: 512, height: 256, .. })));

        // 2. Identical frame must return None (0 bandwidth)
        let f2 = pipe.encode_rgb_frame(w, h, &rgb, 75, false).unwrap();
        assert!(f2.is_none());

        // 3. Modify 2 adjacent horizontal tiles (0,0) and (128,0) -> row-merged into 1 tile 256x128
        rgb[(10 * w as usize + 10) * 3] = 250;
        rgb[(10 * w as usize + 140) * 3 + 1] = 250;
        match pipe.encode_rgb_frame(w, h, &rgb, 75, false).unwrap() {
            Some(CapturedFrame::Tiles { frame_width: 512, frame_height: 256, tiles }) => {
                assert_eq!(tiles.len(), 1);
                assert_eq!((tiles[0].x, tiles[0].y, tiles[0].w, tiles[0].h), (0, 0, 256, 128));
                assert!(!tiles[0].jpeg_bytes.is_empty());
            }
            other => panic!("expected merged Tiles, got {:?}", other.is_some()),
        }
    }

    #[test]
    fn win_key_intercept_tracker_handles_combos_and_focus_loss() {
        let mut tracker = WinKeyInterceptTracker::default();

        // 1. Windowed mode (capture_active = false): Win passes through to local OS
        assert_eq!(
            tracker.on_key_event(VK_LWIN, true, false, false),
            WinKeyDecision {
                swallow: false,
                events: vec![]
            }
        );

        // 2. Fullscreen mode: Win+Shift+S intercepted in order; repeat Win does not re-emit down
        assert_eq!(
            tracker.on_key_event(VK_LWIN, true, false, true),
            WinKeyDecision {
                swallow: true,
                events: vec![FullscreenSystemEvent::Key {
                    vk_code: VK_LWIN,
                    pressed: true
                }]
            }
        );
        assert_eq!(
            tracker.on_key_event(VK_LWIN, true, false, true),
            WinKeyDecision {
                swallow: true,
                events: vec![]
            }
        );
        assert_eq!(
            tracker.on_key_event(0xA0, true, false, true), // LShift
            WinKeyDecision {
                swallow: true,
                events: vec![FullscreenSystemEvent::Key {
                    vk_code: 0xA0,
                    pressed: true
                }]
            }
        );
        assert_eq!(
            tracker.on_key_event(0x53, true, false, true), // S
            WinKeyDecision {
                swallow: true,
                events: vec![FullscreenSystemEvent::Key {
                    vk_code: 0x53,
                    pressed: true
                }]
            }
        );

        // Release Win BEFORE releasing S and Shift -> all matching keyups still swallowed & forwarded
        assert_eq!(
            tracker.on_key_event(VK_LWIN, false, true, true),
            WinKeyDecision {
                swallow: true,
                events: vec![FullscreenSystemEvent::Key {
                    vk_code: VK_LWIN,
                    pressed: false
                }]
            }
        );
        assert_eq!(
            tracker.on_key_event(0x53, false, true, true),
            WinKeyDecision {
                swallow: true,
                events: vec![FullscreenSystemEvent::Key {
                    vk_code: 0x53,
                    pressed: false
                }]
            }
        );
        assert_eq!(
            tracker.on_key_event(0xA0, false, true, true),
            WinKeyDecision {
                swallow: true,
                events: vec![FullscreenSystemEvent::Key {
                    vk_code: 0xA0,
                    pressed: false
                }]
            }
        );

        // 3. Win+L in fullscreen -> releases LWin and emits LockScreen without locking local OS
        assert_eq!(
            tracker.on_key_event(VK_LWIN, true, false, true).swallow,
            true
        );
        assert_eq!(
            tracker.on_key_event(VK_L, true, false, true),
            WinKeyDecision {
                swallow: true,
                events: vec![
                    FullscreenSystemEvent::Key {
                        vk_code: VK_LWIN,
                        pressed: false
                    },
                    FullscreenSystemEvent::LockScreen
                ]
            }
        );
        assert_eq!(
            tracker.on_key_event(VK_L, false, true, true),
            WinKeyDecision {
                swallow: true,
                events: vec![]
            }
        );
        assert_eq!(
            tracker.on_key_event(VK_LWIN, false, true, true),
            WinKeyDecision {
                swallow: true,
                events: vec![]
            }
        );

        // 4. Alt+Tab in fullscreen -> Tab swallowed & forwarded while Alt stays tracked cleanly
        assert_eq!(
            tracker.on_key_event(VK_LMENU, true, false, true),
            WinKeyDecision {
                swallow: false,
                events: vec![]
            }
        );
        assert_eq!(
            tracker.on_key_event(VK_TAB, true, false, true),
            WinKeyDecision {
                swallow: true,
                events: vec![FullscreenSystemEvent::Key {
                    vk_code: VK_TAB,
                    pressed: true
                }]
            }
        );
        assert_eq!(
            tracker.on_key_event(VK_TAB, false, true, true),
            WinKeyDecision {
                swallow: true,
                events: vec![FullscreenSystemEvent::Key {
                    vk_code: VK_TAB,
                    pressed: false
                }]
            }
        );
        assert_eq!(
            tracker.on_key_event(VK_LMENU, false, true, true),
            WinKeyDecision {
                swallow: false,
                events: vec![]
            }
        );

        // 5. Focus loss while Win+D held: releases remote keys cleanly and still swallows physical keyups
        assert_eq!(
            tracker.on_key_event(VK_LWIN, true, false, true).swallow,
            true
        );
        assert_eq!(
            tracker.on_key_event(0x44, true, false, true).swallow,
            true
        );
        assert_eq!(tracker.release_all_remote(), vec![0x44, VK_LWIN]);
        assert_eq!(
            tracker.on_key_event(0x44, false, true, false),
            WinKeyDecision {
                swallow: true,
                events: vec![]
            }
        );
        assert_eq!(
            tracker.on_key_event(VK_LWIN, false, true, false),
            WinKeyDecision {
                swallow: true,
                events: vec![]
            }
        );
    }
}
