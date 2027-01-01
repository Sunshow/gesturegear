use std::time::{Duration, Instant};

use crate::input::*;

pub const KB_MIN_SCALE: f32 = 0.55;
pub const KB_MAX_SCALE: f32 = 1.90;

/// 87 键 TKL 水平总键位单位：主键盘区 15.0u + 分区间隔 0.35u + 功能/方向键区 3.0u
pub const TOTAL_KEY_UNITS: f64 = 18.35;
pub const NAV_CLUSTER_X_U: f64 = 15.35;

/// 1.0x 基准单键网格步距（逻辑像素，含键缝）
pub const BASE_UNIT_W: f64 = 45.5;
pub const BASE_UNIT_H: f64 = 42.0;

const fn platform_label(mac: &'static str, linux: &'static str) -> &'static str {
    if cfg!(target_os = "macos") {
        mac
    } else {
        linux
    }
}

impl ModKey {
    fn badge_name(self) -> &'static str {
        match self {
            Self::LeftCtrl => "左Ctrl",
            Self::RightCtrl => "右Ctrl",
            Self::LeftShift => "左Shift",
            Self::RightShift => "右Shift",
            Self::LeftAlt => platform_label("左Opt", "左Alt"),
            Self::RightAlt => platform_label("右Opt", "右Alt"),
            Self::LeftSuper => platform_label("左Cmd", "左Super"),
            Self::RightSuper => platform_label("右Cmd", "右Super"),
            #[cfg(target_os = "macos")]
            Self::Fn => "fn",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StickyState {
    Off,
    /// 单击激活一次：下一次普通按键触发后自动解除
    OneShot,
    /// 双击锁定：持续保持按下效果，再次点击解除
    Locked,
}

#[derive(Debug, Clone, Copy)]
struct ModSlot {
    sticky: StickyState,
    held_count: u8,
    used_while_held: bool,
    last_tap_at: Option<Instant>,
}

impl Default for ModSlot {
    fn default() -> Self {
        Self {
            sticky: StickyState::Off,
            held_count: 0,
            used_while_held: false,
            last_tap_at: None,
        }
    }
}

impl ModSlot {
    fn is_active(&self) -> bool {
        self.held_count > 0 || self.sticky != StickyState::Off
    }
}

/// 虚拟键盘修饰键与 CapsLock 状态机（同时支持双指按住组合、单指单击粘滞与双击锁定）
#[derive(Debug, Clone, Default)]
pub struct ModifierBank {
    slots: [ModSlot; ModKey::ALL.len()],
    pub caps_locked: bool,
    #[cfg(target_os = "macos")]
    pub standard_function_keys: bool,
    #[cfg(target_os = "macos")]
    fn_pressed_at: Option<Instant>,
}

impl ModifierBank {
    pub fn with_system_settings() -> Self {
        Self {
            #[cfg(all(target_os = "macos", not(test)))]
            standard_function_keys: unsafe { crate::macos::gg_macos_standard_function_keys() },
            ..Self::default()
        }
    }

    pub fn visual_state(&self, key: ModKey) -> (bool, StickyState) {
        let s = &self.slots[key as usize];
        (s.held_count > 0, s.sticky)
    }

    pub fn is_shift_active(&self) -> bool {
        self.slots[ModKey::LeftShift as usize].is_active()
            || self.slots[ModKey::RightShift as usize].is_active()
    }

    /// 键帽和触点都从同一份物理键定义解析，避免单次 fn 消耗后按键变义。
    #[cfg(target_os = "macos")]
    pub fn resolved_key(&self, mut key: KeySpec) -> KeySpec {
        use mac_keys::*;

        let fn_active = self.slots[ModKey::Fn as usize].is_active();
        let use_standard = self.standard_function_keys ^ fn_active;
        if key.kind == KeyKind::Function && !use_standard {
            key.keycode = match key.keycode {
                KEY_F1 => KEY_BRIGHTNESSDOWN,
                KEY_F2 => KEY_BRIGHTNESSUP,
                KEY_F3 => KEY_SCALE,
                KEY_F4 => KEY_SEARCH,
                KEY_F5 => KEY_DICTATE,
                KEY_F6 => KEY_DO_NOT_DISTURB,
                KEY_F7 => KEY_PREVIOUSSONG,
                KEY_F8 => KEY_PLAYPAUSE,
                KEY_F9 => KEY_NEXTSONG,
                KEY_F10 => KEY_MUTE,
                KEY_F11 => KEY_VOLUMEDOWN,
                KEY_F12 => KEY_VOLUMEUP,
                _ => return key,
            };
            key.repeatable = matches!(
                key.keycode,
                KEY_BRIGHTNESSDOWN | KEY_BRIGHTNESSUP | KEY_VOLUMEDOWN | KEY_VOLUMEUP
            );
        } else if fn_active {
            (key.keycode, key.primary) = match key.keycode {
                KEY_BACKSPACE => (KEY_DELETE, "⌦ Del"),
                KEY_LEFT => (KEY_HOME, "Home"),
                KEY_RIGHT => (KEY_END, "End"),
                KEY_UP => (KEY_PAGEUP, "PgUp"),
                KEY_DOWN => (KEY_PAGEDOWN, "PgDn"),
                _ => return key,
            };
        }
        key
    }

    pub fn key_press(&self, key: KeySpec) -> (VkModifiers, KeySpec) {
        let mods = self.effective_modifiers();
        #[cfg(target_os = "macos")]
        {
            let resolved = self.resolved_key(key);
            let mut mods = mods;
            // 已转成系统功能、标准 F 键或导航键的组合无需再次送出独立 fn。
            if key.kind == KeyKind::Function || key.keycode != resolved.keycode {
                mods.active[ModKey::Fn as usize] = false;
            }
            (mods, resolved)
        }
        #[cfg(target_os = "linux")]
        (mods, key)
    }

    pub fn has_any_active(&self) -> bool {
        self.caps_locked || self.slots.iter().any(ModSlot::is_active)
    }

    /// 实时同步按住的键，供 Shift+点击等跨面板操作使用。
    pub fn held_modifiers(&self) -> VkModifiers {
        VkModifiers {
            active: std::array::from_fn(|i| {
                // 单击/双击 fn 只切换本地键层，避免触发地球键或听写快捷键。
                #[cfg(target_os = "macos")]
                if i == ModKey::Fn as usize {
                    return false;
                }
                self.slots[i].held_count > 0
            }),
            locked: self.locked_caps_mask(),
        }
    }

    /// 普通键按下时还要带上单次粘滞和双击锁定的键。
    pub fn effective_modifiers(&self) -> VkModifiers {
        VkModifiers {
            active: std::array::from_fn(|i| self.slots[i].is_active()),
            locked: self.locked_caps_mask(),
        }
    }

    pub fn locked_caps_mask(&self) -> u32 {
        if self.caps_locked {
            MOD_CAPS
        } else {
            0
        }
    }

    pub fn on_mod_press(&mut self, key: ModKey) {
        let s = &mut self.slots[key as usize];
        s.held_count = s.held_count.saturating_add(1);
        if s.held_count == 1 {
            s.used_while_held = false;
            #[cfg(target_os = "macos")]
            if key == ModKey::Fn {
                self.fn_pressed_at = Some(Instant::now());
            }
        }
    }

    pub fn on_mod_release(&mut self, key: ModKey, now: Instant) {
        let s = &mut self.slots[key as usize];
        s.held_count = s.held_count.saturating_sub(1);
        if s.held_count > 0 {
            return;
        }
        #[cfg(target_os = "macos")]
        if key == ModKey::Fn
            && self.fn_pressed_at.take().is_some_and(|start| {
                now.saturating_duration_since(start) >= Duration::from_millis(480)
            })
            && !s.used_while_held
        {
            // 长按只预览键层，松开后恢复。
            return;
        }
        if s.used_while_held {
            s.used_while_held = false;
            if s.sticky == StickyState::OneShot {
                s.sticky = StickyState::Off;
            }
            return;
        }

        // 未在按住期间组合其他键 -> 判定为点击修饰键
        match s.sticky {
            StickyState::Off => {
                s.sticky = StickyState::OneShot;
                s.last_tap_at = Some(now);
            }
            StickyState::OneShot => {
                let is_double_tap = s
                    .last_tap_at
                    .map(|t| now.saturating_duration_since(t) <= Duration::from_millis(480))
                    .unwrap_or(false);
                if is_double_tap {
                    s.sticky = StickyState::Locked;
                } else {
                    s.sticky = StickyState::Off;
                }
                s.last_tap_at = None;
            }
            StickyState::Locked => {
                s.sticky = StickyState::Off;
                s.last_tap_at = None;
            }
        }
    }

    /// 普通键按下后更新修饰键状态（标记按住已使用，并消费 OneShot 粘滞态）
    pub fn consume_after_normal_key(&mut self) {
        for s in &mut self.slots {
            if s.held_count > 0 {
                s.used_while_held = true;
            }
            if s.sticky == StickyState::OneShot {
                s.sticky = StickyState::Off;
                s.last_tap_at = None;
            }
        }
    }

    /// 跨面板协同（如按住键盘修饰键同时操作虚拟触控板）时标记当前按住的修饰键已被组合使用，
    /// 避免松手后误入单击 OneShot 粘滞态，且不提前消耗已处于 OneShot 的粘滞修饰键。
    pub fn mark_held_used(&mut self) {
        for s in &mut self.slots {
            if s.held_count > 0 {
                s.used_while_held = true;
            }
        }
    }

    /// 单路触点被系统取消（GG_EV_TOUCH_CANCEL）时仅扣减该触点的按住计数，绝不触发单击粘滞。
    #[allow(dead_code)]
    pub fn on_mod_cancel(&mut self, key: ModKey) {
        let s = &mut self.slots[key as usize];
        s.held_count = s.held_count.saturating_sub(1);
        if s.held_count == 0 {
            s.used_while_held = false;
        }
    }

    pub fn toggle_caps_lock(&mut self) {
        self.caps_locked = !self.caps_locked;
    }

    #[allow(dead_code)]
    pub fn clear_held_on_cancel(&mut self) {
        for s in &mut self.slots {
            s.held_count = 0;
            s.used_while_held = false;
        }
    }

    pub fn active_summary(&self) -> String {
        let mut parts: Vec<&str> = Vec::new();
        if self.caps_locked {
            parts.push("CAPS");
        }
        for &key in ModKey::ALL {
            if self.slots[key as usize].is_active() {
                parts.push(key.badge_name());
            }
        }
        parts.join("+")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyKind {
    /// 字母键 a-z（随 Shift XOR CapsLock 切换大小写显示）
    Alpha(char),
    /// 双字符数字/符号键（主标签在下、Shift 副标签在上）
    Dual,
    /// 顶部 F 区与系统功能键
    Function,
    /// 控制/导航动作键（Tab, Bksp, Enter, Space, Ins/Del/Home/End/PgUp/PgDn, 方向键等）
    Action,
    /// 物理修饰键（左右独立，macOS 含 fn）
    Modifier(ModKey),
    /// 大写锁定键
    CapsLock,
}

#[derive(Debug, Clone, Copy)]
pub struct KeySpec {
    pub keycode: u32,
    /// 行号：0 为 F 功能键行，1..=5 为主键盘 5 行
    pub row: u8,
    /// 水平起始位置（以标准 1u 键宽为单位）
    pub x_u: f64,
    /// 键帽宽度（以 1u 为单位，例如 Backspace = 2.0, Tab = 1.5, Caps = 1.75, Enter = 2.25, Space = 6.25）
    pub w_u: f64,
    pub primary: &'static str,
    pub secondary: Option<&'static str>,
    pub kind: KeyKind,
    pub repeatable: bool,
}

const fn alpha_key(row: u8, x_u: f64, keycode: u32, lower: &'static str, ch: char) -> KeySpec {
    KeySpec {
        keycode,
        row,
        x_u,
        w_u: 1.0,
        primary: lower,
        secondary: None,
        kind: KeyKind::Alpha(ch),
        repeatable: true,
    }
}

const fn dual_key(
    row: u8,
    x_u: f64,
    w_u: f64,
    keycode: u32,
    base: &'static str,
    shifted: &'static str,
) -> KeySpec {
    KeySpec {
        keycode,
        row,
        x_u,
        w_u,
        primary: base,
        secondary: Some(shifted),
        kind: KeyKind::Dual,
        repeatable: true,
    }
}

const fn fn_key(row: u8, x_u: f64, keycode: u32, label: &'static str) -> KeySpec {
    KeySpec {
        keycode,
        row,
        x_u,
        w_u: 1.0,
        primary: label,
        secondary: None,
        kind: KeyKind::Function,
        repeatable: false,
    }
}

const fn act_key(
    row: u8,
    x_u: f64,
    w_u: f64,
    keycode: u32,
    label: &'static str,
    repeatable: bool,
) -> KeySpec {
    KeySpec {
        keycode,
        row,
        x_u,
        w_u,
        primary: label,
        secondary: None,
        kind: KeyKind::Action,
        repeatable,
    }
}

const fn mod_key(row: u8, x_u: f64, w_u: f64, key: ModKey) -> KeySpec {
    let label = match key {
        ModKey::LeftCtrl | ModKey::RightCtrl => platform_label("⌃ Ctrl", "Ctrl"),
        ModKey::LeftShift | ModKey::RightShift => platform_label("⇧ Shift", "Shift"),
        ModKey::LeftAlt | ModKey::RightAlt => platform_label("⌥ Opt", "Alt"),
        ModKey::LeftSuper | ModKey::RightSuper => platform_label("⌘ Cmd", "Super"),
        #[cfg(target_os = "macos")]
        ModKey::Fn => "fn",
    };
    KeySpec {
        keycode: key.keycode(),
        row,
        x_u,
        w_u,
        primary: label,
        secondary: None,
        kind: KeyKind::Modifier(key),
        repeatable: false,
    }
}

// 保留 15u 宽度和独立方向区。Mac 的两个 Command 紧靠空格，左下角放 fn。
#[cfg(target_os = "macos")]
const BOTTOM_ROW: [KeySpec; 8] = [
    mod_key(5, 0.0, 1.0, ModKey::Fn),
    mod_key(5, 1.0, 1.25, ModKey::LeftCtrl),
    mod_key(5, 2.25, 1.25, ModKey::LeftAlt),
    mod_key(5, 3.50, 1.50, ModKey::LeftSuper),
    act_key(5, 5.0, 6.0, KEY_SPACE, "Space", true),
    mod_key(5, 11.0, 1.50, ModKey::RightSuper),
    mod_key(5, 12.50, 1.25, ModKey::RightAlt),
    mod_key(5, 13.75, 1.25, ModKey::RightCtrl),
];

#[cfg(target_os = "linux")]
const BOTTOM_ROW: [KeySpec; 8] = [
    mod_key(5, 0.0, 1.25, ModKey::LeftCtrl),
    mod_key(5, 1.25, 1.25, ModKey::LeftSuper),
    mod_key(5, 2.50, 1.25, ModKey::LeftAlt),
    act_key(5, 3.75, 6.25, KEY_SPACE, "Space", true),
    mod_key(5, 10.0, 1.25, ModKey::RightAlt),
    mod_key(5, 11.25, 1.25, ModKey::RightSuper),
    act_key(5, 12.50, 1.25, KEY_COMPOSE, "Menu", false),
    mod_key(5, 13.75, 1.25, ModKey::RightCtrl),
];

/// 标准 ANSI 87 键 (TKL) 完整物理键位定义：16 + 17 + 17 + 13 + 13 + 11 = 87 键
pub const KEYS_87: [KeySpec; 87] = [
    // ==================== Row 0: Esc + F1..F12 + F13..F15 或 PrtSc/ScrLk/Pause (16 键) ====================
    fn_key(0, 0.0, KEY_ESC, "Esc"),
    fn_key(0, 2.0, KEY_F1, "F1"),
    fn_key(0, 3.0, KEY_F2, "F2"),
    fn_key(0, 4.0, KEY_F3, "F3"),
    fn_key(0, 5.0, KEY_F4, "F4"),
    fn_key(0, 6.5, KEY_F5, "F5"),
    fn_key(0, 7.5, KEY_F6, "F6"),
    fn_key(0, 8.5, KEY_F7, "F7"),
    fn_key(0, 9.5, KEY_F8, "F8"),
    fn_key(0, 11.0, KEY_F9, "F9"),
    fn_key(0, 12.0, KEY_F10, "F10"),
    fn_key(0, 13.0, KEY_F11, "F11"),
    fn_key(0, 14.0, KEY_F12, "F12"),
    fn_key(0, NAV_CLUSTER_X_U, KEY_SYSRQ, platform_label("F13", "PrtSc")),
    fn_key(0, NAV_CLUSTER_X_U + 1.0, KEY_SCROLLLOCK, platform_label("F14", "ScrLk")),
    fn_key(0, NAV_CLUSTER_X_U + 2.0, KEY_PAUSE, platform_label("F15", "Pause")),
    // ==================== Row 1: 数字行 + Bksp + Ins/Home/PgUp (17 键) ====================
    dual_key(1, 0.0, 1.0, KEY_GRAVE, "`", "~"),
    dual_key(1, 1.0, 1.0, KEY_1, "1", "!"),
    dual_key(1, 2.0, 1.0, KEY_2, "2", "@"),
    dual_key(1, 3.0, 1.0, KEY_3, "3", "#"),
    dual_key(1, 4.0, 1.0, KEY_4, "4", "$"),
    dual_key(1, 5.0, 1.0, KEY_5, "5", "%"),
    dual_key(1, 6.0, 1.0, KEY_6, "6", "^"),
    dual_key(1, 7.0, 1.0, KEY_7, "7", "&"),
    dual_key(1, 8.0, 1.0, KEY_8, "8", "*"),
    dual_key(1, 9.0, 1.0, KEY_9, "9", "("),
    dual_key(1, 10.0, 1.0, KEY_0, "0", ")"),
    dual_key(1, 11.0, 1.0, KEY_MINUS, "-", "_"),
    dual_key(1, 12.0, 1.0, KEY_EQUAL, "=", "+"),
    act_key(1, 13.0, 2.0, KEY_BACKSPACE, platform_label("Delete ⌫", "Bksp"), true),
    act_key(1, NAV_CLUSTER_X_U, 1.0, KEY_INSERT, platform_label("Help", "Ins"), false),
    act_key(1, NAV_CLUSTER_X_U + 1.0, 1.0, KEY_HOME, "Home", false),
    act_key(1, NAV_CLUSTER_X_U + 2.0, 1.0, KEY_PAGEUP, "PgUp", true),
    // ==================== Row 2: Tab + QWERTY + \ + Del/End/PgDn (17 键) ====================
    act_key(2, 0.0, 1.5, KEY_TAB, "Tab", true),
    alpha_key(2, 1.5, KEY_Q, "q", 'q'),
    alpha_key(2, 2.5, KEY_W, "w", 'w'),
    alpha_key(2, 3.5, KEY_E, "e", 'e'),
    alpha_key(2, 4.5, KEY_R, "r", 'r'),
    alpha_key(2, 5.5, KEY_T, "t", 't'),
    alpha_key(2, 6.5, KEY_Y, "y", 'y'),
    alpha_key(2, 7.5, KEY_U, "u", 'u'),
    alpha_key(2, 8.5, KEY_I, "i", 'i'),
    alpha_key(2, 9.5, KEY_O, "o", 'o'),
    alpha_key(2, 10.5, KEY_P, "p", 'p'),
    dual_key(2, 11.5, 1.0, KEY_LEFTBRACE, "[", "{"),
    dual_key(2, 12.5, 1.0, KEY_RIGHTBRACE, "]", "}"),
    dual_key(2, 13.5, 1.5, KEY_BACKSLASH, "\\", "|"),
    act_key(2, NAV_CLUSTER_X_U, 1.0, KEY_DELETE, platform_label("⌦ Del", "Del"), true),
    act_key(2, NAV_CLUSTER_X_U + 1.0, 1.0, KEY_END, "End", false),
    act_key(2, NAV_CLUSTER_X_U + 2.0, 1.0, KEY_PAGEDOWN, "PgDn", true),
    // ==================== Row 3: Caps + ASDF + Enter (13 键) ====================
    KeySpec {
        keycode: KEY_CAPSLOCK,
        row: 3,
        x_u: 0.0,
        w_u: 1.75,
        primary: platform_label("⇪ Caps", "Caps"),
        secondary: None,
        kind: KeyKind::CapsLock,
        repeatable: false,
    },
    alpha_key(3, 1.75, KEY_A, "a", 'a'),
    alpha_key(3, 2.75, KEY_S, "s", 's'),
    alpha_key(3, 3.75, KEY_D, "d", 'd'),
    alpha_key(3, 4.75, KEY_F, "f", 'f'),
    alpha_key(3, 5.75, KEY_G, "g", 'g'),
    alpha_key(3, 6.75, KEY_H, "h", 'h'),
    alpha_key(3, 7.75, KEY_J, "j", 'j'),
    alpha_key(3, 8.75, KEY_K, "k", 'k'),
    alpha_key(3, 9.75, KEY_L, "l", 'l'),
    dual_key(3, 10.75, 1.0, KEY_SEMICOLON, ";", ":"),
    dual_key(3, 11.75, 1.0, KEY_APOSTROPHE, "'", "\""),
    act_key(3, 12.75, 2.25, KEY_ENTER, platform_label("Return ↩", "Enter"), true),
    // ==================== Row 4: Shift + ZXCV + Shift + Up (13 键) ====================
    mod_key(4, 0.0, 2.25, ModKey::LeftShift),
    alpha_key(4, 2.25, KEY_Z, "z", 'z'),
    alpha_key(4, 3.25, KEY_X, "x", 'x'),
    alpha_key(4, 4.25, KEY_C, "c", 'c'),
    alpha_key(4, 5.25, KEY_V, "v", 'v'),
    alpha_key(4, 6.25, KEY_B, "b", 'b'),
    alpha_key(4, 7.25, KEY_N, "n", 'n'),
    alpha_key(4, 8.25, KEY_M, "m", 'm'),
    dual_key(4, 9.25, 1.0, KEY_COMMA, ",", "<"),
    dual_key(4, 10.25, 1.0, KEY_DOT, ".", ">"),
    dual_key(4, 11.25, 1.0, KEY_SLASH, "/", "?"),
    mod_key(4, 12.25, 2.75, ModKey::RightShift),
    act_key(4, NAV_CLUSTER_X_U + 1.0, 1.0, KEY_UP, "↑", true),
    // ==================== Row 5: 平台底行 + Left/Down/Right (11 键) ====================
    BOTTOM_ROW[0], BOTTOM_ROW[1], BOTTOM_ROW[2], BOTTOM_ROW[3],
    BOTTOM_ROW[4], BOTTOM_ROW[5], BOTTOM_ROW[6], BOTTOM_ROW[7],
    act_key(5, NAV_CLUSTER_X_U, 1.0, KEY_LEFT, "←", true),
    act_key(5, NAV_CLUSTER_X_U + 1.0, 1.0, KEY_DOWN, "↓", true),
    act_key(5, NAV_CLUSTER_X_U + 2.0, 1.0, KEY_RIGHT, "→", true),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyboardHit {
    HeaderDrag,
    CloseBtn,
    ZoomOutBtn,
    ZoomResetBtn,
    ZoomInBtn,
    SwitchMouseBtn,
    SwitchAgentBtn,
    SwitchNineGridBtn,
    SettingsBtn,
    ResizeHandle,
    Shortcut(usize),
    Key(usize),
    Background,
}

#[derive(Debug, Clone)]
pub struct KeyboardLayout {
    pub scale: f32,
    pub width: u32,
    pub height: u32,
    pub header_h: f64,
    pub close_btn: (f64, f64, f64, f64),
    pub zoom_in_btn: (f64, f64, f64, f64),
    pub zoom_reset_btn: (f64, f64, f64, f64),
    pub zoom_out_btn: (f64, f64, f64, f64),
    pub switch_mouse_btn: Option<(f64, f64, f64, f64)>,
    pub switch_agent_btn: Option<(f64, f64, f64, f64)>,
    pub switch_nine_grid_btn: Option<(f64, f64, f64, f64)>,
    pub nine_grid_active: bool,
    pub settings_btn: Option<(f64, f64, f64, f64)>,
    pub resize_handle: (f64, f64, f64, f64),
    pub shortcut_rects: Vec<(f64, f64, f64, f64)>,
    pub key_rects: [(f64, f64, f64, f64); 87],
    pub key_gap_x: f64,
    pub key_gap_y: f64,
}

impl KeyboardLayout {
    pub fn compute(scale: f32, shortcut_count: usize, show_mouse_switch: bool) -> Self {
        let sc = scale.clamp(KB_MIN_SCALE, KB_MAX_SCALE);
        let s = sc as f64;

        let pad_x = (11.0 * s).round().max(6.0);
        let unit_w = BASE_UNIT_W * s;
        let unit_h = BASE_UNIT_H * s;
        let key_gap_x = (3.6 * s).clamp(2.0, 6.5);
        let key_gap_y = (3.6 * s).clamp(2.0, 6.5);

        // 主体有效键区净宽（最右侧键去除尾部多余 key_gap_x，保证左右边距完全对称）
        let grid_span_w = TOTAL_KEY_UNITS * unit_w - key_gap_x;
        let total_w_f = (pad_x * 2.0 + grid_span_w).round();

        // 统一三合一输入工作台极简顶栏：左侧 [✦ Agent | 九宫格 | 全键盘] 分段胶囊，右侧 [🖱] [⚙] [✕]
        let hs = s.clamp(0.62, 1.26);
        let header_h = (35.0 * hs).round().max(24.0);
        let hb_y = 4.0 * hs.min(1.0);
        let hb_h = (header_h - hb_y * 2.0).max(16.0);
        let hb_gap = (3.5 * hs).round().max(2.5);

        let close_w = (27.0 * hs).round().max(18.0);
        let close_x = total_w_f - pad_x - close_w;
        let close_btn = (close_x, hb_y, close_w, hb_h);

        let offscreen = (-100.0, -100.0, 0.0, 0.0);
        let zoom_in_btn = offscreen;
        let zoom_reset_btn = offscreen;
        let zoom_out_btn = offscreen;

        let st_w = (27.0 * hs).round().max(18.0);
        let st_x = close_x - hb_gap - st_w;
        let settings_btn = Some((st_x, hb_y, st_w, hb_h));

        let switch_mouse_btn = if show_mouse_switch {
            let sw_w = (28.0 * hs).round().max(18.0);
            Some((st_x - hb_gap - sw_w, hb_y, sw_w, hb_h))
        } else {
            None
        };

        // 常用快捷键栏
        let mut shortcut_rects = Vec::with_capacity(shortcut_count);
        let frow_y = if shortcut_count > 0 {
            let sc_y = header_h + (3.0 * s).round().max(2.0);
            let sc_h = (31.0 * s.clamp(0.75, 1.45)).round();
            let sc_gap = (4.5 * s).clamp(2.5, 7.5);
            let single_w = if shortcut_count > 1 {
                (grid_span_w - sc_gap * ((shortcut_count - 1) as f64)) / (shortcut_count as f64)
            } else {
                grid_span_w
            };
            for i in 0..shortcut_count {
                let rx = pad_x + (i as f64) * (single_w + sc_gap);
                shortcut_rects.push((rx, sc_y, single_w.max(18.0), sc_h));
            }
            sc_y + sc_h + (7.0 * s).round().max(4.0)
        } else {
            header_h + (5.0 * s).round().max(3.0)
        };

        // Row 0 (F 功能键行) 与 Rows 1..5 (主键盘 5 行)
        let frow_pitch_h = (unit_h * 0.86).round();
        let frow_key_h = (frow_pitch_h - key_gap_y).max(14.0);
        let frow_sep = (5.5 * s).round().max(3.0);
        let main_y0 = frow_y + frow_pitch_h + frow_sep;
        let main_key_h = (unit_h - key_gap_y).max(15.0);

        let mut key_rects = [(0.0, 0.0, 0.0, 0.0); 87];
        for (idx, spec) in KEYS_87.iter().enumerate() {
            let rx = pad_x + spec.x_u * unit_w;
            let rw = (spec.w_u * unit_w - key_gap_x).max(12.0);
            let (ry, rh) = if spec.row == 0 {
                (frow_y, frow_key_h)
            } else {
                let r_idx = (spec.row - 1) as f64;
                (main_y0 + r_idx * unit_h, main_key_h)
            };
            key_rects[idx] = (rx, ry, rw, rh);
        }

        let keys_bottom = main_y0 + 4.0 * unit_h + main_key_h;
        // 底部留出专属缩放抓手边裙，确保右下角拖拽手柄与 [→] 方向键完全无重叠
        let footer_skirt = (16.0 * s.clamp(0.88, 1.25)).round().max(14.0);
        let total_h_f = (keys_bottom + footer_skirt).round();

        let grip_w = (32.0 * s.clamp(0.88, 1.30)).round().max(26.0);
        let resize_handle = (
            total_w_f - grip_w,
            keys_bottom + 1.0,
            grip_w,
            (total_h_f - (keys_bottom + 1.0)).max(13.0),
        );

        Self {
            scale: sc,
            width: (total_w_f as u32).max(320),
            height: (total_h_f as u32).max(160),
            header_h,
            close_btn,
            zoom_in_btn,
            zoom_reset_btn,
            zoom_out_btn,
            switch_mouse_btn,
            switch_agent_btn: None,
            switch_nine_grid_btn: None,
            nine_grid_active: false,
            settings_btn,
            resize_handle,
            shortcut_rects,
            key_rects,
            key_gap_x,
            key_gap_y,
        }
    }

    pub fn with_agent_switch(mut self, show_agent_switch: bool) -> Self {
        if show_agent_switch {
            let s = self.scale as f64;
            let hs = s.clamp(0.62, 1.26);
            let pad_x = (11.0 * s).round().max(6.0);
            let hb_y = 4.0 * hs.min(1.0);
            let hb_h = (self.header_h - hb_y * 2.0).max(16.0);
            let seg_x = (pad_x + 23.0 * hs).round();
            let w_ag = (56.0 * hs).round();
            self.switch_agent_btn = Some((seg_x + 2.0, hb_y + 1.5, w_ag, (hb_h - 3.0).max(14.0)));
        }
        self
    }

    pub fn with_nine_grid_switch(mut self, show_nine_grid: bool, active: bool) -> Self {
        self.nine_grid_active = active;
        if show_nine_grid {
            let s = self.scale as f64;
            let hs = s.clamp(0.62, 1.26);
            let pad_x = (11.0 * s).round().max(6.0);
            let hb_y = 4.0 * hs.min(1.0);
            let hb_h = (self.header_h - hb_y * 2.0).max(16.0);
            let seg_x = (pad_x + 23.0 * hs).round();
            let w_ag = if self.switch_agent_btn.is_some() {
                (56.0 * hs).round() + 2.0
            } else {
                0.0
            };
            let w_t9 = (48.0 * hs).round();
            self.switch_nine_grid_btn =
                Some((seg_x + 2.0 + w_ag, hb_y + 1.5, w_t9, (hb_h - 3.0).max(14.0)));
        }
        self
    }

    pub fn with_settings(mut self, show_settings: bool) -> Self {
        if !show_settings {
            self.settings_btn = None;
        }
        self
    }

    /// 根据当前屏幕分辨率安全钳制缩放倍率，确保键盘永远不会超出屏幕可见区域
    pub fn clamp_scale_for_screen(
        desired_scale: f32,
        screen_w: u32,
        screen_h: u32,
        shortcut_count: usize,
        show_mouse_switch: bool,
    ) -> f32 {
        let mut s = desired_scale.clamp(KB_MIN_SCALE, KB_MAX_SCALE);
        let avail_w = (screen_w.saturating_sub(12)).max(340);
        let avail_h = (screen_h.saturating_sub(12)).max(180);

        // 若目标尺寸超出屏幕宽高，按比例精确收敛
        for _ in 0..4 {
            let probe = Self::compute(s, shortcut_count, show_mouse_switch);
            if probe.width <= avail_w && probe.height <= avail_h {
                break;
            }
            let rw = (avail_w as f32) / (probe.width as f32);
            let rh = (avail_h as f32) / (probe.height as f32);
            s = (s * rw.min(rh) * 0.995).max(KB_MIN_SCALE);
        }
        s.clamp(KB_MIN_SCALE, KB_MAX_SCALE)
    }

    /// 根据拖拽目标宽度反推缩放倍率
    pub fn scale_from_target_width(
        target_w: f64,
        screen_w: u32,
        screen_h: u32,
        shortcut_count: usize,
        show_mouse_switch: bool,
    ) -> f32 {
        let unit_total = 22.0 + TOTAL_KEY_UNITS * BASE_UNIT_W - 3.6;
        let raw = (target_w / unit_total) as f32;
        Self::clamp_scale_for_screen(raw, screen_w, screen_h, shortcut_count, show_mouse_switch)
    }

    pub fn hit_test(&self, lx: f64, ly: f64) -> KeyboardHit {
        if point_in_rect(lx, ly, self.close_btn) {
            return KeyboardHit::CloseBtn;
        }
        if point_in_rect(lx, ly, self.zoom_in_btn) {
            return KeyboardHit::ZoomInBtn;
        }
        if point_in_rect(lx, ly, self.zoom_reset_btn) {
            return KeyboardHit::ZoomResetBtn;
        }
        if point_in_rect(lx, ly, self.zoom_out_btn) {
            return KeyboardHit::ZoomOutBtn;
        }
        if let Some(sw_rect) = self.switch_mouse_btn {
            if point_in_rect(lx, ly, sw_rect) {
                return KeyboardHit::SwitchMouseBtn;
            }
        }
        if let Some(ag_rect) = self.switch_agent_btn {
            if point_in_rect(lx, ly, ag_rect) {
                return KeyboardHit::SwitchAgentBtn;
            }
        }
        if let Some(t9_rect) = self.switch_nine_grid_btn {
            if point_in_rect(lx, ly, t9_rect) {
                return KeyboardHit::SwitchNineGridBtn;
            }
        }
        if let Some(st_rect) = self.settings_btn {
            if point_in_rect(lx, ly, st_rect) {
                return KeyboardHit::SettingsBtn;
            }
        }
        if ly <= self.header_h {
            return KeyboardHit::HeaderDrag;
        }

        // 常用快捷键栏精确命中与轻微缝隙吸附
        for (idx, &r) in self.shortcut_rects.iter().enumerate() {
            if point_in_rect_expanded(lx, ly, r, 1.5, 1.5) {
                return KeyboardHit::Shortcut(idx);
            }
        }

        // 87 键键帽优先精确命中
        for (idx, &r) in self.key_rects.iter().enumerate() {
            if point_in_rect(lx, ly, r) {
                return KeyboardHit::Key(idx);
            }
        }

        // 右下角无重叠缩放抓手（还兼容右侧底部外边框 12px 容差，绝不侵占 [→] 键）
        if point_in_rect_expanded(lx, ly, self.resize_handle, 4.0, 2.0)
            || (lx >= (self.width as f64 - 12.0) && ly >= (self.height as f64 - 28.0))
        {
            return KeyboardHit::ResizeHandle;
        }

        // 键缝微容差归属最近键帽（手指点在两键 2px 缝隙中间时自动吸附到更近的键，但空白区如方向键上方绝不误触）
        let tol_x = self.key_gap_x * 0.52;
        let tol_y = self.key_gap_y * 0.52;
        let mut best_key: Option<(usize, f64)> = None;
        for (idx, &r) in self.key_rects.iter().enumerate() {
            if point_in_rect_expanded(lx, ly, r, tol_x, tol_y) {
                let cx = r.0 + r.2 * 0.5;
                let cy = r.1 + r.3 * 0.5;
                let d2 = (lx - cx).powi(2) + (ly - cy).powi(2);
                if best_key.map_or(true, |(_, bd)| d2 < bd) {
                    best_key = Some((idx, d2));
                }
            }
        }
        if let Some((idx, _)) = best_key {
            return KeyboardHit::Key(idx);
        }

        KeyboardHit::Background
    }
}

fn point_in_rect(x: f64, y: f64, r: (f64, f64, f64, f64)) -> bool {
    x >= r.0 && x <= r.0 + r.2 && y >= r.1 && y <= r.1 + r.3
}

fn point_in_rect_expanded(x: f64, y: f64, r: (f64, f64, f64, f64), ex: f64, ey: f64) -> bool {
    x >= r.0 - ex && x <= r.0 + r.2 + ex && y >= r.1 - ey && y <= r.1 + r.3 + ey
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tkl_87_keys_count_and_row_distribution_are_exact() {
        assert_eq!(KEYS_87.len(), 87);
        let row_counts: Vec<usize> = (0..=5)
            .map(|r| KEYS_87.iter().filter(|k| k.row == r).count())
            .collect();
        // 标准 87 键每行键数: 16 + 17 + 17 + 13 + 13 + 11 = 87
        assert_eq!(row_counts, vec![16, 17, 17, 13, 13, 11]);
    }

    #[test]
    fn bottom_row_follows_platform_key_order_and_fills_the_main_block() {
        #[cfg(target_os = "macos")]
        let expected = [
            KEY_FN, KEY_LEFTCTRL, KEY_LEFTALT, KEY_LEFTMETA, KEY_SPACE,
            KEY_RIGHTMETA, KEY_RIGHTALT, KEY_RIGHTCTRL,
        ];
        #[cfg(target_os = "linux")]
        let expected = [
            KEY_LEFTCTRL, KEY_LEFTMETA, KEY_LEFTALT, KEY_SPACE, KEY_RIGHTALT,
            KEY_RIGHTMETA, KEY_COMPOSE, KEY_RIGHTCTRL,
        ];
        let mut x = 0.0;
        let mut bottom = KEYS_87.iter().filter(|k| k.row == 5 && k.x_u < NAV_CLUSTER_X_U);
        for code in expected {
            let spec = bottom.next().unwrap();
            assert_eq!(spec.keycode, code);
            assert_eq!(spec.x_u, x);
            x += spec.w_u;
        }
        assert!(bottom.next().is_none());
        assert_eq!(x, 15.0);
    }

    #[test]
    fn modifier_sides_have_independent_tap_lock_and_cancel_states() {
        let now = Instant::now();
        for (left, right, mask) in [
            (ModKey::LeftShift, ModKey::RightShift, MOD_SHIFT),
            (ModKey::LeftCtrl, ModKey::RightCtrl, MOD_CTRL),
            (ModKey::LeftAlt, ModKey::RightAlt, MOD_ALT),
            (ModKey::LeftSuper, ModKey::RightSuper, MOD_SUPER),
        ] {
            let mut bank = ModifierBank::default();
            bank.on_mod_press(right);
            assert_eq!(bank.visual_state(left), (false, StickyState::Off));
            assert_eq!(bank.held_modifiers().depressed_mask(), mask);
            assert_eq!(bank.is_shift_active(), mask == MOD_SHIFT);
            bank.on_mod_release(right, now);
            assert_eq!(bank.active_summary(), right.badge_name());
            assert_eq!(bank.held_modifiers().depressed_mask(), 0);
            assert_eq!(bank.effective_modifiers().depressed_mask(), mask);
            assert_eq!(bank.is_shift_active(), mask == MOD_SHIFT);

            // 左右各点一次不能互相触发双击锁定。
            bank.on_mod_press(left);
            bank.on_mod_release(left, now + Duration::from_millis(50));
            assert_eq!(bank.visual_state(left), (false, StickyState::OneShot));
            assert_eq!(bank.visual_state(right), (false, StickyState::OneShot));
            bank.on_mod_press(right);
            bank.on_mod_release(right, now + Duration::from_millis(100));
            bank.consume_after_normal_key();
            assert_eq!(bank.visual_state(left), (false, StickyState::Off));
            assert_eq!(bank.visual_state(right), (false, StickyState::Locked));

            bank.on_mod_press(left);
            bank.on_mod_cancel(left);
            assert_eq!(bank.active_summary(), right.badge_name());
            bank.on_mod_press(right);
            bank.on_mod_release(right, now + Duration::from_millis(200));
            assert!(!bank.has_any_active());
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn keyboard_holding_fn_to_preview_does_not_latch_it() {
        let mut bank = ModifierBank::default();
        let f1 = KEYS_87[1];
        bank.on_mod_press(ModKey::Fn);
        assert_eq!(bank.resolved_key(f1).keycode, KEY_F1);
        bank.on_mod_release(ModKey::Fn, Instant::now() + Duration::from_secs(1));
        assert!(!bank.has_any_active());
        assert_eq!(bank.resolved_key(f1).keycode, mac_keys::KEY_BRIGHTNESSDOWN);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn keyboard_linux_function_row_sends_original_keys() {
        let bank = ModifierBank::default();
        for &key in KEYS_87.iter().filter(|key| key.kind == KeyKind::Function) {
            let (mods, output) = bank.key_press(key);
            assert_eq!(output.keycode, key.keycode);
            assert_eq!(mods.depressed_mask(), 0);
            assert!(!output.repeatable);
        }
    }

    #[test]
    fn keyboard_layout_scales_cleanly_with_disjoint_zones() {
        for &scale in &[KB_MIN_SCALE, 1.0, 1.55, KB_MAX_SCALE] {
            let layout = KeyboardLayout::compute(scale, 10, true);
            assert!(layout.width >= 320);
            assert!(layout.height >= 160);
            assert_eq!(layout.shortcut_rects.len(), 10);

            // 验证全部 87 个键帽互不重叠且中心点命中各自索引
            for i in 0..87 {
                let a = layout.key_rects[i];
                let cx = a.0 + a.2 * 0.5;
                let cy = a.1 + a.3 * 0.5;
                assert_eq!(
                    layout.hit_test(cx, cy),
                    KeyboardHit::Key(i),
                    "key {} center hit mismatch at scale {}",
                    KEYS_87[i].primary,
                    scale
                );
                for j in (i + 1)..87 {
                    let b = layout.key_rects[j];
                    let overlap_x = a.0 < b.0 + b.2 - 0.1 && b.0 < a.0 + a.2 - 0.1;
                    let overlap_y = a.1 < b.1 + b.3 - 0.1 && b.1 < a.1 + a.3 - 0.1;
                    assert!(
                        !(overlap_x && overlap_y),
                        "keys {} and {} overlap at scale {}",
                        KEYS_87[i].primary,
                        KEYS_87[j].primary,
                        scale
                    );
                }
            }

            // 验证快捷键栏全部命中且右下角缩放手柄不遮挡 [→] 右方向键
            for i in 0..10 {
                let sr = layout.shortcut_rects[i];
                assert_eq!(
                    layout.hit_test(sr.0 + sr.2 * 0.5, sr.1 + sr.3 * 0.5),
                    KeyboardHit::Shortcut(i)
                );
            }

            let right_arrow = layout.key_rects[86];
            assert_eq!(KEYS_87[86].keycode, KEY_RIGHT);
            assert_eq!(
                layout.hit_test(
                    right_arrow.0 + right_arrow.2 * 0.9,
                    right_arrow.1 + right_arrow.3 * 0.9
                ),
                KeyboardHit::Key(86)
            );

            let rh = layout.resize_handle;
            assert_eq!(
                layout.hit_test(rh.0 + rh.2 * 0.5, rh.1 + rh.3 * 0.5),
                KeyboardHit::ResizeHandle
            );
        }
    }

    #[test]
    fn modifier_bank_supports_oneshot_doubletap_lock_and_multitouch_hold() {
        let mut bank = ModifierBank::default();
        let t0 = Instant::now();

        // 1. 单指轻点 Shift -> OneShot
        bank.on_mod_press(ModKey::LeftShift);
        assert!(bank.is_shift_active());
        bank.on_mod_release(ModKey::LeftShift, t0 + Duration::from_millis(60));
        assert_eq!(bank.visual_state(ModKey::LeftShift), (false, StickyState::OneShot));
        assert_eq!(bank.effective_modifiers().depressed_mask(), MOD_SHIFT);

        // 按一次普通键后 OneShot 自动解除
        bank.consume_after_normal_key();
        assert_eq!(bank.visual_state(ModKey::LeftShift), (false, StickyState::Off));
        assert_eq!(bank.effective_modifiers().depressed_mask(), 0);

        // 2. 双击 Ctrl -> Locked，再点一次解除
        let t1 = t0 + Duration::from_millis(500);
        bank.on_mod_press(ModKey::LeftCtrl);
        bank.on_mod_release(ModKey::LeftCtrl, t1 + Duration::from_millis(40));
        assert_eq!(bank.visual_state(ModKey::LeftCtrl), (false, StickyState::OneShot));

        bank.on_mod_press(ModKey::LeftCtrl);
        bank.on_mod_release(ModKey::LeftCtrl, t1 + Duration::from_millis(220));
        assert_eq!(bank.visual_state(ModKey::LeftCtrl), (false, StickyState::Locked));

        // Locked 状态下按普通键保持不释放
        bank.consume_after_normal_key();
        assert_eq!(bank.visual_state(ModKey::LeftCtrl), (false, StickyState::Locked));

        // 再点一次解除 Locked
        bank.on_mod_press(ModKey::LeftCtrl);
        bank.on_mod_release(ModKey::LeftCtrl, t1 + Duration::from_millis(900));
        assert_eq!(bank.visual_state(ModKey::LeftCtrl), (false, StickyState::Off));

        // 3. 双指按住 Alt + 按普通键 + 松开 Alt -> 立即释放不进粘滞
        bank.on_mod_press(ModKey::LeftAlt);
        assert_eq!(bank.held_modifiers().depressed_mask(), MOD_ALT);
        bank.consume_after_normal_key();
        bank.on_mod_release(ModKey::LeftAlt, t1 + Duration::from_millis(1100));
        assert_eq!(bank.visual_state(ModKey::LeftAlt), (false, StickyState::Off));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn all_87_evdev_keycodes_are_mapped_and_valid_in_xkb_keymap() {
        use std::io::Write;
        use std::process::{Command, Stdio};

        // 1. 全部 87 个按键的 XKB keycode (evdev + 8) 均在 FULL_87_XKB_KEYMAP 中显式声明
        for spec in KEYS_87.iter() {
            let xkb_code = spec.keycode + 8;
            let pattern = format!("= {};", xkb_code);
            assert!(
                FULL_87_XKB_KEYMAP.contains(&pattern),
                "missing XKB keycode {} for key {}",
                xkb_code,
                spec.primary
            );
        }

        // 2. 若系统存在 xkbcomp，直接验证 FULL_87_XKB_KEYMAP 编译为零错误 XKM
        if std::path::Path::new("/usr/bin/xkbcomp").exists() {
            let mut child = Command::new("/usr/bin/xkbcomp")
                .args(["-xkb", "-", "-o", "-"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("failed to spawn xkbcomp");
            if let Some(mut stdin) = child.stdin.take() {
                stdin
                    .write_all(FULL_87_XKB_KEYMAP.as_bytes())
                    .expect("failed to write keymap to xkbcomp");
            }
            let out = child.wait_with_output().expect("xkbcomp wait failed");
            assert!(
                out.status.success(),
                "xkbcomp rejected FULL_87_XKB_KEYMAP: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn all_87_evdev_keycodes_are_mapped_to_macos_cg_keycodes() {
        for spec in KEYS_87.iter() {
            assert!(
                evdev_to_macos_keycode(spec.keycode).is_some(),
                "missing macOS CGKeyCode mapping for key {} (evdev {})",
                spec.primary,
                spec.keycode
            );
        }
        for (label, cg) in [
            ("F13", 0x69), ("F14", 0x6b), ("F15", 0x71), ("Help", 0x72),
            ("Delete ⌫", 0x33), ("⌦ Del", 0x75), ("Return ↩", 0x24), ("fn", 0x3f),
        ] {
            let spec = KEYS_87.iter().find(|k| k.primary == label).unwrap();
            assert_eq!(evdev_to_macos_keycode(spec.keycode), Some(cg));
        }
    }
}
