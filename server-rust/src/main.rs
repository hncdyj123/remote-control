mod protocol;
mod token;

use clap::Parser;
use protocol::{
    merge_candidates, normalize_device_id, RelayBindRequest, RelayReadyResponse, SignalMessage,
    UdpProbePacket, MAX_RELAY_HANDSHAKE_LEN, MAX_SIGNAL_FRAME_LEN,
};
use serde::Serialize;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::{mpsc, oneshot, RwLock};
use tracing::{error, info, warn};

#[derive(Parser, Debug, Clone)]
#[command(name = "rc-server-rust", about = "RemoteControl Signaling & Relay Server (Rust)")]
struct ServerArgs {
    #[arg(long, env = "RC_BIND_HOST", default_value = "0.0.0.0")]
    bind_host: String,

    #[arg(long, env = "RC_SIGNAL_PORT", default_value_t = 21116)]
    signal_port: u16,

    #[arg(long, env = "RC_RELAY_PORT", default_value_t = 21117)]
    relay_port: u16,

    #[arg(long, env = "RC_HTTP_PORT", default_value_t = 21115)]
    http_port: u16,

    #[arg(long, env = "RC_RELAY_SECRET", default_value = "rc-default-hmac-secret-2026")]
    relay_secret: String,
}

#[derive(Clone)]
struct DeviceEntry {
    device_id: String,
    device_name: String,
    os_name: String,
    public_tcp_addr: String,
    public_udp_addr: Option<String>,
    local_addrs: Vec<String>,
    tx: mpsc::UnboundedSender<SignalMessage>,
    conn_seq: u64,
    last_seen: Instant,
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

struct AppState {
    args: ServerArgs,
    started_at: Instant,
    conn_counter: AtomicU64,
    active_relays: AtomicU64,
    devices: RwLock<HashMap<String, DeviceEntry>>,
    sessions: RwLock<HashMap<String, SessionRecord>>,
    pending_relays: RwLock<HashMap<String, PendingRelayHalf>>,
}

#[derive(Serialize)]
struct AjaxResult<T: Serialize> {
    code: i32,
    msg: &'static str,
    data: T,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ServerStatusVO {
    server_impl: &'static str,
    signal_port: u16,
    relay_port: u16,
    online_device_count: usize,
    active_relay_count: u64,
    uptime_seconds: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OnlineDeviceVO {
    device_id: String,
    device_name: String,
    os_name: String,
    public_tcp_addr: String,
    public_udp_addr: Option<String>,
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
    let state = Arc::new(AppState {
        args: args.clone(),
        started_at: Instant::now(),
        conn_counter: AtomicU64::new(1),
        active_relays: AtomicU64::new(0),
        devices: RwLock::new(HashMap::new()),
        sessions: RwLock::new(HashMap::new()),
        pending_relays: RwLock::new(HashMap::new()),
    });

    let signal_addr = format!("{}:{}", args.bind_host, args.signal_port);
    let relay_addr = format!("{}:{}", args.bind_host, args.relay_port);
    let http_addr = format!("{}:{}", args.bind_host, args.http_port);

    let signal_listener = TcpListener::bind(&signal_addr).await?;
    let udp_socket = Arc::new(UdpSocket::bind(&signal_addr).await?);
    let relay_listener = TcpListener::bind(&relay_addr).await?;
    let http_listener = TcpListener::bind(&http_addr).await?;

    info!(
        "RemoteControl Rust Server started | Signal TCP/UDP={} | Relay TCP={} | HTTP={}",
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
            if let Ok((stream, _)) = http_listener.accept().await {
                let st = http_state.clone();
                tokio::spawn(async move {
                    let _ = handle_http_conn(stream, st).await;
                });
            }
        }
    });

    loop {
        match signal_listener.accept().await {
            Ok((stream, peer_addr)) => {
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
}

async fn run_udp_probe_loop(sock: Arc<UdpSocket>, state: Arc<AppState>) {
    let mut buf = [0u8; 2048];
    loop {
        let Ok((n, src_addr)) = sock.recv_from(&mut buf).await else {
            continue;
        };
        let Ok(pkt) = serde_json::from_slice::<UdpProbePacket>(&buf[..n]) else {
            continue;
        };
        if let UdpProbePacket::Probe { device_id } = pkt {
            let norm_id = normalize_device_id(&device_id);
            let pub_str = src_addr.to_string();
            if !norm_id.is_empty() {
                if let Some(entry) = state.devices.write().await.get_mut(&norm_id) {
                    entry.public_udp_addr = Some(pub_str.clone());
                    entry.last_seen = Instant::now();
                }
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
    let conn_seq = state.conn_counter.fetch_add(1, Ordering::Relaxed);
    let mut registered_id: Option<String> = None;

    let writer_task = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if write_json_frame(&mut writer, &msg).await.is_err() {
                break;
            }
        }
    });

    loop {
        let msg = match tokio::time::timeout(
            Duration::from_secs(90),
            read_json_frame::<_, SignalMessage>(&mut reader, MAX_SIGNAL_FRAME_LEN),
        )
        .await
        {
            Ok(Ok(m)) => m,
            _ => break,
        };

        match msg {
            SignalMessage::Register {
                device_id,
                device_name,
                os_name,
                local_addrs,
                ..
            } => {
                let norm_id = normalize_device_id(&device_id);
                if norm_id.is_empty() {
                    let _ = tx.send(SignalMessage::Error {
                        message: "识别码格式无效".to_string(),
                    });
                    continue;
                }
                let prev_udp = state
                    .devices
                    .read()
                    .await
                    .get(&norm_id)
                    .and_then(|d| d.public_udp_addr.clone());

                let entry = DeviceEntry {
                    device_id: norm_id.clone(),
                    device_name: if device_name.trim().is_empty() {
                        format!("设备-{}", &norm_id[norm_id.len().saturating_sub(4)..])
                    } else {
                        device_name
                    },
                    os_name,
                    public_tcp_addr: peer_addr.to_string(),
                    public_udp_addr: prev_udp.clone(),
                    local_addrs,
                    tx: tx.clone(),
                    conn_seq,
                    last_seen: Instant::now(),
                };
                state.devices.write().await.insert(norm_id.clone(), entry);
                registered_id = Some(norm_id.clone());
                info!("Device registered: {} from {}", norm_id, peer_addr);

                let _ = tx.send(SignalMessage::RegisterAck {
                    device_id: norm_id,
                    public_tcp_addr: peer_addr.to_string(),
                    public_udp_addr: prev_udp,
                    udp_probe_port: state.args.signal_port,
                    relay_port: state.args.relay_port,
                    server_impl: "rust".to_string(),
                });
            }
            SignalMessage::Heartbeat {
                device_id,
                local_addrs,
            } => {
                let norm_id = normalize_device_id(&device_id);
                let mut pub_udp = None;
                if let Some(entry) = state.devices.write().await.get_mut(&norm_id) {
                    entry.last_seen = Instant::now();
                    if !local_addrs.is_empty() {
                        entry.local_addrs = local_addrs;
                    }
                    pub_udp = entry.public_udp_addr.clone();
                }
                let _ = tx.send(SignalMessage::HeartbeatAck {
                    public_udp_addr: pub_udp,
                    server_time_ms: token::now_epoch_ms(),
                });
            }
            SignalMessage::QueryOnline { device_ids } => {
                let devs = state.devices.read().await;
                let mut online = HashMap::new();
                for id in device_ids {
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
                from_device_id,
                from_device_name,
                target_device_id,
                auth_proof,
                controller_public_key,
                controller_candidates,
                force_relay,
            } => {
                let from_norm = normalize_device_id(&from_device_id);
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
                let ctrl_tx = devs.get(&sess.controller_id).map(|d| d.tx.clone());
                let controlled_entry = devs.get(&sess.controlled_id).cloned();
                drop(devs);

                if accepted {
                    let controlled_udp = controlled_entry
                        .as_ref()
                        .and_then(|d| d.public_udp_addr.clone());
                    let enriched_controlled_cands =
                        merge_candidates(controlled_candidates, controlled_udp.as_deref());
                    let relay_token =
                        token::issue_relay_token(&state.args.relay_secret, &session_id);

                    if let Some(controlled) = controlled_entry {
                        let _ = controlled.tx.send(SignalMessage::RelayInfo {
                            session_id: session_id.clone(),
                            relay_port: state.args.relay_port,
                            relay_token: relay_token.clone(),
                            controller_candidates: sess.controller_candidates.clone(),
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
                            relay_token: Some(relay_token),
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
    let bind_req: RelayBindRequest = tokio::time::timeout(
        Duration::from_secs(10),
        read_json_frame(&mut stream, MAX_RELAY_HANDSHAKE_LEN),
    )
    .await??;

    if bind_req.msg_type != "RELAY_BIND" {
        return Err("invalid relay handshake type".into());
    }
    if !token::verify_relay_token(
        &state.args.relay_secret,
        &bind_req.session_id,
        &bind_req.relay_token,
    ) {
        return Err("invalid or expired relayToken".into());
    }

    let role = bind_req.role.to_uppercase();
    if role != "CONTROLLER" && role != "CONTROLLED" {
        return Err("invalid relay role".into());
    }

    let matched_peer = {
        let mut pending = state.pending_relays.write().await;
        if let Some(existing) = pending.remove(&bind_req.session_id) {
            if existing.role != role {
                Some(existing.peer_tx)
            } else {
                // Replace stale duplicate role connection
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

async fn handle_http_conn(mut stream: TcpStream, state: Arc<AppState>) -> std::io::Result<()> {
    let mut buf = [0u8; 2048];
    let n = tokio::time::timeout(Duration::from_secs(5), stream.read(&mut buf)).await??;
    if n == 0 {
        return Ok(());
    }
    let req_line = String::from_utf8_lossy(&buf[..n]);
    let first_line = req_line.lines().next().unwrap_or("");

    let (status_line, body) = if first_line.starts_with("GET /api/server/devices") {
        let devs = state.devices.read().await;
        let list: Vec<OnlineDeviceVO> = devs
            .values()
            .map(|d| OnlineDeviceVO {
                device_id: d.device_id.clone(),
                device_name: d.device_name.clone(),
                os_name: d.os_name.clone(),
                public_tcp_addr: d.public_tcp_addr.clone(),
                public_udp_addr: d.public_udp_addr.clone(),
            })
            .collect();
        (
            "HTTP/1.1 200 OK",
            serde_json::to_string(&AjaxResult {
                code: 200,
                msg: "操作成功",
                data: list,
            })
            .unwrap_or_default(),
        )
    } else if first_line.starts_with("GET /api/server/status") || first_line.starts_with("GET / ") {
        let online_count = state.devices.read().await.len();
        let status = ServerStatusVO {
            server_impl: "rust",
            signal_port: state.args.signal_port,
            relay_port: state.args.relay_port,
            online_device_count: online_count,
            active_relay_count: state.active_relays.load(Ordering::Relaxed),
            uptime_seconds: state.started_at.elapsed().as_secs(),
        };
        (
            "HTTP/1.1 200 OK",
            serde_json::to_string(&AjaxResult {
                code: 200,
                msg: "操作成功",
                data: status,
            })
            .unwrap_or_default(),
        )
    } else {
        (
            "HTTP/1.1 404 Not Found",
            serde_json::to_string(&AjaxResult {
                code: 404,
                msg: "资源不存在",
                data: "",
            })
            .unwrap_or_default(),
        )
    };

    let resp = format!(
        "{status_line}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(resp.as_bytes()).await?;
    stream.flush().await
}
