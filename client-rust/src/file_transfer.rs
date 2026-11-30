use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

use crate::clipboard_win::sanitize_file_name;
use crate::protocol::{PeerMessage, RemoteFileEntry};

/// Maximum auto-prestage total size for Ctrl+C -> Ctrl+V seamless clipboard file sync (20 MB).
/// Larger files show a one-click pull banner instead of burning bandwidth blindly.
pub const CLIPBOARD_AUTO_PULL_MAX_BYTES: u64 = 20 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferDirection {
    Download,
    Upload,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferStatus {
    Pending,
    Active,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone)]
pub struct TransferProgressItem {
    pub transfer_id: u32,
    pub direction: TransferDirection,
    pub file_name: String,
    pub local_path: PathBuf,
    pub remote_path: String,
    pub total_size: u64,
    pub transferred_bytes: u64,
    pub bytes_per_sec: f64,
    pub status: TransferStatus,
    pub message: String,
    pub is_clipboard_stage: bool,
    pub clipboard_batch_seq: Option<u32>,
}

/// Lists local files/folders, or logical Windows drives when `path` is empty.
/// Supports virtual shortcuts: `""` (drives), `"~desktop"`, `"~downloads"`, `"~documents"`.
pub fn list_directory(raw_path: &str) -> Result<(String, Vec<RemoteFileEntry>), String> {
    let resolved = resolve_virtual_path(raw_path);
    if resolved.is_empty() {
        return Ok((String::new(), list_root_drives()));
    }

    let dir_path = PathBuf::from(&resolved);
    let read_dir = fs::read_dir(&dir_path)
        .map_err(|e| format!("无法读取目录 {}: {e}", dir_path.display()))?;

    let mut entries = Vec::new();
    for item in read_dir.flatten() {
        let name = item.file_name().to_string_lossy().to_string();
        let full = item.path();
        let meta = match item.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        let is_dir = meta.is_dir();
        let size = if is_dir { 0 } else { meta.len() };
        let modified_ms = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        entries.push(RemoteFileEntry {
            name,
            path: full.to_string_lossy().to_string(),
            is_dir,
            size,
            modified_ms,
        });
    }

    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok((dir_path.to_string_lossy().to_string(), entries))
}

pub fn resolve_virtual_path(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_else(|_| "C:\\".to_string());
    let home_path = PathBuf::from(&home);
    match trimmed {
        "~desktop" => home_path.join("Desktop").to_string_lossy().to_string(),
        "~downloads" => home_path.join("Downloads").to_string_lossy().to_string(),
        "~documents" => home_path.join("Documents").to_string_lossy().to_string(),
        "~home" => home,
        _ => trimmed.to_string(),
    }
}

pub fn default_download_dir() -> PathBuf {
    let dl = PathBuf::from(resolve_virtual_path("~downloads"));
    if dl.exists() {
        return dl;
    }
    let desk = PathBuf::from(resolve_virtual_path("~desktop"));
    if desk.exists() {
        return desk;
    }
    std::env::temp_dir()
}

pub fn parent_directory(current: &str) -> String {
    if current.trim().is_empty() {
        return String::new();
    }
    let p = Path::new(current);
    match p.parent() {
        Some(par) if !par.as_os_str().is_empty() => par.to_string_lossy().to_string(),
        _ => String::new(),
    }
}

fn list_root_drives() -> Vec<RemoteFileEntry> {
    let mut out = Vec::new();
    #[cfg(windows)]
    {
        for letter in b'A'..=b'Z' {
            let root = format!("{}:\\", letter as char);
            if Path::new(&root).exists() {
                out.push(RemoteFileEntry {
                    name: format!("本地磁盘 ({}:)", letter as char),
                    path: root,
                    is_dir: true,
                    size: 0,
                    modified_ms: 0,
                });
            }
        }
    }
    #[cfg(not(windows))]
    {
        out.push(RemoteFileEntry {
            name: "/".to_string(),
            path: "/".to_string(),
            is_dir: true,
            size: 0,
            modified_ms: 0,
        });
    }
    out
}

pub fn format_file_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.2} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

/// Active outgoing file stream with sliding-window reliable ARQ (works identically over UDP P2P and TCP Relay).
pub struct OutgoingFileStream {
    pub transfer_id: u32,
    pub direction: TransferDirection,
    pub file_name: String,
    pub local_path: PathBuf,
    pub remote_path: String,
    pub total_size: u64,
    pub is_clipboard_stage: bool,
    pub clipboard_batch_seq: Option<u32>,
    file: File,
    acked_offset: u64,
    sent_offset: u64,
    last_ack_at: Instant,
    started_at: Instant,
    done_sent: bool,
    sha256_hex: Option<String>,
}

impl OutgoingFileStream {
    pub fn open(
        transfer_id: u32,
        direction: TransferDirection,
        local_path: PathBuf,
        remote_path: String,
        resume_offset: u64,
        is_clipboard_stage: bool,
        clipboard_batch_seq: Option<u32>,
    ) -> Result<Self, String> {
        let meta = fs::metadata(&local_path)
            .map_err(|e| format!("无法访问文件 {}: {e}", local_path.display()))?;
        if !meta.is_file() {
            return Err(format!("目标不是普通文件: {}", local_path.display()));
        }
        let total_size = meta.len();
        let file = File::open(&local_path)
            .map_err(|e| format!("无法打开文件 {}: {e}", local_path.display()))?;
        let file_name = local_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file.bin")
            .to_string();
        let start_off = resume_offset.min(total_size);
        Ok(Self {
            transfer_id,
            direction,
            file_name,
            local_path,
            remote_path,
            total_size,
            is_clipboard_stage,
            clipboard_batch_seq,
            file,
            acked_offset: start_off,
            sent_offset: start_off,
            last_ack_at: Instant::now(),
            started_at: Instant::now(),
            done_sent: false,
            sha256_hex: None,
        })
    }

    pub fn on_ack(&mut self, next_offset: u64) {
        let clamped = next_offset.min(self.total_size);
        if clamped > self.acked_offset {
            self.acked_offset = clamped;
            self.last_ack_at = Instant::now();
        } else if clamped < self.sent_offset && self.last_ack_at.elapsed() >= Duration::from_millis(120) {
            // Receiver reported a missing gap -> rewind and retransmit immediately
            self.sent_offset = clamped;
            self.done_sent = false;
            self.last_ack_at = Instant::now();
        }
    }

    fn compute_full_sha256(&mut self) -> String {
        if let Some(cached) = &self.sha256_hex {
            return cached.clone();
        }
        let mut hasher = Sha256::new();
        if self.file.seek(SeekFrom::Start(0)).is_ok() {
            let mut buf = [0u8; 64 * 1024];
            loop {
                match self.file.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => hasher.update(&buf[..n]),
                    Err(_) => break,
                }
            }
        }
        let hex_str = hex::encode(hasher.finalize());
        self.sha256_hex = Some(hex_str.clone());
        hex_str
    }

    /// Pumps up to `max_chunks` messages respecting the reliable ARQ window and QoS budget.
    pub fn pump(
        &mut self,
        chunk_size: usize,
        window_bytes: u64,
        max_chunks: usize,
        retransmit_timeout: Duration,
    ) -> Vec<PeerMessage> {
        let mut out = Vec::new();

        // Retransmit if window stalled on UDP packet loss
        if self.sent_offset > self.acked_offset && self.last_ack_at.elapsed() >= retransmit_timeout {
            self.sent_offset = self.acked_offset;
            self.done_sent = false;
            self.last_ack_at = Instant::now();
        }

        if self.acked_offset >= self.total_size {
            if !self.done_sent || self.last_ack_at.elapsed() >= Duration::from_millis(900) {
                let sha256 = self.compute_full_sha256();
                self.done_sent = true;
                self.last_ack_at = Instant::now();
                out.push(PeerMessage::FileTransferDone {
                    transfer_id: self.transfer_id,
                    sha256,
                    total_size: self.total_size,
                });
            }
            return out;
        }

        let mut sent_this_tick = 0usize;
        while sent_this_tick < max_chunks
            && self.sent_offset < self.total_size
            && self.sent_offset.saturating_sub(self.acked_offset) < window_bytes
        {
            let remain = (self.total_size - self.sent_offset) as usize;
            let to_read = remain.min(chunk_size);
            if self.file.seek(SeekFrom::Start(self.sent_offset)).is_err() {
                break;
            }
            let mut buf = vec![0u8; to_read];
            match self.file.read_exact(&mut buf) {
                Ok(()) => {
                    let offset = self.sent_offset;
                    self.sent_offset += to_read as u64;
                    sent_this_tick += 1;
                    out.push(PeerMessage::FileChunk {
                        transfer_id: self.transfer_id,
                        offset,
                        data: buf,
                    });
                }
                Err(_) => break,
            }
        }

        out
    }

    pub fn progress_snapshot(&self) -> TransferProgressItem {
        let elapsed = self.started_at.elapsed().as_secs_f64().max(0.05);
        TransferProgressItem {
            transfer_id: self.transfer_id,
            direction: self.direction,
            file_name: self.file_name.clone(),
            local_path: self.local_path.clone(),
            remote_path: self.remote_path.clone(),
            total_size: self.total_size,
            transferred_bytes: self.acked_offset,
            bytes_per_sec: (self.acked_offset as f64) / elapsed,
            status: TransferStatus::Active,
            message: "发送中".to_string(),
            is_clipboard_stage: self.is_clipboard_stage,
            clipboard_batch_seq: self.clipboard_batch_seq,
        }
    }
}

/// Active incoming file writer writing atomically to `<dest>.rcpart` with streaming SHA-256 verification.
pub struct IncomingFileStream {
    pub transfer_id: u32,
    pub direction: TransferDirection,
    pub file_name: String,
    pub final_path: PathBuf,
    pub part_path: PathBuf,
    pub remote_path: String,
    pub total_size: u64,
    pub is_clipboard_stage: bool,
    pub clipboard_batch_seq: Option<u32>,
    file: File,
    expected_offset: u64,
    hasher: Sha256,
    started_at: Instant,
    chunks_since_ack: u32,
}

impl IncomingFileStream {
    pub fn create(
        transfer_id: u32,
        direction: TransferDirection,
        dest_dir: &Path,
        raw_file_name: &str,
        remote_path: String,
        total_size: u64,
        is_clipboard_stage: bool,
        clipboard_batch_seq: Option<u32>,
    ) -> Result<Self, String> {
        fs::create_dir_all(dest_dir)
            .map_err(|e| format!("无法创建目标目录 {}: {e}", dest_dir.display()))?;
        let clean_name = sanitize_file_name(raw_file_name);
        let final_path = dest_dir.join(&clean_name);
        let part_path = dest_dir.join(format!("{clean_name}.{transfer_id}.rcpart"));

        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&part_path)
            .map_err(|e| format!("无法创建临时文件 {}: {e}", part_path.display()))?;

        Ok(Self {
            transfer_id,
            direction,
            file_name: clean_name,
            final_path,
            part_path,
            remote_path,
            total_size,
            is_clipboard_stage,
            clipboard_batch_seq,
            file,
            expected_offset: 0,
            hasher: Sha256::new(),
            started_at: Instant::now(),
            chunks_since_ack: 0,
        })
    }

    /// Processes a chunk and returns an ACK message when appropriate.
    pub fn on_chunk(&mut self, offset: u64, data: &[u8]) -> Option<PeerMessage> {
        if offset == self.expected_offset {
            if self.file.write_all(data).is_ok() {
                self.hasher.update(data);
                self.expected_offset += data.len() as u64;
                self.chunks_since_ack += 1;
                if self.chunks_since_ack >= 2 || self.expected_offset >= self.total_size {
                    self.chunks_since_ack = 0;
                    return Some(PeerMessage::FileChunkAck {
                        transfer_id: self.transfer_id,
                        next_offset: self.expected_offset,
                    });
                }
            }
            None
        } else {
            // Out-of-order or duplicate chunk: immediately notify sender of contiguous expected_offset
            self.chunks_since_ack = 0;
            Some(PeerMessage::FileChunkAck {
                transfer_id: self.transfer_id,
                next_offset: self.expected_offset,
            })
        }
    }

    pub fn finalize(mut self, expected_sha256: &str) -> Result<PathBuf, String> {
        if self.expected_offset < self.total_size {
            return Err(format!(
                "文件尚未接收完整 ({}/{})",
                self.expected_offset, self.total_size
            ));
        }
        let _ = self.file.flush();
        drop(self.file);

        let actual = hex::encode(self.hasher.finalize());
        if !expected_sha256.is_empty() && !actual.eq_ignore_ascii_case(expected_sha256) {
            let _ = fs::remove_file(&self.part_path);
            return Err("文件 SHA-256 校验失败，已清理损坏临时文件".to_string());
        }

        // If target already exists, replace atomically on Windows by removing old or renaming
        if self.final_path.exists() {
            let _ = fs::remove_file(&self.final_path);
        }
        fs::rename(&self.part_path, &self.final_path).map_err(|e| {
            format!(
                "保存文件失败 ({} -> {}): {e}",
                self.part_path.display(),
                self.final_path.display()
            )
        })?;
        Ok(self.final_path)
    }

    pub fn abort(self) {
        drop(self.file);
        let _ = fs::remove_file(&self.part_path);
    }

    pub fn progress_snapshot(&self) -> TransferProgressItem {
        let elapsed = self.started_at.elapsed().as_secs_f64().max(0.05);
        TransferProgressItem {
            transfer_id: self.transfer_id,
            direction: self.direction,
            file_name: self.file_name.clone(),
            local_path: self.final_path.clone(),
            remote_path: self.remote_path.clone(),
            total_size: self.total_size,
            transferred_bytes: self.expected_offset,
            bytes_per_sec: (self.expected_offset as f64) / elapsed,
            status: TransferStatus::Active,
            message: "接收中".to_string(),
            is_clipboard_stage: self.is_clipboard_stage,
            clipboard_batch_seq: self.clipboard_batch_seq,
        }
    }
}

/// Manages all concurrent outgoing/incoming reliable file streams for one peer session.
#[derive(Default)]
pub struct SessionFileEngine {
    pub outgoing: HashMap<u32, OutgoingFileStream>,
    pub incoming: HashMap<u32, IncomingFileStream>,
    /// Tracks pending Controller-initiated downloads waiting for `FileTransferReady`
    pub pending_downloads: HashMap<u32, (PathBuf, String, bool, Option<u32>)>,
    /// Tracks pending Controller-initiated uploads waiting for `FileTransferReady`
    pub pending_uploads: HashMap<u32, (PathBuf, String, bool, Option<u32>)>,
    /// Clipboard staging batches: batch_seq -> (expected_count, completed_local_paths)
    pub clip_batches: HashMap<u32, (usize, Vec<PathBuf>)>,
}

impl SessionFileEngine {
    pub fn pump_outgoing(&mut self, is_p2p: bool) -> Vec<PeerMessage> {
        let chunk_size = if is_p2p { 32 * 1024 } else { 64 * 1024 };
        let window_bytes = if is_p2p { 256 * 1024 } else { 128 * 1024 };
        let max_chunks = if is_p2p { 4 } else { 2 };
        let timeout = if is_p2p {
            Duration::from_millis(320)
        } else {
            Duration::from_millis(2500)
        };

        let mut msgs = Vec::new();
        for stream in self.outgoing.values_mut() {
            msgs.extend(stream.pump(chunk_size, window_bytes, max_chunks, timeout));
            if msgs.len() >= max_chunks {
                break;
            }
        }
        msgs
    }

    pub fn cancel_transfer(&mut self, transfer_id: u32) {
        self.outgoing.remove(&transfer_id);
        if let Some(inc) = self.incoming.remove(&transfer_id) {
            inc.abort();
        }
        self.pending_downloads.remove(&transfer_id);
        self.pending_uploads.remove(&transfer_id);
    }

    pub fn active_snapshots(&self) -> Vec<TransferProgressItem> {
        let mut list = Vec::new();
        for s in self.outgoing.values() {
            list.push(s.progress_snapshot());
        }
        for s in self.incoming.values() {
            list.push(s.progress_snapshot());
        }
        list
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reliable_file_transfer_arq_with_simulated_packet_loss() {
        let tmp_root = std::env::temp_dir().join(format!("rc-ft-test-{}", std::process::id()));
        let src_dir = tmp_root.join("src");
        let dst_dir = tmp_root.join("dst");
        let _ = fs::create_dir_all(&src_dir);
        let _ = fs::create_dir_all(&dst_dir);

        let src_file = src_dir.join("sample.bin");
        let mut content = vec![0u8; 210 * 1024];
        for (i, b) in content.iter_mut().enumerate() {
            *b = ((i * 31 + 7) % 251) as u8;
        }
        fs::write(&src_file, &content).unwrap();

        let mut sender = OutgoingFileStream::open(
            1,
            TransferDirection::Download,
            src_file.clone(),
            src_file.to_string_lossy().to_string(),
            0,
            false,
            None,
        )
        .unwrap();

        let mut receiver = IncomingFileStream::create(
            1,
            TransferDirection::Download,
            &dst_dir,
            "sample.bin",
            src_file.to_string_lossy().to_string(),
            content.len() as u64,
            false,
            None,
        )
        .unwrap();

        let mut dropped_once = false;
        let mut done_sha: Option<String> = None;

        for _step in 0..40 {
            let msgs = sender.pump(32 * 1024, 128 * 1024, 4, Duration::from_millis(0));
            for msg in msgs {
                match msg {
                    PeerMessage::FileChunk { offset, data, .. } => {
                        // Simulate dropping the 2nd chunk once to verify ARQ recovery
                        if offset == 32 * 1024 && !dropped_once {
                            dropped_once = true;
                            continue;
                        }
                        if let Some(PeerMessage::FileChunkAck { next_offset, .. }) =
                            receiver.on_chunk(offset, &data)
                        {
                            sender.on_ack(next_offset);
                        }
                    }
                    PeerMessage::FileTransferDone { sha256, .. } => {
                        done_sha = Some(sha256);
                        break;
                    }
                    _ => {}
                }
            }
            if done_sha.is_some() {
                break;
            }
        }

        let sha = done_sha.expect("transfer should complete despite dropped chunk");
        let saved = receiver.finalize(&sha).expect("SHA-256 verification should pass");
        assert_eq!(fs::read(&saved).unwrap(), content);

        let _ = fs::remove_dir_all(&tmp_root);
    }
}
