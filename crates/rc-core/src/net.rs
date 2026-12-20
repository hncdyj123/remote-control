use chrono::Local;
use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, SocketAddr, UdpSocket as StdUdpSocket};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, UdpSocket};
use tokio::sync::{mpsc, watch, Notify};
use tracing::{info, warn};
use uuid::Uuid;

use crate::audio::{
    decode_ima_adpcm_block, encode_ima_adpcm_block, AUDIO_CHANNELS, AUDIO_SAMPLE_RATE,
};
use crate::config::{AppConfig, ControlRecord, ImageQualityPreset, StorageManager};
use crate::crypto::{build_auth_proof, verify_incoming_auth, KeyExchangePair, SessionCipher};
use crate::file_transfer::{
    list_directory, resolve_virtual_path, IncomingFileStream, OutgoingFileStream,
    SessionFileEngine, TransferDirection, TransferProgressItem, TransferStatus,
    CLIPBOARD_AUTO_PULL_MAX_BYTES,
};
use crate::platform::{
    clipboard_stage_dir, now_ms, AudioCapturer, CapturedFrame, ClipboardFactory, ClipboardPayload,
    ClipboardWatcherAdapter, DecodedFrame, FrameCapturer, HostPlatform,
};
use crate::protocol::{
    session_tag_u32, ClipboardFileMeta, MonitorInfo, PeerMessage, RelayHandshakePacket,
    RemoteFileEntry, SignalMessage, UdpProbePacket, MAX_RELAY_FRAME_LEN, MAX_SIGNAL_FRAME_LEN,
    UDP_CHUNK_PAYLOAD_MAX, UDP_MAGIC, UDP_PKT_DATA_CHUNK, UDP_PKT_PUNCH_PING, UDP_PKT_PUNCH_PONG,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkMode {
    Negotiating,
    P2pDirect(String),
    TcpRelay,
}

impl LinkMode {
    pub fn label(&self) -> String {
        match self {
            Self::Negotiating => "打洞协商中...".to_string(),
            Self::P2pDirect(_) => "P2P 直连".to_string(),
            Self::TcpRelay => "中继转发".to_string(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct FileManagerUiState {
    pub open: bool,
    pub remote_path: String,
    pub remote_entries: Vec<RemoteFileEntry>,
    pub remote_loading: bool,
    pub remote_error: Option<String>,
    pub transfers: Vec<TransferProgressItem>,
    pub clipboard_sync_enabled: bool,
    pub pending_remote_clip_files: Option<(u32, Vec<ClipboardFileMeta>)>,
    pub clip_status_hint: Option<String>,
}

impl Default for FileManagerUiState {
    fn default() -> Self {
        Self {
            open: false,
            remote_path: String::new(),
            remote_entries: Vec::new(),
            remote_loading: false,
            remote_error: None,
            transfers: Vec::new(),
            clipboard_sync_enabled: true,
            pending_remote_clip_files: None,
            clip_status_hint: None,
        }
    }
}

pub struct ViewerSessionView {
    pub peer_id: String,
    pub peer_name: String,
    pub link_mode: LinkMode,
    pub rtt_ms: u64,
    pub fps: u32,
    pub remote_width: u32,
    pub remote_height: u32,
    pub peer_local_owner_busy: bool,
    pub latest_frame: Option<(u32, DecodedFrame)>,
    pub latest_h264: Option<(u32, u32, u32, bool, Vec<u8>)>,
    pub status_text: String,
    pub file_manager: FileManagerUiState,
    pub monitors: Vec<MonitorInfo>,
    pub active_monitor: i32,
    pub audio_enabled: bool,
    pub audio_pcm_queue: VecDeque<Vec<i16>>,
    pub capture_backend: String,
    pub codec_name: String,
    pub bitrate_kbps: u32,
    pub prefer_h264: bool,
    pub reconnecting: bool,
    pub reconnect_attempt: u8,
    pub reconnect_max_attempts: u8,
    pub p2p_diag: String,
}

pub struct IncomingSessionView {
    pub controller_id: String,
    pub controller_name: String,
    pub auth_type_label: String,
    pub link_mode: LinkMode,
    pub local_owner_yielding: bool,
    pub started_at_instant: Instant,
}

fn default_true_bool() -> bool {
    true
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountDeviceItem {
    pub device_id: String,
    #[serde(default)]
    pub device_name: String,
    #[serde(default)]
    pub os_name: String,
    #[serde(default)]
    pub owner_username: String,
    #[serde(default)]
    pub online: bool,
    #[serde(default = "default_true_bool")]
    pub enabled: bool,
    #[serde(default)]
    pub last_seen_ms: u64,
    #[serde(default)]
    pub remark: String,
}

pub struct SharedAppState {
    pub config: AppConfig,
    pub history: Vec<ControlRecord>,
    pub signal_connected: bool,
    pub server_impl: String,
    pub public_tcp_addr: String,
    pub public_udp_addr: String,
    pub local_udp_port: u16,
    pub local_candidates: Vec<String>,
    pub last_p2p_diag: String,
    pub online_peers: HashMap<String, String>,
    pub account_devices: Vec<AccountDeviceItem>,
    pub account_devices_loading: bool,
    pub toast_message: Option<(String, Instant)>,
    pub connecting_hint: Option<String>,
    pub auth_loading: bool,
    pub auth_error: Option<String>,
    pub viewer: Option<ViewerSessionView>,
    pub incoming: Option<IncomingSessionView>,
    pub repaint_callback: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl SharedAppState {
    pub fn push_toast(&mut self, msg: impl Into<String>) {
        self.toast_message = Some((msg.into(), Instant::now()));
        self.request_repaint();
    }

    pub fn request_repaint(&self) {
        if let Some(cb) = &self.repaint_callback {
            cb();
        }
    }
}

#[derive(Debug)]
pub enum UiCommand {
    AccountLogin {
        server_host: String,
        http_port: u16,
        signal_port: u16,
        username: String,
        password: String,
    },
    AccountLogout,
    ReconnectSignal,
    RefreshOnlinePeers,
    RefreshAccountDevices,
    UpdateAccountDeviceRemark {
        device_id: String,
        remark: String,
    },
    UnbindAccountDevice {
        device_id: String,
    },
    StartRemoteControl {
        target_id: String,
        raw_code: String,
    },
    SendViewerMsg(PeerMessage),
    FileListRemote {
        path: String,
    },
    FileDownload {
        remote_path: String,
        local_dir: PathBuf,
    },
    FileUpload {
        local_path: PathBuf,
        remote_dir: String,
    },
    FileCancel {
        transfer_id: u32,
    },
    ClipboardPullPendingFiles,
    DisconnectViewer,
    DisconnectIncoming,
}

#[derive(Debug)]
enum SessionFileCommand {
    ListRemote {
        path: String,
    },
    Download {
        remote_path: String,
        local_dir: PathBuf,
        is_clipboard_stage: bool,
        batch_seq: Option<u32>,
    },
    Upload {
        local_path: PathBuf,
        remote_dir: String,
        is_clipboard_stage: bool,
        batch_seq: Option<u32>,
    },
    Cancel {
        transfer_id: u32,
    },
    PullPendingClipboardFiles,
}

pub fn spawn_network_engine(
    shared: Arc<Mutex<SharedAppState>>,
    storage: Arc<StorageManager>,
    host: Arc<dyn HostPlatform>,
    clipboard: Arc<dyn ClipboardFactory>,
) -> mpsc::UnboundedSender<UiCommand> {
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .enable_all()
            .build()
            .expect("Failed to create Tokio runtime");
        rt.block_on(run_engine_loop(shared, storage, host, clipboard, cmd_rx));
    });
    cmd_tx
}

fn is_rfc1918_lan(ip: std::net::Ipv4Addr) -> bool {
    let o = ip.octets();
    o[0] == 10 || (o[0] == 172 && (16..=31).contains(&o[1])) || (o[0] == 192 && o[1] == 168)
}

fn is_virtual_benchmark_or_cgnat(ip: std::net::Ipv4Addr) -> bool {
    let o = ip.octets();
    // 198.18.0.0/15 (commonly used by Clash/Mihomo TUN fake-ip) or 100.64.0.0/10 (CGNAT/Tailscale)
    (o[0] == 198 && (o[1] == 18 || o[1] == 19)) || (o[0] == 100 && (64..=127).contains(&o[1]))
}

fn is_global_unicast_v6(ip: std::net::Ipv6Addr) -> bool {
    let seg0 = ip.segments()[0];
    let is_link_local = (seg0 & 0xffc0) == 0xfe80;
    let is_ula = (seg0 & 0xfe00) == 0xfc00;
    !ip.is_loopback() && !ip.is_unspecified() && !ip.is_multicast() && !is_link_local && !is_ula
}

fn discover_local_candidates(
    udp_v4_port: u16,
    udp_v6_port: Option<u16>,
    host_ips: &[IpAddr],
) -> Vec<String> {
    let mut out = Vec::new();
    let mut v6_list: Vec<std::net::Ipv6Addr> = Vec::new();
    let mut lan_v4: Vec<std::net::Ipv4Addr> = Vec::new();
    let mut other_v4: Vec<std::net::Ipv4Addr> = Vec::new();

    // 1. Ingest all real OS-enumerated network adapter IPs first (physical NICs ordered first).
    for &ip in host_ips {
        match ip {
            IpAddr::V6(v6) => {
                if is_global_unicast_v6(v6) && !v6_list.contains(&v6) {
                    v6_list.push(v6);
                }
            }
            IpAddr::V4(v4) => {
                if !v4.is_loopback() && !v4.is_unspecified() && !v4.is_link_local() {
                    if is_rfc1918_lan(v4) {
                        if !lan_v4.contains(&v4) {
                            lan_v4.push(v4);
                        }
                    } else if !other_v4.contains(&v4) {
                        other_v4.push(v4);
                    }
                }
            }
        }
    }

    // 2. Supplement with route-probing fallback (covers platforms without host enumeration).
    if udp_v6_port.is_some() {
        for probe_target in ["[2400:3200::1]:53", "[2001:4860:4860::8888]:80"] {
            if let Ok(sock6) = StdUdpSocket::bind("[::]:0") {
                if sock6.connect(probe_target).is_ok() {
                    if let Ok(local) = sock6.local_addr() {
                        if let IpAddr::V6(v6) = local.ip() {
                            if is_global_unicast_v6(v6) && !v6_list.contains(&v6) {
                                v6_list.push(v6);
                            }
                        }
                    }
                }
            }
        }
    }

    for probe_target in [
        "192.168.1.1:80",
        "192.168.0.1:80",
        "192.168.31.1:80",
        "192.168.50.1:80",
        "192.168.10.1:80",
        "10.0.0.1:80",
        "172.16.0.1:80",
        "223.5.5.5:53",
        "8.8.8.8:80",
    ] {
        if let Ok(sock) = StdUdpSocket::bind("0.0.0.0:0") {
            if sock.connect(probe_target).is_ok() {
                if let Ok(local) = sock.local_addr() {
                    if let IpAddr::V4(ip) = local.ip() {
                        if !ip.is_loopback() && !ip.is_unspecified() && !ip.is_link_local() {
                            if is_rfc1918_lan(ip) {
                                if !lan_v4.contains(&ip) {
                                    lan_v4.push(ip);
                                }
                            } else if !other_v4.contains(&ip) {
                                other_v4.push(ip);
                            }
                        }
                    }
                }
            }
        }
    }

    if let Some(v6_port) = udp_v6_port {
        // Deduplicate IPv6 by /64 prefix (avoids duplicate SLAAC + privacy IPv6 per cellular SIM)
        // and cap to at most 2 global IPv6 candidates so IPv4 candidates are never crowded out.
        let mut seen_v6_prefixes: Vec<[u16; 4]> = Vec::new();
        let mut dedup_v6: Vec<std::net::Ipv6Addr> = Vec::new();
        for v6 in v6_list {
            let segs = v6.segments();
            let prefix = [segs[0], segs[1], segs[2], segs[3]];
            if !seen_v6_prefixes.contains(&prefix) {
                seen_v6_prefixes.push(prefix);
                dedup_v6.push(v6);
                if dedup_v6.len() >= 2 {
                    break;
                }
            }
        }
        // Order: real RFC1918 LAN IPv4 -> other public/routable IPv4 -> deduped global IPv6 -> virtual TUN/CGNAT IPv4 -> loopback
        let (virt_v4, normal_v4): (Vec<_>, Vec<_>) = other_v4
            .into_iter()
            .partition(|ip| is_virtual_benchmark_or_cgnat(*ip));
        for ip in lan_v4.into_iter().chain(normal_v4.into_iter()) {
            let cand = format!("{ip}:{udp_v4_port}");
            if !out.contains(&cand) {
                out.push(cand);
            }
        }
        for v6 in dedup_v6 {
            let cand = format!("[{v6}]:{v6_port}");
            if !out.contains(&cand) {
                out.push(cand);
            }
        }
        for ip in virt_v4 {
            let cand = format!("{ip}:{udp_v4_port}");
            if !out.contains(&cand) {
                out.push(cand);
            }
        }
    } else {
        other_v4.sort_by_key(|ip| is_virtual_benchmark_or_cgnat(*ip));
        for ip in lan_v4.into_iter().chain(other_v4.into_iter()) {
            let cand = format!("{ip}:{udp_v4_port}");
            if !out.contains(&cand) {
                out.push(cand);
            }
        }
    }
    out.push(format!("127.0.0.1:{udp_v4_port}"));
    out
}

fn expand_symmetric_nat_candidates(primary: &[SocketAddr], deltas: &[i32]) -> Vec<SocketAddr> {
    let mut extra = Vec::new();
    for addr in primary {
        if let SocketAddr::V4(v4) = addr {
            let ip = *v4.ip();
            if ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || is_virtual_benchmark_or_cgnat(ip)
            {
                continue;
            }
            let base_port = v4.port();
            for &delta in deltas {
                let p = (base_port as i32) + delta;
                if (1024..=65535).contains(&p) {
                    let cand = SocketAddr::new(IpAddr::V4(ip), p as u16);
                    if !primary.contains(&cand) && !extra.contains(&cand) {
                        extra.push(cand);
                    }
                }
            }
        }
    }
    extra
}

fn format_cand_list(cands: &[SocketAddr]) -> String {
    if cands.is_empty() {
        return "无".to_string();
    }
    // Always display public IPv4 candidates first, then LAN IPv4, then IPv6, so diagnostic logs
    // never hide the peer's public IPv4 UDP reflection behind "+N".
    let mut ordered: Vec<SocketAddr> = cands.to_vec();
    ordered.sort_by_key(|a| match a {
        SocketAddr::V4(v4) => {
            let ip = *v4.ip();
            if !ip.is_loopback()
                && !ip.is_private()
                && !ip.is_link_local()
                && !is_virtual_benchmark_or_cgnat(ip)
            {
                0u8
            } else if ip.is_private() {
                1u8
            } else if is_virtual_benchmark_or_cgnat(ip) {
                3u8
            } else {
                4u8
            }
        }
        SocketAddr::V6(_) => 2u8,
    });
    let shown: Vec<String> = ordered.iter().take(6).map(|a| a.to_string()).collect();
    if ordered.len() > 6 {
        format!("[{}, +{}]", shown.join(", "), ordered.len() - 6)
    } else {
        format!("[{}]", shown.join(", "))
    }
}

fn has_public_candidate(cands: &[SocketAddr]) -> bool {
    cands.iter().any(|a| match a {
        SocketAddr::V4(v4) => {
            let ip = *v4.ip();
            !ip.is_loopback()
                && !ip.is_private()
                && !ip.is_link_local()
                && !is_virtual_benchmark_or_cgnat(ip)
        }
        SocketAddr::V6(v6) => is_global_unicast_v6(*v6.ip()),
    })
}

async fn write_len_json<W: AsyncWriteExt + Unpin, T: serde::Serialize>(
    writer: &mut W,
    val: &T,
) -> std::io::Result<()> {
    let bytes = serde_json::to_vec(val)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    writer.write_all(&(bytes.len() as u32).to_be_bytes()).await?;
    writer.write_all(&bytes).await?;
    writer.flush().await
}

async fn read_len_json<R: AsyncReadExt + Unpin, T: serde::de::DeserializeOwned>(
    reader: &mut R,
    max_len: usize,
) -> std::io::Result<T> {
    let mut len_buf = [0u8; 4];
    reader.read_exact(&mut len_buf).await?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len == 0 || len > max_len {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "invalid frame length",
        ));
    }
    let mut payload = vec![0u8; len];
    reader.read_exact(&mut payload).await?;
    serde_json::from_slice(&payload)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

async fn write_raw_frame<W: AsyncWriteExt + Unpin>(
    writer: &mut W,
    data: &[u8],
) -> std::io::Result<()> {
    writer.write_all(&(data.len() as u32).to_be_bytes()).await?;
    writer.write_all(data).await?;
    writer.flush().await
}

async fn read_raw_frame<R: AsyncReadExt + Unpin>(
    reader: &mut R,
    max_len: usize,
) -> std::io::Result<Vec<u8>> {
    let mut len_buf = [0u8; 4];
    reader.read_exact(&mut len_buf).await?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len == 0 || len > max_len {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "invalid relay frame length",
        ));
    }
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf).await?;
    Ok(buf)
}

struct PendingControllerHandshake {
    session_id: String,
    target_id: String,
    raw_code: String,
    kx: KeyExchangePair,
    force_relay: bool,
}

struct PendingControlledHandshake {
    session_id: String,
    from_id: String,
    from_name: String,
    auth_type_code: &'static str,
    cipher: Arc<SessionCipher>,
}

struct ActiveSessionHandle {
    session_id: String,
    stop_tx: watch::Sender<bool>,
    switch_relay_tx: mpsc::UnboundedSender<()>,
    outbound_tx: mpsc::UnboundedSender<PeerMessage>,
    file_cmd_tx: mpsc::UnboundedSender<SessionFileCommand>,
}

/// Shared UDP multiplexer (IPv4 + optional IPv6) so NAT probe AND P2P hole-punching
/// reuse the exact same local UDP ports!
struct UdpMultiplexer {
    sock: Arc<UdpSocket>,
    local_port: u16,
    sock_v6: Option<Arc<UdpSocket>>,
    local_port_v6: Option<u16>,
    routes: Arc<tokio::sync::RwLock<HashMap<u32, mpsc::UnboundedSender<(SocketAddr, Vec<u8>)>>>>,
    probe_notify: Arc<Notify>,
}

impl UdpMultiplexer {
    async fn bind_new(shared: Arc<Mutex<SharedAppState>>) -> std::io::Result<Self> {
        let sock = Arc::new(UdpSocket::bind("0.0.0.0:0").await?);
        let local_port = sock.local_addr()?.port();
        let (sock_v6, local_port_v6) = match UdpSocket::bind("[::]:0").await {
            Ok(s6) => {
                let p6 = s6.local_addr().ok().map(|a| a.port());
                (Some(Arc::new(s6)), p6)
            }
            Err(_) => (None, None),
        };
        {
            let mut st = shared.lock().unwrap();
            st.local_udp_port = local_port;
        }
        let routes: Arc<
            tokio::sync::RwLock<HashMap<u32, mpsc::UnboundedSender<(SocketAddr, Vec<u8>)>>>,
        > = Arc::new(tokio::sync::RwLock::new(HashMap::new()));
        let probe_notify = Arc::new(Notify::new());

        let recv_sock = sock.clone();
        let recv_routes = routes.clone();
        let recv_shared = shared.clone();
        let recv_probe_notify = probe_notify.clone();
        tokio::spawn(async move {
            let mut buf = vec![0u8; 2048];
            loop {
                let (n, src) = match recv_sock.recv_from(&mut buf).await {
                    Ok(v) => v,
                    Err(e) => {
                        // CRITICAL (Windows Winsock): Sending UDP to an unreachable port (e.g. peer's
                        // 127.0.0.1:<port> or closed LAN port) triggers ICMP Port Unreachable, making
                        // recv_from() return WSAECONNRESET (10054). Never break the recv loop on this!
                        if !matches!(
                            e.kind(),
                            std::io::ErrorKind::ConnectionReset
                                | std::io::ErrorKind::ConnectionRefused
                                | std::io::ErrorKind::Interrupted
                                | std::io::ErrorKind::WouldBlock
                        ) {
                            warn!("UDP IPv4 recv_from transient error (continuing): {e}");
                            tokio::time::sleep(Duration::from_millis(10)).await;
                        }
                        continue;
                    }
                };
                let pkt = &buf[..n];
                if pkt.len() >= 8 && pkt[0..2] == UDP_MAGIC {
                    let tag = u32::from_be_bytes([pkt[4], pkt[5], pkt[6], pkt[7]]);
                    if let Some(tx) = recv_routes.read().await.get(&tag) {
                        let _ = tx.send((src, pkt.to_vec()));
                    }
                } else if let Ok(UdpProbePacket::ProbeAck {
                    public_udp_addr, ..
                }) = serde_json::from_slice::<UdpProbePacket>(pkt)
                {
                    let mut st = recv_shared.lock().unwrap();
                    st.public_udp_addr = public_udp_addr;
                    st.request_repaint();
                    recv_probe_notify.notify_waiters();
                }
            }
        });

        if let Some(s6) = sock_v6.clone() {
            let recv_routes6 = routes.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 2048];
                loop {
                    let (n, src) = match s6.recv_from(&mut buf).await {
                        Ok(v) => v,
                        Err(e) => {
                            if !matches!(
                                e.kind(),
                                std::io::ErrorKind::ConnectionReset
                                    | std::io::ErrorKind::ConnectionRefused
                                    | std::io::ErrorKind::Interrupted
                                    | std::io::ErrorKind::WouldBlock
                            ) {
                                warn!("UDP IPv6 recv_from transient error (continuing): {e}");
                                tokio::time::sleep(Duration::from_millis(10)).await;
                            }
                            continue;
                        }
                    };
                    let pkt = &buf[..n];
                    if pkt.len() >= 8 && pkt[0..2] == UDP_MAGIC {
                        let tag = u32::from_be_bytes([pkt[4], pkt[5], pkt[6], pkt[7]]);
                        if let Some(tx) = recv_routes6.read().await.get(&tag) {
                            let _ = tx.send((src, pkt.to_vec()));
                        }
                    }
                }
            });
        }

        Ok(Self {
            sock,
            local_port,
            sock_v6,
            local_port_v6,
            routes,
            probe_notify,
        })
    }

    async fn send_to_addr(&self, buf: &[u8], addr: SocketAddr) {
        if addr.is_ipv6() {
            if let Some(s6) = &self.sock_v6 {
                let _ = s6.send_to(buf, addr).await;
            }
        } else {
            let _ = self.sock.send_to(buf, addr).await;
        }
    }

    fn socket_for(&self, addr: SocketAddr) -> Arc<UdpSocket> {
        if addr.is_ipv6() {
            if let Some(s6) = &self.sock_v6 {
                return s6.clone();
            }
        }
        self.sock.clone()
    }

    fn local_candidates(
        &self,
        host: &dyn HostPlatform,
        shared: &Arc<Mutex<SharedAppState>>,
    ) -> Vec<String> {
        let host_ips = host.enumerate_local_ips();
        let cands = discover_local_candidates(self.local_port, self.local_port_v6, &host_ips);
        if let Ok(mut st) = shared.lock() {
            if st.local_candidates != cands {
                st.local_candidates = cands.clone();
                st.request_repaint();
            }
        }
        cands
    }

    /// Collects local candidates AND prepends our known public UDP reflection (if any) so that
    /// even if the signaling TCP just reconnected, the peer ALWAYS receives our public IPv4 UDP.
    fn session_candidates(
        &self,
        host: &dyn HostPlatform,
        shared: &Arc<Mutex<SharedAppState>>,
    ) -> Vec<String> {
        let mut cands = self.local_candidates(host, shared);
        let pub_udp = shared
            .lock()
            .map(|st| st.public_udp_addr.trim().to_string())
            .unwrap_or_default();
        if !pub_udp.is_empty() && !cands.iter().any(|c| c == &pub_udp) {
            cands.insert(0, pub_udp);
        }
        cands
    }

    /// Sends a fresh UDP_PROBE and waits briefly for ProbeAck so the server's DeviceEntry has
    /// our latest public UDP address BEFORE ConnectReq / ConnectResp is processed.
    async fn refresh_probe_and_wait(
        &self,
        shared: &Arc<Mutex<SharedAppState>>,
        server_host: &str,
        probe_port: u16,
        device_id: &str,
        auth_token: &str,
    ) {
        let had_pub = shared
            .lock()
            .map(|st| !st.public_udp_addr.trim().is_empty())
            .unwrap_or(false);
        let wait_ms = if had_pub { 100 } else { 280 };
        let notified = self.probe_notify.notified();
        self.send_probe(server_host, probe_port, device_id, auth_token)
            .await;
        let _ = tokio::time::timeout(Duration::from_millis(wait_ms), notified).await;
    }

    async fn send_probe(
        &self,
        server_host: &str,
        probe_port: u16,
        device_id: &str,
        auth_token: &str,
    ) {
        let ts = now_ms();
        let sig = sign_udp_probe_token(auth_token, device_id, ts);
        let probe = UdpProbePacket::Probe {
            device_id: device_id.to_string(),
            ts,
            sig,
        };
        let Ok(bytes) = serde_json::to_vec(&probe) else {
            return;
        };
        let target = format!("{server_host}:{probe_port}");
        if let Ok(addrs) = tokio::net::lookup_host(&target).await {
            let mut sent_v4 = false;
            let mut sent_v6 = false;
            for addr in addrs {
                if addr.is_ipv4() && !sent_v4 {
                    let _ = self.sock.send_to(&bytes, addr).await;
                    sent_v4 = true;
                } else if addr.is_ipv6() && !sent_v6 {
                    if let Some(s6) = &self.sock_v6 {
                        let _ = s6.send_to(&bytes, addr).await;
                        sent_v6 = true;
                    }
                }
                if sent_v4 && sent_v6 {
                    break;
                }
            }
            if sent_v4 || sent_v6 {
                return;
            }
        }
        let _ = self.sock.send_to(&bytes, &target).await;
    }

    fn spawn_probe_burst(
        self: &Arc<Self>,
        server_host: String,
        probe_port: u16,
        device_id: String,
        auth_token: String,
    ) {
        let mux = Arc::clone(self);
        tokio::spawn(async move {
            for delay_ms in [0u64, 300, 900] {
                if delay_ms > 0 {
                    tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                }
                mux.send_probe(&server_host, probe_port, &device_id, &auth_token)
                    .await;
            }
        });
    }
}

fn sign_udp_probe_token(auth_token: &str, device_id: &str, ts_ms: u64) -> String {
    use hmac::{Hmac, Mac};
    use sha2::Sha256;
    if auth_token.is_empty() {
        return String::new();
    }
    let mut mac =
        Hmac::<Sha256>::new_from_slice(auth_token.as_bytes()).expect("HMAC accepts any key size");
    mac.update(format!("udp:{device_id}:{ts_ms}").as_bytes());
    let full = hex::encode(mac.finalize().into_bytes());
    full[..32].to_string()
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct HttpAjaxEnvelope<T> {
    code: i32,
    #[serde(default)]
    msg: String,
    data: Option<T>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct HttpLoginData {
    username: String,
    access_token: String,
    expires_at: u64,
    #[serde(default)]
    signal_port: u16,
    #[serde(default)]
    relay_port: u16,
}

fn decode_chunked_body(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len());
    let mut pos = 0;
    while pos < raw.len() {
        let Some(crlf_rel) = raw[pos..].windows(2).position(|w| w == b"\r\n") else {
            break;
        };
        let size_line = String::from_utf8_lossy(&raw[pos..pos + crlf_rel]);
        let size_hex = size_line.split(';').next().unwrap_or("").trim();
        let Ok(chunk_len) = usize::from_str_radix(size_hex, 16) else {
            break;
        };
        pos += crlf_rel + 2;
        if chunk_len == 0 {
            break;
        }
        let end = (pos + chunk_len).min(raw.len());
        out.extend_from_slice(&raw[pos..end]);
        pos = end;
        if raw.get(pos..pos + 2) == Some(b"\r\n") {
            pos += 2;
        }
    }
    out
}

async fn http_request_json<T: serde::de::DeserializeOwned>(
    method: &str,
    host: &str,
    http_port: u16,
    path: &str,
    bearer_token: Option<&str>,
    body_json: Option<&str>,
) -> Result<T, String> {
    let addr = format!("{host}:{http_port}");
    let mut stream = tokio::time::timeout(Duration::from_secs(6), TcpStream::connect(&addr))
        .await
        .map_err(|_| format!("连接服务器 {addr} 超时"))?
        .map_err(|e| format!("无法连接服务器 {addr}: {e}"))?;
    let _ = stream.set_nodelay(true);

    let auth_hdr = bearer_token
        .map(|t| format!("Authorization: Bearer {t}\r\n"))
        .unwrap_or_default();
    let body_str = body_json.unwrap_or("");
    let content_hdr = if body_json.is_some() {
        format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            body_str.len()
        )
    } else {
        "Content-Length: 0\r\n".to_string()
    };
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\n{auth_hdr}{content_hdr}Connection: close\r\n\r\n{body_str}"
    );
    stream
        .write_all(req.as_bytes())
        .await
        .map_err(|e| format!("发送请求失败: {e}"))?;
    stream
        .flush()
        .await
        .map_err(|e| format!("发送请求失败: {e}"))?;

    let mut raw = Vec::new();
    tokio::time::timeout(Duration::from_secs(8), stream.read_to_end(&mut raw))
        .await
        .map_err(|_| "服务器响应超时".to_string())?
        .map_err(|e| format!("读取响应失败: {e}"))?;

    let body_start = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|p| p + 4)
        .ok_or_else(|| "服务器返回无效 HTTP 响应".to_string())?;
    let header_str = String::from_utf8_lossy(&raw[..body_start]).to_ascii_lowercase();
    let is_chunked = header_str.contains("transfer-encoding: chunked");
    let body_bytes = if is_chunked {
        decode_chunked_body(&raw[body_start..])
    } else {
        raw[body_start..].to_vec()
    };
    let env: HttpAjaxEnvelope<T> = serde_json::from_slice(&body_bytes)
        .map_err(|e| format!("解析响应失败: {e}"))?;
    if env.code != 200 {
        return Err(if env.msg.is_empty() {
            format!("请求失败 (code={})", env.code)
        } else {
            env.msg
        });
    }
    env.data.ok_or_else(|| "响应缺少 data 字段".to_string())
}

async fn http_post_json<T: serde::de::DeserializeOwned>(
    host: &str,
    http_port: u16,
    path: &str,
    bearer_token: Option<&str>,
    body_json: &str,
) -> Result<T, String> {
    http_request_json("POST", host, http_port, path, bearer_token, Some(body_json)).await
}

fn spawn_fetch_account_devices(shared: Arc<Mutex<SharedAppState>>, silent: bool) {
    let (host, http_port, token) = {
        let mut st = shared.lock().unwrap();
        if st.config.auth_token.trim().is_empty() || st.config.server_host.trim().is_empty() {
            return;
        }
        if !silent {
            st.account_devices_loading = true;
            st.request_repaint();
        }
        (
            st.config.server_host.trim().to_string(),
            st.config.http_port,
            st.config.auth_token.clone(),
        )
    };
    tokio::spawn(async move {
        let res = http_request_json::<Vec<AccountDeviceItem>>(
            "GET",
            &host,
            http_port,
            "/api/user/devices",
            Some(&token),
            None,
        )
        .await;
        let mut st = shared.lock().unwrap();
        st.account_devices_loading = false;
        match res {
            Ok(list) => {
                st.account_devices = list;
                st.request_repaint();
            }
            Err(err) => {
                if !silent {
                    st.push_toast(format!("刷新账号设备列表失败: {err}"));
                }
            }
        }
    });
}

fn spawn_update_account_device_remark(
    shared: Arc<Mutex<SharedAppState>>,
    device_id: String,
    remark: String,
) {
    let (host, http_port, token) = {
        let st = shared.lock().unwrap();
        (
            st.config.server_host.trim().to_string(),
            st.config.http_port,
            st.config.auth_token.clone(),
        )
    };
    tokio::spawn(async move {
        let norm = AppConfig::normalize_device_id(&device_id);
        let body = serde_json::json!({ "remark": remark.trim() }).to_string();
        let path = format!("/api/user/devices/{norm}");
        match http_request_json::<AccountDeviceItem>(
            "PUT",
            &host,
            http_port,
            &path,
            Some(&token),
            Some(&body),
        )
        .await
        {
            Ok(updated) => {
                let mut st = shared.lock().unwrap();
                if let Some(item) = st.account_devices.iter_mut().find(|d| d.device_id == norm) {
                    item.remark = updated.remark;
                }
                st.push_toast("设备备注已保存");
            }
            Err(err) => {
                shared
                    .lock()
                    .unwrap()
                    .push_toast(format!("保存设备备注失败: {err}"));
            }
        }
    });
}

fn spawn_unbind_account_device(shared: Arc<Mutex<SharedAppState>>, device_id: String) {
    let (host, http_port, token) = {
        let st = shared.lock().unwrap();
        (
            st.config.server_host.trim().to_string(),
            st.config.http_port,
            st.config.auth_token.clone(),
        )
    };
    tokio::spawn(async move {
        let norm = AppConfig::normalize_device_id(&device_id);
        let path = format!("/api/user/devices/{norm}");
        match http_request_json::<bool>("DELETE", &host, http_port, &path, Some(&token), None).await
        {
            Ok(_) => {
                let mut st = shared.lock().unwrap();
                st.account_devices.retain(|d| d.device_id != norm);
                st.push_toast(format!("已解绑设备 {}", AppConfig::format_device_id(&norm)));
            }
            Err(err) => {
                shared
                    .lock()
                    .unwrap()
                    .push_toast(format!("解绑设备失败: {err}"));
            }
        }
    });
}

async fn perform_account_login(
    server_host: String,
    http_port: u16,
    signal_port: u16,
    username: String,
    password: String,
    shared: &Arc<Mutex<SharedAppState>>,
    storage: &Arc<StorageManager>,
) -> bool {
    {
        let mut st = shared.lock().unwrap();
        st.auth_loading = true;
        st.auth_error = None;
        st.request_repaint();
    }
    let body = serde_json::json!({
        "username": username.trim(),
        "password": password,
    })
    .to_string();

    match http_post_json::<HttpLoginData>(&server_host, http_port, "/api/auth/login", None, &body)
        .await
    {
        Ok(data) => {
            let mut st = shared.lock().unwrap();
            let prev_user = st.config.auth_username.trim().to_string();
            let new_user = data.username.trim().to_string();
            let switched_user =
                !prev_user.is_empty() && !prev_user.eq_ignore_ascii_case(&new_user);
            let id_changed = st
                .config
                .resolve_device_id_for_account(&server_host, &data.username);
            if switched_user || id_changed {
                st.account_devices.clear();
                st.online_peers.clear();
            }
            st.config.server_host = server_host;
            st.config.http_port = http_port;
            st.config.signal_port = if data.signal_port > 0 {
                data.signal_port
            } else {
                signal_port
            };
            if data.relay_port > 0 {
                st.config.relay_port = data.relay_port;
            }
            st.config.auth_username = data.username.clone();
            st.config.auth_token = data.access_token;
            st.config.auth_token_expires_at = data.expires_at;
            st.auth_loading = false;
            st.auth_error = None;
            let _ = storage.save_config(&st.config);
            if switched_user {
                let formatted_id = AppConfig::format_device_id(&st.config.device_id);
                st.push_toast(format!(
                    "已切换账号为 {}，本机识别码 {}",
                    data.username, formatted_id
                ));
            } else {
                st.push_toast(format!("登录成功，欢迎 {}", data.username));
            }
            true
        }
        Err(err) => {
            let mut st = shared.lock().unwrap();
            st.auth_loading = false;
            st.auth_error = Some(err);
            st.request_repaint();
            false
        }
    }
}

struct ViewerReconnectState {
    target_id: String,
    raw_code: String,
    attempt: u8,
    max_attempts: u8,
    next_retry_at: tokio::time::Instant,
}

enum EngineInternalEvent {
    ViewerUnexpectedDrop { session_id: String, reason: String },
}

async fn run_engine_loop(
    shared: Arc<Mutex<SharedAppState>>,
    storage: Arc<StorageManager>,
    host: Arc<dyn HostPlatform>,
    clipboard: Arc<dyn ClipboardFactory>,
    mut cmd_rx: mpsc::UnboundedReceiver<UiCommand>,
) {
    let udp_mux = match UdpMultiplexer::bind_new(shared.clone()).await {
        Ok(m) => Arc::new(m),
        Err(e) => {
            warn!("Failed to bind UDP multiplexer: {e}");
            return;
        }
    };

    let mut pending_ctrl: Option<PendingControllerHandshake> = None;
    let mut pending_controlled: Option<PendingControlledHandshake> = None;
    let mut viewer_handle: Option<ActiveSessionHandle> = None;
    let mut incoming_handle: Option<ActiveSessionHandle> = None;
    let mut last_viewer_target: Option<(String, String)> = None;
    let mut reconnect_state: Option<ViewerReconnectState> = None;
    let (internal_tx, mut internal_rx) = mpsc::unbounded_channel::<EngineInternalEvent>();

    loop {
        let (server_host, http_port, signal_port, device_id, device_name, mut auth_token, expires_at) = {
            let st = shared.lock().unwrap();
            (
                st.config.server_host.trim().to_string(),
                st.config.http_port,
                st.config.signal_port,
                st.config.device_id.clone(),
                st.config.device_name.clone(),
                st.config.auth_token.clone(),
                st.config.auth_token_expires_at,
            )
        };

        // Wait until user logs in via HTTP /api/auth/login before dialing 21116
        if auth_token.trim().is_empty() {
            {
                let mut st = shared.lock().unwrap();
                st.signal_connected = false;
                st.request_repaint();
            }
            match cmd_rx.recv().await {
                Some(UiCommand::AccountLogin {
                    server_host,
                    http_port,
                    signal_port,
                    username,
                    password,
                }) => {
                    let _ = perform_account_login(
                        server_host,
                        http_port,
                        signal_port,
                        username,
                        password,
                        &shared,
                        &storage,
                    )
                    .await;
                }
                Some(_) => {}
                None => return,
            }
            continue;
        }

        // Silent auto-refresh if token has < 7 days remaining
        let seven_days_ms: u64 = 7 * 24 * 3600 * 1000;
        if expires_at > 0 && now_ms().saturating_add(seven_days_ms) >= expires_at {
            if let Ok(refreshed) = http_post_json::<HttpLoginData>(
                &server_host,
                http_port,
                "/api/auth/refresh",
                Some(&auth_token),
                "{}",
            )
            .await
            {
                auth_token = refreshed.access_token.clone();
                let mut st = shared.lock().unwrap();
                st.config.auth_token = refreshed.access_token;
                st.config.auth_token_expires_at = refreshed.expires_at;
                let _ = storage.save_config(&st.config);
            }
        }

        let signal_target = format!("{server_host}:{signal_port}");

        let connect_res =
            tokio::time::timeout(Duration::from_secs(4), TcpStream::connect(&signal_target)).await;
        let stream = match connect_res {
            Ok(Ok(s)) => s,
            _ => {
                {
                    let mut st = shared.lock().unwrap();
                    st.signal_connected = false;
                    st.request_repaint();
                }
                let wait_until = tokio::time::Instant::now() + Duration::from_secs(3);
                loop {
                    tokio::select! {
                        _ = tokio::time::sleep_until(wait_until) => break,
                        Some(cmd) = cmd_rx.recv() => {
                            match cmd {
                                UiCommand::ReconnectSignal => break,
                                UiCommand::AccountLogout => {
                                    let mut st = shared.lock().unwrap();
                                    st.auth_loading = false;
                                    st.auth_error = None;
                                    st.connecting_hint = None;
                                    st.account_devices.clear();
                                    st.online_peers.clear();
                                    st.config.auth_token.clear();
                                    st.config.auth_token_expires_at = 0;
                                    let _ = storage.save_config(&st.config);
                                    st.push_toast("已退出登录");
                                    break;
                                }
                                UiCommand::AccountLogin {
                                    server_host,
                                    http_port,
                                    signal_port,
                                    username,
                                    password,
                                } => {
                                    let _ = perform_account_login(
                                        server_host,
                                        http_port,
                                        signal_port,
                                        username,
                                        password,
                                        &shared,
                                        &storage,
                                    ).await;
                                    break;
                                }
                                UiCommand::StartRemoteControl { .. } => {
                                    let mut st = shared.lock().unwrap();
                                    st.connecting_hint = None;
                                    st.push_toast("未连接到信令服务器，请检查「网络与画质」配置");
                                }
                                UiCommand::DisconnectViewer => {
                                    last_viewer_target = None;
                                    reconnect_state = None;
                                    pending_ctrl = None;
                                    if let Some(vh) = viewer_handle.take() {
                                        let _ = vh.stop_tx.send(true);
                                    }
                                    let mut st = shared.lock().unwrap();
                                    st.viewer = None;
                                    st.connecting_hint = None;
                                    st.request_repaint();
                                }
                                _ => {}
                            }
                        }
                    }
                }
                continue;
            }
        };

        let _ = stream.set_nodelay(true);
        let (mut sig_reader, mut sig_writer) = stream.into_split();
        let (sig_out_tx, mut sig_out_rx) = mpsc::unbounded_channel::<SignalMessage>();
        let (sig_in_tx, mut sig_in_rx) = mpsc::unbounded_channel::<SignalMessage>();

        let writer_task = tokio::spawn(async move {
            while let Some(msg) = sig_out_rx.recv().await {
                if write_len_json(&mut sig_writer, &msg).await.is_err() {
                    break;
                }
            }
        });

        let reader_task = tokio::spawn(async move {
            while let Ok(msg) =
                read_len_json::<_, SignalMessage>(&mut sig_reader, MAX_SIGNAL_FRAME_LEN).await
            {
                if sig_in_tx.send(msg).is_err() {
                    break;
                }
            }
        });

        let lan_addrs = udp_mux.local_candidates(host.as_ref(), &shared);
        let _ = sig_out_tx.send(SignalMessage::Register {
            device_id: device_id.clone(),
            device_name,
            os_name: host.os_name(),
            local_addrs: lan_addrs,
            version: "1.0.3".to_string(),
            auth_token: auth_token.clone(),
        });

        let mut hb_interval = tokio::time::interval(Duration::from_secs(15));
        hb_interval.tick().await;
        let mut reconnect_tick = tokio::time::interval(Duration::from_millis(400));
        reconnect_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        let mut reconnect_requested = false;

        loop {
            tokio::select! {
                _ = reconnect_tick.tick() => {
                    let due = reconnect_state
                        .as_ref()
                        .map(|r| tokio::time::Instant::now() >= r.next_retry_at)
                        .unwrap_or(false);
                    if due && pending_ctrl.is_none() {
                        if let Some(mut r) = reconnect_state.take() {
                            if r.attempt > r.max_attempts {
                                let mut st = shared.lock().unwrap();
                                st.viewer = None;
                                st.connecting_hint = None;
                                st.push_toast("弱网自动重连失败，请检查网络后重试");
                            } else {
                                let (my_id, my_name, force_relay) = {
                                    let mut st = shared.lock().unwrap();
                                    if let Some(v) = &mut st.viewer {
                                        v.reconnecting = true;
                                        v.reconnect_attempt = r.attempt;
                                        v.reconnect_max_attempts = r.max_attempts;
                                        v.status_text = format!(
                                            "网络波动，正在自动重连 ({}/{})...",
                                            r.attempt, r.max_attempts
                                        );
                                    }
                                    st.request_repaint();
                                    (
                                        st.config.device_id.clone(),
                                        st.config.device_name.clone(),
                                        st.config.force_relay,
                                    )
                                };
                                let session_id = Uuid::new_v4().to_string();
                                let kx = KeyExchangePair::generate();
                                let auth_proof = if r.raw_code.trim().is_empty() {
                                    String::new()
                                } else {
                                    build_auth_proof(&session_id, &r.target_id, r.raw_code.trim())
                                };
                                udp_mux
                                    .refresh_probe_and_wait(
                                        &shared,
                                        &server_host,
                                        signal_port,
                                        &my_id,
                                        &auth_token,
                                    )
                                    .await;
                                let cands = udp_mux.session_candidates(host.as_ref(), &shared);
                                let _ = sig_out_tx.send(SignalMessage::ConnectReq {
                                    session_id: session_id.clone(),
                                    from_device_id: my_id,
                                    from_device_name: my_name,
                                    target_device_id: r.target_id.clone(),
                                    auth_proof,
                                    controller_public_key: kx.public_hex.clone(),
                                    controller_candidates: cands,
                                    force_relay,
                                    same_owner: false,
                                });
                                pending_ctrl = Some(PendingControllerHandshake {
                                    session_id,
                                    target_id: r.target_id.clone(),
                                    raw_code: r.raw_code.clone(),
                                    kx,
                                    force_relay,
                                });
                                r.attempt = r.attempt.saturating_add(1);
                                let backoff_ms = match r.attempt {
                                    2 => 2000,
                                    3 => 3000,
                                    4 => 4000,
                                    _ => 5000,
                                };
                                r.next_retry_at =
                                    tokio::time::Instant::now() + Duration::from_millis(backoff_ms);
                                reconnect_state = Some(r);
                            }
                        }
                    }
                }

                Some(ev) = internal_rx.recv() => {
                    match ev {
                        EngineInternalEvent::ViewerUnexpectedDrop { session_id, reason } => {
                            if viewer_handle
                                .as_ref()
                                .map(|h| h.session_id.as_str())
                                == Some(session_id.as_str())
                            {
                                viewer_handle = None;
                            }
                            if let Some((target_id, raw_code)) = last_viewer_target.clone() {
                                {
                                    let mut st = shared.lock().unwrap();
                                    if let Some(v) = &mut st.viewer {
                                        v.reconnecting = true;
                                        v.reconnect_attempt = 1;
                                        v.reconnect_max_attempts = 5;
                                        v.status_text = format!(
                                            "网络波动 ({reason})，正在自动重连 (1/5)..."
                                        );
                                    }
                                    st.request_repaint();
                                }
                                reconnect_state = Some(ViewerReconnectState {
                                    target_id,
                                    raw_code,
                                    attempt: 1,
                                    max_attempts: 5,
                                    next_retry_at: tokio::time::Instant::now()
                                        + Duration::from_millis(1200),
                                });
                            }
                        }
                    }
                }

                _ = hb_interval.tick() => {
                    let (dev_id, saved_ids) = {
                        let st = shared.lock().unwrap();
                        let ids: Vec<String> = st.config.saved_devices.iter().map(|d| d.device_id.clone()).collect();
                        (st.config.device_id.clone(), ids)
                    };
                    let addrs = udp_mux.local_candidates(host.as_ref(), &shared);
                    let _ = sig_out_tx.send(SignalMessage::Heartbeat {
                        device_id: dev_id.clone(),
                        local_addrs: addrs,
                    });
                    udp_mux.send_probe(&server_host, signal_port, &dev_id, &auth_token).await;
                    if !saved_ids.is_empty() {
                        let _ = sig_out_tx.send(SignalMessage::QueryOnline { device_ids: saved_ids });
                    }
                    spawn_fetch_account_devices(shared.clone(), true);
                }

                Some(cmd) = cmd_rx.recv() => {
                    match cmd {
                        UiCommand::AccountLogin {
                            server_host,
                            http_port,
                            signal_port,
                            username,
                            password,
                        } => {
                            if perform_account_login(
                                server_host,
                                http_port,
                                signal_port,
                                username,
                                password,
                                &shared,
                                &storage,
                            )
                            .await
                            {
                                reconnect_requested = true;
                                break;
                            }
                        }
                        UiCommand::AccountLogout => {
                            last_viewer_target = None;
                            reconnect_state = None;
                            pending_ctrl = None;
                            if let Some(vh) = viewer_handle.take() {
                                let _ = vh.stop_tx.send(true);
                            }
                            if let Some(ih) = incoming_handle.take() {
                                let _ = ih.stop_tx.send(true);
                            }
                            let mut st = shared.lock().unwrap();
                            st.viewer = None;
                            st.incoming = None;
                            st.signal_connected = false;
                            st.auth_loading = false;
                            st.auth_error = None;
                            st.connecting_hint = None;
                            st.account_devices.clear();
                            st.online_peers.clear();
                            st.config.auth_token.clear();
                            st.config.auth_token_expires_at = 0;
                            let _ = storage.save_config(&st.config);
                            st.push_toast("已退出当前账号");
                            reconnect_requested = true;
                            break;
                        }
                        UiCommand::ReconnectSignal => {
                            reconnect_requested = true;
                            break;
                        }
                        UiCommand::RefreshOnlinePeers => {
                            let ids: Vec<String> = {
                                let st = shared.lock().unwrap();
                                st.config.saved_devices.iter().map(|d| d.device_id.clone()).collect()
                            };
                            if !ids.is_empty() {
                                let _ = sig_out_tx.send(SignalMessage::QueryOnline { device_ids: ids });
                            }
                            spawn_fetch_account_devices(shared.clone(), true);
                        }
                        UiCommand::RefreshAccountDevices => {
                            spawn_fetch_account_devices(shared.clone(), false);
                        }
                        UiCommand::UpdateAccountDeviceRemark { device_id, remark } => {
                            spawn_update_account_device_remark(shared.clone(), device_id, remark);
                        }
                        UiCommand::UnbindAccountDevice { device_id } => {
                            spawn_unbind_account_device(shared.clone(), device_id);
                        }
                        UiCommand::StartRemoteControl { target_id, raw_code } => {
                            let norm_target = AppConfig::normalize_device_id(&target_id);
                            let (my_id, my_name, force_relay) = {
                                let mut st = shared.lock().unwrap();
                                if norm_target.len() != 9 {
                                    st.push_toast("请输入 9 位伙伴识别码");
                                    continue;
                                }
                                if norm_target == st.config.device_id {
                                    st.push_toast("不能在同一实例内远控本机自身识别码（可指定 --data-dir 启动第二实例测试）");
                                    continue;
                                }
                                // Prevent circular mutual control (A -> B -> A) which causes infinite popups & input recursion!
                                if st.incoming.as_ref().map(|i| i.controller_id.as_str())
                                    == Some(norm_target.as_str())
                                {
                                    st.push_toast("对方正在控制本机，禁止双向互控（避免循环弹窗）");
                                    continue;
                                }
                                if pending_ctrl.is_some()
                                    || st
                                        .viewer
                                        .as_ref()
                                        .map(|v| !v.reconnecting && v.peer_id.as_str() == norm_target.as_str())
                                        .unwrap_or(false)
                                {
                                    st.push_toast("正在连接或已连接该设备，请勿重复发起");
                                    continue;
                                }
                                let is_same_account_device = st
                                    .account_devices
                                    .iter()
                                    .any(|d| d.device_id == norm_target);
                                if raw_code.trim().is_empty() && !is_same_account_device {
                                    st.push_toast("请输入伙伴验证码");
                                    continue;
                                }
                                st.connecting_hint = Some(format!("正在向 {} 发起安全鉴权...", AppConfig::format_device_id(&norm_target)));
                                st.request_repaint();
                                (st.config.device_id.clone(), st.config.device_name.clone(), st.config.force_relay)
                            };

                            last_viewer_target =
                                Some((norm_target.clone(), raw_code.trim().to_string()));
                            reconnect_state = None;

                            if let Some(old) = viewer_handle.take() {
                                let _ = old.stop_tx.send(true);
                            }

                            let session_id = Uuid::new_v4().to_string();
                            let kx = KeyExchangePair::generate();
                            let auth_proof = if raw_code.trim().is_empty() {
                                String::new()
                            } else {
                                build_auth_proof(&session_id, &norm_target, raw_code.trim())
                            };
                            udp_mux
                                .refresh_probe_and_wait(
                                    &shared,
                                    &server_host,
                                    signal_port,
                                    &my_id,
                                    &auth_token,
                                )
                                .await;
                            let cands = udp_mux.session_candidates(host.as_ref(), &shared);

                            let _ = sig_out_tx.send(SignalMessage::ConnectReq {
                                session_id: session_id.clone(),
                                from_device_id: my_id,
                                from_device_name: my_name,
                                target_device_id: norm_target.clone(),
                                auth_proof,
                                controller_public_key: kx.public_hex.clone(),
                                controller_candidates: cands,
                                force_relay,
                                same_owner: false,
                            });

                            pending_ctrl = Some(PendingControllerHandshake {
                                session_id,
                                target_id: norm_target,
                                raw_code: raw_code.trim().to_string(),
                                kx,
                                force_relay,
                            });
                        }
                        UiCommand::SendViewerMsg(pmsg) => {
                            if let Some(vh) = &viewer_handle {
                                let _ = vh.outbound_tx.send(pmsg);
                            }
                        }
                        UiCommand::FileListRemote { path } => {
                            if let Some(vh) = &viewer_handle {
                                let _ = vh.file_cmd_tx.send(SessionFileCommand::ListRemote { path });
                            }
                        }
                        UiCommand::FileDownload {
                            remote_path,
                            local_dir,
                        } => {
                            if let Some(vh) = &viewer_handle {
                                let _ = vh.file_cmd_tx.send(SessionFileCommand::Download {
                                    remote_path,
                                    local_dir,
                                    is_clipboard_stage: false,
                                    batch_seq: None,
                                });
                            }
                        }
                        UiCommand::FileUpload {
                            local_path,
                            remote_dir,
                        } => {
                            if let Some(vh) = &viewer_handle {
                                let _ = vh.file_cmd_tx.send(SessionFileCommand::Upload {
                                    local_path,
                                    remote_dir,
                                    is_clipboard_stage: false,
                                    batch_seq: None,
                                });
                            }
                        }
                        UiCommand::FileCancel { transfer_id } => {
                            if let Some(vh) = &viewer_handle {
                                let _ = vh.file_cmd_tx.send(SessionFileCommand::Cancel { transfer_id });
                            }
                        }
                        UiCommand::ClipboardPullPendingFiles => {
                            if let Some(vh) = &viewer_handle {
                                let _ = vh
                                    .file_cmd_tx
                                    .send(SessionFileCommand::PullPendingClipboardFiles);
                            }
                        }
                        UiCommand::DisconnectViewer => {
                            last_viewer_target = None;
                            reconnect_state = None;
                            pending_ctrl = None;
                            if let Some(vh) = viewer_handle.take() {
                                let _ = vh.outbound_tx.send(PeerMessage::CloseSession {
                                    reason: "主控端主动结束会话".to_string(),
                                });
                                let _ = sig_out_tx.send(SignalMessage::SessionEnd {
                                    session_id: vh.session_id,
                                    reason: "USER_DISCONNECT".to_string(),
                                });
                                let _ = vh.stop_tx.send(true);
                            }
                            let mut st = shared.lock().unwrap();
                            st.viewer = None;
                            st.connecting_hint = None;
                            st.request_repaint();
                        }
                        UiCommand::DisconnectIncoming => {
                            if let Some(ih) = incoming_handle.take() {
                                let _ = ih.outbound_tx.send(PeerMessage::CloseSession {
                                    reason: "被控端主动断开远控".to_string(),
                                });
                                let _ = sig_out_tx.send(SignalMessage::SessionEnd {
                                    session_id: ih.session_id,
                                    reason: "HOST_DISCONNECT".to_string(),
                                });
                                let _ = ih.stop_tx.send(true);
                            }
                            let mut st = shared.lock().unwrap();
                            st.incoming = None;
                            st.request_repaint();
                        }
                    }
                }

                frame_res = sig_in_rx.recv() => {
                    let Some(msg) = frame_res else {
                        break;
                    };
                    match msg {
                        SignalMessage::RegisterAck {
                            public_tcp_addr,
                            public_udp_addr,
                            udp_probe_port,
                            relay_port,
                            server_impl,
                            ..
                        } => {
                            let saved_ids: Vec<String> = {
                                let mut st = shared.lock().unwrap();
                                st.signal_connected = true;
                                st.server_impl = server_impl;
                                st.public_tcp_addr = public_tcp_addr;
                                if let Some(u) = public_udp_addr {
                                    st.public_udp_addr = u;
                                }
                                if relay_port > 0 {
                                    st.config.relay_port = relay_port;
                                }
                                st.request_repaint();
                                st.config.saved_devices.iter().map(|d| d.device_id.clone()).collect()
                            };
                            let probe_p = if udp_probe_port > 0 { udp_probe_port } else { signal_port };
                            udp_mux.spawn_probe_burst(
                                server_host.clone(),
                                probe_p,
                                device_id.clone(),
                                auth_token.clone(),
                            );
                            if !saved_ids.is_empty() {
                                let _ = sig_out_tx.send(SignalMessage::QueryOnline { device_ids: saved_ids });
                            }
                            spawn_fetch_account_devices(shared.clone(), true);
                        }
                        SignalMessage::HeartbeatAck { public_udp_addr, .. } => {
                            if let Some(u) = public_udp_addr {
                                let mut st = shared.lock().unwrap();
                                st.public_udp_addr = u;
                            }
                        }
                        SignalMessage::QueryOnlineAck { online_devices } => {
                            let mut st = shared.lock().unwrap();
                            st.online_peers = online_devices;
                            st.request_repaint();
                        }
                        SignalMessage::ConnectReq {
                            session_id,
                            from_device_id,
                            from_device_name,
                            auth_proof,
                            controller_public_key,
                            same_owner,
                            ..
                        } => {
                            let (cfg_snapshot, already_busy, mutual_conflict) = {
                                let st = shared.lock().unwrap();
                                let mutual = st.viewer.as_ref().map(|v| v.peer_id.as_str())
                                    == Some(from_device_id.as_str())
                                    || pending_ctrl.as_ref().map(|p| p.target_id.as_str())
                                        == Some(from_device_id.as_str());
                                (st.config.clone(), st.incoming.is_some(), mutual)
                            };

                            if !host.supports_incoming_host() {
                                let _ = sig_out_tx.send(SignalMessage::ConnectResp {
                                    session_id,
                                    accepted: false,
                                    reason: "对端设备为纯主控移动端，不支持被远程控制".to_string(),
                                    auth_type: String::new(),
                                    controlled_device_id: cfg_snapshot.device_id,
                                    controlled_device_name: cfg_snapshot.device_name,
                                    controlled_public_key: String::new(),
                                    controlled_candidates: Vec::new(),
                                    screen_width: 0,
                                    screen_height: 0,
                                    relay_port: None,
                                    relay_token: None,
                                });
                                continue;
                            }

                            if mutual_conflict {
                                let _ = sig_out_tx.send(SignalMessage::ConnectResp {
                                    session_id,
                                    accepted: false,
                                    reason: "本机正在控制您的设备，禁止双向互控".to_string(),
                                    auth_type: String::new(),
                                    controlled_device_id: cfg_snapshot.device_id,
                                    controlled_device_name: cfg_snapshot.device_name,
                                    controlled_public_key: String::new(),
                                    controlled_candidates: Vec::new(),
                                    screen_width: 0,
                                    screen_height: 0,
                                    relay_port: None,
                                    relay_token: None,
                                });
                                continue;
                            }

                            if already_busy {
                                let _ = sig_out_tx.send(SignalMessage::ConnectResp {
                                    session_id,
                                    accepted: false,
                                    reason: "被控端当前正处于另一远控会话中".to_string(),
                                    auth_type: String::new(),
                                    controlled_device_id: cfg_snapshot.device_id,
                                    controlled_device_name: cfg_snapshot.device_name,
                                    controlled_public_key: String::new(),
                                    controlled_candidates: Vec::new(),
                                    screen_width: 0,
                                    screen_height: 0,
                                    relay_port: None,
                                    relay_token: None,
                                });
                                continue;
                            }

                            let matched_opt = if same_owner && cfg_snapshot.allow_same_owner_direct_connect {
                                Some("SAME_OWNER")
                            } else {
                                verify_incoming_auth(&cfg_snapshot, &session_id, &auth_proof)
                            };
                            let Some(matched_auth) = matched_opt else {
                                let reject_reason = if same_owner && auth_proof.trim().is_empty() {
                                    "对方未开启同账号免密直连，请输入验证码"
                                } else {
                                    "验证码不正确或已失效"
                                };
                                let now_str = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
                                let rec = ControlRecord {
                                    id: Uuid::new_v4().to_string(),
                                    direction: "INCOMING".to_string(),
                                    peer_device_id: from_device_id.clone(),
                                    peer_device_name: from_device_name.clone(),
                                    transport_mode: "未建连".to_string(),
                                    auth_type: "验证码错误".to_string(),
                                    started_at: now_str.clone(),
                                    ended_at: now_str,
                                    duration_sec: 0,
                                    result_note: reject_reason.to_string(),
                                };
                                let updated = storage.append_history(rec);
                                {
                                    let mut st = shared.lock().unwrap();
                                    st.history = updated;
                                    st.push_toast(format!("已拦截来自 {} 的连接请求: {}", AppConfig::format_device_id(&from_device_id), reject_reason));
                                }
                                let _ = sig_out_tx.send(SignalMessage::ConnectResp {
                                    session_id,
                                    accepted: false,
                                    reason: reject_reason.to_string(),
                                    auth_type: String::new(),
                                    controlled_device_id: cfg_snapshot.device_id,
                                    controlled_device_name: cfg_snapshot.device_name,
                                    controlled_public_key: String::new(),
                                    controlled_candidates: Vec::new(),
                                    screen_width: 0,
                                    screen_height: 0,
                                    relay_port: None,
                                    relay_token: None,
                                });
                                continue;
                            };

                            let kx = KeyExchangePair::generate();
                            let my_pub = kx.public_hex.clone();
                            let Ok(cipher) = kx.derive_cipher(&controller_public_key, &session_id) else {
                                continue;
                            };
                            let (sw, sh) = host.screen_dimensions();
                            udp_mux
                                .refresh_probe_and_wait(
                                    &shared,
                                    &server_host,
                                    signal_port,
                                    &cfg_snapshot.device_id,
                                    &auth_token,
                                )
                                .await;
                            let local_cands = udp_mux.session_candidates(host.as_ref(), &shared);

                            pending_controlled = Some(PendingControlledHandshake {
                                session_id: session_id.clone(),
                                from_id: from_device_id,
                                from_name: from_device_name,
                                auth_type_code: matched_auth,
                                cipher: Arc::new(cipher),
                            });

                            let _ = sig_out_tx.send(SignalMessage::ConnectResp {
                                session_id,
                                accepted: true,
                                reason: "OK".to_string(),
                                auth_type: matched_auth.to_string(),
                                controlled_device_id: cfg_snapshot.device_id,
                                controlled_device_name: cfg_snapshot.device_name,
                                controlled_public_key: my_pub,
                                controlled_candidates: local_cands,
                                screen_width: sw,
                                screen_height: sh,
                                relay_port: None,
                                relay_token: None,
                            });
                        }
                        SignalMessage::RelayInfo {
                            session_id,
                            relay_port,
                            relay_token,
                            controller_candidates,
                            force_relay,
                        } => {
                            let Some(pc) = pending_controlled.take() else {
                                continue;
                            };
                            if pc.session_id != session_id {
                                continue;
                            }
                            if let Some(old) = incoming_handle.take() {
                                let _ = old.stop_tx.send(true);
                            }
                            let handle = spawn_controlled_session(
                                pc,
                                server_host.clone(),
                                relay_port,
                                relay_token,
                                controller_candidates,
                                force_relay,
                                udp_mux.clone(),
                                shared.clone(),
                                storage.clone(),
                                host.clone(),
                                clipboard.clone(),
                            );
                            incoming_handle = Some(handle);
                        }
                        SignalMessage::ConnectResp {
                            session_id,
                            accepted,
                            reason,
                            auth_type,
                            controlled_device_id,
                            controlled_device_name,
                            controlled_public_key,
                            controlled_candidates,
                            screen_width,
                            screen_height,
                            relay_port,
                            relay_token,
                        } => {
                            let Some(pctrl) = pending_ctrl.take() else {
                                continue;
                            };
                            if pctrl.session_id != session_id {
                                continue;
                            }
                            if !accepted {
                                let is_reconnecting = reconnect_state.is_some();
                                let fatal_auth = reason.contains("验证码")
                                    || reason.contains("互控")
                                    || reason.contains("纯主控");
                                if is_reconnecting && !fatal_auth {
                                    let mut st = shared.lock().unwrap();
                                    if let Some(v) = &mut st.viewer {
                                        v.status_text = format!("重连等待中 ({reason})...");
                                    }
                                    st.request_repaint();
                                    continue;
                                }
                                reconnect_state = None;
                                last_viewer_target = None;
                                let now_str = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
                                let rec = ControlRecord {
                                    id: Uuid::new_v4().to_string(),
                                    direction: "OUTGOING".to_string(),
                                    peer_device_id: pctrl.target_id.clone(),
                                    peer_device_name: controlled_device_name,
                                    transport_mode: "未建连".to_string(),
                                    auth_type: "鉴权失败".to_string(),
                                    started_at: now_str.clone(),
                                    ended_at: now_str,
                                    duration_sec: 0,
                                    result_note: reason.clone(),
                                };
                                let updated = storage.append_history(rec);
                                let mut st = shared.lock().unwrap();
                                st.history = updated;
                                st.viewer = None;
                                st.connecting_hint = None;
                                st.push_toast(format!("连接失败: {reason}"));
                                continue;
                            }

                            reconnect_state = None;

                            let Ok(cipher) = pctrl.kx.derive_cipher(&controlled_public_key, &session_id) else {
                                let mut st = shared.lock().unwrap();
                                st.connecting_hint = None;
                                st.push_toast("端到端密钥协商失败");
                                continue;
                            };

                            // Save partner device automatically into device book
                            {
                                let mut st = shared.lock().unwrap();
                                let save_perm = if auth_type == "PERMANENT" {
                                    Some(pctrl.raw_code.as_str())
                                } else {
                                    None
                                };
                                st.config.upsert_saved_device(
                                    &controlled_device_id,
                                    &controlled_device_name,
                                    "",
                                    save_perm,
                                );
                                let _ = storage.save_config(&st.config);
                            }

                            let r_port = relay_port.unwrap_or_else(|| shared.lock().unwrap().config.relay_port);
                            let r_tok = relay_token.unwrap_or_default();

                            let handle = spawn_controller_session(
                                session_id,
                                controlled_device_id,
                                controlled_device_name,
                                auth_type,
                                screen_width,
                                screen_height,
                                Arc::new(cipher),
                                controlled_candidates,
                                pctrl.force_relay,
                                server_host.clone(),
                                r_port,
                                r_tok,
                                sig_out_tx.clone(),
                                internal_tx.clone(),
                                udp_mux.clone(),
                                shared.clone(),
                                storage.clone(),
                                clipboard.clone(),
                            );
                            viewer_handle = Some(handle);
                        }
                        SignalMessage::SwitchRelay { session_id, .. } => {
                            if let Some(ih) = &incoming_handle {
                                if ih.session_id == session_id {
                                    let _ = ih.switch_relay_tx.send(());
                                }
                            }
                        }
                        SignalMessage::SessionEnd { session_id, .. } => {
                            if viewer_handle.as_ref().map(|h| h.session_id.as_str()) == Some(session_id.as_str()) {
                                if let Some(vh) = viewer_handle.take() {
                                    let _ = vh.stop_tx.send(true);
                                }
                            }
                            if incoming_handle.as_ref().map(|h| h.session_id.as_str()) == Some(session_id.as_str()) {
                                if let Some(ih) = incoming_handle.take() {
                                    let _ = ih.stop_tx.send(true);
                                }
                                let mut st = shared.lock().unwrap();
                                st.incoming = None;
                                st.request_repaint();
                            }
                        }
                        SignalMessage::Error { message } => {
                            if let Some(reason) = message.strip_prefix("AUTH_FAILED:") {
                                let reason_trim = reason.trim().to_string();
                                if reason_trim.contains("已归属用户")
                                    || reason_trim.contains("已绑定其他账号")
                                    || reason_trim.contains("禁止跨账号抢注")
                                {
                                    let mut st = shared.lock().unwrap();
                                    let host_copy = st.config.server_host.clone();
                                    let user_copy = st.config.auth_username.clone();
                                    let new_id = st
                                        .config
                                        .rotate_device_id_for_account(&host_copy, &user_copy);
                                    let _ = storage.save_config(&st.config);
                                    st.push_toast(format!(
                                        "检测到原设备识别码已归属其他账号，已分配新识别码 {} 并重新注册",
                                        AppConfig::format_device_id(&new_id)
                                    ));
                                    reconnect_requested = true;
                                    break;
                                }
                                let mut st = shared.lock().unwrap();
                                st.connecting_hint = None;
                                st.signal_connected = false;
                                st.config.auth_token.clear();
                                st.config.auth_token_expires_at = 0;
                                st.auth_error = Some(reason_trim.clone());
                                let _ = storage.save_config(&st.config);
                                st.push_toast(format!("鉴权失效: {reason_trim}"));
                                reconnect_requested = true;
                                break;
                            }
                            let mut st = shared.lock().unwrap();
                            st.connecting_hint = None;
                            st.push_toast(format!("服务端提示: {message}"));
                        }
                        _ => {}
                    }
                }
            }
        }

        writer_task.abort();
        reader_task.abort();
        {
            let mut st = shared.lock().unwrap();
            st.signal_connected = false;
            st.request_repaint();
        }
        if !reconnect_requested {
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    }
}

enum EstablishedTransport {
    P2p {
        peer_addr: SocketAddr,
        udp_sock: Arc<UdpSocket>,
        udp_rx: mpsc::UnboundedReceiver<(SocketAddr, Vec<u8>)>,
    },
    Relay {
        stream: TcpStream,
    },
}

fn build_punch_packet(pkt_type: u8, session_tag: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(8);
    out.extend_from_slice(&UDP_MAGIC);
    out.push(pkt_type);
    out.push(0);
    out.extend_from_slice(&session_tag.to_be_bytes());
    out
}

fn fragment_udp_payload(session_tag: u32, frame_seq: u32, encrypted: &[u8]) -> Vec<Vec<u8>> {
    let chunks: Vec<&[u8]> = encrypted.chunks(UDP_CHUNK_PAYLOAD_MAX).collect();
    let total = chunks.len().max(1) as u16;
    let mut packets = Vec::with_capacity(chunks.len());
    for (idx, part) in chunks.into_iter().enumerate() {
        let mut pkt = Vec::with_capacity(16 + part.len());
        pkt.extend_from_slice(&UDP_MAGIC);
        pkt.push(UDP_PKT_DATA_CHUNK);
        pkt.push(0);
        pkt.extend_from_slice(&session_tag.to_be_bytes());
        pkt.extend_from_slice(&frame_seq.to_be_bytes());
        pkt.extend_from_slice(&(idx as u16).to_be_bytes());
        pkt.extend_from_slice(&total.to_be_bytes());
        pkt.extend_from_slice(part);
        packets.push(pkt);
    }
    packets
}

struct UdpChunkAssembler {
    buckets: HashMap<u32, (Instant, u16, HashMap<u16, Vec<u8>>)>,
}

impl UdpChunkAssembler {
    fn new() -> Self {
        Self {
            buckets: HashMap::new(),
        }
    }

    fn feed(&mut self, pkt: &[u8]) -> Option<Vec<u8>> {
        if pkt.len() < 16 || pkt[0..2] != UDP_MAGIC || pkt[2] != UDP_PKT_DATA_CHUNK {
            return None;
        }
        let seq = u32::from_be_bytes([pkt[8], pkt[9], pkt[10], pkt[11]]);
        let idx = u16::from_be_bytes([pkt[12], pkt[13]]);
        let total = u16::from_be_bytes([pkt[14], pkt[15]]);
        if total == 0 || idx >= total || total > 8192 {
            return None;
        }

        let now = Instant::now();
        if self.buckets.len() > 24 {
            self.buckets
                .retain(|_, (ts, _, _)| now.duration_since(*ts) < Duration::from_secs(2));
        }

        let entry = self
            .buckets
            .entry(seq)
            .or_insert_with(|| (now, total, HashMap::with_capacity(total as usize)));
        entry.2.insert(idx, pkt[16..].to_vec());

        if entry.2.len() == total as usize {
            let (_, tot, mut parts) = self.buckets.remove(&seq)?;
            let mut full = Vec::new();
            for i in 0..tot {
                full.extend_from_slice(&parts.remove(&i)?);
            }
            return Some(full);
        }
        None
    }
}

async fn connect_tcp_relay(
    server_host: &str,
    relay_port: u16,
    session_id: &str,
    device_id: &str,
    role: &str,
    relay_token: &str,
) -> Result<TcpStream, String> {
    let addr = format!("{server_host}:{relay_port}");
    let mut stream = tokio::time::timeout(Duration::from_secs(8), TcpStream::connect(&addr))
        .await
        .map_err(|_| "连接中继服务器超时".to_string())?
        .map_err(|e| format!("连接中继服务器失败: {e}"))?;
    let _ = stream.set_nodelay(true);

    let bind_pkt = RelayHandshakePacket {
        msg_type: "RELAY_BIND".to_string(),
        session_id: session_id.to_string(),
        device_id: Some(device_id.to_string()),
        role: Some(role.to_string()),
        relay_token: Some(relay_token.to_string()),
    };
    write_len_json(&mut stream, &bind_pkt)
        .await
        .map_err(|e| format!("发送中继绑定请求失败: {e}"))?;

    let ready: RelayHandshakePacket = tokio::time::timeout(
        Duration::from_secs(12),
        read_len_json(&mut stream, 64 * 1024),
    )
    .await
    .map_err(|_| "等待中继通道对端就绪超时".to_string())?
    .map_err(|e| format!("中继握手失败: {e}"))?;

    if ready.msg_type != "RELAY_READY" {
        return Err("中继服务器拒绝配对".to_string());
    }
    Ok(stream)
}

#[allow(clippy::too_many_arguments)]
fn spawn_controller_session(
    session_id: String,
    peer_id: String,
    peer_name: String,
    auth_type: String,
    init_w: u32,
    init_h: u32,
    cipher: Arc<SessionCipher>,
    peer_candidates: Vec<String>,
    force_relay: bool,
    server_host: String,
    relay_port: u16,
    relay_token: String,
    sig_out_tx: mpsc::UnboundedSender<SignalMessage>,
    internal_tx: mpsc::UnboundedSender<EngineInternalEvent>,
    udp_mux: Arc<UdpMultiplexer>,
    shared: Arc<Mutex<SharedAppState>>,
    storage: Arc<StorageManager>,
    clipboard: Arc<dyn ClipboardFactory>,
) -> ActiveSessionHandle {
    let (stop_tx, mut stop_rx) = watch::channel(false);
    let (switch_relay_tx, _switch_relay_rx) = mpsc::unbounded_channel();
    let (outbound_tx, mut outbound_rx) = mpsc::unbounded_channel::<PeerMessage>();
    let (file_cmd_tx, mut file_cmd_rx) = mpsc::unbounded_channel::<SessionFileCommand>();
    let sess_clone = session_id.clone();

    tokio::spawn(async move {
        let started_wall = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let started_inst = Instant::now();
        let (my_device_id, p2p_timeout_ms, init_preset) = {
            let mut st = shared.lock().unwrap();
            st.connecting_hint = None;
            let prev = st.viewer.take().filter(|v| v.peer_id == peer_id);
            let prev_frame = prev.as_ref().and_then(|v| v.latest_frame.clone());
            let prev_audio = prev.as_ref().map(|v| v.audio_enabled).unwrap_or(false);
            let prev_h264 = prev.as_ref().map(|v| v.prefer_h264).unwrap_or(false);
            let prev_mon = prev.as_ref().map(|v| v.active_monitor).unwrap_or(0);
            let prev_mons = prev.as_ref().map(|v| v.monitors.clone()).unwrap_or_default();
            st.viewer = Some(ViewerSessionView {
                peer_id: peer_id.clone(),
                peer_name: if peer_name.is_empty() {
                    AppConfig::format_device_id(&peer_id)
                } else {
                    peer_name.clone()
                },
                link_mode: LinkMode::Negotiating,
                rtt_ms: 0,
                fps: 0,
                remote_width: init_w.max(1280),
                remote_height: init_h.max(720),
                peer_local_owner_busy: false,
                latest_frame: prev_frame,
                latest_h264: None,
                status_text: if force_relay {
                    "已启用强制中继，正在建立加密中继通道...".to_string()
                } else {
                    "正在并发执行 UDP P2P 打洞...".to_string()
                },
                file_manager: prev
                    .map(|v| v.file_manager)
                    .unwrap_or_default(),
                monitors: prev_mons,
                active_monitor: prev_mon,
                audio_enabled: prev_audio,
                audio_pcm_queue: VecDeque::new(),
                capture_backend: "DXGI".to_string(),
                codec_name: "Tile-JPEG".to_string(),
                bitrate_kbps: 0,
                prefer_h264: prev_h264,
                reconnecting: false,
                reconnect_attempt: 0,
                reconnect_max_attempts: 5,
                p2p_diag: if force_relay {
                    "已开启强制中继（跳过 UDP 打洞）".to_string()
                } else {
                    "正在并发执行 UDP P2P 打洞...".to_string()
                },
            });
            st.request_repaint();
            (
                st.config.device_id.clone(),
                st.config.p2p_timeout_ms.max(800),
                st.config.quality_preset,
            )
        };

        let tag = session_tag_u32(&session_id);
        let (udp_tx, mut udp_rx) = mpsc::unbounded_channel();
        udp_mux.routes.write().await.insert(tag, udp_tx);

        // Step 1: Attempt UDP P2P Hole Punching unless force_relay
        let mut established: Option<EstablishedTransport> = None;
        let my_pub_udp_snap = shared
            .lock()
            .map(|st| st.public_udp_addr.clone())
            .unwrap_or_default();
        let punch_diag: String;

        if force_relay {
            punch_diag = "已开启强制中继（跳过 UDP 打洞）".to_string();
        } else {
            let parsed_cands: Vec<SocketAddr> = peer_candidates
                .iter()
                .filter_map(|s| s.parse::<SocketAddr>().ok())
                .collect();

            if parsed_cands.is_empty() {
                punch_diag = "对端未提供任何 UDP 候选地址，直接回退中继".to_string();
            } else {
                let extra_tier1 = expand_symmetric_nat_candidates(
                    &parsed_cands,
                    &[1, 2, 3, 4, -1, -2, -3, -4],
                );
                let extra_tier2 = expand_symmetric_nat_candidates(
                    &parsed_cands,
                    &[5, 6, 7, 8, 9, 10, 11, 12],
                );
                let punch_started = Instant::now();
                let deadline = tokio::time::Instant::now() + Duration::from_millis(p2p_timeout_ms);
                let mut punch_tick = tokio::time::interval(Duration::from_millis(120));
                let ping_pkt = build_punch_packet(UDP_PKT_PUNCH_PING, tag);
                let pong_pkt = build_punch_packet(UDP_PKT_PUNCH_PONG, tag);
                let mut tick_count: u32 = 0;
                let mut sent_pkts: u32 = 0;
                let mut recv_pkts: u32 = 0;
                let mut sym_probed = false;
                let mut matched_src: Option<SocketAddr> = None;

                while tokio::time::Instant::now() < deadline {
                    tokio::select! {
                        _ = stop_rx.changed() => break,
                        _ = punch_tick.tick() => {
                            for cand in &parsed_cands {
                                udp_mux.send_to_addr(&ping_pkt, *cand).await;
                                sent_pkts = sent_pkts.saturating_add(1);
                            }
                            if tick_count >= 3 && !extra_tier1.is_empty() {
                                sym_probed = true;
                                for cand in &extra_tier1 {
                                    udp_mux.send_to_addr(&ping_pkt, *cand).await;
                                    sent_pkts = sent_pkts.saturating_add(1);
                                }
                            }
                            if tick_count >= 6 && !extra_tier2.is_empty() {
                                sym_probed = true;
                                for cand in &extra_tier2 {
                                    udp_mux.send_to_addr(&ping_pkt, *cand).await;
                                    sent_pkts = sent_pkts.saturating_add(1);
                                }
                            }
                            tick_count = tick_count.saturating_add(1);
                        }
                        Some((src, pkt)) = udp_rx.recv() => {
                            if pkt.len() >= 8 && pkt[0..2] == UDP_MAGIC {
                                recv_pkts = recv_pkts.saturating_add(1);
                                if pkt[2] == UDP_PKT_PUNCH_PING {
                                    udp_mux.send_to_addr(&pong_pkt, src).await;
                                    udp_mux.send_to_addr(&ping_pkt, src).await;
                                    sent_pkts = sent_pkts.saturating_add(2);
                                } else if pkt[2] == UDP_PKT_PUNCH_PONG {
                                    udp_mux.send_to_addr(&pong_pkt, src).await;
                                    udp_mux.send_to_addr(&pong_pkt, src).await;
                                    sent_pkts = sent_pkts.saturating_add(2);
                                    matched_src = Some(src);
                                    info!("Controller P2P hole punch succeeded -> {}", src);
                                    established = Some(EstablishedTransport::P2p {
                                        peer_addr: src,
                                        udp_sock: udp_mux.socket_for(src),
                                        udp_rx,
                                    });
                                    break;
                                }
                            }
                        }
                    }
                }

                let elapsed_ms = punch_started.elapsed().as_millis();
                if let Some(src) = matched_src {
                    let sym_note = if sym_probed { "，含对称端口探测" } else { "" };
                    punch_diag = format!(
                        "P2P 直连成功 -> {src} | 耗时 {elapsed_ms}ms | 主候选 {} 个{sym_note} | 收/发 {recv_pkts}/{sent_pkts} 包",
                        parsed_cands.len()
                    );
                } else {
                    let hint = if my_pub_udp_snap.is_empty() {
                        "本机未探测到公网 UDP（检查 UDP 21116 或代理拦截）"
                    } else if !has_public_candidate(&parsed_cands) {
                        "对端未上报公网 UDP（检查对端 UDP 21116 探测）"
                    } else if recv_pkts == 0 {
                        "未收到对端任何 UDP 包（疑似对称型 NAT 或本机防火墙拦截）"
                    } else {
                        "收到单向 PING 但未完成 PONG 握手（疑似单侧 NAT 过滤）"
                    };
                    let my_pub_disp = if my_pub_udp_snap.is_empty() {
                        "未探测到"
                    } else {
                        my_pub_udp_snap.as_str()
                    };
                    punch_diag = format!(
                        "打洞超时回退中继 ({elapsed_ms}ms) | {hint} | 本机公网UDP: {my_pub_disp} | 对端候选: {} | 收/发 {recv_pkts}/{sent_pkts}",
                        format_cand_list(&parsed_cands)
                    );
                }
            }
        }
        {
            let mut st = shared.lock().unwrap();
            st.last_p2p_diag = punch_diag.clone();
            if let Some(v) = &mut st.viewer {
                v.p2p_diag = punch_diag;
            }
            st.request_repaint();
        }

        // Step 2: Fallback to TCP Relay if P2P did not succeed
        if established.is_none() && !*stop_rx.borrow() {
            info!("Controller falling back to TCP Relay for session {}", session_id);
            {
                let mut st = shared.lock().unwrap();
                if let Some(v) = &mut st.viewer {
                    v.status_text = "P2P 直连不可达，正在自动回退至中继服务器...".to_string();
                }
                st.request_repaint();
            }
            let _ = sig_out_tx.send(SignalMessage::SwitchRelay {
                session_id: session_id.clone(),
                reason: "P2P_FALLBACK".to_string(),
            });
            match connect_tcp_relay(
                &server_host,
                relay_port,
                &session_id,
                &my_device_id,
                "CONTROLLER",
                &relay_token,
            )
            .await
            {
                Ok(stream) => {
                    established = Some(EstablishedTransport::Relay { stream });
                }
                Err(err) => {
                    let mut st = shared.lock().unwrap();
                    st.viewer = None;
                    st.push_toast(format!("P2P 及中继回退均失败: {err}"));
                }
            }
        }

        let mut transport_label = "未建连".to_string();
        let mut end_note = "连接已断开".to_string();
        let mut session_was_established = false;

        if let Some(transport) = established {
            session_was_established = true;
            let link_mode = match &transport {
                EstablishedTransport::P2p { peer_addr, .. } => {
                    transport_label = "P2P 直连".to_string();
                    LinkMode::P2pDirect(peer_addr.to_string())
                }
                EstablishedTransport::Relay { .. } => {
                    transport_label = "中继转发".to_string();
                    LinkMode::TcpRelay
                }
            };
            {
                let mut st = shared.lock().unwrap();
                if let Some(v) = &mut st.viewer {
                    v.link_mode = link_mode;
                    v.reconnecting = false;
                    v.reconnect_attempt = 0;
                    v.status_text = "安全加密传输中".to_string();
                }
                st.request_repaint();
            }

            // Send initial quality preference
            let _ = outbound_rx; // keep ownership clean below
            end_note = run_controller_media_loop(
                tag,
                init_preset,
                transport,
                cipher,
                &mut outbound_rx,
                &mut file_cmd_rx,
                &mut stop_rx,
                &shared,
                &clipboard,
            )
            .await;
        }

        udp_mux.routes.write().await.remove(&tag);

        let unexpected_drop = session_was_established
            && !*stop_rx.borrow()
            && !matches!(
                end_note.as_str(),
                "正常结束远控"
                    | "主控端主动断开"
                    | "被控端主动断开"
                    | "被控端结束会话"
                    | "被控端主动断开远控"
            );

        let ended_wall = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let auth_label = match auth_type.as_str() {
            "PERMANENT" => "长期验证码",
            "SAME_OWNER" => "同账号免密直连",
            _ => "单次验证码",
        };
        let end_note_toast = if !unexpected_drop
            && end_note != "正常结束远控"
            && end_note != "主控端主动断开"
        {
            Some(format!("远控会话已断开: {end_note}"))
        } else {
            None
        };
        let rec = ControlRecord {
            id: Uuid::new_v4().to_string(),
            direction: "OUTGOING".to_string(),
            peer_device_id: peer_id,
            peer_device_name: peer_name,
            transport_mode: transport_label,
            auth_type: auth_label.to_string(),
            started_at: started_wall,
            ended_at: ended_wall,
            duration_sec: started_inst.elapsed().as_secs(),
            result_note: end_note.clone(),
        };
        let updated = storage.append_history(rec);
        {
            let mut st = shared.lock().unwrap();
            st.history = updated;
            if unexpected_drop {
                if let Some(v) = &mut st.viewer {
                    v.reconnecting = true;
                    v.reconnect_attempt = 1;
                    v.reconnect_max_attempts = 5;
                    v.status_text = format!("网络波动 ({end_note})，正在自动重连...");
                }
                st.request_repaint();
            } else {
                st.viewer = None;
                if let Some(msg) = end_note_toast {
                    st.push_toast(msg);
                } else {
                    st.request_repaint();
                }
            }
        }
        if unexpected_drop {
            let _ = internal_tx.send(EngineInternalEvent::ViewerUnexpectedDrop {
                session_id,
                reason: end_note,
            });
        }
    });

    ActiveSessionHandle {
        session_id: sess_clone,
        stop_tx,
        switch_relay_tx,
        outbound_tx,
        file_cmd_tx,
    }
}

fn upsert_transfer_ui(shared: &Arc<Mutex<SharedAppState>>, item: TransferProgressItem) {
    let mut st = shared.lock().unwrap();
    if let Some(v) = &mut st.viewer {
        if let Some(existing) = v
            .file_manager
            .transfers
            .iter_mut()
            .find(|t| t.transfer_id == item.transfer_id)
        {
            *existing = item;
        } else {
            v.file_manager.transfers.insert(0, item);
            if v.file_manager.transfers.len() > 60 {
                v.file_manager.transfers.truncate(60);
            }
        }
    }
    st.request_repaint();
}

fn mark_transfer_terminal(
    shared: &Arc<Mutex<SharedAppState>>,
    transfer_id: u32,
    status: TransferStatus,
    message: String,
    final_bytes: Option<u64>,
) {
    let mut st = shared.lock().unwrap();
    if let Some(v) = &mut st.viewer {
        if let Some(existing) = v
            .file_manager
            .transfers
            .iter_mut()
            .find(|t| t.transfer_id == transfer_id)
        {
            existing.status = status;
            existing.message = message;
            if let Some(b) = final_bytes {
                existing.transferred_bytes = b;
            }
        }
    }
    st.request_repaint();
}

async fn send_peer_msg_p2p(
    udp_sock: &UdpSocket,
    peer_addr: SocketAddr,
    session_tag: u32,
    udp_seq: &mut u32,
    cipher: &SessionCipher,
    direction_dir: u8,
    msg: &PeerMessage,
) {
    if let Ok(plain) = msg.encode_wire() {
        if let Ok(enc) = cipher.encrypt(direction_dir, &plain) {
            send_udp_fragmented(udp_sock, peer_addr, session_tag, udp_seq, &enc).await;
        }
    }
}

async fn send_peer_msg_relay(
    r_write: &mut tokio::net::tcp::OwnedWriteHalf,
    cipher: &SessionCipher,
    direction_dir: u8,
    msg: &PeerMessage,
) -> std::io::Result<()> {
    if let Ok(plain) = msg.encode_wire() {
        if let Ok(enc) = cipher.encrypt(direction_dir, &plain) {
            write_raw_frame(r_write, &enc).await?;
        }
    }
    Ok(())
}

fn handle_controller_file_cmd(
    cmd: SessionFileCommand,
    next_transfer_id: &mut u32,
    next_req_id: &mut u32,
    file_engine: &mut SessionFileEngine,
    shared: &Arc<Mutex<SharedAppState>>,
) -> Vec<PeerMessage> {
    let mut out = Vec::new();
    match cmd {
        SessionFileCommand::ListRemote { path } => {
            let req_id = *next_req_id;
            *next_req_id = next_req_id.wrapping_add(1).max(1);
            {
                let mut st = shared.lock().unwrap();
                if let Some(v) = &mut st.viewer {
                    v.file_manager.remote_loading = true;
                    v.file_manager.remote_error = None;
                }
                st.request_repaint();
            }
            out.push(PeerMessage::FileListReq { req_id, path });
        }
        SessionFileCommand::Download {
            remote_path,
            local_dir,
            is_clipboard_stage,
            batch_seq,
        } => {
            let tid = *next_transfer_id;
            *next_transfer_id = next_transfer_id.wrapping_add(1).max(1);
            let file_name = std::path::Path::new(&remote_path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("file")
                .to_string();
            file_engine.pending_downloads.insert(
                tid,
                (
                    local_dir.clone(),
                    remote_path.clone(),
                    is_clipboard_stage,
                    batch_seq,
                ),
            );
            upsert_transfer_ui(
                shared,
                TransferProgressItem {
                    transfer_id: tid,
                    direction: TransferDirection::Download,
                    file_name,
                    local_path: local_dir,
                    remote_path: remote_path.clone(),
                    total_size: 0,
                    transferred_bytes: 0,
                    bytes_per_sec: 0.0,
                    status: TransferStatus::Pending,
                    message: "等待被控端响应...".to_string(),
                    is_clipboard_stage,
                    clipboard_batch_seq: batch_seq,
                },
            );
            out.push(PeerMessage::FilePullReq {
                transfer_id: tid,
                remote_path,
                resume_offset: 0,
            });
        }
        SessionFileCommand::Upload {
            local_path,
            remote_dir,
            is_clipboard_stage,
            batch_seq,
        } => {
            let meta = match std::fs::metadata(&local_path) {
                Ok(m) if m.is_file() => m,
                _ => {
                    shared
                        .lock()
                        .unwrap()
                        .push_toast(format!("跳过非普通文件: {}", local_path.display()));
                    return out;
                }
            };
            let tid = *next_transfer_id;
            *next_transfer_id = next_transfer_id.wrapping_add(1).max(1);
            let file_name = local_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("file.bin")
                .to_string();
            let total_size = meta.len();
            file_engine.pending_uploads.insert(
                tid,
                (
                    local_path.clone(),
                    remote_dir.clone(),
                    is_clipboard_stage,
                    batch_seq,
                ),
            );
            upsert_transfer_ui(
                shared,
                TransferProgressItem {
                    transfer_id: tid,
                    direction: TransferDirection::Upload,
                    file_name: file_name.clone(),
                    local_path,
                    remote_path: remote_dir.clone(),
                    total_size,
                    transferred_bytes: 0,
                    bytes_per_sec: 0.0,
                    status: TransferStatus::Pending,
                    message: "请求上传...".to_string(),
                    is_clipboard_stage,
                    clipboard_batch_seq: batch_seq,
                },
            );
            out.push(PeerMessage::FilePushStart {
                transfer_id: tid,
                remote_dir,
                file_name,
                total_size,
                is_clipboard_stage,
                clipboard_batch_seq: batch_seq,
            });
        }
        SessionFileCommand::Cancel { transfer_id } => {
            file_engine.cancel_transfer(transfer_id);
            mark_transfer_terminal(
                shared,
                transfer_id,
                TransferStatus::Cancelled,
                "已取消".to_string(),
                None,
            );
            out.push(PeerMessage::FileTransferCancel {
                transfer_id,
                reason: "用户取消传输".to_string(),
            });
        }
        SessionFileCommand::PullPendingClipboardFiles => {
            let pending = {
                let mut st = shared.lock().unwrap();
                st.viewer
                    .as_mut()
                    .and_then(|v| v.file_manager.pending_remote_clip_files.take())
            };
            if let Some((batch_seq, files)) = pending {
                let stage_dir = clipboard_stage_dir(batch_seq);
                let regular: Vec<ClipboardFileMeta> =
                    files.into_iter().filter(|f| !f.is_dir).collect();
                if !regular.is_empty() {
                    file_engine
                        .clip_batches
                        .insert(batch_seq, (regular.len(), Vec::new()));
                    for f in regular {
                        out.extend(handle_controller_file_cmd(
                            SessionFileCommand::Download {
                                remote_path: f.remote_path,
                                local_dir: stage_dir.clone(),
                                is_clipboard_stage: true,
                                batch_seq: Some(batch_seq),
                            },
                            next_transfer_id,
                            next_req_id,
                            file_engine,
                            shared,
                        ));
                    }
                }
            }
        }
    }
    out
}

fn poll_controller_clipboard_sync(
    clip_watcher: &mut dyn ClipboardWatcherAdapter,
    clip_seq: &mut u32,
    next_transfer_id: &mut u32,
    next_req_id: &mut u32,
    file_engine: &mut SessionFileEngine,
    shared: &Arc<Mutex<SharedAppState>>,
) -> Vec<PeerMessage> {
    let enabled = shared
        .lock()
        .unwrap()
        .viewer
        .as_ref()
        .map(|v| v.file_manager.clipboard_sync_enabled)
        .unwrap_or(false);
    if !enabled {
        return Vec::new();
    }
    let Some(payload) = clip_watcher.poll_change() else {
        return Vec::new();
    };
    *clip_seq = clip_seq.wrapping_add(1).max(1);
    let seq = *clip_seq;
    match payload {
        ClipboardPayload::Text(text) => vec![PeerMessage::ClipboardText { seq, text }],
        ClipboardPayload::Files(paths) => {
            // Auto-stage small/medium local files (<= 20 MB, <= 20 regular files) to Controlled PC
            // so Ctrl+V in remote Explorer pastes them natively!
            let mut regular = Vec::new();
            let mut total_bytes: u64 = 0;
            for p in paths {
                if let Ok(m) = std::fs::metadata(&p) {
                    if m.is_file() {
                        total_bytes = total_bytes.saturating_add(m.len());
                        regular.push(p);
                    } else {
                        return Vec::new();
                    }
                }
            }
            if regular.is_empty()
                || regular.len() > 20
                || total_bytes > CLIPBOARD_AUTO_PULL_MAX_BYTES
            {
                return Vec::new();
            }
            let mut out = Vec::new();
            let remote_stage_tag = format!("~clip:{seq}:{}", regular.len());
            for local_path in regular {
                out.extend(handle_controller_file_cmd(
                    SessionFileCommand::Upload {
                        local_path,
                        remote_dir: remote_stage_tag.clone(),
                        is_clipboard_stage: true,
                        batch_seq: Some(seq),
                    },
                    next_transfer_id,
                    next_req_id,
                    file_engine,
                    shared,
                ));
            }
            out
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_controller_media_loop(
    session_tag: u32,
    init_preset: ImageQualityPreset,
    transport: EstablishedTransport,
    cipher: Arc<SessionCipher>,
    outbound_rx: &mut mpsc::UnboundedReceiver<PeerMessage>,
    file_cmd_rx: &mut mpsc::UnboundedReceiver<SessionFileCommand>,
    stop_rx: &mut watch::Receiver<bool>,
    shared: &Arc<Mutex<SharedAppState>>,
    clipboard: &Arc<dyn ClipboardFactory>,
) -> String {
    let mut ping_tick = tokio::time::interval(Duration::from_secs(3));
    let mut file_tick = tokio::time::interval(Duration::from_millis(28));
    file_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut clip_tick = tokio::time::interval(Duration::from_millis(450));
    clip_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    let mut fps_counter: u32 = 0;
    let mut fps_window = Instant::now();
    let mut rx_bytes_window: usize = 0;
    let mut rx_rate_window = Instant::now();
    let mut udp_seq: u32 = 1;
    let mut canvas = ControllerCanvas::default();
    let mut file_engine = SessionFileEngine::default();
    let mut clip_watcher = clipboard.create_watcher();
    let mut clip_seq: u32 = 1;
    let mut next_transfer_id: u32 = 1;
    let mut next_req_id: u32 = 1;
    let mut last_ui_progress_push = Instant::now();

    let init_msg = PeerMessage::SetQuality {
        preset: init_preset,
    };

    match transport {
        EstablishedTransport::P2p {
            peer_addr,
            udp_sock,
            mut udp_rx,
        } => {
            send_peer_msg_p2p(&udp_sock, peer_addr, session_tag, &mut udp_seq, &cipher, 1, &init_msg).await;
            let mut assembler = UdpChunkAssembler::new();
            let mut last_recv = Instant::now();

            loop {
                tokio::select! {
                    _ = stop_rx.changed() => return "正常结束远控".to_string(),
                    _ = ping_tick.tick() => {
                        if last_recv.elapsed() > Duration::from_secs(15) {
                            return "P2P 连接超时断开".to_string();
                        }
                        let ping = PeerMessage::Ping { sent_ms: now_ms() };
                        send_peer_msg_p2p(&udp_sock, peer_addr, session_tag, &mut udp_seq, &cipher, 1, &ping).await;
                    }
                    _ = file_tick.tick() => {
                        let msgs = file_engine.pump_outgoing(true);
                        for m in &msgs {
                            send_peer_msg_p2p(&udp_sock, peer_addr, session_tag, &mut udp_seq, &cipher, 1, m).await;
                        }
                        if (!file_engine.outgoing.is_empty() || !file_engine.incoming.is_empty())
                            && last_ui_progress_push.elapsed() >= Duration::from_millis(200)
                        {
                            last_ui_progress_push = Instant::now();
                            for snap in file_engine.active_snapshots() {
                                upsert_transfer_ui(shared, snap);
                            }
                        }
                    }
                    _ = clip_tick.tick() => {
                        let cmsgs = poll_controller_clipboard_sync(
                            &mut *clip_watcher,
                            &mut clip_seq,
                            &mut next_transfer_id,
                            &mut next_req_id,
                            &mut file_engine,
                            shared,
                        );
                        for m in &cmsgs {
                            send_peer_msg_p2p(&udp_sock, peer_addr, session_tag, &mut udp_seq, &cipher, 1, m).await;
                        }
                    }
                    Some(fcmd) = file_cmd_rx.recv() => {
                        let fmsgs = handle_controller_file_cmd(
                            fcmd,
                            &mut next_transfer_id,
                            &mut next_req_id,
                            &mut file_engine,
                            shared,
                        );
                        for m in &fmsgs {
                            send_peer_msg_p2p(&udp_sock, peer_addr, session_tag, &mut udp_seq, &cipher, 1, m).await;
                        }
                    }
                    Some(out_msg) = outbound_rx.recv() => {
                        let is_close = matches!(out_msg, PeerMessage::CloseSession { .. });
                        mirror_outbound_viewer_state(shared, &out_msg);
                        send_peer_msg_p2p(&udp_sock, peer_addr, session_tag, &mut udp_seq, &cipher, 1, &out_msg).await;
                        if is_close {
                            return "主控端主动断开".to_string();
                        }
                    }
                    Some((_src, pkt)) = udp_rx.recv() => {
                        last_recv = Instant::now();
                        rx_bytes_window = rx_bytes_window.saturating_add(pkt.len());
                        update_viewer_bitrate_if_due(shared, &mut rx_bytes_window, &mut rx_rate_window);
                        if pkt.len() >= 8 && pkt[0..2] == UDP_MAGIC && pkt[2] == UDP_PKT_PUNCH_PING {
                            let pong = build_punch_packet(UDP_PKT_PUNCH_PONG, session_tag);
                            let _ = udp_sock.send_to(&pong, peer_addr).await;
                            continue;
                        }
                        if let Some(enc_full) = assembler.feed(&pkt) {
                            match handle_controller_incoming_packet(
                                &enc_full,
                                &cipher,
                                &mut fps_counter,
                                &mut fps_window,
                                &mut canvas,
                                &mut file_engine,
                                &mut *clip_watcher,
                                &mut next_transfer_id,
                                &mut next_req_id,
                                shared,
                            ) {
                                ControllerAction::None => {}
                                ControllerAction::SendMessages(replies) => {
                                    for r in &replies {
                                        send_peer_msg_p2p(&udp_sock, peer_addr, session_tag, &mut udp_seq, &cipher, 1, r).await;
                                    }
                                }
                                ControllerAction::Closed(reason) => return reason,
                            }
                        }
                    }
                }
            }
        }
        EstablishedTransport::Relay { stream } => {
            let (mut r_read, mut r_write) = stream.into_split();
            let (relay_in_tx, mut relay_in_rx) = mpsc::channel::<Vec<u8>>(64);
            let relay_reader_task = tokio::spawn(async move {
                while let Ok(frame) = read_raw_frame(&mut r_read, MAX_RELAY_FRAME_LEN).await {
                    if relay_in_tx.send(frame).await.is_err() {
                        break;
                    }
                }
            });

            let _ = send_peer_msg_relay(&mut r_write, &cipher, 1, &init_msg).await;
            let exit_reason = loop {
                tokio::select! {
                    _ = stop_rx.changed() => break "正常结束远控".to_string(),
                    _ = ping_tick.tick() => {
                        let ping = PeerMessage::Ping { sent_ms: now_ms() };
                        if send_peer_msg_relay(&mut r_write, &cipher, 1, &ping).await.is_err() {
                            break "中继连接已关闭".to_string();
                        }
                    }
                    _ = file_tick.tick() => {
                        let msgs = file_engine.pump_outgoing(false);
                        for m in &msgs {
                            if send_peer_msg_relay(&mut r_write, &cipher, 1, m).await.is_err() {
                                break;
                            }
                        }
                        if (!file_engine.outgoing.is_empty() || !file_engine.incoming.is_empty())
                            && last_ui_progress_push.elapsed() >= Duration::from_millis(200)
                        {
                            last_ui_progress_push = Instant::now();
                            for snap in file_engine.active_snapshots() {
                                upsert_transfer_ui(shared, snap);
                            }
                        }
                    }
                    _ = clip_tick.tick() => {
                        let cmsgs = poll_controller_clipboard_sync(
                            &mut *clip_watcher,
                            &mut clip_seq,
                            &mut next_transfer_id,
                            &mut next_req_id,
                            &mut file_engine,
                            shared,
                        );
                        for m in &cmsgs {
                            let _ = send_peer_msg_relay(&mut r_write, &cipher, 1, m).await;
                        }
                    }
                    Some(fcmd) = file_cmd_rx.recv() => {
                        let fmsgs = handle_controller_file_cmd(
                            fcmd,
                            &mut next_transfer_id,
                            &mut next_req_id,
                            &mut file_engine,
                            shared,
                        );
                        for m in &fmsgs {
                            let _ = send_peer_msg_relay(&mut r_write, &cipher, 1, m).await;
                        }
                    }
                    Some(out_msg) = outbound_rx.recv() => {
                        let is_close = matches!(out_msg, PeerMessage::CloseSession { .. });
                        mirror_outbound_viewer_state(shared, &out_msg);
                        let _ = send_peer_msg_relay(&mut r_write, &cipher, 1, &out_msg).await;
                        if is_close {
                            break "主控端主动断开".to_string();
                        }
                    }
                    frame_opt = relay_in_rx.recv() => {
                        let Some(enc_full) = frame_opt else {
                            break "对端已断开中继会话".to_string();
                        };
                        rx_bytes_window = rx_bytes_window.saturating_add(enc_full.len());
                        update_viewer_bitrate_if_due(shared, &mut rx_bytes_window, &mut rx_rate_window);
                        match handle_controller_incoming_packet(
                            &enc_full,
                            &cipher,
                            &mut fps_counter,
                            &mut fps_window,
                            &mut canvas,
                            &mut file_engine,
                            &mut *clip_watcher,
                            &mut next_transfer_id,
                            &mut next_req_id,
                            shared,
                        ) {
                            ControllerAction::None => {}
                            ControllerAction::SendMessages(replies) => {
                                let mut broken = false;
                                for r in &replies {
                                    if send_peer_msg_relay(&mut r_write, &cipher, 1, r).await.is_err() {
                                        broken = true;
                                        break;
                                    }
                                }
                                if broken {
                                    break "中继连接已关闭".to_string();
                                }
                            }
                            ControllerAction::Closed(reason) => break reason,
                        }
                    }
                }
            };
            relay_reader_task.abort();
            exit_reason
        }
    }
}

#[derive(Default)]
struct ControllerCanvas {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

fn mirror_outbound_viewer_state(shared: &Arc<Mutex<SharedAppState>>, msg: &PeerMessage) {
    match msg {
        PeerMessage::SetAudioEnabled { enabled } => {
            let mut st = shared.lock().unwrap();
            if let Some(v) = &mut st.viewer {
                v.audio_enabled = *enabled;
                if !*enabled {
                    v.audio_pcm_queue.clear();
                }
            }
            st.request_repaint();
        }
        PeerMessage::SetMonitor { monitor_index } => {
            let mut st = shared.lock().unwrap();
            if let Some(v) = &mut st.viewer {
                v.active_monitor = *monitor_index;
            }
            st.request_repaint();
        }
        PeerMessage::SetVideoCodec { prefer_h264 } => {
            let mut st = shared.lock().unwrap();
            if let Some(v) = &mut st.viewer {
                v.prefer_h264 = *prefer_h264;
            }
            st.request_repaint();
        }
        _ => {}
    }
}

fn update_viewer_bitrate_if_due(
    shared: &Arc<Mutex<SharedAppState>>,
    rx_bytes: &mut usize,
    window: &mut Instant,
) {
    let elapsed = window.elapsed().as_secs_f32();
    if elapsed >= 1.0 {
        let kbps = (((*rx_bytes as f32) * 8.0) / (elapsed * 1000.0)).round() as u32;
        *rx_bytes = 0;
        *window = Instant::now();
        let mut st = shared.lock().unwrap();
        if let Some(v) = &mut st.viewer {
            v.bitrate_kbps = kbps;
        }
        st.request_repaint();
    }
}

enum ControllerAction {
    None,
    SendMessages(Vec<PeerMessage>),
    Closed(String),
}

#[allow(clippy::too_many_arguments)]
fn handle_controller_incoming_packet(
    enc_full: &[u8],
    cipher: &SessionCipher,
    fps_counter: &mut u32,
    fps_window: &mut Instant,
    canvas: &mut ControllerCanvas,
    file_engine: &mut SessionFileEngine,
    clip_watcher: &mut dyn ClipboardWatcherAdapter,
    next_transfer_id: &mut u32,
    next_req_id: &mut u32,
    shared: &Arc<Mutex<SharedAppState>>,
) -> ControllerAction {
    let Ok(plain) = cipher.decrypt(enc_full) else {
        return ControllerAction::None;
    };
    let Some(msg) = PeerMessage::decode_wire(&plain) else {
        return ControllerAction::None;
    };
    match msg {
        PeerMessage::Pong { sent_ms } => {
            let rtt = now_ms().saturating_sub(sent_ms);
            let mut st = shared.lock().unwrap();
            if let Some(v) = &mut st.viewer {
                v.rtt_ms = rtt;
            }
            st.request_repaint();
        }
        PeerMessage::VideoFrame {
            seq,
            width,
            height,
            jpeg_bytes,
        } => {
            if let Ok(dyn_img) = image::load_from_memory(&jpeg_bytes) {
                let rgba = dyn_img.to_rgba8();
                let w = rgba.width();
                let h = rgba.height();
                canvas.width = w;
                canvas.height = h;
                canvas.rgba = rgba.into_raw();
                let decoded_frame = DecodedFrame {
                    width: w,
                    height: h,
                    rgba: canvas.rgba.clone(),
                };
                *fps_counter += 1;
                let elapsed = fps_window.elapsed().as_secs_f32();
                let updated_fps = if elapsed >= 1.0 {
                    let f = ((*fps_counter as f32) / elapsed).round() as u32;
                    *fps_counter = 0;
                    *fps_window = Instant::now();
                    Some(f)
                } else {
                    None
                };

                let mut st = shared.lock().unwrap();
                if let Some(v) = &mut st.viewer {
                    v.remote_width = width;
                    v.remote_height = height;
                    if let Some(f) = updated_fps {
                        v.fps = f;
                    }
                    v.latest_frame = Some((seq, decoded_frame));
                }
                st.request_repaint();
            }
            return ControllerAction::SendMessages(vec![PeerMessage::FrameAck { seq }]);
        }
        PeerMessage::VideoTiles {
            seq,
            frame_width,
            frame_height,
            tiles,
        } => {
            let expected_len = (frame_width as usize) * (frame_height as usize) * 4;
            if expected_len > 0 && expected_len <= 160 * 1024 * 1024 {
                if canvas.width != frame_width
                    || canvas.height != frame_height
                    || canvas.rgba.len() != expected_len
                {
                    canvas.width = frame_width;
                    canvas.height = frame_height;
                    canvas.rgba = vec![0u8; expected_len];
                }
                let frame_stride = (frame_width as usize) * 4;
                for tile in tiles {
                    if let Ok(dyn_img) = image::load_from_memory(&tile.jpeg_bytes) {
                        let rgba = dyn_img.to_rgba8();
                        let tw = rgba.width() as usize;
                        let th = rgba.height() as usize;
                        let raw = rgba.as_raw();
                        let x0 = tile.x as usize;
                        let y0 = tile.y as usize;
                        let copy_w = tw.min((frame_width as usize).saturating_sub(x0));
                        let copy_h = th.min((frame_height as usize).saturating_sub(y0));
                        let copy_bytes = copy_w * 4;
                        let src_stride = tw * 4;
                        for dy in 0..copy_h {
                            let dst_off = (y0 + dy) * frame_stride + x0 * 4;
                            let src_off = dy * src_stride;
                            canvas.rgba[dst_off..dst_off + copy_bytes]
                                .copy_from_slice(&raw[src_off..src_off + copy_bytes]);
                        }
                    }
                }
                let decoded_frame = DecodedFrame {
                    width: frame_width,
                    height: frame_height,
                    rgba: canvas.rgba.clone(),
                };
                *fps_counter += 1;
                let elapsed = fps_window.elapsed().as_secs_f32();
                let updated_fps = if elapsed >= 1.0 {
                    let f = ((*fps_counter as f32) / elapsed).round() as u32;
                    *fps_counter = 0;
                    *fps_window = Instant::now();
                    Some(f)
                } else {
                    None
                };

                let mut st = shared.lock().unwrap();
                if let Some(v) = &mut st.viewer {
                    v.remote_width = frame_width;
                    v.remote_height = frame_height;
                    if let Some(f) = updated_fps {
                        v.fps = f;
                    }
                    v.latest_frame = Some((seq, decoded_frame));
                }
                st.request_repaint();
            }
            return ControllerAction::SendMessages(vec![PeerMessage::FrameAck { seq }]);
        }
        PeerMessage::LocalOwnerActive { active } => {
            let mut st = shared.lock().unwrap();
            if let Some(v) = &mut st.viewer {
                v.peer_local_owner_busy = active;
            }
            st.request_repaint();
        }
        PeerMessage::MonitorList {
            monitors,
            active_index,
        } => {
            let mut st = shared.lock().unwrap();
            if let Some(v) = &mut st.viewer {
                v.monitors = monitors;
                v.active_monitor = active_index;
            }
            st.request_repaint();
        }
        PeerMessage::CodecStatus {
            codec_name,
            capture_backend,
            ..
        } => {
            let mut st = shared.lock().unwrap();
            if let Some(v) = &mut st.viewer {
                v.codec_name = codec_name;
                v.capture_backend = capture_backend;
            }
            st.request_repaint();
        }
        PeerMessage::AudioFrame { adpcm_bytes, .. } => {
            let pcm = decode_ima_adpcm_block(&adpcm_bytes);
            if !pcm.is_empty() {
                let mut st = shared.lock().unwrap();
                if let Some(v) = &mut st.viewer {
                    if v.audio_enabled {
                        while v.audio_pcm_queue.len() >= 16 {
                            v.audio_pcm_queue.pop_front();
                        }
                        v.audio_pcm_queue.push_back(pcm);
                    }
                }
            }
        }
        PeerMessage::VideoH264Frame {
            seq,
            width,
            height,
            is_keyframe,
            annex_b,
        } => {
            *fps_counter += 1;
            let elapsed = fps_window.elapsed().as_secs_f32();
            let updated_fps = if elapsed >= 1.0 {
                let f = ((*fps_counter as f32) / elapsed).round() as u32;
                *fps_counter = 0;
                *fps_window = Instant::now();
                Some(f)
            } else {
                None
            };
            let mut st = shared.lock().unwrap();
            if let Some(v) = &mut st.viewer {
                v.remote_width = width;
                v.remote_height = height;
                v.codec_name = "H.264".to_string();
                if let Some(f) = updated_fps {
                    v.fps = f;
                }
                v.latest_h264 = Some((seq, width, height, is_keyframe, annex_b));
            }
            st.request_repaint();
            return ControllerAction::SendMessages(vec![PeerMessage::FrameAck { seq }]);
        }
        // ---- Plan A: File Transfer messages received by Controller ----
        PeerMessage::FileListResp {
            path,
            entries,
            error,
            ..
        } => {
            let mut st = shared.lock().unwrap();
            if let Some(v) = &mut st.viewer {
                v.file_manager.remote_loading = false;
                if error.is_none() {
                    v.file_manager.remote_path = path;
                    v.file_manager.remote_entries = entries;
                }
                v.file_manager.remote_error = error;
            }
            st.request_repaint();
        }
        PeerMessage::FileTransferReady {
            transfer_id,
            file_name,
            total_size,
            resume_offset,
            error,
        } => {
            if let Some(err_msg) = error {
                file_engine.cancel_transfer(transfer_id);
                mark_transfer_terminal(shared, transfer_id, TransferStatus::Failed, err_msg, None);
                return ControllerAction::None;
            }
            if let Some((local_dir, remote_path, is_clip, batch_seq)) =
                file_engine.pending_downloads.remove(&transfer_id)
            {
                match IncomingFileStream::create(
                    transfer_id,
                    TransferDirection::Download,
                    &local_dir,
                    &file_name,
                    remote_path,
                    total_size,
                    is_clip,
                    batch_seq,
                ) {
                    Ok(stream) => {
                        upsert_transfer_ui(shared, stream.progress_snapshot());
                        file_engine.incoming.insert(transfer_id, stream);
                    }
                    Err(e) => {
                        mark_transfer_terminal(
                            shared,
                            transfer_id,
                            TransferStatus::Failed,
                            e.clone(),
                            None,
                        );
                        return ControllerAction::SendMessages(vec![
                            PeerMessage::FileTransferCancel {
                                transfer_id,
                                reason: e,
                            },
                        ]);
                    }
                }
            } else if let Some((local_path, remote_dir, is_clip, batch_seq)) =
                file_engine.pending_uploads.remove(&transfer_id)
            {
                match OutgoingFileStream::open(
                    transfer_id,
                    TransferDirection::Upload,
                    local_path,
                    remote_dir,
                    resume_offset,
                    is_clip,
                    batch_seq,
                ) {
                    Ok(stream) => {
                        upsert_transfer_ui(shared, stream.progress_snapshot());
                        file_engine.outgoing.insert(transfer_id, stream);
                    }
                    Err(e) => {
                        mark_transfer_terminal(
                            shared,
                            transfer_id,
                            TransferStatus::Failed,
                            e.clone(),
                            None,
                        );
                        return ControllerAction::SendMessages(vec![
                            PeerMessage::FileTransferCancel {
                                transfer_id,
                                reason: e,
                            },
                        ]);
                    }
                }
            }
        }
        PeerMessage::FileChunk {
            transfer_id,
            offset,
            data,
        } => {
            if let Some(inc) = file_engine.incoming.get_mut(&transfer_id) {
                if let Some(ack) = inc.on_chunk(offset, &data) {
                    return ControllerAction::SendMessages(vec![ack]);
                }
            }
        }
        PeerMessage::FileChunkAck {
            transfer_id,
            next_offset,
        } => {
            if let Some(out_s) = file_engine.outgoing.get_mut(&transfer_id) {
                out_s.on_ack(next_offset);
            }
        }
        PeerMessage::FileTransferDone {
            transfer_id,
            sha256,
            total_size,
        } => {
            if let Some(inc) = file_engine.incoming.remove(&transfer_id) {
                let is_clip = inc.is_clipboard_stage;
                let batch_seq = inc.clipboard_batch_seq;
                match inc.finalize(&sha256) {
                    Ok(saved_path) => {
                        mark_transfer_terminal(
                            shared,
                            transfer_id,
                            TransferStatus::Completed,
                            "已完成 (SHA-256 校验通过)".to_string(),
                            Some(total_size),
                        );
                        if is_clip {
                            if let Some(bseq) = batch_seq {
                                if let Some((expected, paths)) =
                                    file_engine.clip_batches.get_mut(&bseq)
                                {
                                    paths.push(saved_path);
                                    if paths.len() >= *expected {
                                        let ready_paths = paths.clone();
                                        file_engine.clip_batches.remove(&bseq);
                                        if clip_watcher.write_files(&ready_paths) {
                                            let mut st = shared.lock().unwrap();
                                            let hint = format!(
                                                "已同步 {} 个远端文件到本机剪贴板，按 Ctrl+V 粘贴",
                                                ready_paths.len()
                                            );
                                            if let Some(v) = &mut st.viewer {
                                                v.file_manager.clip_status_hint =
                                                    Some(hint.clone());
                                            }
                                            st.push_toast(hint);
                                        }
                                    }
                                }
                            }
                        }
                        return ControllerAction::SendMessages(vec![
                            PeerMessage::FileTransferResult {
                                transfer_id,
                                ok: true,
                                message: "OK".to_string(),
                            },
                        ]);
                    }
                    Err(err_msg) => {
                        mark_transfer_terminal(
                            shared,
                            transfer_id,
                            TransferStatus::Failed,
                            err_msg.clone(),
                            None,
                        );
                        return ControllerAction::SendMessages(vec![
                            PeerMessage::FileTransferResult {
                                transfer_id,
                                ok: false,
                                message: err_msg,
                            },
                        ]);
                    }
                }
            }
        }
        PeerMessage::FileTransferResult {
            transfer_id,
            ok,
            message,
        } => {
            if let Some(out_s) = file_engine.outgoing.remove(&transfer_id) {
                let total = out_s.total_size;
                let is_clip = out_s.is_clipboard_stage;
                mark_transfer_terminal(
                    shared,
                    transfer_id,
                    if ok {
                        TransferStatus::Completed
                    } else {
                        TransferStatus::Failed
                    },
                    if ok {
                        if is_clip {
                            "已同步到被控端剪贴板".to_string()
                        } else {
                            "上传完成 (SHA-256 校验通过)".to_string()
                        }
                    } else {
                        message
                    },
                    if ok { Some(total) } else { None },
                );
            }
        }
        PeerMessage::FileTransferCancel {
            transfer_id,
            reason,
        } => {
            file_engine.cancel_transfer(transfer_id);
            mark_transfer_terminal(
                shared,
                transfer_id,
                TransferStatus::Cancelled,
                reason,
                None,
            );
        }
        // ---- Plan B: Remote Clipboard Text / Files received by Controller ----
        PeerMessage::ClipboardText { text, .. } => {
            let sync_on = shared
                .lock()
                .unwrap()
                .viewer
                .as_ref()
                .map(|v| v.file_manager.clipboard_sync_enabled)
                .unwrap_or(false);
            if sync_on {
                let _ = clip_watcher.write_text(&text);
            }
        }
        PeerMessage::ClipboardFiles { seq, files } => {
            let sync_on = shared
                .lock()
                .unwrap()
                .viewer
                .as_ref()
                .map(|v| v.file_manager.clipboard_sync_enabled)
                .unwrap_or(false);
            if !sync_on || files.is_empty() {
                return ControllerAction::None;
            }
            let has_dir = files.iter().any(|f| f.is_dir);
            let total_size: u64 = files.iter().map(|f| f.size).sum();
            if !has_dir && files.len() <= 20 && total_size <= CLIPBOARD_AUTO_PULL_MAX_BYTES {
                // Auto-pull small/medium files seamlessly into local clipboard so Ctrl+V works!
                let stage_dir = clipboard_stage_dir(seq);
                file_engine
                    .clip_batches
                    .insert(seq, (files.len(), Vec::new()));
                let mut replies = Vec::new();
                for f in files {
                    replies.extend(handle_controller_file_cmd(
                        SessionFileCommand::Download {
                            remote_path: f.remote_path,
                            local_dir: stage_dir.clone(),
                            is_clipboard_stage: true,
                            batch_seq: Some(seq),
                        },
                        next_transfer_id,
                        next_req_id,
                        file_engine,
                        shared,
                    ));
                }
                if !replies.is_empty() {
                    return ControllerAction::SendMessages(replies);
                }
            } else {
                // Large files (> 20 MB) or folders: show one-click pull banner in viewer toolbar
                let mut st = shared.lock().unwrap();
                if let Some(v) = &mut st.viewer {
                    v.file_manager.pending_remote_clip_files = Some((seq, files));
                }
                st.request_repaint();
            }
        }
        PeerMessage::CloseSession { reason } => {
            return ControllerAction::Closed(reason);
        }
        _ => {}
    }
    ControllerAction::None
}

#[allow(clippy::too_many_arguments)]
fn spawn_controlled_session(
    pc: PendingControlledHandshake,
    server_host: String,
    relay_port: u16,
    relay_token: String,
    controller_candidates: Vec<String>,
    force_relay: bool,
    udp_mux: Arc<UdpMultiplexer>,
    shared: Arc<Mutex<SharedAppState>>,
    storage: Arc<StorageManager>,
    host: Arc<dyn HostPlatform>,
    clipboard: Arc<dyn ClipboardFactory>,
) -> ActiveSessionHandle {
    let (stop_tx, mut stop_rx) = watch::channel(false);
    let (switch_relay_tx, mut switch_relay_rx) = mpsc::unbounded_channel();
    let (outbound_tx, mut outbound_rx) = mpsc::unbounded_channel::<PeerMessage>();
    let (file_cmd_tx, _file_cmd_rx) = mpsc::unbounded_channel::<SessionFileCommand>();
    let sess_clone = pc.session_id.clone();

    tokio::spawn(async move {
        let started_wall = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let started_inst = Instant::now();
        let auth_label = match pc.auth_type_code {
            "PERMANENT" => "长期验证码",
            "SAME_OWNER" => "同账号免密直连",
            _ => "单次验证码",
        };

        let (my_device_id, p2p_timeout_ms) = {
            let mut st = shared.lock().unwrap();
            st.incoming = Some(IncomingSessionView {
                controller_id: pc.from_id.clone(),
                controller_name: if pc.from_name.is_empty() {
                    AppConfig::format_device_id(&pc.from_id)
                } else {
                    pc.from_name.clone()
                },
                auth_type_label: auth_label.to_string(),
                link_mode: LinkMode::Negotiating,
                local_owner_yielding: false,
                started_at_instant: started_inst,
            });
            st.request_repaint();
            (
                st.config.device_id.clone(),
                st.config.p2p_timeout_ms.max(800),
            )
        };

        let tag = session_tag_u32(&pc.session_id);
        let (udp_tx, mut udp_rx) = mpsc::unbounded_channel();
        udp_mux.routes.write().await.insert(tag, udp_tx);

        let mut established: Option<EstablishedTransport> = None;
        let mut switched_to_relay = force_relay;
        let my_pub_udp_snap = shared
            .lock()
            .map(|st| st.public_udp_addr.clone())
            .unwrap_or_default();
        let host_punch_diag: String;

        if switched_to_relay {
            host_punch_diag = "主控端已启用强制中继（跳过 UDP 打洞）".to_string();
        } else {
            let parsed_cands: Vec<SocketAddr> = controller_candidates
                .iter()
                .filter_map(|s| s.parse::<SocketAddr>().ok())
                .collect();

            let extra_tier1 = expand_symmetric_nat_candidates(
                &parsed_cands,
                &[1, 2, 3, 4, -1, -2, -3, -4],
            );
            let extra_tier2 = expand_symmetric_nat_candidates(
                &parsed_cands,
                &[5, 6, 7, 8, 9, 10, 11, 12],
            );
            let punch_started = Instant::now();
            let deadline =
                tokio::time::Instant::now() + Duration::from_millis(p2p_timeout_ms + 500);
            let mut punch_tick = tokio::time::interval(Duration::from_millis(120));
            let ping_pkt = build_punch_packet(UDP_PKT_PUNCH_PING, tag);
            let pong_pkt = build_punch_packet(UDP_PKT_PUNCH_PONG, tag);
            let mut tick_count: u32 = 0;
            let mut sent_pkts: u32 = 0;
            let mut recv_pkts: u32 = 0;
            let mut matched_src: Option<SocketAddr> = None;

            while tokio::time::Instant::now() < deadline {
                tokio::select! {
                    _ = stop_rx.changed() => break,
                    Some(_) = switch_relay_rx.recv() => {
                        switched_to_relay = true;
                        break;
                    }
                    _ = punch_tick.tick() => {
                        for cand in &parsed_cands {
                            udp_mux.send_to_addr(&ping_pkt, *cand).await;
                            sent_pkts = sent_pkts.saturating_add(1);
                        }
                        if tick_count >= 3 {
                            for cand in &extra_tier1 {
                                udp_mux.send_to_addr(&ping_pkt, *cand).await;
                                sent_pkts = sent_pkts.saturating_add(1);
                            }
                        }
                        if tick_count >= 6 {
                            for cand in &extra_tier2 {
                                udp_mux.send_to_addr(&ping_pkt, *cand).await;
                                sent_pkts = sent_pkts.saturating_add(1);
                            }
                        }
                        tick_count = tick_count.saturating_add(1);
                    }
                    Some((src, pkt)) = udp_rx.recv() => {
                        if pkt.len() >= 8 && pkt[0..2] == UDP_MAGIC {
                            recv_pkts = recv_pkts.saturating_add(1);
                            if pkt[2] == UDP_PKT_PUNCH_PING {
                                udp_mux.send_to_addr(&pong_pkt, src).await;
                                udp_mux.send_to_addr(&ping_pkt, src).await;
                                sent_pkts = sent_pkts.saturating_add(2);
                            } else if pkt[2] == UDP_PKT_PUNCH_PONG || pkt[2] == UDP_PKT_DATA_CHUNK {
                                udp_mux.send_to_addr(&pong_pkt, src).await;
                                udp_mux.send_to_addr(&pong_pkt, src).await;
                                sent_pkts = sent_pkts.saturating_add(2);
                                matched_src = Some(src);
                                info!("Controlled P2P hole punch succeeded <- {}", src);
                                established = Some(EstablishedTransport::P2p {
                                    peer_addr: src,
                                    udp_sock: udp_mux.socket_for(src),
                                    udp_rx,
                                });
                                break;
                            }
                        }
                    }
                }
            }

            let elapsed_ms = punch_started.elapsed().as_millis();
            if let Some(src) = matched_src {
                host_punch_diag = format!(
                    "[被控] P2P 直连成功 <- {src} | 耗时 {elapsed_ms}ms | 收/发 {recv_pkts}/{sent_pkts} 包"
                );
            } else {
                let my_pub_disp = if my_pub_udp_snap.is_empty() {
                    "未探测到"
                } else {
                    my_pub_udp_snap.as_str()
                };
                host_punch_diag = format!(
                    "[被控] 打洞未成功回退中继 ({elapsed_ms}ms) | 本机公网UDP: {my_pub_disp} | 主控候选: {} | 收/发 {recv_pkts}/{sent_pkts}",
                    format_cand_list(&parsed_cands)
                );
            }
        }
        {
            let mut st = shared.lock().unwrap();
            st.last_p2p_diag = host_punch_diag;
            st.request_repaint();
        }

        if established.is_none() && !*stop_rx.borrow() {
            let _ = switched_to_relay;
            match connect_tcp_relay(
                &server_host,
                relay_port,
                &pc.session_id,
                &my_device_id,
                "CONTROLLED",
                &relay_token,
            )
            .await
            {
                Ok(stream) => {
                    established = Some(EstablishedTransport::Relay { stream });
                }
                Err(e) => {
                    warn!("Controlled relay fallback failed: {e}");
                }
            }
        }

        let mut transport_label = "未建连".to_string();
        let mut end_note = "远控会话结束".to_string();
        let mut session_was_established = false;

        if let Some(transport) = established {
            session_was_established = true;
            let link_mode = match &transport {
                EstablishedTransport::P2p { peer_addr, .. } => {
                    transport_label = "P2P 直连".to_string();
                    LinkMode::P2pDirect(peer_addr.to_string())
                }
                EstablishedTransport::Relay { .. } => {
                    transport_label = "中继转发".to_string();
                    LinkMode::TcpRelay
                }
            };
            {
                let mut st = shared.lock().unwrap();
                if let Some(inc) = &mut st.incoming {
                    inc.link_mode = link_mode;
                }
                st.request_repaint();
            }

            end_note = run_controlled_host_loop(
                tag,
                transport,
                pc.cipher,
                &mut outbound_rx,
                &mut stop_rx,
                &shared,
                &host,
                &clipboard,
            )
            .await;
        }

        udp_mux.routes.write().await.remove(&tag);

        // Requirement 1: One-time code MUST rotate after a ONE_TIME session ends!
        let (rotated_notice, should_lock_screen) = {
            let mut st = shared.lock().unwrap();
            let mut rotated = false;
            if pc.auth_type_code == "ONE_TIME" {
                st.config.rotate_one_time_code();
                let _ = storage.save_config(&st.config);
                rotated = true;
            }
            let lock_enabled = session_was_established && st.config.lock_screen_on_disconnect;
            st.incoming = None;
            st.request_repaint();
            (rotated, lock_enabled)
        };

        let ended_wall = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let rec = ControlRecord {
            id: Uuid::new_v4().to_string(),
            direction: "INCOMING".to_string(),
            peer_device_id: pc.from_id,
            peer_device_name: pc.from_name,
            transport_mode: transport_label,
            auth_type: auth_label.to_string(),
            started_at: started_wall,
            ended_at: ended_wall,
            duration_sec: started_inst.elapsed().as_secs(),
            result_note: if rotated_notice {
                format!("{end_note}（单次验证码已自动刷新）")
            } else {
                end_note
            },
        };
        let updated = storage.append_history(rec);
        {
            let mut st = shared.lock().unwrap();
            st.history = updated;
            if rotated_notice {
                st.push_toast("远控已结束，本机单次验证码已自动更新");
            } else {
                st.request_repaint();
            }
        }

        if should_lock_screen {
            if let Err(err) = host.lock_screen() {
                warn!("Auto lock_screen on controlled disconnect failed: {err}");
            } else {
                info!("Workstation locked automatically after controlled session ended");
            }
        }
    });

    ActiveSessionHandle {
        session_id: sess_clone,
        stop_tx,
        switch_relay_tx,
        outbound_tx,
        file_cmd_tx,
    }
}

async fn send_udp_fragmented(
    udp_sock: &UdpSocket,
    peer_addr: SocketAddr,
    session_tag: u32,
    udp_seq: &mut u32,
    encrypted: &[u8],
) {
    let packets = fragment_udp_payload(session_tag, *udp_seq, encrypted);
    *udp_seq = udp_seq.wrapping_add(1);
    let large_burst = packets.len() > 24;
    for (i, pkt) in packets.iter().enumerate() {
        let _ = udp_sock.send_to(pkt, peer_addr).await;
        if large_burst && (i & 15) == 15 {
            tokio::task::yield_now().await;
        }
    }
}

fn poll_controlled_clipboard_sync(
    clip_watcher: &mut dyn ClipboardWatcherAdapter,
    clip_seq: &mut u32,
) -> Option<PeerMessage> {
    let payload = clip_watcher.poll_change()?;
    *clip_seq = clip_seq.wrapping_add(1).max(1);
    let seq = *clip_seq;
    match payload {
        ClipboardPayload::Text(text) => Some(PeerMessage::ClipboardText { seq, text }),
        ClipboardPayload::Files(paths) => {
            let mut metas = Vec::new();
            for p in paths {
                if let Ok(m) = std::fs::metadata(&p) {
                    let name = p
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("file")
                        .to_string();
                    metas.push(ClipboardFileMeta {
                        name,
                        remote_path: p.to_string_lossy().to_string(),
                        size: if m.is_dir() { 0 } else { m.len() },
                        is_dir: m.is_dir(),
                    });
                }
            }
            if metas.is_empty() {
                None
            } else {
                Some(PeerMessage::ClipboardFiles { seq, files: metas })
            }
        }
    }
}

fn frame_interval_ms(fps: u8) -> u64 {
    (1000 / (fps.clamp(15, 120) as u64)).max(8)
}

#[allow(clippy::too_many_arguments)]
async fn run_controlled_host_loop(
    session_tag: u32,
    transport: EstablishedTransport,
    cipher: Arc<SessionCipher>,
    outbound_rx: &mut mpsc::UnboundedReceiver<PeerMessage>,
    stop_rx: &mut watch::Receiver<bool>,
    shared: &Arc<Mutex<SharedAppState>>,
    host: &Arc<dyn HostPlatform>,
    clipboard: &Arc<dyn ClipboardFactory>,
) -> String {
    let mut preset = ImageQualityPreset::Balanced;
    let mut capture_pipe = host.create_capturer();
    let mut frame_seq: u32 = 1;
    let mut last_sent_seq: u32 = 0;
    let mut last_acked_seq: u32 = 0;
    let mut last_frame_sent_at = Instant::now();
    let mut udp_seq: u32 = 1;
    let mut last_owner_busy = false;
    let mut force_keyframe = true;
    let mut host_file_engine = SessionFileEngine::default();
    let mut clip_watcher = clipboard.create_watcher();
    let mut clip_seq: u32 = 1;
    let mut audio_enabled = false;
    let mut audio_capturer: Option<Box<dyn AudioCapturer>> = None;
    let mut audio_seq: u32 = 1;
    let mut quality_penalty: u8 = 0;
    let mut last_backend = capture_pipe.backend_info();

    let init_monitors = host.list_monitors();
    if let Some(primary) = init_monitors.iter().find(|m| m.is_primary).or_else(|| init_monitors.first()) {
        host.set_active_monitor_rect(primary.left, primary.top, primary.width, primary.height);
    }
    let init_monitor_msg = PeerMessage::MonitorList {
        monitors: init_monitors,
        active_index: 0,
    };
    let init_codec_msg = PeerMessage::CodecStatus {
        codec_name: last_backend.1.to_string(),
        capture_backend: last_backend.0.to_string(),
        bitrate_kbps: 0,
    };

    let mut guard_timer = tokio::time::interval(Duration::from_millis(45));
    guard_timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut file_timer = tokio::time::interval(Duration::from_millis(28));
    file_timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut clip_timer = tokio::time::interval(Duration::from_millis(450));
    clip_timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut audio_timer = tokio::time::interval(Duration::from_millis(20));
    audio_timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    match transport {
        EstablishedTransport::P2p {
            peer_addr,
            udp_sock,
            mut udp_rx,
        } => {
            // P2P direct mode: default 60 FPS (supports up to 120 FPS via SetFrameRate)
            const P2P_MAX_IN_FLIGHT_FRAMES: u32 = 4;
            let mut target_fps: u8 = 60;
            let mut frame_timer =
                tokio::time::interval(Duration::from_millis(frame_interval_ms(target_fps)));
            frame_timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

            let mut assembler = UdpChunkAssembler::new();
            let mut last_recv = Instant::now();

            send_peer_msg_p2p(&udp_sock, peer_addr, session_tag, &mut udp_seq, &cipher, 2, &init_monitor_msg).await;
            send_peer_msg_p2p(&udp_sock, peer_addr, session_tag, &mut udp_seq, &cipher, 2, &init_codec_msg).await;

            loop {
                tokio::select! {
                    _ = stop_rx.changed() => return "被控端结束会话".to_string(),
                    _ = audio_timer.tick() => {
                        if audio_enabled {
                            if audio_capturer.is_none() {
                                audio_capturer = host.create_audio_capturer();
                            }
                            if let Some(cap) = audio_capturer.as_mut() {
                                for _ in 0..3 {
                                    let Some(pcm) = cap.poll_pcm_chunk() else {
                                        break;
                                    };
                                    let adpcm = encode_ima_adpcm_block(&pcm);
                                    if !adpcm.is_empty() {
                                        let amsg = PeerMessage::AudioFrame {
                                            seq: audio_seq,
                                            sample_rate: AUDIO_SAMPLE_RATE,
                                            channels: AUDIO_CHANNELS,
                                            adpcm_bytes: adpcm,
                                        };
                                        audio_seq = audio_seq.wrapping_add(1);
                                        send_peer_msg_p2p(&udp_sock, peer_addr, session_tag, &mut udp_seq, &cipher, 2, &amsg).await;
                                    }
                                }
                            }
                        } else if audio_capturer.is_some() {
                            audio_capturer = None;
                        }
                    }
                    _ = guard_timer.tick() => {
                        let (prio_enabled, hold_ms) = {
                            let st = shared.lock().unwrap();
                            (st.config.local_input_priority, st.config.local_priority_hold_ms)
                        };
                        let busy = prio_enabled && host.poll_local_user_activity(hold_ms);
                        if busy != last_owner_busy {
                            last_owner_busy = busy;
                            {
                                let mut st = shared.lock().unwrap();
                                if let Some(inc) = &mut st.incoming {
                                    inc.local_owner_yielding = busy;
                                }
                                st.request_repaint();
                            }
                            let notify = PeerMessage::LocalOwnerActive { active: busy };
                            send_peer_msg_p2p(&udp_sock, peer_addr, session_tag, &mut udp_seq, &cipher, 2, &notify).await;
                        }
                    }
                    _ = file_timer.tick() => {
                        let fmsgs = host_file_engine.pump_outgoing(true);
                        for m in &fmsgs {
                            send_peer_msg_p2p(&udp_sock, peer_addr, session_tag, &mut udp_seq, &cipher, 2, m).await;
                        }
                    }
                    _ = clip_timer.tick() => {
                        if let Some(cmsg) = poll_controlled_clipboard_sync(&mut *clip_watcher, &mut clip_seq) {
                            send_peer_msg_p2p(&udp_sock, peer_addr, session_tag, &mut udp_seq, &cipher, 2, &cmsg).await;
                        }
                    }
                    _ = frame_timer.tick() => {
                        if last_recv.elapsed() > Duration::from_secs(15) {
                            return "主控端心跳超时".to_string();
                        }
                        let in_flight = last_sent_seq.saturating_sub(last_acked_seq);
                        if in_flight >= 2 {
                            quality_penalty = (quality_penalty + 2).min(22);
                        } else if in_flight == 0 && quality_penalty > 0 {
                            quality_penalty = quality_penalty.saturating_sub(1);
                        }
                        capture_pipe.set_quality_penalty(quality_penalty);
                        if in_flight >= P2P_MAX_IN_FLIGHT_FRAMES
                            && last_frame_sent_at.elapsed() < Duration::from_millis(450)
                        {
                            continue;
                        }
                        let cap_preset = preset;
                        let need_kf = force_keyframe;
                        if let Ok(Some(captured)) = capture_pipe.capture_frame(cap_preset, need_kf) {
                            force_keyframe = false;
                            let cur_backend = capture_pipe.backend_info();
                            if cur_backend != last_backend {
                                last_backend = cur_backend;
                                let cstatus = PeerMessage::CodecStatus {
                                    codec_name: cur_backend.1.to_string(),
                                    capture_backend: cur_backend.0.to_string(),
                                    bitrate_kbps: 0,
                                };
                                send_peer_msg_p2p(&udp_sock, peer_addr, session_tag, &mut udp_seq, &cipher, 2, &cstatus).await;
                            }
                            let cur_seq = frame_seq;
                            let vmsg = match captured {
                                CapturedFrame::Full { width, height, jpeg_bytes } => PeerMessage::VideoFrame {
                                    seq: cur_seq,
                                    width,
                                    height,
                                    jpeg_bytes,
                                },
                                CapturedFrame::Tiles { frame_width, frame_height, tiles } => PeerMessage::VideoTiles {
                                    seq: cur_seq,
                                    frame_width,
                                    frame_height,
                                    tiles,
                                },
                                CapturedFrame::H264 { width, height, is_keyframe, annex_b } => PeerMessage::VideoH264Frame {
                                    seq: cur_seq,
                                    width,
                                    height,
                                    is_keyframe,
                                    annex_b,
                                },
                            };
                            frame_seq = frame_seq.wrapping_add(1);
                            send_peer_msg_p2p(&udp_sock, peer_addr, session_tag, &mut udp_seq, &cipher, 2, &vmsg).await;
                            last_sent_seq = cur_seq;
                            last_frame_sent_at = Instant::now();
                        }
                    }
                    Some(out_msg) = outbound_rx.recv() => {
                        let is_close = matches!(out_msg, PeerMessage::CloseSession { .. });
                        send_peer_msg_p2p(&udp_sock, peer_addr, session_tag, &mut udp_seq, &cipher, 2, &out_msg).await;
                        if is_close {
                            return "被控端主动断开".to_string();
                        }
                    }
                    Some((_src, pkt)) = udp_rx.recv() => {
                        last_recv = Instant::now();
                        if pkt.len() >= 8 && pkt[0..2] == UDP_MAGIC && pkt[2] == UDP_PKT_PUNCH_PING {
                            let pong = build_punch_packet(UDP_PKT_PUNCH_PONG, session_tag);
                            let _ = udp_sock.send_to(&pong, peer_addr).await;
                            continue;
                        }
                        if let Some(enc_full) = assembler.feed(&pkt) {
                            let mut next_fps = target_fps;
                            match process_controlled_command(
                                &enc_full,
                                &cipher,
                                last_owner_busy,
                                &mut preset,
                                &mut next_fps,
                                &mut force_keyframe,
                                &mut last_acked_seq,
                                &mut audio_enabled,
                                &mut *capture_pipe,
                                &mut host_file_engine,
                                &mut *clip_watcher,
                                host.as_ref(),
                            ) {
                                ControlledAction::None => {}
                                ControlledAction::SendReply(reply) => {
                                    send_peer_msg_p2p(&udp_sock, peer_addr, session_tag, &mut udp_seq, &cipher, 2, &reply).await;
                                }
                                ControlledAction::Closed(reason) => return reason,
                            }
                            if next_fps != target_fps {
                                target_fps = next_fps;
                                frame_timer = tokio::time::interval(Duration::from_millis(
                                    frame_interval_ms(target_fps),
                                ));
                                frame_timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                            }
                        }
                    }
                }
            }
        }
        EstablishedTransport::Relay { stream } => {
            // Relay mode: unlock full frame rate matching P2P (default 60 FPS, up to 120 FPS via SetFrameRate)
            const RELAY_MAX_IN_FLIGHT_FRAMES: u32 = 4;
            let mut relay_fps: u8 = 60;
            let mut frame_timer =
                tokio::time::interval(Duration::from_millis(frame_interval_ms(relay_fps)));
            frame_timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

            let (mut r_read, mut r_write) = stream.into_split();
            let (relay_in_tx, mut relay_in_rx) = mpsc::channel::<Vec<u8>>(64);
            let relay_reader_task = tokio::spawn(async move {
                while let Ok(frame) = read_raw_frame(&mut r_read, MAX_RELAY_FRAME_LEN).await {
                    if relay_in_tx.send(frame).await.is_err() {
                        break;
                    }
                }
            });

            let _ = send_peer_msg_relay(&mut r_write, &cipher, 2, &init_monitor_msg).await;
            let _ = send_peer_msg_relay(&mut r_write, &cipher, 2, &init_codec_msg).await;

            let mut last_recv = Instant::now();
            let exit_reason = loop {
                tokio::select! {
                    _ = stop_rx.changed() => break "被控端结束会话".to_string(),
                    _ = audio_timer.tick() => {
                        if audio_enabled {
                            if audio_capturer.is_none() {
                                audio_capturer = host.create_audio_capturer();
                            }
                            if let Some(cap) = audio_capturer.as_mut() {
                                for _ in 0..3 {
                                    let Some(pcm) = cap.poll_pcm_chunk() else {
                                        break;
                                    };
                                    let adpcm = encode_ima_adpcm_block(&pcm);
                                    if !adpcm.is_empty() {
                                        let amsg = PeerMessage::AudioFrame {
                                            seq: audio_seq,
                                            sample_rate: AUDIO_SAMPLE_RATE,
                                            channels: AUDIO_CHANNELS,
                                            adpcm_bytes: adpcm,
                                        };
                                        audio_seq = audio_seq.wrapping_add(1);
                                        if send_peer_msg_relay(&mut r_write, &cipher, 2, &amsg).await.is_err() {
                                            break;
                                        }
                                    }
                                }
                            }
                        } else if audio_capturer.is_some() {
                            audio_capturer = None;
                        }
                    }
                    _ = guard_timer.tick() => {
                        let (prio_enabled, hold_ms) = {
                            let st = shared.lock().unwrap();
                            (st.config.local_input_priority, st.config.local_priority_hold_ms)
                        };
                        let busy = prio_enabled && host.poll_local_user_activity(hold_ms);
                        if busy != last_owner_busy {
                            last_owner_busy = busy;
                            {
                                let mut st = shared.lock().unwrap();
                                if let Some(inc) = &mut st.incoming {
                                    inc.local_owner_yielding = busy;
                                }
                                st.request_repaint();
                            }
                            let notify = PeerMessage::LocalOwnerActive { active: busy };
                            let _ = send_peer_msg_relay(&mut r_write, &cipher, 2, &notify).await;
                        }
                    }
                    _ = file_timer.tick() => {
                        let fmsgs = host_file_engine.pump_outgoing(false);
                        for m in &fmsgs {
                            if send_peer_msg_relay(&mut r_write, &cipher, 2, m).await.is_err() {
                                break;
                            }
                        }
                    }
                    _ = clip_timer.tick() => {
                        if let Some(cmsg) = poll_controlled_clipboard_sync(&mut *clip_watcher, &mut clip_seq) {
                            let _ = send_peer_msg_relay(&mut r_write, &cipher, 2, &cmsg).await;
                        }
                    }
                    _ = frame_timer.tick() => {
                        if last_recv.elapsed() > Duration::from_secs(20) {
                            break "主控端心跳超时".to_string();
                        }
                        let in_flight = last_sent_seq.saturating_sub(last_acked_seq);
                        if in_flight >= 3 {
                            quality_penalty = (quality_penalty + 2).min(22);
                        } else if in_flight == 0 && quality_penalty > 0 {
                            quality_penalty = quality_penalty.saturating_sub(1);
                        }
                        capture_pipe.set_quality_penalty(quality_penalty);
                        if in_flight >= RELAY_MAX_IN_FLIGHT_FRAMES
                            && last_frame_sent_at.elapsed() < Duration::from_millis(450)
                        {
                            continue;
                        }
                        let need_kf = force_keyframe;
                        if let Ok(Some(captured)) = capture_pipe.capture_frame(preset, need_kf) {
                            force_keyframe = false;
                            let cur_backend = capture_pipe.backend_info();
                            if cur_backend != last_backend {
                                last_backend = cur_backend;
                                let cstatus = PeerMessage::CodecStatus {
                                    codec_name: cur_backend.1.to_string(),
                                    capture_backend: cur_backend.0.to_string(),
                                    bitrate_kbps: 0,
                                };
                                let _ = send_peer_msg_relay(&mut r_write, &cipher, 2, &cstatus).await;
                            }
                            let cur_seq = frame_seq;
                            let vmsg = match captured {
                                CapturedFrame::Full { width, height, jpeg_bytes } => PeerMessage::VideoFrame {
                                    seq: cur_seq,
                                    width,
                                    height,
                                    jpeg_bytes,
                                },
                                CapturedFrame::Tiles { frame_width, frame_height, tiles } => PeerMessage::VideoTiles {
                                    seq: cur_seq,
                                    frame_width,
                                    frame_height,
                                    tiles,
                                },
                                CapturedFrame::H264 { width, height, is_keyframe, annex_b } => PeerMessage::VideoH264Frame {
                                    seq: cur_seq,
                                    width,
                                    height,
                                    is_keyframe,
                                    annex_b,
                                },
                            };
                            frame_seq = frame_seq.wrapping_add(1);
                            if send_peer_msg_relay(&mut r_write, &cipher, 2, &vmsg).await.is_err() {
                                break "中继通道已断开".to_string();
                            }
                            last_sent_seq = cur_seq;
                            last_frame_sent_at = Instant::now();
                        }
                    }
                    Some(out_msg) = outbound_rx.recv() => {
                        let is_close = matches!(out_msg, PeerMessage::CloseSession { .. });
                        let _ = send_peer_msg_relay(&mut r_write, &cipher, 2, &out_msg).await;
                        if is_close {
                            break "被控端主动断开".to_string();
                        }
                    }
                    frame_opt = relay_in_rx.recv() => {
                        let Some(enc_full) = frame_opt else {
                            break "主控端已断开中继".to_string();
                        };
                        last_recv = Instant::now();
                        let mut next_fps = relay_fps;
                        match process_controlled_command(
                            &enc_full,
                            &cipher,
                            last_owner_busy,
                            &mut preset,
                            &mut next_fps,
                            &mut force_keyframe,
                            &mut last_acked_seq,
                            &mut audio_enabled,
                            &mut *capture_pipe,
                            &mut host_file_engine,
                            &mut *clip_watcher,
                            host.as_ref(),
                        ) {
                            ControlledAction::None => {}
                            ControlledAction::SendReply(reply) => {
                                let _ = send_peer_msg_relay(&mut r_write, &cipher, 2, &reply).await;
                            }
                            ControlledAction::Closed(reason) => break reason,
                        }
                        if next_fps != relay_fps {
                            relay_fps = next_fps;
                            frame_timer = tokio::time::interval(Duration::from_millis(
                                frame_interval_ms(relay_fps),
                            ));
                            frame_timer
                                .set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                        }
                    }
                }
            };
            relay_reader_task.abort();
            exit_reason
        }
    }
}

enum ControlledAction {
    None,
    SendReply(PeerMessage),
    Closed(String),
}

#[allow(clippy::too_many_arguments)]
fn process_controlled_command(
    enc_full: &[u8],
    cipher: &SessionCipher,
    local_owner_busy: bool,
    preset: &mut ImageQualityPreset,
    target_fps: &mut u8,
    force_keyframe: &mut bool,
    last_acked_seq: &mut u32,
    audio_enabled: &mut bool,
    capture_pipe: &mut dyn FrameCapturer,
    host_file_engine: &mut SessionFileEngine,
    clip_watcher: &mut dyn ClipboardWatcherAdapter,
    host: &dyn HostPlatform,
) -> ControlledAction {
    let Ok(plain) = cipher.decrypt(enc_full) else {
        return ControlledAction::None;
    };
    let Some(msg) = PeerMessage::decode_wire(&plain) else {
        return ControlledAction::None;
    };

    match msg {
        PeerMessage::Ping { sent_ms } => ControlledAction::SendReply(PeerMessage::Pong { sent_ms }),
        PeerMessage::FrameAck { seq } => {
            if seq > *last_acked_seq {
                *last_acked_seq = seq;
            }
            ControlledAction::None
        }
        PeerMessage::SetQuality { preset: new_preset } => {
            *preset = new_preset;
            *force_keyframe = true;
            ControlledAction::None
        }
        PeerMessage::SetFrameRate { max_fps } => {
            *target_fps = max_fps.clamp(15, 120);
            ControlledAction::None
        }
        PeerMessage::SetCursorOverlay { show_dot } => {
            capture_pipe.set_cursor_overlay(show_dot);
            ControlledAction::None
        }
        PeerMessage::SetMonitor { monitor_index } => {
            let monitors = host.list_monitors();
            capture_pipe.set_monitor(monitor_index);
            if monitor_index < 0 {
                if let (Some(min_l), Some(min_t), Some(max_r), Some(max_b)) = (
                    monitors.iter().map(|m| m.left).min(),
                    monitors.iter().map(|m| m.top).min(),
                    monitors.iter().map(|m| m.left + m.width as i32).max(),
                    monitors.iter().map(|m| m.top + m.height as i32).max(),
                ) {
                    host.set_active_monitor_rect(
                        min_l,
                        min_t,
                        (max_r - min_l).max(1) as u32,
                        (max_b - min_t).max(1) as u32,
                    );
                }
            } else if let Some(m) = monitors
                .iter()
                .find(|m| m.index as i32 == monitor_index)
                .or_else(|| monitors.first())
            {
                host.set_active_monitor_rect(m.left, m.top, m.width, m.height);
            }
            *force_keyframe = true;
            ControlledAction::SendReply(PeerMessage::MonitorList {
                monitors,
                active_index: monitor_index,
            })
        }
        PeerMessage::SetAudioEnabled { enabled } => {
            *audio_enabled = enabled;
            ControlledAction::None
        }
        PeerMessage::SetVideoCodec { prefer_h264 } => {
            capture_pipe.set_prefer_h264(prefer_h264);
            *force_keyframe = true;
            let (backend, codec) = capture_pipe.backend_info();
            ControlledAction::SendReply(PeerMessage::CodecStatus {
                codec_name: codec.to_string(),
                capture_backend: backend.to_string(),
                bitrate_kbps: 0,
            })
        }
        PeerMessage::LockScreen => {
            if let Err(err) = host.lock_screen() {
                warn!("LockScreen ignored: {err}");
            }
            ControlledAction::None
        }
        PeerMessage::CloseSession { reason } => ControlledAction::Closed(reason),
        // ---- Plan A: File Transfer handlers on Controlled PC ----
        PeerMessage::FileListReq { req_id, path } => match list_directory(&path) {
            Ok((resolved, entries)) => ControlledAction::SendReply(PeerMessage::FileListResp {
                req_id,
                path: resolved,
                entries,
                error: None,
            }),
            Err(err) => ControlledAction::SendReply(PeerMessage::FileListResp {
                req_id,
                path,
                entries: Vec::new(),
                error: Some(err),
            }),
        },
        PeerMessage::FilePullReq {
            transfer_id,
            remote_path,
            resume_offset,
        } => {
            let local_path = PathBuf::from(&remote_path);
            match OutgoingFileStream::open(
                transfer_id,
                TransferDirection::Download,
                local_path,
                remote_path,
                resume_offset,
                false,
                None,
            ) {
                Ok(stream) => {
                    let file_name = stream.file_name.clone();
                    let total_size = stream.total_size;
                    host_file_engine.outgoing.insert(transfer_id, stream);
                    ControlledAction::SendReply(PeerMessage::FileTransferReady {
                        transfer_id,
                        file_name,
                        total_size,
                        resume_offset,
                        error: None,
                    })
                }
                Err(err) => ControlledAction::SendReply(PeerMessage::FileTransferReady {
                    transfer_id,
                    file_name: String::new(),
                    total_size: 0,
                    resume_offset: 0,
                    error: Some(err),
                }),
            }
        }
        PeerMessage::FilePushStart {
            transfer_id,
            remote_dir,
            file_name,
            total_size,
            is_clipboard_stage,
            clipboard_batch_seq,
        } => {
            let dest_dir = if is_clipboard_stage {
                let seq = clipboard_batch_seq.unwrap_or(transfer_id);
                // Parse optional batch expected count from "~clip:<seq>:<count>"
                if let Some(rest) = remote_dir.strip_prefix("~clip:") {
                    let mut parts = rest.split(':');
                    let _ = parts.next();
                    if let Some(cnt_str) = parts.next() {
                        if let Ok(expected) = cnt_str.parse::<usize>() {
                            host_file_engine
                                .clip_batches
                                .entry(seq)
                                .or_insert_with(|| (expected, Vec::new()));
                        }
                    }
                }
                clipboard_stage_dir(seq)
            } else {
                let resolved = resolve_virtual_path(&remote_dir);
                if resolved.is_empty() {
                    crate::file_transfer::default_download_dir()
                } else {
                    PathBuf::from(resolved)
                }
            };
            match IncomingFileStream::create(
                transfer_id,
                TransferDirection::Upload,
                &dest_dir,
                &file_name,
                dest_dir.to_string_lossy().to_string(),
                total_size,
                is_clipboard_stage,
                clipboard_batch_seq,
            ) {
                Ok(stream) => {
                    let clean_name = stream.file_name.clone();
                    host_file_engine.incoming.insert(transfer_id, stream);
                    ControlledAction::SendReply(PeerMessage::FileTransferReady {
                        transfer_id,
                        file_name: clean_name,
                        total_size,
                        resume_offset: 0,
                        error: None,
                    })
                }
                Err(err) => ControlledAction::SendReply(PeerMessage::FileTransferReady {
                    transfer_id,
                    file_name,
                    total_size,
                    resume_offset: 0,
                    error: Some(err),
                }),
            }
        }
        PeerMessage::FileChunk {
            transfer_id,
            offset,
            data,
        } => {
            if let Some(inc) = host_file_engine.incoming.get_mut(&transfer_id) {
                if let Some(ack) = inc.on_chunk(offset, &data) {
                    return ControlledAction::SendReply(ack);
                }
            }
            ControlledAction::None
        }
        PeerMessage::FileChunkAck {
            transfer_id,
            next_offset,
        } => {
            if let Some(out_s) = host_file_engine.outgoing.get_mut(&transfer_id) {
                out_s.on_ack(next_offset);
            }
            ControlledAction::None
        }
        PeerMessage::FileTransferDone {
            transfer_id,
            sha256,
            ..
        } => {
            if let Some(inc) = host_file_engine.incoming.remove(&transfer_id) {
                let is_clip = inc.is_clipboard_stage;
                let batch_seq = inc.clipboard_batch_seq;
                return match inc.finalize(&sha256) {
                    Ok(saved_path) => {
                        if is_clip {
                            if let Some(bseq) = batch_seq {
                                if let Some((expected, paths)) =
                                    host_file_engine.clip_batches.get_mut(&bseq)
                                {
                                    paths.push(saved_path);
                                    if paths.len() >= *expected {
                                        let ready_paths = paths.clone();
                                        host_file_engine.clip_batches.remove(&bseq);
                                        let _ = clip_watcher.write_files(&ready_paths);
                                    }
                                } else {
                                    let _ = clip_watcher.write_files(&[saved_path]);
                                }
                            } else {
                                let _ = clip_watcher.write_files(&[saved_path]);
                            }
                        }
                        ControlledAction::SendReply(PeerMessage::FileTransferResult {
                            transfer_id,
                            ok: true,
                            message: "OK".to_string(),
                        })
                    }
                    Err(e) => ControlledAction::SendReply(PeerMessage::FileTransferResult {
                        transfer_id,
                        ok: false,
                        message: e,
                    }),
                };
            }
            ControlledAction::None
        }
        PeerMessage::FileTransferResult { transfer_id, .. } => {
            host_file_engine.outgoing.remove(&transfer_id);
            ControlledAction::None
        }
        PeerMessage::FileTransferCancel { transfer_id, .. } => {
            host_file_engine.cancel_transfer(transfer_id);
            ControlledAction::None
        }
        // ---- Plan B: Clipboard text from Controller -> Controlled PC ----
        PeerMessage::ClipboardText { text, .. } => {
            let _ = clip_watcher.write_text(&text);
            ControlledAction::None
        }
        // Requirement 4: Ignore controller mouse/keyboard when controlled PC's local user is active!
        PeerMessage::PointerMove { norm_x, norm_y } => {
            if !local_owner_busy {
                host.apply_pointer_move(norm_x, norm_y);
            }
            ControlledAction::None
        }
        PeerMessage::PointerButton {
            norm_x,
            norm_y,
            button,
            pressed,
        } => {
            if !local_owner_busy {
                host.apply_pointer_button(norm_x, norm_y, button, pressed);
            }
            ControlledAction::None
        }
        PeerMessage::PointerWheel { delta_y } => {
            if !local_owner_busy {
                host.apply_pointer_wheel(delta_y);
            }
            ControlledAction::None
        }
        PeerMessage::KeyAction { vk_code, pressed } => {
            if !local_owner_busy {
                host.apply_key_action(vk_code, pressed);
            }
            ControlledAction::None
        }
        PeerMessage::TextInput { text } => {
            if !local_owner_busy {
                host.apply_text_input(&text);
            }
            ControlledAction::None
        }
        PeerMessage::SendCtrlAltDel => {
            if let Err(err) = host.trigger_ctrl_alt_del() {
                warn!("SendCtrlAltDel ignored: {err}");
            }
            ControlledAction::None
        }
        _ => ControlledAction::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dummy_shared_state() -> Arc<Mutex<SharedAppState>> {
        Arc::new(Mutex::new(SharedAppState {
            config: AppConfig::default(),
            history: Vec::new(),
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
        }))
    }

    #[tokio::test]
    async fn udp_multiplexer_survives_icmp_port_unreachable_connreset() {
        let mux = UdpMultiplexer::bind_new(dummy_shared_state())
            .await
            .expect("bind udp multiplexer");
        let tag = session_tag_u32("test-connreset-survival");
        let (tx, mut rx) = mpsc::unbounded_channel();
        mux.routes.write().await.insert(tag, tx);

        // Bind a temporary UDP port and immediately drop it to guarantee an unused local port
        // that triggers Windows ICMP Port Unreachable -> WSAECONNRESET (10054) on recv_from().
        let dead_port = {
            let tmp = StdUdpSocket::bind("127.0.0.1:0").expect("bind temp");
            tmp.local_addr().unwrap().port()
        };
        let dead_addr: SocketAddr = format!("127.0.0.1:{dead_port}").parse().unwrap();
        let ping = build_punch_packet(UDP_PKT_PUNCH_PING, tag);
        for _ in 0..3 {
            mux.send_to_addr(&ping, dead_addr).await;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;

        // Now send a real PUNCH_PING from another local socket to the multiplexer.
        // Before the fix, WSAECONNRESET killed the recv task so this timed out 100% on Windows.
        let peer = UdpSocket::bind("127.0.0.1:0").await.expect("bind peer");
        let mux_addr: SocketAddr = format!("127.0.0.1:{}", mux.local_port).parse().unwrap();
        peer.send_to(&ping, mux_addr).await.expect("send ping");

        let received = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("multiplexer recv loop must stay alive after WSAECONNRESET")
            .expect("route channel open");
        assert_eq!(received.1, ping);
    }

    #[test]
    fn frame_interval_and_symmetric_nat_expansion() {
        assert_eq!(frame_interval_ms(60), 16);
        assert_eq!(frame_interval_ms(120), 8);
        assert_eq!(frame_interval_ms(240), 8);

        let cands: Vec<SocketAddr> = vec![
            "192.168.1.10:50000".parse().unwrap(),
            "198.18.0.1:50000".parse().unwrap(),
            "100.64.0.2:50000".parse().unwrap(),
            "127.0.0.1:50000".parse().unwrap(),
            "203.0.113.9:40000".parse().unwrap(),
        ];
        let extra = expand_symmetric_nat_candidates(&cands, &[1, 2, 3, 4, -1, -2]);
        assert!(extra.contains(&"203.0.113.9:40001".parse().unwrap()));
        assert!(extra.contains(&"203.0.113.9:39999".parse().unwrap()));
        assert!(!extra.iter().any(|a| a.ip().is_loopback()));
        assert!(!extra.iter().any(|a| match a.ip() {
            IpAddr::V4(v4) => v4.is_private() || is_virtual_benchmark_or_cgnat(v4),
            _ => false,
        }));

        // Verify IPv6 /64 prefix dedup + IPv4-first ordering (RFC 3849 doc addresses)
        let host_ips: Vec<IpAddr> = vec![
            "2001:db8:1:1::10".parse().unwrap(),
            "2001:db8:1:1::20".parse().unwrap(),
            "2001:db8:2:2::10".parse().unwrap(),
            "2001:db8:2:2::20".parse().unwrap(),
            "2001:db8:3:3::10".parse().unwrap(),
            "192.168.1.20".parse().unwrap(),
        ];
        let discovered = discover_local_candidates(50000, Some(50001), &host_ips);
        let v6_count = discovered.iter().filter(|s| s.starts_with('[')).count();
        assert!(v6_count <= 2, "expected <= 2 deduped IPv6 candidates, got {discovered:?}");
        assert!(discovered[0].starts_with("192.168.") || !discovered[0].starts_with('['));
    }
}
