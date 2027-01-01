mod action;
mod agent_pad;
mod app;
mod autostart;
mod config;
mod config_ui;
mod context;
mod input;
mod keyboard;
mod linux_tray;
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
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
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

pub struct InstanceLockGuard {
    _file: File,
}

pub fn try_acquire_instance_lock_at(path: &Path) -> std::io::Result<Option<InstanceLockGuard>> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;

    let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if rc != 0 {
        let err = std::io::Error::last_os_error();
        let raw = err.raw_os_error();
        if err.kind() == std::io::ErrorKind::WouldBlock
            || raw == Some(libc::EWOULDBLOCK)
            || raw == Some(libc::EAGAIN)
        {
            return Ok(None);
        }
        return Err(err);
    }

    let _ = file.set_len(0);
    let _ = file.seek(SeekFrom::Start(0));
    let _ = writeln!(file, "{}", std::process::id());
    let _ = file.flush();
    Ok(Some(InstanceLockGuard { _file: file }))
}

fn read_locked_pid(path: &Path) -> Option<u32> {
    let mut file = File::open(path).ok()?;
    let mut s = String::new();
    file.read_to_string(&mut s).ok()?;
    s.trim().parse::<u32>().ok()
}

fn fallback_instance_lock_path() -> PathBuf {
    let uid = unsafe { libc::geteuid() };
    env::temp_dir().join(format!("gesturegear-{}.lock", uid))
}

fn default_instance_lock_path() -> PathBuf {
    if let Some(xdg) = env::var_os("XDG_STATE_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(xdg).join("gesturegear").join("instance.lock");
    }
    if let Some(home) = env::var_os("HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(home)
            .join(".local")
            .join("state")
            .join("gesturegear")
            .join("instance.lock");
    }
    fallback_instance_lock_path()
}

fn report_existing_instance_and_exit(lock_path: &Path) {
    if let Some(pid) = read_locked_pid(lock_path) {
        eprintln!(
            "[gesturegear] 检测到已有 GestureGear 实例正在运行 (PID: {})，本次启动自动退出。",
            pid
        );
    } else {
        eprintln!("[gesturegear] 检测到已有 GestureGear 实例正在运行，本次启动自动退出。");
    }
}

fn acquire_process_instance_lock() -> Option<InstanceLockGuard> {
    let primary = default_instance_lock_path();
    match try_acquire_instance_lock_at(&primary) {
        Ok(Some(guard)) => Some(guard),
        Ok(None) => {
            report_existing_instance_and_exit(&primary);
            None
        }
        Err(_) => {
            let fallback = fallback_instance_lock_path();
            match try_acquire_instance_lock_at(&fallback) {
                Ok(Some(guard)) => Some(guard),
                Ok(None) => {
                    report_existing_instance_and_exit(&fallback);
                    None
                }
                Err(e) => {
                    eprintln!(
                        "[gesturegear] 警告: 无法创建单实例锁文件 ({}): {}",
                        fallback.display(),
                        e
                    );
                    // 极端文件系统只读场景下不阻断主流程，用只读句柄占位或直接放行
                    File::open("/dev/null")
                        .ok()
                        .map(|f| InstanceLockGuard { _file: f })
                }
            }
        }
    }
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

    let Some(_instance_lock) = acquire_process_instance_lock() else {
        return;
    };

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
    let _linux_tray = linux_tray::spawn_linux_tray(
        state.is_ball_hidden(),
        autostart::query_state().is_enabled(),
        state.updater.status().tray_menu_label(),
    );

    while state.running && !STOP_REQUESTED.load(Ordering::Relaxed) {
        if let Err(e) = event_queue.dispatch_pending(&mut state) {
            eprintln!("[gesturegear] 事件派发错误: {}", e);
            break;
        }
        while let Some(tray_ev) = linux_tray::pop_event() {
            state.handle_tray_event(tray_ev, &conn, &qh);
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

    #[cfg(target_os = "macos")]
    unsafe {
        macos::gg_macos_set_finder_multiselect(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_instance_lock_rejects_second_holder_and_releases_on_drop() {
        let lock_path = env::temp_dir().join(format!(
            "gesturegear-lock-test-{}-{}.lock",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));

        let guard1 = try_acquire_instance_lock_at(&lock_path)
            .expect("first lock io")
            .expect("first lock should succeed");
        assert_eq!(read_locked_pid(&lock_path), Some(std::process::id()));

        let second = try_acquire_instance_lock_at(&lock_path).expect("second lock io");
        assert!(
            second.is_none(),
            "second instance lock on same path must be rejected while first guard is alive"
        );

        drop(guard1);

        let guard3 = try_acquire_instance_lock_at(&lock_path)
            .expect("third lock io")
            .expect("lock must become available again after dropping first guard");
        drop(guard3);
        let _ = fs::remove_file(&lock_path);
    }
}
