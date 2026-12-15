#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio_win;
mod capture_dxgi;
mod clipboard_win;
mod desktop_win;
mod platform_win;
mod service_win;
mod tray_win;
mod ui;

use clap::Parser;
use desktop_win::init_dpi_awareness;
use platform_win::{WindowsClipboardFactory, WindowsHostPlatform};
use rc_core::config::StorageManager;
use rc_core::net::{spawn_network_engine, SharedAppState};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tray_win::{acquire_single_instance, build_app_icon_rgba};
use ui::RemoteControlApp;

#[derive(Parser, Debug)]
#[command(name = "rc-client", about = "RemoteControl 2-in-1 Desktop Client (Win10+)")]
struct ClientArgs {
    /// Custom data directory (useful for running 2 instances side-by-side on one PC for testing)
    #[arg(long)]
    data_dir: Option<PathBuf>,

    /// Launched automatically on Windows login
    #[arg(long, default_value_t = false)]
    autostart: bool,

    /// Optional override signaling server host
    #[arg(long)]
    server_host: Option<String>,

    /// Run as Windows LocalSystem SCM service (Session 0 watchdog)
    #[arg(long, default_value_t = false)]
    service: bool,

    /// Run as privileged LocalSystem desktop capture/input agent inside active console session
    #[arg(long, default_value_t = false)]
    agent: bool,

    /// Register and start the Windows LocalSystem service (requires Administrator privileges)
    #[arg(long, default_value_t = false)]
    install_service: bool,

    /// Stop and remove the Windows LocalSystem service (requires Administrator privileges)
    #[arg(long, default_value_t = false)]
    uninstall_service: bool,
}

fn install_crash_logger(mode: &'static str) {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
        let thread = std::thread::current();
        let thread_name = thread.name().unwrap_or("unnamed");
        let loc = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown".to_string());
        let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "non-string panic payload".to_string()
        };
        let bt = std::backtrace::Backtrace::force_capture();
        let report = format!(
            "=== PANIC [{now}] mode={mode} pid={} thread={thread_name} ===\nlocation: {loc}\nmessage: {payload}\nbacktrace:\n{bt}\n\n",
            std::process::id()
        );
        append_crash_log(&report);
        default_hook(info);
    }));
}

fn append_crash_log(text: &str) {
    use std::io::Write;
    let mut candidates = Vec::new();
    if let Some(proj) = directories::ProjectDirs::from("com", "rc", "RemoteControl") {
        candidates.push(proj.config_dir().join("logs").join("crash.log"));
    }
    if let Ok(pd) = std::env::var("ProgramData") {
        if !pd.trim().is_empty() {
            candidates.push(PathBuf::from(pd.trim()).join("RemoteControl").join("crash.log"));
        }
    }
    for path in candidates {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
        {
            let _ = f.write_all(text.as_bytes());
            break;
        }
    }
}

fn main() -> eframe::Result<()> {
    init_dpi_awareness();

    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .try_init();

    let args = ClientArgs::parse();

    if args.service {
        install_crash_logger("service");
        if let Err(err) = service_win::run_windows_service() {
            append_crash_log(&format!("service exit error: {err}\n"));
            tracing::error!("Windows service exited with error: {err}");
            std::process::exit(1);
        }
        return Ok(());
    }
    if args.agent {
        install_crash_logger("agent");
        if let Err(err) = service_win::run_privileged_agent() {
            append_crash_log(&format!("agent exit error: {err}\n"));
            tracing::error!("Privileged desktop agent exited with error: {err}");
            std::process::exit(1);
        }
        return Ok(());
    }
    if args.install_service {
        install_crash_logger("install-service");
        if let Err(err) = service_win::install_and_start_service() {
            tracing::error!("Install service failed: {err}");
            std::process::exit(1);
        }
        return Ok(());
    }
    if args.uninstall_service {
        install_crash_logger("uninstall-service");
        if let Err(err) = service_win::stop_and_uninstall_service() {
            tracing::error!("Uninstall service failed: {err}");
            std::process::exit(1);
        }
        return Ok(());
    }

    install_crash_logger("gui");

    let Some(_single_instance_guard) = acquire_single_instance(args.data_dir.as_deref()) else {
        tracing::info!("Another RemoteControl instance is already running; activated existing window and exiting.");
        return Ok(());
    };

    // Clear any previous manual-exit flag in the background so the service watchdog
    // will auto-revive this GUI if it ever crashes unexpectedly.
    std::thread::spawn(|| {
        service_win::clear_user_intentional_exit();
    });
    let storage = Arc::new(StorageManager::new(args.data_dir));
    let mut cfg = storage.load_config();
    if let Some(host) = args.server_host {
        if !host.trim().is_empty() {
            cfg.server_host = host.trim().to_string();
        }
    }
    let history = storage.load_history();

    let shared = Arc::new(Mutex::new(SharedAppState {
        config: cfg,
        history,
        signal_connected: false,
        server_impl: String::new(),
        public_tcp_addr: String::new(),
        public_udp_addr: String::new(),
        local_udp_port: 0,
        local_candidates: Vec::new(),
        last_p2p_diag: String::new(),
        online_peers: HashMap::new(),
        account_devices: Vec::new(),
        account_devices_loading: false,
        toast_message: None,
        connecting_hint: None,
        auth_loading: false,
        auth_error: None,
        viewer: None,
        incoming: None,
        repaint_callback: None,
    }));

    let cmd_tx = spawn_network_engine(
        shared.clone(),
        storage.clone(),
        Arc::new(WindowsHostPlatform),
        Arc::new(WindowsClipboardFactory),
    );
    let (icon_rgba, icon_w, icon_h) = build_app_icon_rgba();

    let native_options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        centered: true,
        persist_window: false,
        viewport: egui::ViewportBuilder::default()
            .with_title("灵犀控")
            .with_inner_size([800.0, 550.0])
            .with_min_inner_size([800.0, 550.0])
            .with_max_inner_size([800.0, 550.0])
            .with_resizable(false)
            .with_maximize_button(false)
            .with_decorations(true)
            .with_icon(egui::IconData {
                rgba: icon_rgba,
                width: icon_w,
                height: icon_h,
            }),
        ..Default::default()
    };

    let launched_by_autostart = args.autostart;
    let run_res = eframe::run_native(
        "灵犀控",
        native_options,
        Box::new(move |cc| {
            Ok(Box::new(RemoteControlApp::new(
                cc,
                shared,
                storage,
                cmd_tx,
                launched_by_autostart,
            )))
        }),
    );
    if let Err(ref err) = run_res {
        let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
        append_crash_log(&format!(
            "=== EFRAME ERROR [{now}] pid={} ===\n{err}\n\n",
            std::process::id()
        ));
    }
    run_res
}
