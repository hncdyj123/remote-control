use hmac::{Hmac, Mac};
use rand::RngCore;
use sha2::Sha256;
use std::time::{SystemTime, UNIX_EPOCH};

type HmacSha256 = Hmac<Sha256>;

pub const ACCESS_TOKEN_TTL_MS: u64 = 30 * 24 * 3600 * 1000; // 30 days
pub const RELAY_TOKEN_TTL_MS: u64 = 2 * 60 * 1000; // 2 minutes (single-use)
pub const UDP_PROBE_SKEW_MS: u64 = 120 * 1000; // +-120 seconds

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessClaims {
    pub username: String,
    pub role: String,
    pub token_version: u32,
    pub expire_ms: u64,
}

pub fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn random_hex(bytes_len: usize) -> String {
    let mut buf = vec![0u8; bytes_len];
    rand::thread_rng().fill_bytes(&mut buf);
    hex::encode(buf)
}

pub fn generate_random_password(len: usize) -> String {
    const CHARSET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789@#%!";
    let mut rng = rand::thread_rng();
    let mut raw = vec![0u8; len];
    rng.fill_bytes(&mut raw);
    raw.into_iter()
        .map(|b| CHARSET[(b as usize) % CHARSET.len()] as char)
        .collect()
}

pub fn issue_access_token(
    secret: &str,
    username: &str,
    role: &str,
    token_version: u32,
    ttl_ms: u64,
) -> (String, u64) {
    let expire_ms = now_epoch_ms().saturating_add(ttl_ms);
    let payload = format!("{username}:{role}:{token_version}:{expire_ms}");
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC accepts any key size");
    mac.update(payload.as_bytes());
    let sig = hex::encode(mac.finalize().into_bytes());
    (format!("{payload}:{sig}"), expire_ms)
}

pub fn verify_access_token(secret: &str, token: &str) -> Option<AccessClaims> {
    let parts: Vec<&str> = token.trim().split(':').collect();
    if parts.len() != 5 {
        return None;
    }
    let username = parts[0];
    let role = parts[1];
    let token_version = parts[2].parse::<u32>().ok()?;
    let expire_ms = parts[3].parse::<u64>().ok()?;
    let sig_hex = parts[4];

    if username.is_empty() || now_epoch_ms() > expire_ms {
        return None;
    }
    let sig_bytes = hex::decode(sig_hex).ok()?;
    let payload = format!("{username}:{role}:{token_version}:{expire_ms}");
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC accepts any key size");
    mac.update(payload.as_bytes());
    if mac.verify_slice(&sig_bytes).is_err() {
        return None;
    }
    Some(AccessClaims {
        username: username.to_string(),
        role: role.to_string(),
        token_version,
        expire_ms,
    })
}

pub fn issue_relay_token(secret: &str, session_id: &str, device_id: &str, role: &str) -> String {
    let expire_ms = now_epoch_ms().saturating_add(RELAY_TOKEN_TTL_MS);
    let role_up = role.to_uppercase();
    let payload = format!("{session_id}:{device_id}:{role_up}:{expire_ms}");
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC accepts any key size");
    mac.update(payload.as_bytes());
    let sig = hex::encode(mac.finalize().into_bytes());
    format!("{sig}:{expire_ms}")
}

pub fn verify_relay_token(
    secret: &str,
    session_id: &str,
    device_id: &str,
    role: &str,
    token: &str,
) -> bool {
    let Some((sig_hex, expire_str)) = token.split_once(':') else {
        return false;
    };
    let Ok(expire_ms) = expire_str.parse::<u64>() else {
        return false;
    };
    if now_epoch_ms() > expire_ms {
        return false;
    }
    let Ok(sig_bytes) = hex::decode(sig_hex) else {
        return false;
    };
    let role_up = role.to_uppercase();
    let payload = format!("{session_id}:{device_id}:{role_up}:{expire_ms}");
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC accepts any key size");
    mac.update(payload.as_bytes());
    mac.verify_slice(&sig_bytes).is_ok()
}

pub fn sign_udp_probe(auth_token: &str, device_id: &str, ts_ms: u64) -> String {
    let mut mac =
        HmacSha256::new_from_slice(auth_token.as_bytes()).expect("HMAC accepts any key size");
    mac.update(format!("udp:{device_id}:{ts_ms}").as_bytes());
    let full = hex::encode(mac.finalize().into_bytes());
    full[..32].to_string()
}

pub fn verify_udp_probe(auth_token: &str, device_id: &str, ts_ms: u64, sig_hex: &str) -> bool {
    if auth_token.is_empty() || sig_hex.len() != 32 {
        return false;
    }
    let now = now_epoch_ms();
    if now.abs_diff(ts_ms) > UDP_PROBE_SKEW_MS {
        return false;
    }
    let expected = sign_udp_probe(auth_token, device_id, ts_ms);
    constant_time_eq(expected.as_bytes(), sig_hex.as_bytes())
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn access_relay_and_udp_tokens_roundtrip() {
        let secret = "super-secret-key-2026";
        let (tok, _exp) = issue_access_token(secret, "alice", "user", 3, 60_000);
        let claims = verify_access_token(secret, &tok).unwrap();
        assert_eq!(claims.username, "alice");
        assert_eq!(claims.role, "user");
        assert_eq!(claims.token_version, 3);
        assert!(verify_access_token("wrong-secret", &tok).is_none());

        let rtok = issue_relay_token(secret, "sess-1", "480218161", "CONTROLLER");
        assert!(verify_relay_token(
            secret,
            "sess-1",
            "480218161",
            "CONTROLLER",
            &rtok
        ));
        assert!(!verify_relay_token(
            secret,
            "sess-1",
            "308953955",
            "CONTROLLER",
            &rtok
        ));
        assert!(!verify_relay_token(
            secret,
            "sess-1",
            "480218161",
            "CONTROLLED",
            &rtok
        ));

        let ts = now_epoch_ms();
        let sig = sign_udp_probe(&tok, "480218161", ts);
        assert!(verify_udp_probe(&tok, "480218161", ts, &sig));
        assert!(!verify_udp_probe(&tok, "308953955", ts, &sig));
    }
}
