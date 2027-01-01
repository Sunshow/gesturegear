use crate::modes::ModeId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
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
    /// 长按展开环形轮盘或打开触控板快捷栏设置的触发时间（毫秒）
    pub long_press_ms: u64,
    /// 判定拖动悬浮球的位移阈值（逻辑像素）
    pub drag_threshold_px: f64,
    /// 松手后靠近屏幕边缘时是否自动贴边吸附（屏幕中间区域自由停放）
    pub edge_snap: bool,
    /// 触发边缘自动吸附的距离阈值（逻辑像素，仅拖到距边缘该距离内才吸附）
    pub edge_snap_distance_px: i32,
    /// 点击切换的形态列表（可选: "ball", "mouse", "keyboard", "nine_grid", "agent"）
    pub modes: Vec<ModeId>,
    /// 启动时自动恢复上次打开的面板形态（由 state.toml 中的 last_mode 记忆）
    pub restore_last_mode: bool,
    /// 启动与后台是否自动检查 GitHub Releases 新版本（默认 true：启动 8 秒后及每 6 小时静默检查）
    pub auto_check_updates: bool,
    /// 单击悬浮球的行为：
    /// - "ring"（默认）: 仿 iOS 小白点，平时仅保留纯净悬浮球，单击展开按场景定制的大扇区快捷环（点完即收），双击秒开/秒关上次面板
    /// - "last"        : 悬浮球态下单击直接打开上次使用的面板；面板态下单击收起回悬浮球
    /// - "cycle"       : 按 modes 顺序循环切换（旧行为）
    pub ball_tap_mode: String,
    /// 默认键盘形态（触控板上的单一键盘切换按钮指向它）："keyboard" = 87 键键盘，"agent" = Agent 键盘
    pub default_keyboard: String,
    /// 虚拟触控板配置
    pub trackpad: TrackpadConfig,
    /// 悬浮 87 键虚拟键盘配置
    pub keyboard: KeyboardConfig,
    /// 手机式九宫格输入法（T9）配置
    pub nine_grid: NineGridConfig,
    /// 无传统按键、全区域可自定义的 AI Agent 键盘配置
    pub agent: AgentConfig,
    /// 环形轮盘菜单配置
    pub radial: RadialConfig,
    /// 智能情境感应浮球与灵动胶囊栏配置（macOS 首期支持）
    pub smart_context: SmartContextConfig,
    /// 手机式底部小白条全局手势（上拉多任务 / 上拉悬停 / 底部左右横滑切桌面）
    pub edge_gesture: EdgeGestureConfig,
    /// 主题配色配置
    pub theme: ThemeConfig,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EdgeGestureConfig {
    /// 是否启用手机式底部边缘手势总开关
    pub enabled: bool,
    /// 是否启用底部小白条手势（上拉多任务 / 上拉悬停 / 底部横滑切桌面）
    pub bottom_enabled: bool,
    /// 是否在屏幕底边常驻显示 iOS 风格半透明视觉小白条（关闭时仅在滑动过程中浮现反馈）
    pub show_home_bar: bool,
    /// 是否仅响应触屏与手写笔事件（false = 触屏与鼠标拖拽均可触发，普通短按自动无损回放点击）
    pub touch_only: bool,
    /// 全屏应用防误触：开启后在全屏窗口下首次底部上拉仅唤醒高亮小白条，2.2 秒内二次上拉才触发动作
    pub fullscreen_double_swipe: bool,
    /// 生效显示器范围："all"（全部屏幕）| "external"（仅外接触控副屏，单屏时自动回退主屏）| "primary"（仅主屏幕）
    pub display_scope: String,
    /// 底部快滑上拉动作："mission_control"（调度中心多窗口）| "app_expose"（当前应用多窗）| "show_desktop"（显示桌面）
    pub swipe_up_action: String,
    /// 底部上拉并停顿（~235ms）动作："app_expose"（应用多窗）| "quick_ring"（原地呼出快捷圆环）| "toggle_panels"（开关上次面板）| "show_desktop"（显示桌面）
    pub swipe_up_hold_action: String,
    /// 底部小白条左右横滑动作："switch_space"（切换左右桌面 Space）| "switch_app"（⌘+Tab 切回上个应用）| "none"（关闭）
    pub bottom_horiz_action: String,
}

impl Default for EdgeGestureConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            bottom_enabled: true,
            show_home_bar: true,
            touch_only: false,
            fullscreen_double_swipe: false,
            display_scope: "all".into(),
            swipe_up_action: "mission_control".into(),
            swipe_up_hold_action: "app_expose".into(),
            bottom_horiz_action: "switch_space".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextActionItemConfig {
    /// 圆环扇区或触控板快捷键的显示短名称
    pub label: String,
    /// 触发动作（支持内置 "ctx:*"、"copy"/"paste"、"key:CMD+SHIFT+."、"submit:..."、"draft:..."、"exec:..."、"seq:..."）
    pub action: String,
    /// 视觉语义配色: "normal" | "primary" | "accent" | "success" | "warning" | "danger"
    #[serde(default = "default_normal_style", skip_serializing_if = "is_normal_style")]
    pub style: String,
}

impl ContextActionItemConfig {
    pub fn new(
        label: impl Into<String>,
        action: impl Into<String>,
        style: impl Into<String>,
    ) -> Self {
        Self {
            label: label.into(),
            action: action.into(),
            style: style.into(),
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_app_scene_icon() -> String {
    "✦".into()
}

fn is_default_app_icon(s: &str) -> bool {
    s.is_empty() || s == "✦"
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomAppSceneConfig {
    /// 场景显示名称（如 "Safari"、"Chrome"、"预览 PDF"、"Cursor"）
    pub name: String,
    /// 匹配的 macOS Bundle ID 或应用名子串（不区分大小写，支持英文逗号分隔多个匹配词，如 "com.apple.safari" 或 "chrome, arc"）
    pub app_match: String,
    /// 是否启用该应用专属场景
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// 轮盘中心圆盘图标字符（默认 "✦"）
    #[serde(default = "default_app_scene_icon", skip_serializing_if = "is_default_app_icon")]
    pub icon: String,
    /// 该应用激活时展开的环状轮盘动作列表
    pub items: Vec<ContextActionItemConfig>,
}

impl Default for CustomAppSceneConfig {
    fn default() -> Self {
        Self {
            name: "自定义应用".into(),
            app_match: String::new(),
            enabled: true,
            icon: default_app_scene_icon(),
            items: vec![
                ContextActionItemConfig::new("📋 复制", "copy", "primary"),
                ContextActionItemConfig::new("📋 粘贴", "paste", "normal"),
                ContextActionItemConfig::new("+ 新页", "new_tab", "accent"),
                ContextActionItemConfig::new("✕ 关页", "close_tab", "danger"),
                ContextActionItemConfig::new("↶ 撤销", "undo", "normal"),
            ],
        }
    }
}

fn default_context_trigger_mode() -> String {
    "calm".into()
}

fn default_theme_preset() -> String {
    "auto".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SmartContextConfig {
    /// 是否启用智能情境感应（Finder 文件/目录、选中文本、输入框聚焦、窗口标题栏分屏控制及自定义应用）
    pub enabled: bool,
    /// 智能情境感知触发呈现方式（三种模式全支持）：
    /// - "calm"（默认推荐）：静默微标球，平时不强弹大环打扰视线，仅浮球心切换情境微标与柔和光圈，点按或外滑浮球即展开情境圆环（删除后 4s 撤销与权限提示仍即时浮现）
    /// - "pill"          ：PopClip 式轻量横向胶囊条，选中文件/划选文字/聚焦输入框时紧贴目标就近浮出单行小巧胶囊条
    /// - "auto"          ：自动展开圆环，感知到情境时自动展开圆环
    #[serde(default = "default_context_trigger_mode")]
    pub trigger_mode: String,
    /// 智能环状轮盘展开位置模式：
    /// - "ball"   （默认 模式 A）：围绕悬浮球自动按屏幕边缘展开 360°/180°/90° 环状扇区
    /// - "cursor" （可选 模式 B）：在手指点击/选中目标附近自适应展开环状扇区
    pub position_mode: String,
    /// 是否启用 Finder（含桌面、文件夹、压缩包、外接卷、废纸篓）情境感应
    pub finder_enabled: bool,
    /// 是否启用全局选中文本情境感应（复制/搜索/发给 Agent）
    pub text_selection_enabled: bool,
    /// 是否启用全局可编辑输入框聚焦感应（粘贴/语音/按需开软键盘/清空）
    pub text_input_enabled: bool,
    /// 是否启用窗口标题栏命中与浮球胶囊分屏/最大化控制
    pub window_control_enabled: bool,
    /// 智能感应环状轮盘缩放倍率 (0.75 ~ 1.50)
    pub scale: f32,
    /// 单独停用的内置细分场景 key 列表（如 ["finder_empty"]）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disabled_scenes: Vec<String>,
    /// 各内置场景的完整自定义扇区动作列表（支持任意自定义快捷键/命令/标签/配色与顺序）
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub scene_items: BTreeMap<String, Vec<ContextActionItemConfig>>,
    /// 用户按应用（Bundle ID / 应用名称）新增的专属感应场景列表
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub app_scenes: Vec<CustomAppSceneConfig>,
    /// 旧版仅保存动作 ID 的场景表（自动向后兼容读取）
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub scenes: BTreeMap<String, Vec<String>>,
}

impl SmartContextConfig {
    pub fn normalized_trigger_mode(&self) -> &'static str {
        match self.trigger_mode.trim().to_ascii_lowercase().as_str() {
            "pill" | "capsule" | "popclip" | "bar" => "pill",
            "auto" | "ring" | "always" => "auto",
            _ => "calm",
        }
    }
}

impl Default for SmartContextConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            trigger_mode: default_context_trigger_mode(),
            position_mode: "ball".into(),
            finder_enabled: true,
            text_selection_enabled: true,
            text_input_enabled: true,
            window_control_enabled: true,
            scale: 1.0,
            disabled_scenes: Vec::new(),
            scene_items: BTreeMap::new(),
            app_scenes: Vec::new(),
            scenes: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentConfig {
    /// Agent 键盘 1.0x 基准宽度（逻辑像素）
    pub width: u32,
    /// Agent 键盘 1.0x 基准高度（逻辑像素）
    pub height: u32,
    /// 初始缩放倍率 (0.60 ~ 1.85)
    pub scale: f32,
    /// 点击顶栏 [-]/[+] 时的单步缩放量
    pub scale_step: f32,
    /// 左侧控制区宽度占比 (0.18 ~ 0.65；若当前预设 left_zone.items 为空则自动隐藏左区并由主区域占满宽度)
    pub left_zone_ratio: f32,
    /// 语音输入触发按键（例如 "RIGHTALT"、"RIGHTSUPER"、"FN"、"FN*2"、"ALT+SPACE" 或任意组合键）
    /// Agent 键盘顶栏的语音按钮以及任意 action = "voice" 的卡片都会发送该按键（默认右 Alt，兼容 fcitx5 vinput）
    pub voice_key: String,
    /// 语音触发交互方式：
    /// - "hold"（默认）：按住开始说话，松开结束录音
    /// - "tap"        ：按一下开始说话（按钮高亮录音态），再按一下结束录音
    pub voice_mode: String,
    /// 长按支持连发的卡片（如上下方向键）的首次连发延迟毫秒数
    pub repeat_delay_ms: u64,
    /// 连发触发间隔毫秒数
    pub repeat_interval_ms: u64,
    /// 右侧滚轮/拨轮区配置（可开关、改宽、改标题、改滚轮或方向键拨轮模式）
    pub scroll_strip: AgentScrollStripConfig,
    /// 可切换的多套 Agent 预设页（每套预设均可独立自定义左侧区域与主工作区的任意多个分区；若仅保留 1 套预设则自动隐藏顶栏预设标签）
    pub profiles: Vec<AgentProfileConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentScrollStripConfig {
    /// 是否启用右侧独立滚轮条（设为 false 则隐藏滚轮条并将空间分配给卡片区）
    pub enabled: bool,
    /// 滚轮条 1.0x 基准宽度（逻辑像素）
    pub width: f64,
    /// 滚轮条顶部显示标题（如 "Diff"、"滚屏"、"选单"）
    pub label: String,
    /// 搓动模式：
    /// - "wheel"   : 连续像素级平滑鼠标滚轮（适合滚屏审阅长篇 Diff 与终端输出）
    /// - "up_down" : 旋钮式离散上下方向键（适合在 TUI 列表或历史指令中上下拨动）
    /// - "page"    : 离散 PgUp / PgDn 翻页
    pub mode: String,
    /// 滚动灵敏度倍率
    pub scroll_speed: f64,
    /// 自然滚动方向（仅 "wheel" 模式生效）
    pub natural_scroll: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentProfileConfig {
    /// 顶栏预设标签名称（如 "AGY"、"Pi / Claude"、"IDE"）
    pub name: String,
    /// 左侧独立控制区（可自由定义列数、标题与卡片；若 items 留空 [] 则自动收起左栏）
    pub left_zone: AgentZoneConfig,
    /// 主工作区自定义分区列表（按顺序从上到下自动按行数×权重排布，支持增删任意多个分区）
    pub zones: Vec<AgentZoneConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentZoneConfig {
    /// 可选分区小标题（留空 "" 则不渲染标题栏，面板更紧凑）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// 该分区的网格列数 (1 ~ 8)
    pub cols: u32,
    /// 该分区单行高度相对权重（默认 1.0）
    #[serde(default = "default_one_f32", skip_serializing_if = "is_approx_one")]
    pub weight: f32,
    /// 该分区内的自定义动作卡片列表
    pub items: Vec<AgentCardConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentCardConfig {
    /// 卡片主文案（如 "✓ 确认 / 发送"、"继续推进 ↵"、"/plan"）
    pub label: String,
    /// 可选副文案/键位提示（显示在主文案下方，如 "Enter"、"Shift+Tab"、"Ctrl+C"）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sub: String,
    /// 触发动作：
    /// - "submit:<文本>" : 零抢焦点注入中英文文本并自动回车发送
    /// - "draft:<文本>"  : 零抢焦点注入中英文文本（不回车，停留在输入框）
    /// - "seq:<动作1>;<动作2>" : 顺序执行多个动作
    /// - 以及 copy, paste, cut, select_all, undo, redo, key:CTRL+C, exec:命令 等
    pub action: String,
    /// 视觉风格: "normal" | "accent" | "primary" | "success" | "danger" | "warning"
    #[serde(default = "default_normal_style", skip_serializing_if = "is_normal_style")]
    pub style: String,
    /// 横向跨越列数（默认 1）
    #[serde(default = "default_span_one", skip_serializing_if = "is_span_one")]
    pub span: u32,
    /// 所在行的纵向高度权重（默认 1.0，例如主确认大键可设 1.65）
    #[serde(default = "default_one_f32", skip_serializing_if = "is_approx_one")]
    pub row_weight: f32,
    /// 长按该卡片是否自动连续触发（适合 ▲/▼ 等导航卡片）
    #[serde(default, skip_serializing_if = "is_false")]
    pub repeatable: bool,
}

fn default_normal_style() -> String {
    "normal".into()
}
fn is_normal_style(s: &str) -> bool {
    s.is_empty() || s == "normal"
}
fn default_span_one() -> u32 {
    1
}
fn is_span_one(v: &u32) -> bool {
    *v == 1
}
fn default_one_f32() -> f32 {
    1.0
}
fn is_approx_one(v: &f32) -> bool {
    (*v - 1.0).abs() < 0.001
}
fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct NineGridConfig {
    /// 九宫格输入法默认缩放倍率 (0.62 ~ 1.85)
    pub scale: f32,
    /// 点击顶栏 [-]/[+] 时的单步缩放变化量
    pub scale_step: f32,
    /// 长按退格键首次触发连发的延迟毫秒数
    pub repeat_delay_ms: u64,
    /// 退格连发触发间隔毫秒数
    pub repeat_interval_ms: u64,
    /// 初始子模式: "zh" (默认中文 T9) | "en" (英文 T9) | "123"
    pub default_sub_mode: String,
    /// 是否启用键帽上滑快捷输入数字 (1~9 及空格上滑 0)
    #[serde(default = "default_true")]
    pub flick_up_number: bool,
}

impl Default for NineGridConfig {
    fn default() -> Self {
        Self {
            scale: 1.0,
            scale_step: 0.12,
            repeat_delay_ms: 380,
            repeat_interval_ms: 52,
            default_sub_mode: "zh".into(),
            flick_up_number: true,
        }
    }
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
    /// 是否在虚拟触控板顶栏显示语音输入胶囊按键（默认 true，可在偏好设置「触控与小白条」中关闭）
    #[serde(default = "default_true")]
    pub show_voice_button: bool,
    /// 外部鼠标指针视觉定位模式：
    /// - "beacon_and_halo"（默认）：唤起或闲置 1.5s 再触时播放向心聚拢特效 + 未滑动待机时显示微光停泊环
    /// - "beacon_only"            ：仅播放向心聚拢特效，不常驻停泊环
    /// - "off"                    ：关闭指针定位视觉反馈
    #[serde(default = "default_trackpad_cursor_locator")]
    pub cursor_locator: String,
    /// 关闭时保留已配置的按键和顺序。
    pub show_shortcut_bar: bool,
    /// 触控板标题栏上方的悬浮快捷键，留空时不占空间。
    pub shortcuts: Vec<ContextActionItemConfig>,
    /// 右侧单指滚轮条宽度（逻辑像素）
    pub scroll_strip_width: f64,
    /// 虚拟触控板初始缩放倍率 (0.55 ~ 1.90)
    pub scale: f32,
    /// 点击顶部 [-]/[+] 时的单步缩放变化量
    pub scale_step: f32,
}

fn default_trackpad_cursor_locator() -> String {
    "beacon_and_halo".into()
}

/// 虚拟触控板外部指针视觉定位模式
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrackpadCursorLocatorMode {
    /// 唤起或闲置重触时播放从大到小向心聚拢信标 + 未触摸待机时保留微光停泊小环（默认）
    #[default]
    BeaconAndHalo,
    /// 仅播放唤起或闲置重触时的从大到小向心聚拢信标，待机时不常驻停泊小环
    BeaconOnly,
    /// 关闭指针定位视觉特效
    Off,
}

impl TrackpadCursorLocatorMode {
    pub fn from_config_str(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "beacon_only" | "beacon" | "converge" | "pulse" => Self::BeaconOnly,
            "off" | "none" | "false" | "disabled" | "0" => Self::Off,
            _ => Self::BeaconAndHalo,
        }
    }

    pub const fn as_config_str(self) -> &'static str {
        match self {
            Self::BeaconAndHalo => "beacon_and_halo",
            Self::BeaconOnly => "beacon_only",
            Self::Off => "off",
        }
    }

    pub const fn has_beacon(self) -> bool {
        matches!(self, Self::BeaconAndHalo | Self::BeaconOnly)
    }

    pub const fn has_halo(self) -> bool {
        matches!(self, Self::BeaconAndHalo)
    }
}

impl TrackpadConfig {
    pub fn locator_mode(&self) -> TrackpadCursorLocatorMode {
        TrackpadCursorLocatorMode::from_config_str(&self.cursor_locator)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RadialConfig {
    /// 轮盘外半径（逻辑像素）
    pub outer_radius: f32,
    /// 轮盘内死区半径（逻辑像素，手指在此范围内松手则保持菜单展开等待点选）
    pub inner_radius: f32,
    /// 圆环扇区文字排布方向（同时作用于智能情境圆环与全局/布局快捷圆环）：
    /// - "radial"（默认）   ：沿扇区中心半径辐射排布（左半圈自动翻转 180° 防倒置）
    /// - "horizontal"       ：水平正向排布
    /// - "tangent"          ：顺圆周切线弧向倾斜排布（下半圈自动翻转 180° 防倒置）
    #[serde(default = "default_radial_text_direction")]
    pub text_direction: String,
    /// 轮盘主菜单项（action = "layouts" 会展开二级布局选择，action = "layout:agent+keyboard" 可一键直达多面板平铺布局）
    pub items: Vec<RadialItemConfig>,
    /// 二级「布局」菜单的可选自定义配置；留空时自动生成单面板 + 多面板平铺组合预设
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layout_items: Vec<RadialItemConfig>,
    /// 旧版二级「模式」菜单配置（向后兼容：当 layout_items 为空时自动回退读取）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mode_items: Vec<RadialItemConfig>,
}

fn default_radial_text_direction() -> String {
    "radial".into()
}

/// 圆环外圈扇区文字与图标的三档朝向
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RadialTextDirection {
    /// 水平正向
    Horizontal,
    /// 沿扇区半径向外/向内辐射（默认）
    #[default]
    Radial,
    /// 顺圆弧切线倾斜
    Tangent,
}

impl RadialTextDirection {
    pub fn from_config_str(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "horizontal" | "horiz" | "flat" | "level" => Self::Horizontal,
            "tangent" | "tangential" | "arc" | "curve" => Self::Tangent,
            _ => Self::Radial,
        }
    }

    pub const fn as_config_str(self) -> &'static str {
        match self {
            Self::Horizontal => "horizontal",
            Self::Radial => "radial",
            Self::Tangent => "tangent",
        }
    }
}

impl RadialConfig {
    pub fn normalized_text_direction(&self) -> RadialTextDirection {
        RadialTextDirection::from_config_str(&self.text_direction)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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

/// 保留至少 20% 的可见度，避免设置中心也变得完全不可见。
pub const MAX_TRANSPARENCY_PERCENT: u8 = 80;

fn deserialize_transparency_percent<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<u8, D::Error> {
    let value = i64::deserialize(deserializer)?;
    Ok(value.clamp(0, i64::from(MAX_TRANSPARENCY_PERCENT)) as u8)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeConfig {
    /// 主题风格预设:
    /// - "auto"     （默认）：macOS 自动跟随系统深浅色（曜石毛玻璃 / 晨雾浅色），Linux 支持 Waybar 自动提取或曜石暗色
    /// - "obsidian" ：曜石毛玻璃（深石墨微渐变 + 冷白字 + 电光蓝点缀）
    /// - "daylight" ：晨雾浅色（柔雾白微渐变 + 纯白微立体键帽 + 石板深灰字）
    /// - "titanium" ：钛金极简（中性炭灰 + 青蓝点缀，极低视觉干扰）
    /// - "ember"    ：暖珀暗色（深炭暖灰 + 柔和琥珀橙点缀）
    /// - "custom"   ：使用 bg_hex / fg_hex / accent_hex 自定义颜色
    #[serde(default = "default_theme_preset")]
    pub preset: String,
    /// 是否尝试自动读取当前桌面（Waybar）配色以保持视觉统一
    pub auto_waybar_theme: bool,
    /// 背景主色 (#RRGGBB)
    pub bg_hex: String,
    /// 前景文字/图标色 (#RRGGBB)
    pub fg_hex: String,
    /// 强调色 (#RRGGBB)
    pub accent_hex: String,
    /// 面板背景不透明度
    pub panel_alpha: f32,
    /// 整个浮层的额外透明度（0% 保持原样，最高 80%）
    #[serde(default, deserialize_with = "deserialize_transparency_percent")]
    pub global_transparency_percent: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

    pub fn mix(self, other: Self, t: f32) -> Self {
        let k = t.clamp(0.0, 1.0);
        let inv = 1.0 - k;
        Self::new(
            ((self.r as f32) * inv + (other.r as f32) * k).round() as u8,
            ((self.g as f32) * inv + (other.g as f32) * k).round() as u8,
            ((self.b as f32) * inv + (other.b as f32) * k).round() as u8,
            ((self.a as f32) * inv + (other.a as f32) * k).round() as u8,
        )
    }

    pub fn luminance(self) -> f32 {
        (0.2126 * (self.r as f32) + 0.7152 * (self.g as f32) + 0.0722 * (self.b as f32)) / 255.0
    }

    /// 在实色按钮上选择对比度更高的文字，按 sRGB 相对亮度计算。
    pub fn contrasting_text(self) -> Self {
        let linear = |channel: u8| {
            let v = f32::from(channel) / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        let lightness = 0.2126 * linear(self.r) + 0.7152 * linear(self.g) + 0.0722 * linear(self.b);
        if lightness > 0.18 {
            Self::new(8, 13, 24, 255)
        } else {
            Self::new(255, 255, 255, 255)
        }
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
    pub is_light: bool,
    pub bg: RgbaColor,
    pub bg_top: RgbaColor,
    pub bg_bottom: RgbaColor,
    pub fg: RgbaColor,
    pub fg_secondary: RgbaColor,
    pub fg_muted: RgbaColor,
    pub accent: RgbaColor,
    pub accent_fg: RgbaColor,
    pub surface_1: RgbaColor,
    pub surface_2: RgbaColor,
    pub surface_hover: RgbaColor,
    pub hairline_top: RgbaColor,
    pub outer_border: RgbaColor,
    pub key_border: RgbaColor,
    pub key_shadow: RgbaColor,
    pub success: RgbaColor,
    pub danger: RgbaColor,
    pub warning: RgbaColor,
}

impl ResolvedPalette {
    pub fn from_base_colors(
        bg_top: RgbaColor,
        bg_bottom: RgbaColor,
        fg: RgbaColor,
        accent: RgbaColor,
    ) -> Self {
        let bg = bg_top.mix(bg_bottom, 0.5);
        let is_light = bg.luminance() > 0.58;
        let accent_fg = accent.contrasting_text();
        if is_light {
            Self {
                is_light: true,
                bg,
                bg_top,
                bg_bottom,
                fg,
                fg_secondary: fg.mix(bg, 0.28).with_alpha(248),
                fg_muted: fg.mix(bg, 0.40).with_alpha(242),
                accent,
                accent_fg,
                surface_1: RgbaColor::new(255, 255, 255, 216),
                surface_2: RgbaColor::new(15, 23, 42, 16),
                surface_hover: RgbaColor::new(15, 23, 42, 28),
                hairline_top: RgbaColor::new(255, 255, 255, 228),
                outer_border: RgbaColor::new(15, 23, 42, 36),
                key_border: RgbaColor::new(15, 23, 42, 20),
                key_shadow: RgbaColor::new(15, 23, 42, 16),
                success: RgbaColor::new(14, 124, 72, 255),
                danger: RgbaColor::new(220, 38, 38, 255),
                warning: RgbaColor::new(166, 88, 6, 255),
            }
        } else {
            Self {
                is_light: false,
                bg,
                bg_top,
                bg_bottom,
                fg,
                fg_secondary: fg.mix(bg, 0.21).with_alpha(248),
                fg_muted: fg.mix(bg, 0.34).with_alpha(242),
                accent,
                accent_fg,
                surface_1: RgbaColor::new(255, 255, 255, 17),
                surface_2: RgbaColor::new(255, 255, 255, 27),
                surface_hover: RgbaColor::new(255, 255, 255, 42),
                hairline_top: RgbaColor::new(255, 255, 255, 32),
                outer_border: RgbaColor::new(255, 255, 255, 26),
                key_border: RgbaColor::new(255, 255, 255, 17),
                key_shadow: RgbaColor::new(0, 0, 0, 92),
                success: RgbaColor::new(46, 194, 126, 255),
                danger: RgbaColor::new(242, 95, 92, 255),
                warning: RgbaColor::new(245, 166, 35, 255),
            }
        }
    }
}

/// 单个面板在某套布局下的持久化坐标与缩放倍率
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PanelPlacement {
    pub x: i32,
    pub y: i32,
    pub scale: f32,
}

/// 单套布局（如 "agent"、"agent+keyboard"、"mouse+agent+keyboard"）独立记忆的各面板位置与缩放
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedLayoutGeometry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trackpad: Option<PanelPlacement>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keyboard: Option<PanelPlacement>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nine_grid: Option<PanelPlacement>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<PanelPlacement>,
}

impl SavedLayoutGeometry {
    pub fn get(&self, mode: ModeId) -> Option<PanelPlacement> {
        match mode {
            ModeId::Mouse => self.trackpad,
            ModeId::Keyboard => self.keyboard,
            ModeId::NineGrid => self.nine_grid,
            ModeId::Agent => self.agent,
            ModeId::Ball => None,
        }
    }

    pub fn set(&mut self, mode: ModeId, placement: PanelPlacement) {
        match mode {
            ModeId::Mouse => self.trackpad = Some(placement),
            ModeId::Keyboard => self.keyboard = Some(placement),
            ModeId::NineGrid => self.nine_grid = Some(placement),
            ModeId::Agent => self.agent = Some(placement),
            ModeId::Ball => {}
        }
    }
}

/// 持久化位置、缩放与多面板布局记忆状态 (~/.local/state/gesturegear/state.toml)
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PersistentState {
    pub ball_x: Option<i32>,
    pub ball_y: Option<i32>,
    pub trackpad_x: Option<i32>,
    pub trackpad_y: Option<i32>,
    pub trackpad_scale: Option<f32>,
    pub keyboard_x: Option<i32>,
    pub keyboard_y: Option<i32>,
    pub keyboard_scale: Option<f32>,
    pub nine_grid_x: Option<i32>,
    pub nine_grid_y: Option<i32>,
    pub nine_grid_scale: Option<f32>,
    pub agent_x: Option<i32>,
    pub agent_y: Option<i32>,
    pub agent_scale: Option<f32>,
    pub agent_profile_idx: Option<usize>,
    /// 统一设置面板位置
    pub settings_x: Option<i32>,
    pub settings_y: Option<i32>,
    /// 上次退出或切换时面板是否处于展开状态（false/None 表示已收起回纯悬浮球，重启时不再强行弹出面板）
    pub panels_open: Option<bool>,
    /// 旧版单形态记忆字段（向后兼容自动迁移到 last_layout）
    pub last_mode: Option<ModeId>,
    /// 上次打开的布局标识（如 "agent+keyboard"、"agent" 或自定义布局名）
    pub last_layout: Option<String>,
    /// 上次打开的面板集合（用于快速恢复多面板组合）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub last_panels: Vec<ModeId>,
    /// 每套布局独立记忆的各面板位置与缩放
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub layouts: BTreeMap<String, SavedLayoutGeometry>,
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
            modes: vec![
                ModeId::Ball,
                ModeId::Mouse,
                ModeId::NineGrid,
                ModeId::Keyboard,
                ModeId::Agent,
            ],
            restore_last_mode: true,
            auto_check_updates: true,
            ball_tap_mode: "ring".into(),
            default_keyboard: "agent".into(),
            trackpad: TrackpadConfig::default(),
            keyboard: KeyboardConfig::default(),
            nine_grid: NineGridConfig::default(),
            agent: AgentConfig::default(),
            radial: RadialConfig::default(),
            smart_context: SmartContextConfig::default(),
            edge_gesture: EdgeGestureConfig::default(),
            theme: ThemeConfig::default(),
        }
    }
}

pub const DEFAULT_TRACKPAD_SHORTCUTS: [(&str, &str, &str); 5] = [
    ("Esc", "key:ESC", "normal"),
    ("复制", "copy", "normal"),
    ("粘贴", "paste", "normal"),
    ("截图", "screenshot", "normal"),
    ("回车", "key:ENTER", "primary"),
];

impl Default for TrackpadConfig {
    fn default() -> Self {
        Self {
            width: 376,
            height: 276,
            sensitivity: 2.25,
            acceleration: 0.65,
            scroll_speed: 1.0,
            natural_scroll: true,
            show_voice_button: true,
            cursor_locator: default_trackpad_cursor_locator(),
            show_shortcut_bar: true,
            shortcuts: DEFAULT_TRACKPAD_SHORTCUTS
                .into_iter()
                .map(|(label, action, style)| ContextActionItemConfig::new(label, action, style))
                .collect(),
            scroll_strip_width: 38.0,
            scale: 1.0,
            scale_step: 0.10,
        }
    }
}

impl Default for KeyboardConfig {
    fn default() -> Self {
        let sym = if cfg!(target_os = "macos") { "⌘" } else { "^" };
        let redo_label = if cfg!(target_os = "macos") {
            "重做 ⇧⌘Z".into()
        } else {
            "重做 ^Y".into()
        };
        Self {
            scale: 1.0,
            scale_step: 0.10,
            repeat_delay_ms: 380,
            repeat_interval_ms: 55,
            shortcuts: vec![
                ShortcutItemConfig {
                    label: format!("复制 {}C", sym),
                    action: "copy".into(),
                },
                ShortcutItemConfig {
                    label: format!("粘贴 {}V", sym),
                    action: "paste".into(),
                },
                ShortcutItemConfig {
                    label: format!("剪切 {}X", sym),
                    action: "cut".into(),
                },
                ShortcutItemConfig {
                    label: format!("全选 {}A", sym),
                    action: "select_all".into(),
                },
                ShortcutItemConfig {
                    label: format!("撤销 {}Z", sym),
                    action: "undo".into(),
                },
                ShortcutItemConfig {
                    label: redo_label,
                    action: "redo".into(),
                },
                ShortcutItemConfig {
                    label: format!("保存 {}S", sym),
                    action: "save".into(),
                },
                ShortcutItemConfig {
                    label: format!("查找 {}F", sym),
                    action: "find".into(),
                },
                ShortcutItemConfig {
                    label: format!("新页 {}T", sym),
                    action: "new_tab".into(),
                },
                ShortcutItemConfig {
                    label: format!("关页 {}W", sym),
                    action: "close_tab".into(),
                },
            ],
        }
    }
}

impl Default for AgentCardConfig {
    fn default() -> Self {
        Self {
            label: String::new(),
            sub: String::new(),
            action: String::new(),
            style: "normal".into(),
            span: 1,
            row_weight: 1.0,
            repeatable: false,
        }
    }
}

impl AgentCardConfig {
    pub fn card(label: &str, action: &str) -> Self {
        Self {
            label: label.into(),
            action: action.into(),
            ..Self::default()
        }
    }

    pub fn styled(label: &str, sub: &str, action: &str, style: &str) -> Self {
        Self {
            label: label.into(),
            sub: sub.into(),
            action: action.into(),
            style: style.into(),
            ..Self::default()
        }
    }

    pub fn hero(label: &str, sub: &str, action: &str, style: &str, span: u32, row_weight: f32) -> Self {
        Self {
            label: label.into(),
            sub: sub.into(),
            action: action.into(),
            style: style.into(),
            span,
            row_weight,
            repeatable: false,
        }
    }

    pub fn repeat_card(label: &str, action: &str) -> Self {
        Self {
            label: label.into(),
            action: action.into(),
            repeatable: true,
            ..Self::default()
        }
    }
}

impl Default for AgentZoneConfig {
    fn default() -> Self {
        Self {
            title: String::new(),
            cols: 2,
            weight: 1.0,
            items: Vec::new(),
        }
    }
}

impl Default for AgentScrollStripConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            width: 40.0,
            label: "Diff".into(),
            mode: "wheel".into(),
            scroll_speed: 1.15,
            natural_scroll: true,
        }
    }
}

impl Default for AgentProfileConfig {
    fn default() -> Self {
        default_agy_profile()
    }
}

fn default_agy_profile() -> AgentProfileConfig {
    AgentProfileConfig {
        name: "AGY".into(),
        left_zone: AgentZoneConfig {
            title: "审批控制".into(),
            cols: 2,
            weight: 1.0,
            items: vec![
                AgentCardConfig::hero("✓ 确认 / 发送", "Enter", "key:ENTER", "success", 2, 1.55),
                AgentCardConfig::hero("🎤 按住说话", "松开结束", "voice", "primary", 2, 1.25),
                AgentCardConfig::hero("⚡ 模式切换", "Shift+Tab", "key:SHIFT+TAB", "accent", 2, 0.95),
                AgentCardConfig::styled("✕ 取消", "Esc", "key:ESC", "normal"),
                AgentCardConfig::styled("⏹ 中断", "Ctrl+C", "key:CTRL+C", "danger"),
                AgentCardConfig::hero(
                    "清空输入",
                    "删除整行 / 整区",
                    "clear_input",
                    "warning",
                    2,
                    0.85,
                ),
            ],
        },
        zones: vec![
            AgentZoneConfig {
                title: "意图直发".into(),
                cols: 2,
                weight: 1.05,
                items: vec![
                    AgentCardConfig::styled("继续推进 ↵", "", "submit:继续", "primary"),
                    AgentCardConfig::styled(
                        "先给方案",
                        "",
                        "submit:先给我一个方案，暂时不要修改代码",
                        "accent",
                    ),
                    AgentCardConfig::card("跑测试修错 ↵", "submit:运行测试并修复所有报错"),
                    AgentCardConfig::card(
                        "Review 改动 ↵",
                        "submit:Review 当前改动，检查潜在问题与边界情况",
                    ),
                    AgentCardConfig::card("Commit & Push ↵", "submit:commit and push"),
                    AgentCardConfig::card("精简结论 ↵", "submit:请直接给出精简结论"),
                ],
            },
            AgentZoneConfig {
                title: "斜杠技能".into(),
                cols: 5,
                weight: 0.90,
                items: vec![
                    AgentCardConfig::styled("/new", "开启新会话", "submit:/new", "accent"),
                    AgentCardConfig::styled("/plan", "", "submit:/plan", "accent"),
                    AgentCardConfig::card("/compact", "submit:/compact"),
                    AgentCardConfig::card("/boost", "submit:/boost"),
                    AgentCardConfig::card("/grill-me", "submit:/grill-me"),
                ],
            },
            AgentZoneConfig {
                title: "上下文与选单".into(),
                cols: 5,
                weight: 0.92,
                items: vec![
                    AgentCardConfig::styled("@ 文件", "", "draft:@", "accent"),
                    AgentCardConfig::card("粘贴", "paste"),
                    AgentCardConfig::repeat_card("▲", "key:UP"),
                    AgentCardConfig::repeat_card("▼", "key:DOWN"),
                    AgentCardConfig::card("␣ 勾选", "key:SPACE"),
                ],
            },
        ],
    }
}

fn default_cli_agent_profile() -> AgentProfileConfig {
    AgentProfileConfig {
        name: "Pi / Claude".into(),
        left_zone: AgentZoneConfig {
            title: "审批控制".into(),
            cols: 2,
            weight: 1.0,
            items: vec![
                AgentCardConfig::hero("✓ 批准 / 发送", "Enter", "key:ENTER", "success", 2, 1.55),
                AgentCardConfig::hero("🎤 按住说话", "松开结束", "voice", "primary", 2, 1.25),
                AgentCardConfig::hero("⚡ 自动放行", "Shift+Tab", "key:SHIFT+TAB", "warning", 2, 0.95),
                AgentCardConfig::styled("✕ 拒绝", "Esc", "key:ESC", "normal"),
                AgentCardConfig::styled("⏹ 中断", "Ctrl+C", "key:CTRL+C", "danger"),
                AgentCardConfig::hero(
                    "清空输入",
                    "删除整行 / 整区",
                    "clear_input",
                    "warning",
                    2,
                    0.85,
                ),
            ],
        },
        zones: vec![
            AgentZoneConfig {
                title: "意图直发".into(),
                cols: 2,
                weight: 1.05,
                items: vec![
                    AgentCardConfig::styled("继续推进 ↵", "", "submit:继续", "primary"),
                    AgentCardConfig::styled(
                        "先给方案",
                        "",
                        "submit:先给我一个方案，暂时不要修改代码",
                        "accent",
                    ),
                    AgentCardConfig::card("跑测试修错 ↵", "submit:运行测试并修复所有报错"),
                    AgentCardConfig::card("Review 改动 ↵", "submit:Review 当前改动，检查潜在问题"),
                    AgentCardConfig::card("Commit & Push ↵", "submit:commit and push"),
                    AgentCardConfig::card("清空输入", "key:CTRL+U"),
                ],
            },
            AgentZoneConfig {
                title: "斜杠命令".into(),
                cols: 5,
                weight: 0.90,
                items: vec![
                    AgentCardConfig::styled("/new", "开启新会话", "submit:/new", "accent"),
                    AgentCardConfig::styled("/compact", "", "submit:/compact", "accent"),
                    AgentCardConfig::card("/clear", "submit:/clear"),
                    AgentCardConfig::card("/model", "submit:/model"),
                    AgentCardConfig::card("/diff", "submit:/diff"),
                ],
            },
            AgentZoneConfig {
                title: "上下文与选单".into(),
                cols: 5,
                weight: 0.92,
                items: vec![
                    AgentCardConfig::styled("@ 文件", "", "draft:@", "accent"),
                    AgentCardConfig::card("粘贴", "paste"),
                    AgentCardConfig::repeat_card("▲", "key:UP"),
                    AgentCardConfig::repeat_card("▼", "key:DOWN"),
                    AgentCardConfig::card("详情 ^O", "key:CTRL+O"),
                ],
            },
        ],
    }
}

fn default_ide_agent_profile() -> AgentProfileConfig {
    let (accept_sub, accept_act) = if cfg!(target_os = "macos") {
        ("Cmd+Enter", "key:CMD+ENTER")
    } else {
        ("Ctrl+Enter", "key:CTRL+ENTER")
    };
    let (switch_sub, switch_act) = if cfg!(target_os = "macos") {
        ("Cmd+Shift+A", "key:CMD+SHIFT+A")
    } else {
        ("Ctrl+Shift+A", "key:CTRL+SHIFT+A")
    };
    let (stop_sub, stop_act) = if cfg!(target_os = "macos") {
        ("Cmd+Bksp", "key:CMD+BACKSPACE")
    } else {
        ("Ctrl+Bksp", "key:CTRL+BACKSPACE")
    };
    let (inline_lbl, inline_act) = if cfg!(target_os = "macos") {
        ("Inline ⌘I", "key:CMD+I")
    } else {
        ("Inline ^I", "key:CTRL+I")
    };
    let (chat_lbl, chat_act) = if cfg!(target_os = "macos") {
        ("Chat ⌘L", "key:CMD+L")
    } else {
        ("Chat ^L", "key:CTRL+L")
    };
    let undo_lbl = if cfg!(target_os = "macos") {
        "撤销 ⌘Z"
    } else {
        "撤销 ^Z"
    };

    AgentProfileConfig {
        name: "IDE".into(),
        left_zone: AgentZoneConfig {
            title: "IDE 审批".into(),
            cols: 2,
            weight: 1.0,
            items: vec![
                AgentCardConfig::hero(
                    "✓ 提交 / 接受",
                    accept_sub,
                    accept_act,
                    "success",
                    2,
                    1.55,
                ),
                AgentCardConfig::hero("🎤 按住说话", "松开结束", "voice", "primary", 2, 1.25),
                AgentCardConfig::hero(
                    "⇄ 切 Agent 窗",
                    switch_sub,
                    switch_act,
                    "accent",
                    2,
                    1.0,
                ),
                AgentCardConfig::styled("✕ 拒绝", "Esc", "key:ESC", "normal"),
                AgentCardConfig::styled("⏹ 停止", stop_sub, stop_act, "danger"),
                AgentCardConfig::hero(
                    "清空输入",
                    "删除整行 / 整区",
                    "clear_input",
                    "warning",
                    2,
                    0.85,
                ),
            ],
        },
        zones: vec![
            AgentZoneConfig {
                title: "意图直发".into(),
                cols: 2,
                weight: 1.05,
                items: vec![
                    AgentCardConfig::styled("继续推进 ↵", "", "submit:继续", "primary"),
                    AgentCardConfig::styled(
                        "先给方案",
                        "",
                        "submit:先给我一个方案，暂时不要修改代码",
                        "accent",
                    ),
                    AgentCardConfig::card("修复报错 ↵", "submit:修复当前文件中的报错与警告"),
                    AgentCardConfig::card("补充单测 ↵", "submit:为当前改动补充单元测试"),
                ],
            },
            AgentZoneConfig {
                title: "会话".into(),
                cols: 4,
                weight: 0.82,
                items: vec![AgentCardConfig::hero(
                    "/new",
                    "开启新会话",
                    "submit:/new",
                    "accent",
                    4,
                    0.90,
                )],
            },
            AgentZoneConfig {
                title: "面板控制".into(),
                cols: 4,
                weight: 0.92,
                items: vec![
                    AgentCardConfig::styled(inline_lbl, "", inline_act, "accent"),
                    AgentCardConfig::card(chat_lbl, chat_act),
                    AgentCardConfig::card("补全 Tab", "key:TAB"),
                    AgentCardConfig::card("终端 ^`", "key:CTRL+GRAVE"),
                ],
            },
            AgentZoneConfig {
                title: "上下文与编辑".into(),
                cols: 4,
                weight: 0.92,
                items: vec![
                    AgentCardConfig::styled("@ 引用", "", "draft:@", "accent"),
                    AgentCardConfig::card("粘贴", "paste"),
                    AgentCardConfig::card("复制", "copy"),
                    AgentCardConfig::card(undo_lbl, "undo"),
                ],
            },
        ],
    }
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            width: 564,
            height: 344,
            scale: 1.0,
            scale_step: 0.10,
            left_zone_ratio: 0.30,
            voice_key: "RIGHTALT".into(),
            voice_mode: "hold".into(),
            repeat_delay_ms: 380,
            repeat_interval_ms: 65,
            scroll_strip: AgentScrollStripConfig::default(),
            profiles: vec![
                default_agy_profile(),
                default_cli_agent_profile(),
                default_ide_agent_profile(),
            ],
        }
    }
}

impl Default for RadialConfig {
    fn default() -> Self {
        Self {
            outer_radius: 136.0,
            inner_radius: 36.0,
            text_direction: default_radial_text_direction(),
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
                RadialItemConfig {
                    label: "布局".into(),
                    action: "layouts".into(),
                },
                RadialItemConfig {
                    label: "调度中心".into(),
                    action: "mission_control".into(),
                },
                RadialItemConfig {
                    label: "设置".into(),
                    action: "settings".into(),
                },
            ],
            layout_items: Vec::new(),
            mode_items: Vec::new(),
        }
    }
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self {
            preset: default_theme_preset(),
            auto_waybar_theme: true,
            bg_hex: "#1e212a".into(),
            fg_hex: "#f3f5f8".into(),
            accent_hex: "#4f8cff".into(),
            panel_alpha: 0.91,
            global_transparency_percent: 0,
        }
    }
}

fn is_untouched_builtin_hex(bg: &str, fg: &str, acc: &str) -> bool {
    let b = bg.trim();
    let f = fg.trim();
    let a = acc.trim();
    (b.eq_ignore_ascii_case("#0b192c")
        && f.eq_ignore_ascii_case("#f6dcac")
        && a.eq_ignore_ascii_case("#faa968"))
        || (b.eq_ignore_ascii_case("#1e212a")
            && f.eq_ignore_ascii_case("#f3f5f8")
            && a.eq_ignore_ascii_case("#4f8cff"))
}

fn is_system_dark_appearance() -> bool {
    #[cfg(target_os = "macos")]
    {
        unsafe { crate::macos::gg_macos_is_dark_mode() }
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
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

    const CONFIG_HEADER: &'static str = "# GestureGear 配置文件\n\
        # modes 可选: \"ball\", \"mouse\", \"nine_grid\", \"keyboard\", \"agent\"\n\
        # 单击模式 ball_tap_mode 可选: \"ring\"(默认:展开快捷圆环,双击开关面板), \"last\"(单击开关上次面板), \"cycle\"(循环切换面板)\n\
        # 扇区文字 radial.text_direction 可选: \"radial\"(默认:辐射), \"horizontal\"(水平), \"tangent\"(弧向)\n\
        # 动作支持: submit:<文本>(注入并回车), draft:<文本>(仅注入不回车), voice(语音输入), seq:<动作1>;<动作2>, layouts(二级布局菜单), layout:<mouse|nine_grid|keyboard|agent|agent+nine_grid|agent+keyboard|all>, mission_control(系统调度中心多窗口), settings(统一设置), copy, paste, cut, select_all, right_click, middle_click, undo, redo, save, find, new_tab, close_tab, close_window, key:CTRL+C, exec:命令\n\n";

    pub fn load_or_create(custom: Option<&str>) -> Self {
        let path = Self::config_path(custom);
        if path.exists() {
            match fs::read_to_string(&path) {
                Ok(raw) => match toml::from_str::<AppConfig>(&raw) {
                    Ok(mut cfg) => {
                        let mut migrated = false;
                        let from_v01 = raw.contains("(\"keyboard\" 为预留扩展)");
                        let from_pre_agent =
                            raw.contains("# modes 可选: \"ball\", \"mouse\", \"keyboard\"\n");
                        if from_v01 || from_pre_agent {
                            if from_v01 && !cfg.modes.contains(&ModeId::Keyboard) {
                                cfg.modes.push(ModeId::Keyboard);
                            }
                            if !cfg.modes.contains(&ModeId::Agent) {
                                cfg.modes.push(ModeId::Agent);
                            }
                            migrated = true;
                        }
                        if !raw.contains("nine_grid") && !cfg.modes.contains(&ModeId::NineGrid) {
                            cfg.modes.push(ModeId::NineGrid);
                            migrated = true;
                        }
                        // 旧版默认 ball_tap_mode = "last" 平滑升级一次为 "ring"（纯净单球 + 单击展开快捷圆环 + 双击开关面板；用户可在设置中心随时切回 "last"）
                        if !raw.contains("\"ring\"(默认")
                            && cfg.ball_tap_mode.eq_ignore_ascii_case("last")
                        {
                            cfg.ball_tap_mode = "ring".into();
                            migrated = true;
                        }
                        // 旧版默认 radial.text_direction = "horizontal" 平滑升级一次为 "radial"（辐射排布；用户可在设置中心随时切回 "horizontal" 或 "tangent"）
                        if !raw.contains("radial.text_direction 可选: \"radial\"(默认")
                            && cfg.radial.text_direction.eq_ignore_ascii_case("horizontal")
                        {
                            cfg.radial.text_direction = "radial".into();
                            migrated = true;
                        }
                        // 旧版本配置（尚无 voice_key 字段）：自动在确认卡片下方插入醒目的语音按住说话卡片
                        if !raw.contains("voice_key") {
                            let has_voice = |items: &[AgentCardConfig]| {
                                items.iter().any(|c| c.action.trim() == "voice")
                            };
                            for profile in &mut cfg.agent.profiles {
                                if has_voice(&profile.left_zone.items)
                                    || profile.zones.iter().any(|z| has_voice(&z.items))
                                {
                                    continue;
                                }
                                let voice_card = AgentCardConfig::hero(
                                    "🎤 按住说话",
                                    "松开结束",
                                    "voice",
                                    "primary",
                                    2,
                                    1.25,
                                );
                                let insert_at = if profile.left_zone.items.is_empty() {
                                    0
                                } else {
                                    1.min(profile.left_zone.items.len())
                                };
                                profile.left_zone.items.insert(insert_at, voice_card);
                                migrated = true;
                            }
                        }
                        // 旧版轮盘「模式」(modes) 自动平滑升级为「布局」(layouts)，支持多面板同屏平铺与布局记忆
                        for item in &mut cfg.radial.items {
                            let act_lower = item.action.trim().to_ascii_lowercase();
                            if matches!(act_lower.as_str(), "modes" | "switch_mode" | "mode_menu") {
                                item.action = "layouts".into();
                                if item.label.trim() == "模式" {
                                    item.label = "布局".into();
                                }
                                migrated = true;
                            }
                        }
                        let has_layout_entry = cfg.radial.items.iter().any(|i| {
                            let a = i.action.trim().to_ascii_lowercase();
                            matches!(
                                a.as_str(),
                                "layouts"
                                    | "layout"
                                    | "layout_menu"
                                    | "layout_picker"
                                    | "switch_layout"
                                    | "modes"
                                    | "switch_mode"
                            ) || a.starts_with("layout:")
                                || a.starts_with("mode:")
                        });
                        if !has_layout_entry {
                            cfg.radial.items.push(RadialItemConfig {
                                label: "布局".into(),
                                action: "layouts".into(),
                            });
                            migrated = true;
                        }
                        let has_settings_entry = cfg.radial.items.iter().any(|i| {
                            matches!(
                                i.action.trim().to_ascii_lowercase().as_str(),
                                "settings" | "setting" | "preferences" | "config"
                            )
                        });
                        if !has_settings_entry {
                            cfg.radial.items.push(RadialItemConfig {
                                label: "设置".into(),
                                action: "settings".into(),
                            });
                            migrated = true;
                        }
                        // 旧版配置文件若用户曾手改自定义主题色（非旧版默认 #0b192c/#f6dcac/#faa968），自动保留为 custom 预设
                        if !raw.contains("preset =")
                            && !is_untouched_builtin_hex(
                                &cfg.theme.bg_hex,
                                &cfg.theme.fg_hex,
                                &cfg.theme.accent_hex,
                            )
                        {
                            cfg.theme.preset = "custom".into();
                            migrated = true;
                        }
                        // 确保每套 Agent 键盘预设都内置 /new 开启新会话指令
                        for profile in &mut cfg.agent.profiles {
                            let has_new = profile
                                .left_zone
                                .items
                                .iter()
                                .chain(profile.zones.iter().flat_map(|z| z.items.iter()))
                                .any(|c| {
                                    let a = c.action.trim();
                                    a.eq_ignore_ascii_case("submit:/new")
                                        || a.eq_ignore_ascii_case("draft:/new")
                                });
                            if has_new {
                                continue;
                            }
                            let target_zone_idx = profile.zones.iter().position(|z| {
                                let t = z.title.as_str();
                                t.contains("斜杠") || t.contains("命令") || t.contains("技能")
                            });
                            if let Some(zi) = target_zone_idx {
                                let z = &mut profile.zones[zi];
                                if z.cols < 8 {
                                    z.cols += 1;
                                }
                                z.items.insert(
                                    0,
                                    AgentCardConfig::styled(
                                        "/new",
                                        "开启新会话",
                                        "submit:/new",
                                        "accent",
                                    ),
                                );
                            } else {
                                profile.zones.push(AgentZoneConfig {
                                    title: "会话".into(),
                                    cols: 4,
                                    weight: 0.82,
                                    items: vec![AgentCardConfig::hero(
                                        "/new",
                                        "开启新会话",
                                        "submit:/new",
                                        "accent",
                                        4,
                                        0.90,
                                    )],
                                });
                            }
                            migrated = true;
                        }
                        if migrated {
                            if let Ok(serialized) = toml::to_string_pretty(&cfg) {
                                let _ =
                                    fs::write(&path, format!("{}{}", Self::CONFIG_HEADER, serialized));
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
                let _ = fs::write(&path, format!("{}{}", Self::CONFIG_HEADER, serialized));
            }
            return cfg;
        }
        Self::default()
    }

    pub fn save_to_path(&self, path: &std::path::Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let serialized = toml::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        fs::write(path, format!("{}{}", Self::CONFIG_HEADER, serialized))
    }

    pub fn resolve_palette(&self) -> ResolvedPalette {
        let alpha_u8 = (self.theme.panel_alpha.clamp(0.35, 1.0) * 255.0).round() as u8;
        let top_alpha = alpha_u8.saturating_sub(4).max(90);
        let bot_alpha = alpha_u8.saturating_add(5);
        let raw_preset = self.theme.preset.trim().to_ascii_lowercase();

        // 若未显式选定非 auto 预设，但用户修改了自定义 Hex 色值，则优先采用用户自定义色值
        let effective_preset = if (raw_preset.is_empty() || raw_preset == "auto")
            && !is_untouched_builtin_hex(
                &self.theme.bg_hex,
                &self.theme.fg_hex,
                &self.theme.accent_hex,
            )
        {
            "custom"
        } else if raw_preset.is_empty() {
            "auto"
        } else {
            raw_preset.as_str()
        };

        if effective_preset == "auto" && self.theme.auto_waybar_theme {
            if let Some((w_bg, w_fg, w_acc)) = detect_waybar_colors(alpha_u8) {
                let top = w_bg.mix(RgbaColor::new(255, 255, 255, top_alpha), 0.04);
                let bot = w_bg.mix(RgbaColor::new(0, 0, 0, bot_alpha), 0.12);
                return ResolvedPalette::from_base_colors(top, bot, w_fg, w_acc);
            }
        }

        let resolved_key = if effective_preset == "auto" {
            if is_system_dark_appearance() {
                "obsidian"
            } else {
                "daylight"
            }
        } else {
            effective_preset
        };

        match resolved_key {
            "daylight" | "light" => ResolvedPalette::from_base_colors(
                RgbaColor::new(250, 252, 255, top_alpha),
                RgbaColor::new(237, 242, 249, bot_alpha),
                RgbaColor::new(20, 27, 41, 255),
                RgbaColor::new(37, 99, 235, 255),
            ),
            "titanium" | "slate" => ResolvedPalette::from_base_colors(
                RgbaColor::new(40, 42, 46, top_alpha),
                RgbaColor::new(27, 28, 32, bot_alpha),
                RgbaColor::new(236, 238, 242, 255),
                RgbaColor::new(56, 189, 248, 255),
            ),
            "ember" | "warm" => ResolvedPalette::from_base_colors(
                RgbaColor::new(36, 32, 39, top_alpha),
                RgbaColor::new(24, 21, 27, bot_alpha),
                RgbaColor::new(245, 239, 232, 255),
                RgbaColor::new(245, 158, 86, 255),
            ),
            "custom" => {
                let c_bg = RgbaColor::parse_hex(&self.theme.bg_hex, alpha_u8)
                    .unwrap_or(RgbaColor::new(30, 33, 42, alpha_u8));
                let c_fg = RgbaColor::parse_hex(&self.theme.fg_hex, 255)
                    .unwrap_or(RgbaColor::new(243, 245, 248, 255));
                let c_acc = RgbaColor::parse_hex(&self.theme.accent_hex, 255)
                    .unwrap_or(RgbaColor::new(79, 140, 255, 255));
                let top = c_bg
                    .mix(RgbaColor::new(255, 255, 255, top_alpha), 0.04)
                    .with_alpha(top_alpha);
                let bot = c_bg
                    .mix(RgbaColor::new(0, 0, 0, bot_alpha), 0.14)
                    .with_alpha(bot_alpha);
                ResolvedPalette::from_base_colors(top, bot, c_fg, c_acc)
            }
            _ => ResolvedPalette::from_base_colors(
                // "obsidian" (默认暗色曜石毛玻璃)
                RgbaColor::new(34, 37, 46, top_alpha),
                RgbaColor::new(22, 24, 31, bot_alpha),
                RgbaColor::new(243, 245, 248, 255),
                RgbaColor::new(79, 140, 255, 255),
            ),
        }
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
            if let Ok(mut st) = toml::from_str::<PersistentState>(&raw) {
                st.migrate_legacy();
                return st;
            }
        }
        Self::default()
    }

    /// 将旧版单面板坐标/缩放与 last_mode 平滑迁移至多布局独立记忆表
    pub fn migrate_legacy(&mut self) {
        if !self.layouts.contains_key("mouse") {
            if let (Some(x), Some(y)) = (self.trackpad_x, self.trackpad_y) {
                self.layouts.insert(
                    "mouse".into(),
                    SavedLayoutGeometry {
                        trackpad: Some(PanelPlacement {
                            x,
                            y,
                            scale: self.trackpad_scale.unwrap_or(1.0),
                        }),
                        ..SavedLayoutGeometry::default()
                    },
                );
            }
        }
        if !self.layouts.contains_key("keyboard") {
            if let (Some(x), Some(y)) = (self.keyboard_x, self.keyboard_y) {
                self.layouts.insert(
                    "keyboard".into(),
                    SavedLayoutGeometry {
                        keyboard: Some(PanelPlacement {
                            x,
                            y,
                            scale: self.keyboard_scale.unwrap_or(1.0),
                        }),
                        ..SavedLayoutGeometry::default()
                    },
                );
            }
        }
        if !self.layouts.contains_key("nine_grid") {
            if let (Some(x), Some(y)) = (self.nine_grid_x, self.nine_grid_y) {
                self.layouts.insert(
                    "nine_grid".into(),
                    SavedLayoutGeometry {
                        nine_grid: Some(PanelPlacement {
                            x,
                            y,
                            scale: self.nine_grid_scale.unwrap_or(1.0),
                        }),
                        ..SavedLayoutGeometry::default()
                    },
                );
            }
        }
        if !self.layouts.contains_key("agent") {
            if let (Some(x), Some(y)) = (self.agent_x, self.agent_y) {
                self.layouts.insert(
                    "agent".into(),
                    SavedLayoutGeometry {
                        agent: Some(PanelPlacement {
                            x,
                            y,
                            scale: self.agent_scale.unwrap_or(1.0),
                        }),
                        ..SavedLayoutGeometry::default()
                    },
                );
            }
        }
        if self.last_layout.is_none() {
            if let Some(m) = self.last_mode {
                if m != ModeId::Ball {
                    self.last_layout = Some(m.config_key().to_string());
                    if self.last_panels.is_empty() {
                        self.last_panels = vec![m];
                    }
                }
            }
        }
    }

    pub fn save(&self) {
        // 面板交互测试会反复切换布局，只修改内存中的状态，避免覆盖本机的 state.toml。
        if cfg!(test) {
            return;
        }
        let path = Self::state_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(raw) = toml::to_string_pretty(self) {
            let _ = fs::write(path, raw);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn global_transparency_preserves_legacy_theme_and_limits_manual_values() {
        let mut cfg: AppConfig = toml::from_str(
            "idle_opacity = 0.4\n[theme]\npreset = 'daylight'\npanel_alpha = 0.75",
        )
        .unwrap();
        assert_eq!(cfg.theme.global_transparency_percent, 0);
        cfg.theme.global_transparency_percent = 37;
        let saved: AppConfig = toml::from_str(&toml::to_string(&cfg).unwrap()).unwrap();
        assert_eq!(saved.theme.global_transparency_percent, 37);
        assert_eq!(saved.theme.preset, "daylight");
        assert_eq!(saved.theme.panel_alpha, 0.75);
        assert_eq!(saved.idle_opacity, 0.4);

        for (raw, expected) in [(-1, 0), (0, 0), (80, 80), (999, 80)] {
            let theme: ThemeConfig =
                toml::from_str(&format!("global_transparency_percent = {raw}")).unwrap();
            assert_eq!(theme.global_transparency_percent, expected);
        }
    }

    #[test]
    fn default_and_legacy_radial_config_without_text_direction_default_to_radial() {
        assert_eq!(RadialTextDirection::default(), RadialTextDirection::Radial);
        let default_cfg = AppConfig::default();
        assert_eq!(default_cfg.radial.text_direction, "radial");
        assert_eq!(
            default_cfg.radial.normalized_text_direction(),
            RadialTextDirection::Radial
        );

        let legacy_toml = r#"
            ball_diameter = 54
            [radial]
            outer_radius = 140.0
            inner_radius = 36.0
            [[radial.items]]
            label = "复制"
            action = "copy"
        "#;
        let cfg: AppConfig =
            toml::from_str(legacy_toml).expect("legacy radial config should deserialize");
        assert_eq!(cfg.radial.text_direction, "radial");
        assert_eq!(
            cfg.radial.normalized_text_direction(),
            RadialTextDirection::Radial
        );

        let explicit_horizontal_toml = r#"
            ball_diameter = 54
            [radial]
            outer_radius = 140.0
            inner_radius = 36.0
            text_direction = "horizontal"
            [[radial.items]]
            label = "复制"
            action = "copy"
        "#;
        let explicit_cfg: AppConfig = toml::from_str(explicit_horizontal_toml)
            .expect("explicit horizontal radial config should deserialize");
        assert_eq!(explicit_cfg.radial.text_direction, "horizontal");
        assert_eq!(
            explicit_cfg.radial.normalized_text_direction(),
            RadialTextDirection::Horizontal
        );
    }

    #[test]
    fn radial_text_direction_round_trips_and_normalizes_aliases() {
        for (raw, expected, canonical) in [
            ("horizontal", RadialTextDirection::Horizontal, "horizontal"),
            ("HORIZ", RadialTextDirection::Horizontal, "horizontal"),
            ("radial", RadialTextDirection::Radial, "radial"),
            ("SPOKE", RadialTextDirection::Radial, "radial"),
            ("tangent", RadialTextDirection::Tangent, "tangent"),
            ("Arc", RadialTextDirection::Tangent, "tangent"),
            ("", RadialTextDirection::Radial, "radial"),
            ("unknown_value", RadialTextDirection::Radial, "radial"),
        ] {
            let parsed = RadialTextDirection::from_config_str(raw);
            assert_eq!(parsed, expected);
            assert_eq!(parsed.as_config_str(), canonical);

            let mut cfg = AppConfig::default();
            cfg.radial.text_direction = parsed.as_config_str().into();
            let dumped = toml::to_string_pretty(&cfg).expect("serialize config");
            let restored: AppConfig = toml::from_str(&dumped).expect("deserialize config");
            assert_eq!(restored.radial.normalized_text_direction(), expected);
        }
    }

    #[test]
    fn trackpad_shortcuts_default_for_legacy_configs_and_round_trip_independently() {
        let legacy: AppConfig =
            toml::from_str("[trackpad]\nsensitivity = 1.5\nshow_voice_button = false").unwrap();
        assert!(legacy.trackpad.show_shortcut_bar);
        assert_eq!(legacy.trackpad.sensitivity, 1.5);
        assert!(!legacy.trackpad.show_voice_button);
        assert_eq!(
            legacy
                .trackpad
                .shortcuts
                .iter()
                .map(|item| item.action.as_str())
                .collect::<Vec<_>>(),
            ["key:ESC", "copy", "paste", "screenshot", "key:ENTER"]
        );

        let mut cfg: AppConfig = toml::from_str(
            r#"
            [trackpad]
            show_shortcut_bar = false
            shortcuts = [
                { label = "撤销", action = "undo" },
                { label = "发送", action = "key:CMD+ENTER", style = "success" },
            ]
        "#,
        )
        .unwrap();
        assert_eq!(cfg.trackpad.shortcuts[0].style, "normal");
        let restored: AppConfig = toml::from_str(&toml::to_string(&cfg).unwrap()).unwrap();
        assert!(!restored.trackpad.show_shortcut_bar);
        assert_eq!(restored.trackpad.shortcuts, cfg.trackpad.shortcuts);
        assert_eq!(
            restored.keyboard.shortcuts.len(),
            legacy.keyboard.shortcuts.len()
        );

        cfg.trackpad.shortcuts.clear();
        let empty: AppConfig = toml::from_str(&toml::to_string(&cfg).unwrap()).unwrap();
        assert!(empty.trackpad.shortcuts.is_empty());
    }

    #[test]
    fn legacy_trackpad_config_without_show_voice_button_defaults_to_true_and_round_trips() {
        let legacy_toml = r#"
            ball_diameter = 54
            [trackpad]
            width = 376
            height = 276
            sensitivity = 2.25
            natural_scroll = true
        "#;
        let cfg: AppConfig =
            toml::from_str(legacy_toml).expect("legacy trackpad config should deserialize");
        assert!(
            cfg.trackpad.show_voice_button,
            "legacy config without show_voice_button must default to true"
        );

        let mut disabled_cfg = AppConfig::default();
        disabled_cfg.trackpad.show_voice_button = false;
        let dumped = toml::to_string_pretty(&disabled_cfg).expect("serialize config");
        let restored: AppConfig = toml::from_str(&dumped).expect("deserialize config");
        assert!(!restored.trackpad.show_voice_button);
    }

    #[test]
    fn legacy_trackpad_config_without_cursor_locator_defaults_and_round_trips() {
        let legacy_toml = r#"
            ball_diameter = 54
            [trackpad]
            width = 376
            height = 276
            sensitivity = 2.0
        "#;
        let cfg: AppConfig =
            toml::from_str(legacy_toml).expect("legacy trackpad config should deserialize");
        assert_eq!(
            cfg.trackpad.locator_mode(),
            TrackpadCursorLocatorMode::BeaconAndHalo
        );
        assert!(cfg.trackpad.locator_mode().has_beacon());
        assert!(cfg.trackpad.locator_mode().has_halo());

        for mode in [
            TrackpadCursorLocatorMode::BeaconAndHalo,
            TrackpadCursorLocatorMode::BeaconOnly,
            TrackpadCursorLocatorMode::Off,
        ] {
            let mut next_cfg = AppConfig::default();
            next_cfg.trackpad.cursor_locator = mode.as_config_str().into();
            let dumped = toml::to_string_pretty(&next_cfg).expect("serialize config");
            let restored: AppConfig = toml::from_str(&dumped).expect("deserialize config");
            assert_eq!(restored.trackpad.locator_mode(), mode);
        }
    }

    #[test]
    fn load_or_create_migrates_old_horizontal_default_once_and_preserves_explicit_choice() {
        let dir = env::temp_dir().join(format!(
            "gesturegear_test_radial_dir_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        fs::create_dir_all(&dir).expect("create temp test dir");
        let old_horiz_path = dir.join("old_horizontal.toml");
        let old_tangent_path = dir.join("old_tangent.toml");

        let old_header = "# GestureGear 配置文件\n\
            # modes 可选: \"ball\", \"mouse\", \"nine_grid\", \"keyboard\", \"agent\"\n\
            # 单击模式 ball_tap_mode 可选: \"ring\"(默认:展开快捷圆环,双击开关面板), \"last\"(单击开关上次面板), \"cycle\"(循环切换面板)\n\n";

        let mut old_horiz_cfg = AppConfig::default();
        old_horiz_cfg.radial.text_direction = "horizontal".into();
        fs::write(
            &old_horiz_path,
            format!(
                "{}{}",
                old_header,
                toml::to_string_pretty(&old_horiz_cfg).expect("serialize old horiz")
            ),
        )
        .expect("write old horiz config");

        let migrated = AppConfig::load_or_create(old_horiz_path.to_str());
        assert_eq!(
            migrated.radial.normalized_text_direction(),
            RadialTextDirection::Radial
        );

        // 用户在设置中心显式切回「水平」并保存后，再次加载必须完整保留「水平」
        let mut user_horiz = migrated;
        user_horiz.radial.text_direction = "horizontal".into();
        user_horiz
            .save_to_path(&old_horiz_path)
            .expect("save explicit horizontal choice");
        let reloaded = AppConfig::load_or_create(old_horiz_path.to_str());
        assert_eq!(
            reloaded.radial.normalized_text_direction(),
            RadialTextDirection::Horizontal
        );

        // 旧配置中用户已主动选择「弧向」时，迁移过程必须原样保留
        let mut old_tangent_cfg = AppConfig::default();
        old_tangent_cfg.radial.text_direction = "tangent".into();
        fs::write(
            &old_tangent_path,
            format!(
                "{}{}",
                old_header,
                toml::to_string_pretty(&old_tangent_cfg).expect("serialize old tangent")
            ),
        )
        .expect("write old tangent config");
        let preserved_tangent = AppConfig::load_or_create(old_tangent_path.to_str());
        assert_eq!(
            preserved_tangent.radial.normalized_text_direction(),
            RadialTextDirection::Tangent
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
