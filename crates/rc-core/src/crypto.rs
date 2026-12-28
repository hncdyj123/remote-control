use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use rand::rngs::OsRng;
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicU64, Ordering};
use x25519_dalek::{PublicKey, StaticSecret};

use crate::config::AppConfig;

pub struct KeyExchangePair {
    secret: StaticSecret,
    pub public_hex: String,
}

impl KeyExchangePair {
    pub fn generate() -> Self {
        let secret = StaticSecret::random_from_rng(OsRng);
        let public = PublicKey::from(&secret);
        Self {
            secret,
            public_hex: hex::encode(public.as_bytes()),
        }
    }

    pub fn derive_cipher(self, peer_public_hex: &str, session_id: &str) -> Result<SessionCipher, String> {
        let raw = hex::decode(peer_public_hex).map_err(|_| "对端公钥格式无效".to_string())?;
        if raw.len() != 32 {
            return Err("对端公钥长度无效".to_string());
        }
        let mut arr = [0u8; 32];
        arr.copy_from_slice(&raw);
        let peer_pub = PublicKey::from(arr);
        let shared = self.secret.diffie_hellman(&peer_pub);

        let mut hasher = Sha256::new();
        hasher.update(b"rc-e2ee-v1:");
        hasher.update(shared.as_bytes());
        hasher.update(b":");
        hasher.update(session_id.as_bytes());
        let key_bytes = hasher.finalize();

        Ok(SessionCipher::from_key_bytes(&key_bytes))
    }
}

pub struct SessionCipher {
    aead: ChaCha20Poly1305,
    tx_seq: AtomicU64,
}

impl SessionCipher {
    pub fn from_key_bytes(key_bytes: &[u8]) -> Self {
        let key = Key::from_slice(&key_bytes[..32]);
        Self {
            aead: ChaCha20Poly1305::new(key),
            tx_seq: AtomicU64::new(1),
        }
    }

    pub fn encrypt(&self, direction_tag: u8, plaintext: &[u8]) -> Result<Vec<u8>, String> {
        let seq = self.tx_seq.fetch_add(1, Ordering::Relaxed);
        let mut nonce_bytes = [0u8; 12];
        nonce_bytes[0] = direction_tag;
        nonce_bytes[4..12].copy_from_slice(&seq.to_be_bytes());
        let nonce = Nonce::from_slice(&nonce_bytes);

        let ciphertext = self
            .aead
            .encrypt(nonce, plaintext)
            .map_err(|_| "帧加密失败".to_string())?;

        let mut out = Vec::with_capacity(9 + ciphertext.len());
        out.push(direction_tag);
        out.extend_from_slice(&seq.to_be_bytes());
        out.extend_from_slice(&ciphertext);
        Ok(out)
    }

    pub fn decrypt(&self, packet: &[u8]) -> Result<Vec<u8>, String> {
        if packet.len() < 25 {
            return Err("密文长度不足".to_string());
        }
        let direction_tag = packet[0];
        let mut nonce_bytes = [0u8; 12];
        nonce_bytes[0] = direction_tag;
        nonce_bytes[4..12].copy_from_slice(&packet[1..9]);
        let nonce = Nonce::from_slice(&nonce_bytes);

        self.aead
            .decrypt(nonce, &packet[9..])
            .map_err(|_| "密文校验或解密失败".to_string())
    }
}

pub fn build_auth_proof(session_id: &str, target_device_id: &str, raw_code: &str) -> String {
    let secret = AppConfig::compute_password_secret(raw_code);
    build_auth_proof_from_secret(session_id, target_device_id, &secret)
}

pub fn build_auth_proof_from_secret(session_id: &str, target_device_id: &str, pass_secret: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(session_id.as_bytes());
    hasher.update(b":");
    hasher.update(target_device_id.as_bytes());
    hasher.update(b":");
    hasher.update(pass_secret.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn verify_incoming_auth(
    cfg: &AppConfig,
    session_id: &str,
    auth_proof: &str,
) -> Option<&'static str> {
    let one_time_upper = cfg.one_time_code.to_ascii_uppercase();
    let one_time_secret = AppConfig::compute_password_secret(&one_time_upper);
    let expected_one_time = build_auth_proof_from_secret(session_id, &cfg.device_id, &one_time_secret);
    if expected_one_time.eq_ignore_ascii_case(auth_proof) {
        return Some("ONE_TIME");
    }
    // 兼容主控端输入全小写短期验证码（如 a7k3m9 匹配 A7K3M9）
    let one_time_lower = cfg.one_time_code.to_ascii_lowercase();
    if one_time_lower != one_time_upper {
        let lower_secret = AppConfig::compute_password_secret(&one_time_lower);
        let expected_lower =
            build_auth_proof_from_secret(session_id, &cfg.device_id, &lower_secret);
        if expected_lower.eq_ignore_ascii_case(auth_proof) {
            return Some("ONE_TIME");
        }
    }
    if cfg.has_permanent_code() {
        let expected_perm =
            build_auth_proof_from_secret(session_id, &cfg.device_id, &cfg.permanent_code_hash);
        if expected_perm.eq_ignore_ascii_case(auth_proof) {
            return Some("PERMANENT");
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn e2ee_and_auth_codes_work() {
        let session_id = "sess-e2ee-test";
        let kx_a = KeyExchangePair::generate();
        let kx_b = KeyExchangePair::generate();
        let pub_a = kx_a.public_hex.clone();
        let pub_b = kx_b.public_hex.clone();

        let cipher_a = kx_a.derive_cipher(&pub_b, session_id).unwrap();
        let cipher_b = kx_b.derive_cipher(&pub_a, session_id).unwrap();

        let msg = b"remote-desktop-encrypted-frame";
        let enc = cipher_a.encrypt(1, msg).unwrap();
        let dec = cipher_b.decrypt(&enc).unwrap();
        assert_eq!(dec, msg);

        let mut cfg = AppConfig::default();
        cfg.device_id = "123456789".to_string();
        assert!(AppConfig::is_valid_one_time_code_format(&cfg.one_time_code));
        for _ in 0..200 {
            let code = AppConfig::generate_one_time_code();
            assert!(AppConfig::is_valid_one_time_code_format(&code));
            for forbidden in ['B', 'I', 'L', 'O', 'S', 'Z'] {
                assert!(!code.contains(forbidden), "unexpected confusing char in {code}");
            }
        }

        cfg.one_time_code = "A7K3M9".to_string();
        assert!(AppConfig::validate_permanent_code("Rc@2026#Admin!").is_ok());
        assert!(AppConfig::validate_permanent_code("12345").is_err());
        assert!(AppConfig::validate_permanent_code("bad pass").is_err());
        cfg.set_permanent_code_v2("Rc@2026#Admin!");

        let otp_proof_upper = build_auth_proof(session_id, "123456789", "A7K3M9");
        assert_eq!(
            verify_incoming_auth(&cfg, session_id, &otp_proof_upper),
            Some("ONE_TIME")
        );
        let otp_proof_lower = build_auth_proof(session_id, "123456789", "a7k3m9");
        assert_eq!(
            verify_incoming_auth(&cfg, session_id, &otp_proof_lower),
            Some("ONE_TIME")
        );

        let perm_proof = build_auth_proof(session_id, "123456789", "Rc@2026#Admin!");
        assert_eq!(
            verify_incoming_auth(&cfg, session_id, &perm_proof),
            Some("PERMANENT")
        );

        let bad_proof = build_auth_proof(session_id, "123456789", "rc@2026#admin!");
        assert_eq!(verify_incoming_auth(&cfg, session_id, &bad_proof), None);

        let old_otp = cfg.one_time_code.clone();
        cfg.rotate_one_time_code();
        assert_ne!(cfg.one_time_code, old_otp);
        assert!(AppConfig::is_valid_one_time_code_format(&cfg.one_time_code));
        assert_eq!(
            verify_incoming_auth(&cfg, session_id, &otp_proof_upper),
            None
        );
    }

    #[test]
    fn web_client_e2ee_vector_interop() {
        let key = hex::decode("0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f20")
            .unwrap();
        let cipher = SessionCipher::from_key_bytes(&key);
        let packet = cipher.encrypt(1, b"hello-web-e2ee").unwrap();
        assert_eq!(
            hex::encode(&packet),
            "0100000000000000010cdebfc0136d8ceff5be219eba6d1e048241c3581497d815fcf1f250a50d"
        );
        assert_eq!(
            build_auth_proof("sess-1", "123456789", "A7K3M9"),
            "1949fb6fe1c3f6e30eb6c2639380492e0e61feca1b5747b8fd49d3dc1d0111a7"
        );
    }
}
