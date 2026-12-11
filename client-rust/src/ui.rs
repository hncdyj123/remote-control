use egui::scroll_area::ScrollBarVisibility;
use egui::{
    Align, Align2, Color32, Context, Event, FontData, FontDefinitions, FontFamily, FontId, Frame,
    Key, Layout, Margin, Order, PointerButton, Pos2, Rect, RichText, Rounding, ScrollArea, Sense,
    Stroke, TextureHandle, TextureOptions, Ui, Vec2, ViewportBuilder, ViewportCommand, ViewportId,
};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

use rc_core::config::{
    AppConfig, CloseBehavior, ImageQualityPreset, SavedDevice, StorageManager, ThemeMode,
};
use rc_core::file_transfer::{
    default_download_dir, format_file_size, list_directory, parent_directory, TransferDirection,
    TransferStatus,
};
use rc_core::net::{AccountDeviceItem, LinkMode, SharedAppState, UiCommand};
use rc_core::protocol::{PeerMessage, RemoteFileEntry};
use crate::desktop_win::{
    desktop_work_area, egui_key_to_win_vk, get_autostart_enabled, load_windows_shell_icon_rgba,
    set_autostart_enabled,
};
use crate::tray_win::{
    apply_windows_dark_mode, apply_windows_fluent_frame, find_current_thread_main_hwnd,
    native_hide_window, native_show_window, TrayController, TrayEvent,
};

#[derive(Clone, Copy)]
struct ThemePalette {
    is_dark: bool,
    sidebar_bg: Color32,
    canvas_bg: Color32,
    surface_subtle: Color32,
    nav_active_bg: Color32,
    hover_bg: Color32,
    pressed_bg: Color32,
    border: Color32,
    window_border: Color32,
    input_bg: Color32,
    input_border: Color32,
    accent: Color32,
    accent_hover: Color32,
    accent_disabled: Color32,
    accent_tint: Color32,
    text_primary: Color32,
    text_secondary: Color32,
    text_muted: Color32,
    ok: Color32,
    ok_bg: Color32,
    warn: Color32,
    warn_bg: Color32,
    danger: Color32,
    danger_bg: Color32,
    avatar_bg: Color32,
}

impl ThemePalette {
    fn from_mode(mode: ThemeMode) -> Self {
        match mode {
            // Crisp Light Theme matching reference screenshots & IntelliJ Light
            ThemeMode::Light => Self {
                is_dark: false,
                sidebar_bg: Color32::from_rgb(245, 246, 248),
                canvas_bg: Color32::WHITE,
                surface_subtle: Color32::from_rgb(242, 243, 245),
                nav_active_bg: Color32::from_rgb(229, 232, 237),
                hover_bg: Color32::from_rgb(236, 238, 242),
                pressed_bg: Color32::from_rgb(224, 227, 233),
                border: Color32::from_rgb(235, 237, 240),
                window_border: Color32::from_rgb(212, 216, 222),
                input_bg: Color32::WHITE,
                input_border: Color32::from_rgb(220, 223, 230),
                accent: Color32::from_rgb(224, 59, 86),
                accent_hover: Color32::from_rgb(202, 46, 72),
                accent_disabled: Color32::from_rgb(243, 198, 207),
                accent_tint: Color32::from_rgb(253, 238, 241),
                text_primary: Color32::from_rgb(31, 35, 41),
                text_secondary: Color32::from_rgb(100, 106, 115),
                text_muted: Color32::from_rgb(154, 160, 170),
                ok: Color32::from_rgb(34, 168, 97),
                ok_bg: Color32::from_rgb(226, 246, 234),
                warn: Color32::from_rgb(217, 119, 6),
                warn_bg: Color32::from_rgb(254, 243, 199),
                danger: Color32::from_rgb(220, 38, 38),
                danger_bg: Color32::from_rgb(254, 235, 236),
                avatar_bg: Color32::WHITE,
            },
            // JetBrains IDEA New UI Dark Theme (#1E1F22 canvas / #2B2D30 sidebar / #3574F0 accent)
            ThemeMode::Dark => Self {
                is_dark: true,
                sidebar_bg: Color32::from_rgb(43, 45, 48),
                canvas_bg: Color32::from_rgb(30, 31, 34),
                surface_subtle: Color32::from_rgb(43, 45, 48),
                nav_active_bg: Color32::from_rgb(46, 67, 110),
                hover_bg: Color32::from_rgb(57, 59, 64),
                pressed_bg: Color32::from_rgb(67, 69, 74),
                border: Color32::from_rgb(57, 59, 64),
                window_border: Color32::from_rgb(67, 69, 74),
                input_bg: Color32::from_rgb(30, 31, 34),
                input_border: Color32::from_rgb(78, 81, 87),
                accent: Color32::from_rgb(53, 116, 240),
                accent_hover: Color32::from_rgb(54, 106, 207),
                accent_disabled: Color32::from_rgb(44, 58, 86),
                accent_tint: Color32::from_rgb(37, 50, 77),
                text_primary: Color32::from_rgb(223, 225, 229),
                text_secondary: Color32::from_rgb(157, 160, 168),
                text_muted: Color32::from_rgb(111, 115, 122),
                ok: Color32::from_rgb(87, 150, 92),
                ok_bg: Color32::from_rgb(37, 54, 39),
                warn: Color32::from_rgb(224, 168, 46),
                warn_bg: Color32::from_rgb(61, 50, 28),
                danger: Color32::from_rgb(247, 84, 100),
                danger_bg: Color32::from_rgb(64, 37, 40),
                avatar_bg: Color32::from_rgb(57, 59, 64),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MainView {
    RemoteAssist,
    DeviceList,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
    General,
    Network,
    Logs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HistoryFilter {
    All,
    Outgoing,
    Incoming,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum SelectedDeviceItem {
    LocalSelf,
    AccountDevice(String),
    Partner(String),
}

pub struct RemoteControlApp {
    shared: Arc<Mutex<SharedAppState>>,
    storage: Arc<StorageManager>,
    cmd_tx: mpsc::UnboundedSender<UiCommand>,
    tray: TrayController,

    window_styled: bool,
    applied_theme: Option<ThemeMode>,
    start_hidden_pending: bool,
    allow_real_close: bool,

    active_view: MainView,
    last_main_view: MainView,
    settings_tab: SettingsTab,

    partner_id_input: String,
    partner_code_input: String,
    show_partner_code: bool,
    show_one_time_code: bool,
    code_menu_open: bool,

    device_search: String,
    group_id_devices_open: bool,
    group_my_devices_open: bool,
    selected_device: SelectedDeviceItem,

    editing_local_name: Option<String>,
    editing_local_remark: Option<String>,
    perm_code_modal_open: bool,
    perm_code_input: String,
    add_device_modal_open: bool,
    new_dev_id: String,
    new_dev_alias: String,
    new_dev_remark: String,
    new_dev_code: String,

    editing_partner_alias: Option<(String, String)>,
    editing_partner_code: Option<(String, String)>,
    editing_account_remark: Option<(String, String)>,
    account_connect_code: String,

    history_filter: HistoryFilter,

    server_host_edit: String,
    http_port_edit: String,
    signal_port_edit: String,
    relay_port_edit: String,
    p2p_timeout_edit: u64,
    login_user_edit: String,
    login_pass_edit: String,

    viewer_texture: Option<(u32, TextureHandle)>,
    viewer_fullscreen: bool,
    viewer_fs_toolbar_pinned: bool,
    viewer_fs_toolbar_expanded: bool,
    viewer_fs_toolbar_leave_at: Option<Instant>,
    viewer_fs_fill_screen: bool,
    viewer_mods: (bool, bool, bool),
    viewer_p2p_max_fps: u8,
    incoming_bar_open: bool,
    incoming_bar_collapsed: Arc<AtomicBool>,
    incoming_bar_last_layout: Arc<Mutex<Option<(Vec2, Pos2)>>>,
    fm_window_open: bool,
    fm_local_path: String,
    fm_local_entries: Vec<RemoteFileEntry>,
    fm_local_selected: std::collections::HashSet<String>,
    fm_remote_selected: std::collections::HashSet<String>,
    fm_remote_initialized: bool,
    fm_icon_cache: HashMap<String, Option<TextureHandle>>,
    last_pointer_sent: Instant,
    last_pointer_norm: (f32, f32),
}

impl RemoteControlApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        shared: Arc<Mutex<SharedAppState>>,
        storage: Arc<StorageManager>,
        cmd_tx: mpsc::UnboundedSender<UiCommand>,
        launched_by_autostart: bool,
    ) -> Self {
        configure_windows_fonts(&cc.egui_ctx);

        let (
            server_host,
            http_port,
            signal_port,
            relay_port,
            p2p_timeout,
            auth_username,
            my_id_fmt,
            start_hidden,
            theme,
        ) = {
            let mut st = shared.lock().unwrap();
            let repaint_ctx = cc.egui_ctx.clone();
            st.repaint_callback = Some(Arc::new(move || {
                repaint_ctx.request_repaint();
                repaint_ctx.request_repaint_of(ViewportId::from_hash_of("rc_incoming_floating_bar"));
                repaint_ctx.request_repaint_of(ViewportId::from_hash_of("rc_file_manager_window"));
            }));
            if cfg!(windows) {
                st.config.auto_start = get_autostart_enabled();
            }
            let fmt_id = AppConfig::format_device_id(&st.config.device_id);
            let hide = launched_by_autostart && st.config.start_minimized_on_autostart;
            (
                st.config.server_host.clone(),
                st.config.http_port.to_string(),
                st.config.signal_port.to_string(),
                st.config.relay_port.to_string(),
                st.config.p2p_timeout_ms,
                st.config.auth_username.clone(),
                fmt_id,
                hide,
                st.config.theme_mode,
            )
        };

        apply_egui_theme(&cc.egui_ctx, ThemePalette::from_mode(theme));

        let tray = TrayController::start(format!("远程控制 - 本机识别码: {my_id_fmt}"));
        tray.attach_egui_ctx(cc.egui_ctx.clone());
        {
            let shared_for_copy = shared.clone();
            tray.set_copy_text_provider(move || {
                let st = shared_for_copy.lock().unwrap();
                format!(
                    "识别码：{}\n单次验证码：{}",
                    AppConfig::format_device_id(&st.config.device_id),
                    st.config.one_time_code
                )
            });
            let cmd_for_exit = cmd_tx.clone();
            tray.set_exit_callback(move || {
                let _ = cmd_for_exit.send(UiCommand::DisconnectViewer);
                let _ = cmd_for_exit.send(UiCommand::DisconnectIncoming);
                crate::service_win::notify_user_intentional_exit();
            });
        }

        Self {
            shared,
            storage,
            cmd_tx,
            tray,
            window_styled: false,
            applied_theme: Some(theme),
            start_hidden_pending: start_hidden,
            allow_real_close: false,
            active_view: MainView::RemoteAssist,
            last_main_view: MainView::RemoteAssist,
            settings_tab: SettingsTab::General,
            partner_id_input: String::new(),
            partner_code_input: String::new(),
            show_partner_code: false,
            show_one_time_code: false,
            code_menu_open: false,
            device_search: String::new(),
            group_id_devices_open: true,
            group_my_devices_open: true,
            selected_device: SelectedDeviceItem::LocalSelf,
            editing_local_name: None,
            editing_local_remark: None,
            perm_code_modal_open: false,
            perm_code_input: String::new(),
            add_device_modal_open: false,
            new_dev_id: String::new(),
            new_dev_alias: String::new(),
            new_dev_remark: String::new(),
            new_dev_code: String::new(),
            editing_partner_alias: None,
            editing_partner_code: None,
            editing_account_remark: None,
            account_connect_code: String::new(),
            history_filter: HistoryFilter::All,
            server_host_edit: server_host,
            http_port_edit: http_port,
            signal_port_edit: signal_port,
            relay_port_edit: relay_port,
            p2p_timeout_edit: p2p_timeout,
            login_user_edit: auth_username,
            login_pass_edit: String::new(),
            viewer_texture: None,
            viewer_fullscreen: false,
            viewer_fs_toolbar_pinned: false,
            viewer_fs_toolbar_expanded: false,
            viewer_fs_toolbar_leave_at: None,
            viewer_fs_fill_screen: true,
            viewer_mods: (false, false, false),
            viewer_p2p_max_fps: 60,
            incoming_bar_open: false,
            incoming_bar_collapsed: Arc::new(AtomicBool::new(false)),
            incoming_bar_last_layout: Arc::new(Mutex::new(None)),
            fm_window_open: false,
            fm_local_path: default_download_dir().to_string_lossy().to_string(),
            fm_local_entries: Vec::new(),
            fm_local_selected: std::collections::HashSet::new(),
            fm_remote_selected: std::collections::HashSet::new(),
            fm_remote_initialized: false,
            fm_icon_cache: HashMap::new(),
            last_pointer_sent: Instant::now(),
            last_pointer_norm: (-1.0, -1.0),
        }
    }

    fn save_current_config(&self, cfg: &AppConfig) {
        let _ = self.storage.save_config(cfg);
    }

    fn sync_theme_and_window(&mut self, ctx: &Context) -> ThemePalette {
        let mode = self.shared.lock().unwrap().config.theme_mode;
        let pal = ThemePalette::from_mode(mode);

        if !self.window_styled {
            let hwnd = find_current_thread_main_hwnd();
            if hwnd != 0 {
                self.tray.set_main_hwnd(hwnd);
                apply_windows_fluent_frame(hwnd);
                apply_windows_dark_mode(hwnd, pal.is_dark);
                self.window_styled = true;
                if self.start_hidden_pending {
                    self.start_hidden_pending = false;
                    native_hide_window(hwnd);
                    ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                }
            }
        }

        if self.applied_theme != Some(mode) {
            apply_egui_theme(ctx, pal);
            apply_windows_dark_mode(self.tray.main_hwnd(), pal.is_dark);
            self.applied_theme = Some(mode);
        }

        pal
    }

    fn hide_to_tray(&self, ctx: &Context) {
        let hwnd = self.tray.main_hwnd();
        if hwnd != 0 {
            native_hide_window(hwnd);
        }
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
    }

    fn restore_from_tray(&self, ctx: &Context) {
        let hwnd = self.tray.main_hwnd();
        if hwnd != 0 {
            native_show_window(hwnd);
        }
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
    }

    fn request_real_exit(&mut self, ctx: &Context) {
        self.allow_real_close = true;
        crate::service_win::notify_user_intentional_exit();
        self.tray.shutdown();
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    fn process_tray_events(&mut self, ctx: &Context) {
        for ev in self.tray.poll_events() {
            match ev {
                TrayEvent::ShowMainWindow => self.restore_from_tray(ctx),
                TrayEvent::CopyDeviceId => {
                    let clip_txt = {
                        let mut st = self.shared.lock().unwrap();
                        let txt = format!(
                            "识别码：{}\n单次验证码：{}",
                            AppConfig::format_device_id(&st.config.device_id),
                            st.config.one_time_code
                        );
                        st.push_toast("已复制识别码和单次验证码");
                        txt
                    };
                    let _ = crate::clipboard_win::write_clipboard_text(&clip_txt);
                }
                TrayEvent::ExitApplication => {
                    self.restore_from_tray(ctx);
                    self.request_real_exit(ctx);
                }
            }
        }
    }

    fn open_settings(&mut self, tab: Option<SettingsTab>) {
        if self.active_view != MainView::Settings {
            self.last_main_view = self.active_view;
        }
        self.active_view = MainView::Settings;
        if let Some(t) = tab {
            self.settings_tab = t;
        }
    }

    fn close_settings(&mut self) {
        self.active_view = if self.last_main_view == MainView::Settings {
            MainView::RemoteAssist
        } else {
            self.last_main_view
        };
    }

    fn toggle_autostart(&mut self, target: bool) {
        match set_autostart_enabled(target) {
            Ok(()) => {
                let mut st = self.shared.lock().unwrap();
                st.config.auto_start = target;
                let saved = st.config.clone();
                st.push_toast(if target {
                    "已开启 Windows 开机自启动"
                } else {
                    "已关闭开机自启动"
                });
                drop(st);
                self.save_current_config(&saved);
            }
            Err(err) => {
                self.shared.lock().unwrap().push_toast(err);
            }
        }
    }
}

fn configure_windows_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let candidates = [
        r"C:\Windows\Fonts\msyh.ttc",
        r"C:\Windows\Fonts\msyh.ttf",
        r"C:\Windows\Fonts\simhei.ttf",
        r"C:\Windows\Fonts\simsun.ttc",
    ];
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("win_ui".to_owned(), FontData::from_owned(bytes).into());
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .insert(0, "win_ui".to_owned());
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .push("win_ui".to_owned());
            break;
        }
    }
    ctx.set_fonts(fonts);
}

fn apply_egui_theme(ctx: &Context, p: ThemePalette) {
    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 6.0);
    style.spacing.button_padding = Vec2::new(10.0, 5.0);
    style.spacing.interact_size.y = 26.0;

    let mut visuals = if p.is_dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };

    visuals.panel_fill = p.canvas_bg;
    visuals.window_fill = p.canvas_bg;
    visuals.window_rounding = Rounding::same(8.0);
    visuals.window_stroke = Stroke::new(1.0_f32, p.window_border);
    visuals.faint_bg_color = p.surface_subtle;
    visuals.extreme_bg_color = p.input_bg;

    visuals.widgets.noninteractive.bg_fill = Color32::TRANSPARENT;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.noninteractive.rounding = Rounding::same(6.0);

    visuals.widgets.inactive.bg_fill = p.input_bg;
    visuals.widgets.inactive.weak_bg_fill = p.surface_subtle;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.input_border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.inactive.rounding = Rounding::same(6.0);

    visuals.widgets.hovered.bg_fill = p.hover_bg;
    visuals.widgets.hovered.weak_bg_fill = p.hover_bg;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.hovered.rounding = Rounding::same(6.0);

    visuals.widgets.active.bg_fill = p.pressed_bg;
    visuals.widgets.active.weak_bg_fill = p.pressed_bg;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.active.rounding = Rounding::same(6.0);

    visuals.selection.bg_fill = p.accent_tint;
    visuals.selection.stroke = Stroke::new(1.2_f32, p.accent);
    visuals.override_text_color = Some(p.text_primary);

    style.visuals = visuals;
    ctx.set_style(style);
}

impl eframe::App for RemoteControlApp {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        let p = self.sync_theme_and_window(ctx);
        self.process_tray_events(ctx);

        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_real_close {
            let behavior = self.shared.lock().unwrap().config.close_behavior;
            if behavior == CloseBehavior::MinimizeToTray {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.hide_to_tray(ctx);
            } else {
                crate::service_win::notify_user_intentional_exit();
                self.tray.shutdown();
            }
        }

        let is_logged_in = !self.shared.lock().unwrap().config.auth_token.trim().is_empty();
        if !is_logged_in {
            self.render_login_screen(ctx, p);
            self.render_floating_toast(ctx, p);
            return;
        }

        // Left Sidebar (200px, matching screenshots: #F5F6F8 Light / #2B2D30 IDEA Dark)
        egui::SidePanel::left("rc_sidebar")
            .exact_width(200.0)
            .resizable(false)
            .frame(Frame::none().fill(p.sidebar_bg).inner_margin(Margin::ZERO))
            .show(ctx, |ui| {
                self.render_left_sidebar(ui, ctx, p);
            });

        // Right Main Area (600px, pure flat #FFFFFF Light / #1E1F22 IDEA Dark)
        egui::CentralPanel::default()
            .frame(Frame::none().fill(p.canvas_bg).inner_margin(Margin::ZERO))
            .show(ctx, |ui| {
                // Subtle hairline between sidebar and main area in dark mode
                if p.is_dark {
                    let rect = ui.max_rect();
                    ui.painter().line_segment(
                        [rect.left_top(), rect.left_bottom()],
                        Stroke::new(1.0_f32, p.border),
                    );
                }

                // Top action strip (36px): [Back] (in Settings) + [Settings] gear
                self.render_caption_bar(ui, p);

                // Content view
                match self.active_view {
                    MainView::RemoteAssist => self.render_remote_assist_view(ui, p),
                    MainView::DeviceList => self.render_device_list_view(ui, p),
                    MainView::Settings => self.render_settings_view(ui, p),
                }
            });

        self.render_floating_toast(ctx, p);
        self.render_perm_code_modal(ctx, p);
        self.render_add_device_modal(ctx, p);
        self.render_incoming_floating_viewport(ctx, p);
        self.render_remote_viewer_viewport(ctx);
        self.render_file_manager_viewport(ctx, p);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.tray.shutdown();
    }
}

impl RemoteControlApp {
    fn render_login_screen(&mut self, ctx: &Context, p: ThemePalette) {
        let (auth_loading, auth_error) = {
            let st = self.shared.lock().unwrap();
            (st.auth_loading, st.auth_error.clone())
        };

        // 左侧品牌展示面板（290px，铺满左侧整高）
        egui::SidePanel::left("rc_login_brand_panel")
            .exact_width(290.0)
            .resizable(false)
            .frame(Frame::none().fill(p.sidebar_bg).inner_margin(Margin::ZERO))
            .show(ctx, |ui| {
                let full_rect = ui.max_rect();
                let painter = ui.painter();

                // 右侧细分隔线
                painter.line_segment(
                    [full_rect.right_top(), full_rect.right_bottom()],
                    Stroke::new(1.0_f32, p.border),
                );

                // 顶部柔和品牌强调条
                let accent_bar = Rect::from_min_size(
                    full_rect.min,
                    Vec2::new(full_rect.width(), 4.0),
                );
                painter.rect_filled(accent_bar, Rounding::ZERO, p.accent);

                ui.add_space(74.0);
                ui.vertical(|ui| {
                    ui.set_width(full_rect.width());
                    let pad_x = 32.0;

                    // 品牌徽标图标
                    ui.horizontal(|ui| {
                        ui.add_space(pad_x);
                        let (icon_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(46.0), Sense::hover());
                        ui.painter()
                            .rect_filled(icon_rect, Rounding::same(12.0), p.accent);
                        let c = icon_rect.center();
                        let monitor = Rect::from_center_size(
                            Pos2::new(c.x, c.y - 2.0),
                            Vec2::new(22.0, 15.0),
                        );
                        ui.painter().rect_stroke(
                            monitor,
                            Rounding::same(2.5),
                            Stroke::new(2.0_f32, Color32::WHITE),
                        );
                        ui.painter().line_segment(
                            [Pos2::new(c.x - 6.0, c.y + 9.0), Pos2::new(c.x + 6.0, c.y + 9.0)],
                            Stroke::new(2.0_f32, Color32::WHITE),
                        );
                    });

                    ui.add_space(18.0);
                    ui.horizontal(|ui| {
                        ui.add_space(pad_x);
                        ui.label(
                            RichText::new("RemoteControl")
                                .size(22.0)
                                .strong()
                                .color(p.text_primary),
                        );
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.add_space(pad_x);
                        ui.label(
                            RichText::new("安全高效的远程协助与设备管理")
                                .size(12.5)
                                .color(p.text_muted),
                        );
                    });

                    ui.add_space(36.0);
                    let features = [
                        ("端到端加密传输", "X25519 密钥协商 + 会话级密文保护"),
                        ("多端口令牌鉴权", "全链路身份认证与防扫描拦截"),
                        ("极速直连与中继", "局域网 / P2P 高帧率直连自动切换"),
                    ];
                    for (title, desc) in features {
                        ui.horizontal(|ui| {
                            ui.add_space(pad_x);
                            let (dot_rect, _) =
                                ui.allocate_exact_size(Vec2::new(10.0, 18.0), Sense::hover());
                            ui.painter().circle_filled(
                                Pos2::new(dot_rect.center().x, dot_rect.min.y + 8.0),
                                3.5,
                                p.accent,
                            );
                            ui.add_space(6.0);
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(title)
                                        .size(13.0)
                                        .strong()
                                        .color(p.text_primary),
                                );
                                ui.label(
                                    RichText::new(desc).size(11.5).color(p.text_muted),
                                );
                            });
                        });
                        ui.add_space(14.0);
                    }
                });
            });

        // 右侧登录表单画布（铺满剩余全部壳体空间）
        egui::CentralPanel::default()
            .frame(Frame::none().fill(p.canvas_bg).inner_margin(Margin::ZERO))
            .show(ctx, |ui| {
                let avail = ui.available_size();
                let form_w = (avail.x - 96.0).clamp(300.0, 380.0);
                let side_pad = ((avail.x - form_w) * 0.5).max(24.0);
                let content_est_h = if auth_error.is_some() { 410.0 } else { 386.0 };
                let top_pad = ((avail.y - content_est_h) * 0.5).max(28.0);

                ui.add_space(top_pad);
                ui.horizontal(|ui| {
                    ui.add_space(side_pad);
                    ui.vertical(|ui| {
                        ui.set_width(form_w);

                        ui.label(
                            RichText::new("账号登录")
                                .size(22.0)
                                .strong()
                                .color(p.text_primary),
                        );
                        ui.add_space(5.0);
                        ui.label(
                            RichText::new("登录成功后将由服务端自动下发信令与中继端口")
                                .size(12.0)
                                .color(p.text_muted),
                        );
                        ui.add_space(22.0);

                        ui.label(
                            RichText::new("服务器地址")
                                .size(12.5)
                                .color(p.text_secondary),
                        );
                        ui.add_space(5.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.server_host_edit)
                                .hint_text("请输入服务器 IP 或域名")
                                .desired_width(form_w)
                                .margin(Margin::symmetric(10.0, 7.5)),
                        );

                        ui.add_space(12.0);
                        ui.label(
                            RichText::new("登录认证端口（HTTP，默认 21115）")
                                .size(12.5)
                                .color(p.text_secondary),
                        );
                        ui.add_space(5.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.http_port_edit)
                                .hint_text("21115")
                                .desired_width(form_w)
                                .margin(Margin::symmetric(10.0, 7.5)),
                        );

                        ui.add_space(12.0);
                        ui.label(RichText::new("用户名").size(12.5).color(p.text_secondary));
                        ui.add_space(5.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.login_user_edit)
                                .hint_text("请输入用户名")
                                .desired_width(form_w)
                                .margin(Margin::symmetric(10.0, 7.5)),
                        );

                        ui.add_space(12.0);
                        ui.label(RichText::new("密码").size(12.5).color(p.text_secondary));
                        ui.add_space(5.0);
                        let pwd_resp = ui.add(
                            egui::TextEdit::singleline(&mut self.login_pass_edit)
                                .password(true)
                                .hint_text("请输入密码")
                                .desired_width(form_w)
                                .margin(Margin::symmetric(10.0, 7.5)),
                        );

                        let mut submit = false;
                        if pwd_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            submit = true;
                        }

                        if let Some(err) = auth_error {
                            ui.add_space(10.0);
                            ui.label(RichText::new(err).size(12.0).color(p.danger));
                        }

                        ui.add_space(22.0);

                        // 居中登录按钮 + 按钮内“登录”二字像素级水平垂直居中
                        let btn_w = 220.0_f32.min(form_w);
                        let btn_h = 40.0;
                        let btn_left_pad = ((form_w - btn_w) * 0.5).max(0.0);
                        ui.horizontal(|ui| {
                            ui.add_space(btn_left_pad);
                            let sense = if auth_loading {
                                Sense::hover()
                            } else {
                                Sense::click()
                            };
                            let (btn_rect, btn_resp) =
                                ui.allocate_exact_size(Vec2::new(btn_w, btn_h), sense);
                            let btn_bg = if auth_loading {
                                p.accent_disabled
                            } else if btn_resp.hovered() {
                                p.accent_hover
                            } else {
                                p.accent
                            };
                            ui.painter()
                                .rect_filled(btn_rect, Rounding::same(8.0), btn_bg);
                            let btn_txt = if auth_loading {
                                "正在登录..."
                            } else {
                                "登录"
                            };
                            ui.painter().text(
                                btn_rect.center(),
                                Align2::CENTER_CENTER,
                                btn_txt,
                                FontId::proportional(14.5),
                                Color32::WHITE,
                            );
                            if !auth_loading && btn_resp.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if !auth_loading && btn_resp.clicked() {
                                submit = true;
                            }
                        });

                        if submit && !auth_loading {
                            let host = self.server_host_edit.trim().to_string();
                            let http_p =
                                self.http_port_edit.trim().parse::<u16>().unwrap_or(21115);
                            let sig_p =
                                self.signal_port_edit.trim().parse::<u16>().unwrap_or(21116);
                            if host.is_empty()
                                || self.login_user_edit.trim().is_empty()
                                || self.login_pass_edit.is_empty()
                            {
                                self.shared.lock().unwrap().auth_error =
                                    Some("请完整填写服务器地址、用户名和密码".to_string());
                            } else {
                                let _ = self.cmd_tx.send(UiCommand::AccountLogin {
                                    server_host: host,
                                    http_port: http_p,
                                    signal_port: sig_p,
                                    username: self.login_user_edit.trim().to_string(),
                                    password: self.login_pass_edit.clone(),
                                });
                            }
                        }
                    });
                });
            });
    }

    fn render_caption_bar(&mut self, ui: &mut Ui, p: ThemePalette) {
        let bar_h = 36.0;
        let full_w = ui.available_width();
        let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(full_w, bar_h), Sense::hover());

        if self.active_view == MainView::Settings {
            let back_rect = Rect::from_min_size(
                Pos2::new(bar_rect.min.x + 18.0, bar_rect.min.y + 5.0),
                Vec2::new(70.0, 26.0),
            );
            let back_resp = ui.interact(back_rect, ui.id().with("cap_back"), Sense::click());
            if back_resp.hovered() {
                ui.painter()
                    .rect_filled(back_rect, Rounding::same(6.0), p.hover_bg);
            }
            draw_arrow_left_icon(
                ui.painter(),
                Pos2::new(back_rect.min.x + 14.0, back_rect.center().y),
                p.text_primary,
            );
            ui.painter().text(
                Pos2::new(back_rect.min.x + 27.0, back_rect.center().y),
                Align2::LEFT_CENTER,
                "返回",
                FontId::proportional(13.0),
                p.text_primary,
            );
            if back_resp.clicked() {
                self.close_settings();
            }
        }

        // Settings gear icon button in top-right (native Windows titlebar handles Minimize & Close)
        let set_rect = Rect::from_min_size(
            Pos2::new(bar_rect.max.x - 42.0, bar_rect.min.y + 4.0),
            Vec2::new(32.0, 28.0),
        );
        let in_settings = self.active_view == MainView::Settings;
        let set_resp = ui
            .interact(set_rect, ui.id().with("cap_settings"), Sense::click())
            .on_hover_text("设置与控制记录");
        let set_bg = if set_resp.is_pointer_button_down_on() {
            p.pressed_bg
        } else if set_resp.hovered() {
            p.hover_bg
        } else if in_settings {
            p.accent_tint
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect_filled(set_rect, Rounding::same(6.0), set_bg);
        draw_gear_icon(
            ui.painter(),
            set_rect.center(),
            6.2,
            if in_settings {
                p.accent
            } else {
                p.text_secondary
            },
        );
        if set_resp.clicked() {
            if in_settings {
                self.close_settings();
            } else {
                self.open_settings(None);
            }
        }
    }

    fn render_left_sidebar(&mut self, ui: &mut Ui, ctx: &Context, p: ThemePalette) {
        let (dev_name, sig_ok, srv_impl, incoming_info) = {
            let st = self.shared.lock().unwrap();
            let inc = st.incoming.as_ref().map(|i| {
                (
                    i.controller_name.clone(),
                    i.link_mode.label(),
                    i.auth_type_label.clone(),
                    i.local_owner_yielding,
                    i.started_at_instant.elapsed().as_secs(),
                )
            });
            (
                st.config.device_name.clone(),
                st.signal_connected,
                st.server_impl.clone(),
                inc,
            )
        };

        // Top quiet title area (38px, draggable, exact match to screenshot top-left)
        let (drag_rect, drag_resp) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 38.0), Sense::drag());
        if drag_resp.drag_started_by(PointerButton::Primary) {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        ui.painter().text(
            Pos2::new(drag_rect.min.x + 16.0, drag_rect.center().y),
            Align2::LEFT_CENTER,
            "远程控制",
            FontId::proportional(12.5),
            p.text_secondary,
        );

        // Open airy Profile Header (NO outer card border, exact match to screenshot)
        let (prof_rect, prof_resp) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 64.0), Sense::click());
        let av_center = Pos2::new(prof_rect.min.x + 36.0, prof_rect.center().y);
        ui.painter().circle_filled(av_center, 21.0, p.avatar_bg);
        if !p.is_dark {
            ui.painter().circle_stroke(
                av_center,
                21.0,
                Stroke::new(1.0_f32, Color32::from_rgb(236, 238, 242)),
            );
        }
        draw_star_emblem(ui.painter(), av_center, 11.0, p.accent);

        ui.painter().text(
            Pos2::new(prof_rect.min.x + 68.0, prof_rect.center().y - 9.0),
            Align2::LEFT_CENTER,
            truncate_text(&dev_name, 9),
            FontId::proportional(15.0),
            p.text_primary,
        );

        let sub_status = if sig_ok {
            if srv_impl.is_empty() {
                "在线"
            } else if srv_impl.eq_ignore_ascii_case("rust") {
                "在线 · Rust节点"
            } else {
                "在线 · Java节点"
            }
        } else {
            "连接中..."
        };
        ui.painter().text(
            Pos2::new(prof_rect.min.x + 68.0, prof_rect.center().y + 11.0),
            Align2::LEFT_CENTER,
            sub_status,
            FontId::proportional(11.5),
            p.text_muted,
        );

        // Subtle chevron '>' on far right
        draw_chevron_right(
            ui.painter(),
            Pos2::new(prof_rect.max.x - 18.0, prof_rect.center().y),
            p.text_muted,
        );
        if prof_resp.on_hover_text("查看本机设备详情").clicked() {
            self.active_view = MainView::DeviceList;
            self.last_main_view = MainView::DeviceList;
            self.selected_device = SelectedDeviceItem::LocalSelf;
            let _ = self.cmd_tx.send(UiCommand::RefreshOnlinePeers);
        }

        // Sidebar Navigation Items + Bottom Security Footer
        Frame::none()
            .inner_margin(Margin {
                left: 12.0,
                right: 12.0,
                top: 12.0,
                bottom: 0.0,
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_height(ui.available_height());

                if sidebar_nav_item(
                    ui,
                    "远程协助",
                    self.active_view == MainView::RemoteAssist,
                    NavIconKind::Assist,
                    p,
                )
                .clicked()
                {
                    self.active_view = MainView::RemoteAssist;
                    self.last_main_view = MainView::RemoteAssist;
                }
                ui.add_space(6.0);
                if sidebar_nav_item(
                    ui,
                    "设备列表",
                    self.active_view == MainView::DeviceList,
                    NavIconKind::Devices,
                    p,
                )
                .clicked()
                {
                    self.active_view = MainView::DeviceList;
                    self.last_main_view = MainView::DeviceList;
                    let _ = self.cmd_tx.send(UiCommand::RefreshOnlinePeers);
                }

                // Bottom area
                ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                    // Bottom security strip (42px, exact match to screenshot: green shield + text + lock icon)
                    let (foot_rect, _) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), 42.0),
                        Sense::hover(),
                    );
                    ui.painter().line_segment(
                        [
                            Pos2::new(foot_rect.min.x - 12.0, foot_rect.min.y),
                            Pos2::new(foot_rect.max.x + 12.0, foot_rect.min.y),
                        ],
                        Stroke::new(1.0_f32, p.border),
                    );
                    draw_shield_check_icon(
                        ui.painter(),
                        Pos2::new(foot_rect.min.x + 8.0, foot_rect.center().y),
                        if sig_ok { p.ok } else { p.warn },
                    );
                    ui.painter().text(
                        Pos2::new(foot_rect.min.x + 22.0, foot_rect.center().y),
                        Align2::LEFT_CENTER,
                        if sig_ok {
                            "已连接安全加密链路"
                        } else {
                            "正在连接加密链路..."
                        },
                        FontId::proportional(11.5),
                        p.text_muted,
                    );
                    draw_padlock_icon(
                        ui.painter(),
                        Pos2::new(foot_rect.max.x - 10.0, foot_rect.center().y),
                        p.text_muted,
                    );

                    // Account strip above security footer
                    let cur_user = self.shared.lock().unwrap().config.auth_username.clone();
                    if !cur_user.is_empty() {
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("账号：{}", truncate_text(&cur_user, 9)))
                                    .size(11.5)
                                    .color(p.text_secondary),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if link_btn(ui, "退出", p.danger).clicked() {
                                    self.login_pass_edit.clear();
                                    let _ = self.cmd_tx.send(UiCommand::AccountLogout);
                                }
                            });
                        });
                    }

                    // Subtle sidebar hint when controlled (full collapsible card is fixed at bottom-right of screen)
                    if let Some((ctrl_name, _, _, _, _)) = incoming_info {
                        ui.add_space(6.0);
                        Frame::none()
                            .fill(p.danger_bg)
                            .rounding(Rounding::same(6.0))
                            .stroke(Stroke::new(1.0_f32, p.danger))
                            .inner_margin(Margin::symmetric(8.0, 5.0))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    let (dr, _) =
                                        ui.allocate_exact_size(Vec2::splat(7.0), Sense::hover());
                                    ui.painter().circle_filled(dr.center(), 3.2, p.danger);
                                    ui.label(
                                        RichText::new(format!(
                                            "被控中：{}",
                                            truncate_text(&ctrl_name, 8)
                                        ))
                                        .size(11.0)
                                        .color(p.danger),
                                    );
                                });
                            });
                    }
                });
            });
    }

    // ==================== Tab 1: 远程协助 (1:1 Screenshot Layout) ====================
    fn render_remote_assist_view(&mut self, ui: &mut Ui, p: ThemePalette) {
        let (my_id_fmt, one_time_code, has_perm, connecting_hint, mut force_relay, recent_devs) = {
            let st = self.shared.lock().unwrap();
            (
                AppConfig::format_device_id(&st.config.device_id),
                st.config.one_time_code.clone(),
                st.config.has_permanent_code(),
                st.connecting_hint.clone(),
                st.config.force_relay,
                st.config.saved_devices.clone(),
            )
        };

        Frame::none()
            .fill(p.canvas_bg)
            .inner_margin(Margin {
                left: 46.0,
                right: 46.0,
                top: 30.0,
                bottom: 20.0,
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_height(ui.available_height());

                // -------- Section 1: 允许控制本设备 --------
                ui.label(
                    RichText::new("允许控制本设备")
                        .size(19.0)
                        .color(p.text_primary),
                );
                ui.add_space(22.0);

                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;

                    // Left: 本设备识别码 + Giant Numbers + Copy Icon
                    ui.allocate_ui_with_layout(
                        Vec2::new(248.0, 68.0),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            ui.label(
                                RichText::new("本设备识别码")
                                    .size(12.5)
                                    .color(p.text_muted),
                            );
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                ui.label(
                                    RichText::new(&my_id_fmt)
                                        .size(29.0)
                                        .color(p.text_primary),
                                );
                                if flat_icon_btn(ui, IconBtnKind::Copy, "复制本设备识别码", p)
                                    .clicked()
                                {
                                    ui.ctx().copy_text(my_id_fmt.clone());
                                    self.shared
                                        .lock()
                                        .unwrap()
                                        .push_toast("已复制本机识别码到剪贴板");
                                }
                            });
                        },
                    );

                    // Thin vertical divider centered on the code line (exact screenshot detail)
                    let (div_rect, _) = ui.allocate_exact_size(Vec2::new(28.0, 66.0), Sense::hover());
                    ui.painter().line_segment(
                        [
                            Pos2::new(div_rect.min.x + 4.0, div_rect.min.y + 28.0),
                            Pos2::new(div_rect.min.x + 4.0, div_rect.min.y + 58.0),
                        ],
                        Stroke::new(1.0_f32, p.border),
                    );

                    // Right: 单次验证码 ⌄ + Dots/Digits + Eye + Refresh
                    ui.allocate_ui_with_layout(
                        Vec2::new(220.0, 68.0),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                let hdr_resp = ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(if has_perm {
                                                "单次验证码 ▼  (已设长期)"
                                            } else {
                                                "单次验证码 ▼"
                                            })
                                            .size(12.5)
                                            .color(p.text_muted),
                                        )
                                        .frame(false),
                                    )
                                    .on_hover_text("点击刷新单次验证码或配置长期验证码");
                                if hdr_resp.clicked() {
                                    self.code_menu_open = !self.code_menu_open;
                                }
                            });

                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                if self.show_one_time_code {
                                    ui.label(
                                        RichText::new(&one_time_code)
                                            .size(25.0)
                                            .monospace()
                                            .color(p.text_primary),
                                    );
                                } else {
                                    // Crisp vector 6-dot password display (exact screenshot look!)
                                    let (dots_rect, _) =
                                        ui.allocate_exact_size(Vec2::new(82.0, 32.0), Sense::hover());
                                    for i in 0..6 {
                                        let cx = dots_rect.min.x + 6.0 + (i as f32) * 13.5;
                                        let cy = dots_rect.center().y;
                                        ui.painter().circle_filled(
                                            Pos2::new(cx, cy),
                                            3.6,
                                            p.text_primary,
                                        );
                                    }
                                }

                                if flat_icon_btn(
                                    ui,
                                    if self.show_one_time_code {
                                        IconBtnKind::Eye
                                    } else {
                                        IconBtnKind::EyeOff
                                    },
                                    if self.show_one_time_code {
                                        "隐藏单次验证码"
                                    } else {
                                        "显示单次验证码"
                                    },
                                    p,
                                )
                                .clicked()
                                {
                                    self.show_one_time_code = !self.show_one_time_code;
                                }

                                if flat_icon_btn(ui, IconBtnKind::Refresh, "立即刷新单次验证码", p)
                                    .clicked()
                                {
                                    let mut st = self.shared.lock().unwrap();
                                    st.config.rotate_one_time_code();
                                    let cfg = st.config.clone();
                                    st.push_toast("已生成新的单次验证码");
                                    drop(st);
                                    self.save_current_config(&cfg);
                                }
                            });
                        },
                    );
                });

                // Optional clean inline action strip when clicking "单次验证码 ▾"
                if self.code_menu_open {
                    ui.add_space(6.0);
                    Frame::none()
                        .fill(p.surface_subtle)
                        .rounding(Rounding::same(6.0))
                        .inner_margin(Margin::symmetric(12.0, 6.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                if link_btn(ui, "复制识别码和验证码", p.accent).clicked() {
                                    let txt = format!(
                                        "识别码：{my_id_fmt}\n单次验证码：{one_time_code}"
                                    );
                                    ui.ctx().copy_text(txt);
                                    self.shared
                                        .lock()
                                        .unwrap()
                                        .push_toast("已复制识别码和单次验证码");
                                    self.code_menu_open = false;
                                }
                                ui.label(RichText::new("|").color(p.border));
                                if link_btn(ui, "设置 / 修改长期验证码", p.accent).clicked() {
                                    self.perm_code_input.clear();
                                    self.perm_code_modal_open = true;
                                    self.code_menu_open = false;
                                }
                                ui.label(RichText::new("|").color(p.border));
                                if link_btn(ui, "刷新单次码", p.text_secondary).clicked() {
                                    let mut st = self.shared.lock().unwrap();
                                    st.config.rotate_one_time_code();
                                    let cfg = st.config.clone();
                                    st.push_toast("已刷新单次验证码");
                                    drop(st);
                                    self.save_current_config(&cfg);
                                    self.code_menu_open = false;
                                }
                            });
                        });
                    ui.add_space(26.0);
                } else {
                    ui.add_space(52.0);
                }

                // -------- Section 2: 远程控制设备 --------
                ui.label(
                    RichText::new("远程控制设备")
                        .size(19.0)
                        .color(p.text_primary),
                );
                ui.add_space(18.0);

                // Signature Unified Rounded Input Box + Connect Button (EXACT screenshot layout!)
                let mut trigger_connect = false;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;

                    let box_w = 376.0;
                    let box_h = 42.0;

                    Frame::none()
                        .fill(p.input_bg)
                        .stroke(Stroke::new(1.2_f32, p.accent))
                        .rounding(Rounding::same(7.0))
                        .inner_margin(Margin::symmetric(12.0, 0.0))
                        .show(ui, |ui| {
                            ui.set_width(box_w - 24.0);
                            ui.set_height(box_h);
                            ui.horizontal_centered(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.partner_id_input)
                                        .frame(false)
                                        .hint_text(
                                            RichText::new("请输入伙伴识别码")
                                                .size(13.5)
                                                .color(p.text_muted),
                                        )
                                        .desired_width(168.0)
                                        .font(FontId::proportional(14.0)),
                                );

                                // Subtle small dash separator just like screenshot
                                ui.label(RichText::new("—").size(12.0).color(p.border));

                                let code_resp = ui.add(
                                    egui::TextEdit::singleline(&mut self.partner_code_input)
                                        .password(!self.show_partner_code)
                                        .frame(false)
                                        .hint_text(
                                            RichText::new("验证码（可为空）")
                                                .size(13.5)
                                                .color(p.text_muted),
                                        )
                                        .desired_width(124.0)
                                        .font(FontId::proportional(14.0)),
                                );
                                if flat_icon_btn(
                                    ui,
                                    if self.show_partner_code {
                                        IconBtnKind::Eye
                                    } else {
                                        IconBtnKind::EyeOff
                                    },
                                    if self.show_partner_code {
                                        "隐藏验证码"
                                    } else {
                                        "显示验证码"
                                    },
                                    p,
                                )
                                .clicked()
                                {
                                    self.show_partner_code = !self.show_partner_code;
                                }
                                if code_resp.lost_focus()
                                    && ui.input(|i| i.key_pressed(Key::Enter))
                                    && connecting_hint.is_none()
                                    && self.shared.lock().unwrap().viewer.is_none()
                                {
                                    trigger_connect = true;
                                }
                            });
                        });

                    // Connect Button (soft muted tint when empty, vibrant accent when filled!)
                    let has_id = !AppConfig::normalize_device_id(&self.partner_id_input).is_empty();
                    let (btn_rect, btn_resp) =
                        ui.allocate_exact_size(Vec2::new(116.0, box_h), Sense::click());
                    let btn_bg = if !has_id {
                        p.accent_disabled
                    } else if btn_resp.hovered() {
                        p.accent_hover
                    } else {
                        p.accent
                    };
                    ui.painter()
                        .rect_filled(btn_rect, Rounding::same(7.0), btn_bg);
                    ui.painter().text(
                        btn_rect.center(),
                        Align2::CENTER_CENTER,
                        "连接",
                        FontId::proportional(14.0),
                        Color32::WHITE,
                    );
                    if btn_resp.clicked() {
                        trigger_connect = true;
                    }
                });

                if trigger_connect {
                    let _ = self.cmd_tx.send(UiCommand::StartRemoteControl {
                        target_id: self.partner_id_input.clone(),
                        raw_code: self.partner_code_input.clone(),
                    });
                }

                // Radio Mode Row (exact style from screenshot: ◉ 远程桌面 (P2P优先)   ○ 强制中继)
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 22.0;
                    if custom_radio_item(ui, "远程桌面 (P2P优先)", !force_relay, p).clicked() {
                        force_relay = false;
                        let mut st = self.shared.lock().unwrap();
                        st.config.force_relay = false;
                        let saved = st.config.clone();
                        drop(st);
                        self.save_current_config(&saved);
                    }
                    if custom_radio_item(ui, "强制中继模式", force_relay, p).clicked() {
                        force_relay = true;
                        let mut st = self.shared.lock().unwrap();
                        st.config.force_relay = true;
                        let saved = st.config.clone();
                        drop(st);
                        self.save_current_config(&saved);
                    }
                });

                if let Some(hint) = connecting_hint {
                    ui.add_space(12.0);
                    Frame::none()
                        .fill(p.accent_tint)
                        .rounding(Rounding::same(6.0))
                        .inner_margin(Margin::symmetric(12.0, 6.0))
                        .show(ui, |ui| {
                            ui.label(RichText::new(hint).size(12.0).color(p.accent));
                        });
                }

                // Recent / Saved Partner ID Chips (exact style: rounded gray pills 148 194 996)
                ui.add_space(26.0);
                if !recent_devs.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(14.0, 10.0);
                        for dev in recent_devs.iter().take(6) {
                            let fmt_id = AppConfig::format_device_id(&dev.device_id);
                            let (chip_rect, chip_resp) =
                                ui.allocate_exact_size(Vec2::new(142.0, 36.0), Sense::click());
                            let bg = if chip_resp.hovered() {
                                p.hover_bg
                            } else {
                                p.surface_subtle
                            };
                            ui.painter()
                                .rect_filled(chip_rect, Rounding::same(6.0), bg);
                            ui.painter().text(
                                Pos2::new(chip_rect.min.x + 12.0, chip_rect.center().y),
                                Align2::LEFT_CENTER,
                                &fmt_id,
                                FontId::proportional(13.5),
                                p.text_primary,
                            );
                            if chip_resp
                                .on_hover_text(format!("{}（点击填入）", dev.alias))
                                .clicked()
                            {
                                self.partner_id_input = fmt_id;
                                if !dev.saved_code.is_empty() {
                                    self.partner_code_input = dev.saved_code.clone();
                                }
                            }
                        }
                    });
                } else {
                    ui.label(
                        RichText::new("连接过的伙伴设备将自动显示在此处，方便下次一键填入")
                            .size(12.0)
                            .color(p.text_muted),
                    );
                }
            });
    }

    // ==================== Tab 2: 设备列表 (1:1 Screenshot 1 Layout) ====================
    fn render_device_list_view(&mut self, ui: &mut Ui, p: ThemePalette) {
        let (cfg_snap, online_map, account_devices) = {
            let st = self.shared.lock().unwrap();
            (
                st.config.clone(),
                st.online_peers.clone(),
                st.account_devices.clone(),
            )
        };

        let avail_h = ui.available_height();
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;

            // Middle Column: Search + Tree (264px)
            ui.allocate_ui_with_layout(
                Vec2::new(264.0, avail_h),
                Layout::top_down(Align::LEFT),
                |ui| {
                    Frame::none()
                        .inner_margin(Margin {
                            left: 16.0,
                            right: 14.0,
                            top: 4.0,
                            bottom: 12.0,
                        })
                        .show(ui, |ui| {
                            // Search bar + two circular gray buttons (exact screenshot 1!)
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 7.0;
                                Frame::none()
                                    .fill(p.input_bg)
                                    .stroke(Stroke::new(1.0_f32, p.input_border))
                                    .rounding(Rounding::same(6.0))
                                    .inner_margin(Margin::symmetric(9.0, 5.0))
                                    .show(ui, |ui| {
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.device_search)
                                                .frame(false)
                                                .hint_text(
                                                    RichText::new("搜索设备名/识别码/备注")
                                                        .size(12.0)
                                                        .color(p.text_muted),
                                                )
                                                .desired_width(146.0),
                                        );
                                    });

                                if circle_icon_btn(ui, IconBtnKind::Refresh, "刷新设备与在线状态", p)
                                    .clicked()
                                {
                                    let _ = self.cmd_tx.send(UiCommand::RefreshOnlinePeers);
                                    let _ = self.cmd_tx.send(UiCommand::RefreshAccountDevices);
                                }
                                if circle_icon_btn(ui, IconBtnKind::Plus, "添加伙伴设备", p)
                                    .clicked()
                                {
                                    self.new_dev_id.clear();
                                    self.new_dev_alias.clear();
                                    self.new_dev_remark.clear();
                                    self.new_dev_code.clear();
                                    self.add_device_modal_open = true;
                                }
                            });

                            ui.add_space(16.0);

                            let kw = self.device_search.trim().to_lowercase();
                            let filtered_partners: Vec<&SavedDevice> = cfg_snap
                                .saved_devices
                                .iter()
                                .filter(|d| {
                                    kw.is_empty()
                                        || d.device_id.contains(&kw)
                                        || d.alias.to_lowercase().contains(&kw)
                                        || d.remark.to_lowercase().contains(&kw)
                                })
                                .collect();

                            ScrollArea::vertical()
                                .id_salt("sun_device_tree")
                                .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
                                .show(ui, |ui| {
                                    // Group 1: 识别码设备
                                    let grp1 = format!(
                                        "{}  识别码设备 ({})",
                                        if self.group_id_devices_open { "▾" } else { "▸" },
                                        filtered_partners.len()
                                    );
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(grp1)
                                                    .size(12.5)
                                                    .color(p.text_secondary),
                                            )
                                            .frame(false),
                                        )
                                        .clicked()
                                    {
                                        self.group_id_devices_open = !self.group_id_devices_open;
                                    }
                                    ui.add_space(4.0);

                                    if self.group_id_devices_open {
                                        for dev in &filtered_partners {
                                            let is_sel = self.selected_device
                                                == SelectedDeviceItem::Partner(
                                                    dev.device_id.clone(),
                                                );
                                            let is_online = online_map.contains_key(&dev.device_id);
                                            let resp = device_tree_row(
                                                ui,
                                                &dev.alias,
                                                None,
                                                is_online,
                                                is_sel,
                                                p,
                                            );
                                            if resp.clicked() {
                                                self.selected_device =
                                                    SelectedDeviceItem::Partner(
                                                        dev.device_id.clone(),
                                                    );
                                            }
                                            if resp.double_clicked() && !dev.saved_code.is_empty() {
                                                let _ = self.cmd_tx.send(
                                                    UiCommand::StartRemoteControl {
                                                        target_id: dev.device_id.clone(),
                                                        raw_code: dev.saved_code.clone(),
                                                    },
                                                );
                                            }
                                            ui.add_space(2.0);
                                        }
                                    }

                                    ui.add_space(10.0);

                                    // Group 2: 我的设备（本机 + 同账号下所有其他设备）
                                    let filtered_account_others: Vec<&AccountDeviceItem> =
                                        account_devices
                                            .iter()
                                            .filter(|d| {
                                                d.device_id != cfg_snap.device_id
                                                    && (kw.is_empty()
                                                        || d.device_id.contains(&kw)
                                                        || d.device_name
                                                            .to_lowercase()
                                                            .contains(&kw)
                                                        || d.remark.to_lowercase().contains(&kw))
                                            })
                                            .collect();
                                    let my_total = 1 + filtered_account_others.len();
                                    let grp2 = format!(
                                        "{}  我的设备 ({})",
                                        if self.group_my_devices_open { "▾" } else { "▸" },
                                        my_total
                                    );
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(grp2)
                                                    .size(12.5)
                                                    .color(p.text_secondary),
                                            )
                                            .frame(false),
                                        )
                                        .clicked()
                                    {
                                        self.group_my_devices_open = !self.group_my_devices_open;
                                    }
                                    ui.add_space(4.0);

                                    if self.group_my_devices_open {
                                        let self_sel =
                                            self.selected_device == SelectedDeviceItem::LocalSelf;
                                        if device_tree_row(
                                            ui,
                                            &cfg_snap.device_name,
                                            Some("本机"),
                                            true,
                                            self_sel,
                                            p,
                                        )
                                        .clicked()
                                        {
                                            self.selected_device = SelectedDeviceItem::LocalSelf;
                                        }
                                        ui.add_space(2.0);

                                        for dev in &filtered_account_others {
                                            let is_sel = self.selected_device
                                                == SelectedDeviceItem::AccountDevice(
                                                    dev.device_id.clone(),
                                                );
                                            let label = if dev.remark.is_empty() {
                                                dev.device_name.clone()
                                            } else {
                                                format!("{} ({})", dev.device_name, dev.remark)
                                            };
                                            let badge = if !dev.enabled {
                                                Some("已封禁")
                                            } else {
                                                None
                                            };
                                            let resp = device_tree_row(
                                                ui,
                                                &label,
                                                badge,
                                                dev.online && dev.enabled,
                                                is_sel,
                                                p,
                                            );
                                            if resp.clicked() {
                                                self.selected_device =
                                                    SelectedDeviceItem::AccountDevice(
                                                        dev.device_id.clone(),
                                                    );
                                                self.editing_account_remark = None;
                                                self.account_connect_code = cfg_snap
                                                    .saved_devices
                                                    .iter()
                                                    .find(|s| s.device_id == dev.device_id)
                                                    .map(|s| s.saved_code.clone())
                                                    .unwrap_or_default();
                                            }
                                            if resp.double_clicked() && dev.online && dev.enabled {
                                                let saved_code = cfg_snap
                                                    .saved_devices
                                                    .iter()
                                                    .find(|s| s.device_id == dev.device_id)
                                                    .map(|s| s.saved_code.clone())
                                                    .unwrap_or_default();
                                                let _ = self.cmd_tx.send(
                                                    UiCommand::StartRemoteControl {
                                                        target_id: dev.device_id.clone(),
                                                        raw_code: saved_code,
                                                    },
                                                );
                                            }
                                            ui.add_space(2.0);
                                        }
                                    }
                                });
                        });
                },
            );

            // Clean 1px vertical hairline divider
            let (div_rect, _) = ui.allocate_exact_size(Vec2::new(1.0, avail_h), Sense::hover());
            ui.painter().line_segment(
                [div_rect.left_top(), div_rect.left_bottom()],
                Stroke::new(1.0_f32, p.border),
            );

            // Right Inspector Column (335px, pure airy typography matching screenshot 1)
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), avail_h),
                Layout::top_down(Align::LEFT),
                |ui| {
                    Frame::none()
                        .inner_margin(Margin {
                            left: 26.0,
                            right: 24.0,
                            top: 8.0,
                            bottom: 14.0,
                        })
                        .show(ui, |ui| {
                            ScrollArea::vertical()
                                .id_salt("sun_device_inspector")
                                .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
                                .show(ui, |ui| match self.selected_device.clone() {
                                    SelectedDeviceItem::LocalSelf => {
                                        self.render_local_device_inspector(ui, &cfg_snap, p)
                                    }
                                    SelectedDeviceItem::AccountDevice(did) => self
                                        .render_account_device_inspector(
                                            ui,
                                            &did,
                                            &account_devices,
                                            &cfg_snap,
                                            p,
                                        ),
                                    SelectedDeviceItem::Partner(pid) => self
                                        .render_partner_device_inspector(
                                            ui,
                                            &pid,
                                            &cfg_snap,
                                            &online_map,
                                            p,
                                        ),
                                });
                        });
                },
            );
        });
    }

    fn render_local_device_inspector(
        &mut self,
        ui: &mut Ui,
        cfg_snap: &AppConfig,
        p: ThemePalette,
    ) {
        ui.label(
            RichText::new("当前设备")
                .size(14.5)
                .strong()
                .color(p.text_primary),
        );
        ui.add_space(16.0);

        // Row: 设备名
        let mut commit_name: Option<String> = None;
        ui.horizontal(|ui| {
            ui.label(RichText::new("设备名").size(13.0).color(p.text_secondary));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some(buf) = &mut self.editing_local_name {
                    if link_btn(ui, "保存", p.accent).clicked() {
                        commit_name = Some(buf.trim().to_string());
                    }
                    ui.add(
                        egui::TextEdit::singleline(buf)
                            .desired_width(130.0)
                            .margin(Margin::symmetric(6.0, 3.0)),
                    );
                } else {
                    if flat_icon_btn(ui, IconBtnKind::Edit, "修改设备名", p).clicked() {
                        self.editing_local_name = Some(cfg_snap.device_name.clone());
                    }
                    ui.label(
                        RichText::new(&cfg_snap.device_name)
                            .size(13.0)
                            .color(p.text_primary),
                    );
                }
            });
        });
        if let Some(new_name) = commit_name {
            if !new_name.is_empty() {
                let mut st = self.shared.lock().unwrap();
                st.config.device_name = new_name;
                let saved = st.config.clone();
                drop(st);
                self.save_current_config(&saved);
                let _ = self.cmd_tx.send(UiCommand::ReconnectSignal);
            }
            self.editing_local_name = None;
        }
        ui.add_space(12.0);

        // Row: 备注
        let mut commit_remark: Option<String> = None;
        ui.horizontal(|ui| {
            ui.label(RichText::new("备注").size(13.0).color(p.text_secondary));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some(buf) = &mut self.editing_local_remark {
                    if link_btn(ui, "保存", p.accent).clicked() {
                        commit_remark = Some(buf.trim().to_string());
                    }
                    ui.add(
                        egui::TextEdit::singleline(buf)
                            .desired_width(130.0)
                            .margin(Margin::symmetric(6.0, 3.0)),
                    );
                } else {
                    if flat_icon_btn(ui, IconBtnKind::Edit, "设置备注", p).clicked() {
                        self.editing_local_remark = Some(cfg_snap.remark.clone());
                    }
                    let txt = if cfg_snap.remark.is_empty() {
                        "设置备注"
                    } else {
                        &cfg_snap.remark
                    };
                    ui.label(RichText::new(txt).size(13.0).color(p.text_muted));
                }
            });
        });
        if let Some(new_remark) = commit_remark {
            let dev_id = cfg_snap.device_id.clone();
            let mut st = self.shared.lock().unwrap();
            st.config.remark = new_remark.clone();
            let saved = st.config.clone();
            drop(st);
            self.save_current_config(&saved);
            let _ = self.cmd_tx.send(UiCommand::UpdateAccountDeviceRemark {
                device_id: dev_id,
                remark: new_remark,
            });
            self.editing_local_remark = None;
        }
        ui.add_space(12.0);

        // Row: 本机识别码
        ui.horizontal(|ui| {
            ui.label(RichText::new("识别码").size(13.0).color(p.text_secondary));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let fmt_id = AppConfig::format_device_id(&cfg_snap.device_id);
                if flat_icon_btn(ui, IconBtnKind::Copy, "复制识别码", p).clicked() {
                    ui.ctx().copy_text(fmt_id.clone());
                    self.shared
                        .lock()
                        .unwrap()
                        .push_toast("已复制本机识别码到剪贴板");
                }
                ui.label(RichText::new(fmt_id).size(13.0).color(p.text_primary));
            });
        });

        ui.add_space(28.0);
        ui.label(
            RichText::new("无人值守")
                .size(14.5)
                .strong()
                .color(p.text_primary),
        );
        ui.add_space(16.0);

        // Row: 单次验证码
        ui.horizontal(|ui| {
            ui.label(RichText::new("单次验证码").size(13.0).color(p.text_secondary));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if link_btn(ui, "刷新", p.accent).clicked() {
                    let mut st = self.shared.lock().unwrap();
                    st.config.rotate_one_time_code();
                    let saved = st.config.clone();
                    st.push_toast("已生成新的单次验证码");
                    drop(st);
                    self.save_current_config(&saved);
                }
                if flat_icon_btn(
                    ui,
                    if self.show_one_time_code {
                        IconBtnKind::Eye
                    } else {
                        IconBtnKind::EyeOff
                    },
                    if self.show_one_time_code {
                        "隐藏单次验证码"
                    } else {
                        "显示单次验证码"
                    },
                    p,
                )
                .clicked()
                {
                    self.show_one_time_code = !self.show_one_time_code;
                }
                if self.show_one_time_code {
                    ui.label(
                        RichText::new(&cfg_snap.one_time_code)
                            .size(13.0)
                            .monospace()
                            .color(p.text_primary),
                    );
                } else {
                    let (dots_rect, _) =
                        ui.allocate_exact_size(Vec2::new(54.0, 20.0), Sense::hover());
                    for i in 0..6 {
                        let cx = dots_rect.min.x + 4.0 + (i as f32) * 9.0;
                        let cy = dots_rect.center().y;
                        ui.painter()
                            .circle_filled(Pos2::new(cx, cy), 2.5, p.text_primary);
                    }
                }
            });
        });
        ui.add_space(12.0);

        // Row: 长期验证码 (exact red/accent clickable text from screenshot 1!)
        ui.horizontal(|ui| {
            ui.label(RichText::new("长期验证码").size(13.0).color(p.text_secondary));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let txt = if cfg_snap.has_permanent_code() {
                    "已设置"
                } else {
                    "未设置"
                };
                if link_btn(ui, txt, p.accent)
                    .on_hover_text("点击设置或清除长期验证码")
                    .clicked()
                {
                    self.perm_code_input.clear();
                    self.perm_code_modal_open = true;
                }
            });
        });
        ui.add_space(12.0);

        // Row: 同账号免密直连（方案 B 开关）
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("同账号免密直连")
                    .size(13.0)
                    .color(p.text_secondary),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let txt = if cfg_snap.allow_same_owner_direct_connect {
                    "已开启"
                } else {
                    "已关闭"
                };
                if link_btn(ui, txt, p.accent)
                    .on_hover_text("开启后，同一登录账号下的其他设备可直接发起远控，无需输入验证码")
                    .clicked()
                {
                    let next = !cfg_snap.allow_same_owner_direct_connect;
                    let mut st = self.shared.lock().unwrap();
                    st.config.allow_same_owner_direct_connect = next;
                    let saved = st.config.clone();
                    st.push_toast(if next {
                        "已开启同账号设备免密直连"
                    } else {
                        "已关闭同账号免密直连（需验证码连接）"
                    });
                    drop(st);
                    self.save_current_config(&saved);
                }
            });
        });
        ui.add_space(12.0);

        // Row: 开机自启动
        ui.horizontal(|ui| {
            ui.label(RichText::new("开机自启动").size(13.0).color(p.text_secondary));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let txt = if cfg_snap.auto_start {
                    "已开启"
                } else {
                    "未开启"
                };
                if link_btn(ui, txt, p.accent)
                    .on_hover_text("点击切换 Windows 开机自启动")
                    .clicked()
                {
                    self.toggle_autostart(!cfg_snap.auto_start);
                }
            });
        });

        ui.add_space(28.0);
        ui.label(
            RichText::new("防抢占保护")
                .size(14.5)
                .strong()
                .color(p.text_primary),
        );
        ui.add_space(16.0);

        ui.horizontal(|ui| {
            ui.label(RichText::new("本机键鼠优先").size(13.0).color(p.text_secondary));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let txt = if cfg_snap.local_input_priority {
                    "已开启"
                } else {
                    "已关闭"
                };
                if link_btn(ui, txt, p.accent)
                    .on_hover_text("本机移动鼠标或按键时自动屏蔽控制端输入")
                    .clicked()
                {
                    let mut st = self.shared.lock().unwrap();
                    st.config.local_input_priority = !cfg_snap.local_input_priority;
                    let saved = st.config.clone();
                    drop(st);
                    self.save_current_config(&saved);
                }
            });
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("礼让恢复冷却").size(13.0).color(p.text_secondary));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{:.1} 秒", cfg_snap.local_priority_hold_ms as f32 / 1000.0))
                        .size(13.0)
                        .color(p.text_muted),
                );
            });
        });
    }

    fn render_account_device_inspector(
        &mut self,
        ui: &mut Ui,
        device_id: &str,
        account_devices: &[AccountDeviceItem],
        _cfg_snap: &AppConfig,
        p: ThemePalette,
    ) {
        let Some(dev) = account_devices.iter().find(|d| d.device_id == device_id) else {
            self.selected_device = SelectedDeviceItem::LocalSelf;
            return;
        };

        ui.horizontal(|ui| {
            ui.label(
                RichText::new("同账号设备")
                    .size(14.5)
                    .strong()
                    .color(p.text_primary),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !dev.enabled {
                    status_pill(ui, "已封禁", p.danger, p.danger_bg);
                } else if dev.online {
                    status_pill(ui, "在线", p.ok, p.ok_bg);
                } else {
                    status_pill(ui, "离线", p.text_muted, p.hover_bg);
                }
            });
        });
        ui.add_space(16.0);

        // Row: 设备名
        ui.horizontal(|ui| {
            ui.label(RichText::new("设备名").size(13.0).color(p.text_secondary));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(&dev.device_name)
                        .size(13.0)
                        .color(p.text_primary),
                );
            });
        });
        ui.add_space(12.0);

        // Row: 识别码
        ui.horizontal(|ui| {
            ui.label(RichText::new("识别码").size(13.0).color(p.text_secondary));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let fmt_id = AppConfig::format_device_id(&dev.device_id);
                if flat_icon_btn(ui, IconBtnKind::Copy, "复制识别码", p).clicked() {
                    ui.ctx().copy_text(fmt_id.clone());
                    self.shared
                        .lock()
                        .unwrap()
                        .push_toast("已复制设备识别码到剪贴板");
                }
                ui.label(RichText::new(fmt_id).size(13.0).color(p.text_primary));
            });
        });
        ui.add_space(12.0);

        // Row: 系统
        if !dev.os_name.is_empty() {
            ui.horizontal(|ui| {
                ui.label(RichText::new("系统").size(13.0).color(p.text_secondary));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(&dev.os_name)
                            .size(13.0)
                            .color(p.text_primary),
                    );
                });
            });
            ui.add_space(12.0);
        }

        // Row: 备注（支持直接修改并同步至服务端）
        let mut commit_remark: Option<String> = None;
        ui.horizontal(|ui| {
            ui.label(RichText::new("备注").size(13.0).color(p.text_secondary));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let is_editing = self
                    .editing_account_remark
                    .as_ref()
                    .map(|(id, _)| id == device_id)
                    .unwrap_or(false);
                if is_editing {
                    if let Some((_, buf)) = &mut self.editing_account_remark {
                        if link_btn(ui, "保存", p.accent).clicked() {
                            commit_remark = Some(buf.trim().to_string());
                        }
                        ui.add(
                            egui::TextEdit::singleline(buf)
                                .desired_width(136.0)
                                .margin(Margin::symmetric(6.0, 3.0)),
                        );
                    }
                } else {
                    if flat_icon_btn(ui, IconBtnKind::Edit, "修改设备备注", p).clicked() {
                        self.editing_account_remark =
                            Some((device_id.to_string(), dev.remark.clone()));
                    }
                    let txt = if dev.remark.is_empty() {
                        "设置备注"
                    } else {
                        &dev.remark
                    };
                    ui.label(RichText::new(txt).size(13.0).color(p.text_muted));
                }
            });
        });
        if let Some(new_rm) = commit_remark {
            let _ = self.cmd_tx.send(UiCommand::UpdateAccountDeviceRemark {
                device_id: device_id.to_string(),
                remark: new_rm,
            });
            self.editing_account_remark = None;
        }

        ui.add_space(24.0);
        ui.label(
            RichText::new("快速连接")
                .size(14.5)
                .strong()
                .color(p.text_primary),
        );
        ui.add_space(10.0);
        ui.label(
            RichText::new("若对方已开启「同账号免密直连」，可留空验证码直接连接")
                .size(11.5)
                .color(p.text_muted),
        );
        ui.add_space(8.0);
        ui.add(
            egui::TextEdit::singleline(&mut self.account_connect_code)
                .password(true)
                .hint_text("验证码（开启同账号免密可留空）")
                .desired_width(ui.available_width())
                .margin(Margin::symmetric(10.0, 7.0)),
        );
        ui.add_space(12.0);

        let can_connect = dev.online && dev.enabled;
        ui.add_enabled_ui(can_connect, |ui| {
            if primary_btn(
                ui,
                if can_connect {
                    "发起远程控制"
                } else {
                    "设备当前不可连接"
                },
                Vec2::new(ui.available_width(), 36.0),
                p,
            )
            .clicked()
            {
                let _ = self.cmd_tx.send(UiCommand::StartRemoteControl {
                    target_id: dev.device_id.clone(),
                    raw_code: self.account_connect_code.trim().to_string(),
                });
            }
        });

        ui.add_space(14.0);
        if secondary_btn(ui, "解绑该设备", Vec2::new(ui.available_width(), 32.0), p)
            .on_hover_text("从当前账号下解绑并移除该设备记录")
            .clicked()
        {
            let _ = self.cmd_tx.send(UiCommand::UnbindAccountDevice {
                device_id: dev.device_id.clone(),
            });
            self.selected_device = SelectedDeviceItem::LocalSelf;
        }
    }

    fn render_partner_device_inspector(
        &mut self,
        ui: &mut Ui,
        partner_id: &str,
        cfg_snap: &AppConfig,
        online_map: &HashMap<String, String>,
        p: ThemePalette,
    ) {
        let Some(dev) = cfg_snap
            .saved_devices
            .iter()
            .find(|d| d.device_id == partner_id)
        else {
            self.selected_device = SelectedDeviceItem::LocalSelf;
            return;
        };
        let is_online = online_map.contains_key(partner_id);

        ui.horizontal(|ui| {
            ui.label(
                RichText::new(&dev.alias)
                    .size(16.0)
                    .strong()
                    .color(p.text_primary),
            );
            ui.add_space(6.0);
            status_pill(
                ui,
                if is_online { "在线" } else { "离线" },
                if is_online { p.ok } else { p.text_muted },
                if is_online { p.ok_bg } else { p.surface_subtle },
            );
        });
        ui.add_space(18.0);

        ui.horizontal(|ui| {
            ui.label(RichText::new("伙伴识别码").size(13.0).color(p.text_secondary));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let fmt_id = AppConfig::format_device_id(&dev.device_id);
                if flat_icon_btn(ui, IconBtnKind::Copy, "复制识别码", p).clicked() {
                    ui.ctx().copy_text(fmt_id.clone());
                }
                ui.label(RichText::new(fmt_id).size(13.0).color(p.text_primary));
            });
        });
        ui.add_space(12.0);

        let mut commit_alias: Option<String> = None;
        ui.horizontal(|ui| {
            ui.label(RichText::new("设备名").size(13.0).color(p.text_secondary));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let is_editing = self
                    .editing_partner_alias
                    .as_ref()
                    .map(|(id, _)| id == partner_id)
                    .unwrap_or(false);
                if is_editing {
                    if let Some((_, buf)) = &mut self.editing_partner_alias {
                        if link_btn(ui, "保存", p.accent).clicked() {
                            commit_alias = Some(buf.clone());
                        }
                        ui.add(
                            egui::TextEdit::singleline(buf)
                                .desired_width(130.0)
                                .margin(Margin::symmetric(6.0, 3.0)),
                        );
                    }
                } else {
                    if flat_icon_btn(ui, IconBtnKind::Edit, "修改名称", p).clicked() {
                        self.editing_partner_alias =
                            Some((partner_id.to_string(), dev.alias.clone()));
                    }
                    ui.label(RichText::new(&dev.alias).size(13.0).color(p.text_primary));
                }
            });
        });
        if let Some(new_alias) = commit_alias {
            let mut st = self.shared.lock().unwrap();
            st.config
                .upsert_saved_device(partner_id, &new_alias, "", None);
            let saved = st.config.clone();
            drop(st);
            self.save_current_config(&saved);
            self.editing_partner_alias = None;
        }
        ui.add_space(12.0);

        let mut commit_code: Option<String> = None;
        ui.horizontal(|ui| {
            ui.label(RichText::new("预设验证码").size(13.0).color(p.text_secondary));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let is_editing = self
                    .editing_partner_code
                    .as_ref()
                    .map(|(id, _)| id == partner_id)
                    .unwrap_or(false);
                if is_editing {
                    if let Some((_, buf)) = &mut self.editing_partner_code {
                        if link_btn(ui, "保存", p.accent).clicked() {
                            commit_code = Some(buf.trim().to_string());
                        }
                        ui.add(
                            egui::TextEdit::singleline(buf)
                                .desired_width(130.0)
                                .margin(Margin::symmetric(6.0, 3.0)),
                        );
                    }
                } else {
                    if flat_icon_btn(ui, IconBtnKind::Edit, "编辑预设验证码", p).clicked() {
                        self.editing_partner_code =
                            Some((partner_id.to_string(), dev.saved_code.clone()));
                    }
                    ui.label(
                        RichText::new(if dev.saved_code.is_empty() {
                            "未设置"
                        } else {
                            "已保存"
                        })
                        .size(13.0)
                        .color(if dev.saved_code.is_empty() {
                            p.text_muted
                        } else {
                            p.accent
                        }),
                    );
                }
            });
        });
        if let Some(new_c) = commit_code {
            let mut st = self.shared.lock().unwrap();
            st.config
                .upsert_saved_device(partner_id, &dev.alias, &dev.remark, Some(&new_c));
            let saved = st.config.clone();
            drop(st);
            self.save_current_config(&saved);
            self.editing_partner_code = None;
        }

        if !dev.last_connected_at.is_empty() {
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("最近连接").size(13.0).color(p.text_secondary));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(&dev.last_connected_at)
                            .size(12.0)
                            .color(p.text_muted),
                    );
                });
            });
        }

        ui.add_space(28.0);
        ui.horizontal(|ui| {
            if primary_btn(ui, "发起远程控制", Vec2::new(136.0, 36.0), p).clicked() {
                if dev.saved_code.is_empty() {
                    self.partner_id_input = AppConfig::format_device_id(&dev.device_id);
                    self.active_view = MainView::RemoteAssist;
                    self.last_main_view = MainView::RemoteAssist;
                    self.shared
                        .lock()
                        .unwrap()
                        .push_toast("请输入该伙伴设备的验证码后连接");
                } else {
                    let _ = self.cmd_tx.send(UiCommand::StartRemoteControl {
                        target_id: dev.device_id.clone(),
                        raw_code: dev.saved_code.clone(),
                    });
                }
            }
            ui.add_space(8.0);
            if secondary_btn(ui, "移除设备", Vec2::new(88.0, 36.0), p).clicked() {
                let mut st = self.shared.lock().unwrap();
                st.config
                    .saved_devices
                    .retain(|d| d.device_id != partner_id);
                let saved = st.config.clone();
                drop(st);
                self.save_current_config(&saved);
                self.selected_device = SelectedDeviceItem::LocalSelf;
            }
        });
    }

    // ==================== Settings View (General / Network / Logs) ====================
    fn render_settings_view(&mut self, ui: &mut Ui, p: ThemePalette) {
        Frame::none()
            .fill(p.canvas_bg)
            .inner_margin(Margin {
                left: 28.0,
                right: 28.0,
                top: 4.0,
                bottom: 14.0,
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_height(ui.available_height());

                ui.label(
                    RichText::new("设置")
                        .size(18.5)
                        .strong()
                        .color(p.text_primary),
                );
                ui.add_space(10.0);

                // Clean IDEA-style horizontal pivot tabs
                ui.horizontal(|ui| {
                    for (tab, label) in [
                        (SettingsTab::General, "常规"),
                        (SettingsTab::Network, "网络与画质"),
                        (SettingsTab::Logs, "控制记录"),
                    ] {
                        let active = self.settings_tab == tab;
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::new(88.0, 30.0), Sense::click());
                        if resp.hovered() && !active {
                            ui.painter()
                                .rect_filled(rect, Rounding::same(5.0), p.hover_bg);
                        }
                        ui.painter().text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            label,
                            FontId::proportional(13.0),
                            if active { p.accent } else { p.text_secondary },
                        );
                        if active {
                            let bar = Rect::from_min_max(
                                Pos2::new(rect.min.x + 18.0, rect.max.y - 2.5),
                                Pos2::new(rect.max.x - 18.0, rect.max.y),
                            );
                            ui.painter()
                                .rect_filled(bar, Rounding::same(1.5), p.accent);
                        }
                        if resp.clicked() {
                            self.settings_tab = tab;
                        }
                    }
                });
                thin_divider(ui, p);
                ui.add_space(12.0);

                match self.settings_tab {
                    SettingsTab::General => self.render_settings_general(ui, p),
                    SettingsTab::Network => self.render_settings_network(ui, p),
                    SettingsTab::Logs => self.render_settings_logs(ui, p),
                }
            });
    }

    fn render_settings_general(&mut self, ui: &mut Ui, p: ThemePalette) {
        let (
            mut theme_mode,
            mut auto_start,
            mut start_min,
            mut close_behavior,
            mut local_prio,
            hold_ms,
            has_perm,
        ) = {
            let st = self.shared.lock().unwrap();
            (
                st.config.theme_mode,
                st.config.auto_start,
                st.config.start_minimized_on_autostart,
                st.config.close_behavior,
                st.config.local_input_priority,
                st.config.local_priority_hold_ms,
                st.config.has_permanent_code(),
            )
        };

        ScrollArea::vertical()
            .id_salt("settings_general_scroll")
            .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                // 1. Theme Mode (Light / Dark)
                setting_row(
                    ui,
                    "界面主题",
                    "切换明亮主题与暗黑主题",
                    p,
                    |ui| {
                        let changed = segmented_pair(
                            ui,
                            &mut theme_mode,
                            (ThemeMode::Light, ThemeMode::Light.label()),
                            (ThemeMode::Dark, ThemeMode::Dark.label()),
                            p,
                        );
                        if changed {
                            let mut st = self.shared.lock().unwrap();
                            st.config.theme_mode = theme_mode;
                            let saved = st.config.clone();
                            st.push_toast(format!("已切换至{}", theme_mode.label()));
                            drop(st);
                            self.save_current_config(&saved);
                        }
                    },
                );
                ui.add_space(8.0);

                // 2. Autostart
                setting_row(
                    ui,
                    "开机自启动",
                    "登录 Windows 时自动运行远程控制，保持设备随时在线",
                    p,
                    |ui| {
                        if toggle_switch(ui, &mut auto_start, p) {
                            self.toggle_autostart(auto_start);
                        }
                    },
                );
                ui.add_space(8.0);

                // 3. Silent start on autostart
                setting_row(
                    ui,
                    "开机启动时静默进托盘",
                    "随系统自启动后隐藏主窗口到右下角系统托盘",
                    p,
                    |ui| {
                        if toggle_switch(ui, &mut start_min, p) {
                            let mut st = self.shared.lock().unwrap();
                            st.config.start_minimized_on_autostart = start_min;
                            let saved = st.config.clone();
                            drop(st);
                            self.save_current_config(&saved);
                        }
                    },
                );
                ui.add_space(8.0);

                // 4. Close button behavior
                setting_row(
                    ui,
                    "关闭主窗口时",
                    "点击右上角关闭按钮后执行的操作",
                    p,
                    |ui| {
                        let changed = segmented_pair(
                            ui,
                            &mut close_behavior,
                            (
                                CloseBehavior::MinimizeToTray,
                                CloseBehavior::MinimizeToTray.label(),
                            ),
                            (CloseBehavior::ExitApp, CloseBehavior::ExitApp.label()),
                            p,
                        );
                        if changed {
                            let mut st = self.shared.lock().unwrap();
                            st.config.close_behavior = close_behavior;
                            let saved = st.config.clone();
                            st.push_toast(format!("关闭按钮已设置为：{}", close_behavior.label()));
                            drop(st);
                            self.save_current_config(&saved);
                        }
                    },
                );
                ui.add_space(8.0);

                // 5. Local mouse/keyboard priority
                setting_row(
                    ui,
                    "本机鼠标键盘优先",
                    "被控端操作键鼠时自动屏蔽控制端输入，优先本机使用",
                    p,
                    |ui| {
                        if toggle_switch(ui, &mut local_prio, p) {
                            let mut st = self.shared.lock().unwrap();
                            st.config.local_input_priority = local_prio;
                            let saved = st.config.clone();
                            drop(st);
                            self.save_current_config(&saved);
                        }
                    },
                );

                if local_prio {
                    ui.add_space(8.0);
                    setting_row(
                        ui,
                        "礼让恢复冷却时间",
                        "本机停止操作后等待多久恢复远程控制输入",
                        p,
                        |ui| {
                            let mut hold_sec = (hold_ms as f32) / 1000.0;
                            if ui
                                .add(
                                    egui::Slider::new(&mut hold_sec, 0.8..=5.0)
                                        .fixed_decimals(1)
                                        .suffix(" 秒"),
                                )
                                .changed()
                            {
                                let mut st = self.shared.lock().unwrap();
                                st.config.local_priority_hold_ms =
                                    (hold_sec * 1000.0).round() as u64;
                                let saved = st.config.clone();
                                drop(st);
                                self.save_current_config(&saved);
                            }
                        },
                    );
                }

                ui.add_space(8.0);
                // 6. Unattended permanent code
                setting_row(
                    ui,
                    "长期验证码（无人值守）",
                    "本地以 SHA-256 哈希加密保存，可随时无人值守直连",
                    p,
                    |ui| {
                        if secondary_btn(ui, "设置 / 修改", Vec2::new(86.0, 28.0), p).clicked() {
                            self.perm_code_input.clear();
                            self.perm_code_modal_open = true;
                        }
                        ui.add_space(6.0);
                        status_pill(
                            ui,
                            if has_perm { "已启用" } else { "未设置" },
                            if has_perm { p.ok } else { p.text_muted },
                            if has_perm { p.ok_bg } else { p.hover_bg },
                        );
                    },
                );

                ui.add_space(8.0);
                // 6.5. Same-account direct connect (Plan B toggle)
                let mut same_owner_direct = self
                    .shared
                    .lock()
                    .unwrap()
                    .config
                    .allow_same_owner_direct_connect;
                setting_row(
                    ui,
                    "允许同账号设备免密直连",
                    "开启后，同一登录账号下的其他设备可直接发起远控（关闭则仍需输入验证码）",
                    p,
                    |ui| {
                        if toggle_switch(ui, &mut same_owner_direct, p) {
                            let mut st = self.shared.lock().unwrap();
                            st.config.allow_same_owner_direct_connect = same_owner_direct;
                            let saved = st.config.clone();
                            st.push_toast(if same_owner_direct {
                                "已开启同账号设备免密直连"
                            } else {
                                "已关闭同账号免密直连（需验证码连接）"
                            });
                            drop(st);
                            self.save_current_config(&saved);
                        }
                    },
                );

                ui.add_space(8.0);
                // 7. Windows LocalSystem Privileged Desktop Service (Lock Screen / UAC / Auto-Revive)
                let svc_online = crate::service_win::is_privileged_agent_available();
                setting_row(
                    ui,
                    "系统守护服务（锁屏 / UAC / 闪退自启）",
                    "以 SYSTEM 权限守护进程：支持锁屏解锁、UAC 操作，软件异常闪退后自动重新拉起保活",
                    p,
                    |ui| {
                        if !svc_online
                            && secondary_btn(ui, "一键启用", Vec2::new(78.0, 28.0), p).clicked()
                        {
                            match crate::service_win::launch_elevated_service_install() {
                                Ok(()) => {
                                    self.shared.lock().unwrap().push_toast(
                                        "已请求管理员权限安装并启动系统服务，请稍候...",
                                    );
                                }
                                Err(err) => {
                                    self.shared.lock().unwrap().push_toast(err);
                                }
                            }
                        }
                        if !svc_online {
                            ui.add_space(6.0);
                        }
                        status_pill(
                            ui,
                            if svc_online { "运行中" } else { "未启用" },
                            if svc_online { p.ok } else { p.warn },
                            if svc_online { p.ok_bg } else { p.hover_bg },
                        );
                    },
                );
            });
    }

    fn render_settings_network(&mut self, ui: &mut Ui, p: ThemePalette) {
        let (sig_ok, srv_impl, pub_tcp, pub_udp, local_udp, mut force_relay, mut quality) = {
            let st = self.shared.lock().unwrap();
            (
                st.signal_connected,
                st.server_impl.clone(),
                st.public_tcp_addr.clone(),
                st.public_udp_addr.clone(),
                st.local_udp_port,
                st.config.force_relay,
                st.config.quality_preset,
            )
        };

        ScrollArea::vertical()
            .id_salt("settings_net_scroll")
            .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                Frame::none()
                    .fill(p.surface_subtle)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(Margin::symmetric(16.0, 14.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        egui::Grid::new("idea_net_grid")
                            .num_columns(2)
                            .spacing([16.0, 10.0])
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new("服务器地址")
                                        .size(12.5)
                                        .color(p.text_secondary),
                                );
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.server_host_edit)
                                        .desired_width(240.0)
                                        .margin(Margin::symmetric(8.0, 5.0)),
                                );
                                ui.end_row();

                                ui.label(
                                    RichText::new("登录认证端口")
                                        .size(12.5)
                                        .color(p.text_secondary),
                                );
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.http_port_edit)
                                            .hint_text("21115")
                                            .desired_width(96.0)
                                            .margin(Margin::symmetric(8.0, 5.0)),
                                    );
                                    let (cur_sig, cur_rel) = {
                                        let st = self.shared.lock().unwrap();
                                        (st.config.signal_port, st.config.relay_port)
                                    };
                                    ui.add_space(10.0);
                                    ui.label(
                                        RichText::new(format!(
                                            "信令 {cur_sig} / 中继 {cur_rel}（登录自动下发）"
                                        ))
                                        .size(11.5)
                                        .color(p.text_muted),
                                    );
                                });
                                ui.end_row();

                                ui.label(
                                    RichText::new("P2P 超时回退")
                                        .size(12.5)
                                        .color(p.text_secondary),
                                );
                                ui.add(
                                    egui::Slider::new(&mut self.p2p_timeout_edit, 1000..=8000)
                                        .suffix(" ms"),
                                );
                                ui.end_row();

                                ui.label(
                                    RichText::new("默认画质档位")
                                        .size(12.5)
                                        .color(p.text_secondary),
                                );
                                ui.horizontal_wrapped(|ui| {
                                    for preset in ImageQualityPreset::all() {
                                        let active = quality == preset;
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(preset.label()).size(11.5).color(
                                                        if active {
                                                            p.accent
                                                        } else {
                                                            p.text_primary
                                                        },
                                                    ),
                                                )
                                                .fill(if active {
                                                    p.accent_tint
                                                } else {
                                                    p.canvas_bg
                                                })
                                                .stroke(Stroke::new(
                                                    1.0_f32,
                                                    if active { p.accent } else { p.border },
                                                ))
                                                .rounding(Rounding::same(5.0)),
                                            )
                                            .clicked()
                                        {
                                            quality = preset;
                                            let mut st = self.shared.lock().unwrap();
                                            st.config.quality_preset = quality;
                                            let saved = st.config.clone();
                                            drop(st);
                                            self.save_current_config(&saved);
                                        }
                                    }
                                });
                                ui.end_row();

                                ui.label(
                                    RichText::new("强制中继转发")
                                        .size(12.5)
                                        .color(p.text_secondary),
                                );
                                ui.horizontal(|ui| {
                                    if toggle_switch(ui, &mut force_relay, p) {
                                        let mut st = self.shared.lock().unwrap();
                                        st.config.force_relay = force_relay;
                                        let saved = st.config.clone();
                                        drop(st);
                                        self.save_current_config(&saved);
                                    }
                                    ui.label(
                                        RichText::new("跳过 P2P 打洞直接走中继（调试用）")
                                            .size(11.5)
                                            .color(p.text_muted),
                                    );
                                });
                                ui.end_row();
                            });

                        ui.add_space(12.0);
                        if primary_btn(ui, "保存配置并重新连接", Vec2::new(158.0, 32.0), p)
                            .clicked()
                        {
                            let hp = self.http_port_edit.trim().parse::<u16>().unwrap_or(21115);
                            let mut st = self.shared.lock().unwrap();
                            st.config.server_host = self.server_host_edit.trim().to_string();
                            st.config.http_port = hp;
                            st.config.p2p_timeout_ms = self.p2p_timeout_edit;
                            let saved = st.config.clone();
                            st.push_toast("服务器配置已保存，正在重连信令...");
                            drop(st);
                            self.save_current_config(&saved);
                            let _ = self.cmd_tx.send(UiCommand::ReconnectSignal);
                        }
                    });

                ui.add_space(10.0);
                Frame::none()
                    .fill(p.surface_subtle)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(Margin::symmetric(16.0, 12.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new("网络诊断信息")
                                .size(13.0)
                                .strong()
                                .color(p.text_primary),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!(
                                "信令状态：{}    |    服务端实现：{}    |    本机 UDP 端口：{}",
                                if sig_ok { "已连接" } else { "重连中" },
                                if srv_impl.is_empty() { "-" } else { &srv_impl },
                                local_udp
                            ))
                            .size(11.5)
                            .color(p.text_secondary),
                        );
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new(format!(
                                "观测 TCP 地址：{}    |    观测 NAT UDP：{}",
                                if pub_tcp.is_empty() { "-" } else { &pub_tcp },
                                if pub_udp.is_empty() { "-" } else { &pub_udp }
                            ))
                            .size(11.5)
                            .color(p.text_secondary),
                        );
                    });
            });
    }

    fn render_settings_logs(&mut self, ui: &mut Ui, p: ThemePalette) {
        let records = {
            let st = self.shared.lock().unwrap();
            st.history.clone()
        };

        ui.horizontal(|ui| {
            for (flt, label) in [
                (HistoryFilter::All, "全部"),
                (HistoryFilter::Outgoing, "主控"),
                (HistoryFilter::Incoming, "被控"),
            ] {
                let active = self.history_filter == flt;
                if ui
                    .add(
                        egui::Button::new(RichText::new(label).size(12.0).color(if active {
                            p.accent
                        } else {
                            p.text_primary
                        }))
                        .fill(if active {
                            p.accent_tint
                        } else {
                            p.surface_subtle
                        })
                        .stroke(Stroke::new(
                            1.0_f32,
                            if active { p.accent } else { p.border },
                        ))
                        .rounding(Rounding::same(5.0))
                        .min_size(Vec2::new(56.0, 26.0)),
                    )
                    .clicked()
                {
                    self.history_filter = flt;
                }
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !records.is_empty() && link_btn(ui, "清空记录", p.accent).clicked() {
                    self.storage.clear_history();
                    self.shared.lock().unwrap().history.clear();
                    self.shared.lock().unwrap().push_toast("已清空控制记录");
                }
            });
        });

        ui.add_space(10.0);

        let filtered: Vec<_> = records
            .into_iter()
            .filter(|r| match self.history_filter {
                HistoryFilter::All => true,
                HistoryFilter::Outgoing => r.direction == "OUTGOING",
                HistoryFilter::Incoming => r.direction == "INCOMING",
            })
            .collect();

        if filtered.is_empty() {
            Frame::none()
                .fill(p.surface_subtle)
                .rounding(Rounding::same(8.0))
                .inner_margin(Margin::same(28.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new("暂无控制记录").size(13.0).color(p.text_muted));
                    });
                });
            return;
        }

        ScrollArea::vertical()
            .id_salt("settings_logs_scroll")
            .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                for rec in filtered {
                    Frame::none()
                        .fill(p.surface_subtle)
                        .stroke(Stroke::new(1.0_f32, p.border))
                        .rounding(Rounding::same(7.0))
                        .inner_margin(Margin::symmetric(14.0, 10.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let is_out = rec.direction == "OUTGOING";
                                status_pill(
                                    ui,
                                    if is_out { "主控" } else { "被控" },
                                    if is_out { p.accent } else { p.warn },
                                    if is_out { p.accent_tint } else { p.warn_bg },
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "{} ({})",
                                        if rec.peer_device_name.is_empty() {
                                            "未知设备"
                                        } else {
                                            &rec.peer_device_name
                                        },
                                        AppConfig::format_device_id(&rec.peer_device_id)
                                    ))
                                    .size(12.5)
                                    .strong()
                                    .color(p.text_primary),
                                );

                                let (m_fg, m_bg) = if rec.transport_mode.contains("P2P") {
                                    (p.ok, p.ok_bg)
                                } else if rec.transport_mode.contains("中继") {
                                    (p.accent, p.accent_tint)
                                } else {
                                    (p.danger, p.danger_bg)
                                };
                                status_pill(ui, &rec.transport_mode, m_fg, m_bg);

                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if is_out && link_btn(ui, "再次连接", p.accent).clicked() {
                                        self.partner_id_input =
                                            AppConfig::format_device_id(&rec.peer_device_id);
                                        self.active_view = MainView::RemoteAssist;
                                        self.last_main_view = MainView::RemoteAssist;
                                    }
                                });
                            });
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(format!(
                                    "{}  ·  时长 {}s  ·  {}  ·  {}",
                                    rec.started_at, rec.duration_sec, rec.auth_type, rec.result_note
                                ))
                                .size(11.5)
                                .color(p.text_secondary),
                            );
                        });
                    ui.add_space(6.0);
                }
            });
    }

    fn render_floating_toast(&mut self, ctx: &Context, p: ThemePalette) {
        let mut clear_toast = false;
        let msg_opt = {
            let st = self.shared.lock().unwrap();
            if let Some((m, ts)) = &st.toast_message {
                if ts.elapsed() < Duration::from_secs(3) {
                    Some(m.clone())
                } else {
                    clear_toast = true;
                    None
                }
            } else {
                None
            }
        };
        if clear_toast {
            self.shared.lock().unwrap().toast_message = None;
        }
        if let Some(msg) = msg_opt {
            ctx.request_repaint_after(Duration::from_millis(250));
            let (bg, fg) = if p.is_dark {
                (Color32::from_rgb(67, 70, 78), Color32::WHITE)
            } else {
                (Color32::from_rgba_unmultiplied(31, 35, 41, 236), Color32::WHITE)
            };
            egui::Area::new(egui::Id::new("rc_floating_toast"))
                .order(Order::Foreground)
                .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -18.0))
                .interactable(false)
                .show(ctx, |ui| {
                    Frame::none()
                        .fill(bg)
                        .rounding(Rounding::same(16.0))
                        .inner_margin(Margin::symmetric(16.0, 7.0))
                        .show(ui, |ui| {
                            ui.label(RichText::new(msg).size(12.0).color(fg));
                        });
                });
        }
    }

    fn render_perm_code_modal(&mut self, ctx: &Context, p: ThemePalette) {
        if !self.perm_code_modal_open {
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.perm_code_modal_open = false;
            return;
        }
        draw_modal_backdrop(ctx, "perm_modal_bg");

        egui::Window::new("长期验证码设置")
            .collapsible(false)
            .resizable(false)
            .title_bar(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(
                Frame::none()
                    .fill(p.canvas_bg)
                    .rounding(Rounding::same(10.0))
                    .stroke(Stroke::new(1.0_f32, p.window_border))
                    .inner_margin(Margin::same(22.0)),
            )
            .show(ctx, |ui| {
                ui.set_width(340.0);
                ui.label(
                    RichText::new("设置长期验证码（无人值守）")
                        .size(15.0)
                        .strong()
                        .color(p.text_primary),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new("支持 6~32 位英文字母、数字与特殊符号组合（如 @#$%_-!），本地以 SHA-256 哈希保存，不存明文。")
                        .size(12.0)
                        .color(p.text_secondary),
                );
                ui.add_space(12.0);
                ui.add(
                    egui::TextEdit::singleline(&mut self.perm_code_input)
                        .hint_text("如 Rc@2026#Admin（6~32 位字母/数字/特殊符号）")
                        .desired_width(f32::INFINITY)
                        .margin(Margin::symmetric(10.0, 7.0)),
                );
                if !self.perm_code_input.is_empty() {
                    ui.add_space(6.0);
                    let (strength_txt, level) =
                        AppConfig::permanent_code_strength_label(&self.perm_code_input);
                    let strength_col = match level {
                        3 => p.ok,
                        2 => p.accent,
                        _ => p.warn,
                    };
                    ui.label(
                        RichText::new(format!("密码强度：{strength_txt}"))
                            .size(11.5)
                            .color(strength_col),
                    );
                }
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    if primary_btn(ui, "保存", Vec2::new(76.0, 32.0), p).clicked() {
                        let raw = self.perm_code_input.clone();
                        match AppConfig::validate_permanent_code(&raw) {
                            Err(err_msg) => {
                                self.shared.lock().unwrap().push_toast(err_msg);
                            }
                            Ok(()) => {
                                let mut st = self.shared.lock().unwrap();
                                st.config.set_permanent_code_v2(&raw);
                                let saved = st.config.clone();
                                st.push_toast("长期验证码已加密生效");
                                drop(st);
                                self.save_current_config(&saved);
                                self.perm_code_modal_open = false;
                            }
                        }
                    }
                    if secondary_btn(ui, "清除并停用", Vec2::new(94.0, 32.0), p).clicked() {
                        let mut st = self.shared.lock().unwrap();
                        st.config.set_permanent_code_v2("");
                        let saved = st.config.clone();
                        st.push_toast("已清除长期验证码");
                        drop(st);
                        self.save_current_config(&saved);
                        self.perm_code_modal_open = false;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if secondary_btn(ui, "取消", Vec2::new(64.0, 32.0), p).clicked() {
                            self.perm_code_modal_open = false;
                        }
                    });
                });
            });
    }

    fn render_add_device_modal(&mut self, ctx: &Context, p: ThemePalette) {
        if !self.add_device_modal_open {
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.add_device_modal_open = false;
            return;
        }
        draw_modal_backdrop(ctx, "add_dev_modal_bg");

        egui::Window::new("添加伙伴设备")
            .collapsible(false)
            .resizable(false)
            .title_bar(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(
                Frame::none()
                    .fill(p.canvas_bg)
                    .rounding(Rounding::same(10.0))
                    .stroke(Stroke::new(1.0_f32, p.window_border))
                    .inner_margin(Margin::same(22.0)),
            )
            .show(ctx, |ui| {
                ui.set_width(340.0);
                ui.label(
                    RichText::new("添加伙伴设备")
                        .size(15.0)
                        .strong()
                        .color(p.text_primary),
                );
                ui.add_space(12.0);
                ui.label(RichText::new("伙伴 9 位识别码").size(12.0).color(p.text_secondary));
                ui.add_space(3.0);
                ui.add(
                    egui::TextEdit::singleline(&mut self.new_dev_id)
                        .hint_text("如 550 551 411")
                        .desired_width(f32::INFINITY)
                        .margin(Margin::symmetric(10.0, 6.0)),
                );
                ui.add_space(8.0);
                ui.label(RichText::new("设备名称").size(12.0).color(p.text_secondary));
                ui.add_space(3.0);
                ui.add(
                    egui::TextEdit::singleline(&mut self.new_dev_alias)
                        .hint_text("如 公司电脑 / 家里台式机")
                        .desired_width(f32::INFINITY)
                        .margin(Margin::symmetric(10.0, 6.0)),
                );
                ui.add_space(8.0);
                ui.label(
                    RichText::new("预设长期验证码（选填）")
                        .size(12.0)
                        .color(p.text_secondary),
                );
                ui.add_space(3.0);
                ui.add(
                    egui::TextEdit::singleline(&mut self.new_dev_code)
                        .hint_text("保存后支持双击设备一键远控")
                        .desired_width(f32::INFINITY)
                        .margin(Margin::symmetric(10.0, 6.0)),
                );
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    if primary_btn(ui, "添加保存", Vec2::new(88.0, 32.0), p).clicked() {
                        let norm = AppConfig::normalize_device_id(&self.new_dev_id);
                        if norm.len() != 9 {
                            self.shared
                                .lock()
                                .unwrap()
                                .push_toast("请输入有效的 9 位数字识别码");
                        } else {
                            let mut st = self.shared.lock().unwrap();
                            st.config.upsert_saved_device(
                                &norm,
                                &self.new_dev_alias,
                                &self.new_dev_remark,
                                Some(self.new_dev_code.trim()),
                            );
                            let saved = st.config.clone();
                            drop(st);
                            self.save_current_config(&saved);
                            let _ = self.cmd_tx.send(UiCommand::RefreshOnlinePeers);
                            self.add_device_modal_open = false;
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if secondary_btn(ui, "取消", Vec2::new(64.0, 32.0), p).clicked() {
                            self.add_device_modal_open = false;
                        }
                    });
                });
            });
    }

    fn render_incoming_floating_viewport(&mut self, ctx: &Context, p: ThemePalette) {
        let vp_id = ViewportId::from_hash_of("rc_incoming_floating_bar");
        let is_active = self.shared.lock().unwrap().incoming.is_some();

        if !is_active {
            if self.incoming_bar_open {
                ctx.send_viewport_cmd_to(vp_id, ViewportCommand::Visible(false));
                ctx.send_viewport_cmd_to(vp_id, ViewportCommand::Close);
                ctx.request_repaint_of(vp_id);
                self.incoming_bar_open = false;
            }
            self.incoming_bar_collapsed.store(false, Ordering::Relaxed);
            if let Ok(mut g) = self.incoming_bar_last_layout.lock() {
                *g = None;
            }
            return;
        }

        self.incoming_bar_open = true;

        let ppp = ctx.pixels_per_point().max(1.0);
        let (_wa_left, _wa_top, wa_right, wa_bottom) = desktop_work_area();
        let right_pt = (wa_right as f32) / ppp;
        let bottom_pt = (wa_bottom as f32) / ppp;

        let init_collapsed = self.incoming_bar_collapsed.load(Ordering::Relaxed);
        let init_size = if init_collapsed {
            Vec2::new(92.0, 34.0)
        } else {
            Vec2::new(268.0, 124.0)
        };
        let init_margin_right = if init_collapsed { 2.0 } else { 14.0 };
        let init_pos = Pos2::new(
            (right_pt - init_size.x - init_margin_right).max(0.0),
            (bottom_pt - init_size.y - 16.0).max(0.0),
        );

        let builder = ViewportBuilder::default()
            .with_title("RemoteControl - 被控状态")
            .with_decorations(false)
            .with_always_on_top()
            .with_resizable(false)
            .with_taskbar(false)
            .with_close_button(false)
            .with_minimize_button(false)
            .with_maximize_button(false)
            .with_inner_size(init_size)
            .with_position(init_pos);

        let shared = self.shared.clone();
        let cmd_tx = self.cmd_tx.clone();
        let collapsed_flag = self.incoming_bar_collapsed.clone();
        let last_layout = self.incoming_bar_last_layout.clone();

        // Use show_viewport_deferred so this overlay keeps checking `shared.incoming`
        // and closes itself IMMEDIATELY on disconnect even if the main window is hidden in tray!
        ctx.show_viewport_deferred(vp_id, builder, move |vctx, _class| {
            let incoming_snap = {
                let st = shared.lock().unwrap();
                st.incoming.as_ref().map(|i| {
                    (
                        i.controller_name.clone(),
                        i.link_mode.label(),
                        i.auth_type_label.clone(),
                        i.local_owner_yielding,
                        i.started_at_instant.elapsed().as_secs(),
                    )
                })
            };

            let Some((ctrl_name, mode_lbl, auth_lbl, yielding, secs)) = incoming_snap else {
                collapsed_flag.store(false, Ordering::Relaxed);
                if let Ok(mut g) = last_layout.lock() {
                    *g = None;
                }
                vctx.send_viewport_cmd(ViewportCommand::Visible(false));
                vctx.send_viewport_cmd(ViewportCommand::Close);
                return;
            };

            vctx.request_repaint_after(Duration::from_millis(500));

            let collapsed = collapsed_flag.load(Ordering::Relaxed);
            let v_ppp = vctx.pixels_per_point().max(1.0);
            let (_l, _t, wa_r, wa_b) = desktop_work_area();
            let r_pt = (wa_r as f32) / v_ppp;
            let b_pt = (wa_b as f32) / v_ppp;

            let target_size = if collapsed {
                Vec2::new(92.0, 34.0)
            } else if yielding {
                Vec2::new(268.0, 144.0)
            } else {
                Vec2::new(268.0, 124.0)
            };
            let margin_right = if collapsed { 2.0 } else { 14.0 };
            let target_pos = Pos2::new(
                (r_pt - target_size.x - margin_right).max(0.0),
                (b_pt - target_size.y - 16.0).max(0.0),
            );

            let need_relayout = last_layout
                .lock()
                .ok()
                .map(|g| *g != Some((target_size, target_pos)))
                .unwrap_or(true);
            if need_relayout {
                vctx.send_viewport_cmd(ViewportCommand::InnerSize(target_size));
                vctx.send_viewport_cmd(ViewportCommand::OuterPosition(target_pos));
                if let Ok(mut g) = last_layout.lock() {
                    *g = Some((target_size, target_pos));
                }
            }

            let bg_fill = if p.is_dark {
                Color32::from_rgb(38, 28, 30)
            } else {
                Color32::from_rgb(255, 245, 245)
            };
            let tab_bg = if p.is_dark {
                Color32::from_rgb(56, 38, 42)
            } else {
                Color32::from_rgb(254, 226, 226)
            };
            let tab_hover_bg = if p.is_dark {
                Color32::from_rgb(76, 48, 54)
            } else {
                Color32::from_rgb(254, 202, 202)
            };
            let dur_text = format!("{:02}:{:02}", secs / 60, secs % 60);
            let mut toggle_collapse = false;

            egui::CentralPanel::default()
                .frame(
                    Frame::none()
                        .fill(bg_fill)
                        .stroke(Stroke::new(1.2_f32, p.danger))
                        .rounding(Rounding::same(8.0))
                        .inner_margin(Margin::ZERO),
                )
                .show(vctx, |ui| {
                    let full_h = ui.available_height();
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::ZERO;

                        // Left-side arrow collapse/expand strip:
                        // Expanded -> `>` (push/collapse to right edge); Collapsed -> `<` (pull/expand left)
                        let (arrow_rect, arrow_resp) =
                            ui.allocate_exact_size(Vec2::new(24.0, full_h), Sense::click());
                        let arrow_fill = if arrow_resp.hovered() {
                            tab_hover_bg
                        } else {
                            tab_bg
                        };
                        ui.painter().rect_filled(
                            arrow_rect,
                            Rounding {
                                nw: 7.0,
                                sw: 7.0,
                                ne: 0.0,
                                se: 0.0,
                            },
                            arrow_fill,
                        );
                        draw_chevron_arrow(
                            ui.painter(),
                            arrow_rect.center(),
                            !collapsed,
                            p.danger,
                        );
                        let arrow_resp = arrow_resp.on_hover_text(if collapsed {
                            "点击展开被控状态"
                        } else {
                            "点击向右侧收缩"
                        });
                        if arrow_resp.clicked() {
                            toggle_collapse = true;
                        }

                        // Subtle divider between left arrow strip and right content
                        let (div_rect, _) =
                            ui.allocate_exact_size(Vec2::new(1.0, full_h), Sense::hover());
                        ui.painter().line_segment(
                            [div_rect.left_top(), div_rect.left_bottom()],
                            Stroke::new(1.0_f32, p.danger.linear_multiply(0.35)),
                        );

                        if collapsed {
                            let (pill_rect, pill_resp) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), full_h),
                                Sense::click(),
                            );
                            ui.painter().circle_filled(
                                Pos2::new(pill_rect.min.x + 12.0, pill_rect.center().y),
                                3.6,
                                p.danger,
                            );
                            ui.painter().text(
                                Pos2::new(pill_rect.min.x + 21.0, pill_rect.center().y),
                                Align2::LEFT_CENTER,
                                "被控中",
                                FontId::proportional(12.0),
                                p.danger,
                            );
                            if pill_resp.clicked() {
                                toggle_collapse = true;
                            }
                        } else {
                            Frame::none()
                                .inner_margin(Margin::symmetric(10.0, 9.0))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 4.0;
                                        ui.horizontal(|ui| {
                                            let (dr, _) = ui.allocate_exact_size(
                                                Vec2::splat(8.0),
                                                Sense::hover(),
                                            );
                                            ui.painter().circle_filled(dr.center(), 3.8, p.danger);
                                            ui.label(
                                                RichText::new("本机正在被远程控制")
                                                    .size(12.5)
                                                    .strong()
                                                    .color(p.danger),
                                            );
                                        });

                                        ui.label(
                                            RichText::new(format!(
                                                "主控：{}",
                                                truncate_text(&ctrl_name, 15)
                                            ))
                                            .size(12.0)
                                            .color(p.text_primary),
                                        );
                                        ui.label(
                                            RichText::new(format!(
                                                "{mode_lbl} · {auth_lbl} · {dur_text}"
                                            ))
                                            .size(11.0)
                                            .color(p.text_secondary),
                                        );
                                        if yielding {
                                            ui.label(
                                                RichText::new("本机键鼠优先保护中")
                                                    .size(11.0)
                                                    .strong()
                                                    .color(p.warn),
                                            );
                                        }
                                        ui.add_space(4.0);
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("立即断开")
                                                        .size(12.0)
                                                        .color(Color32::WHITE),
                                                )
                                                .fill(p.danger)
                                                .stroke(Stroke::NONE)
                                                .rounding(Rounding::same(5.0))
                                                .min_size(Vec2::new(ui.available_width(), 28.0)),
                                            )
                                            .clicked()
                                        {
                                            let _ = cmd_tx.send(UiCommand::DisconnectIncoming);
                                            vctx.send_viewport_cmd(ViewportCommand::Visible(false));
                                            vctx.send_viewport_cmd(ViewportCommand::Close);
                                        }
                                    });
                                });
                        }
                    });
                });

            if toggle_collapse {
                collapsed_flag.store(!collapsed, Ordering::Relaxed);
                if let Ok(mut g) = last_layout.lock() {
                    *g = None;
                }
                vctx.request_repaint();
            }
        });
    }

    fn render_remote_viewer_viewport(&mut self, ctx: &Context) {
        let viewer_snap = {
            let mut st = self.shared.lock().unwrap();
            let Some(v) = &mut st.viewer else {
                self.viewer_texture = None;
                self.viewer_fullscreen = false;
                self.viewer_fs_toolbar_pinned = false;
                self.viewer_fs_toolbar_expanded = false;
                self.viewer_fs_toolbar_leave_at = None;
                self.viewer_mods = (false, false, false);
                self.viewer_p2p_max_fps = 60;
                return;
            };
            let new_frame = if let Some((seq, _)) = &v.latest_frame {
                let cur_cached = self.viewer_texture.as_ref().map(|(s, _)| *s).unwrap_or(0);
                if *seq != cur_cached {
                    v.latest_frame.take()
                } else {
                    None
                }
            } else {
                None
            };
            (
                v.peer_name.clone(),
                v.peer_id.clone(),
                v.link_mode.clone(),
                v.rtt_ms,
                v.fps,
                v.remote_width,
                v.remote_height,
                v.peer_local_owner_busy,
                v.status_text.clone(),
                st.config.quality_preset,
                new_frame,
            )
        };

        let (
            peer_name,
            peer_id,
            link_mode,
            rtt_ms,
            fps,
            rem_w,
            rem_h,
            owner_busy,
            status_text,
            cur_preset,
            new_frame,
        ) = viewer_snap;

        if let Some((seq, decoded_frame)) = new_frame {
            let color_img = egui::ColorImage::from_rgba_unmultiplied(
                [decoded_frame.width as usize, decoded_frame.height as usize],
                &decoded_frame.rgba,
            );
            match &mut self.viewer_texture {
                Some((cached_seq, tex)) if tex.size() == color_img.size => {
                    tex.set(color_img, TextureOptions::LINEAR);
                    *cached_seq = seq;
                }
                _ => {
                    let tex =
                        ctx.load_texture("remote_desktop_tex", color_img, TextureOptions::LINEAR);
                    self.viewer_texture = Some((seq, tex));
                }
            }
        }

        let vp_id = ViewportId::from_hash_of("rc_remote_viewer_window");
        let title = format!(
            "远控视窗 - {} ({})",
            peer_name,
            AppConfig::format_device_id(&peer_id)
        );
        let builder = ViewportBuilder::default()
            .with_title(title)
            .with_inner_size([1120.0, 700.0])
            .with_min_inner_size([640.0, 420.0]);

        let mut close_viewer = false;
        let cmd_tx = self.cmd_tx.clone();

        ctx.show_viewport_immediate(vp_id, builder, |vctx, _class| {
            let (close_req, os_fs, f11_pressed, pointer_pos) = vctx.input(|i| {
                let fs = i.viewport().fullscreen;
                let f11 = i.events.iter().any(|ev| {
                    matches!(
                        ev,
                        Event::Key {
                            key: Key::F11,
                            pressed: true,
                            repeat: false,
                            ..
                        }
                    )
                });
                (
                    i.viewport().close_requested(),
                    fs,
                    f11,
                    i.pointer.hover_pos().or_else(|| i.pointer.interact_pos()),
                )
            });
            if close_req {
                close_viewer = true;
            }
            if let Some(actual_fs) = os_fs {
                if actual_fs != self.viewer_fullscreen {
                    self.viewer_fullscreen = actual_fs;
                    if actual_fs {
                        // Entering true fullscreen: collapse toolbar unless pinned
                        self.viewer_fs_toolbar_expanded = self.viewer_fs_toolbar_pinned;
                        self.viewer_fs_toolbar_leave_at = None;
                    }
                }
            }
            let mut toggle_fullscreen = f11_pressed;
            let mut collapse_fs_toolbar_now = false;
            let mut fs_overlay_rect: Option<Rect> = None;

            // Windowed mode: standard docked top toolbar.
            // Fullscreen mode: NO TopBottomPanel at all so CentralPanel gets 100% of screen_rect!
            if !self.viewer_fullscreen {
                egui::TopBottomPanel::top("viewer_toolbar")
                    .exact_height(38.0)
                    .frame(
                        Frame::none()
                            .fill(Color32::from_rgb(30, 31, 34))
                            .inner_margin(Margin::symmetric(12.0, 5.0)),
                    )
                    .show(vctx, |ui| {
                        self.render_viewer_toolbar_row(
                            ui,
                            false,
                            &link_mode,
                            &status_text,
                            rtt_ms,
                            fps,
                            rem_w,
                            rem_h,
                            owner_busy,
                            cur_preset,
                            &cmd_tx,
                            &mut toggle_fullscreen,
                            &mut close_viewer,
                            &mut collapse_fs_toolbar_now,
                        );
                    });
            }

            // Full-bleed desktop canvas (true 100% edge-to-edge in fullscreen!)
            let is_fullscreen = self.viewer_fullscreen;
            let screen_rect = vctx.screen_rect();

            // Pre-compute the fullscreen floating overlay hot-zone so pointer events on
            // the floating toolbar/handle never pass through to the remote desktop.
            if is_fullscreen {
                let handle_w = 112.0_f32;
                let handle_h = 20.0_f32;
                let handle_rect = Rect::from_min_size(
                    Pos2::new(screen_rect.center().x - handle_w * 0.5, screen_rect.min.y),
                    Vec2::new(handle_w, handle_h),
                );
                let show_bar = self.viewer_fs_toolbar_pinned || self.viewer_fs_toolbar_expanded;
                if show_bar {
                    // Render floating fullscreen toolbar on Foreground layer
                    let bar_resp = egui::Area::new(egui::Id::new("viewer_fs_floating_toolbar"))
                        .order(Order::Foreground)
                        .anchor(Align2::CENTER_TOP, Vec2::ZERO)
                        .interactable(true)
                        .show(vctx, |ui| {
                            Frame::none()
                                .fill(Color32::from_rgba_unmultiplied(24, 25, 29, 240))
                                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(62, 66, 76)))
                                .rounding(Rounding {
                                    nw: 0.0,
                                    ne: 0.0,
                                    sw: 10.0,
                                    se: 10.0,
                                })
                                .inner_margin(Margin::symmetric(14.0, 6.0))
                                .show(ui, |ui| {
                                    ui.set_min_height(26.0);
                                    self.render_viewer_toolbar_row(
                                        ui,
                                        true,
                                        &link_mode,
                                        &status_text,
                                        rtt_ms,
                                        fps,
                                        rem_w,
                                        rem_h,
                                        owner_busy,
                                        cur_preset,
                                        &cmd_tx,
                                        &mut toggle_fullscreen,
                                        &mut close_viewer,
                                        &mut collapse_fs_toolbar_now,
                                    );
                                });
                        });
                    let bar_rect = bar_resp.response.rect;
                    fs_overlay_rect = Some(bar_rect);

                    // Auto-collapse smoothly when unpinned and pointer moves away from toolbar
                    if !self.viewer_fs_toolbar_pinned {
                        let hover_zone = bar_rect.expand2(Vec2::new(16.0, 14.0));
                        let in_zone = pointer_pos.map(|p| hover_zone.contains(p)).unwrap_or(false);
                        if in_zone {
                            self.viewer_fs_toolbar_leave_at = None;
                        } else {
                            let left_at = *self
                                .viewer_fs_toolbar_leave_at
                                .get_or_insert_with(Instant::now);
                            if left_at.elapsed() >= Duration::from_millis(320) {
                                self.viewer_fs_toolbar_expanded = false;
                                self.viewer_fs_toolbar_leave_at = None;
                            } else {
                                vctx.request_repaint_after(Duration::from_millis(80));
                            }
                        }
                    } else {
                        self.viewer_fs_toolbar_leave_at = None;
                    }
                } else {
                    // Collapsed sleek pull-handle at top-center (doesn't block remote browser tabs/buttons)
                    let handle_resp = egui::Area::new(egui::Id::new("viewer_fs_toolbar_handle"))
                        .order(Order::Foreground)
                        .anchor(Align2::CENTER_TOP, Vec2::ZERO)
                        .interactable(true)
                        .show(vctx, |ui| {
                            let (rect, resp) =
                                ui.allocate_exact_size(Vec2::new(handle_w, handle_h), Sense::click());
                            let hovered = resp.hovered();
                            let fill = if hovered {
                                Color32::from_rgba_unmultiplied(45, 50, 62, 235)
                            } else {
                                Color32::from_rgba_unmultiplied(24, 25, 29, 175)
                            };
                            ui.painter().rect(
                                rect,
                                Rounding {
                                    nw: 0.0,
                                    ne: 0.0,
                                    sw: 7.0,
                                    se: 7.0,
                                },
                                fill,
                                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(90, 96, 110, 160)),
                            );
                            ui.painter().text(
                                rect.center(),
                                Align2::CENTER_CENTER,
                                "▼ 工具条",
                                FontId::proportional(10.5),
                                Color32::from_rgb(220, 224, 232),
                            );
                            if hovered || resp.clicked() {
                                self.viewer_fs_toolbar_expanded = true;
                                self.viewer_fs_toolbar_leave_at = None;
                            }
                        });
                    fs_overlay_rect = Some(handle_resp.response.rect.union(handle_rect));
                }

                if collapse_fs_toolbar_now {
                    self.viewer_fs_toolbar_pinned = false;
                    self.viewer_fs_toolbar_expanded = false;
                    self.viewer_fs_toolbar_leave_at = None;
                }
            }

            let pointer_in_fs_overlay = match (fs_overlay_rect, pointer_pos) {
                (Some(r), Some(p)) => r.contains(p),
                _ => false,
            };

            egui::CentralPanel::default()
                .frame(
                    Frame::none()
                        .fill(if is_fullscreen {
                            Color32::BLACK
                        } else {
                            Color32::from_rgb(18, 19, 22)
                        })
                        .inner_margin(Margin::ZERO),
                )
                .show(vctx, |ui| {
                    let full_rect = if is_fullscreen {
                        screen_rect
                    } else {
                        ui.max_rect()
                    };
                    let avail = full_rect.size();
                    if let Some((_, tex)) = &self.viewer_texture {
                        let aspect = (rem_w.max(1) as f32) / (rem_h.max(1) as f32);
                        let avail_aspect = (avail.x.max(1.0)) / (avail.y.max(1.0));
                        let near_exact_aspect = (aspect - avail_aspect).abs() / aspect <= 0.02;

                        let img_rect = if is_fullscreen
                            && (self.viewer_fs_fill_screen || near_exact_aspect)
                        {
                            // True 100% edge-to-edge full screen (zero black border!)
                            full_rect
                        } else {
                            let mut draw_w = avail.x;
                            let mut draw_h = draw_w / aspect;
                            if draw_h > avail.y {
                                draw_h = avail.y;
                                draw_w = draw_h * aspect;
                            }
                            let offset =
                                Vec2::new((avail.x - draw_w) * 0.5, (avail.y - draw_h) * 0.5);
                            Rect::from_min_size(full_rect.min + offset, Vec2::new(draw_w, draw_h))
                        };

                        let resp = ui.allocate_rect(img_rect, Sense::click_and_drag());
                        if !pointer_in_fs_overlay
                            && (resp.clicked() || resp.is_pointer_button_down_on())
                        {
                            vctx.memory_mut(|m| {
                                if let Some(focused_id) = m.focused() {
                                    m.surrender_focus(focused_id);
                                }
                            });
                        }
                        ui.painter().image(
                            tex.id(),
                            img_rect,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );

                        if resp.hovered() && !pointer_in_fs_overlay {
                            if let Some(pos) = resp.hover_pos() {
                                let nx = ((pos.x - img_rect.min.x) / img_rect.width())
                                    .clamp(0.0, 1.0);
                                let ny = ((pos.y - img_rect.min.y) / img_rect.height())
                                    .clamp(0.0, 1.0);

                                if self.last_pointer_sent.elapsed() >= Duration::from_millis(24)
                                    && ((nx - self.last_pointer_norm.0).abs() > 0.001
                                        || (ny - self.last_pointer_norm.1).abs() > 0.001)
                                {
                                    self.last_pointer_sent = Instant::now();
                                    self.last_pointer_norm = (nx, ny);
                                    let _ = cmd_tx.send(UiCommand::SendViewerMsg(
                                        PeerMessage::PointerMove {
                                            norm_x: nx,
                                            norm_y: ny,
                                        },
                                    ));
                                }

                                vctx.input(|inp| {
                                    for ev in &inp.events {
                                        match ev {
                                            Event::PointerButton {
                                                button, pressed, ..
                                            } => {
                                                let btn_code = match button {
                                                    PointerButton::Primary => Some(0),
                                                    PointerButton::Secondary => Some(1),
                                                    PointerButton::Middle => Some(2),
                                                    _ => None,
                                                };
                                                if let Some(b) = btn_code {
                                                    let _ = cmd_tx.send(UiCommand::SendViewerMsg(
                                                        PeerMessage::PointerButton {
                                                            norm_x: nx,
                                                            norm_y: ny,
                                                            button: b,
                                                            pressed: *pressed,
                                                        },
                                                    ));
                                                }
                                            }
                                            Event::MouseWheel { delta, .. } => {
                                                if delta.y.abs() > 0.01 {
                                                    let wheel_val = (delta.y * 120.0).round() as i32;
                                                    let _ = cmd_tx.send(UiCommand::SendViewerMsg(
                                                        PeerMessage::PointerWheel {
                                                            delta_y: wheel_val,
                                                        },
                                                    ));
                                                }
                                            }
                                            _ => {}
                                        }
                                    }
                                });
                            }
                        }

                        // Forward keyboard, modifiers, clipboard shortcuts, and IME text to remote PC.
                        // Do NOT gate on `inp.focused`: in egui 0.29 secondary viewports on Windows,
                        // `inp.focused` can remain false (especially after toggling fullscreen),
                        // while `vctx` already only receives OS key events targeted at this viewport.
                        let mut mods = self.viewer_mods;
                        vctx.input(|inp| {
                            // Release held modifiers if the viewer window loses OS focus
                            let lost_focus = inp
                                .events
                                .iter()
                                .any(|ev| matches!(ev, Event::WindowFocused(false)));
                            if lost_focus {
                                for (held, vk) in [
                                    (&mut mods.0, 0x11u16), // VK_CONTROL
                                    (&mut mods.1, 0x10u16), // VK_SHIFT
                                    (&mut mods.2, 0x12u16), // VK_MENU (Alt)
                                ] {
                                    if *held {
                                        *held = false;
                                        let _ = cmd_tx.send(UiCommand::SendViewerMsg(
                                            PeerMessage::KeyAction {
                                                vk_code: vk,
                                                pressed: false,
                                            },
                                        ));
                                    }
                                }
                                return;
                            }

                            let cur_ctrl = inp.modifiers.ctrl || inp.modifiers.command;
                            let cur_shift = inp.modifiers.shift;
                            let cur_alt = inp.modifiers.alt;

                            for (prev, cur, vk) in [
                                (&mut mods.0, cur_ctrl, 0x11u16),
                                (&mut mods.1, cur_shift, 0x10u16),
                                (&mut mods.2, cur_alt, 0x12u16),
                            ] {
                                if *prev != cur {
                                    *prev = cur;
                                    let _ = cmd_tx.send(UiCommand::SendViewerMsg(
                                        PeerMessage::KeyAction {
                                            vk_code: vk,
                                            pressed: cur,
                                        },
                                    ));
                                }
                            }

                            let mut sent_key_this_frame = false;
                            for ev in &inp.events {
                                match ev {
                                    Event::Key {
                                        key,
                                        physical_key,
                                        pressed,
                                        ..
                                    } => {
                                        if *key == Key::F11 {
                                            continue;
                                        }
                                        let vk_opt = egui_key_to_win_vk(*key).or_else(|| {
                                            physical_key.and_then(egui_key_to_win_vk)
                                        });
                                        if let Some(vk) = vk_opt {
                                            sent_key_this_frame = true;
                                            let _ = cmd_tx.send(UiCommand::SendViewerMsg(
                                                PeerMessage::KeyAction {
                                                    vk_code: vk,
                                                    pressed: *pressed,
                                                },
                                            ));
                                        }
                                    }
                                    Event::Copy => {
                                        sent_key_this_frame = true;
                                        let _ = cmd_tx.send(UiCommand::SendViewerMsg(
                                            PeerMessage::KeyAction {
                                                vk_code: 0x43, // C
                                                pressed: true,
                                            },
                                        ));
                                        let _ = cmd_tx.send(UiCommand::SendViewerMsg(
                                            PeerMessage::KeyAction {
                                                vk_code: 0x43,
                                                pressed: false,
                                            },
                                        ));
                                    }
                                    Event::Cut => {
                                        sent_key_this_frame = true;
                                        let _ = cmd_tx.send(UiCommand::SendViewerMsg(
                                            PeerMessage::KeyAction {
                                                vk_code: 0x58, // X
                                                pressed: true,
                                            },
                                        ));
                                        let _ = cmd_tx.send(UiCommand::SendViewerMsg(
                                            PeerMessage::KeyAction {
                                                vk_code: 0x58,
                                                pressed: false,
                                            },
                                        ));
                                    }
                                    Event::Paste(_) => {
                                        sent_key_this_frame = true;
                                        let _ = cmd_tx.send(UiCommand::SendViewerMsg(
                                            PeerMessage::KeyAction {
                                                vk_code: 0x56, // V
                                                pressed: true,
                                            },
                                        ));
                                        let _ = cmd_tx.send(UiCommand::SendViewerMsg(
                                            PeerMessage::KeyAction {
                                                vk_code: 0x56,
                                                pressed: false,
                                            },
                                        ));
                                    }
                                    Event::Ime(egui::ImeEvent::Commit(text)) => {
                                        if !text.is_empty() {
                                            let _ = cmd_tx.send(UiCommand::SendViewerMsg(
                                                PeerMessage::TextInput {
                                                    text: text.clone(),
                                                },
                                            ));
                                        }
                                    }
                                    Event::Text(text) => {
                                        if !text.is_empty()
                                            && (!sent_key_this_frame
                                                || text.chars().any(|c| !c.is_ascii()))
                                        {
                                            let _ = cmd_tx.send(UiCommand::SendViewerMsg(
                                                PeerMessage::TextInput {
                                                    text: text.clone(),
                                                },
                                            ));
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        });
                        self.viewer_mods = mods;
                    } else {
                        ui.centered_and_justified(|ui| {
                            ui.label(
                                RichText::new(format!("正在建立加密桌面流... ({status_text})"))
                                    .size(14.0)
                                    .color(Color32::from_rgb(190, 196, 208)),
                            );
                        });
                    }
                });

            if toggle_fullscreen {
                self.viewer_fullscreen = !self.viewer_fullscreen;
                if self.viewer_fullscreen {
                    self.viewer_fs_toolbar_expanded = self.viewer_fs_toolbar_pinned;
                    self.viewer_fs_toolbar_leave_at = None;
                }
                vctx.send_viewport_cmd(ViewportCommand::Fullscreen(self.viewer_fullscreen));
            }
        });

        if close_viewer {
            let _ = self.cmd_tx.send(UiCommand::DisconnectViewer);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_viewer_toolbar_row(
        &mut self,
        ui: &mut Ui,
        is_fullscreen_floating: bool,
        link_mode: &LinkMode,
        status_text: &str,
        rtt_ms: u64,
        fps: u32,
        rem_w: u32,
        rem_h: u32,
        owner_busy: bool,
        cur_preset: ImageQualityPreset,
        cmd_tx: &mpsc::UnboundedSender<UiCommand>,
        toggle_fullscreen: &mut bool,
        close_viewer: &mut bool,
        collapse_fs_toolbar_now: &mut bool,
    ) {
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let (badge_txt, badge_col) = match link_mode {
                LinkMode::P2pDirect(addr) => {
                    let txt = if is_fullscreen_floating {
                        "P2P 直连".to_string()
                    } else {
                        format!("P2P 直连 ({addr})")
                    };
                    (txt, Color32::from_rgb(74, 222, 128))
                }
                LinkMode::TcpRelay => ("中继转发".to_string(), Color32::from_rgb(96, 165, 250)),
                LinkMode::Negotiating => (status_text.to_string(), Color32::from_rgb(251, 191, 36)),
            };
            let (drect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
            ui.painter().circle_filled(drect.center(), 3.5, badge_col);
            ui.label(RichText::new(badge_txt).size(11.5).strong().color(badge_col));
            ui.label(
                RichText::new(format!("RTT {rtt_ms}ms · {fps}FPS · {rem_w}×{rem_h}"))
                    .size(11.0)
                    .color(Color32::from_rgb(195, 200, 210)),
            );

            if owner_busy {
                Frame::none()
                    .fill(Color32::from_rgb(180, 83, 9))
                    .rounding(Rounding::same(4.0))
                    .inner_margin(Margin::symmetric(6.0, 2.0))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("被控端礼让中")
                                .size(11.0)
                                .strong()
                                .color(Color32::WHITE),
                        );
                    });
            }

            if is_fullscreen_floating {
                ui.add_space(6.0);
                self.render_viewer_toolbar_actions_ltr(
                    ui,
                    true,
                    link_mode,
                    cur_preset,
                    cmd_tx,
                    toggle_fullscreen,
                    close_viewer,
                    collapse_fs_toolbar_now,
                );
            } else {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    self.render_viewer_toolbar_actions_rtl(
                        ui,
                        link_mode,
                        cur_preset,
                        cmd_tx,
                        toggle_fullscreen,
                        close_viewer,
                    );
                });
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn render_viewer_toolbar_actions_ltr(
        &mut self,
        ui: &mut Ui,
        is_fullscreen_floating: bool,
        link_mode: &LinkMode,
        cur_preset: ImageQualityPreset,
        cmd_tx: &mpsc::UnboundedSender<UiCommand>,
        toggle_fullscreen: &mut bool,
        close_viewer: &mut bool,
        collapse_fs_toolbar_now: &mut bool,
    ) {
        if matches!(link_mode, LinkMode::P2pDirect(_)) {
            let is_60 = self.viewer_p2p_max_fps >= 60;
            if ui
                .add(
                    egui::Button::new(
                        RichText::new(if is_60 { "60帧" } else { "30帧" })
                            .size(11.0)
                            .color(Color32::WHITE),
                    )
                    .fill(if is_60 {
                        Color32::from_rgb(22, 163, 74)
                    } else {
                        Color32::from_rgb(48, 52, 60)
                    })
                    .stroke(Stroke::NONE)
                    .rounding(Rounding::same(4.0)),
                )
                .on_hover_text("P2P 直连高帧率切换 (60 FPS / 30 FPS)")
                .clicked()
            {
                self.viewer_p2p_max_fps = if is_60 { 30 } else { 60 };
                let _ = cmd_tx.send(UiCommand::SendViewerMsg(PeerMessage::SetFrameRate {
                    max_fps: self.viewer_p2p_max_fps,
                }));
            }
        }

        for pr in ImageQualityPreset::all() {
            let active = cur_preset == pr;
            if ui
                .add(
                    egui::Button::new(
                        RichText::new(pr.short_label())
                            .size(11.0)
                            .color(Color32::WHITE),
                    )
                    .fill(if active {
                        Color32::from_rgb(53, 116, 240)
                    } else {
                        Color32::from_rgb(48, 52, 60)
                    })
                    .stroke(Stroke::NONE)
                    .rounding(Rounding::same(4.0)),
                )
                .on_hover_text(format!("切换画质：{}", pr.label()))
                .clicked()
            {
                self.shared.lock().unwrap().config.quality_preset = pr;
                let _ = cmd_tx.send(UiCommand::SendViewerMsg(PeerMessage::SetQuality {
                    preset: pr,
                }));
            }
        }

        if is_fullscreen_floating {
            let fill_on = self.viewer_fs_fill_screen;
            if ui
                .add(
                    egui::Button::new(
                        RichText::new(if fill_on { "铺满" } else { "等比" })
                            .size(11.0)
                            .color(Color32::WHITE),
                    )
                    .fill(if fill_on {
                        Color32::from_rgb(53, 116, 240)
                    } else {
                        Color32::from_rgb(48, 52, 60)
                    })
                    .stroke(Stroke::NONE)
                    .rounding(Rounding::same(4.0)),
                )
                .on_hover_text("切换全屏铺满（消除不同屏幕比例的黑边）或等比缩放")
                .clicked()
            {
                self.viewer_fs_fill_screen = !self.viewer_fs_fill_screen;
            }
        }

        if ui
            .add(
                egui::Button::new(RichText::new("文件传输").size(11.0).color(Color32::WHITE))
                    .fill(if self.fm_window_open {
                        Color32::from_rgb(53, 116, 240)
                    } else {
                        Color32::from_rgb(48, 52, 60)
                    })
                    .stroke(Stroke::NONE)
                    .rounding(Rounding::same(4.0)),
            )
            .on_hover_text("打开双栏文件传输管理器（支持下载、上传与剪贴板 Ctrl+C/V 同步）")
            .clicked()
        {
            self.open_file_manager();
        }

        let pending_clip_count = self
            .shared
            .lock()
            .unwrap()
            .viewer
            .as_ref()
            .and_then(|v| v.file_manager.pending_remote_clip_files.as_ref())
            .map(|(_, f)| f.len())
            .unwrap_or(0);
        if pending_clip_count > 0 {
            if ui
                .add(
                    egui::Button::new(
                        RichText::new(format!("拉取剪贴板({pending_clip_count})"))
                            .size(11.0)
                            .color(Color32::WHITE),
                    )
                    .fill(Color32::from_rgb(217, 119, 6))
                    .stroke(Stroke::NONE)
                    .rounding(Rounding::same(4.0)),
                )
                .on_hover_text("将远端已复制的大文件拉取到本机剪贴板，完成后可直接 Ctrl+V 粘贴")
                .clicked()
            {
                let _ = cmd_tx.send(UiCommand::ClipboardPullPendingFiles);
                self.open_file_manager();
            }
        }

        if ui
            .add(
                egui::Button::new(RichText::new("Ctrl+Alt+Del").size(11.0).color(Color32::WHITE))
                    .fill(Color32::from_rgb(48, 52, 60))
                    .stroke(Stroke::NONE)
                    .rounding(Rounding::same(4.0)),
            )
            .on_hover_text("发送 Ctrl+Alt+Del 唤醒锁屏/安全界面")
            .clicked()
        {
            let _ = cmd_tx.send(UiCommand::SendViewerMsg(PeerMessage::SendCtrlAltDel));
        }

        if is_fullscreen_floating {
            let pinned = self.viewer_fs_toolbar_pinned;
            if ui
                .add(
                    egui::Button::new(
                        RichText::new(if pinned { "已锁定" } else { "锁定" })
                            .size(11.0)
                            .color(Color32::WHITE),
                    )
                    .fill(if pinned {
                        Color32::from_rgb(53, 116, 240)
                    } else {
                        Color32::from_rgb(48, 52, 60)
                    })
                    .stroke(Stroke::NONE)
                    .rounding(Rounding::same(4.0)),
                )
                .on_hover_text("锁定工具条保持常驻，或取消锁定自动收缩")
                .clicked()
            {
                self.viewer_fs_toolbar_pinned = !self.viewer_fs_toolbar_pinned;
                if self.viewer_fs_toolbar_pinned {
                    self.viewer_fs_toolbar_expanded = true;
                }
            }

            if ui
                .add(
                    egui::Button::new(RichText::new("收起").size(11.0).color(Color32::WHITE))
                        .fill(Color32::from_rgb(48, 52, 60))
                        .stroke(Stroke::NONE)
                        .rounding(Rounding::same(4.0)),
                )
                .on_hover_text("立即收起工具条")
                .clicked()
            {
                *collapse_fs_toolbar_now = true;
            }
        }

        if ui
            .add(
                egui::Button::new(RichText::new("退出全屏").size(11.0).color(Color32::WHITE))
                    .fill(Color32::from_rgb(53, 116, 240))
                    .stroke(Stroke::NONE)
                    .rounding(Rounding::same(4.0)),
            )
            .on_hover_text("退出全屏显示 (快捷键 F11)")
            .clicked()
        {
            *toggle_fullscreen = true;
        }

        if ui
            .add(
                egui::Button::new(RichText::new("断开").size(11.0).color(Color32::WHITE))
                    .fill(Color32::from_rgb(220, 38, 38))
                    .stroke(Stroke::NONE)
                    .rounding(Rounding::same(4.0)),
            )
            .clicked()
        {
            *close_viewer = true;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_viewer_toolbar_actions_rtl(
        &mut self,
        ui: &mut Ui,
        link_mode: &LinkMode,
        cur_preset: ImageQualityPreset,
        cmd_tx: &mpsc::UnboundedSender<UiCommand>,
        toggle_fullscreen: &mut bool,
        close_viewer: &mut bool,
    ) {
        if ui
            .add(
                egui::Button::new(RichText::new("断开连接").size(11.5).color(Color32::WHITE))
                    .fill(Color32::from_rgb(220, 38, 38))
                    .stroke(Stroke::NONE)
                    .rounding(Rounding::same(4.0)),
            )
            .clicked()
        {
            *close_viewer = true;
        }
        if ui
            .add(
                egui::Button::new(RichText::new("全屏").size(11.5).color(Color32::WHITE))
                    .fill(Color32::from_rgb(48, 52, 60))
                    .stroke(Stroke::NONE)
                    .rounding(Rounding::same(4.0)),
            )
            .on_hover_text("进入真全屏显示 (快捷键 F11)")
            .clicked()
        {
            *toggle_fullscreen = true;
        }
        if ui
            .add(
                egui::Button::new(RichText::new("Ctrl+Alt+Del").size(11.0).color(Color32::WHITE))
                    .fill(Color32::from_rgb(48, 52, 60))
                    .stroke(Stroke::NONE)
                    .rounding(Rounding::same(4.0)),
            )
            .on_hover_text(
                "向被控端发送 Ctrl+Alt+Del（用于唤醒锁屏密码框/安全界面，需被控端运行系统权限服务）",
            )
            .clicked()
        {
            let _ = cmd_tx.send(UiCommand::SendViewerMsg(PeerMessage::SendCtrlAltDel));
        }
        if ui
            .add(
                egui::Button::new(RichText::new("文件传输").size(11.0).color(Color32::WHITE))
                    .fill(if self.fm_window_open {
                        Color32::from_rgb(53, 116, 240)
                    } else {
                        Color32::from_rgb(48, 52, 60)
                    })
                    .stroke(Stroke::NONE)
                    .rounding(Rounding::same(4.0)),
            )
            .on_hover_text("打开双栏文件传输管理器（支持下载、上传与剪贴板 Ctrl+C/V 同步）")
            .clicked()
        {
            self.open_file_manager();
        }
        let pending_clip_count = self
            .shared
            .lock()
            .unwrap()
            .viewer
            .as_ref()
            .and_then(|v| v.file_manager.pending_remote_clip_files.as_ref())
            .map(|(_, f)| f.len())
            .unwrap_or(0);
        if pending_clip_count > 0 {
            if ui
                .add(
                    egui::Button::new(
                        RichText::new(format!("拉取剪贴板({pending_clip_count})"))
                            .size(11.0)
                            .color(Color32::WHITE),
                    )
                    .fill(Color32::from_rgb(217, 119, 6))
                    .stroke(Stroke::NONE)
                    .rounding(Rounding::same(4.0)),
                )
                .on_hover_text("将远端已复制的大文件拉取到本机剪贴板，完成后可直接 Ctrl+V 粘贴")
                .clicked()
            {
                let _ = cmd_tx.send(UiCommand::ClipboardPullPendingFiles);
                self.open_file_manager();
            }
        }
        for pr in [
            ImageQualityPreset::Original8K,
            ImageQualityPreset::Ultra4K,
            ImageQualityPreset::High,
            ImageQualityPreset::Balanced,
            ImageQualityPreset::Smooth,
        ] {
            let active = cur_preset == pr;
            if ui
                .add(
                    egui::Button::new(
                        RichText::new(pr.short_label())
                            .size(11.0)
                            .color(Color32::WHITE),
                    )
                    .fill(if active {
                        Color32::from_rgb(53, 116, 240)
                    } else {
                        Color32::from_rgb(48, 52, 60)
                    })
                    .stroke(Stroke::NONE)
                    .rounding(Rounding::same(4.0)),
                )
                .on_hover_text(format!("切换画质：{}", pr.label()))
                .clicked()
            {
                self.shared.lock().unwrap().config.quality_preset = pr;
                let _ = cmd_tx.send(UiCommand::SendViewerMsg(PeerMessage::SetQuality {
                    preset: pr,
                }));
            }
        }
        if matches!(link_mode, LinkMode::P2pDirect(_)) {
            let is_60 = self.viewer_p2p_max_fps >= 60;
            if ui
                .add(
                    egui::Button::new(
                        RichText::new(if is_60 { "60帧" } else { "30帧" })
                            .size(11.0)
                            .color(Color32::WHITE),
                    )
                    .fill(if is_60 {
                        Color32::from_rgb(22, 163, 74)
                    } else {
                        Color32::from_rgb(48, 52, 60)
                    })
                    .stroke(Stroke::NONE)
                    .rounding(Rounding::same(4.0)),
                )
                .on_hover_text("P2P 直连支持高帧率模式，点击在 60 FPS 与 30 FPS 间切换")
                .clicked()
            {
                self.viewer_p2p_max_fps = if is_60 { 30 } else { 60 };
                let _ = cmd_tx.send(UiCommand::SendViewerMsg(PeerMessage::SetFrameRate {
                    max_fps: self.viewer_p2p_max_fps,
                }));
            }
        }
    }
    fn open_file_manager(&mut self) {
        self.fm_window_open = true;
        self.refresh_local_files();
        if !self.fm_remote_initialized {
            self.fm_remote_initialized = true;
            let _ = self.cmd_tx.send(UiCommand::FileListRemote {
                path: "~desktop".to_string(),
            });
        }
    }

    fn refresh_local_files(&mut self) {
        if let Ok((resolved, entries)) = list_directory(&self.fm_local_path) {
            self.fm_local_path = resolved;
            self.fm_local_entries = entries;
            self.fm_local_selected.clear();
        }
    }

    fn render_file_manager_viewport(&mut self, ctx: &Context, p: ThemePalette) {
        let vp_id = ViewportId::from_hash_of("rc_file_manager_window");
        let fm_snap = {
            let st = self.shared.lock().unwrap();
            st.viewer.as_ref().map(|v| {
                (
                    v.peer_name.clone(),
                    v.peer_id.clone(),
                    v.file_manager.clone(),
                )
            })
        };

        let Some((peer_name, peer_id, fm_state)) = fm_snap else {
            if self.fm_window_open {
                ctx.send_viewport_cmd_to(vp_id, ViewportCommand::Visible(false));
                ctx.send_viewport_cmd_to(vp_id, ViewportCommand::Close);
                self.fm_window_open = false;
            }
            self.fm_remote_initialized = false;
            self.fm_local_selected.clear();
            self.fm_remote_selected.clear();
            return;
        };

        if !self.fm_window_open {
            return;
        }

        // Pre-warm icon cache for visible local & remote entries using native Windows Shell icons
        let mut icon_keys_needed: Vec<(String, bool, bool, String)> = Vec::new();
        for entry in self
            .fm_local_entries
            .iter()
            .chain(fm_state.remote_entries.iter())
        {
            let (key, is_drive, is_dir, ext) = file_entry_icon_key(entry);
            if !self.fm_icon_cache.contains_key(&key) {
                icon_keys_needed.push((key, is_drive, is_dir, ext));
            }
        }
        for (key, is_drive, is_dir, ext) in icon_keys_needed {
            if self.fm_icon_cache.contains_key(&key) {
                continue;
            }
            let tex = load_windows_shell_icon_rgba(is_drive, is_dir, &ext).map(|(w, h, rgba)| {
                ctx.load_texture(
                    format!("fm_shell_icon_{key}"),
                    egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba),
                    TextureOptions::LINEAR,
                )
            });
            self.fm_icon_cache.insert(key, tex);
        }

        let title = format!(
            "文件传输 - {} ({})",
            peer_name,
            AppConfig::format_device_id(&peer_id)
        );
        let builder = ViewportBuilder::default()
            .with_title(title)
            .with_inner_size([920.0, 580.0])
            .with_min_inner_size([740.0, 440.0]);

        let mut close_fm = false;
        let cmd_tx = self.cmd_tx.clone();
        let mut navigate_local: Option<String> = None;
        let mut navigate_remote: Option<String> = None;
        let mut download_list: Vec<String> = Vec::new();
        let mut upload_list: Vec<String> = Vec::new();
        let mut cancel_tid: Option<u32> = None;
        let mut toggle_clip_sync: Option<bool> = None;
        let mut trigger_pull_pending_clip = false;

        ctx.show_viewport_immediate(vp_id, builder, |vctx, _class| {
            if vctx.input(|i| i.viewport().close_requested()) {
                close_fm = true;
            }

            // Top strip: Clipboard sync switch + pending large clipboard banner
            egui::TopBottomPanel::top("fm_top_bar")
                .frame(
                    Frame::none()
                        .fill(p.sidebar_bg)
                        .stroke(Stroke::new(1.0_f32, p.border))
                        .inner_margin(Margin::symmetric(14.0, 8.0)),
                )
                .show(vctx, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let mut sync_on = fm_state.clipboard_sync_enabled;
                        if ui
                            .checkbox(&mut sync_on, "双向剪贴板同步（文字 & ≤20MB 文件 Ctrl+C/V）")
                            .changed()
                        {
                            toggle_clip_sync = Some(sync_on);
                        }

                        if let Some(hint) = &fm_state.clip_status_hint {
                            ui.add_space(12.0);
                            ui.label(RichText::new(hint).size(11.5).color(p.ok));
                        }

                        if let Some((_seq, files)) = &fm_state.pending_remote_clip_files {
                            let total_sz: u64 = files.iter().map(|f| f.size).sum();
                            ui.add_space(12.0);
                            Frame::none()
                                .fill(p.warn.linear_multiply(0.18))
                                .rounding(Rounding::same(5.0))
                                .inner_margin(Margin::symmetric(8.0, 3.0))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(format!(
                                                "远端已复制 {} 项 ({})",
                                                files.len(),
                                                format_file_size(total_sz)
                                            ))
                                            .size(11.5)
                                            .color(p.text_primary),
                                        );
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("下载到本机剪贴板")
                                                        .size(11.0)
                                                        .color(Color32::WHITE),
                                                )
                                                .fill(p.accent)
                                                .stroke(Stroke::NONE)
                                                .rounding(Rounding::same(4.0)),
                                            )
                                            .clicked()
                                        {
                                            trigger_pull_pending_clip = true;
                                        }
                                    });
                                });
                        }
                    });
                });

            // Bottom transfer queue drawer
            egui::TopBottomPanel::bottom("fm_transfer_queue")
                .exact_height(150.0)
                .frame(
                    Frame::none()
                        .fill(p.sidebar_bg)
                        .stroke(Stroke::new(1.0_f32, p.border))
                        .inner_margin(Margin::symmetric(14.0, 8.0)),
                )
                .show(vctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("传输任务队列 ({})", fm_state.transfers.len()))
                                .size(12.5)
                                .strong()
                                .color(p.text_primary),
                        );
                        ui.label(
                            RichText::new("端到端加密 · SHA-256 自动校验")
                                .size(11.0)
                                .color(p.text_muted),
                        );
                    });
                    ui.add_space(4.0);
                    if fm_state.transfers.is_empty() {
                        ui.label(
                            RichText::new(
                                "暂无传输任务：可在下方勾选文件点击下载/上传，或直接在远端按 Ctrl+C 复制文件。",
                            )
                            .size(11.5)
                            .color(p.text_muted),
                        );
                    } else {
                        ScrollArea::vertical()
                            .id_salt("fm_queue_scroll")
                            .show(ui, |ui| {
                                for item in &fm_state.transfers {
                                    let pct = if item.total_size > 0 {
                                        (item.transferred_bytes as f32 / item.total_size as f32)
                                            .clamp(0.0, 1.0)
                                    } else if item.status == TransferStatus::Completed {
                                        1.0
                                    } else {
                                        0.0
                                    };
                                    ui.horizontal(|ui| {
                                        let dir_lbl = if item.is_clipboard_stage {
                                            "剪贴板"
                                        } else if item.direction == TransferDirection::Download {
                                            "下载"
                                        } else {
                                            "上传"
                                        };
                                        let dir_col = match item.direction {
                                            TransferDirection::Download => p.accent,
                                            TransferDirection::Upload => p.ok,
                                        };
                                        ui.label(
                                            RichText::new(format!("[{dir_lbl}]"))
                                                .size(11.5)
                                                .strong()
                                                .color(dir_col),
                                        );
                                        ui.label(
                                            RichText::new(truncate_text(&item.file_name, 26))
                                                .size(11.5)
                                                .color(p.text_primary),
                                        );
                                        ui.add(
                                            egui::ProgressBar::new(pct)
                                                .desired_width(150.0)
                                                .text(format!("{:.0}%", pct * 100.0)),
                                        );
                                        let spd = if item.status == TransferStatus::Active {
                                            format!("{}/s", format_file_size(item.bytes_per_sec as u64))
                                        } else {
                                            format_file_size(item.total_size)
                                        };
                                        ui.label(
                                            RichText::new(spd).size(11.0).color(p.text_secondary),
                                        );
                                        let st_col = match item.status {
                                            TransferStatus::Completed => p.ok,
                                            TransferStatus::Failed => p.danger,
                                            TransferStatus::Cancelled => p.text_muted,
                                            _ => p.accent,
                                        };
                                        ui.label(
                                            RichText::new(&item.message).size(11.0).color(st_col),
                                        );
                                        if matches!(
                                            item.status,
                                            TransferStatus::Active | TransferStatus::Pending
                                        ) && ui.small_button("取消").clicked()
                                        {
                                            cancel_tid = Some(item.transfer_id);
                                        }
                                    });
                                }
                            });
                    }
                });

            // Center dual-pane: Left = Local PC, Right = Controlled PC
            egui::CentralPanel::default()
                .frame(
                    Frame::none()
                        .fill(p.canvas_bg)
                        .inner_margin(Margin::symmetric(12.0, 10.0)),
                )
                .show(vctx, |ui| {
                    let total_w = ui.available_width();
                    let pane_w = ((total_w - 14.0) * 0.5).max(200.0);
                    let pane_h = ui.available_height();

                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 14.0;

                        // ---- LEFT PANE: LOCAL FILES ----
                        ui.allocate_ui_with_layout(
                            Vec2::new(pane_w, pane_h),
                            Layout::top_down(Align::LEFT),
                            |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("本机文件")
                                            .size(13.5)
                                            .strong()
                                            .color(p.text_primary),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("上传选中 →")
                                                        .size(11.5)
                                                        .color(Color32::WHITE),
                                                )
                                                .fill(p.accent)
                                                .stroke(Stroke::NONE)
                                                .rounding(Rounding::same(5.0)),
                                            )
                                            .clicked()
                                        {
                                            for sel in &self.fm_local_selected {
                                                upload_list.push(sel.clone());
                                            }
                                        }
                                    });
                                });
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    if ui.small_button("盘符").clicked() {
                                        navigate_local = Some(String::new());
                                    }
                                    if ui.small_button("桌面").clicked() {
                                        navigate_local = Some("~desktop".to_string());
                                    }
                                    if ui.small_button("下载").clicked() {
                                        navigate_local = Some("~downloads".to_string());
                                    }
                                    if ui.small_button("↑ 上级").clicked() {
                                        navigate_local = Some(parent_directory(&self.fm_local_path));
                                    }
                                    if ui.small_button("刷新").clicked() {
                                        navigate_local = Some(self.fm_local_path.clone());
                                    }
                                });
                                ui.label(
                                    RichText::new(if self.fm_local_path.is_empty() {
                                        "此电脑 (全部盘符)"
                                    } else {
                                        &self.fm_local_path
                                    })
                                    .size(11.0)
                                    .color(p.text_muted),
                                );
                                ui.add_space(4.0);
                                Frame::none()
                                    .fill(p.surface_subtle)
                                    .stroke(Stroke::new(1.0_f32, p.border))
                                    .rounding(Rounding::same(6.0))
                                    .inner_margin(Margin::same(6.0))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.set_height(ui.available_height());
                                        ScrollArea::vertical()
                                            .id_salt("fm_local_scroll")
                                            .show(ui, |ui| {
                                                for entry in &self.fm_local_entries {
                                                    let (key, _, _, _) = file_entry_icon_key(entry);
                                                    let icon_tex = self
                                                        .fm_icon_cache
                                                        .get(&key)
                                                        .and_then(|o| o.as_ref());
                                                    let mut checked = self
                                                        .fm_local_selected
                                                        .contains(&entry.path);
                                                    let (toggled, double_clicked) =
                                                        render_file_explorer_row(
                                                            ui,
                                                            entry,
                                                            icon_tex,
                                                            &mut checked,
                                                            p,
                                                        );
                                                    if toggled {
                                                        if checked {
                                                            self.fm_local_selected
                                                                .insert(entry.path.clone());
                                                        } else {
                                                            self.fm_local_selected
                                                                .remove(&entry.path);
                                                        }
                                                    }
                                                    if double_clicked {
                                                        if entry.is_dir {
                                                            navigate_local =
                                                                Some(entry.path.clone());
                                                        } else {
                                                            upload_list.push(entry.path.clone());
                                                        }
                                                    }
                                                }
                                            });
                                    });
                            },
                        );

                        // ---- RIGHT PANE: REMOTE (CONTROLLED) FILES ----
                        ui.allocate_ui_with_layout(
                            Vec2::new(pane_w, pane_h),
                            Layout::top_down(Align::LEFT),
                            |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("被控端文件")
                                            .size(13.5)
                                            .strong()
                                            .color(p.text_primary),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("← 下载选中到本机")
                                                        .size(11.5)
                                                        .color(Color32::WHITE),
                                                )
                                                .fill(p.ok)
                                                .stroke(Stroke::NONE)
                                                .rounding(Rounding::same(5.0)),
                                            )
                                            .clicked()
                                        {
                                            for sel in &self.fm_remote_selected {
                                                download_list.push(sel.clone());
                                            }
                                        }
                                    });
                                });
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    if ui.small_button("盘符").clicked() {
                                        navigate_remote = Some(String::new());
                                    }
                                    if ui.small_button("桌面").clicked() {
                                        navigate_remote = Some("~desktop".to_string());
                                    }
                                    if ui.small_button("下载").clicked() {
                                        navigate_remote = Some("~downloads".to_string());
                                    }
                                    if ui.small_button("↑ 上级").clicked() {
                                        navigate_remote =
                                            Some(parent_directory(&fm_state.remote_path));
                                    }
                                    if ui.small_button("刷新").clicked() {
                                        navigate_remote = Some(fm_state.remote_path.clone());
                                    }
                                });
                                ui.label(
                                    RichText::new(if fm_state.remote_loading {
                                        "正在读取被控端目录..."
                                    } else if fm_state.remote_path.is_empty() {
                                        "被控端此电脑 (全部盘符)"
                                    } else {
                                        &fm_state.remote_path
                                    })
                                    .size(11.0)
                                    .color(p.text_muted),
                                );
                                ui.add_space(4.0);
                                Frame::none()
                                    .fill(p.surface_subtle)
                                    .stroke(Stroke::new(1.0_f32, p.border))
                                    .rounding(Rounding::same(6.0))
                                    .inner_margin(Margin::same(6.0))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.set_height(ui.available_height());
                                        if let Some(err) = &fm_state.remote_error {
                                            ui.label(
                                                RichText::new(err).size(12.0).color(p.danger),
                                            );
                                        }
                                        ScrollArea::vertical()
                                            .id_salt("fm_remote_scroll")
                                            .show(ui, |ui| {
                                                for entry in &fm_state.remote_entries {
                                                    let (key, _, _, _) = file_entry_icon_key(entry);
                                                    let icon_tex = self
                                                        .fm_icon_cache
                                                        .get(&key)
                                                        .and_then(|o| o.as_ref());
                                                    let mut checked = self
                                                        .fm_remote_selected
                                                        .contains(&entry.path);
                                                    let (toggled, double_clicked) =
                                                        render_file_explorer_row(
                                                            ui,
                                                            entry,
                                                            icon_tex,
                                                            &mut checked,
                                                            p,
                                                        );
                                                    if toggled {
                                                        if checked {
                                                            self.fm_remote_selected
                                                                .insert(entry.path.clone());
                                                        } else {
                                                            self.fm_remote_selected
                                                                .remove(&entry.path);
                                                        }
                                                    }
                                                    if double_clicked {
                                                        if entry.is_dir {
                                                            navigate_remote =
                                                                Some(entry.path.clone());
                                                        } else {
                                                            download_list.push(entry.path.clone());
                                                        }
                                                    }
                                                }
                                            });
                                    });
                            },
                        );
                    });
                });

            // Force standard arrow cursor across the entire file transfer window (no I-beam/hand flicker)
            vctx.output_mut(|o| {
                o.cursor_icon = egui::CursorIcon::Default;
            });
        });

        if close_fm {
            self.fm_window_open = false;
        }
        if let Some(enabled) = toggle_clip_sync {
            let mut st = self.shared.lock().unwrap();
            if let Some(v) = &mut st.viewer {
                v.file_manager.clipboard_sync_enabled = enabled;
            }
        }
        if trigger_pull_pending_clip {
            let _ = cmd_tx.send(UiCommand::ClipboardPullPendingFiles);
        }
        if let Some(path) = navigate_local {
            self.fm_local_path = path;
            self.refresh_local_files();
        }
        if let Some(path) = navigate_remote {
            self.fm_remote_selected.clear();
            let _ = cmd_tx.send(UiCommand::FileListRemote { path });
        }
        if !download_list.is_empty() {
            let dest_dir = if self.fm_local_path.trim().is_empty() {
                default_download_dir()
            } else {
                std::path::PathBuf::from(&self.fm_local_path)
            };
            for rpath in download_list {
                let _ = cmd_tx.send(UiCommand::FileDownload {
                    remote_path: rpath,
                    local_dir: dest_dir.clone(),
                });
            }
            self.fm_remote_selected.clear();
        }
        if !upload_list.is_empty() {
            let rdir = if fm_state.remote_path.trim().is_empty() {
                "~downloads".to_string()
            } else {
                fm_state.remote_path.clone()
            };
            for lpath in upload_list {
                let _ = cmd_tx.send(UiCommand::FileUpload {
                    local_path: std::path::PathBuf::from(lpath),
                    remote_dir: rdir.clone(),
                });
            }
            self.fm_local_selected.clear();
        }
        if let Some(tid) = cancel_tid {
            let _ = cmd_tx.send(UiCommand::FileCancel { transfer_id: tid });
        }
    }
}

// ======================= Reusable Styled Controls =======================

#[derive(Clone, Copy)]
enum NavIconKind {
    Assist,
    Devices,
}

#[derive(Clone, Copy)]
enum IconBtnKind {
    Copy,
    Refresh,
    Eye,
    EyeOff,
    Plus,
    Edit,
}

fn sidebar_nav_item(
    ui: &mut Ui,
    label: &str,
    selected: bool,
    icon: NavIconKind,
    p: ThemePalette,
) -> egui::Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 40.0), Sense::click());
    let bg = if selected {
        p.nav_active_bg
    } else if resp.hovered() {
        p.hover_bg
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, Rounding::same(8.0), bg);

    let icon_col = if selected {
        if p.is_dark {
            Color32::from_rgb(107, 155, 250)
        } else {
            p.accent
        }
    } else {
        p.text_muted
    };
    let icon_pos = Pos2::new(rect.min.x + 22.0, rect.center().y);
    match icon {
        NavIconKind::Assist => draw_assist_icon(ui.painter(), icon_pos, icon_col),
        NavIconKind::Devices => draw_device_ring_icon(ui.painter(), icon_pos, icon_col),
    }

    ui.painter().text(
        Pos2::new(rect.min.x + 42.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.5),
        if selected {
            p.text_primary
        } else {
            p.text_secondary
        },
    );
    resp
}

fn device_tree_row(
    ui: &mut Ui,
    title: &str,
    tag: Option<&str>,
    online: bool,
    selected: bool,
    p: ThemePalette,
) -> egui::Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 36.0), Sense::click());
    let bg = if selected {
        p.surface_subtle
    } else if resp.hovered() {
        p.hover_bg
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, Rounding::same(6.0), bg);

    // 4-square Windows-style icon matching screenshot 1!
    let icon_col = if online {
        p.ok
    } else {
        Color32::from_rgb(180, 185, 194)
    };
    draw_four_squares_icon(
        ui.painter(),
        Pos2::new(rect.min.x + 16.0, rect.center().y),
        icon_col,
    );

    ui.painter().text(
        Pos2::new(rect.min.x + 32.0, rect.center().y),
        Align2::LEFT_CENTER,
        truncate_text(title, 14),
        FontId::proportional(13.0),
        p.text_primary,
    );

    if let Some(t) = tag {
        let tag_rect = Rect::from_min_size(
            Pos2::new(rect.max.x - 42.0, rect.center().y - 9.0),
            Vec2::new(34.0, 18.0),
        );
        ui.painter()
            .rect_stroke(tag_rect, Rounding::same(3.0), Stroke::new(1.0_f32, p.border));
        ui.painter().text(
            tag_rect.center(),
            Align2::CENTER_CENTER,
            t,
            FontId::proportional(10.5),
            p.text_muted,
        );
    }

    resp
}

fn custom_radio_item(ui: &mut Ui, label: &str, selected: bool, p: ThemePalette) -> egui::Response {
    let text_w = (label.chars().count() as f32) * 10.5 + 24.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(text_w.max(96.0), 22.0), Sense::click());
    let c = Pos2::new(rect.min.x + 7.5, rect.center().y);
    if selected {
        ui.painter()
            .circle_stroke(c, 6.5, Stroke::new(1.3_f32, p.accent));
        ui.painter().circle_filled(c, 3.6, p.accent);
    } else {
        ui.painter().circle_stroke(
            c,
            6.5,
            Stroke::new(
                1.2_f32,
                if resp.hovered() { p.accent } else { p.text_muted },
            ),
        );
    }
    ui.painter().text(
        Pos2::new(rect.min.x + 20.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.5),
        p.text_primary,
    );
    resp
}

fn setting_row(
    ui: &mut Ui,
    title: &str,
    subtitle: &str,
    p: ThemePalette,
    right_control: impl FnOnce(&mut Ui),
) {
    Frame::none()
        .fill(p.surface_subtle)
        .stroke(Stroke::new(1.0_f32, p.border))
        .rounding(Rounding::same(8.0))
        .inner_margin(Margin::symmetric(14.0, 8.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new(title).size(13.0).color(p.text_primary));
                    ui.label(RichText::new(subtitle).size(11.5).color(p.text_muted));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), right_control);
            });
        });
}

fn primary_btn(ui: &mut Ui, text: &str, size: Vec2, p: ThemePalette) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let bg = if resp.hovered() {
        p.accent_hover
    } else {
        p.accent
    };
    ui.painter().rect_filled(rect, Rounding::same(6.0), bg);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(13.0),
        Color32::WHITE,
    );
    resp
}

fn secondary_btn(ui: &mut Ui, text: &str, size: Vec2, p: ThemePalette) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let bg = if resp.hovered() {
        p.hover_bg
    } else {
        p.canvas_bg
    };
    ui.painter().rect_filled(rect, Rounding::same(6.0), bg);
    ui.painter()
        .rect_stroke(rect, Rounding::same(6.0), Stroke::new(1.0_f32, p.input_border));
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(12.5),
        p.text_primary,
    );
    resp
}

fn link_btn(ui: &mut Ui, text: &str, color: Color32) -> egui::Response {
    let resp = ui.add(egui::Button::new(RichText::new(text).size(12.5).color(color)).frame(false));
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

fn toggle_switch(ui: &mut Ui, on: &mut bool, p: ThemePalette) -> bool {
    let size = Vec2::new(40.0, 20.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let mut changed = false;
    if resp.clicked() {
        *on = !*on;
        changed = true;
    }
    let radius = rect.height() * 0.5;
    if *on {
        let fill = if resp.hovered() {
            p.accent_hover
        } else {
            p.accent
        };
        ui.painter().rect_filled(rect, Rounding::same(radius), fill);
        ui.painter().circle_filled(
            Pos2::new(rect.max.x - radius, rect.center().y),
            6.2,
            Color32::WHITE,
        );
    } else {
        ui.painter()
            .rect_filled(rect, Rounding::same(radius), p.canvas_bg);
        ui.painter().rect_stroke(
            rect,
            Rounding::same(radius),
            Stroke::new(1.2_f32, p.text_muted),
        );
        ui.painter().circle_filled(
            Pos2::new(rect.min.x + radius, rect.center().y),
            5.5,
            p.text_muted,
        );
    }
    changed
}

fn segmented_pair<T: Copy + PartialEq>(
    ui: &mut Ui,
    current: &mut T,
    opt_a: (T, &str),
    opt_b: (T, &str),
    p: ThemePalette,
) -> bool {
    let mut changed = false;
    Frame::none()
        .fill(p.canvas_bg)
        .stroke(Stroke::new(1.0_f32, p.border))
        .rounding(Rounding::same(6.0))
        .inner_margin(Margin::same(2.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (val, lbl) in [opt_a, opt_b] {
                    let active = *current == val;
                    let resp = ui.add(
                        egui::Button::new(RichText::new(lbl).size(11.5).color(if active {
                            Color32::WHITE
                        } else {
                            p.text_secondary
                        }))
                        .fill(if active {
                            p.accent
                        } else {
                            Color32::TRANSPARENT
                        })
                        .stroke(Stroke::NONE)
                        .rounding(Rounding::same(4.0))
                        .min_size(Vec2::new(82.0, 24.0)),
                    );
                    if resp.clicked() && !active {
                        *current = val;
                        changed = true;
                    }
                }
            });
        });
    changed
}

fn status_pill(ui: &mut Ui, text: &str, fg: Color32, bg: Color32) {
    Frame::none()
        .fill(bg)
        .rounding(Rounding::same(4.0))
        .inner_margin(Margin::symmetric(7.0, 2.0))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.0).color(fg));
        });
}

fn flat_icon_btn(ui: &mut Ui, kind: IconBtnKind, tip: &str, p: ThemePalette) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, Rounding::same(5.0), p.hover_bg);
    }
    let fg = if resp.hovered() {
        p.text_primary
    } else {
        p.text_muted
    };
    draw_icon_kind(ui.painter(), rect.center(), kind, fg);
    resp.on_hover_text(tip)
}

fn circle_icon_btn(ui: &mut Ui, kind: IconBtnKind, tip: &str, p: ThemePalette) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    let bg = if resp.hovered() {
        p.hover_bg
    } else {
        p.surface_subtle
    };
    ui.painter().circle_filled(rect.center(), 14.0, bg);
    let fg = if resp.hovered() {
        p.text_primary
    } else {
        p.text_secondary
    };
    draw_icon_kind(ui.painter(), rect.center(), kind, fg);
    resp.on_hover_text(tip)
}

fn thin_divider(ui: &mut Ui, p: ThemePalette) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 1.0), Sense::hover());
    ui.painter().line_segment(
        [
            Pos2::new(rect.min.x, rect.center().y),
            Pos2::new(rect.max.x, rect.center().y),
        ],
        Stroke::new(1.0_f32, p.border),
    );
}

fn draw_modal_backdrop(ctx: &Context, id: &str) {
    let rect = ctx.screen_rect();
    egui::Area::new(egui::Id::new(id))
        .order(Order::Middle)
        .fixed_pos(rect.min)
        .show(ctx, |ui| {
            let (r, _) = ui.allocate_exact_size(rect.size(), Sense::click());
            ui.painter()
                .rect_filled(r, Rounding::ZERO, Color32::from_rgba_unmultiplied(0, 0, 0, 72));
        });
}

fn truncate_text(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let taken: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{taken}...")
    } else {
        taken
    }
}

// ======================= Crisp Vector Icons =======================

fn draw_icon_kind(painter: &egui::Painter, c: Pos2, kind: IconBtnKind, fg: Color32) {
    let s = Stroke::new(1.25_f32, fg);
    match kind {
        IconBtnKind::Copy => {
            let r1 = Rect::from_center_size(Pos2::new(c.x - 1.5, c.y + 1.5), Vec2::new(8.0, 9.0));
            painter.rect_stroke(r1, Rounding::same(1.5), s);
            painter.line_segment(
                [Pos2::new(c.x - 2.5, c.y - 5.5), Pos2::new(c.x + 5.0, c.y - 5.5)],
                s,
            );
            painter.line_segment(
                [Pos2::new(c.x + 5.0, c.y - 5.5), Pos2::new(c.x + 5.0, c.y + 3.0)],
                s,
            );
        }
        IconBtnKind::Refresh => {
            let r = 5.2f32;
            let pts: Vec<Pos2> = (0..=14)
                .map(|i| {
                    let a = -0.6 + (i as f32 / 14.0) * 4.8;
                    Pos2::new(c.x + r * a.cos(), c.y + r * a.sin())
                })
                .collect();
            painter.add(egui::Shape::line(pts, s));
            let tip = Pos2::new(c.x + r * (-0.6f32).cos(), c.y + r * (-0.6f32).sin());
            painter.line_segment([tip, Pos2::new(tip.x - 3.3, tip.y + 0.2)], s);
            painter.line_segment([tip, Pos2::new(tip.x - 0.3, tip.y - 3.3)], s);
        }
        IconBtnKind::Eye => {
            let top: Vec<Pos2> = (0..=10)
                .map(|i| {
                    let t = (i as f32 / 10.0) * 2.0 - 1.0;
                    Pos2::new(c.x + t * 6.5, c.y - (1.0 - t * t) * 4.0)
                })
                .collect();
            let bot: Vec<Pos2> = (0..=10)
                .map(|i| {
                    let t = (i as f32 / 10.0) * 2.0 - 1.0;
                    Pos2::new(c.x + t * 6.5, c.y + (1.0 - t * t) * 4.0)
                })
                .collect();
            painter.add(egui::Shape::line(top, s));
            painter.add(egui::Shape::line(bot, s));
            painter.circle_filled(c, 2.0, fg);
        }
        IconBtnKind::EyeOff => {
            // Closed eyelid arc with tiny lashes matching screenshot 2!
            let arc: Vec<Pos2> = (0..=10)
                .map(|i| {
                    let t = (i as f32 / 10.0) * 2.0 - 1.0;
                    Pos2::new(c.x + t * 6.2, c.y - 1.0 + (1.0 - t * t) * 3.8)
                })
                .collect();
            painter.add(egui::Shape::line(arc, s));
            painter.line_segment(
                [Pos2::new(c.x - 4.0, c.y + 1.8), Pos2::new(c.x - 5.2, c.y + 4.0)],
                s,
            );
            painter.line_segment(
                [Pos2::new(c.x, c.y + 2.8), Pos2::new(c.x, c.y + 5.2)],
                s,
            );
            painter.line_segment(
                [Pos2::new(c.x + 4.0, c.y + 1.8), Pos2::new(c.x + 5.2, c.y + 4.0)],
                s,
            );
        }
        IconBtnKind::Plus => {
            painter.line_segment([Pos2::new(c.x - 5.0, c.y), Pos2::new(c.x + 5.0, c.y)], s);
            painter.line_segment([Pos2::new(c.x, c.y - 5.0), Pos2::new(c.x, c.y + 5.0)], s);
        }
        IconBtnKind::Edit => {
            let r = Rect::from_center_size(Pos2::new(c.x - 0.5, c.y + 0.5), Vec2::splat(9.5));
            painter.rect_stroke(r, Rounding::same(1.5), s);
            painter.line_segment(
                [Pos2::new(c.x - 1.0, c.y + 1.0), Pos2::new(c.x + 5.0, c.y - 5.0)],
                Stroke::new(1.3_f32, fg),
            );
        }
    }
}

fn draw_gear_icon(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32) {
    let stroke = Stroke::new(1.25_f32, color);
    painter.circle_stroke(center, radius * 0.42, stroke);
    painter.circle_stroke(center, radius * 0.78, stroke);
    for i in 0..8 {
        let angle = (i as f32) * std::f32::consts::FRAC_PI_4;
        let inner = Pos2::new(
            center.x + radius * 0.76 * angle.cos(),
            center.y + radius * 0.76 * angle.sin(),
        );
        let outer = Pos2::new(
            center.x + radius * 1.12 * angle.cos(),
            center.y + radius * 1.12 * angle.sin(),
        );
        painter.line_segment([inner, outer], Stroke::new(1.35_f32, color));
    }
}

fn draw_arrow_left_icon(painter: &egui::Painter, center: Pos2, color: Color32) {
    let s = Stroke::new(1.3_f32, color);
    painter.line_segment(
        [Pos2::new(center.x - 4.5, center.y), Pos2::new(center.x + 4.5, center.y)],
        s,
    );
    painter.line_segment(
        [Pos2::new(center.x - 4.5, center.y), Pos2::new(center.x - 0.8, center.y - 3.6)],
        s,
    );
    painter.line_segment(
        [Pos2::new(center.x - 4.5, center.y), Pos2::new(center.x - 0.8, center.y + 3.6)],
        s,
    );
}

fn draw_chevron_right(painter: &egui::Painter, center: Pos2, color: Color32) {
    let s = Stroke::new(1.25_f32, color);
    painter.line_segment(
        [Pos2::new(center.x - 2.0, center.y - 4.0), Pos2::new(center.x + 2.0, center.y)],
        s,
    );
    painter.line_segment(
        [Pos2::new(center.x + 2.0, center.y), Pos2::new(center.x - 2.0, center.y + 4.0)],
        s,
    );
}

fn draw_star_emblem(painter: &egui::Painter, center: Pos2, r: f32, color: Color32) {
    let mut ring = Vec::with_capacity(10);
    for i in 0..10 {
        let angle = -std::f32::consts::FRAC_PI_2 + (i as f32) * std::f32::consts::PI / 5.0;
        let rad = if i % 2 == 0 { r } else { r * 0.45 };
        ring.push(Pos2::new(center.x + rad * angle.cos(), center.y + rad * angle.sin()));
    }
    for i in 0..10 {
        let a = ring[i];
        let b = ring[(i + 1) % 10];
        painter.add(egui::Shape::convex_polygon(
            vec![center, a, b],
            color,
            Stroke::NONE,
        ));
    }
}

fn draw_assist_icon(painter: &egui::Painter, center: Pos2, color: Color32) {
    let s = Stroke::new(1.5_f32, color);
    painter.line_segment(
        [Pos2::new(center.x - 6.0, center.y - 2.6), Pos2::new(center.x + 6.0, center.y - 2.6)],
        s,
    );
    painter.line_segment(
        [Pos2::new(center.x + 6.0, center.y - 2.6), Pos2::new(center.x + 2.6, center.y - 5.6)],
        s,
    );
    painter.line_segment(
        [Pos2::new(center.x + 6.0, center.y + 2.6), Pos2::new(center.x - 6.0, center.y + 2.6)],
        s,
    );
    painter.line_segment(
        [Pos2::new(center.x - 6.0, center.y + 2.6), Pos2::new(center.x - 2.6, center.y + 5.6)],
        s,
    );
}

fn draw_device_ring_icon(painter: &egui::Painter, center: Pos2, color: Color32) {
    let s = Stroke::new(1.35_f32, color);
    painter.circle_stroke(center, 6.2, s);
    let r = Rect::from_center_size(Pos2::new(center.x, center.y - 0.5), Vec2::new(6.2, 4.4));
    painter.rect_stroke(r, Rounding::same(1.0), s);
    painter.line_segment(
        [Pos2::new(center.x - 2.0, center.y + 3.2), Pos2::new(center.x + 2.0, center.y + 3.2)],
        s,
    );
}

fn draw_four_squares_icon(painter: &egui::Painter, center: Pos2, color: Color32) {
    let sq = Vec2::splat(4.2);
    let g = 2.8;
    for (dx, dy) in [(-g, -g), (g, -g), (-g, g), (g, g)] {
        let r = Rect::from_center_size(Pos2::new(center.x + dx, center.y + dy), sq);
        painter.rect_filled(r, Rounding::same(0.8), color);
    }
}

fn draw_shield_check_icon(painter: &egui::Painter, center: Pos2, color: Color32) {
    let pts = vec![
        Pos2::new(center.x, center.y - 6.0),
        Pos2::new(center.x + 5.0, center.y - 3.8),
        Pos2::new(center.x + 4.4, center.y + 1.8),
        Pos2::new(center.x, center.y + 6.0),
        Pos2::new(center.x - 4.4, center.y + 1.8),
        Pos2::new(center.x - 5.0, center.y - 3.8),
    ];
    painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
    painter.line_segment(
        [Pos2::new(center.x - 2.2, center.y + 0.1), Pos2::new(center.x - 0.4, center.y + 2.0)],
        Stroke::new(1.3_f32, Color32::WHITE),
    );
    painter.line_segment(
        [Pos2::new(center.x - 0.4, center.y + 2.0), Pos2::new(center.x + 2.6, center.y - 1.8)],
        Stroke::new(1.3_f32, Color32::WHITE),
    );
}

fn draw_padlock_icon(painter: &egui::Painter, center: Pos2, color: Color32) {
    let s = Stroke::new(1.2_f32, color);
    let body = Rect::from_center_size(Pos2::new(center.x, center.y + 2.0), Vec2::new(9.0, 7.0));
    painter.rect_stroke(body, Rounding::same(1.5), s);
    let shackle: Vec<Pos2> = (0..=8)
        .map(|i| {
            let a = std::f32::consts::PI + (i as f32 / 8.0) * std::f32::consts::PI;
            Pos2::new(center.x + 2.8 * a.cos(), center.y - 1.5 + 3.0 * a.sin())
        })
        .collect();
    painter.add(egui::Shape::line(shackle, s));
}

fn draw_chevron_arrow(painter: &egui::Painter, c: Pos2, pointing_right: bool, col: Color32) {
    let st = Stroke::new(1.8_f32, col);
    if pointing_right {
        painter.line_segment(
            [Pos2::new(c.x - 2.5, c.y - 4.5), Pos2::new(c.x + 2.5, c.y)],
            st,
        );
        painter.line_segment(
            [Pos2::new(c.x + 2.5, c.y), Pos2::new(c.x - 2.5, c.y + 4.5)],
            st,
        );
    } else {
        painter.line_segment(
            [Pos2::new(c.x + 2.5, c.y - 4.5), Pos2::new(c.x - 2.5, c.y)],
            st,
        );
        painter.line_segment(
            [Pos2::new(c.x - 2.5, c.y), Pos2::new(c.x + 2.5, c.y + 4.5)],
            st,
        );
    }
}

fn file_entry_icon_key(entry: &RemoteFileEntry) -> (String, bool, bool, String) {
    let is_drive =
        entry.is_dir && entry.path.len() <= 3 && entry.path.ends_with(":\\");
    if is_drive {
        return ("__drive__".to_string(), true, true, String::new());
    }
    if entry.is_dir {
        return ("__dir__".to_string(), false, true, String::new());
    }
    let ext = std::path::Path::new(&entry.name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{}", e.to_ascii_lowercase()))
        .unwrap_or_default();
    if ext.is_empty() {
        ("__file__".to_string(), false, false, String::new())
    } else {
        (ext.clone(), false, false, ext)
    }
}

fn draw_fallback_file_icon(painter: &egui::Painter, rect: Rect, is_dir: bool, p: ThemePalette) {
    if is_dir {
        let folder_col = Color32::from_rgb(245, 194, 66);
        let tab = Rect::from_min_max(
            Pos2::new(rect.min.x + 1.0, rect.min.y + 2.0),
            Pos2::new(rect.min.x + 7.5, rect.min.y + 5.0),
        );
        let body = Rect::from_min_max(
            Pos2::new(rect.min.x + 1.0, rect.min.y + 4.0),
            Pos2::new(rect.max.x - 1.0, rect.max.y - 2.0),
        );
        painter.rect_filled(tab, Rounding::same(1.5), folder_col);
        painter.rect_filled(body, Rounding::same(2.0), folder_col);
    } else {
        let doc = Rect::from_min_max(
            Pos2::new(rect.min.x + 2.5, rect.min.y + 1.0),
            Pos2::new(rect.max.x - 2.5, rect.max.y - 1.0),
        );
        painter.rect_filled(doc, Rounding::same(1.5), p.canvas_bg);
        painter.rect_stroke(doc, Rounding::same(1.5), Stroke::new(1.0_f32, p.text_muted));
    }
}

/// 文件传输列表行：使用原生 Windows Shell 文件夹/文件小图标，悬停高亮但绝不改变鼠标指针形状。
/// 返回 (checkbox_changed, double_clicked)
fn render_file_explorer_row(
    ui: &mut Ui,
    entry: &RemoteFileEntry,
    icon_tex: Option<&TextureHandle>,
    checked: &mut bool,
    p: ThemePalette,
) -> (bool, bool) {
    let mut toggled = false;
    let mut double_clicked = false;
    let row_h = 24.0;
    let total_w = ui.available_width().max(180.0);

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;

        if !entry.is_dir {
            if ui.checkbox(checked, "").changed() {
                toggled = true;
            }
        } else {
            ui.add_space(22.0);
        }

        let content_w = (total_w - 28.0).max(120.0);
        let (row_rect, resp) = ui.allocate_exact_size(Vec2::new(content_w, row_h), Sense::click());

        if resp.hovered() || (!entry.is_dir && *checked) {
            let bg = if !entry.is_dir && *checked {
                p.accent_tint
            } else {
                p.hover_bg
            };
            ui.painter().rect_filled(row_rect, Rounding::same(4.0), bg);
        }

        // 16x16 native Windows Shell icon (or crisp vector fallback)
        let icon_rect = Rect::from_min_size(
            Pos2::new(row_rect.min.x + 4.0, row_rect.center().y - 8.0),
            Vec2::splat(16.0),
        );
        if let Some(tex) = icon_tex {
            ui.painter().image(
                tex.id(),
                icon_rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        } else {
            draw_fallback_file_icon(ui.painter(), icon_rect, entry.is_dir, p);
        }

        // File or folder name
        let text_x = icon_rect.max.x + 7.0;
        let max_chars = if entry.is_dir { 34 } else { 26 };
        let display_name = truncate_text(&entry.name, max_chars);
        ui.painter().text(
            Pos2::new(text_x, row_rect.center().y),
            Align2::LEFT_CENTER,
            display_name,
            FontId::proportional(12.0),
            p.text_primary,
        );

        // Right-aligned file size
        if !entry.is_dir {
            ui.painter().text(
                Pos2::new(row_rect.max.x - 6.0, row_rect.center().y),
                Align2::RIGHT_CENTER,
                format_file_size(entry.size),
                FontId::proportional(11.0),
                p.text_muted,
            );
        }

        if resp.double_clicked() {
            double_clicked = true;
        }
    });

    (toggled, double_clicked)
}
