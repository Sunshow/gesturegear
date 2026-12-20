use crate::modes::ModeId;
use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// 悬浮球直径（逻辑像素）
    pub ball_diameter: u32,
    /// 闲置时透明度 (0.15 ~ 1.0)
    pub idle_opacity: f32,
    /// 进入闲置半透明状态的等待毫秒数
    pub idle_timeout_ms: u64,
    /// 长按展开环形轮盘菜单的触发时间（毫秒）
    pub long_press_ms: u64,
    /// 判定拖动悬浮球的位移阈值（逻辑像素）
    pub drag_threshold_px: f64,
    /// 松手后靠近屏幕边缘时是否自动贴边吸附（屏幕中间区域自由停放）
    pub edge_snap: bool,
    /// 触发边缘自动吸附的距离阈值（逻辑像素，仅拖到距边缘该距离内才吸附）
    pub edge_snap_distance_px: i32,
    /// 点击循环切换的形态列表（可选: "ball", "mouse", "keyboard"）
    pub modes: Vec<ModeId>,
    /// 虚拟触控板配置
    pub trackpad: TrackpadConfig,
    /// 悬浮 87 键虚拟键盘配置
    pub keyboard: KeyboardConfig,
    /// 环形轮盘菜单配置
    pub radial: RadialConfig,
    /// 主题配色配置
    pub theme: ThemeConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct KeyboardConfig {
    /// 虚拟键盘默认缩放倍率 (0.55 ~ 1.90)
    pub scale: f32,
    /// 点击顶部 [-]/[+] 时的单步缩放变化量
    pub scale_step: f32,
    /// 长按按键首次触发连发的延迟毫秒数
    pub repeat_delay_ms: u64,
    /// 连发触发间隔毫秒数
    pub repeat_interval_ms: u64,
    /// 键盘顶部常用快捷键栏（留空数组则隐藏快捷键栏）
    pub shortcuts: Vec<ShortcutItemConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShortcutItemConfig {
    /// 快捷键按钮显示标签（如 "复制 ^C"、"粘贴 ^V"）
    pub label: String,
    /// 动作类型（与 radial.items 相同：copy, paste, cut, select_all, undo, redo, save, find, new_tab, close_tab, key:CTRL+SHIFT+T, exec:命令）
    pub action: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TrackpadConfig {
    pub width: u32,
    pub height: u32,
    pub sensitivity: f64,
    pub acceleration: f64,
    pub scroll_speed: f64,
    pub natural_scroll: bool,
    /// 右侧单指滚轮条宽度（逻辑像素）
    pub scroll_strip_width: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RadialConfig {
    /// 轮盘外半径（逻辑像素）
    pub outer_radius: f32,
    /// 轮盘内死区半径（逻辑像素，手指在此范围内松手则保持菜单展开等待点选）
    pub inner_radius: f32,
    /// 轮盘菜单项
    pub items: Vec<RadialItemConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RadialItemConfig {
    /// 显示文字（建议 2~4 个字，如 "复制"、"粘贴"）
    pub label: String,
    /// 动作类型：
    /// 内置: "copy", "paste", "cut", "select_all", "right_click", "middle_click",
    ///      "undo", "redo", "close_window"
    /// 自定义快捷键: "key:CTRL+SHIFT+T"
    /// 自定义命令: "exec:clipgear"
    pub action: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeConfig {
    /// 是否尝试自动读取当前桌面（Waybar）配色以保持视觉统一
    pub auto_waybar_theme: bool,
    /// 背景主色 (#RRGGBB)
    pub bg_hex: String,
    /// 前景文字/图标色 (#RRGGBB)
    pub fg_hex: String,
    /// 强调色 (#RRGGBB)
    pub accent_hex: String,
    /// 背景不透明度 (0.5 ~ 0.98)
    pub panel_alpha: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct RgbaColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl RgbaColor {
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub fn with_alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }

    pub fn scale_alpha(self, factor: f32) -> Self {
        let a = ((self.a as f32) * factor.clamp(0.0, 1.0)).round() as u8;
        Self { a, ..self }
    }

    pub fn parse_hex(hex: &str, alpha: u8) -> Option<Self> {
        let s = hex.trim().trim_start_matches('#');
        if s.len() == 6 {
            let r = u8::from_str_radix(&s[0..2], 16).ok()?;
            let g = u8::from_str_radix(&s[2..4], 16).ok()?;
            let b = u8::from_str_radix(&s[4..6], 16).ok()?;
            Some(Self::new(r, g, b, alpha))
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ResolvedPalette {
    pub bg: RgbaColor,
    pub fg: RgbaColor,
    pub accent: RgbaColor,
}

/// 持久化位置与缩放状态 (~/.local/state/gesturegear/state.toml)
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PersistentState {
    pub ball_x: Option<i32>,
    pub ball_y: Option<i32>,
    pub trackpad_x: Option<i32>,
    pub trackpad_y: Option<i32>,
    pub keyboard_x: Option<i32>,
    pub keyboard_y: Option<i32>,
    pub keyboard_scale: Option<f32>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            ball_diameter: 54,
            idle_opacity: 0.68,
            idle_timeout_ms: 3000,
            long_press_ms: 320,
            drag_threshold_px: 7.0,
            edge_snap: true,
            edge_snap_distance_px: 42,
            modes: vec![ModeId::Ball, ModeId::Mouse, ModeId::Keyboard],
            trackpad: TrackpadConfig::default(),
            keyboard: KeyboardConfig::default(),
            radial: RadialConfig::default(),
            theme: ThemeConfig::default(),
        }
    }
}

impl Default for TrackpadConfig {
    fn default() -> Self {
        Self {
            width: 376,
            height: 276,
            sensitivity: 2.25,
            acceleration: 0.65,
            scroll_speed: 1.0,
            natural_scroll: true,
            scroll_strip_width: 38.0,
        }
    }
}

impl Default for KeyboardConfig {
    fn default() -> Self {
        Self {
            scale: 1.0,
            scale_step: 0.10,
            repeat_delay_ms: 380,
            repeat_interval_ms: 55,
            shortcuts: vec![
                ShortcutItemConfig {
                    label: "复制 ^C".into(),
                    action: "copy".into(),
                },
                ShortcutItemConfig {
                    label: "粘贴 ^V".into(),
                    action: "paste".into(),
                },
                ShortcutItemConfig {
                    label: "剪切 ^X".into(),
                    action: "cut".into(),
                },
                ShortcutItemConfig {
                    label: "全选 ^A".into(),
                    action: "select_all".into(),
                },
                ShortcutItemConfig {
                    label: "撤销 ^Z".into(),
                    action: "undo".into(),
                },
                ShortcutItemConfig {
                    label: "重做 ^Y".into(),
                    action: "redo".into(),
                },
                ShortcutItemConfig {
                    label: "保存 ^S".into(),
                    action: "save".into(),
                },
                ShortcutItemConfig {
                    label: "查找 ^F".into(),
                    action: "find".into(),
                },
                ShortcutItemConfig {
                    label: "新页 ^T".into(),
                    action: "new_tab".into(),
                },
                ShortcutItemConfig {
                    label: "关页 ^W".into(),
                    action: "close_tab".into(),
                },
            ],
        }
    }
}

impl Default for RadialConfig {
    fn default() -> Self {
        Self {
            outer_radius: 136.0,
            inner_radius: 36.0,
            items: vec![
                RadialItemConfig {
                    label: "复制".into(),
                    action: "copy".into(),
                },
                RadialItemConfig {
                    label: "粘贴".into(),
                    action: "paste".into(),
                },
                RadialItemConfig {
                    label: "右键".into(),
                    action: "right_click".into(),
                },
                RadialItemConfig {
                    label: "全选".into(),
                    action: "select_all".into(),
                },
                RadialItemConfig {
                    label: "剪切".into(),
                    action: "cut".into(),
                },
                RadialItemConfig {
                    label: "撤销".into(),
                    action: "undo".into(),
                },
            ],
        }
    }
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self {
            auto_waybar_theme: true,
            bg_hex: "#0b192c".into(),
            fg_hex: "#f6dcac".into(),
            accent_hex: "#faa968".into(),
            panel_alpha: 0.92,
        }
    }
}

impl AppConfig {
    pub fn config_path(custom: Option<&str>) -> PathBuf {
        if let Some(p) = custom {
            return PathBuf::from(p);
        }
        let base = env::var("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| {
                let home = env::var("HOME").unwrap_or_else(|_| ".".into());
                PathBuf::from(home).join(".config")
            });
        base.join("gesturegear").join("config.toml")
    }

    pub fn load_or_create(custom: Option<&str>) -> Self {
        const CONFIG_HEADER: &str = "# GestureGear 配置文件\n\
            # modes 可选: \"ball\", \"mouse\", \"keyboard\"\n\
            # radial.items 与 keyboard.shortcuts 动作支持: copy, paste, cut, select_all, right_click, middle_click, undo, redo, save, find, new_tab, close_tab, close_window, key:CTRL+C, exec:命令\n\n";

        let path = Self::config_path(custom);
        if path.exists() {
            match fs::read_to_string(&path) {
                Ok(raw) => match toml::from_str::<AppConfig>(&raw) {
                    Ok(mut cfg) => {
                        // 自动升级 v0.1.0 自动生成的旧版配置（当时 keyboard 尚未启用而未写入默认 modes）
                        if raw.contains("(\"keyboard\" 为预留扩展)") {
                            if !cfg.modes.contains(&ModeId::Keyboard) {
                                cfg.modes.push(ModeId::Keyboard);
                            }
                            if let Ok(serialized) = toml::to_string_pretty(&cfg) {
                                let _ = fs::write(&path, format!("{}{}", CONFIG_HEADER, serialized));
                            }
                        }
                        return cfg;
                    }
                    Err(e) => {
                        eprintln!(
                            "[gesturegear] 解析配置文件 {} 失败 ({}), 使用默认配置",
                            path.display(),
                            e
                        );
                    }
                },
                Err(e) => {
                    eprintln!(
                        "[gesturegear] 读取配置文件 {} 失败 ({}), 使用默认配置",
                        path.display(),
                        e
                    );
                }
            }
        } else {
            let cfg = Self::default();
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if let Ok(serialized) = toml::to_string_pretty(&cfg) {
                let _ = fs::write(&path, format!("{}{}", CONFIG_HEADER, serialized));
            }
            return cfg;
        }
        Self::default()
    }

    pub fn resolve_palette(&self) -> ResolvedPalette {
        let alpha_u8 = (self.theme.panel_alpha.clamp(0.35, 1.0) * 255.0).round() as u8;
        let mut bg = RgbaColor::parse_hex(&self.theme.bg_hex, alpha_u8)
            .unwrap_or(RgbaColor::new(11, 25, 44, alpha_u8));
        let mut fg = RgbaColor::parse_hex(&self.theme.fg_hex, 255)
            .unwrap_or(RgbaColor::new(246, 220, 172, 255));
        let mut accent = RgbaColor::parse_hex(&self.theme.accent_hex, 255)
            .unwrap_or(RgbaColor::new(250, 169, 104, 255));

        if self.theme.auto_waybar_theme {
            if let Some((w_bg, w_fg, w_acc)) = detect_waybar_colors(alpha_u8) {
                bg = w_bg;
                fg = w_fg;
                accent = w_acc;
            }
        }

        ResolvedPalette { bg, fg, accent }
    }
}

fn detect_waybar_colors(alpha_u8: u8) -> Option<(RgbaColor, RgbaColor, RgbaColor)> {
    let home = env::var("HOME").ok()?;
    let css_path = PathBuf::from(home)
        .join(".config")
        .join("waybar")
        .join("style.css");
    let raw = fs::read_to_string(css_path).ok()?;
    let win_idx = raw.find("window#waybar")?;
    let block_rest = &raw[win_idx..];
    let end_idx = block_rest.find('}')?;
    let block = &block_rest[..end_idx];

    let mut bg: Option<RgbaColor> = None;
    let mut fg: Option<RgbaColor> = None;
    let mut accent: Option<RgbaColor> = None;

    for line in block.lines() {
        let l = line.trim();
        if let Some(rest) = l.strip_prefix("background-color:") {
            let val = rest.trim().trim_end_matches(';').trim();
            if let Some(inner) = val
                .strip_prefix("rgba(")
                .or_else(|| val.strip_prefix("rgb("))
                .and_then(|s| s.strip_suffix(')'))
            {
                let nums: Vec<&str> = inner.split(',').collect();
                if nums.len() >= 3 {
                    if let (Ok(r), Ok(g), Ok(b)) = (
                        nums[0].trim().parse::<u8>(),
                        nums[1].trim().parse::<u8>(),
                        nums[2].trim().parse::<u8>(),
                    ) {
                        bg = Some(RgbaColor::new(r, g, b, alpha_u8));
                    }
                }
            } else if val.starts_with('#') {
                bg = RgbaColor::parse_hex(val, alpha_u8);
            }
        } else if let Some(rest) = l.strip_prefix("color:") {
            let val = rest.trim().trim_end_matches(';').trim();
            fg = RgbaColor::parse_hex(val, 255);
        } else if l.contains("border") && l.contains('#') {
            if let Some(hash_pos) = l.find('#') {
                let hex_part: String = l[hash_pos..]
                    .chars()
                    .take(7)
                    .collect();
                accent = RgbaColor::parse_hex(&hex_part, 255);
            }
        }
    }

    Some((bg?, fg?, accent?))
}

impl PersistentState {
    fn state_path() -> PathBuf {
        let base = env::var("XDG_STATE_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| {
                let home = env::var("HOME").unwrap_or_else(|_| ".".into());
                PathBuf::from(home).join(".local").join("state")
            });
        base.join("gesturegear").join("state.toml")
    }

    pub fn load() -> Self {
        let path = Self::state_path();
        if let Ok(raw) = fs::read_to_string(path) {
            if let Ok(st) = toml::from_str::<PersistentState>(&raw) {
                return st;
            }
        }
        Self::default()
    }

    pub fn save(&self) {
        let path = Self::state_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(raw) = toml::to_string_pretty(self) {
            let _ = fs::write(path, raw);
        }
    }
}
