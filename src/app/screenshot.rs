use std::time::{Duration, Instant};

use super::TrackpadState;
use crate::macos::{gg_macos_screenshot_status, GgMacScreenshotStatus};
use crate::render::ScreenshotHint;

const CHECK_INTERVAL: Duration = Duration::from_millis(150);

#[derive(Debug, Clone, Copy)]
pub(super) struct Screenshot {
    pub hint: ScreenshotHint,
    pub next_check: Instant,
    baseline: GgMacScreenshotStatus,
    wait_until: Instant,
}

fn status(previous_count: i64) -> GgMacScreenshotStatus {
    if cfg!(test) {
        return GgMacScreenshotStatus::default();
    }
    unsafe { gg_macos_screenshot_status(previous_count) }
}

impl Screenshot {
    fn start(now: Instant, baseline: GgMacScreenshotStatus) -> Self {
        Self {
            hint: ScreenshotHint::Selecting,
            next_check: now + CHECK_INTERVAL,
            baseline,
            // 允许系统截图工具冷启动，快捷键被禁用时也能自行恢复。
            wait_until: now + Duration::from_secs(3),
        }
    }

    fn advance(
        mut self,
        now: Instant,
        probe: impl FnOnce(i64) -> GgMacScreenshotStatus,
    ) -> Option<Self> {
        if self.hint == ScreenshotHint::Copied {
            return None;
        }
        let current = probe(self.baseline.change_count);
        if current.escape_seq != self.baseline.escape_seq {
            return None;
        }
        if current.new_image {
            self.hint = ScreenshotHint::Copied;
            self.next_check = now + Duration::from_millis(1400);
            return Some(self);
        }
        if current.picker_running {
            // 选区不设固定时限。系统退出后稍候，避免错过延迟写入的图片。
            self.wait_until = now + Duration::from_millis(400);
        }
        self.next_check = now + CHECK_INTERVAL;
        (now < self.wait_until).then_some(self)
    }
}

impl TrackpadState {
    /// 仅在原键松手后、发送快捷键前记录基线。按动作识别，兼容改名和换位。
    pub(super) fn prepare_screenshot_action(&mut self, action: &str) -> bool {
        let selecting = self
            .screenshot
            .is_some_and(|s| s.hint == ScreenshotHint::Selecting);
        let action = action.trim();
        if action == "screenshot" {
            if selecting {
                return false;
            }
            self.screenshot = Some(Screenshot::start(Instant::now(), status(-1)));
        } else if selecting
            && action
                .strip_prefix("key:")
                .and_then(crate::action::parse_key_chord)
                == Some((0, crate::input::KEY_ESC))
        {
            self.screenshot = None;
        }
        true
    }

    pub(super) fn tick_screenshot(&mut self, now: Instant) {
        let Some(s) = self.screenshot.filter(|s| now >= s.next_check) else {
            return;
        };
        self.screenshot = s.advance(now, status);
        self.window.needs_redraw |= self.screenshot.map(|s| s.hint) != Some(s.hint);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screenshot_waits_for_the_picker_and_late_clipboard_write() {
        let baseline = GgMacScreenshotStatus {
            change_count: 12,
            escape_seq: 9,
            ..Default::default()
        };
        let start = Instant::now();
        let shot = Screenshot::start(start, baseline);
        let shot = shot.advance(shot.next_check, |_| baseline).unwrap();
        let later = start + Duration::from_secs(90);
        let shot = shot
            .advance(later, |count| {
                assert_eq!(count, 12);
                GgMacScreenshotStatus {
                    picker_running: true,
                    ..baseline
                }
            })
            .unwrap();
        assert_eq!(shot.hint, ScreenshotHint::Selecting);
        // The picker may disappear one tick before the image arrives.
        let shot = shot.advance(shot.next_check, |_| baseline).unwrap();
        let shot = shot
            .advance(shot.next_check, |_| GgMacScreenshotStatus {
                change_count: 13,
                new_image: true,
                ..baseline
            })
            .unwrap();
        assert_eq!(shot.hint, ScreenshotHint::Copied);
        assert!(shot.next_check > later + Duration::from_secs(1));
        assert!(shot
            .advance(shot.next_check, |_| panic!("unexpected poll"))
            .is_none());
    }

    #[test]
    fn screenshot_cancel_and_unavailable_shortcut_never_report_success() {
        let now = Instant::now();
        let shot = Screenshot::start(now, Default::default());
        let later = now + Duration::from_secs(4);
        assert!(shot.advance(later, |_| Default::default()).is_none());
        let active = GgMacScreenshotStatus {
            picker_running: true,
            ..Default::default()
        };
        let shot = shot.advance(shot.next_check, |_| active).unwrap();
        assert!(shot
            .advance(shot.next_check, |_| GgMacScreenshotStatus {
                escape_seq: 1,
                ..active
            })
            .is_none());
        assert!(shot.advance(later, |_| Default::default()).is_none());
    }
}
