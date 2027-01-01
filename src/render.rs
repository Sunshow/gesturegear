#[cfg(target_os = "macos")]
mod mac_function_keys;

use std::borrow::Cow;
use std::env;
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::fs;
use std::path::PathBuf;
#[cfg(target_os = "linux")]
use std::process::Command;

use ab_glyph::{Font, FontArc, FontVec, OutlineCurve, PxScale, ScaleFont};
use tiny_skia::{
    Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Paint, PathBuilder, Pixmap,
    PixmapMut, Point, Rect, SpreadMode, Stroke, Transform,
};

use crate::agent_pad::{AgentCardStyle, AgentPadLayout};
use crate::autostart::AutostartState;
use crate::config_ui::{
    ConfigField, ConfigHit, ConfigUiLayout, ConfigUiState, ACTION_PRESETS, CARD_STYLES,
    VOICE_KEY_PRESETS,
};
use crate::config::{
    ContextActionItemConfig, EdgeGestureConfig, RadialItemConfig, RadialTextDirection,
    ResolvedPalette, RgbaColor, ShortcutItemConfig, SmartContextConfig, TrackpadConfig,
    TrackpadCursorLocatorMode, DEFAULT_TRACKPAD_SHORTCUTS, MAX_TRANSPARENCY_PERCENT,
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

// A readable cmap alone does not mean ab_glyph can draw the font. Some versions
// of PingFangUI have no standard outlines. TTC face order also varies by OS.
fn cjk_face_index(data: &[u8]) -> Option<u32> {
    let count = ttf_parser::fonts_in_collection(data).unwrap_or(1);
    let mut fallback = None;
    for index in 0..count {
        let Ok(face) = ttf_parser::Face::parse(data, index) else {
            continue;
        };
        if !['中', '设'].iter().all(|&ch| {
            face.glyph_index(ch)
                .and_then(|id| face.glyph_bounding_box(id))
                .is_some_and(|bounds| bounds.width() > 0 && bounds.height() > 0)
        }) {
            continue;
        }
        fallback.get_or_insert(index);
        if count == 1
            || face.names().into_iter().any(|name| {
                name.name_id == ttf_parser::name_id::POST_SCRIPT_NAME
                    && matches!(
                        name.to_string().as_deref(),
                        Some(
                            "PingFangSC-Regular"
                                | "HiraginoSansGB-W3"
                                | "NotoSansCJKsc-Regular"
                                | "NotoSansCJKsc-Bold"
                                | "SourceHanSansSC-Regular"
                        )
                    )
            })
        {
            return Some(index);
        }
    }
    fallback
}

// ab_glyph interprets PxScale as ascent minus descent, which may be 1.4 em
// in CJK fonts. Use the same em size for measurement and rasterization.
fn text_scale(font: &FontArc, px_size: f32) -> PxScale {
    let height = font.height_unscaled();
    PxScale::from(px_size * height / font.units_per_em().unwrap_or(height))
}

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
        #[cfg(target_os = "macos")]
        {
            primary_candidates.extend(crate::macos::pingfang_path());
            primary_candidates.push(PathBuf::from("/System/Library/Fonts/PingFang.ttc"));
            primary_candidates.push(PathBuf::from("/System/Library/Fonts/Hiragino Sans GB.ttc"));
            primary_candidates.push(PathBuf::from("/System/Library/Fonts/STHeiti Medium.ttc"));
            primary_candidates.push(PathBuf::from("/System/Library/Fonts/STHeiti Light.ttc"));
        }
        primary_candidates.push(PathBuf::from(
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        ));
        #[cfg(target_os = "linux")]
        if let Ok(out) = Command::new("fc-match")
            .args(["-f", "%{file}", "sans-serif:lang=zh-cn"])
            .output()
        {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !s.is_empty() {
                    primary_candidates.push(PathBuf::from(s));
                }
            }
        }

        primary_candidates.push(PathBuf::from(
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc",
        ));
        if let Ok(home) = env::var("HOME") {
            let h = PathBuf::from(home);
            primary_candidates
                .push(h.join(".local/share/fonts/maple-mono/MapleMono-NF-CN-Regular.ttf"));
            primary_candidates
                .push(h.join(".local/share/fonts/maple-mono/MapleMono-NF-CN-Bold.ttf"));
            #[cfg(target_os = "macos")]
            {
                primary_candidates.push(h.join("Library/Fonts/MapleMono-NF-CN-Regular.ttf"));
                primary_candidates.push(h.join("Library/Fonts/MapleMono-NF-CN-Bold.ttf"));
            }
        }
        #[cfg(target_os = "macos")]
        {
            primary_candidates.push(PathBuf::from(
                "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
            ));
            primary_candidates.push(PathBuf::from("/Library/Fonts/Arial Unicode.ttf"));
        }
        primary_candidates.push(PathBuf::from(
            "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
        ));
        primary_candidates.push(PathBuf::from("/usr/share/fonts/truetype/arphic/uming.ttc"));

        let mut fonts: Vec<FontArc> = Vec::new();
        let mut loaded_paths: Vec<PathBuf> = Vec::new();

        // 1. 加载主中文字体（仅取首个可用的主字体以保证整体字重一致）
        for path in primary_candidates {
            if !path.exists() || loaded_paths.contains(&path) {
                continue;
            }
            if let Ok(bytes) = fs::read(&path) {
                let Some(index) = cjk_face_index(&bytes) else {
                    continue;
                };
                if let Ok(font) = FontVec::try_from_vec_and_index(bytes, index) {
                    fonts.push(FontArc::new(font));
                    loaded_paths.push(path);
                    break;
                }
            }
        }

        // 2. 加载符号与技术图标矢量回退字体链（覆盖 ✓ ⚡ ✕ ⏹ ↵ ⇄ ␣ ✦ ▲ ▼ ⌘ ⚙ 等 Unicode 符号）
        #[allow(unused_mut)]
        let mut fallback_candidates: Vec<PathBuf> = vec![
            #[cfg(target_os = "macos")]
            PathBuf::from("/System/Library/Fonts/SFNS.ttf"),
            #[cfg(target_os = "macos")]
            PathBuf::from("/System/Library/Fonts/Apple Symbols.ttf"),
            #[cfg(target_os = "macos")]
            PathBuf::from("/System/Library/Fonts/CJKSymbolsFallback.ttc"),
            #[cfg(target_os = "macos")]
            PathBuf::from("/System/Library/Fonts/Menlo.ttc"),
            #[cfg(target_os = "macos")]
            PathBuf::from("/System/Library/Fonts/LucidaGrande.ttc"),
            #[cfg(target_os = "macos")]
            PathBuf::from("/System/Library/Fonts/Supplemental/Arial Unicode.ttf"),
            PathBuf::from("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"),
            PathBuf::from("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"),
            PathBuf::from("/usr/share/fonts/truetype/noto/NotoSansSymbols-Bold.ttf"),
            PathBuf::from("/usr/share/fonts/truetype/noto/NotoSansSymbols2-Regular.ttf"),
            PathBuf::from("/usr/share/fonts/truetype/noto/NotoSansMath-Regular.ttf"),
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
                let font = &self.fonts[f_idx];
                let scaled = font.as_scaled(text_scale(font, px_size));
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
                let scaled = primary.as_scaled(text_scale(primary, px_size));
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

    // Keep short labels intact. For long labels, retain the beginning of a
    // command in the list, or its end and caret while typing in a field.
    fn fit_label<'a>(
        &self,
        text: &'a str,
        size: f32,
        limit: f32,
        editing: bool,
    ) -> (Cow<'a, str>, f32, f32) {
        if limit <= 0.0 {
            return (Cow::Borrowed(""), size, 0.0);
        }
        let (glyphs, width) = self.layout_glyphs(text, size);
        if width <= limit {
            return (Cow::Borrowed(text), size, width);
        }
        let ratio = limit / width;
        if ratio >= 0.85 || (!editing && glyphs.len() <= 8) {
            return (Cow::Borrowed(text), size * ratio, limit);
        }

        let ellipsis_w = self.measure_text_width("…", size);
        if ellipsis_w >= limit {
            return (Cow::Borrowed("…"), size * limit / ellipsis_w, limit);
        }
        // layout_glyphs places one glyph per char. Slice only on UTF-8 boundaries.
        let available = limit - ellipsis_w;
        let mut offsets = text.char_indices().zip(glyphs).map(|((i, _), glyph)| {
            let x = match glyph {
                PositionedGlyph::FontGlyph { x, .. } | PositionedGlyph::VectorIcon { x, .. } => x,
            };
            (i, x)
        });
        let visible = if editing {
            let start = offsets
                .find(|&(_, x)| width - x <= available)
                .map_or(text.len(), |(i, _)| i);
            format!("…{}", &text[start..])
        } else {
            let end = offsets
                .take_while(|&(_, x)| x <= available)
                .last()
                .map_or(0, |(i, _)| i);
            format!("{}…", &text[..end])
        };
        // Account for kerning at the new boundaries.
        let width = self.measure_text_width(&visible, size);
        (
            Cow::Owned(visible),
            size * (limit / width).min(1.0),
            width.min(limit),
        )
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
        // Centered labels include keycaps and T9 candidates whose complete value matters.
        let width = self.measure_text_width(text, px_size);
        if max_width_px > 0.0 && width > 0.0 {
            let size = px_size * (max_width_px / width).min(1.0);
            self.draw_centered_text(pixmap, text, cx, cy, size, color);
        }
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
        self.draw_field_text(
            pixmap,
            text,
            left_x,
            cy,
            px_size,
            max_width_px,
            color,
            false,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_field_text(
        &self,
        pixmap: &mut PixmapMut,
        text: &str,
        left_x: f32,
        cy: f32,
        px_size: f32,
        max_width_px: f32,
        color: RgbaColor,
        editing: bool,
    ) {
        let (label, size, width) = self.fit_label(text, px_size, max_width_px, editing);
        self.draw_centered_text(pixmap, &label, left_x + width * 0.5, cy, size, color);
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
        let primary_scaled = primary.as_scaled(text_scale(primary, px_size));
        let ascent = primary_scaled.ascent();
        let descent = primary_scaled.descent();
        let start_x = cx - total_w * 0.5;
        let baseline_y = (cy + (ascent + descent) * 0.5).round();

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
                            text_scale(font, px_size),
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

    /// 居中绘制支持任意旋转角度的自适应缩字文本（角度为 0 时直接走水平极速路径；旋转态走纯矢量字形与图标直绘）
    #[allow(clippy::too_many_arguments)]
    pub fn draw_text_fitted_rotated(
        &self,
        pixmap: &mut PixmapMut,
        text: &str,
        cx: f32,
        cy: f32,
        px_size: f32,
        max_width_px: f32,
        angle_deg: f32,
        color: RgbaColor,
    ) {
        if text.is_empty() || color.a == 0 {
            return;
        }
        if angle_deg.abs() <= 0.05 {
            self.draw_text_fitted(pixmap, text, cx, cy, px_size, max_width_px, color);
            return;
        }
        let width = self.measure_text_width(text, px_size);
        if max_width_px > 0.0 && width > 0.0 {
            let size = px_size * (max_width_px / width).min(1.0);
            self.draw_centered_text_rotated(pixmap, text, cx, cy, size, angle_deg, color);
        }
    }

    /// 在物理像素坐标系绕 `(cx, cy)` 旋转 `angle_deg`（顺时针角度）纯矢量抗锯齿居中绘制文本与内置图标
    #[allow(clippy::too_many_arguments)]
    pub fn draw_centered_text_rotated(
        &self,
        pixmap: &mut PixmapMut,
        text: &str,
        cx: f32,
        cy: f32,
        px_size: f32,
        angle_deg: f32,
        color: RgbaColor,
    ) {
        if angle_deg.abs() <= 0.05 {
            self.draw_centered_text(pixmap, text, cx, cy, px_size, color);
            return;
        }
        let Some(primary) = self.fonts.first() else {
            return;
        };
        if text.is_empty() || color.a == 0 {
            return;
        }

        let (positioned, total_w) = self.layout_glyphs(text, px_size);
        let primary_scaled = primary.as_scaled(text_scale(primary, px_size));
        let ascent = primary_scaled.ascent();
        let descent = primary_scaled.descent();
        let start_x = cx - total_w * 0.5;
        let baseline_y = cy + (ascent + descent) * 0.5;
        let transform = Transform::from_rotate_at(angle_deg, cx, cy);

        let mut glyph_paint = Paint::default();
        glyph_paint.set_color(to_skia_color(color));
        glyph_paint.anti_alias = true;

        for item in positioned {
            match item {
                PositionedGlyph::FontGlyph { font_idx, gid, x } => {
                    let font = &self.fonts[font_idx];
                    let sf = font.as_scaled(text_scale(font, px_size)).scale_factor();
                    if let Some(outline) = font.outline(gid) {
                        if let Some(path) = build_glyph_outline_path(
                            &outline,
                            start_x + x,
                            baseline_y,
                            sf.horizontal,
                            sf.vertical,
                        ) {
                            pixmap.fill_path(
                                &path,
                                &glyph_paint,
                                FillRule::Winding,
                                transform,
                                None,
                            );
                        }
                    }
                }
                PositionedGlyph::VectorIcon { ch, x, advance } => {
                    draw_builtin_vector_icon_transformed(
                        pixmap,
                        ch,
                        start_x + x + advance * 0.5,
                        cy,
                        px_size,
                        color,
                        transform,
                    );
                }
            }
        }
    }
}

fn build_glyph_outline_path(
    outline: &ab_glyph::Outline,
    ox: f32,
    oy: f32,
    h_scale: f32,
    v_scale: f32,
) -> Option<tiny_skia::Path> {
    if outline.curves.is_empty() {
        return None;
    }
    let tx = |x: f32| ox + x * h_scale;
    let ty = |y: f32| oy - y * v_scale;
    let mut pb = PathBuilder::new();
    let mut prev_end: Option<ab_glyph::Point> = None;

    for curve in &outline.curves {
        let p0 = match curve {
            OutlineCurve::Line(p0, _)
            | OutlineCurve::Quad(p0, _, _)
            | OutlineCurve::Cubic(p0, _, _, _) => *p0,
        };
        if prev_end != Some(p0) {
            if prev_end.is_some() {
                pb.close();
            }
            pb.move_to(tx(p0.x), ty(p0.y));
        }
        match *curve {
            OutlineCurve::Line(a, b) => {
                if a != b {
                    pb.line_to(tx(b.x), ty(b.y));
                }
                prev_end = Some(b);
            }
            OutlineCurve::Quad(_, c1, b) => {
                pb.quad_to(tx(c1.x), ty(c1.y), tx(b.x), ty(b.y));
                prev_end = Some(b);
            }
            OutlineCurve::Cubic(_, c1, c2, b) => {
                pb.cubic_to(tx(c1.x), ty(c1.y), tx(c2.x), ty(c2.y), tx(b.x), ty(b.y));
                prev_end = Some(b);
            }
        }
    }
    if prev_end.is_some() {
        pb.close();
    }
    pb.finish()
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
            | '✦'
            | '📋'
            | '🎤'
            | '⚙'
            | '🖱'
            | '🔤'
            | '📥'
            | '🌐'
            | '🎨'
            | '🎛'
            | '🔒'
    )
}

fn has_builtin_vector_icon(ch: char) -> bool {
    prefer_builtin_vector_icon(ch)
        || matches!(
            ch,
            '✓' | '✔' | '⚡' | '✕' | '✖' | '⏹' | '↵' | '⇄' | '␣' | '⌘'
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
    draw_builtin_vector_icon_transformed(pixmap, ch, cx, cy, px_size, col, Transform::identity());
}

fn draw_builtin_vector_icon_transformed(
    pixmap: &mut PixmapMut,
    ch: char,
    cx: f32,
    cy: f32,
    px_size: f32,
    col: RgbaColor,
    transform: Transform,
) {
    let r = px_size * 0.34;
    let sw = (px_size * 0.088).max(1.1);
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
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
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
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
            }
        }
        '⏹' => {
            let s = r * 1.25;
            if let Some(rect) = Rect::from_xywh(cx - s * 0.5, cy - s * 0.5, s, s) {
                pixmap.fill_rect(rect, &stroke_paint, transform, None);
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
                pixmap.fill_path(&p, &stroke_paint, FillRule::Winding, transform, None);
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
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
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
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
            }
        }
        '␣' => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.75, cy + r * 0.08);
            pb.line_to(cx - r * 0.75, cy + r * 0.52);
            pb.line_to(cx + r * 0.75, cy + r * 0.52);
            pb.line_to(cx + r * 0.75, cy + r * 0.08);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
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
                pixmap.fill_path(&p, &stroke_paint, FillRule::Winding, transform, None);
            }
        }
        '📋' => {
            if let Some(path) =
                build_rounded_rect_path(cx - r * 0.65, cy - r * 0.68, r * 1.3, r * 1.5, r * 0.2)
            {
                pixmap.stroke_path(&path, &stroke_paint, &stroke, transform, None);
            }
            if let Some(clip) = Rect::from_xywh(cx - r * 0.32, cy - r * 0.85, r * 0.64, r * 0.30) {
                pixmap.fill_rect(clip, &stroke_paint, transform, None);
            }
        }
        '🎤' => {
            if let Some(path) =
                build_rounded_rect_path(cx - r * 0.35, cy - r * 0.85, r * 0.70, r * 1.05, r * 0.35)
            {
                pixmap.fill_path(&path, &stroke_paint, FillRule::Winding, transform, None);
            }
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.62, cy - r * 0.10);
            pb.quad_to(cx, cy + r * 0.68, cx + r * 0.62, cy - r * 0.10);
            pb.move_to(cx, cy + r * 0.42);
            pb.line_to(cx, cy + r * 0.85);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
            }
        }
        '⚙' => {
            if let Some(outer) = PathBuilder::from_circle(cx, cy, r * 0.62) {
                pixmap.stroke_path(&outer, &stroke_paint, &stroke, transform, None);
            }
            let mut pb = PathBuilder::new();
            for i in 0..6 {
                let a = (i as f32) * (PI / 3.0);
                pb.move_to(cx + r * 0.56 * a.cos(), cy + r * 0.56 * a.sin());
                pb.line_to(cx + r * 0.90 * a.cos(), cy + r * 0.90 * a.sin());
            }
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
            }
        }
        '⌘' => {
            let s = r * 0.34;
            if let Some(center) = Rect::from_xywh(cx - s, cy - s, s * 2.0, s * 2.0) {
                let mut pb = PathBuilder::new();
                pb.push_rect(center);
                if let Some(p) = pb.finish() {
                    pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
                }
            }
            for (dx, dy) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                if let Some(loop_c) =
                    PathBuilder::from_circle(cx + dx * s * 1.65, cy + dy * s * 1.65, s * 0.72)
                {
                    pixmap.stroke_path(&loop_c, &stroke_paint, &stroke, transform, None);
                }
            }
        }
        '🪟' => {
            if let Some(p) =
                build_rounded_rect_path(cx - r * 0.86, cy - r * 0.72, r * 1.72, r * 1.44, r * 0.24)
            {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
            }
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.82, cy - r * 0.22);
            pb.line_to(cx + r * 0.82, cy - r * 0.22);
            pb.move_to(cx, cy - r * 0.22);
            pb.line_to(cx, cy + r * 0.68);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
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
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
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
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
            }
        }
        '📦' => {
            if let Some(p) =
                build_rounded_rect_path(cx - r * 0.80, cy - r * 0.72, r * 1.60, r * 1.44, r * 0.20)
            {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
            }
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.78, cy - r * 0.20);
            pb.line_to(cx + r * 0.78, cy - r * 0.20);
            pb.move_to(cx, cy - r * 0.70);
            pb.line_to(cx, cy + r * 0.16);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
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
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
            }
        }
        '👁' => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.92, cy);
            pb.quad_to(cx, cy - r * 0.82, cx + r * 0.92, cy);
            pb.quad_to(cx, cy + r * 0.82, cx - r * 0.92, cy);
            pb.close();
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
            }
            if let Some(pupil) = PathBuilder::from_circle(cx, cy, r * 0.27) {
                pixmap.fill_path(&pupil, &stroke_paint, FillRule::Winding, transform, None);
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
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
            }
        }
        '☑' | '☐' => {
            if let Some(p) =
                build_rounded_rect_path(cx - r * 0.76, cy - r * 0.76, r * 1.52, r * 1.52, r * 0.26)
            {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
            }
            if ch == '☑' {
                let mut pb = PathBuilder::new();
                pb.move_to(cx - r * 0.44, cy + r * 0.02);
                pb.line_to(cx - r * 0.10, cy + r * 0.38);
                pb.line_to(cx + r * 0.48, cy - r * 0.34);
                if let Some(p) = pb.finish() {
                    pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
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
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
            }
        }
        '⏏' => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx, cy - r * 0.72);
            pb.line_to(cx - r * 0.72, cy + r * 0.14);
            pb.line_to(cx + r * 0.72, cy + r * 0.14);
            pb.close();
            if let Some(p) = pb.finish() {
                pixmap.fill_path(&p, &stroke_paint, FillRule::Winding, transform, None);
            }
            let mut bar = PathBuilder::new();
            bar.move_to(cx - r * 0.70, cy + r * 0.58);
            bar.line_to(cx + r * 0.70, cy + r * 0.58);
            if let Some(p) = bar.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
            }
        }
        '◧' | '◨' | '⬒' | '⬓' => {
            let bx = cx - r * 0.84;
            let by = cy - r * 0.68;
            let bw = r * 1.68;
            let bh = r * 1.36;
            if let Some(p) = build_rounded_rect_path(bx, by, bw, bh, r * 0.22) {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
            }
            let fill_r = match ch {
                '◧' => Rect::from_xywh(bx + sw * 0.6, by + sw * 0.6, bw * 0.48, bh - sw * 1.2),
                '◨' => Rect::from_xywh(cx + sw * 0.2, by + sw * 0.6, bw * 0.48 - sw * 0.6, bh - sw * 1.2),
                '⬒' => Rect::from_xywh(bx + sw * 0.6, by + sw * 0.6, bw - sw * 1.2, bh * 0.48),
                _ => Rect::from_xywh(bx + sw * 0.6, cy + sw * 0.2, bw - sw * 1.2, bh * 0.48 - sw * 0.6),
            };
            if let Some(fr) = fill_r {
                pixmap.fill_rect(fr, &stroke_paint, transform, None);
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
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
            }
        }
        '❐' => {
            if let Some(front) =
                build_rounded_rect_path(cx - r * 0.78, cy - r * 0.38, r * 1.16, r * 1.06, r * 0.18)
            {
                pixmap.stroke_path(&front, &stroke_paint, &stroke, transform, None);
            }
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.34, cy - r * 0.40);
            pb.line_to(cx - r * 0.34, cy - r * 0.72);
            pb.line_to(cx + r * 0.76, cy - r * 0.72);
            pb.line_to(cx + r * 0.76, cy + r * 0.30);
            pb.line_to(cx + r * 0.40, cy + r * 0.30);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
            }
        }
        '⊡' => {
            if let Some(outer) =
                build_rounded_rect_path(cx - r * 0.82, cy - r * 0.68, r * 1.64, r * 1.36, r * 0.22)
            {
                pixmap.stroke_path(&outer, &stroke_paint, &stroke, transform, None);
            }
            if let Some(inner) = Rect::from_xywh(cx - r * 0.36, cy - r * 0.28, r * 0.72, r * 0.56) {
                pixmap.fill_rect(inner, &stroke_paint, transform, None);
            }
        }
        '🔍' => {
            if let Some(lens) = PathBuilder::from_circle(cx - r * 0.14, cy - r * 0.14, r * 0.54) {
                pixmap.stroke_path(&lens, &stroke_paint, &stroke, transform, None);
            }
            let mut pb = PathBuilder::new();
            pb.move_to(cx + r * 0.26, cy + r * 0.26);
            pb.line_to(cx + r * 0.78, cy + r * 0.78);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
            }
        }
        '⌨' => {
            if let Some(frame) =
                build_rounded_rect_path(cx - r * 0.88, cy - r * 0.58, r * 1.76, r * 1.16, r * 0.22)
            {
                pixmap.stroke_path(&frame, &stroke_paint, &stroke, transform, None);
            }
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.38, cy + r * 0.26);
            pb.line_to(cx + r * 0.38, cy + r * 0.26);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
            }
            for col_i in [-0.46f32, 0.0, 0.46] {
                if let Some(dot) =
                    PathBuilder::from_circle(cx + r * col_i, cy - r * 0.14, (sw * 0.68).max(1.1))
                {
                    pixmap.fill_path(&dot, &stroke_paint, FillRule::Winding, transform, None);
                }
            }
        }
        '✂' => {
            for dy in [-0.42f32, 0.42] {
                if let Some(c) = PathBuilder::from_circle(cx - r * 0.52, cy + r * dy, r * 0.26) {
                    pixmap.stroke_path(&c, &stroke_paint, &stroke, transform, None);
                }
            }
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.28, cy - r * 0.28);
            pb.line_to(cx + r * 0.78, cy + r * 0.52);
            pb.move_to(cx - r * 0.28, cy + r * 0.28);
            pb.line_to(cx + r * 0.78, cy - r * 0.52);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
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
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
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
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
            }
        }
        '⋯' => {
            let dr = (sw * 0.85).max(1.4);
            for dx in [-0.58f32, 0.0, 0.58] {
                if let Some(dot) = PathBuilder::from_circle(cx + r * dx, cy, dr) {
                    pixmap.fill_path(&dot, &stroke_paint, FillRule::Winding, transform, None);
                }
            }
        }
        '‹' => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx + r * 0.28, cy - r * 0.62);
            pb.line_to(cx - r * 0.34, cy);
            pb.line_to(cx + r * 0.28, cy + r * 0.62);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
            }
        }
        '›' => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.28, cy - r * 0.62);
            pb.line_to(cx + r * 0.34, cy);
            pb.line_to(cx - r * 0.28, cy + r * 0.62);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
            }
        }
        '🗂' => {
            if let Some(back) =
                build_rounded_rect_path(cx - r * 0.72, cy - r * 0.76, r * 1.56, r * 1.12, r * 0.18)
            {
                pixmap.stroke_path(&back, &stroke_paint, &stroke, transform, None);
            }
            if let Some(front) =
                build_rounded_rect_path(cx - r * 0.88, cy - r * 0.34, r * 1.56, r * 1.12, r * 0.18)
            {
                pixmap.stroke_path(&front, &stroke_paint, &stroke, transform, None);
            }
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.56, cy + r * 0.08);
            pb.line_to(cx + r * 0.34, cy + r * 0.08);
            pb.move_to(cx - r * 0.56, cy + r * 0.42);
            pb.line_to(cx + r * 0.14, cy + r * 0.42);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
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
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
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
                pixmap.fill_path(&p, &stroke_paint, FillRule::Winding, transform, None);
            }
        }
        '🔴' => {
            if let Some(c) = PathBuilder::from_circle(cx, cy, r * 0.68) {
                pixmap.fill_path(&c, &stroke_paint, FillRule::Winding, transform, None);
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
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
            }
        }
        '🖱' => {
            if let Some(body) =
                build_rounded_rect_path(cx - r * 0.56, cy - r * 0.84, r * 1.12, r * 1.68, r * 0.56)
            {
                pixmap.stroke_path(&body, &stroke_paint, &stroke, transform, None);
            }
            let mut pb = PathBuilder::new();
            pb.move_to(cx, cy - r * 0.52);
            pb.line_to(cx, cy - r * 0.12);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
            }
        }
        '🔤' => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.72, cy + r * 0.68);
            pb.line_to(cx - r * 0.12, cy - r * 0.72);
            pb.line_to(cx + r * 0.48, cy + r * 0.68);
            pb.move_to(cx - r * 0.50, cy + r * 0.22);
            pb.line_to(cx + r * 0.26, cy + r * 0.22);
            pb.move_to(cx + r * 0.72, cy - r * 0.66);
            pb.line_to(cx + r * 0.72, cy + r * 0.70);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
            }
        }
        '📥' => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx, cy - r * 0.76);
            pb.line_to(cx, cy + r * 0.24);
            pb.move_to(cx - r * 0.40, cy - r * 0.14);
            pb.line_to(cx, cy + r * 0.28);
            pb.line_to(cx + r * 0.40, cy - r * 0.14);
            pb.move_to(cx - r * 0.76, cy + r * 0.24);
            pb.line_to(cx - r * 0.76, cy + r * 0.74);
            pb.line_to(cx + r * 0.76, cy + r * 0.74);
            pb.line_to(cx + r * 0.76, cy + r * 0.24);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
            }
        }
        '🌐' => {
            if let Some(c) = PathBuilder::from_circle(cx, cy, r * 0.80) {
                pixmap.stroke_path(&c, &stroke_paint, &stroke, transform, None);
            }
            let mut pb = PathBuilder::new();
            pb.move_to(cx - r * 0.78, cy);
            pb.line_to(cx + r * 0.78, cy);
            pb.move_to(cx, cy - r * 0.78);
            pb.quad_to(cx + r * 0.44, cy, cx, cy + r * 0.78);
            pb.move_to(cx, cy - r * 0.78);
            pb.quad_to(cx - r * 0.44, cy, cx, cy + r * 0.78);
            if let Some(p) = pb.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
            }
        }
        '🎛' => {
            // Three sliders for the layout menu, also on systems without emoji outlines.
            let mut pb = PathBuilder::new();
            for (offset, knob) in [(-0.68, -0.28), (0.0, 0.32), (0.68, -0.1)] {
                let x = cx + r * offset;
                let y = cy + r * knob;
                pb.move_to(x, cy - r * 0.80);
                pb.line_to(x, cy + r * 0.80);
                pb.move_to(x - r * 0.18, y);
                pb.line_to(x + r * 0.18, y);
            }
            if let Some(path) = pb.finish() {
                pixmap.stroke_path(&path, &stroke_paint, &stroke, transform, None);
            }
        }
        '🎨' => {
            if let Some(c) = PathBuilder::from_circle(cx, cy, r * 0.80) {
                pixmap.stroke_path(&c, &stroke_paint, &stroke, transform, None);
            }
            let dr = (sw * 0.59).max(0.85);
            for (dx, dy) in [(-0.40f32, -0.06f32), (0.0, -0.40), (0.40, -0.06)] {
                if let Some(dot) = PathBuilder::from_circle(cx + r * dx, cy + r * dy, dr) {
                    pixmap.fill_path(&dot, &stroke_paint, FillRule::Winding, transform, None);
                }
            }
        }
        '🔒' => {
            if let Some(body) =
                build_rounded_rect_path(cx - r * 0.64, cy - r * 0.12, r * 1.28, r * 0.98, r * 0.22)
            {
                pixmap.stroke_path(&body, &stroke_paint, &stroke, transform, None);
            }
            let mut shackle = PathBuilder::new();
            shackle.move_to(cx - r * 0.38, cy - r * 0.12);
            shackle.line_to(cx - r * 0.38, cy - r * 0.44);
            shackle.quad_to(cx - r * 0.38, cy - r * 0.84, cx, cy - r * 0.84);
            shackle.quad_to(cx + r * 0.38, cy - r * 0.84, cx + r * 0.38, cy - r * 0.44);
            shackle.line_to(cx + r * 0.38, cy - r * 0.12);
            if let Some(p) = shackle.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
            }
            if let Some(kh) = PathBuilder::from_circle(cx, cy + r * 0.28, (sw * 0.82).max(1.1)) {
                pixmap.fill_path(&kh, &stroke_paint, FillRule::Winding, transform, None);
            }
            let mut slot = PathBuilder::new();
            slot.move_to(cx, cy + r * 0.32);
            slot.line_to(cx, cy + r * 0.56);
            if let Some(p) = slot.finish() {
                pixmap.stroke_path(&p, &stroke_paint, &stroke, transform, None);
            }
        }
        _ => {}
    }
}

/// 使用垂直线性渐变填充圆角矩形（构建现代毛玻璃微明度过渡底盘）
pub fn fill_vertical_gradient_rrect(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    top_col: RgbaColor,
    bot_col: RgbaColor,
) {
    if w <= 0.5 || h <= 0.5 || (top_col.a == 0 && bot_col.a == 0) {
        return;
    }
    let Some(path) = build_rounded_rect_path(x, y, w, h, r) else {
        return;
    };
    let mut paint = Paint::default();
    paint.anti_alias = true;
    if let Some(shader) = LinearGradient::new(
        Point::from_xy(x, y),
        Point::from_xy(x, y + h.max(1.0)),
        vec![
            GradientStop::new(0.0, to_skia_color(top_col)),
            GradientStop::new(1.0, to_skia_color(bot_col)),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        paint.shader = shader;
    } else {
        paint.set_color(to_skia_color(top_col.mix(bot_col, 0.5)));
    }
    pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
}

/// 绘制统一现代毛玻璃浮层外框（微渐变底色 + 1px 柔和外边缘 + 1px 顶边内高光细线，去高饱和粗线框）
pub fn draw_glass_panel_frame(
    pixmap: &mut Pixmap,
    w: f32,
    h: f32,
    radius: f32,
    out_scale: f32,
    highlight_active: bool,
    palette: &ResolvedPalette,
) {
    draw_glass_frame_in(
        pixmap,
        (0.0, 0.0, w, h),
        radius,
        out_scale,
        highlight_active,
        palette,
    );
}

fn draw_glass_frame_in(
    pixmap: &mut Pixmap,
    (x, y, w, h): (f32, f32, f32, f32),
    radius: f32,
    out_scale: f32,
    highlight_active: bool,
    palette: &ResolvedPalette,
) {
    let inset = 1.0 * out_scale;
    let left = x + inset;
    let top = y + inset;
    let fw = (w - inset * 2.0).max(4.0);
    let fh = (h - inset * 2.0).max(4.0);
    fill_vertical_gradient_rrect(
        pixmap,
        left,
        top,
        fw,
        fh,
        radius,
        palette.bg_top,
        palette.bg_bottom,
    );

    // 顶边 1px 半透明镜面高光细线
    let sheen_x0 = left + radius * 0.72;
    let sheen_x1 = left + fw - radius * 0.72;
    if sheen_x1 > sheen_x0 {
        draw_line(
            pixmap,
            sheen_x0,
            top + 1.0 * out_scale,
            sheen_x1,
            top + 1.0 * out_scale,
            1.0 * out_scale,
            palette.hairline_top,
        );
    }

    let (border_col, border_w) = if highlight_active {
        (palette.accent.with_alpha(210), 1.45 * out_scale)
    } else {
        (palette.outer_border, 1.0 * out_scale)
    };
    stroke_rounded_rect(pixmap, left, top, fw, fh, radius, border_w, border_col);
}

/// 绘制现代无粗框微立体键帽 / 卡片底面（带 1.2px 柔和底沉降阴影与极淡边缘）
#[allow(clippy::too_many_arguments)]
pub fn draw_elevated_surface(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    out_scale: f32,
    pressed: bool,
    fill_col: RgbaColor,
    border_col: RgbaColor,
    shadow_col: RgbaColor,
) {
    if !pressed && shadow_col.a > 0 {
        fill_rounded_rect(pixmap, x, y + 1.25 * out_scale, w, h, r, shadow_col);
    }
    let y_off = if pressed { 0.85 * out_scale } else { 0.0 };
    fill_rounded_rect(pixmap, x, y + y_off, w, h, r, fill_col);
    if border_col.a > 0 {
        stroke_rounded_rect(
            pixmap,
            x + 0.4 * out_scale,
            y + y_off + 0.4 * out_scale,
            (w - 0.8 * out_scale).max(1.0),
            (h - 0.8 * out_scale).max(1.0),
            r,
            0.9 * out_scale,
            border_col,
        );
    }
}

/// 绘制右下角极简圆弧缩放角（替代旧版三道斜纹与顶栏 [-][100%][+] 按钮组）
pub fn draw_corner_resize_arc(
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
        palette.fg_muted.with_alpha(125)
    };
    let m = 5.2 * out_scale;
    let len = 8.5 * out_scale;
    let cr = 4.2 * out_scale;
    let mut pb = PathBuilder::new();
    pb.move_to(w - m - len, h - m);
    pb.line_to(w - m - cr, h - m);
    pb.quad_to(w - m, h - m, w - m, h - m - cr);
    pb.line_to(w - m, h - m - len);
    if let Some(p) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(to_skia_color(col));
        paint.anti_alias = true;
        let stroke = Stroke {
            width: 1.75 * out_scale,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        pixmap.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
    }
}

fn to_skia_color(c: RgbaColor) -> Color {
    Color::from_rgba8(c.r, c.g, c.b, c.a)
}

/// 将 tiny-skia 的预乘 RGBA8888 拷贝为 Wayland Argb8888 (小端内存序 BGRA8888)
#[cfg(any(target_os = "linux", test))]
pub fn copy_pixmap_to_argb8888(pixmap: &Pixmap, dst_bgra: &mut [u8], transparency: u8) {
    let opacity = u16::from(100 - transparency);
    for (s, d) in pixmap.data().chunks_exact(4).zip(dst_bgra.chunks_exact_mut(4)) {
        let mut bgra = [s[2], s[1], s[0], s[3]];
        if transparency != 0 {
            // 预乘像素的颜色与 alpha 必须同比缩放。保留原图，避免连续提交时重复变淡。
            bgra = bgra.map(|v| ((u16::from(v) * opacity + 50) / 100) as u8);
        }
        d.copy_from_slice(&bgra);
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

    // 柔和多层环境外阴影
    for i in (1..=3).rev() {
        let expand = (i as f32) * 1.9 * scale;
        let base_a = if palette.is_light { 16 - i * 4 } else { 26 - i * 6 };
        let alpha = ((base_a.max(3) as f32) * opacity).round() as u8;
        fill_circle(
            pixmap,
            cx,
            cy + 1.4 * scale,
            r + expand,
            RgbaColor::new(0, 0, 0, alpha),
        );
    }

    // 主球体垂直微渐变毛玻璃底盘
    if let Some(circle_path) = PathBuilder::from_circle(cx, cy, r) {
        let mut paint = Paint::default();
        paint.anti_alias = true;
        let top_c = palette.bg_top.scale_alpha(opacity);
        let bot_c = palette.bg_bottom.scale_alpha(opacity);
        if let Some(shader) = LinearGradient::new(
            Point::from_xy(cx, cy - r),
            Point::from_xy(cx, cy + r),
            vec![
                GradientStop::new(0.0, to_skia_color(top_c)),
                GradientStop::new(1.0, to_skia_color(bot_c)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            paint.shader = shader;
        } else {
            paint.set_color(to_skia_color(palette.bg.scale_alpha(opacity)));
        }
        pixmap.fill_path(&circle_path, &paint, FillRule::Winding, Transform::identity(), None);
    }

    // 顶部微高光内弧与克制外环（智能情境激活时亮起柔和语义光圈，待命态为极淡细边）
    stroke_circle(
        pixmap,
        cx,
        cy,
        r - 1.5 * scale,
        0.9 * scale,
        palette.hairline_top.scale_alpha(opacity),
    );
    let (ring_color, ring_w) = if pressed {
        (palette.accent.scale_alpha(opacity), 2.1 * scale)
    } else if let Some(tc) = ctx_tint_col {
        (tc.with_alpha(220).scale_alpha(opacity), 1.95 * scale)
    } else if multi_panel || mode != ModeId::Ball {
        (palette.accent.with_alpha(175).scale_alpha(opacity), 1.65 * scale)
    } else {
        (palette.outer_border.scale_alpha(opacity), 1.15 * scale)
    };
    stroke_circle(
        pixmap,
        cx,
        cy,
        r - 0.8 * scale,
        ring_w,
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

/// PopClip 式轻量横向胶囊条几何布局（情境触发模式 "pill" 专用，紧贴选中目标并自动避让水滴手柄）
#[derive(Debug, Clone)]
pub struct ContextPillBarLayout {
    pub scale: f32,
    pub surf_x: i32,
    pub surf_y: i32,
    pub surf_w: u32,
    pub surf_h: u32,
    pub bar_rect: (f64, f64, f64, f64),
    pub tag_rect: (f64, f64, f64, f64),
    pub pill_rects: Vec<(f64, f64, f64, f64)>,
    pub close_rect: (f64, f64, f64, f64),
}

impl ContextPillBarLayout {
    pub fn compute(
        model: &ContextRingModel,
        desired_scale: f32,
        screen_w: u32,
        screen_h: u32,
        ball_rect: (i32, i32, u32),
        sel_bounds: Option<(f64, f64, f64, f64)>,
        font: &FontRenderer,
    ) -> Self {
        let s = desired_scale.clamp(0.75, 1.45) as f64;
        let pad_outer = 4.0 * s;
        let bar_h = (36.0 * s).round().max(28.0);
        let surf_h = (bar_h + pad_outer * 2.0).ceil() as u32;

        let inner_pad = (6.0 * s).round().max(4.0);
        let gap = (3.5 * s).round().max(2.5);
        let show_tag_label = model.center_icon == '🔒' && !model.tag.trim().is_empty();
        let tag_w = if show_tag_label {
            let full_tag = format!("{} {}", model.center_icon, model.tag.trim());
            let tw = font.measure_text_width(&full_tag, (12.4 * s) as f32) as f64;
            (tw + 14.0 * s).round().max(54.0 * s)
        } else {
            (30.0 * s).round().max(22.0)
        };
        let close_w = (26.0 * s).round().max(20.0);

        let max_avail_w = (screen_w.saturating_sub(16) as f64).max(220.0);
        let font_px = (13.0 * s) as f32;
        let mut raw_widths: Vec<f64> = model
            .items
            .iter()
            .map(|it| {
                let tw = font.measure_text_width(&it.label, font_px) as f64;
                (tw + 18.0 * s).clamp(52.0 * s, 118.0 * s)
            })
            .collect();

        let fixed_w = pad_outer * 2.0 + inner_pad * 2.0 + tag_w + close_w + gap * 2.0;
        let gaps_w = if raw_widths.len() > 1 {
            gap * ((raw_widths.len() - 1) as f64)
        } else {
            0.0
        };
        let sum_pills: f64 = raw_widths.iter().sum();
        if fixed_w + gaps_w + sum_pills > max_avail_w && sum_pills > 1.0 {
            let allow_pills = (max_avail_w - fixed_w - gaps_w).max(raw_widths.len() as f64 * 34.0);
            let ratio = (allow_pills / sum_pills).min(1.0);
            for w in &mut raw_widths {
                *w = (*w * ratio).max(32.0);
            }
        }

        let final_pills_w: f64 = raw_widths.iter().sum::<f64>() + gaps_w;
        let bar_w = (inner_pad * 2.0 + tag_w + gap + final_pills_w + gap + close_w).round();
        let surf_w = (bar_w + pad_outer * 2.0).ceil() as u32;

        let bar_x = pad_outer;
        let bar_y = pad_outer;
        let pill_y = bar_y + (3.5 * s).max(2.5);
        let pill_h = (bar_h - (7.0 * s).max(5.0)).max(20.0);

        let tag_rect = (bar_x + inner_pad, pill_y, tag_w, pill_h);
        let mut cursor_x = tag_rect.0 + tag_w + gap;
        let mut pill_rects = Vec::with_capacity(raw_widths.len());
        for pw in raw_widths {
            let rw = pw.round();
            pill_rects.push((cursor_x, pill_y, rw, pill_h));
            cursor_x += rw + gap;
        }
        let close_rect = (bar_x + bar_w - inner_pad - close_w, pill_y, close_w, pill_h);

        // 智能就近定位：优先避开选中文本首尾与双水滴拖动手柄，其次跟随点击处，无锚点时贴靠悬浮球内侧
        let (bx, by, bsize) = ball_rect;
        let sw_i = surf_w as i32;
        let sh_i = surf_h as i32;
        let (ideal_x, ideal_y) = if let Some((sx, sy, ex, ey)) = sel_bounds {
            let mid_x = (sx + ex) * 0.5;
            let top_y = sy.min(ey);
            let bot_y = sy.max(ey);
            let above_y = (top_y - 26.0 - sh_i as f64).round() as i32;
            let final_y = if above_y >= 28 {
                above_y
            } else {
                (bot_y + 36.0).round() as i32
            };
            ((mid_x - sw_i as f64 * 0.5).round() as i32, final_y)
        } else if let Some((ax, ay)) = model.anchor_click {
            let above_y = (ay - 20.0 - sh_i as f64).round() as i32;
            let final_y = if above_y >= 28 {
                above_y
            } else {
                (ay + 24.0).round() as i32
            };
            ((ax - sw_i as f64 * 0.5).round() as i32, final_y)
        } else {
            let b_mid_y = by + (bsize as i32) / 2 - sh_i / 2;
            let left_of_ball = bx - sw_i - 8;
            let final_x = if left_of_ball >= 8 {
                left_of_ball
            } else {
                bx + (bsize as i32) + 8
            };
            (final_x, b_mid_y)
        };

        let max_x = (screen_w as i32 - sw_i - 8).max(8);
        let max_y = (screen_h as i32 - sh_i - 8).max(28);
        let surf_x = ideal_x.clamp(8, max_x);
        let surf_y = ideal_y.clamp(28, max_y);

        Self {
            scale: desired_scale.clamp(0.75, 1.45),
            surf_x,
            surf_y,
            surf_w,
            surf_h,
            bar_rect: (bar_x, bar_y, bar_w, bar_h),
            tag_rect,
            pill_rects,
            close_rect,
        }
    }

    pub fn hit_test(&self, lx: f64, ly: f64) -> RadialHit {
        if point_in_rect(lx, ly, self.close_rect) {
            return RadialHit::Center;
        }
        for (idx, &r) in self.pill_rects.iter().enumerate() {
            if point_in_rect(lx, ly, r) {
                return RadialHit::Sector(idx);
            }
        }
        if point_in_rect(lx, ly, self.bar_rect) {
            return RadialHit::Outside;
        }
        RadialHit::Outside
    }
}

/// 智能情境浮层的统一几何容器（同时承载「灵动圆环」与「PopClip 横向胶囊条」）
#[derive(Debug, Clone)]
pub enum ContextOverlayLayout {
    Ring(ContextRingLayout),
    PillBar(ContextPillBarLayout),
}

impl ContextOverlayLayout {
    pub fn surf_rect(&self) -> (i32, i32, u32, u32) {
        match self {
            Self::Ring(r) => (r.radial.surf_x, r.radial.surf_y, r.radial.surf_w, r.radial.surf_h),
            Self::PillBar(p) => (p.surf_x, p.surf_y, p.surf_w, p.surf_h),
        }
    }

    pub fn hit_test(&self, lx: f64, ly: f64) -> RadialHit {
        match self {
            Self::Ring(r) => r.hit_test(lx, ly),
            Self::PillBar(p) => p.hit_test(lx, ly),
        }
    }

    pub fn is_ring(&self) -> bool {
        matches!(self, Self::Ring(_))
    }

    pub fn shape_changed(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Ring(a), Self::Ring(b)) => {
                (a.radial.start_angle - b.radial.start_angle).abs() > 0.001
                    || (a.radial.sweep_angle - b.radial.sweep_angle).abs() > 0.001
                    || (a.radial.center_local_x - b.radial.center_local_x).abs() > 0.25
                    || (a.radial.center_local_y - b.radial.center_local_y).abs() > 0.25
            }
            (Self::PillBar(a), Self::PillBar(b)) => {
                a.pill_rects.len() != b.pill_rects.len()
                    || a.surf_w != b.surf_w
                    || a.surf_h != b.surf_h
            }
            _ => true,
        }
    }
}

/// 绘制统一现代毛玻璃环形底盘（一体式平滑圆环或边缘扇环 + 极淡分割线，彻底告别刺眼多边形框套框）
fn draw_frosted_annular_disc(
    pixmap: &mut Pixmap,
    out_scale: f32,
    rlayout: &RadialLayout,
    palette: &ResolvedPalette,
) {
    let cx = rlayout.center_local_x * out_scale;
    let cy = rlayout.center_local_y * out_scale;
    let r_in = (rlayout.inner_r + 3.0) * out_scale;
    let r_out = rlayout.outer_r * out_scale;
    let a_start = rlayout.start_angle;
    let a_end = rlayout.start_angle + rlayout.sweep_angle;

    let disc_path = if rlayout.full_circle {
        let mut pb = PathBuilder::new();
        let steps = 72usize;
        for i in 0..=steps {
            let a = (i as f32 / steps as f32) * TAU;
            let px = cx + r_out * a.cos();
            let py = cy + r_out * a.sin();
            if i == 0 {
                pb.move_to(px, py);
            } else {
                pb.line_to(px, py);
            }
        }
        pb.close();
        for i in (0..=steps).rev() {
            let a = (i as f32 / steps as f32) * TAU;
            let px = cx + r_in * a.cos();
            let py = cy + r_in * a.sin();
            if i == steps {
                pb.move_to(px, py);
            } else {
                pb.line_to(px, py);
            }
        }
        pb.close();
        pb.finish()
    } else {
        build_annular_sector_path(cx, cy, r_in, r_out, a_start, a_end)
    };

    if let Some(path) = disc_path {
        let mut paint = Paint::default();
        paint.anti_alias = true;
        if let Some(shader) = LinearGradient::new(
            Point::from_xy(cx, cy - r_out),
            Point::from_xy(cx, cy + r_out),
            vec![
                GradientStop::new(0.0, to_skia_color(palette.bg_top)),
                GradientStop::new(1.0, to_skia_color(palette.bg_bottom)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            paint.shader = shader;
        } else {
            paint.set_color(to_skia_color(palette.bg));
        }
        pixmap.fill_path(&path, &paint, FillRule::EvenOdd, Transform::identity(), None);

        let mut spaint = Paint::default();
        spaint.set_color(to_skia_color(palette.outer_border));
        spaint.anti_alias = true;
        let stroke = Stroke {
            width: 1.1 * out_scale,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &spaint, &stroke, Transform::identity(), None);
    }

    // 扇区之间仅绘制极细的半透明径向呼吸分割线
    if rlayout.item_count > 1 {
        let step = rlayout.sweep_angle / (rlayout.item_count as f32);
        let count = if rlayout.full_circle {
            rlayout.item_count
        } else {
            rlayout.item_count - 1
        };
        let start_i = if rlayout.full_circle { 0 } else { 1 };
        for i in start_i..=(start_i + count - 1) {
            let a = rlayout.start_angle + (i as f32) * step;
            let r0 = r_in + 5.0 * out_scale;
            let r1 = r_out - 5.0 * out_scale;
            if r1 > r0 {
                draw_line(
                    pixmap,
                    cx + r0 * a.cos(),
                    cy + r0 * a.sin(),
                    cx + r1 * a.cos(),
                    cy + r1 * a.sin(),
                    0.9 * out_scale,
                    palette.key_border,
                );
            }
        }
    }
}

/// 渲染 PopClip 式轻量横向胶囊条（情境触发模式 "pill"）
#[allow(clippy::too_many_arguments)]
pub fn draw_context_pill_bar(
    pixmap: &mut Pixmap,
    out_scale: f32,
    layout: &ContextPillBarLayout,
    model: &ContextRingModel,
    hovered_idx: Option<usize>,
    pressed_idx: Option<usize>,
    flashing_idx: Option<usize>,
    voice_active: bool,
    palette: &ResolvedPalette,
    font: &FontRenderer,
) {
    pixmap.fill(Color::TRANSPARENT);
    let (bx, by, bw, bh) = scale_rect(layout.bar_rect, out_scale);
    let s = layout.scale * out_scale;
    let bar_r = (11.5 * layout.scale).clamp(8.5, 16.0) * out_scale;
    let tint_col = resolve_context_tint_color(model.tint, palette);

    // 柔和底部投影 + 现代毛玻璃微渐变胶囊主体
    fill_rounded_rect(
        pixmap,
        bx,
        by + 1.8 * out_scale,
        bw,
        bh,
        bar_r,
        RgbaColor::new(0, 0, 0, if palette.is_light { 34 } else { 78 }),
    );
    fill_vertical_gradient_rrect(pixmap, bx, by, bw, bh, bar_r, palette.bg_top, palette.bg_bottom);
    draw_line(
        pixmap,
        bx + bar_r * 0.7,
        by + 1.0 * out_scale,
        bx + bw - bar_r * 0.7,
        by + 1.0 * out_scale,
        0.95 * out_scale,
        palette.hairline_top,
    );
    stroke_rounded_rect(
        pixmap,
        bx,
        by,
        bw,
        bh,
        bar_r,
        1.05 * out_scale,
        palette.outer_border,
    );

    // 左侧情境微标 + 极细竖向分隔线
    let (tx, ty, tw, th) = scale_rect(layout.tag_rect, out_scale);
    if model.center_icon == '🔒' && !model.tag.trim().is_empty() {
        let tag_r = (7.0 * layout.scale).clamp(5.5, 10.0) * out_scale;
        fill_rounded_rect(pixmap, tx, ty, tw, th, tag_r, tint_col.with_alpha(30));
        let full_tag = format!("{} {}", model.center_icon, model.tag.trim());
        font.draw_text_fitted(
            &mut pixmap.as_mut(),
            &full_tag,
            tx + tw * 0.50,
            ty + th * 0.51,
            12.4 * s,
            tw - 6.0 * out_scale,
            tint_col,
        );
    } else {
        let ico_s = model.center_icon.to_string();
        font.draw_centered_text(
            &mut pixmap.as_mut(),
            &ico_s,
            tx + tw * 0.48,
            ty + th * 0.50,
            14.0 * s,
            tint_col,
        );
    }
    draw_line(
        pixmap,
        tx + tw + 0.5 * out_scale,
        ty + 4.5 * out_scale,
        tx + tw + 0.5 * out_scale,
        ty + th - 4.5 * out_scale,
        1.0 * out_scale,
        palette.key_border,
    );

    // 动作胶囊项
    let pill_r = (7.5 * layout.scale).clamp(6.0, 11.0) * out_scale;
    for (idx, item) in model.items.iter().enumerate() {
        let Some(&r_logical) = layout.pill_rects.get(idx) else {
            continue;
        };
        let (px, py, pw, ph) = scale_rect(r_logical, out_scale);
        let is_voice = matches!(item.action.as_str(), "voice" | "voice_input");
        let is_pressed = pressed_idx == Some(idx)
            || flashing_idx == Some(idx)
            || (is_voice && voice_active);
        let is_hovered = hovered_idx == Some(idx);

        let (bg_col, fg_col) = if is_pressed || is_hovered {
            let hi = match item.style {
                CapsuleActionStyle::Danger => palette.danger,
                CapsuleActionStyle::Success | CapsuleActionStyle::ActiveToggle => palette.success,
                CapsuleActionStyle::Warning => palette.warning,
                _ => palette.accent,
            };
            let ink = hi.contrasting_text();
            (Some(hi.with_alpha(if is_pressed { 242 } else { 220 })), ink)
        } else {
            match item.style {
                CapsuleActionStyle::ActiveToggle => {
                    (Some(palette.success.with_alpha(38)), palette.success)
                }
                CapsuleActionStyle::Danger => (None, palette.danger),
                CapsuleActionStyle::Warning => {
                    (Some(palette.warning.with_alpha(32)), palette.warning)
                }
                CapsuleActionStyle::Primary => (Some(palette.surface_2), palette.fg),
                _ => (None, palette.fg),
            }
        };

        if let Some(bg) = bg_col {
            fill_rounded_rect(pixmap, px, py, pw, ph, pill_r, bg);
        }
        font.draw_text_fitted(
            &mut pixmap.as_mut(),
            &item.label,
            px + pw * 0.5,
            py + ph * 0.51,
            13.0 * s,
            pw - 8.0 * out_scale,
            fg_col,
        );
    }

    // 右侧轻量关闭按钮 `✕`
    let (cx, cy, cw, ch) = scale_rect(layout.close_rect, out_scale);
    draw_line(
        pixmap,
        cx - 1.0 * out_scale,
        cy + 4.5 * out_scale,
        cx - 1.0 * out_scale,
        cy + ch - 4.5 * out_scale,
        1.0 * out_scale,
        palette.key_border,
    );
    font.draw_centered_text(
        &mut pixmap.as_mut(),
        "✕",
        cx + cw * 0.5,
        cy + ch * 0.50,
        11.2 * s,
        palette.fg_muted,
    );
}

/// 根据扇区中心角 `mid_a`（弧度，屏幕坐标系 0=右、-π/2=上、π/2=下）计算扇区文字旋转角（度）。
/// 自动对左半圈/下半圈执行 180° 正向翻转，确保返回角度恒落在 `[-90°, +90°]`，任何象限文字均不会上下倒置。
pub fn sector_text_rotation_deg(mid_a: f32, direction: RadialTextDirection) -> f32 {
    let raw_rad = match direction {
        RadialTextDirection::Horizontal => return 0.0,
        RadialTextDirection::Radial => mid_a,
        RadialTextDirection::Tangent => mid_a + FRAC_PI_2,
    };
    let mut norm = (raw_rad + PI).rem_euclid(TAU) - PI;
    if norm > FRAC_PI_2 {
        norm -= PI;
    } else if norm < -FRAC_PI_2 {
        norm += PI;
    }
    norm.to_degrees()
}

/// 统一计算圆盘扇区标签的径向半径 `label_r`、字号 `font_px`、最大可用宽度 `max_w` 与旋转角 `angle_deg`
#[allow(clippy::too_many_arguments)]
fn compute_sector_label_geometry(
    idx: usize,
    slice_span: f32,
    mid_a: f32,
    inner_r: f32,
    outer_r: f32,
    narrow_thresh: f32,
    ratio_even: f32,
    ratio_odd: f32,
    ratio_normal: f32,
    lit_font_boost: f32,
    is_lit: bool,
    unit_scale: f32,
    direction: RadialTextDirection,
) -> (f32, f32, f32, f32) {
    let angle_deg = sector_text_rotation_deg(mid_a, direction);
    match direction {
        RadialTextDirection::Horizontal => {
            let label_ratio = if slice_span < narrow_thresh {
                if idx % 2 == 0 {
                    ratio_even
                } else {
                    ratio_odd
                }
            } else {
                ratio_normal
            };
            let label_r = inner_r + (outer_r - inner_r) * label_ratio;
            let base_font = if slice_span < narrow_thresh {
                12.0
            } else {
                13.5
            };
            let font_px = (base_font + if is_lit { lit_font_boost } else { 0.0 }) * unit_scale;
            let chord_w = (2.0 * label_r * (slice_span * 0.46).sin()).abs();
            let radial_band = (outer_r - inner_r) * 0.89;
            let max_w = chord_w.max(radial_band * 0.72).min(radial_band * 1.18);
            (label_r, font_px, max_w, angle_deg)
        }
        RadialTextDirection::Radial => {
            // 沿扇区半径发散：居中于环带可视厚度，文字最大宽度直接取环带净厚度
            let disc_in = inner_r + 3.6 * unit_scale;
            let label_r = (disc_in + outer_r) * 0.5;
            let chord_w = (2.0 * label_r * (slice_span * 0.46).sin()).abs();
            let base_font = if slice_span < 0.28 { 12.0 } else { 13.5 };
            let raw_font = (base_font + if is_lit { lit_font_boost } else { 0.0 }) * unit_scale;
            let font_px = raw_font.min((chord_w * 0.80).max(9.5 * unit_scale));
            let max_w = (outer_r - disc_in - 10.0 * unit_scale).max(24.0 * unit_scale);
            (label_r, font_px, max_w, angle_deg)
        }
        RadialTextDirection::Tangent => {
            // 顺圆弧切线倾斜：文字严格垂直于半径，按当前半径处扇区弦长约束宽度以防越过分割线
            let label_ratio = if slice_span < 0.40 {
                if idx % 2 == 0 {
                    0.48
                } else {
                    0.66
                }
            } else {
                0.56
            };
            let label_r = inner_r + (outer_r - inner_r) * label_ratio;
            let base_font = if slice_span < narrow_thresh {
                12.0
            } else {
                13.5
            };
            let font_px = (base_font + if is_lit { lit_font_boost } else { 0.0 }) * unit_scale;
            let chord_w = (2.0 * label_r * (slice_span * 0.45).sin()).abs();
            let radial_band = (outer_r - inner_r) * 0.90;
            let max_w = chord_w.clamp(22.0 * unit_scale, radial_band * 1.18);
            (label_r, font_px, max_w, angle_deg)
        }
    }
}

/// 渲染统一现代毛玻璃情境圆环（去多边形粗线框，一体式底盘 + 悬浮胶囊高亮扇区）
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
    text_direction: RadialTextDirection,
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

    // 1. 绘制一体式毛玻璃环形底盘与极细分割线
    draw_frosted_annular_disc(pixmap, out_scale, rlayout, palette);

    // 2. 绘制各扇区的柔和语义态或激活高亮块 + 图标文字
    for (idx, item) in model.items.iter().enumerate() {
        let is_voice = matches!(item.action.as_str(), "voice" | "voice_input");
        let is_pressed = pressed_idx == Some(idx)
            || flashing_idx == Some(idx)
            || (is_voice && voice_active);
        let is_hovered = hovered_idx == Some(idx);
        let is_lit = is_pressed || is_hovered;

        let outer_r = if is_lit {
            (rlayout.outer_r + 5.0) * out_scale
        } else {
            rlayout.outer_r * out_scale
        };
        let (a0, a1) = rlayout.sector_angles(idx);

        let highlight = match item.style {
            CapsuleActionStyle::Danger => palette.danger,
            CapsuleActionStyle::Success | CapsuleActionStyle::ActiveToggle => palette.success,
            CapsuleActionStyle::Warning => palette.warning,
            _ => palette.accent,
        };
        if is_lit {
            if let Some(path) =
                build_annular_sector_path(cx, cy, inner_r + 3.8 * out_scale, outer_r, a0, a1)
            {
                let mut paint = Paint::default();
                paint.set_color(to_skia_color(highlight.with_alpha(238)));
                paint.anti_alias = true;
                pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
            }
        } else {
            let subtle_tint = match item.style {
                CapsuleActionStyle::ActiveToggle => Some(palette.success.with_alpha(38)),
                CapsuleActionStyle::Danger => Some(palette.danger.with_alpha(20)),
                CapsuleActionStyle::Warning => Some(palette.warning.with_alpha(28)),
                _ => None,
            };
            if let Some(ov) = subtle_tint {
                if let Some(path) = build_annular_sector_path(
                    cx,
                    cy,
                    inner_r + 4.2 * out_scale,
                    outer_r - 1.5 * out_scale,
                    a0,
                    a1,
                ) {
                    let mut opaint = Paint::default();
                    opaint.set_color(to_skia_color(ov));
                    opaint.anti_alias = true;
                    pixmap.fill_path(&path, &opaint, FillRule::Winding, Transform::identity(), None);
                }
            }
        }

        let slice_span = (a1 - a0).abs();
        let mid_a = (a0 + a1) * 0.5;
        let (label_r, font_px, max_label_w, angle_deg) = compute_sector_label_geometry(
            idx,
            slice_span,
            mid_a,
            inner_r,
            outer_r,
            0.36,
            0.48,
            0.67,
            0.55,
            0.9,
            is_lit,
            s * out_scale,
            text_direction,
        );
        let lx = cx + label_r * mid_a.cos();
        let ly = cy + label_r * mid_a.sin();
        let text_col = if is_lit {
            highlight.contrasting_text()
        } else {
            match item.style {
                CapsuleActionStyle::ActiveToggle => palette.success,
                CapsuleActionStyle::Danger => palette.danger,
                CapsuleActionStyle::Warning => palette.warning,
                CapsuleActionStyle::Subtle => palette.fg_secondary,
                _ => palette.fg,
            }
        };

        font.draw_text_fitted_rotated(
            &mut pixmap.as_mut(),
            &item.label,
            lx,
            ly,
            font_px,
            max_label_w,
            angle_deg,
            text_col,
        );
    }

    // 3. 中心圆盘：毛玻璃微渐变圆核 + 克制语义色细环
    let hub_r = (inner_r - 2.0 * out_scale).max(16.0 * out_scale);
    fill_circle(pixmap, cx, cy, hub_r, palette.bg_top.with_alpha(248));
    stroke_circle(
        pixmap,
        cx,
        cy,
        hub_r,
        1.4 * out_scale,
        tint_col.with_alpha(190),
    );

    let active_idx = pressed_idx.or(hovered_idx);
    if let Some(act_label) = active_idx.and_then(|i| model.items.get(i)).map(|it| it.label.as_str())
    {
        font.draw_text_fitted(
            &mut pixmap.as_mut(),
            act_label,
            cx,
            cy,
            11.8 * s * out_scale,
            hub_r * 1.66,
            palette.accent,
        );
    } else {
        let icon_str = model.center_icon.to_string();
        font.draw_centered_text(
            &mut pixmap.as_mut(),
            &icon_str,
            cx,
            cy - hub_r * 0.23,
            14.5 * s * out_scale,
            tint_col,
        );
        font.draw_text_fitted(
            &mut pixmap.as_mut(),
            &model.tag,
            cx,
            cy + hub_r * 0.34,
            10.2 * s * out_scale,
            hub_r * 1.62,
            palette.fg_secondary,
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
    text_direction: RadialTextDirection,
    palette: &ResolvedPalette,
    font: &FontRenderer,
) {
    pixmap.fill(Color::TRANSPARENT);
    let cx = layout.center_local_x * scale;
    let cy = layout.center_local_y * scale;
    let inner_r = layout.inner_r * scale;

    // 统一现代一体式毛玻璃底盘（与智能圆环完全统一视觉体系）
    draw_frosted_annular_disc(pixmap, scale, layout, palette);

    for (idx, item) in items.iter().enumerate() {
        let is_active = active_sector == Some(idx);
        let is_checked = checked_sector == Some(idx);
        let outer_r = if is_active {
            (layout.outer_r + 5.5) * scale
        } else {
            layout.outer_r * scale
        };
        let (a0, a1) = layout.sector_angles(idx);

        if is_active || is_checked {
            if let Some(path) =
                build_annular_sector_path(cx, cy, inner_r + 3.6 * scale, outer_r, a0, a1)
            {
                let fill_col = if is_active {
                    palette.accent.with_alpha(240)
                } else {
                    palette.accent.with_alpha(44)
                };
                let mut paint = Paint::default();
                paint.set_color(to_skia_color(fill_col));
                paint.anti_alias = true;
                pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
            }
        }

        let slice_span = (a1 - a0).abs();
        let mid_a = (a0 + a1) * 0.5;
        let (label_r, font_px, max_sector_w, angle_deg) = compute_sector_label_geometry(
            idx,
            slice_span,
            mid_a,
            inner_r,
            outer_r,
            0.34,
            0.49,
            0.66,
            0.54,
            1.1,
            is_active,
            scale,
            text_direction,
        );
        let lx = cx + label_r * mid_a.cos();
        let ly = cy + label_r * mid_a.sin();
        let text_col = if is_active {
            palette.accent_fg
        } else if is_checked {
            palette.accent
        } else {
            palette.fg
        };
        let display_label = if is_checked {
            format!("✓ {}", item.label)
        } else {
            item.label.clone()
        };
        font.draw_text_fitted_rotated(
            &mut pixmap.as_mut(),
            &display_label,
            lx,
            ly,
            font_px,
            max_sector_w,
            angle_deg,
            text_col,
        );
    }

    let hub_r = inner_r - 2.0 * scale;
    fill_circle(pixmap, cx, cy, hub_r, palette.bg_top.with_alpha(246));
    stroke_circle(
        pixmap,
        cx,
        cy,
        hub_r,
        1.4 * scale,
        palette.accent.with_alpha(180),
    );

    let center_text = if let Some(idx) = active_sector {
        items.get(idx).map(|i| i.label.as_str()).unwrap_or("")
    } else if sticky_mode {
        "关闭"
    } else {
        "快捷"
    };
    let hub_text_col = if active_sector.is_some() {
        palette.accent
    } else {
        palette.fg_secondary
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

// 超过六键时为翻页键预留最右一格，避免长列表把按键挤得无法触摸。
const SHORTCUTS_PER_PAGE: usize = 5;

/// 虚拟触控板内部区域几何划分（渲染与多点触控命中检测共用）
#[derive(Debug, Clone, Copy)]
pub struct TrackpadZones {
    pub scale: f64,
    pub width: f64,
    pub height: f64,
    /// 主面板在透明窗口中的起点。悬浮快捷栏和间隙均位于此坐标上方。
    pub header_y: f64,
    pub header_h: f64,
    pub close_btn: (f64, f64, f64, f64),  // x, y, w, h
    pub zoom_out_btn: (f64, f64, f64, f64),
    pub zoom_reset_btn: (f64, f64, f64, f64),
    pub zoom_in_btn: (f64, f64, f64, f64),
    pub voice_btn: Option<(f64, f64, f64, f64)>,
    pub voice_btn_compact: bool,
    shortcut_row: (f64, f64, f64, f64),
    shortcut_count: usize,
    shortcut_page: usize,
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
    VoiceBtn,
    Shortcut(usize),
    NextShortcutPage,
    /// 胶囊内的按键间隙，轻点无动作，长按或右键可打开设置。
    ShortcutGap,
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

impl TrackpadHit {
    pub fn is_shortcut(self) -> bool {
        matches!(
            self,
            Self::Shortcut(_) | Self::NextShortcutPage | Self::ShortcutGap
        )
    }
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
        let shortcut_count = if cfg.show_shortcut_bar {
            cfg.shortcuts.len()
        } else {
            0
        };
        let (shortcut_h, shortcut_gap) = if shortcut_count == 0 {
            (0.0, 0.0)
        } else {
            ((36.0 * s).round().max(24.0), (6.0 * s).round().max(4.0))
        };
        let header_y = shortcut_h + shortcut_gap;
        let body_h = (cfg.height as f64 * s).round().max(130.0) + header_y;
        let footer_h = (16.0 * s).max(12.0);
        let h = body_h + footer_h;

        let header_h = (36.0 * s).round().max(22.0);
        let pad_margin = (10.0 * s).round().max(5.0);
        let btn_h = (42.0 * s).round().max(26.0);
        let btn_y = body_h - pad_margin - btn_h;
        let pad_y = header_y + header_h + (4.0 * s).max(2.0);
        let pad_h = (btn_y - (8.0 * s).max(4.0) - pad_y).max(48.0);

        let scroll_w = cfg.scroll_strip_width.clamp(26.0, 64.0) * s;
        let scroll_x = w - pad_margin - scroll_w;
        let main_pad_w = (scroll_x - (6.0 * s).max(3.0) - pad_margin).max(70.0);

        let total_btn_w = w - pad_margin * 2.0;
        let gap = (8.0 * s).max(4.0);
        let single_w = ((total_btn_w - gap * 2.0) / 3.0).max(24.0);

        // 极简触控板顶栏：左侧拖拽条与标题，右侧保留可选 [🎤 语音] 胶囊 + [⌨ 输入工作台] [⚙] [✕]
        let hb_gap = (3.5 * s).max(2.0);
        let hb_inset = (4.0 * s.min(1.0)).max(2.5);
        let hb_y = header_y + hb_inset;
        let hb_h = (header_h - hb_inset * 2.0).max(15.0);
        let right = w - pad_margin;

        let close_w = (27.0 * s).round().max(18.0);
        let close_x = right - close_w;
        let close_btn = (close_x, hb_y, close_w, hb_h);

        let offscreen = (-100.0, -100.0, 0.0, 0.0);
        let zoom_in_btn = offscreen;
        let zoom_reset_btn = offscreen;
        let zoom_out_btn = offscreen;

        let st_w = (27.0 * s).round().max(18.0);
        let st_x = close_x - hb_gap - st_w;
        let settings_btn = (st_x, hb_y, st_w, hb_h);

        let has_any_input = show_agent_switch || show_nine_grid_switch || show_keyboard_switch;
        let switch_agent_btn = if has_any_input {
            let aw = (29.0 * s).round().max(18.0);
            Some((st_x - hb_gap - aw, hb_y, aw, hb_h))
        } else {
            None
        };
        let switch_keyboard_btn = None;
        let switch_nine_grid_btn = None;

        let voice_btn_compact = s < 0.74;
        let voice_btn = if cfg.show_voice_button {
            let anchor_left = switch_agent_btn.map_or(st_x, |r| r.0);
            let vw = if voice_btn_compact {
                (29.0 * s).round().max(19.0)
            } else {
                (64.0 * s).round().max(48.0)
            };
            Some((anchor_left - hb_gap - vw, hb_y, vw, hb_h))
        } else {
            None
        };

        let grip_w = (32.0 * s).round().max(24.0);
        let resize_handle = (w - grip_w, body_h, grip_w, footer_h);

        Self {
            scale: s,
            width: w,
            height: h,
            header_y,
            header_h,
            close_btn,
            zoom_out_btn,
            zoom_reset_btn,
            zoom_in_btn,
            voice_btn,
            voice_btn_compact,
            shortcut_row: (pad_margin, 0.0, total_btn_w, shortcut_h),
            shortcut_count,
            shortcut_page: 0,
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

    fn shortcut_inset(&self) -> f64 {
        (4.0 * self.scale).max(2.5)
    }

    fn shortcut_frame(&self) -> (f64, f64, f64, f64) {
        let (x, y, w, h) = self.shortcut_row;
        let inset = self.shortcut_inset();
        (x - inset, y, w + 2.0 * inset, h)
    }

    fn shortcut_pages(&self) -> usize {
        if self.shortcut_count <= SHORTCUTS_PER_PAGE + 1 {
            1
        } else {
            self.shortcut_count.div_ceil(SHORTCUTS_PER_PAGE)
        }
    }

    pub fn next_shortcut_page(&mut self) {
        self.shortcut_page = (self.shortcut_page + 1) % self.shortcut_pages();
    }

    pub fn preserve_shortcut_page(&mut self, previous: &Self) {
        self.shortcut_page = previous.shortcut_page.min(self.shortcut_pages() - 1);
    }

    pub fn shortcut_buttons(&self) -> impl Iterator<Item = (TrackpadHit, (f64, f64, f64, f64))> {
        let (x, y, w, h) = self.shortcut_row;
        let paged = self.shortcut_pages() > 1;
        let start = self.shortcut_page * SHORTCUTS_PER_PAGE;
        let count = if paged {
            (self.shortcut_count - start).min(SHORTCUTS_PER_PAGE)
        } else {
            self.shortcut_count
        };
        let gap = (6.0 * self.scale).round().max(3.0);
        let pager_step = if paged {
            (w + gap) / (SHORTCUTS_PER_PAGE + 1) as f64
        } else {
            0.0
        };
        let key_step = (w + gap - pager_step) / count.max(1) as f64;
        let pager = (x + w + gap - pager_step, y, pager_step - gap, h);
        (0..count)
            .map(move |i| {
                let rect = (x + i as f64 * key_step, y, key_step - gap, h);
                (TrackpadHit::Shortcut(start + i), rect)
            })
            .chain(paged.then_some((TrackpadHit::NextShortcutPage, pager)))
    }

    pub fn hit_test(&self, lx: f64, ly: f64) -> TrackpadHit {
        if ly < self.header_y {
            // 两端的透明圆角和悬浮条下方的空隙均不响应按键。
            let (x, y, w, h) = self.shortcut_frame();
            let r = h * 0.5;
            let cx = lx.clamp(x + r, x + w - r);
            if (lx - cx).hypot(ly - y - r) > r - 0.5 {
                return TrackpadHit::Background;
            }
            return self
                .shortcut_buttons()
                .find(|&(_, rect)| point_in_rect(lx, ly, rect))
                .map_or(TrackpadHit::ShortcutGap, |(hit, _)| hit);
        }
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
        if let Some(r) = self.voice_btn {
            if point_in_rect(lx, ly, r) {
                return TrackpadHit::VoiceBtn;
            }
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
        if ly <= self.header_y + self.header_h {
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

/// 绘制三合一输入工作台统一极简顶栏（左侧拖拽条 + `[ ✦ Agent | 九宫格 | 全键盘 ]` 分段胶囊，右侧 `[ 🖱 ]` `[ ⚙ ]` `[ ✕ ]`）
#[allow(clippy::too_many_arguments)]
pub fn draw_input_deck_header(
    pixmap: &mut Pixmap,
    out_scale: f32,
    hs_logical: f32,
    pad_x_logical: f64,
    header_h_logical: f64,
    active_mode: ModeId,
    agent_rect: Option<(f64, f64, f64, f64)>,
    t9_rect: Option<(f64, f64, f64, f64)>,
    kb_rect: Option<(f64, f64, f64, f64)>,
    mouse_btn: Option<(f64, f64, f64, f64)>,
    mouse_active: bool,
    settings_btn: Option<(f64, f64, f64, f64)>,
    close_btn: (f64, f64, f64, f64),
    extra_badge: Option<&str>,
    palette: &ResolvedPalette,
    font: &FontRenderer,
) {
    let hs_d = hs_logical as f64;
    let hs = hs_logical * out_scale;
    let header_h = (header_h_logical as f32) * out_scale;

    // 1. 左侧极简拖拽小横条
    let grip_x = (pad_x_logical as f32) * out_scale;
    let grip_w = 17.0 * hs;
    fill_rounded_rect(
        pixmap,
        grip_x,
        header_h * 0.5 - 1.8 * out_scale,
        grip_w,
        3.6 * out_scale,
        1.8 * out_scale,
        palette.fg_muted.with_alpha(125),
    );

    // 2. 分段模式切换胶囊轨道 `[ ✦ Agent | 九宫格 | 全键盘 ]`
    let hb_y = 4.0 * hs_d.min(1.0);
    let hb_h = (header_h_logical - hb_y * 2.0).max(16.0);
    let seg_x = (pad_x_logical + 23.0 * hs_d).round();
    let seg_y = hb_y + 1.5;
    let seg_h = (hb_h - 3.0).max(14.0);
    let w_ag = (56.0 * hs_d).round();
    let w_t9 = (48.0 * hs_d).round();
    let w_kb = (48.0 * hs_d).round();

    let mut segments: Vec<(ModeId, &str, (f64, f64, f64, f64))> = Vec::with_capacity(3);
    let mut cur_x = seg_x + 2.0;

    if active_mode == ModeId::Agent {
        segments.push((ModeId::Agent, "✦ Agent", (cur_x, seg_y, w_ag, seg_h)));
        cur_x += w_ag + 2.0;
    } else if let Some(r) = agent_rect {
        segments.push((ModeId::Agent, "✦ Agent", r));
        cur_x = r.0 + r.2 + 2.0;
    }

    if active_mode == ModeId::NineGrid {
        segments.push((ModeId::NineGrid, "九宫格", (cur_x, seg_y, w_t9, seg_h)));
        cur_x += w_t9 + 2.0;
    } else if let Some(r) = t9_rect {
        segments.push((ModeId::NineGrid, "九宫格", r));
        cur_x = r.0 + r.2 + 2.0;
    }

    if active_mode == ModeId::Keyboard {
        segments.push((ModeId::Keyboard, "全键盘", (cur_x, seg_y, w_kb, seg_h)));
        cur_x += w_kb + 2.0;
    } else if let Some(r) = kb_rect {
        segments.push((ModeId::Keyboard, "全键盘", r));
        cur_x = r.0 + r.2 + 2.0;
    }

    let track_w = (cur_x - seg_x).max(36.0);
    let (tx, ty, tw, th) = scale_rect((seg_x, hb_y, track_w, hb_h), out_scale);
    fill_rounded_rect(pixmap, tx, ty, tw, th, 8.0 * hs, palette.surface_2);

    for (m_id, label, rect_l) in segments {
        let is_cur = m_id == active_mode;
        let (sx, sy, sw, sh) = scale_rect(rect_l, out_scale);
        if is_cur {
            let pill_bg = if palette.is_light {
                RgbaColor::new(255, 255, 255, 245)
            } else {
                palette.surface_hover.with_alpha(58)
            };
            fill_rounded_rect(pixmap, sx, sy, sw, sh, 6.2 * hs, pill_bg);
            stroke_rounded_rect(
                pixmap,
                sx,
                sy,
                sw,
                sh,
                6.2 * hs,
                0.9 * out_scale,
                palette.key_border,
            );
        }
        let fg = if is_cur {
            palette.fg
        } else {
            palette.fg_secondary
        };
        font.draw_text_fitted(
            &mut pixmap.as_mut(),
            label,
            sx + sw * 0.5,
            sy + sh * 0.51,
            12.5 * hs,
            sw - 5.0 * out_scale,
            fg,
        );
    }

    // 可选轻量状态微徽标（如修饰键粘滞 [Ctrl] 或 T9 子模式 EN/123）
    if let Some(badge) = extra_badge {
        if !badge.is_empty() {
            let right_limit_l = mouse_btn
                .or(settings_btn)
                .unwrap_or(close_btn)
                .0
                - 6.0;
            let bx_l = seg_x + track_w + 6.0;
            if right_limit_l - bx_l >= 28.0 {
                let bw_l = ((badge.chars().count() as f64 * 8.5 + 14.0) * hs_d)
                    .min(right_limit_l - bx_l);
                let (bx, by, bw, bh) =
                    scale_rect((bx_l, hb_y + 2.0, bw_l, (hb_h - 4.0).max(14.0)), out_scale);
                fill_rounded_rect(
                    pixmap,
                    bx,
                    by,
                    bw,
                    bh,
                    5.5 * hs,
                    palette.accent.with_alpha(30),
                );
                font.draw_text_fitted(
                    &mut pixmap.as_mut(),
                    badge,
                    bx + bw * 0.5,
                    by + bh * 0.51,
                    11.5 * hs,
                    bw - 6.0 * out_scale,
                    palette.accent,
                );
            }
        }
    }

    // 3. 右侧三大极简图标按钮：[ 🖱 ] [ ⚙ ] [ ✕ ]
    if let Some(ms_rect) = mouse_btn {
        draw_header_icon_btn(
            pixmap,
            out_scale,
            hs,
            ms_rect,
            "🖱",
            16.0 * hs,
            mouse_active,
            palette,
            font,
        );
    }
    if let Some(st_rect) = settings_btn {
        draw_header_icon_btn(
            pixmap,
            out_scale,
            hs,
            st_rect,
            "⚙",
            16.0 * hs,
            false,
            palette,
            font,
        );
    }
    draw_header_icon_btn(
        pixmap,
        out_scale,
        hs,
        close_btn,
        "✕",
        14.0 * hs,
        false,
        palette,
        font,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_header_icon_btn(
    pixmap: &mut Pixmap,
    out_scale: f32,
    hs: f32,
    rect: (f64, f64, f64, f64),
    icon: &str,
    font_px: f32,
    active: bool,
    palette: &ResolvedPalette,
    font: &FontRenderer,
) {
    let (bx, by, bw, bh) = scale_rect(rect, out_scale);
    let pad = 1.2 * out_scale;
    let rx = bx + pad;
    let ry = by + pad;
    let rw = (bw - pad * 2.0).max(8.0);
    let rh = (bh - pad * 2.0).max(8.0);
    if active {
        fill_rounded_rect(
            pixmap,
            rx,
            ry,
            rw,
            rh,
            6.5 * hs,
            palette.accent.with_alpha(if palette.is_light { 34 } else { 48 }),
        );
    } else {
        fill_rounded_rect(pixmap, rx, ry, rw, rh, 6.5 * hs, palette.surface_1);
    }
    let fg = if active {
        palette.accent
    } else {
        palette.fg_secondary
    };
    font.draw_centered_text(&mut pixmap.as_mut(), icon, rx + rw * 0.5, ry + rh * 0.50, font_px, fg);
}

#[allow(clippy::too_many_arguments)]
fn draw_trackpad_voice_pill(
    pixmap: &mut Pixmap,
    out_scale: f32,
    hs: f32,
    rect: (f64, f64, f64, f64),
    compact: bool,
    active: bool,
    palette: &ResolvedPalette,
    font: &FontRenderer,
) {
    let (bx, by, bw, bh) = scale_rect(rect, out_scale);
    let pad = 1.2 * out_scale;
    let rx = bx + pad;
    let ry = by + pad;
    let rw = (bw - pad * 2.0).max(8.0);
    let rh = (bh - pad * 2.0).max(8.0);
    let radius = 6.5 * hs;

    if active {
        fill_rounded_rect(pixmap, rx, ry, rw, rh, radius, palette.danger.with_alpha(238));
        let fg = RgbaColor::new(255, 255, 255, 255);
        if compact {
            font.draw_centered_text(
                &mut pixmap.as_mut(),
                "🔴",
                rx + rw * 0.5,
                ry + rh * 0.50,
                14.5 * hs,
                fg,
            );
        } else {
            font.draw_text_fitted(
                &mut pixmap.as_mut(),
                "🔴 说话中",
                rx + rw * 0.5,
                ry + rh * 0.51,
                12.5 * hs,
                rw - 6.0 * out_scale,
                fg,
            );
        }
    } else {
        fill_rounded_rect(
            pixmap,
            rx,
            ry,
            rw,
            rh,
            radius,
            palette.accent.with_alpha(if palette.is_light { 32 } else { 44 }),
        );
        stroke_rounded_rect(
            pixmap,
            rx,
            ry,
            rw,
            rh,
            radius,
            0.9 * out_scale,
            palette.accent.with_alpha(if palette.is_light { 96 } else { 116 }),
        );
        let fg = if palette.is_light {
            palette.accent
        } else {
            palette.accent.mix(palette.fg, 0.36)
        };
        if compact {
            font.draw_centered_text(
                &mut pixmap.as_mut(),
                "🎤",
                rx + rw * 0.5,
                ry + rh * 0.50,
                15.0 * hs,
                fg,
            );
        } else {
            font.draw_text_fitted(
                &mut pixmap.as_mut(),
                "🎤 语音",
                rx + rw * 0.5,
                ry + rh * 0.51,
                12.5 * hs,
                rw - 6.0 * out_scale,
                fg,
            );
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenshotHint {
    Selecting,
    Copied,
}

#[derive(Debug, Default, Clone, Copy)]
pub struct TrackpadShortcutFeedback {
    pub pressed: Option<TrackpadHit>,
    pub screenshot: Option<ScreenshotHint>,
}

/// 渲染悬浮极简虚拟触控板
#[allow(clippy::too_many_arguments)]
pub fn draw_trackpad(
    pixmap: &mut Pixmap,
    out_scale: f32,
    zones: &TrackpadZones,
    shortcuts: &[ContextActionItemConfig],
    feedback: TrackpadShortcutFeedback,
    left_held: bool,
    drag_locked: bool,
    right_flash: bool,
    voice_active: bool,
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
    let hs = ts.clamp(0.62, 1.26) * out_scale;

    // 同一个非激活窗口内分别绘制两块浮层，保留中间的透明间隙。
    let header_y = zones.header_y as f32 * out_scale;
    let card_r = (16.0 * ts.clamp(0.78, 1.20)) * out_scale;
    draw_glass_frame_in(
        pixmap,
        (0.0, header_y, w, h - header_y),
        card_r,
        out_scale,
        drag_locked || resizing,
        palette,
    );
    if voice_active {
        stroke_rounded_rect(
            pixmap,
            0.6 * out_scale,
            header_y + 0.6 * out_scale,
            (w - 1.2 * out_scale).max(4.0),
            (h - header_y - 1.2 * out_scale).max(4.0),
            card_r,
            1.35 * out_scale,
            palette.danger.with_alpha(168),
        );
    }

    // 极简顶栏：左侧拖拽横条与状态标题，右侧可选 [🎤 语音] + [⌨] [⚙] [✕]
    let header_h = (zones.header_h as f32) * out_scale;
    let grip_x = 10.0 * hs;
    let grip_w = 17.0 * hs;
    fill_rounded_rect(
        pixmap,
        grip_x,
        header_y + header_h * 0.5 - 1.8 * out_scale,
        grip_w,
        3.6 * out_scale,
        1.8 * out_scale,
        palette.fg_muted.with_alpha(125),
    );

    let (title, title_col) = if voice_active {
        ("触控板 · 正在说话…", palette.danger)
    } else if drag_locked {
        ("触控板 · 拖选锁定", palette.accent)
    } else {
        ("触控板", palette.fg_secondary)
    };
    let leftmost_controls_x = zones
        .voice_btn
        .or(zones.switch_agent_btn)
        .unwrap_or(zones.settings_btn)
        .0 as f32
        * out_scale;
    let title_left = grip_x + grip_w + 8.0 * out_scale;
    let title_max_w = (leftmost_controls_x - 8.0 * out_scale - title_left).max(20.0);
    font.draw_left_text_fitted(
        &mut pixmap.as_mut(),
        title,
        title_left,
        header_y + header_h * 0.51,
        14.0 * hs,
        title_max_w,
        title_col,
    );

    if let Some(vr) = zones.voice_btn {
        draw_trackpad_voice_pill(
            pixmap,
            out_scale,
            hs,
            vr,
            zones.voice_btn_compact,
            voice_active,
            palette,
            font,
        );
    }

    let deck_open = agent_active || zones.nine_grid_active || keyboard_active;
    if let Some(r) = zones.switch_agent_btn {
        draw_header_icon_btn(
            pixmap,
            out_scale,
            hs,
            r,
            "⌨",
            16.0 * hs,
            deck_open,
            palette,
            font,
        );
    }
    draw_header_icon_btn(
        pixmap,
        out_scale,
        hs,
        zones.settings_btn,
        "⚙",
        16.0 * hs,
        false,
        palette,
        font,
    );
    draw_header_icon_btn(
        pixmap,
        out_scale,
        hs,
        zones.close_btn,
        "✕",
        14.0 * hs,
        false,
        palette,
        font,
    );

    if zones.shortcut_count > 0 {
        draw_trackpad_shortcut_bar(
            pixmap,
            out_scale,
            zones,
            shortcuts,
            feedback,
            palette,
            font,
        );
    }

    // 主触控凹槽区
    let (px, py, pw, ph) = scale_rect(zones.pad_rect, out_scale);
    let pad_r = (11.0 * ts.clamp(0.70, 1.30)) * out_scale;
    let selecting = feedback.screenshot == Some(ScreenshotHint::Selecting);
    fill_rounded_rect(pixmap, px, py, pw, ph, pad_r, palette.surface_2);
    stroke_rounded_rect(
        pixmap,
        px,
        py,
        pw,
        ph,
        pad_r,
        if selecting { 1.5 } else { 0.95 } * out_scale,
        if selecting {
            palette.accent
        } else {
            palette.key_border
        },
    );
    if let Some(hint) = feedback.screenshot {
        draw_screenshot_hint(pixmap, (px, py, pw, ph), ts, out_scale, hint, palette, font);
    }

    // 实时手指触点光晕反馈
    if let Some((tx, ty)) = touch_indicator {
        let sx = tx * out_scale;
        let sy = ty * out_scale;
        fill_circle(pixmap, sx, sy, 14.0 * ts * out_scale, palette.accent.with_alpha(52));
        fill_circle(pixmap, sx, sy, 4.8 * ts * out_scale, palette.accent.with_alpha(205));
    }

    // 右侧极简滚轮槽（去除文字盒噪音，仅保留优雅刻度槽）
    let (sx, sy, sw, sh) = scale_rect(zones.scroll_rect, out_scale);
    let sc_r = (10.0 * ts.clamp(0.70, 1.30)) * out_scale;
    fill_rounded_rect(pixmap, sx, sy, sw, sh, sc_r, palette.surface_1);
    stroke_rounded_rect(
        pixmap,
        sx,
        sy,
        sw,
        sh,
        sc_r,
        0.9 * out_scale,
        palette.key_border,
    );
    let sc_cx = sx + sw * 0.5;
    for k in -2i32..=2 {
        let ky = sy + sh * 0.5 + (k as f32) * 16.0 * ts * out_scale;
        let hw = if k == 0 { 6.5 } else { 4.5 } * ts * out_scale;
        draw_line(
            pixmap,
            sc_cx - hw,
            ky,
            sc_cx + hw,
            ky,
            1.4 * out_scale,
            palette.fg_muted.with_alpha(if k == 0 { 135 } else { 80 }),
        );
    }

    // 底部三大微立体按键: [左键] [拖选锁定] [右键]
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
        if drag_locked { "拖选中…" } else { "拖选锁定" },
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

    draw_corner_resize_arc(pixmap, w, h, out_scale, resizing, palette);
}

// 只绘制在原有主触控区内，不拦截滑动和拖选。
fn draw_screenshot_hint(
    pixmap: &mut Pixmap,
    (x, y, w, h): (f32, f32, f32, f32),
    scale: f32,
    out_scale: f32,
    hint: ScreenshotHint,
    palette: &ResolvedPalette,
    font: &FontRenderer,
) {
    let unit = (scale.clamp(0.8, 1.35) * out_scale).min(h / 55.0);
    let cx = x + w * 0.5;
    let cy = y + h * 0.5;
    let copied = hint == ScreenshotHint::Copied;
    let (title, detail) = if copied {
        ("已复制到剪贴板", "按 ⌘V 粘贴")
    } else {
        ("按住左键拖动框选", "松开复制到剪贴板 · Esc 取消")
    };
    let show_icon = h >= 86.0 * unit;
    if show_icon {
        let iy = cy - 25.0 * unit;
        let color = if copied {
            palette.success
        } else {
            palette.accent
        };
        let mut line = |x1, y1, x2, y2| {
            draw_line(
                pixmap,
                cx + x1 * unit,
                iy + y1 * unit,
                cx + x2 * unit,
                iy + y2 * unit,
                2.0 * unit,
                color,
            );
        };
        if copied {
            line(-9.0, 0.0, -3.0, 6.0);
            line(-3.0, 6.0, 9.0, -6.0);
        } else {
            for (a, b) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                line(5.0 * a, 11.0 * b, 11.0 * a, 11.0 * b);
                line(11.0 * a, 11.0 * b, 11.0 * a, 5.0 * b);
            }
            line(-4.0, 0.0, 4.0, 0.0);
            line(0.0, -4.0, 0.0, 4.0);
        }
    }
    let title_y = cy + if show_icon { 6.0 } else { -11.0 } * unit;
    for (text, y, size, color) in [
        (title, title_y, 16.0, palette.fg),
        (detail, title_y + 22.0 * unit, 13.0, palette.fg_secondary),
    ] {
        font.draw_text_fitted(
            &mut pixmap.as_mut(),
            text,
            cx,
            y,
            size * unit,
            w - 14.0 * unit,
            color,
        );
    }
}

fn draw_trackpad_shortcut_bar(
    pixmap: &mut Pixmap,
    out_scale: f32,
    zones: &TrackpadZones,
    shortcuts: &[ContextActionItemConfig],
    feedback: TrackpadShortcutFeedback,
    palette: &ResolvedPalette,
    font: &FontRenderer,
) {
    let ts = zones.scale as f32;
    let frame @ (sx, sy, sw, sh) = scale_rect(zones.shortcut_frame(), out_scale);
    let inset = zones.shortcut_inset() as f32 * out_scale;
    let radius = sh * 0.5;
    fill_rounded_rect(
        pixmap,
        sx + out_scale,
        sy + 2.5 * out_scale,
        sw - 2.0 * out_scale,
        sh - 0.5 * out_scale,
        radius,
        palette.key_shadow,
    );
    draw_glass_frame_in(pixmap, frame, radius, out_scale, false, palette);

    let mut prev_plain_right = None;
    for (hit, rect) in zones.shortcut_buttons() {
        let (x, y, w, h) = scale_rect(rect, out_scale);
        let page_label;
        let mut pressed = feedback.pressed == Some(hit);
        let (label, style) = match hit {
            TrackpadHit::Shortcut(idx) => {
                let Some(item) = shortcuts.get(idx) else {
                    continue;
                };
                pressed |= feedback.screenshot == Some(ScreenshotHint::Selecting)
                    && item.action.trim() == "screenshot";
                (item.label.as_str(), AgentCardStyle::parse(&item.style))
            }
            TrackpadHit::NextShortcutPage => {
                page_label = format!("{}/{} ›", zones.shortcut_page + 1, zones.shortcut_pages());
                (page_label.as_str(), AgentCardStyle::Accent)
            }
            _ => continue,
        };
        let (bg, border, fg, _) = resolve_agent_card_colors(style, pressed, false, palette);
        if pressed || style != AgentCardStyle::Normal {
            prev_plain_right = None;
            let key_h = h - 2.0 * inset;
            let key_y = y + inset;
            fill_rounded_rect(pixmap, x, key_y, w, key_h, key_h * 0.5, bg);
            stroke_rounded_rect(pixmap, x, key_y, w, key_h, key_h * 0.5, 0.85 * out_scale, border);
        } else {
            if let Some(right) = prev_plain_right {
                let divider = (right + x) * 0.5;
                draw_line(
                    pixmap,
                    divider,
                    y + h * 0.28,
                    divider,
                    y + h * 0.72,
                    out_scale,
                    palette.fg_muted.with_alpha(80),
                );
            }
            prev_plain_right = Some(x + w);
        }
        let (label, size, _) = font.fit_label(
            label,
            14.0 * ts.clamp(0.75, 1.35) * out_scale,
            w - 6.0 * out_scale,
            false,
        );
        font.draw_centered_text(
            &mut pixmap.as_mut(),
            &label,
            x + w * 0.5,
            y + h * 0.51,
            size,
            fg,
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
    let btn_r = (9.5 * ts.clamp(0.72, 1.30)) * scale;
    let (bg, border, fg) = if active {
        (
            palette.accent.with_alpha(238),
            RgbaColor::new(0, 0, 0, 0),
            palette.accent_fg,
        )
    } else {
        (palette.surface_1, palette.key_border, palette.fg)
    };
    draw_elevated_surface(
        pixmap,
        bx,
        by,
        bw,
        bh,
        btn_r,
        scale,
        active,
        bg,
        border,
        palette.key_shadow,
    );
    let y_off = if active { 0.8 * scale } else { 0.0 };
    font.draw_centered_text(
        &mut pixmap.as_mut(),
        label,
        bx + bw * 0.5,
        by + y_off + bh * 0.51,
        14.0 * ts.clamp(0.72, 1.25) * scale,
        fg,
    );
}

/// 渲染悬浮可缩放 87 键虚拟键盘（含极简常用工具条、粘滞修饰键指示与右下角圆弧无级缩放角）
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
    _agent_active: bool,
    palette: &ResolvedPalette,
    font: &FontRenderer,
) {
    pixmap.fill(Color::TRANSPARENT);
    let w = (layout.width as f32) * out_scale;
    let h = (layout.height as f32) * out_scale;
    let ks = layout.scale * out_scale;
    let hs_logical = layout.scale.clamp(0.62, 1.26);

    // 1. 现代毛玻璃微渐变外框（去粗线框）
    let card_r = (15.0 * layout.scale.clamp(0.75, 1.25)) * out_scale;
    draw_glass_panel_frame(
        pixmap,
        w,
        h,
        card_r,
        out_scale,
        resizing || modifiers.has_any_active(),
        palette,
    );

    // 2. 统一三合一输入工作台顶栏
    let mod_summary = modifiers.active_summary();
    let pad_x_l = (11.0 * (layout.scale as f64)).round().max(6.0);
    draw_input_deck_header(
        pixmap,
        out_scale,
        hs_logical,
        pad_x_l,
        layout.header_h,
        ModeId::Keyboard,
        layout.switch_agent_btn,
        layout.switch_nine_grid_btn,
        None,
        layout.switch_mouse_btn,
        mouse_active,
        layout.settings_btn,
        layout.close_btn,
        if mod_summary.is_empty() {
            None
        } else {
            Some(mod_summary.as_str())
        },
        palette,
        font,
    );

    // 3. 轻量无粗框快捷工具条
    let sc_font_px = 12.5 * layout.scale.clamp(0.70, 1.40) * out_scale;
    for (idx, &rect) in layout.shortcut_rects.iter().enumerate() {
        let Some(sc) = shortcuts.get(idx) else {
            continue;
        };
        let (sx, sy, sw, sh) = scale_rect(rect, out_scale);
        let active = flashing_shortcut == Some(idx);
        let pill_r = (7.0 * layout.scale.clamp(0.72, 1.35)) * out_scale;
        let (bg, fg) = if active {
            (palette.accent.with_alpha(238), palette.accent_fg)
        } else {
            (palette.surface_2, palette.fg_secondary)
        };
        fill_rounded_rect(pixmap, sx, sy, sw, sh, pill_r, bg);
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

    // 4. 完整 87 键现代微立体无粗框键帽区
    let shift_active = modifiers.is_shift_active();
    let caps_on = modifiers.caps_locked;
    let upper_alpha = shift_active ^ caps_on;
    let key_r = (6.5 * layout.scale.clamp(0.70, 1.35)) * out_scale;

    for (idx, spec) in KEYS_87.iter().enumerate() {
        #[cfg(target_os = "macos")]
        let spec = modifiers.resolved_key(*spec);
        let (kx, ky, kw, kh) = scale_rect(layout.key_rects[idx], out_scale);
        let is_pressed = pressed_keys[idx];

        let (mod_held, mod_sticky) = match spec.kind {
            KeyKind::Modifier(mk) => modifiers.visual_state(mk),
            _ => (false, StickyState::Off),
        };
        let is_locked = mod_sticky == StickyState::Locked
            || (matches!(spec.kind, KeyKind::CapsLock) && caps_on);
        let is_oneshot = mod_held || mod_sticky == StickyState::OneShot;

        let (fill_col, border_col, primary_fg) = if is_pressed || is_locked {
            (
                palette.accent.with_alpha(240),
                RgbaColor::new(0, 0, 0, 0),
                palette.accent_fg,
            )
        } else if is_oneshot {
            (
                palette.accent.with_alpha(if palette.is_light { 34 } else { 52 }),
                palette.accent.with_alpha(150),
                palette.accent,
            )
        } else {
            let is_alpha_block = matches!(spec.kind, KeyKind::Alpha(_) | KeyKind::Dual)
                || spec.keycode == KEY_SPACE;
            let fill = if is_alpha_block {
                palette.surface_1
            } else {
                palette.surface_2
            };
            (fill, palette.key_border, palette.fg)
        };

        draw_elevated_surface(
            pixmap,
            kx,
            ky,
            kw,
            kh,
            key_r,
            out_scale,
            is_pressed,
            fill_col,
            border_col,
            palette.key_shadow,
        );
        let y_off = if is_pressed { 0.8 * out_scale } else { 0.0 };

        // CapsLock / 修饰键锁定与粘滞指示灯圆点
        if is_locked || is_oneshot {
            let led_col = if is_pressed || is_locked {
                palette.accent_fg
            } else {
                palette.accent
            };
            let led_r = (2.3 * layout.scale.clamp(0.75, 1.30)) * out_scale;
            fill_circle(
                pixmap,
                kx + kw - 5.5 * ks.max(out_scale * 0.75),
                ky + y_off + 5.5 * ks.max(out_scale * 0.75),
                led_r,
                led_col,
            );
        }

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
                    ky + y_off + kh * 0.50,
                    16.0 * ks,
                    kw * 0.84,
                    primary_fg,
                );
                if ch == 'f' || ch == 'j' {
                    let bar_w = 6.5 * ks;
                    let bar_y = ky + y_off + kh - 4.0 * ks.max(out_scale * 0.75);
                    let bar_col = if is_pressed {
                        palette.accent_fg.with_alpha(190)
                    } else {
                        palette.accent.with_alpha(165)
                    };
                    draw_line(
                        pixmap,
                        kx + kw * 0.5 - bar_w * 0.5,
                        bar_y,
                        kx + kw * 0.5 + bar_w * 0.5,
                        bar_y,
                        1.4 * out_scale,
                        bar_col,
                    );
                }
            }
            KeyKind::Dual => {
                let top_sym = spec.secondary.unwrap_or("");
                let (top_col, bot_col) = if is_pressed {
                    (palette.accent_fg.with_alpha(215), palette.accent_fg)
                } else if shift_active {
                    (palette.accent, palette.fg_muted)
                } else {
                    (palette.fg_muted, palette.fg)
                };
                font.draw_text_fitted(
                    &mut pixmap.as_mut(),
                    top_sym,
                    kx + kw * 0.5,
                    ky + y_off + kh * 0.29,
                    12.0 * ks,
                    kw * 0.82,
                    top_col,
                );
                font.draw_text_fitted(
                    &mut pixmap.as_mut(),
                    spec.primary,
                    kx + kw * 0.5,
                    ky + y_off + kh * 0.69,
                    14.0 * ks,
                    kw * 0.82,
                    bot_col,
                );
            }
            KeyKind::Function => {
                #[cfg(target_os = "macos")]
                {
                    let show_number = layout.scale >= 0.8;
                    if mac_function_keys::draw(
                        pixmap,
                        spec.keycode,
                        kx + kw * 0.5,
                        ky + y_off + kh * if show_number { 0.35 } else { 0.50 },
                        kh * if show_number { 0.58 } else { 0.76 },
                        primary_fg,
                    ) {
                        if show_number {
                            font.draw_text_fitted(
                                &mut pixmap.as_mut(),
                                spec.primary,
                                kx + kw * 0.5,
                                ky + y_off + kh * 0.80,
                                9.0 * ks,
                                kw * 0.84,
                                if is_pressed { primary_fg } else { palette.fg_secondary },
                            );
                        }
                        continue;
                    }
                }
                font.draw_text_fitted(
                    &mut pixmap.as_mut(),
                    spec.primary,
                    kx + kw * 0.5,
                    ky + y_off + kh * 0.51,
                    12.0 * ks,
                    kw - 5.0 * out_scale,
                    primary_fg,
                );
            }
            KeyKind::Action | KeyKind::Modifier(_) | KeyKind::CapsLock => {
                if spec.keycode == KEY_SPACE {
                    let sp_col = if is_pressed {
                        palette.accent_fg.with_alpha(220)
                    } else {
                        palette.fg_muted
                    };
                    let bar_w = (kw * 0.20).max(22.0 * out_scale);
                    draw_line(
                        pixmap,
                        kx + kw * 0.5 - bar_w * 0.5,
                        ky + y_off + kh * 0.54,
                        kx + kw * 0.5 + bar_w * 0.5,
                        ky + y_off + kh * 0.54,
                        1.8 * out_scale,
                        sp_col,
                    );
                } else {
                    let is_arrow = matches!(spec.primary, "↑" | "↓" | "←" | "→");
                    let base_px = if is_arrow { 15.0 * ks } else { 12.5 * ks };
                    font.draw_text_fitted(
                        &mut pixmap.as_mut(),
                        spec.primary,
                        kx + kw * 0.5,
                        ky + y_off + kh * 0.51,
                        base_px,
                        kw - 6.0 * out_scale,
                        primary_fg,
                    );
                }
            }
        }
    }

    draw_corner_resize_arc(pixmap, w, h, out_scale, resizing, palette);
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
    let pad = 1.4 * out_scale;
    let rx = bx + pad;
    let ry = by + pad;
    let rw = (bw - pad * 2.0).max(8.0);
    let rh = (bh - pad * 2.0).max(8.0);
    let bg = if active {
        palette.accent
    } else {
        palette.surface_1
    };
    let fg = if active {
        palette.accent_fg
    } else {
        palette.fg
    };
    fill_rounded_rect(pixmap, rx, ry, rw, rh, 7.5 * hs, bg);
    if !active {
        stroke_rounded_rect(
            pixmap,
            rx,
            ry,
            rw,
            rh,
            7.5 * hs,
            0.9 * out_scale,
            palette
                .fg
                .with_alpha(if palette.is_light { 34 } else { 24 }),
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

/// 渲染无传统按键、全区域可自定义的 AI Agent 键盘操控台（兼容标准签名）
#[allow(dead_code, clippy::too_many_arguments)]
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
    draw_agent_pad_ext(
        pixmap,
        out_scale,
        layout,
        pressed_cards,
        flashing_card,
        voice_flash,
        scroll_indicator_y,
        resizing,
        keyboard_active,
        mouse_active,
        false,
        palette,
        font,
    );
}

/// 渲染 AI Agent 操控台（支持所见即所得卡片直点编辑高亮态 `inline_edit_mode`）
#[allow(clippy::too_many_arguments)]
pub fn draw_agent_pad_ext(
    pixmap: &mut Pixmap,
    out_scale: f32,
    layout: &AgentPadLayout,
    pressed_cards: &[bool],
    flashing_card: Option<usize>,
    voice_flash: bool,
    scroll_indicator_y: Option<f32>,
    resizing: bool,
    _keyboard_active: bool,
    mouse_active: bool,
    inline_edit_mode: bool,
    palette: &ResolvedPalette,
    font: &FontRenderer,
) {
    pixmap.fill(Color::TRANSPARENT);
    let w = (layout.width as f32) * out_scale;
    let h = (layout.height as f32) * out_scale;
    let ks = layout.scale * out_scale;
    let hs_logical = layout.scale.clamp(0.62, 1.26);
    let hs = hs_logical * out_scale;

    // 1. 现代毛玻璃微渐变外框（去粗线框）
    let card_r = (16.0 * layout.scale.clamp(0.75, 1.25)) * out_scale;
    draw_glass_panel_frame(
        pixmap,
        w,
        h,
        card_r,
        out_scale,
        resizing || inline_edit_mode,
        palette,
    );

    // 2. 统一三合一输入工作台顶栏
    let pad_x_l = (10.0 * (layout.scale as f64)).round().max(6.0);
    draw_input_deck_header(
        pixmap,
        out_scale,
        hs_logical,
        pad_x_l,
        layout.header_h,
        ModeId::Agent,
        None,
        layout.switch_nine_grid_btn,
        layout.switch_keyboard_btn,
        layout.switch_mouse_btn,
        mouse_active,
        layout.settings_btn,
        layout.close_btn,
        if inline_edit_mode {
            Some("点卡编辑")
        } else {
            None
        },
        palette,
        font,
    );

    // 2b. 次级轻量工具条：预设胶囊 + 右侧「✎ 编辑 / ✓ 完成」
    for (idx, (name, rect)) in layout.profile_tabs.iter().enumerate() {
        let is_cur = idx == layout.active_profile_idx;
        let (px, py, pw, ph) = scale_rect(*rect, out_scale);
        let pr = ph * 0.46;
        if is_cur {
            fill_rounded_rect(
                pixmap,
                px,
                py,
                pw,
                ph,
                pr,
                palette.accent.with_alpha(if palette.is_light { 30 } else { 44 }),
            );
        }
        font.draw_text_fitted(
            &mut pixmap.as_mut(),
            name,
            px + pw * 0.5,
            py + ph * 0.51,
            12.0 * hs,
            pw - 8.0 * out_scale,
            if is_cur {
                palette.accent
            } else {
                palette.fg_secondary
            },
        );
    }

    if let Some(cfg_rect) = layout.config_btn {
        let (cx, cy, cw, ch) = scale_rect(cfg_rect, out_scale);
        let cr = ch * 0.46;
        let (bg, border, fg, lbl) = if inline_edit_mode {
            (
                palette.warning.with_alpha(42),
                palette.warning.with_alpha(190),
                palette.warning,
                "✓ 完成",
            )
        } else {
            (
                palette.surface_1,
                palette.key_border,
                palette.fg_secondary,
                "✎ 编辑",
            )
        };
        fill_rounded_rect(pixmap, cx, cy, cw, ch, cr, bg);
        stroke_rounded_rect(pixmap, cx, cy, cw, ch, cr, 0.95 * out_scale, border);
        font.draw_text_fitted(
            &mut pixmap.as_mut(),
            lbl,
            cx + cw * 0.5,
            cy + ch * 0.51,
            12.0 * hs,
            cw - 6.0 * out_scale,
            fg,
        );
    }

    // 3. 去嵌套线框化语义动作卡片（微立体沉降阴影 + 柔和语义填充）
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
        let is_hero = ch > 54.0 * out_scale && matches!(eff_style, AgentCardStyle::Success | AgentCardStyle::Primary);
        let (fill_col, border_col, main_fg, sub_fg) =
            resolve_agent_card_colors(eff_style, active, is_hero, palette);

        draw_elevated_surface(
            pixmap,
            cx,
            cy,
            cw,
            ch,
            item_r,
            out_scale,
            active,
            fill_col,
            if inline_edit_mode {
                palette.warning.with_alpha(150)
            } else {
                border_col
            },
            palette.key_shadow,
        );
        let y_off = if active { 0.8 * out_scale } else { 0.0 };

        let disp_label = if voice_lit {
            "🔴 正在说话"
        } else {
            card.label.as_str()
        };
        let disp_sub = if voice_lit && !card.sub.is_empty() {
            "松开或再点结束"
        } else {
            card.sub.as_str()
        };

        if disp_sub.is_empty() {
            let base_px = if ch > 54.0 * out_scale {
                15.0 * ks
            } else {
                13.5 * ks
            };
            font.draw_text_fitted(
                &mut pixmap.as_mut(),
                disp_label,
                cx + cw * 0.5,
                cy + y_off + ch * 0.51,
                base_px,
                cw - 10.0 * out_scale,
                main_fg,
            );
        } else {
            let main_px = if ch > 60.0 * out_scale {
                15.0 * ks
            } else {
                13.5 * ks
            };
            let sub_px = 11.0 * ks;
            font.draw_text_fitted(
                &mut pixmap.as_mut(),
                disp_label,
                cx + cw * 0.5,
                cy + y_off + ch * 0.35,
                main_px,
                cw - 10.0 * out_scale,
                main_fg,
            );
            font.draw_text_fitted(
                &mut pixmap.as_mut(),
                disp_sub,
                cx + cw * 0.5,
                cy + y_off + ch * 0.73,
                sub_px,
                cw - 10.0 * out_scale,
                sub_fg,
            );
        }

        if inline_edit_mode {
            font.draw_centered_text(
                &mut pixmap.as_mut(),
                "✎",
                cx + cw - 8.5 * out_scale,
                cy + 8.5 * out_scale,
                9.5 * out_scale,
                palette.warning,
            );
        }
    }

    // 4. 右侧极简 Diff 滚轮槽
    if let Some(sr) = layout.scroll_rect {
        let (sx, sy, sw, sh) = scale_rect(sr, out_scale);
        let strip_r = (10.0 * layout.scale.clamp(0.75, 1.30)) * out_scale;
        fill_rounded_rect(pixmap, sx, sy, sw, sh, strip_r, palette.surface_1);
        stroke_rounded_rect(
            pixmap,
            sx,
            sy,
            sw,
            sh,
            strip_r,
            0.9 * out_scale,
            palette.key_border,
        );
        let sc_cx = sx + sw * 0.5;
        if !layout.scroll_label.is_empty() {
            font.draw_text_fitted(
                &mut pixmap.as_mut(),
                &layout.scroll_label,
                sc_cx,
                sy + 14.0 * ks.clamp(0.80 * out_scale, 1.35 * out_scale),
                11.0 * ks.clamp(0.78 * out_scale, 1.35 * out_scale),
                sw - 4.0 * out_scale,
                palette.fg_muted,
            );
        }
        for k in -3i32..=3 {
            let ky =
                sy + sh * 0.54 + (k as f32) * 15.0 * ks.clamp(0.75 * out_scale, 1.35 * out_scale);
            if ky > sy + 24.0 * out_scale && ky < sy + sh - 10.0 * out_scale {
                let half_tick = if k == 0 { 6.5 } else { 4.2 } * out_scale;
                draw_line(
                    pixmap,
                    sc_cx - half_tick,
                    ky,
                    sc_cx + half_tick,
                    ky,
                    1.35 * out_scale,
                    palette.fg_muted.with_alpha(if k == 0 { 130 } else { 75 }),
                );
            }
        }
        if let Some(ind_ly) = scroll_indicator_y {
            let iy = (ind_ly * out_scale).clamp(sy + 12.0 * out_scale, sy + sh - 12.0 * out_scale);
            fill_circle(pixmap, sc_cx, iy, 10.5 * out_scale, palette.accent.with_alpha(52));
            fill_circle(pixmap, sc_cx, iy, 4.2 * out_scale, palette.accent.with_alpha(210));
        }
    }

    draw_corner_resize_arc(pixmap, w, h, out_scale, resizing, palette);
}

fn resolve_agent_card_colors(
    style: AgentCardStyle,
    active: bool,
    is_hero: bool,
    palette: &ResolvedPalette,
) -> (RgbaColor, RgbaColor, RgbaColor, RgbaColor) {
    if active {
        let fill = match style {
            AgentCardStyle::Success => palette.success.with_alpha(242),
            AgentCardStyle::Danger => palette.danger.with_alpha(242),
            AgentCardStyle::Warning => palette.warning.with_alpha(242),
            _ => palette.accent.with_alpha(242),
        };
        let ink = fill.contrasting_text();
        return (fill, RgbaColor::new(0, 0, 0, 0), ink, ink.with_alpha(210));
    }

    if is_hero {
        let fill = if style == AgentCardStyle::Success {
            palette.success
        } else {
            palette.accent
        };
        let ink = fill.contrasting_text();
        return (fill, RgbaColor::new(0, 0, 0, 0), ink, ink.with_alpha(230));
    }

    let soft_a = if palette.is_light { 26 } else { 36 };
    match style {
        AgentCardStyle::Success => (
            palette.success.with_alpha(soft_a),
            palette.success.with_alpha(75),
            palette.fg,
            palette.success,
        ),
        AgentCardStyle::Danger => (
            palette.danger.with_alpha(soft_a),
            palette.danger.with_alpha(72),
            palette.danger,
            palette.danger.with_alpha(205),
        ),
        AgentCardStyle::Warning => (
            palette.warning.with_alpha(soft_a),
            palette.warning.with_alpha(72),
            palette.warning,
            palette.warning.with_alpha(205),
        ),
        AgentCardStyle::Primary => (
            palette.accent.with_alpha(soft_a + 10),
            palette.accent.with_alpha(95),
            palette.fg,
            palette.accent,
        ),
        AgentCardStyle::Accent => (
            palette.accent.with_alpha(soft_a.saturating_sub(6)),
            palette.key_border,
            palette.fg,
            palette.fg_secondary,
        ),
        AgentCardStyle::Normal => (
            palette.surface_1,
            palette.key_border,
            palette.fg,
            palette.fg_muted,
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

    // 1. 现代毛玻璃外框
    let card_r = (16.0 * s.clamp(0.75, 1.25)) * out_scale;
    draw_glass_panel_frame(pixmap, w, h, card_r, out_scale, true, palette);

    // 2. 极简编辑顶栏
    let header_h = cfg_layout.header_h as f32 * out_scale;
    let grip_x = 11.0 * hs;
    let grip_w = 18.0 * hs;
    fill_rounded_rect(
        pixmap,
        grip_x,
        header_h * 0.5 - 1.8 * out_scale,
        grip_w,
        3.6 * out_scale,
        1.8 * out_scale,
        palette.fg_muted.with_alpha(125),
    );
    let title_left = grip_x + grip_w + 10.0 * out_scale;
    let controls_left = agent_layout
        .switch_mouse_btn
        .or(agent_layout.settings_btn)
        .unwrap_or(agent_layout.close_btn)
        .0 as f32
        * out_scale;
    let title_w = (controls_left - 6.0 * out_scale - title_left).max(30.0);
    let title_txt = if state
        .saved_flash_until
        .map(|t| std::time::Instant::now() < t)
        .unwrap_or(false)
    {
        "Agent 卡片与分区 · 已保存 ✓"
    } else {
        "Agent 卡片与分区"
    };
    let _ = (keyboard_active, voice_flash);
    font.draw_left_text_fitted(
        &mut pixmap.as_mut(),
        title_txt,
        title_left,
        header_h * 0.51,
        14.0 * hs,
        title_w,
        palette.accent,
    );

    if let Some(r) = agent_layout.switch_mouse_btn {
        draw_header_icon_btn(
            pixmap,
            out_scale,
            hs,
            r,
            "🖱",
            16.0 * hs,
            mouse_active,
            palette,
            font,
        );
    }
    if let Some(r) = agent_layout.settings_btn {
        draw_header_icon_btn(
            pixmap,
            out_scale,
            hs,
            r,
            "⚙",
            16.0 * hs,
            false,
            palette,
            font,
        );
    }
    draw_header_icon_btn(
        pixmap,
        out_scale,
        hs,
        agent_layout.close_btn,
        "✕",
        12.0 * hs,
        false,
        palette,
        font,
    );

    let field_font = (12.5 * ss).clamp(7.0 * out_scale, 22.0 * out_scale);
    let chip_font = (12.0 * ss).clamp(6.5 * out_scale, 20.0 * out_scale);
    let label_font = (12.0 * ss).clamp(6.5 * out_scale, 20.0 * out_scale);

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
        ss,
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
        draw_header_chip(
            pixmap, out_scale, ss, *r, label, chip_font, active, palette, font,
        );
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
        palette.accent_fg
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
    draw_header_chip(
        pixmap,
        out_scale,
        ss,
        cfg_layout.prev_profile,
        "◀",
        chip_font,
        false,
        palette,
        font,
    );
    draw_header_chip(
        pixmap,
        out_scale,
        ss,
        cfg_layout.next_profile,
        "▶",
        chip_font,
        false,
        palette,
        font,
    );
    draw_header_chip(
        pixmap,
        out_scale,
        ss,
        cfg_layout.add_profile,
        "+",
        chip_font,
        false,
        palette,
        font,
    );
    draw_header_chip(
        pixmap,
        out_scale,
        ss,
        cfg_layout.del_profile,
        "×",
        chip_font,
        false,
        palette,
        font,
    );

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
            ss,
            *r,
            &label,
            chip_font,
            state.zone_sel == *sel,
            palette,
            font,
        );
    }
    draw_header_chip(
        pixmap,
        out_scale,
        ss,
        cfg_layout.add_zone,
        "+分区",
        chip_font,
        false,
        palette,
        font,
    );
    draw_header_chip(
        pixmap,
        out_scale,
        ss,
        cfg_layout.del_zone,
        "删整区",
        chip_font,
        false,
        palette,
        font,
    );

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
        palette.surface_1,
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
        "选择卡片，在右侧编辑",
        lx + lw * 0.5,
        ly + header_h_card * 0.50,
        (11.0 * ss).clamp(6.2 * out_scale, 18.0 * out_scale),
        lw - 8.0 * out_scale,
        palette.fg_secondary,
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
            palette.accent.with_alpha(36)
        } else {
            palette.surface_2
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
            pixmap, out_scale, ss, r, label, chip_font, active, palette, font,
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
    fill_rounded_rect(pixmap, pnx, pny, pnw, pnh, panel_r, palette.surface_1);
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
            pixmap, out_scale, ss, *r, label, chip_font, active, palette, font,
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
    let param_font = (11.5 * ss).clamp(6.3 * out_scale, 19.0 * out_scale);
    let (smx, smy, smw, smh) = scale_rect(cfg_layout.span_minus, out_scale);
    draw_header_chip(
        pixmap,
        out_scale,
        ss,
        cfg_layout.span_minus,
        "−",
        chip_font,
        false,
        palette,
        font,
    );
    let (spx, _, _, _) = scale_rect(cfg_layout.span_plus, out_scale);
    draw_header_chip(
        pixmap,
        out_scale,
        ss,
        cfg_layout.span_plus,
        "+",
        chip_font,
        false,
        palette,
        font,
    );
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
    draw_header_chip(
        pixmap,
        out_scale,
        ss,
        cfg_layout.weight_minus,
        "−",
        chip_font,
        false,
        palette,
        font,
    );
    let (wpx, _, _, _) = scale_rect(cfg_layout.weight_plus, out_scale);
    draw_header_chip(
        pixmap,
        out_scale,
        ss,
        cfg_layout.weight_plus,
        "+",
        chip_font,
        false,
        palette,
        font,
    );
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
        ss,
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
        ss,
        cfg_layout.undo_btn,
        "撤销",
        12.0 * ss,
        state.undo_snapshot.is_some(),
        palette,
        font,
    );
    draw_header_chip(
        pixmap,
        out_scale,
        ss,
        cfg_layout.reset_profile_btn,
        "恢复预设",
        12.0 * ss,
        false,
        palette,
        font,
    );
    draw_header_chip(
        pixmap,
        out_scale,
        ss,
        cfg_layout.done_btn,
        "完成并返回键盘",
        12.5 * ss,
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
    fill_rounded_rect(pixmap, fx, fy, fw, fh, r, palette.surface_2);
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
        palette.fg_secondary,
    );
    let vx = fx + title_w + 3.0 * out_scale;
    let vw = (fw - title_w - 6.0 * out_scale).max(10.0);
    let shown = if editing {
        format!("{}|", value)
    } else if value.is_empty() {
        "（空）".to_string()
    } else {
        value.to_string()
    };
    font.draw_field_text(
        &mut pixmap.as_mut(),
        &shown,
        vx + 3.0 * out_scale,
        fy + fh * 0.5,
        font_px,
        vw - 8.0 * out_scale,
        palette.fg,
        editing,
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
    let (fill, border, fg, _) = resolve_agent_card_colors(style, active, false, palette);
    let r = 6.5 * s * out_scale;
    fill_rounded_rect(pixmap, rx, ry, rw, rh, r, fill);
    stroke_rounded_rect(
        pixmap,
        rx,
        ry,
        rw,
        rh,
        r,
        (if active { 1.3 } else { 1.0 }) * out_scale,
        border,
    );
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
// 扁平化五分组偏好设置中心（GestureGear 2.0）
// 左侧固定 5 大分类：外观与浮球 / 圆环与情境 / 输入与 Agent / 触控与小白条 / 更新与关于
// ============================================================================

pub const SETTINGS_BASE_W: f64 = 856.0;
pub const SETTINGS_BASE_H: f64 = 600.0;
pub const SETTINGS_NAV_VISIBLE_ROWS: usize = 6;
pub const SETTINGS_ACTIVE_VISIBLE_ROWS: usize = 6;
pub const SETTINGS_LIB_VISIBLE_ROWS: usize = 6;
pub const SETTINGS_NOTES_VISIBLE_ROWS: usize = 8;

// Logical sizes, before the window and display scale factors.
const SETTINGS_TITLE: f32 = 15.0;
const SETTINGS_CONTROL: f32 = 13.0;
const SETTINGS_DETAIL: f32 = 12.5;
const SETTINGS_CAPTION: f32 = 11.5;

pub const THEME_PRESETS: [(&str, &str); 5] = [
    ("auto", "跟随系统"),
    ("obsidian", "曜石"),
    ("daylight", "晨雾"),
    ("titanium", "钛灰"),
    ("ember", "暖珀"),
];

const SETTINGS_ACTION_TEMPLATES: [(&str, &str, bool); 8] = [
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

const GLOBAL_RING_EXTRA_CANDIDATES: &[ActionCandidate] = &[
    ActionCandidate {
        action: "layouts",
        label: "🎛 布局菜单",
        desc: "展开工作台面板与同屏组合预设",
        style: CapsuleActionStyle::Primary,
        default_on: true,
    },
    ActionCandidate {
        action: "layout:agent",
        label: "✦ 展开 Agent",
        desc: "直接展开 AI Agent 操控台",
        style: CapsuleActionStyle::Accent,
        default_on: false,
    },
    ActionCandidate {
        action: "layout:nine_grid",
        label: "🔤 九宫格",
        desc: "直接展开 T9 中英九宫格输入法",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "layout:keyboard",
        label: "⌨ 全键盘",
        desc: "直接展开 87 键虚拟全键盘",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "layout:mouse",
        label: "🖱 触控板",
        desc: "直接展开独立虚拟触控板",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "right_click",
        label: "右键点击",
        desc: "在当前光标位置发送鼠标右键点击",
        style: CapsuleActionStyle::Normal,
        default_on: true,
    },
    ActionCandidate {
        action: "mission_control",
        label: "🗂 调度中心",
        desc: "呼出系统原生 Mission Control 调度中心",
        style: CapsuleActionStyle::Accent,
        default_on: true,
    },
    ActionCandidate {
        action: "settings",
        label: "⚙ 偏好设置",
        desc: "打开 GestureGear 偏好设置中心",
        style: CapsuleActionStyle::Normal,
        default_on: true,
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsNavTarget {
    /// 1. 🎨 外观与浮球
    General,
    /// 2. ◎ 圆环与情境 -> 全局快捷圆环（对应 `config.radial.items`）
    GlobalRing,
    /// 3. ⌨ 输入与 Agent
    InputDeck,
    /// 4. 🖱 触控与小白条
    EdgeGestures,
    /// 触控与小白条 → 快捷栏
    TrackpadShortcuts,
    /// 5. ↑ 更新与关于
    Updates,
    /// 2B. ◎ 圆环与情境 -> 内置情境场景（0..=6 为访达 7 细分场景，7=文本，8=输入框，9=窗口）
    BuiltinScene(usize),
    /// 2C. ◎ 圆环与情境 -> 按应用定制场景
    AppScene(usize),
}

impl SettingsNavTarget {
    pub fn action_templates(self) -> &'static [(&'static str, &'static str, bool); 8] {
        if self == Self::TrackpadShortcuts {
            &[
                ("快捷键", "key:", true),
                ("外部命令", "exec:", true),
                ("发文本↵", "submit:", true),
                ("填草稿", "draft:", true),
                ("Esc", "key:ESC", false),
                ("Tab", "key:TAB", false),
                ("退格", "key:BACKSPACE", false),
                ("回车", "key:ENTER", false),
            ]
        } else {
            &SETTINGS_ACTION_TEMPLATES
        }
    }

    pub fn has_action_editor(self) -> bool {
        self.is_context_family() || self == Self::TrackpadShortcuts
    }

    pub fn is_context_family(self) -> bool {
        matches!(
            self,
            Self::GlobalRing | Self::BuiltinScene(_) | Self::AppScene(_)
        )
    }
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
    pub autostart_state: AutostartState,
    pub autostart_error: Option<String>,
    pub nine_grid_open: bool,
    pub edge_cfg: EdgeGestureConfig,
    // GestureGear 2.0 新增扁平化视图绑定状态
    pub theme_preset: String,
    pub global_transparency_percent: u8,
    pub panel_alpha: f32,
    pub ball_diameter: u32,
    pub global_radial_items: Vec<RadialItemConfig>,
    pub radial_text_direction: RadialTextDirection,
    pub last_finder_scene_idx: usize,
    pub t9_default_en: bool,
    pub t9_flick_num: bool,
    pub trackpad: TrackpadConfig,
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
            autostart_state: AutostartState::Disabled,
            autostart_error: None,
            nine_grid_open: false,
            edge_cfg: EdgeGestureConfig::default(),
            theme_preset: "auto".into(),
            global_transparency_percent: 0,
            panel_alpha: 0.91,
            ball_diameter: 54,
            global_radial_items: crate::config::RadialConfig::default().items,
            radial_text_direction: RadialTextDirection::Radial,
            last_finder_scene_idx: 0,
            t9_default_en: false,
            t9_flick_num: true,
            trackpad: TrackpadConfig::default(),
        }
    }
}

impl SettingsCenterViewState {
    pub fn clamp_for_config(&mut self, cfg: &SmartContextConfig) {
        if let SettingsNavTarget::BuiltinScene(idx) = self.nav {
            let clamped = idx.min(ALL_CONTEXT_SCENES.len() - 1);
            self.nav = SettingsNavTarget::BuiltinScene(clamped);
            if clamped < 7 {
                self.last_finder_scene_idx = clamped;
            }
        } else if let SettingsNavTarget::AppScene(idx) = self.nav {
            if cfg.app_scenes.is_empty() {
                self.nav = SettingsNavTarget::GlobalRing;
            } else if idx >= cfg.app_scenes.len() {
                self.nav = SettingsNavTarget::AppScene(cfg.app_scenes.len() - 1);
            }
        }
        self.last_finder_scene_idx = self.last_finder_scene_idx.min(6);

        let max_app_scroll = cfg
            .app_scenes
            .len()
            .saturating_sub(SETTINGS_NAV_VISIBLE_ROWS);
        self.nav_scroll = self.nav_scroll.min(max_app_scroll);

        let active_len = settings_active_items_for_view(cfg, self).len();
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
        if let SettingsNavTarget::BuiltinScene(i) = self.nav {
            if i < 7 {
                self.last_finder_scene_idx = i;
            }
        } else if let SettingsNavTarget::AppScene(i) = self.nav {
            if i < self.nav_scroll {
                self.nav_scroll = i;
            } else if i >= self.nav_scroll + SETTINGS_NAV_VISIBLE_ROWS {
                self.nav_scroll = i + 1 - SETTINGS_NAV_VISIBLE_ROWS;
            }
        }
        self.clamp_for_config(cfg);
    }

    pub fn ensure_selected_active_visible(&mut self, cfg: &SmartContextConfig) {
        let active_len = settings_active_items_for_view(cfg, self).len();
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

pub fn settings_active_items_for_view(
    cfg: &SmartContextConfig,
    view: &SettingsCenterViewState,
) -> Vec<ContextActionItemConfig> {
    match view.nav {
        SettingsNavTarget::TrackpadShortcuts => view.trackpad.shortcuts.clone(),
        SettingsNavTarget::GlobalRing => view
            .global_radial_items
            .iter()
            .map(|it| ContextActionItemConfig::new(it.label.clone(), it.action.clone(), "normal"))
            .collect(),
        _ => settings_active_items_for_nav(cfg, view.nav),
    }
}

pub fn settings_active_items_for_nav(
    cfg: &SmartContextConfig,
    nav: SettingsNavTarget,
) -> Vec<ContextActionItemConfig> {
    match nav {
        SettingsNavTarget::General
        | SettingsNavTarget::GlobalRing
        | SettingsNavTarget::InputDeck
        | SettingsNavTarget::EdgeGestures
        | SettingsNavTarget::TrackpadShortcuts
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
        SettingsNavTarget::TrackpadShortcuts => DEFAULT_TRACKPAD_SHORTCUTS
            .into_iter()
            .chain([
                ("撤销", "undo", "normal"),
                ("重做", "redo", "normal"),
                ("剪切", "cut", "normal"),
                ("全选", "select_all", "normal"),
                ("退格", "key:BACKSPACE", "normal"),
                ("Tab", "key:TAB", "normal"),
                ("空格", "key:SPACE", "normal"),
                ("保存", "save", "normal"),
                ("查找", "find", "normal"),
            ])
            .map(|(label, action, style)| ActionCandidate {
                label,
                action,
                desc: match action {
                    "screenshot" if cfg!(target_os = "macos") => "选区复制到剪贴板 · ⌃⇧⌘4",
                    "screenshot" => "系统截图键 · Print",
                    _ => action,
                },
                style: CapsuleActionStyle::from_config_str(style),
                default_on: false,
            })
            .collect(),
        SettingsNavTarget::General
        | SettingsNavTarget::InputDeck
        | SettingsNavTarget::EdgeGestures
        | SettingsNavTarget::Updates => Vec::new(),
        SettingsNavTarget::GlobalRing => {
            let mut out = Vec::from(GLOBAL_RING_EXTRA_CANDIDATES);
            for cand in library_candidates_for_app_scene() {
                if !out.iter().any(|c| c.action == cand.action) {
                    out.push(cand);
                }
            }
            out
        }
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
    // 左侧 5 大分组导航 + 场景子胶囊切换
    SelectNav(SettingsNavTarget),
    NavScrollPrev,
    NavScrollNext,
    AddAppScene,
    // 1. 外观与浮球页（General）
    SelectThemePreset(usize),
    TransparencySlider(u8),
    ResetTransparency,
    PanelAlphaOut,
    PanelAlphaIn,
    BallSizeOut,
    BallSizeIn,
    ToggleMousePanel,
    ToggleNineGridPanel,
    ToggleKeyboardPanel,
    ToggleAgentPanel,
    RetileLayout,
    AutostartOn,
    AutostartOff,
    RestoreOn,
    RestoreOff,
    TapRing,
    TapLast,
    TapCycle,
    ToggleHideBall,
    ResetAllPositions,
    QuitApp,
    // 2. 圆环与情境页顶栏（GlobalRing / BuiltinScene / AppScene）
    ToggleSmartContext,
    TriggerCalm,
    TriggerPill,
    TriggerAuto,
    RadialTextHorizontal,
    RadialTextRadial,
    RadialTextTangent,
    SmartContextPosBall,
    SmartContextPosCursor,
    ContextScaleOut,
    ContextScaleReset,
    ContextScaleIn,
    // 3. 输入与 Agent 页（InputDeck）
    T9LangZh,
    T9LangEn,
    ToggleT9FlickNumber,
    VoiceModeHold,
    VoiceModeTap,
    VoiceCyclePreset,
    VoiceToggleCapture,
    OpenAgentConfig,
    // 4. 触控与小白条页（EdgeGestures）
    TrackpadSensOut,
    TrackpadSensIn,
    ToggleTrackpadNaturalScroll,
    ToggleTrackpadVoiceBtn,
    TrackpadLocatorBeaconAndHalo,
    TrackpadLocatorBeaconOnly,
    TrackpadLocatorOff,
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
    EdgeScopeAll,
    EdgeScopeExternal,
    EdgeScopePrimary,
    EdgeInputAll,
    EdgeInputTouchOnly,
    EdgeFsSingle,
    EdgeFsDouble,
    // 5. 更新与关于页（Updates）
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
    // 左栏：已启用轮盘扇区列表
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
    // 左侧固定 5 大分类导航（零滚动）
    pub sidebar_rect: (f64, f64, f64, f64),
    pub nav_general_btn: (f64, f64, f64, f64),
    pub nav_context_btn: (f64, f64, f64, f64),
    pub nav_input_btn: (f64, f64, f64, f64),
    pub nav_edge_btn: (f64, f64, f64, f64),
    pub nav_updates_btn: (f64, f64, f64, f64),
    // 右侧主区域分割坐标
    pub right_pane_x: f64,
    pub right_pane_w: f64,
    pub detail_col_x: f64,
    pub gen_label_x: f64,
    pub gen_row_h: f64,
    pub gen_note_y: f64,
    // 1. 外观与浮球页控件（General）
    pub theme_preset_btns: [(f64, f64, f64, f64); 5],
    pub transparency_slider: (f64, f64, f64, f64),
    pub transparency_val_rect: (f64, f64, f64, f64),
    pub transparency_reset_btn: (f64, f64, f64, f64),
    pub alpha_out_btn: (f64, f64, f64, f64),
    pub alpha_val_rect: (f64, f64, f64, f64),
    pub alpha_in_btn: (f64, f64, f64, f64),
    pub ball_size_out_btn: (f64, f64, f64, f64),
    pub ball_size_val_rect: (f64, f64, f64, f64),
    pub ball_size_in_btn: (f64, f64, f64, f64),
    pub toggle_mouse: (f64, f64, f64, f64),
    pub toggle_nine_grid: (f64, f64, f64, f64),
    pub toggle_kb: (f64, f64, f64, f64),
    pub toggle_agent: (f64, f64, f64, f64),
    pub retile_btn: (f64, f64, f64, f64),
    pub autostart_on: (f64, f64, f64, f64),
    pub autostart_off: (f64, f64, f64, f64),
    pub restore_on: (f64, f64, f64, f64),
    pub restore_off: (f64, f64, f64, f64),
    pub tap_ring: (f64, f64, f64, f64),
    pub tap_last: (f64, f64, f64, f64),
    pub tap_cycle: (f64, f64, f64, f64),
    pub hide_ball_btn: (f64, f64, f64, f64),
    pub reset_pos_btn: (f64, f64, f64, f64),
    pub quit_btn: (f64, f64, f64, f64),
    // 2. 圆环与情境页顶栏 + 横向折叠场景胶囊条
    pub ctx_top_card_rect: (f64, f64, f64, f64),
    pub smart_ctx_toggle: (f64, f64, f64, f64),
    pub trigger_calm_btn: (f64, f64, f64, f64),
    pub trigger_pill_btn: (f64, f64, f64, f64),
    pub trigger_auto_btn: (f64, f64, f64, f64),
    pub radial_text_horiz_btn: (f64, f64, f64, f64),
    pub radial_text_radial_btn: (f64, f64, f64, f64),
    pub radial_text_tangent_btn: (f64, f64, f64, f64),
    pub smart_ctx_pos_ball: (f64, f64, f64, f64),
    pub smart_ctx_pos_cursor: (f64, f64, f64, f64),
    pub ctx_scale_out: (f64, f64, f64, f64),
    pub ctx_scale_reset: (f64, f64, f64, f64),
    pub ctx_scale_in: (f64, f64, f64, f64),
    pub scene_cat_pills: [(SettingsNavTarget, (f64, f64, f64, f64)); 6],
    pub add_app_scene_btn: (f64, f64, f64, f64),
    pub nav_scene_rows: Vec<(SettingsNavTarget, (f64, f64, f64, f64))>,
    pub nav_scroll_prev: (f64, f64, f64, f64),
    pub nav_scroll_next: (f64, f64, f64, f64),
    // 3. 输入与 Agent 页控件（InputDeck）
    pub input_deck_agent_btn: (f64, f64, f64, f64),
    pub input_deck_t9_btn: (f64, f64, f64, f64),
    pub input_deck_kb_btn: (f64, f64, f64, f64),
    pub t9_lang_zh_btn: (f64, f64, f64, f64),
    pub t9_lang_en_btn: (f64, f64, f64, f64),
    pub t9_flick_on_btn: (f64, f64, f64, f64),
    pub t9_flick_off_btn: (f64, f64, f64, f64),
    pub voice_mode_hold_btn: (f64, f64, f64, f64),
    pub voice_mode_tap_btn: (f64, f64, f64, f64),
    pub voice_preset_btn: (f64, f64, f64, f64),
    pub voice_capture_btn: (f64, f64, f64, f64),
    pub agent_config_btn: (f64, f64, f64, f64),
    // 4. 触控与小白条页控件（EdgeGestures）
    pub tp_sens_out_btn: (f64, f64, f64, f64),
    pub tp_sens_val_rect: (f64, f64, f64, f64),
    pub tp_sens_in_btn: (f64, f64, f64, f64),
    pub tp_natural_btn: (f64, f64, f64, f64),
    pub tp_voice_btn: (f64, f64, f64, f64),
    pub tp_shortcuts_btn: (f64, f64, f64, f64),
    pub tp_locator_full_btn: (f64, f64, f64, f64),
    pub tp_locator_beacon_btn: (f64, f64, f64, f64),
    pub tp_locator_off_btn: (f64, f64, f64, f64),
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
    pub edge_scope_all_btn: (f64, f64, f64, f64),
    pub edge_scope_ext_btn: (f64, f64, f64, f64),
    pub edge_scope_pri_btn: (f64, f64, f64, f64),
    pub edge_input_all_btn: (f64, f64, f64, f64),
    pub edge_input_touch_btn: (f64, f64, f64, f64),
    pub edge_fs_single_btn: (f64, f64, f64, f64),
    pub edge_fs_double_btn: (f64, f64, f64, f64),
    // 5. 更新与关于页控件（Updates）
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
    // 场景配置页双栏扇区编辑器几何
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
            .clamp(440.0 / SETTINGS_BASE_W, 1.0);
        let width = (SETTINGS_BASE_W * s).round().max(440.0);
        let height = (SETTINGS_BASE_H * s).round().max(320.0);
        let header_h = (46.0 * s).round().max(26.0);
        let pad = (12.0 * s).round().max(7.0);

        let close_w = (34.0 * s).round().max(20.0);
        let close_h = (30.0 * s).round().max(18.0);
        let close_btn = (
            width - (10.0 * s).max(5.0) - close_w,
            ((header_h - close_h) * 0.5).max(2.0),
            close_w,
            close_h,
        );

        // 1. 左侧固定 5 大分类侧边栏（零滚动）
        let sidebar_w = (184.0 * s).round().max(100.0);
        let body_y = header_h + (6.0 * s).max(3.0);
        let body_h = (height - body_y - pad).max(200.0);
        let sidebar_rect = (pad, body_y, sidebar_w, body_h);
        let sb_inner_x = pad + (7.0 * s).max(4.0);
        let sb_inner_w = (sidebar_w - (14.0 * s).max(8.0)).max(76.0);
        let nav_btn_h = (42.0 * s).max(24.0);
        let nav_gap = (6.0 * s).max(3.5);
        let nav_y0 = body_y + (8.0 * s).max(4.5);

        let nav_general_btn = (sb_inner_x, nav_y0, sb_inner_w, nav_btn_h);
        let nav_context_btn = (
            sb_inner_x,
            nav_general_btn.1 + nav_btn_h + nav_gap,
            sb_inner_w,
            nav_btn_h,
        );
        let nav_input_btn = (
            sb_inner_x,
            nav_context_btn.1 + nav_btn_h + nav_gap,
            sb_inner_w,
            nav_btn_h,
        );
        let nav_edge_btn = (
            sb_inner_x,
            nav_input_btn.1 + nav_btn_h + nav_gap,
            sb_inner_w,
            nav_btn_h,
        );
        let nav_updates_btn = (
            sb_inner_x,
            nav_edge_btn.1 + nav_btn_h + nav_gap,
            sb_inner_w,
            nav_btn_h,
        );

        // 2. 右侧主内容区
        let right_pane_x = pad + sidebar_w + (12.0 * s).max(6.0);
        let right_pane_w = (width - right_pane_x - pad).max(230.0);
        let right_edge = right_pane_x + right_pane_w;
        let gap = (6.0 * s).max(3.5);
        let gap_std = (8.0 * s).max(4.5);
        let gen_right = right_edge - (13.0 * s).max(5.0);
        let gen_label_x = right_pane_x + (16.0 * s).max(6.0);

        // 外观与输入页底部预留一行提示。触控与小白条页包含触控板与指针定位共九行。
        let (row_count, footer_h) = match view.nav {
            SettingsNavTarget::General => (8.0, 28.0 * s),
            SettingsNavTarget::InputDeck => (6.0, 40.0 * s),
            SettingsNavTarget::EdgeGestures => (9.0, 0.0),
            _ => (8.0, 0.0),
        };
        let gen_step = (body_h - footer_h + gap_std) / row_count;
        let gen_row_h = gen_step - gap_std;
        let gen_btn_h = (35.0 * s).min((gen_row_h - 8.0 * s).max(16.0));
        let gen_rows_y: [f64; 9] =
            std::array::from_fn(|i| body_y + (gen_row_h - gen_btn_h) * 0.5 + i as f64 * gen_step);
        let gen_note_y = body_y + body_h - footer_h * 0.5;

        // 2A. 外观与浮球页（General）
        let w_theme = 68.0 * s;
        let mut theme_preset_btns = [(0.0, 0.0, 0.0, 0.0); 5];
        for i in 0..5 {
            let rev = (4 - i) as f64;
            let bx = gen_right - w_theme - rev * (w_theme + (4.5 * s).max(2.5));
            theme_preset_btns[i] = (bx, gen_rows_y[0], w_theme, gen_btn_h);
        }

        let w_mini = 34.0 * s;
        let w_val = (56.0 * s).max(34.0);
        let transparency_reset_btn = (gen_right - w_theme, gen_rows_y[1], w_theme, gen_btn_h);
        let transparency_val_rect = (
            transparency_reset_btn.0 - gap - w_val,
            gen_rows_y[1],
            w_val,
            gen_btn_h,
        );
        let slider_x = theme_preset_btns[0].0;
        let transparency_slider = (
            slider_x,
            gen_rows_y[1],
            transparency_val_rect.0 - gap_std - slider_x,
            gen_btn_h,
        );

        let ball_size_in_btn = (gen_right - w_mini, gen_rows_y[2], w_mini, gen_btn_h);
        let ball_size_val_rect = (
            ball_size_in_btn.0 - (3.5 * s) - w_val,
            gen_rows_y[2],
            w_val,
            gen_btn_h,
        );
        let ball_size_out_btn = (
            ball_size_val_rect.0 - (3.5 * s) - w_mini,
            gen_rows_y[2],
            w_mini,
            gen_btn_h,
        );
        let alpha_in_btn = (
            ball_size_out_btn.0 - (12.0 * s).max(6.0) - w_mini,
            gen_rows_y[2],
            w_mini,
            gen_btn_h,
        );
        let alpha_val_rect = (
            alpha_in_btn.0 - (3.5 * s) - w_val,
            gen_rows_y[2],
            w_val,
            gen_btn_h,
        );
        let alpha_out_btn = (
            alpha_val_rect.0 - (3.5 * s) - w_mini,
            gen_rows_y[2],
            w_mini,
            gen_btn_h,
        );

        let w_retile = (50.0 * s).max(30.0);
        let w_panel = 62.0 * s;
        let retile_btn = (gen_right - w_retile, gen_rows_y[3], w_retile, gen_btn_h);
        let toggle_agent = (
            retile_btn.0 - gap - w_panel,
            gen_rows_y[3],
            w_panel,
            gen_btn_h,
        );
        let toggle_kb = (
            toggle_agent.0 - gap - w_panel,
            gen_rows_y[3],
            w_panel,
            gen_btn_h,
        );
        let toggle_nine_grid = (
            toggle_kb.0 - gap - w_panel,
            gen_rows_y[3],
            w_panel,
            gen_btn_h,
        );
        let toggle_mouse = (
            toggle_nine_grid.0 - gap - w_panel,
            gen_rows_y[3],
            w_panel,
            gen_btn_h,
        );

        let w74 = (74.0 * s).max(44.0);
        let autostart_off = (gen_right - w74, gen_rows_y[4], w74, gen_btn_h);
        let autostart_on = (
            autostart_off.0 - gap_std - w74,
            gen_rows_y[4],
            w74,
            gen_btn_h,
        );

        let restore_off = (gen_right - w74, gen_rows_y[5], w74, gen_btn_h);
        let restore_on = (
            restore_off.0 - gap_std - w74,
            gen_rows_y[5],
            w74,
            gen_btn_h,
        );

        let tap_cycle = (gen_right - w74, gen_rows_y[6], w74, gen_btn_h);
        let tap_last = (tap_cycle.0 - gap - w74, gen_rows_y[6], w74, gen_btn_h);
        let tap_ring = (tap_last.0 - gap - w74, gen_rows_y[6], w74, gen_btn_h);

        let w92 = (92.0 * s).max(54.0);
        let quit_btn = (gen_right - w92, gen_rows_y[7], w92, gen_btn_h);
        let reset_pos_btn = (quit_btn.0 - gap - w92, gen_rows_y[7], w92, gen_btn_h);
        let hide_ball_btn = (reset_pos_btn.0 - gap - w92, gen_rows_y[7], w92, gen_btn_h);

        // 2B. 输入与 Agent 页（InputDeck）
        let w84 = (84.0 * s).max(50.0);
        let input_deck_kb_btn = (gen_right - w84, gen_rows_y[0], w84, gen_btn_h);
        let input_deck_t9_btn = (
            input_deck_kb_btn.0 - gap - w84,
            gen_rows_y[0],
            w84,
            gen_btn_h,
        );
        let input_deck_agent_btn = (
            input_deck_t9_btn.0 - gap - w84,
            gen_rows_y[0],
            w84,
            gen_btn_h,
        );

        let w96 = (96.0 * s).max(56.0);
        let t9_lang_en_btn = (gen_right - w96, gen_rows_y[1], w96, gen_btn_h);
        let t9_lang_zh_btn = (
            t9_lang_en_btn.0 - gap_std - w96,
            gen_rows_y[1],
            w96,
            gen_btn_h,
        );

        let t9_flick_off_btn = (gen_right - w96, gen_rows_y[2], w96, gen_btn_h);
        let t9_flick_on_btn = (
            t9_flick_off_btn.0 - gap_std - w96,
            gen_rows_y[2],
            w96,
            gen_btn_h,
        );

        let voice_mode_tap_btn = (gen_right - w96, gen_rows_y[3], w96, gen_btn_h);
        let voice_mode_hold_btn = (
            voice_mode_tap_btn.0 - gap_std - w96,
            gen_rows_y[3],
            w96,
            gen_btn_h,
        );

        let voice_capture_btn = (gen_right - w96, gen_rows_y[4], w96, gen_btn_h);
        let voice_preset_btn = (
            voice_capture_btn.0 - gap_std - w96,
            gen_rows_y[4],
            w96,
            gen_btn_h,
        );

        let w186 = (186.0 * s).max(110.0);
        let agent_config_btn = (gen_right - w186, gen_rows_y[5], w186, gen_btn_h);

        // 2C. 触控与小白条页（EdgeGestures：Row 0 触控板参数，Row 1..7 小白条边缘手势）
        let w_nat = 78.0 * s;
        let w_tp_voice = 82.0 * s;
        let tp_shortcuts_btn = (gen_right - w_tp_voice, gen_rows_y[0], w_tp_voice, gen_btn_h);
        let tp_voice_btn = (
            tp_shortcuts_btn.0 - gap - w_tp_voice,
            gen_rows_y[0],
            w_tp_voice,
            gen_btn_h,
        );
        let tp_natural_btn = (
            tp_voice_btn.0 - gap - w_nat,
            gen_rows_y[0],
            w_nat,
            gen_btn_h,
        );
        let tp_sens_in_btn = (
            tp_natural_btn.0 - gap_std - w_mini,
            gen_rows_y[0],
            w_mini,
            gen_btn_h,
        );
        let tp_sens_val_rect = (
            tp_sens_in_btn.0 - (3.5 * s) - w_val,
            gen_rows_y[0],
            w_val,
            gen_btn_h,
        );
        let tp_sens_out_btn = (
            tp_sens_val_rect.0 - (3.5 * s) - w_mini,
            gen_rows_y[0],
            w_mini,
            gen_btn_h,
        );

        let ew58 = (58.0 * s).max(34.0);
        let action_w = 70.0 * s;
        let ew76 = (76.0 * s).max(45.0);
        let ew112 = (112.0 * s).max(66.0);
        let loc_full_w = (94.0 * s).max(55.0);
        let loc_beacon_w = (88.0 * s).max(52.0);
        let loc_off_w = (68.0 * s).max(42.0);

        let tp_locator_off_btn = (gen_right - loc_off_w, gen_rows_y[1], loc_off_w, gen_btn_h);
        let tp_locator_beacon_btn = (
            tp_locator_off_btn.0 - gap - loc_beacon_w,
            gen_rows_y[1],
            loc_beacon_w,
            gen_btn_h,
        );
        let tp_locator_full_btn = (
            tp_locator_beacon_btn.0 - gap - loc_full_w,
            gen_rows_y[1],
            loc_full_w,
            gen_btn_h,
        );

        let edge_bar_swipe_btn = (gen_right - ew76, gen_rows_y[2], ew76, gen_btn_h);
        let edge_bar_always_btn = (
            edge_bar_swipe_btn.0 - gap - ew76,
            gen_rows_y[2],
            ew76,
            gen_btn_h,
        );
        let edge_toggle_btn = (
            edge_bar_always_btn.0 - gap - ew76,
            gen_rows_y[2],
            ew76,
            gen_btn_h,
        );

        let edge_up_desktop_btn = (gen_right - action_w, gen_rows_y[3], action_w, gen_btn_h);
        let edge_up_expose_btn = (
            edge_up_desktop_btn.0 - gap - action_w,
            gen_rows_y[3],
            action_w,
            gen_btn_h,
        );
        let edge_up_mc_btn = (
            edge_up_expose_btn.0 - gap - action_w,
            gen_rows_y[3],
            action_w,
            gen_btn_h,
        );
        let edge_bottom_toggle_btn = (
            edge_up_mc_btn.0 - gap - ew58,
            gen_rows_y[3],
            ew58,
            gen_btn_h,
        );

        let edge_hold_desktop_btn = (gen_right - action_w, gen_rows_y[4], action_w, gen_btn_h);
        let edge_hold_panels_btn = (
            edge_hold_desktop_btn.0 - gap - action_w,
            gen_rows_y[4],
            action_w,
            gen_btn_h,
        );
        let edge_hold_ring_btn = (
            edge_hold_panels_btn.0 - gap - action_w,
            gen_rows_y[4],
            action_w,
            gen_btn_h,
        );
        let edge_hold_expose_btn = (
            edge_hold_ring_btn.0 - gap - action_w,
            gen_rows_y[4],
            action_w,
            gen_btn_h,
        );

        let edge_horiz_off_btn = (gen_right - ew76, gen_rows_y[5], ew76, gen_btn_h);
        let edge_horiz_app_btn = (
            edge_horiz_off_btn.0 - gap - ew76,
            gen_rows_y[5],
            ew76,
            gen_btn_h,
        );
        let edge_horiz_space_btn = (
            edge_horiz_app_btn.0 - gap - ew76,
            gen_rows_y[5],
            ew76,
            gen_btn_h,
        );

        let edge_scope_pri_btn = (gen_right - ew76, gen_rows_y[6], ew76, gen_btn_h);
        let edge_scope_ext_btn = (
            edge_scope_pri_btn.0 - gap - ew76,
            gen_rows_y[6],
            ew76,
            gen_btn_h,
        );
        let edge_scope_all_btn = (
            edge_scope_ext_btn.0 - gap - ew76,
            gen_rows_y[6],
            ew76,
            gen_btn_h,
        );

        let edge_input_touch_btn = (gen_right - ew112, gen_rows_y[7], ew112, gen_btn_h);
        let edge_input_all_btn = (
            edge_input_touch_btn.0 - gap_std - ew112,
            gen_rows_y[7],
            ew112,
            gen_btn_h,
        );

        let edge_fs_double_btn = (gen_right - ew112, gen_rows_y[8], ew112, gen_btn_h);
        let edge_fs_single_btn = (
            edge_fs_double_btn.0 - gap_std - ew112,
            gen_rows_y[8],
            ew112,
            gen_btn_h,
        );

        // 2D. 更新与关于页（Updates）
        let upd_auto_row_y = gen_rows_y[0];
        let upd_auto_off = (gen_right - w74, upd_auto_row_y, w74, gen_btn_h);
        let upd_auto_on = (
            upd_auto_off.0 - gap_std - w74,
            upd_auto_row_y,
            w74,
            gen_btn_h,
        );
        let upd_card_y = body_y + gen_step;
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

        // 2E. 圆环与情境页（GlobalRing / BuiltinScene / AppScene）
        let top_card_h = (72.0 * s).max(42.0);
        let ctx_top_card_rect = (right_pane_x, body_y, right_pane_w, top_card_h);
        let tc_pad = (8.0 * s).max(4.5);
        let tc_right = right_edge - tc_pad;
        let tc_row_h = (27.0 * s).max(15.0);
        let tc_r1_y = body_y + (6.5 * s).max(3.5);
        let tc_r2_y = tc_r1_y + tc_row_h + (5.5 * s).max(3.0);

        let w_trig = (68.0 * s).max(40.0);
        let w_en = (58.0 * s).max(35.0);
        let trigger_auto_btn = (tc_right - w_trig, tc_r1_y, w_trig, tc_row_h);
        let trigger_pill_btn = (
            trigger_auto_btn.0 - (4.5 * s).max(2.5) - w_trig,
            tc_r1_y,
            w_trig,
            tc_row_h,
        );
        let trigger_calm_btn = (
            trigger_pill_btn.0 - (4.5 * s).max(2.5) - w_trig,
            tc_r1_y,
            w_trig,
            tc_row_h,
        );
        let smart_ctx_toggle = (
            trigger_calm_btn.0 - (7.0 * s).max(4.0) - w_en,
            tc_r1_y,
            w_en,
            tc_row_h,
        );

        let w_sc_step = (28.0 * s).max(16.0);
        let w_sc_pct = (48.0 * s).max(29.0);
        let w_pos = (54.0 * s).max(31.0);
        let w_dir = (46.0 * s).max(26.0);
        let step_gap = (3.5 * s).max(2.0);
        let item_gap = (4.0 * s).max(2.2);
        let grp_gap = (7.5 * s).max(4.0);
        let ctx_scale_in = (tc_right - w_sc_step, tc_r2_y, w_sc_step, tc_row_h);
        let ctx_scale_reset = (
            ctx_scale_in.0 - step_gap - w_sc_pct,
            tc_r2_y,
            w_sc_pct,
            tc_row_h,
        );
        let ctx_scale_out = (
            ctx_scale_reset.0 - step_gap - w_sc_step,
            tc_r2_y,
            w_sc_step,
            tc_row_h,
        );
        let smart_ctx_pos_cursor = (
            ctx_scale_out.0 - grp_gap - w_pos,
            tc_r2_y,
            w_pos,
            tc_row_h,
        );
        let smart_ctx_pos_ball = (
            smart_ctx_pos_cursor.0 - item_gap - w_pos,
            tc_r2_y,
            w_pos,
            tc_row_h,
        );
        let radial_text_tangent_btn = (
            smart_ctx_pos_ball.0 - grp_gap - w_dir,
            tc_r2_y,
            w_dir,
            tc_row_h,
        );
        let radial_text_radial_btn = (
            radial_text_tangent_btn.0 - item_gap - w_dir,
            tc_r2_y,
            w_dir,
            tc_row_h,
        );
        let radial_text_horiz_btn = (
            radial_text_radial_btn.0 - item_gap - w_dir,
            tc_r2_y,
            w_dir,
            tc_row_h,
        );

        // 一级场景胶囊条：[◎ 全局圆环] [📁 访达] [📋 文本] [✎ 输入框] [🪟 窗口] [✦ 应用] + [+ 应用]
        let strip_y = body_y + top_card_h + (6.0 * s).max(3.5);
        let strip_h = (29.0 * s).max(16.0);
        let add_app_w = (68.0 * s).max(42.0);
        let add_app_scene_btn = (right_edge - add_app_w, strip_y, add_app_w, strip_h);
        let cat_avail_w = (add_app_scene_btn.0 - right_pane_x - (5.0 * s)).max(120.0);
        let cat_gap = (4.0 * s).max(2.2);
        let cat_w = ((cat_avail_w - cat_gap * 5.0) / 6.0).max(18.0);
        let finder_target = SettingsNavTarget::BuiltinScene(view.last_finder_scene_idx.min(6));
        let app_cat_target = SettingsNavTarget::AppScene(0);
        let cat_targets = [
            SettingsNavTarget::GlobalRing,
            finder_target,
            SettingsNavTarget::BuiltinScene(7),
            SettingsNavTarget::BuiltinScene(8),
            SettingsNavTarget::BuiltinScene(9),
            app_cat_target,
        ];
        let mut scene_cat_pills = [(SettingsNavTarget::GlobalRing, (0.0, 0.0, 0.0, 0.0)); 6];
        for i in 0..6 {
            scene_cat_pills[i] = (
                cat_targets[i],
                (
                    right_pane_x + (i as f64) * (cat_w + cat_gap),
                    strip_y,
                    cat_w,
                    strip_h,
                ),
            );
        }

        // 二级子场景胶囊条（当选中「访达 7 大细分场景」或存在「应用专属场景」且处于 AppScene 时展开）
        let is_finder_sub = matches!(view.nav, SettingsNavTarget::BuiltinScene(idx) if idx < 7);
        let is_app_scene = matches!(view.nav, SettingsNavTarget::AppScene(_));
        let sub_strip_y = strip_y + strip_h + (4.5 * s).max(2.5);
        let sub_strip_h = (27.0 * s).max(15.0);
        let mut nav_scene_rows = Vec::new();
        let mut nav_scroll_prev = (-100.0, -100.0, 0.0, 0.0);
        let mut nav_scroll_next = (-100.0, -100.0, 0.0, 0.0);

        let is_shortcut_bar = view.nav == SettingsNavTarget::TrackpadShortcuts;
        let scene_hdr_y = if is_shortcut_bar {
            body_y
        } else if is_finder_sub {
            let sub_gap = (4.0 * s).max(2.2);
            let sub_w = ((right_pane_w - sub_gap * 6.0) / 7.0).max(20.0);
            for f_idx in 0..7 {
                nav_scene_rows.push((
                    SettingsNavTarget::BuiltinScene(f_idx),
                    (
                        right_pane_x + (f_idx as f64) * (sub_w + sub_gap),
                        sub_strip_y,
                        sub_w,
                        sub_strip_h,
                    ),
                ));
            }
            sub_strip_y + sub_strip_h + (5.5 * s).max(3.0)
        } else if is_app_scene && !cfg.app_scenes.len().eq(&0) {
            let need_scroll = cfg.app_scenes.len() > SETTINGS_NAV_VISIBLE_ROWS;
            let step_w = (22.0 * s).max(14.0);
            let list_avail_w = if need_scroll {
                nav_scroll_next = (right_edge - step_w, sub_strip_y, step_w, sub_strip_h);
                nav_scroll_prev = (
                    nav_scroll_next.0 - (3.0 * s) - step_w,
                    sub_strip_y,
                    step_w,
                    sub_strip_h,
                );
                (nav_scroll_prev.0 - right_pane_x - (5.0 * s)).max(80.0)
            } else {
                right_pane_w
            };
            let sub_gap = (4.0 * s).max(2.2);
            let sub_w = ((list_avail_w - sub_gap * (SETTINGS_NAV_VISIBLE_ROWS as f64 - 1.0))
                / SETTINGS_NAV_VISIBLE_ROWS as f64)
                .max(24.0);
            for r in 0..SETTINGS_NAV_VISIBLE_ROWS {
                let a_idx = view.nav_scroll + r;
                if a_idx >= cfg.app_scenes.len() {
                    break;
                }
                nav_scene_rows.push((
                    SettingsNavTarget::AppScene(a_idx),
                    (
                        right_pane_x + (r as f64) * (sub_w + sub_gap),
                        sub_strip_y,
                        sub_w,
                        sub_strip_h,
                    ),
                ));
            }
            sub_strip_y + sub_strip_h + (5.5 * s).max(3.0)
        } else {
            strip_y + strip_h + (6.0 * s).max(3.5)
        };

        let scene_hdr_h = if is_shortcut_bar {
            gen_row_h
        } else if is_app_scene {
            (62.0 * s).max(35.0)
        } else {
            (48.0 * s).max(27.0)
        };
        let scene_header_rect = (right_pane_x, scene_hdr_y, right_pane_w, scene_hdr_h);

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
            let r1_y = scene_hdr_y + (5.0 * s).max(3.0);
            let r1_h = (23.0 * s).max(15.0);
            let paste_w = (30.0 * s).max(19.0);
            let bind_w = (72.0 * s).max(44.0);
            let name_w = (120.0 * s).max(70.0);

            let name_f = (right_pane_x + hdr_pad, r1_y, name_w, r1_h);
            let name_p = (name_f.0 + name_w + (3.0 * s), r1_y, paste_w, r1_h);
            let bind_b = (right_edge - hdr_pad - bind_w, r1_y, bind_w, r1_h);
            let match_p = (bind_b.0 - (4.5 * s) - paste_w, r1_y, paste_w, r1_h);
            let match_x = name_p.0 + paste_w + (5.5 * s);
            let match_w = (match_p.0 - (3.0 * s) - match_x).max(60.0);
            let match_f = (match_x, r1_y, match_w, r1_h);

            let r2_y = r1_y + r1_h + (4.5 * s).max(2.5);
            let r2_h = (21.0 * s).max(14.0);
            let act_w = (78.0 * s).max(46.0);
            let del_b = (right_edge - hdr_pad - act_w, r2_y, act_w, r2_h);
            let en_b = (del_b.0 - gap - act_w, r2_y, act_w, r2_h);
            (en_b, del_b, name_f, name_p, match_f, match_p, bind_b)
        } else if is_shortcut_bar {
            let reset = (
                tp_shortcuts_btn.0 - gap - w_tp_voice,
                gen_rows_y[0],
                w_tp_voice,
                gen_btn_h,
            );
            let enable = (
                reset.0 - gap - w_tp_voice,
                gen_rows_y[0],
                w_tp_voice,
                gen_btn_h,
            );
            let zero = (-100.0, -100.0, 0.0, 0.0);
            (enable, reset, zero, zero, zero, zero, zero)
        } else if view.nav == SettingsNavTarget::GlobalRing {
            let bh = (27.0 * s).max(18.0);
            let by = scene_hdr_y + (scene_hdr_h - bh) * 0.5;
            let bw = (84.0 * s).max(50.0);
            let rst_b = (right_edge - hdr_pad - bw, by, bw, bh);
            let zero = (-100.0, -100.0, 0.0, 0.0);
            (zero, rst_b, zero, zero, zero, zero, zero)
        } else {
            let bh = (27.0 * s).max(18.0);
            let by = scene_hdr_y + (scene_hdr_h - bh) * 0.5;
            let bw = (80.0 * s).max(48.0);
            let rst_b = (right_edge - hdr_pad - bw, by, bw, bh);
            let en_b = (rst_b.0 - gap - bw, by, bw, bh);
            let zero = (-100.0, -100.0, 0.0, 0.0);
            (en_b, rst_b, zero, zero, zero, zero, zero)
        };

        let cols_y = scene_hdr_y + scene_hdr_h + (6.0 * s).max(3.5);
        let cols_h = (body_y + body_h - cols_y).max(140.0);
        let col_gap = (8.0 * s).max(4.5);
        let active_col_w = ((right_pane_w - col_gap) * 0.475).round().max(95.0);
        let active_col_rect = (right_pane_x, cols_y, active_col_w, cols_h);
        let detail_col_x = right_pane_x + active_col_w + col_gap;
        let detail_col_w = (right_edge - detail_col_x).max(100.0);
        let detail_col_rect = (detail_col_x, cols_y, detail_col_w, cols_h);

        // 左栏：已启用轮盘扇区列表
        let ac_pad = (6.0 * s).max(3.5);
        let ac_ix = right_pane_x + ac_pad;
        let ac_iw = (active_col_w - ac_pad * 2.0).max(70.0);
        let ac_hdr_y = cols_y + (5.5 * s).max(3.0);
        let step_bw = (23.0 * s).max(14.0);
        let step_bh = (20.0 * s).max(13.0);
        let active_scroll_next = (ac_ix + ac_iw - step_bw, ac_hdr_y, step_bw, step_bh);
        let active_scroll_prev = (
            active_scroll_next.0 - (3.0 * s).max(2.0) - step_bw,
            ac_hdr_y,
            step_bw,
            step_bh,
        );

        let add_custom_h = (28.0 * s).max(18.0);
        let add_custom_item_btn = (
            ac_ix,
            cols_y + cols_h - ac_pad - add_custom_h,
            ac_iw,
            add_custom_h,
        );

        let ac_list_top = ac_hdr_y + step_bh + (5.0 * s).max(3.0);
        let ac_list_bot = add_custom_item_btn.1 - (5.0 * s).max(3.0);
        let ac_row_gap = (3.5 * s).max(2.0);
        let ac_row_h = ((ac_list_bot
            - ac_list_top
            - ac_row_gap * (SETTINGS_ACTIVE_VISIBLE_ROWS as f64 - 1.0))
            / SETTINGS_ACTIVE_VISIBLE_ROWS as f64)
            .max(17.0);

        let active_items = settings_active_items_for_view(cfg, view);
        let mut active_slots = Vec::with_capacity(SETTINGS_ACTIVE_VISIBLE_ROWS);
        let mini_w = (25.0 * s).max(14.0);
        let mini_gap = (2.5 * s).max(1.5);
        for r in 0..SETTINGS_ACTIVE_VISIBLE_ROWS {
            let idx = view.active_scroll + r;
            if idx >= active_items.len() {
                break;
            }
            let ry = ac_list_top + (r as f64) * (ac_row_h + ac_row_gap);
            let mini_h = (ac_row_h - (8.0 * s).max(3.5)).max(12.0);
            let mini_y = ry + (ac_row_h - mini_h) * 0.5;
            let rm_x = ac_ix + ac_iw - (4.5 * s).max(2.5) - mini_w;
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
        let tab_h = (28.0 * s).max(16.0);
        let tab_w = ((dc_iw - gap) * 0.5).max(36.0);
        let tab_library_btn = (dc_ix, tab_y, tab_w, tab_h);
        let tab_editor_btn = (dc_ix + tab_w + gap, tab_y, dc_iw - tab_w - gap, tab_h);

        let lib_sub_y = tab_y + tab_h + (4.5 * s).max(2.5);
        let lib_scroll_next = (dc_ix + dc_iw - step_bw, lib_sub_y, step_bw, step_bh);
        let lib_scroll_prev = (
            lib_scroll_next.0 - (3.0 * s).max(2.0) - step_bw,
            lib_sub_y,
            step_bw,
            step_bh,
        );

        let lib_list_top = lib_sub_y + step_bh + (4.5 * s).max(2.5);
        let lib_list_bot = cols_y + cols_h - dc_pad;
        let lib_gap = (3.5 * s).max(2.0);
        let lib_row_h = ((lib_list_bot
            - lib_list_top
            - lib_gap * (SETTINGS_LIB_VISIBLE_ROWS as f64 - 1.0))
            / SETTINGS_LIB_VISIBLE_ROWS as f64)
            .max(17.0);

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

        // 右栏编辑器字段与按钮（紧凑排版以适配所有场景高度）
        let ed_top = tab_y + tab_h;
        let ed_bot_h = 29.0 * s;
        let ed_bot_y = cols_y + cols_h - dc_pad - ed_bot_h;
        let tpl_gap = 3.5 * s;
        let ed_field_h = 27.0 * s;
        let tpl_h = 23.0 * s;
        let sty_h = tpl_h;
        let controls_h = 2.0 * (ed_field_h + tpl_h + sty_h + tpl_gap);
        let caption_h = ((ed_bot_y - ed_top - controls_h - gap_std) / 4.0).min(29.0 * s);
        let ed_paste_w = (44.0 * s).max(26.0);
        let ed_field_w = (dc_iw - ed_paste_w - (4.0 * s)).max(50.0);

        let f1_y = ed_top + caption_h;
        let item_label_field = (dc_ix, f1_y, ed_field_w, ed_field_h);
        let item_label_paste = (
            dc_ix + ed_field_w + (4.0 * s),
            f1_y,
            ed_paste_w,
            ed_field_h,
        );

        let f2_y = f1_y + ed_field_h + caption_h;
        let item_action_field = (dc_ix, f2_y, ed_field_w, ed_field_h);
        let item_action_paste = (
            dc_ix + ed_field_w + (4.0 * s),
            f2_y,
            ed_paste_w,
            ed_field_h,
        );

        let tpl_top = f2_y + ed_field_h + caption_h;
        let tpl_w = ((dc_iw - tpl_gap * 3.0) / 4.0).max(18.0);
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

        let sty_top = tpl_top + tpl_h * 2.0 + tpl_gap + caption_h;
        let sty_w = ((dc_iw - tpl_gap * 2.0) / 3.0).max(24.0);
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

        let clr_w = (78.0 * s).max(46.0);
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
            nav_context_btn,
            nav_input_btn,
            nav_edge_btn,
            nav_updates_btn,
            right_pane_x,
            right_pane_w,
            detail_col_x,
            gen_label_x,
            gen_row_h,
            gen_note_y,
            theme_preset_btns,
            transparency_slider,
            transparency_val_rect,
            transparency_reset_btn,
            alpha_out_btn,
            alpha_val_rect,
            alpha_in_btn,
            ball_size_out_btn,
            ball_size_val_rect,
            ball_size_in_btn,
            toggle_mouse,
            toggle_nine_grid,
            toggle_kb,
            toggle_agent,
            retile_btn,
            autostart_on,
            autostart_off,
            restore_on,
            restore_off,
            tap_ring,
            tap_last,
            tap_cycle,
            hide_ball_btn,
            reset_pos_btn,
            quit_btn,
            ctx_top_card_rect,
            smart_ctx_toggle,
            trigger_calm_btn,
            trigger_pill_btn,
            trigger_auto_btn,
            radial_text_horiz_btn,
            radial_text_radial_btn,
            radial_text_tangent_btn,
            smart_ctx_pos_ball,
            smart_ctx_pos_cursor,
            ctx_scale_out,
            ctx_scale_reset,
            ctx_scale_in,
            scene_cat_pills,
            add_app_scene_btn,
            nav_scene_rows,
            nav_scroll_prev,
            nav_scroll_next,
            input_deck_agent_btn,
            input_deck_t9_btn,
            input_deck_kb_btn,
            t9_lang_zh_btn,
            t9_lang_en_btn,
            t9_flick_on_btn,
            t9_flick_off_btn,
            voice_mode_hold_btn,
            voice_mode_tap_btn,
            voice_preset_btn,
            voice_capture_btn,
            agent_config_btn,
            tp_sens_out_btn,
            tp_sens_val_rect,
            tp_sens_in_btn,
            tp_natural_btn,
            tp_voice_btn,
            tp_shortcuts_btn,
            tp_locator_full_btn,
            tp_locator_beacon_btn,
            tp_locator_off_btn,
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
            edge_scope_all_btn,
            edge_scope_ext_btn,
            edge_scope_pri_btn,
            edge_input_all_btn,
            edge_input_touch_btn,
            edge_fs_single_btn,
            edge_fs_double_btn,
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

    // 滑块圆心的移动范围。两端留出半径，整行控件高度都能接受触摸。
    fn transparency_track(&self) -> (f64, f64) {
        let (x, _, w, _) = self.transparency_slider;
        let inset = 11.0 * self.scale;
        (x + inset, w - 2.0 * inset)
    }

    pub fn transparency_at(&self, lx: f64) -> u8 {
        let (x, width) = self.transparency_track();
        (((lx - x) / width).clamp(0.0, 1.0) * f64::from(MAX_TRANSPARENCY_PERCENT)).round() as u8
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
        // 1. 左侧 5 大分组导航命中
        if point_in_rect(lx, ly, self.nav_general_btn) {
            return SettingsHit::SelectNav(SettingsNavTarget::General);
        }
        if point_in_rect(lx, ly, self.nav_context_btn) {
            let target = if view.nav.is_context_family() {
                view.nav
            } else {
                SettingsNavTarget::GlobalRing
            };
            return SettingsHit::SelectNav(target);
        }
        if point_in_rect(lx, ly, self.nav_input_btn) {
            return SettingsHit::SelectNav(SettingsNavTarget::InputDeck);
        }
        if point_in_rect(lx, ly, self.nav_edge_btn) {
            return SettingsHit::SelectNav(SettingsNavTarget::EdgeGestures);
        }
        if point_in_rect(lx, ly, self.nav_updates_btn) {
            return SettingsHit::SelectNav(SettingsNavTarget::Updates);
        }

        // 2. 右侧主内容区命中
        match view.nav {
            SettingsNavTarget::General => {
                for (i, &rect) in self.theme_preset_btns.iter().enumerate() {
                    if point_in_rect(lx, ly, rect) {
                        return SettingsHit::SelectThemePreset(i);
                    }
                }
                if point_in_rect(lx, ly, self.transparency_slider) {
                    return SettingsHit::TransparencySlider(self.transparency_at(lx));
                }
                if point_in_rect(lx, ly, self.transparency_reset_btn) {
                    return SettingsHit::ResetTransparency;
                }
                if point_in_rect(lx, ly, self.alpha_out_btn) {
                    return SettingsHit::PanelAlphaOut;
                }
                if point_in_rect(lx, ly, self.alpha_in_btn) {
                    return SettingsHit::PanelAlphaIn;
                }
                if point_in_rect(lx, ly, self.ball_size_out_btn) {
                    return SettingsHit::BallSizeOut;
                }
                if point_in_rect(lx, ly, self.ball_size_in_btn) {
                    return SettingsHit::BallSizeIn;
                }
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
                if point_in_rect(lx, ly, self.autostart_on) {
                    return SettingsHit::AutostartOn;
                }
                if point_in_rect(lx, ly, self.autostart_off) {
                    return SettingsHit::AutostartOff;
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
            SettingsNavTarget::InputDeck => {
                if point_in_rect(lx, ly, self.input_deck_agent_btn) {
                    return SettingsHit::ToggleAgentPanel;
                }
                if point_in_rect(lx, ly, self.input_deck_t9_btn) {
                    return SettingsHit::ToggleNineGridPanel;
                }
                if point_in_rect(lx, ly, self.input_deck_kb_btn) {
                    return SettingsHit::ToggleKeyboardPanel;
                }
                if point_in_rect(lx, ly, self.t9_lang_zh_btn) {
                    return SettingsHit::T9LangZh;
                }
                if point_in_rect(lx, ly, self.t9_lang_en_btn) {
                    return SettingsHit::T9LangEn;
                }
                if point_in_rect(lx, ly, self.t9_flick_on_btn)
                    || point_in_rect(lx, ly, self.t9_flick_off_btn)
                {
                    return SettingsHit::ToggleT9FlickNumber;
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
            }
            SettingsNavTarget::EdgeGestures => {
                if point_in_rect(lx, ly, self.tp_shortcuts_btn) {
                    return SettingsHit::SelectNav(SettingsNavTarget::TrackpadShortcuts);
                }
                if point_in_rect(lx, ly, self.tp_sens_out_btn) {
                    return SettingsHit::TrackpadSensOut;
                }
                if point_in_rect(lx, ly, self.tp_sens_in_btn) {
                    return SettingsHit::TrackpadSensIn;
                }
                if point_in_rect(lx, ly, self.tp_natural_btn) {
                    return SettingsHit::ToggleTrackpadNaturalScroll;
                }
                if point_in_rect(lx, ly, self.tp_voice_btn) {
                    return SettingsHit::ToggleTrackpadVoiceBtn;
                }
                if point_in_rect(lx, ly, self.tp_locator_full_btn) {
                    return SettingsHit::TrackpadLocatorBeaconAndHalo;
                }
                if point_in_rect(lx, ly, self.tp_locator_beacon_btn) {
                    return SettingsHit::TrackpadLocatorBeaconOnly;
                }
                if point_in_rect(lx, ly, self.tp_locator_off_btn) {
                    return SettingsHit::TrackpadLocatorOff;
                }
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
            SettingsNavTarget::TrackpadShortcuts => {
                if point_in_rect(lx, ly, self.tp_shortcuts_btn) {
                    return SettingsHit::SelectNav(SettingsNavTarget::EdgeGestures);
                }
                if point_in_rect(lx, ly, self.scene_enable_btn) {
                    return SettingsHit::ToggleSceneEnabled;
                }
                if point_in_rect(lx, ly, self.scene_reset_or_del_btn) {
                    return SettingsHit::ResetCurrentScene;
                }
            }
            SettingsNavTarget::GlobalRing
            | SettingsNavTarget::BuiltinScene(_)
            | SettingsNavTarget::AppScene(_) => {
                // 顶栏情境感知模式与缩放控制
                if point_in_rect(lx, ly, self.smart_ctx_toggle) {
                    return SettingsHit::ToggleSmartContext;
                }
                if point_in_rect(lx, ly, self.trigger_calm_btn) {
                    return SettingsHit::TriggerCalm;
                }
                if point_in_rect(lx, ly, self.trigger_pill_btn) {
                    return SettingsHit::TriggerPill;
                }
                if point_in_rect(lx, ly, self.trigger_auto_btn) {
                    return SettingsHit::TriggerAuto;
                }
                if point_in_rect(lx, ly, self.radial_text_horiz_btn) {
                    return SettingsHit::RadialTextHorizontal;
                }
                if point_in_rect(lx, ly, self.radial_text_radial_btn) {
                    return SettingsHit::RadialTextRadial;
                }
                if point_in_rect(lx, ly, self.radial_text_tangent_btn) {
                    return SettingsHit::RadialTextTangent;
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

                // 一级与二级场景胶囊切换
                for (i, &(target, rect)) in self.scene_cat_pills.iter().enumerate() {
                    if point_in_rect(lx, ly, rect) {
                        if i == 5 && matches!(target, SettingsNavTarget::AppScene(_)) {
                            // 若尚无自定义应用，点击「✦ 应用」直接新建首条
                            return SettingsHit::SelectNav(target);
                        }
                        return SettingsHit::SelectNav(target);
                    }
                }
                if point_in_rect(lx, ly, self.add_app_scene_btn) {
                    return SettingsHit::AddAppScene;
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
            }
        }

        if view.nav.has_action_editor() {
            if point_in_rect(lx, ly, self.active_col_rect) {
                // 左栏：当前动作列表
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
            } else if point_in_rect(lx, ly, self.detail_col_rect) {
                // 右栏：动作库 / 动作编辑器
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
    let r = 7.0 * hs * out_scale;
    let fill = if editing {
        palette.accent.with_alpha(32)
    } else {
        palette.surface_1
    };
    let border = if editing {
        palette.accent.with_alpha(238)
    } else {
        palette.key_border
    };
    fill_rounded_rect(pixmap, x, y, w, h, r, fill);
    stroke_rounded_rect(
        pixmap,
        x,
        y,
        w,
        h,
        r,
        (if editing { 1.55 } else { 1.0 }) * out_scale,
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
        palette.fg_muted
    } else {
        palette.fg
    };
    let inset = 8.0 * hs * out_scale;
    font.draw_field_text(
        &mut pixmap.as_mut(),
        &disp,
        x + inset,
        y + h * 0.5,
        SETTINGS_CONTROL * hs * out_scale,
        w - inset * 2.0,
        col,
        editing,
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
    let (fill, border, fg, _) =
        resolve_agent_card_colors(AgentCardStyle::Danger, false, false, palette);
    let r = 7.0 * hs * out_scale;
    fill_rounded_rect(pixmap, rx, ry, rw, rh, r, fill);
    stroke_rounded_rect(pixmap, rx, ry, rw, rh, r, 1.0 * out_scale, border);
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

/// 渲染扁平化五分组偏好设置中心（GestureGear 2.0）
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
    let hs = s.max(0.65);
    let green = palette.success;

    // 现代微渐变毛玻璃外框 + 1px 顶边镜面高光
    let card_r = 16.0 * s.clamp(0.78, 1.20) * out_scale;
    draw_glass_panel_frame(pixmap, w, h, card_r, out_scale, false, palette);

    // 顶部极简拖拽标题栏
    let header_h = (layout.header_h as f32) * out_scale;
    fill_rounded_rect(
        pixmap,
        14.0 * hs * out_scale,
        header_h * 0.5 - 1.8 * out_scale,
        22.0 * hs * out_scale,
        3.6 * out_scale,
        1.8 * out_scale,
        palette.fg_muted.with_alpha(120),
    );
    font.draw_centered_text(
        &mut pixmap.as_mut(),
        "GestureGear 偏好设置",
        w * 0.5,
        header_h * 0.5,
        17.0 * hs * out_scale,
        palette.fg,
    );
    if saved_flash || view.editing.is_some() {
        let (status, color) = if saved_flash {
            ("✓ 已保存", green)
        } else {
            ("按 Enter 完成输入", palette.accent)
        };
        let status_w = font.measure_text_width(status, SETTINGS_DETAIL * hs * out_scale);
        font.draw_centered_text(
            &mut pixmap.as_mut(),
            status,
            layout.close_btn.0 as f32 * out_scale - 12.0 * hs * out_scale - status_w * 0.5,
            header_h * 0.5,
            SETTINGS_DETAIL * hs * out_scale,
            color,
        );
    }
    draw_header_icon_btn(
        pixmap,
        out_scale,
        hs * out_scale,
        layout.close_btn,
        "✕",
        15.0 * hs * out_scale,
        false,
        palette,
        font,
    );

    // ==================== 1. 左侧固定 5 大分类导航栏（零滚动） ====================
    {
        let (sx, sy, sw, sh) = scale_rect(layout.sidebar_rect, out_scale);
        let sr = 12.0 * hs * out_scale;
        fill_rounded_rect(pixmap, sx, sy, sw, sh, sr, palette.surface_1);
        stroke_rounded_rect(
            pixmap,
            sx,
            sy,
            sw,
            sh,
            sr,
            1.0 * out_scale,
            palette.key_border,
        );

        // 图标单独居中，避免符号后备字体的字宽改变导航文字的起点。
        let unit = hs * out_scale;
        let draw_nav_item = |pixmap: &mut Pixmap,
                             rect: (f64, f64, f64, f64),
                             icon: &str,
                             label: &str,
                             active: bool| {
            let (rx, ry, rw, rh) = scale_rect(rect, out_scale);
            let cy = ry + rh * 0.5;
            if active {
                fill_rounded_rect(pixmap, rx, ry, rw, rh, 10.0 * unit, palette.accent);
            }
            font.draw_centered_text(
                &mut pixmap.as_mut(),
                icon,
                rx + 21.0 * unit,
                cy,
                20.0 * unit,
                if active {
                    palette.accent_fg
                } else {
                    palette.fg_secondary
                },
            );
            font.draw_left_text_fitted(
                &mut pixmap.as_mut(),
                label,
                rx + 39.0 * unit,
                cy,
                SETTINGS_TITLE * unit,
                rw - 46.0 * unit,
                if active {
                    palette.accent_fg
                } else {
                    palette.fg
                },
            );
        };

        draw_nav_item(
            pixmap,
            layout.nav_general_btn,
            "🎨",
            "外观与浮球",
            view.nav == SettingsNavTarget::General,
        );
        draw_nav_item(
            pixmap,
            layout.nav_context_btn,
            "◎",
            "圆环与情境",
            view.nav.is_context_family(),
        );
        draw_nav_item(
            pixmap,
            layout.nav_input_btn,
            "⌨",
            "输入与 Agent",
            view.nav == SettingsNavTarget::InputDeck,
        );
        draw_nav_item(
            pixmap,
            layout.nav_edge_btn,
            "🖱",
            "触控与小白条",
            matches!(
                view.nav,
                SettingsNavTarget::EdgeGestures | SettingsNavTarget::TrackpadShortcuts
            ),
        );

        let upd_nav_label = match update_status.state {
            UpdateState::Available if !update_status.latest_version.is_empty() => {
                format!("更新至 v{}", update_status.latest_version)
            }
            UpdateState::Downloading => format!("下载中 {}%", update_status.progress_percent),
            UpdateState::Verifying | UpdateState::Installing => "正在安装…".to_string(),
            _ => "更新与关于".to_string(),
        };
        draw_nav_item(
            pixmap,
            layout.nav_updates_btn,
            "↻",
            &upd_nav_label,
            view.nav == SettingsNavTarget::Updates,
        );
        if view.nav != SettingsNavTarget::Updates && update_status.state == UpdateState::Available {
            let (x, y, _, h) = scale_rect(layout.nav_updates_btn, out_scale);
            fill_circle(
                pixmap,
                x + 28.0 * unit,
                y + h * 0.5 - 7.0 * unit,
                3.0 * unit,
                green,
            );
        }

        // 侧边栏底部简洁版本与当前模式摘要
        let trig_summary = match smart_cfg.normalized_trigger_mode() {
            "pill" => "情境 · 轻量胶囊",
            "auto" => "情境 · 自动圆环",
            _ => "情境 · 静默微标",
        };
        let ver_str = format!("GestureGear v{}", update_status.current_version);
        font.draw_left_text_fitted(
            &mut pixmap.as_mut(),
            &ver_str,
            sx + 16.0 * unit,
            sy + sh - 42.0 * unit,
            SETTINGS_DETAIL * hs * out_scale,
            sw - 32.0 * unit,
            palette.fg_secondary,
        );
        font.draw_left_text_fitted(
            &mut pixmap.as_mut(),
            if smart_cfg.enabled {
                trig_summary
            } else {
                "情境感知已关闭"
            },
            sx + 16.0 * unit,
            sy + sh - 21.0 * unit,
            SETTINGS_CAPTION * hs * out_scale,
            sw - 32.0 * unit,
            palette.fg_muted,
        );
    }

    // 统一数值胶囊显示小组件（用于透明度 / 浮球直径 / 触控灵敏度只读数值槽）
    let draw_value_badge = |pixmap: &mut Pixmap, rect: (f64, f64, f64, f64), text: &str| {
        let (rx, ry, rw, rh) = scale_rect(rect, out_scale);
        let rr = 7.0 * hs * out_scale;
        fill_rounded_rect(pixmap, rx, ry, rw, rh, rr, palette.surface_1);
        stroke_rounded_rect(pixmap, rx, ry, rw, rh, rr, 0.9 * out_scale, palette.key_border);
        font.draw_text_fitted(
            &mut pixmap.as_mut(),
            text,
            rx + rw * 0.5,
            ry + rh * 0.52,
            SETTINGS_CONTROL * hs * out_scale,
            (rw - 6.0 * out_scale).max(16.0),
            palette.fg,
        );
    };

    // ==================== 2. 右侧主内容区 ====================
    match view.nav {
        SettingsNavTarget::General => {
            let preset_norm = view.theme_preset.trim().to_ascii_lowercase();
            let theme_sub = if preset_norm == "custom" {
                "正在使用 config.toml 中的自定义配色"
            } else {
                "跟随系统明暗变化，或选用固定主题"
            };
            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.theme_preset_btns[0],
                "界面主题",
                theme_sub,
                font,
                palette,
            );
            for (i, &(key, lbl)) in THEME_PRESETS.iter().enumerate() {
                draw_header_chip(
                    pixmap,
                    out_scale,
                    hs * out_scale,
                    layout.theme_preset_btns[i],
                    lbl,
                    SETTINGS_CONTROL * hs * out_scale,
                    preset_norm == key,
                    palette,
                    font,
                );
            }

            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.transparency_slider,
                "全局透明度",
                "向右拖动，看清浮层下方的内容",
                font,
                palette,
            );
            let percent = view.global_transparency_percent;
            let (start, width) = layout.transparency_track();
            let x = start as f32 * out_scale;
            let w = width as f32 * out_scale;
            let (_, top, _, height) = scale_rect(layout.transparency_slider, out_scale);
            let y = top + height * 0.5;
            let thumb = x + w * f32::from(percent) / f32::from(MAX_TRANSPARENCY_PERCENT);
            let unit = s * out_scale;
            draw_line(pixmap, x, y, x + w, y, 5.0 * unit, palette.fg.with_alpha(55));
            if percent > 0 {
                draw_line(pixmap, x, y, thumb, y, 5.0 * unit, palette.accent);
            }
            fill_circle(pixmap, thumb, y, 10.0 * unit, palette.accent);
            fill_circle(pixmap, thumb, y, 7.0 * unit, RgbaColor::new(255, 255, 255, 255));
            draw_value_badge(pixmap, layout.transparency_val_rect, &format!("{percent}%"));
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.transparency_reset_btn,
                "恢复默认",
                SETTINGS_CONTROL * hs * out_scale,
                percent > 0,
                palette,
                font,
            );

            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.alpha_out_btn,
                "面板背景与浮球直径",
                "背景不透明度 55%–100%　直径 38–84 pt",
                font,
                palette,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.alpha_out_btn,
                "−",
                16.0 * hs * out_scale,
                false,
                palette,
                font,
            );
            draw_value_badge(
                pixmap,
                layout.alpha_val_rect,
                &format!("{}%", (view.panel_alpha * 100.0).round() as i32),
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.alpha_in_btn,
                "+",
                16.0 * hs * out_scale,
                false,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.ball_size_out_btn,
                "−",
                16.0 * hs * out_scale,
                false,
                palette,
                font,
            );
            draw_value_badge(
                pixmap,
                layout.ball_size_val_rect,
                &format!("{}pt", view.ball_diameter),
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.ball_size_in_btn,
                "+",
                16.0 * hs * out_scale,
                false,
                palette,
                font,
            );

            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.toggle_mouse,
                "工作台布局",
                "选择要显示的面板，点「重排」并排对齐",
                font,
                palette,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.toggle_mouse,
                "触控板",
                SETTINGS_CONTROL * hs * out_scale,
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
                SETTINGS_CONTROL * hs * out_scale,
                view.nine_grid_open,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.toggle_kb,
                "全键盘",
                SETTINGS_CONTROL * hs * out_scale,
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
                SETTINGS_CONTROL * hs * out_scale,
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
                SETTINGS_CONTROL * hs * out_scale,
                false,
                palette,
                font,
            );

            let autostart_sub = if let Some(err) = view.autostart_error.as_deref() {
                err
            } else if view.autostart_state == AutostartState::RequiresApproval {
                "需在「系统设置 → 通用 → 登录项与扩展」中允许开启"
            } else if cfg!(target_os = "macos") {
                "登录 macOS 时在后台自动启动，也可从顶部菜单栏随时切换"
            } else {
                "登录桌面时通过 ~/.config/autostart 自动启动"
            };
            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.autostart_on,
                "开机自动启动",
                autostart_sub,
                font,
                palette,
            );
            let autostart_enabled = view.autostart_state.is_enabled();
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.autostart_on,
                "开启",
                SETTINGS_CONTROL * hs * out_scale,
                autostart_enabled,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.autostart_off,
                "关闭",
                SETTINGS_CONTROL * hs * out_scale,
                !autostart_enabled,
                palette,
                font,
            );

            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.restore_on,
                "启动时恢复工作台",
                "记住上次打开的面板、位置和大小",
                font,
                palette,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.restore_on,
                "开启",
                SETTINGS_CONTROL * hs * out_scale,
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
                SETTINGS_CONTROL * hs * out_scale,
                !restore_last_mode,
                palette,
                font,
            );

            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.tap_ring,
                "单击悬浮球",
                "选用「快捷圆环」时，双击可开关上次的面板",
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
                SETTINGS_CONTROL * hs * out_scale,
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
                SETTINGS_CONTROL * hs * out_scale,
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
                SETTINGS_CONTROL * hs * out_scale,
                tap_cycle_active,
                palette,
                font,
            );

            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.hide_ball_btn,
                "悬浮球与应用",
                if cfg!(target_os = "macos") {
                    "隐藏后可从菜单栏或底部手势再次唤出"
                } else {
                    "隐藏后可从顶栏托盘图标再次唤出"
                },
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
                SETTINGS_CONTROL * hs * out_scale,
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
                SETTINGS_CONTROL * hs * out_scale,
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
                SETTINGS_CONTROL * hs * out_scale,
                palette,
                font,
            );

            let note_cx = (layout.right_pane_x + layout.right_pane_w * 0.5) as f32 * out_scale;
            font.draw_text_fitted(
                &mut pixmap.as_mut(),
                "拖动面板右下角的圆弧可调整大小，双击圆弧恢复原始尺寸。",
                note_cx,
                (layout.gen_note_y as f32) * out_scale,
                SETTINGS_DETAIL * hs * out_scale,
                (layout.right_pane_w as f32 - 20.0 * s) * out_scale,
                palette.fg_muted,
            );
        }

        SettingsNavTarget::InputDeck => {
            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.input_deck_agent_btn,
                "输入面板",
                "也可以在面板顶部切换输入方式",
                font,
                palette,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.input_deck_agent_btn,
                "✦ Agent",
                SETTINGS_CONTROL * hs * out_scale,
                agent_open,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.input_deck_t9_btn,
                "九宫格",
                SETTINGS_CONTROL * hs * out_scale,
                view.nine_grid_open,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.input_deck_kb_btn,
                "全键盘",
                SETTINGS_CONTROL * hs * out_scale,
                keyboard_open,
                palette,
                font,
            );

            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.t9_lang_zh_btn,
                "T9 九宫格默认语言",
                "打开九宫格后，点「中/英」可随时切换",
                font,
                palette,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.t9_lang_zh_btn,
                "中文拼音",
                SETTINGS_CONTROL * hs * out_scale,
                !view.t9_default_en,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.t9_lang_en_btn,
                "英文联想",
                SETTINGS_CONTROL * hs * out_scale,
                view.t9_default_en,
                palette,
                font,
            );

            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.t9_flick_on_btn,
                "上滑输入数字",
                "在九宫格按键上轻轻上滑即可输入对应数字",
                font,
                palette,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.t9_flick_on_btn,
                "开启",
                SETTINGS_CONTROL * hs * out_scale,
                view.t9_flick_num,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.t9_flick_off_btn,
                "关闭",
                SETTINGS_CONTROL * hs * out_scale,
                !view.t9_flick_num,
                palette,
                font,
            );

            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.voice_mode_hold_btn,
                "语音输入方式",
                "选择与系统听写或语音应用相同的触发方式",
                font,
                palette,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.voice_mode_hold_btn,
                "按住说话",
                SETTINGS_CONTROL * hs * out_scale,
                !view.voice_mode_tap,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.voice_mode_tap_btn,
                "按一下说",
                SETTINGS_CONTROL * hs * out_scale,
                view.voice_mode_tap,
                palette,
                font,
            );

            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.voice_preset_btn,
                "语音触发快捷键",
                "点当前按键切换预设，也可以自行录制",
                font,
                palette,
            );
            let preset_lbl = format!("键: {}", view.voice_key_short);
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.voice_preset_btn,
                &preset_lbl,
                SETTINGS_CONTROL * hs * out_scale,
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
                SETTINGS_CONTROL * hs * out_scale,
                view.capturing_voice_key,
                palette,
                font,
            );

            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.agent_config_btn,
                "Agent 卡片",
                "自定义卡片文字、动作、颜色和布局",
                font,
                palette,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.agent_config_btn,
                "编辑 Agent 卡片…",
                SETTINGS_CONTROL * hs * out_scale,
                true,
                palette,
                font,
            );

            let note_cx = (layout.right_pane_x + layout.right_pane_w * 0.5) as f32 * out_scale;
            font.draw_text_fitted(
                &mut pixmap.as_mut(),
                "也可以在 Agent 面板点「编辑」，再选择要修改的卡片。",
                note_cx,
                (layout.gen_note_y as f32) * out_scale,
                SETTINGS_DETAIL * hs * out_scale,
                (layout.right_pane_w as f32 - 20.0 * s) * out_scale,
                palette.fg_muted,
            );
        }

        SettingsNavTarget::EdgeGestures => {
            let ec = &view.edge_cfg;
            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.tp_sens_out_btn,
                "虚拟触控板",
                "指针速度与顶栏按键",
                font,
                palette,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.tp_sens_out_btn,
                "−",
                16.0 * hs * out_scale,
                false,
                palette,
                font,
            );
            draw_value_badge(
                pixmap,
                layout.tp_sens_val_rect,
                &format!("{:.1}x", view.trackpad.sensitivity),
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.tp_sens_in_btn,
                "+",
                16.0 * hs * out_scale,
                false,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.tp_natural_btn,
                "自然滚动",
                SETTINGS_CONTROL * hs * out_scale,
                view.trackpad.natural_scroll,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.tp_voice_btn,
                "🎤 语音键",
                SETTINGS_CONTROL * hs * out_scale,
                view.trackpad.show_voice_button,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.tp_shortcuts_btn,
                "快捷栏 ›",
                SETTINGS_CONTROL * hs * out_scale,
                false,
                palette,
                font,
            );

            let loc_mode = view.trackpad.locator_mode();
            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.tp_locator_full_btn,
                "指针定位特效",
                "唤醒或隔 1.5 秒再触时向心聚拢，待机显示停泊环",
                font,
                palette,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.tp_locator_full_btn,
                "聚拢+停泊环",
                SETTINGS_CONTROL * hs * out_scale,
                loc_mode == TrackpadCursorLocatorMode::BeaconAndHalo,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.tp_locator_beacon_btn,
                "仅聚拢特效",
                SETTINGS_CONTROL * hs * out_scale,
                loc_mode == TrackpadCursorLocatorMode::BeaconOnly,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.tp_locator_off_btn,
                "已关闭",
                SETTINGS_CONTROL * hs * out_scale,
                loc_mode == TrackpadCursorLocatorMode::Off,
                palette,
                font,
            );

            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.edge_toggle_btn,
                "底部小白条",
                "开启屏幕底边手势，并选择小白条的显示方式",
                font,
                palette,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.edge_toggle_btn,
                if ec.enabled { "✓ 已开启" } else { "已关闭" },
                SETTINGS_CONTROL * hs * out_scale,
                ec.enabled,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.edge_bar_always_btn,
                "始终显示",
                SETTINGS_CONTROL * hs * out_scale,
                ec.enabled && ec.show_home_bar,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.edge_bar_swipe_btn,
                "滑动时显示",
                SETTINGS_CONTROL * hs * out_scale,
                ec.enabled && !ec.show_home_bar,
                palette,
                font,
            );

            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.edge_bottom_toggle_btn,
                "上滑后松手",
                "从屏幕底边中央向上滑动后直接松手",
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
                SETTINGS_CONTROL * hs * out_scale,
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
                SETTINGS_CONTROL * hs * out_scale,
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
                SETTINGS_CONTROL * hs * out_scale,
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
                SETTINGS_CONTROL * hs * out_scale,
                ec.enabled && ec.bottom_enabled && up_desktop,
                palette,
                font,
            );

            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.edge_hold_expose_btn,
                "上滑后停留",
                "上滑后停留 0.23 秒，触发所选动作",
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
                SETTINGS_CONTROL * hs * out_scale,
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
                SETTINGS_CONTROL * hs * out_scale,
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
                SETTINGS_CONTROL * hs * out_scale,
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
                SETTINGS_CONTROL * hs * out_scale,
                ec.enabled && ec.bottom_enabled && hold_desktop,
                palette,
                font,
            );

            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.edge_horiz_space_btn,
                "左右滑动",
                "沿小白条横滑，切换桌面或回到上一个应用",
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
                SETTINGS_CONTROL * hs * out_scale,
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
                SETTINGS_CONTROL * hs * out_scale,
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
                SETTINGS_CONTROL * hs * out_scale,
                ec.enabled && ec.bottom_enabled && hz_off,
                palette,
                font,
            );

            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.edge_scope_all_btn,
                "生效屏幕",
                "使用触控副屏或 Sidecar 时可选「仅外接屏」",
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
                SETTINGS_CONTROL * hs * out_scale,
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
                SETTINGS_CONTROL * hs * out_scale,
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
                SETTINGS_CONTROL * hs * out_scale,
                ec.enabled && sc_pri,
                palette,
                font,
            );

            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.edge_input_all_btn,
                "手势输入设备",
                "选择是否允许鼠标拖动触发手势",
                font,
                palette,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.edge_input_all_btn,
                "触屏、笔和鼠标",
                SETTINGS_CONTROL * hs * out_scale,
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
                SETTINGS_CONTROL * hs * out_scale,
                ec.enabled && ec.touch_only,
                palette,
                font,
            );

            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.edge_fs_single_btn,
                "全屏应用防误触",
                "选择滑动两次时，第一次上滑只唤醒小白条",
                font,
                palette,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.edge_fs_single_btn,
                "单次上拉直达",
                SETTINGS_CONTROL * hs * out_scale,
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
                SETTINGS_CONTROL * hs * out_scale,
                ec.enabled && ec.fullscreen_double_swipe,
                palette,
                font,
            );
        }

        SettingsNavTarget::TrackpadShortcuts => {
            let enabled = view.trackpad.show_shortcut_bar;
            draw_settings_row(
                pixmap,
                out_scale,
                layout,
                layout.scene_enable_btn,
                "触控板快捷栏",
                "按列表顺序从左到右显示，超过六个按键自动分页",
                font,
                palette,
            );
            for (rect, label, active) in [
                (
                    layout.scene_enable_btn,
                    if enabled {
                        "✓ 已开启"
                    } else {
                        "已关闭"
                    },
                    enabled,
                ),
                (layout.scene_reset_or_del_btn, "恢复默认", false),
                (layout.tp_shortcuts_btn, "‹ 返回", false),
            ] {
                draw_header_chip(
                    pixmap,
                    out_scale,
                    hs * out_scale,
                    rect,
                    label,
                    SETTINGS_CONTROL * hs * out_scale,
                    active,
                    palette,
                    font,
                );
            }
            draw_scene_columns(
                pixmap, out_scale, hs, layout, view, smart_cfg, palette, font,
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

        SettingsNavTarget::GlobalRing
        | SettingsNavTarget::BuiltinScene(_)
        | SettingsNavTarget::AppScene(_) => {
            // 1. 顶部情境感知触发模式 & 位置/缩放卡片
            let (tx, ty, tw, th) = scale_rect(layout.ctx_top_card_rect, out_scale);
            let tr = 10.0 * hs * out_scale;
            fill_rounded_rect(pixmap, tx, ty, tw, th, tr, palette.surface_1);
            stroke_rounded_rect(pixmap, tx, ty, tw, th, tr, 1.0 * out_scale, palette.key_border);

            let trig_mode = smart_cfg.normalized_trigger_mode();
            let lbl_left = tx + 10.0 * hs * out_scale;
            let r1_cy = (layout.smart_ctx_toggle.1 + layout.smart_ctx_toggle.3 * 0.52) as f32
                * out_scale;
            let r1_lbl_w = ((layout.smart_ctx_toggle.0 - layout.ctx_top_card_rect.0 - 16.0)
                .max(60.0) as f32)
                * out_scale;
            font.draw_left_text_fitted(
                &mut pixmap.as_mut(),
                "情境感知触发方式",
                lbl_left,
                r1_cy,
                SETTINGS_TITLE * hs * out_scale,
                r1_lbl_w,
                palette.fg,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.smart_ctx_toggle,
                if smart_cfg.enabled { "✓ 启用" } else { "已停用" },
                SETTINGS_CONTROL * hs * out_scale,
                smart_cfg.enabled,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.trigger_calm_btn,
                "静默微标",
                SETTINGS_CONTROL * hs * out_scale,
                smart_cfg.enabled && trig_mode == "calm",
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.trigger_pill_btn,
                "轻量胶囊",
                SETTINGS_CONTROL * hs * out_scale,
                smart_cfg.enabled && trig_mode == "pill",
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.trigger_auto_btn,
                "自动圆环",
                SETTINGS_CONTROL * hs * out_scale,
                smart_cfg.enabled && trig_mode == "auto",
                palette,
                font,
            );

            let r2_cy = (layout.smart_ctx_pos_ball.1 + layout.smart_ctx_pos_ball.3 * 0.52) as f32
                * out_scale;
            let r2_lbl_w = ((layout.radial_text_horiz_btn.0 - layout.ctx_top_card_rect.0 - 14.0)
                .max(44.0) as f32)
                * out_scale;
            font.draw_left_text_fitted(
                &mut pixmap.as_mut(),
                "扇区文字与位置",
                lbl_left,
                r2_cy,
                SETTINGS_CAPTION * hs * out_scale,
                r2_lbl_w,
                palette.fg_secondary,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.radial_text_horiz_btn,
                "水平",
                SETTINGS_DETAIL * hs * out_scale,
                view.radial_text_direction == RadialTextDirection::Horizontal,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.radial_text_radial_btn,
                "辐射",
                SETTINGS_DETAIL * hs * out_scale,
                view.radial_text_direction == RadialTextDirection::Radial,
                palette,
                font,
            );
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.radial_text_tangent_btn,
                "弧向",
                SETTINGS_DETAIL * hs * out_scale,
                view.radial_text_direction == RadialTextDirection::Tangent,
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
                SETTINGS_DETAIL * hs * out_scale,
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
                SETTINGS_DETAIL * hs * out_scale,
                smart_cfg.enabled && pos_cursor,
                palette,
                font,
            );
            let pct_lbl = format!("{}%", (smart_cfg.scale * 100.0).round() as i32);
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.ctx_scale_out,
                "−",
                16.0 * hs * out_scale,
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
                SETTINGS_DETAIL * hs * out_scale,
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
                16.0 * hs * out_scale,
                false,
                palette,
                font,
            );

            // 2. 一级横向场景分类胶囊条
            let app_cat_lbl = if smart_cfg.app_scenes.is_empty() {
                "✦ 专属应用".to_string()
            } else {
                format!("✦ 应用 ({})", smart_cfg.app_scenes.len())
            };
            let cat_labels: [&str; 6] = [
                "◎ 全局圆环",
                "📁 访达 (7)",
                "📋 选中文本",
                "✎ 输入框",
                "🪟 窗口分屏",
                &app_cat_lbl,
            ];
            for i in 0..6 {
                let rect = layout.scene_cat_pills[i].1;
                let active = match (i, view.nav) {
                    (0, SettingsNavTarget::GlobalRing) => true,
                    (1, SettingsNavTarget::BuiltinScene(idx)) if idx < 7 => true,
                    (2, SettingsNavTarget::BuiltinScene(7)) => true,
                    (3, SettingsNavTarget::BuiltinScene(8)) => true,
                    (4, SettingsNavTarget::BuiltinScene(9)) => true,
                    (5, SettingsNavTarget::AppScene(_)) => true,
                    _ => false,
                };
                draw_header_chip(
                    pixmap,
                    out_scale,
                    hs * out_scale,
                    rect,
                    cat_labels[i],
                    SETTINGS_DETAIL * hs * out_scale,
                    active,
                    palette,
                    font,
                );
            }
            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                layout.add_app_scene_btn,
                "+ 应用",
                SETTINGS_DETAIL * hs * out_scale,
                false,
                palette,
                font,
            );

            // 3. 二级折叠胶囊条（访达 7 子场景 / 自定义应用列表）
            const FINDER_SUB_SHORT: [&str; 7] = [
                "📄 文件",
                "📁 目录",
                "📦 压缩包",
                "☑ 多选",
                "✦ 空白处",
                "⏏ 磁盘",
                "🗑 废纸篓",
            ];
            for &(target, rect) in &layout.nav_scene_rows {
                let selected = view.nav == target;
                let lbl = match target {
                    SettingsNavTarget::BuiltinScene(idx) if idx < 7 => {
                        FINDER_SUB_SHORT[idx].to_string()
                    }
                    SettingsNavTarget::AppScene(idx) => smart_cfg
                        .app_scenes
                        .get(idx)
                        .map(|a| {
                            let n = if a.name.trim().is_empty() {
                                "未命名"
                            } else {
                                a.name.as_str()
                            };
                            format!("{} {}", a.icon.chars().next().unwrap_or('✦'), n)
                        })
                        .unwrap_or_else(|| "✦ 应用".to_string()),
                    _ => continue,
                };
                draw_header_chip(
                    pixmap,
                    out_scale,
                    hs * out_scale,
                    rect,
                    &lbl,
                    SETTINGS_DETAIL * hs * out_scale,
                    selected,
                    palette,
                    font,
                );
            }
            if layout.nav_scroll_prev.2 > 1.0 {
                draw_header_chip(
                    pixmap,
                    out_scale,
                    hs * out_scale,
                    layout.nav_scroll_prev,
                    "◀",
                    SETTINGS_CAPTION * hs * out_scale,
                    false,
                    palette,
                    font,
                );
                draw_header_chip(
                    pixmap,
                    out_scale,
                    hs * out_scale,
                    layout.nav_scroll_next,
                    "▶",
                    SETTINGS_CAPTION * hs * out_scale,
                    false,
                    palette,
                    font,
                );
            }

            // 4. 当前选中场景说明卡片 + 双栏扇区与动作库可视化编辑器
            let (hx, hy, hw, hh) = scale_rect(layout.scene_header_rect, out_scale);
            let hr = 10.0 * hs * out_scale;
            fill_rounded_rect(pixmap, hx, hy, hw, hh, hr, palette.surface_1);
            stroke_rounded_rect(
                pixmap,
                hx,
                hy,
                hw,
                hh,
                hr,
                1.0 * out_scale,
                palette.key_border,
            );

            match view.nav {
                SettingsNavTarget::GlobalRing => {
                    let txt_w = ((layout.scene_reset_or_del_btn.0
                        - layout.scene_header_rect.0
                        - 18.0 * layout.scale)
                        .max(60.0) as f32)
                        * out_scale;
                    let txt_left = hx + 10.0 * hs * out_scale;
                    font.draw_left_text_fitted(
                        &mut pixmap.as_mut(),
                        "◎ 全局默认快捷圆环",
                        txt_left,
                        hy + hh * 0.36,
                        SETTINGS_TITLE * hs * out_scale,
                        txt_w,
                        palette.fg,
                    );
                    font.draw_left_text_fitted(
                        &mut pixmap.as_mut(),
                        if cfg!(target_os = "macos") {
                            "长按悬浮球或圆环中心即可使用这些动作。无特殊情境时，单击也可展开。"
                        } else {
                            "无特殊情境时单击或长按悬浮球展开的扇区（自动智能置顶窗口分屏 / 桌面 / 划词入口）"
                        },
                        txt_left,
                        hy + hh * 0.74,
                        SETTINGS_CAPTION * hs * out_scale,
                        txt_w,
                        palette.fg_secondary,
                    );
                    draw_header_chip(
                        pixmap,
                        out_scale,
                        hs * out_scale,
                        layout.scene_reset_or_del_btn,
                        "恢复默认",
                        SETTINGS_CONTROL * hs * out_scale,
                        false,
                        palette,
                        font,
                    );
                }
                SettingsNavTarget::BuiltinScene(b_idx) => {
                    let scene = ALL_CONTEXT_SCENES[b_idx.min(ALL_CONTEXT_SCENES.len() - 1)];
                    let scene_on = is_builtin_scene_enabled(smart_cfg, scene);
                    let txt_w = ((layout.scene_enable_btn.0
                        - layout.scene_header_rect.0
                        - 18.0 * layout.scale)
                        .max(60.0) as f32)
                        * out_scale;
                    let txt_left = hx + 10.0 * hs * out_scale;
                    font.draw_left_text_fitted(
                        &mut pixmap.as_mut(),
                        scene.tab_label(),
                        txt_left,
                        hy + hh * 0.36,
                        SETTINGS_TITLE * hs * out_scale,
                        txt_w,
                        palette.fg,
                    );
                    font.draw_left_text_fitted(
                        &mut pixmap.as_mut(),
                        scene.subtitle(),
                        txt_left,
                        hy + hh * 0.74,
                        SETTINGS_CAPTION * hs * out_scale,
                        txt_w,
                        palette.fg_secondary,
                    );
                    draw_header_chip(
                        pixmap,
                        out_scale,
                        hs * out_scale,
                        layout.scene_enable_btn,
                        if scene_on { "✓ 已启用" } else { "已停用" },
                        SETTINGS_CONTROL * hs * out_scale,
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
                        SETTINGS_CONTROL * hs * out_scale,
                        false,
                        palette,
                        font,
                    );
                }
                SettingsNavTarget::AppScene(a_idx) => {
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
                        SETTINGS_DETAIL * hs * out_scale,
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
                        SETTINGS_DETAIL * hs * out_scale,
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
                        SETTINGS_DETAIL * hs * out_scale,
                        false,
                        palette,
                        font,
                    );

                    let hint_w = ((layout.scene_enable_btn.0
                        - layout.scene_header_rect.0
                        - 16.0 * layout.scale)
                        .max(60.0) as f32)
                        * out_scale;
                    let hint_cy = (layout.scene_enable_btn.1 + layout.scene_enable_btn.3 * 0.52)
                        as f32
                        * out_scale;
                    let hint_str = match front_app_hint.filter(|s| !s.trim().is_empty()) {
                        Some(f) => format!("前台应用为 {}，点「拾取前台」自动填入", f),
                        None => "匹配 Bundle ID 或应用名子串（支持逗号分隔多个应用）".to_string(),
                    };
                    font.draw_left_text_fitted(
                        &mut pixmap.as_mut(),
                        &hint_str,
                        hx + 10.0 * hs * out_scale,
                        hint_cy,
                        SETTINGS_CAPTION * hs * out_scale,
                        hint_w,
                        palette.fg_secondary,
                    );

                    draw_header_chip(
                        pixmap,
                        out_scale,
                        hs * out_scale,
                        layout.scene_enable_btn,
                        if app_on { "✓ 已启用" } else { "已停用" },
                        SETTINGS_DETAIL * hs * out_scale,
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
                        SETTINGS_DETAIL * hs * out_scale,
                        palette,
                        font,
                    );
                }
                _ => {}
            }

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
    let (fill, border, fg, _) =
        resolve_agent_card_colors(AgentCardStyle::Success, true, false, palette);
    let r = 7.0 * hs * out_scale;
    fill_rounded_rect(pixmap, rx, ry, rw, rh, r, fill);
    stroke_rounded_rect(pixmap, rx, ry, rw, rh, r, 1.15 * out_scale, border);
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
    let green = palette.success;
    let red = palette.danger;
    let amber = palette.warning;

    // 1. 顶部自动检查更新开关行
    draw_settings_row(
        pixmap,
        out_scale,
        layout,
        layout.upd_auto_on,
        "自动检查版本更新",
        "启动 8 秒后检查一次，此后每 6 小时检查一次",
        font,
        palette,
    );
    draw_header_chip(
        pixmap,
        out_scale,
        hs * out_scale,
        layout.upd_auto_on,
        "开启",
        SETTINGS_CONTROL * hs * out_scale,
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
        SETTINGS_CONTROL * hs * out_scale,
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
        _ => palette.key_border,
    };
    fill_rounded_rect(pixmap, cx, cy, cw, ch, cr, palette.surface_1);
    stroke_rounded_rect(pixmap, cx, cy, cw, ch, cr, 1.15 * out_scale, card_border);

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
        16.0 * hs * out_scale,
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
                        "发现新版本 v{}，安装前将校验 SHA-256 和代码签名",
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
        SETTINGS_CONTROL * hs * out_scale,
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
            SETTINGS_CAPTION * hs * out_scale,
            inner_w,
            palette.fg_secondary,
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
        SETTINGS_CONTROL * hs * out_scale,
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
            SETTINGS_CONTROL * hs * out_scale,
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
            SETTINGS_CONTROL * hs * out_scale,
            palette,
            font,
        );
    } else if status.has_newer_version() {
        if status.can_auto_install {
            let lbl = if status.state == UpdateState::Error {
                format!("重试下载并更新 v{}", status.latest_version)
            } else {
                format!("下载 v{} 并重启", status.latest_version)
            };
            draw_success_chip(
                pixmap,
                out_scale,
                hs,
                layout.upd_primary_btn,
                &lbl,
                SETTINGS_CONTROL * hs * out_scale,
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
                SETTINGS_CONTROL * hs * out_scale,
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
        SETTINGS_CONTROL * hs * out_scale,
        false,
        palette,
        font,
    );

    // 3. 更新日志（Release Notes）可滚动预览卡片
    let (nx, ny, nw, nh) = scale_rect(layout.upd_notes_card_rect, out_scale);
    fill_rounded_rect(pixmap, nx, ny, nw, nh, cr, palette.surface_1);
    stroke_rounded_rect(
        pixmap,
        nx,
        ny,
        nw,
        nh,
        cr,
        1.0 * out_scale,
        palette.key_border,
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
        SETTINGS_TITLE * hs * out_scale,
        ntitle_max_w,
        palette.fg.with_alpha(228),
    );

    let line_px = SETTINGS_CONTROL * hs * out_scale;
    let content_w = (nw - pad_x * 2.0).max(60.0);
    let wrapped = wrap_release_notes_lines(font, &status.release_notes, line_px, content_w);

    if wrapped.len() > SETTINGS_NOTES_VISIBLE_ROWS {
        draw_header_chip(
            pixmap,
            out_scale,
            hs * out_scale,
            layout.upd_notes_scroll_prev,
            "▲",
            SETTINGS_CAPTION * hs * out_scale,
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
            SETTINGS_CAPTION * hs * out_scale,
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
            SETTINGS_CONTROL * hs * out_scale,
            content_w,
            palette.fg_secondary,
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
    let green = palette.success;
    let red = palette.danger;
    let amber = palette.warning;

    // 1. 左栏：当前轮盘已启用扇区（可滚动 + 排序 + 移除 + 新建自定义动作）
    let (ax, ay, aw, ah) = scale_rect(layout.active_col_rect, out_scale);
    let cr = 10.0 * hs * out_scale;
    fill_rounded_rect(pixmap, ax, ay, aw, ah, cr, palette.surface_1);
    stroke_rounded_rect(
        pixmap,
        ax,
        ay,
        aw,
        ah,
        cr,
        1.0 * out_scale,
        palette.key_border,
    );

    let active_items = settings_active_items_for_view(smart_cfg, view);
    let shortcuts = view.nav == SettingsNavTarget::TrackpadShortcuts;
    let item_name = if shortcuts { "按键" } else { "扇区" };
    let ac_title = format!("当前{item_name} ({})", active_items.len());
    let ac_title_w =
        ((layout.active_scroll_prev.0 - layout.active_col_rect.0 - 12.0 * layout.scale).max(40.0)
            as f32)
            * out_scale;
    let ac_title_cy =
        (layout.active_scroll_prev.1 + layout.active_scroll_prev.3 * 0.52) as f32 * out_scale;
    font.draw_left_text_fitted(
        &mut pixmap.as_mut(),
        &ac_title,
        ax + 9.0 * hs * out_scale,
        ac_title_cy,
        SETTINGS_CONTROL * hs * out_scale,
        ac_title_w,
        palette.fg,
    );
    if active_items.len() > SETTINGS_ACTIVE_VISIBLE_ROWS {
        draw_header_chip(
            pixmap,
            out_scale,
            hs * out_scale,
            layout.active_scroll_prev,
            "▲",
            SETTINGS_CAPTION * hs * out_scale,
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
            SETTINGS_CAPTION * hs * out_scale,
            false,
            palette,
            font,
        );
    }

    if active_items.is_empty() {
        font.draw_text_fitted(
            &mut pixmap.as_mut(),
            &format!("暂无{item_name}，可从右侧动作库添加"),
            ax + aw * 0.5,
            ay + ah * 0.46,
            SETTINGS_CONTROL * hs * out_scale,
            aw - 20.0 * hs * out_scale,
            palette.fg_muted,
        );
    } else {
        for slot in &layout.active_slots {
            let Some(item) = active_items.get(slot.item_idx) else {
                continue;
            };
            let is_sel = slot.item_idx == view.selected_item_idx;
            let (rx, ry, rw, rh) = scale_rect(slot.row_rect, out_scale);
            let rr = 7.5 * hs * out_scale;
            let fill = if is_sel {
                palette.accent.with_alpha(30)
            } else {
                palette.surface_2
            };
            let border = if is_sel {
                palette.accent.with_alpha(225)
            } else {
                palette.key_border
            };
            fill_rounded_rect(pixmap, rx, ry, rw, rh, rr, fill);
            stroke_rounded_rect(
                pixmap,
                rx,
                ry,
                rw,
                rh,
                rr,
                (if is_sel { 1.45 } else { 0.9 }) * out_scale,
                border,
            );

            let style_dot = match CapsuleActionStyle::from_config_str(&item.style) {
                CapsuleActionStyle::Danger => red,
                CapsuleActionStyle::Success => green,
                CapsuleActionStyle::Warning => amber,
                CapsuleActionStyle::Primary | CapsuleActionStyle::Accent => palette.accent,
                _ => palette.fg_muted,
            };
            fill_circle(
                pixmap,
                rx + 9.0 * hs * out_scale,
                ry + rh * 0.5,
                3.1 * hs * out_scale,
                style_dot,
            );

            let text_left = rx + 16.0 * hs * out_scale;
            let up_x_px = (slot.up_rect.0 as f32) * out_scale;
            let text_w = (up_x_px - text_left - 4.0 * hs * out_scale).max(24.0);
            // Two lines share a slot even at the smallest supported window size.
            let list_scale = (hs * out_scale).min(rh / 35.0);
            let top_lbl = format!("{}  {}", slot.item_idx + 1, item.label);
            font.draw_left_text_fitted(
                &mut pixmap.as_mut(),
                &top_lbl,
                text_left,
                ry + rh * 0.32,
                SETTINGS_CONTROL * list_scale,
                text_w,
                palette.fg,
            );
            font.draw_left_text_fitted(
                &mut pixmap.as_mut(),
                &item.action,
                text_left,
                ry + rh * 0.73,
                SETTINGS_CAPTION * list_scale,
                text_w,
                palette.fg_secondary,
            );

            draw_header_chip(
                pixmap,
                out_scale,
                hs * out_scale,
                slot.up_rect,
                "↑",
                SETTINGS_CAPTION * hs * out_scale,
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
                SETTINGS_CAPTION * hs * out_scale,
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
                SETTINGS_CAPTION * hs * out_scale,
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
        SETTINGS_CONTROL * hs * out_scale,
        true,
        palette,
        font,
    );

    // 2. 右栏：动作库 / 扇区属性编辑器
    let (dx, dy, dw, dh) = scale_rect(layout.detail_col_rect, out_scale);
    fill_rounded_rect(pixmap, dx, dy, dw, dh, cr, palette.surface_1);
    stroke_rounded_rect(
        pixmap,
        dx,
        dy,
        dw,
        dh,
        cr,
        1.0 * out_scale,
        palette.key_border,
    );

    let lib_items = settings_library_for_nav(view.nav);
    let lib_tab_lbl = format!("+ 动作库 ({})", lib_items.len());
    draw_header_chip(
        pixmap,
        out_scale,
        hs * out_scale,
        layout.tab_library_btn,
        &lib_tab_lbl,
        SETTINGS_CONTROL * hs * out_scale,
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
        SETTINGS_CONTROL * hs * out_scale,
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
                if shortcuts {
                    "点选动作添加到快捷栏"
                } else {
                    "点选动作添加到圆环"
                },
                dx + 8.0 * hs * out_scale + sub_w * 0.5,
                sub_cy,
                SETTINGS_DETAIL * hs * out_scale,
                sub_w,
                palette.fg_secondary,
            );
            if lib_items.len() > SETTINGS_LIB_VISIBLE_ROWS {
                draw_header_chip(
                    pixmap,
                    out_scale,
                    hs * out_scale,
                    layout.lib_scroll_prev,
                    "▲",
                    SETTINGS_CAPTION * hs * out_scale,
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
                    SETTINGS_CAPTION * hs * out_scale,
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
                    green.with_alpha(14)
                } else {
                    palette.surface_2
                };
                let border = palette.key_border;
                fill_rounded_rect(pixmap, rx, ry, rw, rh, rr, fill);
                stroke_rounded_rect(pixmap, rx, ry, rw, rh, rr, 1.0 * out_scale, border);

                let tag_w = 54.0 * hs * out_scale;
                let txt_w = rw - tag_w - 16.0 * hs * out_scale;
                let list_scale = (hs * out_scale).min(rh / 35.0);
                let txt_x = rx + 12.0 * hs * out_scale;
                font.draw_left_text_fitted(
                    &mut pixmap.as_mut(),
                    cand.label,
                    txt_x,
                    ry + rh * 0.32,
                    SETTINGS_CONTROL * list_scale,
                    txt_w,
                    palette.fg,
                );
                font.draw_left_text_fitted(
                    &mut pixmap.as_mut(),
                    cand.desc,
                    txt_x,
                    ry + rh * 0.73,
                    SETTINGS_CAPTION * list_scale,
                    txt_w,
                    palette.fg_secondary,
                );
                font.draw_text_fitted(
                    &mut pixmap.as_mut(),
                    if already { "✓ 已添加" } else { "+ 添加" },
                    rx + rw - tag_w * 0.56,
                    ry + rh * 0.52,
                    SETTINGS_DETAIL * hs * out_scale,
                    tag_w - 4.0 * out_scale,
                    if already { green } else { palette.accent },
                );
            }
        }

        SettingsRightTab::Editor => {
            let Some(cur_item) = active_items.get(view.selected_item_idx) else {
                font.draw_text_fitted(
                    &mut pixmap.as_mut(),
                    &format!("请先在左侧选择{item_name}或点「+ 新建自定义动作」"),
                    dx + dw * 0.5,
                    dy + dh * 0.5,
                    SETTINGS_CONTROL * hs * out_scale,
                    dw - 20.0 * hs * out_scale,
                    palette.fg_secondary,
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
            let cap_x = dx + 9.0 * hs * out_scale;
            let caption_offset =
                ((layout.item_label_field.1 - layout.tab_editor_btn.1 - layout.tab_editor_btn.3)
                    * 0.5) as f32;
            font.draw_left_text_fitted(
                &mut pixmap.as_mut(),
                &format!("{item_name}名称（可用软键盘输入或粘贴）"),
                cap_x,
                (layout.item_label_field.1 as f32 - caption_offset) * out_scale,
                SETTINGS_CAPTION * hs * out_scale,
                cap_w,
                palette.fg_secondary,
            );
            draw_settings_input_box(
                pixmap,
                out_scale,
                hs,
                layout.item_label_field,
                lbl_val,
                &format!("输入{item_name}名称"),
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
                SETTINGS_DETAIL * hs * out_scale,
                false,
                palette,
                font,
            );

            font.draw_left_text_fitted(
                &mut pixmap.as_mut(),
                "触发动作（快捷键、命令或文本）",
                cap_x,
                (layout.item_action_field.1 as f32 - caption_offset) * out_scale,
                SETTINGS_CAPTION * hs * out_scale,
                cap_w,
                palette.fg_secondary,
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
                SETTINGS_DETAIL * hs * out_scale,
                false,
                palette,
                font,
            );

            font.draw_left_text_fitted(
                &mut pixmap.as_mut(),
                "快捷动作模板",
                cap_x,
                (layout.template_btns[0].1 as f32 - caption_offset) * out_scale,
                SETTINGS_CAPTION * hs * out_scale,
                cap_w,
                palette.fg_secondary,
            );
            for (i, &(tlbl, tact, _)) in view.nav.action_templates().iter().enumerate() {
                draw_header_chip(
                    pixmap,
                    out_scale,
                    hs * out_scale,
                    layout.template_btns[i],
                    tlbl,
                    SETTINGS_CAPTION * hs * out_scale,
                    cur_item.action == tact,
                    palette,
                    font,
                );
            }

            font.draw_left_text_fitted(
                &mut pixmap.as_mut(),
                &format!("{item_name}配色"),
                cap_x,
                (layout.style_btns[0].1 as f32 - caption_offset) * out_scale,
                SETTINGS_CAPTION * hs * out_scale,
                cap_w,
                palette.fg_secondary,
            );
            let cur_style_key = CapsuleActionStyle::from_config_str(&cur_item.style).to_config_str();
            for (i, &(skey, slbl)) in SETTINGS_ITEM_STYLES.iter().enumerate() {
                draw_header_chip(
                    pixmap,
                    out_scale,
                    hs * out_scale,
                    layout.style_btns[i],
                    slbl,
                    SETTINGS_DETAIL * hs * out_scale,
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
                    SETTINGS_CONTROL * hs * out_scale,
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
                    SETTINGS_CONTROL * hs * out_scale,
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
                    if shortcuts {
                        "从快捷栏移除此按键"
                    } else {
                        "从当前轮盘移除此扇区"
                    },
                    SETTINGS_CONTROL * hs * out_scale,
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
    first_control: (f64, f64, f64, f64),
    title: &str,
    sub: &str,
    font: &FontRenderer,
    palette: &ResolvedPalette,
) {
    let s = layout.scale as f32;
    let hs = s.max(0.65);
    let card_x = (layout.right_pane_x as f32) * out_scale;
    let card_w = (layout.right_pane_w as f32) * out_scale;
    let y = (first_control.1 + first_control.3 * 0.5) as f32 * out_scale;
    let card_h = layout.gen_row_h as f32 * out_scale;
    let card_y = y - card_h * 0.5;
    let cr = 12.0 * s * out_scale;
    fill_rounded_rect(pixmap, card_x, card_y, card_w, card_h, cr, palette.surface_1);
    stroke_rounded_rect(
        pixmap,
        card_x,
        card_y,
        card_w,
        card_h,
        cr,
        0.9 * out_scale,
        palette.key_border,
    );

    let lx = (layout.gen_label_x as f32) * out_scale;
    let max_w = (first_control.0 as f32 - 12.0 * s) * out_scale - lx;
    font.draw_left_text_fitted(
        &mut pixmap.as_mut(),
        title,
        lx,
        y - 10.0 * s * out_scale,
        SETTINGS_TITLE * hs * out_scale,
        max_w,
        palette.fg,
    );
    font.draw_left_text_fitted(
        &mut pixmap.as_mut(),
        sub,
        lx,
        y + 11.0 * s * out_scale,
        SETTINGS_DETAIL * hs * out_scale,
        max_w,
        palette.fg_secondary,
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
// 手机式屏幕底边手势浮层（iOS 弹性底部小白条 Home Bar）
// ============================================================================

pub const HOME_BAR_WIN_W: u32 = 340;
pub const HOME_BAR_WIN_H: u32 = 104;
pub const HOME_BAR_GRAB_W: u32 = 280;
pub const HOME_BAR_GRAB_H: u32 = 24;

/// 渲染每块屏幕底部的直连交互式小白条热区（6% 微透明触控握垫确保免像素瞄准直接抓取，不触发自动收缩 Dock 与最大化窗口底边缩放）
pub fn draw_home_bar_grab_pill(
    pixmap: &mut Pixmap,
    out_scale: f32,
    show_pill: bool,
    hidden_during_drag: bool,
    dimmed: bool,
    idle_opacity: f32,
    transparency: u8,
) {
    pixmap.fill(Color::TRANSPARENT);
    let s = out_scale.max(1.0);
    let w = (HOME_BAR_GRAB_W as f32) * s;
    let h = (HOME_BAR_GRAB_H as f32) * s;

    // 仅补偿抓取垫，使其合成后仍为 15/255，保留 WindowServer 的命中区域。
    // 可见的小白条与其他浮层一样跟随全局透明度。
    let pad_alpha = (15.0 * 100.0 / f32::from(100 - transparency)).round() as u8;
    let pad_w = 252.0 * s;
    let pad_h = 20.0 * s;
    fill_rounded_rect(
        pixmap,
        (w - pad_w) * 0.5,
        (h - pad_h) * 0.5,
        pad_w,
        pad_h,
        pad_h * 0.5,
        RgbaColor::new(15, 23, 42, pad_alpha),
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

// ============================================================================
// 虚拟触控板外部指针定位信标与待机停泊小环（Cursor Beacon & Parking Halo）
// ============================================================================

pub const CURSOR_BEACON_WIN_SIZE: u32 = 136;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CursorBeaconVisual {
    pub local_cx: f32,
    pub local_cy: f32,
    /// `Some(0.0..=1.0)` 表示正在播放从大到小向心聚拢合焦动画
    pub beacon_progress: Option<f32>,
    /// 未滑动待机时是否常驻微光停泊小环
    pub show_halo: bool,
    /// 待机超过静置阈值后降低停泊环存在感
    pub halo_dimmed: bool,
}

impl Default for CursorBeaconVisual {
    fn default() -> Self {
        let center = CURSOR_BEACON_WIN_SIZE as f32 * 0.5;
        Self {
            local_cx: center,
            local_cy: center,
            beacon_progress: None,
            show_halo: false,
            halo_dimmed: false,
        }
    }
}

impl CursorBeaconVisual {
    pub fn is_visible(&self) -> bool {
        self.beacon_progress.is_some() || self.show_halo
    }
}

/// 计算指针定位浮窗左上角坐标及光标热点在浮窗内的局部圆心坐标。
/// - `clamp_to_output = true`（Linux Wayland Layer-Shell）：保证窗口 margin 非负且不越出输出边界，屏幕边角处由局部圆心偏移精准贴合光标尖端；
/// - `clamp_to_output = false`（macOS 多屏全局坐标）：允许浮窗悬挑出屏幕边缘，局部圆心保留亚像素精度。
pub fn cursor_beacon_window_placement(
    cursor_x: f64,
    cursor_y: f64,
    screen_w: u32,
    screen_h: u32,
    clamp_to_output: bool,
) -> (i32, i32, f32, f32) {
    let half = CURSOR_BEACON_WIN_SIZE as f64 * 0.5;
    let raw_wx = (cursor_x - half).round() as i32;
    let raw_wy = (cursor_y - half).round() as i32;
    let (wx, wy) = if clamp_to_output {
        let max_x = (screen_w as i32 - CURSOR_BEACON_WIN_SIZE as i32).max(0);
        let max_y = (screen_h as i32 - CURSOR_BEACON_WIN_SIZE as i32).max(0);
        (raw_wx.clamp(0, max_x), raw_wy.clamp(0, max_y))
    } else {
        (raw_wx, raw_wy)
    };
    let lcx = (cursor_x - wx as f64).clamp(2.0, CURSOR_BEACON_WIN_SIZE as f64 - 2.0) as f32;
    let lcy = (cursor_y - wy as f64).clamp(2.0, CURSOR_BEACON_WIN_SIZE as f64 - 2.0) as f32;
    (wx, wy, lcx, lcy)
}

/// 渲染零抢焦点、完全点击穿透的外部指针向心聚拢合焦信标与待机微光停泊小环
pub fn draw_cursor_beacon(
    pixmap: &mut Pixmap,
    out_scale: f32,
    vis: &CursorBeaconVisual,
    palette: &ResolvedPalette,
) {
    pixmap.fill(Color::TRANSPARENT);
    if !vis.is_visible() {
        return;
    }

    let s = out_scale.max(1.0);
    let cx = vis.local_cx * s;
    let cy = vis.local_cy * s;
    let shadow_ink = RgbaColor::new(8, 14, 24, 255);
    let light_rim = RgbaColor::new(255, 255, 255, 255);

    if let Some(raw_p) = vis.beacon_progress {
        let p = raw_p.clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - p).powi(3);
        let end_r = if vis.show_halo { 11.0 } else { 9.0 };
        let r_logical = 56.0 + (end_r - 56.0) * eased;
        let r = r_logical * s;

        let fade_in = (p / 0.10).clamp(0.32, 1.0);
        let tail = if vis.show_halo {
            if p <= 0.72 {
                1.0
            } else {
                let k = ((p - 0.72) / 0.28).clamp(0.0, 1.0);
                1.0 + (0.72 - 1.0) * k
            }
        } else if p <= 0.72 {
            1.0
        } else {
            ((1.0 - p) / 0.28).clamp(0.0, 1.0)
        };
        let env = (fade_in * tail).clamp(0.0, 1.0);
        if env <= 0.005 {
            return;
        }

        // 1. 柔和内部聚光微洗层
        fill_circle(
            pixmap,
            cx,
            cy,
            r,
            palette.accent.with_alpha((26.0 * env).round() as u8),
        );

        // 2. 外侧残影追随环（强化余光向心收缩动势）
        if p < 0.74 {
            let echo_k = (1.0 - p / 0.74).clamp(0.0, 1.0);
            let r_echo = (r_logical + 10.5 * (1.0 - eased)).min(65.0) * s;
            stroke_circle(
                pixmap,
                cx,
                cy,
                r_echo,
                1.05 * s,
                palette
                    .accent
                    .with_alpha((78.0 * env * echo_k).round() as u8),
            );
        }

        // 3. 双层高反差主合焦环（深色外衬保证纯白背景醒目，亮色内环保证暗黑终端醒目）
        let ring_w = (2.5 - 0.85 * eased) * s;
        stroke_circle(
            pixmap,
            cx,
            cy,
            r,
            ring_w + 1.35 * s,
            shadow_ink.with_alpha((118.0 * env).round() as u8),
        );
        stroke_circle(
            pixmap,
            cx,
            cy,
            r,
            ring_w,
            palette.accent.with_alpha((236.0 * env).round() as u8),
        );
        stroke_circle(
            pixmap,
            cx,
            cy,
            (r - 0.95 * s).max(1.0),
            0.8 * s,
            light_rim.with_alpha((124.0 * env).round() as u8),
        );

        // 4. 十字准星合焦刻度短线（前 75% 收敛期显示）
        if p < 0.75 {
            let tick_k = (1.0 - p / 0.75).clamp(0.0, 1.0);
            let tick_in = r + 1.8 * s;
            let tick_out = (r + (7.0 - 4.0 * eased) * s).min((CURSOR_BEACON_WIN_SIZE as f32 - 1.5) * s);
            if tick_out > tick_in + 0.8 * s {
                let tick_shadow = shadow_ink.with_alpha((96.0 * env * tick_k).round() as u8);
                let tick_col = palette
                    .accent
                    .mix(light_rim, 0.25)
                    .with_alpha((205.0 * env * tick_k).round() as u8);
                for (ux, uy) in [(1.0f32, 0.0f32), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                    draw_line(
                        pixmap,
                        cx + ux * tick_in,
                        cy + uy * tick_in,
                        cx + ux * tick_out,
                        cy + uy * tick_out,
                        2.3 * s,
                        tick_shadow,
                    );
                    draw_line(
                        pixmap,
                        cx + ux * tick_in,
                        cy + uy * tick_in,
                        cx + ux * tick_out,
                        cy + uy * tick_out,
                        1.35 * s,
                        tick_col,
                    );
                }
            }
        }

        // 5. 指针尖端热点靶心
        fill_circle(
            pixmap,
            cx,
            cy,
            3.3 * s,
            shadow_ink.with_alpha((112.0 * env).round() as u8),
        );
        fill_circle(
            pixmap,
            cx,
            cy,
            2.35 * s,
            palette
                .accent
                .mix(light_rim, 0.34)
                .with_alpha((220.0 * env).round() as u8),
        );
        return;
    }

    // 未触摸待机态：微光停泊小环（即使硬件光标被系统隐藏也能清晰预判左/右键落点）
    let op: f32 = if vis.halo_dimmed { 0.56 } else { 1.0 };
    let r = 11.0 * s;
    fill_circle(
        pixmap,
        cx,
        cy,
        r,
        palette.accent.with_alpha((20.0 * op).round() as u8),
    );
    stroke_circle(
        pixmap,
        cx,
        cy,
        r,
        2.55 * s,
        shadow_ink.with_alpha((90.0 * op).round() as u8),
    );
    stroke_circle(
        pixmap,
        cx,
        cy,
        r,
        1.45 * s,
        palette.accent.with_alpha((170.0 * op).round() as u8),
    );
    stroke_circle(
        pixmap,
        cx,
        cy,
        (r - 0.85 * s).max(1.0),
        0.7 * s,
        light_rim.with_alpha((84.0 * op).round() as u8),
    );
    fill_circle(
        pixmap,
        cx,
        cy,
        3.05 * s,
        shadow_ink.with_alpha((104.0 * op).round() as u8),
    );
    fill_circle(
        pixmap,
        cx,
        cy,
        2.15 * s,
        palette
            .accent
            .mix(light_rim, 0.28)
            .with_alpha((192.0 * op).round() as u8),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wayland_global_transparency_scales_premultiplied_bgra_once() {
        let mut pixmap = Pixmap::new(3, 1).unwrap();
        let rgba = [100, 200, 255, 255, 10, 40, 70, 80, 0, 0, 0, 0];
        pixmap.data_mut().copy_from_slice(&rgba);
        let mut dst = [0; 12];
        for percent in [0, 50, 80, 50, 0] {
            copy_pixmap_to_argb8888(&pixmap, &mut dst, percent);
            let expected = match percent {
                0 => [255, 200, 100, 255, 70, 40, 10, 80, 0, 0, 0, 0],
                50 => [128, 100, 50, 128, 35, 20, 5, 40, 0, 0, 0, 0],
                _ => [51, 40, 20, 51, 14, 8, 2, 16, 0, 0, 0, 0],
            };
            assert_eq!(dst, expected);
            assert_eq!(pixmap.data(), rgba);
        }
    }

    #[test]
    fn global_transparency_slider_and_reset_fit_small_and_full_settings() {
        let cfg = SmartContextConfig::default();
        let view = SettingsCenterViewState::default();
        let upd = UpdateStatus::default();
        for (w, h) in [(464, 352), (640, 480), (1696, 1200)] {
            let layout = SettingsUiLayout::compute(w, h, &cfg, &view);
            let (x, y, width, height) = layout.transparency_slider;
            let hit = |x| layout.hit_test(x, y + height / 2.0, &view, false, &upd);
            let (start, length) = layout.transparency_track();
            assert!(layout.theme_preset_btns[0].1 + height < y);
            assert!(y + height < layout.alpha_out_btn.1);
            assert!(x + width < layout.transparency_val_rect.0);
            assert_eq!(hit(x + 1.0), SettingsHit::TransparencySlider(0));
            assert_eq!(hit(x + width - 1.0), SettingsHit::TransparencySlider(80));
            for percent in 0..=MAX_TRANSPARENCY_PERCENT {
                let pos = start + length * f64::from(percent) / f64::from(MAX_TRANSPARENCY_PERCENT);
                assert_eq!(hit(pos), SettingsHit::TransparencySlider(percent));
            }
            let (rx, _, rw, _) = layout.transparency_reset_btn;
            assert_eq!(hit(rx + rw / 2.0), SettingsHit::ResetTransparency);
            assert!(layout.toggle_mouse.1 + height < layout.autostart_on.1);
            assert!(layout.autostart_on.1 + height < layout.restore_on.1);
            assert!(layout.restore_on.1 + height < layout.tap_ring.1);
            assert!(layout.tap_ring.1 + height < layout.hide_ball_btn.1);
            assert!(layout.hide_ball_btn.1 + height < layout.gen_note_y);
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_chinese_uses_a_drawable_primary_face_at_em_size() {
        let font = FontRenderer::load_system_cjk();
        for ch in "设置中A1".chars() {
            assert_eq!(font.resolve_char_glyph(ch).map(|(i, _)| i), Some(0), "{ch}");
        }
        // PingFang has 1.4 em line height. Two full-width glyphs should still
        // advance exactly two em, including on Retina displays.
        for scale in [1.0, 2.0, 3.0] {
            let size = SETTINGS_TITLE * scale;
            let width = font.measure_text_width("设置", size);
            assert!((width - 2.0 * size).abs() < 0.1, "width = {width}");
        }
        let data = font.fonts[0].font_data();
        let chosen = cjk_face_index(data).unwrap();
        let is_pingfang_sc = |index| {
            ttf_parser::Face::parse(data, index)
                .unwrap()
                .names()
                .into_iter()
                .any(|name| {
                    name.name_id == ttf_parser::name_id::POST_SCRIPT_NAME
                        && name.to_string().as_deref() == Some("PingFangSC-Regular")
                })
        };
        if (0..ttf_parser::fonts_in_collection(data).unwrap_or(1)).any(is_pingfang_sc) {
            assert!(is_pingfang_sc(chosen));
        }
    }

    #[test]
    fn long_labels_preserve_the_command_or_the_editing_caret() {
        let font = FontRenderer::load_system_cjk();
        let text = "submit:这是一段很长的中英文混排内容 with an ending|";
        for scale in [1.0, 2.0, 3.0] {
            let size = SETTINGS_CONTROL * scale;
            let limit = 110.0 * scale;
            for editing in [false, true] {
                let (label, fitted, width) = font.fit_label(text, size, limit, editing);
                if editing {
                    assert!(label.starts_with('…') && label.ends_with("ending|"));
                } else {
                    assert!(label.starts_with("submit:") && label.ends_with('…'));
                }
                assert!(fitted >= size * 0.85);
                assert!(width <= limit);
                assert!((font.measure_text_width(&label, fitted) - width).abs() < 0.01);
            }
        }
    }

    #[test]
    fn settings_rows_and_editor_fit_compact_and_full_windows() {
        use SettingsNavTarget::*;
        let mut cfg = SmartContextConfig::default();
        cfg.app_scenes
            .push(crate::config::CustomAppSceneConfig::default());
        for (w, h) in [(464, 352), (640, 480), (800, 600), (1696, 1200)] {
            for nav in [
                General,
                InputDeck,
                EdgeGestures,
                TrackpadShortcuts,
                Updates,
                GlobalRing,
                BuiltinScene(0),
                AppScene(0),
            ] {
                let view = SettingsCenterViewState {
                    nav,
                    right_tab: SettingsRightTab::Editor,
                    ..Default::default()
                };
                let layout = SettingsUiLayout::compute(w, h, &cfg, &view);
                assert!(layout.width <= f64::from(w - 24));
                assert!(layout.height <= f64::from(h - 32));
                let bottom = layout.sidebar_rect.1 + layout.sidebar_rect.3;
                if nav.has_action_editor() {
                    let last_style = layout.style_btns.last().unwrap();
                    assert!(last_style.1 + last_style.3 < layout.editor_finish_btn.1);
                    assert!(
                        layout.item_label_field.1
                            - layout.tab_editor_btn.1
                            - layout.tab_editor_btn.3
                            > SETTINGS_CAPTION as f64 * layout.scale
                    );
                    let last = layout.lib_rows.last().unwrap().1;
                    assert!(last.1 + last.3 <= bottom);
                    continue;
                }
                let last_control = match nav {
                    General => layout.quit_btn,
                    InputDeck => layout.agent_config_btn,
                    EdgeGestures => layout.edge_fs_double_btn,
                    Updates => layout.upd_auto_off,
                    _ => unreachable!(),
                };
                let row_end = last_control.1 + (last_control.3 + layout.gen_row_h) * 0.5;
                assert!(row_end <= bottom + 0.01);
                if nav == Updates {
                    assert!(row_end < layout.upd_status_card_rect.1);
                } else if nav != EdgeGestures {
                    assert!(row_end < layout.gen_note_y);
                }
            }
        }
    }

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
        assert_eq!(z.hit_test(60.0, 15.0), TrackpadHit::Shortcut(0));
        assert_eq!(z.hit_test(60.0, z.header_y + 15.0), TrackpadHit::HeaderDrag);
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
    fn trackpad_shortcuts_preserve_gesture_area_and_isolate_gaps_at_all_scales() {
        for scale in [TRACKPAD_MIN_SCALE, 0.86, 1.0, TRACKPAD_MAX_SCALE] {
            let mut cfg = TrackpadConfig::default();
            let pad = TrackpadZones::compute(&cfg, scale);
            let buttons: Vec<_> = pad.shortcut_buttons().collect();
            assert_eq!(buttons.len(), 5);
            for (i, (hit, (x, y, w, h))) in buttons.iter().copied().enumerate() {
                assert_eq!(hit, TrackpadHit::Shortcut(i));
                assert!(x >= 0.0 && x + w <= pad.width && w >= 30.0);
                assert!(y >= 0.0 && y + h < pad.header_y);
                assert_eq!(pad.hit_test(x + w * 0.5, y + h * 0.5), hit);
                assert_eq!(pad.hit_test(x - 1.0, y + h * 0.5), TrackpadHit::ShortcutGap);
                assert_eq!(pad.hit_test(x + 1.0, y + h + 1.0), TrackpadHit::Background);
            }
            let (x, y, w, h) = pad.shortcut_row;
            assert_eq!(pad.hit_test(x, y + 1.0), TrackpadHit::Background);
            assert_eq!(pad.hit_test(x + w, y + 1.0), TrackpadHit::Background);
            let gap_y = (y + h + pad.header_y) * 0.5;
            for lx in 0..pad.width as u32 {
                assert_eq!(pad.hit_test(lx as f64, gap_y), TrackpadHit::Background);
            }
            assert_eq!(
                pad.hit_test(x + 10.0, pad.header_y + pad.header_h * 0.5),
                TrackpadHit::HeaderDrag
            );
            cfg.show_shortcut_bar = false;
            let hidden = TrackpadZones::compute(&cfg, scale);
            assert_eq!(hidden.shortcut_buttons().count(), 0);
            assert_eq!(pad.width, hidden.width);
            let dy = pad.height - hidden.height;
            assert_eq!(hidden.header_y, 0.0);
            assert!((pad.header_y - dy).abs() < 0.001);
            assert_eq!(pad.header_h, hidden.header_h);
            for (on, off) in [
                (pad.voice_btn.unwrap(), hidden.voice_btn.unwrap()),
                (
                    pad.switch_agent_btn.unwrap(),
                    hidden.switch_agent_btn.unwrap(),
                ),
                (pad.settings_btn, hidden.settings_btn),
                (pad.close_btn, hidden.close_btn),
                (pad.pad_rect, hidden.pad_rect),
                (pad.scroll_rect, hidden.scroll_rect),
                (pad.btn_left, hidden.btn_left),
                (pad.resize_handle, hidden.resize_handle),
            ] {
                assert_eq!((on.0, on.2), (off.0, off.2));
                assert!((on.1 - off.1 - dy).abs() < 0.001);
                assert!((on.3 - off.3).abs() < 0.001);
            }
            cfg.show_shortcut_bar = true;
            cfg.shortcuts.clear();
            let empty = TrackpadZones::compute(&cfg, scale);
            assert_eq!(empty.header_y, 0.0);
            assert_eq!(empty.height, hidden.height);
            assert_eq!(empty.pad_rect, hidden.pad_rect);
            assert_eq!(empty.shortcut_buttons().count(), 0);
        }
    }

    #[test]
    fn trackpad_shortcuts_page_through_all_actions_with_a_fixed_pager() {
        for count in [1, 6, 7, 10, 11, 24] {
            let mut cfg = TrackpadConfig::default();
            cfg.shortcuts.resize(count, cfg.shortcuts[0].clone());
            let mut pad = TrackpadZones::compute(&cfg, TRACKPAD_MIN_SCALE);
            let mut items = Vec::new();
            let mut pager = None;
            for _ in 0..pad.shortcut_pages() {
                for (hit, rect @ (x, y, w, h)) in pad.shortcut_buttons() {
                    assert_eq!(pad.hit_test(x + w * 0.5, y + h * 0.5), hit);
                    match hit {
                        TrackpadHit::Shortcut(i) => items.push(i),
                        TrackpadHit::NextShortcutPage => {
                            assert_eq!(*pager.get_or_insert(rect), rect)
                        }
                        _ => panic!("unexpected hit {hit:?}"),
                    }
                }
                pad.next_shortcut_page();
            }
            assert_eq!(pager.is_some(), count > 6);
            assert_eq!(items, (0..count).collect::<Vec<_>>());
            assert_eq!(pad.shortcut_page, 0);
        }
    }

    #[test]
    fn trackpad_header_switches_zoom_and_resize_are_hittable() {
        let cfg = TrackpadConfig::default();
        let z = TrackpadZones::compute(&cfg, 1.0);
        assert!(z.switch_keyboard_btn.is_none());
        let (agx, agy, agw, agh) = z.switch_agent_btn.expect("input deck toggle switch");
        assert_eq!(
            z.hit_test(agx + agw * 0.5, agy + agh * 0.5),
            TrackpadHit::SwitchAgentBtn
        );
        let (sgx, sgy, sgw, sgh) = z.settings_btn;
        assert_eq!(
            z.hit_test(sgx + sgw * 0.5, sgy + sgh * 0.5),
            TrackpadHit::SettingsBtn
        );
        let (cx, cy, cw, ch) = z.close_btn;
        assert_eq!(
            z.hit_test(cx + cw * 0.5, cy + ch * 0.5),
            TrackpadHit::CloseBtn
        );
        let (rhx, rhy, rhw, rhh) = z.resize_handle;
        assert_eq!(
            z.hit_test(rhx + rhw * 0.5, rhy + rhh * 0.5),
            TrackpadHit::ResizeHandle
        );
    }

    #[test]
    fn trackpad_screenshot_highlights_the_action_and_leaves_gestures_available() {
        let mut cfg = crate::config::AppConfig::default();
        cfg.trackpad.shortcuts.swap(1, 3);
        cfg.trackpad.shortcuts[1].label = "框选".into();
        let font = FontRenderer::load_system_cjk();
        for (scale, preset) in [(TRACKPAD_MIN_SCALE, "daylight"), (1.0, "obsidian")] {
            cfg.theme.preset = preset.into();
            let palette = cfg.resolve_palette();
            let zones = TrackpadZones::compute(&cfg.trackpad, scale);
            let draw = |screenshot| {
                let mut image = Pixmap::new(zones.width as u32, zones.height as u32).unwrap();
                draw_trackpad(
                    &mut image,
                    1.0,
                    &zones,
                    &cfg.trackpad.shortcuts,
                    TrackpadShortcutFeedback {
                        pressed: None,
                        screenshot,
                    },
                    false,
                    false,
                    false,
                    false,
                    None,
                    false,
                    false,
                    false,
                    &palette,
                    &font,
                );
                image
            };
            let idle = draw(None);
            let selecting = draw(Some(ScreenshotHint::Selecting));
            let copied = draw(Some(ScreenshotHint::Copied));
            let (x, y, w, h) = zones.shortcut_buttons().nth(1).unwrap().1;
            let key_pixel = |p: &Pixmap| {
                p.pixel((x + w * 0.23) as u32, (y + h * 0.5) as u32)
                    .unwrap()
            };
            assert_ne!(key_pixel(&idle), key_pixel(&selecting));
            assert_eq!(key_pixel(&idle), key_pixel(&copied));
            let (x, y, w, h) = zones.pad_rect;
            let (cx, cy) = (x + w / 2.0, y + h / 2.0);
            assert_eq!(zones.hit_test(cx, cy), TrackpadHit::MainPad);
            let middle = |p: &Pixmap| {
                p.clone_rect(
                    tiny_skia::IntRect::from_xywh(cx as i32 - 40, cy as i32 - 20, 80, 40).unwrap(),
                )
                .unwrap()
            };
            assert!(middle(&idle).data() != middle(&selecting).data());
            assert!(middle(&idle).data() != middle(&copied).data());
        }
    }

    #[test]
    fn trackpad_voice_pill_hits_scales_and_hides_when_disabled_in_config() {
        let mut cfg = TrackpadConfig::default();
        assert!(cfg.show_voice_button);

        // 1. 标准倍率 (1.0x)：显示完整胶囊且位于输入台切换按钮左侧、不挤压标题区
        let z_full = TrackpadZones::compute(&cfg, 1.0);
        assert!(!z_full.voice_btn_compact);
        let vr = z_full.voice_btn.expect("voice pill enabled by default");
        let ar = z_full.switch_agent_btn.expect("input deck switch");
        assert!(vr.0 + vr.2 < ar.0, "voice pill should not overlap input deck btn");
        assert!(vr.0 >= 80.0, "voice pill must leave ample room for grip and title");
        assert_eq!(
            z_full.hit_test(vr.0 + vr.2 * 0.5, vr.1 + vr.3 * 0.5),
            TrackpadHit::VoiceBtn
        );

        // 2. 最小倍率 (0.55x)：自动切换为紧凑图标胶囊，不与左侧拖拽横条冲突
        let z_min = TrackpadZones::compute(&cfg, TRACKPAD_MIN_SCALE);
        assert!(z_min.voice_btn_compact);
        let vr_min = z_min.voice_btn.expect("compact voice pill");
        assert!(vr_min.0 >= 55.0);
        assert_eq!(
            z_min.hit_test(vr_min.0 + vr_min.2 * 0.5, vr_min.1 + vr_min.3 * 0.5),
            TrackpadHit::VoiceBtn
        );

        // 3. 关闭语音按键后：voice_btn 为 None，原坐标退回顶栏拖拽热区
        cfg.show_voice_button = false;
        let z_off = TrackpadZones::compute(&cfg, 1.0);
        assert!(z_off.voice_btn.is_none());
        assert_eq!(
            z_off.hit_test(vr.0 + vr.2 * 0.5, vr.1 + vr.3 * 0.5),
            TrackpadHit::HeaderDrag
        );

        // 4. 渲染常态与录音激活态（含紧凑态与浅色主题）零崩溃且产生有效像素
        let mut app_cfg = crate::config::AppConfig::default();
        let font = FontRenderer::load_system_cjk();
        for preset in ["obsidian", "daylight"] {
            app_cfg.theme.preset = preset.into();
            let pal = app_cfg.resolve_palette();
            for (zones, active) in [(&z_full, false), (&z_full, true), (&z_min, true), (&z_off, false)] {
                let mut px =
                    Pixmap::new((zones.width as u32) * 2, (zones.height as u32) * 2).unwrap();
                draw_trackpad(
                    &mut px,
                    2.0,
                    zones,
                    &cfg.shortcuts,
                    TrackpadShortcutFeedback::default(),
                    false,
                    false,
                    false,
                    active,
                    None,
                    false,
                    false,
                    false,
                    &pal,
                    &font,
                );
                // 快捷栏和主面板各有独立背景，录音边框也不能连通两块区域。
                let center = px.width() / 2;
                let gap_y = (zones.header_y as u32 - 1) * 2;
                let bar_y = zones.shortcut_row.3 as u32;
                let title_y = (zones.header_y * 2.0 + zones.header_h) as u32;
                assert!(px.pixel(center, bar_y).unwrap().alpha() > 0);
                assert!(px.pixel(center, title_y).unwrap().alpha() > 0);
                assert!((0..px.width()).all(|x| px.pixel(x, gap_y).unwrap().alpha() == 0));
            }
        }
    }

    #[test]
    fn unified_settings_layout_hits_all_controls() {
        let cfg = SmartContextConfig::default();
        let mut view = SettingsCenterViewState::default();
        let upd = UpdateStatus::default();
        let l = SettingsUiLayout::compute(1696, 1200, &cfg, &view);

        // 1. 左侧 5 大分组导航命中验证
        assert_eq!(
            l.hit_test(l.close_btn.0 + 5.0, l.close_btn.1 + 5.0, &view, false, &upd),
            SettingsHit::CloseBtn
        );
        assert_eq!(
            l.hit_test(
                l.nav_general_btn.0 + 10.0,
                l.nav_general_btn.1 + 10.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::SelectNav(SettingsNavTarget::General)
        );
        assert_eq!(
            l.hit_test(
                l.nav_context_btn.0 + 10.0,
                l.nav_context_btn.1 + 10.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::SelectNav(SettingsNavTarget::GlobalRing)
        );
        assert_eq!(
            l.hit_test(
                l.nav_input_btn.0 + 10.0,
                l.nav_input_btn.1 + 10.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::SelectNav(SettingsNavTarget::InputDeck)
        );
        assert_eq!(
            l.hit_test(
                l.nav_edge_btn.0 + 10.0,
                l.nav_edge_btn.1 + 10.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::SelectNav(SettingsNavTarget::EdgeGestures)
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

        // 2. 外观与浮球页控件命中验证
        assert_eq!(
            l.hit_test(
                l.theme_preset_btns[2].0 + 5.0,
                l.theme_preset_btns[2].1 + 5.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::SelectThemePreset(2)
        );
        assert_eq!(
            l.hit_test(
                l.alpha_in_btn.0 + 5.0,
                l.alpha_in_btn.1 + 5.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::PanelAlphaIn
        );
        assert_eq!(
            l.hit_test(
                l.ball_size_in_btn.0 + 5.0,
                l.ball_size_in_btn.1 + 5.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::BallSizeIn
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
            l.hit_test(
                l.autostart_on.0 + 5.0,
                l.autostart_on.1 + 5.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::AutostartOn
        );
        assert_eq!(
            l.hit_test(
                l.autostart_off.0 + 5.0,
                l.autostart_off.1 + 5.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::AutostartOff
        );
        assert_eq!(
            l.hit_test(l.restore_on.0 + 5.0, l.restore_on.1 + 5.0, &view, false, &upd),
            SettingsHit::RestoreOn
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
                l.hide_ball_btn.0 + 5.0,
                l.hide_ball_btn.1 + 5.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::ToggleHideBall
        );
        assert_eq!(
            l.hit_test(l.quit_btn.0 + 5.0, l.quit_btn.1 + 5.0, &view, false, &upd),
            SettingsHit::QuitApp
        );

        // 3. 圆环与情境页（含三种触发模式 + 折叠访达 7 细分场景 + 全局快捷圆环编辑）
        view.nav = SettingsNavTarget::BuiltinScene(0);
        let lc = SettingsUiLayout::compute(1696, 1200, &cfg, &view);
        assert_eq!(
            lc.hit_test(
                lc.smart_ctx_toggle.0 + 5.0,
                lc.smart_ctx_toggle.1 + 5.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::ToggleSmartContext
        );
        assert_eq!(
            lc.hit_test(
                lc.trigger_calm_btn.0 + 5.0,
                lc.trigger_calm_btn.1 + 5.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::TriggerCalm
        );
        assert_eq!(
            lc.hit_test(
                lc.trigger_pill_btn.0 + 5.0,
                lc.trigger_pill_btn.1 + 5.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::TriggerPill
        );
        assert_eq!(
            lc.hit_test(
                lc.trigger_auto_btn.0 + 5.0,
                lc.trigger_auto_btn.1 + 5.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::TriggerAuto
        );
        assert_eq!(
            lc.hit_test(
                lc.smart_ctx_pos_ball.0 + 5.0,
                lc.smart_ctx_pos_ball.1 + 5.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::SmartContextPosBall
        );
        assert_eq!(
            lc.hit_test(
                lc.smart_ctx_pos_cursor.0 + 5.0,
                lc.smart_ctx_pos_cursor.1 + 5.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::SmartContextPosCursor
        );
        assert_eq!(lc.nav_scene_rows.len(), 7);
        assert_eq!(
            lc.hit_test(
                lc.nav_scene_rows[2].1 .0 + 8.0,
                lc.nav_scene_rows[2].1 .1 + 6.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::SelectNav(SettingsNavTarget::BuiltinScene(2))
        );
        assert_eq!(
            lc.hit_test(
                lc.add_app_scene_btn.0 + 8.0,
                lc.add_app_scene_btn.1 + 6.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::AddAppScene
        );

        // 4. 输入与 Agent 页控件命中验证
        view.nav = SettingsNavTarget::InputDeck;
        let li = SettingsUiLayout::compute(1696, 1200, &cfg, &view);
        assert_eq!(
            li.hit_test(
                li.t9_lang_en_btn.0 + 5.0,
                li.t9_lang_en_btn.1 + 5.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::T9LangEn
        );
        assert_eq!(
            li.hit_test(
                li.voice_mode_hold_btn.0 + 5.0,
                li.voice_mode_hold_btn.1 + 5.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::VoiceModeHold
        );
        assert_eq!(
            li.hit_test(
                li.voice_mode_tap_btn.0 + 5.0,
                li.voice_mode_tap_btn.1 + 5.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::VoiceModeTap
        );
        assert_eq!(
            li.hit_test(
                li.voice_capture_btn.0 + 5.0,
                li.voice_capture_btn.1 + 5.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::VoiceToggleCapture
        );
        assert_eq!(
            li.hit_test(
                li.agent_config_btn.0 + 5.0,
                li.agent_config_btn.1 + 5.0,
                &view,
                false,
                &upd
            ),
            SettingsHit::OpenAgentConfig
        );
    }

    #[test]
    fn keyboard_agent_and_trackpad_headers_expose_co_display_toggles_and_settings() {
        let cfg = crate::config::AppConfig::default();
        let kb = crate::keyboard::KeyboardLayout::compute(1.0, 10, true)
            .with_nine_grid_switch(true, false)
            .with_agent_switch(true)
            .with_settings(true);
        assert!(kb.switch_agent_btn.is_some());
        assert!(kb.switch_nine_grid_btn.is_some());
        assert!(kb.switch_mouse_btn.is_some());
        assert!(kb.settings_btn.is_some());

        let ag = AgentPadLayout::compute_full(&cfg.agent, 1.0, 0, true, true, false, true);
        assert!(ag.switch_nine_grid_btn.is_some());
        assert!(ag.switch_keyboard_btn.is_some());
        assert!(ag.switch_mouse_btn.is_some());
        assert!(ag.settings_btn.is_some());

        let eng = crate::t9_engine::T9Engine::new();
        let ng = crate::nine_grid::NineGridLayout::compute(1.0, &eng, true, true, true, true);
        assert!(ng.switch_agent_btn.is_some());
        assert!(ng.switch_kb_btn.is_some());
        assert!(ng.switch_mouse_btn.is_some());
        assert!(ng.settings_btn.is_some());

        let tp = TrackpadZones::compute(&cfg.trackpad, 1.0);
        assert!(tp.switch_agent_btn.is_some());
        let (sx, sy, sw, sh) = tp.settings_btn;
        assert_eq!(tp.hit_test(sx + sw * 0.5, sy + sh * 0.5), TrackpadHit::SettingsBtn);
    }

    #[test]
    fn context_pill_bar_and_all_theme_presets_render_and_hit_test_cleanly() {
        use crate::config::AppConfig;
        use crate::context::RingSectorItem;

        let font = FontRenderer::load_system_cjk();
        let model = ContextRingModel {
            center_icon: '📋',
            tag: "文本".into(),
            tint: ContextThemeTint::Content,
            items: vec![
                RingSectorItem::new("📋 复制", "copy", CapsuleActionStyle::Primary),
                RingSectorItem::new("🔍 搜索", "ctx:web_search", CapsuleActionStyle::Normal),
                RingSectorItem::new("🌐 翻译", "ctx:translate", CapsuleActionStyle::Accent),
            ],
            anchor_click: Some((420.0, 260.0)),
        };

        // 验证 PopClip 轻量横向胶囊条避让文本选区且各按钮精准命中：(start_x, start_y, end_x, end_y)
        let sel_bounds = Some((360.0, 256.0, 480.0, 256.0));
        let pill = ContextPillBarLayout::compute(
            &model,
            1.0,
            1696,
            1200,
            (1580, 500, 68),
            sel_bounds,
            &font,
        );
        // 胶囊条应浮在选区上方，不遮挡选中文本行 (248..270)
        assert!(
            (pill.surf_y + pill.surf_h as i32) <= 248 || pill.surf_y >= 270,
            "pill bar overlapped text selection: surf_y={}, surf_h={}",
            pill.surf_y,
            pill.surf_h
        );
        for (i, &slot) in pill.pill_rects.iter().enumerate() {
            assert_eq!(
                pill.hit_test(slot.0 + slot.2 * 0.5, slot.1 + slot.3 * 0.5),
                RadialHit::Sector(i)
            );
        }
        assert_eq!(
            pill.hit_test(
                pill.close_rect.0 + pill.close_rect.2 * 0.5,
                pill.close_rect.1 + pill.close_rect.3 * 0.5
            ),
            RadialHit::Center
        );

        for &(preset_key, _) in &THEME_PRESETS {
            let mut cfg = AppConfig::default();
            cfg.theme.preset = preset_key.into();
            let palette = cfg.resolve_palette();
            if preset_key == "daylight" {
                assert!(palette.is_light);
            } else if preset_key != "auto" {
                assert!(!palette.is_light);
            }
            let mut px = Pixmap::new(pill.surf_w * 2, pill.surf_h * 2).unwrap();
            draw_context_pill_bar(
                &mut px,
                2.0,
                &pill,
                &model,
                Some(0),
                None,
                None,
                false,
                &palette,
                &font,
            );
            assert!(px.data().chunks_exact(4).any(|p| p[3] > 0));
        }

        // 验证「🔒 密码」安全护盾胶囊条自动扩展左侧标签区并渲染矢量锁图标
        let secure_model = ContextRingModel {
            center_icon: '🔒',
            tag: "密码".into(),
            tint: ContextThemeTint::UndoShield,
            items: vec![
                RingSectorItem::new("📋 粘贴", "paste", CapsuleActionStyle::Primary),
                RingSectorItem::new("⌨ 87键", "ctx:toggle_keyboard", CapsuleActionStyle::Normal),
            ],
            anchor_click: Some((420.0, 260.0)),
        };
        let secure_pill = ContextPillBarLayout::compute(
            &secure_model,
            1.0,
            1696,
            1200,
            (1580, 500, 68),
            None,
            &font,
        );
        assert!(
            secure_pill.tag_rect.2 > pill.tag_rect.2,
            "password pill tag_rect should widen to display '🔒 密码'"
        );
        let palette = AppConfig::default().resolve_palette();
        let mut lock_px = Pixmap::new(48, 48).unwrap();
        font.draw_centered_text(
            &mut lock_px.as_mut(),
            "🔒",
            24.0,
            24.0,
            22.0,
            RgbaColor::new(251, 191, 36, 255),
        );
        assert!(
            lock_px.data().chunks_exact(4).any(|p| p[3] > 0),
            "vector padlock icon '🔒' must render visible pixels"
        );
        let mut sec_px = Pixmap::new(secure_pill.surf_w * 2, secure_pill.surf_h * 2).unwrap();
        draw_context_pill_bar(
            &mut sec_px,
            2.0,
            &secure_pill,
            &secure_model,
            None,
            None,
            None,
            false,
            &palette,
            &font,
        );
        assert!(sec_px.data().chunks_exact(4).any(|p| p[3] > 0));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn keyboard_only_draws_system_icons_for_the_twelve_mac_actions() {
        let color = crate::config::AppConfig::default().resolve_palette().fg;
        let mut mods = ModifierBank::default();
        for standard in [false, true] {
            mods.standard_function_keys = standard;
            for (i, &spec) in KEYS_87[..16].iter().enumerate() {
                let mut px = Pixmap::new(32, 32).unwrap();
                let code = mods.resolved_key(spec).keycode;
                let drawn = mac_function_keys::draw(&mut px, code, 16.0, 16.0, 22.0, color);
                assert_eq!(drawn, !standard && (1..=12).contains(&i), "{}", spec.primary);
                assert_eq!(drawn, px.data().chunks_exact(4).any(|p| p[3] > 0));
            }
        }
    }

    #[test]
    fn draw_keyboard_renders_all_87_keys_and_shortcuts_without_panic() {
        use crate::config::AppConfig;
        use crate::input::ModKey;

        let cfg = AppConfig::default();
        let palette = cfg.resolve_palette();
        let font = FontRenderer::load_system_cjk();
        let layout = KeyboardLayout::compute(1.0, cfg.keyboard.shortcuts.len(), true);
        let mut pixmap = Pixmap::new(layout.width * 2, layout.height * 2).unwrap();
        let mut pressed = [false; 87];
        for code in [crate::input::KEY_ESC, crate::input::KEY_F, KEY_SPACE] {
            pressed[KEYS_87.iter().position(|k| k.keycode == code).unwrap()] = true;
        }
        let mut mods = ModifierBank::default();
        mods.on_mod_press(ModKey::LeftCtrl);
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
            '🎤', '⚙', '⌘', '确', '复', '🪟', '📄', '📁', '📦', '🗑', '👁', '✎', '☑', '☐', '↶', '↩',
            '⏏', '◧', '◨', '⬒', '⬓', '⛶', '❐', '⊡', '🔍', '⌨', '✂', '🧹', '↗', '⋯', '‹', '›', '🗂',
            '🖍', '💧', '🔴', '↻', '🎛',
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
            RadialTextDirection::Horizontal,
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
    fn edge_gestures_settings_and_home_bar_render_and_hit_test() {
        use crate::config::AppConfig;

        // 兼容旧版残留了 side_enabled / side_mode 的 config.toml，反序列化不应报错
        let legacy_cfg: AppConfig = toml::from_str(
            r#"
            [edge_gesture]
            enabled = true
            bottom_enabled = true
            side_enabled = true
            side_mode = "back_forward"
            swipe_up_action = "mission_control"
            "#,
        )
        .expect("legacy edge_gesture fields should deserialize cleanly");
        assert!(legacy_cfg.edge_gesture.enabled);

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

        let scope_ext_cx = layout.edge_scope_ext_btn.0 + layout.edge_scope_ext_btn.2 * 0.5;
        let scope_ext_cy = layout.edge_scope_ext_btn.1 + layout.edge_scope_ext_btn.3 * 0.5;
        assert_eq!(
            layout.hit_test(scope_ext_cx, scope_ext_cy, &view, false, &upd),
            SettingsHit::EdgeScopeExternal
        );

        assert!(
            layout.tp_natural_btn.0 + layout.tp_natural_btn.2 < layout.tp_voice_btn.0,
            "natural scroll chip must not overlap voice toggle chip"
        );
        let tp_voice_cx = layout.tp_voice_btn.0 + layout.tp_voice_btn.2 * 0.5;
        let tp_voice_cy = layout.tp_voice_btn.1 + layout.tp_voice_btn.3 * 0.5;
        assert_eq!(
            layout.hit_test(tp_voice_cx, tp_voice_cy, &view, false, &upd),
            SettingsHit::ToggleTrackpadVoiceBtn
        );
        let (x, y, w, h) = layout.tp_shortcuts_btn;
        assert!(layout.tp_voice_btn.0 + layout.tp_voice_btn.2 < x);
        assert_eq!(
            layout.hit_test(x + w * 0.5, y + h * 0.5, &view, false, &upd),
            SettingsHit::SelectNav(SettingsNavTarget::TrackpadShortcuts)
        );
        assert!(
            layout.tp_locator_full_btn.0 + layout.tp_locator_full_btn.2
                < layout.tp_locator_beacon_btn.0
                && layout.tp_locator_beacon_btn.0 + layout.tp_locator_beacon_btn.2
                    < layout.tp_locator_off_btn.0,
            "cursor locator mode chips must not overlap"
        );
        assert_eq!(
            layout.hit_test(
                layout.tp_locator_full_btn.0 + layout.tp_locator_full_btn.2 * 0.5,
                layout.tp_locator_full_btn.1 + layout.tp_locator_full_btn.3 * 0.5,
                &view,
                false,
                &upd
            ),
            SettingsHit::TrackpadLocatorBeaconAndHalo
        );
        assert_eq!(
            layout.hit_test(
                layout.tp_locator_beacon_btn.0 + layout.tp_locator_beacon_btn.2 * 0.5,
                layout.tp_locator_beacon_btn.1 + layout.tp_locator_beacon_btn.3 * 0.5,
                &view,
                false,
                &upd
            ),
            SettingsHit::TrackpadLocatorBeaconOnly
        );
        assert_eq!(
            layout.hit_test(
                layout.tp_locator_off_btn.0 + layout.tp_locator_off_btn.2 * 0.5,
                layout.tp_locator_off_btn.1 + layout.tp_locator_off_btn.3 * 0.5,
                &view,
                false,
                &upd
            ),
            SettingsHit::TrackpadLocatorOff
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

        // 2. 底部直连交互握垫与视觉小白条渲染
        let mut grab_px = Pixmap::new(HOME_BAR_GRAB_W * 2, HOME_BAR_GRAB_H * 2).unwrap();
        for percent in [0, 40, MAX_TRANSPARENCY_PERCENT] {
            draw_home_bar_grab_pill(&mut grab_px, 2.0, true, false, false, 0.68, percent);
            let y = grab_px.height() / 2;
            let pad = grab_px.pixel(grab_px.width() / 2 - 200, y).unwrap().alpha();
            let pill = grab_px.pixel(grab_px.width() / 2, y).unwrap().alpha();
            let opacity = f32::from(100 - percent) / 100.0;
            assert_eq!((f32::from(pad) * opacity).round(), 15.0);
            assert!(pill > pad);
        }
    }

    #[test]
    fn radial_text_direction_angles_settings_hits_and_vector_rendering() {
        use crate::config::AppConfig;
        use crate::context::RingSectorItem;

        // 1. 全象限角度防倒置校验：任何角度下旋转角均在 [-90°, +90°] 内，左半圈/下半圈自动翻转 180°
        for step in 0..36 {
            let angle_rad = -PI + (step as f32 / 36.0) * TAU;
            assert_eq!(
                sector_text_rotation_deg(angle_rad, RadialTextDirection::Horizontal),
                0.0
            );
            for dir in [RadialTextDirection::Radial, RadialTextDirection::Tangent] {
                let deg = sector_text_rotation_deg(angle_rad, dir);
                assert!(
                    (-90.001..=90.001).contains(&deg),
                    "sector text inverted at angle_rad={} dir={:?} -> deg={}",
                    angle_rad,
                    dir,
                    deg
                );
            }
        }
        // 典型方位抽检：3点钟(0°)、12点钟(-90°)、9点钟(180°)、6点钟(+90°)、左上(-135°)、右下(+45°)
        assert!((sector_text_rotation_deg(0.0, RadialTextDirection::Radial) - 0.0).abs() < 0.01);
        assert!((sector_text_rotation_deg(PI, RadialTextDirection::Radial) - 0.0).abs() < 0.01);
        assert!(
            (sector_text_rotation_deg(-0.75 * PI, RadialTextDirection::Radial) - 45.0).abs() < 0.01
        );
        assert!(
            (sector_text_rotation_deg(-FRAC_PI_2, RadialTextDirection::Tangent) - 0.0).abs() < 0.01
        );
        assert!(
            (sector_text_rotation_deg(FRAC_PI_2, RadialTextDirection::Tangent) - 0.0).abs() < 0.01
        );
        assert!(
            (sector_text_rotation_deg(0.25 * PI, RadialTextDirection::Tangent) - (-45.0)).abs()
                < 0.01
        );

        // 2. 设置中心「◎ 圆环与情境」顶栏三档按钮无重叠且精准命中（覆盖最小紧凑窗与全尺寸窗）
        let cfg = AppConfig::default();
        let upd = UpdateStatus::default();
        for (w, h) in [(464, 352), (800, 600), (1696, 1200)] {
            let view = SettingsCenterViewState {
                nav: SettingsNavTarget::GlobalRing,
                radial_text_direction: RadialTextDirection::Radial,
                ..SettingsCenterViewState::default()
            };
            let l = SettingsUiLayout::compute(w, h, &cfg.smart_context, &view);
            assert!(l.radial_text_horiz_btn.0 > l.ctx_top_card_rect.0 + 36.0);
            assert!(l.radial_text_horiz_btn.0 + l.radial_text_horiz_btn.2 < l.radial_text_radial_btn.0);
            assert!(l.radial_text_radial_btn.0 + l.radial_text_radial_btn.2 < l.radial_text_tangent_btn.0);
            assert!(l.radial_text_tangent_btn.0 + l.radial_text_tangent_btn.2 < l.smart_ctx_pos_ball.0);

            for (rect, expected) in [
                (l.radial_text_horiz_btn, SettingsHit::RadialTextHorizontal),
                (l.radial_text_radial_btn, SettingsHit::RadialTextRadial),
                (l.radial_text_tangent_btn, SettingsHit::RadialTextTangent),
            ] {
                assert_eq!(
                    l.hit_test(
                        rect.0 + rect.2 * 0.5,
                        rect.1 + rect.3 * 0.5,
                        &view,
                        true,
                        &upd
                    ),
                    expected
                );
            }
        }

        // 3. 三档方向在智能情境圆环与全局快捷圆环上纯矢量渲染成功且旋转结果与水平态存在显著像素差异
        let palette = cfg.resolve_palette();
        let font = FontRenderer::load_system_cjk();
        let model = ContextRingModel {
            center_icon: '📄',
            tag: "文件".into(),
            tint: ContextThemeTint::Content,
            items: vec![
                RingSectorItem::new("👁 预览", "key:SPACE", CapsuleActionStyle::Primary),
                RingSectorItem::new("📋 复制", "copy", CapsuleActionStyle::Normal),
                RingSectorItem::new("✎ 改名", "key:ENTER", CapsuleActionStyle::Normal),
                RingSectorItem::new("🗑 删除", "ctx:finder_delete", CapsuleActionStyle::Danger),
                RingSectorItem::new("🪟 窗口", "ctx:flip_window", CapsuleActionStyle::Subtle),
                RingSectorItem::new("⚙ 设置", "settings", CapsuleActionStyle::Normal),
            ],
            anchor_click: None,
        };
        let ctx_layout =
            ContextRingLayout::compute(&model, 1.0, 1696, 1200, (800, 560, 54), "ball");
        let rad_layout =
            RadialLayout::compute(827.0, 587.0, 1696, 1200, 36.0, 136.0, cfg.radial.items.len());

        let render_pair = |dir: RadialTextDirection| -> (Vec<u8>, Vec<u8>) {
            let mut cpx =
                Pixmap::new(ctx_layout.radial.surf_w * 2, ctx_layout.radial.surf_h * 2).unwrap();
            draw_context_ring(
                &mut cpx,
                2.0,
                &ctx_layout,
                &model,
                Some(1),
                None,
                None,
                false,
                dir,
                &palette,
                &font,
            );
            let mut rpx = Pixmap::new(rad_layout.surf_w * 2, rad_layout.surf_h * 2).unwrap();
            draw_radial_menu(
                &mut rpx,
                2.0,
                &rad_layout,
                &cfg.radial.items,
                Some(0),
                Some(2),
                true,
                dir,
                &palette,
                &font,
            );
            (cpx.take(), rpx.take())
        };

        let (ctx_h, rad_h) = render_pair(RadialTextDirection::Horizontal);
        let (ctx_r, rad_r) = render_pair(RadialTextDirection::Radial);
        let (ctx_t, rad_t) = render_pair(RadialTextDirection::Tangent);
        assert_ne!(ctx_h, ctx_r);
        assert_ne!(ctx_h, ctx_t);
        assert_ne!(ctx_r, ctx_t);
        assert_ne!(rad_h, rad_r);
        assert_ne!(rad_h, rad_t);
        assert_ne!(rad_r, rad_t);
    }

    #[test]
    fn cursor_beacon_placement_and_shrinking_ring_visual_contract() {
        let cfg = crate::config::AppConfig::default();
        let palette = cfg.resolve_palette();

        // Linux Wayland 边角夹紧：窗口 margin 不得为负，但局部圆心保持在真实边角光标处
        let (wx_tl, wy_tl, lcx_tl, lcy_tl) =
            cursor_beacon_window_placement(10.0, 8.0, 1696, 1200, true);
        assert_eq!((wx_tl, wy_tl), (0, 0));
        assert!((lcx_tl - 10.0).abs() < 0.01);
        assert!((lcy_tl - 8.0).abs() < 0.01);

        // macOS 多屏负坐标悬挑：允许负窗口坐标，圆心始终处于浮窗正中
        let (wx_mac, wy_mac, lcx_mac, lcy_mac) =
            cursor_beacon_window_placement(-240.0, 10.0, 1696, 1200, false);
        assert_eq!(wx_mac, -240 - (CURSOR_BEACON_WIN_SIZE as i32 / 2));
        assert_eq!(wy_mac, 10 - (CURSOR_BEACON_WIN_SIZE as i32 / 2));
        assert!((lcx_mac - 68.0).abs() < 0.01);
        assert!((lcy_mac - 68.0).abs() < 0.01);

        let max_opaque_radius = |px: &Pixmap| -> f32 {
            let cx = CURSOR_BEACON_WIN_SIZE as f32;
            let cy = CURSOR_BEACON_WIN_SIZE as f32;
            let mut max_r = 0.0f32;
            for y in 0..px.height() {
                for x in 0..px.width() {
                    let idx = ((y * px.width() + x) * 4 + 3) as usize;
                    if px.data()[idx] > 16 {
                        let dx = (x as f32 + 0.5) - cx;
                        let dy = (y as f32 + 0.5) - cy;
                        max_r = max_r.max((dx * dx + dy * dy).sqrt() * 0.5);
                    }
                }
            }
            max_r
        };

        let mut px =
            Pixmap::new(CURSOR_BEACON_WIN_SIZE * 2, CURSOR_BEACON_WIN_SIZE * 2).unwrap();

        // 1) 隐藏态全透明
        draw_cursor_beacon(&mut px, 2.0, &CursorBeaconVisual::default(), &palette);
        assert!(px.data().chunks_exact(4).all(|p| p[3] == 0));

        // 2) 向心聚拢帧：初期外圈大、中期向心坍缩、待机停泊小环紧凑克制
        draw_cursor_beacon(
            &mut px,
            2.0,
            &CursorBeaconVisual {
                beacon_progress: Some(0.05),
                show_halo: false,
                ..CursorBeaconVisual::default()
            },
            &palette,
        );
        let r_start = max_opaque_radius(&px);

        draw_cursor_beacon(
            &mut px,
            2.0,
            &CursorBeaconVisual {
                beacon_progress: Some(0.55),
                show_halo: false,
                ..CursorBeaconVisual::default()
            },
            &palette,
        );
        let r_mid = max_opaque_radius(&px);

        draw_cursor_beacon(
            &mut px,
            2.0,
            &CursorBeaconVisual {
                beacon_progress: None,
                show_halo: true,
                halo_dimmed: false,
                ..CursorBeaconVisual::default()
            },
            &palette,
        );
        let r_halo = max_opaque_radius(&px);

        assert!(
            r_start > 50.0 && r_start > r_mid && r_mid > r_halo && r_halo < 15.0,
            "expected shrinking radius progression start({r_start:.1}) > mid({r_mid:.1}) > halo({r_halo:.1})"
        );
    }
}
