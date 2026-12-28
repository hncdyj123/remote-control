mod admin_ui;
mod auth_store;
mod http_api;
mod protocol;
mod token;
mod web_ui;
mod ws_bridge;

use auth_store::{AuthStore, IpGuard};
use clap::Parser;
use protocol::{
    merge_candidates, normalize_device_id, RelayBindRequest, RelayReadyResponse, SignalMessage,
    UdpProbePacket, MAX_RELAY_HANDSHAKE_LEN, MAX_SIGNAL_FRAME_LEN,
};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::{mpsc, oneshot, RwLock};
use tracing::{error, info, warn};

#[derive(Parser, Debug, Clone)]
#[command(name = "rc-server-rust", about = "RemoteControl Signaling & Relay Server (Rust)")]
pub struct ServerArgs {
    #[arg(long, env = "RC_BIND_HOST", default_value = "0.0.0.0")]
    pub bind_host: String,

    #[arg(long, env = "RC_SIGNAL_PORT", default_value_t = 21116)]
    pub signal_port: u16,

    #[arg(long, env = "RC_RELAY_PORT", default_value_t = 21117)]
    pub relay_port: u16,

    #[arg(long, env = "RC_HTTP_PORT", default_value_t = 21115)]
    pub http_port: u16,

    /// Data directory for persistent users, devices, and secrets (store.json)
    #[arg(long, env = "RC_DATA_DIR", default_value = "./data")]
    pub data_dir: PathBuf,

    /// Optional HMAC secret for user login access tokens (auto-generated and persisted if unset)
    #[arg(long, env = "RC_AUTH_SECRET")]
    pub auth_secret: Option<String>,

    /// Optional HMAC secret for single-use relay tokens (auto-generated and persisted if unset)
    #[arg(long, env = "RC_RELAY_SECRET")]
    pub relay_secret: Option<String>,

    /// Initial password for the default `admin` account (auto-generated and printed on first run if unset)
    #[arg(long, env = "RC_ADMIN_PASSWORD")]
    pub admin_password: Option<String>,
}

#[derive(Clone)]
pub struct DeviceEntry {
    pub device_id: String,
    pub owner_username: String,
    pub auth_token: String,
    pub device_name: String,
    pub os_name: String,
    pub public_tcp_addr: String,
    pub public_udp_addr: Option<String>,
    pub local_addrs: Vec<String>,
    pub tx: mpsc::UnboundedSender<SignalMessage>,
    pub kick_tx: mpsc::UnboundedSender<()>,
    pub conn_seq: u64,
    pub last_seen: Instant,
}

#[derive(Clone)]
struct SessionRecord {
    controller_id: String,
    controlled_id: String,
    controller_candidates: Vec<String>,
    force_relay: bool,
    created_at: Instant,
}

struct PendingRelayHalf {
    role: String,
    peer_tx: oneshot::Sender<TcpStream>,
    created_at: Instant,
}

pub struct AppState {
    pub args: ServerArgs,
    pub started_at: Instant,
    pub conn_counter: AtomicU64,
    pub active_relays: AtomicU64,
    pub auth_store: RwLock<AuthStore>,
    pub ip_guard: RwLock<IpGuard>,
    pub devices: RwLock<HashMap<String, DeviceEntry>>,
    sessions: RwLock<HashMap<String, SessionRecord>>,
    pending_relays: RwLock<HashMap<String, PendingRelayHalf>>,
    consumed_relay_tokens: RwLock<HashMap<String, Instant>>,
}

impl AppState {
    pub async fn kick_device(&self, device_id: &str) -> bool {
        let removed = self.devices.write().await.remove(device_id);
        if let Some(dev) = removed {
            let _ = dev.tx.send(SignalMessage::Error {
                message: "AUTH_FAILED: 设备已被管理员强制下线".to_string(),
            });
            let _ = dev.kick_tx.send(());
            info!("Admin kicked device {}", device_id);
            true
        } else {
            false
        }
    }

    pub async fn kick_devices_by_owner(&self, username: &str) {
        let targets: Vec<String> = {
            let devs = self.devices.read().await;
            devs.values()
                .filter(|d| d.owner_username == username)
                .map(|d| d.device_id.clone())
                .collect()
        };
        for dev_id in targets {
            let _ = self.kick_device(&dev_id).await;
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerStatusVO {
    pub server_impl: &'static str,
    pub signal_port: u16,
    pub relay_port: u16,
    pub online_device_count: usize,
    pub active_relay_count: u64,
    pub uptime_seconds: u64,
    pub banned_ip_count: usize,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let args = ServerArgs::parse();
    let (auth_store, generated_admin_pwd) = AuthStore::load_or_init(
        &args.data_dir,
        args.auth_secret.as_deref(),
        args.relay_secret.as_deref(),
        args.admin_password.as_deref(),
    )
    .map_err(|e| format!("初始化认证存储失败: {e}"))?;

    if let Some(pwd) = generated_admin_pwd {
        warn!("======================================================================");
        warn!("Initial admin account created! Save this password immediately:");
        warn!("  Admin URL : http://<server-ip>:{}/admin", args.http_port);
        warn!("  Username  : admin");
        warn!("  Password  : {}", pwd);
        warn!("======================================================================");
    }

    let state = Arc::new(AppState {
        args: args.clone(),
        started_at: Instant::now(),
        conn_counter: AtomicU64::new(1),
        active_relays: AtomicU64::new(0),
        auth_store: RwLock::new(auth_store),
        ip_guard: RwLock::new(IpGuard::default()),
        devices: RwLock::new(HashMap::new()),
        sessions: RwLock::new(HashMap::new()),
        pending_relays: RwLock::new(HashMap::new()),
        consumed_relay_tokens: RwLock::new(HashMap::new()),
    });

    let signal_addr = format!("{}:{}", args.bind_host, args.signal_port);
    let relay_addr = format!("{}:{}", args.bind_host, args.relay_port);
    let http_addr = format!("{}:{}", args.bind_host, args.http_port);

    let signal_listener = TcpListener::bind(&signal_addr).await?;
    let udp_socket = Arc::new(UdpSocket::bind(&signal_addr).await?);
    let relay_listener = TcpListener::bind(&relay_addr).await?;
    let http_listener = TcpListener::bind(&http_addr).await?;

    info!(
        "RemoteControl Rust Server (Auth-Enabled) started | Signal TCP/UDP={} | Relay TCP={} | HTTP/Admin={}",
        signal_addr, relay_addr, http_addr
    );

    let cleanup_state = state.clone();
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(30));
        loop {
            ticker.tick().await;
            cleanup_expired(&cleanup_state).await;
        }
    });

    let udp_state = state.clone();
    let udp_sock_clone = udp_socket.clone();
    tokio::spawn(async move {
        run_udp_probe_loop(udp_sock_clone, udp_state).await;
    });

    let relay_state = state.clone();
    tokio::spawn(async move {
        loop {
            match relay_listener.accept().await {
                Ok((stream, peer_addr)) => {
                    if relay_state.ip_guard.read().await.is_banned(peer_addr.ip()) {
                        drop(stream);
                        continue;
                    }
                    let st = relay_state.clone();
                    tokio::spawn(async move {
                        if let Err(e) = handle_relay_conn(stream, peer_addr, st).await {
                            warn!("Relay connection {} closed: {}", peer_addr, e);
                        }
                    });
                }
                Err(e) => error!("Relay accept error: {}", e),
            }
        }
    });

    let http_state = state.clone();
    tokio::spawn(async move {
        loop {
            if let Ok((stream, peer_addr)) = http_listener.accept().await {
                if http_state.ip_guard.read().await.is_banned(peer_addr.ip()) {
                    drop(stream);
                    continue;
                }
                let st = http_state.clone();
                tokio::spawn(async move {
                    let _ = http_api::handle_http_conn(stream, peer_addr, st).await;
                });
            }
        }
    });

    loop {
        match signal_listener.accept().await {
            Ok((stream, peer_addr)) => {
                if state.ip_guard.read().await.is_banned(peer_addr.ip()) {
                    drop(stream);
                    continue;
                }
                let st = state.clone();
                tokio::spawn(async move {
                    handle_signal_conn(stream, peer_addr, st).await;
                });
            }
            Err(e) => error!("Signal accept error: {}", e),
        }
    }
}

async fn cleanup_expired(state: &AppState) {
    let now = Instant::now();
    state
        .devices
        .write()
        .await
        .retain(|_, d| now.duration_since(d.last_seen) < Duration::from_secs(90));
    state
        .sessions
        .write()
        .await
        .retain(|_, s| now.duration_since(s.created_at) < Duration::from_secs(3600));
    state
        .pending_relays
        .write()
        .await
        .retain(|_, p| now.duration_since(p.created_at) < Duration::from_secs(20));
    state
        .consumed_relay_tokens
        .write()
        .await
        .retain(|_, ts| now.duration_since(*ts) < Duration::from_secs(300));
    state.ip_guard.write().await.cleanup();
}

async fn run_udp_probe_loop(sock: Arc<UdpSocket>, state: Arc<AppState>) {
    let mut buf = [0u8; 2048];
    loop {
        let Ok((n, src_addr)) = sock.recv_from(&mut buf).await else {
            continue;
        };
        if state.ip_guard.read().await.is_banned(src_addr.ip()) {
            continue;
        }
        let Ok(pkt) = serde_json::from_slice::<UdpProbePacket>(&buf[..n]) else {
            continue;
        };
        if let UdpProbePacket::Probe { device_id, ts, sig } = pkt {
            let norm_id = normalize_device_id(&device_id);
            if norm_id.is_empty() {
                continue;
            }
            let pub_str = src_addr.to_string();
            let verified = {
                let mut devs = state.devices.write().await;
                if let Some(entry) = devs.get_mut(&norm_id) {
                    if token::verify_udp_probe(&entry.auth_token, &norm_id, ts, &sig) {
                        entry.public_udp_addr = Some(pub_str.clone());
                        entry.last_seen = Instant::now();
                        true
                    } else {
                        false
                    }
                } else {
                    false
                }
            };
            // Silently drop unauthenticated UDP probes (prevents spoofing & amplification attacks)
            if !verified {
                continue;
            }
            let ack = UdpProbePacket::ProbeAck {
                device_id: norm_id,
                public_udp_addr: pub_str,
            };
            if let Ok(bytes) = serde_json::to_vec(&ack) {
                let _ = sock.send_to(&bytes, src_addr).await;
            }
        }
    }
}

async fn write_json_frame<W: AsyncWriteExt + Unpin, T: Serialize>(
    writer: &mut W,
    msg: &T,
) -> std::io::Result<()> {
    let bytes = serde_json::to_vec(msg)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let len = bytes.len() as u32;
    writer.write_all(&len.to_be_bytes()).await?;
    writer.write_all(&bytes).await?;
    writer.flush().await
}

async fn read_json_frame<R: AsyncReadExt + Unpin, T: serde::de::DeserializeOwned>(
    reader: &mut R,
    max_len: usize,
) -> std::io::Result<T> {
    let mut len_buf = [0u8; 4];
    reader.read_exact(&mut len_buf).await?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len == 0 || len > max_len {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("frame length {len} out of bounds"),
        ));
    }
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf).await?;
    serde_json::from_slice(&buf)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

async fn handle_signal_conn(stream: TcpStream, peer_addr: SocketAddr, state: Arc<AppState>) {
    let _ = stream.set_nodelay(true);
    let (mut reader, mut writer) = stream.into_split();
    let (tx, mut rx) = mpsc::unbounded_channel::<SignalMessage>();
    let (kick_tx, mut kick_rx) = mpsc::unbounded_channel::<()>();
    let conn_seq = state.conn_counter.fetch_add(1, Ordering::Relaxed);

    let writer_task = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if write_json_frame(&mut writer, &msg).await.is_err() {
                break;
            }
        }
    });

    // Strict 5-second first-frame timeout to drop port scanners & Slowloris connections immediately
    let first_msg = match tokio::time::timeout(
        Duration::from_secs(5),
        read_json_frame::<_, SignalMessage>(&mut reader, MAX_SIGNAL_FRAME_LEN),
    )
    .await
    {
        Ok(Ok(m)) => m,
        _ => {
            state.ip_guard.write().await.record_failure(peer_addr.ip());
            writer_task.abort();
            return;
        }
    };

    // First frame MUST be an authenticated REGISTER
    let SignalMessage::Register {
        device_id,
        device_name,
        os_name,
        local_addrs,
        auth_token,
        ..
    } = first_msg
    else {
        state.ip_guard.write().await.record_failure(peer_addr.ip());
        writer_task.abort();
        return;
    };

    let norm_id = normalize_device_id(&device_id);
    if norm_id.len() != 9 {
        let _ = tx.send(SignalMessage::Error {
            message: "AUTH_FAILED: 识别码格式无效".to_string(),
        });
        state.ip_guard.write().await.record_failure(peer_addr.ip());
        tokio::time::sleep(Duration::from_millis(80)).await;
        writer_task.abort();
        return;
    }

    let auth_res: Result<String, String> = {
        let mut store = state.auth_store.write().await;
        match token::verify_access_token(&store.data.auth_secret, &auth_token) {
            None => Err("登录令牌无效或已过期，请重新登录".to_string()),
            Some(claims) => match store.data.users.get(&claims.username) {
                None => Err("账号不存在，请重新登录".to_string()),
                Some(u) if !u.enabled || u.token_version != claims.token_version => {
                    Err("账号已禁用或密码已变更，请重新登录".to_string())
                }
                Some(_) => {
                    let clean_name = if device_name.trim().is_empty() {
                        format!("设备-{}", &norm_id[norm_id.len().saturating_sub(4)..])
                    } else {
                        device_name.trim().to_string()
                    };
                    store
                        .authorize_and_touch_device(
                            &norm_id,
                            &claims.username,
                            &claims.role,
                            &clean_name,
                            &os_name,
                            &peer_addr.ip().to_string(),
                        )
                        .map(|()| claims.username)
                }
            },
        }
    };

    let owner_username = match auth_res {
        Ok(u) => u,
        Err(reason) => {
            let _ = tx.send(SignalMessage::Error {
                message: format!("AUTH_FAILED: {reason}"),
            });
            state.ip_guard.write().await.record_failure(peer_addr.ip());
            tokio::time::sleep(Duration::from_millis(80)).await;
            writer_task.abort();
            return;
        }
    };

    let prev_udp = state
        .devices
        .read()
        .await
        .get(&norm_id)
        .and_then(|d| d.public_udp_addr.clone());
    let clean_name = if device_name.trim().is_empty() {
        format!("设备-{}", &norm_id[norm_id.len().saturating_sub(4)..])
    } else {
        device_name
    };

    let entry = DeviceEntry {
        device_id: norm_id.clone(),
        owner_username: owner_username.clone(),
        auth_token: auth_token.clone(),
        device_name: clean_name,
        os_name,
        public_tcp_addr: peer_addr.to_string(),
        public_udp_addr: prev_udp.clone(),
        local_addrs,
        tx: tx.clone(),
        kick_tx: kick_tx.clone(),
        conn_seq,
        last_seen: Instant::now(),
    };
    state.devices.write().await.insert(norm_id.clone(), entry);
    let registered_id: Option<String> = Some(norm_id.clone());
    info!(
        "Device registered: {} (user={}) from {}",
        norm_id, owner_username, peer_addr
    );

    let _ = tx.send(SignalMessage::RegisterAck {
        device_id: norm_id,
        public_tcp_addr: peer_addr.to_string(),
        public_udp_addr: prev_udp,
        udp_probe_port: state.args.signal_port,
        relay_port: state.args.relay_port,
        server_impl: "rust".to_string(),
    });

    // Main authenticated signaling loop
    loop {
        let msg = tokio::select! {
            _ = kick_rx.recv() => break,
            res = tokio::time::timeout(
                Duration::from_secs(90),
                read_json_frame::<_, SignalMessage>(&mut reader, MAX_SIGNAL_FRAME_LEN),
            ) => match res {
                Ok(Ok(m)) => m,
                _ => break,
            }
        };

        match msg {
            SignalMessage::Heartbeat {
                device_id,
                local_addrs,
            } => {
                let norm = normalize_device_id(&device_id);
                let mut pub_udp = None;
                if Some(norm.as_str()) == registered_id.as_deref() {
                    if let Some(entry) = state.devices.write().await.get_mut(&norm) {
                        entry.last_seen = Instant::now();
                        if !local_addrs.is_empty() {
                            entry.local_addrs = local_addrs;
                        }
                        pub_udp = entry.public_udp_addr.clone();
                    }
                }
                let _ = tx.send(SignalMessage::HeartbeatAck {
                    public_udp_addr: pub_udp,
                    server_time_ms: token::now_epoch_ms(),
                });
            }
            SignalMessage::QueryOnline { device_ids } => {
                // Limit per-request query count to prevent ID enumeration
                let devs = state.devices.read().await;
                let mut online = HashMap::new();
                for id in device_ids.into_iter().take(50) {
                    let norm = normalize_device_id(&id);
                    if let Some(d) = devs.get(&norm) {
                        online.insert(norm, d.device_name.clone());
                    }
                }
                let _ = tx.send(SignalMessage::QueryOnlineAck {
                    online_devices: online,
                });
            }
            SignalMessage::ConnectReq {
                session_id,
                from_device_id: _,
                from_device_name,
                target_device_id,
                auth_proof,
                controller_public_key,
                controller_candidates,
                force_relay,
                same_owner: _,
            } => {
                let Some(from_norm) = registered_id.clone() else {
                    break;
                };
                let target_norm = normalize_device_id(&target_device_id);
                let devs = state.devices.read().await;
                let Some(target) = devs.get(&target_norm).cloned() else {
                    let _ = tx.send(SignalMessage::ConnectResp {
                        session_id,
                        accepted: false,
                        reason: "目标设备不在线或识别码不存在".to_string(),
                        auth_type: String::new(),
                        controlled_device_id: target_norm,
                        controlled_device_name: String::new(),
                        controlled_public_key: String::new(),
                        controlled_candidates: Vec::new(),
                        screen_width: 0,
                        screen_height: 0,
                        relay_port: None,
                        relay_token: None,
                    });
                    continue;
                };
                let ctrl_udp = devs
                    .get(&from_norm)
                    .and_then(|d| d.public_udp_addr.clone());
                drop(devs);

                let same_owner =
                    !owner_username.is_empty() && owner_username == target.owner_username;
                let enriched_ctrl_cands =
                    merge_candidates(controller_candidates, ctrl_udp.as_deref());

                state.sessions.write().await.insert(
                    session_id.clone(),
                    SessionRecord {
                        controller_id: from_norm.clone(),
                        controlled_id: target_norm.clone(),
                        controller_candidates: enriched_ctrl_cands.clone(),
                        force_relay,
                        created_at: Instant::now(),
                    },
                );

                let _ = target.tx.send(SignalMessage::ConnectReq {
                    session_id,
                    from_device_id: from_norm,
                    from_device_name,
                    target_device_id: target_norm,
                    auth_proof,
                    controller_public_key,
                    controller_candidates: enriched_ctrl_cands,
                    force_relay,
                    same_owner,
                });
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
                ..
            } => {
                let sess_opt = state.sessions.read().await.get(&session_id).cloned();
                let Some(sess) = sess_opt else {
                    continue;
                };
                let devs = state.devices.read().await;
                let ctrl_entry = devs.get(&sess.controller_id).cloned();
                let ctrl_tx = ctrl_entry.as_ref().map(|d| d.tx.clone());
                let controlled_entry = devs.get(&sess.controlled_id).cloned();
                drop(devs);

                if accepted {
                    let controlled_udp = controlled_entry
                        .as_ref()
                        .and_then(|d| d.public_udp_addr.clone());
                    let latest_ctrl_udp = ctrl_entry
                        .as_ref()
                        .and_then(|d| d.public_udp_addr.clone());
                    let enriched_controlled_cands =
                        merge_candidates(controlled_candidates, controlled_udp.as_deref());
                    let latest_ctrl_cands = merge_candidates(
                        sess.controller_candidates.clone(),
                        latest_ctrl_udp.as_deref(),
                    );
                    let relay_secret = state.auth_store.read().await.data.relay_secret.clone();

                    // Issue independent, role+deviceId-bound single-use relay tokens for each side
                    let ctrl_relay_token = token::issue_relay_token(
                        &relay_secret,
                        &session_id,
                        &sess.controller_id,
                        "CONTROLLER",
                    );
                    let host_relay_token = token::issue_relay_token(
                        &relay_secret,
                        &session_id,
                        &sess.controlled_id,
                        "CONTROLLED",
                    );

                    if let Some(controlled) = controlled_entry {
                        let _ = controlled.tx.send(SignalMessage::RelayInfo {
                            session_id: session_id.clone(),
                            relay_port: state.args.relay_port,
                            relay_token: host_relay_token,
                            controller_candidates: latest_ctrl_cands,
                            force_relay: sess.force_relay,
                        });
                    }
                    if let Some(c_tx) = ctrl_tx {
                        let _ = c_tx.send(SignalMessage::ConnectResp {
                            session_id,
                            accepted: true,
                            reason,
                            auth_type,
                            controlled_device_id: normalize_device_id(&controlled_device_id),
                            controlled_device_name,
                            controlled_public_key,
                            controlled_candidates: enriched_controlled_cands,
                            screen_width,
                            screen_height,
                            relay_port: Some(state.args.relay_port),
                            relay_token: Some(ctrl_relay_token),
                        });
                    }
                } else {
                    state.sessions.write().await.remove(&session_id);
                    if let Some(c_tx) = ctrl_tx {
                        let _ = c_tx.send(SignalMessage::ConnectResp {
                            session_id,
                            accepted: false,
                            reason,
                            auth_type,
                            controlled_device_id,
                            controlled_device_name,
                            controlled_public_key: String::new(),
                            controlled_candidates: Vec::new(),
                            screen_width: 0,
                            screen_height: 0,
                            relay_port: None,
                            relay_token: None,
                        });
                    }
                }
            }
            SignalMessage::SwitchRelay { session_id, reason } => {
                let sess_opt = state.sessions.read().await.get(&session_id).cloned();
                if let Some(sess) = sess_opt {
                    let my_id = registered_id.as_deref().unwrap_or_default();
                    let peer_id = if my_id == sess.controller_id {
                        &sess.controlled_id
                    } else {
                        &sess.controller_id
                    };
                    if let Some(peer) = state.devices.read().await.get(peer_id) {
                        let _ = peer.tx.send(SignalMessage::SwitchRelay { session_id, reason });
                    }
                }
            }
            SignalMessage::SessionEnd { session_id, reason } => {
                let sess_opt = state.sessions.write().await.remove(&session_id);
                if let Some(sess) = sess_opt {
                    let my_id = registered_id.as_deref().unwrap_or_default();
                    let peer_id = if my_id == sess.controller_id {
                        &sess.controlled_id
                    } else {
                        &sess.controller_id
                    };
                    if let Some(peer) = state.devices.read().await.get(peer_id) {
                        let _ = peer.tx.send(SignalMessage::SessionEnd { session_id, reason });
                    }
                }
            }
            _ => {}
        }
    }

    writer_task.abort();
    if let Some(id) = registered_id {
        let mut devs = state.devices.write().await;
        if devs.get(&id).map(|d| d.conn_seq) == Some(conn_seq) {
            devs.remove(&id);
            info!("Device disconnected: {}", id);
        }
    }
}

async fn handle_relay_conn(
    mut stream: TcpStream,
    peer_addr: SocketAddr,
    state: Arc<AppState>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let _ = stream.set_nodelay(true);
    let bind_req: RelayBindRequest = match tokio::time::timeout(
        Duration::from_secs(5),
        read_json_frame(&mut stream, MAX_RELAY_HANDSHAKE_LEN),
    )
    .await
    {
        Ok(Ok(r)) => r,
        _ => {
            state.ip_guard.write().await.record_failure(peer_addr.ip());
            return Err("relay handshake timeout or invalid frame".into());
        }
    };

    if bind_req.msg_type != "RELAY_BIND" {
        state.ip_guard.write().await.record_failure(peer_addr.ip());
        return Err("invalid relay handshake type".into());
    }

    let role = bind_req.role.to_uppercase();
    if role != "CONTROLLER" && role != "CONTROLLED" {
        state.ip_guard.write().await.record_failure(peer_addr.ip());
        return Err("invalid relay role".into());
    }

    let norm_dev = normalize_device_id(&bind_req.device_id);
    let relay_secret = state.auth_store.read().await.data.relay_secret.clone();
    if !token::verify_relay_token(
        &relay_secret,
        &bind_req.session_id,
        &norm_dev,
        &role,
        &bind_req.relay_token,
    ) {
        state.ip_guard.write().await.record_failure(peer_addr.ip());
        return Err("invalid or expired relayToken".into());
    }

    // Single-use relay token enforcement
    {
        let mut consumed = state.consumed_relay_tokens.write().await;
        if consumed.contains_key(&bind_req.relay_token) {
            state.ip_guard.write().await.record_failure(peer_addr.ip());
            return Err("relayToken already consumed".into());
        }
        consumed.insert(bind_req.relay_token.clone(), Instant::now());
    }

    let matched_peer = {
        let mut pending = state.pending_relays.write().await;
        if let Some(existing) = pending.remove(&bind_req.session_id) {
            if existing.role != role {
                Some(existing.peer_tx)
            } else {
                let (tx, rx) = oneshot::channel();
                pending.insert(
                    bind_req.session_id.clone(),
                    PendingRelayHalf {
                        role: role.clone(),
                        peer_tx: tx,
                        created_at: Instant::now(),
                    },
                );
                drop(pending);
                let mut peer_stream =
                    tokio::time::timeout(Duration::from_secs(15), rx).await??;
                bridge_relay_streams(&bind_req.session_id, &mut stream, &mut peer_stream, &state)
                    .await;
                return Ok(());
            }
        } else {
            let (tx, rx) = oneshot::channel();
            pending.insert(
                bind_req.session_id.clone(),
                PendingRelayHalf {
                    role: role.clone(),
                    peer_tx: tx,
                    created_at: Instant::now(),
                },
            );
            drop(pending);
            match tokio::time::timeout(Duration::from_secs(15), rx).await {
                Ok(Ok(mut peer_stream)) => {
                    bridge_relay_streams(
                        &bind_req.session_id,
                        &mut stream,
                        &mut peer_stream,
                        &state,
                    )
                    .await;
                }
                _ => {
                    state.pending_relays.write().await.remove(&bind_req.session_id);
                    return Err("timed out waiting for relay peer".into());
                }
            }
            return Ok(());
        }
    };

    if let Some(peer_tx) = matched_peer {
        info!(
            "Relay session paired: session={} second_peer={}",
            bind_req.session_id, peer_addr
        );
        let _ = peer_tx.send(stream);
    }
    Ok(())
}

async fn bridge_relay_streams(
    session_id: &str,
    stream_a: &mut TcpStream,
    stream_b: &mut TcpStream,
    state: &AppState,
) {
    let ready = RelayReadyResponse {
        msg_type: "RELAY_READY".to_string(),
        session_id: session_id.to_string(),
    };
    if write_json_frame(stream_a, &ready).await.is_err()
        || write_json_frame(stream_b, &ready).await.is_err()
    {
        return;
    }

    state.active_relays.fetch_add(1, Ordering::Relaxed);
    let res = tokio::io::copy_bidirectional(stream_a, stream_b).await;
    state.active_relays.fetch_sub(1, Ordering::Relaxed);

    match res {
        Ok((ab, ba)) => info!(
            "Relay session {} finished: {} bytes ->, {} bytes <-",
            session_id, ab, ba
        ),
        Err(e) => info!("Relay session {} closed: {}", session_id, e),
    }
}

#[allow(dead_code)]
fn _keep_hashset_import(_: HashSet<String>) {}
