use tiny_skia::{Color, FillRule, LineCap, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform};

use crate::config::{ResolvedPalette, RgbaColor};
use crate::keyboard::StickyState;
use crate::nine_grid::{NineGridGestureState, NineGridHit, NineGridLayout};
use crate::render::FontRenderer;
use crate::t9_engine::{T9Engine, T9SubMode};

#[inline]
fn to_skia_color(c: RgbaColor) -> Color {
    Color::from_rgba8(c.r, c.g, c.b, c.a)
}

#[inline]
fn scale_rect(r: (f64, f64, f64, f64), s: f32) -> (f32, f32, f32, f32) {
    (
        (r.0 as f32) * s,
        (r.1 as f32) * s,
        (r.2 as f32) * s,
        (r.3 as f32) * s,
    )
}

fn build_rrect_path(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Option<tiny_skia::Path> {
    if w <= 0.5 || h <= 0.5 {
        return None;
    }
    let r = radius.min(w * 0.5).min(h * 0.5).max(0.0);
    if r < 0.5 {
        return Rect::from_xywh(x, y, w, h).map(PathBuilder::from_rect);
    }
    let k = 0.552_284_8 * r;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

fn fill_rrect(pixmap: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, col: RgbaColor) {
    if col.a == 0 {
        return;
    }
    if let Some(path) = build_rrect_path(x, y, w, h, r) {
        let mut paint = Paint::default();
        paint.set_color(to_skia_color(col));
        paint.anti_alias = true;
        pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

#[allow(clippy::too_many_arguments)]
fn stroke_rrect(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    width: f32,
    col: RgbaColor,
) {
    if col.a == 0 || width <= 0.1 {
        return;
    }
    if let Some(path) = build_rrect_path(x, y, w, h, r) {
        let mut paint = Paint::default();
        paint.set_color(to_skia_color(col));
        paint.anti_alias = true;
        let stroke = Stroke {
            width,
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_chip(
    pixmap: &mut Pixmap,
    out_scale: f32,
    hs: f32,
    rect: (f64, f64, f64, f64),
    label: &str,
    font_px: f32,
    active: bool,
    palette: &ResolvedPalette,
    font: &FontRenderer,
) {
    let (bx, by, bw, bh) = scale_rect(rect, out_scale);
    let pad = 1.4 * out_scale;
    let rx = bx + pad;
    let ry = by + pad;
    let rw = (bw - pad * 2.0).max(8.0);
    let rh = (bh - pad * 2.0).max(8.0);
    let bg = if active {
        palette.accent.with_alpha(232)
    } else {
        palette.fg.with_alpha(28)
    };
    let fg = if active {
        palette.bg.with_alpha(255)
    } else {
        palette.fg.with_alpha(228)
    };
    fill_rrect(pixmap, rx, ry, rw, rh, 6.2 * hs, bg);
    if active {
        stroke_rrect(
            pixmap,
            rx,
            ry,
            rw,
            rh,
            6.2 * hs,
            1.1 * out_scale,
            palette.fg.with_alpha(210),
        );
    }
    font.draw_text_fitted(
        &mut pixmap.as_mut(),
        label,
        rx + rw * 0.5,
        ry + rh * 0.51,
        font_px,
        rw - 4.0 * out_scale,
        fg,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_keycap(
    pixmap: &mut Pixmap,
    out_scale: f32,
    ks: f32,
    rect: (f64, f64, f64, f64),
    primary: &str,
    sub: &str,
    pressed: bool,
    accent_tint: bool,
    primary_action: bool,
    palette: &ResolvedPalette,
    font: &FontRenderer,
) {
    let (kx, ky, kw, kh) = scale_rect(rect, out_scale);
    let rad = (9.0 * ks.clamp(0.75, 1.35)).min(kh * 0.28);

    // 底部轻微阴影以营造立体键帽触感
    if !pressed {
        fill_rrect(
            pixmap,
            kx,
            ky + 1.4 * out_scale,
            kw,
            kh,
            rad,
            RgbaColor::new(0, 0, 0, 78),
        );
    }

    let (bg_col, border_col, pri_col, sub_col) = if pressed {
        (
            palette.accent.with_alpha(242),
            palette.fg.with_alpha(230),
            palette.bg.with_alpha(255),
            palette.bg.with_alpha(215),
        )
    } else if primary_action {
        (
            palette.accent.with_alpha(216),
            palette.accent.with_alpha(250),
            palette.bg.with_alpha(255),
            palette.bg.with_alpha(210),
        )
    } else if accent_tint {
        (
            palette.accent.with_alpha(44),
            palette.accent.with_alpha(150),
            palette.accent.with_alpha(248),
            palette.fg.with_alpha(155),
        )
    } else {
        (
            palette.fg.with_alpha(26),
            palette.fg.with_alpha(48),
            palette.fg.with_alpha(244),
            palette.fg.with_alpha(132),
        )
    };

    let y_off = if pressed { 1.0 * out_scale } else { 0.0 };
    fill_rrect(pixmap, kx, ky + y_off, kw, kh, rad, bg_col);
    stroke_rrect(
        pixmap,
        kx + 0.5 * out_scale,
        ky + y_off + 0.5 * out_scale,
        kw - 1.0 * out_scale,
        kh - 1.0 * out_scale,
        rad,
        1.1 * out_scale,
        border_col,
    );

    if !sub.is_empty() {
        font.draw_text_fitted(
            &mut pixmap.as_mut(),
            sub,
            kx + kw * 0.5,
            ky + y_off + kh * 0.26,
            10.2 * ks,
            kw - 8.0 * out_scale,
            sub_col,
        );
        font.draw_text_fitted(
            &mut pixmap.as_mut(),
            primary,
            kx + kw * 0.5,
            ky + y_off + kh * 0.64,
            16.2 * ks,
            kw - 8.0 * out_scale,
            pri_col,
        );
    } else {
        let base_sz = if primary.chars().count() <= 2 {
            15.6 * ks
        } else {
            13.2 * ks
        };
        font.draw_text_fitted(
            &mut pixmap.as_mut(),
            primary,
            kx + kw * 0.5,
            ky + y_off + kh * 0.52,
            base_sz,
            kw - 8.0 * out_scale,
            pri_col,
        );
    }
}

fn draw_resize_grip(
    pixmap: &mut Pixmap,
    w: f32,
    h: f32,
    out_scale: f32,
    resizing: bool,
    palette: &ResolvedPalette,
) {
    let col = if resizing {
        palette.accent
    } else {
        palette.fg.with_alpha(120)
    };
    let mut paint = Paint::default();
    paint.set_color(to_skia_color(col));
    paint.anti_alias = true;
    let stroke = Stroke {
        width: 1.5 * out_scale,
        line_cap: LineCap::Round,
        ..Stroke::default()
    };
    let margin = 4.2 * out_scale;
    for step in [5.5f32, 9.8f32, 14.1f32] {
        let d = step * out_scale;
        let mut pb = PathBuilder::new();
        pb.move_to(w - margin - d, h - margin);
        pb.line_to(w - margin, h - margin - d);
        if let Some(path) = pb.finish() {
            pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
        }
    }
}

/// 渲染手机式九宫格输入法悬浮面板
#[allow(clippy::too_many_arguments)]
pub fn draw_nine_grid(
    pixmap: &mut Pixmap,
    out_scale: f32,
    layout: &NineGridLayout,
    engine: &T9Engine,
    gesture: &NineGridGestureState,
    resizing: bool,
    keyboard_active: bool,
    agent_active: bool,
    mouse_active: bool,
    palette: &ResolvedPalette,
    font: &FontRenderer,
) {
    pixmap.fill(Color::TRANSPARENT);
    let w = (layout.width as f32) * out_scale;
    let h = (layout.height as f32) * out_scale;
    let ks = layout.scale * out_scale;
    let hs = layout.scale.clamp(0.80, 1.26) * out_scale;

    // 1. 外面板背景卡片与边框
    let card_r = 15.0 * layout.scale.clamp(0.78, 1.22) * out_scale;
    fill_rrect(
        pixmap,
        1.0 * out_scale,
        1.0 * out_scale,
        w - 2.0 * out_scale,
        h - 2.0 * out_scale,
        card_r,
        palette.bg,
    );
    let border_col = if resizing || gesture.space_cursor_sliding {
        palette.accent
    } else {
        palette.accent.with_alpha(155)
    };
    stroke_rrect(
        pixmap,
        1.5 * out_scale,
        1.5 * out_scale,
        w - 3.0 * out_scale,
        h - 3.0 * out_scale,
        card_r,
        1.7 * out_scale,
        border_col,
    );

    // 2. 顶部拖拽与面板互切栏
    let header_h = (layout.header_h as f32) * out_scale;
    let grip_x = 10.0 * hs;
    let grip_w = 15.0 * hs;
    fill_rrect(
        pixmap,
        grip_x,
        header_h * 0.5 - 2.0 * out_scale,
        grip_w,
        4.0 * out_scale,
        2.0 * out_scale,
        palette.fg.with_alpha(110),
    );

    let mode_tag = match engine.sub_mode {
        T9SubMode::ZhT9 => "九宫格·中",
        T9SubMode::EnT9 => {
            if engine.en_multitap {
                "九宫格·拼"
            } else {
                "九宫格·英"
            }
        }
        T9SubMode::Num123 => "九宫格·数",
        T9SubMode::Symbols => "九宫格·符",
    };
    let leftmost_btn_x = layout
        .switch_mouse_btn
        .or(layout.switch_agent_btn)
        .or(layout.switch_kb_btn)
        .or(layout.settings_btn)
        .unwrap_or(layout.zoom_out_btn)
        .0 as f32
        * out_scale;
    let title_left = grip_x + grip_w + 5.0 * out_scale;
    let title_avail = (leftmost_btn_x - 5.0 * out_scale - title_left).max(28.0);
    font.draw_left_text_fitted(
        &mut pixmap.as_mut(),
        mode_tag,
        title_left,
        header_h * 0.52,
        11.4 * hs,
        title_avail,
        palette.fg.with_alpha(232),
    );

    if let Some(r) = layout.switch_mouse_btn {
        draw_chip(
            pixmap,
            out_scale,
            hs,
            r,
            "触控",
            10.0 * hs,
            mouse_active,
            palette,
            font,
        );
    }
    if let Some(r) = layout.switch_agent_btn {
        draw_chip(
            pixmap,
            out_scale,
            hs,
            r,
            "Agent",
            10.0 * hs,
            agent_active,
            palette,
            font,
        );
    }
    if let Some(r) = layout.switch_kb_btn {
        draw_chip(
            pixmap,
            out_scale,
            hs,
            r,
            "87键",
            10.0 * hs,
            keyboard_active,
            palette,
            font,
        );
    }
    if let Some(r) = layout.settings_btn {
        draw_chip(pixmap, out_scale, hs, r, "⚙", 12.6 * hs, false, palette, font);
    }

    let pct_str = format!("{}%", (layout.scale * 100.0).round() as i32);
    draw_chip(
        pixmap,
        out_scale,
        hs,
        layout.zoom_out_btn,
        "−",
        13.6 * hs,
        false,
        palette,
        font,
    );
    draw_chip(
        pixmap,
        out_scale,
        hs,
        layout.zoom_reset_btn,
        &pct_str,
        10.0 * hs,
        false,
        palette,
        font,
    );
    draw_chip(
        pixmap,
        out_scale,
        hs,
        layout.zoom_in_btn,
        "+",
        13.6 * hs,
        false,
        palette,
        font,
    );
    draw_chip(
        pixmap,
        out_scale,
        hs,
        layout.close_btn,
        "×",
        14.8 * hs,
        false,
        palette,
        font,
    );

    // 3. 编码预览与横向候选词条区
    let (cbx, cby, cbw, cbh) = scale_rect(layout.cand_box_rect, out_scale);
    fill_rrect(
        pixmap,
        cbx,
        cby,
        cbw,
        cbh,
        8.5 * ks,
        RgbaColor::new(0, 0, 0, 62),
    );
    stroke_rrect(
        pixmap,
        cbx,
        cby,
        cbw,
        cbh,
        8.5 * ks,
        1.0 * out_scale,
        palette.fg.with_alpha(38),
    );

    let (px, py, pw, ph) = scale_rect(layout.preedit_rect, out_scale);
    if engine.is_composing() && !engine.preedit_display.is_empty() {
        font.draw_left_text_fitted(
            &mut pixmap.as_mut(),
            &engine.preedit_display,
            px,
            py + ph * 0.54,
            11.4 * ks,
            pw,
            palette.accent.with_alpha(248),
        );
    } else {
        let idle_hint = match engine.sub_mode {
            T9SubMode::ZhT9 => "上滑键帽输数字 · 长按滑选单字母 · 左右搓空格移光标",
            T9SubMode::EnT9 => {
                if engine.en_multitap {
                    "英文[拼字母]模式 · 快连按循环选字母 · 点左栏切回预测词"
                } else {
                    "英文 T9 预测 · 连按出单词 · 左栏切大小写或[拼字母]"
                }
            }
            T9SubMode::Num123 => "数字小键盘 · 点[返回]回到主输入模式",
            T9SubMode::Symbols => "常用符号面板 · 左栏切换分类 · 右栏上下翻页",
        };
        font.draw_left_text_fitted(
            &mut pixmap.as_mut(),
            idle_hint,
            px,
            py + ph * 0.54,
            9.8 * ks,
            pw,
            palette.fg.with_alpha(118),
        );
    }

    if engine.expanded_candidates {
        let (sx, sy, sw, sh) = scale_rect(layout.cand_strip_rect, out_scale);
        let total = engine.candidates.len();
        let page = engine.candidate_scroll_offset / 16 + 1;
        let max_page = total.saturating_add(15) / 16;
        let info = format!("共 {} 个候选词 (第 {}/{} 页)", total, page, max_page.max(1));
        font.draw_left_text_fitted(
            &mut pixmap.as_mut(),
            &info,
            sx + 4.0 * out_scale,
            sy + sh * 0.52,
            11.5 * ks,
            sw - 8.0 * out_scale,
            palette.fg.with_alpha(190),
        );
    } else {
        for &(c_idx, rect) in &layout.cand_pills {
            let Some(cand) = engine.candidates.get(c_idx) else {
                continue;
            };
            let is_top = c_idx == 0;
            let is_pressed = gesture.pressed_hit == Some(NineGridHit::Candidate(c_idx))
                && !gesture.cand_drag_scrolling;
            let (rx, ry, rw, rh) = scale_rect(rect, out_scale);
            let bg = if is_pressed || is_top {
                palette.accent.with_alpha(if is_pressed { 245 } else { 215 })
            } else {
                palette.fg.with_alpha(22)
            };
            let fg = if is_pressed || is_top {
                palette.bg.with_alpha(255)
            } else {
                palette.fg.with_alpha(238)
            };
            fill_rrect(pixmap, rx, ry, rw, rh, 6.2 * ks, bg);
            font.draw_text_fitted(
                &mut pixmap.as_mut(),
                &cand.text,
                rx + rw * 0.5,
                ry + rh * 0.52,
                13.8 * ks,
                rw - 6.0 * out_scale,
                fg,
            );
        }
    }

    if let Some(exp_r) = layout.expand_btn {
        let icon = if engine.expanded_candidates { "⌃" } else { "⌄" };
        draw_chip(
            pixmap,
            out_scale,
            ks,
            exp_r,
            icon,
            12.8 * ks,
            engine.expanded_candidates,
            palette,
            font,
        );
    }

    // 4. 左栏（音节筛选 / Shift / 快捷标点 / 运算符 / 符号分类）
    let (lcx, lcy, lcw, lch) = scale_rect(layout.left_col_rect, out_scale);
    fill_rrect(
        pixmap,
        lcx,
        lcy,
        lcw,
        lch,
        9.0 * ks,
        RgbaColor::new(0, 0, 0, 44),
    );

    if let Some(sh_r) = layout.shift_btn {
        let (lbl, active) = match engine.shift_state {
            StickyState::Off => ("⇧ 小写", false),
            StickyState::OneShot => ("⇧ 首大", true),
            StickyState::Locked => ("⇪ 全大", true),
        };
        draw_keycap(
            pixmap,
            out_scale,
            ks,
            sh_r,
            lbl,
            "",
            gesture.pressed_hit == Some(NineGridHit::ShiftBtn),
            active,
            active && engine.shift_state == StickyState::Locked,
            palette,
            font,
        );
    }

    if let Some(mt_r) = layout.en_multitap_btn {
        let lbl = if engine.en_multitap {
            "拼字母✓"
        } else {
            "拼字母"
        };
        draw_keycap(
            pixmap,
            out_scale,
            ks,
            mt_r,
            lbl,
            "",
            gesture.pressed_hit == Some(NineGridHit::EnMultitapBtn),
            engine.en_multitap,
            engine.en_multitap,
            palette,
            font,
        );
    }

    for &(f_idx, rect) in &layout.filter_pills {
        if let Some(f) = engine.filters.get(f_idx) {
            let pressed = gesture.pressed_hit == Some(NineGridHit::Filter(f_idx));
            draw_keycap(
                pixmap,
                out_scale,
                ks,
                rect,
                &f.label,
                "",
                pressed,
                f_idx == 0,
                false,
                palette,
                font,
            );
        }
    }
    if let Some(r) = layout.filter_prev_btn {
        draw_chip(
            pixmap,
            out_scale,
            ks,
            r,
            "▲",
            10.0 * ks,
            engine.filter_scroll_offset > 0,
            palette,
            font,
        );
    }
    if let Some(r) = layout.filter_next_btn {
        let page_sz = if engine.sub_mode == T9SubMode::EnT9 {
            3
        } else {
            4
        };
        let has_more = engine.filter_scroll_offset + page_sz < engine.filters.len();
        draw_chip(pixmap, out_scale, ks, r, "▼", 10.0 * ks, has_more, palette, font);
    }

    for &(p_idx, sym, rect) in &layout.left_punct_btns {
        let pressed = gesture.pressed_hit == Some(NineGridHit::LeftPunct(p_idx));
        draw_keycap(
            pixmap, out_scale, ks, rect, sym, "", pressed, false, false, palette, font,
        );
    }

    for &(op, rect) in &layout.num_op_btns {
        let pressed = gesture.pressed_hit == Some(NineGridHit::NumOp(op));
        draw_keycap(
            pixmap,
            out_scale,
            ks,
            rect,
            &op.to_string(),
            "",
            pressed,
            false,
            false,
            palette,
            font,
        );
    }

    for &(ci, name, rect) in &layout.symbol_cat_btns {
        let selected = engine.symbol_cat_idx == ci;
        let pressed = gesture.pressed_hit == Some(NineGridHit::SymbolCat(ci));
        draw_keycap(
            pixmap, out_scale, ks, rect, name, "", pressed, selected, selected, palette, font,
        );
    }

    // 5. 中区：3x3 拇指键帽 / 展开候选大网格 / 符号分页网格
    for cell in &layout.grid_cells {
        let pressed = gesture.pressed_hit == Some(NineGridHit::DigitKey(cell.digit));
        let flick_armed = gesture.flick_preview == Some(cell.digit);
        if flick_armed {
            let num_lbl = format!("↑ {}", cell.digit);
            draw_keycap(
                pixmap,
                out_scale,
                ks,
                cell.rect,
                &num_lbl,
                "松手输数字",
                true,
                true,
                true,
                palette,
                font,
            );
        } else {
            draw_keycap(
                pixmap,
                out_scale,
                ks,
                cell.rect,
                cell.primary,
                cell.sub,
                pressed,
                false,
                false,
                palette,
                font,
            );
        }
    }

    for &(c_idx, rect) in &layout.expanded_cand_cells {
        if let Some(cand) = engine.candidates.get(c_idx) {
            let pressed = gesture.pressed_hit == Some(NineGridHit::Candidate(c_idx));
            draw_keycap(
                pixmap,
                out_scale,
                ks,
                rect,
                &cand.text,
                "",
                pressed,
                c_idx == 0,
                false,
                palette,
                font,
            );
        }
    }

    for &(s_idx, sym, rect) in &layout.symbol_cells {
        let pressed = gesture.pressed_hit == Some(NineGridHit::SymbolCell(s_idx));
        draw_keycap(
            pixmap, out_scale, ks, rect, sym, "", pressed, false, false, palette, font,
        );
    }

    // 6. 右栏动作键
    draw_keycap(
        pixmap,
        out_scale,
        ks,
        layout.backspace_btn,
        "⌫",
        "",
        gesture.pressed_hit == Some(NineGridHit::BackspaceBtn),
        false,
        false,
        palette,
        font,
    );

    if let Some(r) = layout.clear_or_aux_btn {
        let (lbl, tint) = if engine.sub_mode == T9SubMode::Num123 {
            ("=", false)
        } else if engine.is_composing() {
            ("重输", true)
        } else {
            ("/", false)
        };
        draw_keycap(
            pixmap,
            out_scale,
            ks,
            r,
            lbl,
            "",
            gesture.pressed_hit == Some(NineGridHit::ClearOrAuxBtn),
            tint,
            false,
            palette,
            font,
        );
    }

    if let Some(r) = layout.separator_btn {
        let (lbl, tint) = match engine.sub_mode {
            T9SubMode::Num123 => (".", false),
            T9SubMode::ZhT9 if engine.is_composing() => ("分词'", true),
            T9SubMode::ZhT9 => ("、", false),
            T9SubMode::EnT9 | T9SubMode::Symbols => ("'", false),
        };
        draw_keycap(
            pixmap,
            out_scale,
            ks,
            r,
            lbl,
            "",
            gesture.pressed_hit == Some(NineGridHit::SeparatorBtn),
            tint,
            false,
            palette,
            font,
        );
    }

    if let Some(r) = layout.expanded_prev_btn {
        draw_keycap(
            pixmap,
            out_scale,
            ks,
            r,
            "▲上页",
            "",
            gesture.pressed_hit == Some(NineGridHit::ExpandedPagePrev),
            engine.candidate_scroll_offset >= 16,
            false,
            palette,
            font,
        );
    }
    if let Some(r) = layout.expanded_next_btn {
        let has_next = engine.candidate_scroll_offset + 16 < engine.candidates.len();
        draw_keycap(
            pixmap,
            out_scale,
            ks,
            r,
            "▼下页",
            "",
            gesture.pressed_hit == Some(NineGridHit::ExpandedPageNext),
            has_next,
            false,
            palette,
            font,
        );
    }

    if let Some(r) = layout.symbol_prev_btn {
        draw_keycap(
            pixmap,
            out_scale,
            ks,
            r,
            "▲上页",
            "",
            gesture.pressed_hit == Some(NineGridHit::SymbolPagePrev),
            engine.symbol_page > 0,
            false,
            palette,
            font,
        );
    }
    if let Some(r) = layout.symbol_next_btn {
        let total = crate::t9_engine::SYMBOL_CATEGORIES
            .get(engine.symbol_cat_idx)
            .map(|x| x.1.len())
            .unwrap_or(0);
        let has_next = (engine.symbol_page + 1) * 16 < total;
        draw_keycap(
            pixmap,
            out_scale,
            ks,
            r,
            "▼下页",
            "",
            gesture.pressed_hit == Some(NineGridHit::SymbolPageNext),
            has_next,
            false,
            palette,
            font,
        );
    }

    // 7. 底栏：[符] [123/返回] [0?] [空格] [中/英] [确认/回车↵]
    let sym_lbl = if engine.sub_mode == T9SubMode::Symbols {
        "返回"
    } else {
        "符"
    };
    draw_keycap(
        pixmap,
        out_scale,
        ks,
        layout.symbols_toggle_btn,
        sym_lbl,
        "",
        gesture.pressed_hit == Some(NineGridHit::SymbolsToggleBtn),
        engine.sub_mode == T9SubMode::Symbols,
        engine.sub_mode == T9SubMode::Symbols,
        palette,
        font,
    );

    let num_lbl = if engine.sub_mode == T9SubMode::Num123 {
        "返回"
    } else {
        "123"
    };
    draw_keycap(
        pixmap,
        out_scale,
        ks,
        layout.num123_toggle_btn,
        num_lbl,
        "",
        gesture.pressed_hit == Some(NineGridHit::Num123ToggleBtn),
        engine.sub_mode == T9SubMode::Num123,
        engine.sub_mode == T9SubMode::Num123,
        palette,
        font,
    );

    if let Some(z_r) = layout.zero_digit_btn {
        draw_keycap(
            pixmap,
            out_scale,
            ks,
            z_r,
            "0",
            "",
            gesture.pressed_hit == Some(NineGridHit::DigitKey(0)),
            false,
            false,
            palette,
            font,
        );
    }

    let flick_zero_armed = gesture.flick_preview == Some(0);
    let (sp_lbl, sp_sub) = if gesture.space_cursor_sliding {
        ("◀ 滑动移光标 ▶", "")
    } else if flick_zero_armed {
        ("↑ 松手输 0", "")
    } else if engine.sub_mode == T9SubMode::Num123 {
        ("空格", "")
    } else if engine.is_composing() {
        ("空格·上屏", "0 ↑")
    } else {
        ("◀ 空格 ▶", "0 ↑")
    };
    draw_keycap(
        pixmap,
        out_scale,
        ks,
        layout.space_btn,
        sp_lbl,
        sp_sub,
        gesture.pressed_hit == Some(NineGridHit::SpaceBtn)
            || gesture.space_cursor_sliding
            || flick_zero_armed,
        gesture.space_cursor_sliding || flick_zero_armed,
        flick_zero_armed,
        palette,
        font,
    );

    if let Some(lang_r) = layout.lang_toggle_btn {
        let active_zh = match engine.sub_mode {
            T9SubMode::ZhT9 => true,
            T9SubMode::EnT9 => false,
            _ => engine.primary_lang == T9SubMode::ZhT9,
        };
        let lang_lbl = if active_zh { "中/英" } else { "英/中" };
        draw_keycap(
            pixmap,
            out_scale,
            ks,
            lang_r,
            lang_lbl,
            "",
            gesture.pressed_hit == Some(NineGridHit::LangToggleBtn),
            true,
            false,
            palette,
            font,
        );
    }

    let enter_lbl = if engine.is_composing() {
        "确认"
    } else {
        "回车↵"
    };
    draw_keycap(
        pixmap,
        out_scale,
        ks,
        layout.enter_btn,
        enter_lbl,
        "",
        gesture.pressed_hit == Some(NineGridHit::EnterBtn),
        false,
        true,
        palette,
        font,
    );

    // 8. 右下角斜纹缩放手柄
    draw_resize_grip(pixmap, w, h, out_scale, resizing, palette);

    // 9. 顶层悬浮长按单字母/标点滑选胶囊气泡
    if let Some(ref bubble) = gesture.bubble {
        let pr_log = bubble.popup_rect(layout.width, layout.scale);
        let (bx, by, bw, bh) = scale_rect(pr_log, out_scale);
        let rad = 9.5 * ks;
        fill_rrect(
            pixmap,
            bx,
            by + 2.5 * out_scale,
            bw,
            bh,
            rad,
            RgbaColor::new(0, 0, 0, 145),
        );
        fill_rrect(
            pixmap,
            bx,
            by,
            bw,
            bh,
            rad,
            palette.bg.with_alpha(252),
        );
        stroke_rrect(
            pixmap,
            bx,
            by,
            bw,
            bh,
            rad,
            1.6 * out_scale,
            palette.accent.with_alpha(245),
        );

        let pad = 5.0 * ks;
        let count = bubble.options.len().max(1);
        let cell_w = ((bw - pad * 2.0) / (count as f32)).max(12.0);
        for (idx, &ch) in bubble.options.iter().enumerate() {
            let cx = bx + pad + (idx as f32) * cell_w;
            let selected = idx == bubble.selected_idx;
            if selected {
                fill_rrect(
                    pixmap,
                    cx + 1.2 * out_scale,
                    by + 3.0 * out_scale,
                    cell_w - 2.4 * out_scale,
                    bh - 6.0 * out_scale,
                    6.5 * ks,
                    palette.accent,
                );
            }
            let disp = if ch.is_ascii_alphabetic() && engine.sub_mode == T9SubMode::EnT9 {
                match engine.shift_state {
                    StickyState::Off => ch.to_string(),
                    StickyState::OneShot | StickyState::Locked => {
                        ch.to_ascii_uppercase().to_string()
                    }
                }
            } else {
                ch.to_string()
            };
            let fg = if selected {
                palette.bg.with_alpha(255)
            } else {
                palette.fg.with_alpha(238)
            };
            font.draw_text_fitted(
                &mut pixmap.as_mut(),
                &disp,
                cx + cell_w * 0.5,
                by + bh * 0.52,
                if selected { 15.8 * ks } else { 14.0 * ks },
                cell_w - 3.0 * out_scale,
                fg,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::nine_grid::{long_press_options_for, LongPressBubble, NineGridHit};
    use crate::t9_engine::UserT9Dict;
    use std::time::Instant;

    #[test]
    fn draw_nine_grid_renders_all_submodes_expanded_grid_and_bubble_without_panic() {
        let cfg = AppConfig::default();
        let palette = cfg.resolve_palette();
        let font = FontRenderer::load_system_cjk();
        let mut eng = T9Engine::with_user_dict(UserT9Dict::new_in_memory());
        let mut gesture = NineGridGestureState::default();

        // 1. 中文九宫格组字态 + 长按气泡
        let now = Instant::now();
        for d in [6, 4, 4, 2, 6] {
            eng.on_digit_key(d, now);
        }
        let layout = NineGridLayout::compute(1.0, &eng, true, true, true, true);
        gesture.pressed_hit = Some(NineGridHit::DigitKey(6));
        gesture.bubble = Some(LongPressBubble {
            digit: 6,
            anchor_rect: layout.grid_cells[5].rect,
            options: long_press_options_for(6, T9SubMode::ZhT9),
            selected_idx: 1,
        });

        let mut pixmap = Pixmap::new(layout.width * 2, layout.height * 2).unwrap();
        draw_nine_grid(
            &mut pixmap,
            2.0,
            &layout,
            &eng,
            &gesture,
            false,
            false,
            true,
            false,
            &palette,
            &font,
        );
        assert!(pixmap.data().chunks_exact(4).any(|px| px[3] > 0));

        // 2. 展开 4x4 大候选网格
        gesture.reset();
        gesture.flick_preview = Some(0);
        draw_nine_grid(
            &mut pixmap,
            2.0,
            &layout,
            &eng,
            &gesture,
            false,
            false,
            true,
            false,
            &palette,
            &font,
        );
        gesture.flick_preview = Some(6);
        draw_nine_grid(
            &mut pixmap,
            2.0,
            &layout,
            &eng,
            &gesture,
            false,
            false,
            true,
            false,
            &palette,
            &font,
        );
        gesture.reset();
        eng.expanded_candidates = true;
        let exp_layout = NineGridLayout::compute(1.0, &eng, true, true, true, true);
        assert!(!exp_layout.expanded_cand_cells.is_empty());
        draw_nine_grid(
            &mut pixmap,
            2.0,
            &exp_layout,
            &eng,
            &gesture,
            false,
            false,
            true,
            false,
            &palette,
            &font,
        );

        // 3. 英文九宫格 + 123 数字小键盘 + 符号网格
        for mode_fn in [
            T9Engine::toggle_zh_en,
            T9Engine::toggle_num123,
            T9Engine::toggle_symbols,
        ] {
            let _ = mode_fn(&mut eng);
            let l = NineGridLayout::compute(1.0, &eng, true, true, true, true);
            let mut pm = Pixmap::new(l.width, l.height).unwrap();
            draw_nine_grid(
                &mut pm,
                1.0,
                &l,
                &eng,
                &gesture,
                false,
                true,
                false,
                true,
                &palette,
                &font,
            );
            assert!(pm.data().chunks_exact(4).any(|px| px[3] > 0));
        }
    }
}

