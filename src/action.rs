use std::process::Command;
use wayland_client::Connection;

use crate::input::{
    active_window_is_terminal, hypr_request, VirtualInputEngine, BTN_MIDDLE, BTN_RIGHT, KEY_A,
    KEY_BACKSPACE, KEY_C, KEY_DELETE, KEY_DOWN, KEY_ENTER, KEY_ESC, KEY_LEFT, KEY_RIGHT, KEY_S,
    KEY_SPACE, KEY_TAB, KEY_UP, KEY_V, KEY_X, KEY_Y, KEY_Z, MOD_ALT, MOD_CTRL, MOD_SHIFT,
    MOD_SUPER,
};

/// 执行环形轮盘菜单配置的动作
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

fn parse_key_chord(spec: &str) -> Option<(u32, u32)> {
    let mut mods = 0u32;
    let mut key: Option<u32> = None;

    for part in spec.split('+') {
        let token = part.trim().to_ascii_uppercase();
        match token.as_str() {
            "CTRL" | "CONTROL" => mods |= MOD_CTRL,
            "SHIFT" => mods |= MOD_SHIFT,
            "ALT" => mods |= MOD_ALT,
            "SUPER" | "WIN" | "META" => mods |= MOD_SUPER,
            "A" => key = Some(KEY_A),
            "C" => key = Some(KEY_C),
            "D" => key = Some(crate::input::KEY_D),
            "F" => key = Some(crate::input::KEY_F),
            "S" => key = Some(KEY_S),
            "V" => key = Some(KEY_V),
            "X" => key = Some(KEY_X),
            "Y" => key = Some(KEY_Y),
            "Z" => key = Some(KEY_Z),
            "ESC" | "ESCAPE" => key = Some(KEY_ESC),
            "TAB" => key = Some(KEY_TAB),
            "ENTER" | "RETURN" => key = Some(KEY_ENTER),
            "SPACE" => key = Some(KEY_SPACE),
            "BACKSPACE" | "BKSP" => key = Some(KEY_BACKSPACE),
            "DELETE" | "DEL" => key = Some(KEY_DELETE),
            "UP" => key = Some(KEY_UP),
            "DOWN" => key = Some(KEY_DOWN),
            "LEFT" => key = Some(KEY_LEFT),
            "RIGHT" => key = Some(KEY_RIGHT),
            _ => {
                // 单字母 a-z 兜底映射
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
