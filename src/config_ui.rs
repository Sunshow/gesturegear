use std::time::{Duration, Instant};

use crate::action::{is_valid_voice_key_spec, parse_key_chord};
use crate::agent_pad::{zone_row_groups, AgentPadLayout};
use crate::config::{AgentCardConfig, AgentConfig, AgentProfileConfig, AgentZoneConfig};

#[cfg(target_os = "macos")]
pub const VOICE_KEY_PRESETS: [(&str, &str); 4] = [
    ("RIGHTALT", "右Opt"),
    ("RIGHTSUPER", "右Cmd"),
    ("FN", "Fn"),
    ("FN*2", "双击Fn"),
];

#[cfg(not(target_os = "macos"))]
pub const VOICE_KEY_PRESETS: [(&str, &str); 4] = [
    ("RIGHTALT", "右Alt"),
    ("RIGHTSUPER", "右Super"),
    ("LEFTALT", "左Alt"),
    ("F5", "F5"),
];

pub const CARD_STYLES: [(&str, &str); 6] = [
    ("normal", "普通"),
    ("accent", "强调"),
    ("primary", "主要"),
    ("success", "成功"),
    ("danger", "危险"),
    ("warning", "警告"),
];

pub const ACTION_PRESETS: [(&str, &str); 7] = [
    ("🎤 语音", "voice"),
    ("回车 ↵", "key:ENTER"),
    ("Esc", "key:ESC"),
    ("粘贴", "paste"),
    ("继续", "submit:继续"),
    ("/plan", "submit:/plan"),
    ("清空", "clear_input"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZoneSel {
    Left,
    Main(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigField {
    VoiceKey,
    ProfileName,
    ZoneTitle,
    Label,
    Sub,
    Action,
}

impl ConfigField {
    pub fn title(self) -> &'static str {
        match self {
            ConfigField::VoiceKey => "语音按键",
            ConfigField::ProfileName => "预设名称",
            ConfigField::ZoneTitle => "分区标题",
            ConfigField::Label => "卡片标签",
            ConfigField::Sub => "副文案",
            ConfigField::Action => "动作",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ConfigEdit {
    pub field: ConfigField,
    pub buffer: String,
}

#[derive(Debug, Clone)]
pub struct ConfigUiState {
    pub profile_idx: usize,
    pub zone_sel: ZoneSel,
    pub card_idx: usize,
    pub editing: Option<ConfigEdit>,
    pub list_scroll: usize,
    pub saved_flash_until: Option<Instant>,
    pub pre_config_scale: f32,
    pub undo_snapshot: Option<(AgentConfig, usize, ZoneSel, usize)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigHit {
    VoicePreset(usize),
    VoiceCustom,
    VoiceModeToggle,
    PrevProfile,
    NextProfile,
    ProfileName,
    AddProfile,
    DelProfile,
    Zone(ZoneSel),
    AddZone,
    DelZone,
    Card(usize),
    AddCard,
    DelCard,
    DelRow,
    CardUp,
    CardDown,
    Field(ConfigField),
    Style(usize),
    ActionPreset(usize),
    SpanDelta(i32),
    WeightDelta(i32),
    RepeatToggle,
    Undo,
    ResetProfile,
    Done,
    Background,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct ConfigUiLayout {
    pub width: f64,
    pub height: f64,
    pub scale: f64,
    pub header_h: f64,
    pub content_x: f64,
    pub content_y: f64,
    pub content_w: f64,
    pub content_bottom: f64,
    pub voice_row_y: f64,
    pub voice_row_h: f64,
    pub voice_label_rect: (f64, f64, f64, f64),
    pub voice_mode_rect: (f64, f64, f64, f64),
    pub voice_buttons: Vec<(usize, (f64, f64, f64, f64))>,
    pub voice_custom_rect: (f64, f64, f64, f64),
    pub main_y: f64,
    pub left_x: f64,
    pub left_w: f64,
    pub right_x: f64,
    pub right_w: f64,
    pub prev_profile: (f64, f64, f64, f64),
    pub profile_name_rect: (f64, f64, f64, f64),
    pub next_profile: (f64, f64, f64, f64),
    pub add_profile: (f64, f64, f64, f64),
    pub del_profile: (f64, f64, f64, f64),
    pub zone_buttons: Vec<(ZoneSel, (f64, f64, f64, f64))>,
    pub add_zone: (f64, f64, f64, f64),
    pub del_zone: (f64, f64, f64, f64),
    pub card_rects: Vec<(usize, (f64, f64, f64, f64))>,
    pub card_list_y: f64,
    pub card_list_h: f64,
    pub card_list_header_h: f64,
    pub add_card: (f64, f64, f64, f64),
    pub del_card: (f64, f64, f64, f64),
    pub del_row: (f64, f64, f64, f64),
    pub card_up: (f64, f64, f64, f64),
    pub card_down: (f64, f64, f64, f64),
    pub field_rects: Vec<(ConfigField, (f64, f64, f64, f64))>,
    pub action_preset_rects: Vec<(usize, (f64, f64, f64, f64))>,
    pub style_rects: Vec<(usize, (f64, f64, f64, f64))>,
    pub span_minus: (f64, f64, f64, f64),
    pub span_plus: (f64, f64, f64, f64),
    pub weight_minus: (f64, f64, f64, f64),
    pub weight_plus: (f64, f64, f64, f64),
    pub repeat_toggle: (f64, f64, f64, f64),
    pub params_y: f64,
    pub undo_btn: (f64, f64, f64, f64),
    pub reset_profile_btn: (f64, f64, f64, f64),
    pub done_btn: (f64, f64, f64, f64),
    pub card_footer_y: f64,
}

impl ConfigUiState {
    pub fn new(profile_idx: usize, pre_config_scale: f32) -> Self {
        Self {
            profile_idx,
            zone_sel: ZoneSel::Left,
            card_idx: 0,
            editing: None,
            list_scroll: 0,
            saved_flash_until: None,
            pre_config_scale,
            undo_snapshot: None,
        }
    }

    pub fn ensure_indices(&mut self, cfg: &AgentConfig) {
        if cfg.profiles.is_empty() {
            return;
        }
        self.profile_idx = self.profile_idx.min(cfg.profiles.len() - 1);
        let profile = &cfg.profiles[self.profile_idx];
        match self.zone_sel {
            ZoneSel::Left => {}
            ZoneSel::Main(idx) => {
                if idx >= profile.zones.len() {
                    self.zone_sel = if profile.zones.is_empty() {
                        ZoneSel::Left
                    } else {
                        ZoneSel::Main(profile.zones.len() - 1)
                    };
                }
            }
        }
        let card_count = self
            .selected_zone(cfg)
            .map(|z| z.items.len())
            .unwrap_or(0);
        if card_count == 0 {
            self.card_idx = 0;
        } else {
            self.card_idx = self.card_idx.min(card_count - 1);
        }
    }

    pub fn selected_zone<'a>(&self, cfg: &'a AgentConfig) -> Option<&'a AgentZoneConfig> {
        let profile = cfg.profiles.get(self.profile_idx)?;
        match self.zone_sel {
            ZoneSel::Left => Some(&profile.left_zone),
            ZoneSel::Main(idx) => profile.zones.get(idx),
        }
    }

    pub fn selected_zone_mut<'a>(
        &self,
        cfg: &'a mut AgentConfig,
    ) -> Option<&'a mut AgentZoneConfig> {
        let profile = cfg.profiles.get_mut(self.profile_idx)?;
        match self.zone_sel {
            ZoneSel::Left => Some(&mut profile.left_zone),
            ZoneSel::Main(idx) => profile.zones.get_mut(idx),
        }
    }

    pub fn selected_card<'a>(&self, cfg: &'a AgentConfig) -> Option<&'a AgentCardConfig> {
        self.selected_zone(cfg)?.items.get(self.card_idx)
    }

    pub fn selected_card_mut<'a>(
        &self,
        cfg: &'a mut AgentConfig,
    ) -> Option<&'a mut AgentCardConfig> {
        let idx = self.card_idx;
        self.selected_zone_mut(cfg)?.items.get_mut(idx)
    }

    pub fn field_value(&self, cfg: &AgentConfig, field: ConfigField) -> String {
        if let Some(ed) = &self.editing {
            if ed.field == field {
                return ed.buffer.clone();
            }
        }
        match field {
            ConfigField::VoiceKey => cfg.voice_key.clone(),
            ConfigField::ProfileName => cfg
                .profiles
                .get(self.profile_idx)
                .map(|p| p.name.clone())
                .unwrap_or_default(),
            ConfigField::ZoneTitle => self
                .selected_zone(cfg)
                .map(|z| z.title.clone())
                .unwrap_or_default(),
            ConfigField::Label => self
                .selected_card(cfg)
                .map(|c| c.label.clone())
                .unwrap_or_default(),
            ConfigField::Sub => self
                .selected_card(cfg)
                .map(|c| c.sub.clone())
                .unwrap_or_default(),
            ConfigField::Action => self
                .selected_card(cfg)
                .map(|c| c.action.clone())
                .unwrap_or_default(),
        }
    }

    /// 将正在编辑的文本写回配置；返回是否有修改
    pub fn commit_edit(&mut self, cfg: &mut AgentConfig) -> bool {
        let Some(ed) = self.editing.take() else {
            return false;
        };
        let val = ed.buffer.trim_end().to_string();
        match ed.field {
            ConfigField::VoiceKey => {
                if !val.trim().is_empty() && is_valid_voice_key_spec(&val) {
                    cfg.voice_key = val.trim().to_string();
                    return true;
                }
                let _ = parse_key_chord;
                false
            }
            ConfigField::ProfileName => {
                if let Some(p) = cfg.profiles.get_mut(self.profile_idx) {
                    let name = if val.trim().is_empty() {
                        "Agent".to_string()
                    } else {
                        val
                    };
                    let changed = p.name != name;
                    p.name = name;
                    return changed;
                }
                false
            }
            ConfigField::ZoneTitle => {
                if let Some(z) = self.selected_zone_mut(cfg) {
                    let changed = z.title != val;
                    z.title = val;
                    return changed;
                }
                false
            }
            ConfigField::Label => {
                if let Some(c) = self.selected_card_mut(cfg) {
                    let changed = c.label != val;
                    c.label = if val.is_empty() { "卡片".into() } else { val };
                    return changed;
                }
                false
            }
            ConfigField::Sub => {
                if let Some(c) = self.selected_card_mut(cfg) {
                    let changed = c.sub != val;
                    c.sub = val;
                    return changed;
                }
                false
            }
            ConfigField::Action => {
                if let Some(c) = self.selected_card_mut(cfg) {
                    let changed = c.action != val;
                    c.action = val;
                    return changed;
                }
                false
            }
        }
    }

    pub fn update_card_by<F: FnOnce(&mut AgentCardConfig)>(&mut self, cfg: &mut AgentConfig, f: F) -> bool {
        self.commit_edit(cfg);
        if let Some(card) = self.selected_card_mut(cfg) {
            f(card);
            return true;
        }
        false
    }

    pub fn add_card(&mut self, cfg: &mut AgentConfig) -> bool {
        self.commit_edit(cfg);
        let Some(zone) = self.selected_zone_mut(cfg) else {
            return false;
        };
        zone.items.push(AgentCardConfig::styled(
            "🎤 语音输入",
            "voice",
            "voice",
            "accent",
        ));
        self.card_idx = zone.items.len() - 1;
        true
    }

    pub fn delete_card(&mut self, cfg: &mut AgentConfig) -> bool {
        self.commit_edit(cfg);
        let Some(zone) = self.selected_zone_mut(cfg) else {
            return false;
        };
        if zone.items.is_empty() {
            return false;
        }
        let idx = self.card_idx.min(zone.items.len() - 1);
        zone.items.remove(idx);
        self.card_idx = self.card_idx.min(zone.items.len().saturating_sub(1));
        true
    }

    pub fn delete_row(&mut self, cfg: &mut AgentConfig) -> bool {
        self.commit_edit(cfg);
        let idx = self.card_idx;
        let Some(zone) = self.selected_zone_mut(cfg) else {
            return false;
        };
        let groups = zone_row_groups(zone);
        let Some(row) = groups.iter().find(|g| g.contains(&idx)) else {
            return false;
        };
        let mut remove: Vec<usize> = row.clone();
        remove.sort_unstable();
        remove.dedup();
        for i in remove.into_iter().rev() {
            if i < zone.items.len() {
                zone.items.remove(i);
            }
        }
        let len = zone.items.len();
        self.card_idx = if len == 0 { 0 } else { self.card_idx.min(len - 1) };
        true
    }

    pub fn move_card(&mut self, cfg: &mut AgentConfig, delta: i32) -> bool {
        self.commit_edit(cfg);
        let Some(zone) = self.selected_zone_mut(cfg) else {
            return false;
        };
        let len = zone.items.len();
        if len < 2 {
            return false;
        }
        let from = self.card_idx.min(len - 1);
        let to = (from as i32 + delta).clamp(0, len as i32 - 1) as usize;
        if from == to {
            return false;
        }
        zone.items.swap(from, to);
        self.card_idx = to;
        true
    }

    pub fn add_zone(&mut self, cfg: &mut AgentConfig) -> bool {
        self.commit_edit(cfg);
        let Some(profile) = cfg.profiles.get_mut(self.profile_idx) else {
            return false;
        };
        let idx = profile.zones.len();
        profile.zones.push(AgentZoneConfig {
            title: format!("新分区 {}", idx + 1),
            cols: 2,
            weight: 1.0,
            items: vec![AgentCardConfig::styled(
                "🎤 语音输入",
                "voice",
                "voice",
                "accent",
            )],
        });
        self.zone_sel = ZoneSel::Main(idx);
        self.card_idx = 0;
        true
    }

    pub fn delete_zone(&mut self, cfg: &mut AgentConfig) -> bool {
        self.commit_edit(cfg);
        let Some(profile) = cfg.profiles.get_mut(self.profile_idx) else {
            return false;
        };
        match self.zone_sel {
            ZoneSel::Left => {
                if profile.left_zone.items.is_empty() {
                    return false;
                }
                profile.left_zone.items.clear();
                self.card_idx = 0;
                self.list_scroll = 0;
                true
            }
            ZoneSel::Main(idx) => {
                if idx >= profile.zones.len() {
                    return false;
                }
                profile.zones.remove(idx);
                if profile.zones.is_empty() {
                    self.zone_sel = ZoneSel::Left;
                } else {
                    self.zone_sel = ZoneSel::Main(idx.min(profile.zones.len() - 1));
                }
                self.card_idx = 0;
                self.list_scroll = 0;
                true
            }
        }
    }

    pub fn add_profile(&mut self, cfg: &mut AgentConfig) -> bool {
        self.commit_edit(cfg);
        let copy = match cfg.profiles.get(self.profile_idx).cloned() {
            Some(base) => {
                let mut copy: AgentProfileConfig = base;
                copy.name = format!("{} 副本", copy.name);
                copy
            }
            None => AgentProfileConfig::default(),
        };
        cfg.profiles.push(copy);
        self.profile_idx = cfg.profiles.len() - 1;
        self.zone_sel = ZoneSel::Left;
        self.card_idx = 0;
        true
    }

    pub fn delete_profile(&mut self, cfg: &mut AgentConfig) -> bool {
        self.commit_edit(cfg);
        if cfg.profiles.len() <= 1 || self.profile_idx >= cfg.profiles.len() {
            return false;
        }
        cfg.profiles.remove(self.profile_idx);
        self.profile_idx = self.profile_idx.min(cfg.profiles.len() - 1);
        self.zone_sel = ZoneSel::Left;
        self.card_idx = 0;
        true
    }

    pub fn reset_current_profile(&mut self, cfg: &mut AgentConfig) -> bool {
        self.commit_edit(cfg);
        let Some(current) = cfg.profiles.get(self.profile_idx) else {
            return false;
        };
        let current_name = current.name.trim().to_ascii_lowercase();
        let defaults = AgentConfig::default().profiles;
        let chosen = defaults
            .iter()
            .find(|p| p.name.trim().eq_ignore_ascii_case(&current_name))
            .cloned()
            .or_else(|| {
                if current_name.contains("pi") || current_name.contains("claude") {
                    defaults.get(1).cloned()
                } else if current_name.contains("ide") {
                    defaults.get(2).cloned()
                } else {
                    defaults.first().cloned()
                }
            });
        let Some(reset) = chosen else {
            return false;
        };
        cfg.profiles[self.profile_idx] = reset;
        self.zone_sel = ZoneSel::Left;
        self.card_idx = 0;
        self.list_scroll = 0;
        self.editing = None;
        true
    }

    pub fn switch_profile(&mut self, cfg: &AgentConfig, delta: i32) -> bool {
        let len = cfg.profiles.len();
        if len <= 1 {
            return false;
        }
        let cur = self.profile_idx as i32;
        let next = (cur + delta).rem_euclid(len as i32) as usize;
        if next == self.profile_idx {
            return false;
        }
        self.profile_idx = next;
        self.zone_sel = ZoneSel::Left;
        self.card_idx = 0;
        self.list_scroll = 0;
        true
    }

    pub fn on_text_op(&mut self, op: TextOp, cfg: &mut AgentConfig) -> bool {
        let Some(ed) = &mut self.editing else {
            return false;
        };
        match op {
            TextOp::Push(s) => {
                if ed.buffer.len() < 512 {
                    ed.buffer.push_str(&s);
                    true
                } else {
                    false
                }
            }
            TextOp::Backspace => {
                ed.buffer.pop();
                true
            }
            TextOp::Finish => {
                self.commit_edit(cfg)
            }
        }
    }
}

#[derive(Debug, Clone)]
pub enum TextOp {
    Push(String),
    Backspace,
    Finish,
}

fn rect_contains(x: f64, y: f64, r: (f64, f64, f64, f64)) -> bool {
    x >= r.0 && x <= r.0 + r.2 && y >= r.1 && y <= r.1 + r.3
}

impl ConfigUiLayout {
    pub fn compute(
        cfg: &AgentConfig,
        state: &ConfigUiState,
        pad_layout: &AgentPadLayout,
    ) -> Self {
        let width = pad_layout.width as f64;
        let height = pad_layout.height as f64;
        let s = pad_layout.scale.clamp(0.55, 1.90) as f64;
        let header_h = pad_layout.header_h;
        let pad_x = (10.0 * s).round().max(6.0);
        let content_x = pad_x;
        let content_y = header_h + (5.0 * s).round().max(3.0);
        let content_w = (width - pad_x * 2.0).max(180.0);
        let bottom_skirt = (15.0 * s).round().max(13.0);
        let content_bottom = (height - bottom_skirt).max(content_y + 80.0);

        let gap = (5.0 * s).clamp(3.0, 8.0);

        // 1. 语音快捷键与触发模式行
        let voice_row_y = content_y;
        let voice_row_h = (30.0 * s).clamp(22.0, 44.0);
        let voice_label_w = (44.0 * s).clamp(34.0, 72.0);
        let voice_label_rect = (content_x, voice_row_y, voice_label_w, voice_row_h);
        let btns_x = content_x + voice_label_w + gap;
        let btns_w = (content_x + content_w - btns_x).max(80.0);
        let count = VOICE_KEY_PRESETS.len() + 2;
        let btn_gap = (3.0 * s).clamp(2.0, 5.0);
        let btn_w = ((btns_w - btn_gap * ((count - 1) as f64)) / (count as f64)).max(16.0);
        let btn_h = (voice_row_h - 4.0).max(14.0);
        let btn_y = voice_row_y + 2.0;
        let voice_mode_rect = (btns_x, btn_y, btn_w, btn_h);
        let mut voice_buttons = Vec::new();
        for i in 0..VOICE_KEY_PRESETS.len() {
            let bx = btns_x + ((i + 1) as f64) * (btn_w + btn_gap);
            voice_buttons.push((i, (bx, btn_y, btn_w, btn_h)));
        }
        let custom_x = btns_x + ((VOICE_KEY_PRESETS.len() + 1) as f64) * (btn_w + btn_gap);
        let voice_custom_rect = (custom_x, btn_y, btn_w, btn_h);

        // 2. 主内容分栏
        let main_y = voice_row_y + voice_row_h + gap;
        let left_w = ((content_w - gap) * 0.43).round().max(130.0);
        let right_x = content_x + left_w + gap;
        let right_w = (content_x + content_w - right_x).max(140.0);
        let left_x = content_x;

        // 3. 左侧：预设行
        let profile_row_h = (28.0 * s).clamp(20.0, 40.0);
        let profile_y = main_y;
        let small_btn_w = (profile_row_h * 0.95).min(left_w * 0.16).max(18.0);
        let add_del_w = (profile_row_h * 1.15).min(left_w * 0.19).max(20.0);
        let prev_profile = (left_x, profile_y, small_btn_w, profile_row_h);
        let mut cur_x = left_x + small_btn_w + 2.0;
        let add_profile = (left_x + left_w - add_del_w, profile_y, add_del_w, profile_row_h);
        let del_profile = (
            left_x + left_w - add_del_w * 2.0 - 2.0,
            profile_y,
            add_del_w,
            profile_row_h,
        );
        let next_profile_w = small_btn_w;
        // 名称在最右按钮组左侧
        let name_x = cur_x;
        let name_right = left_x + left_w - add_del_w * 2.0 - 2.0 - 2.0;
        let name_w = (name_right - name_x - next_profile_w - 2.0).max(20.0);
        let profile_name_rect = (name_x, profile_y, name_w, profile_row_h);
        let next_profile = (name_x + name_w + 2.0, profile_y, next_profile_w, profile_row_h);
        let _ = &mut cur_x;

        // 4. 左侧：分区行
        let zone_row_h = (25.0 * s).clamp(18.0, 36.0);
        let zone_y = profile_y + profile_row_h + gap;
        let zone_small = (34.0 * s).clamp(26.0, 48.0);
        let add_zone = (left_x + left_w - zone_small, zone_y, zone_small, zone_row_h);
        let del_zone = (
            left_x + left_w - zone_small * 2.0 - 2.0,
            zone_y,
            zone_small,
            zone_row_h,
        );
        let profile = cfg.profiles.get(state.profile_idx);
        let mut zone_list: Vec<(ZoneSel, String)> = vec![(ZoneSel::Left, "左区".into())];
        if let Some(p) = profile {
            for (i, z) in p.zones.iter().enumerate() {
                let label = if z.title.trim().is_empty() {
                    format!("主{}", i + 1)
                } else {
                    z.title.chars().take(4).collect()
                };
                zone_list.push((ZoneSel::Main(i), label));
            }
        }
        let z_avail = (left_x + left_w - zone_small * 2.0 - 2.0 - 3.0 - left_x).max(60.0);
        let z_gap = 2.5;
        let z_count = zone_list.len().max(1) as f64;
        let z_w = ((z_avail - z_gap * (z_count - 1.0)) / z_count).max(18.0);
        let mut zone_buttons = Vec::new();
        for (i, (sel, label)) in zone_list.into_iter().enumerate() {
            let zx = left_x + (i as f64) * (z_w + z_gap);
            let zr = (zx, zone_y, z_w, zone_row_h);
            let _ = label;
            zone_buttons.push((sel, zr));
        }

        // 5. 左侧：卡片列表与底部移动/增删工具条
        let card_list_y = zone_y + zone_row_h + gap;
        let card_footer_h = (24.0 * s).clamp(18.0, 34.0);
        let card_footer_y = content_bottom - card_footer_h;
        let card_list_h = (card_footer_y - gap - card_list_y).max(24.0);
        let card_list_header_h = (15.0 * s).clamp(10.0, 22.0);
        let card_row_h = (24.0 * s).clamp(18.0, 34.0);
        let card_gap = (2.5 * s).clamp(1.5, 4.0);
        let list_body_h = (card_list_h - card_list_header_h).max(12.0);
        let visible_count =
            (((list_body_h + card_gap) / (card_row_h + card_gap)).floor() as usize).max(1);
        let item_count = state.selected_zone(cfg).map(|z| z.items.len()).unwrap_or(0);
        let scroll = state.list_scroll.min(item_count.saturating_sub(1));
        let start = if item_count > visible_count {
            scroll.min(item_count - visible_count)
        } else {
            0
        };
        let end = (start + visible_count).min(item_count);
        let mut card_rects = Vec::new();
        for idx in start..end {
            let ry = card_list_y
                + card_list_header_h
                + ((idx - start) as f64) * (card_row_h + card_gap);
            card_rects.push((idx, (left_x, ry, left_w, card_row_h)));
        }
        let foot_gap = 2.5;
        let foot_w = ((left_w - foot_gap * 4.0) / 5.0).max(18.0);
        let add_card = (left_x, card_footer_y, foot_w, card_footer_h);
        let del_card = (left_x + (foot_w + foot_gap), card_footer_y, foot_w, card_footer_h);
        let del_row = (left_x + (foot_w + foot_gap) * 2.0, card_footer_y, foot_w, card_footer_h);
        let card_up = (left_x + (foot_w + foot_gap) * 3.0, card_footer_y, foot_w, card_footer_h);
        let card_down = (left_x + (foot_w + foot_gap) * 4.0, card_footer_y, foot_w, card_footer_h);

        // 6. 右侧：属性编辑区
        let panel_x = right_x;
        let panel_w = right_w;
        let inner_pad = (5.0 * s).clamp(3.0, 8.0);
        let fx = panel_x + inner_pad;
        let fw = (panel_w - inner_pad * 2.0).max(80.0);
        let field_h = (28.0 * s).clamp(20.0, 38.0);
        let mut field_rects = Vec::new();
        let mut fy = main_y + inner_pad;
        for field in [
            ConfigField::ZoneTitle,
            ConfigField::Label,
            ConfigField::Sub,
            ConfigField::Action,
        ] {
            field_rects.push((field, (fx, fy, fw, field_h)));
            fy += field_h + gap;
        }
        // 动作预设
        let chip_h = (23.0 * s).clamp(17.0, 33.0);
        let mut action_preset_rects = Vec::new();
        let a_gap = (3.0 * s).clamp(2.0, 5.0);
        let a_n = ACTION_PRESETS.len() as f64;
        let a_w = ((fw - a_gap * (a_n - 1.0)) / a_n).max(16.0);
        for i in 0..ACTION_PRESETS.len() {
            let ax = fx + (i as f64) * (a_w + a_gap);
            action_preset_rects.push((i, (ax, fy, a_w, chip_h)));
        }
        fy += chip_h + gap;
        // 样式
        let mut style_rects = Vec::new();
        let st_n = CARD_STYLES.len() as f64;
        let st_w = ((fw - a_gap * (st_n - 1.0)) / st_n).max(16.0);
        for i in 0..CARD_STYLES.len() {
            let sx = fx + (i as f64) * (st_w + a_gap);
            style_rects.push((i, (sx, fy, st_w, chip_h)));
        }
        fy += chip_h + gap;
        // 参数：跨列 / 行高 / 连发
        let params_y = fy;
        let param_h = (25.0 * s).clamp(18.0, 36.0);
        let p_gap = (4.0 * s).clamp(2.0, 6.0);
        let group_w = ((fw - p_gap * 2.0) / 3.0).max(40.0);
        let small = (group_w * 0.26).clamp(14.0, 26.0);
        let span_minus = (fx, fy, small, param_h);
        let span_plus = (fx + group_w - small, fy, small, param_h);
        let wx = fx + group_w + p_gap;
        let weight_minus = (wx, fy, small, param_h);
        let weight_plus = (wx + group_w - small, fy, small, param_h);
        let rx = fx + (group_w + p_gap) * 2.0;
        let repeat_toggle = (rx, fy, group_w, param_h);

        let done_h = (26.0 * s).clamp(20.0, 36.0);
        let undo_w = (fw * 0.20).clamp(36.0 * s, 80.0 * s);
        let reset_w = (fw * 0.28).clamp(52.0 * s, 116.0 * s);
        let btn_gap = gap.max(3.0);
        let undo_btn = (fx, content_bottom - done_h, undo_w, done_h);
        let reset_profile_btn = (
            fx + undo_w + btn_gap,
            content_bottom - done_h,
            reset_w,
            done_h,
        );
        let done_btn = (
            fx + undo_w + btn_gap + reset_w + btn_gap,
            content_bottom - done_h,
            (fw - undo_w - reset_w - btn_gap * 2.0).max(40.0),
            done_h,
        );

        Self {
            width,
            height,
            scale: s,
            header_h,
            content_x,
            content_y,
            content_w,
            content_bottom,
            voice_row_y,
            voice_row_h,
            voice_label_rect,
            voice_mode_rect,
            voice_buttons,
            voice_custom_rect,
            main_y,
            left_x,
            left_w,
            right_x,
            right_w,
            prev_profile,
            profile_name_rect,
            next_profile,
            add_profile,
            del_profile,
            zone_buttons,
            add_zone,
            del_zone,
            card_rects,
            card_list_y,
            card_list_h,
            card_list_header_h,
            add_card,
            del_card,
            del_row,
            card_up,
            card_down,
            field_rects,
            action_preset_rects,
            style_rects,
            span_minus,
            span_plus,
            weight_minus,
            weight_plus,
            repeat_toggle,
            params_y,
            undo_btn,
            reset_profile_btn,
            done_btn,
            card_footer_y,
        }
    }

    pub fn hit_test(&self, lx: f64, ly: f64) -> ConfigHit {
        if rect_contains(lx, ly, self.voice_mode_rect) {
            return ConfigHit::VoiceModeToggle;
        }
        for (i, r) in &self.voice_buttons {
            if rect_contains(lx, ly, *r) {
                return ConfigHit::VoicePreset(*i);
            }
        }
        if rect_contains(lx, ly, self.voice_custom_rect) {
            return ConfigHit::VoiceCustom;
        }
        if rect_contains(lx, ly, self.prev_profile) {
            return ConfigHit::PrevProfile;
        }
        if rect_contains(lx, ly, self.next_profile) {
            return ConfigHit::NextProfile;
        }
        if rect_contains(lx, ly, self.profile_name_rect) {
            return ConfigHit::ProfileName;
        }
        if rect_contains(lx, ly, self.add_profile) {
            return ConfigHit::AddProfile;
        }
        if rect_contains(lx, ly, self.del_profile) {
            return ConfigHit::DelProfile;
        }
        for (sel, r) in &self.zone_buttons {
            if rect_contains(lx, ly, *r) {
                return ConfigHit::Zone(*sel);
            }
        }
        if rect_contains(lx, ly, self.add_zone) {
            return ConfigHit::AddZone;
        }
        if rect_contains(lx, ly, self.del_zone) {
            return ConfigHit::DelZone;
        }
        for (idx, r) in &self.card_rects {
            if rect_contains(lx, ly, *r) {
                return ConfigHit::Card(*idx);
            }
        }
        if rect_contains(lx, ly, self.add_card) {
            return ConfigHit::AddCard;
        }
        if rect_contains(lx, ly, self.del_card) {
            return ConfigHit::DelCard;
        }
        if rect_contains(lx, ly, self.del_row) {
            return ConfigHit::DelRow;
        }
        if rect_contains(lx, ly, self.card_up) {
            return ConfigHit::CardUp;
        }
        if rect_contains(lx, ly, self.card_down) {
            return ConfigHit::CardDown;
        }
        for (field, r) in &self.field_rects {
            if rect_contains(lx, ly, *r) {
                return ConfigHit::Field(*field);
            }
        }
        for (i, r) in &self.action_preset_rects {
            if rect_contains(lx, ly, *r) {
                return ConfigHit::ActionPreset(*i);
            }
        }
        for (i, r) in &self.style_rects {
            if rect_contains(lx, ly, *r) {
                return ConfigHit::Style(*i);
            }
        }
        if rect_contains(lx, ly, self.span_minus) {
            return ConfigHit::SpanDelta(-1);
        }
        if rect_contains(lx, ly, self.span_plus) {
            return ConfigHit::SpanDelta(1);
        }
        if rect_contains(lx, ly, self.weight_minus) {
            return ConfigHit::WeightDelta(-1);
        }
        if rect_contains(lx, ly, self.weight_plus) {
            return ConfigHit::WeightDelta(1);
        }
        if rect_contains(lx, ly, self.repeat_toggle) {
            return ConfigHit::RepeatToggle;
        }
        if rect_contains(lx, ly, self.undo_btn) {
            return ConfigHit::Undo;
        }
        if rect_contains(lx, ly, self.reset_profile_btn) {
            return ConfigHit::ResetProfile;
        }
        if rect_contains(lx, ly, self.done_btn) {
            return ConfigHit::Done;
        }
        ConfigHit::Background
    }

}

/// 应用某个配置点击；返回配置是否发生变化，以及是否需要打开/关闭文本输入键盘
pub struct ConfigActionResult {
    pub changed: bool,
    pub close: bool,
    pub start_edit: Option<ConfigField>,
    pub finish_edit: bool,
}

impl Default for ConfigActionResult {
    fn default() -> Self {
        Self {
            changed: false,
            close: false,
            start_edit: None,
            finish_edit: false,
        }
    }
}

pub fn apply_config_hit(
    hit: ConfigHit,
    cfg: &mut AgentConfig,
    state: &mut ConfigUiState,
) -> ConfigActionResult {
    let mut res = ConfigActionResult::default();
    if matches!(
        hit,
        ConfigHit::DelCard
            | ConfigHit::DelRow
            | ConfigHit::DelZone
            | ConfigHit::DelProfile
            | ConfigHit::ResetProfile
    ) {
        state.undo_snapshot = Some((cfg.clone(), state.profile_idx, state.zone_sel, state.card_idx));
    }
    match hit {
        ConfigHit::VoicePreset(i) => {
            res.changed |= state.commit_edit(cfg);
            if let Some((key, _)) = VOICE_KEY_PRESETS.get(i) {
                if cfg.voice_key != *key {
                    cfg.voice_key = (*key).to_string();
                    res.changed = true;
                }
            }
        }
        ConfigHit::VoiceCustom => {
            res.start_edit = Some(ConfigField::VoiceKey);
        }
        ConfigHit::VoiceModeToggle => {
            res.changed |= state.commit_edit(cfg);
            cfg.voice_mode = if cfg.voice_mode.eq_ignore_ascii_case("tap") {
                "hold".into()
            } else {
                "tap".into()
            };
            res.changed = true;
        }
        ConfigHit::PrevProfile => {
            res.changed |= state.commit_edit(cfg);
            res.changed |= state.switch_profile(cfg, -1);
        }
        ConfigHit::NextProfile => {
            res.changed |= state.commit_edit(cfg);
            res.changed |= state.switch_profile(cfg, 1);
        }
        ConfigHit::ProfileName => {
            res.start_edit = Some(ConfigField::ProfileName);
        }
        ConfigHit::AddProfile => {
            res.changed |= state.add_profile(cfg);
        }
        ConfigHit::DelProfile => {
            res.changed |= state.delete_profile(cfg);
        }
        ConfigHit::Zone(sel) => {
            res.changed |= state.commit_edit(cfg);
            if state.zone_sel != sel {
                state.zone_sel = sel;
                state.card_idx = 0;
                state.list_scroll = 0;
                res.changed = true;
            }
        }
        ConfigHit::AddZone => {
            res.changed |= state.add_zone(cfg);
        }
        ConfigHit::DelZone => {
            res.changed |= state.delete_zone(cfg);
        }
        ConfigHit::Card(idx) => {
            res.changed |= state.commit_edit(cfg);
            if state.card_idx != idx {
                state.card_idx = idx;
                res.changed = true;
            }
        }
        ConfigHit::AddCard => {
            res.changed |= state.add_card(cfg);
        }
        ConfigHit::DelCard => {
            res.changed |= state.delete_card(cfg);
        }
        ConfigHit::DelRow => {
            res.changed |= state.delete_row(cfg);
        }
        ConfigHit::CardUp => {
            res.changed |= state.move_card(cfg, -1);
        }
        ConfigHit::CardDown => {
            res.changed |= state.move_card(cfg, 1);
        }
        ConfigHit::Field(field) => {
            res.start_edit = Some(field);
        }
        ConfigHit::Style(i) => {
            if let Some((style, _)) = CARD_STYLES.get(i) {
                res.changed |= state.update_card_by(cfg, |c| c.style = (*style).to_string());
            }
        }
        ConfigHit::ActionPreset(i) => {
            if let Some((_, action)) = ACTION_PRESETS.get(i) {
                res.changed |=
                    state.update_card_by(cfg, |c| c.action = (*action).to_string());
            }
        }
        ConfigHit::SpanDelta(d) => {
            let cols = state
                .selected_zone(cfg)
                .map(|z| z.cols.clamp(1, 8))
                .unwrap_or(1);
            res.changed |= state.update_card_by(cfg, |c| {
                let next = (c.span as i32 + d).clamp(1, cols as i32) as u32;
                c.span = next;
            });
        }
        ConfigHit::WeightDelta(d) => {
            res.changed |= state.update_card_by(cfg, |c| {
                let next = ((c.row_weight + d as f32 * 0.15).clamp(0.55, 3.5) * 100.0).round()
                    / 100.0;
                c.row_weight = next;
            });
        }
        ConfigHit::RepeatToggle => {
            res.changed |= state.update_card_by(cfg, |c| c.repeatable = !c.repeatable);
        }
        ConfigHit::Undo => {
            if let Some((old_cfg, pidx, zsel, cidx)) = state.undo_snapshot.take() {
                *cfg = old_cfg;
                state.profile_idx = pidx;
                state.zone_sel = zsel;
                state.card_idx = cidx;
                state.list_scroll = 0;
                state.editing = None;
                state.ensure_indices(cfg);
                res.changed = true;
            }
        }
        ConfigHit::ResetProfile => {
            res.changed |= state.reset_current_profile(cfg);
        }
        ConfigHit::Done => {
            res.changed |= state.commit_edit(cfg);
            res.finish_edit = true;
            res.close = true;
        }
        ConfigHit::Background => {}
    }
    if let Some(field) = res.start_edit {
        res.changed |= state.commit_edit(cfg);
        let value = state.field_value(cfg, field);
        state.editing = Some(ConfigEdit { field, buffer: value });
        res.finish_edit = false;
    }
    res
}

pub const SAVED_FLASH: Duration = Duration::from_millis(900);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_pad::AgentPadLayout;

    #[test]
    fn config_layout_hits_all_controls_and_applies_voice_and_card_edits() {
        let mut cfg = AgentConfig::default();
        let pad = AgentPadLayout::compute(&cfg, 1.0, 0, true, true);
        let mut state = ConfigUiState::new(0, 1.0);
        let layout = ConfigUiLayout::compute(&cfg, &state, &pad);

        assert_eq!(
            layout.hit_test(
                layout.voice_buttons[1].1 .0 + 4.0,
                layout.voice_buttons[1].1 .1 + 4.0
            ),
            ConfigHit::VoicePreset(1)
        );
        let res = apply_config_hit(ConfigHit::VoicePreset(1), &mut cfg, &mut state);
        assert!(res.changed);
        assert_eq!(cfg.voice_key, "RIGHTSUPER");

        // 编辑当前卡片标签并提交
        let res = apply_config_hit(ConfigHit::Field(ConfigField::Label), &mut cfg, &mut state);
        assert!(res.start_edit.is_some());
        assert!(state.editing.is_some());
        state.on_text_op(TextOp::Backspace, &mut cfg);
        state.on_text_op(TextOp::Push("X".into()), &mut cfg);
        state.on_text_op(TextOp::Finish, &mut cfg);
        assert!(state.editing.is_none());
        assert!(state.selected_card(&cfg).unwrap().label.ends_with('X'));

        // 新增卡片并切换样式/动作
        let before = state.selected_zone(&cfg).unwrap().items.len();
        apply_config_hit(ConfigHit::AddCard, &mut cfg, &mut state);
        assert_eq!(state.selected_zone(&cfg).unwrap().items.len(), before + 1);
        apply_config_hit(ConfigHit::Style(3), &mut cfg, &mut state);
        apply_config_hit(ConfigHit::ActionPreset(0), &mut cfg, &mut state);
        let card = state.selected_card(&cfg).unwrap();
        assert_eq!(card.style, "success");
        assert_eq!(card.action, "voice");
    }

    #[test]
    fn config_delete_row_and_delete_whole_zone_work() {
        let mut cfg = AgentConfig::default();
        let pad = AgentPadLayout::compute(&cfg, 1.15, 0, true, true);
        let mut state = ConfigUiState::new(0, 1.0);
        // 切到“斜杠技能”分区，第一行有 5 张卡片（含 /new 开启新会话）
        state.zone_sel = ZoneSel::Main(1);
        state.card_idx = 1;
        let before = state.selected_zone(&cfg).unwrap().items.len();
        let layout = ConfigUiLayout::compute(&cfg, &state, &pad);
        let dr = layout.del_row;
        assert_eq!(layout.hit_test(dr.0 + 4.0, dr.1 + 4.0), ConfigHit::DelRow);
        apply_config_hit(ConfigHit::DelRow, &mut cfg, &mut state);
        assert_eq!(state.selected_zone(&cfg).unwrap().items.len(), before - 5);

        // 删除整个输入区（主分区）以及清空左侧输入区
        let zones_before = cfg.profiles[0].zones.len();
        apply_config_hit(ConfigHit::DelZone, &mut cfg, &mut state);
        assert_eq!(cfg.profiles[0].zones.len(), zones_before - 1);

        state.zone_sel = ZoneSel::Left;
        let left_before = cfg.profiles[0].left_zone.items.len();
        assert!(left_before > 0);
        apply_config_hit(ConfigHit::DelZone, &mut cfg, &mut state);
        assert!(cfg.profiles[0].left_zone.items.is_empty());

        // 一次撤销即可恢复被误删的整个左区内容
        let res = apply_config_hit(ConfigHit::Undo, &mut cfg, &mut state);
        assert!(res.changed);
        assert_eq!(cfg.profiles[0].left_zone.items.len(), left_before);
    }

    #[test]
    fn config_reset_preset_restores_defaults_and_can_be_undone() {
        let mut cfg = AgentConfig::default();
        let mut state = ConfigUiState::new(0, 1.0);
        cfg.profiles[0].left_zone.items.clear();
        cfg.profiles[0].name = "AGY".into();
        let res = apply_config_hit(ConfigHit::ResetProfile, &mut cfg, &mut state);
        assert!(res.changed);
        assert!(cfg.profiles[0].left_zone.items.len() >= 5);
        assert!(cfg.profiles[0]
            .left_zone
            .items
            .iter()
            .any(|c| c.action == "key:CTRL+C"));
        let res = apply_config_hit(ConfigHit::Undo, &mut cfg, &mut state);
        assert!(res.changed);
        assert!(cfg.profiles[0].left_zone.items.is_empty());
    }

    #[test]
    fn config_layout_adds_and_removes_zones_and_profiles() {
        let mut cfg = AgentConfig::default();
        let pad = AgentPadLayout::compute(&cfg, 1.15, 0, true, true);
        let mut state = ConfigUiState::new(0, 1.0);
        let zones_before = cfg.profiles[0].zones.len();
        apply_config_hit(ConfigHit::AddZone, &mut cfg, &mut state);
        assert_eq!(cfg.profiles[0].zones.len(), zones_before + 1);
        assert_eq!(state.zone_sel, ZoneSel::Main(zones_before));
        apply_config_hit(ConfigHit::DelZone, &mut cfg, &mut state);
        assert_eq!(cfg.profiles[0].zones.len(), zones_before);

        let profiles_before = cfg.profiles.len();
        apply_config_hit(ConfigHit::AddProfile, &mut cfg, &mut state);
        assert_eq!(cfg.profiles.len(), profiles_before + 1);
        apply_config_hit(ConfigHit::DelProfile, &mut cfg, &mut state);
        assert_eq!(cfg.profiles.len(), profiles_before);

        let layout = ConfigUiLayout::compute(&cfg, &state, &pad);
        assert!(layout
            .hit_test(layout.done_btn.0 + 4.0, layout.done_btn.1 + 4.0)
            == ConfigHit::Done);
    }
}
