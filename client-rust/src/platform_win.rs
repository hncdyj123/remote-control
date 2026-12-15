use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::PathBuf;

use rc_core::config::ImageQualityPreset;
use rc_core::platform::{
    AudioCapturer, CapturedFrame, ClipboardFactory, ClipboardPayload, ClipboardWatcherAdapter,
    FrameCapturer, HostPlatform,
};
use rc_core::protocol::MonitorInfo;

use crate::audio_win::WasapiLoopbackCapturer;
use crate::clipboard_win::ClipboardWatcher;
use crate::desktop_win::{
    apply_key_action, apply_pointer_button, apply_pointer_move, apply_pointer_wheel,
    apply_text_input, list_monitors, lock_workstation, poll_local_user_activity, screen_dimensions,
    set_active_monitor_rect, trigger_ctrl_alt_del, FrameCapturePipeline,
};

struct WindowsFrameCapturer {
    inner: FrameCapturePipeline,
}

impl FrameCapturer for WindowsFrameCapturer {
    fn capture_frame(
        &mut self,
        preset: ImageQualityPreset,
        force_keyframe: bool,
    ) -> Result<Option<CapturedFrame>, String> {
        self.inner.capture_frame(preset, force_keyframe)
    }

    fn set_monitor(&mut self, monitor_index: i32) {
        self.inner.set_monitor(monitor_index);
    }

    fn set_cursor_overlay(&mut self, show_dot: bool) {
        self.inner.set_cursor_overlay(show_dot);
    }

    fn set_prefer_h264(&mut self, prefer: bool) {
        self.inner.set_prefer_h264(prefer);
    }

    fn set_quality_penalty(&mut self, penalty: u8) {
        self.inner.set_quality_penalty(penalty);
    }

    fn backend_info(&self) -> (&'static str, &'static str) {
        self.inner.backend_info()
    }
}

pub struct WindowsHostPlatform;

impl HostPlatform for WindowsHostPlatform {
    fn os_name(&self) -> String {
        "Windows 10+".to_string()
    }

    fn supports_incoming_host(&self) -> bool {
        true
    }

    fn screen_dimensions(&self) -> (u32, u32) {
        screen_dimensions()
    }

    fn list_monitors(&self) -> Vec<MonitorInfo> {
        list_monitors()
    }

    fn set_active_monitor_rect(&self, left: i32, top: i32, width: u32, height: u32) {
        set_active_monitor_rect(left, top, width, height);
    }

    fn create_capturer(&self) -> Box<dyn FrameCapturer> {
        Box::new(WindowsFrameCapturer {
            inner: FrameCapturePipeline::new(),
        })
    }

    fn create_audio_capturer(&self) -> Option<Box<dyn AudioCapturer>> {
        WasapiLoopbackCapturer::start().map(|c| Box::new(c) as Box<dyn AudioCapturer>)
    }

    fn poll_local_user_activity(&self, hold_ms: u64) -> bool {
        poll_local_user_activity(hold_ms)
    }

    fn apply_pointer_move(&self, norm_x: f32, norm_y: f32) {
        apply_pointer_move(norm_x, norm_y);
    }

    fn apply_pointer_button(&self, norm_x: f32, norm_y: f32, button: u8, pressed: bool) {
        apply_pointer_button(norm_x, norm_y, button, pressed);
    }

    fn apply_pointer_wheel(&self, delta_y: i32) {
        apply_pointer_wheel(delta_y);
    }

    fn apply_key_action(&self, vk_code: u16, pressed: bool) {
        apply_key_action(vk_code, pressed);
    }

    fn apply_text_input(&self, text: &str) {
        apply_text_input(text);
    }

    fn trigger_ctrl_alt_del(&self) -> Result<(), String> {
        trigger_ctrl_alt_del()
    }

    fn lock_screen(&self) -> Result<(), String> {
        lock_workstation()
    }

    fn enumerate_local_ips(&self) -> Vec<IpAddr> {
        enumerate_windows_local_ips()
    }
}

#[cfg(windows)]
fn enumerate_windows_local_ips() -> Vec<IpAddr> {
    use windows_sys::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, NO_ERROR};
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER,
        GAA_FLAG_SKIP_MULTICAST, IF_TYPE_ETHERNET_CSMACD, IF_TYPE_IEEE80211,
        IF_TYPE_SOFTWARE_LOOPBACK, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows_sys::Win32::Networking::WinSock::{
        AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR_IN, SOCKADDR_IN6,
    };

    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut buf_len: u32 = 32 * 1024;
    let mut buf: Vec<u8> = vec![0u8; buf_len as usize];

    let status = unsafe {
        let rc = GetAdaptersAddresses(
            AF_UNSPEC as u32,
            flags,
            std::ptr::null_mut(),
            buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH,
            &mut buf_len,
        );
        if rc == ERROR_BUFFER_OVERFLOW && buf_len > 0 && buf_len <= 4 * 1024 * 1024 {
            buf.resize(buf_len as usize, 0);
            GetAdaptersAddresses(
                AF_UNSPEC as u32,
                flags,
                std::ptr::null_mut(),
                buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH,
                &mut buf_len,
            )
        } else {
            rc
        }
    };
    if status != NO_ERROR {
        return Vec::new();
    }

    let mut physical_ips: Vec<IpAddr> = Vec::new();
    let mut other_ips: Vec<IpAddr> = Vec::new();
    let mut ptr = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
    while !ptr.is_null() {
        unsafe {
            let adapter = &*ptr;
            if adapter.OperStatus == IfOperStatusUp
                && adapter.IfType != IF_TYPE_SOFTWARE_LOOPBACK
            {
                let is_physical_type = adapter.IfType == IF_TYPE_ETHERNET_CSMACD
                    || adapter.IfType == IF_TYPE_IEEE80211;
                let desc = if !adapter.Description.is_null() {
                    let mut len = 0usize;
                    while *adapter.Description.add(len) != 0 && len < 256 {
                        len += 1;
                    }
                    String::from_utf16_lossy(std::slice::from_raw_parts(adapter.Description, len))
                        .to_ascii_lowercase()
                } else {
                    String::new()
                };
                let looks_virtual = desc.contains("vmware")
                    || desc.contains("virtualbox")
                    || desc.contains("hyper-v")
                    || desc.contains("vethernet")
                    || desc.contains("wintun")
                    || desc.contains("tap-")
                    || desc.contains("clash")
                    || desc.contains("mihomo")
                    || desc.contains("tailscale")
                    || desc.contains("zerotier")
                    || desc.contains("loopback")
                    || desc.contains("wsl");
                let target_list = if is_physical_type && !looks_virtual {
                    &mut physical_ips
                } else {
                    &mut other_ips
                };

                let mut ua = adapter.FirstUnicastAddress;
                while !ua.is_null() {
                    let sa_ptr = (*ua).Address.lpSockaddr;
                    if !sa_ptr.is_null() {
                        let family = (*sa_ptr).sa_family;
                        if family == AF_INET {
                            let sin = &*(sa_ptr as *const SOCKADDR_IN);
                            let ip = Ipv4Addr::from(u32::from_be(sin.sin_addr.S_un.S_addr));
                            if !ip.is_loopback() && !ip.is_unspecified() && !ip.is_link_local() {
                                let addr = IpAddr::V4(ip);
                                if !target_list.contains(&addr) {
                                    target_list.push(addr);
                                }
                            }
                        } else if family == AF_INET6 {
                            let sin6 = &*(sa_ptr as *const SOCKADDR_IN6);
                            let ip = Ipv6Addr::from(sin6.sin6_addr.u.Byte);
                            let seg0 = ip.segments()[0];
                            let is_ll = (seg0 & 0xffc0) == 0xfe80;
                            let is_ula = (seg0 & 0xfe00) == 0xfc00;
                            if !ip.is_loopback() && !ip.is_unspecified() && !is_ll && !is_ula {
                                let addr = IpAddr::V6(ip);
                                if !target_list.contains(&addr) {
                                    target_list.push(addr);
                                }
                            }
                        }
                    }
                    ua = (*ua).Next;
                }
            }
            ptr = adapter.Next;
        }
    }

    for ip in other_ips {
        if !physical_ips.contains(&ip) {
            physical_ips.push(ip);
        }
    }
    physical_ips
}

#[cfg(not(windows))]
fn enumerate_windows_local_ips() -> Vec<IpAddr> {
    Vec::new()
}

struct WindowsClipboardWatcher {
    inner: ClipboardWatcher,
}

impl ClipboardWatcherAdapter for WindowsClipboardWatcher {
    fn poll_change(&mut self) -> Option<ClipboardPayload> {
        self.inner.poll_change()
    }

    fn write_text(&mut self, text: &str) -> bool {
        self.inner.write_text(text)
    }

    fn write_files(&mut self, paths: &[PathBuf]) -> bool {
        self.inner.write_files(paths)
    }
}

pub struct WindowsClipboardFactory;

impl ClipboardFactory for WindowsClipboardFactory {
    fn create_watcher(&self) -> Box<dyn ClipboardWatcherAdapter> {
        Box::new(WindowsClipboardWatcher {
            inner: ClipboardWatcher::new(),
        })
    }
}
