use std::time::Instant;

use crate::t9_engine::{
    T9Engine, T9SubMode, EN_IDLE_LEFT_PUNCT, SYMBOL_CATEGORIES, ZH_IDLE_LEFT_PUNCT,
};

pub const T9_MIN_SCALE: f32 = 0.62;
pub const T9_MAX_SCALE: f32 = 1.85;

pub const T9_BASE_W: f64 = 356.0;
pub const T9_BASE_H: f64 = 418.0;

pub const LONG_PRESS_POPUP_MS: u64 = 195;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NineGridHit {
    HeaderDrag,
    CloseBtn,
    ZoomInBtn,
    ZoomResetBtn,
    ZoomOutBtn,
    SettingsBtn,
    SwitchKeyboardBtn,
    SwitchAgentBtn,
    SwitchMouseBtn,
    ResizeHandle,
    Candidate(usize),
    CandidateBarArea,
    ExpandCandidatesBtn,
    ExpandedPagePrev,
    ExpandedPageNext,
    Filter(usize),
    FilterPagePrev,
    FilterPageNext,
    ShiftBtn,
    EnMultitapBtn,
    LeftPunct(usize),
    SymbolCat(usize),
    SymbolCell(usize),
    SymbolPagePrev,
    SymbolPageNext,
    /// `1..=9`（在 `123` 模式下底栏 `0` 键为 `0`）
    DigitKey(u8),
    NumOp(char),
    BackspaceBtn,
    ClearOrAuxBtn,
    SeparatorBtn,
    SymbolsToggleBtn,
    Num123ToggleBtn,
    SpaceBtn,
    LangToggleBtn,
    EnterBtn,
    Background,
}

#[derive(Debug, Clone)]
pub struct T9GridCell {
    pub digit: u8,
    pub rect: (f64, f64, f64, f64),
    pub primary: &'static str,
    pub sub: &'static str,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct LongPressBubble {
    pub digit: u8,
    pub anchor_rect: (f64, f64, f64, f64),
    pub options: Vec<char>,
    pub selected_idx: usize,
}

impl LongPressBubble {
    pub fn popup_rect(&self, panel_w: u32, scale: f32) -> (f64, f64, f64, f64) {
        let s = (scale as f64).clamp(0.62, 1.85);
        let cell_w = (34.0 * s).round().max(24.0);
        let pad = (5.0 * s).round().max(3.0);
        let total_w = pad * 2.0 + (self.options.len() as f64) * cell_w;
        let total_h = (38.0 * s).round().max(28.0);
        let anchor_cx = self.anchor_rect.0 + self.anchor_rect.2 * 0.5;
        let max_x = (panel_w as f64 - total_w - 6.0).max(6.0);
        let px = (anchor_cx - total_w * 0.5).clamp(6.0, max_x);
        let py = (self.anchor_rect.1 - total_h - 6.0 * s).max(6.0);
        (px, py, total_w, total_h)
    }

    pub fn update_selection(&mut self, lx: f64, panel_w: u32, scale: f32) -> bool {
        if self.options.is_empty() {
            return false;
        }
        let (px, _, pw, _) = self.popup_rect(panel_w, scale);
        let rel = ((lx - px) / pw.max(1.0)).clamp(0.0, 0.9999);
        let idx = ((rel * (self.options.len() as f64)).floor() as usize)
            .min(self.options.len() - 1);
        if idx != self.selected_idx {
            self.selected_idx = idx;
            true
        } else {
            false
        }
    }

    pub fn current_char(&self) -> Option<char> {
        self.options.get(self.selected_idx).copied()
    }
}

pub fn long_press_options_for(digit: u8, sub_mode: T9SubMode) -> Vec<char> {
    match digit {
        1 => {
            if sub_mode == T9SubMode::EnT9 {
                vec!['.', ',', '?', '!', '@', '1']
            } else {
                vec!['，', '。', '？', '！', '、', '1']
            }
        }
        2 => vec!['a', 'b', 'c', '2'],
        3 => vec!['d', 'e', 'f', '3'],
        4 => vec!['g', 'h', 'i', '4'],
        5 => vec!['j', 'k', 'l', '5'],
        6 => vec!['m', 'n', 'o', '6'],
        7 => vec!['p', 'q', 'r', 's', '7'],
        8 => vec!['t', 'u', 'v', '8'],
        9 => vec!['w', 'x', 'y', 'z', '9'],
        _ => Vec::new(),
    }
}

/// 九宫格触控微手势实时交互状态
#[derive(Debug, Clone, Default)]
pub struct NineGridGestureState {
    pub pressed_hit: Option<NineGridHit>,
    pub press_origin: (f64, f64),
    pub last_pos: (f64, f64),
    pub press_at: Option<Instant>,
    pub bubble: Option<LongPressBubble>,
    pub space_cursor_sliding: bool,
    pub space_accum_dx: f64,
    pub cand_drag_scrolling: bool,
    pub cand_drag_accum_dx: f64,
    pub repeat_backspace_next: Option<Instant>,
}

impl NineGridGestureState {
    pub fn reset(&mut self) {
        self.pressed_hit = None;
        self.press_at = None;
        self.bubble = None;
        self.space_cursor_sliding = false;
        self.space_accum_dx = 0.0;
        self.cand_drag_scrolling = false;
        self.cand_drag_accum_dx = 0.0;
        self.repeat_backspace_next = None;
    }
}

#[derive(Debug, Clone)]
pub struct NineGridLayout {
    pub scale: f32,
    pub width: u32,
    pub height: u32,
    pub header_h: f64,
    pub close_btn: (f64, f64, f64, f64),
    pub zoom_in_btn: (f64, f64, f64, f64),
    pub zoom_reset_btn: (f64, f64, f64, f64),
    pub zoom_out_btn: (f64, f64, f64, f64),
    pub settings_btn: Option<(f64, f64, f64, f64)>,
    pub switch_kb_btn: Option<(f64, f64, f64, f64)>,
    pub switch_agent_btn: Option<(f64, f64, f64, f64)>,
    pub switch_mouse_btn: Option<(f64, f64, f64, f64)>,
    pub resize_handle: (f64, f64, f64, f64),

    pub cand_box_rect: (f64, f64, f64, f64),
    pub preedit_rect: (f64, f64, f64, f64),
    pub cand_strip_rect: (f64, f64, f64, f64),
    pub expand_btn: Option<(f64, f64, f64, f64)>,
    pub cand_pills: Vec<(usize, (f64, f64, f64, f64))>,

    pub left_col_rect: (f64, f64, f64, f64),
    pub shift_btn: Option<(f64, f64, f64, f64)>,
    pub en_multitap_btn: Option<(f64, f64, f64, f64)>,
    pub filter_pills: Vec<(usize, (f64, f64, f64, f64))>,
    pub filter_prev_btn: Option<(f64, f64, f64, f64)>,
    pub filter_next_btn: Option<(f64, f64, f64, f64)>,
    pub left_punct_btns: Vec<(usize, &'static str, (f64, f64, f64, f64))>,
    pub num_op_btns: Vec<(char, (f64, f64, f64, f64))>,
    pub symbol_cat_btns: Vec<(usize, &'static str, (f64, f64, f64, f64))>,

    /// 标准 `3×3` 九宫格键（或 `123` 下的 `1..=9`）
    pub grid_cells: Vec<T9GridCell>,
    /// 展开候选大网格 `(cand_idx, rect)`
    pub expanded_cand_cells: Vec<(usize, (f64, f64, f64, f64))>,
    pub expanded_prev_btn: Option<(f64, f64, f64, f64)>,
    pub expanded_next_btn: Option<(f64, f64, f64, f64)>,
    /// 符号模式网格 `(symbol_idx, symbol_str, rect)`
    pub symbol_cells: Vec<(usize, &'static str, (f64, f64, f64, f64))>,
    pub symbol_prev_btn: Option<(f64, f64, f64, f64)>,
    pub symbol_next_btn: Option<(f64, f64, f64, f64)>,

    pub backspace_btn: (f64, f64, f64, f64),
    pub clear_or_aux_btn: Option<(f64, f64, f64, f64)>,
    pub separator_btn: Option<(f64, f64, f64, f64)>,

    pub symbols_toggle_btn: (f64, f64, f64, f64),
    pub num123_toggle_btn: (f64, f64, f64, f64),
    pub zero_digit_btn: Option<(f64, f64, f64, f64)>,
    pub space_btn: (f64, f64, f64, f64),
    pub lang_toggle_btn: Option<(f64, f64, f64, f64)>,
    pub enter_btn: (f64, f64, f64, f64),
}

impl NineGridLayout {
    pub fn clamp_scale_for_screen(desired_scale: f32, screen_w: u32, screen_h: u32) -> f32 {
        let mut s = desired_scale.clamp(T9_MIN_SCALE, T9_MAX_SCALE);
        let avail_w = screen_w.saturating_sub(14).max(240) as f32;
        let avail_h = screen_h.saturating_sub(14).max(280) as f32;
        let w = (T9_BASE_W as f32) * s;
        let h = (T9_BASE_H as f32) * s;
        if w > avail_w || h > avail_h {
            let ratio = (avail_w / w).min(avail_h / h);
            s = (s * ratio * 0.99).max(T9_MIN_SCALE);
        }
        s.clamp(T9_MIN_SCALE, T9_MAX_SCALE)
    }

    pub fn scale_from_target_width(target_w: f64, screen_w: u32, screen_h: u32) -> f32 {
        let raw = (target_w / T9_BASE_W) as f32;
        Self::clamp_scale_for_screen(raw, screen_w, screen_h)
    }

    pub fn compute(
        scale: f32,
        engine: &T9Engine,
        show_kb_switch: bool,
        show_agent_switch: bool,
        show_mouse_switch: bool,
        show_settings: bool,
    ) -> Self {
        let sc = scale.clamp(T9_MIN_SCALE, T9_MAX_SCALE);
        let s = sc as f64;

        let total_w = (T9_BASE_W * s).round().max(220.0);
        let total_h = (T9_BASE_H * s).round().max(260.0);
        let pad_x = (10.0 * s).round().max(6.0);
        let gap = (5.5 * s).clamp(3.0, 9.0);

        // 1. Header
        let hs = s.clamp(0.80, 1.26);
        let header_h = (32.0 * hs).round();
        let hb_h = header_h - 6.0;
        let hb_y = 3.0;
        let hb_gap = (3.5 * hs).round().max(2.5);

        let close_w = (27.0 * hs).round();
        let close_x = total_w - pad_x - close_w;
        let close_btn = (close_x, hb_y, close_w, hb_h);

        let zin_w = (24.0 * hs).round();
        let zin_x = close_x - hb_gap - zin_w;
        let zoom_in_btn = (zin_x, hb_y, zin_w, hb_h);

        let zrst_w = (40.0 * hs).round();
        let zrst_x = zin_x - hb_gap - zrst_w;
        let zoom_reset_btn = (zrst_x, hb_y, zrst_w, hb_h);

        let zout_w = (24.0 * hs).round();
        let zout_x = zrst_x - hb_gap - zout_w;
        let zoom_out_btn = (zout_x, hb_y, zout_w, hb_h);

        let mut cursor_x = zout_x;
        let min_left_title_x = 88.0 * hs;

        let settings_btn = if show_settings {
            let w = (26.0 * hs).round();
            let nx = cursor_x - hb_gap - w;
            if nx >= min_left_title_x {
                cursor_x = nx;
                Some((nx, hb_y, w, hb_h))
            } else {
                None
            }
        } else {
            None
        };

        let switch_kb_btn = if show_kb_switch {
            let w = (38.0 * hs).round();
            let nx = cursor_x - hb_gap - w;
            if nx >= min_left_title_x {
                cursor_x = nx;
                Some((nx, hb_y, w, hb_h))
            } else {
                None
            }
        } else {
            None
        };

        let switch_agent_btn = if show_agent_switch {
            let w = (42.0 * hs).round();
            let nx = cursor_x - hb_gap - w;
            if nx >= min_left_title_x {
                cursor_x = nx;
                Some((nx, hb_y, w, hb_h))
            } else {
                None
            }
        } else {
            None
        };

        let switch_mouse_btn = if show_mouse_switch {
            let w = (36.0 * hs).round();
            let nx = cursor_x - hb_gap - w;
            if nx >= min_left_title_x {
                Some((nx, hb_y, w, hb_h))
            } else {
                None
            }
        } else {
            None
        };

        // 2. Pre-edit + Candidate Strip
        let inner_w = total_w - pad_x * 2.0;
        let cand_y = header_h + (4.0 * s).round().max(2.0);
        let cand_h = (52.0 * s).round().max(34.0);
        let cand_box_rect = (pad_x, cand_y, inner_w, cand_h);
        let pre_h = (18.0 * s).round().max(12.0);
        let preedit_rect = (pad_x + 8.0 * s, cand_y + 2.0 * s, inner_w - 16.0 * s, pre_h);

        let exp_w = (28.0 * s).round().max(20.0);
        let strip_y = cand_y + pre_h + (2.0 * s).round();
        let strip_h = (cand_h - pre_h - 5.0 * s).max(18.0);
        let has_expand = !engine.candidates.is_empty()
            && matches!(engine.sub_mode, T9SubMode::ZhT9 | T9SubMode::EnT9);
        let expand_btn = if has_expand {
            Some((
                pad_x + inner_w - exp_w - 4.0 * s,
                strip_y,
                exp_w,
                strip_h,
            ))
        } else {
            None
        };
        let strip_avail_w = if has_expand {
            inner_w - exp_w - 12.0 * s
        } else {
            inner_w - 8.0 * s
        };
        let cand_strip_rect = (pad_x + 4.0 * s, strip_y, strip_avail_w.max(40.0), strip_h);

        let mut cand_pills = Vec::new();
        if !engine.expanded_candidates && !engine.candidates.is_empty() {
            let start_idx = engine
                .candidate_scroll_offset
                .min(engine.candidates.len().saturating_sub(1));
            let mut cx = cand_strip_rect.0 + 2.0 * s;
            let right_limit = cand_strip_rect.0 + cand_strip_rect.2;
            let pill_gap = (4.5 * s).max(3.0);

            for idx in start_idx..engine.candidates.len() {
                let text = &engine.candidates[idx].text;
                let unit_count: f64 = text
                    .chars()
                    .map(|c| if c.is_ascii() { 0.62 } else { 1.0 })
                    .sum::<f64>()
                    .max(0.8);
                let pw = ((unit_count * 15.5 + 18.0) * s).round().max(28.0 * s);
                if cx + pw > right_limit && !cand_pills.is_empty() {
                    break;
                }
                let clamped_w = pw.min((right_limit - cx).max(22.0));
                cand_pills.push((idx, (cx, strip_y, clamped_w, strip_h)));
                cx += clamped_w + pill_gap;
                if cx + 22.0 * s > right_limit {
                    break;
                }
            }
        }

        // 3. Main Body + Bottom Row + Footer Resize Skirt
        let footer_skirt = (14.0 * s.clamp(0.85, 1.25)).round().max(12.0);
        let bottom_row_h = (48.0 * s).round().max(30.0);
        let body_y = cand_y + cand_h + gap;
        let bottom_y = total_h - footer_skirt - bottom_row_h;
        let body_h = (bottom_y - gap - body_y).max(90.0);

        let grip_w = (28.0 * s.clamp(0.85, 1.25)).round().max(22.0);
        let resize_handle = (
            total_w - grip_w,
            total_h - footer_skirt,
            grip_w,
            footer_skirt,
        );

        let left_w = (54.0 * s).round().max(36.0);
        let right_w = (54.0 * s).round().max(36.0);
        let center_x = pad_x + left_w + gap;
        let center_w = (inner_w - left_w - right_w - gap * 2.0).max(90.0);
        let right_x = center_x + center_w + gap;

        let left_col_rect = (pad_x, body_y, left_w, body_h);
        let row3_h = (body_h - gap * 2.0) / 3.0;

        let mut shift_btn = None;
        let mut en_multitap_btn = None;
        let mut filter_pills = Vec::new();
        let mut filter_prev_btn = None;
        let mut filter_next_btn = None;
        let mut left_punct_btns = Vec::new();
        let mut num_op_btns = Vec::new();
        let mut symbol_cat_btns = Vec::new();

        let mut grid_cells = Vec::new();
        let mut expanded_cand_cells = Vec::new();
        let mut expanded_prev_btn = None;
        let mut expanded_next_btn = None;
        let mut symbol_cells = Vec::new();
        let mut symbol_prev_btn = None;
        let mut symbol_next_btn = None;

        let mut backspace_btn = (right_x, body_y, right_w, row3_h);
        let mut clear_or_aux_btn = Some((right_x, body_y + row3_h + gap, right_w, row3_h));
        let mut separator_btn = Some((right_x, body_y + (row3_h + gap) * 2.0, right_w, row3_h));

        // Populate Left Column + Center + Right Column depending on sub_mode & expanded state
        match engine.sub_mode {
            T9SubMode::Symbols => {
                // Left column: 4 symbol categories
                let cat_h = (body_h - gap * 3.0) / 4.0;
                for (ci, &(cat_name, _)) in SYMBOL_CATEGORIES.iter().enumerate() {
                    let ry = body_y + (ci as f64) * (cat_h + gap);
                    symbol_cat_btns.push((ci, cat_name, (pad_x, ry, left_w, cat_h)));
                }

                // Center: 4x4 symbols per page; Right column: [⌫], [▲], [▼]
                let (_, syms) = SYMBOL_CATEGORIES
                    .get(engine.symbol_cat_idx)
                    .copied()
                    .unwrap_or(SYMBOL_CATEGORIES[0]);
                let per_page = 16usize;
                let page_start = (engine.symbol_page * per_page).min(syms.len().saturating_sub(1));
                let cell_w = (center_w - gap * 3.0) / 4.0;
                let cell_h = (body_h - gap * 3.0) / 4.0;
                for slot in 0..per_page {
                    let si = page_start + slot;
                    if si >= syms.len() {
                        break;
                    }
                    let r = slot / 4;
                    let c = slot % 4;
                    let rx = center_x + (c as f64) * (cell_w + gap);
                    let ry = body_y + (r as f64) * (cell_h + gap);
                    symbol_cells.push((si, syms[si], (rx, ry, cell_w, cell_h)));
                }

                backspace_btn = (right_x, body_y, right_w, row3_h);
                clear_or_aux_btn = None;
                separator_btn = None;
                symbol_prev_btn = Some((right_x, body_y + row3_h + gap, right_w, row3_h));
                symbol_next_btn =
                    Some((right_x, body_y + (row3_h + gap) * 2.0, right_w, row3_h));
            }
            T9SubMode::Num123 => {
                // Left column: + - * /
                let op_h = (body_h - gap * 3.0) / 4.0;
                for (oi, op) in ['+', '-', '*', '/'].into_iter().enumerate() {
                    let ry = body_y + (oi as f64) * (op_h + gap);
                    num_op_btns.push((op, (pad_x, ry, left_w, op_h)));
                }

                let cell_w = (center_w - gap * 2.0) / 3.0;
                let nums: [(u8, &'static str); 9] = [
                    (1, "1"),
                    (2, "2"),
                    (3, "3"),
                    (4, "4"),
                    (5, "5"),
                    (6, "6"),
                    (7, "7"),
                    (8, "8"),
                    (9, "9"),
                ];
                for (idx, (d, lbl)) in nums.into_iter().enumerate() {
                    let r = idx / 3;
                    let c = idx % 3;
                    let rx = center_x + (c as f64) * (cell_w + gap);
                    let ry = body_y + (r as f64) * (row3_h + gap);
                    grid_cells.push(T9GridCell {
                        digit: d,
                        rect: (rx, ry, cell_w, row3_h),
                        primary: lbl,
                        sub: "",
                    });
                }
            }
            T9SubMode::ZhT9 | T9SubMode::EnT9 => {
                // Left column
                if !engine.filters.is_empty() {
                    let mut top_y = body_y;
                    let mut avail_h = body_h;
                    // 英文组字时顶部常驻 `⇧ Shift` 按钮，支持边打单词边切换首字母/全大写
                    if engine.sub_mode == T9SubMode::EnT9 {
                        let sh_h = (36.0 * s).round().max(24.0);
                        shift_btn = Some((pad_x, top_y, left_w, sh_h));
                        top_y += sh_h + gap;
                        avail_h = (avail_h - sh_h - gap).max(60.0);
                    }

                    let page_size = if engine.sub_mode == T9SubMode::EnT9 {
                        3usize
                    } else {
                        4usize
                    };
                    let need_pager = engine.filters.len() > page_size;
                    let pager_h = if need_pager {
                        (28.0 * s).round().max(20.0)
                    } else {
                        0.0
                    };
                    let list_h = if need_pager {
                        (avail_h - pager_h - gap).max(48.0)
                    } else {
                        avail_h
                    };
                    let item_h = (list_h - gap * ((page_size - 1) as f64)) / (page_size as f64);
                    let start = (engine.filter_scroll_offset / page_size) * page_size;
                    for slot in 0..page_size {
                        let fi = start + slot;
                        if fi >= engine.filters.len() {
                            break;
                        }
                        let ry = top_y + (slot as f64) * (item_h + gap);
                        filter_pills.push((fi, (pad_x + 2.0 * s, ry, left_w - 4.0 * s, item_h)));
                    }
                    if need_pager {
                        let py = top_y + list_h + gap;
                        let half_w = (left_w - 3.0 * s) * 0.5;
                        filter_prev_btn = Some((pad_x, py, half_w, pager_h));
                        filter_next_btn = Some((pad_x + half_w + 3.0 * s, py, half_w, pager_h));
                    }
                } else if engine.sub_mode == T9SubMode::ZhT9 {
                    let ph = (body_h - gap * 3.0) / 4.0;
                    for (pi, &sym) in ZH_IDLE_LEFT_PUNCT.iter().enumerate() {
                        let ry = body_y + (pi as f64) * (ph + gap);
                        left_punct_btns.push((pi, sym, (pad_x, ry, left_w, ph)));
                    }
                } else {
                    // EnT9 idle left bar: [⇧ Shift], [拼字母], [,], [.]
                    let slot_h = (body_h - gap * 4.0) / 5.0;
                    shift_btn = Some((pad_x, body_y, left_w, slot_h));
                    en_multitap_btn = Some((pad_x, body_y + slot_h + gap, left_w, slot_h));
                    for (pi, &sym) in EN_IDLE_LEFT_PUNCT.iter().enumerate() {
                        let ry = body_y + ((pi + 2) as f64) * (slot_h + gap);
                        left_punct_btns.push((pi, sym, (pad_x, ry, left_w, slot_h)));
                    }
                }

                if engine.expanded_candidates && !engine.candidates.is_empty() {
                    // 展开 4×4 大候选网格 + 右栏翻页
                    let per_page = 16usize;
                    let page_start =
                        (engine.candidate_scroll_offset / per_page) * per_page;
                    let cell_w = (center_w - gap * 3.0) / 4.0;
                    let cell_h = (body_h - gap * 3.0) / 4.0;
                    for slot in 0..per_page {
                        let ci = page_start + slot;
                        if ci >= engine.candidates.len() {
                            break;
                        }
                        let r = slot / 4;
                        let c = slot % 4;
                        let rx = center_x + (c as f64) * (cell_w + gap);
                        let ry = body_y + (r as f64) * (cell_h + gap);
                        expanded_cand_cells.push((ci, (rx, ry, cell_w, cell_h)));
                    }
                    backspace_btn = (right_x, body_y, right_w, row3_h);
                    clear_or_aux_btn = None;
                    separator_btn = None;
                    expanded_prev_btn = Some((right_x, body_y + row3_h + gap, right_w, row3_h));
                    expanded_next_btn =
                        Some((right_x, body_y + (row3_h + gap) * 2.0, right_w, row3_h));
                } else {
                    // 标准手机 3×3 大键帽热区
                    let cell_w = (center_w - gap * 2.0) / 3.0;
                    let key1_lbl = if engine.sub_mode == T9SubMode::EnT9 {
                        ". , ? !"
                    } else {
                        "，。?!"
                    };
                    let specs: [(u8, &'static str, &'static str); 9] = [
                        (1, key1_lbl, "1 ↑"),
                        (2, "ABC", "2 ↑"),
                        (3, "DEF", "3 ↑"),
                        (4, "GHI", "4 ↑"),
                        (5, "JKL", "5 ↑"),
                        (6, "MNO", "6 ↑"),
                        (7, "PQRS", "7 ↑"),
                        (8, "TUV", "8 ↑"),
                        (9, "WXYZ", "9 ↑"),
                    ];
                    for (idx, (d, pri, sub)) in specs.into_iter().enumerate() {
                        let r = idx / 3;
                        let c = idx % 3;
                        let rx = center_x + (c as f64) * (cell_w + gap);
                        let ry = body_y + (r as f64) * (row3_h + gap);
                        grid_cells.push(T9GridCell {
                            digit: d,
                            rect: (rx, ry, cell_w, row3_h),
                            primary: pri,
                            sub,
                        });
                    }
                }
            }
        }

        // 4. Bottom Row
        let symbols_toggle_btn = (pad_x, bottom_y, left_w, bottom_row_h);
        let enter_btn = (right_x, bottom_y, right_w, bottom_row_h);

        let (num123_toggle_btn, zero_digit_btn, space_btn, lang_toggle_btn) =
            if engine.sub_mode == T9SubMode::Num123 {
                let cell_w = (center_w - gap * 2.0) / 3.0;
                let back_btn = (center_x, bottom_y, cell_w, bottom_row_h);
                let zero_btn = (center_x + cell_w + gap, bottom_y, cell_w, bottom_row_h);
                let sp_btn = (
                    center_x + (cell_w + gap) * 2.0,
                    bottom_y,
                    cell_w,
                    bottom_row_h,
                );
                (back_btn, Some(zero_btn), sp_btn, None)
            } else {
                let num_w = (54.0 * s).round().max(38.0);
                let lang_w = (54.0 * s).round().max(38.0);
                let sp_w = (center_w - num_w - lang_w - gap * 2.0).max(52.0);
                let num_rect = (center_x, bottom_y, num_w, bottom_row_h);
                let sp_rect = (center_x + num_w + gap, bottom_y, sp_w, bottom_row_h);
                let lang_rect = (
                    center_x + num_w + gap + sp_w + gap,
                    bottom_y,
                    lang_w,
                    bottom_row_h,
                );
                (num_rect, None, sp_rect, Some(lang_rect))
            };

        Self {
            scale: sc,
            width: total_w as u32,
            height: total_h as u32,
            header_h,
            close_btn,
            zoom_in_btn,
            zoom_reset_btn,
            zoom_out_btn,
            settings_btn,
            switch_kb_btn,
            switch_agent_btn,
            switch_mouse_btn,
            resize_handle,
            cand_box_rect,
            preedit_rect,
            cand_strip_rect,
            expand_btn,
            cand_pills,
            left_col_rect,
            shift_btn,
            en_multitap_btn,
            filter_pills,
            filter_prev_btn,
            filter_next_btn,
            left_punct_btns,
            num_op_btns,
            symbol_cat_btns,
            grid_cells,
            expanded_cand_cells,
            expanded_prev_btn,
            expanded_next_btn,
            symbol_cells,
            symbol_prev_btn,
            symbol_next_btn,
            backspace_btn,
            clear_or_aux_btn,
            separator_btn,
            symbols_toggle_btn,
            num123_toggle_btn,
            zero_digit_btn,
            space_btn,
            lang_toggle_btn,
            enter_btn,
        }
    }

    pub fn hit_test(&self, lx: f64, ly: f64) -> NineGridHit {
        if point_in_rect(lx, ly, self.close_btn) {
            return NineGridHit::CloseBtn;
        }
        if point_in_rect(lx, ly, self.zoom_in_btn) {
            return NineGridHit::ZoomInBtn;
        }
        if point_in_rect(lx, ly, self.zoom_reset_btn) {
            return NineGridHit::ZoomResetBtn;
        }
        if point_in_rect(lx, ly, self.zoom_out_btn) {
            return NineGridHit::ZoomOutBtn;
        }
        if let Some(r) = self.settings_btn {
            if point_in_rect(lx, ly, r) {
                return NineGridHit::SettingsBtn;
            }
        }
        if let Some(r) = self.switch_kb_btn {
            if point_in_rect(lx, ly, r) {
                return NineGridHit::SwitchKeyboardBtn;
            }
        }
        if let Some(r) = self.switch_agent_btn {
            if point_in_rect(lx, ly, r) {
                return NineGridHit::SwitchAgentBtn;
            }
        }
        if let Some(r) = self.switch_mouse_btn {
            if point_in_rect(lx, ly, r) {
                return NineGridHit::SwitchMouseBtn;
            }
        }
        if ly <= self.header_h {
            return NineGridHit::HeaderDrag;
        }

        // 右下角缩放手柄
        if point_in_rect_expanded(lx, ly, self.resize_handle, 4.0, 2.0)
            || (lx >= (self.width as f64 - 12.0) && ly >= (self.height as f64 - 24.0))
        {
            return NineGridHit::ResizeHandle;
        }

        // 顶部候选栏区域
        if let Some(r) = self.expand_btn {
            if point_in_rect_expanded(lx, ly, r, 2.0, 2.0) {
                return NineGridHit::ExpandCandidatesBtn;
            }
        }
        for &(idx, r) in &self.cand_pills {
            if point_in_rect_expanded(lx, ly, r, 1.5, 2.0) {
                return NineGridHit::Candidate(idx);
            }
        }
        if point_in_rect(lx, ly, self.cand_box_rect) {
            return NineGridHit::CandidateBarArea;
        }

        // 左栏
        if let Some(r) = self.shift_btn {
            if point_in_rect_expanded(lx, ly, r, 2.0, 2.0) {
                return NineGridHit::ShiftBtn;
            }
        }
        if let Some(r) = self.en_multitap_btn {
            if point_in_rect_expanded(lx, ly, r, 2.0, 2.0) {
                return NineGridHit::EnMultitapBtn;
            }
        }
        if let Some(r) = self.filter_prev_btn {
            if point_in_rect_expanded(lx, ly, r, 1.5, 1.5) {
                return NineGridHit::FilterPagePrev;
            }
        }
        if let Some(r) = self.filter_next_btn {
            if point_in_rect_expanded(lx, ly, r, 1.5, 1.5) {
                return NineGridHit::FilterPageNext;
            }
        }
        for &(idx, r) in &self.filter_pills {
            if point_in_rect_expanded(lx, ly, r, 2.0, 2.0) {
                return NineGridHit::Filter(idx);
            }
        }
        for &(idx, _, r) in &self.left_punct_btns {
            if point_in_rect_expanded(lx, ly, r, 2.0, 2.0) {
                return NineGridHit::LeftPunct(idx);
            }
        }
        for &(op, r) in &self.num_op_btns {
            if point_in_rect_expanded(lx, ly, r, 2.0, 2.0) {
                return NineGridHit::NumOp(op);
            }
        }
        for &(ci, _, r) in &self.symbol_cat_btns {
            if point_in_rect_expanded(lx, ly, r, 2.0, 2.0) {
                return NineGridHit::SymbolCat(ci);
            }
        }

        // 中区：3x3 / 展开候选网格 / 符号网格
        for cell in &self.grid_cells {
            if point_in_rect_expanded(lx, ly, cell.rect, 2.2, 2.2) {
                return NineGridHit::DigitKey(cell.digit);
            }
        }
        for &(ci, r) in &self.expanded_cand_cells {
            if point_in_rect_expanded(lx, ly, r, 2.0, 2.0) {
                return NineGridHit::Candidate(ci);
            }
        }
        for &(si, _, r) in &self.symbol_cells {
            if point_in_rect_expanded(lx, ly, r, 2.0, 2.0) {
                return NineGridHit::SymbolCell(si);
            }
        }

        // 右栏
        if point_in_rect_expanded(lx, ly, self.backspace_btn, 2.0, 2.0) {
            return NineGridHit::BackspaceBtn;
        }
        if let Some(r) = self.clear_or_aux_btn {
            if point_in_rect_expanded(lx, ly, r, 2.0, 2.0) {
                return NineGridHit::ClearOrAuxBtn;
            }
        }
        if let Some(r) = self.separator_btn {
            if point_in_rect_expanded(lx, ly, r, 2.0, 2.0) {
                return NineGridHit::SeparatorBtn;
            }
        }
        if let Some(r) = self.expanded_prev_btn {
            if point_in_rect_expanded(lx, ly, r, 2.0, 2.0) {
                return NineGridHit::ExpandedPagePrev;
            }
        }
        if let Some(r) = self.expanded_next_btn {
            if point_in_rect_expanded(lx, ly, r, 2.0, 2.0) {
                return NineGridHit::ExpandedPageNext;
            }
        }
        if let Some(r) = self.symbol_prev_btn {
            if point_in_rect_expanded(lx, ly, r, 2.0, 2.0) {
                return NineGridHit::SymbolPagePrev;
            }
        }
        if let Some(r) = self.symbol_next_btn {
            if point_in_rect_expanded(lx, ly, r, 2.0, 2.0) {
                return NineGridHit::SymbolPageNext;
            }
        }

        // 底栏
        if point_in_rect_expanded(lx, ly, self.symbols_toggle_btn, 2.0, 2.0) {
            return NineGridHit::SymbolsToggleBtn;
        }
        if point_in_rect_expanded(lx, ly, self.num123_toggle_btn, 2.0, 2.0) {
            return NineGridHit::Num123ToggleBtn;
        }
        if let Some(r) = self.zero_digit_btn {
            if point_in_rect_expanded(lx, ly, r, 2.0, 2.0) {
                return NineGridHit::DigitKey(0);
            }
        }
        if point_in_rect_expanded(lx, ly, self.space_btn, 2.0, 2.0) {
            return NineGridHit::SpaceBtn;
        }
        if let Some(r) = self.lang_toggle_btn {
            if point_in_rect_expanded(lx, ly, r, 2.0, 2.0) {
                return NineGridHit::LangToggleBtn;
            }
        }
        if point_in_rect_expanded(lx, ly, self.enter_btn, 2.0, 2.0) {
            return NineGridHit::EnterBtn;
        }

        NineGridHit::Background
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
    use crate::t9_engine::UserT9Dict;

    #[test]
    fn nine_grid_layout_computes_non_overlapping_five_zones() {
        let eng = T9Engine::with_user_dict(UserT9Dict::new_in_memory());
        let layout = NineGridLayout::compute(1.0, &eng, true, true, true, true);
        assert_eq!(layout.grid_cells.len(), 9);
        assert_eq!(layout.left_punct_btns.len(), 4);

        // Hit-test center of each 1..=9 key
        for cell in &layout.grid_cells {
            let cx = cell.rect.0 + cell.rect.2 * 0.5;
            let cy = cell.rect.1 + cell.rect.3 * 0.5;
            assert_eq!(layout.hit_test(cx, cy), NineGridHit::DigitKey(cell.digit));
        }

        // Hit-test bottom bar buttons
        let sp = layout.space_btn;
        assert_eq!(
            layout.hit_test(sp.0 + sp.2 * 0.5, sp.1 + sp.3 * 0.5),
            NineGridHit::SpaceBtn
        );
        let ent = layout.enter_btn;
        assert_eq!(
            layout.hit_test(ent.0 + ent.2 * 0.5, ent.1 + ent.3 * 0.5),
            NineGridHit::EnterBtn
        );
    }
}
