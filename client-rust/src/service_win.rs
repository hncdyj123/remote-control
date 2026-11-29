use rand::RngCore;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tracing::{error, info, warn};

pub const SERVICE_NAME: &str = "RemoteControlService";
pub const SERVICE_DISPLAY_NAME: &str = "RemoteControl Privileged Desktop Service";
pub const SERVICE_DESCRIPTION: &str =
    "Enables remote desktop capture and input on Windows Lock Screen, UAC prompts, and elevated windows.";

const OP_AUTH: u8 = 0x01;
const OP_PING: u8 = 0x02;
const OP_CAPTURE_SCREEN: u8 = 0x10;
const OP_POINTER_MOVE: u8 = 0x20;
const OP_POINTER_BUTTON: u8 = 0x21;
const OP_POINTER_WHEEL: u8 = 0x22;
const OP_KEY_ACTION: u8 = 0x23;
const OP_TEXT_INPUT: u8 = 0x24;
const OP_SEND_SAS: u8 = 0x25;
const OP_MARK_USER_EXIT: u8 = 0x30;
const OP_CLEAR_USER_EXIT: u8 = 0x31;

const RESP_OK: u8 = 0x00;
const RESP_ERR: u8 = 0x01;

const MAX_IPC_FRAME_LEN: usize = 128 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct AgentEndpointInfo {
    port: u16,
    token: String,
    pid: u32,
}

fn program_data_dir() -> PathBuf {
    if let Ok(pd) = std::env::var("ProgramData") {
        let trimmed = pd.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join("RemoteControl");
        }
    }
    PathBuf::from(r"C:\ProgramData\RemoteControl")
}

fn agent_info_path() -> PathBuf {
    program_data_dir().join("agent.json")
}

fn user_exit_flag_path() -> PathBuf {
    program_data_dir().join("user_exit.flag")
}

fn write_ipc_frame<W: Write>(w: &mut W, payload: &[u8]) -> std::io::Result<()> {
    let len = payload.len() as u32;
    w.write_all(&len.to_be_bytes())?;
    w.write_all(payload)?;
    w.flush()
}

fn read_ipc_frame<R: Read>(r: &mut R) -> std::io::Result<Vec<u8>> {
    let mut len_buf = [0u8; 4];
    r.read_exact(&mut len_buf)?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len == 0 || len > MAX_IPC_FRAME_LEN {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("invalid ipc frame length: {len}"),
        ));
    }
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf)?;
    Ok(buf)
}

enum AgentCommand {
    CaptureScreen {
        max_width: u32,
        reply: mpsc::SyncSender<Result<(u32, u32, Vec<u8>), String>>,
    },
    PointerMove {
        norm_x: f32,
        norm_y: f32,
        reply: mpsc::SyncSender<Result<(), String>>,
    },
    PointerButton {
        norm_x: f32,
        norm_y: f32,
        button: u8,
        pressed: bool,
        reply: mpsc::SyncSender<Result<(), String>>,
    },
    PointerWheel {
        delta_y: i32,
        reply: mpsc::SyncSender<Result<(), String>>,
    },
    KeyAction {
        vk_code: u16,
        pressed: bool,
        reply: mpsc::SyncSender<Result<(), String>>,
    },
    TextInput {
        text: String,
        reply: mpsc::SyncSender<Result<(), String>>,
    },
    SendSas {
        reply: mpsc::SyncSender<Result<(), String>>,
    },
    MarkUserExit {
        reply: mpsc::SyncSender<Result<(), String>>,
    },
    ClearUserExit {
        reply: mpsc::SyncSender<Result<(), String>>,
    },
}

fn encode_ok_empty() -> Vec<u8> {
    vec![RESP_OK]
}

fn encode_err(msg: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(1 + msg.len());
    out.push(RESP_ERR);
    out.extend_from_slice(msg.as_bytes());
    out
}

fn handle_agent_connection(
    mut stream: TcpStream,
    expected_token: Vec<u8>,
    worker_tx: mpsc::Sender<AgentCommand>,
) {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let Ok(auth_frame) = read_ipc_frame(&mut stream) else {
        return;
    };
    if auth_frame.len() != 1 + expected_token.len()
        || auth_frame[0] != OP_AUTH
        || auth_frame[1..] != expected_token[..]
    {
        let _ = write_ipc_frame(&mut stream, &encode_err("unauthorized"));
        return;
    }
    if write_ipc_frame(&mut stream, &encode_ok_empty()).is_err() {
        return;
    }

    // Idle clients stay connected persistently; use no read timeout after auth
    // so long quiet intervals do not churn sockets.
    let _ = stream.set_read_timeout(None);

    loop {
        let Ok(req) = read_ipc_frame(&mut stream) else {
            break;
        };
        let op = req[0];
        let body = &req[1..];
        let resp = match op {
            OP_PING => encode_ok_empty(),
            OP_CAPTURE_SCREEN if body.len() == 4 => {
                let max_width = u32::from_be_bytes([body[0], body[1], body[2], body[3]]);
                let (tx, rx) = mpsc::sync_channel(1);
                if worker_tx
                    .send(AgentCommand::CaptureScreen {
                        max_width,
                        reply: tx,
                    })
                    .is_err()
                {
                    encode_err("agent worker stopped")
                } else {
                    match rx.recv_timeout(Duration::from_secs(3)) {
                        Ok(Ok((w, h, rgb))) => {
                            let mut out = Vec::with_capacity(9 + rgb.len());
                            out.push(RESP_OK);
                            out.extend_from_slice(&w.to_be_bytes());
                            out.extend_from_slice(&h.to_be_bytes());
                            out.extend_from_slice(&rgb);
                            out
                        }
                        Ok(Err(e)) => encode_err(&e),
                        Err(_) => encode_err("capture timeout"),
                    }
                }
            }
            OP_POINTER_MOVE if body.len() == 8 => {
                let norm_x = f32::from_be_bytes([body[0], body[1], body[2], body[3]]);
                let norm_y = f32::from_be_bytes([body[4], body[5], body[6], body[7]]);
                let (tx, rx) = mpsc::sync_channel(1);
                if worker_tx
                    .send(AgentCommand::PointerMove {
                        norm_x,
                        norm_y,
                        reply: tx,
                    })
                    .is_ok()
                {
                    let _ = rx.recv_timeout(Duration::from_secs(2));
                }
                encode_ok_empty()
            }
            OP_POINTER_BUTTON if body.len() == 10 => {
                let norm_x = f32::from_be_bytes([body[0], body[1], body[2], body[3]]);
                let norm_y = f32::from_be_bytes([body[4], body[5], body[6], body[7]]);
                let button = body[8];
                let pressed = body[9] != 0;
                let (tx, rx) = mpsc::sync_channel(1);
                if worker_tx
                    .send(AgentCommand::PointerButton {
                        norm_x,
                        norm_y,
                        button,
                        pressed,
                        reply: tx,
                    })
                    .is_ok()
                {
                    let _ = rx.recv_timeout(Duration::from_secs(2));
                }
                encode_ok_empty()
            }
            OP_POINTER_WHEEL if body.len() == 4 => {
                let delta_y = i32::from_be_bytes([body[0], body[1], body[2], body[3]]);
                let (tx, rx) = mpsc::sync_channel(1);
                if worker_tx
                    .send(AgentCommand::PointerWheel { delta_y, reply: tx })
                    .is_ok()
                {
                    let _ = rx.recv_timeout(Duration::from_secs(2));
                }
                encode_ok_empty()
            }
            OP_KEY_ACTION if body.len() == 3 => {
                let vk_code = u16::from_be_bytes([body[0], body[1]]);
                let pressed = body[2] != 0;
                let (tx, rx) = mpsc::sync_channel(1);
                if worker_tx
                    .send(AgentCommand::KeyAction {
                        vk_code,
                        pressed,
                        reply: tx,
                    })
                    .is_ok()
                {
                    let _ = rx.recv_timeout(Duration::from_secs(2));
                }
                encode_ok_empty()
            }
            OP_TEXT_INPUT => {
                if let Ok(text) = std::str::from_utf8(body) {
                    let (tx, rx) = mpsc::sync_channel(1);
                    if worker_tx
                        .send(AgentCommand::TextInput {
                            text: text.to_string(),
                            reply: tx,
                        })
                        .is_ok()
                    {
                        let _ = rx.recv_timeout(Duration::from_secs(2));
                    }
                }
                encode_ok_empty()
            }
            OP_SEND_SAS => {
                let (tx, rx) = mpsc::sync_channel(1);
                if worker_tx.send(AgentCommand::SendSas { reply: tx }).is_err() {
                    encode_err("agent worker stopped")
                } else {
                    match rx.recv_timeout(Duration::from_secs(3)) {
                        Ok(Ok(())) => encode_ok_empty(),
                        Ok(Err(e)) => encode_err(&e),
                        Err(_) => encode_err("send SAS timeout"),
                    }
                }
            }
            OP_MARK_USER_EXIT => {
                let (tx, rx) = mpsc::sync_channel(1);
                if worker_tx
                    .send(AgentCommand::MarkUserExit { reply: tx })
                    .is_ok()
                {
                    let _ = rx.recv_timeout(Duration::from_secs(2));
                }
                encode_ok_empty()
            }
            OP_CLEAR_USER_EXIT => {
                let (tx, rx) = mpsc::sync_channel(1);
                if worker_tx
                    .send(AgentCommand::ClearUserExit { reply: tx })
                    .is_ok()
                {
                    let _ = rx.recv_timeout(Duration::from_secs(2));
                }
                encode_ok_empty()
            }
            _ => encode_err("unknown or malformed op"),
        };

        if write_ipc_frame(&mut stream, &resp).is_err() {
            break;
        }
    }
}

struct PrivilegedAgentClient {
    stream: Option<TcpStream>,
    last_connect_fail_at: Option<Instant>,
    last_status_check_at: Option<Instant>,
    cached_available: bool,
}

impl PrivilegedAgentClient {
    fn new() -> Self {
        Self {
            stream: None,
            last_connect_fail_at: None,
            last_status_check_at: None,
            cached_available: false,
        }
    }

    fn connect_from_path(&mut self, info_path: &PathBuf) -> Option<&mut TcpStream> {
        if self.stream.is_some() {
            return self.stream.as_mut();
        }
        if let Some(failed_at) = self.last_connect_fail_at {
            if failed_at.elapsed() < Duration::from_millis(2000) {
                return None;
            }
        }
        let Ok(raw) = std::fs::read_to_string(info_path) else {
            self.last_connect_fail_at = Some(Instant::now());
            self.cached_available = false;
            return None;
        };
        let Ok(info) = serde_json::from_str::<AgentEndpointInfo>(&raw) else {
            self.last_connect_fail_at = Some(Instant::now());
            self.cached_available = false;
            return None;
        };
        let Ok(token_bytes) = hex::decode(info.token.trim()) else {
            self.last_connect_fail_at = Some(Instant::now());
            self.cached_available = false;
            return None;
        };
        let addr: SocketAddr = ([127, 0, 0, 1], info.port).into();
        let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(250)) else {
            self.last_connect_fail_at = Some(Instant::now());
            self.cached_available = false;
            return None;
        };
        let _ = stream.set_nodelay(true);
        let _ = stream.set_read_timeout(Some(Duration::from_millis(3500)));
        let _ = stream.set_write_timeout(Some(Duration::from_millis(1500)));

        let mut auth = Vec::with_capacity(1 + token_bytes.len());
        auth.push(OP_AUTH);
        auth.extend_from_slice(&token_bytes);
        if write_ipc_frame(&mut stream, &auth).is_err() {
            self.last_connect_fail_at = Some(Instant::now());
            self.cached_available = false;
            return None;
        }
        match read_ipc_frame(&mut stream) {
            Ok(resp) if !resp.is_empty() && resp[0] == RESP_OK => {
                self.stream = Some(stream);
                self.last_connect_fail_at = None;
                self.cached_available = true;
                self.last_status_check_at = Some(Instant::now());
                self.stream.as_mut()
            }
            _ => {
                self.last_connect_fail_at = Some(Instant::now());
                self.cached_available = false;
                None
            }
        }
    }

    fn request_with_path(&mut self, info_path: &PathBuf, req: &[u8]) -> Option<Vec<u8>> {
        for attempt in 0..2 {
            let Some(stream) = self.connect_from_path(info_path) else {
                return None;
            };
            if write_ipc_frame(stream, req).is_ok() {
                if let Ok(resp) = read_ipc_frame(stream) {
                    self.cached_available = true;
                    self.last_status_check_at = Some(Instant::now());
                    return Some(resp);
                }
            }
            // Connection dropped (e.g., session transition / agent restarted); clear and retry once.
            self.stream = None;
            self.cached_available = false;
            if attempt == 0 {
                self.last_connect_fail_at = None;
            } else {
                self.last_connect_fail_at = Some(Instant::now());
            }
        }
        None
    }

    fn is_available_cached(&mut self, info_path: &PathBuf) -> bool {
        if let Some(checked_at) = self.last_status_check_at {
            if checked_at.elapsed() < Duration::from_secs(2) {
                return self.cached_available;
            }
        }
        let ok = self
            .request_with_path(info_path, &[OP_PING])
            .map(|r| !r.is_empty() && r[0] == RESP_OK)
            .unwrap_or(false);
        self.cached_available = ok;
        self.last_status_check_at = Some(Instant::now());
        ok
    }
}

fn global_ipc_client() -> &'static Mutex<PrivilegedAgentClient> {
    static CLIENT: OnceLock<Mutex<PrivilegedAgentClient>> = OnceLock::new();
    CLIENT.get_or_init(|| Mutex::new(PrivilegedAgentClient::new()))
}

pub fn is_privileged_agent_available() -> bool {
    let path = agent_info_path();
    let Ok(mut cli) = global_ipc_client().lock() else {
        return false;
    };
    cli.is_available_cached(&path)
}

pub fn try_capture_screen_rgb(max_width: u32) -> Option<Result<(u32, u32, Vec<u8>), String>> {
    let mut req = [0u8; 5];
    req[0] = OP_CAPTURE_SCREEN;
    req[1..5].copy_from_slice(&max_width.to_be_bytes());
    let path = agent_info_path();
    let resp = {
        let Ok(mut cli) = global_ipc_client().lock() else {
            return None;
        };
        cli.request_with_path(&path, &req)?
    };
    if resp.is_empty() {
        return Some(Err("特权采集服务返回空响应".to_string()));
    }
    if resp[0] == RESP_OK && resp.len() >= 9 {
        let w = u32::from_be_bytes([resp[1], resp[2], resp[3], resp[4]]);
        let h = u32::from_be_bytes([resp[5], resp[6], resp[7], resp[8]]);
        let rgb = resp[9..].to_vec();
        if rgb.len() == (w as usize) * (h as usize) * 3 {
            return Some(Ok((w, h, rgb)));
        }
        return Some(Err("特权采集服务返回尺寸不匹配".to_string()));
    }
    let msg = String::from_utf8_lossy(&resp[1..]).to_string();
    Some(Err(if msg.is_empty() {
        "特权桌面采样失败".to_string()
    } else {
        msg
    }))
}

pub fn try_pointer_move(norm_x: f32, norm_y: f32) -> bool {
    let mut req = [0u8; 9];
    req[0] = OP_POINTER_MOVE;
    req[1..5].copy_from_slice(&norm_x.to_be_bytes());
    req[5..9].copy_from_slice(&norm_y.to_be_bytes());
    let path = agent_info_path();
    let Ok(mut cli) = global_ipc_client().lock() else {
        return false;
    };
    cli.request_with_path(&path, &req)
        .map(|r| !r.is_empty() && r[0] == RESP_OK)
        .unwrap_or(false)
}

pub fn try_pointer_button(norm_x: f32, norm_y: f32, button: u8, pressed: bool) -> bool {
    let mut req = [0u8; 11];
    req[0] = OP_POINTER_BUTTON;
    req[1..5].copy_from_slice(&norm_x.to_be_bytes());
    req[5..9].copy_from_slice(&norm_y.to_be_bytes());
    req[9] = button;
    req[10] = u8::from(pressed);
    let path = agent_info_path();
    let Ok(mut cli) = global_ipc_client().lock() else {
        return false;
    };
    cli.request_with_path(&path, &req)
        .map(|r| !r.is_empty() && r[0] == RESP_OK)
        .unwrap_or(false)
}

pub fn try_pointer_wheel(delta_y: i32) -> bool {
    let mut req = [0u8; 5];
    req[0] = OP_POINTER_WHEEL;
    req[1..5].copy_from_slice(&delta_y.to_be_bytes());
    let path = agent_info_path();
    let Ok(mut cli) = global_ipc_client().lock() else {
        return false;
    };
    cli.request_with_path(&path, &req)
        .map(|r| !r.is_empty() && r[0] == RESP_OK)
        .unwrap_or(false)
}

pub fn try_key_action(vk_code: u16, pressed: bool) -> bool {
    let mut req = [0u8; 4];
    req[0] = OP_KEY_ACTION;
    req[1..3].copy_from_slice(&vk_code.to_be_bytes());
    req[3] = u8::from(pressed);
    let path = agent_info_path();
    let Ok(mut cli) = global_ipc_client().lock() else {
        return false;
    };
    cli.request_with_path(&path, &req)
        .map(|r| !r.is_empty() && r[0] == RESP_OK)
        .unwrap_or(false)
}

pub fn try_text_input(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut req = Vec::with_capacity(1 + bytes.len());
    req.push(OP_TEXT_INPUT);
    req.extend_from_slice(bytes);
    let path = agent_info_path();
    let Ok(mut cli) = global_ipc_client().lock() else {
        return false;
    };
    cli.request_with_path(&path, &req)
        .map(|r| !r.is_empty() && r[0] == RESP_OK)
        .unwrap_or(false)
}

pub fn try_send_sas() -> Result<(), String> {
    let path = agent_info_path();
    let resp = {
        let Ok(mut cli) = global_ipc_client().lock() else {
            return Err("无法访问系统服务通道".to_string());
        };
        cli.request_with_path(&path, &[OP_SEND_SAS])
    };
    match resp {
        Some(r) if !r.is_empty() && r[0] == RESP_OK => Ok(()),
        Some(r) => Err(String::from_utf8_lossy(&r[1..]).to_string()),
        None => Err("未检测到运行中的 RemoteControl 系统服务".to_string()),
    }
}

/// Tells the LocalSystem watchdog that the user intentionally exited the app in this session,
/// so it should NOT auto-relaunch the GUI until the user opens it again or logs in again.
pub fn notify_user_intentional_exit() {
    let path = agent_info_path();
    if let Ok(mut cli) = global_ipc_client().lock() {
        let _ = cli.request_with_path(&path, &[OP_MARK_USER_EXIT]);
    }
}

/// Clears any previous manual-exit marker so the service watchdog resumes crash auto-revive.
pub fn clear_user_intentional_exit() {
    let path = agent_info_path();
    if let Ok(mut cli) = global_ipc_client().lock() {
        let _ = cli.request_with_path(&path, &[OP_CLEAR_USER_EXIT]);
    }
}

#[cfg(windows)]
mod win_impl {
    use super::*;
    use crate::desktop_win::{
        apply_key_action_direct, apply_pointer_button_direct, apply_pointer_move_direct,
        apply_pointer_wheel_direct, apply_text_input_direct, capture_screen_rgb_direct,
        init_dpi_awareness,
    };
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows_sys::Win32::Foundation::{
        CloseHandle, FreeLibrary, GetLastError, BOOL, ERROR_SERVICE_EXISTS, HANDLE,
        INVALID_HANDLE_VALUE, WAIT_TIMEOUT,
    };
    use windows_sys::Win32::Security::{
        DuplicateTokenEx, SecurityIdentification, SetTokenInformation, TokenPrimary,
        TokenSessionId, TokenUIAccess,
    };
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_SET_VALUE,
        REG_DWORD, REG_OPTION_NON_VOLATILE,
    };
    use windows_sys::Win32::System::RemoteDesktop::{
        ProcessIdToSessionId, WTSGetActiveConsoleSessionId, WTSQueryUserToken,
    };
    use windows_sys::Win32::System::Services::{
        ChangeServiceConfig2W, ChangeServiceConfigW, CloseServiceHandle, ControlService,
        CreateServiceW, DeleteService, OpenSCManagerW, OpenServiceW, QueryServiceStatus,
        RegisterServiceCtrlHandlerExW, SetServiceStatus, StartServiceCtrlDispatcherW,
        StartServiceW, SC_ACTION, SC_ACTION_RESTART, SC_HANDLE, SC_MANAGER_ALL_ACCESS,
        SERVICE_ACCEPT_SESSIONCHANGE, SERVICE_ACCEPT_SHUTDOWN, SERVICE_ACCEPT_STOP,
        SERVICE_ALL_ACCESS, SERVICE_AUTO_START, SERVICE_CONFIG_DESCRIPTION,
        SERVICE_CONFIG_FAILURE_ACTIONS, SERVICE_CONFIG_FAILURE_ACTIONS_FLAG,
        SERVICE_CONTROL_INTERROGATE, SERVICE_CONTROL_SESSIONCHANGE, SERVICE_CONTROL_SHUTDOWN,
        SERVICE_CONTROL_STOP, SERVICE_DESCRIPTIONW, SERVICE_ERROR_NORMAL,
        SERVICE_FAILURE_ACTIONSW, SERVICE_FAILURE_ACTIONS_FLAG, SERVICE_NO_CHANGE, SERVICE_RUNNING,
        SERVICE_START_PENDING, SERVICE_STATUS, SERVICE_STATUS_HANDLE, SERVICE_STOPPED,
        SERVICE_STOP_PENDING, SERVICE_TABLE_ENTRYW, SERVICE_WIN32_OWN_PROCESS,
    };
    use windows_sys::Win32::System::StationsAndDesktops::{
        CloseDesktop, GetThreadDesktop, GetUserObjectInformationW, OpenInputDesktop,
        SetThreadDesktop, HDESK, UOI_NAME,
    };
    use windows_sys::Win32::System::Threading::{
        CreateProcessAsUserW, GetCurrentProcess, GetCurrentThreadId, OpenProcessToken,
        TerminateProcess, WaitForSingleObject, CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT,
        NORMAL_PRIORITY_CLASS, PROCESS_INFORMATION, STARTUPINFOW,
    };
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

    #[link(name = "userenv")]
    extern "system" {
        fn CreateEnvironmentBlock(
            lp_environment: *mut *mut core::ffi::c_void,
            h_token: HANDLE,
            b_inherit: BOOL,
        ) -> BOOL;
        fn DestroyEnvironmentBlock(lp_environment: *mut core::ffi::c_void) -> BOOL;
    }

    const MAXIMUM_ALLOWED: u32 = 0x0200_0000;
    const DESKTOP_ALL_ACCESS_MASK: u32 = 0x01FF;

    static SERVICE_STOP_REQUESTED: AtomicBool = AtomicBool::new(false);
    static SERVICE_SESSION_CHANGED: AtomicBool = AtomicBool::new(false);
    static SERVICE_STATUS_HANDLE_CELL: OnceLock<Mutex<usize>> = OnceLock::new();

    fn to_wide_null(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn desktop_name(hdesk: HDESK) -> Option<String> {
        if hdesk.is_null() {
            return None;
        }
        let mut buf = [0u16; 128];
        let mut needed: u32 = 0;
        let ok = unsafe {
            GetUserObjectInformationW(
                hdesk,
                UOI_NAME as i32,
                buf.as_mut_ptr() as *mut core::ffi::c_void,
                (buf.len() * 2) as u32,
                &mut needed,
            )
        };
        if ok == 0 {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..len]))
    }

    struct DesktopSwitcher {
        current_name: String,
        owned_hdesk: HDESK,
    }

    impl DesktopSwitcher {
        fn new() -> Self {
            Self {
                current_name: String::new(),
                owned_hdesk: std::ptr::null_mut(),
            }
        }

        /// Switches the current thread (must own NO windows or hooks) to whichever
        /// desktop is currently receiving user input (`Default`, `Winlogon` lock screen,
        /// UAC secure desktop, screen saver, etc.).
        fn sync_to_input_desktop(&mut self) {
            unsafe {
                let h_input = OpenInputDesktop(0, 0, DESKTOP_ALL_ACCESS_MASK);
                if h_input.is_null() {
                    return;
                }
                let target_name = desktop_name(h_input).unwrap_or_default();
                let cur_thread_desk = GetThreadDesktop(GetCurrentThreadId());
                let cur_name = desktop_name(cur_thread_desk).unwrap_or_default();

                if !target_name.is_empty()
                    && target_name.eq_ignore_ascii_case(&cur_name)
                    && self.current_name.eq_ignore_ascii_case(&target_name)
                {
                    let _ = CloseDesktop(h_input);
                    return;
                }

                if SetThreadDesktop(h_input) != 0 {
                    if !self.owned_hdesk.is_null() {
                        let _ = CloseDesktop(self.owned_hdesk);
                    }
                    self.owned_hdesk = h_input;
                    self.current_name = target_name;
                } else {
                    let _ = CloseDesktop(h_input);
                }
            }
        }
    }

    impl Drop for DesktopSwitcher {
        fn drop(&mut self) {
            if !self.owned_hdesk.is_null() {
                unsafe {
                    let _ = CloseDesktop(self.owned_hdesk);
                }
                self.owned_hdesk = std::ptr::null_mut();
            }
        }
    }

    fn enable_software_sas_policy() {
        unsafe {
            let subkey =
                to_wide_null(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System");
            let val_name = to_wide_null("SoftwareSASGeneration");
            let mut hkey: HKEY = std::ptr::null_mut();
            let status = RegCreateKeyExW(
                HKEY_LOCAL_MACHINE,
                subkey.as_ptr(),
                0,
                std::ptr::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                std::ptr::null(),
                &mut hkey,
                std::ptr::null_mut(),
            );
            if status == 0 && !hkey.is_null() {
                // 3 = Services (1) + Ease of Access / UIAccess (2)
                let val: u32 = 3;
                let _ = RegSetValueExW(
                    hkey,
                    val_name.as_ptr(),
                    0,
                    REG_DWORD,
                    &val as *const u32 as *const u8,
                    4,
                );
                let _ = RegCloseKey(hkey);
            }
        }
    }

    fn invoke_send_sas_direct() -> Result<(), String> {
        enable_software_sas_policy();
        unsafe {
            let dll_name = to_wide_null("sas.dll");
            let hmod = LoadLibraryW(dll_name.as_ptr());
            if hmod.is_null() {
                return Err("无法加载系统 sas.dll".to_string());
            }
            let proc = GetProcAddress(hmod, b"SendSAS\0".as_ptr());
            let res = if let Some(func) = proc {
                let send_sas: unsafe extern "system" fn(BOOL) = std::mem::transmute(func);
                // AsUser = FALSE (0) when called from LocalSystem / UIAccess agent
                send_sas(0);
                Ok(())
            } else {
                Err("sas.dll 缺少 SendSAS 导出函数".to_string())
            };
            let _ = FreeLibrary(hmod);
            res
        }
    }

    pub fn run_privileged_agent() -> Result<(), String> {
        init_dpi_awareness();
        enable_software_sas_policy();

        let listener =
            TcpListener::bind("127.0.0.1:0").map_err(|e| format!("绑定本地 IPC 失败: {e}"))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("获取本地端口失败: {e}"))?
            .port();

        let mut token_raw = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut token_raw);
        let token_hex = hex::encode(token_raw);

        let info_path = agent_info_path();
        if let Some(parent) = info_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let info = AgentEndpointInfo {
            port,
            token: token_hex,
            pid: std::process::id(),
        };
        let payload = serde_json::to_string_pretty(&info)
            .map_err(|e| format!("序列化 agent 信息失败: {e}"))?;
        let tmp_path = info_path.with_extension("json.tmp");
        if std::fs::write(&tmp_path, &payload).is_ok() {
            if std::fs::rename(&tmp_path, &info_path).is_err() {
                let _ = std::fs::write(&info_path, &payload);
                let _ = std::fs::remove_file(&tmp_path);
            }
        } else {
            let _ = std::fs::write(&info_path, &payload);
        }

        info!(
            "RemoteControl privileged agent listening on 127.0.0.1:{} (pid={})",
            port,
            std::process::id()
        );

        // Dedicated headless desktop worker thread (NO windows, NO hooks!) so SetThreadDesktop
        // always succeeds across Default <-> Winlogon (Lock Screen / UAC).
        let (worker_tx, worker_rx) = mpsc::channel::<AgentCommand>();
        std::thread::spawn(move || {
            let mut switcher = DesktopSwitcher::new();
            while let Ok(cmd) = worker_rx.recv() {
                switcher.sync_to_input_desktop();
                match cmd {
                    AgentCommand::CaptureScreen { max_width, reply } => {
                        let _ = reply.send(capture_screen_rgb_direct(max_width));
                    }
                    AgentCommand::PointerMove {
                        norm_x,
                        norm_y,
                        reply,
                    } => {
                        apply_pointer_move_direct(norm_x, norm_y);
                        let _ = reply.send(Ok(()));
                    }
                    AgentCommand::PointerButton {
                        norm_x,
                        norm_y,
                        button,
                        pressed,
                        reply,
                    } => {
                        apply_pointer_button_direct(norm_x, norm_y, button, pressed);
                        let _ = reply.send(Ok(()));
                    }
                    AgentCommand::PointerWheel { delta_y, reply } => {
                        apply_pointer_wheel_direct(delta_y);
                        let _ = reply.send(Ok(()));
                    }
                    AgentCommand::KeyAction {
                        vk_code,
                        pressed,
                        reply,
                    } => {
                        apply_key_action_direct(vk_code, pressed);
                        let _ = reply.send(Ok(()));
                    }
                    AgentCommand::TextInput { text, reply } => {
                        apply_text_input_direct(&text);
                        let _ = reply.send(Ok(()));
                    }
                    AgentCommand::SendSas { reply } => {
                        let _ = reply.send(invoke_send_sas_direct());
                    }
                    AgentCommand::MarkUserExit { reply } => {
                        let mut sess: u32 = 0;
                        let ok = unsafe { ProcessIdToSessionId(std::process::id(), &mut sess) };
                        let flag = user_exit_flag_path();
                        if let Some(p) = flag.parent() {
                            let _ = std::fs::create_dir_all(p);
                        }
                        if ok != 0 {
                            let _ = std::fs::write(&flag, sess.to_string());
                        }
                        let _ = reply.send(Ok(()));
                    }
                    AgentCommand::ClearUserExit { reply } => {
                        let _ = std::fs::remove_file(user_exit_flag_path());
                        let _ = reply.send(Ok(()));
                    }
                }
            }
        });

        for incoming in listener.incoming() {
            match incoming {
                Ok(stream) => {
                    let tx = worker_tx.clone();
                    let tok = token_raw.to_vec();
                    std::thread::spawn(move || handle_agent_connection(stream, tok, tx));
                }
                Err(e) => {
                    warn!("Privileged agent accept error: {e}");
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        }
        Ok(())
    }

    fn report_service_status(current_state: u32, exit_code: u32, wait_hint: u32) {
        let Some(cell) = SERVICE_STATUS_HANDLE_CELL.get() else {
            return;
        };
        let Ok(guard) = cell.lock() else {
            return;
        };
        let handle = *guard as SERVICE_STATUS_HANDLE;
        if handle.is_null() {
            return;
        }
        let controls_accepted = if current_state == SERVICE_RUNNING {
            SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN | SERVICE_ACCEPT_SESSIONCHANGE
        } else {
            0
        };
        let status = SERVICE_STATUS {
            dwServiceType: SERVICE_WIN32_OWN_PROCESS,
            dwCurrentState: current_state,
            dwControlsAccepted: controls_accepted,
            dwWin32ExitCode: exit_code,
            dwServiceSpecificExitCode: 0,
            dwCheckPoint: 0,
            dwWaitHint: wait_hint,
        };
        unsafe {
            let _ = SetServiceStatus(handle, &status);
        }
    }

    unsafe extern "system" fn service_ctrl_handler(
        control: u32,
        _event_type: u32,
        _event_data: *mut core::ffi::c_void,
        _context: *mut core::ffi::c_void,
    ) -> u32 {
        match control {
            SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => {
                SERVICE_STOP_REQUESTED.store(true, Ordering::SeqCst);
                report_service_status(SERVICE_STOP_PENDING, 0, 4000);
                0
            }
            SERVICE_CONTROL_SESSIONCHANGE => {
                SERVICE_SESSION_CHANGED.store(true, Ordering::SeqCst);
                0
            }
            SERVICE_CONTROL_INTERROGATE => 0,
            _ => 0,
        }
    }

    fn spawn_agent_in_session(session_id: u32) -> Option<(HANDLE, u32)> {
        let exe_path = std::env::current_exe().ok()?;
        let exe_wide = to_wide_null(&exe_path.to_string_lossy());
        let mut cmd_wide = to_wide_null(&format!("\"{}\" --agent", exe_path.display()));
        let mut desktop_wide = to_wide_null(r"winsta0\default");

        unsafe {
            let mut h_self_token: HANDLE = std::ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), MAXIMUM_ALLOWED, &mut h_self_token) == 0 {
                error!("OpenProcessToken failed: {}", GetLastError());
                return None;
            }

            let mut h_dup_token: HANDLE = std::ptr::null_mut();
            let dup_ok = DuplicateTokenEx(
                h_self_token,
                MAXIMUM_ALLOWED,
                std::ptr::null(),
                SecurityIdentification,
                TokenPrimary,
                &mut h_dup_token,
            );
            let _ = CloseHandle(h_self_token);
            if dup_ok == 0 {
                error!("DuplicateTokenEx failed: {}", GetLastError());
                return None;
            }

            let sess_val = session_id;
            if SetTokenInformation(
                h_dup_token,
                TokenSessionId,
                &sess_val as *const u32 as *const core::ffi::c_void,
                4,
            ) == 0
            {
                error!("SetTokenInformation(TokenSessionId) failed: {}", GetLastError());
                let _ = CloseHandle(h_dup_token);
                return None;
            }

            // Best-effort UIAccess flag so LocalSystem agent also satisfies uiAccess checks.
            let ui_access: u32 = 1;
            let _ = SetTokenInformation(
                h_dup_token,
                TokenUIAccess,
                &ui_access as *const u32 as *const core::ffi::c_void,
                4,
            );

            let mut si: STARTUPINFOW = std::mem::zeroed();
            si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
            si.lpDesktop = desktop_wide.as_mut_ptr();

            let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
            let created = CreateProcessAsUserW(
                h_dup_token,
                exe_wide.as_ptr(),
                cmd_wide.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                CREATE_NO_WINDOW | NORMAL_PRIORITY_CLASS,
                std::ptr::null(),
                std::ptr::null(),
                &si,
                &mut pi,
            );
            let _ = CloseHandle(h_dup_token);

            if created == 0 {
                error!(
                    "CreateProcessAsUserW failed for session {}: {}",
                    session_id,
                    GetLastError()
                );
                return None;
            }

            let _ = CloseHandle(pi.hThread);
            info!(
                "Spawned privileged --agent (pid={}) in console session {}",
                pi.dwProcessId, session_id
            );
            Some((pi.hProcess, pi.dwProcessId))
        }
    }

    fn is_user_gui_running_in_session(session_id: u32, agent_pid: u32) -> bool {
        let exe_name = std::env::current_exe()
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()))
            .unwrap_or_else(|| "rc-client.exe".to_string());
        let self_pid = std::process::id();

        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap == INVALID_HANDLE_VALUE || snap.is_null() {
                return true; // fail-safe: don't spawn duplicates if snapshot fails
            }
            let mut pe: PROCESSENTRY32W = std::mem::zeroed();
            pe.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            let mut found = false;
            if Process32FirstW(snap, &mut pe) != 0 {
                loop {
                    let pid = pe.th32ProcessID;
                    if pid != self_pid && pid != agent_pid {
                        let len = pe
                            .szExeFile
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(pe.szExeFile.len());
                        let name = String::from_utf16_lossy(&pe.szExeFile[..len]).to_lowercase();
                        if name == exe_name {
                            let mut proc_sess: u32 = u32::MAX;
                            if ProcessIdToSessionId(pid, &mut proc_sess) != 0
                                && proc_sess == session_id
                            {
                                found = true;
                                break;
                            }
                        }
                    }
                    if Process32NextW(snap, &mut pe) == 0 {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
            found
        }
    }

    fn is_user_exit_marked_for_session(session_id: u32) -> bool {
        let Ok(raw) = std::fs::read_to_string(user_exit_flag_path()) else {
            return false;
        };
        raw.trim().parse::<u32>().ok() == Some(session_id)
    }

    /// Launches the desktop GUI (`rc-client.exe --autostart`) inside `session_id`
    /// using the real logged-in user's token and environment block (so %APPDATA% config
    /// and system tray icon belong to the logged-in user, NOT LocalSystem).
    fn spawn_user_gui_in_session(session_id: u32) -> bool {
        let Ok(exe_path) = std::env::current_exe() else {
            return false;
        };
        let exe_wide = to_wide_null(&exe_path.to_string_lossy());
        let mut cmd_wide = to_wide_null(&format!("\"{}\" --autostart", exe_path.display()));
        let mut desktop_wide = to_wide_null(r"winsta0\default");
        let work_dir_wide = exe_path
            .parent()
            .map(|p| to_wide_null(&p.to_string_lossy()));

        unsafe {
            let mut h_user_token: HANDLE = std::ptr::null_mut();
            if WTSQueryUserToken(session_id, &mut h_user_token) == 0 {
                // No user currently logged into this console session yet
                return false;
            }

            let mut h_primary: HANDLE = std::ptr::null_mut();
            let dup_ok = DuplicateTokenEx(
                h_user_token,
                MAXIMUM_ALLOWED,
                std::ptr::null(),
                SecurityIdentification,
                TokenPrimary,
                &mut h_primary,
            );
            let _ = CloseHandle(h_user_token);
            if dup_ok == 0 {
                error!("DuplicateTokenEx(user) failed: {}", GetLastError());
                return false;
            }

            let mut env_block: *mut core::ffi::c_void = std::ptr::null_mut();
            let has_env = CreateEnvironmentBlock(&mut env_block, h_primary, 0) != 0;

            let mut si: STARTUPINFOW = std::mem::zeroed();
            si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
            si.lpDesktop = desktop_wide.as_mut_ptr();

            let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
            let flags = NORMAL_PRIORITY_CLASS
                | if has_env {
                    CREATE_UNICODE_ENVIRONMENT
                } else {
                    0
                };
            let created = CreateProcessAsUserW(
                h_primary,
                exe_wide.as_ptr(),
                cmd_wide.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                flags,
                if has_env { env_block } else { std::ptr::null() },
                work_dir_wide
                    .as_ref()
                    .map(|v| v.as_ptr())
                    .unwrap_or(std::ptr::null()),
                &si,
                &mut pi,
            );

            if has_env && !env_block.is_null() {
                let _ = DestroyEnvironmentBlock(env_block);
            }
            let _ = CloseHandle(h_primary);

            if created == 0 {
                error!(
                    "CreateProcessAsUserW(user GUI) failed for session {}: {}",
                    session_id,
                    GetLastError()
                );
                return false;
            }

            let _ = CloseHandle(pi.hThread);
            let _ = CloseHandle(pi.hProcess);
            info!(
                "Watchdog auto-revived user GUI (pid={}) in console session {}",
                pi.dwProcessId, session_id
            );
            true
        }
    }

    fn terminate_child(child: &mut Option<(HANDLE, u32)>) {
        if let Some((h, _pid)) = child.take() {
            unsafe {
                let _ = TerminateProcess(h, 0);
                let _ = WaitForSingleObject(h, 2000);
                let _ = CloseHandle(h);
            }
        }
    }

    unsafe extern "system" fn service_main(_argc: u32, _argv: *mut *mut u16) {
        let name_wide = to_wide_null(SERVICE_NAME);
        let h_status = RegisterServiceCtrlHandlerExW(
            name_wide.as_ptr(),
            Some(service_ctrl_handler),
            std::ptr::null_mut(),
        );
        if h_status.is_null() {
            return;
        }
        let cell = SERVICE_STATUS_HANDLE_CELL.get_or_init(|| Mutex::new(0));
        if let Ok(mut g) = cell.lock() {
            *g = h_status as usize;
        }

        report_service_status(SERVICE_START_PENDING, 0, 3000);
        enable_software_sas_policy();
        ensure_self_service_recovery();
        report_service_status(SERVICE_RUNNING, 0, 0);

        let service_started_at = Instant::now();
        let mut child_proc: Option<(HANDLE, u32)> = None;
        let mut child_session: u32 = u32::MAX;

        // User GUI watchdog state (auto-revives GUI if it ever crashes unexpectedly)
        let mut last_gui_check = Instant::now();
        let mut last_gui_spawn = Instant::now() - Duration::from_secs(60);
        let mut gui_restart_window_start = Instant::now();
        let mut gui_restarts_in_window: u32 = 0;

        while !SERVICE_STOP_REQUESTED.load(Ordering::SeqCst) {
            let active_session = WTSGetActiveConsoleSessionId();
            let session_changed = SERVICE_SESSION_CHANGED.swap(false, Ordering::SeqCst);

            let child_alive = if let Some((h, _)) = child_proc {
                WaitForSingleObject(h, 0) == WAIT_TIMEOUT
            } else {
                false
            };

            if active_session == u32::MAX {
                terminate_child(&mut child_proc);
                child_session = u32::MAX;
            } else if !child_alive || child_session != active_session || session_changed {
                if !child_alive || child_session != active_session {
                    terminate_child(&mut child_proc);
                    child_proc = spawn_agent_in_session(active_session);
                    child_session = if child_proc.is_some() {
                        active_session
                    } else {
                        u32::MAX
                    };
                }
            }

            // Watchdog for user desktop GUI: check every 1.6s after initial 5s boot grace period
            // (grace period avoids racing with installer's own LaunchProgram).
            if active_session != u32::MAX
                && service_started_at.elapsed() >= Duration::from_secs(5)
                && last_gui_check.elapsed() >= Duration::from_millis(1600)
            {
                last_gui_check = Instant::now();
                let agent_pid = child_proc.map(|(_, pid)| pid).unwrap_or(0);
                if is_user_gui_running_in_session(active_session, agent_pid) {
                    if is_user_exit_marked_for_session(active_session) {
                        let _ = std::fs::remove_file(user_exit_flag_path());
                    }
                    if gui_restart_window_start.elapsed() >= Duration::from_secs(90) {
                        gui_restarts_in_window = 0;
                        gui_restart_window_start = Instant::now();
                    }
                } else if !is_user_exit_marked_for_session(active_session) {
                    if gui_restart_window_start.elapsed() >= Duration::from_secs(90) {
                        gui_restarts_in_window = 0;
                        gui_restart_window_start = Instant::now();
                    }
                    let cooldown = if gui_restarts_in_window >= 5 {
                        Duration::from_secs(25)
                    } else {
                        Duration::from_secs(3)
                    };
                    if last_gui_spawn.elapsed() >= cooldown {
                        last_gui_spawn = Instant::now();
                        if spawn_user_gui_in_session(active_session) {
                            gui_restarts_in_window = gui_restarts_in_window.saturating_add(1);
                        }
                    }
                }
            }

            std::thread::sleep(Duration::from_millis(400));
        }

        terminate_child(&mut child_proc);
        let _ = std::fs::remove_file(agent_info_path());
        report_service_status(SERVICE_STOPPED, 0, 0);
    }

    pub fn run_windows_service() -> Result<(), String> {
        let mut name_wide = to_wide_null(SERVICE_NAME);
        let table = [
            SERVICE_TABLE_ENTRYW {
                lpServiceName: name_wide.as_mut_ptr(),
                lpServiceProc: Some(service_main),
            },
            SERVICE_TABLE_ENTRYW {
                lpServiceName: std::ptr::null_mut(),
                lpServiceProc: None,
            },
        ];
        let ok = unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) };
        if ok == 0 {
            return Err(format!(
                "StartServiceCtrlDispatcherW failed (code={})",
                unsafe { GetLastError() }
            ));
        }
        Ok(())
    }

    unsafe fn configure_service_recovery(svc: SC_HANDLE) {
        let mut actions = [
            SC_ACTION {
                Type: SC_ACTION_RESTART,
                Delay: 2000,
            },
            SC_ACTION {
                Type: SC_ACTION_RESTART,
                Delay: 5000,
            },
            SC_ACTION {
                Type: SC_ACTION_RESTART,
                Delay: 10000,
            },
        ];
        let mut failure_actions = SERVICE_FAILURE_ACTIONSW {
            dwResetPeriod: 86400,
            lpRebootMsg: std::ptr::null_mut(),
            lpCommand: std::ptr::null_mut(),
            cActions: actions.len() as u32,
            lpsaActions: actions.as_mut_ptr(),
        };
        let _ = ChangeServiceConfig2W(
            svc,
            SERVICE_CONFIG_FAILURE_ACTIONS,
            &mut failure_actions as *mut SERVICE_FAILURE_ACTIONSW as *const core::ffi::c_void,
        );
        let mut fail_flag = SERVICE_FAILURE_ACTIONS_FLAG {
            fFailureActionsOnNonCrashFailures: 1,
        };
        let _ = ChangeServiceConfig2W(
            svc,
            SERVICE_CONFIG_FAILURE_ACTIONS_FLAG,
            &mut fail_flag as *mut SERVICE_FAILURE_ACTIONS_FLAG as *const core::ffi::c_void,
        );
    }

    fn ensure_self_service_recovery() {
        let svc_name = to_wide_null(SERVICE_NAME);
        unsafe {
            let sc_mgr = OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_ALL_ACCESS);
            if sc_mgr.is_null() {
                return;
            }
            let svc = OpenServiceW(sc_mgr, svc_name.as_ptr(), SERVICE_ALL_ACCESS);
            if !svc.is_null() {
                configure_service_recovery(svc);
                let _ = CloseServiceHandle(svc);
            }
            let _ = CloseServiceHandle(sc_mgr);
        }
    }

    fn wait_service_stopped(svc: SC_HANDLE, timeout_ms: u64) {
        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        let mut st: SERVICE_STATUS = unsafe { std::mem::zeroed() };
        while Instant::now() < deadline {
            if unsafe { QueryServiceStatus(svc, &mut st) } == 0 {
                break;
            }
            if st.dwCurrentState == SERVICE_STOPPED {
                break;
            }
            std::thread::sleep(Duration::from_millis(120));
        }
    }

    pub fn install_and_start_service() -> Result<(), String> {
        enable_software_sas_policy();
        let exe_path = std::env::current_exe().map_err(|e| format!("获取当前程序路径失败: {e}"))?;
        let bin_path = format!("\"{}\" --service", exe_path.display());

        let svc_name = to_wide_null(SERVICE_NAME);
        let disp_name = to_wide_null(SERVICE_DISPLAY_NAME);
        let bin_wide = to_wide_null(&bin_path);
        let mut desc_wide = to_wide_null(SERVICE_DESCRIPTION);

        unsafe {
            let sc_mgr = OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_ALL_ACCESS);
            if sc_mgr.is_null() {
                return Err(format!(
                    "无法打开 Windows 服务管理器（请以管理员权限运行），code={}",
                    GetLastError()
                ));
            }

            let mut svc = CreateServiceW(
                sc_mgr,
                svc_name.as_ptr(),
                disp_name.as_ptr(),
                SERVICE_ALL_ACCESS,
                SERVICE_WIN32_OWN_PROCESS,
                SERVICE_AUTO_START,
                SERVICE_ERROR_NORMAL,
                bin_wide.as_ptr(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
            );

            if svc.is_null() {
                let err = GetLastError();
                if err == ERROR_SERVICE_EXISTS {
                    svc = OpenServiceW(sc_mgr, svc_name.as_ptr(), SERVICE_ALL_ACCESS);
                    if svc.is_null() {
                        let e2 = GetLastError();
                        let _ = CloseServiceHandle(sc_mgr);
                        return Err(format!("打开已有系统服务失败 (code={e2})"));
                    }
                    let _ = ChangeServiceConfigW(
                        svc,
                        SERVICE_WIN32_OWN_PROCESS,
                        SERVICE_AUTO_START,
                        SERVICE_ERROR_NORMAL,
                        bin_wide.as_ptr(),
                        std::ptr::null(),
                        std::ptr::null_mut(),
                        std::ptr::null(),
                        std::ptr::null(),
                        std::ptr::null(),
                        disp_name.as_ptr(),
                    );
                } else {
                    let _ = CloseServiceHandle(sc_mgr);
                    return Err(format!("创建系统服务失败 (code={err})"));
                }
            }

            let mut desc = SERVICE_DESCRIPTIONW {
                lpDescription: desc_wide.as_mut_ptr(),
            };
            let _ = ChangeServiceConfig2W(
                svc,
                SERVICE_CONFIG_DESCRIPTION,
                &mut desc as *mut SERVICE_DESCRIPTIONW as *const core::ffi::c_void,
            );
            configure_service_recovery(svc);

            let mut st: SERVICE_STATUS = std::mem::zeroed();
            if QueryServiceStatus(svc, &mut st) != 0 && st.dwCurrentState != SERVICE_RUNNING {
                let _ = StartServiceW(svc, 0, std::ptr::null());
            }

            // Wait briefly until agent.json comes online
            let _ = CloseServiceHandle(svc);
            let _ = CloseServiceHandle(sc_mgr);
        }
        let _ = SERVICE_NO_CHANGE;
        Ok(())
    }

    pub fn stop_and_uninstall_service() -> Result<(), String> {
        let svc_name = to_wide_null(SERVICE_NAME);
        unsafe {
            let sc_mgr = OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_ALL_ACCESS);
            if sc_mgr.is_null() {
                return Err(format!(
                    "无法打开 Windows 服务管理器（请以管理员权限运行），code={}",
                    GetLastError()
                ));
            }
            let svc = OpenServiceW(sc_mgr, svc_name.as_ptr(), SERVICE_ALL_ACCESS);
            if !svc.is_null() {
                let mut st: SERVICE_STATUS = std::mem::zeroed();
                let _ = ControlService(svc, SERVICE_CONTROL_STOP, &mut st);
                wait_service_stopped(svc, 5000);
                let _ = DeleteService(svc);
                let _ = CloseServiceHandle(svc);
            }
            let _ = CloseServiceHandle(sc_mgr);
        }
        let _ = std::fs::remove_file(agent_info_path());
        Ok(())
    }

    pub fn launch_elevated_service_install() -> Result<(), String> {
        let exe_path = std::env::current_exe().map_err(|e| format!("获取当前程序路径失败: {e}"))?;
        let verb = to_wide_null("runas");
        let file = to_wide_null(&exe_path.to_string_lossy());
        let params = to_wide_null("--install-service");
        let ret = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                file.as_ptr(),
                params.as_ptr(),
                std::ptr::null(),
                SW_HIDE,
            )
        };
        if (ret as isize) <= 32 {
            return Err("未获得管理员权限或用户取消了 UAC 授权".to_string());
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod win_impl {
    pub fn run_windows_service() -> Result<(), String> {
        Err("Windows service is only supported on Windows".to_string())
    }
    pub fn run_privileged_agent() -> Result<(), String> {
        Err("Privileged agent is only supported on Windows".to_string())
    }
    pub fn install_and_start_service() -> Result<(), String> {
        Err("Windows service is only supported on Windows".to_string())
    }
    pub fn stop_and_uninstall_service() -> Result<(), String> {
        Err("Windows service is only supported on Windows".to_string())
    }
    pub fn launch_elevated_service_install() -> Result<(), String> {
        Err("Windows service is only supported on Windows".to_string())
    }
}

pub use win_impl::{
    install_and_start_service, launch_elevated_service_install, run_privileged_agent,
    run_windows_service, stop_and_uninstall_service,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipc_auth_ping_capture_and_sas_roundtrip() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let token_raw = [0xABu8; 32];
        let tmp_info = std::env::temp_dir().join(format!(
            "rc-agent-test-{}-{}.json",
            std::process::id(),
            port
        ));
        let info = AgentEndpointInfo {
            port,
            token: hex::encode(token_raw),
            pid: std::process::id(),
        };
        std::fs::write(&tmp_info, serde_json::to_string(&info).unwrap()).unwrap();

        let (worker_tx, worker_rx) = mpsc::channel::<AgentCommand>();
        std::thread::spawn(move || {
            while let Ok(cmd) = worker_rx.recv() {
                match cmd {
                    AgentCommand::CaptureScreen { max_width, reply } => {
                        let w = max_width.min(4).max(2);
                        let h = 2u32;
                        let rgb = vec![0x77u8; (w * h * 3) as usize];
                        let _ = reply.send(Ok((w, h, rgb)));
                    }
                    AgentCommand::KeyAction { reply, .. }
                    | AgentCommand::PointerMove { reply, .. }
                    | AgentCommand::PointerButton { reply, .. }
                    | AgentCommand::PointerWheel { reply, .. }
                    | AgentCommand::TextInput { reply, .. }
                    | AgentCommand::SendSas { reply }
                    | AgentCommand::MarkUserExit { reply }
                    | AgentCommand::ClearUserExit { reply } => {
                        let _ = reply.send(Ok(()));
                    }
                }
            }
        });

        let server_handle = std::thread::spawn(move || {
            if let Ok((stream, _)) = listener.accept() {
                handle_agent_connection(stream, token_raw.to_vec(), worker_tx);
            }
        });

        let mut client = PrivilegedAgentClient::new();
        assert!(client.is_available_cached(&tmp_info));

        let mut cap_req = [0u8; 5];
        cap_req[0] = OP_CAPTURE_SCREEN;
        cap_req[1..5].copy_from_slice(&4u32.to_be_bytes());
        let cap_resp = client.request_with_path(&tmp_info, &cap_req).unwrap();
        assert_eq!(cap_resp[0], RESP_OK);
        assert_eq!(
            u32::from_be_bytes([cap_resp[1], cap_resp[2], cap_resp[3], cap_resp[4]]),
            4
        );
        assert_eq!(
            u32::from_be_bytes([cap_resp[5], cap_resp[6], cap_resp[7], cap_resp[8]]),
            2
        );
        assert_eq!(cap_resp.len(), 9 + 4 * 2 * 3);

        let sas_resp = client.request_with_path(&tmp_info, &[OP_SEND_SAS]).unwrap();
        assert_eq!(sas_resp, vec![RESP_OK]);

        drop(client);
        let _ = server_handle.join();
        let _ = std::fs::remove_file(&tmp_info);
    }
}
