use crate::config::{AgentCardConfig, AgentConfig, AgentProfileConfig, AgentZoneConfig};

pub const AGENT_MIN_SCALE: f32 = 0.60;
pub const AGENT_MAX_SCALE: f32 = 1.85;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentCardStyle {
    Normal,
    Accent,
    Primary,
    Success,
    Danger,
    Warning,
}

impl AgentCardStyle {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "accent" => Self::Accent,
            "primary" => Self::Primary,
            "success" | "green" | "accept" => Self::Success,
            "danger" | "red" | "stop" | "reject" => Self::Danger,
            "warning" | "orange" | "yolo" => Self::Warning,
            _ => Self::Normal,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollStripMode {
    Wheel,
    UpDown,
    Page,
}

impl ScrollStripMode {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "up_down" | "updown" | "arrows" | "arrow" => Self::UpDown,
            "page" | "pgup_pgdn" | "pagedown" => Self::Page,
            _ => Self::Wheel,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AgentCardLayout {
    pub rect: (f64, f64, f64, f64),
    pub label: String,
    pub sub: String,
    pub action: String,
    pub style: AgentCardStyle,
    pub repeatable: bool,
}

#[derive(Debug, Clone)]
pub struct AgentZoneVisual {
    pub container_rect: (f64, f64, f64, f64),
    pub title: String,
    pub title_y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentHit {
    HeaderDrag,
    ProfileTab(usize),
    SwitchKeyboardBtn,
    SwitchNineGridBtn,
    SwitchMouseBtn,
    VoiceBtn,
    ConfigBtn,
    SettingsBtn,
    ZoomOutBtn,
    ZoomResetBtn,
    ZoomInBtn,
    CloseBtn,
    ResizeHandle,
    ScrollStrip,
    Card(usize),
    Background,
}

#[derive(Debug, Clone)]
pub struct AgentPadLayout {
    pub scale: f32,
    pub width: u32,
    pub height: u32,
    pub header_h: f64,
    pub profile_tabs: Vec<(String, (f64, f64, f64, f64))>,
    pub active_profile_idx: usize,
    pub switch_keyboard_btn: Option<(f64, f64, f64, f64)>,
    pub switch_nine_grid_btn: Option<(f64, f64, f64, f64)>,
    pub nine_grid_active: bool,
    pub switch_mouse_btn: Option<(f64, f64, f64, f64)>,
    pub voice_btn: Option<(f64, f64, f64, f64)>,
    pub config_btn: Option<(f64, f64, f64, f64)>,
    pub settings_btn: Option<(f64, f64, f64, f64)>,
    pub zoom_out_btn: (f64, f64, f64, f64),
    pub zoom_reset_btn: (f64, f64, f64, f64),
    pub zoom_in_btn: (f64, f64, f64, f64),
    pub close_btn: (f64, f64, f64, f64),
    pub resize_handle: (f64, f64, f64, f64),
    pub scroll_rect: Option<(f64, f64, f64, f64)>,
    pub scroll_label: String,
    pub scroll_mode: ScrollStripMode,
    pub zone_visuals: Vec<AgentZoneVisual>,
    pub cards: Vec<AgentCardLayout>,
}

struct PackedRow {
    /// (item_index, col_start, col_span)
    cells: Vec<(usize, u32, u32)>,
    weight: f64,
}

fn pack_zone_rows(zone: &AgentZoneConfig) -> (u32, Vec<PackedRow>) {
    let cols = zone.cols.clamp(1, 8);
    let mut rows: Vec<PackedRow> = Vec::new();
    let mut cur_cells: Vec<(usize, u32, u32)> = Vec::new();
    let mut used_cols = 0u32;
    let mut max_w = 1.0f64;

    for (idx, item) in zone.items.iter().enumerate() {
        let sp = item.span.clamp(1, cols);
        if !cur_cells.is_empty() && used_cols + sp > cols {
            rows.push(PackedRow {
                cells: std::mem::take(&mut cur_cells),
                weight: max_w,
            });
            used_cols = 0;
            max_w = 1.0;
        }
        cur_cells.push((idx, used_cols, sp));
        used_cols += sp;
        let rw = (item.row_weight as f64).clamp(0.55, 3.5);
        if cur_cells.len() == 1 || rw > max_w {
            max_w = if cur_cells.len() == 1 { rw } else { max_w.max(rw) };
        }
    }
    if !cur_cells.is_empty() {
        rows.push(PackedRow {
            cells: cur_cells,
            weight: max_w,
        });
    }
    (cols, rows)
}

/// 返回分区内按自动换行规则划分的每一行所包含的卡片索引（用于整行删除等行级操作）
pub fn zone_row_groups(zone: &AgentZoneConfig) -> Vec<Vec<usize>> {
    let (_, rows) = pack_zone_rows(zone);
    rows.into_iter()
        .map(|r| r.cells.into_iter().map(|(idx, _, _)| idx).collect())
        .collect()
}

impl AgentPadLayout {
    #[allow(dead_code)]
    pub fn compute(
        cfg: &AgentConfig,
        scale: f32,
        profile_idx: usize,
        show_kb_switch: bool,
        show_mouse_switch: bool,
    ) -> Self {
        Self::compute_full(
            cfg,
            scale,
            profile_idx,
            show_kb_switch,
            false,
            false,
            show_mouse_switch,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn compute_full(
        cfg: &AgentConfig,
        scale: f32,
        profile_idx: usize,
        show_kb_switch: bool,
        show_nine_grid_switch: bool,
        nine_grid_active: bool,
        show_mouse_switch: bool,
    ) -> Self {
        let sc = scale.clamp(AGENT_MIN_SCALE, AGENT_MAX_SCALE);
        let s = sc as f64;
        let hs = s.clamp(0.82, 1.28);

        let base_w = (cfg.width.max(300) as f64) * s;
        let base_h = (cfg.height.max(200) as f64) * s;
        let total_w_f = base_w.round();
        let total_h_f = base_h.round();

        let pad_x = (10.0 * s).round().max(6.0);
        let header_h = (34.0 * hs).round();
        let hb_y = 3.0;
        let hb_h = header_h - 6.0;
        let hb_gap = (3.5 * hs).round().max(2.5);

        // 1. 顶栏右侧控制按钮（从右向左排布）
        let close_w = (32.0 * hs).round();
        let close_x = total_w_f - pad_x - close_w;
        let close_btn = (close_x, hb_y, close_w, hb_h);

        let zin_w = (27.0 * hs).round();
        let zin_x = close_x - hb_gap - zin_w;
        let zoom_in_btn = (zin_x, hb_y, zin_w, hb_h);

        let zrst_w = (45.0 * hs).round();
        let zrst_x = zin_x - hb_gap - zrst_w;
        let zoom_reset_btn = (zrst_x, hb_y, zrst_w, hb_h);

        let zout_w = (27.0 * hs).round();
        let zout_x = zrst_x - hb_gap - zout_w;
        let zoom_out_btn = (zout_x, hb_y, zout_w, hb_h);

        let mut cursor_right_x = zout_x;
        let switch_mouse_btn = if show_mouse_switch {
            let mw = (42.0 * hs).round();
            cursor_right_x -= hb_gap * 1.4 + mw;
            Some((cursor_right_x, hb_y, mw, hb_h))
        } else {
            None
        };
        let switch_keyboard_btn = if show_kb_switch {
            let kw = (44.0 * hs).round();
            cursor_right_x -= hb_gap + kw;
            Some((cursor_right_x, hb_y, kw, hb_h))
        } else {
            None
        };
        let switch_nine_grid_btn = if show_nine_grid_switch
            && cursor_right_x - hb_gap - (48.0 * hs).round() > 86.0 * hs
        {
            let tw = (48.0 * hs).round();
            cursor_right_x -= hb_gap + tw;
            Some((cursor_right_x, hb_y, tw, hb_h))
        } else {
            None
        };

        // 1b. 顶栏「配置」与「语音输入」按钮（极小缩放时为预设标签让出空间）
        let extra_btns_enabled = sc >= 0.80;
        let config_btn = if extra_btns_enabled
            && cursor_right_x - hb_gap - (42.0 * hs).round() > 92.0 * hs
        {
            let cw = (42.0 * hs).round();
            cursor_right_x -= hb_gap + cw;
            Some((cursor_right_x, hb_y, cw, hb_h))
        } else {
            None
        };
        let voice_btn = if extra_btns_enabled
            && cursor_right_x - hb_gap - (56.0 * hs).round() > 92.0 * hs
        {
            let vw = (56.0 * hs).round();
            cursor_right_x -= hb_gap + vw;
            Some((cursor_right_x, hb_y, vw, hb_h))
        } else {
            None
        };
        let settings_btn = if cursor_right_x - hb_gap - (30.0 * hs).round() > 36.0 * hs {
            let sw = (30.0 * hs).round();
            cursor_right_x -= hb_gap + sw;
            Some((cursor_right_x, hb_y, sw, hb_h))
        } else {
            None
        };

        // 2. 顶栏预设切换标签页（当配置了 >= 2 套预设时显示）
        let fallback_profile = AgentProfileConfig::default();
        let profile_count = cfg.profiles.len();
        let safe_idx = if profile_count > 0 {
            profile_idx.min(profile_count - 1)
        } else {
            0
        };
        let active_profile = cfg.profiles.get(safe_idx).unwrap_or(&fallback_profile);

        let mut profile_tabs = Vec::new();
        if profile_count >= 2 {
            let tabs_left = (46.0 * hs).round();
            let tabs_avail = (cursor_right_x - 8.0 * hs - tabs_left).max(60.0);
            let tab_gap = (4.0 * hs).round().max(2.0);
            let max_single_tab = (72.0 * hs).round();
            let raw_tab_w =
                (tabs_avail - tab_gap * ((profile_count - 1) as f64)) / (profile_count as f64);
            let tab_w = raw_tab_w.clamp((18.0 * hs).max(16.0), max_single_tab);
            for (p_i, p) in cfg.profiles.iter().enumerate() {
                let tx = tabs_left + (p_i as f64) * (tab_w + tab_gap);
                if tx + tab_w <= cursor_right_x - 4.0 {
                    profile_tabs.push((p.name.clone(), (tx, hb_y, tab_w, hb_h)));
                }
            }
        }

        // 3. 主体可用区（扣除顶栏与底部专属无级缩放抓手边裙）
        let footer_skirt = (15.0 * hs).round().max(13.0);
        let body_y = header_h + (4.0 * s).round().max(2.0);
        let body_bottom = (total_h_f - footer_skirt).max(body_y + 80.0);
        let body_h = body_bottom - body_y;

        let grip_w = (30.0 * hs).round().max(24.0);
        let resize_handle = (
            total_w_f - grip_w,
            body_bottom + 1.0,
            grip_w,
            (total_h_f - (body_bottom + 1.0)).max(12.0),
        );

        let section_gap = (8.0 * s).clamp(5.0, 14.0);
        let mut content_x = pad_x;
        let mut content_w = (total_w_f - pad_x * 2.0).max(120.0);

        // 4. 右侧可开关独立滚轮/拨轮条
        let scroll_rect = if cfg.scroll_strip.enabled {
            let sw = (cfg.scroll_strip.width.clamp(26.0, 72.0) * s).round();
            let sx = pad_x + content_w - sw;
            content_w = (content_w - sw - section_gap).max(100.0);
            Some((sx, body_y, sw, body_h))
        } else {
            None
        };

        let mut zone_visuals = Vec::new();
        let mut cards = Vec::new();

        let has_left = !active_profile.left_zone.items.is_empty();
        let active_right_zones: Vec<&AgentZoneConfig> = active_profile
            .zones
            .iter()
            .filter(|z| !z.items.is_empty())
            .collect();
        let has_right = !active_right_zones.is_empty();

        // 5. 左侧控制区与主工作区分栏（任一区域为空时另一区域自动 100% 铺满）
        if has_left && has_right {
            let ratio = (cfg.left_zone_ratio as f64).clamp(0.18, 0.65);
            let left_w = ((content_w - section_gap) * ratio).round().max(80.0);
            let right_w = (content_w - section_gap - left_w).max(80.0);

            Self::layout_single_zone(
                &active_profile.left_zone,
                (content_x, body_y, left_w, body_h),
                s,
                &mut zone_visuals,
                &mut cards,
            );
            content_x += left_w + section_gap;
            content_w = right_w;
        } else if has_left {
            Self::layout_single_zone(
                &active_profile.left_zone,
                (content_x, body_y, content_w, body_h),
                s,
                &mut zone_visuals,
                &mut cards,
            );
        }

        // 6. 主工作区任意数量自定义分区纵向自适应排布
        if has_right {
            let z_count = active_right_zones.len();
            let z_gap = (7.0 * s).clamp(4.0, 12.0);
            let avail_zones_h = (body_h - z_gap * ((z_count - 1) as f64)).max(60.0);

            // 按每个分区的 (标题占用 + 实际行数 × 分区权重) 智能分配高度
            let mut zone_demands = Vec::with_capacity(z_count);
            let mut total_demand = 0.0f64;
            for z in &active_right_zones {
                let (_, rows) = pack_zone_rows(z);
                let rows_weight_sum: f64 = rows.iter().map(|r| r.weight).sum::<f64>().max(0.8);
                let zw = (z.weight as f64).clamp(0.45, 3.0);
                let title_demand = if z.title.trim().is_empty() { 0.0 } else { 0.36 };
                let demand = rows_weight_sum * zw + title_demand;
                zone_demands.push(demand);
                total_demand += demand;
            }

            let mut cur_zy = body_y;
            for (z_i, z) in active_right_zones.iter().enumerate() {
                let zh = if z_i + 1 == z_count {
                    (body_y + body_h - cur_zy).max(24.0)
                } else {
                    (avail_zones_h * (zone_demands[z_i] / total_demand.max(0.1)))
                        .round()
                        .max(24.0)
                };
                Self::layout_single_zone(
                    z,
                    (content_x, cur_zy, content_w, zh),
                    s,
                    &mut zone_visuals,
                    &mut cards,
                );
                cur_zy += zh + z_gap;
            }
        }

        let is_tap_mode = cfg.voice_mode.eq_ignore_ascii_case("tap");
        let short_key = crate::action::format_voice_key_short(&cfg.voice_key);
        for c in &mut cards {
            if matches!(c.action.trim(), "voice" | "voice_input") {
                if is_tap_mode && c.label == "🎤 按住说话" {
                    c.label = "🎤 点击说话".to_string();
                }
                if c.sub == "松开即上屏" || c.sub == "voice" {
                    c.sub = if is_tap_mode {
                        format!("再点结束 · {}", short_key)
                    } else {
                        format!("松开上屏 · {}", short_key)
                    };
                }
            }
        }

        Self {
            scale: sc,
            width: (total_w_f as u32).max(280),
            height: (total_h_f as u32).max(180),
            header_h,
            profile_tabs,
            active_profile_idx: safe_idx,
            switch_keyboard_btn,
            switch_nine_grid_btn,
            nine_grid_active,
            switch_mouse_btn,
            voice_btn,
            config_btn,
            settings_btn,
            zoom_out_btn,
            zoom_reset_btn,
            zoom_in_btn,
            close_btn,
            resize_handle,
            scroll_rect,
            scroll_label: cfg.scroll_strip.label.clone(),
            scroll_mode: ScrollStripMode::parse(&cfg.scroll_strip.mode),
            zone_visuals,
            cards,
        }
    }

    fn layout_single_zone(
        zone: &AgentZoneConfig,
        bounds: (f64, f64, f64, f64),
        s: f64,
        zone_visuals: &mut Vec<AgentZoneVisual>,
        cards: &mut Vec<AgentCardLayout>,
    ) {
        let (zx, zy, zw, zh) = bounds;
        let pad_in = (5.0 * s).clamp(3.0, 8.0);
        let has_title = !zone.title.trim().is_empty();
        let title_h = if has_title {
            (15.0 * s.clamp(0.80, 1.25)).round()
        } else {
            0.0
        };

        zone_visuals.push(AgentZoneVisual {
            container_rect: bounds,
            title: zone.title.trim().to_string(),
            title_y: zy + pad_in * 0.5 + title_h * 0.5,
        });

        let (cols, rows) = pack_zone_rows(zone);
        if rows.is_empty() {
            return;
        }

        let inner_x = zx + pad_in;
        let inner_w = (zw - pad_in * 2.0).max(20.0);
        let inner_y = zy + pad_in + title_h;
        let inner_h = (zh - pad_in * 2.0 - title_h).max(18.0);

        let gap_x = (5.0 * s).clamp(2.5, 8.0);
        let gap_y = (5.0 * s).clamp(2.5, 8.0);
        let col_unit_w =
            (inner_w - gap_x * ((cols.saturating_sub(1)) as f64)) / (cols as f64);

        let total_row_weight: f64 = rows.iter().map(|r| r.weight).sum::<f64>().max(0.1);
        let avail_rows_h =
            (inner_h - gap_y * ((rows.len().saturating_sub(1)) as f64)).max(12.0);

        let mut cur_ry = inner_y;
        for (r_i, row) in rows.iter().enumerate() {
            let rh = if r_i + 1 == rows.len() {
                (inner_y + inner_h - cur_ry).max(12.0)
            } else {
                (avail_rows_h * (row.weight / total_row_weight))
                    .round()
                    .max(12.0)
            };

            for &(item_idx, col_start, col_span) in &row.cells {
                let item: &AgentCardConfig = &zone.items[item_idx];
                let cx = inner_x + (col_start as f64) * (col_unit_w + gap_x);
                let cw = (col_span as f64) * col_unit_w + ((col_span - 1) as f64) * gap_x;
                cards.push(AgentCardLayout {
                    rect: (cx, cur_ry, cw.max(12.0), rh),
                    label: item.label.clone(),
                    sub: item.sub.clone(),
                    action: item.action.clone(),
                    style: AgentCardStyle::parse(&item.style),
                    repeatable: item.repeatable,
                });
            }
            cur_ry += rh + gap_y;
        }
    }

    pub fn clamp_scale_for_screen(
        cfg: &AgentConfig,
        desired_scale: f32,
        screen_w: u32,
        screen_h: u32,
    ) -> f32 {
        let mut s = desired_scale.clamp(AGENT_MIN_SCALE, AGENT_MAX_SCALE);
        let avail_w = screen_w.saturating_sub(12).max(300) as f32;
        let avail_h = screen_h.saturating_sub(12).max(200) as f32;
        let bw = cfg.width.max(300) as f32;
        let bh = cfg.height.max(200) as f32;
        if bw * s > avail_w {
            s = (avail_w / bw).max(AGENT_MIN_SCALE);
        }
        if bh * s > avail_h {
            s = s.min((avail_h / bh).max(AGENT_MIN_SCALE));
        }
        s.clamp(AGENT_MIN_SCALE, AGENT_MAX_SCALE)
    }

    pub fn scale_from_target_width(
        cfg: &AgentConfig,
        target_w: f64,
        screen_w: u32,
        screen_h: u32,
    ) -> f32 {
        let bw = cfg.width.max(300) as f64;
        let raw = (target_w / bw) as f32;
        Self::clamp_scale_for_screen(cfg, raw, screen_w, screen_h)
    }

    pub fn hit_test(&self, lx: f64, ly: f64) -> AgentHit {
        if point_in_rect(lx, ly, self.close_btn) {
            return AgentHit::CloseBtn;
        }
        if point_in_rect(lx, ly, self.zoom_in_btn) {
            return AgentHit::ZoomInBtn;
        }
        if point_in_rect(lx, ly, self.zoom_reset_btn) {
            return AgentHit::ZoomResetBtn;
        }
        if point_in_rect(lx, ly, self.zoom_out_btn) {
            return AgentHit::ZoomOutBtn;
        }
        if let Some(r) = self.switch_mouse_btn {
            if point_in_rect(lx, ly, r) {
                return AgentHit::SwitchMouseBtn;
            }
        }
        if let Some(r) = self.switch_keyboard_btn {
            if point_in_rect(lx, ly, r) {
                return AgentHit::SwitchKeyboardBtn;
            }
        }
        if let Some(r) = self.switch_nine_grid_btn {
            if point_in_rect(lx, ly, r) {
                return AgentHit::SwitchNineGridBtn;
            }
        }
        if let Some(r) = self.config_btn {
            if point_in_rect(lx, ly, r) {
                return AgentHit::ConfigBtn;
            }
        }
        if let Some(r) = self.voice_btn {
            if point_in_rect(lx, ly, r) {
                return AgentHit::VoiceBtn;
            }
        }
        if let Some(r) = self.settings_btn {
            if point_in_rect(lx, ly, r) {
                return AgentHit::SettingsBtn;
            }
        }
        for (idx, (_, r)) in self.profile_tabs.iter().enumerate() {
            if point_in_rect(lx, ly, *r) {
                return AgentHit::ProfileTab(idx);
            }
        }
        if ly <= self.header_h {
            return AgentHit::HeaderDrag;
        }

        if let Some(sr) = self.scroll_rect {
            if point_in_rect(lx, ly, sr) {
                return AgentHit::ScrollStrip;
            }
        }

        for (idx, card) in self.cards.iter().enumerate() {
            if point_in_rect(lx, ly, card.rect) {
                return AgentHit::Card(idx);
            }
        }

        if point_in_rect_expanded(lx, ly, self.resize_handle, 4.0, 2.0)
            || (lx >= (self.width as f64 - 12.0) && ly >= (self.height as f64 - 26.0))
        {
            return AgentHit::ResizeHandle;
        }

        AgentHit::Background
    }
}

fn point_in_rect(x: f64, y: f64, r: (f64, f64, f64, f64)) -> bool {
    x >= r.0 && x <= r.0 + r.2 && y >= r.1 && y <= r.1 + r.3
}

fn point_in_rect_expanded(x: f64, y: f64, r: (f64, f64, f64, f64), ex: f64, ey: f64) -> bool {
    x >= r.0 - ex && x <= r.0 + r.2 + ex && y >= r.1 - ey && y <= r.1 + r.3 + ey
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_agent_profiles_layout_all_cards_and_tabs_without_overlap() {
        let cfg = AgentConfig::default();
        assert_eq!(cfg.profiles.len(), 3);

        for p_idx in 0..cfg.profiles.len() {
            for &scale in &[0.65f32, 1.0, 1.45] {
                let layout = AgentPadLayout::compute(&cfg, scale, p_idx, true, true);
                assert_eq!(layout.profile_tabs.len(), 3);
                assert!(layout.scroll_rect.is_some());
                assert!(!layout.cards.is_empty());

                // 确认所有卡片互不重叠并精准命中各自索引
                for i in 0..layout.cards.len() {
                    let a = layout.cards[i].rect;
                    assert_eq!(
                        layout.hit_test(a.0 + a.2 * 0.5, a.1 + a.3 * 0.5),
                        AgentHit::Card(i)
                    );
                    for j in (i + 1)..layout.cards.len() {
                        let b = layout.cards[j].rect;
                        let ox = a.0 < b.0 + b.2 - 0.1 && b.0 < a.0 + a.2 - 0.1;
                        let oy = a.1 < b.1 + b.3 - 0.1 && b.1 < a.1 + a.3 - 0.1;
                        assert!(
                            !(ox && oy),
                            "cards {} and {} overlap in profile {}",
                            layout.cards[i].label,
                            layout.cards[j].label,
                            p_idx
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn custom_zones_collapse_unused_regions_cleanly() {
        let mut cfg = AgentConfig::default();
        cfg.scroll_strip.enabled = false;
        cfg.profiles = vec![AgentProfileConfig {
            name: "Minimal4".into(),
            left_zone: AgentZoneConfig {
                title: String::new(),
                cols: 2,
                weight: 1.0,
                items: vec![
                    AgentCardConfig::card("Accept", "key:ENTER"),
                    AgentCardConfig::card("Reject", "key:ESC"),
                    AgentCardConfig::card("Continue", "submit:继续"),
                    AgentCardConfig::card("Stop", "key:CTRL+C"),
                ],
            },
            zones: Vec::new(),
        }];

        let layout = AgentPadLayout::compute(&cfg, 1.0, 0, false, false);
        // 仅 1 套预设时隐藏顶栏标签；关闭滚轮条且无主工作区时，4 键铺满整个面板
        assert!(layout.profile_tabs.is_empty());
        assert!(layout.scroll_rect.is_none());
        assert_eq!(layout.cards.len(), 4);
        assert!(layout.cards[0].rect.2 > 200.0);
    }
}
