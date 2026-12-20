use std::env;
use std::io::{Read, Write};
use std::os::fd::BorrowedFd;
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

use wayland_client::protocol::wl_pointer;
use wayland_client::Connection;
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1;
use wayland_protocols_wlr::virtual_pointer::v1::client::zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1;

// Linux input-event-codes.h (完整 87 键 TKL 键码表)
pub const BTN_LEFT: u32 = 0x110;
pub const BTN_RIGHT: u32 = 0x111;
pub const BTN_MIDDLE: u32 = 0x112;

pub const KEY_ESC: u32 = 1;
pub const KEY_1: u32 = 2;
pub const KEY_2: u32 = 3;
pub const KEY_3: u32 = 4;
pub const KEY_4: u32 = 5;
pub const KEY_5: u32 = 6;
pub const KEY_6: u32 = 7;
pub const KEY_7: u32 = 8;
pub const KEY_8: u32 = 9;
pub const KEY_9: u32 = 10;
pub const KEY_0: u32 = 11;
pub const KEY_MINUS: u32 = 12;
pub const KEY_EQUAL: u32 = 13;
pub const KEY_BACKSPACE: u32 = 14;
pub const KEY_TAB: u32 = 15;
pub const KEY_Q: u32 = 16;
pub const KEY_W: u32 = 17;
pub const KEY_E: u32 = 18;
pub const KEY_R: u32 = 19;
pub const KEY_T: u32 = 20;
pub const KEY_Y: u32 = 21;
pub const KEY_U: u32 = 22;
pub const KEY_I: u32 = 23;
pub const KEY_O: u32 = 24;
pub const KEY_P: u32 = 25;
pub const KEY_LEFTBRACE: u32 = 26;
pub const KEY_RIGHTBRACE: u32 = 27;
pub const KEY_ENTER: u32 = 28;
pub const KEY_LEFTCTRL: u32 = 29;
pub const KEY_A: u32 = 30;
pub const KEY_S: u32 = 31;
pub const KEY_D: u32 = 32;
pub const KEY_F: u32 = 33;
pub const KEY_G: u32 = 34;
pub const KEY_H: u32 = 35;
pub const KEY_J: u32 = 36;
pub const KEY_K: u32 = 37;
pub const KEY_L: u32 = 38;
pub const KEY_SEMICOLON: u32 = 39;
pub const KEY_APOSTROPHE: u32 = 40;
pub const KEY_GRAVE: u32 = 41;
pub const KEY_LEFTSHIFT: u32 = 42;
pub const KEY_BACKSLASH: u32 = 43;
pub const KEY_Z: u32 = 44;
pub const KEY_X: u32 = 45;
pub const KEY_C: u32 = 46;
pub const KEY_V: u32 = 47;
pub const KEY_B: u32 = 48;
pub const KEY_N: u32 = 49;
pub const KEY_M: u32 = 50;
pub const KEY_COMMA: u32 = 51;
pub const KEY_DOT: u32 = 52;
pub const KEY_SLASH: u32 = 53;
pub const KEY_RIGHTSHIFT: u32 = 54;
pub const KEY_LEFTALT: u32 = 56;
pub const KEY_SPACE: u32 = 57;
pub const KEY_CAPSLOCK: u32 = 58;
pub const KEY_F1: u32 = 59;
pub const KEY_F2: u32 = 60;
pub const KEY_F3: u32 = 61;
pub const KEY_F4: u32 = 62;
pub const KEY_F5: u32 = 63;
pub const KEY_F6: u32 = 64;
pub const KEY_F7: u32 = 65;
pub const KEY_F8: u32 = 66;
pub const KEY_F9: u32 = 67;
pub const KEY_F10: u32 = 68;
pub const KEY_SCROLLLOCK: u32 = 70;
pub const KEY_F11: u32 = 87;
pub const KEY_F12: u32 = 88;
pub const KEY_RIGHTCTRL: u32 = 97;
pub const KEY_SYSRQ: u32 = 99;
pub const KEY_RIGHTALT: u32 = 100;
pub const KEY_HOME: u32 = 102;
pub const KEY_UP: u32 = 103;
pub const KEY_PAGEUP: u32 = 104;
pub const KEY_LEFT: u32 = 105;
pub const KEY_RIGHT: u32 = 106;
pub const KEY_END: u32 = 107;
pub const KEY_DOWN: u32 = 108;
pub const KEY_PAGEDOWN: u32 = 109;
pub const KEY_INSERT: u32 = 110;
pub const KEY_DELETE: u32 = 111;
pub const KEY_PAUSE: u32 = 119;
pub const KEY_LEFTMETA: u32 = 125;
pub const KEY_RIGHTMETA: u32 = 126;
pub const KEY_COMPOSE: u32 = 127;

// XKB real modifier bitmasks
pub const MOD_SHIFT: u32 = 1 << 0;
pub const MOD_CAPS: u32 = 1 << 1;
pub const MOD_CTRL: u32 = 1 << 2;
pub const MOD_ALT: u32 = 1 << 3;
pub const MOD_SUPER: u32 = 1 << 6;

pub const FULL_87_XKB_KEYMAP: &str = r#"xkb_keymap {
    xkb_keycodes "tkl87" {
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
        <RTSH> = 62; <LALT> = 64; <SPCE> = 65; <CAPS> = 66;
        <FK01> = 67; <FK02> = 68; <FK03> = 69; <FK04> = 70; <FK05> = 71;
        <FK06> = 72; <FK07> = 73; <FK08> = 74; <FK09> = 75; <FK10> = 76;
        <SCLK> = 78;
        <FK11> = 95; <FK12> = 96;
        <RCTL> = 105; <PRSC> = 107; <RALT> = 108;
        <HOME> = 110; <UP>   = 111; <PGUP> = 112; <LEFT> = 113;
        <RGHT> = 114; <END>  = 115; <DOWN> = 116; <PGDN> = 117;
        <INS>  = 118; <DELE> = 119; <PAUS> = 127;
        <LWIN> = 133; <RWIN> = 134; <COMP> = 135;
    };
    xkb_types "tkl87" {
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
        type "ALPHABETIC" {
            modifiers = Shift + Lock;
            map[Shift] = Level2;
            map[Lock] = Level2;
            level_name[Level1] = "Base";
            level_name[Level2] = "Caps";
        };
    };
    xkb_compatibility "tkl87" {
        virtual_modifiers Super;
        interpret Shift_L { action = SetMods(modifiers=Shift); };
        interpret Shift_R { action = SetMods(modifiers=Shift); };
        interpret Control_L { action = SetMods(modifiers=Control); };
        interpret Control_R { action = SetMods(modifiers=Control); };
        interpret Alt_L { action = SetMods(modifiers=Mod1); };
        interpret Alt_R { action = SetMods(modifiers=Mod1); };
        interpret Super_L { action = SetMods(modifiers=Mod4); };
        interpret Super_R { action = SetMods(modifiers=Mod4); };
        interpret Caps_Lock { action = LockMods(modifiers=Lock); };
    };
    xkb_symbols "tkl87" {
        name[Group1] = "English (US)";
        key <ESC>  { [ Escape ] };
        key <FK01> { [ F1 ] };
        key <FK02> { [ F2 ] };
        key <FK03> { [ F3 ] };
        key <FK04> { [ F4 ] };
        key <FK05> { [ F5 ] };
        key <FK06> { [ F6 ] };
        key <FK07> { [ F7 ] };
        key <FK08> { [ F8 ] };
        key <FK09> { [ F9 ] };
        key <FK10> { [ F10 ] };
        key <FK11> { [ F11 ] };
        key <FK12> { [ F12 ] };
        key <PRSC> { [ Print ] };
        key <SCLK> { [ Scroll_Lock ] };
        key <PAUS> { [ Pause ] };

        key <TLDE> { [ grave, asciitilde ] };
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

        key <TAB>  { type[Group1] = "TWO_LEVEL", [ Tab, ISO_Left_Tab ] };
        key <AD01> { type[Group1] = "ALPHABETIC", [ q, Q ] };
        key <AD02> { type[Group1] = "ALPHABETIC", [ w, W ] };
        key <AD03> { type[Group1] = "ALPHABETIC", [ e, E ] };
        key <AD04> { type[Group1] = "ALPHABETIC", [ r, R ] };
        key <AD05> { type[Group1] = "ALPHABETIC", [ t, T ] };
        key <AD06> { type[Group1] = "ALPHABETIC", [ y, Y ] };
        key <AD07> { type[Group1] = "ALPHABETIC", [ u, U ] };
        key <AD08> { type[Group1] = "ALPHABETIC", [ i, I ] };
        key <AD09> { type[Group1] = "ALPHABETIC", [ o, O ] };
        key <AD10> { type[Group1] = "ALPHABETIC", [ p, P ] };
        key <AD11> { [ bracketleft, braceleft ] };
        key <AD12> { [ bracketright, braceright ] };
        key <BKSL> { [ backslash, bar ] };

        key <CAPS> { [ Caps_Lock ] };
        key <AC01> { type[Group1] = "ALPHABETIC", [ a, A ] };
        key <AC02> { type[Group1] = "ALPHABETIC", [ s, S ] };
        key <AC03> { type[Group1] = "ALPHABETIC", [ d, D ] };
        key <AC04> { type[Group1] = "ALPHABETIC", [ f, F ] };
        key <AC05> { type[Group1] = "ALPHABETIC", [ g, G ] };
        key <AC06> { type[Group1] = "ALPHABETIC", [ h, H ] };
        key <AC07> { type[Group1] = "ALPHABETIC", [ j, J ] };
        key <AC08> { type[Group1] = "ALPHABETIC", [ k, K ] };
        key <AC09> { type[Group1] = "ALPHABETIC", [ l, L ] };
        key <AC10> { [ semicolon, colon ] };
        key <AC11> { [ apostrophe, quotedbl ] };
        key <RTRN> { [ Return ] };

        key <LFSH> { [ Shift_L ] };
        key <AB01> { type[Group1] = "ALPHABETIC", [ z, Z ] };
        key <AB02> { type[Group1] = "ALPHABETIC", [ x, X ] };
        key <AB03> { type[Group1] = "ALPHABETIC", [ c, C ] };
        key <AB04> { type[Group1] = "ALPHABETIC", [ v, V ] };
        key <AB05> { type[Group1] = "ALPHABETIC", [ b, B ] };
        key <AB06> { type[Group1] = "ALPHABETIC", [ n, N ] };
        key <AB07> { type[Group1] = "ALPHABETIC", [ m, M ] };
        key <AB08> { [ comma, less ] };
        key <AB09> { [ period, greater ] };
        key <AB10> { [ slash, question ] };
        key <RTSH> { [ Shift_R ] };

        key <LCTL> { [ Control_L ] };
        key <LWIN> { [ Super_L ] };
        key <LALT> { [ Alt_L ] };
        key <SPCE> { [ space ] };
        key <RALT> { [ Alt_R ] };
        key <RWIN> { [ Super_R ] };
        key <COMP> { [ Menu ] };
        key <RCTL> { [ Control_R ] };

        key <INS>  { [ Insert ] };
        key <HOME> { [ Home ] };
        key <PGUP> { [ Prior ] };
        key <DELE> { [ Delete ] };
        key <END>  { [ End ] };
        key <PGDN> { [ Next ] };
        key <UP>   { [ Up ] };
        key <LEFT> { [ Left ] };
        key <DOWN> { [ Down ] };
        key <RGHT> { [ Right ] };

        modifier_map Shift   { <LFSH>, <RTSH> };
        modifier_map Lock    { <CAPS> };
        modifier_map Control { <LCTL>, <RCTL> };
        modifier_map Mod1    { <LALT>, <RALT> };
        modifier_map Mod4    { <LWIN>, <RWIN> };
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
    vk_down_keys: Vec<u32>,
    vk_depressed_mods: u32,
    vk_locked_mods: u32,
    /// 当前按住未抬起的长按语音组合键 (mods, keycode)
    held_chord: Option<(u32, u32)>,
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
            vk_down_keys: Vec::new(),
            vk_depressed_mods: 0,
            vk_locked_mods: 0,
            held_chord: None,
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
        let mut bytes = FULL_87_XKB_KEYMAP.as_bytes().to_vec();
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

    /// 同步虚拟键盘修饰键状态（同时更新修饰键物理按下状态与 XKB modifiers）
    pub fn sync_vk_modifiers(&mut self, depressed: u32, locked: u32) {
        self.ensure_keymap();
        let t = self.now_ms();
        let Some(vk) = &self.vkeyboard else {
            return;
        };

        let mod_pairs = [
            (MOD_CTRL, KEY_LEFTCTRL),
            (MOD_SHIFT, KEY_LEFTSHIFT),
            (MOD_ALT, KEY_LEFTALT),
            (MOD_SUPER, KEY_LEFTMETA),
        ];
        for (mask, mod_key) in mod_pairs {
            let want_down = (depressed & mask) != 0;
            let is_down = self.vk_down_keys.contains(&mod_key);
            if want_down && !is_down {
                vk.key(t, mod_key, 1);
                self.vk_down_keys.push(mod_key);
            } else if !want_down && is_down {
                vk.key(t, mod_key, 0);
                self.vk_down_keys.retain(|&k| k != mod_key);
            }
        }

        if depressed != self.vk_depressed_mods || locked != self.vk_locked_mods {
            vk.modifiers(depressed, 0, locked, 0);
            self.vk_depressed_mods = depressed;
            self.vk_locked_mods = locked;
        }
    }

    /// 虚拟键盘普通键按下（非阻塞即时注入）
    pub fn vk_key_down(&mut self, depressed_mods: u32, locked_mods: u32, keycode: u32) {
        self.sync_vk_modifiers(depressed_mods, locked_mods);
        let t = self.now_ms();
        let Some(vk) = &self.vkeyboard else {
            return;
        };
        if !self.vk_down_keys.contains(&keycode) {
            vk.key(t, keycode, 1);
            self.vk_down_keys.push(keycode);
        }
    }

    /// 虚拟键盘长按连发触发（发送一次释放+再次按下）
    pub fn vk_key_repeat(&mut self, keycode: u32) {
        let t = self.now_ms();
        let Some(vk) = &self.vkeyboard else {
            return;
        };
        if self.vk_down_keys.contains(&keycode) {
            vk.key(t, keycode, 0);
            vk.key(t.wrapping_add(1), keycode, 1);
        }
    }

    /// 虚拟键盘普通键抬起，并同步抬起后的修饰键状态
    pub fn vk_key_up(&mut self, after_depressed_mods: u32, locked_mods: u32, keycode: u32) {
        let t = self.now_ms();
        if let Some(vk) = &self.vkeyboard {
            if self.vk_down_keys.contains(&keycode) {
                vk.key(t, keycode, 0);
                self.vk_down_keys.retain(|&k| k != keycode);
            }
        }
        self.sync_vk_modifiers(after_depressed_mods, locked_mods);
    }

    /// 安全释放所有虚拟键盘按下键位与修饰键
    pub fn release_all_vk_keys(&mut self) {
        let t = self.now_ms();
        if let Some(vk) = &self.vkeyboard {
            for &k in self.vk_down_keys.iter().rev() {
                vk.key(t, k, 0);
            }
            if self.vk_depressed_mods != 0 || self.vk_locked_mods != 0 {
                vk.modifiers(0, 0, 0, 0);
            }
        }
        self.vk_down_keys.clear();
        self.vk_depressed_mods = 0;
        self.vk_locked_mods = 0;
        self.held_chord = None;
    }

    pub fn on_leave_keyboard_mode(&mut self) {
        self.release_all_vk_keys();
    }

    /// 按住语音/组合键（触摸按下时调用，抬起时由 hold_chord_up 释放）
    pub fn hold_chord_down(&mut self, conn: &Connection, mods: u32, keycode: u32) {
        self.ensure_keymap();
        if self.held_chord.is_some() {
            self.hold_chord_up(None);
        }
        let saved_locked = self.vk_locked_mods;
        self.release_all_vk_keys();
        let Some(vk) = &self.vkeyboard else {
            return;
        };
        let t = self.now_ms();

        if (mods & MOD_CTRL) != 0 {
            vk.key(t, KEY_LEFTCTRL, 1);
            self.vk_down_keys.push(KEY_LEFTCTRL);
        }
        if (mods & MOD_SHIFT) != 0 {
            vk.key(t, KEY_LEFTSHIFT, 1);
            self.vk_down_keys.push(KEY_LEFTSHIFT);
        }
        if (mods & MOD_ALT) != 0 {
            vk.key(t, KEY_LEFTALT, 1);
            self.vk_down_keys.push(KEY_LEFTALT);
        }
        if (mods & MOD_SUPER) != 0 {
            vk.key(t, KEY_LEFTMETA, 1);
            self.vk_down_keys.push(KEY_LEFTMETA);
        }
        if mods != 0 {
            vk.modifiers(mods, 0, 0, 0);
            self.vk_depressed_mods = mods;
        } else if saved_locked != 0 {
            vk.modifiers(0, 0, saved_locked, 0);
        }

        vk.key(t.wrapping_add(2), keycode, 1);
        self.vk_down_keys.push(keycode);
        self.held_chord = Some((mods, keycode));
        let _ = conn.flush();
    }

    /// 抬起当前按住的语音/组合键（传 None 时仅写入事件，由主循环 flush）
    pub fn hold_chord_up(&mut self, conn: Option<&Connection>) {
        let Some((mods, keycode)) = self.held_chord.take() else {
            return;
        };
        let saved_locked = self.vk_locked_mods;
        let Some(vk) = &self.vkeyboard else {
            return;
        };
        let t = self.now_ms();
        vk.key(t, keycode, 0);
        self.vk_down_keys.retain(|&k| k != keycode);

        if (mods & MOD_CTRL) != 0 {
            vk.key(t, KEY_LEFTCTRL, 0);
            self.vk_down_keys.retain(|&k| k != KEY_LEFTCTRL);
        }
        if (mods & MOD_SHIFT) != 0 {
            vk.key(t, KEY_LEFTSHIFT, 0);
            self.vk_down_keys.retain(|&k| k != KEY_LEFTSHIFT);
        }
        if (mods & MOD_ALT) != 0 {
            vk.key(t, KEY_LEFTALT, 0);
            self.vk_down_keys.retain(|&k| k != KEY_LEFTALT);
        }
        if (mods & MOD_SUPER) != 0 {
            vk.key(t, KEY_LEFTMETA, 0);
            self.vk_down_keys.retain(|&k| k != KEY_LEFTMETA);
        }
        if mods != 0 || saved_locked != 0 {
            vk.modifiers(0, 0, saved_locked, 0);
        }
        self.vk_depressed_mods = 0;
        if let Some(c) = conn {
            let _ = c.flush();
        }
    }

    /// 发送组合快捷键（如 MOD_CTRL + KEY_C）
    pub fn send_key_chord(&mut self, conn: &Connection, mods: u32, keycode: u32) {
        self.ensure_keymap();
        let saved_locked = self.vk_locked_mods;
        self.release_all_vk_keys();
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
        if mods != 0 || saved_locked != 0 {
            vk.modifiers(0, 0, saved_locked, 0);
            self.vk_locked_mods = saved_locked;
        }
        let _ = conn.flush();
    }

    /// 直接通过 Wayland 虚拟键盘快速注入纯 ASCII 字符串（无需占用剪贴板，原生触发 TUI 的 `/` 与 `@` 自动补全）
    pub fn type_ascii_sequence(&mut self, conn: &Connection, text: &str) -> bool {
        let mut seq = Vec::with_capacity(text.len());
        for ch in text.chars() {
            if let Some(pair) = ascii_char_to_vk(ch) {
                seq.push(pair);
            } else {
                return false;
            }
        }

        self.ensure_keymap();
        let saved_locked = self.vk_locked_mods;
        self.release_all_vk_keys();
        let Some(vk) = &self.vkeyboard else {
            return false;
        };

        let mut cur_shift = false;
        let mut t = self.now_ms();
        for (need_shift, keycode) in seq {
            if need_shift != cur_shift {
                if need_shift {
                    vk.key(t, KEY_LEFTSHIFT, 1);
                    vk.modifiers(MOD_SHIFT, 0, 0, 0);
                } else {
                    vk.key(t, KEY_LEFTSHIFT, 0);
                    vk.modifiers(0, 0, 0, 0);
                }
                cur_shift = need_shift;
                t = t.wrapping_add(1);
            }
            vk.key(t, keycode, 1);
            t = t.wrapping_add(1);
            vk.key(t, keycode, 0);
            t = t.wrapping_add(2);
        }

        if cur_shift {
            vk.key(t, KEY_LEFTSHIFT, 0);
        }
        if cur_shift || saved_locked != 0 {
            vk.modifiers(0, 0, saved_locked, 0);
            self.vk_locked_mods = saved_locked;
        }
        let _ = conn.flush();
        true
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
        self.release_all_vk_keys();
        self.on_leave_mouse_mode();
    }
}

pub fn ascii_char_to_vk(ch: char) -> Option<(bool, u32)> {
    let pair = match ch {
        ' ' => (false, KEY_SPACE),
        '\n' => (false, KEY_ENTER),
        '\t' => (false, KEY_TAB),
        'a' => (false, KEY_A),
        'b' => (false, KEY_B),
        'c' => (false, KEY_C),
        'd' => (false, KEY_D),
        'e' => (false, KEY_E),
        'f' => (false, KEY_F),
        'g' => (false, KEY_G),
        'h' => (false, KEY_H),
        'i' => (false, KEY_I),
        'j' => (false, KEY_J),
        'k' => (false, KEY_K),
        'l' => (false, KEY_L),
        'm' => (false, KEY_M),
        'n' => (false, KEY_N),
        'o' => (false, KEY_O),
        'p' => (false, KEY_P),
        'q' => (false, KEY_Q),
        'r' => (false, KEY_R),
        's' => (false, KEY_S),
        't' => (false, KEY_T),
        'u' => (false, KEY_U),
        'v' => (false, KEY_V),
        'w' => (false, KEY_W),
        'x' => (false, KEY_X),
        'y' => (false, KEY_Y),
        'z' => (false, KEY_Z),
        'A'..='Z' => {
            let (_, kc) = ascii_char_to_vk(ch.to_ascii_lowercase())?;
            (true, kc)
        }
        '1' => (false, KEY_1),
        '!' => (true, KEY_1),
        '2' => (false, KEY_2),
        '@' => (true, KEY_2),
        '3' => (false, KEY_3),
        '#' => (true, KEY_3),
        '4' => (false, KEY_4),
        '$' => (true, KEY_4),
        '5' => (false, KEY_5),
        '%' => (true, KEY_5),
        '6' => (false, KEY_6),
        '^' => (true, KEY_6),
        '7' => (false, KEY_7),
        '&' => (true, KEY_7),
        '8' => (false, KEY_8),
        '*' => (true, KEY_8),
        '9' => (false, KEY_9),
        '(' => (true, KEY_9),
        '0' => (false, KEY_0),
        ')' => (true, KEY_0),
        '-' => (false, KEY_MINUS),
        '_' => (true, KEY_MINUS),
        '=' => (false, KEY_EQUAL),
        '+' => (true, KEY_EQUAL),
        '`' => (false, KEY_GRAVE),
        '~' => (true, KEY_GRAVE),
        '[' => (false, KEY_LEFTBRACE),
        '{' => (true, KEY_LEFTBRACE),
        ']' => (false, KEY_RIGHTBRACE),
        '}' => (true, KEY_RIGHTBRACE),
        '\\' => (false, KEY_BACKSLASH),
        '|' => (true, KEY_BACKSLASH),
        ';' => (false, KEY_SEMICOLON),
        ':' => (true, KEY_SEMICOLON),
        '\'' => (false, KEY_APOSTROPHE),
        '"' => (true, KEY_APOSTROPHE),
        ',' => (false, KEY_COMMA),
        '<' => (true, KEY_COMMA),
        '.' => (false, KEY_DOT),
        '>' => (true, KEY_DOT),
        '/' => (false, KEY_SLASH),
        '?' => (true, KEY_SLASH),
        _ => return None,
    };
    Some(pair)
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
