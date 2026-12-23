#[cfg(target_os = "linux")]
use std::io::Write;
use std::process::Command;
#[cfg(target_os = "linux")]
use std::process::Stdio;
use std::time::Duration;

#[cfg(target_os = "linux")]
use crate::input::hypr_request;
use crate::input::{
    active_window_is_terminal, PlatformConn, VirtualInputEngine, BTN_MIDDLE, BTN_RIGHT, KEY_A,
    KEY_APOSTROPHE, KEY_BACKSLASH, KEY_BACKSPACE, KEY_C, KEY_COMMA, KEY_DELETE, KEY_DOT, KEY_DOWN,
    KEY_END, KEY_ENTER, KEY_EQUAL, KEY_ESC, KEY_F, KEY_F1, KEY_F10, KEY_F11, KEY_F12, KEY_F2,
    KEY_F3, KEY_F4, KEY_F5, KEY_F6, KEY_F7, KEY_F8, KEY_F9, KEY_FN, KEY_GRAVE, KEY_HOME,
    KEY_INSERT, KEY_K, KEY_LEFT, KEY_LEFTALT, KEY_LEFTBRACE, KEY_LEFTCTRL, KEY_LEFTMETA,
    KEY_LEFTSHIFT, KEY_MINUS, KEY_PAGEDOWN, KEY_PAGEUP, KEY_PAUSE, KEY_RIGHT, KEY_RIGHTALT,
    KEY_RIGHTBRACE, KEY_RIGHTCTRL, KEY_RIGHTMETA, KEY_RIGHTSHIFT, KEY_S, KEY_SCROLLLOCK,
    KEY_SEMICOLON, KEY_SLASH, KEY_SPACE, KEY_SYSRQ, KEY_T, KEY_TAB, KEY_U, KEY_UP, KEY_V, KEY_W,
    KEY_X, KEY_Z, MOD_ALT, MOD_CTRL, MOD_SHIFT, MOD_SUPER,
};
#[cfg(not(target_os = "macos"))]
use crate::input::KEY_Y;

/// 按下语音触发键并保持按住（用于物理按键同款的按住说话、松开停止）
pub fn press_voice_key(
    engine: &mut VirtualInputEngine,
    conn: &PlatformConn,
    voice_key: &str,
) -> bool {
    if let Some((mods, key)) = parse_key_chord(voice_key) {
        engine.hold_chord_down(conn, mods, key);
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

/// 执行环形轮盘菜单或虚拟键盘快捷键栏配置的动作
/// `voice_key` 为 Agent 配置中自定义的语音输入触发键（例如 RIGHTALT / RIGHTSUPER / FN）
pub fn execute_action(
    action_spec: &str,
    engine: &mut VirtualInputEngine,
    conn: &PlatformConn,
    voice_key: &str,
) {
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
            if let Some((mods, key)) = parse_key_chord(voice_key) {
                engine.send_key_chord(conn, mods, key);
            } else {
                eprintln!("[gesturegear] 无法解析语音输入快捷键: {}", voice_key);
            }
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
        other => {
            if let Some(seq_body) = other.strip_prefix("seq:") {
                for (i, step) in seq_body
                    .split(';')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .enumerate()
                {
                    if i > 0 {
                        std::thread::sleep(Duration::from_millis(16));
                    }
                    execute_action(step, engine, conn, voice_key);
                }
            } else if let Some(txt) = other.strip_prefix("submit:") {
                inject_text(txt, true, engine, conn);
            } else if let Some(txt) = other
                .strip_prefix("draft:")
                .or_else(|| other.strip_prefix("text:"))
            {
                inject_text(txt, false, engine, conn);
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

/// 零焦点抢占向当前焦点窗口注入任意文本：
/// - 纯短无空格 ASCII 字符串（如 `/plan`、`@`）：直接走虚拟键盘键入，不碰剪贴板，100% 触发 TUI 自动补全；
/// - 含空格、中文或长文本（如 `commit and push`）：自动暂存当前剪贴板 -> 写入文本 -> 智能粘贴 -> 可选回车提交 -> 无感还原原剪贴板。
fn inject_text(text: &str, submit_enter: bool, engine: &mut VirtualInputEngine, conn: &PlatformConn) {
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

#[cfg(target_os = "linux")]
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
    let mut mods = 0u32;
    let mut key: Option<u32> = None;

    for part in spec.split('+') {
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
