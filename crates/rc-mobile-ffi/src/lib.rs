use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use rc_core::config::{AppConfig, ControlRecord, ImageQualityPreset, SavedDevice, StorageManager};
use rc_core::file_transfer::{TransferDirection, TransferStatus};
use rc_core::net::{
    spawn_network_engine, AccountDeviceItem, LinkMode, SharedAppState, UiCommand,
};
use rc_core::platform::{ControllerOnlyHostPlatform, MemoryClipboardBridge};
use rc_core::protocol::{MonitorInfo, PeerMessage, RemoteFileEntry};
use serde::Serialize;
use tokio::sync::mpsc;

struct MobileRuntime {
    shared: Arc<Mutex<SharedAppState>>,
    storage: Arc<StorageManager>,
    host: Arc<ControllerOnlyHostPlatform>,
    clipboard: Arc<MemoryClipboardBridge>,
    cmd_tx: mpsc::UnboundedSender<UiCommand>,
    last_toast_text: Mutex<String>,
    toast_seq: AtomicU64,
}

static RUNTIME: OnceLock<MobileRuntime> = OnceLock::new();

#[repr(C)]
pub struct RcFrameHandle {
    pub seq: u32,
    pub width: u32,
    pub height: u32,
    pub data_len: usize,
    pub data_ptr: *mut u8,
    pub capacity: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MobileTransferItem {
    transfer_id: u32,
    direction: String,
    file_name: String,
    total_bytes: u64,
    transferred_bytes: u64,
    status: String,
    error_message: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MobileViewerSnapshot {
    peer_id: String,
    peer_id_formatted: String,
    peer_name: String,
    link_mode: String,
    link_mode_label: String,
    rtt_ms: u64,
    fps: u32,
    remote_width: u32,
    remote_height: u32,
    peer_local_owner_busy: bool,
    status_text: String,
    latest_frame_seq: u32,
    clipboard_sync_enabled: bool,
    monitors: Vec<MonitorInfo>,
    active_monitor: i32,
    audio_enabled: bool,
    capture_backend: String,
    codec_name: String,
    bitrate_kbps: u32,
    prefer_h264: bool,
    reconnecting: bool,
    reconnect_attempt: u8,
    reconnect_max_attempts: u8,
    remote_path: String,
    remote_entries: Vec<RemoteFileEntry>,
    remote_loading: bool,
    remote_error: Option<String>,
    transfers: Vec<MobileTransferItem>,
    p2p_diag: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MobileStateSnapshot {
    device_id: String,
    device_id_formatted: String,
    device_name: String,
    server_host: String,
    http_port: u16,
    signal_port: u16,
    relay_port: u16,
    force_relay: bool,
    p2p_timeout_ms: u64,
    quality_preset: u8,
    quality_label: String,
    auth_username: String,
    logged_in: bool,
    auth_loading: bool,
    auth_error: Option<String>,
    signal_connected: bool,
    server_impl: String,
    public_tcp_addr: String,
    public_udp_addr: String,
    local_udp_port: u16,
    local_candidates: Vec<String>,
    last_p2p_diag: String,
    connecting_hint: Option<String>,
    toast_message: Option<String>,
    toast_seq: u64,
    online_peers: HashMap<String, String>,
    saved_devices: Vec<SavedDevice>,
    account_devices: Vec<AccountDeviceItem>,
    account_devices_loading: bool,
    history: Vec<ControlRecord>,
    viewer: Option<MobileViewerSnapshot>,
    remote_clipboard_seq: u64,
}

unsafe fn c_str_to_string(ptr: *const c_char) -> String {
    if ptr.is_null() {
        return String::new();
    }
    CStr::from_ptr(ptr).to_string_lossy().into_owned()
}

fn string_to_c_char(s: String) -> *mut c_char {
    match CString::new(s) {
        Ok(cs) => cs.into_raw(),
        Err(_) => {
            let cleaned = "{}".to_string();
            CString::new(cleaned).map(|c| c.into_raw()).unwrap_or(std::ptr::null_mut())
        }
    }
}

fn preset_from_index(idx: u8) -> ImageQualityPreset {
    match idx {
        0 => ImageQualityPreset::Smooth,
        1 => ImageQualityPreset::Balanced,
        2 => ImageQualityPreset::High,
        3 => ImageQualityPreset::Ultra4K,
        4 => ImageQualityPreset::Original8K,
        _ => ImageQualityPreset::Balanced,
    }
}

fn preset_to_index(preset: ImageQualityPreset) -> u8 {
    match preset {
        ImageQualityPreset::Smooth => 0,
        ImageQualityPreset::Balanced => 1,
        ImageQualityPreset::High => 2,
        ImageQualityPreset::Ultra4K => 3,
        ImageQualityPreset::Original8K => 4,
    }
}

/// Initializes the Rust core network engine in controller-only mobile mode.
/// Safe to call multiple times; subsequent calls return 0 immediately.
#[no_mangle]
pub extern "C" fn rc_mobile_init(
    data_dir: *const c_char,
    os_name: *const c_char,
    device_name: *const c_char,
) -> i32 {
    if RUNTIME.get().is_some() {
        return 0;
    }

    let data_dir_str = unsafe { c_str_to_string(data_dir) };
    let os_name_str = unsafe { c_str_to_string(os_name) };
    let device_name_str = unsafe { c_str_to_string(device_name) };

    let custom_dir = if data_dir_str.trim().is_empty() {
        None
    } else {
        Some(PathBuf::from(data_dir_str.trim()))
    };
    let storage = Arc::new(StorageManager::new(custom_dir));
    let mut cfg = storage.load_config();
    if !device_name_str.trim().is_empty()
        && (cfg.device_name.trim().is_empty() || cfg.device_name == "我的电脑")
    {
        cfg.device_name = device_name_str.trim().to_string();
        let _ = storage.save_config(&cfg);
    }
    let history = storage.load_history();

    let shared = Arc::new(Mutex::new(SharedAppState {
        config: cfg,
        history,
        signal_connected: false,
        server_impl: String::new(),
        public_tcp_addr: String::new(),
        public_udp_addr: String::new(),
        local_udp_port: 0,
        local_candidates: Vec::new(),
        last_p2p_diag: String::new(),
        online_peers: HashMap::new(),
        account_devices: Vec::new(),
        account_devices_loading: false,
        toast_message: None,
        connecting_hint: None,
        auth_loading: false,
        auth_error: None,
        viewer: None,
        incoming: None,
        repaint_callback: None,
    }));

    let host_label = if os_name_str.trim().is_empty() {
        if cfg!(target_os = "android") {
            "Android".to_string()
        } else if cfg!(target_os = "ios") {
            "iOS".to_string()
        } else {
            "Mobile".to_string()
        }
    } else {
        os_name_str.trim().to_string()
    };

    let host = Arc::new(ControllerOnlyHostPlatform::new(host_label));
    let clipboard = Arc::new(MemoryClipboardBridge::new());
    let cmd_tx = spawn_network_engine(
        shared.clone(),
        storage.clone(),
        host.clone(),
        clipboard.clone(),
    );

    let rt = MobileRuntime {
        shared,
        storage,
        host,
        clipboard,
        cmd_tx,
        last_toast_text: Mutex::new(String::new()),
        toast_seq: AtomicU64::new(0),
    };
    let _ = RUNTIME.set(rt);
    0
}

#[no_mangle]
pub extern "C" fn rc_mobile_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        unsafe {
            let _ = CString::from_raw(ptr);
        }
    }
}

#[no_mangle]
pub extern "C" fn rc_mobile_get_state_json() -> *mut c_char {
    let Some(rt) = RUNTIME.get() else {
        return string_to_c_char("{\"error\":\"not_initialized\"}".to_string());
    };

    let snapshot = {
        let st = rt.shared.lock().unwrap();
        let toast_message = st.toast_message.as_ref().map(|(msg, _)| msg.clone());
        if let Some(ref cur_toast) = toast_message {
            if let Ok(mut last) = rt.last_toast_text.lock() {
                if *last != *cur_toast {
                    *last = cur_toast.clone();
                    rt.toast_seq.fetch_add(1, Ordering::Relaxed);
                }
            }
        }

        let viewer = st.viewer.as_ref().map(|v| {
            let link_mode = match &v.link_mode {
                LinkMode::Negotiating => "negotiating".to_string(),
                LinkMode::P2pDirect(_) => "p2p".to_string(),
                LinkMode::TcpRelay => "relay".to_string(),
            };
            let transfers = v
                .file_manager
                .transfers
                .iter()
                .map(|t| MobileTransferItem {
                    transfer_id: t.transfer_id,
                    direction: match t.direction {
                        TransferDirection::Download => "download".to_string(),
                        TransferDirection::Upload => "upload".to_string(),
                    },
                    file_name: t.file_name.clone(),
                    total_bytes: t.total_size,
                    transferred_bytes: t.transferred_bytes,
                    status: match t.status {
                        TransferStatus::Pending | TransferStatus::Active => {
                            "in_progress".to_string()
                        }
                        TransferStatus::Completed => "completed".to_string(),
                        TransferStatus::Failed => "failed".to_string(),
                        TransferStatus::Cancelled => "cancelled".to_string(),
                    },
                    error_message: if t.status == TransferStatus::Failed && !t.message.is_empty() {
                        Some(t.message.clone())
                    } else {
                        None
                    },
                })
                .collect();
            MobileViewerSnapshot {
                peer_id: v.peer_id.clone(),
                peer_id_formatted: AppConfig::format_device_id(&v.peer_id),
                peer_name: v.peer_name.clone(),
                link_mode,
                link_mode_label: v.link_mode.label(),
                rtt_ms: v.rtt_ms,
                fps: v.fps,
                remote_width: v.remote_width,
                remote_height: v.remote_height,
                peer_local_owner_busy: v.peer_local_owner_busy,
                status_text: v.status_text.clone(),
                latest_frame_seq: v.latest_frame.as_ref().map(|(s, _)| *s).unwrap_or(0),
                clipboard_sync_enabled: v.file_manager.clipboard_sync_enabled,
                monitors: v.monitors.clone(),
                active_monitor: v.active_monitor,
                audio_enabled: v.audio_enabled,
                capture_backend: v.capture_backend.clone(),
                codec_name: v.codec_name.clone(),
                bitrate_kbps: v.bitrate_kbps,
                prefer_h264: v.prefer_h264,
                reconnecting: v.reconnecting,
                reconnect_attempt: v.reconnect_attempt,
                reconnect_max_attempts: v.reconnect_max_attempts,
                remote_path: v.file_manager.remote_path.clone(),
                remote_entries: v.file_manager.remote_entries.clone(),
                remote_loading: v.file_manager.remote_loading,
                remote_error: v.file_manager.remote_error.clone(),
                transfers,
                p2p_diag: v.p2p_diag.clone(),
            }
        });

        let history_slice: Vec<ControlRecord> = st.history.iter().take(100).cloned().collect();

        MobileStateSnapshot {
            device_id: st.config.device_id.clone(),
            device_id_formatted: AppConfig::format_device_id(&st.config.device_id),
            device_name: st.config.device_name.clone(),
            server_host: st.config.server_host.clone(),
            http_port: st.config.http_port,
            signal_port: st.config.signal_port,
            relay_port: st.config.relay_port,
            force_relay: st.config.force_relay,
            p2p_timeout_ms: st.config.p2p_timeout_ms,
            quality_preset: preset_to_index(st.config.quality_preset),
            quality_label: st.config.quality_preset.short_label().to_string(),
            auth_username: st.config.auth_username.clone(),
            logged_in: !st.config.auth_token.trim().is_empty(),
            auth_loading: st.auth_loading,
            auth_error: st.auth_error.clone(),
            signal_connected: st.signal_connected,
            server_impl: st.server_impl.clone(),
            public_tcp_addr: st.public_tcp_addr.clone(),
            public_udp_addr: st.public_udp_addr.clone(),
            local_udp_port: st.local_udp_port,
            local_candidates: st.local_candidates.clone(),
            last_p2p_diag: st.last_p2p_diag.clone(),
            connecting_hint: st.connecting_hint.clone(),
            toast_message,
            toast_seq: rt.toast_seq.load(Ordering::Relaxed),
            online_peers: st.online_peers.clone(),
            saved_devices: st.config.saved_devices.clone(),
            account_devices: st.account_devices.clone(),
            account_devices_loading: st.account_devices_loading,
            history: history_slice,
            viewer,
            remote_clipboard_seq: rt.clipboard.peek_remote_seq(),
        }
    };

    let json = serde_json::to_string(&snapshot).unwrap_or_else(|_| "{}".to_string());
    string_to_c_char(json)
}

#[no_mangle]
pub extern "C" fn rc_mobile_login(
    server_host: *const c_char,
    http_port: u16,
    signal_port: u16,
    username: *const c_char,
    password: *const c_char,
) -> i32 {
    let Some(rt) = RUNTIME.get() else {
        return -1;
    };
    let host = unsafe { c_str_to_string(server_host) }.trim().to_string();
    let user = unsafe { c_str_to_string(username) }.trim().to_string();
    let pass = unsafe { c_str_to_string(password) };
    if host.is_empty() || user.is_empty() || pass.is_empty() {
        return -2;
    }
    let eff_http = if http_port == 0 { 21115 } else { http_port };
    let eff_sig = if signal_port == 0 { 21116 } else { signal_port };
    match rt.cmd_tx.send(UiCommand::AccountLogin {
        server_host: host,
        http_port: eff_http,
        signal_port: eff_sig,
        username: user,
        password: pass,
    }) {
        Ok(_) => 0,
        Err(_) => -3,
    }
}

#[no_mangle]
pub extern "C" fn rc_mobile_logout() -> i32 {
    let Some(rt) = RUNTIME.get() else {
        return -1;
    };
    match rt.cmd_tx.send(UiCommand::AccountLogout) {
        Ok(_) => 0,
        Err(_) => -2,
    }
}

#[no_mangle]
pub extern "C" fn rc_mobile_update_network_config(
    server_host: *const c_char,
    http_port: u16,
    force_relay: i32,
    quality_preset: i32,
) -> i32 {
    let Some(rt) = RUNTIME.get() else {
        return -1;
    };
    let host = unsafe { c_str_to_string(server_host) }.trim().to_string();
    let mut reconnect = false;
    {
        let mut st = rt.shared.lock().unwrap();
        if !host.is_empty() && st.config.server_host != host {
            st.config.server_host = host;
            reconnect = true;
        }
        if http_port > 0 && st.config.http_port != http_port {
            st.config.http_port = http_port;
            reconnect = true;
        }
        if force_relay >= 0 {
            st.config.force_relay = force_relay != 0;
        }
        if (0..=4).contains(&quality_preset) {
            st.config.quality_preset = preset_from_index(quality_preset as u8);
        }
        let _ = rt.storage.save_config(&st.config);
    }
    if reconnect {
        let _ = rt.cmd_tx.send(UiCommand::ReconnectSignal);
    }
    0
}

#[no_mangle]
pub extern "C" fn rc_mobile_refresh_devices() -> i32 {
    let Some(rt) = RUNTIME.get() else {
        return -1;
    };
    let _ = rt.cmd_tx.send(UiCommand::RefreshOnlinePeers);
    let _ = rt.cmd_tx.send(UiCommand::RefreshAccountDevices);
    0
}

#[no_mangle]
pub extern "C" fn rc_mobile_update_device_remark(
    device_id: *const c_char,
    remark: *const c_char,
) -> i32 {
    let Some(rt) = RUNTIME.get() else {
        return -1;
    };
    let id = AppConfig::normalize_device_id(&unsafe { c_str_to_string(device_id) });
    let rem = unsafe { c_str_to_string(remark) };
    if id.is_empty() {
        return -2;
    }
    match rt.cmd_tx.send(UiCommand::UpdateAccountDeviceRemark {
        device_id: id,
        remark: rem,
    }) {
        Ok(_) => 0,
        Err(_) => -3,
    }
}

#[no_mangle]
pub extern "C" fn rc_mobile_unbind_device(device_id: *const c_char) -> i32 {
    let Some(rt) = RUNTIME.get() else {
        return -1;
    };
    let id = AppConfig::normalize_device_id(&unsafe { c_str_to_string(device_id) });
    if id.is_empty() {
        return -2;
    }
    match rt.cmd_tx.send(UiCommand::UnbindAccountDevice { device_id: id }) {
        Ok(_) => 0,
        Err(_) => -3,
    }
}

#[no_mangle]
pub extern "C" fn rc_mobile_remove_saved_device(device_id: *const c_char) -> i32 {
    let Some(rt) = RUNTIME.get() else {
        return -1;
    };
    let id = AppConfig::normalize_device_id(&unsafe { c_str_to_string(device_id) });
    if id.is_empty() {
        return -2;
    }
    let mut st = rt.shared.lock().unwrap();
    st.config.saved_devices.retain(|d| d.device_id != id);
    let _ = rt.storage.save_config(&st.config);
    0
}

#[no_mangle]
pub extern "C" fn rc_mobile_clear_history() -> i32 {
    let Some(rt) = RUNTIME.get() else {
        return -1;
    };
    rt.storage.clear_history();
    let mut st = rt.shared.lock().unwrap();
    st.history.clear();
    0
}

#[no_mangle]
pub extern "C" fn rc_mobile_connect(
    target_id: *const c_char,
    raw_code: *const c_char,
) -> i32 {
    let Some(rt) = RUNTIME.get() else {
        return -1;
    };
    let id = AppConfig::normalize_device_id(&unsafe { c_str_to_string(target_id) });
    let code = unsafe { c_str_to_string(raw_code) }.trim().to_string();
    if id.len() != 9 {
        return -2;
    }
    match rt.cmd_tx.send(UiCommand::StartRemoteControl {
        target_id: id,
        raw_code: code,
    }) {
        Ok(_) => 0,
        Err(_) => -3,
    }
}

#[no_mangle]
pub extern "C" fn rc_mobile_disconnect() -> i32 {
    let Some(rt) = RUNTIME.get() else {
        return -1;
    };
    match rt.cmd_tx.send(UiCommand::DisconnectViewer) {
        Ok(_) => 0,
        Err(_) => -2,
    }
}

#[no_mangle]
pub extern "C" fn rc_mobile_send_pointer_move(norm_x: f32, norm_y: f32) -> i32 {
    let Some(rt) = RUNTIME.get() else {
        return -1;
    };
    let x = norm_x.clamp(0.0, 1.0);
    let y = norm_y.clamp(0.0, 1.0);
    match rt
        .cmd_tx
        .send(UiCommand::SendViewerMsg(PeerMessage::PointerMove {
            norm_x: x,
            norm_y: y,
        })) {
        Ok(_) => 0,
        Err(_) => -2,
    }
}

#[no_mangle]
pub extern "C" fn rc_mobile_send_pointer_button(
    norm_x: f32,
    norm_y: f32,
    button: u8,
    pressed: i32,
) -> i32 {
    let Some(rt) = RUNTIME.get() else {
        return -1;
    };
    let x = norm_x.clamp(0.0, 1.0);
    let y = norm_y.clamp(0.0, 1.0);
    match rt
        .cmd_tx
        .send(UiCommand::SendViewerMsg(PeerMessage::PointerButton {
            norm_x: x,
            norm_y: y,
            button,
            pressed: pressed != 0,
        })) {
        Ok(_) => 0,
        Err(_) => -2,
    }
}

#[no_mangle]
pub extern "C" fn rc_mobile_send_pointer_wheel(delta_y: i32) -> i32 {
    let Some(rt) = RUNTIME.get() else {
        return -1;
    };
    match rt
        .cmd_tx
        .send(UiCommand::SendViewerMsg(PeerMessage::PointerWheel {
            delta_y,
        })) {
        Ok(_) => 0,
        Err(_) => -2,
    }
}

#[no_mangle]
pub extern "C" fn rc_mobile_send_key_action(vk_code: u16, pressed: i32) -> i32 {
    let Some(rt) = RUNTIME.get() else {
        return -1;
    };
    match rt
        .cmd_tx
        .send(UiCommand::SendViewerMsg(PeerMessage::KeyAction {
            vk_code,
            pressed: pressed != 0,
        })) {
        Ok(_) => 0,
        Err(_) => -2,
    }
}

#[no_mangle]
pub extern "C" fn rc_mobile_send_text_input(text: *const c_char) -> i32 {
    let Some(rt) = RUNTIME.get() else {
        return -1;
    };
    let s = unsafe { c_str_to_string(text) };
    if s.is_empty() {
        return 0;
    }
    match rt
        .cmd_tx
        .send(UiCommand::SendViewerMsg(PeerMessage::TextInput { text: s }))
    {
        Ok(_) => 0,
        Err(_) => -2,
    }
}

#[no_mangle]
pub extern "C" fn rc_mobile_send_ctrl_alt_del() -> i32 {
    let Some(rt) = RUNTIME.get() else {
        return -1;
    };
    match rt
        .cmd_tx
        .send(UiCommand::SendViewerMsg(PeerMessage::SendCtrlAltDel))
    {
        Ok(_) => 0,
        Err(_) => -2,
    }
}

#[no_mangle]
pub extern "C" fn rc_mobile_send_lock_screen() -> i32 {
    let Some(rt) = RUNTIME.get() else {
        return -1;
    };
    match rt
        .cmd_tx
        .send(UiCommand::SendViewerMsg(PeerMessage::LockScreen))
    {
        Ok(_) => 0,
        Err(_) => -2,
    }
}

#[no_mangle]
pub extern "C" fn rc_mobile_set_cursor_overlay(show_dot: i32) -> i32 {
    let Some(rt) = RUNTIME.get() else {
        return -1;
    };
    match rt
        .cmd_tx
        .send(UiCommand::SendViewerMsg(PeerMessage::SetCursorOverlay {
            show_dot: show_dot != 0,
        })) {
        Ok(_) => 0,
        Err(_) => -2,
    }
}

#[no_mangle]
pub extern "C" fn rc_mobile_set_monitor(monitor_index: i32) -> i32 {
    let Some(rt) = RUNTIME.get() else {
        return -1;
    };
    match rt
        .cmd_tx
        .send(UiCommand::SendViewerMsg(PeerMessage::SetMonitor {
            monitor_index,
        })) {
        Ok(_) => 0,
        Err(_) => -2,
    }
}

#[no_mangle]
pub extern "C" fn rc_mobile_set_audio_enabled(enabled: i32) -> i32 {
    let Some(rt) = RUNTIME.get() else {
        return -1;
    };
    match rt
        .cmd_tx
        .send(UiCommand::SendViewerMsg(PeerMessage::SetAudioEnabled {
            enabled: enabled != 0,
        })) {
        Ok(_) => 0,
        Err(_) => -2,
    }
}

/// Pops one decoded 24 kHz mono PCM16 audio chunk into `out_samples` (up to `max_samples`).
/// Returns the number of i16 samples written, 0 if queue is empty, or negative on error.
#[no_mangle]
pub extern "C" fn rc_mobile_take_audio_pcm(out_samples: *mut i16, max_samples: usize) -> i32 {
    if out_samples.is_null() || max_samples == 0 {
        return -1;
    }
    let Some(rt) = RUNTIME.get() else {
        return -2;
    };
    let chunk_opt = {
        let mut st = rt.shared.lock().unwrap();
        st.viewer
            .as_mut()
            .and_then(|v| v.audio_pcm_queue.pop_front())
    };
    let Some(chunk) = chunk_opt else {
        return 0;
    };
    let count = chunk.len().min(max_samples);
    unsafe {
        std::ptr::copy_nonoverlapping(chunk.as_ptr(), out_samples, count);
    }
    count as i32
}

#[no_mangle]
pub extern "C" fn rc_mobile_set_video_codec(prefer_h264: i32) -> i32 {
    let Some(rt) = RUNTIME.get() else {
        return -1;
    };
    match rt
        .cmd_tx
        .send(UiCommand::SendViewerMsg(PeerMessage::SetVideoCodec {
            prefer_h264: prefer_h264 != 0,
        })) {
        Ok(_) => 0,
        Err(_) => -2,
    }
}

#[no_mangle]
pub extern "C" fn rc_mobile_file_list_remote(path: *const c_char) -> i32 {
    let Some(rt) = RUNTIME.get() else {
        return -1;
    };
    let p = unsafe { c_str_to_string(path) };
    match rt.cmd_tx.send(UiCommand::FileListRemote { path: p }) {
        Ok(_) => 0,
        Err(_) => -2,
    }
}

#[no_mangle]
pub extern "C" fn rc_mobile_file_download(
    remote_path: *const c_char,
    local_dir: *const c_char,
) -> i32 {
    let Some(rt) = RUNTIME.get() else {
        return -1;
    };
    let rpath = unsafe { c_str_to_string(remote_path) };
    let ldir = unsafe { c_str_to_string(local_dir) };
    if rpath.trim().is_empty() || ldir.trim().is_empty() {
        return -2;
    }
    match rt.cmd_tx.send(UiCommand::FileDownload {
        remote_path: rpath,
        local_dir: PathBuf::from(ldir),
    }) {
        Ok(_) => 0,
        Err(_) => -3,
    }
}

#[no_mangle]
pub extern "C" fn rc_mobile_file_upload(
    local_path: *const c_char,
    remote_dir: *const c_char,
) -> i32 {
    let Some(rt) = RUNTIME.get() else {
        return -1;
    };
    let lpath = unsafe { c_str_to_string(local_path) };
    let rdir = unsafe { c_str_to_string(remote_dir) };
    if lpath.trim().is_empty() {
        return -2;
    }
    match rt.cmd_tx.send(UiCommand::FileUpload {
        local_path: PathBuf::from(lpath),
        remote_dir: rdir,
    }) {
        Ok(_) => 0,
        Err(_) => -3,
    }
}

#[no_mangle]
pub extern "C" fn rc_mobile_file_cancel(transfer_id: u32) -> i32 {
    let Some(rt) = RUNTIME.get() else {
        return -1;
    };
    match rt.cmd_tx.send(UiCommand::FileCancel { transfer_id }) {
        Ok(_) => 0,
        Err(_) => -2,
    }
}

#[no_mangle]
pub extern "C" fn rc_mobile_set_quality(preset_idx: u8) -> i32 {
    let Some(rt) = RUNTIME.get() else {
        return -1;
    };
    let preset = preset_from_index(preset_idx);
    {
        let mut st = rt.shared.lock().unwrap();
        st.config.quality_preset = preset;
        let _ = rt.storage.save_config(&st.config);
    }
    match rt
        .cmd_tx
        .send(UiCommand::SendViewerMsg(PeerMessage::SetQuality { preset }))
    {
        Ok(_) => 0,
        Err(_) => -2,
    }
}

#[no_mangle]
pub extern "C" fn rc_mobile_set_local_ips(ips_csv: *const c_char) -> i32 {
    let Some(rt) = RUNTIME.get() else {
        return -1;
    };
    let raw = unsafe { c_str_to_string(ips_csv) };
    let ips: Vec<std::net::IpAddr> = raw
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<std::net::IpAddr>().ok())
        .collect();
    rt.host.set_local_ips(ips);
    0
}

#[no_mangle]
pub extern "C" fn rc_mobile_set_frame_rate(max_fps: u8) -> i32 {
    let Some(rt) = RUNTIME.get() else {
        return -1;
    };
    let clamped = max_fps.clamp(15, 120);
    match rt
        .cmd_tx
        .send(UiCommand::SendViewerMsg(PeerMessage::SetFrameRate {
            max_fps: clamped,
        })) {
        Ok(_) => 0,
        Err(_) => -2,
    }
}

#[no_mangle]
pub extern "C" fn rc_mobile_push_clipboard_text(text: *const c_char) -> i32 {
    let Some(rt) = RUNTIME.get() else {
        return -1;
    };
    let s = unsafe { c_str_to_string(text) };
    if s.is_empty() {
        return 0;
    }
    rt.clipboard.push_local_text(s);
    0
}

#[no_mangle]
pub extern "C" fn rc_mobile_take_remote_clipboard_text() -> *mut c_char {
    let Some(rt) = RUNTIME.get() else {
        return std::ptr::null_mut();
    };
    match rt.clipboard.take_remote_text() {
        Some((_seq, text)) => string_to_c_char(text),
        None => std::ptr::null_mut(),
    }
}

/// Takes the latest decoded RGBA8888 frame if its sequence number differs from `last_seen_seq`.
/// Returns 1 when a new frame was written into `out_frame` (caller must call `rc_mobile_free_frame`),
/// 0 when no newer frame is ready, or a negative error code.
#[no_mangle]
pub extern "C" fn rc_mobile_take_latest_frame(
    last_seen_seq: u32,
    out_frame: *mut RcFrameHandle,
) -> i32 {
    if out_frame.is_null() {
        return -1;
    }
    let Some(rt) = RUNTIME.get() else {
        return -2;
    };

    let taken = {
        let mut st = rt.shared.lock().unwrap();
        let Some(v) = st.viewer.as_mut() else {
            return 0;
        };
        let is_newer = v
            .latest_frame
            .as_ref()
            .map(|(seq, _)| *seq != last_seen_seq)
            .unwrap_or(false);
        if is_newer {
            v.latest_frame.take()
        } else {
            None
        }
    };

    let Some((seq, frame)) = taken else {
        return 0;
    };

    let mut rgba = frame.rgba;
    let data_ptr = rgba.as_mut_ptr();
    let data_len = rgba.len();
    let capacity = rgba.capacity();
    std::mem::forget(rgba);

    unsafe {
        (*out_frame).seq = seq;
        (*out_frame).width = frame.width;
        (*out_frame).height = frame.height;
        (*out_frame).data_len = data_len;
        (*out_frame).data_ptr = data_ptr;
        (*out_frame).capacity = capacity;
    }
    1
}

#[no_mangle]
pub extern "C" fn rc_mobile_free_frame(frame: *mut RcFrameHandle) {
    if frame.is_null() {
        return;
    }
    unsafe {
        let ptr = (*frame).data_ptr;
        let len = (*frame).data_len;
        let cap = (*frame).capacity;
        if !ptr.is_null() && cap > 0 {
            let _ = Vec::from_raw_parts(ptr, len, cap);
        }
        (*frame).data_ptr = std::ptr::null_mut();
        (*frame).data_len = 0;
        (*frame).capacity = 0;
        (*frame).width = 0;
        (*frame).height = 0;
        (*frame).seq = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CString;

    #[test]
    fn ffi_init_state_and_clipboard_roundtrip() {
        let tmp = std::env::temp_dir().join(format!("rc_mobile_ffi_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp);
        let dir_c = CString::new(tmp.to_string_lossy().as_ref()).unwrap();
        let os_c = CString::new("Android 15").unwrap();
        let name_c = CString::new("Pixel Test").unwrap();

        assert_eq!(
            rc_mobile_init(dir_c.as_ptr(), os_c.as_ptr(), name_c.as_ptr()),
            0
        );

        let json_ptr = rc_mobile_get_state_json();
        assert!(!json_ptr.is_null());
        let json_str = unsafe { CStr::from_ptr(json_ptr).to_string_lossy().into_owned() };
        rc_mobile_free_string(json_ptr);

        let parsed: serde_json::Value = serde_json::from_str(&json_str).unwrap();
        assert_eq!(parsed["deviceId"].as_str().unwrap().len(), 9);
        assert_eq!(parsed["loggedIn"].as_bool().unwrap(), false);

        let clip_c = CString::new("hello from mobile").unwrap();
        assert_eq!(rc_mobile_push_clipboard_text(clip_c.as_ptr()), 0);

        let mut frame = RcFrameHandle {
            seq: 0,
            width: 0,
            height: 0,
            data_len: 0,
            data_ptr: std::ptr::null_mut(),
            capacity: 0,
        };
        assert_eq!(rc_mobile_take_latest_frame(0, &mut frame as *mut _), 0);
        rc_mobile_free_frame(&mut frame as *mut _);

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
