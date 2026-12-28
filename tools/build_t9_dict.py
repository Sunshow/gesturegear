#!/usr/bin/env python3
"""
Offline compiler for GestureGear's built-in T9 Chinese + Bigram + English dictionary.

All input lexicon sources are MIT-licensed:
  - mozillazg/pinyin-data (MIT)
  - mozillazg/phrase-pinyin-data (MIT)
  - fxsjy/jieba dict.txt (MIT)
  - hermitdave/FrequencyWords zh_cn_50k & en_50k (MIT)

Output binary format: GGT9 v1 compressed with zlib level 9 -> assets/t9_dict.bin.zz
"""

import argparse
import collections
import math
import os
import struct
import sys
import unicodedata
import zlib

# Standard modern Mandarin Hanyu Pinyin syllables (with 'v' representing 'ü').
VALID_SYLLABLES = sorted(set([
    "a", "ai", "an", "ang", "ao",
    "ba", "bai", "ban", "bang", "bao", "bei", "ben", "beng", "bi", "bian", "biao", "bie", "bin", "bing", "bo", "bu",
    "ca", "cai", "can", "cang", "cao", "ce", "cen", "ceng", "cha", "chai", "chan", "chang", "chao", "che", "chen", "cheng", "chi", "chong", "chou", "chu", "chua", "chuai", "chuan", "chuang", "chui", "chun", "chuo", "ci", "cong", "cou", "cu", "cuan", "cui", "cun", "cuo",
    "da", "dai", "dan", "dang", "dao", "de", "dei", "den", "deng", "di", "dia", "dian", "diao", "die", "ding", "diu", "dong", "dou", "du", "duan", "dui", "dun", "duo",
    "e", "ei", "en", "eng", "er",
    "fa", "fan", "fang", "fei", "fen", "feng", "fiao", "fo", "fou", "fu",
    "ga", "gai", "gan", "gang", "gao", "ge", "gei", "gen", "geng", "gong", "gou", "gu", "gua", "guai", "guan", "guang", "gui", "gun", "guo",
    "ha", "hai", "han", "hang", "hao", "he", "hei", "hen", "heng", "hong", "hou", "hu", "hua", "huai", "huan", "huang", "hui", "hun", "huo",
    "ji", "jia", "jian", "jiang", "jiao", "jie", "jin", "jing", "jiong", "jiu", "ju", "juan", "jue", "jun",
    "ka", "kai", "kan", "kang", "kao", "ke", "kei", "ken", "keng", "kong", "kou", "ku", "kua", "kuai", "kuan", "kuang", "kui", "kun", "kuo",
    "la", "lai", "lan", "lang", "lao", "le", "lei", "leng", "li", "lia", "lian", "liang", "liao", "lie", "lin", "ling", "liu", "lo", "long", "lou", "lu", "luan", "lun", "luo", "lv", "lve",
    "ma", "mai", "man", "mang", "mao", "me", "mei", "men", "meng", "mi", "mian", "miao", "mie", "min", "ming", "miu", "mo", "mou", "mu",
    "na", "nai", "nan", "nang", "nao", "ne", "nei", "nen", "neng", "ni", "nian", "niang", "niao", "nie", "nin", "ning", "niu", "nong", "nou", "nu", "nuan", "nuo", "nv", "nve",
    "o", "ou",
    "pa", "pai", "pan", "pang", "pao", "pei", "pen", "peng", "pi", "pian", "piao", "pie", "pin", "ping", "po", "pou", "pu",
    "qi", "qia", "qian", "qiang", "qiao", "qie", "qin", "qing", "qiong", "qiu", "qu", "quan", "que", "qun",
    "ran", "rang", "rao", "re", "ren", "reng", "ri", "rong", "rou", "ru", "rua", "ruan", "rui", "run", "ruo",
    "sa", "sai", "san", "sang", "sao", "se", "sen", "seng", "sha", "shai", "shan", "shang", "shao", "she", "shei", "shen", "sheng", "shi", "shou", "shu", "shua", "shuai", "shuan", "shuang", "shui", "shun", "shuo", "si", "song", "sou", "su", "suan", "sui", "sun", "suo",
    "ta", "tai", "tan", "tang", "tao", "te", "tei", "teng", "ti", "tian", "tiao", "tie", "ting", "tong", "tou", "tu", "tuan", "tui", "tun", "tuo",
    "wa", "wai", "wan", "wang", "wei", "wen", "weng", "wo", "wu",
    "xi", "xia", "xian", "xiang", "xiao", "xie", "xin", "xing", "xiong", "xiu", "xu", "xuan", "xue", "xun",
    "ya", "yan", "yang", "yao", "ye", "yi", "yin", "ying", "yo", "yong", "you", "yu", "yuan", "yue", "yun",
    "za", "zai", "zan", "zang", "zao", "ze", "zei", "zen", "zeng", "zha", "zhai", "zhan", "zhang", "zhao", "zhe", "zhei", "zhen", "zheng", "zhi", "zhong", "zhou", "zhu", "zhua", "zhuai", "zhuan", "zhuang", "zhui", "zhun", "zhuo", "zi", "zong", "zou", "zu", "zuan", "zui", "zun", "zuo",
]))
VALID_SYLLABLE_SET = set(VALID_SYLLABLES)

CHAR_TO_T9 = {
    'a': 2, 'b': 2, 'c': 2,
    'd': 3, 'e': 3, 'f': 3,
    'g': 4, 'h': 4, 'i': 4,
    'j': 5, 'k': 5, 'l': 5,
    'm': 6, 'n': 6, 'o': 6,
    'p': 7, 'q': 7, 'r': 7, 's': 7,
    't': 8, 'u': 8, 'v': 8,
    'w': 9, 'x': 9, 'y': 9, 'z': 9,
}

# Preferred default readings when a character appears inside an unknown compound word.
COMPOUND_CHAR_DEFAULT = {
    '长': 'chang',
    '么': 'me',
    '重': 'zhong',
    '行': 'xing',
    '乐': 'le',
    '传': 'chuan',
    '单': 'dan',
    '参': 'can',
    '便': 'bian',
    '数': 'shu',
    '大': 'da',
    '没': 'mei',
    '会': 'hui',
    '都': 'dou',
    '还': 'hai',
    '说': 'shuo',
    '得': 'de',
    '着': 'zhe',
    '地': 'di',
    '了': 'le',
    '的': 'de',
    '觉': 'jue',
    '调': 'tiao',
    '处': 'chu',
    '盛': 'sheng',
    '强': 'qiang',
    '弹': 'tan',
    '省': 'sheng',
    '奇': 'qi',
    '藏': 'cang',
    '度': 'du',
    '率': 'lv',
    '假': 'jia',
    '曾': 'ceng',
    '朝': 'chao',
    '相': 'xiang',
    '难': 'nan',
    '好': 'hao',
    '看': 'kan',
    '干': 'gan',
    '空': 'kong',
    '正': 'zheng',
    '更': 'geng',
    '只': 'zhi',
    '中': 'zhong',
    '为': 'wei',
    '要': 'yao',
    '发': 'fa',
    '种': 'zhong',
    '过': 'guo',
}

# Well-known polyphonic single characters whose secondary reading is very common in daily typing.
COMMON_SECONDARY_SINGLE = {
    ('长', 'chang'), ('长', 'zhang'),
    ('重', 'chong'), ('行', 'hang'),
    ('乐', 'yue'), ('觉', 'jiao'),
    ('了', 'liao'), ('得', 'dei'),
    ('着', 'zhao'), ('还', 'huan'),
    ('地', 'de'), ('都', 'du'),
    ('会', 'kuai'), ('没', 'mo'),
    ('调', 'diao'), ('调', 'tiao'),
    ('参', 'shen'), ('传', 'zhuan'),
    ('单', 'shan'), ('便', 'pian'),
    ('弹', 'dan'), ('藏', 'zang'),
    ('省', 'xing'), ('奇', 'ji'),
    ('假', 'jia'), ('曾', 'zeng'),
    ('朝', 'zhao'), ('率', 'shuai'),
    ('大', 'dai'), ('说', 'shui'),
    ('数', 'shuo'), ('什', 'shi'),
}

# Curated phrase overrides & modern desktop / AI / Vibe Coding vocabulary.
CURATED_PHRASES = [
    ("你好", "ni hao", 900000),
    ("我想", "wo xiang", 850000),
    ("我要", "wo yao", 720000),
    ("我是", "wo shi", 780000),
    ("我们", "wo men", 1500000),
    ("你们", "ni men", 950000),
    ("他们", "ta men", 1100000),
    ("什么", "shen me", 1800000),
    ("怎么", "zen me", 1450000),
    ("这么", "zhe me", 760000),
    ("那么", "na me", 760000),
    ("多么", "duo me", 180000),
    ("为什么", "wei shen me", 920000),
    ("怎么样", "zen me yang", 560000),
    ("怎么办", "zen me ban", 520000),
    ("是不是", "shi bu shi", 680000),
    ("能不能", "neng bu neng", 420000),
    ("好不好", "hao bu hao", 380000),
    ("可以吗", "ke yi ma", 360000),
    ("没问题", "mei wen ti", 620000),
    ("不知道", "bu zhi dao", 780000),
    ("知道了", "zhi dao le", 420000),
    ("好的", "hao de", 880000),
    ("可以", "ke yi", 1600000),
    ("现在", "xian zai", 1300000),
    ("已经", "yi jing", 1150000),
    ("今天", "jin tian", 1100000),
    ("明天", "ming tian", 780000),
    ("昨天", "zuo tian", 620000),
    ("晚上", "wan shang", 740000),
    ("早上", "zao shang", 520000),
    ("下午", "xia wu", 540000),
    ("时候", "shi hou", 980000),
    ("觉得", "jue de", 980000),
    ("记得", "ji de", 520000),
    ("懂得", "dong de", 220000),
    ("值得", "zhi de", 340000),
    ("了解", "liao jie", 520000),
    ("受不了", "shou bu liao", 240000),
    ("差不多", "cha bu duo", 380000),
    ("一会儿", "yi hui er", 260000),
    ("一下", "yi xia", 1100000),
    ("一个", "yi ge", 1600000),
    ("一些", "yi xie", 720000),
    ("一起", "yi qi", 820000),
    ("一直", "yi zhi", 680000),
    ("一定", "yi ding", 660000),
    ("一样", "yi yang", 740000),
    ("一般", "yi ban", 480000),
    ("银行", "yin hang", 450000),
    ("行业", "hang ye", 420000),
    ("行情", "hang qing", 180000),
    ("同行", "tong hang", 160000),
    ("命令行", "ming ling hang", 240000),
    ("换行", "huan hang", 180000),
    ("长大", "zhang da", 320000),
    ("成长", "cheng zhang", 340000),
    ("家长", "jia zhang", 280000),
    ("校长", "xiao zhang", 180000),
    ("长度", "chang du", 260000),
    ("长期", "chang qi", 280000),
    ("长按", "chang an", 260000),
    ("重庆", "chong qing", 340000),
    ("重新", "chong xin", 540000),
    ("重复", "chong fu", 320000),
    ("重写", "chong xie", 180000),
    ("重构", "chong gou", 320000),
    ("重启", "chong qi", 260000),
    ("重要", "zhong yao", 680000),
    ("重点", "zhong dian", 380000),
    ("严重", "yan zhong", 360000),
    ("快乐", "kuai le", 520000),
    ("音乐", "yin yue", 480000),
    ("乐器", "yue qi", 120000),
    ("着急", "zhao ji", 340000),
    ("睡着", "shui zhao", 220000),
    ("看着", "kan zhe", 380000),
    ("接着", "jie zhe", 280000),
    ("睡觉", "shui jiao", 420000),
    ("感觉", "gan jue", 680000),
    ("视觉", "shi jue", 240000),
    ("便宜", "pian yi", 320000),
    ("方便", "fang bian", 540000),
    ("随便", "sui bian", 340000),
    ("顺便", "shun bian", 240000),
    ("会计", "kuai ji", 180000),
    ("开会", "kai hui", 320000),
    ("调试", "tiao shi", 320000),
    ("调整", "tiao zheng", 460000),
    ("调节", "tiao jie", 220000),
    ("空调", "kong tiao", 260000),
    ("联调", "lian tiao", 240000),
    ("调用", "diao yong", 340000),
    ("调查", "diao cha", 340000),
    ("强调", "qiang diao", 260000),
    ("参数", "can shu", 380000),
    ("参加", "can jia", 380000),
    ("参与", "can yu", 340000),
    ("参考", "can kao", 360000),
    ("人参", "ren shen", 90000),
    ("单手", "dan shou", 240000),
    ("简单", "jian dan", 580000),
    ("菜单", "cai dan", 320000),
    ("处理", "chu li", 620000),
    ("好处", "hao chu", 260000),
    ("数字", "shu zi", 420000),
    ("数据", "shu ju", 640000),
    ("数据库", "shu ju ku", 340000),
    ("数组", "shu zu", 220000),
    ("函数", "han shu", 360000),
    ("还是", "hai shi", 1150000),
    ("还有", "hai you", 860000),
    ("还要", "hai yao", 480000),
    ("还原", "huan yuan", 240000),
    ("都是", "dou shi", 820000),
    ("都会", "dou hui", 420000),
    ("首都", "shou du", 180000),
    ("成都", "cheng du", 280000),
    # Modern Desktop / Touch / AI / Coding terms
    ("九宫格", "jiu gong ge", 520000),
    ("输入法", "shu ru fa", 560000),
    ("九宫格输入法", "jiu gong ge shu ru fa", 280000),
    ("悬浮球", "xuan fu qiu", 360000),
    ("触控板", "chu kong ban", 380000),
    ("软键盘", "ruan jian pan", 260000),
    ("虚拟键盘", "xu ni jian pan", 260000),
    ("快捷键", "kuai jie jian", 380000),
    ("剪贴板", "jian tie ban", 320000),
    ("候选词", "hou xuan ci", 280000),
    ("无障碍", "wu zhang ai", 240000),
    ("大模型", "da mo xing", 480000),
    ("智能体", "zhi neng ti", 420000),
    ("提示词", "ti shi ci", 360000),
    ("上下文", "shang xia wen", 380000),
    ("工作流", "gong zuo liu", 340000),
    ("工作区", "gong zuo qu", 260000),
    ("客户端", "ke hu duan", 380000),
    ("服务端", "fu wu duan", 340000),
    ("服务器", "fu wu qi", 480000),
    ("源代码", "yuan dai ma", 260000),
    ("二进制", "er jin zhi", 240000),
    ("单二进制", "dan er jin zhi", 180000),
    ("终端", "zhong duan", 420000),
    ("编辑器", "bian ji qi", 340000),
    ("浏览器", "liu lan qi", 420000),
    ("编译器", "bian yi qi", 240000),
    ("状态机", "zhuang tai ji", 260000),
    ("技术方案", "ji shu fang an", 380000),
    ("实现方案", "shi xian fang an", 320000),
    ("代码", "dai ma", 780000),
    ("方案", "fang an", 680000),
    ("实现", "shi xian", 760000),
    ("功能", "gong neng", 780000),
    ("配置", "pei zhi", 620000),
    ("接口", "jie kou", 540000),
    ("模块", "mo kuai", 460000),
    ("组件", "zu jian", 420000),
    ("架构", "jia gou", 460000),
    ("逻辑", "luo ji", 520000),
    ("性能", "xing neng", 480000),
    ("内存", "nei cun", 420000),
    ("缓存", "huan cun", 360000),
    ("异步", "yi bu", 280000),
    ("并发", "bing fa", 280000),
    ("线程", "xian cheng", 320000),
    ("编译", "bian yi", 440000),
    ("构建", "gou jian", 420000),
    ("测试", "ce shi", 680000),
    ("单测", "dan ce", 260000),
    ("单元测试", "dan yuan ce shi", 320000),
    ("提交", "ti jiao", 480000),
    ("分支", "fen zhi", 340000),
    ("合并", "he bing", 340000),
    ("回滚", "hui gun", 240000),
    ("部署", "bu shu", 380000),
    ("发布", "fa bu", 520000),
    ("报错", "bao cuo", 420000),
    ("排查", "pai cha", 320000),
    ("修复", "xiu fu", 480000),
    ("优化", "you hua", 540000),
    ("验证", "yan zheng", 440000),
    ("验证码", "yan zheng ma", 320000),
    ("二维码", "er wei ma", 340000),
    ("截图", "jie tu", 380000),
    ("录屏", "lu ping", 240000),
    ("全屏", "quan ping", 320000),
    ("分屏", "fen ping", 260000),
    ("微信", "wei xin", 680000),
    ("抖音", "dou yin", 460000),
    ("小红书", "xiao hong shu", 320000),
    ("深色模式", "shen se mo shi", 220000),
    ("见证奇迹", "jian zheng qi ji", 240000),
]

CURATED_EN_WORDS = [
    ("I", 30000000),
    ("hello", 4500000),
    ("world", 3800000),
    ("thanks", 3600000),
    ("please", 3500000),
    ("okay", 2800000),
    ("yes", 5500000),
    ("no", 6000000),
    ("GitHub", 900000),
    ("macOS", 850000),
    ("Linux", 850000),
    ("Wayland", 450000),
    ("Hyprland", 420000),
    ("Rust", 800000),
    ("Python", 800000),
    ("TypeScript", 650000),
    ("JavaScript", 700000),
    ("Claude", 750000),
    ("Gemini", 750000),
    ("Cursor", 650000),
    ("Agent", 750000),
    ("GestureGear", 500000),
    ("API", 950000),
    ("JSON", 850000),
    ("TOML", 550000),
    ("YAML", 550000),
    ("HTTP", 700000),
    ("HTTPS", 700000),
    ("SSH", 600000),
    ("URL", 750000),
    ("UI", 850000),
    ("UX", 500000),
    ("CLI", 600000),
    ("TUI", 420000),
    ("SDK", 550000),
    ("IDE", 600000),
    ("PR", 550000),
    ("CI", 500000),
    ("async", 650000),
    ("await", 620000),
    ("const", 680000),
    ("struct", 620000),
    ("enum", 550000),
    ("impl", 580000),
    ("trait", 520000),
    ("match", 680000),
    ("return", 950000),
    ("function", 850000),
    ("config", 820000),
    ("build", 920000),
    ("cargo", 620000),
    ("commit", 780000),
    ("push", 750000),
    ("pull", 750000),
    ("merge", 680000),
    ("branch", 680000),
    ("refactor", 580000),
    ("debug", 650000),
    ("error", 950000),
    ("test", 1200000),
    ("fix", 950000),
    ("feat", 520000),
    ("docs", 540000),
    ("plan", 950000),
]


def strip_tone(s: str) -> str:
    s = (
        s.replace("ü", "v")
        .replace("ǖ", "v")
        .replace("ǘ", "v")
        .replace("ǚ", "v")
        .replace("ǜ", "v")
        .replace("u:", "v")
    )
    nfkd = unicodedata.normalize("NFKD", s)
    out = "".join(c for c in nfkd if not unicodedata.combining(c)).lower()
    if out == "nue":
        out = "nve"
    elif out == "lue":
        out = "lve"
    return out


def display_pinyin(syl: str) -> str:
    return syl.replace("v", "ü")


def is_cjk_char(ch: str) -> bool:
    cp = ord(ch)
    return 0x4E00 <= cp <= 0x9FFF or cp == 0x3007


def is_cjk_word(w: str) -> bool:
    return len(w) >= 1 and all(is_cjk_char(c) for c in w)


def fnv1a_24(data: bytes) -> int:
    h = 0x811C9DC5
    for b in data:
        h ^= b
        h = (h * 0x01000193) & 0xFFFFFFFF
    # Fold 32-bit FNV-1a into 24 bits (non-zero)
    folded = ((h >> 24) ^ (h & 0xFFFFFF)) & 0xFFFFFF
    return folded if folded != 0 else 1


def freq_to_score_q8(freq: float) -> int:
    # Quantize log10(freq) * 512 into u16 [256..65000], 512 units = 10x frequency
    val = int(round((math.log10(max(freq, 1.0)) + 2.0) * 1024.0))
    return max(256, min(65000, val))


class StringPool:
    def __init__(self):
        self.buf = bytearray()
        self.offsets = {}

    def intern(self, s: str):
        b = s.encode("utf-8")
        key = b
        if key in self.offsets:
            return self.offsets[key], len(b)
        off = len(self.buf)
        self.buf.extend(b)
        self.offsets[key] = off
        return off, len(b)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--src-dir", required=True, help="Directory with MIT lexicon files")
    parser.add_argument("--out", required=True, help="Output .bin.zz path")
    parser.add_argument("--max-zh-words", type=int, default=95000, help="Max multi-char Chinese words")
    parser.add_argument("--max-bigrams", type=int, default=48000, help="Max Bigram pairs")
    parser.add_argument("--max-en-words", type=int, default=28000, help="Max English words")
    args = parser.parse_args()

    syl_to_id = {s: idx for idx, s in enumerate(VALID_SYLLABLES)}

    # 1. Load character pinyin readings
    char_pinyins = {}
    with open(os.path.join(args.src_dir, "pinyin.txt"), encoding="utf-8") as f:
        for line in f:
            if not line.startswith("U+"):
                continue
            code_part, rest = line.split(":", 1)
            cp = int(code_part[2:].strip(), 16)
            ch = chr(cp)
            if not is_cjk_char(ch):
                continue
            raw_list = rest.split("#")[0].strip().split(",")
            valid = []
            for item in raw_list:
                st = strip_tone(item.strip())
                if st in VALID_SYLLABLE_SET and st not in valid:
                    valid.append(st)
            if valid:
                char_pinyins[ch] = valid

    # 2. Load curated phrase_pinyin.txt
    phrase_py = {}
    with open(os.path.join(args.src_dir, "phrase_pinyin.txt"), encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            if not line or line.startswith("#") or ":" not in line:
                continue
            word, py_str = line.split(":", 1)
            word = word.strip()
            if not is_cjk_word(word):
                continue
            syls = [strip_tone(x) for x in py_str.strip().split()]
            if len(syls) == len(word) and all(s in VALID_SYLLABLE_SET for s in syls):
                phrase_py[word] = tuple(syls)

    for w, py_str, _ in CURATED_PHRASES:
        syls = tuple(py_str.split())
        assert len(syls) == len(w) and all(s in VALID_SYLLABLE_SET for s in syls), f"Invalid curated: {w} {syls}"
        phrase_py[w] = syls

    def infer_word_pinyin(word: str):
        if word in phrase_py:
            return phrase_py[word]
        n = len(word)
        out = []
        i = 0
        while i < n:
            matched = False
            for span in (4, 3, 2):
                if i + span <= n:
                    sub = word[i:i + span]
                    if sub in phrase_py:
                        out.extend(phrase_py[sub])
                        i += span
                        matched = True
                        break
            if not matched:
                ch = word[i]
                if ch in COMPOUND_CHAR_DEFAULT and COMPOUND_CHAR_DEFAULT[ch] in VALID_SYLLABLE_SET:
                    out.append(COMPOUND_CHAR_DEFAULT[ch])
                elif ch in char_pinyins:
                    out.append(char_pinyins[ch][0])
                else:
                    return None
                i += 1
        return tuple(out) if len(out) == n else None

    # 3. Load Chinese frequencies (jieba + conversational zh_cn_50k)
    zh_conv_freq = collections.Counter()
    with open(os.path.join(args.src_dir, "zh_cn_50k.txt"), encoding="utf-8") as f:
        for line in f:
            parts = line.strip().split()
            if len(parts) >= 2 and is_cjk_word(parts[0]):
                try:
                    zh_conv_freq[parts[0]] += int(parts[1])
                except ValueError:
                    pass

    jieba_freq = collections.Counter()
    with open(os.path.join(args.src_dir, "jieba_dict.txt"), encoding="utf-8") as f:
        for line in f:
            parts = line.strip().split()
            if len(parts) >= 2 and is_cjk_word(parts[0]):
                w = parts[0]
                if len(w) <= 8:
                    try:
                        jieba_freq[w] = max(jieba_freq[w], int(parts[1]))
                    except ValueError:
                        pass

    # Combine into unified Chinese entries: (word, syl_tuple) -> effective_freq
    single_char_entries = {}
    multi_word_candidates = {}

    all_single_chars = set(
        ch for ch in char_pinyins.keys()
        if (ch in jieba_freq or ch in zh_conv_freq or 0x4E00 <= ord(ch) <= 0x9FA5)
    )
    # Keep single characters that have any usage or fall in common 9000 chars
    scored_singles = []
    for ch in all_single_chars:
        base_f = jieba_freq.get(ch, 0) + 4.5 * zh_conv_freq.get(ch, 0)
        scored_singles.append((base_f, ch))
    scored_singles.sort(reverse=True)
    kept_singles = scored_singles[:9000]

    for base_f, ch in kept_singles:
        eff = max(base_f, 2.0)
        readings = char_pinyins.get(ch, [])
        for r_idx, syl in enumerate(readings[:3]):
            if r_idx == 0:
                f = eff
            elif (ch, syl) in COMMON_SECONDARY_SINGLE:
                f = max(eff * 0.48, 30.0)
            else:
                if base_f < 80:
                    continue
                f = max(eff * 0.06, 3.0)
            key = (ch, (syl_to_id[syl],))
            single_char_entries[key] = max(single_char_entries.get(key, 0.0), f)

    # Multi-char candidates
    all_multi_words = set(w for w in jieba_freq if 2 <= len(w) <= 8) | set(
        w for w in zh_conv_freq if 2 <= len(w) <= 8
    ) | set(w for w in phrase_py if 2 <= len(w) <= 8)

    for w in all_multi_words:
        f = jieba_freq.get(w, 0) + 5.0 * zh_conv_freq.get(w, 0)
        if w in phrase_py and f < 15:
            f = 15.0
        if f < 8:
            continue
        multi_word_candidates[w] = f

    for w, py_str, boost_f in CURATED_PHRASES:
        if len(w) == 1:
            syl_ids = (syl_to_id[py_str],)
            single_char_entries[(w, syl_ids)] = max(single_char_entries.get((w, syl_ids), 0.0), float(boost_f))
        else:
            multi_word_candidates[w] = max(multi_word_candidates.get(w, 0.0), float(boost_f))

    # Take top args.max_zh_words multi-character words
    sorted_multi = sorted(multi_word_candidates.items(), key=lambda kv: kv[1], reverse=True)[:args.max_zh_words]

    zh_entries = dict(single_char_entries)
    known_word_freq = {ch: base_f for base_f, ch in kept_singles if base_f > 0}

    for w, f in sorted_multi:
        py = infer_word_pinyin(w)
        if py is None:
            continue
        syl_ids = tuple(syl_to_id[s] for s in py)
        zh_entries[(w, syl_ids)] = max(zh_entries.get((w, syl_ids), 0.0), float(f))
        known_word_freq[w] = max(known_word_freq.get(w, 0.0), float(f))
        # Also index secondary reading for common polyphonic 2-char words if curated
        if w == "什么":
            # Users sometimes type 'shi me' or 'shen me'
            pass

    print(f"[build_t9_dict] Single char entries: {len(single_char_entries)}, Total Chinese entries: {len(zh_entries)}")

    # 4. Build Bigram transitions (prev_word -> curr_word)
    bigram_scores = collections.defaultdict(float)

    # 4a. Mine empirical bigrams from 3..8 char compounds in zh_cn_50k & jieba_dict
    compound_pool = collections.Counter()
    for w, cnt in jieba_freq.items():
        if 3 <= len(w) <= 8:
            compound_pool[w] += cnt
    for w, cnt in zh_conv_freq.items():
        if 2 <= len(w) <= 8:
            compound_pool[w] += cnt * 6

    for w, cnt in compound_pool.items():
        if cnt < 12:
            continue
        n = len(w)
        for split in range(1, n):
            w1, w2 = w[:split], w[split:]
            if w1 in known_word_freq and w2 in known_word_freq:
                # Favor balanced 2+1, 1+2, 2+2 splits over 1+1 splits of common words
                if len(w1) == 1 and len(w2) == 1 and w in known_word_freq:
                    continue
                bigram_scores[(w1, w2)] += cnt * 1.5

    # 4b. High-value conversational & coding syntactic collocations
    PRONOUNS = ["我", "你", "他", "她", "我们", "你们", "他们", "大家", "自己", "这", "那", "这个", "那个", "哪个"]
    MODALS_VERBS = [
        "想", "要", "是", "有", "在", "能", "会", "可以", "需要", "觉得", "知道", "希望",
        "已经", "现在", "先", "再", "不", "没", "也", "都", "就", "还", "去", "来", "看", "做", "用", "说",
    ]
    ACTION_VERBS = [
        "想", "要", "看", "试试", "实现", "支持", "优化", "修复", "修改", "检查", "测试",
        "编译", "运行", "提交", "发布", "打开", "关闭", "切换", "输入", "选择", "重构", "设计", "讨论", "探讨",
    ]
    ACTION_OBJECTS = [
        "你", "我", "一下", "一个", "什么", "怎么", "这个", "那个", "了", "好",
        "代码", "方案", "技术方案", "功能", "问题", "配置", "文件", "窗口", "面板", "键盘", "输入法", "九宫格", "测试",
    ]
    TIME_WORDS = ["今天", "明天", "昨天", "现在", "刚才", "马上", "已经", "正在"]
    TIME_NEXT = ["晚上", "早上", "下午", "中午", "天气", "可以", "开始", "完成", "去", "来", "要", "想", "有", "没"]
    NUM_QUANT_LEFT = ["一", "两", "三", "四", "五", "几", "每", "这", "那", "哪", "上", "下"]
    NUM_QUANT_RIGHT = ["个", "次", "下", "点", "些", "种", "套", "版", "行", "页", "天", "步", "阶段"]

    for p in PRONOUNS:
        for v in MODALS_VERBS:
            bigram_scores[(p, v)] = max(bigram_scores[(p, v)], 180000.0)
    for v in ACTION_VERBS:
        for o in ACTION_OBJECTS:
            if v != o:
                bigram_scores[(v, o)] = max(bigram_scores[(v, o)], 140000.0)
    for t in TIME_WORDS:
        for nx in TIME_NEXT:
            bigram_scores[(t, nx)] = max(bigram_scores[(t, nx)], 150000.0)
    for nl in NUM_QUANT_LEFT:
        for nr in NUM_QUANT_RIGHT:
            bigram_scores[(nl, nr)] = max(bigram_scores[(nl, nr)], 130000.0)

    # Extra high-frequency spoken chains
    SPOKEN_PAIRS = [
        ("我想", "你"), ("我想", "要"), ("我想", "实现"), ("我想", "看看"), ("我想", "试试"), ("我想", "知道"),
        ("我", "想你"), ("你", "好吗"), ("你好", "啊"), ("没", "问题"), ("没有", "问题"),
        ("九宫格", "输入法"), ("九宫格", "键盘"), ("技术", "方案"), ("见证", "奇迹"), ("让我们", "见证"),
        ("让我们", "开始"), ("动手", "吧"), ("开始", "吧"), ("好的", "没问题"), ("先", "看看"),
        ("不要", "修改"), ("暂时", "不要"), ("帮我", "看看"), ("帮我", "实现"), ("帮我", "检查"),
        ("真实", "输入法"), ("系统", "输入法"), ("不会", "冲突"), ("实际", "按键"),
    ]
    for w1, w2 in SPOKEN_PAIRS:
        bigram_scores[(w1, w2)] = max(bigram_scores[(w1, w2)], 600000.0)

    # Pack bigrams into unique 48-bit hash keys sorted ascending
    packed_bigrams = {}
    top_bigrams = sorted(bigram_scores.items(), key=lambda kv: kv[1], reverse=True)[:args.max_bigrams]
    for (w1, w2), sc in top_bigrams:
        h1 = fnv1a_24(w1.encode("utf-8"))
        h2 = fnv1a_24(w2.encode("utf-8"))
        key48 = (h1 << 24) | h2
        # Bonus in score_q8 scale (~300 to 2600, where 1024 = 10x probability boost)
        bonus = int(round(min(2600.0, max(280.0, math.log10(max(sc, 10.0)) * 360.0))))
        if key48 not in packed_bigrams or bonus > packed_bigrams[key48]:
            packed_bigrams[key48] = bonus

    sorted_bigram_u64 = sorted(((k << 16) | (b & 0xFFFF)) for k, b in packed_bigrams.items())
    print(f"[build_t9_dict] Packed Bigrams: {len(sorted_bigram_u64)}")

    # 5. Build Chinese Syllable-ID CSR Trie
    # Node structure during build: children dict {syl_id: child_idx}, words list [(score_q8, char_count, word_str)]
    zh_trie_children = [{}]
    zh_trie_words = [[]]

    for (word, syl_ids), freq in zh_entries.items():
        node = 0
        for sid in syl_ids:
            ch_map = zh_trie_children[node]
            nxt = ch_map.get(sid)
            if nxt is None:
                nxt = len(zh_trie_children)
                ch_map[sid] = nxt
                zh_trie_children.append({})
                zh_trie_words.append([])
            node = nxt
        sc_q8 = freq_to_score_q8(freq)
        zh_trie_words[node].append((sc_q8, len(word), word))

    # 6. Load English T9 dictionary
    en_candidates = {}
    with open(os.path.join(args.src_dir, "en_50k.txt"), encoding="utf-8") as f:
        for line in f:
            parts = line.strip().split()
            if len(parts) < 2:
                continue
            w = parts[0]
            if not (1 <= len(w) <= 20 and w.isascii() and w.isalpha()):
                continue
            try:
                cnt = int(parts[1])
            except ValueError:
                continue
            if w == "i":
                w = "I"
            en_candidates[w] = max(en_candidates.get(w, 0), cnt)

    # Remove lowercase duplicate if capitalized 'I' exists, and merge curated casing
    for cw, cf in CURATED_EN_WORDS:
        low = cw.lower()
        existing = en_candidates.pop(low, 0)
        en_candidates[cw] = max(existing, cf)

    sorted_en = sorted(en_candidates.items(), key=lambda kv: kv[1], reverse=True)[:args.max_en_words]

    # Build English BFS Bitmask Trie (digits 2..=9 -> bit 0..=7)
    en_raw_children = [{}]
    en_raw_words = [[]]
    for w, freq in sorted_en:
        digits = [CHAR_TO_T9[c] for c in w.lower()]
        node = 0
        for d in digits:
            ch_map = en_raw_children[node]
            nxt = ch_map.get(d)
            if nxt is None:
                nxt = len(en_raw_children)
                ch_map[d] = nxt
                en_raw_children.append({})
                en_raw_words.append([])
            node = nxt
        en_raw_words[node].append((freq_to_score_q8(freq), w))

    # Re-order English Trie into strict BFS order so each node's children are contiguous!
    bfs_order = [0]
    old_to_bfs = {0: 0}
    q = collections.deque([0])
    en_bfs_meta = []  # (first_child, child_mask, old_node)
    while q:
        old_u = q.popleft()
        ch_map = en_raw_children[old_u]
        mask = 0
        first_child = len(bfs_order)
        for d in range(2, 10):
            if d in ch_map:
                mask |= (1 << (d - 2))
                old_v = ch_map[d]
                old_to_bfs[old_v] = len(bfs_order)
                bfs_order.append(old_v)
                q.append(old_v)
        en_bfs_meta.append((first_child if mask != 0 else 0, mask, old_u))

    print(f"[build_t9_dict] Zh Trie nodes: {len(zh_trie_children)}, En BFS Trie nodes: {len(en_bfs_meta)}, En words: {len(sorted_en)}")

    # 7. Pack all tables + shared StringPool
    pool = StringPool()

    # Table 1: SyllableEntry (16 bytes each)
    syl_buf = bytearray()
    for s in VALID_SYLLABLES:
        disp = display_pinyin(s)
        py_off, py_len = pool.intern(disp)
        digits = [CHAR_TO_T9[c] for c in s]
        assert 1 <= len(digits) <= 6
        t9_padded = digits + [0] * (6 - len(digits))
        syl_buf.extend(struct.pack(
            "<IBBBB6B2x",
            py_off,
            py_len,
            len(digits),
            digits[0],
            0,
            *t9_padded,
        ))

    # Table 2, 3, 4: ZhTrieNode (12B), ZhTrieEdge (6B), ZhWordEntry (8B)
    zh_nodes_buf = bytearray()
    zh_edges_buf = bytearray()
    zh_words_buf = bytearray()
    edge_cursor = 0
    word_cursor = 0

    for node_idx in range(len(zh_trie_children)):
        ch_items = sorted(zh_trie_children[node_idx].items(), key=lambda kv: kv[0])
        w_items = sorted(zh_trie_words[node_idx], key=lambda x: x[0], reverse=True)
        if len(w_items) > 96:
            w_items = w_items[:96]

        e_start = edge_cursor
        e_count = len(ch_items)
        w_start = word_cursor
        w_count = len(w_items)

        zh_nodes_buf.extend(struct.pack("<IHHI", e_start, e_count, w_count, w_start))

        for sid, target in ch_items:
            zh_edges_buf.extend(struct.pack("<HI", sid, target))
            edge_cursor += 1

        for sc_q8, ch_cnt, w_str in w_items:
            u_off, u_len = pool.intern(w_str)
            zh_words_buf.extend(struct.pack("<IBBH", u_off, u_len, min(ch_cnt, 255), sc_q8))
            word_cursor += 1

    # Table 5: BigramEntry (8B u64 ascending)
    bigram_buf = bytearray()
    for val64 in sorted_bigram_u64:
        bigram_buf.extend(struct.pack("<Q", val64))

    # Table 6, 7: EnTrieNode (12B), EnWordEntry (8B)
    en_nodes_buf = bytearray()
    en_words_buf = bytearray()
    en_word_cursor = 0
    for first_child, mask, old_u in en_bfs_meta:
        w_items = sorted(en_raw_words[old_u], key=lambda x: x[0], reverse=True)[:32]
        w_start = en_word_cursor
        w_count = len(w_items)
        en_nodes_buf.extend(struct.pack("<IIHBB", first_child, w_start, w_count, mask, 0))
        for sc_q8, w_str in w_items:
            u_off, u_len = pool.intern(w_str)
            en_words_buf.extend(struct.pack("<IBBH", u_off, u_len, 0, sc_q8))
            en_word_cursor += 1

    header = struct.pack(
        "<4sIIIIIIIII",
        b"GGT9",
        1,
        len(VALID_SYLLABLES),
        len(zh_trie_children),
        edge_cursor,
        word_cursor,
        len(sorted_bigram_u64),
        len(en_bfs_meta),
        en_word_cursor,
        len(pool.buf),
    )

    raw_blob = b"".join([
        header,
        bytes(syl_buf),
        bytes(zh_nodes_buf),
        bytes(zh_edges_buf),
        bytes(zh_words_buf),
        bytes(bigram_buf),
        bytes(en_nodes_buf),
        bytes(en_words_buf),
        bytes(pool.buf),
    ])

    compressed = zlib.compress(raw_blob, level=9)
    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    with open(args.out, "wb") as f:
        f.write(compressed)

    print(
        f"[build_t9_dict] Done! Raw: {len(raw_blob) / 1024 / 1024:.2f} MiB -> "
        f"Compressed: {len(compressed) / 1024 / 1024:.2f} MiB ({args.out})"
    )


if __name__ == "__main__":
    main()
