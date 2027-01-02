use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
use std::env;
#[cfg(target_os = "linux")]
use std::io::{Read, Write};
#[cfg(target_os = "linux")]
use std::os::fd::BorrowedFd;
#[cfg(target_os = "linux")]
use std::os::unix::net::UnixStream;

#[cfg(target_os = "linux")]
use wayland_client::protocol::wl_pointer;
#[cfg(target_os = "linux")]
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1;
#[cfg(target_os = "linux")]
use wayland_protocols_wlr::virtual_pointer::v1::client::zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1;

#[cfg(target_os = "linux")]
pub type PlatformConn = wayland_client::Connection;
#[cfg(target_os = "macos")]
pub use crate::macos::PlatformConn;

// Linux input-event-codes.h (跨平台统一内部键码表，覆盖完整 87 键 TKL + macOS Fn)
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
pub const KEY_FN: u32 = 0x1d0;

/// Mac 键盘系统功能层也沿用 evdev 键码，便于复用按下、连发和释放逻辑。
#[cfg(target_os = "macos")]
pub mod mac_keys {
    pub const KEY_MUTE: u32 = 113;
    pub const KEY_VOLUMEDOWN: u32 = 114;
    pub const KEY_VOLUMEUP: u32 = 115;
    pub const KEY_SCALE: u32 = 120; // Exposé / Mission Control
    pub const KEY_NEXTSONG: u32 = 163;
    pub const KEY_PLAYPAUSE: u32 = 164;
    pub const KEY_PREVIOUSSONG: u32 = 165;
    pub const KEY_SEARCH: u32 = 217;
    pub const KEY_BRIGHTNESSDOWN: u32 = 224;
    pub const KEY_BRIGHTNESSUP: u32 = 225;
    pub const KEY_DICTATE: u32 = 0x24a;
    pub const KEY_DO_NOT_DISTURB: u32 = 0x24f;
}

#[cfg(target_os = "macos")]
use mac_keys::*;

// XKB / 内部统一修饰键掩码
pub const MOD_SHIFT: u32 = 1 << 0;
pub const MOD_CAPS: u32 = 1 << 1;
pub const MOD_CTRL: u32 = 1 << 2;
pub const MOD_ALT: u32 = 1 << 3;
pub const MOD_SUPER: u32 = 1 << 6;

/// 87 键的物理修饰键。只在 XKB 和快捷键需要通用掩码时合并左右两侧。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModKey {
    LeftCtrl,
    RightCtrl,
    LeftShift,
    RightShift,
    LeftAlt,
    RightAlt,
    LeftSuper,
    RightSuper,
    #[cfg(target_os = "macos")]
    Fn,
}

impl ModKey {
    pub const ALL: &'static [Self] = &[
        Self::LeftCtrl,
        Self::RightCtrl,
        Self::LeftShift,
        Self::RightShift,
        Self::LeftAlt,
        Self::RightAlt,
        Self::LeftSuper,
        Self::RightSuper,
        #[cfg(target_os = "macos")]
        Self::Fn,
    ];

    pub const fn keycode(self) -> u32 {
        match self {
            Self::LeftCtrl => KEY_LEFTCTRL,
            Self::RightCtrl => KEY_RIGHTCTRL,
            Self::LeftShift => KEY_LEFTSHIFT,
            Self::RightShift => KEY_RIGHTSHIFT,
            Self::LeftAlt => KEY_LEFTALT,
            Self::RightAlt => KEY_RIGHTALT,
            Self::LeftSuper => KEY_LEFTMETA,
            Self::RightSuper => KEY_RIGHTMETA,
            #[cfg(target_os = "macos")]
            Self::Fn => KEY_FN,
        }
    }

    fn mask(self) -> u32 {
        match self {
            Self::LeftCtrl | Self::RightCtrl => MOD_CTRL,
            Self::LeftShift | Self::RightShift => MOD_SHIFT,
            Self::LeftAlt | Self::RightAlt => MOD_ALT,
            Self::LeftSuper | Self::RightSuper => MOD_SUPER,
            #[cfg(target_os = "macos")]
            Self::Fn => 0,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct VkModifiers {
    pub active: [bool; ModKey::ALL.len()],
    pub locked: u32,
}

impl VkModifiers {
    fn key_states(&self) -> impl Iterator<Item = (u32, bool)> + '_ {
        ModKey::ALL
            .iter()
            .map(|&key| (key.keycode(), self.active[key as usize]))
    }

    pub fn depressed_mask(&self) -> u32 {
        ModKey::ALL.iter().fold(0, |mask, &key| {
            if self.active[key as usize] {
                mask | key.mask()
            } else {
                mask
            }
        })
    }
}

#[allow(dead_code)]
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

/// 根据触控板原始位移与灵敏度/加速度参数计算单步指针加速位移
pub fn compute_pointer_accel_delta(
    dx: f64,
    dy: f64,
    sensitivity: f64,
    acceleration: f64,
) -> Option<(f64, f64)> {
    let dist = (dx * dx + dy * dy).sqrt();
    if dist < 1e-4 {
        return None;
    }
    let gain = sensitivity * (1.0 + acceleration * (dist / 5.0).min(3.4));
    Some((dx * gain, dy * gain))
}

/// 解析 Hyprland `cursorpos` IPC 返回的 `"x, y"` 逻辑坐标
#[allow(dead_code)]
pub fn parse_hypr_cursorpos(raw: &str) -> Option<(f64, f64)> {
    let line = raw.lines().find(|l| !l.trim().is_empty())?.trim();
    let (xs, ys) = line.split_once(',')?;
    let x = xs.trim().parse::<f64>().ok()?;
    let y = ys.trim().parse::<f64>().ok()?;
    if x.is_finite() && y.is_finite() {
        Some((x, y))
    } else {
        None
    }
}

// ============================================================================
// Linux (Wayland / Hyprland) 实现
// ============================================================================
#[cfg(target_os = "linux")]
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
    #[cfg(test)]
    #[allow(dead_code)]
    pub test_committed_texts: Vec<String>,
    #[cfg(test)]
    #[allow(dead_code)]
    pub test_injected_texts: Vec<(String, bool)>,
    #[cfg(test)]
    #[allow(dead_code)]
    pub test_key_chords: Vec<(u32, u32)>,
}

#[cfg(target_os = "linux")]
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
            #[cfg(test)]
            test_committed_texts: Vec::new(),
            #[cfg(test)]
            test_injected_texts: Vec::new(),
            #[cfg(test)]
            test_key_chords: Vec::new(),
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
        &mut self,
        dx: f64,
        dy: f64,
        sensitivity: f64,
        acceleration: f64,
        _direct_touch: bool,
    ) {
        let Some(vp) = &self.vpointer else {
            return;
        };
        let Some((mdx, mdy)) = compute_pointer_accel_delta(dx, dy, sensitivity, acceleration)
        else {
            return;
        };
        let t = self.now_ms();
        vp.motion(t, mdx, mdy);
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
    pub fn scroll(&mut self, dx: f64, dy: f64) {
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

    pub fn scroll_stop(&mut self) {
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

    pub fn sync_vk_modifiers(&mut self, mods: VkModifiers) {
        self.ensure_keymap();
        let t = self.now_ms();
        let Some(vk) = &self.vkeyboard else {
            return;
        };

        for (mod_key, want_down) in mods.key_states() {
            let is_down = self.vk_down_keys.contains(&mod_key);
            if want_down && !is_down {
                vk.key(t, mod_key, 1);
                self.vk_down_keys.push(mod_key);
            } else if !want_down && is_down {
                vk.key(t, mod_key, 0);
                self.vk_down_keys.retain(|&k| k != mod_key);
            }
        }

        let depressed = mods.depressed_mask();
        let locked = mods.locked;
        if depressed != self.vk_depressed_mods || locked != self.vk_locked_mods {
            vk.modifiers(depressed, 0, locked, 0);
            self.vk_depressed_mods = depressed;
            self.vk_locked_mods = locked;
        }
    }

    pub fn vk_key_down(&mut self, mods: VkModifiers, keycode: u32) {
        self.sync_vk_modifiers(mods);
        let t = self.now_ms();
        let Some(vk) = &self.vkeyboard else {
            return;
        };
        if !self.vk_down_keys.contains(&keycode) {
            vk.key(t, keycode, 1);
            self.vk_down_keys.push(keycode);
        }
    }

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

    pub fn vk_key_up(&mut self, after: VkModifiers, keycode: u32) {
        let t = self.now_ms();
        if let Some(vk) = &self.vkeyboard {
            if self.vk_down_keys.contains(&keycode) {
                vk.key(t, keycode, 0);
                self.vk_down_keys.retain(|&k| k != keycode);
            }
        }
        self.sync_vk_modifiers(after);
    }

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

    #[allow(dead_code)]
    pub fn is_holding_chord(&self) -> bool {
        self.held_chord.is_some()
    }

    pub fn hold_chord_down(&mut self, conn: &PlatformConn, mods: u32, keycode: u32) {
        self.ensure_keymap();
        if self.held_chord.is_some() {
            self.hold_chord_up(None);
        }
        let saved_locked = self.vk_locked_mods;
        self.release_all_vk_keys();
        let Some(vk) = &self.vkeyboard else {
            #[cfg(test)]
            {
                self.held_chord = Some((mods, keycode));
            }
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

    pub fn hold_chord_up(&mut self, conn: Option<&PlatformConn>) {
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

    pub fn send_key_chord(&mut self, conn: &PlatformConn, mods: u32, keycode: u32) {
        #[cfg(test)]
        self.test_key_chords.push((mods, keycode));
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

    #[allow(dead_code)]
    pub fn type_ascii_sequence(&mut self, conn: &PlatformConn, text: &str) -> bool {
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

    /// Wayland 零剪贴板 Unicode Keysym 动态注入（借鉴 `wtype`，直接上传临时 `Uxxxx` XKB Keymap 敲击）
    #[allow(dead_code)]
    pub fn type_unicode_via_xkb(&mut self, conn: &PlatformConn, text: &str) -> bool {
        if text.is_empty() {
            return true;
        }
        let saved_locked = self.vk_locked_mods;
        self.release_all_vk_keys();
        let Some(vk) = &self.vkeyboard else {
            return false;
        };

        let chars: Vec<char> = text
            .chars()
            .filter(|&c| c != '\0' && (c as u32) >= 0x20)
            .collect();
        if chars.is_empty() {
            return true;
        }

        // 每批最多映射 64 个唯一码点（使用高端闲置 XKB keycode 191..=254，对应 evdev 183..=246，
        // 避开 evdev 1 = ESC 及常规字母/控制键码，防止输入法按底层硬件键码误触发）
        const BASE_XKB_KC: usize = 191;
        const BASE_EVDEV_KC: u32 = (BASE_XKB_KC - 8) as u32;
        for chunk in chars.chunks(64) {
            let mut uniq: Vec<char> = Vec::with_capacity(chunk.len());
            let mut seq_evdev: Vec<u32> = Vec::with_capacity(chunk.len());
            for &ch in chunk {
                let pos = if let Some(idx) = uniq.iter().position(|&u| u == ch) {
                    idx
                } else {
                    let idx = uniq.len();
                    uniq.push(ch);
                    idx
                };
                seq_evdev.push(BASE_EVDEV_KC + (pos as u32));
            }

            let mut keycodes_sec = String::from(
                "xkb_keymap {\n  xkb_keycodes \"ggt9\" {\n    minimum = 8;\n    maximum = 255;\n",
            );
            let mut symbols_sec = String::from(
                "  xkb_types \"ggt9\" {\n    type \"ONE_LEVEL\" { modifiers = none; level_name[Level1] = \"Any\"; };\n  };\n  xkb_compatibility \"ggt9\" { interpret Any + AnyOf(all) { action = NoAction(); }; };\n  xkb_symbols \"ggt9\" {\n",
            );
            for (idx, &ch) in uniq.iter().enumerate() {
                let xkb_kc = BASE_XKB_KC + idx;
                keycodes_sec.push_str(&format!("    <K{:02}> = {};\n", idx, xkb_kc));
                let sym = if ch == ' ' {
                    "space".to_string()
                } else {
                    format!("U{:04X}", ch as u32)
                };
                symbols_sec.push_str(&format!(
                    "    key <K{:02}> {{ type[Group1] = \"ONE_LEVEL\", [ {} ] }};\n",
                    idx, sym
                ));
            }
            keycodes_sec.push_str("  };\n");
            symbols_sec.push_str("  };\n};\n");

            let mut km_bytes = Vec::with_capacity(keycodes_sec.len() + symbols_sec.len() + 2);
            km_bytes.extend_from_slice(keycodes_sec.as_bytes());
            km_bytes.extend_from_slice(symbols_sec.as_bytes());
            km_bytes.push(0);

            let uploaded = unsafe {
                let name = b"gesturegear-t9-xkb\0";
                let fd = libc::memfd_create(
                    name.as_ptr() as *const libc::c_char,
                    libc::MFD_CLOEXEC,
                );
                if fd < 0 {
                    false
                } else {
                    let written =
                        libc::write(fd, km_bytes.as_ptr() as *const libc::c_void, km_bytes.len());
                    let ok = if written == km_bytes.len() as isize {
                        let _ = libc::lseek(fd, 0, libc::SEEK_SET);
                        let borrowed = BorrowedFd::borrow_raw(fd);
                        vk.keymap(1, borrowed, km_bytes.len() as u32);
                        true
                    } else {
                        false
                    };
                    libc::close(fd);
                    ok
                }
            };
            if !uploaded {
                self.keymap_uploaded = false;
                return false;
            }

            vk.modifiers(0, 0, 0, 0);
            let mut t = self.now_ms();
            for ev_kc in seq_evdev {
                vk.key(t, ev_kc, 1);
                t = t.wrapping_add(1);
                vk.key(t, ev_kc, 0);
                t = t.wrapping_add(2);
            }
            let _ = conn.flush();
            std::thread::sleep(Duration::from_millis(8));
        }

        // 标记需要重新上传标准 87 键 Keymap，供后续普通快捷键或虚拟键盘使用
        self.keymap_uploaded = false;
        self.vk_locked_mods = saved_locked;
        true
    }

    pub fn on_enter_mouse_mode(&mut self) {
        if self.saved_hide_on_touch.is_none() {
            self.saved_hide_on_touch = hypr_get_bool_option("cursor:hide_on_touch");
        }
        hypr_set_hide_on_touch(false);
        self.nudge_cursor();
    }

    pub fn on_leave_mouse_mode(&mut self) {
        self.release_all_buttons();
        if let Some(orig) = self.saved_hide_on_touch.take() {
            hypr_set_hide_on_touch(orig);
        }
    }
}

#[cfg(target_os = "linux")]
impl Drop for VirtualInputEngine {
    fn drop(&mut self) {
        self.release_all_vk_keys();
        self.on_leave_mouse_mode();
    }
}

#[cfg(target_os = "linux")]
fn hypr_set_hide_on_touch(val: bool) {
    let bool_str = if val { "true" } else { "false" };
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

#[cfg(target_os = "linux")]
pub fn hypr_ensure_noanim_layer_rule() {
    let lua_rule = r#"eval hl.layer_rule({ name = "gesturegear-noanim", match = { namespace = "^gesturegear-.*$" }, no_anim = true })"#;
    let ok = hypr_request(lua_rule)
        .map(|r| r.trim() == "ok")
        .unwrap_or(false);
    if !ok {
        let _ = hypr_request("keyword layerrule noanim, ^(gesturegear-.*)$");
    }
}

#[cfg(target_os = "linux")]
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

#[cfg(target_os = "linux")]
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

#[cfg(target_os = "linux")]
pub fn hypr_cursor_pos() -> Option<(f64, f64)> {
    let resp = hypr_request("cursorpos")?;
    parse_hypr_cursorpos(&resp)
}

#[cfg(target_os = "linux")]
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

#[cfg(target_os = "linux")]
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

// ============================================================================
// macOS (CoreGraphics CGEvent / Accessibility) 实现
// ============================================================================
#[cfg(target_os = "macos")]
const CG_FLAG_ALPHASHIFT: u64 = 0x0001_0000;
#[cfg(target_os = "macos")]
const CG_FLAG_SHIFT: u64 = 0x0002_0000;
#[cfg(target_os = "macos")]
const CG_FLAG_CONTROL: u64 = 0x0004_0000;
#[cfg(target_os = "macos")]
const CG_FLAG_ALTERNATE: u64 = 0x0008_0000;
#[cfg(target_os = "macos")]
const CG_FLAG_COMMAND: u64 = 0x0010_0000;
#[cfg(target_os = "macos")]
const CG_FLAG_SECONDARY_FN: u64 = 0x0080_0000;

#[cfg(target_os = "macos")]
const NX_DEVICELCTLKEYMASK: u64 = 0x0000_0001;
#[cfg(target_os = "macos")]
const NX_DEVICELSHIFTKEYMASK: u64 = 0x0000_0002;
#[cfg(target_os = "macos")]
const NX_DEVICERSHIFTKEYMASK: u64 = 0x0000_0004;
#[cfg(target_os = "macos")]
const NX_DEVICELCMDKEYMASK: u64 = 0x0000_0008;
#[cfg(target_os = "macos")]
const NX_DEVICERCMDKEYMASK: u64 = 0x0000_0010;
#[cfg(target_os = "macos")]
const NX_DEVICELALTKEYMASK: u64 = 0x0000_0020;
#[cfg(target_os = "macos")]
const NX_DEVICERALTKEYMASK: u64 = 0x0000_0040;
#[cfg(target_os = "macos")]
const NX_DEVICERCTLKEYMASK: u64 = 0x0000_2000;

#[cfg(target_os = "macos")]
pub fn evdev_to_macos_keycode(keycode: u32) -> Option<u16> {
    let cg = match keycode {
        KEY_A => 0x00,
        KEY_S => 0x01,
        KEY_D => 0x02,
        KEY_F => 0x03,
        KEY_H => 0x04,
        KEY_G => 0x05,
        KEY_Z => 0x06,
        KEY_X => 0x07,
        KEY_C => 0x08,
        KEY_V => 0x09,
        KEY_B => 0x0B,
        KEY_Q => 0x0C,
        KEY_W => 0x0D,
        KEY_E => 0x0E,
        KEY_R => 0x0F,
        KEY_Y => 0x10,
        KEY_T => 0x11,
        KEY_1 => 0x12,
        KEY_2 => 0x13,
        KEY_3 => 0x14,
        KEY_4 => 0x15,
        KEY_6 => 0x16,
        KEY_5 => 0x17,
        KEY_EQUAL => 0x18,
        KEY_9 => 0x19,
        KEY_7 => 0x1A,
        KEY_MINUS => 0x1B,
        KEY_8 => 0x1C,
        KEY_0 => 0x1D,
        KEY_RIGHTBRACE => 0x1E,
        KEY_O => 0x1F,
        KEY_U => 0x20,
        KEY_LEFTBRACE => 0x21,
        KEY_I => 0x22,
        KEY_P => 0x23,
        KEY_ENTER => 0x24,
        KEY_L => 0x25,
        KEY_J => 0x26,
        KEY_APOSTROPHE => 0x27,
        KEY_K => 0x28,
        KEY_SEMICOLON => 0x29,
        KEY_BACKSLASH => 0x2A,
        KEY_COMMA => 0x2B,
        KEY_SLASH => 0x2C,
        KEY_N => 0x2D,
        KEY_M => 0x2E,
        KEY_DOT => 0x2F,
        KEY_TAB => 0x30,
        KEY_SPACE => 0x31,
        KEY_GRAVE => 0x32,
        KEY_BACKSPACE => 0x33,
        KEY_ESC => 0x35,
        KEY_RIGHTMETA => 0x36,
        KEY_LEFTMETA => 0x37,
        KEY_LEFTSHIFT => 0x38,
        KEY_CAPSLOCK => 0x39,
        KEY_LEFTALT => 0x3A,
        KEY_LEFTCTRL => 0x3B,
        KEY_RIGHTSHIFT => 0x3C,
        KEY_RIGHTALT => 0x3D,
        KEY_RIGHTCTRL => 0x3E,
        KEY_FN => 0x3F,
        KEY_F5 => 0x60,
        KEY_F6 => 0x61,
        KEY_F7 => 0x62,
        KEY_F3 => 0x63,
        KEY_F8 => 0x64,
        KEY_F9 => 0x65,
        KEY_F11 => 0x67,
        KEY_SYSRQ => 0x69,      // F13 / PrintScreen
        KEY_SCROLLLOCK => 0x6B, // F14 / ScrollLock
        KEY_F10 => 0x6D,
        KEY_COMPOSE => 0x6E,    // ContextualMenu
        KEY_F12 => 0x6F,
        KEY_PAUSE => 0x71,      // F15 / Pause
        KEY_INSERT => 0x72,     // Help / Insert
        KEY_HOME => 0x73,
        KEY_PAGEUP => 0x74,
        KEY_DELETE => 0x75,     // Forward Delete
        KEY_F4 => 0x76,
        KEY_END => 0x77,
        KEY_F2 => 0x78,
        KEY_PAGEDOWN => 0x79,
        KEY_F1 => 0x7A,
        KEY_LEFT => 0x7B,
        KEY_RIGHT => 0x7C,
        KEY_DOWN => 0x7D,
        KEY_UP => 0x7E,
        // Apple 键盘系统功能层 F3–F6。与普通 F 键不同，使用独立的虚拟键码。
        KEY_SCALE => 0xA0,
        KEY_SEARCH => 0xB1,
        KEY_DICTATE => 0xB0,
        KEY_DO_NOT_DISTURB => 0xB2,
        _ => return None,
    };
    Some(cg)
}

/// IOKit/hidsystem/ev_keymap.h 的 NX_KEYTYPE_*，这些按键没有普通 CGKeyCode。
#[cfg(target_os = "macos")]
fn macos_media_key(keycode: u32) -> Option<u16> {
    Some(match keycode {
        KEY_BRIGHTNESSDOWN => 3,
        KEY_BRIGHTNESSUP => 2,
        KEY_PREVIOUSSONG => 18,
        KEY_PLAYPAUSE => 16,
        KEY_NEXTSONG => 17,
        KEY_MUTE => 7,
        KEY_VOLUMEDOWN => 1,
        KEY_VOLUMEUP => 0,
        _ => return None,
    })
}

#[cfg(target_os = "macos")]
fn macos_modifier_flags(keycode: u32) -> u64 {
    match keycode {
        KEY_LEFTCTRL => CG_FLAG_CONTROL | NX_DEVICELCTLKEYMASK,
        KEY_RIGHTCTRL => CG_FLAG_CONTROL | NX_DEVICERCTLKEYMASK,
        KEY_LEFTSHIFT => CG_FLAG_SHIFT | NX_DEVICELSHIFTKEYMASK,
        KEY_RIGHTSHIFT => CG_FLAG_SHIFT | NX_DEVICERSHIFTKEYMASK,
        KEY_LEFTALT => CG_FLAG_ALTERNATE | NX_DEVICELALTKEYMASK,
        KEY_RIGHTALT => CG_FLAG_ALTERNATE | NX_DEVICERALTKEYMASK,
        KEY_LEFTMETA => CG_FLAG_COMMAND | NX_DEVICELCMDKEYMASK,
        KEY_RIGHTMETA => CG_FLAG_COMMAND | NX_DEVICERCMDKEYMASK,
        KEY_CAPSLOCK => CG_FLAG_ALPHASHIFT,
        KEY_FN => CG_FLAG_SECONDARY_FN,
        _ => 0,
    }
}

#[cfg(target_os = "macos")]
pub struct VirtualInputEngine {
    pub left_pressed: bool,
    pub drag_locked: bool,
    /// 外部目标鼠标坐标（CoreGraphics 全局左上角逻辑像素坐标系）
    pub target_cursor: (f64, f64),
    pub has_external_target: bool,
    direct_cursor: Option<crate::macos::DirectCursor>,
    #[cfg(test)]
    pub(crate) pointer_moves: Vec<((f64, f64), bool)>,
    mouse_dissociated: bool,
    last_click: Option<(Instant, u32, f64, f64, i64)>,
    #[cfg(test)]
    pub(crate) key_events: Vec<(u16, bool, u64)>,
    #[cfg(test)]
    pub(crate) media_events: Vec<(u16, bool, bool, u64)>,
    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) mouse_events: Vec<(u32, bool, (f64, f64), i64, u64)>,
    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) scroll_events: Vec<(i32, i32, u64)>,
    scroll_acc_x: f64,
    scroll_acc_y: f64,
    vk_down_keys: Vec<u32>,
    vk_locked_mods: u32,
    held_chord: Option<(u32, u32)>,
    #[cfg(test)]
    #[allow(dead_code)]
    pub test_committed_texts: Vec<String>,
    #[cfg(test)]
    #[allow(dead_code)]
    pub test_injected_texts: Vec<(String, bool)>,
    #[cfg(test)]
    #[allow(dead_code)]
    pub test_key_chords: Vec<(u32, u32)>,
}

#[cfg(target_os = "macos")]
impl VirtualInputEngine {
    pub fn new() -> Self {
        let mut cx = 500.0;
        let mut cy = 360.0;
        unsafe {
            crate::macos::gg_macos_get_external_cursor_pos(&mut cx, &mut cy);
        }
        Self {
            left_pressed: false,
            drag_locked: false,
            target_cursor: (cx, cy),
            has_external_target: false,
            direct_cursor: None,
            #[cfg(test)]
            pointer_moves: Vec::new(),
            mouse_dissociated: false,
            last_click: None,
            #[cfg(test)]
            key_events: Vec::new(),
            #[cfg(test)]
            media_events: Vec::new(),
            #[cfg(test)]
            mouse_events: Vec::new(),
            #[cfg(test)]
            scroll_events: Vec::new(),
            scroll_acc_x: 0.0,
            scroll_acc_y: 0.0,
            vk_down_keys: Vec::new(),
            vk_locked_mods: 0,
            held_chord: None,
            #[cfg(test)]
            test_committed_texts: Vec::new(),
            #[cfg(test)]
            test_injected_texts: Vec::new(),
            #[cfg(test)]
            test_key_chords: Vec::new(),
        }
    }

    pub fn set_external_target(&mut self, gx: f64, gy: f64) {
        self.target_cursor = (gx, gy);
        self.has_external_target = true;
    }

    /// A direct finger leaves the real pointer at its last hover position. It may
    /// have moved since the last click or since the pad first opened.
    pub fn sync_direct_touch_target(&mut self) {
        // During a finger stroke the OS pointer is still at its previous position.
        if cfg!(test) || self.left_pressed || self.direct_cursor.is_some() {
            return;
        }
        let (mut x, mut y) = self.target_cursor;
        if unsafe { crate::macos::gg_macos_get_external_cursor_pos(&mut x, &mut y) } {
            self.set_external_target(x, y);
        }
    }

    /// 确保目标坐标落在外部焦点窗口（若尚未记录过外部点击，则自动取当前前台窗口中心）
    pub fn ensure_external_target(&mut self) -> (f64, f64) {
        if !self.has_external_target {
            let mut wx = 0.0;
            let mut wy = 0.0;
            let ok = unsafe { crate::macos::gg_macos_get_frontmost_window_center(&mut wx, &mut wy) };
            if ok {
                self.target_cursor = (wx, wy);
                self.has_external_target = true;
            }
        }
        self.target_cursor
    }

    pub fn begin_trackpad_capture(
        &mut self,
        role: u32,
        win_id: u64,
        start_gx: f64,
        start_gy: f64,
    ) -> bool {
        let (tx, ty) = self.ensure_external_target();
        if cfg!(test) {
            return false;
        }
        let ok = unsafe {
            crate::macos::gg_macos_begin_trackpad_capture(role, win_id, start_gx, start_gy, tx, ty)
        };
        if ok {
            self.mouse_dissociated = true;
        }
        ok
    }

    pub fn end_trackpad_capture(&mut self) {
        if !self.mouse_dissociated {
            return;
        }
        if !cfg!(test) {
            unsafe {
                crate::macos::gg_macos_end_trackpad_capture();
            }
        }
        self.mouse_dissociated = false;
    }

    #[allow(dead_code)]
    pub fn set_mouse_dissociated(&mut self, dissociated: bool) {
        if self.mouse_dissociated != dissociated {
            if !cfg!(test) {
                unsafe {
                    crate::macos::gg_macos_set_mouse_associated(!dissociated);
                }
            }
            self.mouse_dissociated = dissociated;
        }
    }

    pub fn warp_to_target(&mut self) {
        let (tx, ty) = self.ensure_external_target();
        if !cfg!(test) {
            unsafe {
                crate::macos::gg_macos_warp_cursor(tx, ty);
            }
        }
    }

    pub fn warp_to(&self, x: f64, y: f64) {
        if !cfg!(test) {
            unsafe {
                crate::macos::gg_macos_warp_cursor(x, y);
            }
        }
    }

    fn compute_cg_flags(&self) -> u64 {
        let mut flags = 0u64;
        if (self.vk_locked_mods & MOD_CAPS) != 0 {
            flags |= CG_FLAG_ALPHASHIFT;
        }

        // 逐个事件按当前实际按下的键合成标志，避免通用掩码提前补出左键。
        for &key in &self.vk_down_keys {
            flags |= macos_modifier_flags(key);
        }
        flags
    }

    fn emit_key(&mut self, keycode: u32, down: bool, is_repeat: bool) {
        let mut flags = self.compute_cg_flags();
        if let Some(media) = macos_media_key(keycode) {
            #[cfg(test)]
            self.media_events.push((media, down, is_repeat, flags));
            #[cfg(not(test))]
            unsafe {
                crate::macos::gg_macos_media_key_event(media, down, is_repeat, flags);
            }
            return;
        }
        let Some(cg_kc) = evdev_to_macos_keycode(keycode) else {
            return;
        };
        let is_mod = macos_modifier_flags(keycode) != 0;
        if matches!(keycode, KEY_SCALE | KEY_SEARCH | KEY_DICTATE | KEY_DO_NOT_DISTURB) {
            flags |= CG_FLAG_SECONDARY_FN;
        }
        // 单元测试在系统注入边界记录事件，避免按键发送到开发者的前台应用。
        #[cfg(test)]
        self.key_events.push((cg_kc, down, flags));
        if !cfg!(test) {
            unsafe {
                crate::macos::gg_macos_key_event(cg_kc, down, is_repeat, is_mod, flags);
            }
        }
    }

    /// 相对移动虚拟鼠标（带平滑速度曲线）
    pub fn move_pointer_accel(
        &mut self,
        dx: f64,
        dy: f64,
        sensitivity: f64,
        acceleration: f64,
        direct_touch: bool,
    ) {
        let Some((mdx, mdy)) = compute_pointer_accel_delta(dx, dy, sensitivity, acceleration)
        else {
            return;
        };
        let mut nx = self.target_cursor.0 + mdx;
        let mut ny = self.target_cursor.1 + mdy;
        // Direct touch obscures the native cursor on every sample. Posting a mouse
        // move on each sample reveals it again. Real drags still need every event.
        if direct_touch && !self.left_pressed {
            let cursor = self
                .direct_cursor
                .get_or_insert_with(crate::macos::DirectCursor::new);
            if cursor.update(&mut nx, &mut ny) {
                self.set_external_target(nx, ny);
                return;
            }
        }
        self.post_pointer_move((nx, ny));
    }

    fn post_pointer_move(&mut self, pos: (f64, f64)) {
        self.set_external_target(pos.0, pos.1);
        #[cfg(test)]
        self.pointer_moves.push((pos, self.left_pressed));
        #[cfg(not(test))]
        unsafe {
            let flags = self.compute_cg_flags();
            let (x, y) = &mut self.target_cursor;
            crate::macos::gg_macos_move_mouse(x, y, self.left_pressed, flags);
        }
        self.direct_cursor = None;
    }

    /// Hand off the final hotspot exactly once, including a coalesced touch-up.
    pub fn finish_direct_move(&mut self) -> bool {
        if self.direct_cursor.is_none() {
            return false;
        }
        self.post_pointer_move(self.target_cursor);
        true
    }

    pub fn set_left_button(&mut self, pressed: bool) {
        if self.left_pressed == pressed {
            return;
        }
        let (tx, ty) = self.ensure_external_target();
        let flags = self.compute_cg_flags();
        #[cfg(test)]
        self.mouse_events.push((0, pressed, (tx, ty), 1, flags));
        if !cfg!(test) {
            unsafe {
                crate::macos::gg_macos_mouse_button(tx, ty, 0, pressed, 1, flags);
            }
        }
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
            self.drag_locked = false;
            self.set_left_button(false);
            return;
        }
        let (tx, ty) = self.ensure_external_target();
        let cg_btn = match button {
            BTN_RIGHT => 1,
            BTN_MIDDLE => 2,
            _ => 0,
        };
        let now = Instant::now();
        let click_state = if let Some((prev_t, prev_btn, px, py, prev_cnt)) = self.last_click {
            let dt = now.saturating_duration_since(prev_t);
            let dist = ((tx - px).powi(2) + (ty - py).powi(2)).sqrt();
            if prev_btn == button && dt <= Duration::from_millis(450) && dist <= 7.0 {
                (prev_cnt % 3) + 1
            } else {
                1
            }
        } else {
            1
        };
        self.last_click = Some((now, button, tx, ty, click_state));
        let flags = self.compute_cg_flags();

        #[cfg(test)]
        {
            self.mouse_events
                .push((cg_btn, true, (tx, ty), click_state, flags));
            self.mouse_events
                .push((cg_btn, false, (tx, ty), click_state, flags));
        }
        if !cfg!(test) {
            unsafe {
                crate::macos::gg_macos_mouse_button(tx, ty, cg_btn, true, click_state, flags);
                crate::macos::gg_macos_mouse_button(tx, ty, cg_btn, false, click_state, flags);
            }
        }
        if button == BTN_LEFT {
            self.left_pressed = false;
        }
    }

    /// 连续像素级平滑滚动（支持纵向与横向；带亚像素余量累积）
    pub fn scroll(&mut self, dx: f64, dy: f64) {
        // Wayland axis 正值代表向下滚动（内容上移），macOS CGEvent 像素滚轮负值代表向下滚动
        self.scroll_acc_x += -dx * 2.4;
        self.scroll_acc_y += -dy * 2.4;

        let wx = self.scroll_acc_x.trunc() as i32;
        let wy = self.scroll_acc_y.trunc() as i32;
        if wx != 0 || wy != 0 {
            self.scroll_acc_x -= wx as f64;
            self.scroll_acc_y -= wy as f64;
            let flags = self.compute_cg_flags();
            #[cfg(test)]
            self.scroll_events.push((wy, wx, flags));
            if !cfg!(test) {
                unsafe {
                    crate::macos::gg_macos_scroll_pixel(wy, wx, flags);
                }
            }
        }
    }

    pub fn scroll_stop(&mut self) {
        self.scroll_acc_x = 0.0;
        self.scroll_acc_y = 0.0;
    }

    pub fn release_all_buttons(&mut self) {
        if self.left_pressed {
            self.drag_locked = false;
            self.set_left_button(false);
        }
    }

    pub fn sync_vk_modifiers(&mut self, mods: VkModifiers) {
        let locked = mods.locked;
        let caps_changed = (locked & MOD_CAPS) != (self.vk_locked_mods & MOD_CAPS);
        self.vk_locked_mods = locked;

        for (mod_key, want_down) in mods.key_states() {
            let is_down = self.vk_down_keys.contains(&mod_key);
            if want_down && !is_down {
                self.vk_down_keys.push(mod_key);
                self.emit_key(mod_key, true, false);
            } else if !want_down && is_down {
                self.vk_down_keys.retain(|&k| k != mod_key);
                self.emit_key(mod_key, false, false);
            }
        }

        if caps_changed {
            self.emit_key(KEY_CAPSLOCK, (locked & MOD_CAPS) != 0, false);
        }
    }

    pub fn vk_key_down(&mut self, mods: VkModifiers, keycode: u32) {
        self.sync_vk_modifiers(mods);
        if !self.vk_down_keys.contains(&keycode) {
            self.vk_down_keys.push(keycode);
            self.emit_key(keycode, true, false);
        }
    }

    pub fn vk_key_repeat(&mut self, keycode: u32) {
        if self.vk_down_keys.contains(&keycode) {
            self.emit_key(keycode, true, true);
        }
    }

    pub fn vk_key_up(&mut self, after: VkModifiers, keycode: u32) {
        if self.vk_down_keys.contains(&keycode) {
            self.vk_down_keys.retain(|&k| k != keycode);
            self.emit_key(keycode, false, false);
        }
        self.sync_vk_modifiers(after);
    }

    pub fn release_all_vk_keys(&mut self) {
        let keys: Vec<u32> = self.vk_down_keys.clone();
        self.vk_locked_mods = 0;
        for k in keys.into_iter().rev() {
            self.vk_down_keys.retain(|&x| x != k);
            self.emit_key(k, false, false);
        }
        self.held_chord = None;
    }

    pub fn on_leave_keyboard_mode(&mut self) {
        self.release_all_vk_keys();
    }

    #[allow(dead_code)]
    pub fn is_holding_chord(&self) -> bool {
        self.held_chord.is_some()
    }

    pub fn hold_chord_down(&mut self, _conn: &PlatformConn, mods: u32, keycode: u32) {
        if self.held_chord.is_some() {
            self.hold_chord_up(None);
        }
        let saved_locked = self.vk_locked_mods;
        self.release_all_vk_keys();
        self.vk_locked_mods = saved_locked;

        for (mask, mk) in [
            (MOD_CTRL, KEY_LEFTCTRL),
            (MOD_SHIFT, KEY_LEFTSHIFT),
            (MOD_ALT, KEY_LEFTALT),
            (MOD_SUPER, KEY_LEFTMETA),
        ] {
            if (mods & mask) != 0 && keycode != mk {
                self.vk_down_keys.push(mk);
                self.emit_key(mk, true, false);
            }
        }

        if !self.vk_down_keys.contains(&keycode) {
            self.vk_down_keys.push(keycode);
        }
        self.emit_key(keycode, true, false);
        self.held_chord = Some((mods, keycode));
    }

    pub fn hold_chord_up(&mut self, _conn: Option<&PlatformConn>) {
        let Some((mods, keycode)) = self.held_chord.take() else {
            return;
        };
        self.vk_down_keys.retain(|&k| k != keycode);
        self.emit_key(keycode, false, false);

        for (mask, mk) in [
            (MOD_SUPER, KEY_LEFTMETA),
            (MOD_ALT, KEY_LEFTALT),
            (MOD_SHIFT, KEY_LEFTSHIFT),
            (MOD_CTRL, KEY_LEFTCTRL),
        ] {
            if (mods & mask) != 0 && self.vk_down_keys.contains(&mk) {
                self.vk_down_keys.retain(|&k| k != mk);
                self.emit_key(mk, false, false);
            }
        }
    }

    pub fn send_key_chord(&mut self, _conn: &PlatformConn, mods: u32, keycode: u32) {
        #[cfg(test)]
        self.test_key_chords.push((mods, keycode));
        let saved_locked = self.vk_locked_mods;
        self.release_all_vk_keys();
        self.vk_locked_mods = saved_locked;

        for (mask, mk) in [
            (MOD_CTRL, KEY_LEFTCTRL),
            (MOD_SHIFT, KEY_LEFTSHIFT),
            (MOD_ALT, KEY_LEFTALT),
            (MOD_SUPER, KEY_LEFTMETA),
        ] {
            if (mods & mask) != 0 && keycode != mk {
                self.vk_down_keys.push(mk);
                self.emit_key(mk, true, false);
            }
        }

        self.vk_down_keys.push(keycode);
        self.emit_key(keycode, true, false);
        std::thread::sleep(Duration::from_millis(8));
        self.vk_down_keys.retain(|&k| k != keycode);
        self.emit_key(keycode, false, false);

        for (mask, mk) in [
            (MOD_SUPER, KEY_LEFTMETA),
            (MOD_ALT, KEY_LEFTALT),
            (MOD_SHIFT, KEY_LEFTSHIFT),
            (MOD_CTRL, KEY_LEFTCTRL),
        ] {
            if (mods & mask) != 0 && self.vk_down_keys.contains(&mk) {
                self.vk_down_keys.retain(|&k| k != mk);
                self.emit_key(mk, false, false);
            }
        }
    }

    #[allow(dead_code)]
    pub fn type_ascii_sequence(&mut self, _conn: &PlatformConn, text: &str) -> bool {
        let mut seq = Vec::with_capacity(text.len());
        for ch in text.chars() {
            if let Some(pair) = ascii_char_to_vk(ch) {
                seq.push(pair);
            } else {
                return false;
            }
        }

        let saved_locked = self.vk_locked_mods;
        self.release_all_vk_keys();

        let mut cur_shift = false;
        for (need_shift, keycode) in seq {
            if need_shift != cur_shift {
                if need_shift {
                    self.vk_down_keys.push(KEY_LEFTSHIFT);
                    self.emit_key(KEY_LEFTSHIFT, true, false);
                } else {
                    self.vk_down_keys.retain(|&k| k != KEY_LEFTSHIFT);
                    self.emit_key(KEY_LEFTSHIFT, false, false);
                }
                cur_shift = need_shift;
            }
            self.vk_down_keys.push(keycode);
            self.emit_key(keycode, true, false);
            self.vk_down_keys.retain(|&k| k != keycode);
            self.emit_key(keycode, false, false);
            std::thread::sleep(Duration::from_micros(900));
        }

        if cur_shift {
            self.vk_down_keys.retain(|&k| k != KEY_LEFTSHIFT);
            self.emit_key(KEY_LEFTSHIFT, false, false);
        }
        self.vk_locked_mods = saved_locked;
        true
    }

    pub fn on_enter_mouse_mode(&mut self) {
        self.ensure_external_target();
    }

    pub fn on_leave_mouse_mode(&mut self) {
        self.finish_direct_move();
        self.release_all_buttons();
        self.end_trackpad_capture();
    }
}

#[cfg(target_os = "macos")]
impl Drop for VirtualInputEngine {
    fn drop(&mut self) {
        self.release_all_vk_keys();
        self.on_leave_mouse_mode();
        self.end_trackpad_capture();
    }
}

#[cfg(target_os = "macos")]
pub fn hypr_ensure_noanim_layer_rule() {}

#[cfg(target_os = "macos")]
pub fn active_window_is_terminal() -> bool {
    unsafe { crate::macos::gg_macos_frontmost_is_terminal() }
}

#[cfg(target_os = "macos")]
pub fn close_active_window() -> bool {
    unsafe { crate::macos::gg_macos_close_frontmost_window() }
}

#[cfg(test)]
mod cursor_locator_input_tests {
    use super::*;

    #[test]
    fn parse_hypr_cursorpos_accepts_standard_and_decimal_formats() {
        assert_eq!(parse_hypr_cursorpos("1240, 860\n"), Some((1240.0, 860.0)));
        assert_eq!(
            parse_hypr_cursorpos("  -320.5 , 144.25 "),
            Some((-320.5, 144.25))
        );
        assert_eq!(parse_hypr_cursorpos(""), None);
        assert_eq!(parse_hypr_cursorpos("ok"), None);
    }

    #[test]
    fn compute_pointer_accel_delta_filters_subthreshold_noise() {
        assert_eq!(compute_pointer_accel_delta(0.0, 0.0, 2.0, 0.5), None);
        let (dx, dy) = compute_pointer_accel_delta(5.0, 0.0, 2.0, 0.5).unwrap();
        assert!((dx - 15.0).abs() < 1e-6);
        assert!(dy.abs() < 1e-6);
    }
}
