//! macOS 系统功能层键帽。使用和键盘相同的描边与配色，不依赖符号字体。
use super::*;
use crate::input::mac_keys::*;

pub(super) fn draw(px: &mut Pixmap, key: u32, x: f32, y: f32, size: f32, color: RgbaColor) -> bool {
    let s = size / 24.0;
    let transform = Transform::from_row(s, 0.0, 0.0, s, x, y);
    let mut paint = Paint::default();
    paint.set_color(to_skia_color(color));
    paint.anti_alias = true;
    let stroke = Stroke {
        width: 1.8,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    let mut fill = PathBuilder::new();
    let mut lines = PathBuilder::new();
    match key {
        KEY_BRIGHTNESSDOWN | KEY_BRIGHTNESSUP => {
            let up = key == KEY_BRIGHTNESSUP;
            let radius = if up { 5.0 } else { 3.5 };
            lines.push_circle(0.0, 0.0, radius);
            for i in 0..8 {
                let (dy, dx) = (i as f32 * PI / 4.0).sin_cos();
                let start = radius + 2.8;
                let end = if up { 11.0 } else { 7.3 };
                lines.move_to(start * dx, start * dy);
                lines.line_to(end * dx, end * dy);
            }
        }
        KEY_SCALE | KEY_SEARCH | KEY_DICTATE => {
            let icon = match key {
                KEY_SCALE => '🪟',
                KEY_SEARCH => '🔍',
                _ => '🎤',
            };
            draw_builtin_vector_icon(&mut px.as_mut(), icon, x, y, size * 1.35, color);
        }
        KEY_DO_NOT_DISTURB => {
            fill.move_to(1.0, -10.0);
            fill.cubic_to(-5.0, -10.0, -10.0, -6.0, -10.0, 0.0);
            fill.cubic_to(-10.0, 11.5, 6.0, 14.5, 10.0, 3.0);
            fill.cubic_to(1.0, 5.0, -4.0, -3.0, 1.0, -10.0);
            fill.close();
        }
        KEY_PREVIOUSSONG | KEY_NEXTSONG | KEY_PLAYPAUSE => {
            let play = key == KEY_PLAYPAUSE;
            let dir = if key == KEY_PREVIOUSSONG { -1.0 } else { 1.0 };
            for i in 0..if play { 1 } else { 2 } {
                let start = (-10.0 + i as f32 * 10.0) * dir;
                fill.move_to(start, -7.0);
                fill.line_to(start + dir * 10.5, 0.0);
                fill.line_to(start, 7.0);
                fill.close();
            }
            if play {
                for x in [2.0, 7.0] {
                    fill.push_rect(Rect::from_xywh(x, -7.0, 3.0, 14.0).unwrap());
                }
            }
        }
        KEY_MUTE | KEY_VOLUMEDOWN | KEY_VOLUMEUP => {
            fill.move_to(-10.0, -3.5);
            fill.line_to(-6.0, -3.5);
            fill.line_to(0.0, -8.0);
            fill.line_to(0.0, 8.0);
            fill.line_to(-6.0, 3.5);
            fill.line_to(-10.0, 3.5);
            fill.close();
            if key == KEY_MUTE {
                lines.move_to(4.0, -3.0);
                lines.line_to(10.0, 3.0);
                lines.move_to(4.0, 3.0);
                lines.line_to(10.0, -3.0);
            } else {
                lines.move_to(3.5, -3.5);
                lines.quad_to(6.5, 0.0, 3.5, 3.5);
                if key == KEY_VOLUMEUP {
                    lines.move_to(7.0, -6.5);
                    lines.quad_to(12.5, 0.0, 7.0, 6.5);
                }
            }
        }
        _ => return false,
    }
    if let Some(p) = fill.finish() {
        px.fill_path(&p, &paint, FillRule::Winding, transform, None);
    }
    if let Some(p) = lines.finish() {
        px.stroke_path(&p, &paint, &stroke, transform, None);
    }
    true
}
