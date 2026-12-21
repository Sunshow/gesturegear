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
            ModeId::Agent => true,
        }
    }

    #[allow(dead_code)]
    pub fn display_name(self) -> &'static str {
        match self {
            ModeId::Ball => "悬浮球",
            ModeId::Mouse => "鼠标",
            ModeId::Keyboard => "键盘",
            ModeId::Agent => "Agent",
        }
    }

    /// 用于配置/轮盘动作 `mode:<key>` 的稳定标识
    pub fn config_key(self) -> &'static str {
        match self {
            ModeId::Ball => "ball",
            ModeId::Mouse => "mouse",
            ModeId::Keyboard => "keyboard",
            ModeId::Agent => "agent",
        }
    }

    pub fn from_config_key(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "ball" => Some(ModeId::Ball),
            "mouse" | "trackpad" => Some(ModeId::Mouse),
            "keyboard" | "kb" | "87" => Some(ModeId::Keyboard),
            "agent" | "web" | "webcoding" | "coding" => Some(ModeId::Agent),
            _ => None,
        }
    }

    /// 轮盘二级模式菜单中的默认展示名称
    pub fn radial_label(self) -> &'static str {
        match self {
            ModeId::Ball => "悬浮球",
            ModeId::Mouse => "触控板",
            ModeId::Keyboard => "87键",
            ModeId::Agent => "Agent",
        }
    }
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
    }
}
