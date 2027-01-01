use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::input::{KEY_BACKSPACE, KEY_ENTER};
use crate::keyboard::StickyState;
use crate::t9_dict::{
    ascii_letter_to_t9, global_t9_dict, t9_digit_letters, T9Dictionary,
};

/// 统计语言模型单次发射词归一化常数（对应语料总词频 ~10^8.8，确保单词优先于拆碎单字）
const WORD_EMIT_COST: i32 = 11_150;
const TAIL_PREFIX_BASE_PENALTY: i32 = 380;
const TAIL_PREFIX_CHAR_PENALTY: i32 = 135;
const ABBR_PENALTY: i32 = 1_580;
const EXPLICIT_SEP_ABBR_PENALTY: i32 = 620;
const MULTITAP_TIMEOUT: Duration = Duration::from_millis(520);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum T9SubMode {
    ZhT9,
    EnT9,
    Num123,
    Symbols,
}

impl T9SubMode {
    #[allow(dead_code)]
    pub fn badge_label(self) -> &'static str {
        match self {
            Self::ZhT9 => "中文",
            Self::EnT9 => "英文",
            Self::Num123 => "123",
            Self::Symbols => "符号",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum T9Token {
    /// 九宫格数字键 `2..=9`
    Digit(u8),
    /// 长按滑选或筛选锁定的精确小写字母 `'a'..='z'`（`'v'` 兼容 `'ü'`）
    ExactLetter(u8),
    /// 手动音节切分符 `'`
    Sep,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct T9Candidate {
    pub text: String,
    /// 点选该候选后从当前剩余 `tokens` 头部消耗的 token 数量（`>= tokens.len()` 表示整句完成）
    pub consumed_tokens: usize,
    /// 该候选对应的音节 ID 序列（用于写入个人自学习词典）
    pub syllable_ids: Vec<u16>,
    pub is_full_sentence: bool,
    pub score: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinyinFilter {
    pub label: String,
    /// 中文态为 `Some(syllable_id)`；英文态为 `None`（按 `label` 锁定字母前缀）
    pub syllable_id: Option<u16>,
    pub token_span: usize,
}

#[derive(Debug, Clone)]
struct PinnedSyllable {
    start: usize,
    end: usize,
    syllable_id: u16,
}

#[derive(Debug, Clone)]
struct CommittedSegment {
    text: String,
    consumed: Vec<T9Token>,
    syllable_ids: Vec<u16>,
    saved_pins: Vec<PinnedSyllable>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum T9Output {
    None,
    /// 向目标窗口（或内部配置框）提交已定稿纯文本，零按键泄漏
    CommitText(String),
    /// 仅在组字缓冲完全空闲时透传控制按键（如 `KEY_BACKSPACE` / `KEY_ENTER`）
    ForwardKey(u32),
}

#[derive(Debug, Clone)]
struct UserWordRecord {
    word: String,
    syllables: Vec<u16>,
    count: u32,
    last_seq: u64,
}

/// 轻量级用户词频与自造词持久化词典（`~/.local/state/gesturegear/t9_user.tsv`）
#[derive(Debug, Clone, Default)]
pub struct UserT9Dict {
    records: Vec<UserWordRecord>,
    by_first_syl: HashMap<u16, Vec<usize>>,
    by_word: HashMap<String, (u32, u64)>,
    seq_counter: u64,
    path: Option<PathBuf>,
}

impl UserT9Dict {
    pub fn load_default() -> Self {
        let path = Self::default_path();
        let mut dict = Self {
            path: Some(path.clone()),
            ..Default::default()
        };
        if let Ok(content) = fs::read_to_string(&path) {
            dict.parse_tsv(&content);
        }
        dict
    }

    #[allow(dead_code)]
    pub fn new_in_memory() -> Self {
        Self::default()
    }

    fn default_path() -> PathBuf {
        if let Ok(xdg) = env::var("XDG_STATE_HOME") {
            if !xdg.trim().is_empty() {
                return PathBuf::from(xdg).join("gesturegear").join("t9_user.tsv");
            }
        }
        if let Ok(home) = env::var("HOME") {
            return PathBuf::from(home)
                .join(".local")
                .join("state")
                .join("gesturegear")
                .join("t9_user.tsv");
        }
        PathBuf::from("/tmp/gesturegear-t9-user.tsv")
    }

    fn parse_tsv(&mut self, content: &str) {
        for line in content.lines() {
            let parts: Vec<&str> = line.trim().split('\t').collect();
            if parts.len() < 4 {
                continue;
            }
            let word = parts[0].trim();
            if word.is_empty() {
                continue;
            }
            let mut syls = Vec::new();
            for tok in parts[1].split(',') {
                if let Ok(id) = tok.trim().parse::<u16>() {
                    syls.push(id);
                }
            }
            if syls.is_empty() {
                continue;
            }
            let count = parts[2].parse::<u32>().unwrap_or(1).max(1);
            let last_seq = parts[3].parse::<u64>().unwrap_or(1);
            self.seq_counter = self.seq_counter.max(last_seq);
            self.insert_or_update_mem(word.to_string(), syls, count, last_seq);
        }
    }

    fn insert_or_update_mem(
        &mut self,
        word: String,
        syllables: Vec<u16>,
        count: u32,
        last_seq: u64,
    ) {
        if let Some(rec) = self
            .records
            .iter_mut()
            .find(|r| r.word == word && r.syllables == syllables)
        {
            rec.count = count;
            rec.last_seq = last_seq;
        } else {
            let idx = self.records.len();
            let first = syllables[0];
            self.records.push(UserWordRecord {
                word: word.clone(),
                syllables,
                count,
                last_seq,
            });
            self.by_first_syl.entry(first).or_default().push(idx);
        }
        let entry = self.by_word.entry(word).or_insert((0, 0));
        entry.0 = entry.0.max(count);
        entry.1 = entry.1.max(last_seq);
    }

    pub fn record_commit(&mut self, word: &str, syllables: &[u16]) {
        let char_len = word.chars().count();
        if word.is_empty() || syllables.is_empty() || char_len > 8 {
            return;
        }
        self.seq_counter = self.seq_counter.saturating_add(1);
        let seq = self.seq_counter;

        let new_count = self
            .records
            .iter()
            .find(|r| r.word == word && r.syllables == syllables)
            .map(|r| r.count.saturating_add(1))
            .unwrap_or(1);

        self.insert_or_update_mem(word.to_string(), syllables.to_vec(), new_count, seq);
        self.save_quietly();
    }

    pub fn boost_for_word(&self, word: &str) -> i32 {
        let Some(&(count, last_seq)) = self.by_word.get(word) else {
            return 0;
        };
        let freq_boost = 720 + ((count as f32).ln_1p() * 340.0) as i32;
        let age = self.seq_counter.saturating_sub(last_seq);
        let recency_boost = if age <= 8 {
            780
        } else if age <= 32 {
            420
        } else if age <= 128 {
            180
        } else {
            0
        };
        (freq_boost + recency_boost).min(2_900)
    }

    fn save_quietly(&mut self) {
        let Some(ref path) = self.path else {
            return;
        };
        if self.records.len() > 1600 {
            self.records.sort_by(|a, b| {
                b.count
                    .cmp(&a.count)
                    .then_with(|| b.last_seq.cmp(&a.last_seq))
            });
            self.records.truncate(1200);
            self.by_first_syl.clear();
            self.by_word.clear();
            for (idx, r) in self.records.iter().enumerate() {
                if let Some(&first) = r.syllables.first() {
                    self.by_first_syl.entry(first).or_default().push(idx);
                }
                self.by_word
                    .insert(r.word.clone(), (r.count, r.last_seq));
            }
        }

        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let mut out = String::with_capacity(self.records.len() * 32);
        for r in &self.records {
            let syl_str = r
                .syllables
                .iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>()
                .join(",");
            out.push_str(&format!(
                "{}\t{}\t{}\t{}\n",
                r.word, syl_str, r.count, r.last_seq
            ));
        }
        let _ = fs::write(path, out);
    }
}

pub const ZH_IDLE_LEFT_PUNCT: [&str; 4] = ["，", "。", "？", "！"];
pub const EN_IDLE_LEFT_PUNCT: [&str; 3] = [",", ".", "/"];
pub const KEY1_ZH_PUNCT_LIST: [&str; 12] = [
    "，", "。", "？", "！", "、", "：", "；", "…", "～", "·", "@", "/",
];
pub const KEY1_EN_PUNCT_LIST: [&str; 12] = [
    ".", ",", "?", "!", "/", "@", "-", "_", ":", ";", "'", "\"",
];

pub const SYMBOL_CATEGORIES: [(&str, &[&str]); 4] = [
    (
        "中文",
        &[
            "，", "。", "？", "！", "、", "：", "；", "…", "—", "～", "·", "“", "”", "‘", "’",
            "（", "）", "【", "】", "《", "》", "「", "」", "￥", "%",
        ],
    ),
    (
        "英文",
        &[
            ",", ".", "?", "!", ":", ";", "'", "\"", "@", "#", "$", "%", "&", "*", "+", "-", "_",
            "=", "/", "\\", "|", "~", "`", "^", "<",
        ],
    ),
    (
        "代码",
        &[
            "(", ")", "[", "]", "{", "}", "<", ">", "=>", "->", "::", "//", "/*", "*/", "!=",
            "==", ">=", "<=", "&&", "||", "`", "```", "$", "~/", "../",
        ],
    ),
    (
        "序号",
        &[
            "1.", "2.", "3.", "4.", "•", "✓", "✕", "→", "←", "↑", "↓", "★", "⚡", "⌘", "⌥", "⇧",
            "⌃", "©", "®", "°", "±", "×", "÷", "≈", "≠",
        ],
    ),
];

#[derive(Debug, Clone)]
struct SylEdge {
    end: usize,
    syllable_id: u16,
    penalty: i32,
    is_abbr: bool,
}

#[derive(Debug, Clone)]
struct WordArc {
    end: usize,
    text: String,
    syllable_ids: Vec<u16>,
    /// 单步词发射对数似然得分（负数，越大越优）
    emit_logp: i32,
    /// 候选词在前缀列表中的排序权重（正数，越大越优）
    rank_score: i32,
    has_abbr: bool,
}

pub struct T9Engine {
    pub sub_mode: T9SubMode,
    /// 切入 `123` 或 `符号` 前的主语言模式（方便点返回切回中文或英文）
    pub primary_lang: T9SubMode,
    /// 英文态下是否启用 `[拼字母]` 经典同键快连按子开关
    pub en_multitap: bool,
    pub shift_state: StickyState,
    last_shift_tap: Option<Instant>,
    pub symbol_cat_idx: usize,
    pub symbol_page: usize,
    pub expanded_candidates: bool,
    pub candidate_scroll_offset: usize,
    pub filter_scroll_offset: usize,

    tokens: Vec<T9Token>,
    pinned_steps: Vec<PinnedSyllable>,
    committed_segments: Vec<CommittedSegment>,
    /// 上一次完整上屏的词（用于跨句首词 Bigram 联想微调）
    last_committed_word: String,

    /// 点按 `1 (标点)` 进入的快捷标点快选态（再按 `1` 循环切换，按 `2..=9` 自动先上屏当前标点再开始打字）
    punct_cycle_idx: Option<usize>,
    /// 英文 `[拼字母]` 连按暂存态：`(digit, cycle_idx, pressed_at)`
    multitap_pending: Option<(u8, usize, Instant)>,

    pub candidates: Vec<T9Candidate>,
    pub filters: Vec<PinyinFilter>,
    pub preedit_display: String,
    pub user_dict: UserT9Dict,
    /// 外部处于密码框 / SecureEventInput 安全态时禁止写入个人词库 `t9_user.tsv` 与记忆上屏词
    pub suppress_user_dict_learning: bool,
}

impl T9Engine {
    pub fn new() -> Self {
        Self::with_user_dict(UserT9Dict::load_default())
    }

    pub fn with_user_dict(user_dict: UserT9Dict) -> Self {
        Self {
            sub_mode: T9SubMode::ZhT9,
            primary_lang: T9SubMode::ZhT9,
            en_multitap: false,
            shift_state: StickyState::Off,
            last_shift_tap: None,
            symbol_cat_idx: 0,
            symbol_page: 0,
            expanded_candidates: false,
            candidate_scroll_offset: 0,
            filter_scroll_offset: 0,
            tokens: Vec::new(),
            pinned_steps: Vec::new(),
            committed_segments: Vec::new(),
            last_committed_word: String::new(),
            punct_cycle_idx: None,
            multitap_pending: None,
            candidates: Vec::new(),
            filters: Vec::new(),
            preedit_display: String::new(),
            user_dict,
            suppress_user_dict_learning: false,
        }
    }

    /// 当前是否存在尚未上屏的组字、标点快选或连按字母缓冲
    pub fn is_composing(&self) -> bool {
        !self.tokens.is_empty()
            || !self.committed_segments.is_empty()
            || self.punct_cycle_idx.is_some()
            || self.multitap_pending.is_some()
    }

    /// 清空当前未上屏的组字缓冲（对应右栏 `[重输]`）
    pub fn clear_composition(&mut self) {
        self.tokens.clear();
        self.pinned_steps.clear();
        self.committed_segments.clear();
        self.punct_cycle_idx = None;
        self.multitap_pending = None;
        self.expanded_candidates = false;
        self.candidate_scroll_offset = 0;
        self.filter_scroll_offset = 0;
        self.candidates.clear();
        self.filters.clear();
        self.preedit_display.clear();
    }

    /// 切换中/英主模式（若当前有未上屏缓冲，优先将原始字母/首选项清理或落定）
    pub fn toggle_zh_en(&mut self) -> T9Output {
        let out = self.flush_pending_before_mode_switch();
        let next = match self.sub_mode {
            T9SubMode::ZhT9 => T9SubMode::EnT9,
            T9SubMode::EnT9 => T9SubMode::ZhT9,
            T9SubMode::Num123 | T9SubMode::Symbols => {
                if self.primary_lang == T9SubMode::ZhT9 {
                    T9SubMode::EnT9
                } else {
                    T9SubMode::ZhT9
                }
            }
        };
        self.sub_mode = next;
        self.primary_lang = next;
        out
    }

    pub fn toggle_num123(&mut self) -> T9Output {
        let out = self.flush_pending_before_mode_switch();
        if self.sub_mode == T9SubMode::Num123 {
            self.sub_mode = self.primary_lang;
        } else {
            if matches!(self.sub_mode, T9SubMode::ZhT9 | T9SubMode::EnT9) {
                self.primary_lang = self.sub_mode;
            }
            self.sub_mode = T9SubMode::Num123;
        }
        out
    }

    pub fn toggle_symbols(&mut self) -> T9Output {
        let out = self.flush_pending_before_mode_switch();
        if self.sub_mode == T9SubMode::Symbols {
            self.sub_mode = self.primary_lang;
        } else {
            if matches!(self.sub_mode, T9SubMode::ZhT9 | T9SubMode::EnT9) {
                self.primary_lang = self.sub_mode;
            }
            self.sub_mode = T9SubMode::Symbols;
            self.symbol_page = 0;
        }
        out
    }

    pub fn toggle_en_multitap(&mut self) -> T9Output {
        let out = self.flush_multitap_now();
        self.clear_composition();
        self.en_multitap = !self.en_multitap;
        out
    }

    pub fn on_shift_tap(&mut self, now: Instant) {
        match self.shift_state {
            StickyState::Off => {
                self.shift_state = StickyState::OneShot;
                self.last_shift_tap = Some(now);
            }
            StickyState::OneShot => {
                let is_double = self
                    .last_shift_tap
                    .map(|t| now.saturating_duration_since(t) <= Duration::from_millis(460))
                    .unwrap_or(false);
                self.shift_state = if is_double {
                    StickyState::Locked
                } else {
                    StickyState::Off
                };
                self.last_shift_tap = None;
            }
            StickyState::Locked => {
                self.shift_state = StickyState::Off;
                self.last_shift_tap = None;
            }
        }
        if !self.tokens.is_empty() && self.sub_mode == T9SubMode::EnT9 {
            self.recompute();
        } else if let Some((digit, idx, ts)) = self.multitap_pending {
            self.refresh_multitap_ui(digit, idx, ts);
        }
    }

    fn consume_oneshot_shift(&mut self) {
        if self.shift_state == StickyState::OneShot {
            self.shift_state = StickyState::Off;
            self.last_shift_tap = None;
        }
    }

    fn apply_en_shift(&self, s: &str) -> String {
        match self.shift_state {
            StickyState::Off => s.to_string(),
            StickyState::Locked => s.to_ascii_uppercase(),
            StickyState::OneShot => {
                let mut chars = s.chars();
                match chars.next() {
                    Some(first) => {
                        let mut out = String::with_capacity(s.len());
                        out.push(first.to_ascii_uppercase());
                        out.push_str(chars.as_str());
                        out
                    }
                    None => String::new(),
                }
            }
        }
    }

    fn flush_pending_before_mode_switch(&mut self) -> T9Output {
        if self.multitap_pending.is_some() {
            return self.flush_multitap_now();
        }
        if self.punct_cycle_idx.is_some() {
            return self.commit_candidate(0);
        }
        if !self.tokens.is_empty() || !self.committed_segments.is_empty() {
            return self.commit_candidate(0);
        }
        self.clear_composition();
        T9Output::None
    }

    /// 定时器轮询：检查英文 `[拼字母]` 连按是否已超时自动落定
    pub fn poll_timeout(&mut self, now: Instant) -> T9Output {
        if let Some((_, _, ts)) = self.multitap_pending {
            if now.saturating_duration_since(ts) >= MULTITAP_TIMEOUT {
                return self.flush_multitap_now();
            }
        }
        T9Output::None
    }

    pub fn next_timeout_ms(&self, now: Instant) -> Option<i32> {
        let (_, _, ts) = self.multitap_pending?;
        let elapsed = now.saturating_duration_since(ts);
        if elapsed >= MULTITAP_TIMEOUT {
            Some(1)
        } else {
            Some((MULTITAP_TIMEOUT - elapsed).as_millis().max(1) as i32)
        }
    }

    fn flush_multitap_now(&mut self) -> T9Output {
        let Some((digit, idx, _)) = self.multitap_pending.take() else {
            return T9Output::None;
        };
        let ch = multitap_char_for(digit, idx);
        let out = self.apply_en_shift(&ch.to_string());
        self.consume_oneshot_shift();
        self.clear_composition();
        T9Output::CommitText(out)
    }

    fn refresh_multitap_ui(&mut self, digit: u8, idx: usize, ts: Instant) {
        self.multitap_pending = Some((digit, idx, ts));
        let ch = multitap_char_for(digit, idx);
        let cur = self.apply_en_shift(&ch.to_string());
        self.preedit_display = cur.clone();
        self.candidates.clear();
        self.filters.clear();

        let letters = t9_digit_letters(digit);
        // Put active choice at #0, followed by remaining options on that key
        self.candidates.push(T9Candidate {
            text: cur.clone(),
            consumed_tokens: 1,
            syllable_ids: Vec::new(),
            is_full_sentence: true,
            score: 1000,
        });
        for &b in letters {
            let s = self.apply_en_shift(&(b as char).to_string());
            if s != cur {
                self.candidates.push(T9Candidate {
                    text: s,
                    consumed_tokens: 1,
                    syllable_ids: Vec::new(),
                    is_full_sentence: true,
                    score: 900,
                });
            }
        }
        let d_str = digit.to_string();
        if d_str != cur {
            self.candidates.push(T9Candidate {
                text: d_str,
                consumed_tokens: 1,
                syllable_ids: Vec::new(),
                is_full_sentence: true,
                score: 800,
            });
        }
    }

    /// 点按 `1 (标点)` 键
    pub fn on_key_1(&mut self) -> T9Output {
        match self.sub_mode {
            T9SubMode::Num123 => T9Output::CommitText("1".into()),
            T9SubMode::Symbols => T9Output::None,
            T9SubMode::ZhT9 | T9SubMode::EnT9 => {
                let mut prefix_commit = String::new();
                if self.multitap_pending.is_some() {
                    if let T9Output::CommitText(s) = self.flush_multitap_now() {
                        prefix_commit.push_str(&s);
                    }
                } else if !self.tokens.is_empty() || !self.committed_segments.is_empty() {
                    if let T9Output::CommitText(s) = self.commit_candidate(0) {
                        prefix_commit.push_str(&s);
                    }
                }

                let list = if self.sub_mode == T9SubMode::ZhT9 {
                    &KEY1_ZH_PUNCT_LIST[..]
                } else {
                    &KEY1_EN_PUNCT_LIST[..]
                };
                let next_idx = match self.punct_cycle_idx {
                    Some(i) => (i + 1) % 4,
                    None => 0,
                };
                self.punct_cycle_idx = Some(next_idx);
                self.preedit_display = list[next_idx].to_string();
                self.candidates.clear();
                self.filters.clear();
                self.candidate_scroll_offset = 0;

                // 当前循环选中的标点置顶，其余常用标点紧随其后供一键点选
                self.candidates.push(T9Candidate {
                    text: list[next_idx].to_string(),
                    consumed_tokens: 1,
                    syllable_ids: Vec::new(),
                    is_full_sentence: true,
                    score: 1000,
                });
                for (i, &p) in list.iter().enumerate() {
                    if i != next_idx {
                        self.candidates.push(T9Candidate {
                            text: p.to_string(),
                            consumed_tokens: 1,
                            syllable_ids: Vec::new(),
                            is_full_sentence: true,
                            score: 900 - (i as i32),
                        });
                    }
                }

                if prefix_commit.is_empty() {
                    T9Output::None
                } else {
                    T9Output::CommitText(prefix_commit)
                }
            }
        }
    }

    /// 点按九宫格 `2..=9` 主键
    pub fn on_digit_key(&mut self, digit: u8, now: Instant) -> T9Output {
        if digit == 1 {
            return self.on_key_1();
        }
        if !(2..=9).contains(&digit) {
            return T9Output::None;
        }

        match self.sub_mode {
            T9SubMode::Num123 => T9Output::CommitText(digit.to_string()),
            T9SubMode::Symbols => T9Output::None,
            T9SubMode::EnT9 if self.en_multitap => {
                let mut prefix = String::new();
                if self.punct_cycle_idx.is_some() {
                    if let T9Output::CommitText(p) = self.commit_candidate(0) {
                        prefix.push_str(&p);
                    }
                }
                if let Some((prev_d, prev_idx, prev_ts)) = self.multitap_pending {
                    if prev_d == digit && now.saturating_duration_since(prev_ts) < MULTITAP_TIMEOUT
                    {
                        let cycle_len = t9_digit_letters(digit).len() + 1;
                        let next_idx = (prev_idx + 1) % cycle_len;
                        self.refresh_multitap_ui(digit, next_idx, now);
                        return if prefix.is_empty() {
                            T9Output::None
                        } else {
                            T9Output::CommitText(prefix)
                        };
                    } else if let T9Output::CommitText(flushed) = self.flush_multitap_now() {
                        prefix.push_str(&flushed);
                    }
                }
                self.refresh_multitap_ui(digit, 0, now);
                if prefix.is_empty() {
                    T9Output::None
                } else {
                    T9Output::CommitText(prefix)
                }
            }
            T9SubMode::ZhT9 | T9SubMode::EnT9 => {
                let mut auto_punct = String::new();
                if self.punct_cycle_idx.is_some() {
                    if let T9Output::CommitText(p) = self.commit_candidate(0) {
                        auto_punct = p;
                    }
                }
                if self.tokens.len() < 28 {
                    self.tokens.push(T9Token::Digit(digit));
                    self.candidate_scroll_offset = 0;
                    self.filter_scroll_offset = 0;
                    self.recompute();
                }
                if auto_punct.is_empty() {
                    T9Output::None
                } else {
                    T9Output::CommitText(auto_punct)
                }
            }
        }
    }

    /// 键帽上滑直出数字 `0..=9`（若当前有未上屏组字，先将首选项自动上屏再拼上该数字）
    pub fn on_flick_number(&mut self, num: u8) -> T9Output {
        if num > 9 {
            return T9Output::None;
        }
        let mut out = String::new();
        if let T9Output::CommitText(s) = self.flush_pending_before_mode_switch() {
            out.push_str(&s);
        }
        out.push((b'0' + num) as char);
        T9Output::CommitText(out)
    }

    /// 长按滑选气泡选定精确字符（若在组字中且选的是小写字母 `a-z`，则作为精确字母约束拼入当前组字缓冲；否则直接上屏）
    pub fn on_long_press_pick_char(&mut self, ch: char) -> T9Output {
        if self.punct_cycle_idx.is_some() {
            let mut s = String::new();
            if let T9Output::CommitText(p) = self.commit_candidate(0) {
                s.push_str(&p);
            }
            s.push(ch);
            return T9Output::CommitText(s);
        }
        if self.multitap_pending.is_some() {
            let mut s = String::new();
            if let T9Output::CommitText(p) = self.flush_multitap_now() {
                s.push_str(&p);
            }
            s.push(ch);
            return T9Output::CommitText(s);
        }

        if matches!(self.sub_mode, T9SubMode::ZhT9 | T9SubMode::EnT9)
            && !self.tokens.is_empty()
            && ch.is_ascii_alphabetic()
        {
            if self.tokens.len() < 28 {
                self.tokens
                    .push(T9Token::ExactLetter(ch.to_ascii_lowercase() as u8));
                self.candidate_scroll_offset = 0;
                self.filter_scroll_offset = 0;
                self.recompute();
            }
            return T9Output::None;
        }

        let mut out = String::new();
        if !self.committed_segments.is_empty() {
            if let T9Output::CommitText(p) = self.commit_candidate(0) {
                out.push_str(&p);
            }
        }
        let s = if ch.is_ascii_alphabetic() && self.sub_mode == T9SubMode::EnT9 {
            let r = self.apply_en_shift(&ch.to_string());
            self.consume_oneshot_shift();
            r
        } else {
            ch.to_string()
        };
        out.push_str(&s);
        T9Output::CommitText(out)
    }

    /// 右栏 `分词 '` 键（中文组字态插入音节分隔符 `'`；空闲态输入常用连接符号）
    pub fn on_separator_or_apostrophe(&mut self) -> T9Output {
        if self.sub_mode == T9SubMode::ZhT9 && !self.tokens.is_empty() {
            if !matches!(self.tokens.last(), Some(T9Token::Sep)) && self.tokens.len() < 28 {
                self.tokens.push(T9Token::Sep);
                self.recompute();
            }
            return T9Output::None;
        }
        let mut out = String::new();
        if let T9Output::CommitText(s) = self.flush_pending_before_mode_switch() {
            out.push_str(&s);
        }
        out.push(if self.sub_mode == T9SubMode::ZhT9 {
            '、'
        } else {
            '\''
        });
        T9Output::CommitText(out)
    }

    /// 点选左侧音节/前缀筛选栏第 `idx` 项
    pub fn select_filter(&mut self, idx: usize) {
        let Some(f) = self.filters.get(idx).cloned() else {
            return;
        };
        let pin_start = self.current_pin_cursor();
        let pin_end = (pin_start + f.token_span).min(self.tokens.len());
        if pin_end <= pin_start {
            return;
        }

        if let Some(sid) = f.syllable_id {
            self.pinned_steps.push(PinnedSyllable {
                start: pin_start,
                end: pin_end,
                syllable_id: sid,
            });
        } else {
            // 英文前缀筛选：把前几个 Digit 替换为 ExactLetter
            for (offset, b) in f.label.bytes().enumerate() {
                let pos = pin_start + offset;
                if pos < self.tokens.len() && b.is_ascii_alphabetic() {
                    self.tokens[pos] = T9Token::ExactLetter(b.to_ascii_lowercase());
                }
            }
        }
        self.candidate_scroll_offset = 0;
        self.filter_scroll_offset = 0;
        self.recompute();
    }

    /// 点选候选栏第 `idx` 项（支持整句直出与前缀分段攒句）
    pub fn commit_candidate(&mut self, idx: usize) -> T9Output {
        if self.multitap_pending.is_some() {
            if let Some(c) = self.candidates.get(idx).cloned() {
                self.multitap_pending = None;
                self.consume_oneshot_shift();
                self.clear_composition();
                return T9Output::CommitText(c.text);
            }
            return self.flush_multitap_now();
        }

        if self.punct_cycle_idx.is_some() {
            let text = self
                .candidates
                .get(idx)
                .map(|c| c.text.clone())
                .unwrap_or_default();
            self.clear_composition();
            return if text.is_empty() {
                T9Output::None
            } else {
                T9Output::CommitText(text)
            };
        }

        let Some(cand) = self.candidates.get(idx).cloned() else {
            return T9Output::None;
        };

        let mut take_n = cand.consumed_tokens.min(self.tokens.len());
        // 若紧跟一个手动分词符 `'`，一并跨过
        if take_n < self.tokens.len() && self.tokens[take_n] == T9Token::Sep {
            take_n += 1;
        }

        if take_n >= self.tokens.len() {
            // 整句所有输入均已消化 -> 拼合前缀一次性上屏并自学习词频
            let mut full_text = String::new();
            let mut full_syls: Vec<u16> = Vec::new();
            for seg in &self.committed_segments {
                full_text.push_str(&seg.text);
                full_syls.extend_from_slice(&seg.syllable_ids);
            }
            full_text.push_str(&cand.text);
            full_syls.extend_from_slice(&cand.syllable_ids);

            if self.sub_mode == T9SubMode::ZhT9 {
                if !self.suppress_user_dict_learning {
                    if !cand.syllable_ids.is_empty() && !cand.is_full_sentence {
                        self.user_dict.record_commit(&cand.text, &cand.syllable_ids);
                    }
                    if !full_syls.is_empty() && full_text.chars().count() <= 6 {
                        self.user_dict.record_commit(&full_text, &full_syls);
                    }
                    self.last_committed_word = cand.text;
                }
            } else if self.sub_mode == T9SubMode::EnT9 {
                self.consume_oneshot_shift();
            }

            self.clear_composition();
            T9Output::CommitText(full_text)
        } else {
            // 分段选词（Partial Commit）：暂存前半词，保留剩余按键继续解码后半句
            let consumed: Vec<T9Token> = self.tokens.drain(0..take_n).collect();
            let old_pins = std::mem::take(&mut self.pinned_steps);
            for p in &old_pins {
                if p.start >= take_n {
                    self.pinned_steps.push(PinnedSyllable {
                        start: p.start - take_n,
                        end: p.end - take_n,
                        syllable_id: p.syllable_id,
                    });
                }
            }
            self.committed_segments.push(CommittedSegment {
                text: cand.text,
                consumed,
                syllable_ids: cand.syllable_ids,
                saved_pins: old_pins,
            });
            self.expanded_candidates = false;
            self.candidate_scroll_offset = 0;
            self.filter_scroll_offset = 0;
            self.recompute();
            T9Output::None
        }
    }

    /// 四级手机同款退格行为：解开锁定音节 ➔ 撤销分段已选词 ➔ 删除末尾按键 ➔ 空闲时向外部窗口发 Backspace
    pub fn on_backspace(&mut self) -> T9Output {
        if self.multitap_pending.is_some() {
            self.clear_composition();
            return T9Output::None;
        }
        if self.punct_cycle_idx.is_some() {
            self.clear_composition();
            return T9Output::None;
        }
        if self.pinned_steps.pop().is_some() {
            self.candidate_scroll_offset = 0;
            self.filter_scroll_offset = 0;
            self.recompute();
            return T9Output::None;
        }
        if let Some(seg) = self.committed_segments.pop() {
            let mut restored = seg.consumed;
            restored.extend_from_slice(&self.tokens);
            self.tokens = restored;
            self.pinned_steps = seg.saved_pins;
            self.candidate_scroll_offset = 0;
            self.filter_scroll_offset = 0;
            self.recompute();
            return T9Output::None;
        }
        if self.tokens.pop().is_some() {
            self.candidate_scroll_offset = 0;
            self.filter_scroll_offset = 0;
            if self.tokens.is_empty() {
                self.clear_composition();
            } else {
                self.recompute();
            }
            return T9Output::None;
        }
        T9Output::ForwardKey(KEY_BACKSPACE)
    }

    /// 空格键点按：组字中确认 `#0` 首选项上屏；空闲时输入空格字符
    pub fn on_space(&mut self) -> T9Output {
        if self.is_composing() {
            return self.commit_candidate(0);
        }
        T9Output::CommitText(" ".into())
    }

    /// 回车/确认键：组字中将原始字母串（或首选项）上屏；空闲时向外部窗口发送 `KEY_ENTER`
    pub fn on_enter(&mut self) -> T9Output {
        if self.is_composing() {
            return self.commit_candidate(0);
        }
        T9Output::ForwardKey(KEY_ENTER)
    }

    /// 直接注入指定标点或符号（如点击空闲态左侧快捷标点或符号网格项）
    pub fn commit_direct_symbol(&mut self, sym: &str) -> T9Output {
        let mut out = String::new();
        if let T9Output::CommitText(prefix) = self.flush_pending_before_mode_switch() {
            out.push_str(&prefix);
        }
        out.push_str(sym);
        T9Output::CommitText(out)
    }

    fn current_pin_cursor(&self) -> usize {
        let mut pos = self.pinned_steps.last().map(|p| p.end).unwrap_or(0);
        while pos < self.tokens.len() && self.tokens[pos] == T9Token::Sep {
            pos += 1;
        }
        pos
    }

    fn recompute(&mut self) {
        self.candidates.clear();
        self.filters.clear();
        self.preedit_display.clear();

        if self.tokens.is_empty() && self.committed_segments.is_empty() {
            return;
        }

        match self.sub_mode {
            T9SubMode::ZhT9 => self.recompute_zh(),
            T9SubMode::EnT9 => self.recompute_en(),
            T9SubMode::Num123 | T9SubMode::Symbols => {}
        }
    }

    fn recompute_zh(&mut self) {
        let dict = global_t9_dict();
        let n = self.tokens.len();
        if n == 0 {
            self.preedit_display = self
                .committed_segments
                .iter()
                .map(|s| s.text.as_str())
                .collect::<String>();
            return;
        }

        // 1. 构建音节有向无环图 `syl_edges[i]`
        let mut syl_edges: Vec<Vec<SylEdge>> = vec![Vec::new(); n];
        let mut pin_map: HashMap<usize, &PinnedSyllable> = HashMap::new();
        for p in &self.pinned_steps {
            pin_map.insert(p.start, p);
        }

        let mut i = 0usize;
        while i < n {
            if self.tokens[i] == T9Token::Sep {
                i += 1;
                continue;
            }
            if let Some(pin) = pin_map.get(&i) {
                syl_edges[i].push(SylEdge {
                    end: pin.end.min(n),
                    syllable_id: pin.syllable_id,
                    penalty: 0,
                    is_abbr: false,
                });
                i = pin.end.min(n);
                continue;
            }

            let first_digit = match self.tokens[i] {
                T9Token::Digit(d) => d,
                T9Token::ExactLetter(ch) => ascii_letter_to_t9(ch).unwrap_or(0),
                T9Token::Sep => 0,
            };
            if !(2..=9).contains(&first_digit) {
                i += 1;
                continue;
            }

            // 计算从 `i` 开始不跨过 `Sep` 也不侵入下一个锁定音节的最大长度
            let mut max_span = 0usize;
            while i + max_span < n
                && max_span < 6
                && self.tokens[i + max_span] != T9Token::Sep
                && (max_span == 0 || !pin_map.contains_key(&(i + max_span)))
            {
                max_span += 1;
            }

            let followed_by_sep = (i + 1 < n) && self.tokens[i + 1] == T9Token::Sep;
            let cand_syls = &dict.syllables_by_initial[(first_digit - 2) as usize];

            for &sid in cand_syls {
                let spec = &dict.syllables[sid as usize];
                let slen = spec.len as usize;

                // 完整音节匹配
                if slen <= max_span && tokens_match_syllable(&self.tokens[i..i + slen], spec) {
                    syl_edges[i].push(SylEdge {
                        end: i + slen,
                        syllable_id: sid,
                        penalty: 0,
                        is_abbr: false,
                    });
                } else if i + max_span == n
                    && max_span < slen
                    && tokens_match_syllable(&self.tokens[i..n], spec)
                {
                    // 句尾未输完音节前缀补全（例如按 `644` 补全 `ni'hao`）
                    let missing = (slen - max_span) as i32;
                    syl_edges[i].push(SylEdge {
                        end: n,
                        syllable_id: sid,
                        penalty: TAIL_PREFIX_BASE_PENALTY + missing * TAIL_PREFIX_CHAR_PENALTY,
                        is_abbr: false,
                    });
                }

                // 单键声母简拼边（仅对长度 >= 2 的音节生成，避免与 `a/e/o` 重复）
                if slen >= 2 && tokens_match_syllable(&self.tokens[i..i + 1], spec) {
                    let pen = if followed_by_sep {
                        EXPLICIT_SEP_ABBR_PENALTY
                    } else {
                        ABBR_PENALTY
                    };
                    syl_edges[i].push(SylEdge {
                        end: i + 1,
                        syllable_id: sid,
                        penalty: pen,
                        is_abbr: true,
                    });
                }
            }
            i += 1;
        }

        // 辅助跳过 `Sep`
        let skip_sep = |mut pos: usize| -> usize {
            while pos < n && self.tokens[pos] == T9Token::Sep {
                pos += 1;
            }
            pos
        };

        // 2. 在音节图上扫描所有词典词弧 `word_arcs[pos]`，并追踪经过首音节的最高分以排序左栏
        let prev_ctx_word: &str = self
            .committed_segments
            .last()
            .map(|s| s.text.as_str())
            .unwrap_or(self.last_committed_word.as_str());

        let mut word_arcs: Vec<Vec<WordArc>> = vec![Vec::new(); n];
        let pin_cursor = self.current_pin_cursor();
        let mut filter_best_scores: HashMap<(u16, usize), i32> = HashMap::new();

        for start_raw in 0..n {
            if self.tokens[start_raw] == T9Token::Sep {
                continue;
            }
            // DFS 沿音节 Trie 最多向下走 8 个音节
            let mut stack: Vec<(usize, u32, Vec<u16>, i32, bool, Option<(u16, usize)>)> =
                Vec::new();
            stack.push((start_raw, 0u32, Vec::with_capacity(4), 0, false, None));

            while let Some((pos, trie_node, path_syls, acc_pen, has_abbr, first_edge_tag)) =
                stack.pop()
            {
                let cur_pos = skip_sep(pos);
                if cur_pos >= n || path_syls.len() >= 8 {
                    continue;
                }
                for edge in &syl_edges[cur_pos] {
                    let Some(next_trie) = dict.zh_step(trie_node, edge.syllable_id) else {
                        continue;
                    };
                    let mut next_syls = path_syls.clone();
                    next_syls.push(edge.syllable_id);
                    let next_pen = acc_pen + edge.penalty;
                    let next_abbr = has_abbr || edge.is_abbr;
                    let next_end = skip_sep(edge.end);
                    let tag = first_edge_tag.or_else(|| {
                        if start_raw == pin_cursor {
                            Some((edge.syllable_id, edge.end - cur_pos))
                        } else {
                            None
                        }
                    });

                    let (w_start, w_count) = dict.zh_node_word_range(next_trie);
                    let take_k = if start_raw == 0 {
                        w_count.min(28)
                    } else {
                        w_count.min(6)
                    };

                    for wi in 0..take_k {
                        let wref = dict.zh_word_at(w_start + wi);
                        let user_boost = self.user_dict.boost_for_word(wref.text);
                        let ctx_bigram = if start_raw == 0 && !prev_ctx_word.is_empty() {
                            dict.bigram_bonus(prev_ctx_word, wref.text)
                        } else {
                            0
                        };
                        let raw_sc = (wref.score_q8 as i32) + user_boost + ctx_bigram - next_pen;
                        let emit_logp = raw_sc - WORD_EMIT_COST;
                        let rank_sc = raw_sc + (next_syls.len() as i32) * 2_450;

                        if let Some(ftag) = tag {
                            let entry = filter_best_scores.entry(ftag).or_insert(i32::MIN);
                            if rank_sc > *entry {
                                *entry = rank_sc;
                            }
                        }

                        if start_raw == 0 || wi < 4 {
                            word_arcs[start_raw].push(WordArc {
                                end: next_end,
                                text: wref.text.to_string(),
                                syllable_ids: next_syls.clone(),
                                emit_logp,
                                rank_score: rank_sc,
                                has_abbr: next_abbr,
                            });
                        }
                    }

                    if next_end < n {
                        stack.push((
                            next_end,
                            next_trie,
                            next_syls,
                            next_pen,
                            next_abbr,
                            tag,
                        ));
                    }
                }
            }

            // 合并用户自造词（静态词表之外的新词，如人名/专有名词）
            self.collect_user_custom_arcs(
                dict,
                start_raw,
                &syl_edges,
                &skip_sep,
                prev_ctx_word,
                &mut word_arcs[start_raw],
            );
        }

        // 3. Viterbi 动态规划求解 `0 -> n` 整句最优词链（含相邻词 Bigram 加分）
        let start0 = skip_sep(0);
        #[derive(Clone)]
        struct ViterbiBack {
            score: i32,
            prev_pos: usize,
            arc_idx: usize,
        }
        let mut best_at: Vec<Option<ViterbiBack>> = vec![None; n + 1];
        best_at[start0] = Some(ViterbiBack {
            score: 0,
            prev_pos: start0,
            arc_idx: usize::MAX,
        });

        for pos in start0..n {
            let Some(cur_v) = best_at[pos].clone() else {
                continue;
            };
            let prev_word_str: Option<&str> = if cur_v.arc_idx != usize::MAX {
                Some(word_arcs[cur_v.prev_pos][cur_v.arc_idx].text.as_str())
            } else if !prev_ctx_word.is_empty() {
                Some(prev_ctx_word)
            } else {
                None
            };

            for (a_idx, arc) in word_arcs[pos].iter().enumerate() {
                let bg = prev_word_str
                    .map(|pw| dict.bigram_bonus(pw, &arc.text))
                    .unwrap_or(0);
                let cand_sc = cur_v.score + arc.emit_logp + bg;
                let better = best_at[arc.end]
                    .as_ref()
                    .map(|old| cand_sc > old.score)
                    .unwrap_or(true);
                if better {
                    best_at[arc.end] = Some(ViterbiBack {
                        score: cand_sc,
                        prev_pos: pos,
                        arc_idx: a_idx,
                    });
                }
            }
        }

        let mut seen_texts: HashMap<String, usize> = HashMap::new();
        let mut best_sentence_syls: Vec<u16> = Vec::new();

        // 若存在完整覆盖 `start0 -> n` 的最优词链，将其置为 #0 首选候选！
        if let Some(mut cur) = best_at[n].clone() {
            if cur.arc_idx != usize::MAX {
                let mut chain_indices: Vec<(usize, usize)> = Vec::new();
                loop {
                    chain_indices.push((cur.prev_pos, cur.arc_idx));
                    if cur.prev_pos == start0 {
                        break;
                    }
                    let Some(prev) = best_at[cur.prev_pos].clone() else {
                        break;
                    };
                    if prev.arc_idx == usize::MAX {
                        break;
                    }
                    cur = prev;
                }
                chain_indices.reverse();

                let mut sent_text = String::new();
                for &(p, ai) in &chain_indices {
                    let arc = &word_arcs[p][ai];
                    sent_text.push_str(&arc.text);
                    best_sentence_syls.extend_from_slice(&arc.syllable_ids);
                }
                let is_multi_segment = chain_indices.len() >= 2;
                seen_texts.insert(sent_text.clone(), 0);
                self.candidates.push(T9Candidate {
                    text: sent_text,
                    consumed_tokens: n,
                    syllable_ids: best_sentence_syls.clone(),
                    is_full_sentence: is_multi_segment,
                    score: best_at[n].as_ref().unwrap().score,
                });
            }
        }

        // 4. 排列从起点 `start0` 出发的所有单条词候选（全跨度整词优先 ➔ 多字前缀词 ➔ 高频单字）
        let mut start_arcs = word_arcs[start0].clone();
        start_arcs.sort_by(|a, b| {
            let a_full = a.end == n && !a.has_abbr;
            let b_full = b.end == n && !b.has_abbr;
            b_full
                .cmp(&a_full)
                .then_with(|| b.rank_score.cmp(&a.rank_score))
        });

        for arc in start_arcs {
            if seen_texts.contains_key(&arc.text) {
                continue;
            }
            seen_texts.insert(arc.text.clone(), self.candidates.len());
            self.candidates.push(T9Candidate {
                text: arc.text,
                consumed_tokens: arc.end,
                syllable_ids: arc.syllable_ids,
                is_full_sentence: false,
                score: arc.rank_score,
            });
            if self.candidates.len() >= 96 {
                break;
            }
        }

        // 兜底：若用户敲了无法组成任何拼音的极长按键，提供原始数字串兜底防卡死
        if self.candidates.is_empty() {
            let raw = self.raw_tokens_fallback_string();
            if !raw.is_empty() {
                self.candidates.push(T9Candidate {
                    text: raw,
                    consumed_tokens: n,
                    syllable_ids: Vec::new(),
                    is_full_sentence: true,
                    score: 0,
                });
            }
        }

        // 5. 生成左侧拼音音节筛选栏（按 `pin_cursor` 处的有效音节排序，完整音节优先于单字母声母）
        if pin_cursor < n {
            let mut filter_items: Vec<(String, u16, usize, bool, i32)> = Vec::new();
            let mut seen_labels = HashMap::new();
            for edge in &syl_edges[pin_cursor] {
                let spec = &dict.syllables[edge.syllable_id as usize];
                let span = edge.end - pin_cursor;
                let (label, sid_for_pin, is_abbr) = if edge.is_abbr {
                    // 单键声母缩写仅在没有完整单字母音节冲突时合并展示为首字母，点选时不锁死单个多字母音节
                    continue;
                } else {
                    (spec.display.to_string(), edge.syllable_id, false)
                };
                if seen_labels.contains_key(&label) {
                    continue;
                }
                let sc = filter_best_scores
                    .get(&(edge.syllable_id, span))
                    .copied()
                    .unwrap_or(-50_000);
                seen_labels.insert(label.clone(), true);
                filter_items.push((label, sid_for_pin, span, is_abbr, sc));
            }
            filter_items.sort_by(|a, b| a.3.cmp(&b.3).then_with(|| b.4.cmp(&a.4)));
            for (label, sid, span, _, _) in filter_items.into_iter().take(18) {
                self.filters.push(PinyinFilter {
                    label,
                    syllable_id: Some(sid),
                    token_span: span,
                });
            }
        }

        // 6. 构建清晰直观的顶部 Pre-edit 展示串（例如 `我想 ni'hao`）
        let mut pre = String::new();
        for seg in &self.committed_segments {
            pre.push_str(&seg.text);
        }
        if !pre.is_empty() {
            pre.push(' ');
        }
        if !best_sentence_syls.is_empty() {
            for (idx, &sid) in best_sentence_syls.iter().enumerate() {
                if idx > 0 {
                    pre.push('\'');
                }
                pre.push_str(&dict.syllables[sid as usize].display);
            }
        } else if let Some(first_cand) = self.candidates.first() {
            if !first_cand.syllable_ids.is_empty() {
                for (idx, &sid) in first_cand.syllable_ids.iter().enumerate() {
                    if idx > 0 {
                        pre.push('\'');
                    }
                    pre.push_str(&dict.syllables[sid as usize].display);
                }
                if first_cand.consumed_tokens < n {
                    pre.push('\'');
                    pre.push_str(&tokens_slice_to_raw(&self.tokens[first_cand.consumed_tokens..]));
                }
            } else {
                pre.push_str(&self.raw_tokens_fallback_string());
            }
        }
        self.preedit_display = pre;
    }

    fn collect_user_custom_arcs(
        &self,
        dict: &T9Dictionary,
        start_raw: usize,
        syl_edges: &[Vec<SylEdge>],
        skip_sep: &impl Fn(usize) -> usize,
        prev_ctx_word: &str,
        out_arcs: &mut Vec<WordArc>,
    ) {
        if self.user_dict.records.is_empty() {
            return;
        }
        for first_edge in &syl_edges[start_raw] {
            let Some(indices) = self.user_dict.by_first_syl.get(&first_edge.syllable_id) else {
                continue;
            };
            for &rec_idx in indices {
                let rec = &self.user_dict.records[rec_idx];
                if rec.syllables.len() < 2 {
                    continue;
                }
                let mut cur_pos = skip_sep(first_edge.end);
                let mut pen = first_edge.penalty;
                let mut has_abbr = first_edge.is_abbr;
                let mut matched_all = true;

                for &need_sid in &rec.syllables[1..] {
                    if cur_pos >= syl_edges.len() {
                        matched_all = false;
                        break;
                    }
                    if let Some(e) = syl_edges[cur_pos]
                        .iter()
                        .find(|e| e.syllable_id == need_sid)
                    {
                        cur_pos = skip_sep(e.end);
                        pen += e.penalty;
                        has_abbr |= e.is_abbr;
                    } else {
                        matched_all = false;
                        break;
                    }
                }

                if matched_all {
                    let boost = self.user_dict.boost_for_word(&rec.word);
                    let bg = if start_raw == 0 && !prev_ctx_word.is_empty() {
                        dict.bigram_bonus(prev_ctx_word, &rec.word)
                    } else {
                        0
                    };
                    let raw_sc = 8_200 + boost + bg - pen;
                    out_arcs.push(WordArc {
                        end: cur_pos,
                        text: rec.word.clone(),
                        syllable_ids: rec.syllables.clone(),
                        emit_logp: raw_sc - WORD_EMIT_COST,
                        rank_score: raw_sc + (rec.syllables.len() as i32) * 2_450,
                        has_abbr,
                    });
                }
            }
        }
    }

    fn recompute_en(&mut self) {
        let dict = global_t9_dict();
        // 过滤英文中的 `Sep`
        let clean_tokens: Vec<(usize, T9Token)> = self
            .tokens
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, t)| *t != T9Token::Sep)
            .collect();
        let n = self.tokens.len();
        if clean_tokens.is_empty() {
            return;
        }

        // 单键按下：直接平铺该键所有单字母与数字，秒选任意字母
        if clean_tokens.len() == 1 {
            match clean_tokens[0].1 {
                T9Token::Digit(d) => {
                    for &b in t9_digit_letters(d) {
                        let s = self.apply_en_shift(&(b as char).to_string());
                        self.candidates.push(T9Candidate {
                            text: s,
                            consumed_tokens: n,
                            syllable_ids: Vec::new(),
                            is_full_sentence: true,
                            score: 2000,
                        });
                    }
                    self.candidates.push(T9Candidate {
                        text: d.to_string(),
                        consumed_tokens: n,
                        syllable_ids: Vec::new(),
                        is_full_sentence: true,
                        score: 1500,
                    });
                }
                T9Token::ExactLetter(b) => {
                    let s = self.apply_en_shift(&(b as char).to_string());
                    self.candidates.push(T9Candidate {
                        text: s,
                        consumed_tokens: n,
                        syllable_ids: Vec::new(),
                        is_full_sentence: true,
                        score: 2500,
                    });
                }
                T9Token::Sep => {}
            }
        }

        // 沿英文 BFS Bitmask Trie 匹配
        let mut node = 0u32;
        let mut trie_alive = true;
        for &(_, tok) in &clean_tokens {
            let d = match tok {
                T9Token::Digit(d) => d,
                T9Token::ExactLetter(b) => ascii_letter_to_t9(b).unwrap_or(0),
                T9Token::Sep => continue,
            };
            if let Some(nxt) = dict.en_step(node, d) {
                node = nxt;
            } else {
                trie_alive = false;
                break;
            }
        }

        let matches_exact_constraints = |word: &str| -> bool {
            let wb = word.as_bytes();
            if wb.len() < clean_tokens.len() {
                return false;
            }
            for (idx, &(_, tok)) in clean_tokens.iter().enumerate() {
                if let T9Token::ExactLetter(req) = tok {
                    if !wb[idx].eq_ignore_ascii_case(&req) {
                        return false;
                    }
                }
            }
            true
        };

        let mut seen = HashMap::new();
        for c in &self.candidates {
            seen.insert(c.text.clone(), true);
        }

        if trie_alive {
            // 1) 精确等长单词优先
            let (_, _, w_start, w_count) = dict.en_node_info(node);
            for wi in 0..w_count {
                let wref = dict.en_word_at(w_start + wi);
                if !matches_exact_constraints(wref.text) {
                    continue;
                }
                let disp = self.apply_en_shift(wref.text);
                if seen.insert(disp.clone(), true).is_none() {
                    self.candidates.push(T9Candidate {
                        text: disp,
                        consumed_tokens: n,
                        syllable_ids: Vec::new(),
                        is_full_sentence: true,
                        score: 20_000 + (wref.score_q8 as i32),
                    });
                }
            }

            // 2) 前缀联想补全（例如按 `4-3-5-5` 即补全出 `hello`、`4-4-8-4` 补全出 `GitHub`）
            let mut bfs = std::collections::VecDeque::new();
            bfs.push_back((node, 0u8));
            let mut completions: Vec<(i32, String)> = Vec::new();
            let mut visited = 0usize;

            while let Some((u, depth)) = bfs.pop_front() {
                visited += 1;
                if visited > 140 {
                    break;
                }
                let (first_child, mask, ws, wc) = dict.en_node_info(u);
                if depth > 0 {
                    for wi in 0..wc.min(6) {
                        let wref = dict.en_word_at(ws + wi);
                        if matches_exact_constraints(wref.text) {
                            let sc = (wref.score_q8 as i32) - (depth as i32) * 280;
                            completions.push((sc, self.apply_en_shift(wref.text)));
                        }
                    }
                }
                if depth < 5 && mask != 0 {
                    let child_cnt = mask.count_ones();
                    for rank in 0..child_cnt {
                        bfs.push_back((first_child + rank, depth + 1));
                    }
                }
            }

            completions.sort_by(|a, b| b.0.cmp(&a.0));
            for (sc, disp) in completions {
                if seen.insert(disp.clone(), true).is_none() {
                    self.candidates.push(T9Candidate {
                        text: disp,
                        consumed_tokens: n,
                        syllable_ids: Vec::new(),
                        is_full_sentence: true,
                        score: sc,
                    });
                    if self.candidates.len() >= 36 {
                        break;
                    }
                }
            }
        }

        // 附加原始数字串候选（方便在英文态直接选数字）
        let raw_digits = self.raw_tokens_fallback_string();
        if !raw_digits.is_empty() && seen.insert(raw_digits.clone(), true).is_none() {
            self.candidates.push(T9Candidate {
                text: raw_digits,
                consumed_tokens: n,
                syllable_ids: Vec::new(),
                is_full_sentence: true,
                score: 100,
            });
        }

        // 英文左栏：提取候选词前 `min(len, 3)` 字母前缀供一键锁定筛选
        let prefix_len = clean_tokens.len().min(3);
        let mut pref_seen = HashMap::new();
        for c in &self.candidates {
            if c.text.len() >= prefix_len && c.text.bytes().take(prefix_len).all(|b| b.is_ascii_alphabetic()) {
                let p = c.text[..prefix_len].to_ascii_lowercase();
                if pref_seen.insert(p.clone(), true).is_none() {
                    self.filters.push(PinyinFilter {
                        label: p,
                        syllable_id: None,
                        token_span: prefix_len,
                    });
                    if self.filters.len() >= 10 {
                        break;
                    }
                }
            }
        }

        self.preedit_display = self
            .candidates
            .first()
            .map(|c| {
                let take = clean_tokens.len().min(c.text.len());
                c.text[..take].to_string()
            })
            .unwrap_or_else(|| self.raw_tokens_fallback_string());
    }

    fn raw_tokens_fallback_string(&self) -> String {
        tokens_slice_to_raw(&self.tokens)
    }
}

fn multitap_char_for(digit: u8, idx: usize) -> char {
    let letters = t9_digit_letters(digit);
    if idx < letters.len() {
        letters[idx] as char
    } else {
        (b'0' + digit) as char
    }
}

fn tokens_slice_to_raw(tokens: &[T9Token]) -> String {
    let mut s = String::with_capacity(tokens.len());
    for &t in tokens {
        match t {
            T9Token::Digit(d) => s.push((b'0' + d) as char),
            T9Token::ExactLetter(b) => s.push(b as char),
            T9Token::Sep => s.push('\''),
        }
    }
    s
}

#[inline]
fn tokens_match_syllable(tokens: &[T9Token], spec: &crate::t9_dict::SyllableSpec) -> bool {
    if tokens.len() > spec.len as usize {
        return false;
    }
    for (idx, &tok) in tokens.iter().enumerate() {
        match tok {
            T9Token::Digit(d) => {
                if spec.digits[idx] != d {
                    return false;
                }
            }
            T9Token::ExactLetter(ch) => {
                if spec.ascii.get(idx).copied() != Some(ch) {
                    return false;
                }
            }
            T9Token::Sep => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tap_digits(eng: &mut T9Engine, digits: &str) {
        let now = Instant::now();
        for ch in digits.chars() {
            match ch {
                '\'' => {
                    eng.on_separator_or_apostrophe();
                }
                '1'..='9' => {
                    eng.on_digit_key((ch as u8) - b'0', now);
                }
                _ => {}
            }
        }
    }

    #[test]
    fn t9_zh_basic_words_and_left_filter_pinning_work() {
        let mut eng = T9Engine::with_user_dict(UserT9Dict::new_in_memory());
        // 64426 -> ni'hao ("你好")
        tap_digits(&mut eng, "64426");
        assert!(!eng.candidates.is_empty());
        assert_eq!(eng.candidates[0].text, "你好");

        // Left filter strip should contain both "ni" and "mi"
        let labels: Vec<&str> = eng.filters.iter().map(|f| f.label.as_str()).collect();
        assert!(labels.contains(&"ni"), "filters={:?}", labels);
        assert!(labels.contains(&"mi"), "filters={:?}", labels);

        // Pin "mi" on left sidebar -> candidates immediately filter to mi'hao / mi'gao!
        let mi_idx = eng.filters.iter().position(|f| f.label == "mi").unwrap();
        eng.select_filter(mi_idx);
        assert!(
            eng.candidates
                .iter()
                .take(5)
                .any(|c| c.text.starts_with('米') || c.text.starts_with('迷') || c.text.starts_with('密')),
            "after pinning mi, top candidates={:?}",
            &eng.candidates[..eng.candidates.len().min(5)]
        );

        // First backspace unpins "mi" and restores "你好" to #1
        assert_eq!(eng.on_backspace(), T9Output::None);
        assert_eq!(eng.candidates[0].text, "你好");
    }

    #[test]
    fn t9_zh_viterbi_whole_sentence_and_tech_vocabulary() {
        let mut eng = T9Engine::with_user_dict(UserT9Dict::new_in_memory());
        // 969426464 -> wo xiang ni ("我想你")
        tap_digits(&mut eng, "969426464");
        assert_eq!(eng.candidates[0].text, "我想你");

        eng.clear_composition();
        // 5484664437487832 -> jiu gong ge shu ru fa ("九宫格输入法")
        tap_digits(&mut eng, "5484664437487832");
        assert_eq!(eng.candidates[0].text, "九宫格输入法");
    }

    #[test]
    fn t9_zh_apostrophe_separator_disambiguates_syllables() {
        let mut eng = T9Engine::with_user_dict(UserT9Dict::new_in_memory());
        // 94'26 -> xi'an ("西安") instead of xian ("先"/"现")
        tap_digits(&mut eng, "94'26");
        let top5: Vec<&str> = eng.candidates.iter().take(5).map(|c| c.text.as_str()).collect();
        assert!(top5.contains(&"西安"), "94'26 top5={:?}", top5);
    }

    #[test]
    fn t9_zh_partial_commit_and_backspace_rollback_work() {
        let mut eng = T9Engine::with_user_dict(UserT9Dict::new_in_memory());
        // 6442696 -> ni hao wo ("你好" + "我")
        tap_digits(&mut eng, "6442696");
        let nihao_idx = eng
            .candidates
            .iter()
            .position(|c| c.text == "你好")
            .expect("你好 should be in prefix candidates");
        // Selecting prefix "你好" buffers it without premature commit
        assert_eq!(eng.commit_candidate(nihao_idx), T9Output::None);
        assert!(eng.preedit_display.starts_with("你好 "));
        assert!(eng.candidates.iter().take(5).any(|c| c.text == "我"));

        // Pressing backspace rolls back the partial selection back to full "6442696"
        assert_eq!(eng.on_backspace(), T9Output::None);
        assert!(eng.committed_segments.is_empty());
        assert_eq!(eng.tokens.len(), 7);

        // Select "你好" again, then select "我" -> commits full "你好我" in one clean shot!
        let nihao_idx = eng.candidates.iter().position(|c| c.text == "你好").unwrap();
        assert_eq!(eng.commit_candidate(nihao_idx), T9Output::None);
        let wo_idx = eng.candidates.iter().position(|c| c.text == "我").unwrap();
        assert_eq!(
            eng.commit_candidate(wo_idx),
            T9Output::CommitText("你好我".into())
        );
        assert!(!eng.is_composing());
    }

    #[test]
    fn t9_en_continuous_prediction_shift_and_multitap_work() {
        let mut eng = T9Engine::with_user_dict(UserT9Dict::new_in_memory());
        eng.toggle_zh_en();
        assert_eq!(eng.sub_mode, T9SubMode::EnT9);

        // 43556 -> "hello"
        tap_digits(&mut eng, "43556");
        let top3: Vec<&str> = eng.candidates.iter().take(3).map(|c| c.text.as_str()).collect();
        assert!(top3.contains(&"hello"), "en 43556 top3={:?}", top3);

        // One-shot Shift -> "Hello"
        eng.on_shift_tap(Instant::now());
        assert_eq!(eng.shift_state, StickyState::OneShot);
        assert!(eng.candidates.iter().take(3).any(|c| c.text == "Hello"));
        let hello_idx = eng.candidates.iter().position(|c| c.text == "Hello").unwrap();
        assert_eq!(
            eng.commit_candidate(hello_idx),
            T9Output::CommitText("Hello".into())
        );
        assert_eq!(eng.shift_state, StickyState::Off);

        // Multi-tap [拼字母] sub-mode: tap '2' twice quickly -> 'b'
        eng.toggle_en_multitap();
        assert!(eng.en_multitap);
        let t0 = Instant::now();
        assert_eq!(eng.on_digit_key(2, t0), T9Output::None);
        assert_eq!(
            eng.on_digit_key(2, t0 + Duration::from_millis(120)),
            T9Output::None
        );
        assert_eq!(eng.on_space(), T9Output::CommitText("b".into()));
    }

    #[test]
    fn secure_mode_suppresses_user_dict_disk_writes_and_clears_residual_composition() {
        let tmp_tsv = std::env::temp_dir().join(format!(
            "gesturegear-test-t9-secure-{}.tsv",
            std::process::id()
        ));
        let _ = fs::remove_file(&tmp_tsv);

        let mut dict = UserT9Dict {
            path: Some(tmp_tsv.clone()),
            ..UserT9Dict::default()
        };
        dict.record_commit("测试", &[10, 20]);
        let initial_disk = fs::read_to_string(&tmp_tsv).expect("initial user dict persisted");
        assert!(initial_disk.contains("测试\t"));

        let mut eng = T9Engine::with_user_dict(dict);
        eng.suppress_user_dict_learning = true;
        let t0 = Instant::now();
        for d in [6, 4, 4, 2, 6] {
            eng.on_digit_key(d, t0);
        }
        assert!(eng.is_composing());
        let out = eng.commit_candidate(0);
        assert!(matches!(out, T9Output::CommitText(ref s) if !s.is_empty()));

        let after_secure_disk = fs::read_to_string(&tmp_tsv).expect("tsv still readable");
        assert_eq!(
            after_secure_disk, initial_disk,
            "secure mode must never append committed words to t9_user.tsv"
        );
        assert!(eng.last_committed_word.is_empty());

        for d in [6, 4] {
            eng.on_digit_key(d, t0);
        }
        assert!(eng.is_composing());
        eng.clear_composition();
        assert!(!eng.is_composing());
        assert!(eng.candidates.is_empty());
        assert!(eng.preedit_display.is_empty());

        let _ = fs::remove_file(&tmp_tsv);
    }
}
