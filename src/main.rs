mod action;
mod agent_pad;
mod app;
mod config;
mod config_ui;
mod input;
mod keyboard;
mod modes;
mod render;

use std::env;
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicBool, Ordering};

use wayland_client::Connection;

use crate::app::AppState;
use crate::config::AppConfig;

static STOP_REQUESTED: AtomicBool = AtomicBool::new(false);

extern "C" fn handle_signal(_sig: libc::c_int) {
    STOP_REQUESTED.store(true, Ordering::Relaxed);
}

fn install_signal_handlers() {
    unsafe {
        libc::signal(
            libc::SIGINT,
            handle_signal as *const () as libc::sighandler_t,
        );
        libc::signal(
            libc::SIGTERM,
            handle_signal as *const () as libc::sighandler_t,
        );
    }
}

fn print_help() {
    println!(
        "gesturegear - Wayland / Hyprland 触屏悬浮球、虚拟触控板与虚拟 87 键键盘工具\n\n\
         用法:\n\
           gesturegear [选项]\n\n\
         选项:\n\
           -c, --config <PATH>   指定自定义配置文件路径 (默认: ~/.config/gesturegear/config.toml)\n\
           --reset-pos           重置悬浮球、虚拟触控板和虚拟键盘的保存位置及缩放比例\n\
           -h, --help            显示帮助信息"
    );
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut custom_config: Option<String> = None;
    let mut reset_pos = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print_help();
                return;
            }
            "--reset-pos" => {
                reset_pos = true;
            }
            "-c" | "--config" => {
                if i + 1 < args.len() {
                    custom_config = Some(args[i + 1].clone());
                    i += 1;
                } else {
                    eprintln!("[gesturegear] --config 需要指定路径参数");
                    std::process::exit(1);
                }
            }
            other => {
                eprintln!("[gesturegear] 未知参数: {} (使用 --help 查看说明)", other);
                std::process::exit(1);
            }
        }
        i += 1;
    }

    install_signal_handlers();

    let config_path = AppConfig::config_path(custom_config.as_deref());
    let cfg = AppConfig::load_or_create(custom_config.as_deref());
    let conn = Connection::connect_to_env().unwrap_or_else(|e| {
        eprintln!("[gesturegear] 无法连接到 Wayland 会话 (请确认在 Hyprland/Wayland 下运行): {}", e);
        std::process::exit(1);
    });

    let mut event_queue = conn.new_event_queue::<AppState>();
    let qh = event_queue.handle();

    let mut state = AppState::new(cfg, reset_pos, config_path);
    let _registry = conn.display().get_registry(&qh, ());

    // 两轮 roundtrip：第一轮绑定全局对象（seat/output/layer_shell/virtual_pointer），第二轮同步输出分辨率/scale与seat能力
    if let Err(e) = event_queue.roundtrip(&mut state) {
        eprintln!("[gesturegear] Wayland 初始化失败: {}", e);
        std::process::exit(1);
    }
    if let Err(e) = event_queue.roundtrip(&mut state) {
        eprintln!("[gesturegear] Wayland 输出属性同步失败: {}", e);
        std::process::exit(1);
    }

    state.init_surfaces(&qh);
    if !state.running {
        std::process::exit(1);
    }
    let _ = event_queue.roundtrip(&mut state);

    while state.running && !STOP_REQUESTED.load(Ordering::Relaxed) {
        if let Err(e) = event_queue.dispatch_pending(&mut state) {
            eprintln!("[gesturegear] 事件派发错误: {}", e);
            break;
        }
        state.tick_timers_and_render(&conn, &qh);
        if !state.running || STOP_REQUESTED.load(Ordering::Relaxed) {
            break;
        }

        let _ = conn.flush();
        let timeout_ms = state.next_timeout_ms();

        if let Some(read_guard) = event_queue.prepare_read() {
            let fd = read_guard.connection_fd().as_raw_fd();
            let mut pfd = libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            };
            let ret = unsafe { libc::poll(&mut pfd, 1, timeout_ms) };
            if ret > 0 && (pfd.revents & (libc::POLLIN | libc::POLLERR | libc::POLLHUP)) != 0 {
                if let Err(e) = read_guard.read() {
                    if !matches!(e, wayland_client::backend::WaylandError::Io(ref io_err) if io_err.kind() == std::io::ErrorKind::WouldBlock) {
                        eprintln!("[gesturegear] Wayland 读取断开: {}", e);
                        break;
                    }
                }
            }
            // 若超时或被信号打断，read_guard 离开作用域自动 drop cancel_read
        }
    }
}
