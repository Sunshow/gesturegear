use std::process::Command;
use wayland_client::Connection;

use crate::input::{
    active_window_is_terminal, hypr_request, VirtualInputEngine, BTN_MIDDLE, BTN_RIGHT, KEY_A,
    KEY_APOSTROPHE, KEY_BACKSLASH, KEY_BACKSPACE, KEY_C, KEY_COMMA, KEY_DELETE, KEY_DOT, KEY_DOWN,
    KEY_END, KEY_ENTER, KEY_EQUAL, KEY_ESC, KEY_F, KEY_F1, KEY_F10, KEY_F11, KEY_F12, KEY_F2,
    KEY_F3, KEY_F4, KEY_F5, KEY_F6, KEY_F7, KEY_F8, KEY_F9, KEY_GRAVE, KEY_HOME, KEY_INSERT,
    KEY_LEFT, KEY_LEFTBRACE, KEY_MINUS, KEY_PAGEDOWN, KEY_PAGEUP, KEY_PAUSE, KEY_RIGHT,
    KEY_RIGHTBRACE, KEY_S, KEY_SCROLLLOCK, KEY_SEMICOLON, KEY_SLASH, KEY_SPACE, KEY_SYSRQ,
    KEY_T, KEY_TAB, KEY_UP, KEY_V, KEY_W, KEY_X, KEY_Y, KEY_Z, MOD_ALT, MOD_CTRL, MOD_SHIFT,
    MOD_SUPER,
};

/// 执行环形轮盘菜单或虚拟键盘快捷键栏配置的动作
pub fn execute_action(action_spec: &str, engine: &mut VirtualInputEngine, conn: &Connection) {
    let spec = action_spec.trim();
    match spec {
        "copy" => {
            if active_window_is_terminal() {
                engine.send_key_chord(conn, MOD_CTRL | MOD_SHIFT, KEY_C);
            } else {
                engine.send_key_chord(conn, MOD_CTRL, KEY_C);
            }
        }
        "paste" => {
            if active_window_is_terminal() {
                engine.send_key_chord(conn, MOD_CTRL | MOD_SHIFT, KEY_V);
            } else {
                engine.send_key_chord(conn, MOD_CTRL, KEY_V);
            }
        }
        "cut" => {
            engine.send_key_chord(conn, MOD_CTRL, KEY_X);
        }
        "select_all" => {
            engine.send_key_chord(conn, MOD_CTRL, KEY_A);
        }
        "undo" => {
            engine.send_key_chord(conn, MOD_CTRL, KEY_Z);
        }
        "redo" => {
            if active_window_is_terminal() {
                engine.send_key_chord(conn, MOD_CTRL, KEY_Y);
            } else {
                engine.send_key_chord(conn, MOD_CTRL | MOD_SHIFT, KEY_Z);
            }
        }
        "save" => {
            engine.send_key_chord(conn, MOD_CTRL, KEY_S);
        }
        "find" => {
            engine.send_key_chord(conn, MOD_CTRL, KEY_F);
        }
        "new_tab" => {
            if active_window_is_terminal() {
                engine.send_key_chord(conn, MOD_CTRL | MOD_SHIFT, KEY_T);
            } else {
                engine.send_key_chord(conn, MOD_CTRL, KEY_T);
            }
        }
        "close_tab" => {
            if active_window_is_terminal() {
                engine.send_key_chord(conn, MOD_CTRL | MOD_SHIFT, KEY_W);
            } else {
                engine.send_key_chord(conn, MOD_CTRL, KEY_W);
            }
        }
        "right_click" => {
            engine.click_button(BTN_RIGHT);
        }
        "middle_click" => {
            engine.click_button(BTN_MIDDLE);
        }
        "close_window" => {
            let ok = hypr_request("dispatch hl.dsp.window.close()")
                .map(|r| r.trim() == "ok")
                .unwrap_or(false);
            if !ok {
                let _ = hypr_request("dispatch killactive");
            }
        }
        other => {
            if let Some(chord) = other.strip_prefix("key:") {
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

pub fn parse_key_chord(spec: &str) -> Option<(u32, u32)> {
    let mut mods = 0u32;
    let mut key: Option<u32> = None;

    for part in spec.split('+') {
        let token = part.trim().to_ascii_uppercase();
        match token.as_str() {
            "CTRL" | "CONTROL" => mods |= MOD_CTRL,
            "SHIFT" => mods |= MOD_SHIFT,
            "ALT" => mods |= MOD_ALT,
            "SUPER" | "WIN" | "META" => mods |= MOD_SUPER,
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
        assert_eq!(parse_key_chord("CTRL+/"), Some((MOD_CTRL, KEY_SLASH)));
        assert_eq!(parse_key_chord("PGUP"), Some((0, KEY_PAGEUP)));
    }
}
