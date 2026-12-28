use std::io::Read;
use std::sync::OnceLock;

use flate2::read::ZlibDecoder;

static EMBEDDED_T9_DICT_ZZ: &[u8] = include_bytes!("../assets/t9_dict.bin.zz");
static GLOBAL_T9_DICT: OnceLock<T9Dictionary> = OnceLock::new();

const HEADER_LEN: usize = 40;
const SYL_STRIDE: usize = 16;
const ZH_NODE_STRIDE: usize = 12;
const ZH_EDGE_STRIDE: usize = 6;
const ZH_WORD_STRIDE: usize = 8;
const BIGRAM_STRIDE: usize = 8;
const EN_NODE_STRIDE: usize = 12;
const EN_WORD_STRIDE: usize = 8;

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct SyllableSpec {
    pub id: u16,
    /// UI 展示拼音（含 `lü` / `nü`）
    pub display: Box<str>,
    /// ASCII 归一化拼音（`ü` 记作 `v`，用于长按单字母精确约束匹配）
    pub ascii: Box<[u8]>,
    pub digits: [u8; 6],
    pub len: u8,
    pub initial_digit: u8,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub struct ZhWordRef<'a> {
    pub text: &'a str,
    pub char_count: u8,
    pub score_q8: u16,
}

#[derive(Debug, Clone, Copy)]
pub struct EnWordRef<'a> {
    pub text: &'a str,
    pub score_q8: u16,
}

pub struct T9Dictionary {
    raw: Vec<u8>,
    pub syllables: Vec<SyllableSpec>,
    /// 按首数字键 `2..=9`（下标 `0..8`）预分组的音节 ID 列表，加速 DAG 构建
    pub syllables_by_initial: [Vec<u16>; 8],
    zh_nodes_off: usize,
    zh_node_count: usize,
    zh_edges_off: usize,
    zh_edge_count: usize,
    zh_words_off: usize,
    zh_word_count: usize,
    bigrams_off: usize,
    bigram_count: usize,
    en_nodes_off: usize,
    en_node_count: usize,
    en_words_off: usize,
    en_word_count: usize,
    pool_off: usize,
    pool_len: usize,
}

#[inline]
pub fn ascii_letter_to_t9(b: u8) -> Option<u8> {
    let lower = b.to_ascii_lowercase();
    let d = match lower {
        b'a' | b'b' | b'c' => 2,
        b'd' | b'e' | b'f' => 3,
        b'g' | b'h' | b'i' => 4,
        b'j' | b'k' | b'l' => 5,
        b'm' | b'n' | b'o' => 6,
        b'p' | b'q' | b'r' | b's' => 7,
        b't' | b'u' | b'v' => 8,
        b'w' | b'x' | b'y' | b'z' => 9,
        _ => return None,
    };
    Some(d)
}

#[inline]
pub fn t9_digit_letters(digit: u8) -> &'static [u8] {
    match digit {
        2 => b"abc",
        3 => b"def",
        4 => b"ghi",
        5 => b"jkl",
        6 => b"mno",
        7 => b"pqrs",
        8 => b"tuv",
        9 => b"wxyz",
        _ => b"",
    }
}

#[inline]
pub fn fnv1a_24(bytes: &[u8]) -> u32 {
    let mut h: u32 = 0x811C_9DC5;
    for &b in bytes {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    let folded = ((h >> 24) ^ (h & 0x00FF_FFFF)) & 0x00FF_FFFF;
    if folded != 0 {
        folded
    } else {
        1
    }
}

#[inline]
fn read_u16_le(buf: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([buf[off], buf[off + 1]])
}

#[inline]
fn read_u32_le(buf: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

#[inline]
fn read_u64_le(buf: &[u8], off: usize) -> u64 {
    u64::from_le_bytes([
        buf[off],
        buf[off + 1],
        buf[off + 2],
        buf[off + 3],
        buf[off + 4],
        buf[off + 5],
        buf[off + 6],
        buf[off + 7],
    ])
}

pub fn global_t9_dict() -> &'static T9Dictionary {
    GLOBAL_T9_DICT.get_or_init(|| {
        T9Dictionary::from_compressed(EMBEDDED_T9_DICT_ZZ)
            .expect("[gesturegear] 内置 T9 词库解压校验失败")
    })
}

impl T9Dictionary {
    pub fn from_compressed(compressed: &[u8]) -> Result<Self, &'static str> {
        let mut decoder = ZlibDecoder::new(compressed);
        let mut raw = Vec::with_capacity(4 * 1024 * 1024 + 512 * 1024);
        decoder
            .read_to_end(&mut raw)
            .map_err(|_| "zlib 解压失败")?;
        Self::from_raw_bytes(raw)
    }

    pub fn from_raw_bytes(raw: Vec<u8>) -> Result<Self, &'static str> {
        if raw.len() < HEADER_LEN || &raw[0..4] != b"GGT9" {
            return Err("GGT9 魔数不匹配");
        }
        let version = read_u32_le(&raw, 4);
        if version != 1 {
            return Err("不支持的 GGT9 词库版本");
        }

        let syl_count = read_u32_le(&raw, 8) as usize;
        let zh_node_count = read_u32_le(&raw, 12) as usize;
        let zh_edge_count = read_u32_le(&raw, 16) as usize;
        let zh_word_count = read_u32_le(&raw, 20) as usize;
        let bigram_count = read_u32_le(&raw, 24) as usize;
        let en_node_count = read_u32_le(&raw, 28) as usize;
        let en_word_count = read_u32_le(&raw, 32) as usize;
        let pool_len = read_u32_le(&raw, 36) as usize;

        let syl_off = HEADER_LEN;
        let zh_nodes_off = syl_off + syl_count * SYL_STRIDE;
        let zh_edges_off = zh_nodes_off + zh_node_count * ZH_NODE_STRIDE;
        let zh_words_off = zh_edges_off + zh_edge_count * ZH_EDGE_STRIDE;
        let bigrams_off = zh_words_off + zh_word_count * ZH_WORD_STRIDE;
        let en_nodes_off = bigrams_off + bigram_count * BIGRAM_STRIDE;
        let en_words_off = en_nodes_off + en_node_count * EN_NODE_STRIDE;
        let pool_off = en_words_off + en_word_count * EN_WORD_STRIDE;
        let expected_total = pool_off + pool_len;

        if raw.len() != expected_total {
            return Err("GGT9 段偏移长度不一致");
        }

        let mut syllables = Vec::with_capacity(syl_count);
        let mut syllables_by_initial: [Vec<u16>; 8] = Default::default();

        for idx in 0..syl_count {
            let off = syl_off + idx * SYL_STRIDE;
            let py_off = read_u32_le(&raw, off) as usize;
            let py_len = raw[off + 4] as usize;
            let t9_len = raw[off + 5];
            let initial_digit = raw[off + 6];
            let mut digits = [0u8; 6];
            digits.copy_from_slice(&raw[off + 8..off + 14]);

            let s_slice = &raw[pool_off + py_off..pool_off + py_off + py_len];
            let disp = std::str::from_utf8(s_slice).map_err(|_| "音节 UTF-8 非法")?;
            let ascii_str = disp.replace('ü', "v");

            let sid = idx as u16;
            if (2..=9).contains(&initial_digit) {
                syllables_by_initial[(initial_digit - 2) as usize].push(sid);
            }
            syllables.push(SyllableSpec {
                id: sid,
                display: disp.into(),
                ascii: ascii_str.into_bytes().into_boxed_slice(),
                digits,
                len: t9_len,
                initial_digit,
            });
        }

        Ok(Self {
            raw,
            syllables,
            syllables_by_initial,
            zh_nodes_off,
            zh_node_count,
            zh_edges_off,
            zh_edge_count,
            zh_words_off,
            zh_word_count,
            bigrams_off,
            bigram_count,
            en_nodes_off,
            en_node_count,
            en_words_off,
            en_word_count,
            pool_off,
            pool_len,
        })
    }

    #[inline]
    fn pool_str(&self, off: usize, len: usize) -> &str {
        let end = (off + len).min(self.pool_len);
        let bytes = &self.raw[self.pool_off + off..self.pool_off + end];
        std::str::from_utf8(bytes).unwrap_or("")
    }

    /// 在中文音节 Trie 中从 `node_idx` 沿 `syllable_id` 前进一步
    #[inline]
    pub fn zh_step(&self, node_idx: u32, syllable_id: u16) -> Option<u32> {
        let ni = node_idx as usize;
        if ni >= self.zh_node_count {
            return None;
        }
        let noff = self.zh_nodes_off + ni * ZH_NODE_STRIDE;
        let edge_start = read_u32_le(&self.raw, noff) as usize;
        let edge_count = read_u16_le(&self.raw, noff + 4) as usize;
        if edge_count == 0 || edge_start + edge_count > self.zh_edge_count {
            return None;
        }

        let mut lo = 0usize;
        let mut hi = edge_count;
        while lo < hi {
            let mid = (lo + hi) >> 1;
            let eoff = self.zh_edges_off + (edge_start + mid) * ZH_EDGE_STRIDE;
            let mid_sid = read_u16_le(&self.raw, eoff);
            if mid_sid < syllable_id {
                lo = mid + 1;
            } else if mid_sid > syllable_id {
                hi = mid;
            } else {
                return Some(read_u32_le(&self.raw, eoff + 2));
            }
        }
        None
    }

    #[inline]
    pub fn zh_node_word_range(&self, node_idx: u32) -> (usize, usize) {
        let ni = node_idx as usize;
        if ni >= self.zh_node_count {
            return (0, 0);
        }
        let noff = self.zh_nodes_off + ni * ZH_NODE_STRIDE;
        let word_count = read_u16_le(&self.raw, noff + 6) as usize;
        let word_start = read_u32_le(&self.raw, noff + 8) as usize;
        if word_start + word_count > self.zh_word_count {
            return (0, 0);
        }
        (word_start, word_count)
    }

    #[inline]
    pub fn zh_word_at(&self, word_idx: usize) -> ZhWordRef<'_> {
        let woff = self.zh_words_off + word_idx * ZH_WORD_STRIDE;
        let u_off = read_u32_le(&self.raw, woff) as usize;
        let u_len = self.raw[woff + 4] as usize;
        let char_count = self.raw[woff + 5];
        let score_q8 = read_u16_le(&self.raw, woff + 6);
        ZhWordRef {
            text: self.pool_str(u_off, u_len),
            char_count,
            score_q8,
        }
    }

    #[allow(dead_code)]
    pub fn find_syllable_id(&self, ascii_py: &str) -> Option<u16> {
        let norm = ascii_py.trim().to_ascii_lowercase().replace('ü', "v");
        let target = norm.as_bytes();
        self.syllables
            .binary_search_by(|s| s.ascii.as_ref().cmp(target))
            .ok()
            .map(|idx| idx as u16)
    }

    /// 查询二元转移加分 `(prev_word -> curr_word)`，未命中返回 0
    #[inline]
    pub fn bigram_bonus(&self, prev_word: &str, curr_word: &str) -> i32 {
        if prev_word.is_empty() || curr_word.is_empty() || self.bigram_count == 0 {
            return 0;
        }
        let h1 = fnv1a_24(prev_word.as_bytes()) as u64;
        let h2 = fnv1a_24(curr_word.as_bytes()) as u64;
        let key48 = (h1 << 24) | h2;

        let mut lo = 0usize;
        let mut hi = self.bigram_count;
        while lo < hi {
            let mid = (lo + hi) >> 1;
            let val = read_u64_le(&self.raw, self.bigrams_off + mid * BIGRAM_STRIDE);
            let mid_key = val >> 16;
            if mid_key < key48 {
                lo = mid + 1;
            } else if mid_key > key48 {
                hi = mid;
            } else {
                return (val & 0xFFFF) as i32;
            }
        }
        0
    }

    /// 在英文 BFS Bitmask Trie 中从 `node_idx` 沿数字键 `2..=9` 前进一步
    #[inline]
    pub fn en_step(&self, node_idx: u32, digit: u8) -> Option<u32> {
        if !(2..=9).contains(&digit) {
            return None;
        }
        let ni = node_idx as usize;
        if ni >= self.en_node_count {
            return None;
        }
        let noff = self.en_nodes_off + ni * EN_NODE_STRIDE;
        let mask = self.raw[noff + 10];
        let bit = 1u8 << (digit - 2);
        if (mask & bit) == 0 {
            return None;
        }
        let first_child = read_u32_le(&self.raw, noff);
        let rank = (mask & (bit - 1)).count_ones();
        Some(first_child + rank)
    }

    #[inline]
    pub fn en_node_info(&self, node_idx: u32) -> (u32, u8, usize, usize) {
        let ni = node_idx as usize;
        if ni >= self.en_node_count {
            return (0, 0, 0, 0);
        }
        let noff = self.en_nodes_off + ni * EN_NODE_STRIDE;
        let first_child = read_u32_le(&self.raw, noff);
        let word_start = read_u32_le(&self.raw, noff + 4) as usize;
        let word_count = read_u16_le(&self.raw, noff + 8) as usize;
        let mask = self.raw[noff + 10];
        if word_start + word_count > self.en_word_count {
            return (first_child, mask, 0, 0);
        }
        (first_child, mask, word_start, word_count)
    }

    #[inline]
    pub fn en_word_at(&self, word_idx: usize) -> EnWordRef<'_> {
        let woff = self.en_words_off + word_idx * EN_WORD_STRIDE;
        let u_off = read_u32_le(&self.raw, woff) as usize;
        let u_len = self.raw[woff + 4] as usize;
        let score_q8 = read_u16_le(&self.raw, woff + 6);
        EnWordRef {
            text: self.pool_str(u_off, u_len),
            score_q8,
        }
    }
}
