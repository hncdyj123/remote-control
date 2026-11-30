use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardPayload {
    Text(String),
    Files(Vec<PathBuf>),
}

/// Polls the local OS clipboard and emits changes while suppressing echoes of our own writes.
pub struct ClipboardWatcher {
    last_seq: u32,
    last_written_seq: Option<u32>,
    last_hash: u64,
}

impl ClipboardWatcher {
    pub fn new() -> Self {
        Self {
            last_seq: get_clipboard_sequence_number(),
            last_written_seq: None,
            last_hash: 0,
        }
    }

    fn hash_payload(p: &ClipboardPayload) -> u64 {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
        let mut h = DefaultHasher::new();
        match p {
            ClipboardPayload::Text(s) => {
                1u8.hash(&mut h);
                s.hash(&mut h);
            }
            ClipboardPayload::Files(list) => {
                2u8.hash(&mut h);
                for path in list {
                    path.to_string_lossy().hash(&mut h);
                }
            }
        }
        h.finish()
    }

    pub fn poll_change(&mut self) -> Option<ClipboardPayload> {
        let seq = get_clipboard_sequence_number();
        if seq == 0 || seq == self.last_seq {
            return None;
        }
        self.last_seq = seq;
        if self.last_written_seq == Some(seq) {
            return None;
        }
        let payload = read_clipboard_payload()?;
        let h = Self::hash_payload(&payload);
        if h == self.last_hash {
            return None;
        }
        self.last_hash = h;
        Some(payload)
    }

    pub fn write_text(&mut self, text: &str) -> bool {
        let ok = write_clipboard_text(text);
        if ok {
            let seq = get_clipboard_sequence_number();
            self.last_seq = seq;
            self.last_written_seq = Some(seq);
            self.last_hash = Self::hash_payload(&ClipboardPayload::Text(text.to_string()));
        }
        ok
    }

    pub fn write_files(&mut self, paths: &[PathBuf]) -> bool {
        if paths.is_empty() {
            return false;
        }
        let ok = write_clipboard_files(paths);
        if ok {
            let seq = get_clipboard_sequence_number();
            self.last_seq = seq;
            self.last_written_seq = Some(seq);
            self.last_hash = Self::hash_payload(&ClipboardPayload::Files(paths.to_vec()));
        }
        ok
    }
}

pub fn clipboard_stage_dir(seq: u32) -> PathBuf {
    std::env::temp_dir()
        .join("RemoteControlClip")
        .join(format!("clip_{seq}"))
}

pub fn sanitize_file_name(name: &str) -> String {
    let base = Path::new(name)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file.bin");
    let cleaned: String = base
        .chars()
        .map(|c| match c {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' => '_',
            _ => c,
        })
        .collect();
    if cleaned.trim().is_empty() || cleaned == "." || cleaned == ".." {
        "file.bin".to_string()
    } else {
        cleaned
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{GlobalFree, HANDLE, POINT};
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
        IsClipboardFormatAvailable, OpenClipboard, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{
        GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT,
    };
    use windows_sys::Win32::UI::Shell::{DragQueryFileW, DROPFILES, HDROP};

    const CF_UNICODETEXT: u32 = 13;
    const CF_HDROP: u32 = 15;
    const MAX_CLIPBOARD_TEXT_CHARS: usize = 256 * 1024;

    pub fn get_clipboard_sequence_number() -> u32 {
        unsafe { GetClipboardSequenceNumber() }
    }

    pub fn read_clipboard_payload() -> Option<ClipboardPayload> {
        unsafe {
            // Prioritize file drop list (`CF_HDROP`) over text when Explorer copies files
            let has_files = IsClipboardFormatAvailable(CF_HDROP) != 0;
            let has_text = IsClipboardFormatAvailable(CF_UNICODETEXT) != 0;
            if !has_files && !has_text {
                return None;
            }
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return None;
            }

            let result = if has_files {
                let h = GetClipboardData(CF_HDROP);
                if h.is_null() {
                    None
                } else {
                    let hdrop = h as HDROP;
                    let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, std::ptr::null_mut(), 0);
                    let mut paths = Vec::with_capacity((count as usize).min(64));
                    for idx in 0..count.min(64) {
                        let len = DragQueryFileW(hdrop, idx, std::ptr::null_mut(), 0);
                        if len > 0 && len < 4096 {
                            let mut buf = vec![0u16; (len as usize) + 1];
                            let got = DragQueryFileW(hdrop, idx, buf.as_mut_ptr(), buf.len() as u32);
                            if got > 0 {
                                let s = String::from_utf16_lossy(&buf[..got as usize]);
                                paths.push(PathBuf::from(s));
                            }
                        }
                    }
                    if paths.is_empty() {
                        None
                    } else {
                        Some(ClipboardPayload::Files(paths))
                    }
                }
            } else {
                let h = GetClipboardData(CF_UNICODETEXT);
                if h.is_null() {
                    None
                } else {
                    let ptr = GlobalLock(h as _) as *const u16;
                    if ptr.is_null() {
                        None
                    } else {
                        let mut len = 0usize;
                        while len < MAX_CLIPBOARD_TEXT_CHARS && *ptr.add(len) != 0 {
                            len += 1;
                        }
                        let slice = std::slice::from_raw_parts(ptr, len);
                        let text = String::from_utf16_lossy(slice);
                        let _ = GlobalUnlock(h as _);
                        if text.is_empty() {
                            None
                        } else {
                            Some(ClipboardPayload::Text(text))
                        }
                    }
                }
            };

            let _ = CloseClipboard();
            result
        }
    }

    pub fn write_clipboard_text(text: &str) -> bool {
        let wide: Vec<u16> = OsStr::new(text)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let byte_len = wide.len() * 2;
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return false;
            }
            let _ = EmptyClipboard();
            let hmem = GlobalAlloc(GMEM_MOVEABLE, byte_len);
            if hmem.is_null() {
                let _ = CloseClipboard();
                return false;
            }
            let dst = GlobalLock(hmem) as *mut u16;
            if dst.is_null() {
                let _ = GlobalFree(hmem);
                let _ = CloseClipboard();
                return false;
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
            let _ = GlobalUnlock(hmem);
            let set_ok = !SetClipboardData(CF_UNICODETEXT, hmem as HANDLE).is_null();
            if !set_ok {
                let _ = GlobalFree(hmem);
            }
            let _ = CloseClipboard();
            set_ok
        }
    }

    pub fn write_clipboard_files(paths: &[PathBuf]) -> bool {
        if paths.is_empty() {
            return false;
        }
        let mut wide_list: Vec<u16> = Vec::new();
        for p in paths {
            let s = p.to_string_lossy();
            wide_list.extend(OsStr::new(s.as_ref()).encode_wide());
            wide_list.push(0);
        }
        // Double null-termination required by CF_HDROP
        wide_list.push(0);

        let header_size = std::mem::size_of::<DROPFILES>();
        let total_bytes = header_size + wide_list.len() * 2;

        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return false;
            }
            let _ = EmptyClipboard();
            let hmem = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, total_bytes);
            if hmem.is_null() {
                let _ = CloseClipboard();
                return false;
            }
            let dst = GlobalLock(hmem) as *mut u8;
            if dst.is_null() {
                let _ = GlobalFree(hmem);
                let _ = CloseClipboard();
                return false;
            }

            let df = DROPFILES {
                pFiles: header_size as u32,
                pt: POINT { x: 0, y: 0 },
                fNC: 0,
                fWide: 1,
            };
            std::ptr::copy_nonoverlapping(
                &df as *const DROPFILES as *const u8,
                dst,
                header_size,
            );
            std::ptr::copy_nonoverlapping(
                wide_list.as_ptr() as *const u8,
                dst.add(header_size),
                wide_list.len() * 2,
            );
            let _ = GlobalUnlock(hmem);

            let set_ok = !SetClipboardData(CF_HDROP, hmem as HANDLE).is_null();
            if !set_ok {
                let _ = GlobalFree(hmem);
            }
            let _ = CloseClipboard();
            set_ok
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    pub fn get_clipboard_sequence_number() -> u32 {
        0
    }
    pub fn read_clipboard_payload() -> Option<ClipboardPayload> {
        None
    }
    pub fn write_clipboard_text(_text: &str) -> bool {
        false
    }
    pub fn write_clipboard_files(_paths: &[PathBuf]) -> bool {
        false
    }
}

pub use imp::{
    get_clipboard_sequence_number, read_clipboard_payload, write_clipboard_files,
    write_clipboard_text,
};
