mod action;
mod agent_pad;
mod app;
mod config;
mod config_ui;
mod context;
mod input;
mod keyboard;
#[cfg(target_os = "macos")]
mod macos;
mod modes;
mod nine_grid;
mod nine_grid_render;
mod render;
mod t9_dict;
mod t9_engine;
mod updater;

use std::env;
#[cfg(target_os = "linux")]
use std::os::fd::AsRawFd;
#[cfg(target_os = "linux")]
use std::sync::atomic::AtomicI32;
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(target_os = "linux")]
use wayland_client::Connection;

use crate::app::AppState;
use crate::config::AppConfig;

static STOP_REQUESTED: AtomicBool = AtomicBool::new(false);
#[cfg(target_os = "linux")]
static LINUX_WAKE_FD_W: AtomicI32 = AtomicI32::new(-1);

pub fn wake_event_loop() {
    #[cfg(target_os = "macos")]
    unsafe {
        macos::gg_macos_post_wakeup();
    }
    #[cfg(target_os = "linux")]
    {
        let fd = LINUX_WAKE_FD_W.load(Ordering::Relaxed);
        if fd >= 0 {
            let byte: u8 = 1;
            unsafe {
                let _ = libc::write(fd, &byte as *const u8 as *const libc::c_void, 1);
            }
        }
    }
}

#[allow(dead_code)]
pub fn request_stop() {
    STOP_REQUESTED.store(true, Ordering::Relaxed);
    wake_event_loop();
}

#[cfg(target_os = "linux")]
extern "C" fn handle_signal(_sig: libc::c_int) {
    STOP_REQUESTED.store(true, Ordering::Relaxed);
}

#[cfg(target_os = "linux")]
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
        "gesturegear - 跨平台 (macOS & Wayland / Hyprland) 智能情境感应悬浮球、虚拟触控板、87 键虚拟键盘与 AI Agent 操控台\n\n\
         用法:\n\
           gesturegear [选项]\n\n\
         选项:\n\
           -c, --config <PATH>   指定自定义配置文件路径 (默认: ~/.config/gesturegear/config.toml)\n\
           --reset-pos           重置悬浮球及所有已保存布局（单面板与多面板组合）的面板坐标和缩放比例\n\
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

    let config_path = AppConfig::config_path(custom_config.as_deref());
    let cfg = AppConfig::load_or_create(custom_config.as_deref());

    #[cfg(target_os = "linux")]
    run_linux(cfg, reset_pos, config_path);

    #[cfg(target_os = "macos")]
    run_macos(cfg, reset_pos, config_path);
}

#[cfg(target_os = "linux")]
fn run_linux(cfg: AppConfig, reset_pos: bool, config_path: std::path::PathBuf) {
    install_signal_handlers();

    let conn = Connection::connect_to_env().unwrap_or_else(|e| {
        eprintln!(
            "[gesturegear] 无法连接到 Wayland 会话 (请确认在 Hyprland/Wayland 下运行): {}",
            e
        );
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

    let mut wake_pipe = [-1i32; 2];
    unsafe {
        if libc::pipe2(wake_pipe.as_mut_ptr(), libc::O_NONBLOCK | libc::O_CLOEXEC) == 0 {
            LINUX_WAKE_FD_W.store(wake_pipe[1], Ordering::Relaxed);
        }
    }
    state.updater.start();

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
            let mut pfds = [
                libc::pollfd {
                    fd,
                    events: libc::POLLIN,
                    revents: 0,
                },
                libc::pollfd {
                    fd: wake_pipe[0],
                    events: libc::POLLIN,
                    revents: 0,
                },
            ];
            let nfds = if wake_pipe[0] >= 0 { 2 } else { 1 };
            let ret = unsafe { libc::poll(pfds.as_mut_ptr(), nfds, timeout_ms) };
            if ret > 0 {
                if wake_pipe[0] >= 0 && (pfds[1].revents & libc::POLLIN) != 0 {
                    let mut drain = [0u8; 64];
                    unsafe {
                        while libc::read(
                            wake_pipe[0],
                            drain.as_mut_ptr() as *mut libc::c_void,
                            drain.len(),
                        ) > 0
                        {}
                    }
                }
                if (pfds[0].revents & (libc::POLLIN | libc::POLLERR | libc::POLLHUP)) != 0 {
                    if let Err(e) = read_guard.read() {
                        if !matches!(e, wayland_client::backend::WaylandError::Io(ref io_err) if io_err.kind() == std::io::ErrorKind::WouldBlock) {
                            eprintln!("[gesturegear] Wayland 读取断开: {}", e);
                            break;
                        }
                    }
                }
            }
            // 若超时或被唤醒管道打断，read_guard 离开作用域自动 drop cancel_read
        }
    }

    LINUX_WAKE_FD_W.store(-1, Ordering::Relaxed);
    unsafe {
        if wake_pipe[0] >= 0 {
            libc::close(wake_pipe[0]);
        }
        if wake_pipe[1] >= 0 {
            libc::close(wake_pipe[1]);
        }
    }
}

#[cfg(target_os = "macos")]
fn run_macos(cfg: AppConfig, reset_pos: bool, config_path: std::path::PathBuf) {
    unsafe {
        macos::gg_macos_init();
    }

    let trusted = unsafe { macos::gg_macos_check_accessibility(true) };
    if !trusted {
        eprintln!(
            "[gesturegear] 提示: 尚未授予 macOS「辅助功能 (Accessibility)」权限。\n\
             [gesturegear] 请在系统弹窗或「系统设置 -> 隐私与安全性 -> 辅助功能」中勾选授权当前程序（或终端），以启用虚拟鼠标与快捷键注入。"
        );
    }

    let mut sw: u32 = 1440;
    let mut sh: u32 = 900;
    let mut scale: i32 = 2;
    unsafe {
        macos::gg_macos_get_screen_info(&mut sw, &mut sh, &mut scale);
    }

    let conn = macos::PlatformConn;
    let qh = macos::PlatformQh::new();

    let mut state = AppState::new(cfg, reset_pos, config_path);
    state.screen_w = sw.max(320);
    state.screen_h = sh.max(240);
    state.output_scale = scale.max(1);
    state.output_phys_w = state.screen_w * (state.output_scale as u32);
    state.output_phys_h = state.screen_h * (state.output_scale as u32);

    state.init_surfaces(&qh);
    if !state.running {
        std::process::exit(1);
    }
    state.updater.start();
    state.tick_timers_and_render(&conn, &qh);

    while state.running && !STOP_REQUESTED.load(Ordering::Relaxed) {
        loop {
            while let Some(ev) = macos::pop_event() {
                state.handle_macos_event(ev, &conn, &qh);
            }
            if !state.running || STOP_REQUESTED.load(Ordering::Relaxed) {
                break;
            }
            let pumped = unsafe { macos::gg_macos_pump_pending_event() };
            if !pumped {
                break;
            }
        }
        if !state.running || STOP_REQUESTED.load(Ordering::Relaxed) {
            break;
        }

        state.tick_timers_and_render(&conn, &qh);
        if !state.running || STOP_REQUESTED.load(Ordering::Relaxed) {
            break;
        }

        let timeout_ms = state.next_timeout_ms();
        unsafe {
            macos::gg_macos_wait_events(timeout_ms);
        }
    }

    unsafe {
        macos::gg_macos_set_finder_multiselect(false);
    }
}
