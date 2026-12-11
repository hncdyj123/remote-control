use chrono::Local;
use directories::ProjectDirs;
use rand::Rng;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedDevice {
    pub device_id: String,
    pub alias: String,
    pub remark: String,
    #[serde(default)]
    pub saved_code: String,
    #[serde(default)]
    pub last_connected_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImageQualityPreset {
    Smooth,
    Balanced,
    High,
    Ultra4K,
    Original8K,
}

impl ImageQualityPreset {
    pub fn all() -> [Self; 5] {
        [
            Self::Smooth,
            Self::Balanced,
            Self::High,
            Self::Ultra4K,
            Self::Original8K,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Smooth => "流畅 (720P)",
            Self::Balanced => "均衡 (1080P)",
            Self::High => "2K 超清",
            Self::Ultra4K => "4K 极清",
            Self::Original8K => "8K 原画",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Smooth => "720P",
            Self::Balanced => "1080P",
            Self::High => "2K",
            Self::Ultra4K => "4K",
            Self::Original8K => "8K",
        }
    }

    pub fn max_width(self) -> u32 {
        match self {
            Self::Smooth => 1280,
            Self::Balanced => 1920,
            Self::High => 2560,
            Self::Ultra4K => 3840,
            Self::Original8K => 7680,
        }
    }

    pub fn jpeg_quality(self) -> u8 {
        match self {
            Self::Smooth => 52,
            Self::Balanced => 68,
            Self::High => 80,
            Self::Ultra4K => 84,
            Self::Original8K => 88,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeMode {
    Light,
    Dark,
}

impl Default for ThemeMode {
    fn default() -> Self {
        Self::Light
    }
}

impl ThemeMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Light => "明亮主题",
            Self::Dark => "暗黑主题",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CloseBehavior {
    MinimizeToTray,
    ExitApp,
}

impl Default for CloseBehavior {
    fn default() -> Self {
        Self::MinimizeToTray
    }
}

impl CloseBehavior {
    pub fn label(self) -> &'static str {
        match self {
            Self::MinimizeToTray => "最小化到托盘",
            Self::ExitApp => "关闭程序",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    pub device_id: String,
    pub device_name: String,
    pub remark: String,
    pub one_time_code: String,
    pub permanent_code_salt: String,
    pub permanent_code_hash: String,
    pub auto_start: bool,
    #[serde(default)]
    pub theme_mode: ThemeMode,
    #[serde(default)]
    pub close_behavior: CloseBehavior,
    #[serde(default = "default_true")]
    pub start_minimized_on_autostart: bool,
    pub local_input_priority: bool,
    pub local_priority_hold_ms: u64,
    #[serde(default = "default_true")]
    pub lock_screen_on_disconnect: bool,
    pub server_host: String,
    #[serde(default = "default_http_port")]
    pub http_port: u16,
    pub signal_port: u16,
    pub relay_port: u16,
    #[serde(default)]
    pub auth_username: String,
    #[serde(default)]
    pub auth_token: String,
    #[serde(default)]
    pub auth_token_expires_at: u64,
    #[serde(default)]
    pub account_device_ids: BTreeMap<String, String>,
    #[serde(default)]
    pub allow_same_owner_direct_connect: bool,
    pub p2p_timeout_ms: u64,
    pub force_relay: bool,
    pub quality_preset: ImageQualityPreset,
    #[serde(default)]
    pub saved_devices: Vec<SavedDevice>,
}

fn default_true() -> bool {
    true
}

fn default_http_port() -> u16 {
    21115
}

impl AppConfig {
    pub fn generate_device_id() -> String {
        let mut rng = rand::thread_rng();
        let first = rng.gen_range(1..=9);
        let mut out = first.to_string();
        for _ in 0..8 {
            out.push_str(&rng.gen_range(0..=9).to_string());
        }
        out
    }

    /// 短期（单次）验证码字符集：数字 + 大写字母（剔除易与数字混淆的 B/I/L/O/S/Z）
    const ONE_TIME_DIGITS: &'static [u8] = b"0123456789";
    const ONE_TIME_LETTERS: &'static [u8] = b"ACDEFGHJKMNPQRTUVWXY";
    const ONE_TIME_CHARSET: &'static [u8] = b"0123456789ACDEFGHJKMNPQRTUVWXY";

    pub fn generate_one_time_code() -> String {
        let mut rng = rand::thread_rng();
        let mut chars = [0u8; 6];
        // 至少包含 1 个数字和 1 个非易混淆字母，确保每次都是数字+字母组合
        chars[0] = Self::ONE_TIME_DIGITS[rng.gen_range(0..Self::ONE_TIME_DIGITS.len())];
        chars[1] = Self::ONE_TIME_LETTERS[rng.gen_range(0..Self::ONE_TIME_LETTERS.len())];
        for slot in &mut chars[2..] {
            *slot = Self::ONE_TIME_CHARSET[rng.gen_range(0..Self::ONE_TIME_CHARSET.len())];
        }
        // Fisher-Yates 洗牌打乱位置
        for i in (1..chars.len()).rev() {
            let j = rng.gen_range(0..=i);
            chars.swap(i, j);
        }
        String::from_utf8(chars.to_vec()).unwrap_or_else(|_| "A7K3M9".to_string())
    }

    pub fn is_valid_one_time_code_format(code: &str) -> bool {
        if code.len() != 6 {
            return false;
        }
        let mut has_digit = false;
        let mut has_letter = false;
        for b in code.bytes() {
            if Self::ONE_TIME_DIGITS.contains(&b) {
                has_digit = true;
            } else if Self::ONE_TIME_LETTERS.contains(&b) {
                has_letter = true;
            } else {
                return false;
            }
        }
        has_digit && has_letter
    }

    /// 校验长期验证码：允许 6~32 位 ASCII 字母、数字及常见特殊符号组合，禁止空白与非 ASCII 字符。
    pub fn validate_permanent_code(raw_code: &str) -> Result<(), String> {
        let len = raw_code.chars().count();
        if !(6..=32).contains(&len) {
            return Err("长期验证码长度需为 6~32 位".to_string());
        }
        if !raw_code.chars().all(|c| c.is_ascii_graphic()) {
            return Err("长期验证码仅允许英文字母、数字及英文特殊符号（不支持空格或中文）".to_string());
        }
        Ok(())
    }

    /// 返回长期验证码复杂度等级描述，用于 UI 实时反馈。
    pub fn permanent_code_strength_label(raw_code: &str) -> (&'static str, u8) {
        let has_letter = raw_code.chars().any(|c| c.is_ascii_alphabetic());
        let has_digit = raw_code.chars().any(|c| c.is_ascii_digit());
        let has_symbol = raw_code
            .chars()
            .any(|c| c.is_ascii_graphic() && !c.is_ascii_alphanumeric());
        let kinds = (has_letter as u8) + (has_digit as u8) + (has_symbol as u8);
        if raw_code.len() >= 8 && kinds == 3 {
            ("强（字母+数字+特殊符号）", 3)
        } else if raw_code.len() >= 6 && kinds >= 2 {
            ("中（建议加入特殊符号增强安全性）", 2)
        } else {
            ("弱（建议使用字母+数字+特殊符号组合）", 1)
        }
    }

    pub fn format_device_id(raw: &str) -> String {
        let digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
        if digits.len() == 9 {
            format!("{} {} {}", &digits[0..3], &digits[3..6], &digits[6..9])
        } else {
            digits
        }
    }

    pub fn normalize_device_id(raw: &str) -> String {
        raw.chars().filter(|c| c.is_ascii_digit()).collect()
    }

    pub fn has_permanent_code(&self) -> bool {
        !self.permanent_code_hash.is_empty() && !self.permanent_code_salt.is_empty()
    }

    pub fn compute_password_secret(raw_code: &str) -> String {
        let mut hasher = Sha256::new();
        hasher.update(b"rc-pass-v1:");
        hasher.update(raw_code.trim().as_bytes());
        hex::encode(hasher.finalize())
    }

    pub fn set_permanent_code_v2(&mut self, raw_code: &str) {
        let trimmed = raw_code.trim();
        if trimmed.is_empty() {
            self.permanent_code_salt.clear();
            self.permanent_code_hash.clear();
            return;
        }
        self.permanent_code_salt = "v2".to_string();
        self.permanent_code_hash = Self::compute_password_secret(trimmed);
    }

    pub fn rotate_one_time_code(&mut self) {
        let old = self.one_time_code.clone();
        loop {
            let next = Self::generate_one_time_code();
            if next != old {
                self.one_time_code = next;
                break;
            }
        }
    }

    pub fn upsert_saved_device(
        &mut self,
        device_id: &str,
        alias: &str,
        remark: &str,
        saved_code: Option<&str>,
    ) {
        let norm = Self::normalize_device_id(device_id);
        if norm.is_empty() || norm == self.device_id {
            return;
        }
        let now_str = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        if let Some(existing) = self.saved_devices.iter_mut().find(|d| d.device_id == norm) {
            if !alias.trim().is_empty() {
                existing.alias = alias.trim().to_string();
            }
            if !remark.trim().is_empty() {
                existing.remark = remark.trim().to_string();
            }
            if let Some(code) = saved_code {
                existing.saved_code = code.to_string();
            }
            existing.last_connected_at = now_str;
        } else {
            self.saved_devices.push(SavedDevice {
                device_id: norm.clone(),
                alias: if alias.trim().is_empty() {
                    format!("设备 {}", Self::format_device_id(&norm))
                } else {
                    alias.trim().to_string()
                },
                remark: remark.trim().to_string(),
                saved_code: saved_code.unwrap_or("").to_string(),
                last_connected_at: now_str,
            });
        }
    }

    fn account_id_keys(server_host: &str, username: &str) -> (String, String) {
        let user_norm = username.trim().to_ascii_lowercase();
        let host_norm = server_host.trim().to_ascii_lowercase();
        let scoped = if host_norm.is_empty() {
            user_norm.clone()
        } else {
            format!("{host_norm}::{user_norm}")
        };
        (scoped, user_norm)
    }

    fn is_valid_device_id(id: &str) -> bool {
        let norm = Self::normalize_device_id(id);
        norm.len() == 9 && norm.chars().all(|c| c.is_ascii_digit())
    }

    /// Resolves the 9-digit `device_id` on this machine for `(server_host, username)`:
    /// - Reuses the exact same `device_id` whenever the same account logs back in on this machine.
    /// - Allocates and remembers an independent `device_id` when a different account logs in.
    /// Returns `true` if `self.device_id` changed to a different value.
    pub fn resolve_device_id_for_account(&mut self, server_host: &str, username: &str) -> bool {
        let new_user = username.trim();
        if new_user.is_empty() {
            return false;
        }
        let old_id = Self::normalize_device_id(&self.device_id);

        // Migrate/preserve any existing single-account device_id mapping
        let prev_user = self.auth_username.trim();
        if !prev_user.is_empty() && Self::is_valid_device_id(&old_id) {
            let (prev_scoped, prev_bare) = Self::account_id_keys(&self.server_host, prev_user);
            self.account_device_ids
                .entry(prev_scoped)
                .or_insert_with(|| old_id.clone());
            self.account_device_ids
                .entry(prev_bare)
                .or_insert_with(|| old_id.clone());
        }

        let (new_scoped, new_bare) = Self::account_id_keys(server_host, new_user);

        // 1. Existing mapping for (server_host, username) or username on this machine
        let known_id = self
            .account_device_ids
            .get(&new_scoped)
            .filter(|id| Self::is_valid_device_id(id))
            .cloned()
            .or_else(|| {
                self.account_device_ids
                    .get(&new_bare)
                    .filter(|id| Self::is_valid_device_id(id))
                    .cloned()
            });

        let resolved_id = if let Some(id) = known_id {
            Self::normalize_device_id(&id)
        } else if prev_user.is_empty()
            && Self::is_valid_device_id(&old_id)
            && !self.account_device_ids.values().any(|v| v == &old_id)
        {
            // First login on a fresh installation: bind initial local device_id to this account
            old_id.clone()
        } else {
            // Different account on the same machine: generate a distinct 9-digit device_id
            let mut candidate = Self::generate_device_id();
            while candidate == old_id || self.account_device_ids.values().any(|v| v == &candidate) {
                candidate = Self::generate_device_id();
            }
            candidate
        };

        self.account_device_ids
            .insert(new_scoped, resolved_id.clone());
        self.account_device_ids
            .insert(new_bare, resolved_id.clone());
        self.device_id = resolved_id.clone();
        resolved_id != old_id
    }

    /// Forces a brand-new 9-digit `device_id` for `(server_host, username)` and updates the saved mapping
    /// (used when the server rejects a device_id due to an external ownership conflict).
    pub fn rotate_device_id_for_account(&mut self, server_host: &str, username: &str) -> String {
        let old_id = Self::normalize_device_id(&self.device_id);
        let mut candidate = Self::generate_device_id();
        while candidate == old_id || self.account_device_ids.values().any(|v| v == &candidate) {
            candidate = Self::generate_device_id();
        }
        let user_trim = username.trim();
        if !user_trim.is_empty() {
            let (scoped, bare) = Self::account_id_keys(server_host, user_trim);
            self.account_device_ids.insert(scoped, candidate.clone());
            self.account_device_ids.insert(bare, candidate.clone());
        }
        self.device_id = candidate.clone();
        candidate
    }
}

impl Default for AppConfig {
    fn default() -> Self {
        let host_name = std::env::var("COMPUTERNAME")
            .or_else(|_| std::env::var("HOSTNAME"))
            .unwrap_or_else(|_| "我的电脑".to_string());
        Self {
            device_id: Self::generate_device_id(),
            device_name: host_name,
            remark: String::new(),
            one_time_code: Self::generate_one_time_code(),
            permanent_code_salt: String::new(),
            permanent_code_hash: String::new(),
            auto_start: false,
            theme_mode: ThemeMode::Light,
            close_behavior: CloseBehavior::MinimizeToTray,
            start_minimized_on_autostart: true,
            local_input_priority: true,
            local_priority_hold_ms: 1500,
            lock_screen_on_disconnect: true,
            server_host: "127.0.0.1".to_string(),
            http_port: 21115,
            signal_port: 21116,
            relay_port: 21117,
            auth_username: String::new(),
            auth_token: String::new(),
            auth_token_expires_at: 0,
            account_device_ids: BTreeMap::new(),
            allow_same_owner_direct_connect: false,
            p2p_timeout_ms: 2800,
            force_relay: false,
            quality_preset: ImageQualityPreset::Balanced,
            saved_devices: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ControlRecord {
    pub id: String,
    /// "OUTGOING" (我控制别人) | "INCOMING" (别人控制我)
    pub direction: String,
    pub peer_device_id: String,
    pub peer_device_name: String,
    /// "P2P 直连" | "中继转发" | "未建连"
    pub transport_mode: String,
    /// "单次验证码" | "长期验证码" | "验证码错误"
    pub auth_type: String,
    pub started_at: String,
    pub ended_at: String,
    pub duration_sec: u64,
    pub result_note: String,
}

pub struct StorageManager {
    base_dir: PathBuf,
}

impl StorageManager {
    pub fn new(custom_dir: Option<PathBuf>) -> Self {
        let base_dir = custom_dir.unwrap_or_else(|| {
            ProjectDirs::from("com", "rc", "RemoteControl")
                .map(|p| p.config_dir().to_path_buf())
                .unwrap_or_else(|| PathBuf::from("./rc-data"))
        });
        let _ = fs::create_dir_all(&base_dir);
        Self { base_dir }
    }

    pub fn config_path(&self) -> PathBuf {
        self.base_dir.join("config.json")
    }

    pub fn history_path(&self) -> PathBuf {
        self.base_dir.join("history.json")
    }

    pub fn load_config(&self) -> AppConfig {
        let path = self.config_path();
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&raw) {
                // 若旧配置中的单次验证码仍是纯数字或含易混淆字符，自动升级为新规则
                if !AppConfig::is_valid_one_time_code_format(&cfg.one_time_code) {
                    cfg.one_time_code = AppConfig::generate_one_time_code();
                    let _ = self.save_config(&cfg);
                }
                return cfg;
            }
        }
        let cfg = AppConfig::default();
        let _ = self.save_config(&cfg);
        cfg
    }

    pub fn save_config(&self, cfg: &AppConfig) -> std::io::Result<()> {
        let json = serde_json::to_string_pretty(cfg)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        fs::write(self.config_path(), json)
    }

    pub fn load_history(&self) -> Vec<ControlRecord> {
        let path = self.history_path();
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(list) = serde_json::from_str::<Vec<ControlRecord>>(&raw) {
                return list;
            }
        }
        Vec::new()
    }

    pub fn append_history(&self, record: ControlRecord) -> Vec<ControlRecord> {
        let mut list = self.load_history();
        list.insert(0, record);
        if list.len() > 300 {
            list.truncate(300);
        }
        if let Ok(json) = serde_json::to_string_pretty(&list) {
            let _ = fs::write(self.history_path(), json);
        }
        list
    }

    pub fn clear_history(&self) {
        let _ = fs::write(self.history_path(), "[]");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn per_account_device_id_reuses_same_account_and_isolates_others() {
        let mut cfg = AppConfig::default();
        cfg.device_id = "111222333".to_string();

        // 1. First account on fresh machine keeps initial device_id
        assert!(!cfg.resolve_device_id_for_account("10.0.0.1", "alice"));
        cfg.auth_username = "alice".to_string();
        assert_eq!(cfg.device_id, "111222333");

        // 2. Re-login same account keeps exact same device_id
        assert!(!cfg.resolve_device_id_for_account("10.0.0.1", "Alice"));
        assert_eq!(cfg.device_id, "111222333");

        // 3. Switch to another account on the same machine -> generates a new distinct ID
        assert!(cfg.resolve_device_id_for_account("10.0.0.1", "bob"));
        cfg.auth_username = "bob".to_string();
        let bob_id = cfg.device_id.clone();
        assert_ne!(bob_id, "111222333");
        assert_eq!(bob_id.len(), 9);

        // 4. Switch back to Alice -> restores Alice's original ID
        assert!(cfg.resolve_device_id_for_account("10.0.0.1", "alice"));
        cfg.auth_username = "alice".to_string();
        assert_eq!(cfg.device_id, "111222333");

        // 5. Switch back to Bob -> restores Bob's ID
        assert!(cfg.resolve_device_id_for_account("10.0.0.1", "bob"));
        assert_eq!(cfg.device_id, bob_id);
    }
}

