use std::path::PathBuf;

use rc_core::config::ImageQualityPreset;
use rc_core::platform::{
    CapturedFrame, ClipboardFactory, ClipboardPayload, ClipboardWatcherAdapter, FrameCapturer,
    HostPlatform,
};

use crate::clipboard_win::ClipboardWatcher;
use crate::desktop_win::{
    apply_key_action, apply_pointer_button, apply_pointer_move, apply_pointer_wheel,
    apply_text_input, lock_workstation, poll_local_user_activity, screen_dimensions,
    trigger_ctrl_alt_del, FrameCapturePipeline,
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

    fn create_capturer(&self) -> Box<dyn FrameCapturer> {
        Box::new(WindowsFrameCapturer {
            inner: FrameCapturePipeline::new(),
        })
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
