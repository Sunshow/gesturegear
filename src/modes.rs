use serde::{Deserialize, Serialize};

/// 悬浮球支持的形态标识（点击悬浮球按顺序循环切换）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModeId {
    /// 默认收起态：仅显示可拖动的悬浮球
    Ball,
    /// 鼠标形态：展开不抢焦点的悬浮虚拟触控板
    Mouse,
    /// 键盘形态：展开不抢焦点的可缩放 87 键悬浮虚拟键盘
    Keyboard,
    /// 九宫格输入法形态：展开手机式内置 T9 中英双语词库与微手势的零抢焦点悬浮九宫格
    NineGrid,
    /// Agent 键盘形态：展开无传统字母键、全区域可自定义的 AI Agent 悬浮操控台
    Agent,
}

impl ModeId {
    /// 当前版本该形态是否已实现面板逻辑
    pub fn is_implemented(self) -> bool {
        match self {
            ModeId::Ball => true,
            ModeId::Mouse => true,
            ModeId::Keyboard => true,
            ModeId::NineGrid => true,
            ModeId::Agent => true,
        }
    }

    #[allow(dead_code)]
    pub fn display_name(self) -> &'static str {
        match self {
            ModeId::Ball => "悬浮球",
            ModeId::Mouse => "鼠标",
            ModeId::Keyboard => "键盘",
            ModeId::NineGrid => "九宫格",
            ModeId::Agent => "Agent",
        }
    }

    /// 用于配置/轮盘动作 `mode:<key>` 的稳定标识
    pub fn config_key(self) -> &'static str {
        match self {
            ModeId::Ball => "ball",
            ModeId::Mouse => "mouse",
            ModeId::Keyboard => "keyboard",
            ModeId::NineGrid => "nine_grid",
            ModeId::Agent => "agent",
        }
    }

    pub fn from_config_key(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "ball" => Some(ModeId::Ball),
            "mouse" | "trackpad" => Some(ModeId::Mouse),
            "keyboard" | "kb" | "87" => Some(ModeId::Keyboard),
            "nine_grid" | "ninegrid" | "t9" | "9grid" | "9" | "keypad" => Some(ModeId::NineGrid),
            "agent" | "web" | "webcoding" | "coding" => Some(ModeId::Agent),
            _ => None,
        }
    }

    /// 轮盘二级菜单中的单面板默认展示名称
    #[allow(dead_code)]
    pub fn radial_label(self) -> &'static str {
        match self {
            ModeId::Ball => "悬浮球",
            ModeId::Mouse => "触控板",
            ModeId::Keyboard => "87键",
            ModeId::NineGrid => "九宫格",
            ModeId::Agent => "Agent",
        }
    }
}

/// 将面板集合去重并规范化排序（不含 Ball；固定顺序：Mouse -> Agent -> NineGrid -> Keyboard）
pub fn canonical_panels(panels: &[ModeId]) -> Vec<ModeId> {
    let mut out = Vec::with_capacity(4);
    for target in [
        ModeId::Mouse,
        ModeId::Agent,
        ModeId::NineGrid,
        ModeId::Keyboard,
    ] {
        if panels.contains(&target) && target.is_implemented() {
            out.push(target);
        }
    }
    out
}

/// 根据面板集合生成稳定的标准布局键（用于 state.toml 独立记忆每套组合的各面板位置与缩放）
pub fn canonical_layout_key(panels: &[ModeId]) -> String {
    let canon = canonical_panels(panels);
    if canon.is_empty() {
        return "ball".to_string();
    }
    canon
        .iter()
        .map(|m| m.config_key())
        .collect::<Vec<_>>()
        .join("+")
}

/// 标准面板组合的默认中文展示名
pub fn default_layout_label(panels: &[ModeId]) -> &'static str {
    let canon = canonical_panels(panels);
    match canon.as_slice() {
        [] => "悬浮球",
        [ModeId::Mouse] => "触控板",
        [ModeId::Keyboard] => "87键",
        [ModeId::NineGrid] => "九宫格",
        [ModeId::Agent] => "Agent",
        [ModeId::Agent, ModeId::NineGrid] => "Agent+九宫格",
        [ModeId::Agent, ModeId::Keyboard] => "Agent+87",
        [ModeId::Mouse, ModeId::Agent] => "触控+Agent",
        [ModeId::Mouse, ModeId::NineGrid] => "触控+九宫格",
        [ModeId::Mouse, ModeId::Keyboard] => "触控+87",
        [ModeId::NineGrid, ModeId::Keyboard] => "九宫格+87",
        [ModeId::Mouse, ModeId::Agent, ModeId::NineGrid] => "触控+Agent+九宫格",
        [ModeId::Mouse, ModeId::Agent, ModeId::Keyboard] => "全展开",
        [ModeId::Mouse, ModeId::Agent, ModeId::NineGrid, ModeId::Keyboard] => "四面板全开",
        _ => "自定义布局",
    }
}

/// 轮盘与配置动作解析出的目标布局指令
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayoutAction {
    /// 收起所有面板回到悬浮球态
    Collapse,
    /// 展开/切换到指定布局（key 为记忆标识，panels 为需同时平铺显示的面板列表）
    Apply {
        key: String,
        panels: Vec<ModeId>,
    },
}

/// 解析面板列表表达式，例如 "agent+keyboard"、"87+agent"、"trackpad+agent"、"all"
pub fn parse_panel_list_expr(expr: &str) -> Option<Vec<ModeId>> {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if matches!(lower.as_str(), "ball" | "none" | "collapse" | "close") {
        return Some(Vec::new());
    }
    if matches!(lower.as_str(), "all" | "full" | "all_panels" | "three") {
        return Some(vec![ModeId::Mouse, ModeId::Agent, ModeId::Keyboard]);
    }

    let mut parsed = Vec::new();
    for part in trimmed.split(['+', ',']) {
        let tok = part.trim();
        if tok.is_empty() {
            continue;
        }
        let m = ModeId::from_config_key(tok)?;
        if m != ModeId::Ball {
            parsed.push(m);
        }
    }
    Some(canonical_panels(&parsed))
}

/// 解析 `layout:<spec>` 或向后兼容的 `mode:<spec>` 动作：
/// - `layout:agent+keyboard` / `layout:agent+87` -> key="agent+keyboard", panels=[Agent, Keyboard]
/// - `layout:all` -> key="mouse+agent+keyboard", panels=[Mouse, Agent, Keyboard]
/// - `layout:my_setup=agent+87` -> 自定义命名布局 key="my_setup", panels=[Agent, Keyboard]
/// - `mode:keyboard` -> key="keyboard", panels=[Keyboard]
/// - `layout:ball` / `mode:ball` -> Collapse
pub fn parse_layout_action(action: &str) -> Option<LayoutAction> {
    let trimmed = action.trim();
    let (is_layout_prefix, body) = if let Some(rest) = trimmed.strip_prefix("layout:") {
        (true, rest.trim())
    } else if let Some(rest) = trimmed.strip_prefix("mode:") {
        (false, rest.trim())
    } else {
        let lower = trimmed.to_ascii_lowercase();
        if let Some(idx) = lower.strip_prefix("layout:").map(|_| 7) {
            (true, trimmed[idx..].trim())
        } else if let Some(idx) = lower.strip_prefix("mode:").map(|_| 5) {
            (false, trimmed[idx..].trim())
        } else {
            return None;
        }
    };

    if body.is_empty() {
        return None;
    }

    if is_layout_prefix {
        if let Some((custom_name, panel_expr)) = body.split_once('=') {
            let clean_name = custom_name.trim().to_ascii_lowercase();
            if clean_name.is_empty() {
                return None;
            }
            let panels = parse_panel_list_expr(panel_expr)?;
            if panels.is_empty() {
                return Some(LayoutAction::Collapse);
            }
            return Some(LayoutAction::Apply {
                key: clean_name,
                panels,
            });
        }
    }

    let panels = parse_panel_list_expr(body)?;
    if panels.is_empty() {
        Some(LayoutAction::Collapse)
    } else {
        Some(LayoutAction::Apply {
            key: canonical_layout_key(&panels),
            panels,
        })
    }
}

/// 根据当前启用的 modes 生成轮盘「布局」二级菜单的默认预设（单面板 + 组合平铺预设）
pub fn default_layout_presets(enabled_modes: &[ModeId]) -> Vec<(String, String)> {
    let candidates: &[&[ModeId]] = &[
        &[ModeId::Mouse],
        &[ModeId::NineGrid],
        &[ModeId::Keyboard],
        &[ModeId::Agent],
        &[ModeId::Agent, ModeId::NineGrid],
        &[ModeId::Agent, ModeId::Keyboard],
        &[ModeId::Mouse, ModeId::Agent],
        &[ModeId::Mouse, ModeId::NineGrid],
        &[ModeId::Mouse, ModeId::Keyboard],
        &[ModeId::Mouse, ModeId::Agent, ModeId::Keyboard],
    ];

    let mut items = Vec::new();
    for &combo in candidates {
        if combo.iter().all(|m| enabled_modes.contains(m)) {
            let label = default_layout_label(combo).to_string();
            let action = format!("layout:{}", canonical_layout_key(combo));
            items.push((label, action));
        }
    }
    items
}

/// 形态循环状态机
#[derive(Debug, Clone)]
pub struct ModeCycle {
    modes: Vec<ModeId>,
    current_idx: usize,
}

impl ModeCycle {
    pub fn new(configured_modes: &[ModeId]) -> Self {
        let mut modes: Vec<ModeId> = configured_modes
            .iter()
            .copied()
            .filter(|m| {
                if !m.is_implemented() {
                    eprintln!(
                        "[gesturegear] 形态 {:?} 为预留扩展，当前版本暂未启用，已自动跳过",
                        m
                    );
                    false
                } else {
                    true
                }
            })
            .collect();

        if !modes.contains(&ModeId::Ball) {
            modes.insert(0, ModeId::Ball);
        }
        if modes.len() < 2 {
            modes.push(ModeId::Mouse);
        }

        Self {
            modes,
            current_idx: 0,
        }
    }

    pub fn current(&self) -> ModeId {
        self.modes[self.current_idx]
    }

    /// 点击悬浮球：切换到下一个已启用形态
    #[allow(dead_code)]
    pub fn advance(&mut self) -> ModeId {
        self.current_idx = (self.current_idx + 1) % self.modes.len();
        self.current()
    }

    /// 主动切回指定形态（如点击虚拟触控板/虚拟键盘右上角收起按钮时回到 Ball）
    pub fn set_mode(&mut self, target: ModeId) -> ModeId {
        if let Some(pos) = self.modes.iter().position(|&m| m == target) {
            self.current_idx = pos;
        }
        self.current()
    }

    pub fn contains(&self, target: ModeId) -> bool {
        self.modes.contains(&target)
    }

    /// 返回已启用的第一个非悬浮球面板形态（按配置顺序）
    pub fn first_panel(&self) -> Option<ModeId> {
        self.modes.iter().copied().find(|&m| m != ModeId::Ball)
    }

    pub fn enabled_modes(&self) -> &[ModeId] {
        &self.modes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_cycle_cycles_ball_mouse_keyboard_and_agent() {
        let mut cycle = ModeCycle::new(&[
            ModeId::Ball,
            ModeId::Mouse,
            ModeId::Keyboard,
            ModeId::Agent,
        ]);
        assert_eq!(cycle.current(), ModeId::Ball);
        assert_eq!(cycle.advance(), ModeId::Mouse);
        assert_eq!(cycle.advance(), ModeId::Keyboard);
        assert_eq!(cycle.advance(), ModeId::Agent);
        assert_eq!(cycle.advance(), ModeId::Ball);
    }

    #[test]
    fn mode_cycle_supports_direct_set_and_contains() {
        let mut cycle = ModeCycle::new(&[ModeId::Ball, ModeId::Keyboard]);
        assert!(cycle.contains(ModeId::Keyboard));
        assert!(!cycle.contains(ModeId::Mouse));
        assert_eq!(cycle.set_mode(ModeId::Keyboard), ModeId::Keyboard);
        assert_eq!(cycle.set_mode(ModeId::Ball), ModeId::Ball);
    }

    #[test]
    fn mode_display_names_are_valid() {
        assert_eq!(ModeId::Ball.display_name(), "悬浮球");
        assert_eq!(ModeId::Mouse.display_name(), "鼠标");
        assert_eq!(ModeId::Keyboard.display_name(), "键盘");
        assert_eq!(ModeId::Ball.radial_label(), "悬浮球");
    }

    #[test]
    fn layout_actions_canonicalize_combos_aliases_and_custom_names() {
        assert_eq!(
            parse_layout_action("layout:87+agent"),
            Some(LayoutAction::Apply {
                key: "agent+keyboard".into(),
                panels: vec![ModeId::Agent, ModeId::Keyboard],
            })
        );
        assert_eq!(
            parse_layout_action("layout:all"),
            Some(LayoutAction::Apply {
                key: "mouse+agent+keyboard".into(),
                panels: vec![ModeId::Mouse, ModeId::Agent, ModeId::Keyboard],
            })
        );
        assert_eq!(
            parse_layout_action("layout:desk_left=trackpad+87"),
            Some(LayoutAction::Apply {
                key: "desk_left".into(),
                panels: vec![ModeId::Mouse, ModeId::Keyboard],
            })
        );
        assert_eq!(
            parse_layout_action("mode:keyboard"),
            Some(LayoutAction::Apply {
                key: "keyboard".into(),
                panels: vec![ModeId::Keyboard],
            })
        );
        assert_eq!(
            parse_layout_action("layout:ball"),
            Some(LayoutAction::Collapse)
        );

        let presets = default_layout_presets(&[
            ModeId::Ball,
            ModeId::Mouse,
            ModeId::Keyboard,
            ModeId::Agent,
        ]);
        assert_eq!(presets.len(), 7);
        assert_eq!(presets[3], ("Agent+87".into(), "layout:agent+keyboard".into()));
        assert_eq!(
            presets[6],
            ("全展开".into(), "layout:mouse+agent+keyboard".into())
        );
    }
}
