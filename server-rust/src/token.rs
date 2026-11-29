use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::time::{SystemTime, UNIX_EPOCH};

type HmacSha256 = Hmac<Sha256>;

const TOKEN_TTL_MS: u64 = 10 * 60 * 1000;

pub fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn issue_relay_token(secret: &str, session_id: &str) -> String {
    let expire_ms = now_epoch_ms() + TOKEN_TTL_MS;
    let payload = format!("{session_id}:{expire_ms}");
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC accepts any key size");
    mac.update(payload.as_bytes());
    let sig = hex::encode(mac.finalize().into_bytes());
    format!("{sig}:{expire_ms}")
}

pub fn verify_relay_token(secret: &str, session_id: &str, token: &str) -> bool {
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
    let payload = format!("{session_id}:{expire_ms}");
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC accepts any key size");
    mac.update(payload.as_bytes());
    mac.verify_slice(&sig_bytes).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relay_token_roundtrip() {
        let secret = "test-secret-key";
        let session = "session-12345";
        let token = issue_relay_token(secret, session);
        assert!(verify_relay_token(secret, session, &token));
        assert!(!verify_relay_token(secret, "other-session", &token));
        assert!(!verify_relay_token("wrong-secret", session, &token));
    }
}
