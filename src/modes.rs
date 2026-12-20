use serde::{Deserialize, Serialize};

/// 悬浮球支持的形态标识（点击悬浮球按顺序循环切换）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModeId {
    /// 默认收起态：仅显示可拖动的悬浮球
    Ball,
    /// 鼠标形态：展开不抢焦点的悬浮虚拟触控板
    Mouse,
    /// 键盘形态（二期预留扩展）：展开不抢焦点的悬浮虚拟键盘
    Keyboard,
}

impl ModeId {
    /// 当前版本该形态是否已实现面板逻辑
    pub fn is_implemented(self) -> bool {
        match self {
            ModeId::Ball => true,
            ModeId::Mouse => true,
            ModeId::Keyboard => false, // 一期预留扩展槽位
        }
    }

    #[allow(dead_code)]
    pub fn display_name(self) -> &'static str {
        match self {
            ModeId::Ball => "悬浮球",
            ModeId::Mouse => "鼠标",
            ModeId::Keyboard => "键盘",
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

    /// 主动切回指定形态（如点击虚拟触控板右上角收起按钮时回到 Ball）
    pub fn set_mode(&mut self, target: ModeId) -> ModeId {
        if let Some(pos) = self.modes.iter().position(|&m| m == target) {
            self.current_idx = pos;
        }
        self.current()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_cycle_skips_unimplemented_keyboard_and_cycles() {
        let mut cycle = ModeCycle::new(&[ModeId::Ball, ModeId::Mouse, ModeId::Keyboard]);
        assert_eq!(cycle.current(), ModeId::Ball);
        assert_eq!(cycle.advance(), ModeId::Mouse);
        assert_eq!(cycle.advance(), ModeId::Ball);
    }

    #[test]
    fn mode_display_names_are_valid() {
        assert_eq!(ModeId::Ball.display_name(), "悬浮球");
        assert_eq!(ModeId::Mouse.display_name(), "鼠标");
        assert_eq!(ModeId::Keyboard.display_name(), "键盘");
    }
}
