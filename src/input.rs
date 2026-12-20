use std::env;
use std::io::{Read, Write};
use std::os::fd::BorrowedFd;
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

use wayland_client::protocol::wl_pointer;
use wayland_client::Connection;
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1;
use wayland_protocols_wlr::virtual_pointer::v1::client::zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1;

// Linux input-event-codes.h
pub const BTN_LEFT: u32 = 0x110;
pub const BTN_RIGHT: u32 = 0x111;
pub const BTN_MIDDLE: u32 = 0x112;

pub const KEY_ESC: u32 = 1;
pub const KEY_BACKSPACE: u32 = 14;
pub const KEY_TAB: u32 = 15;
pub const KEY_Y: u32 = 21;
pub const KEY_ENTER: u32 = 28;
pub const KEY_LEFTCTRL: u32 = 29;
pub const KEY_A: u32 = 30;
pub const KEY_S: u32 = 31;
pub const KEY_D: u32 = 32;
pub const KEY_F: u32 = 33;
pub const KEY_LEFTSHIFT: u32 = 42;
pub const KEY_Z: u32 = 44;
pub const KEY_X: u32 = 45;
pub const KEY_C: u32 = 46;
pub const KEY_V: u32 = 47;
pub const KEY_LEFTALT: u32 = 56;
pub const KEY_SPACE: u32 = 57;
pub const KEY_UP: u32 = 103;
pub const KEY_LEFT: u32 = 105;
pub const KEY_RIGHT: u32 = 106;
pub const KEY_DOWN: u32 = 108;
pub const KEY_DELETE: u32 = 111;
pub const KEY_LEFTMETA: u32 = 125;

// XKB real modifier bitmasks
pub const MOD_SHIFT: u32 = 1 << 0;
pub const MOD_CTRL: u32 = 1 << 2;
pub const MOD_ALT: u32 = 1 << 3;
pub const MOD_SUPER: u32 = 1 << 6;

const MINIMAL_XKB_KEYMAP: &str = r#"xkb_keymap {
    xkb_keycodes "minimal" {
        minimum = 8;
        maximum = 255;
        <ESC>  = 9;
        <AE01> = 10; <AE02> = 11; <AE03> = 12; <AE04> = 13; <AE05> = 14;
        <AE06> = 15; <AE07> = 16; <AE08> = 17; <AE09> = 18; <AE10> = 19;
        <AE11> = 20; <AE12> = 21; <BKSP> = 22;
        <TAB>  = 23;
        <AD01> = 24; <AD02> = 25; <AD03> = 26; <AD04> = 27; <AD05> = 28;
        <AD06> = 29; <AD07> = 30; <AD08> = 31; <AD09> = 32; <AD10> = 33;
        <AD11> = 34; <AD12> = 35; <RTRN> = 36;
        <LCTL> = 37;
        <AC01> = 38; <AC02> = 39; <AC03> = 40; <AC04> = 41; <AC05> = 42;
        <AC06> = 43; <AC07> = 44; <AC08> = 45; <AC09> = 46; <AC10> = 47;
        <AC11> = 48; <TLDE> = 49; <LFSH> = 50; <BKSL> = 51;
        <AB01> = 52; <AB02> = 53; <AB03> = 54; <AB04> = 55; <AB05> = 56;
        <AB06> = 57; <AB07> = 58; <AB08> = 59; <AB09> = 60; <AB10> = 61;
        <RTSH> = 62; <LALT> = 64; <SPCE> = 65;
        <UP>   = 111; <LEFT> = 113; <RGHT> = 114; <DOWN> = 116;
        <DELE> = 119; <LWIN> = 133;
    };
    xkb_types "minimal" {
        virtual_modifiers Super;
        type "ONE_LEVEL" {
            modifiers = none;
            level_name[Level1] = "Any";
        };
        type "TWO_LEVEL" {
            modifiers = Shift;
            map[Shift] = Level2;
            level_name[Level1] = "Base";
            level_name[Level2] = "Shift";
        };
    };
    xkb_compatibility "minimal" {
        virtual_modifiers Super;
        interpret Shift_L { action = SetMods(modifiers=Shift); };
        interpret Shift_R { action = SetMods(modifiers=Shift); };
        interpret Control_L { action = SetMods(modifiers=Control); };
        interpret Alt_L { action = SetMods(modifiers=Mod1); };
        interpret Super_L { action = SetMods(modifiers=Mod4); };
    };
    xkb_symbols "minimal" {
        name[Group1] = "English (US)";
        key <ESC>  { [ Escape ] };
        key <AE01> { [ 1, exclam ] };
        key <AE02> { [ 2, at ] };
        key <AE03> { [ 3, numbersign ] };
        key <AE04> { [ 4, dollar ] };
        key <AE05> { [ 5, percent ] };
        key <AE06> { [ 6, asciicircum ] };
        key <AE07> { [ 7, ampersand ] };
        key <AE08> { [ 8, asterisk ] };
        key <AE09> { [ 9, parenleft ] };
        key <AE10> { [ 0, parenright ] };
        key <AE11> { [ minus, underscore ] };
        key <AE12> { [ equal, plus ] };
        key <BKSP> { [ BackSpace ] };
        key <TAB>  { [ Tab ] };
        key <AD01> { [ q, Q ] };
        key <AD02> { [ w, W ] };
        key <AD03> { [ e, E ] };
        key <AD04> { [ r, R ] };
        key <AD05> { [ t, T ] };
        key <AD06> { [ y, Y ] };
        key <AD07> { [ u, U ] };
        key <AD08> { [ i, I ] };
        key <AD09> { [ o, O ] };
        key <AD10> { [ p, P ] };
        key <AD11> { [ bracketleft, braceleft ] };
        key <AD12> { [ bracketright, braceright ] };
        key <RTRN> { [ Return ] };
        key <LCTL> { [ Control_L ] };
        key <AC01> { [ a, A ] };
        key <AC02> { [ s, S ] };
        key <AC03> { [ d, D ] };
        key <AC04> { [ f, F ] };
        key <AC05> { [ g, G ] };
        key <AC06> { [ h, H ] };
        key <AC07> { [ j, J ] };
        key <AC08> { [ k, K ] };
        key <AC09> { [ l, L ] };
        key <AC10> { [ semicolon, colon ] };
        key <AC11> { [ apostrophe, quotedbl ] };
        key <TLDE> { [ grave, asciitilde ] };
        key <LFSH> { [ Shift_L ] };
        key <BKSL> { [ backslash, bar ] };
        key <AB01> { [ z, Z ] };
        key <AB02> { [ x, X ] };
        key <AB03> { [ c, C ] };
        key <AB04> { [ v, V ] };
        key <AB05> { [ b, B ] };
        key <AB06> { [ n, N ] };
        key <AB07> { [ m, M ] };
        key <AB08> { [ comma, less ] };
        key <AB09> { [ period, greater ] };
        key <AB10> { [ slash, question ] };
        key <RTSH> { [ Shift_R ] };
        key <LALT> { [ Alt_L ] };
        key <SPCE> { [ space ] };
        key <UP>   { [ Up ] };
        key <LEFT> { [ Left ] };
        key <RGHT> { [ Right ] };
        key <DOWN> { [ Down ] };
        key <DELE> { [ Delete ] };
        key <LWIN> { [ Super_L ] };
        modifier_map Shift   { <LFSH>, <RTSH> };
        modifier_map Control { <LCTL> };
        modifier_map Mod1    { <LALT> };
        modifier_map Mod4    { <LWIN> };
    };
};
"#;

pub struct VirtualInputEngine {
    epoch: Instant,
    vpointer: Option<ZwlrVirtualPointerV1>,
    vkeyboard: Option<ZwpVirtualKeyboardV1>,
    keymap_uploaded: bool,
    pub left_pressed: bool,
    pub drag_locked: bool,
    saved_hide_on_touch: Option<bool>,
}

impl VirtualInputEngine {
    pub fn new() -> Self {
        Self {
            epoch: Instant::now(),
            vpointer: None,
            vkeyboard: None,
            keymap_uploaded: false,
            left_pressed: false,
            drag_locked: false,
            saved_hide_on_touch: None,
        }
    }

    pub fn now_ms(&self) -> u32 {
        (self.epoch.elapsed().as_millis() & 0xFFFF_FFFF) as u32
    }

    pub fn set_virtual_pointer(&mut self, vp: ZwlrVirtualPointerV1) {
        self.vpointer = Some(vp);
    }

    pub fn set_virtual_keyboard(&mut self, vk: ZwpVirtualKeyboardV1) {
        self.vkeyboard = Some(vk);
        self.keymap_uploaded = false;
        self.ensure_keymap();
    }

    fn ensure_keymap(&mut self) {
        if self.keymap_uploaded {
            return;
        }
        let Some(vk) = &self.vkeyboard else {
            return;
        };
        let mut bytes = MINIMAL_XKB_KEYMAP.as_bytes().to_vec();
        bytes.push(0); // trailing NUL required by WL_KEYBOARD_KEYMAP_FORMAT_XKB_V1

        unsafe {
            let name = b"gesturegear-xkb\0";
            let fd = libc::memfd_create(
                name.as_ptr() as *const libc::c_char,
                libc::MFD_CLOEXEC,
            );
            if fd < 0 {
                return;
            }
            let written = libc::write(fd, bytes.as_ptr() as *const libc::c_void, bytes.len());
            if written == bytes.len() as isize {
                let _ = libc::lseek(fd, 0, libc::SEEK_SET);
                let borrowed = BorrowedFd::borrow_raw(fd);
                vk.keymap(1, borrowed, bytes.len() as u32);
                self.keymap_uploaded = true;
            }
            libc::close(fd);
        }
    }

    /// 相对移动虚拟鼠标（带平滑速度曲线）
    pub fn move_pointer_accel(
        &self,
        dx: f64,
        dy: f64,
        sensitivity: f64,
        acceleration: f64,
    ) {
        let Some(vp) = &self.vpointer else {
            return;
        };
        let dist = (dx * dx + dy * dy).sqrt();
        if dist < 1e-4 {
            return;
        }
        let gain = sensitivity * (1.0 + acceleration * (dist / 5.0).min(3.4));
        let t = self.now_ms();
        vp.motion(t, dx * gain, dy * gain);
        vp.frame();
    }

    /// 轻推 0 位移帧以唤醒光标显示
    pub fn nudge_cursor(&self) {
        if let Some(vp) = &self.vpointer {
            let t = self.now_ms();
            vp.motion(t, 0.0, 0.0);
            vp.frame();
        }
    }

    pub fn set_left_button(&mut self, pressed: bool) {
        if self.left_pressed == pressed {
            return;
        }
        let Some(vp) = &self.vpointer else {
            return;
        };
        let t = self.now_ms();
        let state = if pressed {
            wl_pointer::ButtonState::Pressed
        } else {
            wl_pointer::ButtonState::Released
        };
        vp.button(t, BTN_LEFT, state);
        vp.frame();
        self.left_pressed = pressed;
        if !pressed {
            self.drag_locked = false;
        }
    }

    pub fn toggle_drag_lock(&mut self) -> bool {
        if self.drag_locked {
            self.drag_locked = false;
            self.set_left_button(false);
            false
        } else {
            self.set_left_button(true);
            self.drag_locked = true;
            true
        }
    }

    pub fn click_button(&mut self, button: u32) {
        if button == BTN_LEFT && self.drag_locked {
            // 如果当前处于拖选锁定，单击左键解除锁定并完成框选
            self.drag_locked = false;
            self.set_left_button(false);
            return;
        }
        let Some(vp) = &self.vpointer else {
            return;
        };
        let t = self.now_ms();
        vp.button(t, button, wl_pointer::ButtonState::Pressed);
        vp.frame();
        vp.button(t.wrapping_add(8), button, wl_pointer::ButtonState::Released);
        vp.frame();
        if button == BTN_LEFT {
            self.left_pressed = false;
        }
    }

    /// 连续像素级平滑滚动（支持纵向与横向）
    pub fn scroll(&self, dx: f64, dy: f64) {
        let Some(vp) = &self.vpointer else {
            return;
        };
        let t = self.now_ms();
        vp.axis_source(wl_pointer::AxisSource::Finger);
        if dy.abs() > 0.05 {
            vp.axis(t, wl_pointer::Axis::VerticalScroll, dy);
        }
        if dx.abs() > 0.05 {
            vp.axis(t, wl_pointer::Axis::HorizontalScroll, dx);
        }
        vp.frame();
    }

    pub fn scroll_stop(&self) {
        let Some(vp) = &self.vpointer else {
            return;
        };
        let t = self.now_ms();
        vp.axis_source(wl_pointer::AxisSource::Finger);
        vp.axis_stop(t, wl_pointer::Axis::VerticalScroll);
        vp.axis_stop(t, wl_pointer::Axis::HorizontalScroll);
        vp.frame();
    }

    pub fn release_all_buttons(&mut self) {
        if self.left_pressed {
            self.drag_locked = false;
            self.set_left_button(false);
        }
    }

    /// 发送组合快捷键（如 MOD_CTRL + KEY_C）
    pub fn send_key_chord(&mut self, conn: &Connection, mods: u32, keycode: u32) {
        self.ensure_keymap();
        let Some(vk) = &self.vkeyboard else {
            return;
        };
        let t = self.now_ms();

        if (mods & MOD_CTRL) != 0 {
            vk.key(t, KEY_LEFTCTRL, 1);
        }
        if (mods & MOD_SHIFT) != 0 {
            vk.key(t, KEY_LEFTSHIFT, 1);
        }
        if (mods & MOD_ALT) != 0 {
            vk.key(t, KEY_LEFTALT, 1);
        }
        if (mods & MOD_SUPER) != 0 {
            vk.key(t, KEY_LEFTMETA, 1);
        }
        if mods != 0 {
            vk.modifiers(mods, 0, 0, 0);
        }

        vk.key(t.wrapping_add(2), keycode, 1);
        let _ = conn.flush();
        std::thread::sleep(Duration::from_millis(10));

        let t2 = self.now_ms();
        vk.key(t2, keycode, 0);

        if (mods & MOD_SUPER) != 0 {
            vk.key(t2, KEY_LEFTMETA, 0);
        }
        if (mods & MOD_ALT) != 0 {
            vk.key(t2, KEY_LEFTALT, 0);
        }
        if (mods & MOD_SHIFT) != 0 {
            vk.key(t2, KEY_LEFTSHIFT, 0);
        }
        if (mods & MOD_CTRL) != 0 {
            vk.key(t2, KEY_LEFTCTRL, 0);
        }
        if mods != 0 {
            vk.modifiers(0, 0, 0, 0);
        }
        let _ = conn.flush();
    }

    /// 进入鼠标形态时：关闭 Hyprland 的触屏自动隐藏鼠标光标，保证手指操作虚拟触控板时光标常亮不闪烁
    pub fn on_enter_mouse_mode(&mut self) {
        if self.saved_hide_on_touch.is_none() {
            self.saved_hide_on_touch = hypr_get_bool_option("cursor:hide_on_touch");
        }
        hypr_set_hide_on_touch(false);
        self.nudge_cursor();
    }

    /// 退出鼠标形态时：安全释放按键并恢复 Hyprland 原有的 cursor:hide_on_touch 配置
    pub fn on_leave_mouse_mode(&mut self) {
        self.release_all_buttons();
        if let Some(orig) = self.saved_hide_on_touch.take() {
            hypr_set_hide_on_touch(orig);
        }
    }
}

fn hypr_set_hide_on_touch(val: bool) {
    let bool_str = if val { "true" } else { "false" };
    // Hyprland 0.57+ 使用 Lua eval hl.config(...)；旧版本回退到 keyword
    let lua_cmd = format!(
        "eval hl.config({{ cursor = {{ hide_on_touch = {} }} }})",
        bool_str
    );
    let ok = hypr_request(&lua_cmd)
        .map(|r| r.trim() == "ok")
        .unwrap_or(false);
    if !ok {
        let _ = hypr_request(&format!("keyword cursor:hide_on_touch {}", bool_str));
    }
}

/// 为 gesturegear 图层禁用 Hyprland 默认的 layers 缓动动画（否则 set_margin 拖动会有 ~380ms 橡皮筋拖影延迟）
pub fn hypr_ensure_noanim_layer_rule() {
    let lua_rule = r#"eval hl.layer_rule({ name = "gesturegear-noanim", match = { namespace = "^gesturegear-.*$" }, no_anim = true })"#;
    let ok = hypr_request(lua_rule)
        .map(|r| r.trim() == "ok")
        .unwrap_or(false);
    if !ok {
        let _ = hypr_request("keyword layerrule noanim, ^(gesturegear-.*)$");
    }
}

impl Drop for VirtualInputEngine {
    fn drop(&mut self) {
        self.on_leave_mouse_mode();
    }
}

fn hypr_socket_path() -> Option<String> {
    let sig = env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?;
    if let Ok(runtime_dir) = env::var("XDG_RUNTIME_DIR") {
        let p = format!("{}/hypr/{}/.socket.sock", runtime_dir, sig);
        if std::path::Path::new(&p).exists() {
            return Some(p);
        }
    }
    let fallback = format!("/tmp/hypr/{}/.socket.sock", sig);
    if std::path::Path::new(&fallback).exists() {
        return Some(fallback);
    }
    None
}

pub fn hypr_request(cmd: &str) -> Option<String> {
    let sock_path = hypr_socket_path()?;
    let mut stream = UnixStream::connect(sock_path).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(80)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(80)));
    stream.write_all(cmd.as_bytes()).ok()?;
    let mut resp = String::new();
    stream.read_to_string(&mut resp).ok()?;
    Some(resp)
}

fn hypr_get_bool_option(opt: &str) -> Option<bool> {
    let resp = hypr_request(&format!("getoption {}", opt))?;
    for line in resp.lines() {
        let l = line.trim();
        if let Some(v) = l.strip_prefix("int:") {
            return Some(v.trim() != "0");
        }
        if let Some(v) = l.strip_prefix("bool:") {
            return Some(v.trim() == "true" || v.trim() == "1");
        }
    }
    None
}

/// 检测当前焦点窗口是否为终端模拟器（终端内使用 Ctrl+Shift+C / Ctrl+Shift+V，避免误发 SIGINT ^C）
pub fn active_window_is_terminal() -> bool {
    let Some(resp) = hypr_request("activewindow") else {
        return false;
    };
    for line in resp.lines() {
        let l = line.trim();
        if let Some(cls) = l.strip_prefix("class:").or_else(|| l.strip_prefix("initialClass:")) {
            let c = cls.trim().to_ascii_lowercase();
            let terminals = [
                "ghostty",
                "com.mitchellh.ghostty",
                "foot",
                "footclient",
                "alacritty",
                "kitty",
                "wezterm",
                "org.wezfurlong.wezterm",
                "konsole",
                "gnome-terminal",
                "xfce4-terminal",
                "xterm",
                "tilix",
                "rio",
            ];
            if terminals.iter().any(|t| c == *t || c.ends_with(&format!(".{}", t))) {
                return true;
            }
        }
    }
    false
}
