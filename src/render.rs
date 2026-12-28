use std::env;
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::fs;
use std::path::PathBuf;
#[cfg(target_os = "linux")]
use std::process::Command;

use ab_glyph::{Font, FontArc, PxScale, ScaleFont};
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, PixmapMut, Rect, Stroke,
    Transform,
};

use crate::agent_pad::{AgentCardStyle, AgentPadLayout};
use crate::config_ui::{
    ConfigField, ConfigHit, ConfigUiLayout, ConfigUiState, ACTION_PRESETS, CARD_STYLES,
    VOICE_KEY_PRESETS,
};
use crate::config::{
    ContextActionItemConfig, EdgeGestureConfig, RadialItemConfig, ResolvedPalette, RgbaColor,
    ShortcutItemConfig, SmartContextConfig, TrackpadConfig,
};
use crate::context::{
    is_builtin_scene_enabled, library_candidates_for_app_scene,
    library_candidates_for_builtin_scene, resolved_builtin_scene_items, ActionCandidate,
    BallOrbVisual, CapsuleActionStyle, ContextRingModel, ContextThemeTint, ALL_CONTEXT_SCENES,
};
use crate::input::KEY_SPACE;
use crate::keyboard::{KeyKind, KeyboardLayout, ModifierBank, StickyState, KEYS_87};
use crate::modes::ModeId;
use crate::updater::{UpdateState, UpdateStatus};

pub struct FontRenderer {
    fonts: Vec<FontArc>,
}

enum PositionedGlyph {
    FontGlyph {
        font_idx: usize,
        gid: ab_glyph::GlyphId,
        x: f32,
    },
    VectorIcon {
        ch: char,
        x: f32,
        advance: f32,
    },
}

impl FontRenderer {
    pub fn load_system_cjk() -> Self {
        let mut primary_candidates: Vec<PathBuf> = Vec::new();
        if let Ok(home) = env::var("HOME") {
            let h = PathBuf::from(home);
            primary_candidates
                .push(h.join(".local/share/fonts/maple-mono/MapleMono-NF-CN-Bold.ttf"));
            primary_candidates
                .push(h.join(".local/share/fonts/maple-mono/MapleMono-NF-CN-Regular.ttf"));
            #[cfg(target_os = "macos")]
            {
                primary_candidates.push(h.join("Library/Fonts/MapleMono-NF-CN-Bold.ttf"));
                primary_candidates.push(h.join("Library/Fonts/MapleMono-NF-CN-Regular.ttf"));
            }
        }
        #[cfg(target_os = "macos")]
        {
            primary_candidates.push(PathBuf::from("/System/Library/Fonts/Hiragino Sans GB.ttc"));
            primary_candidates.push(PathBuf::from("/System/Library/Fonts/STHeiti Medium.ttc"));
            primary_candidates.push(PathBuf::from("/System/Library/Fonts/STHeiti Light.ttc"));
            primary_candidates.push(PathBuf::from(
                "/System/Library/PrivateFrameworks/FontServices.framework/Versions/A/Resources/Reserved/PingFangUI.ttc",
            ));
            primary_candidates.push(PathBuf::from(
                "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
            ));
            primary_candidates.push(PathBuf::from("/Library/Fonts/Arial Unicode.ttf"));
        }
        primary_candidates.push(PathBuf::from(
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc",
        ));
        primary_candidates.push(PathBuf::from(
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        ));
        primary_candidates.push(PathBuf::from(
            "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
        ));
        primary_candidates.push(PathBuf::from("/usr/share/fonts/truetype/arphic/uming.ttc"));

        #[cfg(target_os = "linux")]
        if let Ok(out) = Command::new("fc-match")
            .args(["-f", "%{file}", "sans-serif:lang=zh"])
            .output()
        {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !s.is_empty() {
                    primary_candidates.push(PathBuf::from(s));
                }
            }
        }

        let mut fonts: Vec<FontArc> = Vec::new();
        let mut loaded_paths: Vec<PathBuf> = Vec::new();

        // 1. 加载主中文字体（仅取首个可用的主字体以保证整体字重一致）
        for path in primary_candidates {
            if !path.exists() || loaded_paths.contains(&path) {
                continue;
            }
            if let Ok(bytes) = fs::read(&path) {
                if let Ok(font) = FontArc::try_from_vec(bytes) {
                    fonts.push(font);
                    loaded_paths.push(path);
                    break;
                }
            }
        }

        // 2. 加载符号与技术图标矢量回退字体链（覆盖 ✓ ⚡ ✕ ⏹ ↵ ⇄ ␣ ✦ ▲ ▼ ⌘ ⚙ 等 Unicode 符号）
        #[allow(unused_mut)]
        let mut fallback_candidates: Vec<PathBuf> = vec![
            #[cfg(target_os = "macos")]
            PathBuf::from("/System/Library/Fonts/Apple Symbols.ttf"),
            #[cfg(target_os = "macos")]
            PathBuf::from("/System/Library/Fonts/CJKSymbolsFallback.ttc"),
            #[cfg(target_os = "macos")]
            PathBuf::from("/System/Library/Fonts/SFNS.ttf"),
            #[cfg(target_os = "macos")]
            PathBuf::from("/System/Library/Fonts/Menlo.ttc"),
            #[cfg(target_os = "macos")]
            PathBuf::from("/System/Library/Fonts/LucidaGrande.ttc"),
            #[cfg(target_os = "macos")]
            PathBuf::from("/System/Library/Fonts/Supplemental/Arial Unicode.ttf"),
            PathBuf::from("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"),
            PathBuf::from("/usr/share/fonts/truetype/noto/NotoSansSymbols-Bold.ttf"),
            PathBuf::from("/usr/share/fonts/truetype/noto/NotoSansSymbols2-Regular.ttf"),
            PathBuf::from("/usr/share/fonts/truetype/noto/NotoSansMath-Regular.ttf"),
            PathBuf::from("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"),
        ];
        #[cfg(target_os = "linux")]
        for query in ["Noto Sans Symbols 2", "Noto Sans Symbols", "DejaVu Sans"] {
            if let Ok(out) = Command::new("fc-match")
                .args(["-f", "%{file}", query])
                .output()
            {
                if out.status.success() {
                    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if !s.is_empty() {
                        fallback_candidates.push(PathBuf::from(s));
                    }
                }
            }
        }

        for path in fallback_candidates {
            if !path.exists() || loaded_paths.contains(&path) {
                continue;
            }
            if let Ok(bytes) = fs::read(&path) {
                if let Ok(font) = FontArc::try_from_vec(bytes) {
                    fonts.push(font);
                    loaded_paths.push(path);
                }
            }
        }

        if fonts.is_empty() {
            eprintln!("[gesturegear] 警告: 未找到系统矢量字体，界面文字可能无法完整渲染");
        }
        Self { fonts }
    }

    /// 在字体回退链中按字符查找首个具备真实矢量轮廓的字形
    pub fn resolve_char_glyph(&self, ch: char) -> Option<(usize, ab_glyph::GlyphId)> {
        if self.fonts.is_empty() {
            return None;
        }
        if ch.is_whitespace() {
            return Some((0, self.fonts[0].glyph_id(ch)));
        }
        for (idx, font) in self.fonts.iter().enumerate() {
            let gid = font.glyph_id(ch);
            if gid.0 != 0 {
                let probe =
                    gid.with_scale_and_position(PxScale::from(24.0), ab_glyph::point(2.0, 22.0));
                if let Some(outlined) = font.outline_glyph(probe) {
                    let b = outlined.px_bounds();
                    if b.width() >= 1.0 && b.height() >= 1.0 {
                        return Some((idx, gid));
                    }
                }
            }
        }
        None
    }

    fn layout_glyphs(&self, text: &str, px_size: f32) -> (Vec<PositionedGlyph>, f32) {
        let mut pen_x = 0.0f32;
        let mut prev_font_gid: Option<(usize, ab_glyph::GlyphId)> = None;
        let mut positioned = Vec::with_capacity(text.chars().count());

        for ch in text.chars() {
            if prefer_builtin_vector_icon(ch) {
                let adv = px_size * 0.96;
                positioned.push(PositionedGlyph::VectorIcon {
                    ch,
                    x: pen_x,
                    advance: adv,
                });
                pen_x += adv;
                prev_font_gid = None;
            } else if let Some((f_idx, gid)) = self.resolve_char_glyph(ch) {
                let scaled = self.fonts[f_idx].as_scaled(PxScale::from(px_size));
                if let Some((pf_idx, prev_gid)) = prev_font_gid {
                    if pf_idx == f_idx {
                        pen_x += scaled.kern(prev_gid, gid);
                    }
                }
                positioned.push(PositionedGlyph::FontGlyph {
                    font_idx: f_idx,
                    gid,
                    x: pen_x,
                });
                pen_x += scaled.h_advance(gid);
                prev_font_gid = Some((f_idx, gid));
            } else if has_builtin_vector_icon(ch) {
                let adv = px_size * 0.92;
                positioned.push(PositionedGlyph::VectorIcon {
                    ch,
                    x: pen_x,
                    advance: adv,
                });
                pen_x += adv;
                prev_font_gid = None;
            } else if let Some(primary) = self.fonts.first() {
                let scaled = primary.as_scaled(PxScale::from(px_size));
                let gid = scaled.glyph_id(ch);
                positioned.push(PositionedGlyph::FontGlyph {
                    font_idx: 0,
                    gid,
                    x: pen_x,
                });
                pen_x += scaled.h_advance(gid);
                prev_font_gid = None;
            }
        }

        (positioned, pen_x)
    }

    pub fn measure_text_width(&self, text: &str, px_size: f32) -> f32 {
        if self.fonts.is_empty() || text.is_empty() {
            return 0.0;
        }
        let (_, total_w) = self.layout_glyphs(text, px_size);
        total_w
    }

    /// 居中绘制文本，当文本宽度超过 max_width_px 时自动等比缩小字号以适配窄键帽与缩放态
    #[allow(clippy::too_many_arguments)]
    pub fn draw_text_fitted(
        &self,
        pixmap: &mut PixmapMut,
        text: &str,
        cx: f32,
        cy: f32,
        px_size: f32,
        max_width_px: f32,
        color: RgbaColor,
    ) {
        if text.is_empty() || color.a == 0 {
            return;
        }
        let mut final_px = px_size;
        if max_width_px > 4.0 {
            let w = self.measure_text_width(text, px_size);
            if w > max_width_px {
                final_px = (px_size * (max_width_px / w)).max(6.5);
            }
        }
        self.draw_centered_text(pixmap, text, cx, cy, final_px, color);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_left_text_fitted(
        &self,
        pixmap: &mut PixmapMut,
        text: &str,
        left_x: f32,
        cy: f32,
        px_size: f32,
        max_width_px: f32,
        color: RgbaColor,
    ) {
        if text.is_empty() || color.a == 0 {
            return;
        }
        let mut final_px = px_size;
        let mut w = self.measure_text_width(text, px_size);
        if max_width_px > 4.0 && w > max_width_px {
            final_px = (px_size * (max_width_px / w)).max(6.5);
            w = self.measure_text_width(text, final_px);
        }
        self.draw_centered_text(pixmap, text, left_x + w * 0.5, cy, final_px, color);
    }

    /// 在物理像素坐标系 (cx, cy) 居中绘制抗锯齿文本（支持跨字体符号回退与内置矢量图标兜底）
    pub fn draw_centered_text(
        &self,
        pixmap: &mut PixmapMut,
        text: &str,
        cx: f32,
        cy: f32,
        px_size: f32,
        color: RgbaColor,
    ) {
        let Some(primary) = self.fonts.first() else {
            return;
        };
        if text.is_empty() || color.a == 0 {
            return;
        }

        let (positioned, total_w) = self.layout_glyphs(text, px_size);
        let primary_scaled = primary.as_scaled(PxScale::from(px_size));
        let ascent = primary_scaled.ascent();
        let descent = primary_scaled.descent();
        let start_x = cx - total_w * 0.5;
        let baseline_y = cy + (ascent + descent) * 0.42;

        let width_i = pixmap.width() as i32;
        let height_i = pixmap.height() as i32;
        let mut vector_icons_to_draw: Vec<(char, f32, f32)> = Vec::new();

        {
            let pixels = pixmap.data_mut();
            for item in positioned {
                match item {
                    PositionedGlyph::FontGlyph { font_idx, gid, x } => {
                        let font = &self.fonts[font_idx];
                        let glyph = gid.with_scale_and_position(
                            PxScale::from(px_size),
                            ab_glyph::point(start_x + x, baseline_y),
                        );
                        if let Some(outlined) = font.outline_glyph(glyph) {
                            let bounds = outlined.px_bounds();
                            let min_x = bounds.min.x as i32;
                            let min_y = bounds.min.y as i32;
                            outlined.draw(|gx, gy, cov| {
                                if cov <= 0.01 {
                                    return;
                                }
                                let px = min_x + gx as i32;
                                let py = min_y + gy as i32;
                                if px < 0 || py < 0 || px >= width_i || py >= height_i {
                                    return;
                                }
                                let alpha_f = (color.a as f32 / 255.0) * cov.clamp(0.0, 1.0);
                                let src_a = (alpha_f * 255.0).round() as u32;
                                if src_a == 0 {
                                    return;
                                }
                                let src_r = ((color.r as f32) * alpha_f).round() as u32;
                                let src_g = ((color.g as f32) * alpha_f).round() as u32;
                                let src_b = ((color.b as f32) * alpha_f).round() as u32;

                                let idx = ((py * width_i + px) as usize) * 4;
                                let inv_a = 255 - src_a;
                                let dst_r = pixels[idx] as u32;
                                let dst_g = pixels[idx + 1] as u32;
                                let dst_b = pixels[idx + 2] as u32;
                                let dst_a = pixels[idx + 3] as u32;

                                pixels[idx] = (src_r + (dst_r * inv_a + 127) / 255).min(255) as u8;
                                pixels[idx + 1] =
                                    (src_g + (dst_g * inv_a + 127) / 255).min(255) as u8;
                                pixels[idx + 2] =
                                    (src_b + (dst_b * inv_a + 127) / 255).min(255) as u8;
                                pixels[idx + 3] =
                                    (src_a + (dst_a * inv_a + 127) / 255).min(255) as u8;
                            });
                        }
                    }
                    PositionedGlyph::VectorIcon { ch, x, advance } => {
                        vector_icons_to_draw.push((ch, start_x + x + advance * 0.5, cy));
                    }
                }
            }
        }

        for (ch, icx, icy) in vector_icons_to_draw {
            draw_builtin_vector_icon(pixmap, ch, icx, icy, px_size, color);
        }
    }
}

fn prefer_builtin_vector_icon(ch: char) -> bool {
    matches!(
        ch,
        '🪟' | '📄'
            | '📁'
            | '📦'
            | '🗑'
            | '👁'
            | '✎'
            | '☑'
            | '☐'
            | '↶'
            | '↩'
            | '⏏'
            | '◧'
            | '◨'
            | '⬒'
            | '⬓'
            | '⛶'
            | '❐'
            | '⊡'
            | '🔍'
            | '⌨'
            | '✂'
            | '🧹'
            | '↗'
            | '⋯'
            | '‹'
            | '›'
            | '🗂'
            | '🖍'
            | '💧'
            | '🔴'
            | '↻'
    )
}

fn has_builtin_vector_icon(ch: char) -> bool {
    prefer_builtin_vector_icon(ch)
        || matches!(
            ch,
            '✓' | '✔' | '⚡' | '✕' | '✖' | '⏹' | '↵' | '⇄' | '␣' | '✦' | '📋' | '🎤' | '⚙' | '⌘'
        )
}

fn draw_builtin_vector_icon(
    pixmap: &mut PixmapMut,
    ch: char,
    cx: f32,
    cy: f32,
    px_size: f32,
    col: RgbaColor,
) {
    let r = px_size * 0.34;
    let sw = (px_size * 0.115).max(1.3);
    let mut stroke_paint = Paint::default();
    stroke_paint.set_color(to_skia_color(col));
    stroke_paint.anti_alias = true;
    let stroke = Stroke {
        width: sw,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };

    match ch {
        '✓' | '✔' => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.85, cy + r * 0.05);
            pb.line_to(cx - r * 0.20, cy + r * 0.72);
            pb.line_to(cx + r * 0.90, cy - r * 0.68);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
            }
        }
        '✕' | '✖' => {
            let d = r * 0.68;
            let mut pb = PathBuilder::new();
            pb.move_to(cx - d, cy - d);
            pb.line_to(cx + d, cy + d);
            pb.move_to(cx + d, cy - d);
            pb.line_to(cx - d, cy + d);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
            }
        }
        '⏹' => {
            let s = r * 1.25;
            if let Some(rect) = Rect::from_xywh(cx - s * 0.5, cy - s * 0.5, s, s) {
                pixmap.fill_rect(rect, &stroke_paint, Transform::identity(), None);
            }
        }
        '⚡' => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx + r * 0.18, cy - r * 0.95);
            pb.line_to(cx - r * 0.58, cy + r * 0.08);
            pb.line_to(cx + r * 0.05, cy + r * 0.08);
            pb.line_to(cx - r * 0.18, cy + r * 0.95);
            pb.line_to(cx + r * 0.58, cy - r * 0.08);
            pb.line_to(cx - r * 0.05, cy - r * 0.08);
            pb.close();
            if let Some(p) = pb.finish() {
                pixmap.fill_path(&p, &stroke_paint, FillRule::Winding, Transform::identity(), None);
            }
        }
        '↵' => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx + r * 0.65, cy - r * 0.55);
            pb.line_to(cx + r * 0.65, cy + r * 0.22);
            pb.line_to(cx - r * 0.65, cy + r * 0.22);
            pb.move_to(cx - r * 0.25, cy - r * 0.18);
            pb.line_to(cx - r * 0.68, cy + r * 0.22);
            pb.line_to(cx - r * 0.25, cy + r * 0.62);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
            }
        }
        '⇄' => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.75, cy - r * 0.32);
            pb.line_to(cx + r * 0.75, cy - r * 0.32);
            pb.line_to(cx + r * 0.38, cy - r * 0.65);
            pb.move_to(cx + r * 0.75, cy + r * 0.32);
            pb.line_to(cx - r * 0.75, cy + r * 0.32);
            pb.line_to(cx - r * 0.38, cy + r * 0.65);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
            }
        }
        '␣' => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.75, cy + r * 0.08);
            pb.line_to(cx - r * 0.75, cy + r * 0.52);
            pb.line_to(cx + r * 0.75, cy + r * 0.52);
            pb.line_to(cx + r * 0.75, cy + r * 0.08);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
            }
        }
        '✦' => {
            let inner = r * 0.26;
            let mut pb = PathBuilder::new();
            pb.move_to(cx, cy - r);
            pb.quad_to(cx + inner, cy - inner, cx + r, cy);
            pb.quad_to(cx + inner, cy + inner, cx, cy + r);
            pb.quad_to(cx - inner, cy + inner, cx - r, cy);
            pb.quad_to(cx - inner, cy - inner, cx, cy - r);
            pb.close();
            if let Some(p) = pb.finish() {
                pixmap.fill_path(&p, &stroke_paint, FillRule::Winding, Transform::identity(), None);
            }
        }
        '📋' => {
            if let Some(path) =
                build_rounded_rect_path(cx - r * 0.65, cy - r * 0.68, r * 1.3, r * 1.5, r * 0.2)
            {
                pixmap.stroke_path(&path, &stroke_paint, &stroke, Transform::identity(), None);
            }
            if let Some(clip) = Rect::from_xywh(cx - r * 0.32, cy - r * 0.85, r * 0.64, r * 0.30) {
                pixmap.fill_rect(clip, &stroke_paint, Transform::identity(), None);
            }
        }
        '🎤' => {
            if let Some(path) =
                build_rounded_rect_path(cx - r * 0.35, cy - r * 0.85, r * 0.70, r * 1.05, r * 0.35)
            {
                pixmap.fill_path(&path, &stroke_paint, FillRule::Winding, Transform::identity(), None);
            }
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.62, cy - r * 0.10);
            pb.quad_to(cx, cy + r * 0.68, cx + r * 0.62, cy - r * 0.10);
            pb.move_to(cx, cy + r * 0.42);
            pb.line_to(cx, cy + r * 0.85);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
            }
        }
        '⚙' => {
            if let Some(outer) = PathBuilder::from_circle(cx, cy, r * 0.62) {
                pixmap.stroke_path(&outer, &stroke_paint, &stroke, Transform::identity(), None);
            }
            let mut pb = PathBuilder::new();
            for i in 0..6 {
                let a = (i as f32) * (PI / 3.0);
                pb.move_to(cx + r * 0.56 * a.cos(), cy + r * 0.56 * a.sin());
                pb.line_to(cx + r * 0.90 * a.cos(), cy + r * 0.90 * a.sin());
            }
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
            }
        }
        '⌘' => {
            let s = r * 0.34;
            if let Some(center) = Rect::from_xywh(cx - s, cy - s, s * 2.0, s * 2.0) {
                let mut pb = PathBuilder::new();
                pb.push_rect(center);
                if let Some(p) = pb.finish() {
                    pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
                }
            }
            for (dx, dy) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                if let Some(loop_c) =
                    PathBuilder::from_circle(cx + dx * s * 1.65, cy + dy * s * 1.65, s * 0.72)
                {
                    pixmap.stroke_path(&loop_c, &stroke_paint, &stroke, Transform::identity(), None);
                }
            }
        }
        '🪟' => {
            if let Some(p) =
                build_rounded_rect_path(cx - r * 0.86, cy - r * 0.72, r * 1.72, r * 1.44, r * 0.24)
            {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
            }
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.82, cy - r * 0.22);
            pb.line_to(cx + r * 0.82, cy - r * 0.22);
            pb.move_to(cx, cy - r * 0.22);
            pb.line_to(cx, cy + r * 0.68);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
            }
        }
        '📄' => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.62, cy - r * 0.82);
            pb.line_to(cx + r * 0.22, cy - r * 0.82);
            pb.line_to(cx + r * 0.64, cy - r * 0.38);
            pb.line_to(cx + r * 0.64, cy + r * 0.82);
            pb.line_to(cx - r * 0.62, cy + r * 0.82);
            pb.close();
            pb.move_to(cx + r * 0.20, cy - r * 0.80);
            pb.line_to(cx + r * 0.20, cy - r * 0.38);
            pb.line_to(cx + r * 0.62, cy - r * 0.38);
            pb.move_to(cx - r * 0.34, cy + r * 0.06);
            pb.line_to(cx + r * 0.34, cy + r * 0.06);
            pb.move_to(cx - r * 0.34, cy + r * 0.42);
            pb.line_to(cx + r * 0.22, cy + r * 0.42);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
            }
        }
        '📁' => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.86, cy - r * 0.62);
            pb.line_to(cx - r * 0.22, cy - r * 0.62);
            pb.line_to(cx - r * 0.02, cy - r * 0.36);
            pb.line_to(cx + r * 0.86, cy - r * 0.36);
            pb.line_to(cx + r * 0.86, cy + r * 0.68);
            pb.line_to(cx - r * 0.86, cy + r * 0.68);
            pb.close();
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
            }
        }
        '📦' => {
            if let Some(p) =
                build_rounded_rect_path(cx - r * 0.80, cy - r * 0.72, r * 1.60, r * 1.44, r * 0.20)
            {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
            }
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.78, cy - r * 0.20);
            pb.line_to(cx + r * 0.78, cy - r * 0.20);
            pb.move_to(cx, cy - r * 0.70);
            pb.line_to(cx, cy + r * 0.16);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
            }
        }
        '🗑' => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.82, cy - r * 0.50);
            pb.line_to(cx + r * 0.82, cy - r * 0.50);
            pb.move_to(cx - r * 0.32, cy - r * 0.50);
            pb.line_to(cx - r * 0.24, cy - r * 0.78);
            pb.line_to(cx + r * 0.24, cy - r * 0.78);
            pb.line_to(cx + r * 0.32, cy - r * 0.50);
            pb.move_to(cx - r * 0.62, cy - r * 0.48);
            pb.line_to(cx - r * 0.50, cy + r * 0.78);
            pb.line_to(cx + r * 0.50, cy + r * 0.78);
            pb.line_to(cx + r * 0.62, cy - r * 0.48);
            pb.move_to(cx - r * 0.18, cy - r * 0.18);
            pb.line_to(cx - r * 0.14, cy + r * 0.48);
            pb.move_to(cx + r * 0.18, cy - r * 0.18);
            pb.line_to(cx + r * 0.14, cy + r * 0.48);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
            }
        }
        '👁' => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.92, cy);
            pb.quad_to(cx, cy - r * 0.82, cx + r * 0.92, cy);
            pb.quad_to(cx, cy + r * 0.82, cx - r * 0.92, cy);
            pb.close();
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
            }
            if let Some(pupil) = PathBuilder::from_circle(cx, cy, r * 0.27) {
                pixmap.fill_path(&pupil, &stroke_paint, FillRule::Winding, Transform::identity(), None);
            }
        }
        '✎' => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.72, cy + r * 0.72);
            pb.line_to(cx - r * 0.60, cy + r * 0.24);
            pb.line_to(cx + r * 0.38, cy - r * 0.74);
            pb.line_to(cx + r * 0.74, cy - r * 0.38);
            pb.line_to(cx - r * 0.24, cy + r * 0.60);
            pb.close();
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
            }
        }
        '☑' | '☐' => {
            if let Some(p) =
                build_rounded_rect_path(cx - r * 0.76, cy - r * 0.76, r * 1.52, r * 1.52, r * 0.26)
            {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
            }
            if ch == '☑' {
                let mut pb = PathBuilder::new();
                pb.move_to(cx - r * 0.44, cy + r * 0.02);
                pb.line_to(cx - r * 0.10, cy + r * 0.38);
                pb.line_to(cx + r * 0.48, cy - r * 0.34);
                if let Some(p) = pb.finish() {
                    pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
                }
            }
        }
        '↶' | '↩' => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.68, cy - r * 0.12);
            pb.line_to(cx + r * 0.30, cy - r * 0.12);
            pb.quad_to(cx + r * 0.80, cy - r * 0.12, cx + r * 0.80, cy + r * 0.32);
            pb.quad_to(cx + r * 0.80, cy + r * 0.72, cx + r * 0.26, cy + r * 0.72);
            pb.line_to(cx - r * 0.25, cy + r * 0.72);
            pb.move_to(cx - r * 0.28, cy - r * 0.52);
            pb.line_to(cx - r * 0.72, cy - r * 0.12);
            pb.line_to(cx - r * 0.28, cy + r * 0.28);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
            }
        }
        '⏏' => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx, cy - r * 0.72);
            pb.line_to(cx - r * 0.72, cy + r * 0.14);
            pb.line_to(cx + r * 0.72, cy + r * 0.14);
            pb.close();
            if let Some(p) = pb.finish() {
                pixmap.fill_path(&p, &stroke_paint, FillRule::Winding, Transform::identity(), None);
            }
            let mut bar = PathBuilder::new();
            bar.move_to(cx - r * 0.70, cy + r * 0.58);
            bar.line_to(cx + r * 0.70, cy + r * 0.58);
            if let Some(p) = bar.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
            }
        }
        '◧' | '◨' | '⬒' | '⬓' => {
            let bx = cx - r * 0.84;
            let by = cy - r * 0.68;
            let bw = r * 1.68;
            let bh = r * 1.36;
            if let Some(p) = build_rounded_rect_path(bx, by, bw, bh, r * 0.22) {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
            }
            let fill_r = match ch {
                '◧' => Rect::from_xywh(bx + sw * 0.6, by + sw * 0.6, bw * 0.48, bh - sw * 1.2),
                '◨' => Rect::from_xywh(cx + sw * 0.2, by + sw * 0.6, bw * 0.48 - sw * 0.6, bh - sw * 1.2),
                '⬒' => Rect::from_xywh(bx + sw * 0.6, by + sw * 0.6, bw - sw * 1.2, bh * 0.48),
                _ => Rect::from_xywh(bx + sw * 0.6, cy + sw * 0.2, bw - sw * 1.2, bh * 0.48 - sw * 0.6),
            };
            if let Some(fr) = fill_r {
                pixmap.fill_rect(fr, &stroke_paint, Transform::identity(), None);
            }
        }
        '⛶' => {
            let d = r * 0.76;
            let arm = r * 0.38;
            let mut pb = PathBuilder::new();
            pb.move_to(cx - d, cy - d + arm);
            pb.line_to(cx - d, cy - d);
            pb.line_to(cx - d + arm, cy - d);
            pb.move_to(cx + d - arm, cy - d);
            pb.line_to(cx + d, cy - d);
            pb.line_to(cx + d, cy - d + arm);
            pb.move_to(cx - d, cy + d - arm);
            pb.line_to(cx - d, cy + d);
            pb.line_to(cx - d + arm, cy + d);
            pb.move_to(cx + d - arm, cy + d);
            pb.line_to(cx + d, cy + d);
            pb.line_to(cx + d, cy + d - arm);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
            }
        }
        '❐' => {
            if let Some(front) =
                build_rounded_rect_path(cx - r * 0.78, cy - r * 0.38, r * 1.16, r * 1.06, r * 0.18)
            {
                pixmap.stroke_path(&front, &stroke_paint, &stroke, Transform::identity(), None);
            }
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.34, cy - r * 0.40);
            pb.line_to(cx - r * 0.34, cy - r * 0.72);
            pb.line_to(cx + r * 0.76, cy - r * 0.72);
            pb.line_to(cx + r * 0.76, cy + r * 0.30);
            pb.line_to(cx + r * 0.40, cy + r * 0.30);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
            }
        }
        '⊡' => {
            if let Some(outer) =
                build_rounded_rect_path(cx - r * 0.82, cy - r * 0.68, r * 1.64, r * 1.36, r * 0.22)
            {
                pixmap.stroke_path(&outer, &stroke_paint, &stroke, Transform::identity(), None);
            }
            if let Some(inner) = Rect::from_xywh(cx - r * 0.36, cy - r * 0.28, r * 0.72, r * 0.56) {
                pixmap.fill_rect(inner, &stroke_paint, Transform::identity(), None);
            }
        }
        '🔍' => {
            if let Some(lens) = PathBuilder::from_circle(cx - r * 0.14, cy - r * 0.14, r * 0.54) {
                pixmap.stroke_path(&lens, &stroke_paint, &stroke, Transform::identity(), None);
            }
            let mut pb = PathBuilder::new();
            pb.move_to(cx + r * 0.26, cy + r * 0.26);
            pb.line_to(cx + r * 0.78, cy + r * 0.78);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
            }
        }
        '⌨' => {
            if let Some(frame) =
                build_rounded_rect_path(cx - r * 0.88, cy - r * 0.58, r * 1.76, r * 1.16, r * 0.22)
            {
                pixmap.stroke_path(&frame, &stroke_paint, &stroke, Transform::identity(), None);
            }
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.38, cy + r * 0.26);
            pb.line_to(cx + r * 0.38, cy + r * 0.26);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
            }
            for col_i in [-0.46f32, 0.0, 0.46] {
                if let Some(dot) =
                    PathBuilder::from_circle(cx + r * col_i, cy - r * 0.14, (sw * 0.68).max(1.1))
                {
                    pixmap.fill_path(&dot, &stroke_paint, FillRule::Winding, Transform::identity(), None);
                }
            }
        }
        '✂' => {
            for dy in [-0.42f32, 0.42] {
                if let Some(c) = PathBuilder::from_circle(cx - r * 0.52, cy + r * dy, r * 0.26) {
                    pixmap.stroke_path(&c, &stroke_paint, &stroke, Transform::identity(), None);
                }
            }
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.28, cy - r * 0.28);
            pb.line_to(cx + r * 0.78, cy + r * 0.52);
            pb.move_to(cx - r * 0.28, cy + r * 0.28);
            pb.line_to(cx + r * 0.78, cy - r * 0.52);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
            }
        }
        '🧹' => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx + r * 0.68, cy - r * 0.74);
            pb.line_to(cx - r * 0.08, cy + r * 0.04);
            pb.move_to(cx - r * 0.34, cy - r * 0.08);
            pb.line_to(cx + r * 0.12, cy + r * 0.36);
            pb.line_to(cx - r * 0.34, cy + r * 0.78);
            pb.line_to(cx - r * 0.78, cy + r * 0.34);
            pb.close();
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
            }
        }
        '↗' => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.58, cy + r * 0.58);
            pb.line_to(cx + r * 0.58, cy - r * 0.58);
            pb.move_to(cx - r * 0.08, cy - r * 0.58);
            pb.line_to(cx + r * 0.58, cy - r * 0.58);
            pb.line_to(cx + r * 0.58, cy + r * 0.08);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
            }
        }
        '⋯' => {
            let dr = (sw * 0.85).max(1.4);
            for dx in [-0.58f32, 0.0, 0.58] {
                if let Some(dot) = PathBuilder::from_circle(cx + r * dx, cy, dr) {
                    pixmap.fill_path(&dot, &stroke_paint, FillRule::Winding, Transform::identity(), None);
                }
            }
        }
        '‹' => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx + r * 0.28, cy - r * 0.62);
            pb.line_to(cx - r * 0.34, cy);
            pb.line_to(cx + r * 0.28, cy + r * 0.62);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
            }
        }
        '›' => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.28, cy - r * 0.62);
            pb.line_to(cx + r * 0.34, cy);
            pb.line_to(cx - r * 0.28, cy + r * 0.62);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
            }
        }
        '🗂' => {
            if let Some(back) =
                build_rounded_rect_path(cx - r * 0.72, cy - r * 0.76, r * 1.56, r * 1.12, r * 0.18)
            {
                pixmap.stroke_path(&back, &stroke_paint, &stroke, Transform::identity(), None);
            }
            if let Some(front) =
                build_rounded_rect_path(cx - r * 0.88, cy - r * 0.34, r * 1.56, r * 1.12, r * 0.18)
            {
                pixmap.stroke_path(&front, &stroke_paint, &stroke, Transform::identity(), None);
            }
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.56, cy + r * 0.08);
            pb.line_to(cx + r * 0.34, cy + r * 0.08);
            pb.move_to(cx - r * 0.56, cy + r * 0.42);
            pb.line_to(cx + r * 0.14, cy + r * 0.42);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
            }
        }
        '🖍' => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.74, cy + r * 0.56);
            pb.line_to(cx - r * 0.54, cy + r * 0.06);
            pb.line_to(cx + r * 0.34, cy - r * 0.82);
            pb.line_to(cx + r * 0.76, cy - r * 0.40);
            pb.line_to(cx - r * 0.12, cy + r * 0.48);
            pb.close();
            pb.move_to(cx - r * 0.82, cy + r * 0.82);
            pb.line_to(cx + r * 0.68, cy + r * 0.82);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
            }
        }
        '💧' => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx, cy - r * 0.88);
            pb.quad_to(cx + r * 0.74, cy + r * 0.05, cx + r * 0.62, cy + r * 0.42);
            pb.quad_to(cx + r * 0.46, cy + r * 0.88, cx, cy + r * 0.88);
            pb.quad_to(cx - r * 0.46, cy + r * 0.88, cx - r * 0.62, cy + r * 0.42);
            pb.quad_to(cx - r * 0.74, cy + r * 0.05, cx, cy - r * 0.88);
            pb.close();
            if let Some(p) = pb.finish() {
                pixmap.fill_path(&p, &stroke_paint, FillRule::Winding, Transform::identity(), None);
            }
        }
        '🔴' => {
            if let Some(c) = PathBuilder::from_circle(cx, cy, r * 0.68) {
                pixmap.fill_path(&c, &stroke_paint, FillRule::Winding, Transform::identity(), None);
            }
        }
        '↻' => {
            let rr = r * 0.68;
            let mut pb = PathBuilder::new();
            let steps = 14;
            for i in 0..=steps {
                let a = -PI * 0.75 + (i as f32 / steps as f32) * (PI * 1.55);
                let px = cx + rr * a.cos();
                let py = cy + rr * a.sin();
                if i == 0 {
                    pb.move_to(px, py);
                } else {
                    pb.line_to(px, py);
                }
            }
            let tip_a = -PI * 0.75 + PI * 1.55;
            let tx = cx + rr * tip_a.cos();
            let ty = cy + rr * tip_a.sin();
            pb.move_to(tx - r * 0.36, ty - r * 0.14);
            pb.line_to(tx, ty);
            pb.line_to(tx + r * 0.14, ty - r * 0.38);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, Transform::identity(), None);
            }
        }
        _ => {}
    }
}

fn to_skia_color(c: RgbaColor) -> Color {
    Color::from_rgba8(c.r, c.g, c.b, c.a)
}

/// 将 tiny-skia 的预乘 RGBA8888 拷贝为 Wayland Argb8888 (小端内存序 BGRA8888)
#[allow(dead_code)]
pub fn copy_pixmap_to_argb8888(pixmap: &Pixmap, dst_bgra: &mut [u8]) {
    let src = pixmap.data();
    let len = src.len().min(dst_bgra.len());
    for (s, d) in src[..len].chunks_exact(4).zip(dst_bgra[..len].chunks_exact_mut(4)) {
        d[0] = s[2]; // B
        d[1] = s[1]; // G
        d[2] = s[0]; // R
        d[3] = s[3]; // A
    }
}

pub fn resolve_context_tint_color(tint: ContextThemeTint, palette: &ResolvedPalette) -> RgbaColor {
    match tint {
        ContextThemeTint::Content => RgbaColor::new(56, 189, 248, 255),
        ContextThemeTint::MultiSelect => RgbaColor::new(52, 211, 153, 255),
        ContextThemeTint::Window => RgbaColor::new(167, 139, 250, 255),
        ContextThemeTint::UndoShield => {
            let _ = palette;
            RgbaColor::new(251, 191, 36, 255)
        }
    }
}

/// 计算悬浮球右下角信息徽章的局部逻辑圆心与半径 `(cx, cy, r)`
pub fn ball_badge_geometry(ball_surf_size: u32, ball_diameter: u32) -> (f64, f64, f64) {
    let half = (ball_surf_size as f64) * 0.5;
    let r = (ball_diameter as f64) * 0.5;
    let bx = (half + r * 0.66).min(ball_surf_size as f64 - 11.0);
    let by = (half + r * 0.66).min(ball_surf_size as f64 - 11.0);
    let br = (r * 0.38).clamp(9.2, 13.0);
    (bx, by, br)
}

/// 渲染悬浮球表面（支持收起态、单面板展开态、多面板同屏平铺态徽标与智能情境感应角标）
#[allow(clippy::too_many_arguments)]
pub fn draw_ball(
    pixmap: &mut Pixmap,
    scale: f32,
    ball_diameter: f32,
    mode: ModeId,
    multi_panel: bool,
    pressed: bool,
    drag_locked: bool,
    opacity: f32,
    orb_visual: Option<&BallOrbVisual>,
    palette: &ResolvedPalette,
    font: &FontRenderer,
) {
    pixmap.fill(Color::TRANSPARENT);
    let w = pixmap.width() as f32;
    let h = pixmap.height() as f32;
    let cx = w * 0.5;
    let cy = h * 0.5;
    let r = (ball_diameter * 0.5) * scale;

    let ctx_tint_col = orb_visual
        .and_then(|o| o.tint)
        .map(|t| resolve_context_tint_color(t, palette));

    // 柔和外阴影
    for i in (1..=3).rev() {
        let expand = (i as f32) * 1.8 * scale;
        let alpha = ((22 - i * 5) as f32 * opacity).round() as u8;
        fill_circle(
            pixmap,
            cx,
            cy + 1.2 * scale,
            r + expand,
            RgbaColor::new(0, 0, 0, alpha),
        );
    }

    // 主球体底色
    let base_bg = palette.bg.scale_alpha(opacity);
    fill_circle(pixmap, cx, cy, r, base_bg);

    // 外圈边框（智能情境激活时呈现对应语义色环，面板展开或按住时高亮）
    let ring_color = if multi_panel || mode != ModeId::Ball || pressed {
        palette.accent.scale_alpha(opacity)
    } else if let Some(tc) = ctx_tint_col {
        tc.scale_alpha(opacity)
    } else {
        palette.fg.with_alpha(130).scale_alpha(opacity)
    };
    stroke_circle(
        pixmap,
        cx,
        cy,
        r - 1.1 * scale,
        2.3 * scale,
        ring_color,
    );

    if multi_panel {
        // 多面板同屏平铺专属分屏网格矢量徽标 (Bento Tiled Layout)
        let accent_col = palette.accent.scale_alpha(opacity);
        let fg_col = palette.fg.scale_alpha(opacity);
        let cr = 2.4 * scale;

        fill_rounded_rect(
            pixmap,
            cx - r * 0.56,
            cy - r * 0.44,
            r * 0.48,
            r * 0.88,
            cr,
            palette.accent.with_alpha(52).scale_alpha(opacity),
        );
        stroke_rounded_rect(
            pixmap,
            cx - r * 0.56,
            cy - r * 0.44,
            r * 0.48,
            r * 0.88,
            cr,
            1.85 * scale,
            accent_col,
        );
        stroke_rounded_rect(
            pixmap,
            cx + r * 0.04,
            cy - r * 0.44,
            r * 0.52,
            r * 0.39,
            cr,
            1.75 * scale,
            fg_col,
        );
        stroke_rounded_rect(
            pixmap,
            cx + r * 0.04,
            cy + r * 0.05,
            r * 0.52,
            r * 0.39,
            cr,
            1.75 * scale,
            fg_col,
        );
        if drag_locked {
            fill_circle(
                pixmap,
                cx + r * 0.52,
                cy - r * 0.52,
                4.2 * scale,
                palette.accent,
            );
        }
    } else {
        match mode {
            ModeId::Ball => {
                if let Some(ch) = orb_visual.and_then(|o| o.center_icon) {
                    let halo_alpha = if ch == '🖍' { 84 } else { 44 };
                    let halo = ctx_tint_col
                        .unwrap_or(palette.accent)
                        .with_alpha(halo_alpha)
                        .scale_alpha(opacity);
                    fill_circle(pixmap, cx, cy, r * 0.72, halo);
                    let glyph_col = if pressed {
                        palette.accent
                    } else {
                        ctx_tint_col
                            .unwrap_or(palette.fg)
                            .with_alpha(248)
                            .scale_alpha(opacity)
                    };
                    let s = ch.to_string();
                    font.draw_centered_text(
                        &mut pixmap.as_mut(),
                        &s,
                        cx,
                        cy,
                        r * 0.88,
                        glyph_col,
                    );
                } else {
                    // 经典手机悬浮球双层同心圆质感
                    let outer_core = palette.fg.with_alpha(62).scale_alpha(opacity);
                    fill_circle(pixmap, cx, cy, r * 0.62, outer_core);

                    let inner_core = if pressed {
                        palette.accent.with_alpha(235)
                    } else {
                        palette.fg.with_alpha(215).scale_alpha(opacity)
                    };
                    fill_circle(pixmap, cx, cy, r * 0.36, inner_core);
                }
            }
            ModeId::Mouse => {
                let icon_col = if drag_locked {
                    palette.accent.scale_alpha(opacity)
                } else {
                    palette.fg.scale_alpha(opacity)
                };
                let mw = r * 0.68;
                let mh = r * 1.02;
                stroke_rounded_rect(
                    pixmap,
                    cx - mw * 0.5,
                    cy - mh * 0.5,
                    mw,
                    mh,
                    mw * 0.48,
                    2.1 * scale,
                    icon_col,
                );
                draw_line(
                    pixmap,
                    cx,
                    cy - mh * 0.30,
                    cx,
                    cy - mh * 0.06,
                    2.2 * scale,
                    palette.accent.scale_alpha(opacity),
                );
                if drag_locked {
                    fill_circle(
                        pixmap,
                        cx + r * 0.52,
                        cy - r * 0.52,
                        4.2 * scale,
                        palette.accent,
                    );
                }
            }
            ModeId::Keyboard => {
                let icon_col = if drag_locked {
                    palette.accent.scale_alpha(opacity)
                } else {
                    palette.fg.scale_alpha(opacity)
                };
                let kw = r * 1.14;
                let kh = r * 0.76;
                stroke_rounded_rect(
                    pixmap,
                    cx - kw * 0.5,
                    cy - kh * 0.5,
                    kw,
                    kh,
                    3.8 * scale,
                    2.0 * scale,
                    icon_col,
                );
                let dot_r = 1.25 * scale;
                for row in 0..2 {
                    let dy = cy - kh * 0.21 + (row as f32) * kh * 0.26;
                    for col in 0..4 {
                        let dx = cx - kw * 0.29 + (col as f32) * (kw * 0.193);
                        fill_circle(pixmap, dx, dy, dot_r, icon_col);
                    }
                }
                draw_line(
                    pixmap,
                    cx - kw * 0.22,
                    cy + kh * 0.27,
                    cx + kw * 0.22,
                    cy + kh * 0.27,
                    1.8 * scale,
                    palette.accent.scale_alpha(opacity),
                );
                if drag_locked {
                    fill_circle(
                        pixmap,
                        cx + r * 0.52,
                        cy - r * 0.52,
                        4.2 * scale,
                        palette.accent,
                    );
                }
            }
            ModeId::NineGrid => {
                let step = r * 0.44;
                let dot_r = (2.4 * scale).max(1.6);
                let dot_col = palette.accent.scale_alpha(opacity);
                for gr in -1..=1 {
                    for gc in -1..=1 {
                        fill_circle(
                            pixmap,
                            cx + (gc as f32) * step,
                            cy + (gr as f32) * step,
                            dot_r,
                            if gr == 0 && gc == 0 {
                                palette.fg.scale_alpha(opacity)
                            } else {
                                dot_col
                            },
                        );
                    }
                }
            }
            ModeId::Agent => {
                draw_sparkle_star(
                    pixmap,
                    cx - r * 0.06,
                    cy + r * 0.04,
                    r * 0.54,
                    palette.accent.scale_alpha(opacity),
                );
                draw_sparkle_star(
                    pixmap,
                    cx + r * 0.36,
                    cy - r * 0.34,
                    r * 0.22,
                    palette.fg.scale_alpha(opacity),
                );
            }
        }
    }

    // 绘制右下角非点击态信息徽章（如 Finder 多选文件计数 `3`、撤销护盾 `↶`；可点击快捷入口由浮球下方独立大尺寸胶囊 BallPills 承载）
    if let Some(badge_txt) = orb_visual
        .filter(|o| !o.badge_clickable_to_expand)
        .and_then(|o| o.badge_text.as_deref())
    {
        if !badge_txt.is_empty() {
            let surf_logical = (w / scale.max(1.0)).round() as u32;
            let (bx_l, by_l, br_l) = ball_badge_geometry(surf_logical, ball_diameter.round() as u32);
            let bx = (bx_l as f32) * scale;
            let by = (by_l as f32) * scale;
            let br = (br_l as f32) * scale;
            let badge_alpha = opacity.max(0.84);
            let border_col = ctx_tint_col
                .unwrap_or_else(|| palette.accent.with_alpha(225))
                .scale_alpha(badge_alpha);

            fill_circle(
                pixmap,
                bx,
                by + 0.8 * scale,
                br + 1.2 * scale,
                RgbaColor::new(0, 0, 0, (95.0 * badge_alpha) as u8),
            );
            fill_circle(
                pixmap,
                bx,
                by,
                br,
                palette.bg.with_alpha(248).scale_alpha(badge_alpha),
            );
            stroke_circle(pixmap, bx, by, br - 0.6 * scale, 1.6 * scale, border_col);
            font.draw_text_fitted(
                &mut pixmap.as_mut(),
                badge_txt,
                bx,
                by,
                br * 1.18,
                br * 1.65,
                palette.fg.with_alpha(250).scale_alpha(badge_alpha),
            );
        }
    }
}

/// 智能感应自适应环状轮盘几何布局（复用 360° / 贴边 180° / 角落 90° 数学模型，彻底消除胶囊与轮盘重叠）
#[derive(Debug, Clone)]
pub struct ContextRingLayout {
    pub scale: f32,
    pub radial: RadialLayout,
}

impl ContextRingLayout {
    pub fn compute(
        model: &ContextRingModel,
        desired_scale: f32,
        screen_w: u32,
        screen_h: u32,
        ball_rect: (i32, i32, u32),
        position_mode: &str,
    ) -> Self {
        let s = desired_scale.clamp(0.75, 1.50);
        let n = model.items.len();
        let inner_r = (35.0 * s).max(26.0);
        let base_outer = match n {
            0..=5 => 118.0,
            6..=7 => 132.0,
            8..=9 => 144.0,
            _ => 156.0,
        };
        let outer_r = (base_outer * s).clamp(86.0, 224.0);

        let (bx, by, bsize) = ball_rect;
        let bcx = bx as f32 + bsize as f32 * 0.5;
        let bcy = by as f32 + bsize as f32 * 0.5;

        let use_cursor = position_mode.eq_ignore_ascii_case("cursor") && model.anchor_click.is_some();
        let (acx, acy) = if use_cursor {
            let (ax, ay) = model.anchor_click.unwrap_or((bcx as f64, bcy as f64));
            (
                (ax as f32).clamp(36.0, (screen_w as f32 - 36.0).max(36.0)),
                (ay as f32).clamp(52.0, (screen_h as f32 - 36.0).max(52.0)),
            )
        } else {
            (bcx, bcy)
        };

        let radial = RadialLayout::compute(acx, acy, screen_w, screen_h, inner_r, outer_r, n);
        Self { scale: s, radial }
    }

    pub fn hit_test(&self, lx: f64, ly: f64) -> RadialHit {
        self.radial.hit_test_local(lx as f32, ly as f32, false)
    }
}

/// 渲染智能感应环状轮盘（带语义色扇区分级与自适应防溢出中心圆盘）
#[allow(clippy::too_many_arguments)]
pub fn draw_context_ring(
    pixmap: &mut Pixmap,
    out_scale: f32,
    layout: &ContextRingLayout,
    model: &ContextRingModel,
    hovered_idx: Option<usize>,
    pressed_idx: Option<usize>,
    flashing_idx: Option<usize>,
    voice_active: bool,
    palette: &ResolvedPalette,
    font: &FontRenderer,
) {
    pixmap.fill(Color::TRANSPARENT);
    let rlayout = &layout.radial;
    let s = layout.scale;
    let cx = rlayout.center_local_x * out_scale;
    let cy = rlayout.center_local_y * out_scale;
    let inner_r = rlayout.inner_r * out_scale;
    let tint_col = resolve_context_tint_color(model.tint, palette);

    let green = RgbaColor::new(52, 211, 153, 255);
    let red = RgbaColor::new(248, 113, 113, 255);
    let amber = RgbaColor::new(251, 191, 36, 255);

    for (idx, item) in model.items.iter().enumerate() {
        let is_voice = matches!(item.action.as_str(), "voice" | "voice_input");
        let is_pressed = pressed_idx == Some(idx)
            || flashing_idx == Some(idx)
            || (is_voice && voice_active);
        let is_hovered = hovered_idx == Some(idx);
        let is_lit = is_pressed || is_hovered;

        let outer_r = if is_lit {
            (rlayout.outer_r + 7.5) * out_scale
        } else {
            rlayout.outer_r * out_scale
        };
        let (a0, a1) = rlayout.sector_angles(idx);

        if let Some(path) =
            build_annular_sector_path(cx, cy, inner_r + 3.2 * out_scale, outer_r, a0, a1)
        {
            let (base_fill, stroke_col, sw_px) = if is_lit {
                let hi = match item.style {
                    CapsuleActionStyle::Danger => red.with_alpha(238),
                    CapsuleActionStyle::Success | CapsuleActionStyle::ActiveToggle => {
                        green.with_alpha(238)
                    }
                    CapsuleActionStyle::Warning => amber.with_alpha(242),
                    _ => tint_col.with_alpha(238),
                };
                (hi, palette.fg.with_alpha(255), 2.2 * out_scale)
            } else {
                match item.style {
                    CapsuleActionStyle::ActiveToggle => (
                        palette.bg.with_alpha(236),
                        green.with_alpha(235),
                        2.0 * out_scale,
                    ),
                    CapsuleActionStyle::Danger => (
                        palette.bg.with_alpha(234),
                        red.with_alpha(175),
                        1.55 * out_scale,
                    ),
                    CapsuleActionStyle::Warning => (
                        palette.bg.with_alpha(236),
                        amber.with_alpha(210),
                        1.75 * out_scale,
                    ),
                    CapsuleActionStyle::Success => (
                        palette.bg.with_alpha(234),
                        green.with_alpha(185),
                        1.6 * out_scale,
                    ),
                    CapsuleActionStyle::Primary => (
                        palette.bg.with_alpha(236),
                        tint_col.with_alpha(205),
                        1.65 * out_scale,
                    ),
                    CapsuleActionStyle::Accent => (
                        palette.bg.with_alpha(234),
                        palette.accent.with_alpha(165),
                        1.45 * out_scale,
                    ),
                    CapsuleActionStyle::Subtle => (
                        palette.bg.with_alpha(226),
                        palette.fg.with_alpha(85),
                        1.2 * out_scale,
                    ),
                    CapsuleActionStyle::Normal => (
                        palette.bg.with_alpha(232),
                        tint_col.with_alpha(125),
                        1.35 * out_scale,
                    ),
                }
            };

            let mut paint = Paint::default();
            paint.set_color(to_skia_color(base_fill));
            paint.anti_alias = true;
            pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);

            // 未按下但自带强语义色彩的扇区叠加一层柔和色泽，触屏余光一眼定位「删除/多选/最大化」
            if !is_lit {
                let overlay = match item.style {
                    CapsuleActionStyle::ActiveToggle => Some(green.with_alpha(58)),
                    CapsuleActionStyle::Danger => Some(red.with_alpha(34)),
                    CapsuleActionStyle::Warning => Some(amber.with_alpha(44)),
                    CapsuleActionStyle::Success => Some(green.with_alpha(36)),
                    CapsuleActionStyle::Primary => Some(tint_col.with_alpha(32)),
                    _ => None,
                };
                if let Some(ov) = overlay {
                    let mut opaint = Paint::default();
                    opaint.set_color(to_skia_color(ov));
                    opaint.anti_alias = true;
                    pixmap.fill_path(&path, &opaint, FillRule::Winding, Transform::identity(), None);
                }
            }

            let mut spaint = Paint::default();
            spaint.set_color(to_skia_color(stroke_col));
            spaint.anti_alias = true;
            let stroke = Stroke {
                width: sw_px,
                line_join: LineJoin::Round,
                ..Stroke::default()
            };
            pixmap.stroke_path(&path, &spaint, &stroke, Transform::identity(), None);
        }

        let slice_span = (a1 - a0).abs();
        let mid_a = (a0 + a1) * 0.5;
        let label_ratio = if slice_span < 0.36 {
            if idx % 2 == 0 { 0.48 } else { 0.67 }
        } else {
            0.55
        };
        let label_r = inner_r + (outer_r - inner_r) * label_ratio;
        let lx = cx + label_r * mid_a.cos();
        let ly = cy + label_r * mid_a.sin();
        let text_col = if is_lit {
            palette.bg.with_alpha(255)
        } else {
            match item.style {
                CapsuleActionStyle::ActiveToggle => green.with_alpha(255),
                CapsuleActionStyle::Warning => amber.with_alpha(255),
                _ => palette.fg.with_alpha(250),
            }
        };
        let base_font = if slice_span < 0.36 { 11.2 } else { 12.8 };
        let font_px = if is_lit {
            (base_font + 1.2) * s * out_scale
        } else {
            base_font * s * out_scale
        };
        let chord_w = (2.0 * label_r * (slice_span * 0.46).sin()).abs();
        let radial_band = (outer_r - inner_r) * 0.88;
        let max_label_w = chord_w.max(radial_band * 0.72).min(radial_band * 1.18);

        font.draw_text_fitted(
            &mut pixmap.as_mut(),
            &item.label,
            lx,
            ly,
            font_px,
            max_label_w,
            text_col,
        );
    }

    // 中心圆盘：展示当前感应类型图标与短标签（悬停/按住扇区时展示动作名，严格限制宽度不溢出圆环）
    let hub_r = (inner_r - 2.0 * out_scale).max(16.0 * out_scale);
    fill_circle(pixmap, cx, cy, hub_r, palette.bg.with_alpha(246));
    stroke_circle(
        pixmap,
        cx,
        cy,
        hub_r,
        2.1 * out_scale,
        tint_col.with_alpha(225),
    );

    let active_idx = pressed_idx.or(hovered_idx);
    if let Some(act_label) = active_idx.and_then(|i| model.items.get(i)).map(|it| it.label.as_str())
    {
        font.draw_text_fitted(
            &mut pixmap.as_mut(),
            act_label,
            cx,
            cy,
            12.2 * s * out_scale,
            hub_r * 1.66,
            tint_col,
        );
    } else {
        let icon_str = model.center_icon.to_string();
        font.draw_centered_text(
            &mut pixmap.as_mut(),
            &icon_str,
            cx,
            cy - hub_r * 0.24,
            15.0 * s * out_scale,
            tint_col.with_alpha(248),
        );
        font.draw_text_fitted(
            &mut pixmap.as_mut(),
            &model.tag,
            cx,
            cy + hub_r * 0.34,
            10.6 * s * out_scale,
            hub_r * 1.62,
            palette.fg.with_alpha(232),
        );
    }
}

/// 自适应边缘扇形轮盘几何布局（渲染与命中检测共用同一套数学计算）
#[derive(Debug, Clone)]
pub struct RadialLayout {
    /// 轮盘 LayerSurface 左上角在屏幕的逻辑坐标
    pub surf_x: i32,
    pub surf_y: i32,
    /// 轮盘 LayerSurface 逻辑宽高
    pub surf_w: u32,
    pub surf_h: u32,
    /// 锚点中心（即悬浮球中心）在轮盘 Surface 内部的局部逻辑坐标
    pub center_local_x: f32,
    pub center_local_y: f32,
    pub inner_r: f32,
    pub outer_r: f32,
    pub start_angle: f32,
    pub sweep_angle: f32,
    pub full_circle: bool,
    pub item_count: usize,
}

impl RadialLayout {
    pub fn compute(
        ball_center_x: f32,
        ball_center_y: f32,
        screen_w: u32,
        screen_h: u32,
        inner_r: f32,
        outer_r: f32,
        item_count: usize,
    ) -> Self {
        let pad = 22.0f32;
        let need = outer_r + pad;
        let sw = screen_w as f32;
        let sh = screen_h as f32;

        let near_left = ball_center_x < need;
        let near_right = (sw - ball_center_x) < need;
        let near_top = ball_center_y < (need + 30.0);
        let near_bottom = (sh - ball_center_y) < need;

        let (start_angle, sweep_angle, full_circle) = match (near_left, near_right, near_top, near_bottom) {
            (true, _, true, _) => (0.0, FRAC_PI_2, false),              // 左上角 -> 右下 90°
            (_, true, true, _) => (FRAC_PI_2, FRAC_PI_2, false),        // 右上角 -> 左下 90°
            (_, true, _, true) => (PI, FRAC_PI_2, false),               // 右下角 -> 左上 90°
            (true, _, _, true) => (1.5 * PI, FRAC_PI_2, false),         // 左下角 -> 右上 90°
            (true, _, false, false) => (-FRAC_PI_2, PI, false),         // 左边缘 -> 向右 180°
            (_, true, false, false) => (FRAC_PI_2, PI, false),          // 右边缘 -> 向左 180°
            (false, false, true, _) => (0.0, PI, false),                // 上边缘 -> 向下 180°
            (false, false, _, true) => (PI, PI, false),                 // 下边缘 -> 向上 180°
            _ => (-FRAC_PI_2, TAU, true),                               // 屏幕内部 -> 360° 完整圆环
        };

        let side = ((outer_r + pad) * 2.0).ceil() as u32;
        let surf_w = side.max(200);
        let surf_h = side.max(200);

        let ideal_x = (ball_center_x - surf_w as f32 * 0.5).round() as i32;
        let ideal_y = (ball_center_y - surf_h as f32 * 0.5).round() as i32;
        let max_x = (screen_w as i32 - surf_w as i32).max(0);
        let max_y = (screen_h as i32 - surf_h as i32).max(0);

        let surf_x = ideal_x.clamp(0, max_x);
        let surf_y = ideal_y.clamp(0, max_y);

        let center_local_x = ball_center_x - surf_x as f32;
        let center_local_y = ball_center_y - surf_y as f32;

        Self {
            surf_x,
            surf_y,
            surf_w,
            surf_h,
            center_local_x,
            center_local_y,
            inner_r,
            outer_r,
            start_angle,
            sweep_angle,
            full_circle,
            item_count,
        }
    }

    pub fn sector_angles(&self, index: usize) -> (f32, f32) {
        let n = self.item_count.max(1) as f32;
        let step = self.sweep_angle / n;
        let gap = if self.item_count > 1 { 0.032 } else { 0.0 };
        let a0 = self.start_angle + (index as f32) * step + gap * 0.5;
        let a1 = self.start_angle + ((index + 1) as f32) * step - gap * 0.5;
        (a0, a1.max(a0 + 0.05))
    }

    /// 根据全局屏幕逻辑坐标 (gx, gy) 判断当前手指命中的扇区
    /// 返回:
    /// - `RadialHit::Center`: 在中心死区内
    /// - `RadialHit::Sector(idx)`: 命中第 idx 个动作扇区
    /// - `RadialHit::Outside`: 在有效扇形角度外或超出外圈过多（用于粘滞点选态点击空白关闭）
    pub fn hit_test_global(&self, gx: f32, gy: f32, allow_far_drag: bool) -> RadialHit {
        let lx = gx - self.surf_x as f32;
        let ly = gy - self.surf_y as f32;
        self.hit_test_local(lx, ly, allow_far_drag)
    }

    pub fn hit_test_local(&self, lx: f32, ly: f32, allow_far_drag: bool) -> RadialHit {
        if self.item_count == 0 {
            return RadialHit::Outside;
        }
        let dx = lx - self.center_local_x;
        let dy = ly - self.center_local_y;
        let dist = (dx * dx + dy * dy).sqrt();

        if dist < self.inner_r {
            return RadialHit::Center;
        }
        if !allow_far_drag && dist > self.outer_r + 22.0 {
            return RadialHit::Outside;
        }

        let angle = dy.atan2(dx);
        // 归一化到 [start_angle, start_angle + TAU)
        let mut rel = (angle - self.start_angle).rem_euclid(TAU);
        if !self.full_circle {
            // 允许边缘微量的角度容差 (约 10°)
            let tol = 0.18f32;
            if rel > self.sweep_angle + tol && rel < TAU - tol {
                return RadialHit::Outside;
            }
            if rel >= TAU - tol {
                rel = 0.0;
            } else if rel > self.sweep_angle {
                rel = self.sweep_angle - 0.001;
            }
        }

        let step = self.sweep_angle / (self.item_count as f32);
        let idx = ((rel / step).floor() as usize).min(self.item_count - 1);
        RadialHit::Sector(idx)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadialHit {
    Center,
    Sector(usize),
    Outside,
}

#[allow(clippy::too_many_arguments)]
pub fn draw_radial_menu(
    pixmap: &mut Pixmap,
    scale: f32,
    layout: &RadialLayout,
    items: &[RadialItemConfig],
    active_sector: Option<usize>,
    checked_sector: Option<usize>,
    sticky_mode: bool,
    palette: &ResolvedPalette,
    font: &FontRenderer,
) {
    pixmap.fill(Color::TRANSPARENT);
    let cx = layout.center_local_x * scale;
    let cy = layout.center_local_y * scale;
    let inner_r = layout.inner_r * scale;

    for (idx, item) in items.iter().enumerate() {
        let is_active = active_sector == Some(idx);
        let is_checked = checked_sector == Some(idx);
        let outer_r = if is_active {
            (layout.outer_r + 8.0) * scale
        } else {
            layout.outer_r * scale
        };
        let (a0, a1) = layout.sector_angles(idx);

        if let Some(path) = build_annular_sector_path(cx, cy, inner_r + 3.0 * scale, outer_r, a0, a1) {
            let fill_col = if is_active {
                palette.accent.with_alpha(242)
            } else {
                palette.bg.with_alpha(232)
            };
            let mut paint = Paint::default();
            paint.set_color(to_skia_color(fill_col));
            paint.anti_alias = true;
            pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);

            if !is_active && is_checked {
                let mut check_paint = Paint::default();
                check_paint.set_color(to_skia_color(palette.accent.with_alpha(52)));
                check_paint.anti_alias = true;
                pixmap.fill_path(
                    &path,
                    &check_paint,
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }

            let stroke_col = if is_active {
                palette.fg.with_alpha(255)
            } else if is_checked {
                palette.accent.with_alpha(235)
            } else {
                palette.accent.with_alpha(115)
            };
            let mut spaint = Paint::default();
            spaint.set_color(to_skia_color(stroke_col));
            spaint.anti_alias = true;
            let stroke = Stroke {
                width: if is_active {
                    2.2 * scale
                } else if is_checked {
                    1.9 * scale
                } else {
                    1.3 * scale
                },
                line_join: LineJoin::Round,
                ..Stroke::default()
            };
            pixmap.stroke_path(&path, &spaint, &stroke, Transform::identity(), None);
        }

        // 扇区中心文字（窄角度扇区如 90° 角落时自动微调字号与内外错位半径，避免标签拥挤）
        let slice_span = (a1 - a0).abs();
        let mid_a = (a0 + a1) * 0.5;
        let label_ratio = if slice_span < 0.34 {
            if idx % 2 == 0 { 0.49 } else { 0.66 }
        } else {
            0.54
        };
        let label_r = inner_r + (outer_r - inner_r) * label_ratio;
        let lx = cx + label_r * mid_a.cos();
        let ly = cy + label_r * mid_a.sin();
        let text_col = if is_active {
            palette.bg.with_alpha(255)
        } else if is_checked {
            palette.accent.with_alpha(255)
        } else {
            palette.fg.with_alpha(248)
        };
        let base_font = if slice_span < 0.34 { 11.6 } else { 13.6 };
        let font_px = if is_active {
            (base_font + 1.5) * scale
        } else {
            base_font * scale
        };
        let display_label = if is_checked {
            format!("✓ {}", item.label)
        } else {
            item.label.clone()
        };
        let chord_w = (2.0 * label_r * (slice_span * 0.46).sin()).abs();
        let radial_band = (outer_r - inner_r) * 0.90;
        let max_sector_w = chord_w.max(radial_band * 0.72).min(radial_band * 1.18);
        font.draw_text_fitted(
            &mut pixmap.as_mut(),
            &display_label,
            lx,
            ly,
            font_px,
            max_sector_w,
            text_col,
        );
    }

    // 中心圆盘（显示当前选中项或关闭提示，自动缩放防止长文字溢出内环）
    let hub_r = inner_r - 2.0 * scale;
    fill_circle(pixmap, cx, cy, hub_r, palette.bg.with_alpha(242));
    stroke_circle(
        pixmap,
        cx,
        cy,
        hub_r,
        1.8 * scale,
        palette.accent.with_alpha(190),
    );

    let center_text = if let Some(idx) = active_sector {
        items.get(idx).map(|i| i.label.as_str()).unwrap_or("")
    } else if sticky_mode {
        "关闭"
    } else {
        "点选"
    };
    let hub_text_col = if active_sector.is_some() {
        palette.accent
    } else {
        palette.fg.with_alpha(210)
    };
    font.draw_text_fitted(
        &mut pixmap.as_mut(),
        center_text,
        cx,
        cy,
        12.5 * scale,
        hub_r * 1.66,
        hub_text_col,
    );
}

fn build_annular_sector_path(
    cx: f32,
    cy: f32,
    r_in: f32,
    r_out: f32,
    a0: f32,
    a1: f32,
) -> Option<tiny_skia::Path> {
    let steps = (((a1 - a0).abs() / 0.08).ceil() as usize).max(6);
    let mut pb = PathBuilder::new();
    pb.move_to(cx + r_in * a0.cos(), cy + r_in * a0.sin());
    pb.line_to(cx + r_out * a0.cos(), cy + r_out * a0.sin());
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        let a = a0 + (a1 - a0) * t;
        pb.line_to(cx + r_out * a.cos(), cy + r_out * a.sin());
    }
    for i in (0..=steps).rev() {
        let t = i as f32 / steps as f32;
        let a = a0 + (a1 - a0) * t;
        pb.line_to(cx + r_in * a.cos(), cy + r_in * a.sin());
    }
    pb.close();
    pb.finish()
}

/// 虚拟触控板缩放范围
pub const TRACKPAD_MIN_SCALE: f32 = 0.55;
pub const TRACKPAD_MAX_SCALE: f32 = 1.90;

/// 虚拟触控板内部区域几何划分（渲染与多点触控命中检测共用）
#[derive(Debug, Clone, Copy)]
pub struct TrackpadZones {
    pub scale: f64,
    pub width: f64,
    pub height: f64,
    pub header_h: f64,
    pub close_btn: (f64, f64, f64, f64),  // x, y, w, h
    pub zoom_out_btn: (f64, f64, f64, f64),
    pub zoom_reset_btn: (f64, f64, f64, f64),
    pub zoom_in_btn: (f64, f64, f64, f64),
    pub switch_keyboard_btn: Option<(f64, f64, f64, f64)>,
    pub switch_nine_grid_btn: Option<(f64, f64, f64, f64)>,
    pub nine_grid_active: bool,
    pub switch_agent_btn: Option<(f64, f64, f64, f64)>,
    pub settings_btn: (f64, f64, f64, f64),
    pub resize_handle: (f64, f64, f64, f64),
    pub pad_rect: (f64, f64, f64, f64),   // 主触控区
    pub scroll_rect: (f64, f64, f64, f64),// 右侧单指滚轮条
    pub btn_left: (f64, f64, f64, f64),   // 左键
    pub btn_drag: (f64, f64, f64, f64),   // 拖选锁定
    pub btn_right: (f64, f64, f64, f64),  // 右键
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackpadHit {
    HeaderDrag,
    CloseBtn,
    ZoomOutBtn,
    ZoomResetBtn,
    ZoomInBtn,
    SwitchKeyboardBtn,
    SwitchNineGridBtn,
    SwitchAgentBtn,
    SettingsBtn,
    ResizeHandle,
    MainPad,
    ScrollStrip,
    BtnLeft,
    BtnDragLock,
    BtnRight,
    Background,
}

impl TrackpadZones {
    #[allow(dead_code)]
    pub fn compute(cfg: &TrackpadConfig, scale: f32) -> Self {
        Self::compute_with_switches(cfg, scale, true, true)
    }

    pub fn compute_with_switches(
        cfg: &TrackpadConfig,
        scale: f32,
        show_keyboard_switch: bool,
        show_agent_switch: bool,
    ) -> Self {
        Self::compute_all_switches(
            cfg,
            scale,
            show_keyboard_switch,
            false,
            false,
            show_agent_switch,
        )
    }

    pub fn compute_all_switches(
        cfg: &TrackpadConfig,
        scale: f32,
        show_keyboard_switch: bool,
        show_nine_grid_switch: bool,
        nine_grid_active: bool,
        show_agent_switch: bool,
    ) -> Self {
        let s = scale.clamp(TRACKPAD_MIN_SCALE, TRACKPAD_MAX_SCALE) as f64;
        let w = (cfg.width as f64 * s).round().max(180.0);
        let body_h = (cfg.height as f64 * s).round().max(130.0);
        let footer_h = (16.0 * s).max(12.0);
        let h = body_h + footer_h;

        let header_h = (36.0 * s).round().max(22.0);
        let pad_margin = (10.0 * s).round().max(5.0);
        let btn_h = (42.0 * s).round().max(26.0);
        let btn_y = body_h - pad_margin - btn_h;
        let pad_y = header_h + (4.0 * s).max(2.0);
        let pad_h = (btn_y - (8.0 * s).max(4.0) - pad_y).max(48.0);

        let scroll_w = cfg.scroll_strip_width.clamp(26.0, 64.0) * s;
        let scroll_x = w - pad_margin - scroll_w;
        let main_pad_w = (scroll_x - (6.0 * s).max(3.0) - pad_margin).max(70.0);

        let total_btn_w = w - pad_margin * 2.0;
        let gap = (8.0 * s).max(4.0);
        let single_w = ((total_btn_w - gap * 2.0) / 3.0).max(24.0);

        // 顶栏控制区（从右向左排布：× [+100%−] [87键] [Agent] [⚙] 标题 抓手）
        let hb_gap = (3.6 * s).max(1.8);
        let hb_y = (3.0 * s).max(2.0);
        let hb_h = (header_h - hb_y * 2.0).max(14.0);
        let right = w - pad_margin;

        let close_w = (31.0 * s).max(18.0);
        let close_x = right - close_w;
        let close_btn = (close_x, hb_y, close_w, hb_h);

        let zin_w = (25.0 * s).max(15.0);
        let zin_x = close_x - hb_gap - zin_w;
        let zoom_in_btn = (zin_x, hb_y, zin_w, hb_h);

        let zrst_w = (41.0 * s).max(25.0);
        let zrst_x = zin_x - hb_gap - zrst_w;
        let zoom_reset_btn = (zrst_x, hb_y, zrst_w, hb_h);

        let zout_w = (25.0 * s).max(15.0);
        let zout_x = zrst_x - hb_gap - zout_w;
        let zoom_out_btn = (zout_x, hb_y, zout_w, hb_h);

        let mut anchor_x = zout_x;
        let switch_keyboard_btn = if show_keyboard_switch {
            let kw = (40.0 * s).max(23.0);
            let kx = anchor_x - hb_gap * 1.3 - kw;
            anchor_x = kx;
            Some((kx, hb_y, kw, hb_h))
        } else {
            None
        };
        let switch_nine_grid_btn = if show_nine_grid_switch {
            let tw = (44.0 * s).max(25.0);
            let gap_m = if switch_keyboard_btn.is_some() { 1.0 } else { 1.3 };
            let tx = anchor_x - hb_gap * gap_m - tw;
            anchor_x = tx;
            Some((tx, hb_y, tw, hb_h))
        } else {
            None
        };
        let switch_agent_btn = if show_agent_switch {
            let aw = (43.0 * s).max(25.0);
            let gap_mult = if switch_keyboard_btn.is_some() || switch_nine_grid_btn.is_some() {
                1.0
            } else {
                1.3
            };
            let ax = anchor_x - hb_gap * gap_mult - aw;
            anchor_x = ax;
            Some((ax, hb_y, aw, hb_h))
        } else {
            None
        };
        // 统一设置入口图标（放在顶栏最左侧按钮位）
        let st_w = (29.0 * s).max(18.0);
        let st_x = anchor_x - hb_gap * 1.2 - st_w;
        let settings_btn = (st_x, hb_y, st_w, hb_h);

        let grip_w = (32.0 * s).round().max(24.0);
        let resize_handle = (w - grip_w, body_h, grip_w, footer_h);

        Self {
            scale: s,
            width: w,
            height: h,
            header_h,
            close_btn,
            zoom_out_btn,
            zoom_reset_btn,
            zoom_in_btn,
            switch_keyboard_btn,
            switch_nine_grid_btn,
            nine_grid_active,
            switch_agent_btn,
            settings_btn,
            resize_handle,
            pad_rect: (pad_margin, pad_y, main_pad_w, pad_h),
            scroll_rect: (scroll_x, pad_y, scroll_w, pad_h),
            btn_left: (pad_margin, btn_y, single_w, btn_h),
            btn_drag: (pad_margin + single_w + gap, btn_y, single_w, btn_h),
            btn_right: (pad_margin + (single_w + gap) * 2.0, btn_y, single_w, btn_h),
        }
    }

    pub fn clamp_scale_for_screen(
        cfg: &TrackpadConfig,
        desired_scale: f32,
        screen_w: u32,
        screen_h: u32,
    ) -> f32 {
        let mut s = desired_scale.clamp(TRACKPAD_MIN_SCALE, TRACKPAD_MAX_SCALE);
        let avail_w = (screen_w.saturating_sub(12)).max(180) as f64;
        let avail_h = (screen_h.saturating_sub(12)).max(140) as f64;
        for _ in 0..4 {
            let z = Self::compute_with_switches(cfg, s, true, true);
            if z.width <= avail_w && z.height <= avail_h {
                break;
            }
            let rw = avail_w / z.width;
            let rh = avail_h / z.height;
            s = ((s as f64) * rw.min(rh) * 0.995) as f32;
            if s <= TRACKPAD_MIN_SCALE {
                s = TRACKPAD_MIN_SCALE;
                break;
            }
        }
        s.clamp(TRACKPAD_MIN_SCALE, TRACKPAD_MAX_SCALE)
    }

    pub fn scale_from_target_width(
        cfg: &TrackpadConfig,
        target_w: f64,
        screen_w: u32,
        screen_h: u32,
    ) -> f32 {
        let raw = (target_w / (cfg.width.max(1) as f64)) as f32;
        Self::clamp_scale_for_screen(cfg, raw, screen_w, screen_h)
    }

    pub fn hit_test(&self, lx: f64, ly: f64) -> TrackpadHit {
        if point_in_rect(lx, ly, self.close_btn) {
            return TrackpadHit::CloseBtn;
        }
        if point_in_rect(lx, ly, self.zoom_in_btn) {
            return TrackpadHit::ZoomInBtn;
        }
        if point_in_rect(lx, ly, self.zoom_reset_btn) {
            return TrackpadHit::ZoomResetBtn;
        }
        if point_in_rect(lx, ly, self.zoom_out_btn) {
            return TrackpadHit::ZoomOutBtn;
        }
        if let Some(r) = self.switch_keyboard_btn {
            if point_in_rect(lx, ly, r) {
                return TrackpadHit::SwitchKeyboardBtn;
            }
        }
        if let Some(r) = self.switch_nine_grid_btn {
            if point_in_rect(lx, ly, r) {
                return TrackpadHit::SwitchNineGridBtn;
            }
        }
        if let Some(r) = self.switch_agent_btn {
            if point_in_rect(lx, ly, r) {
                return TrackpadHit::SwitchAgentBtn;
            }
        }
        if point_in_rect(lx, ly, self.settings_btn) {
            return TrackpadHit::SettingsBtn;
        }
        if ly <= self.header_h {
            return TrackpadHit::HeaderDrag;
        }
        if point_in_rect_expanded_tp(lx, ly, self.resize_handle, 4.0, 3.0)
            || (lx >= self.width - 14.0 && ly >= self.height - 22.0)
        {
            return TrackpadHit::ResizeHandle;
        }
        if ly >= self.resize_handle.1 {
            return TrackpadHit::Background;
        }
        if point_in_rect(lx, ly, self.btn_left) {
            return TrackpadHit::BtnLeft;
        }
        if point_in_rect(lx, ly, self.btn_drag) {
            return TrackpadHit::BtnDragLock;
        }
        if point_in_rect(lx, ly, self.btn_right) {
            return TrackpadHit::BtnRight;
        }
        if point_in_rect(lx, ly, self.scroll_rect) {
            return TrackpadHit::ScrollStrip;
        }
        TrackpadHit::MainPad
    }
}

fn point_in_rect(x: f64, y: f64, r: (f64, f64, f64, f64)) -> bool {
    x >= r.0 && x <= r.0 + r.2 && y >= r.1 && y <= r.1 + r.3
}

fn point_in_rect_expanded_tp(
    x: f64,
    y: f64,
    r: (f64, f64, f64, f64),
    ex: f64,
    ey: f64,
) -> bool {
    x >= r.0 - ex && x <= r.0 + r.2 + ex && y >= r.1 - ey && y <= r.1 + r.3 + ey
}

/// 渲染悬浮虚拟触控板
#[allow(clippy::too_many_arguments)]
pub fn draw_trackpad(
    pixmap: &mut Pixmap,
    out_scale: f32,
    zones: &TrackpadZones,
    left_held: bool,
    drag_locked: bool,
    right_flash: bool,
    touch_indicator: Option<(f32, f32)>,
    resizing: bool,
    keyboard_active: bool,
    agent_active: bool,
    palette: &ResolvedPalette,
    font: &FontRenderer,
) {
    pixmap.fill(Color::TRANSPARENT);
    let w = (zones.width as f32) * out_scale;
    let h = (zones.height as f32) * out_scale;
    let ts = zones.scale as f32;
    let hs = ts.clamp(0.62, 1.28);

    // 外卡片背景与边框
    let card_r = (16.0 * ts.clamp(0.78, 1.20)) * out_scale;
    fill_rounded_rect(
        pixmap,
        1.0 * out_scale,
        1.0 * out_scale,
        w - 2.0 * out_scale,
        h - 2.0 * out_scale,
        card_r,
        palette.bg,
    );
    let border_col = if drag_locked || resizing {
        palette.accent
    } else {
        palette.accent.with_alpha(150)
    };
    stroke_rounded_rect(
        pixmap,
        1.5 * out_scale,
        1.5 * out_scale,
        w - 3.0 * out_scale,
        h - 3.0 * out_scale,
        card_r,
        1.8 * out_scale,
        border_col,
    );

    // 顶部拖动手柄条、标题与功能切换 / 缩放控制区
    let header_h = (zones.header_h as f32) * out_scale;
    let grip_x = 11.0 * hs * out_scale;
    let grip_w = 18.0 * hs * out_scale;
    fill_rounded_rect(
        pixmap,
        grip_x,
        header_h * 0.5 - 2.0 * out_scale,
        grip_w,
        4.0 * out_scale,
        2.0 * out_scale,
        palette.fg.with_alpha(110),
    );

    let title = if drag_locked {
        "拖选锁定"
    } else {
        "触控板"
    };
    let title_col = if drag_locked {
        palette.accent
    } else {
        palette.fg.with_alpha(230)
    };
    let leftmost_controls_x = zones.settings_btn.0 as f32 * out_scale;
    let title_left = grip_x + grip_w + 6.0 * out_scale;
    let title_max_w = (leftmost_controls_x - 6.0 * out_scale - title_left).max(20.0);
    let title_cx = title_left + title_max_w * 0.5;
    font.draw_text_fitted(
        &mut pixmap.as_mut(),
        title,
        title_cx,
        header_h * 0.52,
        12.0 * hs * out_scale,
        title_max_w,
        title_col,
    );

    if let Some(r) = zones.switch_agent_btn {
        draw_header_chip(
            pixmap,
            out_scale,
            hs * out_scale,
            r,
            "Agent",
            10.4 * hs * out_scale,
            agent_active,
            palette,
            font,
        );
    }
    if let Some(r) = zones.switch_nine_grid_btn {
        draw_header_chip(
            pixmap,
            out_scale,
            hs * out_scale,
            r,
            "九宫格",
            10.2 * hs * out_scale,
            zones.nine_grid_active,
            palette,
            font,
        );
    }
    if let Some(r) = zones.switch_keyboard_btn {
        draw_header_chip(
            pixmap,
            out_scale,
            hs * out_scale,
            r,
            "87键",
            10.4 * hs * out_scale,
            keyboard_active,
            palette,
            font,
        );
    }
    draw_header_chip(
        pixmap,
        out_scale,
        hs * out_scale,
        zones.settings_btn,
        "⚙",
        13.2 * hs * out_scale,
        false,
        palette,
        font,
    );
    draw_header_chip(
        pixmap,
        out_scale,
        hs * out_scale,
        zones.zoom_out_btn,
        "−",
        14.8 * hs * out_scale,
        false,
        palette,
        font,
    );
    let pct_label = format!("{}%", (ts * 100.0).round() as i32);
    draw_header_chip(
        pixmap,
        out_scale,
        hs * out_scale,
        zones.zoom_reset_btn,
        &pct_label,
        10.8 * hs * out_scale,
        resizing,
        palette,
        font,
    );
    draw_header_chip(
        pixmap,
        out_scale,
        hs * out_scale,
        zones.zoom_in_btn,
        "+",
        14.8 * hs * out_scale,
        false,
        palette,
        font,
    );
    draw_header_chip(
        pixmap,
        out_scale,
        hs * out_scale,
        zones.close_btn,
        "×",
        16.0 * hs * out_scale,
        false,
        palette,
        font,
    );

    // 主触控区
    let (px, py, pw, ph) = scale_rect(zones.pad_rect, out_scale);
    let pad_bg = RgbaColor::new(palette.fg.r, palette.fg.g, palette.fg.b, 18);
    let pad_r = (11.0 * ts.clamp(0.70, 1.30)) * out_scale;
    fill_rounded_rect(pixmap, px, py, pw, ph, pad_r, pad_bg);
    stroke_rounded_rect(
        pixmap,
        px,
        py,
        pw,
        ph,
        pad_r,
        1.1 * out_scale,
        palette.fg.with_alpha(48),
    );

    // 触控区内轻微辅助准星点阵
    let dot_col = palette.fg.with_alpha(26);
    for r_i in 1..=3 {
        for c_i in 1..=4 {
            let dx = px + pw * (c_i as f32 / 5.0);
            let dy = py + ph * (r_i as f32 / 4.0);
            fill_circle(pixmap, dx, dy, 1.4 * ts * out_scale, dot_col);
        }
    }

    // 实时手指触点光晕反馈
    if let Some((tx, ty)) = touch_indicator {
        let sx = tx * out_scale;
        let sy = ty * out_scale;
        fill_circle(pixmap, sx, sy, 14.0 * ts * out_scale, palette.accent.with_alpha(55));
        fill_circle(pixmap, sx, sy, 5.0 * ts * out_scale, palette.accent.with_alpha(190));
    }

    // 右侧单指滚轮条
    let (sx, sy, sw, sh) = scale_rect(zones.scroll_rect, out_scale);
    let sc_r = (10.0 * ts.clamp(0.70, 1.30)) * out_scale;
    fill_rounded_rect(
        pixmap,
        sx,
        sy,
        sw,
        sh,
        sc_r,
        RgbaColor::new(palette.accent.r, palette.accent.g, palette.accent.b, 26),
    );
    stroke_rounded_rect(
        pixmap,
        sx,
        sy,
        sw,
        sh,
        sc_r,
        1.1 * out_scale,
        palette.accent.with_alpha(80),
    );
    // 滚轮条刻度纹与标识
    let sc_cx = sx + sw * 0.5;
    for k in -2i32..=2 {
        let ky = sy + sh * 0.5 + (k as f32) * 16.0 * ts * out_scale;
        draw_line(
            pixmap,
            sc_cx - 6.0 * ts * out_scale,
            ky,
            sc_cx + 6.0 * ts * out_scale,
            ky,
            1.4 * out_scale,
            palette.fg.with_alpha(75),
        );
    }
    font.draw_centered_text(
        &mut pixmap.as_mut(),
        "滚轮",
        sc_cx,
        sy + (16.0 * ts).clamp(10.0, 22.0) * out_scale,
        10.5 * hs * out_scale,
        palette.fg.with_alpha(150),
    );

    // 底部三大按键: [左键] [拖选锁定] [右键]
    draw_button(
        pixmap,
        out_scale,
        ts,
        zones.btn_left,
        "左键",
        left_held && !drag_locked,
        palette,
        font,
    );
    draw_button(
        pixmap,
        out_scale,
        ts,
        zones.btn_drag,
        if drag_locked { "拖选中" } else { "拖选锁定" },
        drag_locked,
        palette,
        font,
    );
    draw_button(
        pixmap,
        out_scale,
        ts,
        zones.btn_right,
        "右键",
        right_flash,
        palette,
        font,
    );

    // 右下角斜纹缩放抓手 ◢
    let grip_col = if resizing {
        palette.accent
    } else {
        palette.fg.with_alpha(135)
    };
    for i in 0..3 {
        let span = (5.0 + (i as f32) * 4.2) * ts.clamp(0.75, 1.30) * out_scale;
        let margin = 4.2 * out_scale;
        draw_line(
            pixmap,
            w - margin,
            h - margin - span,
            w - margin - span,
            h - margin,
            1.5 * out_scale,
            grip_col,
        );
    }
}

fn draw_button(
    pixmap: &mut Pixmap,
    scale: f32,
    ts: f32,
    rect: (f64, f64, f64, f64),
    label: &str,
    active: bool,
    palette: &ResolvedPalette,
    font: &FontRenderer,
) {
    let (bx, by, bw, bh) = scale_rect(rect, scale);
    let bg = if active {
        palette.accent.with_alpha(238)
    } else {
        RgbaColor::new(palette.fg.r, palette.fg.g, palette.fg.b, 30)
    };
    let fg = if active {
        palette.bg.with_alpha(255)
    } else {
        palette.fg.with_alpha(240)
    };
    let btn_r = (10.0 * ts.clamp(0.72, 1.30)) * scale;
    fill_rounded_rect(pixmap, bx, by, bw, bh, btn_r, bg);
    stroke_rounded_rect(
        pixmap,
        bx,
        by,
        bw,
        bh,
        btn_r,
        1.2 * scale,
        if active {
            palette.fg.with_alpha(220)
        } else {
            palette.fg.with_alpha(70)
        },
    );
    font.draw_centered_text(
        &mut pixmap.as_mut(),
        label,
        bx + bw * 0.5,
        by + bh * 0.5,
        13.5 * ts.clamp(0.72, 1.25) * scale,
        fg,
    );
}

/// 渲染悬浮可缩放 87 键虚拟键盘（含顶部常用快捷键栏、粘滞修饰键指示与右下角无级缩放手柄）
#[allow(clippy::too_many_arguments)]
pub fn draw_keyboard(
    pixmap: &mut Pixmap,
    out_scale: f32,
    layout: &KeyboardLayout,
    shortcuts: &[ShortcutItemConfig],
    pressed_keys: &[bool; 87],
    flashing_shortcut: Option<usize>,
    modifiers: &ModifierBank,
    resizing: bool,
    mouse_active: bool,
    agent_active: bool,
    palette: &ResolvedPalette,
    font: &FontRenderer,
) {
    pixmap.fill(Color::TRANSPARENT);
    let w = (layout.width as f32) * out_scale;
    let h = (layout.height as f32) * out_scale;
    let ks = layout.scale * out_scale;
    let hs = layout.scale.clamp(0.82, 1.28) * out_scale;

    // 1. 外层圆角悬浮卡片背景与高亮边框
    let card_r = (15.0 * layout.scale.clamp(0.75, 1.25)) * out_scale;
    fill_rounded_rect(
        pixmap,
        1.0 * out_scale,
        1.0 * out_scale,
        w - 2.0 * out_scale,
        h - 2.0 * out_scale,
        card_r,
        palette.bg,
    );
    let border_col = if resizing || modifiers.has_any_active() {
        palette.accent
    } else {
        palette.accent.with_alpha(150)
    };
    stroke_rounded_rect(
        pixmap,
        1.5 * out_scale,
        1.5 * out_scale,
        w - 3.0 * out_scale,
        h - 3.0 * out_scale,
        card_r,
        1.8 * out_scale,
        border_col,
    );

    // 2. 顶部拖动手柄栏与缩放控制按钮
    let header_h = (layout.header_h as f32) * out_scale;
    let grip_x = 12.0 * hs;
    let grip_w = 24.0 * hs;
    fill_rounded_rect(
        pixmap,
        grip_x,
        header_h * 0.5 - 2.0 * out_scale,
        grip_w,
        4.0 * out_scale,
        2.0 * out_scale,
        palette.fg.with_alpha(115),
    );

    let mod_summary = modifiers.active_summary();
    let title = if mod_summary.is_empty() {
        "虚拟键盘 · 87键".to_string()
    } else {
        format!("虚拟键盘 · [{}]", mod_summary)
    };
    let title_col = if mod_summary.is_empty() {
        palette.fg.with_alpha(230)
    } else {
        palette.accent
    };

    let right_controls_x = layout
        .settings_btn
        .or(layout.switch_nine_grid_btn)
        .or(layout.switch_agent_btn)
        .or(layout.switch_mouse_btn)
        .unwrap_or(layout.zoom_out_btn)
        .0 as f32
        * out_scale;
    let title_left = grip_x + grip_w + 10.0 * out_scale;
    let title_max_w = (right_controls_x - 8.0 * out_scale - title_left).max(40.0);
    let title_cx = title_left + title_max_w * 0.5;
    font.draw_text_fitted(
        &mut pixmap.as_mut(),
        &title,
        title_cx,
        header_h * 0.52,
        12.6 * hs,
        title_max_w,
        title_col,
    );

    if let Some(t9_rect) = layout.switch_nine_grid_btn {
        draw_header_chip(
            pixmap,
            out_scale,
            hs,
            t9_rect,
            "九宫格",
            11.0 * hs,
            layout.nine_grid_active,
            palette,
            font,
        );
    }
    if let Some(ag_rect) = layout.switch_agent_btn {
        draw_header_chip(
            pixmap,
            out_scale,
            hs,
            ag_rect,
            "Agent",
            11.0 * hs,
            agent_active,
            palette,
            font,
        );
    }
    if let Some(sw_rect) = layout.switch_mouse_btn {
        draw_header_chip(
            pixmap,
            out_scale,
            hs,
            sw_rect,
            "触控板",
            11.0 * hs,
            mouse_active,
            palette,
            font,
        );
    }
    if let Some(st_rect) = layout.settings_btn {
        draw_header_chip(
            pixmap,
            out_scale,
            hs,
            st_rect,
            "⚙",
            13.5 * hs,
            false,
            palette,
            font,
        );
    }
    draw_header_chip(
        pixmap,
        out_scale,
        hs,
        layout.zoom_out_btn,
        "−",
        15.0 * hs,
        false,
        palette,
        font,
    );
    let pct_label = format!("{}%", (layout.scale * 100.0).round() as i32);
    draw_header_chip(
        pixmap,
        out_scale,
        hs,
        layout.zoom_reset_btn,
        &pct_label,
        11.2 * hs,
        resizing,
        palette,
        font,
    );
    draw_header_chip(
        pixmap,
        out_scale,
        hs,
        layout.zoom_in_btn,
        "+",
        15.0 * hs,
        false,
        palette,
        font,
    );
    draw_header_chip(
        pixmap,
        out_scale,
        hs,
        layout.close_btn,
        "×",
        16.5 * hs,
        false,
        palette,
        font,
    );

    // 3. 常用快捷键栏
    let sc_font_px = 11.4 * layout.scale.clamp(0.70, 1.42) * out_scale;
    for (idx, &rect) in layout.shortcut_rects.iter().enumerate() {
        let Some(sc) = shortcuts.get(idx) else {
            continue;
        };
        let (sx, sy, sw, sh) = scale_rect(rect, out_scale);
        let active = flashing_shortcut == Some(idx);
        let pill_r = (7.0 * layout.scale.clamp(0.72, 1.35)) * out_scale;
        let bg = if active {
            palette.accent.with_alpha(242)
        } else {
            RgbaColor::new(palette.accent.r, palette.accent.g, palette.accent.b, 26)
        };
        let border = if active {
            palette.fg.with_alpha(235)
        } else {
            palette.accent.with_alpha(105)
        };
        let fg = if active {
            palette.bg.with_alpha(255)
        } else {
            palette.fg.with_alpha(242)
        };
        fill_rounded_rect(pixmap, sx, sy, sw, sh, pill_r, bg);
        stroke_rounded_rect(pixmap, sx, sy, sw, sh, pill_r, 1.15 * out_scale, border);
        font.draw_text_fitted(
            &mut pixmap.as_mut(),
            &sc.label,
            sx + sw * 0.5,
            sy + sh * 0.51,
            sc_font_px,
            sw - 8.0 * out_scale,
            fg,
        );
    }

    // 4. 完整 87 键 TKL 键帽区
    let shift_active = modifiers.is_shift_active();
    let caps_on = modifiers.caps_locked;
    let upper_alpha = shift_active ^ caps_on;
    let key_r = (6.0 * layout.scale.clamp(0.70, 1.35)) * out_scale;

    for (idx, spec) in KEYS_87.iter().enumerate() {
        let (kx, ky, kw, kh) = scale_rect(layout.key_rects[idx], out_scale);
        let is_pressed = pressed_keys[idx];

        let (mod_held, mod_sticky) = match spec.kind {
            KeyKind::Modifier(mk) => modifiers.visual_state(mk),
            _ => (false, StickyState::Off),
        };
        let is_locked = mod_sticky == StickyState::Locked
            || (matches!(spec.kind, KeyKind::CapsLock) && caps_on);
        let is_oneshot = mod_held || mod_sticky == StickyState::OneShot;

        let (fill_col, stroke_col, stroke_w, primary_fg) = if is_pressed || is_locked {
            (
                palette.accent.with_alpha(240),
                palette.fg.with_alpha(225),
                1.4 * out_scale,
                palette.bg.with_alpha(255),
            )
        } else if is_oneshot {
            (
                palette.accent.with_alpha(72),
                palette.accent.with_alpha(245),
                1.7 * out_scale,
                palette.accent.with_alpha(255),
            )
        } else {
            let is_alpha_block = matches!(spec.kind, KeyKind::Alpha(_) | KeyKind::Dual)
                || spec.keycode == KEY_SPACE;
            let bg_alpha = if is_alpha_block { 31 } else { 18 };
            let bd_alpha = if is_alpha_block { 68 } else { 52 };
            (
                RgbaColor::new(palette.fg.r, palette.fg.g, palette.fg.b, bg_alpha),
                palette.fg.with_alpha(bd_alpha),
                1.05 * out_scale,
                palette.fg.with_alpha(242),
            )
        };

        fill_rounded_rect(pixmap, kx, ky, kw, kh, key_r, fill_col);
        stroke_rounded_rect(pixmap, kx, ky, kw, kh, key_r, stroke_w, stroke_col);

        // 非按下态键帽底部微高光立体边缘
        if !is_pressed && !is_locked {
            draw_line(
                pixmap,
                kx + key_r * 0.75,
                ky + kh - 1.1 * out_scale,
                kx + kw - key_r * 0.75,
                ky + kh - 1.1 * out_scale,
                1.0 * out_scale,
                palette.fg.with_alpha(24),
            );
        }

        // CapsLock / 修饰键锁定与粘滞指示灯圆点
        if is_locked || is_oneshot {
            let led_col = if is_pressed || is_locked {
                palette.bg.with_alpha(235)
            } else {
                palette.accent
            };
            let led_r = (2.3 * layout.scale.clamp(0.75, 1.30)) * out_scale;
            fill_circle(
                pixmap,
                kx + kw - 5.5 * ks.max(out_scale * 0.75),
                ky + 5.5 * ks.max(out_scale * 0.75),
                led_r,
                led_col,
            );
        }

        // 绘制键帽字符标签
        match spec.kind {
            KeyKind::Alpha(ch) => {
                let disp = if upper_alpha {
                    ch.to_ascii_uppercase()
                } else {
                    ch
                };
                let mut buf = [0u8; 4];
                let s_label = disp.encode_utf8(&mut buf);
                font.draw_text_fitted(
                    &mut pixmap.as_mut(),
                    s_label,
                    kx + kw * 0.5,
                    ky + kh * 0.50,
                    14.5 * ks,
                    kw * 0.84,
                    primary_fg,
                );
                // F 与 J 盲打定位凸起短横线
                if ch == 'f' || ch == 'j' {
                    let bar_w = 7.0 * ks;
                    let bar_y = ky + kh - 4.2 * ks.max(out_scale * 0.75);
                    let bar_col = if is_pressed {
                        palette.bg.with_alpha(200)
                    } else {
                        palette.accent.with_alpha(185)
                    };
                    draw_line(
                        pixmap,
                        kx + kw * 0.5 - bar_w * 0.5,
                        bar_y,
                        kx + kw * 0.5 + bar_w * 0.5,
                        bar_y,
                        1.5 * out_scale,
                        bar_col,
                    );
                }
            }
            KeyKind::Dual => {
                let top_sym = spec.secondary.unwrap_or("");
                let (top_col, bot_col) = if is_pressed {
                    (palette.bg.with_alpha(230), palette.bg.with_alpha(255))
                } else if shift_active {
                    (palette.accent.with_alpha(250), palette.fg.with_alpha(125))
                } else {
                    (palette.fg.with_alpha(135), palette.fg.with_alpha(245))
                };
                font.draw_text_fitted(
                    &mut pixmap.as_mut(),
                    top_sym,
                    kx + kw * 0.5,
                    ky + kh * 0.29,
                    10.2 * ks,
                    kw * 0.82,
                    top_col,
                );
                font.draw_text_fitted(
                    &mut pixmap.as_mut(),
                    spec.primary,
                    kx + kw * 0.5,
                    ky + kh * 0.69,
                    12.6 * ks,
                    kw * 0.82,
                    bot_col,
                );
            }
            KeyKind::Function => {
                font.draw_text_fitted(
                    &mut pixmap.as_mut(),
                    spec.primary,
                    kx + kw * 0.5,
                    ky + kh * 0.51,
                    10.6 * ks,
                    kw - 5.0 * out_scale,
                    primary_fg,
                );
            }
            KeyKind::Action | KeyKind::Modifier(_) | KeyKind::CapsLock => {
                if spec.keycode == KEY_SPACE {
                    let sp_col = if is_pressed {
                        palette.bg.with_alpha(230)
                    } else {
                        palette.fg.with_alpha(120)
                    };
                    let bar_w = (kw * 0.22).max(24.0 * out_scale);
                    draw_line(
                        pixmap,
                        kx + kw * 0.5 - bar_w * 0.5,
                        ky + kh * 0.54,
                        kx + kw * 0.5 + bar_w * 0.5,
                        ky + kh * 0.54,
                        2.0 * out_scale,
                        sp_col,
                    );
                } else {
                    let is_arrow = matches!(spec.primary, "↑" | "↓" | "←" | "→");
                    let base_px = if is_arrow { 14.2 * ks } else { 11.4 * ks };
                    font.draw_text_fitted(
                        &mut pixmap.as_mut(),
                        spec.primary,
                        kx + kw * 0.5,
                        ky + kh * 0.51,
                        base_px,
                        kw - 6.0 * out_scale,
                        primary_fg,
                    );
                }
            }
        }
    }

    // 5. 右下角拖拽无级缩放斜纹抓手 ◢
    let grip_col = if resizing {
        palette.accent
    } else {
        palette.fg.with_alpha(135)
    };
    for i in 0..3 {
        let span = (5.0 + (i as f32) * 4.2) * out_scale;
        let margin = 4.2 * out_scale;
        draw_line(
            pixmap,
            w - margin,
            h - margin - span,
            w - margin - span,
            h - margin,
            1.5 * out_scale,
            grip_col,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_header_chip(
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
    let pad = 1.5 * out_scale;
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
    fill_rounded_rect(pixmap, rx, ry, rw, rh, 6.5 * hs, bg);
    if active {
        stroke_rounded_rect(
            pixmap,
            rx,
            ry,
            rw,
            rh,
            6.5 * hs,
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

/// 渲染无传统按键、全区域可自定义的 AI Agent 键盘操控台
#[allow(clippy::too_many_arguments)]
pub fn draw_agent_pad(
    pixmap: &mut Pixmap,
    out_scale: f32,
    layout: &AgentPadLayout,
    pressed_cards: &[bool],
    flashing_card: Option<usize>,
    voice_flash: bool,
    scroll_indicator_y: Option<f32>,
    resizing: bool,
    keyboard_active: bool,
    mouse_active: bool,
    palette: &ResolvedPalette,
    font: &FontRenderer,
) {
    pixmap.fill(Color::TRANSPARENT);
    let w = (layout.width as f32) * out_scale;
    let h = (layout.height as f32) * out_scale;
    let ks = layout.scale * out_scale;
    let hs = layout.scale.clamp(0.82, 1.28) * out_scale;

    // 1. 外层悬浮面板背景与边框
    let card_r = (16.0 * layout.scale.clamp(0.75, 1.25)) * out_scale;
    fill_rounded_rect(
        pixmap,
        1.0 * out_scale,
        1.0 * out_scale,
        w - 2.0 * out_scale,
        h - 2.0 * out_scale,
        card_r,
        palette.bg,
    );
    let border_col = if resizing {
        palette.accent
    } else {
        palette.accent.with_alpha(155)
    };
    stroke_rounded_rect(
        pixmap,
        1.5 * out_scale,
        1.5 * out_scale,
        w - 3.0 * out_scale,
        h - 3.0 * out_scale,
        card_r,
        1.8 * out_scale,
        border_col,
    );

    // 2. 顶部抓手、预设切换标签组与快捷控制按钮
    let header_h = (layout.header_h as f32) * out_scale;
    let grip_x = 12.0 * hs;
    let grip_w = 22.0 * hs;
    fill_rounded_rect(
        pixmap,
        grip_x,
        header_h * 0.5 - 2.0 * out_scale,
        grip_w,
        4.0 * out_scale,
        2.0 * out_scale,
        palette.fg.with_alpha(115),
    );

    if layout.profile_tabs.is_empty() {
        let right_x = layout
            .settings_btn
            .or(layout.voice_btn)
            .or(layout.config_btn)
            .or(layout.switch_keyboard_btn)
            .or(layout.switch_mouse_btn)
            .unwrap_or(layout.zoom_out_btn)
            .0 as f32
            * out_scale;
        let left_x = grip_x + grip_w + 10.0 * out_scale;
        let avail_w = (right_x - 8.0 * out_scale - left_x).max(40.0);
        font.draw_text_fitted(
            &mut pixmap.as_mut(),
            "✦ Agent 键盘",
            left_x + avail_w * 0.5,
            header_h * 0.52,
            12.6 * hs,
            avail_w,
            palette.fg.with_alpha(235),
        );
    } else {
        for (idx, (name, rect)) in layout.profile_tabs.iter().enumerate() {
            draw_header_chip(
                pixmap,
                out_scale,
                hs,
                *rect,
                name,
                11.4 * hs,
                idx == layout.active_profile_idx,
                palette,
                font,
            );
        }
    }

    if let Some(t9_rect) = layout.switch_nine_grid_btn {
        draw_header_chip(
            pixmap,
            out_scale,
            hs,
            t9_rect,
            "九宫格",
            11.0 * hs,
            layout.nine_grid_active,
            palette,
            font,
        );
    }
    if let Some(kb_rect) = layout.switch_keyboard_btn {
        draw_header_chip(
            pixmap,
            out_scale,
            hs,
            kb_rect,
            "87键",
            11.0 * hs,
            keyboard_active,
            palette,
            font,
        );
    }
    if let Some(ms_rect) = layout.switch_mouse_btn {
        draw_header_chip(
            pixmap,
            out_scale,
            hs,
            ms_rect,
            "触控",
            11.0 * hs,
            mouse_active,
            palette,
            font,
        );
    }
    if let Some(cfg_rect) = layout.config_btn {
        draw_header_chip(
            pixmap,
            out_scale,
            hs,
            cfg_rect,
            "配置",
            11.0 * hs,
            false,
            palette,
            font,
        );
    }
    if let Some(voice_rect) = layout.voice_btn {
        draw_header_chip(
            pixmap,
            out_scale,
            hs,
            voice_rect,
            if voice_flash { "🔴 停止" } else { "🎤 语音" },
            11.0 * hs,
            voice_flash,
            palette,
            font,
        );
    }
    if let Some(st_rect) = layout.settings_btn {
        draw_header_chip(
            pixmap,
            out_scale,
            hs,
            st_rect,
            "⚙",
            13.0 * hs,
            false,
            palette,
            font,
        );
    }
    draw_header_chip(
        pixmap,
        out_scale,
        hs,
        layout.zoom_out_btn,
        "−",
        14.8 * hs,
        false,
        palette,
        font,
    );
    let pct_label = format!("{}%", (layout.scale * 100.0).round() as i32);
    draw_header_chip(
        pixmap,
        out_scale,
        hs,
        layout.zoom_reset_btn,
        &pct_label,
        11.0 * hs,
        resizing,
        palette,
        font,
    );
    draw_header_chip(
        pixmap,
        out_scale,
        hs,
        layout.zoom_in_btn,
        "+",
        14.8 * hs,
        false,
        palette,
        font,
    );
    draw_header_chip(
        pixmap,
        out_scale,
        hs,
        layout.close_btn,
        "×",
        16.2 * hs,
        false,
        palette,
        font,
    );

    // 3. 自定义功能分区底框与微标题
    let zone_r = (11.0 * layout.scale.clamp(0.75, 1.30)) * out_scale;
    for zv in &layout.zone_visuals {
        let (zx, zy, zw, zh) = scale_rect(zv.container_rect, out_scale);
        fill_rounded_rect(
            pixmap,
            zx,
            zy,
            zw,
            zh,
            zone_r,
            RgbaColor::new(palette.fg.r, palette.fg.g, palette.fg.b, 11),
        );
        stroke_rounded_rect(
            pixmap,
            zx,
            zy,
            zw,
            zh,
            zone_r,
            1.0 * out_scale,
            palette.fg.with_alpha(30),
        );
        if !zv.title.is_empty() {
            font.draw_text_fitted(
                &mut pixmap.as_mut(),
                &zv.title,
                zx + zw * 0.5,
                (zv.title_y as f32) * out_scale,
                10.2 * ks.clamp(0.75 * out_scale, 1.35 * out_scale),
                zw - 12.0 * out_scale,
                palette.fg.with_alpha(145),
            );
        }
    }

    // 4. 渲染所有语义动作卡片
    let item_r = (9.0 * layout.scale.clamp(0.72, 1.35)) * out_scale;
    for (idx, card) in layout.cards.iter().enumerate() {
        let (cx, cy, cw, ch) = scale_rect(card.rect, out_scale);
        let is_voice_card = matches!(card.action.trim(), "voice" | "voice_input");
        let voice_lit = is_voice_card && voice_flash;
        let active = pressed_cards.get(idx).copied().unwrap_or(false)
            || flashing_card == Some(idx)
            || voice_lit;
        let eff_style = if voice_lit {
            AgentCardStyle::Danger
        } else {
            card.style
        };
        let (fill_col, border_col, border_w, main_fg, sub_fg) =
            resolve_agent_card_colors(eff_style, active, out_scale, palette);

        fill_rounded_rect(pixmap, cx, cy, cw, ch, item_r, fill_col);
        stroke_rounded_rect(pixmap, cx, cy, cw, ch, item_r, border_w, border_col);

        let disp_label = if voice_lit {
            "🔴 正在说话"
        } else {
            card.label.as_str()
        };
        let disp_sub = if voice_lit && !card.sub.is_empty() {
            "再次点按或松开停止"
        } else {
            card.sub.as_str()
        };

        if disp_sub.is_empty() {
            let base_px = if ch > 54.0 * out_scale {
                14.5 * ks
            } else {
                12.6 * ks
            };
            font.draw_text_fitted(
                &mut pixmap.as_mut(),
                disp_label,
                cx + cw * 0.5,
                cy + ch * 0.51,
                base_px,
                cw - 10.0 * out_scale,
                main_fg,
            );
        } else {
            let main_px = if ch > 62.0 * out_scale {
                14.8 * ks
            } else {
                12.4 * ks
            };
            let sub_px = (9.8 * ks).max(8.0 * out_scale);
            font.draw_text_fitted(
                &mut pixmap.as_mut(),
                disp_label,
                cx + cw * 0.5,
                cy + ch * 0.38,
                main_px,
                cw - 10.0 * out_scale,
                main_fg,
            );
            font.draw_text_fitted(
                &mut pixmap.as_mut(),
                disp_sub,
                cx + cw * 0.5,
                cy + ch * 0.72,
                sub_px,
                cw - 10.0 * out_scale,
                sub_fg,
            );
        }
    }

    // 5. 右侧可开关独立滚轮 / 拨轮条
    if let Some(sr) = layout.scroll_rect {
        let (sx, sy, sw, sh) = scale_rect(sr, out_scale);
        let strip_r = (10.0 * layout.scale.clamp(0.75, 1.30)) * out_scale;
        fill_rounded_rect(
            pixmap,
            sx,
            sy,
            sw,
            sh,
            strip_r,
            RgbaColor::new(palette.accent.r, palette.accent.g, palette.accent.b, 26),
        );
        stroke_rounded_rect(
            pixmap,
            sx,
            sy,
            sw,
            sh,
            strip_r,
            1.15 * out_scale,
            palette.accent.with_alpha(90),
        );
        let sc_cx = sx + sw * 0.5;
        if !layout.scroll_label.is_empty() {
            font.draw_text_fitted(
                &mut pixmap.as_mut(),
                &layout.scroll_label,
                sc_cx,
                sy + 15.0 * ks.clamp(0.80 * out_scale, 1.35 * out_scale),
                10.4 * ks.clamp(0.78 * out_scale, 1.35 * out_scale),
                sw - 4.0 * out_scale,
                palette.fg.with_alpha(165),
            );
        }
        for k in -3i32..=3 {
            let ky = sy + sh * 0.53 + (k as f32) * 15.0 * ks.clamp(0.75 * out_scale, 1.35 * out_scale);
            if ky > sy + 26.0 * out_scale && ky < sy + sh - 10.0 * out_scale {
                let half_tick = if k == 0 { 8.0 } else { 5.5 } * out_scale;
                draw_line(
                    pixmap,
                    sc_cx - half_tick,
                    ky,
                    sc_cx + half_tick,
                    ky,
                    1.4 * out_scale,
                    palette.fg.with_alpha(if k == 0 { 120 } else { 70 }),
                );
            }
        }
        if let Some(ind_ly) = scroll_indicator_y {
            let iy = (ind_ly * out_scale).clamp(sy + 12.0 * out_scale, sy + sh - 12.0 * out_scale);
            fill_circle(pixmap, sc_cx, iy, 11.0 * out_scale, palette.accent.with_alpha(60));
            fill_circle(pixmap, sc_cx, iy, 4.5 * out_scale, palette.accent.with_alpha(215));
        }
    }

    // 6. 右下角拖拽无级缩放斜纹抓手 ◢
    let grip_col = if resizing {
        palette.accent
    } else {
        palette.fg.with_alpha(135)
    };
    for i in 0..3 {
        let span = (5.0 + (i as f32) * 4.2) * out_scale;
        let margin = 4.2 * out_scale;
        draw_line(
            pixmap,
            w - margin,
            h - margin - span,
            w - margin - span,
            h - margin,
            1.5 * out_scale,
            grip_col,
        );
    }
}

fn resolve_agent_card_colors(
    style: AgentCardStyle,
    active: bool,
    out_scale: f32,
    palette: &ResolvedPalette,
) -> (RgbaColor, RgbaColor, f32, RgbaColor, RgbaColor) {
    let green = RgbaColor::new(56, 214, 144, 255);
    let red = RgbaColor::new(246, 98, 98, 255);
    let amber = RgbaColor::new(248, 184, 76, 255);
    let dark_ink = RgbaColor::new(11, 22, 36, 255);

    if active {
        let fill = match style {
            AgentCardStyle::Success => green.with_alpha(242),
            AgentCardStyle::Danger => red.with_alpha(242),
            AgentCardStyle::Warning => amber.with_alpha(242),
            AgentCardStyle::Normal | AgentCardStyle::Accent | AgentCardStyle::Primary => {
                palette.accent.with_alpha(242)
            }
        };
        let ink = match style {
            AgentCardStyle::Success | AgentCardStyle::Warning => dark_ink,
            AgentCardStyle::Danger => RgbaColor::new(255, 248, 246, 255),
            _ => palette.bg.with_alpha(255),
        };
        return (
            fill,
            palette.fg.with_alpha(230),
            1.5 * out_scale,
            ink,
            ink.with_alpha(210),
        );
    }

    match style {
        AgentCardStyle::Success => (
            green.with_alpha(46),
            green.with_alpha(185),
            1.35 * out_scale,
            palette.fg.with_alpha(252),
            green.with_alpha(225),
        ),
        AgentCardStyle::Danger => (
            red.with_alpha(42),
            red.with_alpha(178),
            1.30 * out_scale,
            palette.fg.with_alpha(250),
            red.with_alpha(225),
        ),
        AgentCardStyle::Warning => (
            amber.with_alpha(44),
            amber.with_alpha(182),
            1.30 * out_scale,
            palette.fg.with_alpha(250),
            amber.with_alpha(225),
        ),
        AgentCardStyle::Primary => (
            palette.accent.with_alpha(64),
            palette.accent.with_alpha(210),
            1.35 * out_scale,
            palette.fg.with_alpha(252),
            palette.accent.with_alpha(230),
        ),
        AgentCardStyle::Accent => (
            palette.accent.with_alpha(26),
            palette.accent.with_alpha(125),
            1.15 * out_scale,
            palette.fg.with_alpha(245),
            palette.accent.with_alpha(205),
        ),
        AgentCardStyle::Normal => (
            RgbaColor::new(palette.fg.r, palette.fg.g, palette.fg.b, 27),
            palette.fg.with_alpha(65),
            1.05 * out_scale,
            palette.fg.with_alpha(242),
            palette.fg.with_alpha(155),
        ),
    }
}

fn draw_sparkle_star(pixmap: &mut Pixmap, cx: f32, cy: f32, radius: f32, col: RgbaColor) {
    if radius <= 0.0 || col.a == 0 {
        return;
    }
    let inner = radius * 0.24;
    let mut pb = PathBuilder::new();
    pb.move_to(cx, cy - radius);
    pb.quad_to(cx + inner, cy - inner, cx + radius, cy);
    pb.quad_to(cx + inner, cy + inner, cx, cy + radius);
    pb.quad_to(cx - inner, cy + inner, cx - radius, cy);
    pb.quad_to(cx - inner, cy - inner, cx, cy - radius);
    pb.close();
    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(to_skia_color(col));
        paint.anti_alias = true;
        pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

fn scale_rect(r: (f64, f64, f64, f64), scale: f32) -> (f32, f32, f32, f32) {
    (
        (r.0 as f32) * scale,
        (r.1 as f32) * scale,
        (r.2 as f32) * scale,
        (r.3 as f32) * scale,
    )
}

fn fill_circle(pixmap: &mut Pixmap, cx: f32, cy: f32, r: f32, col: RgbaColor) {
    if r <= 0.0 || col.a == 0 {
        return;
    }
    if let Some(path) = PathBuilder::from_circle(cx, cy, r) {
        let mut paint = Paint::default();
        paint.set_color(to_skia_color(col));
        paint.anti_alias = true;
        pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

fn stroke_circle(pixmap: &mut Pixmap, cx: f32, cy: f32, r: f32, width: f32, col: RgbaColor) {
    if r <= 0.0 || col.a == 0 {
        return;
    }
    if let Some(path) = PathBuilder::from_circle(cx, cy, r) {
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

fn build_rounded_rect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let rad = r.min(w * 0.5).min(h * 0.5).max(0.0);
    if rad < 0.5 {
        return Rect::from_xywh(x, y, w, h).map(PathBuilder::from_rect);
    }
    let k = 0.55228475 * rad;
    let mut pb = PathBuilder::new();
    pb.move_to(x + rad, y);
    pb.line_to(x + w - rad, y);
    pb.cubic_to(x + w - rad + k, y, x + w, y + rad - k, x + w, y + rad);
    pb.line_to(x + w, y + h - rad);
    pb.cubic_to(x + w, y + h - rad + k, x + w - rad + k, y + h, x + w - rad, y + h);
    pb.line_to(x + rad, y + h);
    pb.cubic_to(x + rad - k, y + h, x, y + h - rad + k, x, y + h - rad);
    pb.line_to(x, y + rad);
    pb.cubic_to(x, y + rad - k, x + rad - k, y, x + rad, y);
    pb.close();
    pb.finish()
}

fn fill_rounded_rect(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    col: RgbaColor,
) {
    if col.a == 0 {
        return;
    }
    if let Some(path) = build_rounded_rect_path(x, y, w, h, r) {
        let mut paint = Paint::default();
        paint.set_color(to_skia_color(col));
        paint.anti_alias = true;
        pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

fn stroke_rounded_rect(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    width: f32,
    col: RgbaColor,
) {
    if col.a == 0 {
        return;
    }
    if let Some(path) = build_rounded_rect_path(x, y, w, h, r) {
        let mut paint = Paint::default();
        paint.set_color(to_skia_color(col));
        paint.anti_alias = true;
        let stroke = Stroke {
            width,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
}

fn draw_line(
    pixmap: &mut Pixmap,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    width: f32,
    col: RgbaColor,
) {
    let mut pb = PathBuilder::new();
    pb.move_to(x0, y0);
    pb.line_to(x1, y1);
    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(to_skia_color(col));
        paint.anti_alias = true;
        let stroke = Stroke {
            width,
            line_cap: LineCap::Round,
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
}


/// 渲染 Agent 键盘的可视化配置界面（卡片/分区/预设/语音绑定全触控编辑）
#[allow(clippy::too_many_arguments)]
pub fn draw_agent_config(
    pixmap: &mut Pixmap,
    out_scale: f32,
    agent_layout: &AgentPadLayout,
    cfg_layout: &ConfigUiLayout,
    cfg: &crate::config::AgentConfig,
    state: &ConfigUiState,
    voice_flash: bool,
    keyboard_active: bool,
    mouse_active: bool,
    palette: &ResolvedPalette,
    font: &FontRenderer,
) {
    pixmap.fill(Color::TRANSPARENT);
    let w = cfg_layout.width as f32 * out_scale;
    let h = cfg_layout.height as f32 * out_scale;
    let s = cfg_layout.scale as f32;
    let ss = s * out_scale;
    let hs = s.clamp(0.82, 1.28) * out_scale;

    // 1. 背景与外边框
    let card_r = (16.0 * s.clamp(0.75, 1.25)) * out_scale;
    fill_rounded_rect(
        pixmap,
        1.0 * out_scale,
        1.0 * out_scale,
        w - 2.0 * out_scale,
        h - 2.0 * out_scale,
        card_r,
        palette.bg,
    );
    stroke_rounded_rect(
        pixmap,
        1.5 * out_scale,
        1.5 * out_scale,
        w - 3.0 * out_scale,
        h - 3.0 * out_scale,
        card_r,
        1.8 * out_scale,
        palette.accent.with_alpha(180),
    );

    // 2. 顶栏（拖动、标题与快捷控制）
    let header_h = cfg_layout.header_h as f32 * out_scale;
    let grip_x = 12.0 * hs;
    let grip_w = 22.0 * hs;
    fill_rounded_rect(
        pixmap,
        grip_x,
        header_h * 0.5 - 2.0 * out_scale,
        grip_w,
        4.0 * out_scale,
        2.0 * out_scale,
        palette.fg.with_alpha(115),
    );
    let title_left = grip_x + grip_w + 10.0 * out_scale;
    let controls_left = agent_layout
        .settings_btn
        .or(agent_layout.voice_btn)
        .or(agent_layout.config_btn)
        .or(agent_layout.switch_keyboard_btn)
        .or(agent_layout.switch_mouse_btn)
        .unwrap_or(agent_layout.zoom_out_btn)
        .0 as f32
        * out_scale;
    let title_w = (controls_left - 6.0 * out_scale - title_left).max(30.0);
    let title_txt = if state
        .saved_flash_until
        .map(|t| std::time::Instant::now() < t)
        .unwrap_or(false)
    {
        "Agent 配置 · 已保存 ✓"
    } else {
        "Agent 配置"
    };
    font.draw_text_fitted(
        &mut pixmap.as_mut(),
        title_txt,
        title_left + title_w * 0.5,
        header_h * 0.52,
        12.4 * hs,
        title_w,
        palette.accent,
    );

    if let Some(r) = agent_layout.settings_btn {
        draw_header_chip(pixmap, out_scale, hs, r, "⚙", 13.0 * hs, false, palette, font);
    }
    if let Some(r) = agent_layout.switch_keyboard_btn {
        draw_header_chip(
            pixmap,
            out_scale,
            hs,
            r,
            "87键",
            11.0 * hs,
            keyboard_active,
            palette,
            font,
        );
    }
    if let Some(r) = agent_layout.switch_mouse_btn {
        draw_header_chip(
            pixmap,
            out_scale,
            hs,
            r,
            "触控",
            11.0 * hs,
            mouse_active,
            palette,
            font,
        );
    }
    if let Some(r) = agent_layout.voice_btn {
        draw_header_chip(pixmap, out_scale, hs, r, "🎤 语音", 11.0 * hs, voice_flash, palette, font);
    }
    if let Some(r) = agent_layout.config_btn {
        draw_header_chip(pixmap, out_scale, hs, r, "返回", 11.0 * hs, true, palette, font);
    }
    draw_header_chip(pixmap, out_scale, hs, agent_layout.zoom_out_btn, "−", 14.8 * hs, false, palette, font);
    let pct_label = format!("{}%", (agent_layout.scale * 100.0).round() as i32);
    draw_header_chip(pixmap, out_scale, hs, agent_layout.zoom_reset_btn, &pct_label, 11.0 * hs, false, palette, font);
    draw_header_chip(pixmap, out_scale, hs, agent_layout.zoom_in_btn, "+", 14.8 * hs, false, palette, font);
    draw_header_chip(pixmap, out_scale, hs, agent_layout.close_btn, "×", 16.2 * hs, false, palette, font);

    let field_font = (10.6 * ss).clamp(7.0 * out_scale, 22.0 * out_scale);
    let chip_font = (10.0 * ss).clamp(6.5 * out_scale, 20.0 * out_scale);
    let label_font = (10.4 * ss).clamp(6.5 * out_scale, 20.0 * out_scale);

    // 3. 语音快捷键行（含「按住说 / 按一下」双模式切换）
    let (vlx, vly, vlw, vlh) = scale_rect(cfg_layout.voice_label_rect, out_scale);
    font.draw_text_fitted(
        &mut pixmap.as_mut(),
        "🎤 语音键",
        vlx + vlw * 0.5,
        vly + vlh * 0.52,
        label_font,
        vlw - 2.0 * out_scale,
        palette.fg.with_alpha(225),
    );
    let voice_is_tap = cfg.voice_mode.eq_ignore_ascii_case("tap");
    draw_header_chip(
        pixmap,
        out_scale,
        s,
        cfg_layout.voice_mode_rect,
        if voice_is_tap { "按一下" } else { "按住说" },
        chip_font,
        voice_is_tap,
        palette,
        font,
    );
    let current_voice = cfg.voice_key.trim().to_ascii_uppercase();
    for (i, r) in &cfg_layout.voice_buttons {
        let (key, label) = VOICE_KEY_PRESETS[*i];
        let active = current_voice == key;
        draw_header_chip(pixmap, out_scale, s, *r, label, chip_font, active, palette, font);
    }
    let is_preset = VOICE_KEY_PRESETS
        .iter()
        .any(|(k, _)| current_voice == *k);
    let voice_editing = state
        .editing
        .as_ref()
        .map(|e| e.field == ConfigField::VoiceKey)
        .unwrap_or(false);
    let custom_label = if voice_editing {
        format!(
            "{}▏",
            state
                .field_value(cfg, ConfigField::VoiceKey)
                .chars()
                .rev()
                .take(7)
                .collect::<String>()
                .chars()
                .rev()
                .collect::<String>()
        )
    } else if is_preset {
        "自定义".to_string()
    } else {
        cfg.voice_key.chars().take(7).collect::<String>()
    };
    let (cx, cy, cw, ch) = scale_rect(cfg_layout.voice_custom_rect, out_scale);
    fill_rounded_rect(
        pixmap,
        cx + 1.5 * out_scale,
        cy + 1.5 * out_scale,
        cw - 3.0 * out_scale,
        ch - 3.0 * out_scale,
        6.5 * hs,
        if voice_editing || !is_preset {
            palette.accent.with_alpha(225)
        } else {
            palette.fg.with_alpha(28)
        },
    );
    if voice_editing {
        stroke_rounded_rect(
            pixmap,
            cx + 1.5 * out_scale,
            cy + 1.5 * out_scale,
            cw - 3.0 * out_scale,
            ch - 3.0 * out_scale,
            6.5 * hs,
            1.2 * out_scale,
            palette.fg.with_alpha(235),
        );
    }
    let custom_fg = if voice_editing || !is_preset {
        palette.bg.with_alpha(255)
    } else {
        palette.fg.with_alpha(228)
    };
    font.draw_text_fitted(
        &mut pixmap.as_mut(),
        &custom_label,
        cx + cw * 0.5,
        cy + ch * 0.51,
        chip_font,
        cw - 4.0 * out_scale,
        custom_fg,
    );

    // 4. 左侧：预设选择行
    draw_header_chip(pixmap, out_scale, s, cfg_layout.prev_profile, "◀", chip_font, false, palette, font);
    draw_header_chip(pixmap, out_scale, s, cfg_layout.next_profile, "▶", chip_font, false, palette, font);
    draw_header_chip(pixmap, out_scale, s, cfg_layout.add_profile, "+", chip_font, false, palette, font);
    draw_header_chip(pixmap, out_scale, s, cfg_layout.del_profile, "×", chip_font, false, palette, font);

    let (fnx, fny, fnw, fnh) = scale_rect(cfg_layout.profile_name_rect, out_scale);
    let profile_editing = state
        .editing
        .as_ref()
        .map(|e| e.field == ConfigField::ProfileName)
        .unwrap_or(false);
    draw_config_field_box(
        pixmap,
        out_scale,
        s,
        (fnx, fny, fnw, fnh),
        "预设",
        &state.field_value(cfg, ConfigField::ProfileName),
        profile_editing,
        palette,
        font,
        field_font,
    );

    // 5. 左侧：分区选择行
    for (sel, r) in &cfg_layout.zone_buttons {
        let label = match sel {
            crate::config_ui::ZoneSel::Left => "左区".to_string(),
            crate::config_ui::ZoneSel::Main(i) => {
                let z = cfg.profiles.get(state.profile_idx).and_then(|p| p.zones.get(*i));
                match z {
                    Some(z) if !z.title.trim().is_empty() => z.title.chars().take(4).collect(),
                    _ => format!("主{}", i + 1),
                }
            }
        };
        draw_header_chip(
            pixmap,
            out_scale,
            s,
            *r,
            &label,
            chip_font,
            state.zone_sel == *sel,
            palette,
            font,
        );
    }
    draw_header_chip(pixmap, out_scale, s, cfg_layout.add_zone, "+分区", chip_font, false, palette, font);
    draw_header_chip(pixmap, out_scale, s, cfg_layout.del_zone, "删整区", chip_font, false, palette, font);

    // 6. 左侧：当前分区卡片列表
    let (lx, ly, lw, lh) = scale_rect(
        (
            cfg_layout.left_x,
            cfg_layout.card_list_y,
            cfg_layout.left_w,
            cfg_layout.card_list_h,
        ),
        out_scale,
    );
    fill_rounded_rect(
        pixmap,
        lx,
        ly,
        lw,
        lh,
        (9.0 * s).clamp(5.0, 14.0) * out_scale,
        RgbaColor::new(palette.fg.r, palette.fg.g, palette.fg.b, 14),
    );
    stroke_rounded_rect(
        pixmap,
        lx,
        ly,
        lw,
        lh,
        (9.0 * s).clamp(5.0, 14.0) * out_scale,
        1.0 * out_scale,
        palette.fg.with_alpha(34),
    );
    let header_h_card = cfg_layout.card_list_header_h as f32 * out_scale;
    font.draw_text_fitted(
        &mut pixmap.as_mut(),
        "卡片列表 · 选中卡片后在右侧编辑",
        lx + lw * 0.5,
        ly + header_h_card * 0.55,
        (9.4 * ss).clamp(6.2 * out_scale, 18.0 * out_scale),
        lw - 8.0 * out_scale,
        palette.fg.with_alpha(150),
    );
    if cfg_layout.card_rects.is_empty() {
        font.draw_text_fitted(
            &mut pixmap.as_mut(),
            "暂无卡片，点下方 +卡片 新增",
            lx + lw * 0.5,
            ly + header_h_card + (lh - header_h_card) * 0.5,
            label_font,
            lw - 8.0 * out_scale,
            palette.fg.with_alpha(120),
        );
    }
    for (idx, r) in &cfg_layout.card_rects {
        let (cx, cy, cw, ch) = scale_rect(*r, out_scale);
        let selected = *idx == state.card_idx;
        let card = state
            .selected_zone(cfg)
            .and_then(|z| z.items.get(*idx));
        let label = card.map(|c| c.label.as_str()).unwrap_or("(空)");
        let fill = if selected {
            palette.accent.with_alpha(110)
        } else {
            RgbaColor::new(palette.fg.r, palette.fg.g, palette.fg.b, 18)
        };
        fill_rounded_rect(pixmap, cx, cy, cw, ch, 6.5 * out_scale, fill);
        if selected {
            stroke_rounded_rect(
                pixmap,
                cx,
                cy,
                cw,
                ch,
                6.5 * out_scale,
                1.15 * out_scale,
                palette.accent.with_alpha(235),
            );
        }
        font.draw_text_fitted(
            &mut pixmap.as_mut(),
            label,
            cx + cw * 0.5,
            cy + ch * 0.52,
            chip_font,
            cw - 8.0 * out_scale,
            palette.fg.with_alpha(if selected { 255 } else { 215 }),
        );
    }

    // 7. 左侧底部卡片工具条
    let foot_btns = [
        (cfg_layout.add_card, "+卡片", false),
        (cfg_layout.del_card, "删卡片", false),
        (cfg_layout.del_row, "删整行", false),
        (cfg_layout.card_up, "上移", false),
        (cfg_layout.card_down, "下移", false),
    ];
    for (r, label, active) in foot_btns {
        draw_header_chip(
            pixmap,
            out_scale,
            s,
            r,
            label,
            chip_font,
            active,
            palette,
            font,
        );
    }

    // 8. 右侧属性编辑面板
    let panel_r = (10.0 * s).clamp(6.0, 16.0) * out_scale;
    let (pnx, pny, pnw, pnh) = scale_rect(
        (
            cfg_layout.right_x,
            cfg_layout.main_y,
            cfg_layout.right_w,
            (cfg_layout.content_bottom - cfg_layout.main_y).max(20.0),
        ),
        out_scale,
    );
    fill_rounded_rect(
        pixmap,
        pnx,
        pny,
        pnw,
        pnh,
        panel_r,
        RgbaColor::new(palette.fg.r, palette.fg.g, palette.fg.b, 12),
    );
    stroke_rounded_rect(
        pixmap,
        pnx,
        pny,
        pnw,
        pnh,
        panel_r,
        1.0 * out_scale,
        palette.fg.with_alpha(32),
    );

    let selected_card = state.selected_card(cfg);
    for (field, r) in &cfg_layout.field_rects {
        let (fx, fy, fw, fh) = scale_rect(*r, out_scale);
        let editing = state
            .editing
            .as_ref()
            .map(|e| e.field == *field)
            .unwrap_or(false);
        let val = state.field_value(cfg, *field);
        draw_config_field_box(
            pixmap,
            out_scale,
            s,
            (fx, fy, fw, fh),
            field.title(),
            &val,
            editing,
            palette,
            font,
            field_font,
        );
    }

    for (i, r) in &cfg_layout.action_preset_rects {
        let (label, action) = ACTION_PRESETS[*i];
        let active = selected_card.map(|c| c.action == action).unwrap_or(false);
        draw_header_chip(
            pixmap,
            out_scale,
            s,
            *r,
            label,
            chip_font,
            active,
            palette,
            font,
        );
    }

    for (i, r) in &cfg_layout.style_rects {
        let (style, label) = CARD_STYLES[*i];
        let active = selected_card.map(|c| c.style == style).unwrap_or(false);
        draw_style_chip(
            pixmap,
            out_scale,
            s,
            *r,
            label,
            active,
            palette,
            font,
            chip_font,
        );
    }

    // 参数行：跨列 / 行高 / 连发
    let param_font = (9.8 * ss).clamp(6.3 * out_scale, 19.0 * out_scale);
    let (smx, smy, smw, smh) = scale_rect(cfg_layout.span_minus, out_scale);
    draw_header_chip(pixmap, out_scale, s, cfg_layout.span_minus, "−", chip_font, false, palette, font);
    let (spx, _, _, _) = scale_rect(cfg_layout.span_plus, out_scale);
    draw_header_chip(pixmap, out_scale, s, cfg_layout.span_plus, "+", chip_font, false, palette, font);
    let span_txt = format!("跨列 {}", selected_card.map(|c| c.span).unwrap_or(1));
    font.draw_text_fitted(
        &mut pixmap.as_mut(),
        &span_txt,
        (smx + smw + spx) * 0.5,
        smy + smh * 0.52,
        param_font,
        (spx - (smx + smw)).max(10.0),
        palette.fg.with_alpha(220),
    );
    let (wmx, wmy, wmw, wmh) = scale_rect(cfg_layout.weight_minus, out_scale);
    draw_header_chip(pixmap, out_scale, s, cfg_layout.weight_minus, "−", chip_font, false, palette, font);
    let (wpx, _, _, _) = scale_rect(cfg_layout.weight_plus, out_scale);
    draw_header_chip(pixmap, out_scale, s, cfg_layout.weight_plus, "+", chip_font, false, palette, font);
    let weight_txt = format!(
        "行高 {:.2}",
        selected_card.map(|c| c.row_weight).unwrap_or(1.0)
    );
    font.draw_text_fitted(
        &mut pixmap.as_mut(),
        &weight_txt,
        (wmx + wmw + wpx) * 0.5,
        wmy + wmh * 0.52,
        param_font,
        (wpx - (wmx + wmw)).max(10.0),
        palette.fg.with_alpha(220),
    );
    let repeat_on = selected_card.map(|c| c.repeatable).unwrap_or(false);
    let repeat_label = if repeat_on { "连发 开" } else { "连发 关" };
    draw_header_chip(
        pixmap,
        out_scale,
        s,
        cfg_layout.repeat_toggle,
        repeat_label,
        param_font,
        repeat_on,
        palette,
        font,
    );

    // 底部撤销 / 恢复预设 / 完成按钮
    draw_header_chip(
        pixmap,
        out_scale,
        s,
        cfg_layout.undo_btn,
        "撤销",
        10.2 * ss,
        state.undo_snapshot.is_some(),
        palette,
        font,
    );
    draw_header_chip(
        pixmap,
        out_scale,
        s,
        cfg_layout.reset_profile_btn,
        "恢复预设",
        10.2 * ss,
        false,
        palette,
        font,
    );
    draw_header_chip(
        pixmap,
        out_scale,
        s,
        cfg_layout.done_btn,
        "完成并返回键盘",
        10.6 * ss,
        true,
        palette,
        font,
    );

    // 右下角缩放抓手
    let grip_col = palette.fg.with_alpha(135);
    for i in 0..3 {
        let span = (5.0 + (i as f32) * 4.2) * out_scale;
        let margin = 4.2 * out_scale;
        draw_line(
            pixmap,
            w - margin,
            h - margin - span,
            w - margin - span,
            h - margin,
            1.5 * out_scale,
            grip_col,
        );
    }
    let _ = ConfigHit::Background;
}

#[allow(clippy::too_many_arguments)]
fn draw_config_field_box(
    pixmap: &mut Pixmap,
    out_scale: f32,
    s: f32,
    rect: (f32, f32, f32, f32),
    title: &str,
    value: &str,
    editing: bool,
    palette: &ResolvedPalette,
    font: &FontRenderer,
    font_px: f32,
) {
    let (fx, fy, fw, fh) = rect;
    let r = 6.5 * s * out_scale;
    fill_rounded_rect(
        pixmap,
        fx,
        fy,
        fw,
        fh,
        r,
        RgbaColor::new(palette.fg.r, palette.fg.g, palette.fg.b, 18),
    );
    stroke_rounded_rect(
        pixmap,
        fx,
        fy,
        fw,
        fh,
        r,
        1.1 * out_scale,
        if editing {
            palette.accent
        } else {
            palette.fg.with_alpha(45)
        },
    );
    let title_w = (fw * 0.30).clamp(22.0 * out_scale, 90.0 * out_scale);
    font.draw_text_fitted(
        &mut pixmap.as_mut(),
        title,
        fx + title_w * 0.5 + 2.0 * out_scale,
        fy + fh * 0.52,
        font_px,
        title_w - 4.0 * out_scale,
        palette.fg.with_alpha(150),
    );
    let vx = fx + title_w + 3.0 * out_scale;
    let vw = (fw - title_w - 6.0 * out_scale).max(10.0);
    let shown = if editing {
        format!("{}▏", value)
    } else if value.is_empty() {
        "（空）".to_string()
    } else {
        value.to_string()
    };
    font.draw_text_fitted(
        &mut pixmap.as_mut(),
        &shown,
        vx + vw * 0.5,
        fy + fh * 0.52,
        font_px,
        vw,
        palette.fg.with_alpha(if editing { 255 } else { 225 }),
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_style_chip(
    pixmap: &mut Pixmap,
    out_scale: f32,
    s: f32,
    rect: (f64, f64, f64, f64),
    label: &str,
    active: bool,
    palette: &ResolvedPalette,
    font: &FontRenderer,
    font_px: f32,
) {
    let (bx, by, bw, bh) = scale_rect(rect, out_scale);
    let pad = 1.5 * out_scale;
    let rx = bx + pad;
    let ry = by + pad;
    let rw = (bw - pad * 2.0).max(8.0);
    let rh = (bh - pad * 2.0).max(8.0);
    let style = match label {
        "成功" => AgentCardStyle::Success,
        "危险" => AgentCardStyle::Danger,
        "警告" => AgentCardStyle::Warning,
        "主要" => AgentCardStyle::Primary,
        "强调" => AgentCardStyle::Accent,
        _ => AgentCardStyle::Normal,
    };
    let (fill, border, bw_px, fg, _) = resolve_agent_card_colors(style, active, out_scale, palette);
    fill_rounded_rect(pixmap, rx, ry, rw, rh, 6.5 * s * out_scale, fill);
    stroke_rounded_rect(pixmap, rx, ry, rw, rh, 6.5 * s * out_scale, bw_px, border);
    font.draw_text_fitted(
        &mut pixmap.as_mut(),
        label,
        rx + rw * 0.5,
        ry + rh * 0.52,
        font_px,
        rw - 4.0 * out_scale,
        fg,
    );
}

// ============================================================================
// 统一可扩展设置中心（左侧分类与可滚动场景导航 + 右侧通用设置 / 场景扇区与动作库编辑器）
// ============================================================================

pub const SETTINGS_BASE_W: f64 = 768.0;
pub const SETTINGS_BASE_H: f64 = 540.0;
pub const SETTINGS_NAV_VISIBLE_ROWS: usize = 8;
pub const SETTINGS_ACTIVE_VISIBLE_ROWS: usize = 7;
pub const SETTINGS_LIB_VISIBLE_ROWS: usize = 7;
pub const SETTINGS_NOTES_VISIBLE_ROWS: usize = 8;

pub const SETTINGS_ACTION_TEMPLATES: [(&str, &str, bool); 8] = [
    ("快捷键", "key:CMD+", true),
    ("外部命令", "exec:open -a ", true),
    ("发文本↵", "submit:", true),
    ("填草稿", "draft:", true),
    ("隐藏文件", "key:SHIFT+CMD+.", false),
    ("开终端", "ctx:open_terminal", false),
    ("拷贝路径", "ctx:copy_path", false),
    ("按住语音", "voice", false),
];

pub const SETTINGS_ITEM_STYLES: [(&str, &str); 6] = [
    ("normal", "普通"),
    ("primary", "主要"),
    ("accent", "强调"),
    ("success", "成功"),
    ("warning", "警告"),
    ("danger", "危险"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsNavTarget {
    General,
    EdgeGestures,
    Updates,
    BuiltinScene(usize),
    AppScene(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsRightTab {
    Library,
    Editor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsEditField {
    ItemLabel,
    ItemAction,
    AppSceneName,
    AppSceneMatch,
}

#[derive(Debug, Clone)]
pub struct SettingsCenterViewState {
    pub nav: SettingsNavTarget,
    pub nav_scroll: usize,
    pub active_scroll: usize,
    pub lib_scroll: usize,
    pub notes_scroll: usize,
    pub selected_item_idx: usize,
    pub right_tab: SettingsRightTab,
    pub editing: Option<(SettingsEditField, String)>,
    pub voice_key_short: String,
    pub voice_mode_tap: bool,
    pub capturing_voice_key: bool,
    pub ball_hidden: bool,
    pub nine_grid_open: bool,
    pub edge_cfg: EdgeGestureConfig,
}

impl Default for SettingsCenterViewState {
    fn default() -> Self {
        Self {
            nav: SettingsNavTarget::General,
            nav_scroll: 0,
            active_scroll: 0,
            lib_scroll: 0,
            notes_scroll: 0,
            selected_item_idx: 0,
            right_tab: SettingsRightTab::Library,
            editing: None,
            voice_key_short: if cfg!(target_os = "macos") {
                "右Opt".into()
            } else {
                "右Alt".into()
            },
            voice_mode_tap: false,
            capturing_voice_key: false,
            ball_hidden: false,
            nine_grid_open: false,
            edge_cfg: EdgeGestureConfig::default(),
        }
    }
}

impl SettingsCenterViewState {
    pub fn clamp_for_config(&mut self, cfg: &SmartContextConfig) {
        if let SettingsNavTarget::AppScene(idx) = self.nav {
            if cfg.app_scenes.is_empty() {
                self.nav = SettingsNavTarget::BuiltinScene(0);
            } else if idx >= cfg.app_scenes.len() {
                self.nav = SettingsNavTarget::AppScene(cfg.app_scenes.len() - 1);
            }
        } else if let SettingsNavTarget::BuiltinScene(idx) = self.nav {
            if idx >= ALL_CONTEXT_SCENES.len() {
                self.nav = SettingsNavTarget::BuiltinScene(0);
            }
        }

        let total_scenes = ALL_CONTEXT_SCENES.len() + cfg.app_scenes.len();
        let max_nav_scroll = total_scenes.saturating_sub(SETTINGS_NAV_VISIBLE_ROWS);
        self.nav_scroll = self.nav_scroll.min(max_nav_scroll);

        let active_len = settings_active_items_for_nav(cfg, self.nav).len();
        if active_len == 0 {
            self.selected_item_idx = 0;
            self.active_scroll = 0;
        } else {
            self.selected_item_idx = self.selected_item_idx.min(active_len - 1);
            let max_act = active_len.saturating_sub(SETTINGS_ACTIVE_VISIBLE_ROWS);
            self.active_scroll = self.active_scroll.min(max_act);
        }

        let lib_len = settings_library_for_nav(self.nav).len();
        let max_lib = lib_len.saturating_sub(SETTINGS_LIB_VISIBLE_ROWS);
        self.lib_scroll = self.lib_scroll.min(max_lib);
    }

    pub fn ensure_nav_visible(&mut self, cfg: &SmartContextConfig) {
        let idx = match self.nav {
            SettingsNavTarget::General
            | SettingsNavTarget::EdgeGestures
            | SettingsNavTarget::Updates => return,
            SettingsNavTarget::BuiltinScene(i) => i.min(ALL_CONTEXT_SCENES.len() - 1),
            SettingsNavTarget::AppScene(i) => ALL_CONTEXT_SCENES.len() + i,
        };
        if idx < self.nav_scroll {
            self.nav_scroll = idx;
        } else if idx >= self.nav_scroll + SETTINGS_NAV_VISIBLE_ROWS {
            self.nav_scroll = idx + 1 - SETTINGS_NAV_VISIBLE_ROWS;
        }
        self.clamp_for_config(cfg);
    }

    pub fn ensure_selected_active_visible(&mut self, cfg: &SmartContextConfig) {
        let active_len = settings_active_items_for_nav(cfg, self.nav).len();
        if active_len == 0 {
            self.active_scroll = 0;
            return;
        }
        let idx = self.selected_item_idx.min(active_len - 1);
        if idx < self.active_scroll {
            self.active_scroll = idx;
        } else if idx >= self.active_scroll + SETTINGS_ACTIVE_VISIBLE_ROWS {
            self.active_scroll = idx + 1 - SETTINGS_ACTIVE_VISIBLE_ROWS;
        }
        self.clamp_for_config(cfg);
    }
}

pub fn settings_active_items_for_nav(
    cfg: &SmartContextConfig,
    nav: SettingsNavTarget,
) -> Vec<ContextActionItemConfig> {
    match nav {
        SettingsNavTarget::General
        | SettingsNavTarget::EdgeGestures
        | SettingsNavTarget::Updates => Vec::new(),
        SettingsNavTarget::BuiltinScene(idx) => {
            let sc = ALL_CONTEXT_SCENES[idx.min(ALL_CONTEXT_SCENES.len() - 1)];
            resolved_builtin_scene_items(cfg, sc)
        }
        SettingsNavTarget::AppScene(idx) => cfg
            .app_scenes
            .get(idx)
            .map(|s| s.items.clone())
            .unwrap_or_default(),
    }
}

pub fn settings_library_for_nav(nav: SettingsNavTarget) -> Vec<ActionCandidate> {
    match nav {
        SettingsNavTarget::General
        | SettingsNavTarget::EdgeGestures
        | SettingsNavTarget::Updates => Vec::new(),
        SettingsNavTarget::BuiltinScene(idx) => {
            let sc = ALL_CONTEXT_SCENES[idx.min(ALL_CONTEXT_SCENES.len() - 1)];
            library_candidates_for_builtin_scene(sc)
        }
        SettingsNavTarget::AppScene(_) => library_candidates_for_app_scene(),
    }
}

#[derive(Debug, Clone)]
pub struct SettingsActiveSectorSlot {
    pub item_idx: usize,
    pub row_rect: (f64, f64, f64, f64),
    pub up_rect: (f64, f64, f64, f64),
    pub down_rect: (f64, f64, f64, f64),
    pub remove_rect: (f64, f64, f64, f64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsHit {
    HeaderDrag,
    CloseBtn,
    // 左侧导航与可滚动场景列表
    SelectNav(SettingsNavTarget),
    NavScrollPrev,
    NavScrollNext,
    AddAppScene,
    // 通用与面板设置页
    ToggleMousePanel,
    ToggleNineGridPanel,
    ToggleKeyboardPanel,
    ToggleAgentPanel,
    RetileLayout,
    RestoreOn,
    RestoreOff,
    TapRing,
    TapLast,
    TapCycle,
    ToggleSmartContext,
    SmartContextPosBall,
    SmartContextPosCursor,
    ContextScaleOut,
    ContextScaleReset,
    ContextScaleIn,
    VoiceModeHold,
    VoiceModeTap,
    VoiceCyclePreset,
    VoiceToggleCapture,
    OpenAgentConfig,
    ToggleHideBall,
    ResetAllPositions,
    QuitApp,
    // 手机边缘手势设置页
    EdgeToggleEnabled,
    EdgeShowBarAlways,
    EdgeShowBarSwipeOnly,
    EdgeToggleBottom,
    EdgeUpMissionControl,
    EdgeUpAppExpose,
    EdgeUpShowDesktop,
    EdgeHoldAppExpose,
    EdgeHoldQuickRing,
    EdgeHoldTogglePanels,
    EdgeHoldShowDesktop,
    EdgeHorizSpace,
    EdgeHorizApp,
    EdgeHorizOff,
    EdgeToggleSide,
    EdgeSideBackForward,
    EdgeSideBothBack,
    EdgeSideBackRing,
    EdgeScopeAll,
    EdgeScopeExternal,
    EdgeScopePrimary,
    EdgeInputAll,
    EdgeInputTouchOnly,
    EdgeFsSingle,
    EdgeFsDouble,
    // 版本与自动更新页
    AutoUpdateOn,
    AutoUpdateOff,
    CheckUpdatesNow,
    StartOrRetryUpdate,
    CancelUpdateDownload,
    OpenReleasePage,
    NotesScrollPrev,
    NotesScrollNext,
    // 场景顶栏与自定义 App 场景属性
    ToggleSceneEnabled,
    ResetCurrentScene,
    DeleteAppScene,
    BindFrontmostApp,
    EditField(SettingsEditField),
    PasteField(SettingsEditField),
    // 中栏：已启用轮盘扇区列表
    ActiveScrollPrev,
    ActiveScrollNext,
    SelectActiveItem(usize),
    MoveActivePrev(usize),
    MoveActiveNext(usize),
    RemoveActiveItem(usize),
    AddCustomItem,
    // 右栏：动作库 / 选中扇区编辑器
    SwitchRightTab(SettingsRightTab),
    LibScrollPrev,
    LibScrollNext,
    AddLibraryCandidate(usize),
    ApplyActionTemplate(usize),
    SetItemStyle(usize),
    FinishFieldEdit,
    ClearEditingField,
    Background,
}

#[derive(Debug, Clone)]
pub struct SettingsUiLayout {
    pub scale: f64,
    pub width: f64,
    pub height: f64,
    pub header_h: f64,
    pub close_btn: (f64, f64, f64, f64),
    // 左侧导航几何
    pub sidebar_rect: (f64, f64, f64, f64),
    pub nav_general_btn: (f64, f64, f64, f64),
    pub nav_edge_btn: (f64, f64, f64, f64),
    pub nav_updates_btn: (f64, f64, f64, f64),
    pub nav_section_y: f64,
    pub nav_scroll_prev: (f64, f64, f64, f64),
    pub nav_scroll_next: (f64, f64, f64, f64),
    pub nav_scene_rows: Vec<(SettingsNavTarget, (f64, f64, f64, f64))>,
    pub add_app_scene_btn: (f64, f64, f64, f64),
    // 右侧主区域分割坐标（供滚轮按列精准滚动）
    pub right_pane_x: f64,
    pub right_pane_w: f64,
    pub detail_col_x: f64,
    // 通用与面板设置控件（General 视图）
    pub toggle_mouse: (f64, f64, f64, f64),
    pub toggle_nine_grid: (f64, f64, f64, f64),
    pub toggle_kb: (f64, f64, f64, f64),
    pub toggle_agent: (f64, f64, f64, f64),
    pub retile_btn: (f64, f64, f64, f64),
    pub restore_on: (f64, f64, f64, f64),
    pub restore_off: (f64, f64, f64, f64),
    pub tap_ring: (f64, f64, f64, f64),
    pub tap_last: (f64, f64, f64, f64),
    pub tap_cycle: (f64, f64, f64, f64),
    pub smart_ctx_toggle: (f64, f64, f64, f64),
    pub smart_ctx_pos_ball: (f64, f64, f64, f64),
    pub smart_ctx_pos_cursor: (f64, f64, f64, f64),
    pub ctx_scale_out: (f64, f64, f64, f64),
    pub ctx_scale_reset: (f64, f64, f64, f64),
    pub ctx_scale_in: (f64, f64, f64, f64),
    pub voice_mode_hold_btn: (f64, f64, f64, f64),
    pub voice_mode_tap_btn: (f64, f64, f64, f64),
    pub voice_preset_btn: (f64, f64, f64, f64),
    pub voice_capture_btn: (f64, f64, f64, f64),
    pub agent_config_btn: (f64, f64, f64, f64),
    pub hide_ball_btn: (f64, f64, f64, f64),
    pub reset_pos_btn: (f64, f64, f64, f64),
    pub quit_btn: (f64, f64, f64, f64),
    pub gen_label_x: f64,
    pub gen_label_w: f64,
    pub gen_rows_y: [f64; 8],
    pub gen_note_y: f64,
    // 手机边缘手势设置页几何（EdgeGestures 视图）
    pub edge_toggle_btn: (f64, f64, f64, f64),
    pub edge_bar_always_btn: (f64, f64, f64, f64),
    pub edge_bar_swipe_btn: (f64, f64, f64, f64),
    pub edge_bottom_toggle_btn: (f64, f64, f64, f64),
    pub edge_up_mc_btn: (f64, f64, f64, f64),
    pub edge_up_expose_btn: (f64, f64, f64, f64),
    pub edge_up_desktop_btn: (f64, f64, f64, f64),
    pub edge_hold_expose_btn: (f64, f64, f64, f64),
    pub edge_hold_ring_btn: (f64, f64, f64, f64),
    pub edge_hold_panels_btn: (f64, f64, f64, f64),
    pub edge_hold_desktop_btn: (f64, f64, f64, f64),
    pub edge_horiz_space_btn: (f64, f64, f64, f64),
    pub edge_horiz_app_btn: (f64, f64, f64, f64),
    pub edge_horiz_off_btn: (f64, f64, f64, f64),
    pub edge_side_toggle_btn: (f64, f64, f64, f64),
    pub edge_side_bf_btn: (f64, f64, f64, f64),
    pub edge_side_bb_btn: (f64, f64, f64, f64),
    pub edge_side_br_btn: (f64, f64, f64, f64),
    pub edge_scope_all_btn: (f64, f64, f64, f64),
    pub edge_scope_ext_btn: (f64, f64, f64, f64),
    pub edge_scope_pri_btn: (f64, f64, f64, f64),
    pub edge_input_all_btn: (f64, f64, f64, f64),
    pub edge_input_touch_btn: (f64, f64, f64, f64),
    pub edge_fs_single_btn: (f64, f64, f64, f64),
    pub edge_fs_double_btn: (f64, f64, f64, f64),
    // 版本与自动更新页几何（Updates 视图）
    pub upd_auto_row_y: f64,
    pub upd_auto_on: (f64, f64, f64, f64),
    pub upd_auto_off: (f64, f64, f64, f64),
    pub upd_status_card_rect: (f64, f64, f64, f64),
    pub upd_progress_rect: (f64, f64, f64, f64),
    pub upd_check_btn: (f64, f64, f64, f64),
    pub upd_primary_btn: (f64, f64, f64, f64),
    pub upd_open_page_btn: (f64, f64, f64, f64),
    pub upd_notes_card_rect: (f64, f64, f64, f64),
    pub upd_notes_scroll_prev: (f64, f64, f64, f64),
    pub upd_notes_scroll_next: (f64, f64, f64, f64),
    // 场景配置页几何（BuiltinScene / AppScene 视图）
    pub scene_header_rect: (f64, f64, f64, f64),
    pub scene_enable_btn: (f64, f64, f64, f64),
    pub scene_reset_or_del_btn: (f64, f64, f64, f64),
    pub app_name_field: (f64, f64, f64, f64),
    pub app_name_paste: (f64, f64, f64, f64),
    pub app_match_field: (f64, f64, f64, f64),
    pub app_match_paste: (f64, f64, f64, f64),
    pub app_bind_front_btn: (f64, f64, f64, f64),
    pub active_col_rect: (f64, f64, f64, f64),
    pub active_scroll_prev: (f64, f64, f64, f64),
    pub active_scroll_next: (f64, f64, f64, f64),
    pub active_slots: Vec<SettingsActiveSectorSlot>,
    pub add_custom_item_btn: (f64, f64, f64, f64),
    pub detail_col_rect: (f64, f64, f64, f64),
    pub tab_library_btn: (f64, f64, f64, f64),
    pub tab_editor_btn: (f64, f64, f64, f64),
    pub lib_scroll_prev: (f64, f64, f64, f64),
    pub lib_scroll_next: (f64, f64, f64, f64),
    pub lib_rows: Vec<(usize, (f64, f64, f64, f64))>,
    pub item_label_field: (f64, f64, f64, f64),
    pub item_label_paste: (f64, f64, f64, f64),
    pub item_action_field: (f64, f64, f64, f64),
    pub item_action_paste: (f64, f64, f64, f64),
    pub template_btns: [(f64, f64, f64, f64); 8],
    pub style_btns: [(f64, f64, f64, f64); 6],
    pub editor_finish_btn: (f64, f64, f64, f64),
    pub editor_clear_btn: (f64, f64, f64, f64),
    pub editor_delete_btn: (f64, f64, f64, f64),
}

impl SettingsUiLayout {
    pub fn compute(
        screen_w: u32,
        screen_h: u32,
        cfg: &SmartContextConfig,
        view: &SettingsCenterViewState,
    ) -> Self {
        let s = ((screen_w as f64 - 24.0) / SETTINGS_BASE_W)
            .min((screen_h as f64 - 32.0) / SETTINGS_BASE_H)
            .min(1.0)
            .max(0.56);
        let width = (SETTINGS_BASE_W * s).round().max(420.0);
        let height = (SETTINGS_BASE_H * s).round().max(300.0);
        let header_h = (40.0 * s).round().max(26.0);
        let pad = (12.0 * s).round().max(7.0);

        let close_w = (34.0 * s).round().max(20.0);
        let close_btn = (
            width - (10.0 * s).max(5.0) - close_w,
            (4.0 * s).max(2.0),
            close_w,
            (header_h - (8.0 * s).max(4.0)).max(14.0),
        );

        // 1. 左侧分类与可滚动场景栏
        let sidebar_w = (196.0 * s).round().max(115.0);
        let body_y = header_h + (6.0 * s).max(3.0);
        let body_h = (height - body_y - pad).max(180.0);
        let sidebar_rect = (pad, body_y, sidebar_w, body_h);
        let sb_inner_x = pad + (6.0 * s).max(3.5);
        let sb_inner_w = (sidebar_w - (12.0 * s).max(7.0)).max(80.0);

        let nav_btn_h = (30.0 * s).max(19.0);
        let nav_general_btn = (
            sb_inner_x,
            body_y + (6.0 * s).max(3.5),
            sb_inner_w,
            nav_btn_h,
        );
        let nav_edge_btn = (
            sb_inner_x,
            nav_general_btn.1 + nav_general_btn.3 + (4.0 * s).max(2.2),
            sb_inner_w,
            nav_btn_h,
        );
        let nav_updates_btn = (
            sb_inner_x,
            nav_edge_btn.1 + nav_edge_btn.3 + (4.0 * s).max(2.2),
            sb_inner_w,
            nav_btn_h,
        );
        let nav_section_y = nav_updates_btn.1 + nav_updates_btn.3 + (7.0 * s).max(4.0);
        let nav_step_w = (22.0 * s).max(14.0);
        let nav_step_h = (19.0 * s).max(13.0);
        let nav_scroll_next = (
            sb_inner_x + sb_inner_w - nav_step_w,
            nav_section_y,
            nav_step_w,
            nav_step_h,
        );
        let nav_scroll_prev = (
            nav_scroll_next.0 - (3.0 * s).max(2.0) - nav_step_w,
            nav_section_y,
            nav_step_w,
            nav_step_h,
        );

        let add_btn_h = (33.0 * s).max(20.0);
        let add_app_scene_btn = (
            sb_inner_x,
            body_y + body_h - (6.0 * s).max(3.5) - add_btn_h,
            sb_inner_w,
            add_btn_h,
        );

        let nav_list_top = nav_section_y + nav_step_h + (5.0 * s).max(3.0);
        let nav_list_bottom = add_app_scene_btn.1 - (6.0 * s).max(3.5);
        let nav_gap = (3.0 * s).max(1.8);
        let nav_row_h = ((nav_list_bottom
            - nav_list_top
            - nav_gap * (SETTINGS_NAV_VISIBLE_ROWS as f64 - 1.0))
            / SETTINGS_NAV_VISIBLE_ROWS as f64)
            .max(16.0);

        let total_scenes = ALL_CONTEXT_SCENES.len() + cfg.app_scenes.len();
        let mut nav_scene_rows = Vec::with_capacity(SETTINGS_NAV_VISIBLE_ROWS);
        for r in 0..SETTINGS_NAV_VISIBLE_ROWS {
            let g_idx = view.nav_scroll + r;
            if g_idx >= total_scenes {
                break;
            }
            let target = if g_idx < ALL_CONTEXT_SCENES.len() {
                SettingsNavTarget::BuiltinScene(g_idx)
            } else {
                SettingsNavTarget::AppScene(g_idx - ALL_CONTEXT_SCENES.len())
            };
            let ry = nav_list_top + (r as f64) * (nav_row_h + nav_gap);
            nav_scene_rows.push((target, (sb_inner_x, ry, sb_inner_w, nav_row_h)));
        }

        // 2. 右侧主区域几何
        let right_pane_x = pad + sidebar_w + (10.0 * s).max(5.0);
        let right_pane_w = (width - right_pane_x - pad).max(200.0);
        let right_edge = right_pane_x + right_pane_w;
        let gap = (6.0 * s).max(3.5);
        let gap_std = (8.0 * s).max(4.5);

        // 2A. 通用与面板设置（8 行）
        let gen_btn_h = (31.0 * s).max(19.0);
        let gen_step = (53.0 * s).max(31.0);
        let mut gen_rows_y = [0.0; 8];
        for (i, slot) in gen_rows_y.iter_mut().enumerate() {
            *slot = body_y + (6.0 * s).max(3.5) + (i as f64) * gen_step;
        }
        let gen_right = right_edge - (10.0 * s).max(5.0);

        let w_retile = (50.0 * s).max(30.0);
        let w_agent = (56.0 * s).max(34.0);
        let w_kb = (50.0 * s).max(30.0);
        let w_t9 = (56.0 * s).max(34.0);
        let w_mouse = (56.0 * s).max(34.0);
        let retile_btn = (gen_right - w_retile, gen_rows_y[0], w_retile, gen_btn_h);
        let toggle_agent = (retile_btn.0 - gap - w_agent, gen_rows_y[0], w_agent, gen_btn_h);
        let toggle_kb = (toggle_agent.0 - gap - w_kb, gen_rows_y[0], w_kb, gen_btn_h);
        let toggle_nine_grid = (toggle_kb.0 - gap - w_t9, gen_rows_y[0], w_t9, gen_btn_h);
        let toggle_mouse = (
            toggle_nine_grid.0 - gap - w_mouse,
            gen_rows_y[0],
            w_mouse,
            gen_btn_h,
        );

        let w72 = (74.0 * s).max(42.0);
        let restore_off = (gen_right - w72, gen_rows_y[1], w72, gen_btn_h);
        let restore_on = (restore_off.0 - gap_std - w72, gen_rows_y[1], w72, gen_btn_h);

        let w_tap = (74.0 * s).max(44.0);
        let tap_cycle = (gen_right - w_tap, gen_rows_y[2], w_tap, gen_btn_h);
        let tap_last = (tap_cycle.0 - gap - w_tap, gen_rows_y[2], w_tap, gen_btn_h);
        let tap_ring = (tap_last.0 - gap - w_tap, gen_rows_y[2], w_tap, gen_btn_h);

        let w_pos = (68.0 * s).max(40.0);
        let w_sw = (66.0 * s).max(40.0);
        let smart_ctx_pos_cursor = (gen_right - w_pos, gen_rows_y[3], w_pos, gen_btn_h);
        let smart_ctx_pos_ball = (
            smart_ctx_pos_cursor.0 - gap - w_pos,
            gen_rows_y[3],
            w_pos,
            gen_btn_h,
        );
        let smart_ctx_toggle = (
            smart_ctx_pos_ball.0 - gap - w_sw,
            gen_rows_y[3],
            w_sw,
            gen_btn_h,
        );

        let w_step = (44.0 * s).max(26.0);
        let w_pct = (68.0 * s).max(40.0);
        let ctx_scale_in = (gen_right - w_step, gen_rows_y[4], w_step, gen_btn_h);
        let ctx_scale_reset = (ctx_scale_in.0 - gap - w_pct, gen_rows_y[4], w_pct, gen_btn_h);
        let ctx_scale_out = (
            ctx_scale_reset.0 - gap - w_step,
            gen_rows_y[4],
            w_step,
            gen_btn_h,
        );

        let w_vcap = (76.0 * s).max(46.0);
        let w_vkey = (86.0 * s).max(52.0);
        let w_vmode = (56.0 * s).max(34.0);
        let voice_capture_btn = (gen_right - w_vcap, gen_rows_y[5], w_vcap, gen_btn_h);
        let voice_preset_btn = (
            voice_capture_btn.0 - gap - w_vkey,
            gen_rows_y[5],
            w_vkey,
            gen_btn_h,
        );
        let voice_mode_tap_btn = (
            voice_preset_btn.0 - gap - w_vmode,
            gen_rows_y[5],
            w_vmode,
            gen_btn_h,
        );
        let voice_mode_hold_btn = (
            voice_mode_tap_btn.0 - gap - w_vmode,
            gen_rows_y[5],
            w_vmode,
            gen_btn_h,
        );

        let w158 = (158.0 * s).max(92.0);
        let agent_config_btn = (gen_right - w158, gen_rows_y[6], w158, gen_btn_h);

        let w92 = (92.0 * s).max(54.0);
        let quit_btn = (gen_right - w92, gen_rows_y[7], w92, gen_btn_h);
        let reset_pos_btn = (quit_btn.0 - gap - w92, gen_rows_y[7], w92, gen_btn_h);
        let hide_ball_btn = (reset_pos_btn.0 - gap - w92, gen_rows_y[7], w92, gen_btn_h);

        let gen_label_x = right_pane_x + (12.0 * s).max(6.0);
        let ew58 = (58.0 * s).max(34.0);
        let ew60 = (60.0 * s).max(36.0);
        let ew62 = (62.0 * s).max(37.0);
        let ew76 = (76.0 * s).max(45.0);
        let ew112 = (112.0 * s).max(66.0);

        let edge_bar_swipe_btn = (gen_right - ew76, gen_rows_y[0], ew76, gen_btn_h);
        let edge_bar_always_btn = (
            edge_bar_swipe_btn.0 - gap - ew76,
            gen_rows_y[0],
            ew76,
            gen_btn_h,
        );
        let edge_toggle_btn = (
            edge_bar_always_btn.0 - gap - ew76,
            gen_rows_y[0],
            ew76,
            gen_btn_h,
        );

        let edge_up_desktop_btn = (gen_right - ew62, gen_rows_y[1], ew62, gen_btn_h);
        let edge_up_expose_btn = (
            edge_up_desktop_btn.0 - gap - ew62,
            gen_rows_y[1],
            ew62,
            gen_btn_h,
        );
        let edge_up_mc_btn = (
            edge_up_expose_btn.0 - gap - ew62,
            gen_rows_y[1],
            ew62,
            gen_btn_h,
        );
        let edge_bottom_toggle_btn = (
            edge_up_mc_btn.0 - gap - ew58,
            gen_rows_y[1],
            ew58,
            gen_btn_h,
        );

        let edge_hold_desktop_btn = (gen_right - ew60, gen_rows_y[2], ew60, gen_btn_h);
        let edge_hold_panels_btn = (
            edge_hold_desktop_btn.0 - gap - ew60,
            gen_rows_y[2],
            ew60,
            gen_btn_h,
        );
        let edge_hold_ring_btn = (
            edge_hold_panels_btn.0 - gap - ew60,
            gen_rows_y[2],
            ew60,
            gen_btn_h,
        );
        let edge_hold_expose_btn = (
            edge_hold_ring_btn.0 - gap - ew60,
            gen_rows_y[2],
            ew60,
            gen_btn_h,
        );

        let edge_horiz_off_btn = (gen_right - ew76, gen_rows_y[3], ew76, gen_btn_h);
        let edge_horiz_app_btn = (
            edge_horiz_off_btn.0 - gap - ew76,
            gen_rows_y[3],
            ew76,
            gen_btn_h,
        );
        let edge_horiz_space_btn = (
            edge_horiz_app_btn.0 - gap - ew76,
            gen_rows_y[3],
            ew76,
            gen_btn_h,
        );

        let edge_side_br_btn = (gen_right - ew62, gen_rows_y[4], ew62, gen_btn_h);
        let edge_side_bb_btn = (
            edge_side_br_btn.0 - gap - ew62,
            gen_rows_y[4],
            ew62,
            gen_btn_h,
        );
        let edge_side_bf_btn = (
            edge_side_bb_btn.0 - gap - ew62,
            gen_rows_y[4],
            ew62,
            gen_btn_h,
        );
        let edge_side_toggle_btn = (
            edge_side_bf_btn.0 - gap - ew58,
            gen_rows_y[4],
            ew58,
            gen_btn_h,
        );

        let edge_scope_pri_btn = (gen_right - ew76, gen_rows_y[5], ew76, gen_btn_h);
        let edge_scope_ext_btn = (
            edge_scope_pri_btn.0 - gap - ew76,
            gen_rows_y[5],
            ew76,
            gen_btn_h,
        );
        let edge_scope_all_btn = (
            edge_scope_ext_btn.0 - gap - ew76,
            gen_rows_y[5],
            ew76,
            gen_btn_h,
        );

        let edge_input_touch_btn = (gen_right - ew112, gen_rows_y[6], ew112, gen_btn_h);
        let edge_input_all_btn = (
            edge_input_touch_btn.0 - gap_std - ew112,
            gen_rows_y[6],
            ew112,
            gen_btn_h,
        );

        let edge_fs_double_btn = (gen_right - ew112, gen_rows_y[7], ew112, gen_btn_h);
        let edge_fs_single_btn = (
            edge_fs_double_btn.0 - gap_std - ew112,
            gen_rows_y[7],
            ew112,
            gen_btn_h,
        );

        let min_ctrl_x = toggle_mouse
            .0
            .min(restore_on.0)
            .min(tap_ring.0)
            .min(smart_ctx_toggle.0)
            .min(ctx_scale_out.0)
            .min(voice_mode_hold_btn.0)
            .min(agent_config_btn.0)
            .min(hide_ball_btn.0)
            .min(edge_bottom_toggle_btn.0)
            .min(edge_hold_expose_btn.0);
        let gen_label_w = (min_ctrl_x - gen_label_x - (10.0 * s)).max(60.0);
        let gen_note_y = body_y + body_h - (12.0 * s).max(7.0);

        // 2A-2. 版本与自动更新页几何（Updates 视图）
        let upd_auto_row_y = body_y + (6.0 * s).max(3.5);
        let upd_auto_off = (gen_right - w72, upd_auto_row_y, w72, gen_btn_h);
        let upd_auto_on = (
            upd_auto_off.0 - gap_std - w72,
            upd_auto_row_y,
            w72,
            gen_btn_h,
        );
        let upd_card_y = upd_auto_row_y + (52.0 * s).max(32.0);
        let upd_card_h = (138.0 * s).max(88.0);
        let upd_status_card_rect = (right_pane_x, upd_card_y, right_pane_w, upd_card_h);
        let upd_pad = (12.0 * s).max(7.0);
        let upd_progress_rect = (
            right_pane_x + upd_pad,
            upd_card_y + (62.0 * s).max(38.0),
            (right_pane_w - upd_pad * 2.0).max(80.0),
            (11.0 * s).max(7.0),
        );
        let upd_btn_h = (32.0 * s).max(20.0);
        let upd_btn_y = upd_card_y + upd_card_h - upd_pad - upd_btn_h;
        let upd_check_w = (114.0 * s).max(68.0);
        let upd_page_w = (126.0 * s).max(74.0);
        let upd_check_btn = (right_pane_x + upd_pad, upd_btn_y, upd_check_w, upd_btn_h);
        let upd_open_page_btn = (
            right_edge - upd_pad - upd_page_w,
            upd_btn_y,
            upd_page_w,
            upd_btn_h,
        );
        let upd_prim_x = upd_check_btn.0 + upd_check_w + gap_std;
        let upd_prim_w = (upd_open_page_btn.0 - gap_std - upd_prim_x).max(72.0);
        let upd_primary_btn = (upd_prim_x, upd_btn_y, upd_prim_w, upd_btn_h);

        let upd_notes_y = upd_card_y + upd_card_h + (10.0 * s).max(6.0);
        let upd_notes_h = (body_y + body_h - upd_notes_y).max(96.0);
        let upd_notes_card_rect = (right_pane_x, upd_notes_y, right_pane_w, upd_notes_h);
        let upd_nstep_w = (24.0 * s).max(15.0);
        let upd_nstep_h = (21.0 * s).max(14.0);
        let upd_nhdr_y = upd_notes_y + (7.0 * s).max(4.0);
        let upd_notes_scroll_next = (
            right_edge - upd_pad - upd_nstep_w,
            upd_nhdr_y,
            upd_nstep_w,
            upd_nstep_h,
        );
        let upd_notes_scroll_prev = (
            upd_notes_scroll_next.0 - (3.0 * s).max(2.0) - upd_nstep_w,
            upd_nhdr_y,
            upd_nstep_w,
            upd_nstep_h,
        );

        // 2B. 场景详情页（BuiltinScene / AppScene）
        let is_app_scene = matches!(view.nav, SettingsNavTarget::AppScene(_));
        let scene_hdr_h = if is_app_scene {
            (72.0 * s).max(46.0)
        } else {
            (56.0 * s).max(36.0)
        };
        let scene_header_rect = (right_pane_x, body_y, right_pane_w, scene_hdr_h);

        let hdr_pad = (8.0 * s).max(4.5);
        let (
            scene_enable_btn,
            scene_reset_or_del_btn,
            app_name_field,
            app_name_paste,
            app_match_field,
            app_match_paste,
            app_bind_front_btn,
        ) = if is_app_scene {
            let r1_y = body_y + (6.0 * s).max(3.5);
            let r1_h = (27.0 * s).max(17.0);
            let paste_w = (32.0 * s).max(20.0);
            let bind_w = (76.0 * s).max(46.0);
            let name_w = (124.0 * s).max(72.0);

            let name_f = (right_pane_x + hdr_pad, r1_y, name_w, r1_h);
            let name_p = (name_f.0 + name_w + (3.0 * s), r1_y, paste_w, r1_h);
            let bind_b = (right_edge - hdr_pad - bind_w, r1_y, bind_w, r1_h);
            let match_p = (bind_b.0 - (5.0 * s) - paste_w, r1_y, paste_w, r1_h);
            let match_x = name_p.0 + paste_w + (6.0 * s);
            let match_w = (match_p.0 - (3.0 * s) - match_x).max(60.0);
            let match_f = (match_x, r1_y, match_w, r1_h);

            let r2_y = r1_y + r1_h + (6.0 * s).max(3.5);
            let r2_h = (25.0 * s).max(16.0);
            let act_w = (82.0 * s).max(48.0);
            let del_b = (right_edge - hdr_pad - act_w, r2_y, act_w, r2_h);
            let en_b = (del_b.0 - gap - act_w, r2_y, act_w, r2_h);
            (en_b, del_b, name_f, name_p, match_f, match_p, bind_b)
        } else {
            let bh = (32.0 * s).max(20.0);
            let by = body_y + (scene_hdr_h - bh) * 0.5;
            let bw = (84.0 * s).max(50.0);
            let rst_b = (right_edge - hdr_pad - bw, by, bw, bh);
            let en_b = (rst_b.0 - gap - bw, by, bw, bh);
            let zero = (0.0, 0.0, 0.0, 0.0);
            (en_b, rst_b, zero, zero, zero, zero, zero)
        };

        let cols_y = body_y + scene_hdr_h + (8.0 * s).max(4.5);
        let cols_h = (body_y + body_h - cols_y).max(140.0);
        let col_gap = (8.0 * s).max(4.5);
        let active_col_w = ((right_pane_w - col_gap) * 0.475).round().max(95.0);
        let active_col_rect = (right_pane_x, cols_y, active_col_w, cols_h);
        let detail_col_x = right_pane_x + active_col_w + col_gap;
        let detail_col_w = (right_edge - detail_col_x).max(100.0);
        let detail_col_rect = (detail_col_x, cols_y, detail_col_w, cols_h);

        // 中栏：已启用轮盘扇区列表
        let ac_pad = (6.0 * s).max(3.5);
        let ac_ix = right_pane_x + ac_pad;
        let ac_iw = (active_col_w - ac_pad * 2.0).max(70.0);
        let ac_hdr_y = cols_y + (6.0 * s).max(3.5);
        let step_bw = (24.0 * s).max(15.0);
        let step_bh = (21.0 * s).max(14.0);
        let active_scroll_next = (ac_ix + ac_iw - step_bw, ac_hdr_y, step_bw, step_bh);
        let active_scroll_prev = (
            active_scroll_next.0 - (3.0 * s).max(2.0) - step_bw,
            ac_hdr_y,
            step_bw,
            step_bh,
        );

        let add_custom_h = (32.0 * s).max(20.0);
        let add_custom_item_btn = (
            ac_ix,
            cols_y + cols_h - ac_pad - add_custom_h,
            ac_iw,
            add_custom_h,
        );

        let ac_list_top = ac_hdr_y + step_bh + (6.0 * s).max(3.5);
        let ac_list_bot = add_custom_item_btn.1 - (6.0 * s).max(3.5);
        let ac_row_gap = (3.5 * s).max(2.0);
        let ac_row_h = ((ac_list_bot
            - ac_list_top
            - ac_row_gap * (SETTINGS_ACTIVE_VISIBLE_ROWS as f64 - 1.0))
            / SETTINGS_ACTIVE_VISIBLE_ROWS as f64)
            .max(18.0);

        let active_items = settings_active_items_for_nav(cfg, view.nav);
        let mut active_slots = Vec::with_capacity(SETTINGS_ACTIVE_VISIBLE_ROWS);
        let mini_w = (22.0 * s).max(14.0);
        let mini_gap = (2.5 * s).max(1.5);
        for r in 0..SETTINGS_ACTIVE_VISIBLE_ROWS {
            let idx = view.active_scroll + r;
            if idx >= active_items.len() {
                break;
            }
            let ry = ac_list_top + (r as f64) * (ac_row_h + ac_row_gap);
            let mini_h = (ac_row_h - (10.0 * s).max(4.0)).max(13.0);
            let mini_y = ry + (ac_row_h - mini_h) * 0.5;
            let rm_x = ac_ix + ac_iw - (5.0 * s).max(3.0) - mini_w;
            let dn_x = rm_x - mini_gap - mini_w;
            let up_x = dn_x - mini_gap - mini_w;
            active_slots.push(SettingsActiveSectorSlot {
                item_idx: idx,
                row_rect: (ac_ix, ry, ac_iw, ac_row_h),
                up_rect: (up_x, mini_y, mini_w, mini_h),
                down_rect: (dn_x, mini_y, mini_w, mini_h),
                remove_rect: (rm_x, mini_y, mini_w, mini_h),
            });
        }

        // 右栏：动作库 / 扇区编辑器
        let dc_pad = (6.0 * s).max(3.5);
        let dc_ix = detail_col_x + dc_pad;
        let dc_iw = (detail_col_w - dc_pad * 2.0).max(80.0);
        let tab_y = cols_y + dc_pad;
        let tab_h = (28.0 * s).max(18.0);
        let tab_w = ((dc_iw - gap) * 0.5).max(36.0);
        let tab_library_btn = (dc_ix, tab_y, tab_w, tab_h);
        let tab_editor_btn = (dc_ix + tab_w + gap, tab_y, dc_iw - tab_w - gap, tab_h);

        let lib_sub_y = tab_y + tab_h + (5.0 * s).max(3.0);
        let lib_scroll_next = (dc_ix + dc_iw - step_bw, lib_sub_y, step_bw, step_bh);
        let lib_scroll_prev = (
            lib_scroll_next.0 - (3.0 * s).max(2.0) - step_bw,
            lib_sub_y,
            step_bw,
            step_bh,
        );

        let lib_list_top = lib_sub_y + step_bh + (5.0 * s).max(3.0);
        let lib_list_bot = cols_y + cols_h - dc_pad;
        let lib_gap = (3.5 * s).max(2.0);
        let lib_row_h = ((lib_list_bot
            - lib_list_top
            - lib_gap * (SETTINGS_LIB_VISIBLE_ROWS as f64 - 1.0))
            / SETTINGS_LIB_VISIBLE_ROWS as f64)
            .max(18.0);

        let lib_items = settings_library_for_nav(view.nav);
        let mut lib_rows = Vec::with_capacity(SETTINGS_LIB_VISIBLE_ROWS);
        for r in 0..SETTINGS_LIB_VISIBLE_ROWS {
            let c_idx = view.lib_scroll + r;
            if c_idx >= lib_items.len() {
                break;
            }
            let ry = lib_list_top + (r as f64) * (lib_row_h + lib_gap);
            lib_rows.push((c_idx, (dc_ix, ry, dc_iw, lib_row_h)));
        }

        // 右栏编辑器字段与按钮
        let ed_top = tab_y + tab_h + (8.0 * s).max(4.5);
        let ed_paste_w = (46.0 * s).max(28.0);
        let ed_field_h = (30.0 * s).max(18.0);
        let ed_field_w = (dc_iw - ed_paste_w - (4.0 * s)).max(50.0);

        let f1_y = ed_top + (15.0 * s).max(9.0);
        let item_label_field = (dc_ix, f1_y, ed_field_w, ed_field_h);
        let item_label_paste = (
            dc_ix + ed_field_w + (4.0 * s),
            f1_y,
            ed_paste_w,
            ed_field_h,
        );

        let f2_y = f1_y + ed_field_h + (20.0 * s).max(12.0);
        let item_action_field = (dc_ix, f2_y, ed_field_w, ed_field_h);
        let item_action_paste = (
            dc_ix + ed_field_w + (4.0 * s),
            f2_y,
            ed_paste_w,
            ed_field_h,
        );

        let tpl_top = f2_y + ed_field_h + (19.0 * s).max(11.0);
        let tpl_gap = (4.0 * s).max(2.2);
        let tpl_w = ((dc_iw - tpl_gap * 3.0) / 4.0).max(18.0);
        let tpl_h = (25.0 * s).max(15.0);
        let mut template_btns = [(0.0, 0.0, 0.0, 0.0); 8];
        for (i, slot) in template_btns.iter_mut().enumerate() {
            let col = (i % 4) as f64;
            let row = (i / 4) as f64;
            *slot = (
                dc_ix + col * (tpl_w + tpl_gap),
                tpl_top + row * (tpl_h + tpl_gap),
                tpl_w,
                tpl_h,
            );
        }

        let sty_top = tpl_top + tpl_h * 2.0 + tpl_gap + (19.0 * s).max(11.0);
        let sty_w = ((dc_iw - tpl_gap * 2.0) / 3.0).max(24.0);
        let sty_h = (25.0 * s).max(15.0);
        let mut style_btns = [(0.0, 0.0, 0.0, 0.0); 6];
        for (i, slot) in style_btns.iter_mut().enumerate() {
            let col = (i % 3) as f64;
            let row = (i / 3) as f64;
            *slot = (
                dc_ix + col * (sty_w + tpl_gap),
                sty_top + row * (sty_h + tpl_gap),
                sty_w,
                sty_h,
            );
        }

        let ed_bot_h = (31.0 * s).max(19.0);
        let ed_bot_y = cols_y + cols_h - dc_pad - ed_bot_h;
        let clr_w = (82.0 * s).max(48.0);
        let fin_w = (dc_iw - clr_w - gap).max(50.0);
        let editor_finish_btn = (dc_ix, ed_bot_y, fin_w, ed_bot_h);
        let editor_clear_btn = (dc_ix + fin_w + gap, ed_bot_y, clr_w, ed_bot_h);
        let editor_delete_btn = (dc_ix, ed_bot_y, dc_iw, ed_bot_h);

        Self {
            scale: s,
            width,
            height,
            header_h,
            close_btn,
            sidebar_rect,
            nav_general_btn,
            nav_edge_btn,
            nav_updates_btn,
            nav_section_y,
            nav_scroll_prev,
            nav_scroll_next,
            nav_scene_rows,
            add_app_scene_btn,
            right_pane_x,
            right_pane_w,
            detail_col_x,
            toggle_mouse,
            toggle_nine_grid,
            toggle_kb,
            toggle_agent,
            retile_btn,
            restore_on,
            restore_off,
            tap_ring,
            tap_last,
            tap_cycle,
            smart_ctx_toggle,
            smart_ctx_pos_ball,
            smart_ctx_pos_cursor,
            ctx_scale_out,
            ctx_scale_reset,
            ctx_scale_in,
            voice_mode_hold_btn,
            voice_mode_tap_btn,
            voice_preset_btn,
            voice_capture_btn,
            agent_config_btn,
            hide_ball_btn,
            reset_pos_btn,
            quit_btn,
            gen_label_x,
            gen_label_w,
            gen_rows_y,
            gen_note_y,
            edge_toggle_btn,
            edge_bar_always_btn,
            edge_bar_swipe_btn,
            edge_bottom_toggle_btn,
            edge_up_mc_btn,
            edge_up_expose_btn,
            edge_up_desktop_btn,
            edge_hold_expose_btn,
            edge_hold_ring_btn,
            edge_hold_panels_btn,
            edge_hold_desktop_btn,
            edge_horiz_space_btn,
            edge_horiz_app_btn,
            edge_horiz_off_btn,
            edge_side_toggle_btn,
            edge_side_bf_btn,
            edge_side_bb_btn,
            edge_side_br_btn,
            edge_scope_all_btn,
            edge_scope_ext_btn,
            edge_scope_pri_btn,
            edge_input_all_btn,
            edge_input_touch_btn,
            edge_fs_single_btn,
            edge_fs_double_btn,
            upd_auto_row_y,
            upd_auto_on,
            upd_auto_off,
            upd_status_card_rect,
            upd_progress_rect,
            upd_check_btn,
            upd_primary_btn,
            upd_open_page_btn,
            upd_notes_card_rect,
            upd_notes_scroll_prev,
            upd_notes_scroll_next,
            scene_header_rect,
            scene_enable_btn,
            scene_reset_or_del_btn,
            app_name_field,
            app_name_paste,
            app_match_field,
            app_match_paste,
            app_bind_front_btn,
            active_col_rect,
            active_scroll_prev,
            active_scroll_next,
            active_slots,
            add_custom_item_btn,
            detail_col_rect,
            tab_library_btn,
            tab_editor_btn,
            lib_scroll_prev,
            lib_scroll_next,
            lib_rows,
            item_label_field,
            item_label_paste,
            item_action_field,
            item_action_paste,
            template_btns,
            style_btns,
            editor_finish_btn,
            editor_clear_btn,
            editor_delete_btn,
        }
    }

    pub fn hit_test(
        &self,
        lx: f64,
        ly: f64,
        view: &SettingsCenterViewState,
        has_active_item: bool,
        update_status: &UpdateStatus,
    ) -> SettingsHit {
        if point_in_rect(lx, ly, self.close_btn) {
            return SettingsHit::CloseBtn;
        }
        // 1. 左侧导航栏命中
        if point_in_rect(lx, ly, self.nav_general_btn) {
            return SettingsHit::SelectNav(SettingsNavTarget::General);
        }
        if point_in_rect(lx, ly, self.nav_edge_btn) {
            return SettingsHit::SelectNav(SettingsNavTarget::EdgeGestures);
        }
        if point_in_rect(lx, ly, self.nav_updates_btn) {
            return SettingsHit::SelectNav(SettingsNavTarget::Updates);
        }
        if point_in_rect(lx, ly, self.nav_scroll_prev) {
            return SettingsHit::NavScrollPrev;
        }
        if point_in_rect(lx, ly, self.nav_scroll_next) {
            return SettingsHit::NavScrollNext;
        }
        for &(target, rect) in &self.nav_scene_rows {
            if point_in_rect(lx, ly, rect) {
                return SettingsHit::SelectNav(target);
            }
        }
        if point_in_rect(lx, ly, self.add_app_scene_btn) {
            return SettingsHit::AddAppScene;
        }

        // 2. 右侧主内容区命中
        match view.nav {
            SettingsNavTarget::General => {
                if point_in_rect(lx, ly, self.toggle_mouse) {
                    return SettingsHit::ToggleMousePanel;
                }
                if point_in_rect(lx, ly, self.toggle_nine_grid) {
                    return SettingsHit::ToggleNineGridPanel;
                }
                if point_in_rect(lx, ly, self.toggle_kb) {
                    return SettingsHit::ToggleKeyboardPanel;
                }
                if point_in_rect(lx, ly, self.toggle_agent) {
                    return SettingsHit::ToggleAgentPanel;
                }
                if point_in_rect(lx, ly, self.retile_btn) {
                    return SettingsHit::RetileLayout;
                }
                if point_in_rect(lx, ly, self.restore_on) {
                    return SettingsHit::RestoreOn;
                }
                if point_in_rect(lx, ly, self.restore_off) {
                    return SettingsHit::RestoreOff;
                }
                if point_in_rect(lx, ly, self.tap_ring) {
                    return SettingsHit::TapRing;
                }
                if point_in_rect(lx, ly, self.tap_last) {
                    return SettingsHit::TapLast;
                }
                if point_in_rect(lx, ly, self.tap_cycle) {
                    return SettingsHit::TapCycle;
                }
                if point_in_rect(lx, ly, self.smart_ctx_toggle) {
                    return SettingsHit::ToggleSmartContext;
                }
                if point_in_rect(lx, ly, self.smart_ctx_pos_ball) {
                    return SettingsHit::SmartContextPosBall;
                }
                if point_in_rect(lx, ly, self.smart_ctx_pos_cursor) {
                    return SettingsHit::SmartContextPosCursor;
                }
                if point_in_rect(lx, ly, self.ctx_scale_out) {
                    return SettingsHit::ContextScaleOut;
                }
                if point_in_rect(lx, ly, self.ctx_scale_reset) {
                    return SettingsHit::ContextScaleReset;
                }
                if point_in_rect(lx, ly, self.ctx_scale_in) {
                    return SettingsHit::ContextScaleIn;
                }
                if point_in_rect(lx, ly, self.voice_mode_hold_btn) {
                    return SettingsHit::VoiceModeHold;
                }
                if point_in_rect(lx, ly, self.voice_mode_tap_btn) {
                    return SettingsHit::VoiceModeTap;
                }
                if point_in_rect(lx, ly, self.voice_preset_btn) {
                    return SettingsHit::VoiceCyclePreset;
                }
                if point_in_rect(lx, ly, self.voice_capture_btn) {
                    return SettingsHit::VoiceToggleCapture;
                }
                if point_in_rect(lx, ly, self.agent_config_btn) {
                    return SettingsHit::OpenAgentConfig;
                }
                if point_in_rect(lx, ly, self.hide_ball_btn) {
                    return SettingsHit::ToggleHideBall;
                }
                if point_in_rect(lx, ly, self.reset_pos_btn) {
                    return SettingsHit::ResetAllPositions;
                }
                if point_in_rect(lx, ly, self.quit_btn) {
                    return SettingsHit::QuitApp;
                }
            }
            SettingsNavTarget::EdgeGestures => {
                if point_in_rect(lx, ly, self.edge_toggle_btn) {
                    return SettingsHit::EdgeToggleEnabled;
                }
                if point_in_rect(lx, ly, self.edge_bar_always_btn) {
                    return SettingsHit::EdgeShowBarAlways;
                }
                if point_in_rect(lx, ly, self.edge_bar_swipe_btn) {
                    return SettingsHit::EdgeShowBarSwipeOnly;
                }
                if point_in_rect(lx, ly, self.edge_bottom_toggle_btn) {
                    return SettingsHit::EdgeToggleBottom;
                }
                if point_in_rect(lx, ly, self.edge_up_mc_btn) {
                    return SettingsHit::EdgeUpMissionControl;
                }
                if point_in_rect(lx, ly, self.edge_up_expose_btn) {
                    return SettingsHit::EdgeUpAppExpose;
                }
                if point_in_rect(lx, ly, self.edge_up_desktop_btn) {
                    return SettingsHit::EdgeUpShowDesktop;
                }
                if point_in_rect(lx, ly, self.edge_hold_expose_btn) {
                    return SettingsHit::EdgeHoldAppExpose;
                }
                if point_in_rect(lx, ly, self.edge_hold_ring_btn) {
                    return SettingsHit::EdgeHoldQuickRing;
                }
                if point_in_rect(lx, ly, self.edge_hold_panels_btn) {
                    return SettingsHit::EdgeHoldTogglePanels;
                }
                if point_in_rect(lx, ly, self.edge_hold_desktop_btn) {
                    return SettingsHit::EdgeHoldShowDesktop;
                }
                if point_in_rect(lx, ly, self.edge_horiz_space_btn) {
                    return SettingsHit::EdgeHorizSpace;
                }
                if point_in_rect(lx, ly, self.edge_horiz_app_btn) {
                    return SettingsHit::EdgeHorizApp;
                }
                if point_in_rect(lx, ly, self.edge_horiz_off_btn) {
                    return SettingsHit::EdgeHorizOff;
                }
                if point_in_rect(lx, ly, self.edge_side_toggle_btn) {
                    return SettingsHit::EdgeToggleSide;
                }
                if point_in_rect(lx, ly, self.edge_side_bf_btn) {
                    return SettingsHit::EdgeSideBackForward;
                }
                if point_in_rect(lx, ly, self.edge_side_bb_btn) {
                    return SettingsHit::EdgeSideBothBack;
                }
                if point_in_rect(lx, ly, self.edge_side_br_btn) {
                    return SettingsHit::EdgeSideBackRing;
                }
                if point_in_rect(lx, ly, self.edge_scope_all_btn) {
                    return SettingsHit::EdgeScopeAll;
                }
                if point_in_rect(lx, ly, self.edge_scope_ext_btn) {
                    return SettingsHit::EdgeScopeExternal;
                }
                if point_in_rect(lx, ly, self.edge_scope_pri_btn) {
                    return SettingsHit::EdgeScopePrimary;
                }
                if point_in_rect(lx, ly, self.edge_input_all_btn) {
                    return SettingsHit::EdgeInputAll;
                }
                if point_in_rect(lx, ly, self.edge_input_touch_btn) {
                    return SettingsHit::EdgeInputTouchOnly;
                }
                if point_in_rect(lx, ly, self.edge_fs_single_btn) {
                    return SettingsHit::EdgeFsSingle;
                }
                if point_in_rect(lx, ly, self.edge_fs_double_btn) {
                    return SettingsHit::EdgeFsDouble;
                }
            }
            SettingsNavTarget::Updates => {
                if point_in_rect(lx, ly, self.upd_auto_on) {
                    return SettingsHit::AutoUpdateOn;
                }
                if point_in_rect(lx, ly, self.upd_auto_off) {
                    return SettingsHit::AutoUpdateOff;
                }
                if point_in_rect(lx, ly, self.upd_check_btn) {
                    return SettingsHit::CheckUpdatesNow;
                }
                if point_in_rect(lx, ly, self.upd_open_page_btn) {
                    return SettingsHit::OpenReleasePage;
                }
                if point_in_rect(lx, ly, self.upd_primary_btn) {
                    if update_status.state == UpdateState::Downloading {
                        return SettingsHit::CancelUpdateDownload;
                    } else if update_status.has_newer_version() {
                        return if update_status.can_auto_install {
                            SettingsHit::StartOrRetryUpdate
                        } else {
                            SettingsHit::OpenReleasePage
                        };
                    }
                }
                if point_in_rect(lx, ly, self.upd_notes_scroll_prev) {
                    return SettingsHit::NotesScrollPrev;
                }
                if point_in_rect(lx, ly, self.upd_notes_scroll_next) {
                    return SettingsHit::NotesScrollNext;
                }
            }
            SettingsNavTarget::BuiltinScene(_) | SettingsNavTarget::AppScene(_) => {
                let is_app = matches!(view.nav, SettingsNavTarget::AppScene(_));
                if point_in_rect(lx, ly, self.scene_enable_btn) {
                    return SettingsHit::ToggleSceneEnabled;
                }
                if point_in_rect(lx, ly, self.scene_reset_or_del_btn) {
                    return if is_app {
                        SettingsHit::DeleteAppScene
                    } else {
                        SettingsHit::ResetCurrentScene
                    };
                }
                if is_app {
                    if point_in_rect(lx, ly, self.app_name_field) {
                        return SettingsHit::EditField(SettingsEditField::AppSceneName);
                    }
                    if point_in_rect(lx, ly, self.app_name_paste) {
                        return SettingsHit::PasteField(SettingsEditField::AppSceneName);
                    }
                    if point_in_rect(lx, ly, self.app_match_field) {
                        return SettingsHit::EditField(SettingsEditField::AppSceneMatch);
                    }
                    if point_in_rect(lx, ly, self.app_match_paste) {
                        return SettingsHit::PasteField(SettingsEditField::AppSceneMatch);
                    }
                    if point_in_rect(lx, ly, self.app_bind_front_btn) {
                        return SettingsHit::BindFrontmostApp;
                    }
                }

                // 中栏：已启用轮盘扇区
                if point_in_rect(lx, ly, self.active_scroll_prev) {
                    return SettingsHit::ActiveScrollPrev;
                }
                if point_in_rect(lx, ly, self.active_scroll_next) {
                    return SettingsHit::ActiveScrollNext;
                }
                for slot in &self.active_slots {
                    if point_in_rect(lx, ly, slot.up_rect) {
                        return SettingsHit::MoveActivePrev(slot.item_idx);
                    }
                    if point_in_rect(lx, ly, slot.down_rect) {
                        return SettingsHit::MoveActiveNext(slot.item_idx);
                    }
                    if point_in_rect(lx, ly, slot.remove_rect) {
                        return SettingsHit::RemoveActiveItem(slot.item_idx);
                    }
                    if point_in_rect(lx, ly, slot.row_rect) {
                        return SettingsHit::SelectActiveItem(slot.item_idx);
                    }
                }
                if point_in_rect(lx, ly, self.add_custom_item_btn) {
                    return SettingsHit::AddCustomItem;
                }

                // 右栏：动作库 / 扇区编辑器
                if point_in_rect(lx, ly, self.tab_library_btn) {
                    return SettingsHit::SwitchRightTab(SettingsRightTab::Library);
                }
                if point_in_rect(lx, ly, self.tab_editor_btn) {
                    return SettingsHit::SwitchRightTab(SettingsRightTab::Editor);
                }

                match view.right_tab {
                    SettingsRightTab::Library => {
                        if point_in_rect(lx, ly, self.lib_scroll_prev) {
                            return SettingsHit::LibScrollPrev;
                        }
                        if point_in_rect(lx, ly, self.lib_scroll_next) {
                            return SettingsHit::LibScrollNext;
                        }
                        for &(c_idx, rect) in &self.lib_rows {
                            if point_in_rect(lx, ly, rect) {
                                return SettingsHit::AddLibraryCandidate(c_idx);
                            }
                        }
                    }
                    SettingsRightTab::Editor => {
                        if has_active_item {
                            if point_in_rect(lx, ly, self.item_label_field) {
                                return SettingsHit::EditField(SettingsEditField::ItemLabel);
                            }
                            if point_in_rect(lx, ly, self.item_label_paste) {
                                return SettingsHit::PasteField(SettingsEditField::ItemLabel);
                            }
                            if point_in_rect(lx, ly, self.item_action_field) {
                                return SettingsHit::EditField(SettingsEditField::ItemAction);
                            }
                            if point_in_rect(lx, ly, self.item_action_paste) {
                                return SettingsHit::PasteField(SettingsEditField::ItemAction);
                            }
                            for (i, &r) in self.template_btns.iter().enumerate() {
                                if point_in_rect(lx, ly, r) {
                                    return SettingsHit::ApplyActionTemplate(i);
                                }
                            }
                            for (i, &r) in self.style_btns.iter().enumerate() {
                                if point_in_rect(lx, ly, r) {
                                    return SettingsHit::SetItemStyle(i);
                                }
                            }
                            if view.editing.is_some() {
                                if point_in_rect(lx, ly, self.editor_finish_btn) {
                                    return SettingsHit::FinishFieldEdit;
                                }
                                if point_in_rect(lx, ly, self.editor_clear_btn) {
                                    return SettingsHit::ClearEditingField;
                                }
                            } else if point_in_rect(lx, ly, self.editor_delete_btn) {
                                return SettingsHit::RemoveActiveItem(view.selected_item_idx);
                            }
                        }
                    }
                }
            }
        }

        if ly <= self.header_h {
            return SettingsHit::HeaderDrag;
        }
        SettingsHit::Background
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_settings_input_box(
    pixmap: &mut Pixmap,
    out_scale: f32,
    hs: f32,
    rect: (f64, f64, f64, f64),
    value: &str,
    placeholder: &str,
    editing: bool,
    palette: &ResolvedPalette,
    font: &FontRenderer,
) {
    let (x, y, w, h) = scale_rect(rect, out_scale);
    let r = 6.0 * hs * out_scale;
    let fill = if editing {
        palette.accent.with_alpha(38)
    } else {
        palette.fg.with_alpha(16)
    };
    let border = if editing {
        palette.accent.with_alpha(245)
    } else {
        palette.fg.with_alpha(72)
    };
    fill_rounded_rect(pixmap, x, y, w, h, r, fill);
    stroke_rounded_rect(
        pixmap,
        x,
        y,
        w,
        h,
        r,
        if editing { 1.7 } else { 1.05 } * out_scale,
        border,
    );
    let disp = if editing {
        format!("{}|", value)
    } else if value.trim().is_empty() {
        placeholder.to_string()
    } else {
        value.to_string()
    };
    let col = if editing {
        palette.accent
    } else if value.trim().is_empty() {
        palette.fg.with_alpha(115)
    } else {
        palette.fg.with_alpha(245)
    };
    font.draw_text_fitted(
        &mut pixmap.as_mut(),
        &disp,
        x + w * 0.5,
        y + h * 0.52,
        10.4 * hs * out_scale,
        (w - 10.0 * hs * out_scale).max(20.0),
        col,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_danger_chip(
    pixmap: &mut Pixmap,
    out_scale: f32,
    hs: f32,
    rect: (f64, f64, f64, f64),
    label: &str,
    font_px: f32,
    palette: &ResolvedPalette,
    font: &FontRenderer,
) {
    let (bx, by, bw, bh) = scale_rect(rect, out_scale);
    let pad_px = 1.2 * out_scale;
    let rx = bx + pad_px;
    let ry = by + pad_px;
    let rw = (bw - pad_px * 2.0).max(8.0);
    let rh = (bh - pad_px * 2.0).max(8.0);
    let (fill, border, bw_px, fg, _) =
        resolve_agent_card_colors(AgentCardStyle::Danger, false, out_scale, palette);
    fill_rounded_rect(pixmap, rx, ry, rw, rh, 6.0 * hs * out_scale, fill);
    stroke_rounded_rect(pixmap, rx, ry, rw, rh, 6.0 * hs * out_scale, bw_px, border);
    font.draw_text_fitted(
        &mut pixmap.as_mut(),
        label,
        rx + rw * 0.5,
        ry + rh * 0.52,
        font_px,
        (rw - 6.0 * out_scale).max(12.0),
        fg,
    );
}

/// 渲染统一可扩展设置中心
#[allow(clippy::too_many_arguments)]
pub fn draw_settings(
    pixmap: &mut Pixmap,
    out_scale: f32,
    layout: &SettingsUiLayout,
    view: &SettingsCenterViewState,
    smart_cfg: &SmartContextConfig,
    mouse_open: bool,
    keyboard_open: bool,
    agent_open: bool,
    restore_last_mode: bool,
    auto_check_updates: bool,
    update_status: &UpdateStatus,
    ball_tap_mode: &str,
    front_app_hint: Option<&str>,
    saved_flash: bool,
    palette: &ResolvedPalette,
    font: &FontRenderer,
) {
    pixmap.fill(Color::TRANSPARENT);
    let w = (layout.width as f32) * out_scale;
    let h = (layout.height as f32) * out_scale;
    let s = layout.scale as f32;
    let hs = s.clamp(0.68, 1.26);
    let green = RgbaColor::new(52, 211, 153, 255);

    // 外框底板
    let card_r = 16.0 * s.clamp(0.78, 1.20) * out_scale;
    fill_rounded_rect(
        pixmap,
        1.0 * out_scale,
        1.0 * out_scale,
        w - 2.0 * out_scale,
        h - 2.0 * out_scale,
        card_r,
        palette.bg,
    );
    stroke_rounded_rect(
        pixmap,
        1.5 * out_scale,
        1.5 * out_scale,
        w - 3.0 * out_scale,
        h - 3.0 * out_scale,
        card_r,
        1.8 * out_scale,
        palette.accent.with_alpha(155),
    );

    // 顶部拖拽标题栏
    let header_h = (layout.header_h as f32) * out_scale;
    fill_rounded_rect(
        pixmap,
        14.0 * hs * out_scale,
        header_h * 0.5 - 2.0 * out_scale,
        24.0 * hs * out_scale,
        4.0 * out_scale,
        2.0 * out_scale,
        palette.fg.with_alpha(110),
    );
    let header_title = if saved_flash {
        "GestureGear 设置中心  ·  ✓ 已实时保存"
    } else if view.editing.is_some() {
        "GestureGear 设置中心  ·  正在通过软键盘输入（按 Enter 完成）"
    } else {
        "GestureGear 设置中心"
    };
    font.draw_text_fitted(
        &mut pixmap.as_mut(),
        header_title,
        w * 0.5,
        header_h * 0.52,
        12.8 * hs * out_scale,
        (w - 120.0 * hs * out_scale).max(60.0),
        if saved_flash {
            green
        } else if view.editing.is_some() {
            palette.accent
        } else {
            palette.fg.with_alpha(238)
        },
    );
    draw_header_chip(
        pixmap,
        out_scale,
        hs * out_scale,
        layout.close_btn,
        "×",
        16.0 * hs * out_scale,
        false,
        palette,
        font,
    );

    // ==================== 1. 左侧分类与可滚动场景导航栏 ====================
    {
        let (sx, sy, sw, sh) = scale_rect(layout.sidebar_rect, out_scale);
        let sr = 11.0 * hs * out_scale;
        fill_rounded_rect(pixmap, sx, sy, sw, sh, sr, palette.fg.with_alpha(11));
        stroke_rounded_rect(
            pixmap,
            sx,
            sy,
            sw,
            sh,
            sr,
            1.0 * out_scale,
            palette.fg.with_alpha(40),
        );

        draw_header_chip(
            pixmap,
            out_scale,
            hs * out_scale,
            layout.nav_general_btn,
            "⚙  通用与面板设置",
            10.6 * hs * out_scale,
            view.nav == SettingsNavTarget::General,
            palette,
            font,
        );

        let edge_nav_lbl = if view.edge_cfg.enabled {
            "⇄  手机边缘手势"
        } else {
            "⇄  手机边缘手势 (关)"
        };
        draw_header_chip(
            pixmap,
            out_scale,
            hs * out_scale,
            layout.nav_edge_btn,
            edge_nav_lbl,
            10.5 * hs * out_scale,
            view.nav == SettingsNavTarget::EdgeGestures,
            palette,
            font,
        );

        let upd_nav_label = match update_status.state {
            UpdateState::Available if !update_status.latest_version.is_empty() => {
                format!("↑  版本更新 (新 v{})", update_status.latest_version)
            }
            UpdateState::Downloading => {
                format!("↑  正在下载更新 ({}%)", update_status.progress_percent)
            }
            UpdateState::Verifying | UpdateState::Installing => "↑  正在安装更新…".to_string(),
            _ => format!("↑  版本更新 (v{})", update_status.current_version),
        };
        if view.nav != SettingsNavTarget::Updates && update_status.state == UpdateState::Available {
            let (ux, uy, uw, uh) = scale_rect(layout.nav_updates_btn, out_scale);
            let pad_px = 1.2 * out_scale;
            fill_rounded_rect(
                pixmap,
                ux + pad_px,
                uy + pad_px,
                (uw - pad_px * 2.0).max(8.0),
                (uh - pad_px * 2.0).max(8.0),
                6.0 * hs * out_scale,
                green.with_alpha(38),
            );
            stroke_rounded_rect(
                pixmap,
                ux + pad_px,
                uy + pad_px,
                (uw - pad_px * 2.0).max(8.0),
                (uh - pad_px * 2.0).max(8.0),
                6.0 * hs * out_scale,
                1.6 * out_scale,
                green.with_alpha(230),
            );
            font.draw_text_fitted(
                &mut pixmap.as_mut(),
                &upd_nav_label,
                ux + uw * 0.5,
                uy + uh * 0.52,
                10.4 * hs * out_scale,
                (uw - 8.0 * out_scale).max(20.0),
                green,
            );
        } else {
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.nav_updates_btn,
                &upd_nav_label,
                10.4 * hs * out_scale,
                view.nav == SettingsNavTarget::Updates,
                palette,
                font,
            );
        }

        let total_scenes = ALL_CONTEXT_SCENES.len() + smart_cfg.app_scenes.len();
        let sec_txt = format!("感应场景 ({})", total_scenes);
        let sec_x = (layout.nav_general_btn.0 + 4.0 * layout.scale) as f32 * out_scale;
        let sec_w =
            (layout.nav_scroll_prev.0 - layout.nav_general_btn.0 - 6.0 * layout.scale).max(30.0)
                as f32
                * out_scale;
        let sec_cy =
            (layout.nav_section_y + layout.nav_scroll_prev.3 * 0.5) as f32 * out_scale;
        font.draw_text_fitted(
            &mut pixmap.as_mut(),
            &sec_txt,
            sec_x + sec_w * 0.5,
            sec_cy,
            9.6 * hs * out_scale,
            sec_w,
            palette.fg.with_alpha(145),
        );
        if total_scenes > SETTINGS_NAV_VISIBLE_ROWS {
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.nav_scroll_prev,
                "▲",
                9.2 * hs * out_scale,
                false,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.nav_scroll_next,
                "▼",
                9.2 * hs * out_scale,
                false,
                palette,
                font,
            );
        }

        for &(target, rect) in &layout.nav_scene_rows {
            let selected = view.nav == target;
            let (title_str, is_on, count) = match target {
                SettingsNavTarget::BuiltinScene(idx) => {
                    let sc = ALL_CONTEXT_SCENES[idx];
                    let on = smart_cfg.enabled && is_builtin_scene_enabled(smart_cfg, sc);
                    let cnt = resolved_builtin_scene_items(smart_cfg, sc).len();
                    (sc.tab_label().to_string(), on, cnt)
                }
                SettingsNavTarget::AppScene(idx) => {
                    if let Some(app) = smart_cfg.app_scenes.get(idx) {
                        let name = if app.name.trim().is_empty() {
                            "未命名应用"
                        } else {
                            app.name.as_str()
                        };
                        let icon = app.icon.chars().next().unwrap_or('✦');
                        (
                            format!("{} {}", icon, name),
                            smart_cfg.enabled && app.enabled,
                            app.items.len(),
                        )
                    } else {
                        ("✦ 应用".to_string(), false, 0)
                    }
                }
                SettingsNavTarget::General
                | SettingsNavTarget::EdgeGestures
                | SettingsNavTarget::Updates => continue,
            };

            let (rx, ry, rw, rh) = scale_rect(rect, out_scale);
            let rr = 7.0 * hs * out_scale;
            let fill = if selected {
                palette.accent.with_alpha(232)
            } else {
                palette.fg.with_alpha(14)
            };
            let border = if selected {
                palette.accent
            } else {
                palette.fg.with_alpha(44)
            };
            fill_rounded_rect(pixmap, rx, ry, rw, rh, rr, fill);
            stroke_rounded_rect(
                pixmap,
                rx,
                ry,
                rw,
                rh,
                rr,
                if selected { 1.5 } else { 0.95 } * out_scale,
                border,
            );

            let badge_w = 34.0 * hs * out_scale;
            let name_w = (rw - badge_w - 10.0 * hs * out_scale).max(24.0);
            let name_col = if selected {
                palette.bg.with_alpha(255)
            } else if is_on {
                palette.fg.with_alpha(242)
            } else {
                palette.fg.with_alpha(132)
            };
            font.draw_text_fitted(
                &mut pixmap.as_mut(),
                &title_str,
                rx + 6.0 * hs * out_scale + name_w * 0.5,
                ry + rh * 0.52,
                10.4 * hs * out_scale,
                name_w,
                name_col,
            );

            let status_txt = if is_on {
                format!("{}", count)
            } else {
                "关".to_string()
            };
            let status_col = if selected {
                palette.bg.with_alpha(235)
            } else if is_on {
                green
            } else {
                palette.fg.with_alpha(110)
            };
            font.draw_text_fitted(
                &mut pixmap.as_mut(),
                &status_txt,
                rx + rw - badge_w * 0.52,
                ry + rh * 0.52,
                9.6 * hs * out_scale,
                badge_w - 4.0 * out_scale,
                status_col,
            );
        }

        let add_lbl = match front_app_hint.filter(|s| !s.trim().is_empty()) {
            Some(app) => format!("+ 新增应用 ({})", app),
            None => "+ 按 App 新增场景".to_string(),
        };
        draw_header_chip(
            pixmap,
            out_scale,
            hs * out_scale,
            layout.add_app_scene_btn,
            &add_lbl,
            10.2 * hs * out_scale,
            true,
            palette,
            font,
        );
    }

    // ==================== 2. 右侧主内容区 ====================
    match view.nav {
        SettingsNavTarget::General => {
            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.gen_rows_y[0],
                "同屏平铺面板",
                "点选可同时展开多面板，点「重排」自动无重叠平铺",
                font,
                palette,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.toggle_mouse,
                "触控板",
                10.4 * hs * out_scale,
                mouse_open,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.toggle_nine_grid,
                "九宫格",
                10.4 * hs * out_scale,
                view.nine_grid_open,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.toggle_kb,
                "87键",
                10.6 * hs * out_scale,
                keyboard_open,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.toggle_agent,
                "Agent",
                10.6 * hs * out_scale,
                agent_open,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.retile_btn,
                "重排",
                10.6 * hs * out_scale,
                false,
                palette,
                font,
            );

            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.gen_rows_y[1],
                "启动恢复上次布局",
                "重启后自动恢复上次展开的面板组合与位置",
                font,
                palette,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.restore_on,
                "开启",
                10.8 * hs * out_scale,
                restore_last_mode,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.restore_off,
                "关闭",
                10.8 * hs * out_scale,
                !restore_last_mode,
                palette,
                font,
            );

            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.gen_rows_y[2],
                "单击悬浮球",
                "快捷圆环(双击秒开面板)，或单击直接开关/循环面板",
                font,
                palette,
            );
            let tap_cycle_active = ball_tap_mode.eq_ignore_ascii_case("cycle");
            let tap_last_active = ball_tap_mode.eq_ignore_ascii_case("last");
            let tap_ring_active = !tap_cycle_active && !tap_last_active;
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.tap_ring,
                "快捷圆环",
                10.4 * hs * out_scale,
                tap_ring_active,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.tap_last,
                "开关面板",
                10.4 * hs * out_scale,
                tap_last_active,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.tap_cycle,
                "循环布局",
                10.4 * hs * out_scale,
                tap_cycle_active,
                palette,
                font,
            );

            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.gen_rows_y[3],
                "智能情境感应",
                "自动感应文件/文本/输入框/窗口标题栏与专属应用",
                font,
                palette,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.smart_ctx_toggle,
                if smart_cfg.enabled { "已开启" } else { "已关闭" },
                10.4 * hs * out_scale,
                smart_cfg.enabled,
                palette,
                font,
            );
            let pos_cursor = smart_cfg.position_mode.eq_ignore_ascii_case("cursor");
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.smart_ctx_pos_ball,
                "贴浮球",
                10.4 * hs * out_scale,
                smart_cfg.enabled && !pos_cursor,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.smart_ctx_pos_cursor,
                "随点击",
                10.4 * hs * out_scale,
                smart_cfg.enabled && pos_cursor,
                palette,
                font,
            );

            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.gen_rows_y[4],
                "智能感应环尺寸",
                "调整感应环状轮盘整体缩放倍率 (75% ~ 150%)",
                font,
                palette,
            );
            let pct_lbl = format!("{}%", (smart_cfg.scale * 100.0).round() as i32);
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.ctx_scale_out,
                "−",
                13.0 * hs * out_scale,
                false,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.ctx_scale_reset,
                &pct_lbl,
                10.6 * hs * out_scale,
                (smart_cfg.scale - 1.0).abs() < 0.02,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.ctx_scale_in,
                "+",
                13.0 * hs * out_scale,
                false,
                palette,
                font,
            );

            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.gen_rows_y[5],
                "语音按键与触发方式",
                "支持按住说/按一下说，点「键」轮换预设或点「录制按键」捕获",
                font,
                palette,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.voice_mode_hold_btn,
                "按住说",
                10.2 * hs * out_scale,
                !view.voice_mode_tap,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.voice_mode_tap_btn,
                "按一下",
                10.2 * hs * out_scale,
                view.voice_mode_tap,
                palette,
                font,
            );
            let preset_lbl = format!("键: {}", view.voice_key_short);
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.voice_preset_btn,
                &preset_lbl,
                10.0 * hs * out_scale,
                false,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.voice_capture_btn,
                if view.capturing_voice_key {
                    "🔴 请按键…"
                } else {
                    "录制按键"
                },
                10.0 * hs * out_scale,
                view.capturing_voice_key,
                palette,
                font,
            );

            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.gen_rows_y[6],
                "Agent 键盘卡片",
                "自定义 AI Agent 分区、卡片、预设与语音键高级编辑",
                font,
                palette,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.agent_config_btn,
                "打开 Agent 卡片配置…",
                10.6 * hs * out_scale,
                true,
                palette,
                font,
            );

            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.gen_rows_y[7],
                "隐藏浮球、位置重置与退出",
                "顶栏菜单也可随时开启/恢复悬浮球，或复位坐标与退出",
                font,
                palette,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.hide_ball_btn,
                if view.ball_hidden {
                    "显示悬浮球"
                } else {
                    "隐藏悬浮球"
                },
                10.2 * hs * out_scale,
                view.ball_hidden,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.reset_pos_btn,
                "重置位置",
                10.2 * hs * out_scale,
                false,
                palette,
                font,
            );
            draw_danger_chip(
                pixmap,
                out_scale,
                hs,
                layout.quit_btn,
                "退出程序",
                10.6 * hs * out_scale,
                palette,
                font,
            );

            let note_cx = (layout.right_pane_x + layout.right_pane_w * 0.5) as f32 * out_scale;
            font.draw_text_fitted(
                &mut pixmap.as_mut(),
                "← 点击左侧任意场景（或底部「+ 按 App 新增场景」）即可自定义环状扇区与快捷键命令",
                note_cx,
                (layout.gen_note_y as f32) * out_scale,
                9.8 * hs * out_scale,
                (layout.right_pane_w as f32 - 20.0 * s) * out_scale,
                palette.accent.with_alpha(215),
            );
        }

        SettingsNavTarget::EdgeGestures => {
            let ec = &view.edge_cfg;
            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.gen_rows_y[0],
                "手机边缘手势总开关",
                "底部小白条与左右边缘侧滑（短按无损穿透，不挡程序坞点击）",
                font,
                palette,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.edge_toggle_btn,
                if ec.enabled { "✓ 已开启" } else { "已关闭" },
                10.4 * hs * out_scale,
                ec.enabled,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.edge_bar_always_btn,
                "常显小白条",
                10.0 * hs * out_scale,
                ec.enabled && ec.show_home_bar,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.edge_bar_swipe_btn,
                "滑时才显",
                10.0 * hs * out_scale,
                ec.enabled && !ec.show_home_bar,
                palette,
                font,
            );

            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.gen_rows_y[1],
                "底部快滑上拉 (松手)",
                "从屏幕底边居中区域向上滑动后直接松手触发",
                font,
                palette,
            );
            let up_act = ec.swipe_up_action.trim().to_ascii_lowercase();
            let up_expose = up_act == "app_expose";
            let up_desktop = up_act == "show_desktop";
            let up_mc = !up_expose && !up_desktop;
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.edge_bottom_toggle_btn,
                if ec.bottom_enabled { "启用" } else { "停用" },
                10.0 * hs * out_scale,
                ec.enabled && ec.bottom_enabled,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.edge_up_mc_btn,
                "调度中心",
                10.0 * hs * out_scale,
                ec.enabled && ec.bottom_enabled && up_mc,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.edge_up_expose_btn,
                "应用多窗",
                10.0 * hs * out_scale,
                ec.enabled && ec.bottom_enabled && up_expose,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.edge_up_desktop_btn,
                "显示桌面",
                10.0 * hs * out_scale,
                ec.enabled && ec.bottom_enabled && up_desktop,
                palette,
                font,
            );

            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.gen_rows_y[2],
                "底部上拉悬停 (0.23s)",
                "上滑后手指停住即可触发（隐藏悬浮球时推荐设为快捷圆环）",
                font,
                palette,
            );
            let hold_act = ec.swipe_up_hold_action.trim().to_ascii_lowercase();
            let hold_ring = hold_act == "quick_ring";
            let hold_panels = hold_act == "toggle_panels";
            let hold_desktop = hold_act == "show_desktop";
            let hold_expose = !hold_ring && !hold_panels && !hold_desktop;
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.edge_hold_expose_btn,
                "应用多窗",
                10.0 * hs * out_scale,
                ec.enabled && ec.bottom_enabled && hold_expose,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.edge_hold_ring_btn,
                "快捷圆环",
                10.0 * hs * out_scale,
                ec.enabled && ec.bottom_enabled && hold_ring,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.edge_hold_panels_btn,
                "开关面板",
                10.0 * hs * out_scale,
                ec.enabled && ec.bottom_enabled && hold_panels,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.edge_hold_desktop_btn,
                "显示桌面",
                10.0 * hs * out_scale,
                ec.enabled && ec.bottom_enabled && hold_desktop,
                palette,
                font,
            );

            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.gen_rows_y[3],
                "底部小白条左右横滑",
                "仿手机底栏横滑快速切换左右全屏空间或切回上一个应用",
                font,
                palette,
            );
            let hz_act = ec.bottom_horiz_action.trim().to_ascii_lowercase();
            let hz_app = hz_act == "switch_app";
            let hz_off = hz_act == "none" || hz_act == "off";
            let hz_space = !hz_app && !hz_off;
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.edge_horiz_space_btn,
                "切换桌面",
                10.2 * hs * out_scale,
                ec.enabled && ec.bottom_enabled && hz_space,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.edge_horiz_app_btn,
                "切换应用",
                10.2 * hs * out_scale,
                ec.enabled && ec.bottom_enabled && hz_app,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.edge_horiz_off_btn,
                "关闭横滑",
                10.2 * hs * out_scale,
                ec.enabled && ec.bottom_enabled && hz_off,
                palette,
                font,
            );

            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.gen_rows_y[4],
                "左右边缘水滴侧滑",
                "屏幕左右中段向内拉出弹性箭头（浏览器/Finder/IDE 返回）",
                font,
                palette,
            );
            let sm = ec.side_mode.trim().to_ascii_lowercase();
            let sm_bb = sm == "both_back";
            let sm_br = sm == "back_ring";
            let sm_bf = !sm_bb && !sm_br;
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.edge_side_toggle_btn,
                if ec.side_enabled { "启用" } else { "停用" },
                10.0 * hs * out_scale,
                ec.enabled && ec.side_enabled,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.edge_side_bf_btn,
                "左退右进",
                10.0 * hs * out_scale,
                ec.enabled && ec.side_enabled && sm_bf,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.edge_side_bb_btn,
                "双边返回",
                10.0 * hs * out_scale,
                ec.enabled && ec.side_enabled && sm_bb,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.edge_side_br_btn,
                "右滑圆环",
                10.0 * hs * out_scale,
                ec.enabled && ec.side_enabled && sm_br,
                palette,
                font,
            );

            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.gen_rows_y[5],
                "生效显示器范围",
                "接便携触控副屏或 Sidecar 时可选仅在外接副屏响应",
                font,
                palette,
            );
            let sc_str = ec.display_scope.trim().to_ascii_lowercase();
            let sc_ext = sc_str == "external";
            let sc_pri = sc_str == "primary";
            let sc_all = !sc_ext && !sc_pri;
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.edge_scope_all_btn,
                "全部屏幕",
                10.2 * hs * out_scale,
                ec.enabled && sc_all,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.edge_scope_ext_btn,
                "仅外接屏",
                10.2 * hs * out_scale,
                ec.enabled && sc_ext,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.edge_scope_pri_btn,
                "仅主屏幕",
                10.2 * hs * out_scale,
                ec.enabled && sc_pri,
                palette,
                font,
            );

            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.gen_rows_y[6],
                "输入设备识别过滤",
                "默认触屏与鼠标拖拽均可体验；纯触屏办公可锁仅触屏与笔",
                font,
                palette,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.edge_input_all_btn,
                "全部指针 (触屏+鼠标)",
                10.0 * hs * out_scale,
                ec.enabled && !ec.touch_only,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.edge_input_touch_btn,
                "仅触屏与手写笔",
                10.0 * hs * out_scale,
                ec.enabled && ec.touch_only,
                palette,
                font,
            );

            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.gen_rows_y[7],
                "全屏应用防误触",
                "开启二次确认后，全屏游戏/视频下首次上拉仅先唤醒小白条",
                font,
                palette,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.edge_fs_single_btn,
                "单次上拉直达",
                10.2 * hs * out_scale,
                ec.enabled && !ec.fullscreen_double_swipe,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.edge_fs_double_btn,
                "全屏需滑两次",
                10.2 * hs * out_scale,
                ec.enabled && ec.fullscreen_double_swipe,
                palette,
                font,
            );

            let note_cx = (layout.right_pane_x + layout.right_pane_w * 0.5) as f32 * out_scale;
            font.draw_text_fitted(
                &mut pixmap.as_mut(),
                "提示：滑动未松手前退回屏幕边缘即可随时取消触发；隐藏悬浮球时边缘手势依然全程可用",
                note_cx,
                (layout.gen_note_y as f32) * out_scale,
                9.8 * hs * out_scale,
                (layout.right_pane_w as f32 - 20.0 * s) * out_scale,
                palette.accent.with_alpha(215),
            );
        }

        SettingsNavTarget::Updates => {
            draw_updates_pane(
                pixmap,
                out_scale,
                hs,
                layout,
                view,
                auto_check_updates,
                update_status,
                palette,
                font,
            );
        }

        SettingsNavTarget::BuiltinScene(b_idx) => {
            let scene = ALL_CONTEXT_SCENES[b_idx.min(ALL_CONTEXT_SCENES.len() - 1)];
            let scene_on = is_builtin_scene_enabled(smart_cfg, scene);
            let (hx, hy, hw, hh) = scale_rect(layout.scene_header_rect, out_scale);
            let hr = 10.0 * hs * out_scale;
            fill_rounded_rect(pixmap, hx, hy, hw, hh, hr, palette.fg.with_alpha(12));
            stroke_rounded_rect(
                pixmap,
                hx,
                hy,
                hw,
                hh,
                hr,
                1.05 * out_scale,
                palette.accent.with_alpha(90),
            );

            let txt_w = ((layout.scene_enable_btn.0 - layout.scene_header_rect.0 - 18.0 * layout.scale)
                .max(60.0) as f32)
                * out_scale;
            let txt_cx = hx + 10.0 * hs * out_scale + txt_w * 0.5;
            font.draw_text_fitted(
                &mut pixmap.as_mut(),
                scene.tab_label(),
                txt_cx,
                hy + hh * 0.35,
                12.4 * hs * out_scale,
                txt_w,
                palette.fg.with_alpha(248),
            );
            font.draw_text_fitted(
                &mut pixmap.as_mut(),
                scene.subtitle(),
                txt_cx,
                hy + hh * 0.72,
                9.6 * hs * out_scale,
                txt_w,
                palette.fg.with_alpha(160),
            );

            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.scene_enable_btn,
                if scene_on { "✓ 已启用" } else { "已停用" },
                10.4 * hs * out_scale,
                scene_on,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.scene_reset_or_del_btn,
                "恢复默认",
                10.4 * hs * out_scale,
                false,
                palette,
                font,
            );

            draw_scene_columns(pixmap, out_scale, hs, layout, view, smart_cfg, palette, font);
        }

        SettingsNavTarget::AppScene(a_idx) => {
            let (hx, hy, hw, hh) = scale_rect(layout.scene_header_rect, out_scale);
            let hr = 10.0 * hs * out_scale;
            fill_rounded_rect(pixmap, hx, hy, hw, hh, hr, palette.fg.with_alpha(12));
            stroke_rounded_rect(
                pixmap,
                hx,
                hy,
                hw,
                hh,
                hr,
                1.05 * out_scale,
                palette.accent.with_alpha(95),
            );

            let app_cfg = smart_cfg.app_scenes.get(a_idx);
            let raw_name = app_cfg.map(|a| a.name.as_str()).unwrap_or("");
            let raw_match = app_cfg.map(|a| a.app_match.as_str()).unwrap_or("");
            let app_on = app_cfg.map(|a| a.enabled).unwrap_or(false);

            let (editing_name, name_val) = match &view.editing {
                Some((SettingsEditField::AppSceneName, buf)) => (true, buf.as_str()),
                _ => (false, raw_name),
            };
            let (editing_match, match_val) = match &view.editing {
                Some((SettingsEditField::AppSceneMatch, buf)) => (true, buf.as_str()),
                _ => (false, raw_match),
            };

            draw_settings_input_box(
                pixmap,
                out_scale,
                hs,
                layout.app_name_field,
                name_val,
                "场景名称 (如 Safari)",
                editing_name,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.app_name_paste,
                "粘",
                9.6 * hs * out_scale,
                false,
                palette,
                font,
            );
            draw_settings_input_box(
                pixmap,
                out_scale,
                hs,
                layout.app_match_field,
                match_val,
                "Bundle ID 或应用名 (如 safari)",
                editing_match,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.app_match_paste,
                "粘",
                9.6 * hs * out_scale,
                false,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.app_bind_front_btn,
                "拾取前台",
                9.8 * hs * out_scale,
                false,
                palette,
                font,
            );

            let hint_w = ((layout.scene_enable_btn.0 - layout.scene_header_rect.0 - 16.0 * layout.scale)
                .max(60.0) as f32)
                * out_scale;
            let hint_cx = hx + 8.0 * hs * out_scale + hint_w * 0.5;
            let hint_cy =
                (layout.scene_enable_btn.1 + layout.scene_enable_btn.3 * 0.52) as f32 * out_scale;
            let hint_str = match front_app_hint.filter(|s| !s.trim().is_empty()) {
                Some(f) => format!("当前底层应用: {}（点「拾取前台」一键填入匹配规则）", f),
                None => "匹配 Bundle ID 或应用名子串（支持英文逗号分隔多个应用）".to_string(),
            };
            font.draw_text_fitted(
                &mut pixmap.as_mut(),
                &hint_str,
                hint_cx,
                hint_cy,
                9.2 * hs * out_scale,
                hint_w,
                palette.fg.with_alpha(150),
            );

            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.scene_enable_btn,
                if app_on { "✓ 已启用" } else { "已停用" },
                10.0 * hs * out_scale,
                app_on,
                palette,
                font,
            );
            draw_danger_chip(
                pixmap,
                out_scale,
                hs,
                layout.scene_reset_or_del_btn,
                "删除场景",
                10.0 * hs * out_scale,
                palette,
                font,
            );

            draw_scene_columns(pixmap, out_scale, hs, layout, view, smart_cfg, palette, font);
        }
    }
}

fn format_byte_size(bytes: u64) -> String {
    if bytes == 0 {
        return "未知大小".into();
    }
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= MIB {
        format!("{:.1} MB", b / MIB)
    } else if b >= KIB {
        format!("{:.0} KB", b / KIB)
    } else {
        format!("{} B", bytes)
    }
}

fn wrap_release_notes_lines(
    font: &FontRenderer,
    raw_notes: &str,
    px_size: f32,
    max_width_px: f32,
) -> Vec<String> {
    let mut lines = Vec::new();
    let trimmed = raw_notes.trim();
    if trimmed.is_empty() {
        return lines;
    }

    for raw_line in trimmed.lines() {
        let mut cleaned = raw_line.trim().replace("**", "").replace('`', "");
        while let Some(rest) = cleaned.strip_prefix('#') {
            cleaned = rest.trim_start().to_string();
        }
        if let Some(rest) = cleaned
            .strip_prefix("- ")
            .or_else(|| cleaned.strip_prefix("* "))
        {
            cleaned = format!("• {}", rest.trim());
        }
        if cleaned.is_empty() {
            if !lines.last().map(|l: &String| l.is_empty()).unwrap_or(true) {
                lines.push(String::new());
            }
            continue;
        }

        let mut cur = String::new();
        for ch in cleaned.chars() {
            let mut probe = cur.clone();
            probe.push(ch);
            if !cur.is_empty() && max_width_px > 24.0 && font.measure_text_width(&probe, px_size) > max_width_px {
                lines.push(cur);
                cur = ch.to_string();
            } else {
                cur.push(ch);
            }
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
    }
    lines
}

#[allow(clippy::too_many_arguments)]
fn draw_success_chip(
    pixmap: &mut Pixmap,
    out_scale: f32,
    hs: f32,
    rect: (f64, f64, f64, f64),
    label: &str,
    font_px: f32,
    palette: &ResolvedPalette,
    font: &FontRenderer,
) {
    let (bx, by, bw, bh) = scale_rect(rect, out_scale);
    let pad_px = 1.2 * out_scale;
    let rx = bx + pad_px;
    let ry = by + pad_px;
    let rw = (bw - pad_px * 2.0).max(8.0);
    let rh = (bh - pad_px * 2.0).max(8.0);
    let (fill, border, bw_px, fg, _) =
        resolve_agent_card_colors(AgentCardStyle::Success, true, out_scale, palette);
    fill_rounded_rect(pixmap, rx, ry, rw, rh, 6.0 * hs * out_scale, fill);
    stroke_rounded_rect(pixmap, rx, ry, rw, rh, 6.0 * hs * out_scale, bw_px, border);
    font.draw_text_fitted(
        &mut pixmap.as_mut(),
        label,
        rx + rw * 0.5,
        ry + rh * 0.52,
        font_px,
        (rw - 8.0 * out_scale).max(12.0),
        fg,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_updates_pane(
    pixmap: &mut Pixmap,
    out_scale: f32,
    hs: f32,
    layout: &SettingsUiLayout,
    view: &SettingsCenterViewState,
    auto_check_updates: bool,
    status: &UpdateStatus,
    palette: &ResolvedPalette,
    font: &FontRenderer,
) {
    let green = RgbaColor::new(52, 211, 153, 255);
    let red = RgbaColor::new(248, 113, 113, 255);
    let amber = RgbaColor::new(251, 191, 36, 255);

    // 1. 顶部自动检查更新开关行
    draw_settings_row(
        pixmap,
        out_scale,
        layout,
        layout.upd_auto_row_y,
        "自动检查版本更新",
        "启动 8 秒后及后台每 6 小时静默检查 GitHub Releases 最新版",
        font,
        palette,
    );
    draw_header_chip(
        pixmap,
        out_scale,
        hs * out_scale,
        layout.upd_auto_on,
        "开启",
        10.8 * hs * out_scale,
        auto_check_updates,
        palette,
        font,
    );
    draw_header_chip(
        pixmap,
        out_scale,
        hs * out_scale,
        layout.upd_auto_off,
        "关闭",
        10.8 * hs * out_scale,
        !auto_check_updates,
        palette,
        font,
    );

    // 2. 版本状态、进度条与一键安装卡片
    let (cx, cy, cw, ch) = scale_rect(layout.upd_status_card_rect, out_scale);
    let cr = 11.0 * hs * out_scale;
    let card_border = match status.state {
        UpdateState::Available | UpdateState::Verifying | UpdateState::Installing => {
            green.with_alpha(190)
        }
        UpdateState::Downloading => palette.accent.with_alpha(205),
        UpdateState::Error => red.with_alpha(190),
        _ => palette.accent.with_alpha(95),
    };
    fill_rounded_rect(pixmap, cx, cy, cw, ch, cr, palette.fg.with_alpha(12));
    stroke_rounded_rect(pixmap, cx, cy, cw, ch, cr, 1.25 * out_scale, card_border);

    let pad_x = 13.0 * hs * out_scale;
    let inner_left = cx + pad_x;
    let inner_w = (cw - pad_x * 2.0).max(60.0);

    let ver_headline = if status.has_newer_version() {
        let pkg_info = if !status.asset_name.is_empty() {
            format!("  ·  {} ({})", status.asset_name, format_byte_size(status.asset_size))
        } else {
            String::new()
        };
        format!(
            "当前版本 v{}   →   最新版本 v{}{}",
            status.current_version, status.latest_version, pkg_info
        )
    } else {
        let pub_part = if !status.published_at.is_empty() {
            let date_only = status
                .published_at
                .split('T')
                .next()
                .unwrap_or(&status.published_at);
            format!("  ·  最近发布 {}", date_only)
        } else {
            String::new()
        };
        format!(
            "当前版本: v{}  ({} / {}){}",
            status.current_version,
            std::env::consts::OS,
            std::env::consts::ARCH,
            pub_part
        )
    };
    font.draw_left_text_fitted(
        &mut pixmap.as_mut(),
        &ver_headline,
        inner_left,
        cy + 20.0 * hs * out_scale,
        11.6 * hs * out_scale,
        inner_w,
        palette.fg.with_alpha(248),
    );

    let (state_text, state_col) = match status.state {
        UpdateState::Idle => (
            "尚未检查更新，点击下方「立即检查更新」获取最新版本状态".to_string(),
            palette.fg.with_alpha(158),
        ),
        UpdateState::Checking => (
            "正在连接 GitHub Releases 检查最新版本…".to_string(),
            palette.accent,
        ),
        UpdateState::UpToDate => (
            format!("✓ 当前已是最新版本 (v{})", status.current_version),
            green,
        ),
        UpdateState::Available => {
            if status.can_auto_install {
                (
                    format!(
                        "★ 发现新版本 v{}，支持 SHA-256 与代码签名校验后一键无缝覆盖重启",
                        status.latest_version
                    ),
                    green,
                )
            } else if status.asset_name.is_empty() {
                (
                    format!(
                        "★ 发现新版本 v{}（未匹配到当前架构安装包，请前往发布页下载）",
                        status.latest_version
                    ),
                    amber,
                )
            } else {
                (
                    format!("★ 发现新版本 v{}（{}）", status.latest_version, status.install_mode_hint),
                    amber,
                )
            }
        }
        UpdateState::Downloading => {
            let dl_str = format_byte_size(status.downloaded_bytes);
            let tot_str = if status.total_bytes > 0 {
                format_byte_size(status.total_bytes)
            } else {
                "未知".into()
            };
            (
                format!(
                    "↓ 正在下载更新包 {}%  ({} / {})",
                    status.progress_percent, dl_str, tot_str
                ),
                palette.accent,
            )
        }
        UpdateState::Verifying => (
            "✓ 下载完成，正在校验 SHA-256 摘要与代码签名完整性…".to_string(),
            green,
        ),
        UpdateState::Installing => (
            "✓ 校验通过，正在挂载解包并无缝覆盖重启 GestureGear…".to_string(),
            green,
        ),
        UpdateState::Error => (
            format!("! {}", status.last_error),
            red,
        ),
    };
    font.draw_left_text_fitted(
        &mut pixmap.as_mut(),
        &state_text,
        inner_left,
        cy + 42.0 * hs * out_scale,
        10.2 * hs * out_scale,
        inner_w,
        state_col,
    );

    if matches!(
        status.state,
        UpdateState::Downloading | UpdateState::Verifying | UpdateState::Installing
    ) {
        let (px, py, pw, ph) = scale_rect(layout.upd_progress_rect, out_scale);
        let pr = ph * 0.5;
        fill_rounded_rect(pixmap, px, py, pw, ph, pr, palette.fg.with_alpha(26));
        let pct = if matches!(status.state, UpdateState::Verifying | UpdateState::Installing) {
            1.0
        } else {
            (status.progress_percent as f32 / 100.0).clamp(0.03, 1.0)
        };
        let fill_w = (pw * pct).max(ph);
        let bar_col = if matches!(status.state, UpdateState::Verifying | UpdateState::Installing) {
            green
        } else {
            palette.accent
        };
        fill_rounded_rect(pixmap, px, py, fill_w, ph, pr, bar_col);
    } else if !status.install_mode_hint.is_empty() {
        font.draw_left_text_fitted(
            &mut pixmap.as_mut(),
            &format!("更新方式: {}", status.install_mode_hint),
            inner_left,
            cy + 64.0 * hs * out_scale,
            9.2 * hs * out_scale,
            inner_w,
            palette.fg.with_alpha(132),
        );
    }

    let check_busy = matches!(
        status.state,
        UpdateState::Checking
            | UpdateState::Downloading
            | UpdateState::Verifying
            | UpdateState::Installing
    );
    draw_header_chip(
        pixmap,
        out_scale,
        hs * out_scale,
        layout.upd_check_btn,
        if status.state == UpdateState::Checking {
            "正在检查…"
        } else {
            "立即检查更新"
        },
        10.2 * hs * out_scale,
        !check_busy && status.state == UpdateState::Idle,
        palette,
        font,
    );

    if status.state == UpdateState::Downloading {
        draw_danger_chip(
            pixmap,
            out_scale,
            hs,
            layout.upd_primary_btn,
            "取消下载",
            10.4 * hs * out_scale,
            palette,
            font,
        );
    } else if matches!(status.state, UpdateState::Verifying | UpdateState::Installing) {
        draw_success_chip(
            pixmap,
            out_scale,
            hs,
            layout.upd_primary_btn,
            "正在自动安装并重启…",
            10.4 * hs * out_scale,
            palette,
            font,
        );
    } else if status.has_newer_version() {
        if status.can_auto_install {
            let lbl = if status.state == UpdateState::Error {
                format!("重试下载并更新 v{}", status.latest_version)
            } else {
                format!("一键下载并更新重启 (v{})", status.latest_version)
            };
            draw_success_chip(
                pixmap,
                out_scale,
                hs,
                layout.upd_primary_btn,
                &lbl,
                10.4 * hs * out_scale,
                palette,
                font,
            );
        } else {
            let lbl = format!("手动下载 v{} 安装包 ↗", status.latest_version);
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.upd_primary_btn,
                &lbl,
                10.2 * hs * out_scale,
                true,
                palette,
                font,
            );
        }
    }

    draw_header_chip(
        pixmap,
        out_scale,
        hs * out_scale,
        layout.upd_open_page_btn,
        "GitHub 发布页 ↗",
        10.2 * hs * out_scale,
        false,
        palette,
        font,
    );

    // 3. 更新日志（Release Notes）可滚动预览卡片
    let (nx, ny, nw, nh) = scale_rect(layout.upd_notes_card_rect, out_scale);
    fill_rounded_rect(pixmap, nx, ny, nw, nh, cr, palette.fg.with_alpha(10));
    stroke_rounded_rect(
        pixmap,
        nx,
        ny,
        nw,
        nh,
        cr,
        1.0 * out_scale,
        palette.fg.with_alpha(38),
    );

    let notes_title = if !status.latest_version.is_empty() {
        format!("v{} 版本更新说明", status.latest_version)
    } else {
        "版本更新说明 (Release Notes)".to_string()
    };
    let nhdr_cy =
        (layout.upd_notes_scroll_prev.1 + layout.upd_notes_scroll_prev.3 * 0.52) as f32 * out_scale;
    let ntitle_max_w = ((layout.upd_notes_scroll_prev.0 - layout.upd_notes_card_rect.0 - 18.0)
        .max(60.0) as f32)
        * out_scale;
    font.draw_left_text_fitted(
        &mut pixmap.as_mut(),
        &notes_title,
        nx + pad_x,
        nhdr_cy,
        10.6 * hs * out_scale,
        ntitle_max_w,
        palette.fg.with_alpha(228),
    );

    let line_px = 9.8 * hs * out_scale;
    let content_w = (nw - pad_x * 2.0).max(60.0);
    let wrapped = wrap_release_notes_lines(font, &status.release_notes, line_px, content_w);

    if wrapped.len() > SETTINGS_NOTES_VISIBLE_ROWS {
        draw_header_chip(
            pixmap,
            out_scale,
            hs * out_scale,
            layout.upd_notes_scroll_prev,
            "▲",
            9.2 * hs * out_scale,
            false,
            palette,
            font,
        );
        draw_header_chip(
            pixmap,
            out_scale,
            hs * out_scale,
            layout.upd_notes_scroll_next,
            "▼",
            9.2 * hs * out_scale,
            false,
            palette,
            font,
        );
    }

    if wrapped.is_empty() {
        let placeholder = if status.state == UpdateState::Checking {
            "正在拉取版本更新日志…"
        } else {
            "点击上方「立即检查更新」可拉取最新版本的 Release Notes 详情"
        };
        font.draw_text_fitted(
            &mut pixmap.as_mut(),
            placeholder,
            nx + nw * 0.5,
            ny + nh * 0.56,
            10.0 * hs * out_scale,
            content_w,
            palette.fg.with_alpha(122),
        );
    } else {
        let max_scroll = wrapped.len().saturating_sub(SETTINGS_NOTES_VISIBLE_ROWS);
        let start = view.notes_scroll.min(max_scroll);
        let top_y = (layout.upd_notes_scroll_prev.1 + layout.upd_notes_scroll_prev.3) as f32
            * out_scale
            + 13.0 * hs * out_scale;
        let avail_h = (ny + nh - 8.0 * hs * out_scale - top_y).max(32.0);
        let step_y = (avail_h / SETTINGS_NOTES_VISIBLE_ROWS as f32).max(12.0 * hs * out_scale);

        for (i, line) in wrapped
            .iter()
            .skip(start)
            .take(SETTINGS_NOTES_VISIBLE_ROWS)
            .enumerate()
        {
            if line.is_empty() {
                continue;
            }
            let ly = top_y + (i as f32) * step_y;
            let col = if line.starts_with("• ") {
                palette.fg.with_alpha(228)
            } else {
                palette.accent.with_alpha(232)
            };
            font.draw_left_text_fitted(
                &mut pixmap.as_mut(),
                line,
                nx + pad_x,
                ly,
                line_px,
                content_w,
                col,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_scene_columns(
    pixmap: &mut Pixmap,
    out_scale: f32,
    hs: f32,
    layout: &SettingsUiLayout,
    view: &SettingsCenterViewState,
    smart_cfg: &SmartContextConfig,
    palette: &ResolvedPalette,
    font: &FontRenderer,
) {
    let green = RgbaColor::new(52, 211, 153, 255);
    let red = RgbaColor::new(248, 113, 113, 255);
    let amber = RgbaColor::new(251, 191, 36, 255);

    // 1. 中栏：当前轮盘已启用扇区（可滚动 + 排序 + 移除 + 新建自定义动作）
    let (ax, ay, aw, ah) = scale_rect(layout.active_col_rect, out_scale);
    let cr = 10.0 * hs * out_scale;
    fill_rounded_rect(pixmap, ax, ay, aw, ah, cr, palette.fg.with_alpha(10));
    stroke_rounded_rect(
        pixmap,
        ax,
        ay,
        aw,
        ah,
        cr,
        1.0 * out_scale,
        palette.fg.with_alpha(38),
    );

    let active_items = settings_active_items_for_nav(smart_cfg, view.nav);
    let ac_title = format!("当前轮盘扇区 ({})", active_items.len());
    let ac_title_w =
        ((layout.active_scroll_prev.0 - layout.active_col_rect.0 - 12.0 * layout.scale).max(40.0)
            as f32)
            * out_scale;
    let ac_title_cy =
        (layout.active_scroll_prev.1 + layout.active_scroll_prev.3 * 0.52) as f32 * out_scale;
    font.draw_text_fitted(
        &mut pixmap.as_mut(),
        &ac_title,
        ax + 8.0 * hs * out_scale + ac_title_w * 0.5,
        ac_title_cy,
        10.6 * hs * out_scale,
        ac_title_w,
        palette.fg.with_alpha(225),
    );
    if active_items.len() > SETTINGS_ACTIVE_VISIBLE_ROWS {
        draw_header_chip(
            pixmap,
            out_scale,
            hs * out_scale,
            layout.active_scroll_prev,
            "▲",
            9.2 * hs * out_scale,
            false,
            palette,
            font,
        );
        draw_header_chip(
            pixmap,
            out_scale,
            hs * out_scale,
            layout.active_scroll_next,
            "▼",
            9.2 * hs * out_scale,
            false,
            palette,
            font,
        );
    }

    if active_items.is_empty() {
        font.draw_text_fitted(
            &mut pixmap.as_mut(),
            "暂无扇区，可从右侧动作库添加",
            ax + aw * 0.5,
            ay + ah * 0.46,
            10.2 * hs * out_scale,
            aw - 20.0 * hs * out_scale,
            palette.fg.with_alpha(125),
        );
    } else {
        for slot in &layout.active_slots {
            let Some(item) = active_items.get(slot.item_idx) else {
                continue;
            };
            let is_sel = slot.item_idx == view.selected_item_idx;
            let (rx, ry, rw, rh) = scale_rect(slot.row_rect, out_scale);
            let rr = 7.0 * hs * out_scale;
            let fill = if is_sel {
                palette.accent.with_alpha(38)
            } else {
                palette.fg.with_alpha(15)
            };
            let border = if is_sel {
                palette.accent.with_alpha(235)
            } else {
                palette.fg.with_alpha(48)
            };
            fill_rounded_rect(pixmap, rx, ry, rw, rh, rr, fill);
            stroke_rounded_rect(
                pixmap,
                rx,
                ry,
                rw,
                rh,
                rr,
                if is_sel { 1.55 } else { 0.95 } * out_scale,
                border,
            );

            let style_dot = match CapsuleActionStyle::from_config_str(&item.style) {
                CapsuleActionStyle::Danger => red,
                CapsuleActionStyle::Success => green,
                CapsuleActionStyle::Warning => amber,
                CapsuleActionStyle::Primary | CapsuleActionStyle::Accent => palette.accent,
                _ => palette.fg.with_alpha(150),
            };
            fill_circle(
                pixmap,
                rx + 9.0 * hs * out_scale,
                ry + rh * 0.5,
                3.2 * hs * out_scale,
                style_dot,
            );

            let text_left = rx + 16.0 * hs * out_scale;
            let up_x_px = (slot.up_rect.0 as f32) * out_scale;
            let text_w = (up_x_px - text_left - 4.0 * hs * out_scale).max(24.0);
            let top_lbl = format!("#{}  {}", slot.item_idx + 1, item.label);
            font.draw_text_fitted(
                &mut pixmap.as_mut(),
                &top_lbl,
                text_left + text_w * 0.5,
                ry + rh * 0.36,
                10.6 * hs * out_scale,
                text_w,
                palette.fg.with_alpha(248),
            );
            font.draw_text_fitted(
                &mut pixmap.as_mut(),
                &item.action,
                text_left + text_w * 0.5,
                ry + rh * 0.74,
                8.8 * hs * out_scale,
                text_w,
                palette.fg.with_alpha(140),
            );

            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                slot.up_rect,
                "↑",
                9.6 * hs * out_scale,
                false,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                slot.down_rect,
                "↓",
                9.6 * hs * out_scale,
                false,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                slot.remove_rect,
                "✕",
                9.4 * hs * out_scale,
                false,
                palette,
                font,
            );
        }
    }

    draw_header_chip(
        pixmap,
        out_scale,
        hs * out_scale,
        layout.add_custom_item_btn,
        "+ 新建自定义动作 (快捷键 / 命令)",
        10.2 * hs * out_scale,
        true,
        palette,
        font,
    );

    // 2. 右栏：动作库 / 扇区属性编辑器
    let (dx, dy, dw, dh) = scale_rect(layout.detail_col_rect, out_scale);
    fill_rounded_rect(pixmap, dx, dy, dw, dh, cr, palette.fg.with_alpha(10));
    stroke_rounded_rect(
        pixmap,
        dx,
        dy,
        dw,
        dh,
        cr,
        1.0 * out_scale,
        palette.fg.with_alpha(38),
    );

    let lib_items = settings_library_for_nav(view.nav);
    let lib_tab_lbl = format!("+ 动作库 ({})", lib_items.len());
    draw_header_chip(
        pixmap,
        out_scale,
        hs * out_scale,
        layout.tab_library_btn,
        &lib_tab_lbl,
        10.2 * hs * out_scale,
        view.right_tab == SettingsRightTab::Library,
        palette,
        font,
    );
    draw_header_chip(
        pixmap,
        out_scale,
        hs * out_scale,
        layout.tab_editor_btn,
        "✎ 编辑选中项",
        10.2 * hs * out_scale,
        view.right_tab == SettingsRightTab::Editor,
        palette,
        font,
    );

    match view.right_tab {
        SettingsRightTab::Library => {
            let sub_w = ((layout.lib_scroll_prev.0 - layout.detail_col_rect.0 - 12.0 * layout.scale)
                .max(40.0) as f32)
                * out_scale;
            let sub_cy =
                (layout.lib_scroll_prev.1 + layout.lib_scroll_prev.3 * 0.52) as f32 * out_scale;
            font.draw_text_fitted(
                &mut pixmap.as_mut(),
                "点击条目一键加入当前轮盘",
                dx + 8.0 * hs * out_scale + sub_w * 0.5,
                sub_cy,
                9.4 * hs * out_scale,
                sub_w,
                palette.fg.with_alpha(148),
            );
            if lib_items.len() > SETTINGS_LIB_VISIBLE_ROWS {
                draw_header_chip(
                    pixmap,
                    out_scale,
                    hs * out_scale,
                    layout.lib_scroll_prev,
                    "▲",
                    9.2 * hs * out_scale,
                    false,
                    palette,
                    font,
                );
                draw_header_chip(
                    pixmap,
                    out_scale,
                    hs * out_scale,
                    layout.lib_scroll_next,
                    "▼",
                    9.2 * hs * out_scale,
                    false,
                    palette,
                    font,
                );
            }

            for &(c_idx, rect) in &layout.lib_rows {
                let Some(cand) = lib_items.get(c_idx) else {
                    continue;
                };
                let already = active_items.iter().any(|a| a.action == cand.action);
                let (rx, ry, rw, rh) = scale_rect(rect, out_scale);
                let rr = 7.0 * hs * out_scale;
                let fill = if already {
                    green.with_alpha(20)
                } else {
                    palette.fg.with_alpha(15)
                };
                let border = if already {
                    green.with_alpha(130)
                } else {
                    palette.fg.with_alpha(48)
                };
                fill_rounded_rect(pixmap, rx, ry, rw, rh, rr, fill);
                stroke_rounded_rect(pixmap, rx, ry, rw, rh, rr, 1.0 * out_scale, border);

                let tag_w = 42.0 * hs * out_scale;
                let txt_w = (rw - tag_w - 10.0 * hs * out_scale).max(30.0);
                let txt_cx = rx + 6.0 * hs * out_scale + txt_w * 0.5;
                font.draw_text_fitted(
                    &mut pixmap.as_mut(),
                    cand.label,
                    txt_cx,
                    ry + rh * 0.36,
                    10.5 * hs * out_scale,
                    txt_w,
                    palette.fg.with_alpha(if already { 205 } else { 246 }),
                );
                font.draw_text_fitted(
                    &mut pixmap.as_mut(),
                    cand.desc,
                    txt_cx,
                    ry + rh * 0.74,
                    8.8 * hs * out_scale,
                    txt_w,
                    palette.fg.with_alpha(135),
                );
                font.draw_text_fitted(
                    &mut pixmap.as_mut(),
                    if already { "✓ 已加" } else { "+ 添加" },
                    rx + rw - tag_w * 0.52,
                    ry + rh * 0.52,
                    9.6 * hs * out_scale,
                    tag_w - 4.0 * out_scale,
                    if already { green } else { palette.accent },
                );
            }
        }

        SettingsRightTab::Editor => {
            let Some(cur_item) = active_items.get(view.selected_item_idx) else {
                font.draw_text_fitted(
                    &mut pixmap.as_mut(),
                    "请先在左侧选择扇区或点「+ 新建自定义动作」",
                    dx + dw * 0.5,
                    dy + dh * 0.5,
                    10.2 * hs * out_scale,
                    dw - 20.0 * hs * out_scale,
                    palette.fg.with_alpha(135),
                );
                return;
            };

            let (ed_lbl, lbl_val) = match &view.editing {
                Some((SettingsEditField::ItemLabel, buf)) => (true, buf.as_str()),
                _ => (false, cur_item.label.as_str()),
            };
            let (ed_act, act_val) = match &view.editing {
                Some((SettingsEditField::ItemAction, buf)) => (true, buf.as_str()),
                _ => (false, cur_item.action.as_str()),
            };

            let cap_w = (dw - 14.0 * hs * out_scale).max(40.0);
            let cap_cx = dx + dw * 0.5;
            font.draw_text_fitted(
                &mut pixmap.as_mut(),
                "扇区显示名称（点击用软键盘编辑，或复制中文后点「粘贴」）",
                cap_cx,
                (layout.item_label_field.1 as f32 - 7.5 * hs) * out_scale,
                9.0 * hs * out_scale,
                cap_w,
                palette.fg.with_alpha(160),
            );
            draw_settings_input_box(
                pixmap,
                out_scale,
                hs,
                layout.item_label_field,
                lbl_val,
                "输入扇区名称",
                ed_lbl,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.item_label_paste,
                "粘贴",
                9.6 * hs * out_scale,
                false,
                palette,
                font,
            );

            font.draw_text_fitted(
                &mut pixmap.as_mut(),
                "触发动作（key:CMD+R / exec:脚本命令 / submit:文本）",
                cap_cx,
                (layout.item_action_field.1 as f32 - 7.5 * hs) * out_scale,
                9.0 * hs * out_scale,
                cap_w,
                palette.fg.with_alpha(160),
            );
            draw_settings_input_box(
                pixmap,
                out_scale,
                hs,
                layout.item_action_field,
                act_val,
                "如 key:CMD+SHIFT+.",
                ed_act,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.item_action_paste,
                "粘贴",
                9.6 * hs * out_scale,
                false,
                palette,
                font,
            );

            font.draw_text_fitted(
                &mut pixmap.as_mut(),
                "快捷动作模板",
                cap_cx,
                (layout.template_btns[0].1 as f32 - 7.0 * hs) * out_scale,
                9.0 * hs * out_scale,
                cap_w,
                palette.fg.with_alpha(150),
            );
            for (i, &(tlbl, tact, _)) in SETTINGS_ACTION_TEMPLATES.iter().enumerate() {
                draw_header_chip(
                    pixmap,
                    out_scale,
                    hs * out_scale,
                    layout.template_btns[i],
                    tlbl,
                    9.2 * hs * out_scale,
                    cur_item.action == tact,
                    palette,
                    font,
                );
            }

            font.draw_text_fitted(
                &mut pixmap.as_mut(),
                "扇区语义配色",
                cap_cx,
                (layout.style_btns[0].1 as f32 - 7.0 * hs) * out_scale,
                9.0 * hs * out_scale,
                cap_w,
                palette.fg.with_alpha(150),
            );
            let cur_style_key = CapsuleActionStyle::from_config_str(&cur_item.style).to_config_str();
            for (i, &(skey, slbl)) in SETTINGS_ITEM_STYLES.iter().enumerate() {
                draw_header_chip(
                    pixmap,
                    out_scale,
                    hs * out_scale,
                    layout.style_btns[i],
                    slbl,
                    9.6 * hs * out_scale,
                    cur_style_key == skey,
                    palette,
                    font,
                );
            }

            if view.editing.is_some() {
                draw_header_chip(
                    pixmap,
                    out_scale,
                    hs * out_scale,
                    layout.editor_finish_btn,
                    "✓ 完成输入",
                    10.2 * hs * out_scale,
                    true,
                    palette,
                    font,
                );
                draw_header_chip(
                    pixmap,
                    out_scale,
                    hs * out_scale,
                    layout.editor_clear_btn,
                    "清空字段",
                    9.8 * hs * out_scale,
                    false,
                    palette,
                    font,
                );
            } else {
                draw_danger_chip(
                    pixmap,
                    out_scale,
                    hs,
                    layout.editor_delete_btn,
                    "从当前轮盘移除此扇区",
                    10.0 * hs * out_scale,
                    palette,
                    font,
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_settings_row(
    pixmap: &mut Pixmap,
    out_scale: f32,
    layout: &SettingsUiLayout,
    row_y: f64,
    title: &str,
    sub: &str,
    font: &FontRenderer,
    palette: &ResolvedPalette,
) {
    let s = layout.scale as f32;
    let hs = s.clamp(0.68, 1.26);
    let cx = (layout.gen_label_x + layout.gen_label_w * 0.5) as f32 * out_scale;
    let max_w = layout.gen_label_w as f32 * out_scale;
    let y = (row_y + 15.0 * layout.scale) as f32 * out_scale;
    font.draw_text_fitted(
        &mut pixmap.as_mut(),
        title,
        cx,
        y - 5.5 * hs * out_scale,
        11.6 * hs * out_scale,
        max_w,
        palette.fg.with_alpha(238),
    );
    font.draw_text_fitted(
        &mut pixmap.as_mut(),
        sub,
        cx,
        y + 8.0 * hs * out_scale,
        9.2 * hs * out_scale,
        max_w,
        palette.fg.with_alpha(138),
    );
}

// ============================================================================
// 手机式双水滴文本选区拖动手柄（Teardrop Selection Handles）
// ============================================================================

pub const SEL_HANDLE_W: u32 = 38;
pub const SEL_HANDLE_H: u32 = 44;

/// 计算水滴手柄浮窗左上角屏幕逻辑坐标（起点向左下垂挂、终点向右下垂挂，单字符选区也零重叠）
pub fn selection_handle_window_origin(tip_x: f64, tip_y: f64, is_start: bool) -> (i32, i32) {
    let tip_local_x = if is_start { 31.0 } else { 7.0 };
    (
        (tip_x - tip_local_x).round() as i32,
        (tip_y + 1.0).round() as i32,
    )
}

/// 由水滴手柄浮窗左上角屏幕逻辑坐标反推其顶部尖端屏幕逻辑坐标 `(tip_x, tip_y)`
pub fn selection_handle_tip_from_window(win_x: f64, win_y: f64, is_start: bool) -> (f64, f64) {
    let tip_local_x = if is_start { 31.0 } else { 7.0 };
    (win_x + tip_local_x, win_y - 1.0)
}

/// 渲染手机式文本选区水滴拖动手柄（起点向左斜垂、终点向右斜垂，带高对比描边与中心触控握点）
pub fn draw_selection_teardrop(
    pixmap: &mut Pixmap,
    out_scale: f32,
    is_start: bool,
    active: bool,
) {
    pixmap.fill(Color::TRANSPARENT);
    let s = out_scale.max(1.0);
    let tx = (if is_start { 31.0 } else { 7.0 }) * s;
    let ty = 2.2 * s;
    let bcx = (if is_start { 16.5 } else { 21.5 }) * s;
    let bcy = 27.0 * s;
    let br = 12.6 * s;

    let build_drop = |ox: f32, oy: f32, extra_r: f32| -> Option<tiny_skia::Path> {
        let cx = bcx + ox;
        let cy = bcy + oy;
        let tip_x = tx + ox;
        let tip_y = ty + oy;
        let rad = (br + extra_r).max(2.0);
        let dx = tip_x - cx;
        let dy = tip_y - cy;
        let dist = (dx * dx + dy * dy).sqrt().max(rad + 0.5);
        let alpha = dy.atan2(dx);
        let spread = (rad / dist).clamp(-0.98, 0.98).acos();
        let a_start = alpha + spread;
        let arc_span = TAU - 2.0 * spread;

        let mut pb = PathBuilder::new();
        pb.move_to(tip_x, tip_y);
        let steps = 22usize;
        for i in 0..=steps {
            let a = a_start + arc_span * (i as f32 / steps as f32);
            pb.line_to(cx + rad * a.cos(), cy + rad * a.sin());
        }
        pb.close();
        pb.finish()
    };

    if let Some(shadow) = build_drop(0.0, 1.4 * s, 1.4 * s) {
        let mut sp = Paint::default();
        sp.set_color(Color::from_rgba8(0, 0, 0, if active { 115 } else { 88 }));
        sp.anti_alias = true;
        pixmap.fill_path(&shadow, &sp, FillRule::Winding, Transform::identity(), None);
    }

    if let Some(drop_path) = build_drop(0.0, 0.0, if active { 0.8 * s } else { 0.0 }) {
        let fill_col = if active {
            RgbaColor::new(56, 189, 248, 252)
        } else {
            RgbaColor::new(14, 165, 233, 238)
        };
        let mut fp = Paint::default();
        fp.set_color(to_skia_color(fill_col));
        fp.anti_alias = true;
        pixmap.fill_path(&drop_path, &fp, FillRule::Winding, Transform::identity(), None);

        let mut bp = Paint::default();
        bp.set_color(Color::from_rgba8(255, 255, 255, 245));
        bp.anti_alias = true;
        let stroke = Stroke {
            width: 1.75 * s,
            line_join: LineJoin::Round,
            line_cap: LineCap::Round,
            ..Stroke::default()
        };
        pixmap.stroke_path(&drop_path, &bp, &stroke, Transform::identity(), None);
    }

    fill_circle(
        pixmap,
        bcx,
        bcy,
        if active { 3.8 * s } else { 3.1 * s },
        RgbaColor::new(255, 255, 255, 242),
    );
}

// ============================================================================
// 手机式屏幕边缘手势浮层（iOS 弹性底部小白条 Home Bar + 左右边缘流体水滴返回弧）
// ============================================================================

pub const HOME_BAR_WIN_W: u32 = 340;
pub const HOME_BAR_WIN_H: u32 = 104;
pub const HOME_BAR_GRAB_W: u32 = 280;
pub const HOME_BAR_GRAB_H: u32 = 24;
pub const EDGE_WAVE_WIN_W: u32 = 92;
pub const EDGE_WAVE_WIN_H: u32 = 184;

/// 渲染每块屏幕底部的直连交互式小白条热区（6% 微透明触控握垫确保免像素瞄准直接抓取，不触发自动收缩 Dock 与最大化窗口底边缩放）
pub fn draw_home_bar_grab_pill(
    pixmap: &mut Pixmap,
    out_scale: f32,
    show_pill: bool,
    hidden_during_drag: bool,
    dimmed: bool,
    idle_opacity: f32,
) {
    pixmap.fill(Color::TRANSPARENT);
    let s = out_scale.max(1.0);
    let w = (HOME_BAR_GRAB_W as f32) * s;
    let h = (HOME_BAR_GRAB_H as f32) * s;

    // 铺设肉眼近乎透明但高于 macOS WindowServer 5% Alpha 命中阈值的抓取缓冲垫（252×20pt）
    let pad_w = 252.0 * s;
    let pad_h = 20.0 * s;
    fill_rounded_rect(
        pixmap,
        (w - pad_w) * 0.5,
        (h - pad_h) * 0.5,
        pad_w,
        pad_h,
        pad_h * 0.5,
        RgbaColor::new(15, 23, 42, 15),
    );

    if !show_pill || hidden_during_drag {
        return;
    }

    let op = if dimmed {
        (idle_opacity * 0.66).clamp(0.26, 0.76)
    } else {
        0.92
    };
    let pill_w = 144.0 * s;
    let pill_h = 5.4 * s;
    let pill_cx = w * 0.5;
    let pill_cy = h * 0.54;
    let pill_r = pill_h * 0.5;

    fill_rounded_rect(
        pixmap,
        pill_cx - pill_w * 0.5 - 1.5 * s,
        pill_cy - pill_h * 0.5 - 1.3 * s,
        pill_w + 3.0 * s,
        pill_h + 2.6 * s,
        pill_r + 1.5 * s,
        RgbaColor::new(8, 15, 28, (138.0 * op).round() as u8),
    );
    fill_rounded_rect(
        pixmap,
        pill_cx - pill_w * 0.5,
        pill_cy - pill_h * 0.5,
        pill_w,
        pill_h,
        pill_r,
        RgbaColor::new(248, 250, 252, (238.0 * op).round() as u8),
    );
}

#[derive(Debug, Clone, Default)]
pub struct HomeBarVisualState {
    pub show_idle_pill: bool,
    pub dimmed: bool,
    pub active: bool,
    pub active_dx: f32,
    pub active_dy: f32,
    pub ready: bool,
    pub hold_triggered: bool,
    pub wake_hint: bool,
    pub badge_text: String,
}

/// 渲染底部 iOS/iPadOS 风格非抢焦点小白条及 120Hz 跟手弹性胶囊提示
pub fn draw_home_bar(
    pixmap: &mut Pixmap,
    out_scale: f32,
    state: &HomeBarVisualState,
    idle_opacity: f32,
    palette: &ResolvedPalette,
    font: &FontRenderer,
) {
    pixmap.fill(Color::TRANSPARENT);
    let s = out_scale.max(1.0);
    let w = (HOME_BAR_WIN_W as f32) * s;
    let h = (HOME_BAR_WIN_H as f32) * s;

    let is_busy = state.active || state.hold_triggered || state.wake_hint || !state.badge_text.is_empty();
    if !is_busy && !state.show_idle_pill {
        return;
    }

    let op = if is_busy {
        1.0
    } else if state.dimmed {
        (idle_opacity * 0.62).clamp(0.22, 0.72)
    } else {
        0.88
    };

    let lift_y = if state.active {
        (-state.active_dy * 0.48).clamp(0.0, 42.0) * s
    } else if state.wake_hint || state.hold_triggered {
        6.0 * s
    } else {
        0.0
    };
    let shift_x = if state.active {
        (state.active_dx * 0.44).clamp(-84.0, 84.0) * s
    } else {
        0.0
    };

    let pull_ratio = ((-state.active_dy) / 56.0)
        .max(state.active_dx.abs() / 64.0)
        .clamp(0.0, 1.0);
    let pill_w = (144.0 + pull_ratio * 22.0) * s;
    let pill_h = (5.4 + pull_ratio * 2.2) * s;
    let pill_cx = (w * 0.5 + shift_x).clamp(pill_w * 0.5 + 8.0 * s, w - pill_w * 0.5 - 8.0 * s);
    let pill_cy = h - 15.0 * s - lift_y;
    let pill_r = pill_h * 0.5;

    let emerald = RgbaColor::new(52, 211, 153, 255);
    let amber = RgbaColor::new(251, 191, 36, 255);

    let core_col = if state.hold_triggered {
        emerald
    } else if state.wake_hint {
        amber
    } else if state.ready {
        palette.accent
    } else {
        RgbaColor::new(248, 250, 252, (232.0 * op).round() as u8)
    };

    // 双层反差衬底（确保在纯白网页与纯黑终端背景上均清晰柔和）
    fill_rounded_rect(
        pixmap,
        pill_cx - pill_w * 0.5 - 1.4 * s,
        pill_cy - pill_h * 0.5 - 1.2 * s,
        pill_w + 2.8 * s,
        pill_h + 2.4 * s,
        pill_r + 1.4 * s,
        RgbaColor::new(8, 15, 28, (128.0 * op).round() as u8),
    );
    fill_rounded_rect(
        pixmap,
        pill_cx - pill_w * 0.5,
        pill_cy - pill_h * 0.5,
        pill_w,
        pill_h,
        pill_r,
        core_col,
    );

    if !state.badge_text.is_empty() {
        let badge_w = (186.0 * s).min(w - 16.0 * s);
        let badge_h = 28.0 * s;
        let badge_cx = pill_cx.clamp(badge_w * 0.5 + 8.0 * s, w - badge_w * 0.5 - 8.0 * s);
        let badge_y = (pill_cy - pill_h * 0.5 - 8.0 * s - badge_h).max(4.0 * s);
        let badge_r = 14.0 * s;

        let border_col = if state.hold_triggered {
            emerald
        } else if state.wake_hint {
            amber
        } else if state.ready {
            palette.accent
        } else {
            palette.fg.with_alpha(95)
        };
        let text_col = if state.hold_triggered {
            emerald
        } else if state.wake_hint {
            amber
        } else if state.ready {
            palette.accent
        } else {
            palette.fg.with_alpha(232)
        };

        fill_rounded_rect(
            pixmap,
            badge_cx - badge_w * 0.5,
            badge_y,
            badge_w,
            badge_h,
            badge_r,
            palette.bg.with_alpha(236),
        );
        stroke_rounded_rect(
            pixmap,
            badge_cx - badge_w * 0.5,
            badge_y,
            badge_w,
            badge_h,
            badge_r,
            (if state.ready || state.hold_triggered || state.wake_hint {
                1.65
            } else {
                1.1
            }) * s,
            border_col,
        );
        font.draw_text_fitted(
            &mut pixmap.as_mut(),
            &state.badge_text,
            badge_cx,
            badge_y + badge_h * 0.53,
            11.2 * s,
            badge_w - 18.0 * s,
            text_col,
        );
    }
}

/// 渲染手机式屏幕左/右边缘侧滑流体水滴波峰与矢量导航箭头
pub fn draw_edge_swipe_wave(
    pixmap: &mut Pixmap,
    out_scale: f32,
    is_left: bool,
    pull_px: f32,
    ready: bool,
    points_left: bool,
    use_ring_icon: bool,
    palette: &ResolvedPalette,
) {
    pixmap.fill(Color::TRANSPARENT);
    let s = out_scale.max(1.0);
    let w = (EDGE_WAVE_WIN_W as f32) * s;
    let h = (EDGE_WAVE_WIN_H as f32) * s;
    let cy = h * 0.5;

    let peak = (pull_px * 0.62).clamp(9.0, 48.0) * s;
    let half_span = (56.0 + (pull_px * 0.22).clamp(0.0, 22.0)) * s;
    let dir = if is_left { 1.0f32 } else { -1.0f32 };
    let base_x = if is_left { 0.0 } else { w };
    let build_wave = |extra_peak: f32, extra_span: f32| -> Option<tiny_skia::Path> {
        let pk = (peak + extra_peak).max(4.0);
        let sp = half_span + extra_span;
        let tip_x = base_x + dir * pk;
        let mut pb = PathBuilder::new();
        pb.move_to(base_x, cy - sp);
        pb.cubic_to(
            base_x,
            cy - sp * 0.48,
            tip_x,
            cy - sp * 0.30,
            tip_x,
            cy,
        );
        pb.cubic_to(
            tip_x,
            cy + sp * 0.30,
            base_x,
            cy + sp * 0.48,
            base_x,
            cy + sp,
        );
        pb.close();
        pb.finish()
    };

    if let Some(shadow_path) = build_wave(2.0 * s, 2.0 * s) {
        let mut sp = Paint::default();
        sp.set_color(Color::from_rgba8(0, 0, 0, if ready { 112 } else { 78 }));
        sp.anti_alias = true;
        pixmap.fill_path(
            &shadow_path,
            &sp,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }

    if let Some(wave_path) = build_wave(0.0, 0.0) {
        let fill_col = palette.bg.with_alpha(if ready { 238 } else { 196 });
        let mut fp = Paint::default();
        fp.set_color(to_skia_color(fill_col));
        fp.anti_alias = true;
        pixmap.fill_path(
            &wave_path,
            &fp,
            FillRule::Winding,
            Transform::identity(),
            None,
        );

        let rim_col = if ready {
            palette.accent.with_alpha(238)
        } else {
            palette.fg.with_alpha(95)
        };
        let mut rp = Paint::default();
        rp.set_color(to_skia_color(rim_col));
        rp.anti_alias = true;
        let stroke = Stroke {
            width: (if ready { 1.75 } else { 1.15 }) * s,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        pixmap.stroke_path(
            &wave_path,
            &rp,
            &stroke,
            Transform::identity(),
            None,
        );
    }

    // 波峰内部绘制高对比矢量箭头（‹ 返回 / › 前进）或快捷圆环星标
    if peak >= 13.0 * s {
        let icon_cx = base_x + dir * (peak * 0.52);
        let icon_scale = ((peak / (32.0 * s)).clamp(0.58, 1.06)) * s;
        let icon_col = if ready {
            palette.accent
        } else {
            palette.fg.with_alpha(205)
        };

        if use_ring_icon {
            fill_circle(pixmap, icon_cx, cy, 4.6 * icon_scale, icon_col);
            stroke_circle(
                pixmap,
                icon_cx,
                cy,
                8.2 * icon_scale,
                1.6 * s,
                icon_col.with_alpha(190),
            );
        } else {
            let mut pb = PathBuilder::new();
            let arm_x = 3.8 * icon_scale;
            let arm_y = 6.6 * icon_scale;
            let point_dir = if points_left { -1.0f32 } else { 1.0f32 };
            pb.move_to(icon_cx - point_dir * arm_x, cy - arm_y);
            pb.line_to(icon_cx + point_dir * arm_x, cy);
            pb.line_to(icon_cx - point_dir * arm_x, cy + arm_y);
            if let Some(chev) = pb.finish() {
                let mut cp = Paint::default();
                cp.set_color(to_skia_color(icon_col));
                cp.anti_alias = true;
                let stroke = Stroke {
                    width: (if ready { 2.5 } else { 2.0 }) * s,
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..Stroke::default()
                };
                pixmap.stroke_path(&chev, &cp, &stroke, Transform::identity(), None);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radial_layout_center_and_edges_stay_on_screen_and_hit_test() {
        let cases = [
            (848.0, 600.0, true),   // 屏幕中心 -> 360°
            (1660.0, 600.0, false), // 右边缘 -> 向左半圆 180°
            (32.0, 600.0, false),   // 左边缘 -> 向右半圆 180°
            (1660.0, 48.0, false),  // 右上角 -> 左下象限 90°
        ];

        for (bx, by, expect_full) in cases {
            let layout = RadialLayout::compute(bx, by, 1696, 1200, 36.0, 136.0, 6);
            assert_eq!(layout.full_circle, expect_full);
            assert!(layout.surf_x >= 0);
            assert!(layout.surf_y >= 0);
            assert!(layout.surf_x + layout.surf_w as i32 <= 1696);
            assert!(layout.surf_y + layout.surf_h as i32 <= 1200);
            assert_eq!(layout.hit_test_global(bx, by, true), RadialHit::Center);

            for idx in 0..6 {
                let (a0, a1) = layout.sector_angles(idx);
                let mid = (a0 + a1) * 0.5;
                let r = 86.0;
                let gx = bx + r * mid.cos();
                let gy = by + r * mid.sin();
                // 确认每个扇区中心点均落在屏幕可见范围内并准确命中自身扇区
                assert!(gx >= 0.0 && gx <= 1696.0, "gx out of bounds: {}", gx);
                assert!(gy >= 0.0 && gy <= 1200.0, "gy out of bounds: {}", gy);
                assert_eq!(
                    layout.hit_test_global(gx, gy, true),
                    RadialHit::Sector(idx)
                );
            }
        }
    }

    #[test]
    fn trackpad_zones_hit_test_distinct_regions() {
        let cfg = TrackpadConfig::default();
        let z = TrackpadZones::compute(&cfg, cfg.scale);
        assert_eq!(z.hit_test(60.0, 15.0), TrackpadHit::HeaderDrag);
        assert_eq!(
            z.hit_test(z.close_btn.0 + 10.0, z.close_btn.1 + 10.0),
            TrackpadHit::CloseBtn
        );
        assert_eq!(
            z.hit_test(z.pad_rect.0 + 40.0, z.pad_rect.1 + 40.0),
            TrackpadHit::MainPad
        );
        assert_eq!(
            z.hit_test(z.scroll_rect.0 + 10.0, z.scroll_rect.1 + 40.0),
            TrackpadHit::ScrollStrip
        );
        assert_eq!(
            z.hit_test(z.btn_left.0 + 20.0, z.btn_left.1 + 20.0),
            TrackpadHit::BtnLeft
        );
        assert_eq!(
            z.hit_test(z.btn_drag.0 + 20.0, z.btn_drag.1 + 20.0),
            TrackpadHit::BtnDragLock
        );
        assert_eq!(
            z.hit_test(z.btn_right.0 + 20.0, z.btn_right.1 + 20.0),
            TrackpadHit::BtnRight
        );
    }

    #[test]
    fn trackpad_header_switches_zoom_and_resize_are_hittable() {
        let cfg = TrackpadConfig::default();
        let z = TrackpadZones::compute(&cfg, 1.0);
        let (kbx, kby, kbw, kbh) = z.switch_keyboard_btn.expect("keyboard switch");
        assert_eq!(z.hit_test(kbx + kbw * 0.5, kby + kbh * 0.5), TrackpadHit::SwitchKeyboardBtn);
        let (agx, agy, agw, agh) = z.switch_agent_btn.expect("agent switch");
        assert_eq!(z.hit_test(agx + agw * 0.5, agy + agh * 0.5), TrackpadHit::SwitchAgentBtn);
        let (sgx, sgy, sgw, sgh) = z.settings_btn;
        assert_eq!(z.hit_test(sgx + sgw * 0.5, sgy + sgh * 0.5), TrackpadHit::SettingsBtn);
        let (zix, ziy, ziw, zih) = z.zoom_in_btn;
        assert_eq!(z.hit_test(zix + ziw * 0.5, ziy + zih * 0.5), TrackpadHit::ZoomInBtn);
        let (zox, zoy, zow, zoh) = z.zoom_out_btn;
        assert_eq!(z.hit_test(zox + zow * 0.5, zoy + zoh * 0.5), TrackpadHit::ZoomOutBtn);
        let (rhx, rhy, rhw, rhh) = z.resize_handle;
        assert_eq!(z.hit_test(rhx + rhw * 0.5, rhy + rhh * 0.5), TrackpadHit::ResizeHandle);
    }

    #[test]
    fn unified_settings_layout_hits_all_controls() {
        let cfg = SmartContextConfig::default();
        let view = SettingsCenterViewState::default();
        let upd = UpdateStatus::default();
        let l = SettingsUiLayout::compute(1696, 1200, &cfg, &view);
        assert_eq!(
            l.hit_test(l.close_btn.0 + 5.0, l.close_btn.1 + 5.0, &view, false, &upd),
            SettingsHit::CloseBtn
        );
        assert_eq!(
            l.hit_test(
                l.nav_updates_btn.0 + 10.0,
                l.nav_updates_btn.1 + 10.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::SelectNav(SettingsNavTarget::Updates)
        );
        assert_eq!(
            l.hit_test(
                l.nav_scene_rows[0].1 .0 + 10.0,
                l.nav_scene_rows[0].1 .1 + 10.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::SelectNav(SettingsNavTarget::BuiltinScene(0))
        );
        assert_eq!(
            l.hit_test(
                l.add_app_scene_btn.0 + 10.0,
                l.add_app_scene_btn.1 + 10.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::AddAppScene
        );
        assert_eq!(
            l.hit_test(l.toggle_mouse.0 + 5.0, l.toggle_mouse.1 + 5.0, &view, false, &upd),
            SettingsHit::ToggleMousePanel
        );
        assert_eq!(
            l.hit_test(l.toggle_kb.0 + 5.0, l.toggle_kb.1 + 5.0, &view, false, &upd),
            SettingsHit::ToggleKeyboardPanel
        );
        assert_eq!(
            l.hit_test(l.toggle_agent.0 + 5.0, l.toggle_agent.1 + 5.0, &view, false, &upd),
            SettingsHit::ToggleAgentPanel
        );
        assert_eq!(
            l.hit_test(l.retile_btn.0 + 5.0, l.retile_btn.1 + 5.0, &view, false, &upd),
            SettingsHit::RetileLayout
        );
        assert_eq!(
            l.hit_test(l.tap_ring.0 + 5.0, l.tap_ring.1 + 5.0, &view, false, &upd),
            SettingsHit::TapRing
        );
        assert_eq!(
            l.hit_test(l.tap_last.0 + 5.0, l.tap_last.1 + 5.0, &view, false, &upd),
            SettingsHit::TapLast
        );
        assert_eq!(
            l.hit_test(l.tap_cycle.0 + 5.0, l.tap_cycle.1 + 5.0, &view, false, &upd),
            SettingsHit::TapCycle
        );
        assert_eq!(
            l.hit_test(
                l.smart_ctx_toggle.0 + 5.0,
                l.smart_ctx_toggle.1 + 5.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::ToggleSmartContext
        );
        assert_eq!(
            l.hit_test(
                l.smart_ctx_pos_ball.0 + 5.0,
                l.smart_ctx_pos_ball.1 + 5.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::SmartContextPosBall
        );
        assert_eq!(
            l.hit_test(
                l.smart_ctx_pos_cursor.0 + 5.0,
                l.smart_ctx_pos_cursor.1 + 5.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::SmartContextPosCursor
        );
        assert_eq!(
            l.hit_test(
                l.voice_mode_hold_btn.0 + 5.0,
                l.voice_mode_hold_btn.1 + 5.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::VoiceModeHold
        );
        assert_eq!(
            l.hit_test(
                l.voice_mode_tap_btn.0 + 5.0,
                l.voice_mode_tap_btn.1 + 5.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::VoiceModeTap
        );
        assert_eq!(
            l.hit_test(
                l.voice_capture_btn.0 + 5.0,
                l.voice_capture_btn.1 + 5.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::VoiceToggleCapture
        );
        assert_eq!(
            l.hit_test(
                l.hide_ball_btn.0 + 5.0,
                l.hide_ball_btn.1 + 5.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::ToggleHideBall
        );
        assert_eq!(
            l.hit_test(
                l.agent_config_btn.0 + 5.0,
                l.agent_config_btn.1 + 5.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::OpenAgentConfig
        );
        assert_eq!(
            l.hit_test(l.quit_btn.0 + 5.0, l.quit_btn.1 + 5.0, &view, false, &upd),
            SettingsHit::QuitApp
        );
    }

    #[test]
    fn keyboard_agent_and_trackpad_headers_expose_co_display_toggles_and_settings() {
        let cfg = crate::config::AppConfig::default();
        let kb = crate::keyboard::KeyboardLayout::compute(1.0, 10, true)
            .with_agent_switch(true)
            .with_settings(true);
        assert!(kb.settings_btn.is_some());
        let ag = AgentPadLayout::compute(&cfg.agent, 1.0, 0, true, true);
        assert!(ag.settings_btn.is_some());
        let tp = TrackpadZones::compute(&cfg.trackpad, 1.0);
        assert!(tp.switch_keyboard_btn.is_some());
        assert!(tp.switch_agent_btn.is_some());
        let (sx, sy, sw, sh) = tp.settings_btn;
        assert_eq!(tp.hit_test(sx + sw * 0.5, sy + sh * 0.5), TrackpadHit::SettingsBtn);
    }

    #[test]
    fn draw_keyboard_renders_all_87_keys_and_shortcuts_without_panic() {
        use crate::config::AppConfig;
        use crate::keyboard::ModKind;

        let cfg = AppConfig::default();
        let palette = cfg.resolve_palette();
        let font = FontRenderer::load_system_cjk();
        let layout = KeyboardLayout::compute(1.0, cfg.keyboard.shortcuts.len(), true);
        let mut pixmap = Pixmap::new(layout.width * 2, layout.height * 2).unwrap();
        let mut pressed = [false; 87];
        pressed[0] = true;
        pressed[53] = true; // 'f'
        pressed[82] = true; // Space
        let mut mods = ModifierBank::default();
        mods.on_mod_press(ModKind::Ctrl);
        mods.toggle_caps_lock();

        draw_keyboard(
            &mut pixmap,
            2.0,
            &layout,
            &cfg.keyboard.shortcuts,
            &pressed,
            Some(0),
            &mods,
            true,
            false,
            true,
            &palette,
            &font,
        );

        // 确认非全透明渲染输出
        assert!(pixmap.data().chunks_exact(4).any(|px| px[3] > 0));
    }

    #[test]
    fn draw_agent_pad_renders_custom_zones_and_sparkle_and_multi_ball_without_panic() {
        use crate::config::AppConfig;

        let cfg = AppConfig::default();
        let palette = cfg.resolve_palette();
        let font = FontRenderer::load_system_cjk();
        let layout = AgentPadLayout::compute(&cfg.agent, 1.0, 0, true, true);
        let mut pixmap = Pixmap::new(layout.width * 2, layout.height * 2).unwrap();
        let mut pressed = vec![false; layout.cards.len()];
        if !pressed.is_empty() {
            pressed[0] = true;
        }
        draw_agent_pad(
            &mut pixmap,
            2.0,
            &layout,
            &pressed,
            Some(1),
            false,
            Some(160.0),
            false,
            true,
            false,
            &palette,
            &font,
        );
        assert!(pixmap.data().chunks_exact(4).any(|px| px[3] > 0));

        let mut ball_px = Pixmap::new(136, 136).unwrap();
        draw_ball(
            &mut ball_px,
            2.0,
            54.0,
            ModeId::Agent,
            false,
            false,
            false,
            1.0,
            None,
            &palette,
            &font,
        );
        assert!(ball_px.data().chunks_exact(4).any(|px| px[3] > 0));

        let orb = BallOrbVisual {
            center_icon: Some('🪟'),
            tint: Some(ContextThemeTint::Window),
            badge_text: Some("🪟".into()),
            badge_clickable_to_expand: true,
        };
        let mut multi_ball_px = Pixmap::new(136, 136).unwrap();
        draw_ball(
            &mut multi_ball_px,
            2.0,
            54.0,
            ModeId::Ball,
            false,
            false,
            true,
            1.0,
            Some(&orb),
            &palette,
            &font,
        );
        assert!(multi_ball_px.data().chunks_exact(4).any(|px| px[3] > 0));
    }

    #[test]
    fn draw_agent_config_renders_all_controls_without_panic() {
        use crate::config::AppConfig;
        use crate::config_ui::{ConfigUiLayout, ConfigUiState};

        let cfg = AppConfig::default();
        let palette = cfg.resolve_palette();
        let font = FontRenderer::load_system_cjk();
        let pad = AgentPadLayout::compute(&cfg.agent, 1.15, 0, true, true);
        let state = ConfigUiState::new(0, 1.0);
        let layout = ConfigUiLayout::compute(&cfg.agent, &state, &pad);
        let mut pixmap = Pixmap::new(
            (layout.width * 2.0).ceil() as u32,
            (layout.height * 2.0).ceil() as u32,
        )
        .unwrap();
        draw_agent_config(
            &mut pixmap,
            2.0,
            &pad,
            &layout,
            &cfg.agent,
            &state,
            true,
            true,
            false,
            &palette,
            &font,
        );
        assert!(pixmap.data().chunks_exact(4).any(|px| px[3] > 0));
    }

    #[test]
    fn every_icon_and_symbol_on_agent_and_keyboard_renders_visible_pixels() {
        let font = FontRenderer::load_system_cjk();
        let white = RgbaColor::new(255, 255, 255, 255);
        let icons = [
            '✓', '⚡', '✕', '⏹', '↵', '⇄', '␣', '✦', '▲', '▼', '↑', '↓', '←', '→', '−', '×', '📋',
            '🎤', '⚙', '⌘', '确', '复', '🪟', '📄', '📁', '📦', '🗑', '👁', '✎', '☑', '☐', '↶',
            '↩', '⏏', '◧', '◨', '⬒', '⬓', '⛶', '❐', '⊡', '🔍', '⌨', '✂', '🧹', '↗', '⋯', '‹', '›',
            '🗂', '🖍', '💧', '🔴', '↻',
        ];
        for ch in icons {
            let mut px = Pixmap::new(64, 64).unwrap();
            let s = ch.to_string();
            font.draw_centered_text(&mut px.as_mut(), &s, 32.0, 32.0, 26.0, white);
            let lit_pixels = px.data().chunks_exact(4).filter(|p| p[3] > 32).count();
            assert!(
                lit_pixels >= 10,
                "icon '{}' (U+{:04X}) failed to render visible pixels (lit={})",
                ch,
                ch as u32,
                lit_pixels
            );
        }
    }

    #[test]
    fn context_ring_and_scene_config_ui_render_and_hit_test_cleanly() {
        use crate::config::AppConfig;
        use crate::context::RingSectorItem;

        let cfg = AppConfig::default();
        let palette = cfg.resolve_palette();
        let font = FontRenderer::load_system_cjk();
        let model = ContextRingModel {
            center_icon: '📄',
            tag: "文件".into(),
            tint: ContextThemeTint::Content,
            items: vec![
                RingSectorItem::new("👁 预览", "key:SPACE", CapsuleActionStyle::Primary),
                RingSectorItem::new("打开", "key:CMD+O", CapsuleActionStyle::Normal),
                RingSectorItem::new("☐ 多选", "ctx:toggle_multiselect", CapsuleActionStyle::Normal),
                RingSectorItem::new("✎ 改名", "key:ENTER", CapsuleActionStyle::Normal),
                RingSectorItem::new("🗑 删除", "ctx:finder_delete", CapsuleActionStyle::Danger),
                RingSectorItem::new("🪟 窗口", "ctx:flip_window", CapsuleActionStyle::Subtle),
            ],
            anchor_click: Some((400.0, 300.0)),
        };

        // 浮球靠右边缘 -> 自动切为 180° 内向半环，零越界零重叠
        let ball = (1618, 520, 68u32);
        let layout = ContextRingLayout::compute(&model, 1.0, 1696, 1200, ball, "ball");
        assert!(!layout.radial.full_circle);
        assert_eq!(
            layout.hit_test(
                layout.radial.center_local_x as f64,
                layout.radial.center_local_y as f64
            ),
            RadialHit::Center
        );

        let mut px = Pixmap::new(layout.radial.surf_w * 2, layout.radial.surf_h * 2).unwrap();
        draw_context_ring(
            &mut px,
            2.0,
            &layout,
            &model,
            Some(0),
            Some(4),
            None,
            false,
            &palette,
            &font,
        );
        assert!(px.data().chunks_exact(4).any(|p| p[3] > 0));

        // 测试可扩展统一设置中心（场景页 + 自定义 App 场景页 + 编辑器页）渲染与命中检测
        let mut custom_cfg = cfg.smart_context.clone();
        custom_cfg.app_scenes.push(crate::config::CustomAppSceneConfig {
            name: "Safari".into(),
            app_match: "com.apple.safari".into(),
            enabled: true,
            icon: "✦".into(),
            items: vec![ContextActionItemConfig::new("刷新 ⌘R", "key:CMD+R", "primary")],
        });
        let mut view = SettingsCenterViewState {
            nav: SettingsNavTarget::BuiltinScene(0),
            right_tab: SettingsRightTab::Editor,
            ..SettingsCenterViewState::default()
        };
        let dummy_upd = UpdateStatus::default();
        let sc_layout = SettingsUiLayout::compute(1696, 1200, &custom_cfg, &view);
        assert_eq!(
            sc_layout.hit_test(
                sc_layout.active_slots[0].down_rect.0 + 4.0,
                sc_layout.active_slots[0].down_rect.1 + 4.0,
                &view,
                true,
                &dummy_upd,
            ),
            SettingsHit::MoveActiveNext(0)
        );
        assert_eq!(
            sc_layout.hit_test(
                sc_layout.item_action_field.0 + 12.0,
                sc_layout.item_action_field.1 + 10.0,
                &view,
                true,
                &dummy_upd,
            ),
            SettingsHit::EditField(SettingsEditField::ItemAction)
        );

        let mut cpx = Pixmap::new(
            (sc_layout.width * 2.0) as u32,
            (sc_layout.height * 2.0) as u32,
        )
        .unwrap();
        draw_settings(
            &mut cpx,
            2.0,
            &sc_layout,
            &view,
            &custom_cfg,
            false,
            false,
            false,
            true,
            true,
            &dummy_upd,
            "last",
            Some("Safari"),
            true,
            &palette,
            &font,
        );
        assert!(cpx.data().chunks_exact(4).any(|p| p[3] > 0));

        view.nav = SettingsNavTarget::AppScene(0);
        view.right_tab = SettingsRightTab::Library;
        let app_layout = SettingsUiLayout::compute(1696, 1200, &custom_cfg, &view);
        draw_settings(
            &mut cpx,
            2.0,
            &app_layout,
            &view,
            &custom_cfg,
            false,
            false,
            false,
            true,
            true,
            &dummy_upd,
            "last",
            Some("Safari"),
            false,
            &palette,
            &font,
        );
        assert!(cpx.data().chunks_exact(4).any(|p| p[3] > 0));

        // 测试新增的「版本与自动更新」设置页渲染与一键更新按钮命中检测
        view.nav = SettingsNavTarget::Updates;
        let upd_avail = UpdateStatus {
            state: UpdateState::Available,
            current_version: "0.2.0".into(),
            latest_version: "0.3.0".into(),
            release_notes: "## 新特性\n- 内置跨平台自动检查更新与 SHA-256 校验\n- 支持一键无缝覆盖重启".into(),
            asset_name: "GestureGear_0.3.0_darwin_arm64.dmg".into(),
            asset_size: 2_516_582,
            can_auto_install: true,
            install_mode_hint: "macOS 应用包无缝覆盖并自动重启".into(),
            ..UpdateStatus::default()
        };
        let upd_layout = SettingsUiLayout::compute(1696, 1200, &custom_cfg, &view);
        assert_eq!(
            upd_layout.hit_test(
                upd_layout.nav_updates_btn.0 + 10.0,
                upd_layout.nav_updates_btn.1 + 10.0,
                &view,
                false,
                &upd_avail,
            ),
            SettingsHit::SelectNav(SettingsNavTarget::Updates)
        );
        assert_eq!(
            upd_layout.hit_test(
                upd_layout.upd_primary_btn.0 + 12.0,
                upd_layout.upd_primary_btn.1 + 10.0,
                &view,
                false,
                &upd_avail,
            ),
            SettingsHit::StartOrRetryUpdate
        );
        draw_settings(
            &mut cpx,
            2.0,
            &upd_layout,
            &view,
            &custom_cfg,
            false,
            false,
            false,
            true,
            true,
            &upd_avail,
            "last",
            None,
            false,
            &palette,
            &font,
        );
        assert!(cpx.data().chunks_exact(4).any(|p| p[3] > 0));
    }

    #[test]
    fn armed_touch_select_ball_and_teardrop_handles_render_cleanly() {
        use crate::config::AppConfig;

        let cfg = AppConfig::default();
        let palette = cfg.resolve_palette();
        let font = FontRenderer::load_system_cjk();

        let armed_orb = BallOrbVisual {
            center_icon: Some('🖍'),
            tint: Some(ContextThemeTint::MultiSelect),
            badge_text: None,
            badge_clickable_to_expand: false,
        };
        let mut ball_px = Pixmap::new(68 * 2, 68 * 2).unwrap();
        draw_ball(
            &mut ball_px,
            2.0,
            54.0,
            ModeId::Ball,
            false,
            false,
            false,
            1.0,
            Some(&armed_orb),
            &palette,
            &font,
        );
        assert!(ball_px.data().chunks_exact(4).any(|p| p[3] > 0));

        for is_start in [true, false] {
            let (wx, wy) = selection_handle_window_origin(400.0, 320.0, is_start);
            let (tx, ty) = selection_handle_tip_from_window(wx as f64, wy as f64, is_start);
            assert!((tx - 400.0).abs() <= 1.0 && (ty - 320.0).abs() <= 1.0);
            let mut h_px = Pixmap::new(SEL_HANDLE_W * 2, SEL_HANDLE_H * 2).unwrap();
            draw_selection_teardrop(&mut h_px, 2.0, is_start, is_start);
            assert!(h_px.data().chunks_exact(4).any(|p| p[3] > 0));
        }
    }

    #[test]
    fn edge_gestures_settings_home_bar_and_side_wave_render_and_hit_test() {
        use crate::config::AppConfig;

        let cfg = AppConfig::default();
        let palette = cfg.resolve_palette();
        let font = FontRenderer::load_system_cjk();
        let upd = UpdateStatus::default();

        let mut view = SettingsCenterViewState {
            nav: SettingsNavTarget::EdgeGestures,
            ..SettingsCenterViewState::default()
        };
        let layout = SettingsUiLayout::compute(1696, 1200, &cfg.smart_context, &view);

        let nav_cx = layout.nav_edge_btn.0 + layout.nav_edge_btn.2 * 0.5;
        let nav_cy = layout.nav_edge_btn.1 + layout.nav_edge_btn.3 * 0.5;
        assert_eq!(
            layout.hit_test(nav_cx, nav_cy, &view, false, &upd),
            SettingsHit::SelectNav(SettingsNavTarget::EdgeGestures)
        );

        let hold_ring_cx = layout.edge_hold_ring_btn.0 + layout.edge_hold_ring_btn.2 * 0.5;
        let hold_ring_cy = layout.edge_hold_ring_btn.1 + layout.edge_hold_ring_btn.3 * 0.5;
        assert_eq!(
            layout.hit_test(hold_ring_cx, hold_ring_cy, &view, false, &upd),
            SettingsHit::EdgeHoldQuickRing
        );

        let side_bb_cx = layout.edge_side_bb_btn.0 + layout.edge_side_bb_btn.2 * 0.5;
        let side_bb_cy = layout.edge_side_bb_btn.1 + layout.edge_side_bb_btn.3 * 0.5;
        assert_eq!(
            layout.hit_test(side_bb_cx, side_bb_cy, &view, false, &upd),
            SettingsHit::EdgeSideBothBack
        );

        let mut spx = Pixmap::new((layout.width as u32) * 2, (layout.height as u32) * 2).unwrap();
        view.edge_cfg.swipe_up_hold_action = "quick_ring".into();
        draw_settings(
            &mut spx,
            2.0,
            &layout,
            &view,
            &cfg.smart_context,
            false,
            false,
            false,
            true,
            true,
            &upd,
            "ring",
            None,
            false,
            &palette,
            &font,
        );
        assert!(spx.data().chunks_exact(4).any(|p| p[3] > 0));

        // 1. 底部小白条：隐藏常驻白条且空闲时应完全透明，滑动激活时绘出弹性白条与胶囊
        let mut hb_px = Pixmap::new(HOME_BAR_WIN_W * 2, HOME_BAR_WIN_H * 2).unwrap();
        let hidden_idle = HomeBarVisualState {
            show_idle_pill: false,
            ..HomeBarVisualState::default()
        };
        draw_home_bar(&mut hb_px, 2.0, &hidden_idle, 0.68, &palette, &font);
        assert!(hb_px.data().chunks_exact(4).all(|p| p[3] == 0));

        let active_hb = HomeBarVisualState {
            show_idle_pill: true,
            active: true,
            active_dy: -48.0,
            ready: true,
            badge_text: "🗂 松手 · 调度中心".into(),
            ..HomeBarVisualState::default()
        };
        draw_home_bar(&mut hb_px, 2.0, &active_hb, 0.68, &palette, &font);
        assert!(hb_px.data().chunks_exact(4).any(|p| p[3] > 0));

        // 2. 左右边缘流体水滴侧滑波峰渲染
        for (is_left, pts_left, ring_icon) in
            [(true, true, false), (false, false, false), (false, true, true)]
        {
            let mut ew_px = Pixmap::new(EDGE_WAVE_WIN_W * 2, EDGE_WAVE_WIN_H * 2).unwrap();
            draw_edge_swipe_wave(
                &mut ew_px, 2.0, is_left, 44.0, true, pts_left, ring_icon, &palette,
            );
            assert!(ew_px.data().chunks_exact(4).any(|p| p[3] > 0));
        }
    }
}
