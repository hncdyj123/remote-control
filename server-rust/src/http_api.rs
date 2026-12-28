use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::admin_ui::ADMIN_HTML;
use crate::auth_store::verify_password;
use crate::protocol::{normalize_device_id, MAX_SIGNAL_FRAME_LEN};
use crate::token::{issue_access_token, verify_access_token, AccessClaims, ACCESS_TOKEN_TTL_MS};
use crate::web_ui::lookup_web_asset;
use crate::ws_bridge::upgrade_and_bridge;
use crate::{AppState, ServerStatusVO};

const MAX_HTTP_REQ_BYTES: usize = 64 * 1024;
const MAX_WS_RELAY_FRAME_LEN: usize = 16 * 1024 * 1024;

#[derive(Serialize)]
struct AjaxResult<T: Serialize> {
    code: i32,
    msg: String,
    data: T,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LoginParam {
    username: String,
    password: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LoginVO {
    username: String,
    role: String,
    access_token: String,
    expires_at: u64,
    signal_port: u16,
    relay_port: u16,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UserVO {
    username: String,
    role: String,
    enabled: bool,
    remark: String,
    created_at_ms: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateUserParam {
    username: String,
    password: String,
    #[serde(default)]
    role: String,
    #[serde(default)]
    remark: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateUserParam {
    password: Option<String>,
    enabled: Option<bool>,
    remark: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChangePasswordParam {
    old_password: String,
    new_password: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateDeviceParam {
    owner_username: Option<String>,
    enabled: Option<bool>,
    remark: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct KickDeviceParam {
    device_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateDeviceRemarkParam {
    remark: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UserDeviceVO {
    device_id: String,
    device_name: String,
    os_name: String,
    owner_username: String,
    online: bool,
    enabled: bool,
    last_seen_ms: u64,
    remark: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AdminDeviceVO {
    device_id: String,
    owner_username: String,
    device_name: String,
    os_name: String,
    online: bool,
    enabled: bool,
    public_tcp_addr: String,
    public_udp_addr: Option<String>,
    last_public_ip: String,
    last_online_at_ms: u64,
    remark: String,
}

struct ParsedHttpRequest {
    method: String,
    path: String,
    query: String,
    auth_header: Option<String>,
    upgrade_header: Option<String>,
    sec_ws_key: Option<String>,
    body: Vec<u8>,
}

async fn read_http_request(stream: &mut TcpStream) -> std::io::Result<Option<ParsedHttpRequest>> {
    let mut raw = Vec::with_capacity(2048);
    let mut chunk = [0u8; 2048];
    let header_end = loop {
        let n = tokio::time::timeout(Duration::from_secs(5), stream.read(&mut chunk))
            .await
            .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "http read timeout"))??;
        if n == 0 {
            return Ok(None);
        }
        raw.extend_from_slice(&chunk[..n]);
        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
        if raw.len() > 16 * 1024 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "http headers too large",
            ));
        }
    };

    let header_text = String::from_utf8_lossy(&raw[..header_end]);
    let mut lines = header_text.lines();
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("").to_uppercase();
    let raw_path = parts.next().unwrap_or("/");
    let (path, query) = match raw_path.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (raw_path.to_string(), String::new()),
    };

    let mut content_len: usize = 0;
    let mut auth_header: Option<String> = None;
    let mut upgrade_header: Option<String> = None;
    let mut sec_ws_key: Option<String> = None;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            if key == "content-length" {
                content_len = val.parse::<usize>().unwrap_or(0);
            } else if key == "authorization" {
                auth_header = Some(val.to_string());
            } else if key == "upgrade" {
                upgrade_header = Some(val.to_ascii_lowercase());
            } else if key == "sec-websocket-key" {
                sec_ws_key = Some(val.to_string());
            }
        }
    }

    if content_len > MAX_HTTP_REQ_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "http body too large",
        ));
    }

    while raw.len() < header_end + content_len {
        let n = tokio::time::timeout(Duration::from_secs(5), stream.read(&mut chunk))
            .await
            .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "http body timeout"))??;
        if n == 0 {
            break;
        }
        raw.extend_from_slice(&chunk[..n]);
    }

    let body_end = (header_end + content_len).min(raw.len());
    Ok(Some(ParsedHttpRequest {
        method,
        path,
        query,
        auth_header,
        upgrade_header,
        sec_ws_key,
        body: raw[header_end..body_end].to_vec(),
    }))
}

fn extract_query_param(query: &str, name: &str) -> Option<String> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == name {
                return Some(url_decode_segment(v));
            }
        }
    }
    None
}

fn ok_json<T: Serialize>(data: T) -> (&'static str, String) {
    (
        "HTTP/1.1 200 OK",
        serde_json::to_string(&AjaxResult {
            code: 200,
            msg: "操作成功".to_string(),
            data,
        })
        .unwrap_or_default(),
    )
}

fn err_json(status_line: &'static str, code: i32, msg: impl Into<String>) -> (&'static str, String) {
    (
        status_line,
        serde_json::to_string(&AjaxResult {
            code,
            msg: msg.into(),
            data: serde_json::Value::Null,
        })
        .unwrap_or_default(),
    )
}

async fn authenticate_bearer(
    auth_header: Option<&str>,
    state: &AppState,
) -> Result<AccessClaims, (&'static str, String)> {
    let Some(hdr) = auth_header else {
        return Err(err_json("HTTP/1.1 401 Unauthorized", 401, "缺少认证令牌"));
    };
    let token = hdr
        .strip_prefix("Bearer ")
        .or_else(|| hdr.strip_prefix("bearer "))
        .unwrap_or(hdr)
        .trim();
    let store = state.auth_store.read().await;
    let Some(claims) = verify_access_token(&store.data.auth_secret, token) else {
        return Err(err_json(
            "HTTP/1.1 401 Unauthorized",
            401,
            "登录令牌无效或已过期",
        ));
    };
    let Some(user) = store.data.users.get(&claims.username) else {
        return Err(err_json("HTTP/1.1 401 Unauthorized", 401, "用户不存在"));
    };
    if !user.enabled || user.token_version != claims.token_version {
        return Err(err_json(
            "HTTP/1.1 401 Unauthorized",
            401,
            "账号已禁用或密码已修改，请重新登录",
        ));
    }
    Ok(claims)
}

async fn require_admin(
    auth_header: Option<&str>,
    state: &AppState,
) -> Result<AccessClaims, (&'static str, String)> {
    let claims = authenticate_bearer(auth_header, state).await?;
    if claims.role != "admin" {
        return Err(err_json(
            "HTTP/1.1 403 Forbidden",
            403,
            "权限不足：仅管理员可访问此接口",
        ));
    }
    Ok(claims)
}

async fn write_http_response(
    stream: &mut TcpStream,
    status_line: &str,
    content_type: &str,
    body: &[u8],
) -> std::io::Result<()> {
    let hdr = format!(
        "{status_line}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Headers: Authorization, Content-Type\r\nAccess-Control-Allow-Methods: GET, POST, PUT, DELETE, OPTIONS\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(hdr.as_bytes()).await?;
    stream.write_all(body).await?;
    stream.flush().await
}

pub async fn handle_http_conn(
    mut stream: TcpStream,
    peer_addr: SocketAddr,
    state: Arc<AppState>,
) -> std::io::Result<()> {
    let Some(req) = read_http_request(&mut stream).await? else {
        return Ok(());
    };

    if req.method == "OPTIONS" {
        return write_http_response(&mut stream, "HTTP/1.1 204 No Content", "text/plain", b"").await;
    }

    // WebSocket Bridge endpoints: /ws/signal and /ws/relay (authenticated before bridging)
    if req.method == "GET"
        && (req.path == "/ws/signal" || req.path == "/ws/relay")
        && req.upgrade_header.as_deref() == Some("websocket")
    {
        let Some(ws_key) = req.sec_ws_key.as_deref() else {
            let (st, body) = err_json("HTTP/1.1 400 Bad Request", 400, "缺少 Sec-WebSocket-Key");
            return write_http_response(&mut stream, st, "application/json; charset=utf-8", body.as_bytes()).await;
        };
        let token_opt = extract_query_param(&req.query, "token").or_else(|| req.auth_header.clone());
        if let Err((st, body)) = authenticate_bearer(token_opt.as_deref(), &state).await {
            state.ip_guard.write().await.record_failure(peer_addr.ip());
            return write_http_response(&mut stream, st, "application/json; charset=utf-8", body.as_bytes()).await;
        }
        let is_signal = req.path == "/ws/signal";
        let target_port = if is_signal {
            state.args.signal_port
        } else {
            state.args.relay_port
        };
        let max_len = if is_signal {
            MAX_SIGNAL_FRAME_LEN
        } else {
            MAX_WS_RELAY_FRAME_LEN
        };
        return upgrade_and_bridge(
            stream,
            peer_addr,
            ws_key,
            target_port,
            max_len,
            is_signal,
            if is_signal { "signal" } else { "relay" },
        )
        .await;
    }

    // Embedded PWA Web Client under /web
    if req.method == "GET" {
        if let Some((content_type, bytes)) = lookup_web_asset(&req.path) {
            return write_http_response(&mut stream, "HTTP/1.1 200 OK", content_type, bytes).await;
        }
    }

    // Embedded lightweight Admin Web UI (dedicated to /admin)
    if req.method == "GET" && (req.path == "/admin" || req.path == "/admin/") {
        return write_http_response(
            &mut stream,
            "HTTP/1.1 200 OK",
            "text/html; charset=utf-8",
            ADMIN_HTML.as_bytes(),
        )
        .await;
    }

    let (status_line, body) = dispatch_api(&req, peer_addr, &state).await;
    write_http_response(
        &mut stream,
        status_line,
        "application/json; charset=utf-8",
        body.as_bytes(),
    )
    .await
}

async fn dispatch_api(
    req: &ParsedHttpRequest,
    peer_addr: SocketAddr,
    state: &AppState,
) -> (&'static str, String) {
    let method = req.method.as_str();
    let path = req.path.as_str();

    // ---- Public Auth Endpoint ----
    if method == "POST" && path == "/api/auth/login" {
        let ip = peer_addr.ip();
        if state.ip_guard.read().await.is_login_locked(ip) {
            return err_json(
                "HTTP/1.1 429 Too Many Requests",
                429,
                "登录失败次数过多，请 5 分钟后再试",
            );
        }
        let Ok(param) = serde_json::from_slice::<LoginParam>(&req.body) else {
            return err_json("HTTP/1.1 400 Bad Request", 400, "请求体格式无效");
        };
        let uname = param.username.trim();
        let store = state.auth_store.read().await;
        let auth_ok = store
            .data
            .users
            .get(uname)
            .filter(|u| u.enabled && verify_password(u, &param.password))
            .cloned();
        let secret = store.data.auth_secret.clone();
        drop(store);

        let Some(user) = auth_ok else {
            state.ip_guard.write().await.record_login_failure(ip);
            return err_json("HTTP/1.1 401 Unauthorized", 401, "用户名或密码错误（或账号已禁用）");
        };
        state.ip_guard.write().await.clear_login_failure(ip);
        let (access_token, expires_at) = issue_access_token(
            &secret,
            &user.username,
            &user.role,
            user.token_version,
            ACCESS_TOKEN_TTL_MS,
        );
        return ok_json(LoginVO {
            username: user.username,
            role: user.role,
            access_token,
            expires_at,
            signal_port: state.args.signal_port,
            relay_port: state.args.relay_port,
        });
    }

    // ---- Authenticated User Endpoints ----
    if method == "GET" && path == "/api/auth/me" {
        return match authenticate_bearer(req.auth_header.as_deref(), state).await {
            Ok(c) => ok_json(serde_json::json!({
                "username": c.username,
                "role": c.role,
                "expiresAt": c.expire_ms,
            })),
            Err(e) => e,
        };
    }

    if method == "POST" && path == "/api/auth/refresh" {
        let claims = match authenticate_bearer(req.auth_header.as_deref(), state).await {
            Ok(c) => c,
            Err(e) => return e,
        };
        let store = state.auth_store.read().await;
        let (access_token, expires_at) = issue_access_token(
            &store.data.auth_secret,
            &claims.username,
            &claims.role,
            claims.token_version,
            ACCESS_TOKEN_TTL_MS,
        );
        return ok_json(LoginVO {
            username: claims.username,
            role: claims.role,
            access_token,
            expires_at,
            signal_port: state.args.signal_port,
            relay_port: state.args.relay_port,
        });
    }

    if method == "POST" && path == "/api/auth/change-password" {
        let claims = match authenticate_bearer(req.auth_header.as_deref(), state).await {
            Ok(c) => c,
            Err(e) => return e,
        };
        let Ok(param) = serde_json::from_slice::<ChangePasswordParam>(&req.body) else {
            return err_json("HTTP/1.1 400 Bad Request", 400, "请求体格式无效");
        };
        let mut store = state.auth_store.write().await;
        let valid_old = store
            .data
            .users
            .get(&claims.username)
            .map(|u| verify_password(u, &param.old_password))
            .unwrap_or(false);
        if !valid_old {
            return err_json("HTTP/1.1 400 Bad Request", 400, "原密码不正确");
        }
        return match store.update_user(&claims.username, Some(&param.new_password), None, None) {
            Ok((u, _)) => {
                let (access_token, expires_at) = issue_access_token(
                    &store.data.auth_secret,
                    &u.username,
                    &u.role,
                    u.token_version,
                    ACCESS_TOKEN_TTL_MS,
                );
                ok_json(LoginVO {
                    username: u.username,
                    role: u.role,
                    access_token,
                    expires_at,
                    signal_port: state.args.signal_port,
                    relay_port: state.args.relay_port,
                })
            }
            Err(e) => err_json("HTTP/1.1 400 Bad Request", 400, e),
        };
    }

    // ---- Current User's Own Devices (strictly ownerUsername == current user) ----
    if method == "GET" && path == "/api/user/devices" {
        let claims = match authenticate_bearer(req.auth_header.as_deref(), state).await {
            Ok(c) => c,
            Err(e) => return e,
        };
        let online_map = state.devices.read().await.clone();
        let store = state.auth_store.read().await;
        let mut list: Vec<UserDeviceVO> = store
            .data
            .devices
            .values()
            .filter(|rec| rec.owner_username == claims.username)
            .map(|rec| {
                let live = online_map.get(&rec.device_id);
                UserDeviceVO {
                    device_id: rec.device_id.clone(),
                    device_name: live
                        .map(|l| l.device_name.clone())
                        .unwrap_or_else(|| rec.device_name.clone()),
                    os_name: live
                        .map(|l| l.os_name.clone())
                        .unwrap_or_else(|| rec.os_name.clone()),
                    owner_username: rec.owner_username.clone(),
                    online: live.is_some(),
                    enabled: rec.enabled,
                    last_seen_ms: rec.last_online_at_ms,
                    remark: rec.remark.clone(),
                }
            })
            .collect();
        list.sort_by(|a, b| {
            b.online
                .cmp(&a.online)
                .then_with(|| b.last_seen_ms.cmp(&a.last_seen_ms))
                .then_with(|| a.device_id.cmp(&b.device_id))
        });
        return ok_json(list);
    }

    if let Some(dev_id_raw) = path.strip_prefix("/api/user/devices/") {
        let claims = match authenticate_bearer(req.auth_header.as_deref(), state).await {
            Ok(c) => c,
            Err(e) => return e,
        };
        let norm = normalize_device_id(&url_decode_segment(dev_id_raw));
        if norm.is_empty() {
            return err_json("HTTP/1.1 400 Bad Request", 400, "设备识别码格式无效");
        }
        if method == "PUT" {
            let Ok(param) = serde_json::from_slice::<UpdateDeviceRemarkParam>(&req.body) else {
                return err_json("HTTP/1.1 400 Bad Request", 400, "请求体格式无效");
            };
            let mut store = state.auth_store.write().await;
            let Some(existing) = store.data.devices.get(&norm) else {
                return err_json("HTTP/1.1 400 Bad Request", 400, "设备不存在");
            };
            if existing.owner_username != claims.username {
                return err_json("HTTP/1.1 403 Forbidden", 403, "只能修改自己名下设备的备注");
            }
            return match store.update_device(&norm, None, None, Some(&param.remark)) {
                Ok((dev, _)) => {
                    let online = state.devices.read().await.contains_key(&norm);
                    ok_json(UserDeviceVO {
                        device_id: dev.device_id,
                        device_name: dev.device_name,
                        os_name: dev.os_name,
                        owner_username: dev.owner_username,
                        online,
                        enabled: dev.enabled,
                        last_seen_ms: dev.last_online_at_ms,
                        remark: dev.remark,
                    })
                }
                Err(e) => err_json("HTTP/1.1 400 Bad Request", 400, e),
            };
        }
        if method == "DELETE" {
            let is_owner = {
                let store = state.auth_store.read().await;
                match store.data.devices.get(&norm) {
                    None => return err_json("HTTP/1.1 400 Bad Request", 400, "设备不存在"),
                    Some(dev) => dev.owner_username == claims.username,
                }
            };
            if !is_owner {
                return err_json("HTTP/1.1 403 Forbidden", 403, "只能解绑自己名下的设备");
            }
            let _ = state.kick_device(&norm).await;
            return match state.auth_store.write().await.delete_device(&norm) {
                Ok(()) => ok_json(true),
                Err(e) => err_json("HTTP/1.1 400 Bad Request", 400, e),
            };
        }
    }

    // ---- Admin-Only Endpoints ----
    if let Err(e) = require_admin(req.auth_header.as_deref(), state).await {
        return e;
    }

    if method == "GET" && path == "/api/server/status" {
        let online_count = state.devices.read().await.len();
        let banned_count = state.ip_guard.read().await.banned_count();
        let status = ServerStatusVO {
            server_impl: "rust",
            signal_port: state.args.signal_port,
            relay_port: state.args.relay_port,
            online_device_count: online_count,
            active_relay_count: state.active_relays.load(std::sync::atomic::Ordering::Relaxed),
            uptime_seconds: state.started_at.elapsed().as_secs(),
            banned_ip_count: banned_count,
        };
        return ok_json(status);
    }

    // Users CRUD
    if method == "GET" && path == "/api/admin/users" {
        let store = state.auth_store.read().await;
        let mut list: Vec<UserVO> = store
            .data
            .users
            .values()
            .map(|u| UserVO {
                username: u.username.clone(),
                role: u.role.clone(),
                enabled: u.enabled,
                remark: u.remark.clone(),
                created_at_ms: u.created_at_ms,
            })
            .collect();
        list.sort_by(|a, b| a.username.cmp(&b.username));
        return ok_json(list);
    }

    if method == "POST" && path == "/api/admin/users" {
        let Ok(param) = serde_json::from_slice::<CreateUserParam>(&req.body) else {
            return err_json("HTTP/1.1 400 Bad Request", 400, "请求体格式无效");
        };
        let mut store = state.auth_store.write().await;
        return match store.create_user(&param.username, &param.password, &param.role, &param.remark)
        {
            Ok(u) => ok_json(UserVO {
                username: u.username,
                role: u.role,
                enabled: u.enabled,
                remark: u.remark,
                created_at_ms: u.created_at_ms,
            }),
            Err(e) => err_json("HTTP/1.1 400 Bad Request", 400, e),
        };
    }

    if let Some(target_user) = path.strip_prefix("/api/admin/users/") {
        let uname = url_decode_segment(target_user);
        if method == "PUT" {
            let Ok(param) = serde_json::from_slice::<UpdateUserParam>(&req.body) else {
                return err_json("HTTP/1.1 400 Bad Request", 400, "请求体格式无效");
            };
            let res = {
                let mut store = state.auth_store.write().await;
                store.update_user(
                    &uname,
                    param.password.as_deref(),
                    param.enabled,
                    param.remark.as_deref(),
                )
            };
            return match res {
                Ok((u, revoke)) => {
                    if revoke {
                        state.kick_devices_by_owner(&uname).await;
                    }
                    ok_json(UserVO {
                        username: u.username,
                        role: u.role,
                        enabled: u.enabled,
                        remark: u.remark,
                        created_at_ms: u.created_at_ms,
                    })
                }
                Err(e) => err_json("HTTP/1.1 400 Bad Request", 400, e),
            };
        }
        if method == "DELETE" {
            let res = state.auth_store.write().await.delete_user(&uname);
            return match res {
                Ok(()) => {
                    state.kick_devices_by_owner(&uname).await;
                    ok_json(true)
                }
                Err(e) => err_json("HTTP/1.1 400 Bad Request", 400, e),
            };
        }
    }

    // Devices Management (also keeps legacy /api/server/devices and /api/server/kick protected by admin!)
    if method == "GET" && (path == "/api/admin/devices" || path == "/api/server/devices") {
        let online_map = state.devices.read().await.clone();
        let store = state.auth_store.read().await;
        let mut list: Vec<AdminDeviceVO> = store
            .data
            .devices
            .values()
            .map(|rec| {
                let live = online_map.get(&rec.device_id);
                AdminDeviceVO {
                    device_id: rec.device_id.clone(),
                    owner_username: rec.owner_username.clone(),
                    device_name: live
                        .map(|l| l.device_name.clone())
                        .unwrap_or_else(|| rec.device_name.clone()),
                    os_name: live
                        .map(|l| l.os_name.clone())
                        .unwrap_or_else(|| rec.os_name.clone()),
                    online: live.is_some(),
                    enabled: rec.enabled,
                    public_tcp_addr: live.map(|l| l.public_tcp_addr.clone()).unwrap_or_default(),
                    public_udp_addr: live.and_then(|l| l.public_udp_addr.clone()),
                    last_public_ip: rec.last_public_ip.clone(),
                    last_online_at_ms: rec.last_online_at_ms,
                    remark: rec.remark.clone(),
                }
            })
            .collect();
        list.sort_by(|a, b| b.online.cmp(&a.online).then_with(|| a.device_id.cmp(&b.device_id)));
        return ok_json(list);
    }

    if method == "POST" && path == "/api/server/kick" {
        let Ok(param) = serde_json::from_slice::<KickDeviceParam>(&req.body) else {
            return err_json("HTTP/1.1 400 Bad Request", 400, "请求体格式无效");
        };
        let norm = normalize_device_id(&param.device_id);
        let kicked = state.kick_device(&norm).await;
        return ok_json(kicked);
    }

    if let Some(rest) = path.strip_prefix("/api/admin/devices/") {
        if let Some(dev_id_raw) = rest.strip_suffix("/kick") {
            if method == "POST" {
                let norm = normalize_device_id(&url_decode_segment(dev_id_raw));
                let kicked = state.kick_device(&norm).await;
                return ok_json(kicked);
            }
        } else {
            let norm = normalize_device_id(&url_decode_segment(rest));
            if method == "PUT" {
                let Ok(param) = serde_json::from_slice::<UpdateDeviceParam>(&req.body) else {
                    return err_json("HTTP/1.1 400 Bad Request", 400, "请求体格式无效");
                };
                let res = state.auth_store.write().await.update_device(
                    &norm,
                    param.owner_username.as_deref(),
                    param.enabled,
                    param.remark.as_deref(),
                );
                return match res {
                    Ok((dev, should_kick)) => {
                        if should_kick {
                            let _ = state.kick_device(&norm).await;
                        }
                        ok_json(dev)
                    }
                    Err(e) => err_json("HTTP/1.1 400 Bad Request", 400, e),
                };
            }
            if method == "DELETE" {
                let _ = state.kick_device(&norm).await;
                return match state.auth_store.write().await.delete_device(&norm) {
                    Ok(()) => ok_json(true),
                    Err(e) => err_json("HTTP/1.1 400 Bad Request", 400, e),
                };
            }
        }
    }

    err_json("HTTP/1.1 404 Not Found", 404, "资源不存在")
}

fn url_decode_segment(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex_str, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}
