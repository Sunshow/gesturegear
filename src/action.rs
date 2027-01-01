#[cfg(target_os = "linux")]
#[allow(unused_imports)]
use std::io::Write;
use std::process::Command;
#[cfg(target_os = "linux")]
#[allow(unused_imports)]
use std::process::Stdio;
use std::time::Duration;

#[cfg(target_os = "linux")]
use crate::input::hypr_request;
use crate::input::{
    active_window_is_terminal, PlatformConn, VirtualInputEngine, BTN_MIDDLE, BTN_RIGHT, KEY_0,
    KEY_1, KEY_2, KEY_3, KEY_4, KEY_5, KEY_6, KEY_7, KEY_8, KEY_9, KEY_A, KEY_APOSTROPHE, KEY_B,
    KEY_BACKSLASH, KEY_BACKSPACE, KEY_C, KEY_COMMA, KEY_D, KEY_DELETE, KEY_DOT, KEY_DOWN, KEY_E,
    KEY_END, KEY_ENTER, KEY_EQUAL, KEY_ESC, KEY_F, KEY_F1, KEY_F10, KEY_F11, KEY_F12, KEY_F2,
    KEY_F3, KEY_F4, KEY_F5, KEY_F6, KEY_F7, KEY_F8, KEY_F9, KEY_FN, KEY_G, KEY_GRAVE, KEY_H,
    KEY_HOME, KEY_I, KEY_INSERT, KEY_J, KEY_K, KEY_L, KEY_LEFT, KEY_LEFTALT, KEY_LEFTBRACE,
    KEY_LEFTCTRL, KEY_LEFTMETA, KEY_LEFTSHIFT, KEY_M, KEY_MINUS, KEY_N, KEY_O, KEY_P, KEY_PAGEDOWN,
    KEY_PAGEUP, KEY_PAUSE, KEY_Q, KEY_R, KEY_RIGHT, KEY_RIGHTALT, KEY_RIGHTBRACE, KEY_RIGHTCTRL,
    KEY_RIGHTMETA, KEY_RIGHTSHIFT, KEY_S, KEY_SCROLLLOCK, KEY_SEMICOLON, KEY_SLASH, KEY_SPACE,
    KEY_SYSRQ, KEY_T, KEY_TAB, KEY_U, KEY_UP, KEY_V, KEY_W, KEY_X, KEY_Y, KEY_Z, MOD_ALT, MOD_CTRL,
    MOD_SHIFT, MOD_SUPER,
};

fn split_double_tap_spec(spec: &str) -> (&str, bool) {
    let trimmed = spec.trim();
    if let Some(base) = trimmed.strip_suffix("*2") {
        (base.trim(), true)
    } else if trimmed.eq_ignore_ascii_case("DOUBLE_FN") || trimmed.eq_ignore_ascii_case("FN_FN") {
        ("FN", true)
    } else if trimmed.eq_ignore_ascii_case("DOUBLE_RIGHTSUPER")
        || trimmed.eq_ignore_ascii_case("DOUBLE_RIGHTCMD")
    {
        ("RIGHTSUPER", true)
    } else if trimmed.eq_ignore_ascii_case("DOUBLE_RIGHTALT")
        || trimmed.eq_ignore_ascii_case("DOUBLE_RIGHTOPT")
    {
        ("RIGHTALT", true)
    } else {
        (trimmed, false)
    }
}

/// 按下语音触发键并保持按住（用于物理按键同款的按住说话、松开停止）
pub fn press_voice_key(
    engine: &mut VirtualInputEngine,
    conn: &PlatformConn,
    voice_key: &str,
) -> bool {
    let (base, is_double) = split_double_tap_spec(voice_key);
    if is_double {
        return tap_voice_key(engine, conn, voice_key);
    }
    if let Some((mods, key)) = parse_key_chord(base) {
        engine.hold_chord_down(conn, mods, key);
        true
    } else {
        eprintln!("[gesturegear] 无法解析语音输入快捷键: {}", voice_key);
        false
    }
}

/// 单次点按触发语音快捷键（用于「按一下说话、再按一下停止」开关式听写工具及双击 Fn 系统听写）
pub fn tap_voice_key(
    engine: &mut VirtualInputEngine,
    conn: &PlatformConn,
    voice_key: &str,
) -> bool {
    let (base, is_double) = split_double_tap_spec(voice_key);
    if let Some((mods, key)) = parse_key_chord(base) {
        engine.send_key_chord(conn, mods, key);
        if is_double {
            std::thread::sleep(Duration::from_millis(55));
            engine.send_key_chord(conn, mods, key);
        }
        true
    } else {
        eprintln!("[gesturegear] 无法解析语音输入快捷键: {}", voice_key);
        false
    }
}

/// 松开当前按住的语音触发键
pub fn release_voice_key(engine: &mut VirtualInputEngine, conn: Option<&PlatformConn>) {
    engine.hold_chord_up(conn);
}

pub fn is_valid_voice_key_spec(spec: &str) -> bool {
    let (base, _) = split_double_tap_spec(spec);
    !base.is_empty() && parse_key_chord(base).is_some()
}

pub fn format_voice_key_short(spec: &str) -> String {
    let (base, is_double) = split_double_tap_spec(spec);
    let upper = base.trim().to_ascii_uppercase();
    let base_disp = if cfg!(target_os = "macos") {
        match upper.as_str() {
            "RIGHTALT" | "RIGHTOPT" | "ALT_R" => "右Opt".to_string(),
            "LEFTALT" | "LEFTOPT" | "ALT_L" => "左Opt".to_string(),
            "RIGHTSUPER" | "RIGHTCMD" | "RIGHTMETA" => "右Cmd".to_string(),
            "LEFTSUPER" | "LEFTCMD" | "LEFTMETA" => "左Cmd".to_string(),
            "RIGHTCTRL" => "右Ctrl".to_string(),
            "LEFTCTRL" => "左Ctrl".to_string(),
            "RIGHTSHIFT" => "右Shift".to_string(),
            "LEFTSHIFT" => "左Shift".to_string(),
            "FN" | "GLOBE" => "Fn".to_string(),
            other => other
                .replace("SUPER", "Cmd")
                .replace("CMD", "Cmd")
                .replace("ALT", "Opt")
                .replace("OPT", "Opt"),
        }
    } else {
        match upper.as_str() {
            "RIGHTALT" | "RIGHTOPT" | "ALT_R" => "右Alt".to_string(),
            "LEFTALT" | "LEFTOPT" | "ALT_L" => "左Alt".to_string(),
            "RIGHTSUPER" | "RIGHTCMD" | "RIGHTMETA" => "右Super".to_string(),
            "LEFTSUPER" | "LEFTCMD" | "LEFTMETA" => "左Super".to_string(),
            "FN" => "Fn".to_string(),
            other => other.to_string(),
        }
    };
    if is_double {
        format!("双击{}", base_disp)
    } else {
        base_disp
    }
}

fn is_live_macos_secure_event_input() -> bool {
    #[cfg(all(target_os = "macos", not(test)))]
    {
        unsafe { crate::macos::gg_macos_is_secure_event_input_enabled() }
    }
    #[cfg(not(all(target_os = "macos", not(test))))]
    {
        false
    }
}

/// 判定动作在外部密码框 / SecureEventInput 安全态下是否必须被拦截（防语音唤醒与防 Agent 提示词灌入）
pub fn is_action_blocked_in_secure_input(action_spec: &str) -> bool {
    let trimmed = action_spec.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if matches!(lower.as_str(), "voice" | "voice_input") {
        return true;
    }
    if lower.starts_with("submit:") || lower.starts_with("draft:") || lower.starts_with("text:") {
        return true;
    }
    if let Some(seq_body) = trimmed
        .strip_prefix("seq:")
        .or_else(|| lower.starts_with("seq:").then(|| &trimmed[4..]))
    {
        return seq_body
            .split(';')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .any(is_action_blocked_in_secure_input);
    }
    false
}

/// 执行环形轮盘菜单或虚拟键盘快捷键栏配置的动作
/// `voice_key` 为 Agent 配置中自定义的语音输入触发键（例如 RIGHTALT / RIGHTSUPER / FN）
#[allow(dead_code)]
pub fn execute_action(
    action_spec: &str,
    engine: &mut VirtualInputEngine,
    conn: &PlatformConn,
    voice_key: &str,
) {
    execute_action_with_policy(action_spec, engine, conn, voice_key, false);
}

pub fn execute_action_with_policy(
    action_spec: &str,
    engine: &mut VirtualInputEngine,
    conn: &PlatformConn,
    voice_key: &str,
    secure_input: bool,
) {
    let effective_secure = secure_input || is_live_macos_secure_event_input();
    if effective_secure && is_action_blocked_in_secure_input(action_spec) {
        return;
    }
    let spec = action_spec.trim();
    match spec {
        "copy" => {
            #[cfg(target_os = "macos")]
            {
                engine.send_key_chord(conn, MOD_SUPER, KEY_C);
            }
            #[cfg(not(target_os = "macos"))]
            {
                if active_window_is_terminal() {
                    engine.send_key_chord(conn, MOD_CTRL | MOD_SHIFT, KEY_C);
                } else {
                    engine.send_key_chord(conn, MOD_CTRL, KEY_C);
                }
            }
        }
        "paste" => {
            #[cfg(target_os = "macos")]
            {
                engine.send_key_chord(conn, MOD_SUPER, KEY_V);
            }
            #[cfg(not(target_os = "macos"))]
            {
                if active_window_is_terminal() {
                    engine.send_key_chord(conn, MOD_CTRL | MOD_SHIFT, KEY_V);
                } else {
                    engine.send_key_chord(conn, MOD_CTRL, KEY_V);
                }
            }
        }
        "screenshot" => {
            #[cfg(target_os = "macos")]
            engine.send_key_chord(conn, MOD_CTRL | MOD_SHIFT | MOD_SUPER, KEY_4);
            #[cfg(target_os = "linux")]
            engine.send_key_chord(conn, 0, KEY_SYSRQ);
        }
        "cut" => {
            #[cfg(target_os = "macos")]
            engine.send_key_chord(conn, MOD_SUPER, KEY_X);
            #[cfg(not(target_os = "macos"))]
            engine.send_key_chord(conn, MOD_CTRL, KEY_X);
        }
        "select_all" => {
            #[cfg(target_os = "macos")]
            engine.send_key_chord(conn, MOD_SUPER, KEY_A);
            #[cfg(not(target_os = "macos"))]
            engine.send_key_chord(conn, MOD_CTRL, KEY_A);
        }
        "undo" => {
            #[cfg(target_os = "macos")]
            engine.send_key_chord(conn, MOD_SUPER, KEY_Z);
            #[cfg(not(target_os = "macos"))]
            engine.send_key_chord(conn, MOD_CTRL, KEY_Z);
        }
        "redo" => {
            #[cfg(target_os = "macos")]
            {
                engine.send_key_chord(conn, MOD_SUPER | MOD_SHIFT, KEY_Z);
            }
            #[cfg(not(target_os = "macos"))]
            {
                if active_window_is_terminal() {
                    engine.send_key_chord(conn, MOD_CTRL, KEY_Y);
                } else {
                    engine.send_key_chord(conn, MOD_CTRL | MOD_SHIFT, KEY_Z);
                }
            }
        }
        "save" => {
            #[cfg(target_os = "macos")]
            engine.send_key_chord(conn, MOD_SUPER, KEY_S);
            #[cfg(not(target_os = "macos"))]
            engine.send_key_chord(conn, MOD_CTRL, KEY_S);
        }
        "find" => {
            #[cfg(target_os = "macos")]
            engine.send_key_chord(conn, MOD_SUPER, KEY_F);
            #[cfg(not(target_os = "macos"))]
            engine.send_key_chord(conn, MOD_CTRL, KEY_F);
        }
        "new_tab" => {
            #[cfg(target_os = "macos")]
            {
                engine.send_key_chord(conn, MOD_SUPER, KEY_T);
            }
            #[cfg(not(target_os = "macos"))]
            {
                if active_window_is_terminal() {
                    engine.send_key_chord(conn, MOD_CTRL | MOD_SHIFT, KEY_T);
                } else {
                    engine.send_key_chord(conn, MOD_CTRL, KEY_T);
                }
            }
        }
        "close_tab" => {
            #[cfg(target_os = "macos")]
            {
                engine.send_key_chord(conn, MOD_SUPER, KEY_W);
            }
            #[cfg(not(target_os = "macos"))]
            {
                if active_window_is_terminal() {
                    engine.send_key_chord(conn, MOD_CTRL | MOD_SHIFT, KEY_W);
                } else {
                    engine.send_key_chord(conn, MOD_CTRL, KEY_W);
                }
            }
        }
        "right_click" => {
            engine.click_button(BTN_RIGHT);
        }
        "middle_click" => {
            engine.click_button(BTN_MIDDLE);
        }
        "voice" | "voice_input" => {
            let _ = tap_voice_key(engine, conn, voice_key);
        }
        "clear_input" | "clear_line" | "delete_line" | "clear_agent_input" => {
            #[cfg(target_os = "macos")]
            {
                if active_window_is_terminal() {
                    // 终端 TUI / Readline：删除光标前后整行，避免 Cmd+A 选中整个终端历史缓冲区
                    engine.send_key_chord(conn, MOD_CTRL, KEY_U);
                    std::thread::sleep(Duration::from_millis(18));
                    engine.send_key_chord(conn, MOD_CTRL, KEY_K);
                } else {
                    // GUI / IDE / 浏览器多行输入框：Cmd+A 全选后退格一次清空
                    engine.send_key_chord(conn, MOD_SUPER, KEY_A);
                    std::thread::sleep(Duration::from_millis(18));
                    engine.send_key_chord(conn, 0, KEY_BACKSPACE);
                }
            }
            #[cfg(not(target_os = "macos"))]
            {
                engine.send_key_chord(conn, MOD_CTRL, KEY_U);
                std::thread::sleep(Duration::from_millis(18));
                engine.send_key_chord(conn, MOD_CTRL, KEY_K);
            }
        }
        "close_window" => {
            #[cfg(target_os = "linux")]
            {
                let ok = hypr_request("dispatch hl.dsp.window.close()")
                    .map(|r| r.trim() == "ok")
                    .unwrap_or(false);
                if !ok {
                    let _ = hypr_request("dispatch killactive");
                }
            }
            #[cfg(target_os = "macos")]
            {
                if !crate::input::close_active_window() {
                    engine.send_key_chord(conn, MOD_SUPER, KEY_W);
                }
            }
        }
        "nav_back" | "back" => {
            #[cfg(target_os = "macos")]
            engine.send_key_chord(conn, MOD_SUPER, KEY_LEFTBRACE);
            #[cfg(not(target_os = "macos"))]
            engine.send_key_chord(conn, MOD_ALT, KEY_LEFT);
        }
        "nav_forward" | "forward" => {
            #[cfg(target_os = "macos")]
            engine.send_key_chord(conn, MOD_SUPER, KEY_RIGHTBRACE);
            #[cfg(not(target_os = "macos"))]
            engine.send_key_chord(conn, MOD_ALT, KEY_RIGHT);
        }
        "show_desktop" => {
            #[cfg(target_os = "macos")]
            unsafe {
                crate::macos::gg_macos_show_desktop();
            }
            #[cfg(target_os = "linux")]
            {
                let _ = hypr_request("dispatch togglespecialworkspace");
            }
        }
        "launchpad" => {
            #[cfg(target_os = "macos")]
            unsafe {
                crate::macos::gg_macos_toggle_launchpad();
            }
        }
        "switch_space_left" | "workspace_prev" => {
            #[cfg(target_os = "macos")]
            engine.send_key_chord(conn, MOD_CTRL, KEY_LEFT);
            #[cfg(target_os = "linux")]
            {
                let _ = hypr_request("dispatch workspace e-1");
            }
        }
        "switch_space_right" | "workspace_next" => {
            #[cfg(target_os = "macos")]
            engine.send_key_chord(conn, MOD_CTRL, KEY_RIGHT);
            #[cfg(target_os = "linux")]
            {
                let _ = hypr_request("dispatch workspace e+1");
            }
        }
        other => {
            if let Some(seq_body) = other
                .strip_prefix("seq:")
                .or_else(|| {
                    other
                        .to_ascii_lowercase()
                        .starts_with("seq:")
                        .then(|| &other[4..])
                })
            {
                for (i, step) in seq_body
                    .split(';')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .enumerate()
                {
                    if i > 0 {
                        std::thread::sleep(Duration::from_millis(16));
                    }
                    execute_action_with_policy(step, engine, conn, voice_key, effective_secure);
                }
            } else if let Some(txt) = other.strip_prefix("submit:") {
                if !effective_secure {
                    inject_text(txt, true, engine, conn);
                }
            } else if let Some(txt) = other
                .strip_prefix("draft:")
                .or_else(|| other.strip_prefix("text:"))
            {
                if !effective_secure {
                    inject_text(txt, false, engine, conn);
                }
            } else if let Some(chord) = other.strip_prefix("key:") {
                if let Some((mods, key)) = parse_key_chord(chord) {
                    engine.send_key_chord(conn, mods, key);
                } else {
                    eprintln!("[gesturegear] 无法解析快捷键动作: {}", chord);
                }
            } else if let Some(cmd) = other.strip_prefix("exec:") {
                let cmd_trimmed = cmd.trim();
                if !cmd_trimmed.is_empty() {
                    let _ = Command::new("sh").arg("-c").arg(cmd_trimmed).spawn();
                }
            } else {
                eprintln!("[gesturegear] 未知动作: {}", other);
            }
        }
    }
}

/// 九宫格输入法专用的「零按键泄漏 · 零系统输入法冲突」已定稿文本直注接口：
/// - 绝不向系统发送 `KEY_A..KEY_Z` 普通字母键码，避免唤醒或被系统中文输入法拦截；
/// - macOS：统一通过单次快照防竞态 + `TransientType` 隐身剪贴板 + `⌘V` 直注，100% 免疫任何输入法拦截并兼容全部桌面/Electron/终端应用；
/// - Linux Wayland：在中文输入法激活或输入含非 ASCII 汉字时优先走防竞态剪贴板粘贴（`wl-copy` 不可用时自动回退动态高键码 XKB `Uxxxx` 注入）。
#[allow(dead_code)]
pub fn commit_t9_text(text: &str, engine: &mut VirtualInputEngine, conn: &PlatformConn) {
    commit_t9_text_with_policy(text, engine, conn, false);
}

pub fn commit_t9_text_with_policy(
    text: &str,
    engine: &mut VirtualInputEngine,
    conn: &PlatformConn,
    secure_input: bool,
) {
    if text.is_empty() || secure_input || is_live_macos_secure_event_input() {
        return;
    }
    #[cfg(test)]
    {
        let _ = conn;
        engine.test_committed_texts.push(text.to_string());
        return;
    }

    #[cfg(all(target_os = "macos", not(test)))]
    {
        let _ = conn;
        // 先释放可能由同屏 87 键软键盘残留粘滞的修饰键，确保 Cmd+V 纯净触发
        engine.release_all_vk_keys();
        let bytes = text.as_bytes();
        let ok = unsafe { crate::macos::gg_macos_commit_text_utf8(bytes.as_ptr(), bytes.len()) };
        if !ok {
            eprintln!("[gesturegear] macOS 九宫格文本上屏失败");
        }
    }

    #[cfg(all(target_os = "linux", not(test)))]
    {
        let has_non_ascii = !text.is_ascii();
        let has_ime_sensitive_ascii = text.bytes().any(|b| (0x21..=0x7E).contains(&b));
        if has_non_ascii || (has_ime_sensitive_ascii && linux_ime_is_active_cjk()) {
            if linux_debounced_paste(text, engine, conn) {
                return;
            }
        }
        if !engine.type_unicode_via_xkb(conn, text) {
            let _ = linux_debounced_paste(text, engine, conn);
        }
    }
}

#[cfg(target_os = "linux")]
#[allow(dead_code)]
fn linux_ime_is_active_cjk() -> bool {
    if let Ok(out) = Command::new("fcitx5-remote").output() {
        if out.status.success() {
            return String::from_utf8_lossy(&out.stdout).trim() == "2";
        }
    }
    false
}

#[cfg(target_os = "linux")]
#[allow(dead_code)]
fn linux_debounced_paste(text: &str, engine: &mut VirtualInputEngine, conn: &PlatformConn) -> bool {
    use std::sync::{Mutex, OnceLock};

    static SAVED_CLIP: OnceLock<Mutex<(Option<Option<(String, Vec<u8>)>>, u64)>> = OnceLock::new();
    let cell = SAVED_CLIP.get_or_init(|| Mutex::new((None, 0)));

    let orig_clip = snapshot_wayland_clipboard();
    if !set_wayland_clipboard("text/plain;charset=utf-8", text.as_bytes()) {
        return false;
    }

    let my_gen = {
        let mut guard = cell.lock().unwrap();
        if guard.0.is_none() {
            guard.0 = Some(orig_clip);
        }
        guard.1 = guard.1.wrapping_add(1);
        guard.1
    };

    std::thread::sleep(Duration::from_millis(12));
    if active_window_is_terminal() {
        engine.send_key_chord(conn, MOD_CTRL | MOD_SHIFT, KEY_V);
    } else {
        engine.send_key_chord(conn, MOD_CTRL, KEY_V);
    }
    std::thread::sleep(Duration::from_millis(14));

    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(240));
        let to_restore = {
            let mut guard = cell.lock().unwrap();
            if guard.1 != my_gen {
                return;
            }
            guard.0.take().flatten()
        };
        if let Some((mime, old_bytes)) = to_restore {
            let _ = set_wayland_clipboard(&mime, &old_bytes);
        }
    });
    true
}

/// 零焦点抢占向当前焦点窗口注入任意文本：
/// - 纯短无空格 ASCII 字符串（如 `/plan`、`@`）：直接走虚拟键盘键入，不碰剪贴板，100% 触发 TUI 自动补全；
/// - 含空格、中文或长文本（如 `commit and push`）：自动暂存当前剪贴板 -> 写入文本 -> 智能粘贴 -> 可选回车提交 -> 无感还原原剪贴板。
fn inject_text(text: &str, submit_enter: bool, engine: &mut VirtualInputEngine, conn: &PlatformConn) {
    if is_live_macos_secure_event_input() {
        return;
    }
    #[cfg(test)]
    {
        let _ = conn;
        engine
            .test_injected_texts
            .push((text.to_string(), submit_enter));
        return;
    }
    #[cfg(not(test))]
    {
    if text.is_empty() {
        if submit_enter {
            engine.send_key_chord(conn, 0, KEY_ENTER);
        }
        return;
    }

    let is_fast_ascii = text.len() <= 80 && text.chars().all(|c| c.is_ascii_graphic());
    if is_fast_ascii && engine.type_ascii_sequence(conn, text) {
        if submit_enter {
            std::thread::sleep(Duration::from_millis(12));
            engine.send_key_chord(conn, 0, KEY_ENTER);
        }
        return;
    }

    #[cfg(target_os = "linux")]
    {
        let backup = snapshot_wayland_clipboard();
        if !set_wayland_clipboard("text/plain;charset=utf-8", text.as_bytes()) {
            eprintln!("[gesturegear] 调用 wl-copy 注入文本失败，请确认已安装 wl-clipboard");
            return;
        }

        std::thread::sleep(Duration::from_millis(14));
        if active_window_is_terminal() {
            engine.send_key_chord(conn, MOD_CTRL | MOD_SHIFT, KEY_V);
        } else {
            engine.send_key_chord(conn, MOD_CTRL, KEY_V);
        }

        if submit_enter {
            std::thread::sleep(Duration::from_millis(28));
            engine.send_key_chord(conn, 0, KEY_ENTER);
        }

        if let Some((mime, old_bytes)) = backup {
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(140));
                let _ = set_wayland_clipboard(&mime, &old_bytes);
            });
        }
    }

    #[cfg(target_os = "macos")]
    {
        let snapshot = unsafe { crate::macos::gg_macos_clipboard_snapshot() };
        let bytes = text.as_bytes();
        let change_count =
            unsafe { crate::macos::gg_macos_clipboard_set_utf8(bytes.as_ptr(), bytes.len()) };
        if change_count < 0 {
            unsafe {
                crate::macos::gg_macos_clipboard_free_snapshot(snapshot);
            }
            eprintln!("[gesturegear] 写入 macOS NSPasteboard 失败");
            return;
        }

        std::thread::sleep(Duration::from_millis(14));
        engine.send_key_chord(conn, MOD_SUPER, KEY_V);

        if submit_enter {
            std::thread::sleep(Duration::from_millis(28));
            engine.send_key_chord(conn, 0, KEY_ENTER);
        }

        if !snapshot.is_null() {
            unsafe {
                crate::macos::gg_macos_clipboard_schedule_restore(snapshot, change_count, 160);
            }
        }
    }
    }
}

#[cfg(target_os = "linux")]
#[allow(dead_code)]
fn snapshot_wayland_clipboard() -> Option<(String, Vec<u8>)> {
    let types_out = Command::new("wl-paste").arg("--list-types").output().ok()?;
    if !types_out.status.success() {
        return None;
    }
    let types_str = String::from_utf8_lossy(&types_out.stdout);
    let chosen_mime = types_str
        .lines()
        .map(str::trim)
        .find(|m| *m == "text/plain;charset=utf-8")
        .or_else(|| types_str.lines().map(str::trim).find(|m| m.starts_with("text/plain")))
        .or_else(|| types_str.lines().map(str::trim).find(|m| !m.is_empty()))?
        .to_string();

    let data_out = Command::new("wl-paste")
        .args(["--no-newline", "--type", &chosen_mime])
        .output()
        .ok()?;
    if !data_out.status.success() || data_out.stdout.len() > 2 * 1024 * 1024 {
        return None;
    }
    Some((chosen_mime, data_out.stdout))
}

#[cfg(target_os = "linux")]
#[allow(dead_code)]
fn set_wayland_clipboard(mime: &str, bytes: &[u8]) -> bool {
    let Ok(mut child) = Command::new("wl-copy")
        .args(["--type", mime])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take() {
        if stdin.write_all(bytes).is_err() {
            let _ = child.kill();
            let _ = child.wait();
            return false;
        }
    }
    child.wait().map(|s| s.success()).unwrap_or(false)
}

pub fn parse_key_chord(spec: &str) -> Option<(u32, u32)> {
    let (clean_spec, _) = split_double_tap_spec(spec);
    let mut mods = 0u32;
    let mut key: Option<u32> = None;

    for part in clean_spec.split('+') {
        let token = part.trim().to_ascii_uppercase();
        match token.as_str() {
            "CTRL" | "CONTROL" => mods |= MOD_CTRL,
            "SHIFT" => mods |= MOD_SHIFT,
            "ALT" | "OPT" | "OPTION" => mods |= MOD_ALT,
            "SUPER" | "WIN" | "META" | "CMD" | "COMMAND" => mods |= MOD_SUPER,
            "RIGHTALT" | "RALT" | "ALT_R" | "RIGHT_ALT" | "RIGHTOPT" | "ROPT" | "OPT_R"
            | "RIGHT_OPT" | "RIGHTOPTION" => key = Some(KEY_RIGHTALT),
            "RIGHTSUPER" | "RSUPER" | "SUPER_R" | "RIGHT_SUPER" | "RWIN" | "RIGHTMETA"
            | "RIGHTCMD" | "RCMD" | "CMD_R" | "RIGHT_CMD" | "RIGHTCOMMAND" => {
                key = Some(KEY_RIGHTMETA)
            }
            "LEFTALT" | "LALT" | "ALT_L" | "LEFT_ALT" | "LEFTOPT" | "LOPT" | "OPT_L"
            | "LEFT_OPT" | "LEFTOPTION" => key = Some(KEY_LEFTALT),
            "LEFTSUPER" | "LSUPER" | "SUPER_L" | "LEFT_SUPER" | "LWIN" | "LEFTMETA"
            | "LEFTCMD" | "LCMD" | "CMD_L" | "LEFT_CMD" | "LEFTCOMMAND" => {
                key = Some(KEY_LEFTMETA)
            }
            "RIGHTCTRL" | "RCTRL" | "CTRL_R" => key = Some(KEY_RIGHTCTRL),
            "LEFTCTRL" | "LCTRL" | "CTRL_L" => key = Some(KEY_LEFTCTRL),
            "RIGHTSHIFT" | "RSHIFT" | "SHIFT_R" => key = Some(KEY_RIGHTSHIFT),
            "LEFTSHIFT" | "LSHIFT" | "SHIFT_L" => key = Some(KEY_LEFTSHIFT),
            "FN" | "GLOBE" => key = Some(KEY_FN),
            "ESC" | "ESCAPE" => key = Some(KEY_ESC),
            "F1" => key = Some(KEY_F1),
            "F2" => key = Some(KEY_F2),
            "F3" => key = Some(KEY_F3),
            "F4" => key = Some(KEY_F4),
            "F5" => key = Some(KEY_F5),
            "F6" => key = Some(KEY_F6),
            "F7" => key = Some(KEY_F7),
            "F8" => key = Some(KEY_F8),
            "F9" => key = Some(KEY_F9),
            "F10" => key = Some(KEY_F10),
            "F11" => key = Some(KEY_F11),
            "F12" => key = Some(KEY_F12),
            "PRTSC" | "PRINT" | "SYSRQ" => key = Some(KEY_SYSRQ),
            "SCRLK" | "SCROLLLOCK" => key = Some(KEY_SCROLLLOCK),
            "PAUSE" => key = Some(KEY_PAUSE),
            "TAB" => key = Some(KEY_TAB),
            "ENTER" | "RETURN" => key = Some(KEY_ENTER),
            "SPACE" => key = Some(KEY_SPACE),
            "BACKSPACE" | "BKSP" => key = Some(KEY_BACKSPACE),
            "INSERT" | "INS" => key = Some(KEY_INSERT),
            "DELETE" | "DEL" => key = Some(KEY_DELETE),
            "HOME" => key = Some(KEY_HOME),
            "END" => key = Some(KEY_END),
            "PAGEUP" | "PGUP" => key = Some(KEY_PAGEUP),
            "PAGEDOWN" | "PGDN" => key = Some(KEY_PAGEDOWN),
            "UP" => key = Some(KEY_UP),
            "DOWN" => key = Some(KEY_DOWN),
            "LEFT" => key = Some(KEY_LEFT),
            "RIGHT" => key = Some(KEY_RIGHT),
            "MINUS" | "-" => key = Some(KEY_MINUS),
            "EQUAL" | "=" => key = Some(KEY_EQUAL),
            "GRAVE" | "`" => key = Some(KEY_GRAVE),
            "LEFTBRACE" | "[" => key = Some(KEY_LEFTBRACE),
            "RIGHTBRACE" | "]" => key = Some(KEY_RIGHTBRACE),
            "BACKSLASH" | "\\" => key = Some(KEY_BACKSLASH),
            "SEMICOLON" | ";" => key = Some(KEY_SEMICOLON),
            "APOSTROPHE" | "'" => key = Some(KEY_APOSTROPHE),
            "COMMA" | "," => key = Some(KEY_COMMA),
            "DOT" | "PERIOD" | "." => key = Some(KEY_DOT),
            "SLASH" | "/" => key = Some(KEY_SLASH),
            _ => {
                if token.len() == 1 {
                    key = single_letter_keycode(token.as_bytes()[0]);
                }
            }
        }
    }
    Some((mods, key?))
}

fn single_letter_keycode(ch: u8) -> Option<u32> {
    let code = match ch {
        b'Q' => 16,
        b'W' => 17,
        b'E' => 18,
        b'R' => 19,
        b'T' => 20,
        b'Y' => 21,
        b'U' => 22,
        b'I' => 23,
        b'O' => 24,
        b'P' => 25,
        b'A' => 30,
        b'S' => 31,
        b'D' => 32,
        b'F' => 33,
        b'G' => 34,
        b'H' => 35,
        b'J' => 36,
        b'K' => 37,
        b'L' => 38,
        b'Z' => 44,
        b'X' => 45,
        b'C' => 46,
        b'V' => 47,
        b'B' => 48,
        b'N' => 49,
        b'M' => 50,
        b'1'..=b'9' => 2 + (ch - b'1') as u32,
        b'0' => 11,
        _ => return None,
    };
    Some(code)
}

pub fn evdev_to_voice_key_spec(keycode: u32, mods: u32) -> Option<String> {
    let standalone_mod = match keycode {
        KEY_RIGHTALT => Some("RIGHTALT"),
        KEY_LEFTALT => Some("LEFTALT"),
        KEY_RIGHTMETA => Some("RIGHTSUPER"),
        KEY_LEFTMETA => Some("LEFTSUPER"),
        KEY_RIGHTCTRL => Some("RIGHTCTRL"),
        KEY_LEFTCTRL => Some("LEFTCTRL"),
        KEY_RIGHTSHIFT => Some("RIGHTSHIFT"),
        KEY_LEFTSHIFT => Some("LEFTSHIFT"),
        KEY_FN => Some("FN"),
        _ => None,
    };
    if let Some(m) = standalone_mod {
        return Some(m.to_string());
    }

    let key_tok = match keycode {
        KEY_A => "A",
        KEY_B => "B",
        KEY_C => "C",
        KEY_D => "D",
        KEY_E => "E",
        KEY_F => "F",
        KEY_G => "G",
        KEY_H => "H",
        KEY_I => "I",
        KEY_J => "J",
        KEY_K => "K",
        KEY_L => "L",
        KEY_M => "M",
        KEY_N => "N",
        KEY_O => "O",
        KEY_P => "P",
        KEY_Q => "Q",
        KEY_R => "R",
        KEY_S => "S",
        KEY_T => "T",
        KEY_U => "U",
        KEY_V => "V",
        KEY_W => "W",
        KEY_X => "X",
        KEY_Y => "Y",
        KEY_Z => "Z",
        KEY_0 => "0",
        KEY_1 => "1",
        KEY_2 => "2",
        KEY_3 => "3",
        KEY_4 => "4",
        KEY_5 => "5",
        KEY_6 => "6",
        KEY_7 => "7",
        KEY_8 => "8",
        KEY_9 => "9",
        KEY_F1 => "F1",
        KEY_F2 => "F2",
        KEY_F3 => "F3",
        KEY_F4 => "F4",
        KEY_F5 => "F5",
        KEY_F6 => "F6",
        KEY_F7 => "F7",
        KEY_F8 => "F8",
        KEY_F9 => "F9",
        KEY_F10 => "F10",
        KEY_F11 => "F11",
        KEY_F12 => "F12",
        KEY_SPACE => "SPACE",
        KEY_TAB => "TAB",
        KEY_ENTER => "ENTER",
        KEY_ESC => "ESC",
        KEY_BACKSPACE => "BACKSPACE",
        KEY_DELETE => "DELETE",
        KEY_INSERT => "INSERT",
        KEY_HOME => "HOME",
        KEY_END => "END",
        KEY_PAGEUP => "PAGEUP",
        KEY_PAGEDOWN => "PAGEDOWN",
        KEY_UP => "UP",
        KEY_DOWN => "DOWN",
        KEY_LEFT => "LEFT",
        KEY_RIGHT => "RIGHT",
        KEY_GRAVE => "`",
        KEY_MINUS => "-",
        KEY_EQUAL => "=",
        KEY_LEFTBRACE => "[",
        KEY_RIGHTBRACE => "]",
        KEY_BACKSLASH => "\\",
        KEY_SEMICOLON => ";",
        KEY_APOSTROPHE => "'",
        KEY_COMMA => ",",
        KEY_DOT => ".",
        KEY_SLASH => "/",
        KEY_SYSRQ => "PRTSC",
        KEY_SCROLLLOCK => "SCRLK",
        KEY_PAUSE => "PAUSE",
        _ => return None,
    };

    let mut parts: Vec<&str> = Vec::new();
    if (mods & MOD_CTRL) != 0 {
        parts.push("CTRL");
    }
    if (mods & MOD_SHIFT) != 0 {
        parts.push("SHIFT");
    }
    if (mods & MOD_ALT) != 0 {
        parts.push(if cfg!(target_os = "macos") { "OPT" } else { "ALT" });
    }
    if (mods & MOD_SUPER) != 0 {
        parts.push(if cfg!(target_os = "macos") { "CMD" } else { "SUPER" });
    }
    parts.push(key_tok);
    Some(parts.join("+"))
}

#[allow(dead_code)]
pub fn macos_cg_to_voice_key_spec(cg_keycode: u16, mod_bits: u8) -> Option<String> {
    let evdev = match cg_keycode {
        0x00 => KEY_A,
        0x01 => KEY_S,
        0x02 => KEY_D,
        0x03 => KEY_F,
        0x04 => KEY_H,
        0x05 => KEY_G,
        0x06 => KEY_Z,
        0x07 => KEY_X,
        0x08 => KEY_C,
        0x09 => KEY_V,
        0x0B => KEY_B,
        0x0C => KEY_Q,
        0x0D => KEY_W,
        0x0E => KEY_E,
        0x0F => KEY_R,
        0x10 => KEY_Y,
        0x11 => KEY_T,
        0x12 => KEY_1,
        0x13 => KEY_2,
        0x14 => KEY_3,
        0x15 => KEY_4,
        0x16 => KEY_6,
        0x17 => KEY_5,
        0x18 => KEY_EQUAL,
        0x19 => KEY_9,
        0x1A => KEY_7,
        0x1B => KEY_MINUS,
        0x1C => KEY_8,
        0x1D => KEY_0,
        0x1E => KEY_RIGHTBRACE,
        0x1F => KEY_O,
        0x20 => KEY_U,
        0x21 => KEY_LEFTBRACE,
        0x22 => KEY_I,
        0x23 => KEY_P,
        0x24 => KEY_ENTER,
        0x25 => KEY_L,
        0x26 => KEY_J,
        0x27 => KEY_APOSTROPHE,
        0x28 => KEY_K,
        0x29 => KEY_SEMICOLON,
        0x2A => KEY_BACKSLASH,
        0x2B => KEY_COMMA,
        0x2C => KEY_SLASH,
        0x2D => KEY_N,
        0x2E => KEY_M,
        0x2F => KEY_DOT,
        0x30 => KEY_TAB,
        0x31 => KEY_SPACE,
        0x32 => KEY_GRAVE,
        0x33 => KEY_BACKSPACE,
        0x35 => KEY_ESC,
        0x36 => KEY_RIGHTMETA,
        0x37 => KEY_LEFTMETA,
        0x38 => KEY_LEFTSHIFT,
        0x3A => KEY_LEFTALT,
        0x3B => KEY_LEFTCTRL,
        0x3C => KEY_RIGHTSHIFT,
        0x3D => KEY_RIGHTALT,
        0x3E => KEY_RIGHTCTRL,
        0x3F => KEY_FN,
        0x60 => KEY_F5,
        0x61 => KEY_F6,
        0x62 => KEY_F7,
        0x63 => KEY_F3,
        0x64 => KEY_F8,
        0x65 => KEY_F9,
        0x67 => KEY_F11,
        0x69 => KEY_SYSRQ,
        0x6B => KEY_SCROLLLOCK,
        0x6D => KEY_F10,
        0x6F => KEY_F12,
        0x71 => KEY_PAUSE,
        0x72 => KEY_INSERT,
        0x73 => KEY_HOME,
        0x74 => KEY_PAGEUP,
        0x75 => KEY_DELETE,
        0x76 => KEY_F4,
        0x77 => KEY_END,
        0x78 => KEY_F2,
        0x79 => KEY_PAGEDOWN,
        0x7A => KEY_F1,
        0x7B => KEY_LEFT,
        0x7C => KEY_RIGHT,
        0x7D => KEY_DOWN,
        0x7E => KEY_UP,
        _ => return None,
    };
    let mut mods = 0u32;
    if (mod_bits & 1) != 0 {
        mods |= MOD_CTRL;
    }
    if (mod_bits & 2) != 0 {
        mods |= MOD_SHIFT;
    }
    if (mod_bits & 4) != 0 {
        mods |= MOD_ALT;
    }
    if (mod_bits & 8) != 0 {
        mods |= MOD_SUPER;
    }
    evdev_to_voice_key_spec(evdev, mods)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_key_chord_supports_tkl_keys_and_modifiers() {
        assert_eq!(
            parse_key_chord("CTRL+SHIFT+T"),
            Some((MOD_CTRL | MOD_SHIFT, KEY_T))
        );
        assert_eq!(parse_key_chord("ALT+F4"), Some((MOD_ALT, KEY_F4)));
        assert_eq!(parse_key_chord("SUPER+1"), Some((MOD_SUPER, 2)));
        assert_eq!(parse_key_chord("CMD+ENTER"), Some((MOD_SUPER, KEY_ENTER)));
        assert_eq!(parse_key_chord("OPT+SPACE"), Some((MOD_ALT, KEY_SPACE)));
        assert_eq!(parse_key_chord("CTRL+/"), Some((MOD_CTRL, KEY_SLASH)));
        assert_eq!(parse_key_chord("PGUP"), Some((0, KEY_PAGEUP)));
        assert_eq!(parse_key_chord("RIGHTALT"), Some((0, KEY_RIGHTALT)));
        assert_eq!(parse_key_chord("RIGHTOPT"), Some((0, KEY_RIGHTALT)));
        assert_eq!(parse_key_chord("ALT_R"), Some((0, KEY_RIGHTALT)));
        assert_eq!(parse_key_chord("RIGHTSUPER"), Some((0, KEY_RIGHTMETA)));
        assert_eq!(parse_key_chord("RIGHTCMD"), Some((0, KEY_RIGHTMETA)));
        assert_eq!(parse_key_chord("FN"), Some((0, KEY_FN)));
        assert_eq!(parse_key_chord("CTRL+RIGHTALT"), Some((MOD_CTRL, KEY_RIGHTALT)));
    }
}
