use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::token::{constant_time_eq, generate_random_password, now_epoch_ms, random_hex};

const PASSWORD_HASH_ROUNDS: u32 = 10_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserRecord {
    pub username: String,
    /// "admin" | "user"
    pub role: String,
    pub password_salt: String,
    pub password_hash: String,
    pub enabled: bool,
    pub token_version: u32,
    #[serde(default)]
    pub remark: String,
    pub created_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceRecord {
    pub device_id: String,
    pub owner_username: String,
    pub device_name: String,
    #[serde(default)]
    pub os_name: String,
    pub enabled: bool,
    #[serde(default)]
    pub remark: String,
    pub last_online_at_ms: u64,
    #[serde(default)]
    pub last_public_ip: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedStore {
    pub auth_secret: String,
    pub relay_secret: String,
    pub users: HashMap<String, UserRecord>,
    pub devices: HashMap<String, DeviceRecord>,
}

pub struct AuthStore {
    path: PathBuf,
    pub data: PersistedStore,
}

pub fn hash_password(salt: &str, raw_password: &str) -> String {
    let mut digest = Sha256::digest(format!("rc-pwd-v1:{salt}:{raw_password}").as_bytes());
    for _ in 1..PASSWORD_HASH_ROUNDS {
        let mut h = Sha256::new();
        h.update(digest);
        h.update(salt.as_bytes());
        digest = h.finalize();
    }
    hex::encode(digest)
}

pub fn verify_password(user: &UserRecord, raw_password: &str) -> bool {
    let computed = hash_password(&user.password_salt, raw_password);
    constant_time_eq(computed.as_bytes(), user.password_hash.as_bytes())
}

pub fn is_valid_username(name: &str) -> bool {
    let len = name.len();
    (2..=32).contains(&len)
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.')
}

impl AuthStore {
    pub fn load_or_init(
        data_dir: &Path,
        cli_auth_secret: Option<&str>,
        cli_relay_secret: Option<&str>,
        cli_admin_password: Option<&str>,
    ) -> Result<(Self, Option<String>), String> {
        fs::create_dir_all(data_dir)
            .map_err(|e| format!("无法创建数据目录 {}: {e}", data_dir.display()))?;
        let path = data_dir.join("store.json");

        let mut data = if let Ok(raw) = fs::read_to_string(&path) {
            serde_json::from_str::<PersistedStore>(&raw)
                .map_err(|e| format!("解析 {} 失败: {e}", path.display()))?
        } else {
            PersistedStore {
                auth_secret: random_hex(32),
                relay_secret: random_hex(32),
                users: HashMap::new(),
                devices: HashMap::new(),
            }
        };

        let mut dirty = !path.exists();

        if let Some(s) = cli_auth_secret.filter(|s| !s.trim().is_empty()) {
            data.auth_secret = s.trim().to_string();
        } else if data.auth_secret.trim().len() < 16 {
            data.auth_secret = random_hex(32);
            dirty = true;
        }

        if let Some(s) = cli_relay_secret.filter(|s| !s.trim().is_empty()) {
            data.relay_secret = s.trim().to_string();
        } else if data.relay_secret.trim().len() < 16 {
            data.relay_secret = random_hex(32);
            dirty = true;
        }

        let mut generated_admin_pwd: Option<String> = None;
        if !data.users.contains_key("admin") {
            let init_pwd = match cli_admin_password.filter(|s| !s.trim().is_empty()) {
                Some(p) => p.trim().to_string(),
                None => {
                    let p = generate_random_password(12);
                    generated_admin_pwd = Some(p.clone());
                    p
                }
            };
            let salt = random_hex(16);
            let hash = hash_password(&salt, &init_pwd);
            data.users.insert(
                "admin".to_string(),
                UserRecord {
                    username: "admin".to_string(),
                    role: "admin".to_string(),
                    password_salt: salt,
                    password_hash: hash,
                    enabled: true,
                    token_version: 1,
                    remark: "系统默认超级管理员".to_string(),
                    created_at_ms: now_epoch_ms(),
                },
            );
            dirty = true;
        }

        let store = Self { path, data };
        if dirty {
            store.save()?;
        }
        Ok((store, generated_admin_pwd))
    }

    pub fn save(&self) -> Result<(), String> {
        let json = serde_json::to_string_pretty(&self.data)
            .map_err(|e| format!("序列化 store 失败: {e}"))?;
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, &json).map_err(|e| format!("写入临时文件失败: {e}"))?;
        if fs::rename(&tmp, &self.path).is_err() {
            fs::write(&self.path, &json).map_err(|e| format!("写入 store 失败: {e}"))?;
            let _ = fs::remove_file(&tmp);
        }
        Ok(())
    }

    pub fn create_user(
        &mut self,
        username: &str,
        password: &str,
        role: &str,
        remark: &str,
    ) -> Result<UserRecord, String> {
        let uname = username.trim();
        if !is_valid_username(uname) {
            return Err("用户名需为 2~32 位字母/数字/下划线/点/短横线".to_string());
        }
        if password.len() < 6 || password.len() > 64 {
            return Err("密码长度需为 6~64 位".to_string());
        }
        if self.data.users.contains_key(uname) {
            return Err(format!("用户 {uname} 已存在"));
        }
        let norm_role = if role == "admin" { "admin" } else { "user" };
        let salt = random_hex(16);
        let hash = hash_password(&salt, password);
        let rec = UserRecord {
            username: uname.to_string(),
            role: norm_role.to_string(),
            password_salt: salt,
            password_hash: hash,
            enabled: true,
            token_version: 1,
            remark: remark.trim().to_string(),
            created_at_ms: now_epoch_ms(),
        };
        self.data.users.insert(uname.to_string(), rec.clone());
        self.save()?;
        Ok(rec)
    }

    /// Updates a user; returns `(updated_record, should_kick_connections)`.
    pub fn update_user(
        &mut self,
        username: &str,
        new_password: Option<&str>,
        enabled: Option<bool>,
        remark: Option<&str>,
    ) -> Result<(UserRecord, bool), String> {
        let Some(u) = self.data.users.get_mut(username) else {
            return Err(format!("用户 {username} 不存在"));
        };
        let mut revoke = false;
        if let Some(pwd) = new_password {
            if !pwd.is_empty() {
                if pwd.len() < 6 || pwd.len() > 64 {
                    return Err("密码长度需为 6~64 位".to_string());
                }
                let salt = random_hex(16);
                u.password_hash = hash_password(&salt, pwd);
                u.password_salt = salt;
                u.token_version = u.token_version.saturating_add(1);
                revoke = true;
            }
        }
        if let Some(en) = enabled {
            if username == "admin" && !en {
                return Err("不能禁用默认超级管理员 admin".to_string());
            }
            if u.enabled != en {
                u.enabled = en;
                if !en {
                    u.token_version = u.token_version.saturating_add(1);
                    revoke = true;
                }
            }
        }
        if let Some(rm) = remark {
            u.remark = rm.trim().to_string();
        }
        let cloned = u.clone();
        self.save()?;
        Ok((cloned, revoke))
    }

    pub fn delete_user(&mut self, username: &str) -> Result<(), String> {
        if username == "admin" {
            return Err("不能删除默认超级管理员 admin".to_string());
        }
        if self.data.users.remove(username).is_none() {
            return Err(format!("用户 {username} 不存在"));
        }
        self.save()?;
        Ok(())
    }

    /// Upserts device on REGISTER; rejects if disabled or owned by a different non-admin user.
    pub fn authorize_and_touch_device(
        &mut self,
        device_id: &str,
        username: &str,
        role: &str,
        device_name: &str,
        os_name: &str,
        public_ip: &str,
    ) -> Result<(), String> {
        let now = now_epoch_ms();
        if let Some(dev) = self.data.devices.get_mut(device_id) {
            if !dev.enabled {
                return Err("该设备已被管理员禁用".to_string());
            }
            if !dev.owner_username.is_empty()
                && dev.owner_username != username
                && role != "admin"
            {
                return Err(format!(
                    "识别码 {device_id} 已归属用户 {}，禁止跨账号抢注",
                    dev.owner_username
                ));
            }
            dev.device_name = device_name.to_string();
            if !os_name.is_empty() {
                dev.os_name = os_name.to_string();
            }
            dev.last_online_at_ms = now;
            dev.last_public_ip = public_ip.to_string();
        } else {
            self.data.devices.insert(
                device_id.to_string(),
                DeviceRecord {
                    device_id: device_id.to_string(),
                    owner_username: username.to_string(),
                    device_name: device_name.to_string(),
                    os_name: os_name.to_string(),
                    enabled: true,
                    remark: String::new(),
                    last_online_at_ms: now,
                    last_public_ip: public_ip.to_string(),
                },
            );
        }
        let _ = self.save();
        Ok(())
    }

    pub fn update_device(
        &mut self,
        device_id: &str,
        owner_username: Option<&str>,
        enabled: Option<bool>,
        remark: Option<&str>,
    ) -> Result<(DeviceRecord, bool), String> {
        let Some(dev) = self.data.devices.get_mut(device_id) else {
            return Err(format!("设备 {device_id} 不存在"));
        };
        let mut should_kick = false;
        if let Some(owner) = owner_username {
            let trimmed = owner.trim();
            if !trimmed.is_empty() {
                dev.owner_username = trimmed.to_string();
            }
        }
        if let Some(en) = enabled {
            if dev.enabled != en {
                dev.enabled = en;
                if !en {
                    should_kick = true;
                }
            }
        }
        if let Some(rm) = remark {
            dev.remark = rm.trim().to_string();
        }
        let cloned = dev.clone();
        self.save()?;
        Ok((cloned, should_kick))
    }

    pub fn delete_device(&mut self, device_id: &str) -> Result<(), String> {
        if self.data.devices.remove(device_id).is_none() {
            return Err(format!("设备 {device_id} 不存在"));
        }
        self.save()?;
        Ok(())
    }
}

/// Built-in Fail2Ban / anti-scan guard per IP address.
#[derive(Default)]
pub struct IpGuard {
    failures: HashMap<IpAddr, (u32, Instant)>,
    banned_until: HashMap<IpAddr, Instant>,
    login_failures: HashMap<IpAddr, (u32, Instant)>,
    login_locked_until: HashMap<IpAddr, Instant>,
}

impl IpGuard {
    pub fn is_banned(&self, ip: IpAddr) -> bool {
        self.banned_until
            .get(&ip)
            .map(|until| Instant::now() < *until)
            .unwrap_or(false)
    }

    pub fn record_failure(&mut self, ip: IpAddr) {
        if ip.is_loopback() {
            return;
        }
        let now = Instant::now();
        let entry = self.failures.entry(ip).or_insert((0, now));
        if now.duration_since(entry.1) > Duration::from_secs(60) {
            *entry = (1, now);
        } else {
            entry.0 += 1;
        }
        if entry.0 >= 10 {
            self.banned_until
                .insert(ip, now + Duration::from_secs(15 * 60));
            self.failures.remove(&ip);
        }
    }

    pub fn is_login_locked(&self, ip: IpAddr) -> bool {
        self.login_locked_until
            .get(&ip)
            .map(|until| Instant::now() < *until)
            .unwrap_or(false)
    }

    pub fn record_login_failure(&mut self, ip: IpAddr) {
        if ip.is_loopback() {
            return;
        }
        let now = Instant::now();
        let entry = self.login_failures.entry(ip).or_insert((0, now));
        if now.duration_since(entry.1) > Duration::from_secs(300) {
            *entry = (1, now);
        } else {
            entry.0 += 1;
        }
        if entry.0 >= 5 {
            self.login_locked_until
                .insert(ip, now + Duration::from_secs(300));
            self.login_failures.remove(&ip);
        }
    }

    pub fn clear_login_failure(&mut self, ip: IpAddr) {
        self.login_failures.remove(&ip);
        self.login_locked_until.remove(&ip);
    }

    pub fn banned_count(&self) -> usize {
        let now = Instant::now();
        self.banned_until.values().filter(|u| now < **u).count()
    }

    pub fn cleanup(&mut self) {
        let now = Instant::now();
        self.banned_until.retain(|_, u| now < *u);
        self.login_locked_until.retain(|_, u| now < *u);
        self.failures
            .retain(|_, (_, ts)| now.duration_since(*ts) < Duration::from_secs(120));
        self.login_failures
            .retain(|_, (_, ts)| now.duration_since(*ts) < Duration::from_secs(600));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_store_user_and_device_lifecycle() {
        let dir = std::env::temp_dir().join(format!("rc-auth-store-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let (mut store, gen_pwd) =
            AuthStore::load_or_init(&dir, None, None, Some("Admin@2026")).unwrap();
        assert!(gen_pwd.is_none());
        let admin = store.data.users.get("admin").unwrap();
        assert!(verify_password(admin, "Admin@2026"));
        assert!(!verify_password(admin, "wrong"));

        store
            .create_user("alice", "Alice#123", "user", "测试账号")
            .unwrap();
        assert!(store.create_user("alice", "Alice#123", "user", "").is_err());

        store
            .authorize_and_touch_device("480218161", "alice", "user", "PC-A", "Win10", "1.2.3.4")
            .unwrap();
        // Another normal user cannot hijack alice's deviceId
        assert!(store
            .authorize_and_touch_device("480218161", "bob", "user", "PC-B", "Win10", "5.6.7.8")
            .is_err());

        // Disable device -> rejected
        let (_dev, should_kick) = store
            .update_device("480218161", None, Some(false), Some("已停用"))
            .unwrap();
        assert!(should_kick);
        assert!(store
            .authorize_and_touch_device("480218161", "alice", "user", "PC-A", "Win10", "1.2.3.4")
            .is_err());

        // Change password bumps token_version
        let (updated, revoke) = store
            .update_user("alice", Some("NewPass#456"), None, None)
            .unwrap();
        assert!(revoke);
        assert_eq!(updated.token_version, 2);

        let _ = fs::remove_dir_all(&dir);
    }
}
