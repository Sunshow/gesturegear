use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use crate::config::{ContextActionItemConfig, CustomAppSceneConfig, SmartContextConfig};

/// 智能感应语义色调（用于在界面上清晰区分「操作文件/内容」与「操作整个窗口」或「防误删/权限提示」）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextThemeTint {
    /// 内容感应态（Finder 文件/目录、选中文本、输入框）：青蓝高亮
    Content,
    /// Finder 触屏免按 ⌘ 连选激活态：翠绿高亮
    MultiSelect,
    /// 窗口控制态（点击了标题栏或切入窗口层）：紫金高亮，与文件态形成强视觉区分
    Window,
    /// 删除后 4 秒防手滑撤销护盾或权限待开启提示：琥珀警示色
    UndoShield,
}

/// 扇区动作的视觉语义样式
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapsuleActionStyle {
    Normal,
    Primary,
    Accent,
    Success,
    Warning,
    Danger,
    /// 处于激活锁定态的开关（如已开启的「☑ 连选中」或已打开的「⌨ 键盘」）
    ActiveToggle,
    /// 低对比辅助扇区
    Subtle,
}

impl CapsuleActionStyle {
    pub fn from_config_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "primary" => Self::Primary,
            "accent" => Self::Accent,
            "success" => Self::Success,
            "warning" => Self::Warning,
            "danger" => Self::Danger,
            "subtle" => Self::Subtle,
            _ => Self::Normal,
        }
    }

    pub fn to_config_str(self) -> &'static str {
        match self {
            Self::Primary => "primary",
            Self::Accent => "accent",
            Self::Success => "success",
            Self::Warning => "warning",
            Self::Danger => "danger",
            Self::Subtle | Self::Normal | Self::ActiveToggle => "normal",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RingSectorItem {
    pub label: String,
    pub action: String,
    pub style: CapsuleActionStyle,
}

impl RingSectorItem {
    pub fn new(
        label: impl Into<String>,
        action: impl Into<String>,
        style: CapsuleActionStyle,
    ) -> Self {
        Self {
            label: label.into(),
            action: action.into(),
            style,
        }
    }
}

/// 悬浮球本体的智能感应视觉叠加状态
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BallOrbVisual {
    /// 当悬浮球处于默认收起态时，球心替换为当前上下文矢量图标
    pub center_icon: Option<char>,
    /// 外环语义色彩提示
    pub tint: Option<ContextThemeTint>,
    /// 右下角迷你角标（如选项 1 待命态下的 `🪟`、文件选中数 `3`、权限提示 `!`）
    pub badge_text: Option<String>,
    /// 点击右下角角标是否用于展开/唤醒感应环状轮盘
    pub badge_clickable_to_expand: bool,
}

/// 智能感应自适应环状轮盘数据模型（围绕悬浮球或点击处展开，彻底消除胶囊与轮盘重叠）
#[derive(Debug, Clone, PartialEq)]
pub struct ContextRingModel {
    /// 轮盘中心圆盘图标
    pub center_icon: char,
    /// 轮盘中心圆盘身份短标签（如 "文件"、"文件夹"、"已选 3"、"窗口"、"输入"、"文本"、"需授权"）
    pub tag: String,
    pub tint: ContextThemeTint,
    pub items: Vec<RingSectorItem>,
    /// 模式 B（跟随点击位置）的屏幕锚点
    pub anchor_click: Option<(f64, f64)>,
}

// ============================================================================
// 十类智能感应场景及其可选操作池（供可视化配置界面勾选、排序与持久化）
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContextSceneId {
    FinderFile,
    FinderFolder,
    FinderArchive,
    FinderMulti,
    FinderEmpty,
    FinderVolume,
    FinderTrash,
    TextSelection,
    TextInput,
    WindowControl,
}

pub const ALL_CONTEXT_SCENES: [ContextSceneId; 10] = [
    ContextSceneId::FinderFile,
    ContextSceneId::FinderFolder,
    ContextSceneId::FinderArchive,
    ContextSceneId::FinderMulti,
    ContextSceneId::FinderEmpty,
    ContextSceneId::FinderVolume,
    ContextSceneId::FinderTrash,
    ContextSceneId::TextSelection,
    ContextSceneId::TextInput,
    ContextSceneId::WindowControl,
];

impl ContextSceneId {
    pub fn config_key(self) -> &'static str {
        match self {
            Self::FinderFile => "finder_file",
            Self::FinderFolder => "finder_folder",
            Self::FinderArchive => "finder_archive",
            Self::FinderMulti => "finder_multi",
            Self::FinderEmpty => "finder_empty",
            Self::FinderVolume => "finder_volume",
            Self::FinderTrash => "finder_trash",
            Self::TextSelection => "text_selection",
            Self::TextInput => "text_input",
            Self::WindowControl => "window_control",
        }
    }

    pub fn tab_label(self) -> &'static str {
        match self {
            Self::FinderFile => "📄 文件",
            Self::FinderFolder => "📁 文件夹",
            Self::FinderArchive => "📦 压缩包",
            Self::FinderMulti => "☑ 多选",
            Self::FinderEmpty => "目录空白",
            Self::FinderVolume => "⏏ 外接卷",
            Self::FinderTrash => "🗑 废纸篓",
            Self::TextSelection => "选中文本",
            Self::TextInput => "⌨ 输入框",
            Self::WindowControl => "🪟 窗口",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::FinderFile => "Finder 或桌面选中单个普通文件 / 图片 / 文档 / 应用时展示",
            Self::FinderFolder => "Finder 或桌面选中单个文件夹时展示",
            Self::FinderArchive => "Finder 选中 .zip / .tar.gz / .7z 等压缩包时展示",
            Self::FinderMulti => "Finder 同时选中 2 个及以上文件/文件夹时展示",
            Self::FinderEmpty => "Finder 窗口未选中任何文件（点击空白处）时展示",
            Self::FinderVolume => "Finder 选中外接 U 盘、移动硬盘或已挂载 DMG 卷时展示",
            Self::FinderTrash => "在废纸篓目录内浏览或选中已删除项目时展示",
            Self::TextSelection => "在浏览器、PDF、文档等任意应用中划选一段文字时展示（自动附带双水滴拖动手柄）",
            Self::TextInput => "光标聚焦在搜索框、聊天框、Finder 重命名框等可编辑输入框时展示",
            Self::WindowControl => "点击窗口顶部标题栏空白处，或点「🪟 窗口」快捷胶囊切入时展示",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ActionCandidate {
    pub action: &'static str,
    pub label: &'static str,
    pub desc: &'static str,
    pub style: CapsuleActionStyle,
    pub default_on: bool,
}

const CATALOG_FINDER_FILE: &[ActionCandidate] = &[
    ActionCandidate {
        action: "key:SPACE",
        label: "👁 预览",
        desc: "空格快速预览 (Quick Look)",
        style: CapsuleActionStyle::Primary,
        default_on: true,
    },
    ActionCandidate {
        action: "key:CMD+O",
        label: "打开",
        desc: "使用默认应用打开文件 (⌘O)",
        style: CapsuleActionStyle::Normal,
        default_on: true,
    },
    ActionCandidate {
        action: "ctx:toggle_multiselect",
        label: "☐ 多选",
        desc: "触屏免按 ⌘ 连续点选加选文件",
        style: CapsuleActionStyle::Normal,
        default_on: true,
    },
    ActionCandidate {
        action: "key:ENTER",
        label: "✎ 改名",
        desc: "内联重命名文件 (Return)",
        style: CapsuleActionStyle::Normal,
        default_on: true,
    },
    ActionCandidate {
        action: "ctx:finder_delete",
        label: "🗑 删除",
        desc: "移入废纸篓 (⌘⌫) 并开启 4 秒撤销保护",
        style: CapsuleActionStyle::Danger,
        default_on: true,
    },
    ActionCandidate {
        action: "copy",
        label: "📋 拷贝",
        desc: "拷贝文件到剪贴板 (⌘C)",
        style: CapsuleActionStyle::Normal,
        default_on: true,
    },
    ActionCandidate {
        action: "ctx:copy_path",
        label: "拷贝路径",
        desc: "直接复制文件的完整 POSIX 路径",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "ctx:finder_compress",
        label: "📦 压缩",
        desc: "在当前目录打包为 ZIP 归档",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "ctx:open_terminal",
        label: "终端打开",
        desc: "在文件所在目录启动终端",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "key:CMD+I",
        label: "简介 ⌘I",
        desc: "打开 Finder 文件属性简介窗口",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "key:CMD+D",
        label: "创建副本",
        desc: "原地复制一份文件副本 (⌘D)",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "key:SHIFT+CMD+.",
        label: "隐藏文件",
        desc: "切换显示或隐藏点号开头的隐藏文件 (⇧⌘.)",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
];

const CATALOG_FINDER_FOLDER: &[ActionCandidate] = &[
    ActionCandidate {
        action: "key:CMD+O",
        label: "进入",
        desc: "进入该文件夹 (⌘O)",
        style: CapsuleActionStyle::Primary,
        default_on: true,
    },
    ActionCandidate {
        action: "ctx:toggle_multiselect",
        label: "☐ 多选",
        desc: "触屏免按 ⌘ 连续点选多个目录/文件",
        style: CapsuleActionStyle::Normal,
        default_on: true,
    },
    ActionCandidate {
        action: "ctx:open_terminal",
        label: "终端",
        desc: "直接在该文件夹内打开终端",
        style: CapsuleActionStyle::Accent,
        default_on: true,
    },
    ActionCandidate {
        action: "key:ENTER",
        label: "✎ 改名",
        desc: "重命名文件夹 (Return)",
        style: CapsuleActionStyle::Normal,
        default_on: true,
    },
    ActionCandidate {
        action: "ctx:finder_delete",
        label: "🗑 删除",
        desc: "移入废纸篓 (⌘⌫) 并开启 4 秒撤销保护",
        style: CapsuleActionStyle::Danger,
        default_on: true,
    },
    ActionCandidate {
        action: "ctx:finder_compress",
        label: "📦 压缩",
        desc: "将整个文件夹打包为 ZIP",
        style: CapsuleActionStyle::Normal,
        default_on: true,
    },
    ActionCandidate {
        action: "copy",
        label: "📋 拷贝",
        desc: "拷贝文件夹 (⌘C)",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "ctx:copy_path",
        label: "拷贝路径",
        desc: "复制该文件夹的完整路径",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "key:SPACE",
        label: "👁 预览",
        desc: "空格查看文件夹大小概览",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "key:CMD+I",
        label: "简介 ⌘I",
        desc: "打开文件夹简介窗口",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
];

const CATALOG_FINDER_ARCHIVE: &[ActionCandidate] = &[
    ActionCandidate {
        action: "key:CMD+O",
        label: "📦 解压",
        desc: "调用系统归档工具直接解压 (⌘O)",
        style: CapsuleActionStyle::Primary,
        default_on: true,
    },
    ActionCandidate {
        action: "key:SPACE",
        label: "👁 预览",
        desc: "空格快速预览压缩包信息",
        style: CapsuleActionStyle::Normal,
        default_on: true,
    },
    ActionCandidate {
        action: "ctx:toggle_multiselect",
        label: "☐ 多选",
        desc: "触屏免按 ⌘ 连续点选多个文件",
        style: CapsuleActionStyle::Normal,
        default_on: true,
    },
    ActionCandidate {
        action: "key:ENTER",
        label: "✎ 改名",
        desc: "重命名压缩包",
        style: CapsuleActionStyle::Normal,
        default_on: true,
    },
    ActionCandidate {
        action: "ctx:finder_delete",
        label: "🗑 删除",
        desc: "移入废纸篓并开启 4 秒撤销保护",
        style: CapsuleActionStyle::Danger,
        default_on: true,
    },
    ActionCandidate {
        action: "copy",
        label: "📋 拷贝",
        desc: "拷贝压缩包 (⌘C)",
        style: CapsuleActionStyle::Normal,
        default_on: true,
    },
    ActionCandidate {
        action: "ctx:copy_path",
        label: "拷贝路径",
        desc: "复制压缩包完整路径",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "ctx:open_terminal",
        label: "终端",
        desc: "在所在目录打开终端",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "key:CMD+I",
        label: "简介 ⌘I",
        desc: "查看压缩包大小与简介",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
];

const CATALOG_FINDER_MULTI: &[ActionCandidate] = &[
    ActionCandidate {
        action: "ctx:toggle_multiselect",
        label: "☐ 多选",
        desc: "继续免按 ⌘ 加选或退出连选锁定",
        style: CapsuleActionStyle::Normal,
        default_on: true,
    },
    ActionCandidate {
        action: "ctx:finder_delete",
        label: "🗑 批量删",
        desc: "批量移入废纸篓 (⌘⌫) 并开启撤销护盾",
        style: CapsuleActionStyle::Danger,
        default_on: true,
    },
    ActionCandidate {
        action: "key:CTRL+CMD+N",
        label: "📁 归档",
        desc: "用所选项目直接新建归档文件夹 (⌃⌘N)",
        style: CapsuleActionStyle::Accent,
        default_on: true,
    },
    ActionCandidate {
        action: "ctx:finder_compress",
        label: "📦 压缩",
        desc: "将所选多个项目打包为一个 ZIP",
        style: CapsuleActionStyle::Normal,
        default_on: true,
    },
    ActionCandidate {
        action: "copy",
        label: "📋 拷贝",
        desc: "批量拷贝全部选中文件 (⌘C)",
        style: CapsuleActionStyle::Normal,
        default_on: true,
    },
    ActionCandidate {
        action: "key:SPACE",
        label: "👁 预览",
        desc: "空格轮播预览所选文件",
        style: CapsuleActionStyle::Normal,
        default_on: true,
    },
    ActionCandidate {
        action: "key:CMD+O",
        label: "批量打开",
        desc: "同时打开全部选中项目 (⌘O)",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "ctx:copy_path",
        label: "拷贝路径",
        desc: "复制所有选中项的多行路径列表",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "ctx:open_terminal",
        label: "终端",
        desc: "在当前目录启动终端",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
];

const CATALOG_FINDER_EMPTY: &[ActionCandidate] = &[
    ActionCandidate {
        action: "paste",
        label: "📋 粘贴",
        desc: "剪贴板有文件时自动出现：粘贴副本 (⌘V)",
        style: CapsuleActionStyle::Primary,
        default_on: true,
    },
    ActionCandidate {
        action: "key:ALT+CMD+V",
        label: "✂ 移至此",
        desc: "剪贴板有文件时自动出现：移动文件到此目录 (⌥⌘V)",
        style: CapsuleActionStyle::Accent,
        default_on: true,
    },
    ActionCandidate {
        action: "key:SHIFT+CMD+N",
        label: "+ 新建目录",
        desc: "在当前位置新建文件夹 (⇧⌘N)",
        style: CapsuleActionStyle::Primary,
        default_on: true,
    },
    ActionCandidate {
        action: "key:CMD+UP",
        label: "上级 ⌘↑",
        desc: "返回上一级父目录 (⌘↑)",
        style: CapsuleActionStyle::Normal,
        default_on: true,
    },
    ActionCandidate {
        action: "ctx:open_terminal",
        label: "终端",
        desc: "在当前目录打开终端",
        style: CapsuleActionStyle::Normal,
        default_on: true,
    },
    ActionCandidate {
        action: "select_all",
        label: "全选 ⌘A",
        desc: "选中当前目录全部文件 (⌘A)",
        style: CapsuleActionStyle::Normal,
        default_on: true,
    },
    ActionCandidate {
        action: "ctx:copy_path",
        label: "拷贝路径",
        desc: "复制当前目录的完整路径",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "key:CMD+1",
        label: "图标视图",
        desc: "切换为图标视图 (⌘1)",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "key:CMD+2",
        label: "列表视图",
        desc: "切换为列表视图 (⌘2)",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "key:CMD+3",
        label: "分栏视图",
        desc: "切换为分栏视图 (⌘3)",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "key:SHIFT+CMD+.",
        label: "隐藏文件",
        desc: "切换显示或隐藏隐藏文件 (⇧⌘.)",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
];

const CATALOG_FINDER_VOLUME: &[ActionCandidate] = &[
    ActionCandidate {
        action: "ctx:finder_eject",
        label: "⏏ 推出",
        desc: "安全推出外接磁盘或卸载 DMG 卷 (⌘E)",
        style: CapsuleActionStyle::Warning,
        default_on: true,
    },
    ActionCandidate {
        action: "key:CMD+O",
        label: "打开",
        desc: "打开磁盘卷浏览内容 (⌘O)",
        style: CapsuleActionStyle::Primary,
        default_on: true,
    },
    ActionCandidate {
        action: "ctx:open_terminal",
        label: "终端",
        desc: "在该挂载卷目录打开终端",
        style: CapsuleActionStyle::Normal,
        default_on: true,
    },
    ActionCandidate {
        action: "key:CMD+I",
        label: "简介 ⌘I",
        desc: "查看磁盘容量与格式信息",
        style: CapsuleActionStyle::Normal,
        default_on: true,
    },
    ActionCandidate {
        action: "ctx:copy_path",
        label: "拷贝路径",
        desc: "复制挂载点路径 (/Volumes/...)",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
];

const CATALOG_FINDER_TRASH: &[ActionCandidate] = &[
    ActionCandidate {
        action: "key:CMD+BACKSPACE",
        label: "↩ 放回",
        desc: "将废纸篓选中项恢复至原位置 (⌘⌫)",
        style: CapsuleActionStyle::Success,
        default_on: true,
    },
    ActionCandidate {
        action: "key:SPACE",
        label: "👁 预览",
        desc: "空格快速预览废纸篓内文件",
        style: CapsuleActionStyle::Normal,
        default_on: true,
    },
    ActionCandidate {
        action: "ctx:toggle_multiselect",
        label: "☐ 多选",
        desc: "免按 ⌘ 连续点选多个待恢复项目",
        style: CapsuleActionStyle::Normal,
        default_on: true,
    },
    ActionCandidate {
        action: "key:SHIFT+CMD+BACKSPACE",
        label: "🧹 清空篓",
        desc: "唤起系统确认弹窗清空废纸篓 (⇧⌘⌫)",
        style: CapsuleActionStyle::Danger,
        default_on: true,
    },
    ActionCandidate {
        action: "select_all",
        label: "全选 ⌘A",
        desc: "全选废纸篓内项目",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "key:CMD+I",
        label: "简介 ⌘I",
        desc: "查看项目原信息",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
];

const CATALOG_TEXT_SELECTION: &[ActionCandidate] = &[
    ActionCandidate {
        action: "copy",
        label: "📋 复制",
        desc: "复制当前选中文本 (⌘C)",
        style: CapsuleActionStyle::Primary,
        default_on: true,
    },
    ActionCandidate {
        action: "ctx:web_search",
        label: "🔍 搜索",
        desc: "在浏览器搜索选中文本（若是网址直接打开链接）",
        style: CapsuleActionStyle::Accent,
        default_on: true,
    },
    ActionCandidate {
        action: "ctx:send_to_agent",
        label: "✦ Agent",
        desc: "复制选中文本并唤起 AI Agent 操控面板",
        style: CapsuleActionStyle::Normal,
        default_on: true,
    },
    ActionCandidate {
        action: "select_all",
        label: "全选 ⌘A",
        desc: "全选全文 (⌘A)",
        style: CapsuleActionStyle::Normal,
        default_on: true,
    },
    ActionCandidate {
        action: "cut",
        label: "✂ 剪切",
        desc: "剪切选中文本 (⌘X)",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "paste",
        label: "📋 粘贴",
        desc: "粘贴覆盖当前选区 (⌘V)",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "ctx:touch_select",
        label: "🖍 重划词",
        desc: "重新开启单次触屏防滚动划词",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
];

const CATALOG_TEXT_INPUT: &[ActionCandidate] = &[
    ActionCandidate {
        action: "paste",
        label: "📋 粘贴",
        desc: "粘贴剪贴板内容到输入框 (⌘V)",
        style: CapsuleActionStyle::Primary,
        default_on: true,
    },
    ActionCandidate {
        action: "voice",
        label: "🎤 语音",
        desc: "按住说话、松开停止语音输入",
        style: CapsuleActionStyle::Accent,
        default_on: true,
    },
    ActionCandidate {
        action: "ctx:toggle_nine_grid",
        label: "⌨ 九宫格",
        desc: "按需展开或收起手机式 T9 九宫格输入法",
        style: CapsuleActionStyle::Primary,
        default_on: true,
    },
    ActionCandidate {
        action: "ctx:toggle_keyboard",
        label: "⌨ 87键",
        desc: "按需展开或收起 87 键软键盘",
        style: CapsuleActionStyle::Normal,
        default_on: true,
    },
    ActionCandidate {
        action: "key:ENTER",
        label: "✓ 回车",
        desc: "确认提交或完成 Finder 文件改名 (Enter)",
        style: CapsuleActionStyle::Success,
        default_on: true,
    },
    ActionCandidate {
        action: "select_all",
        label: "全选",
        desc: "选中输入框内全部内容",
        style: CapsuleActionStyle::Normal,
        default_on: true,
    },
    ActionCandidate {
        action: "clear_input",
        label: "清空",
        desc: "一键清空当前输入框内容",
        style: CapsuleActionStyle::Danger,
        default_on: true,
    },
    ActionCandidate {
        action: "copy",
        label: "📋 复制",
        desc: "复制输入框中已选文字",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "cut",
        label: "✂ 剪切",
        desc: "剪切输入框中已选文字",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "undo",
        label: "↶ 撤销",
        desc: "撤销上一步输入 (⌘Z)",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "key:ESC",
        label: "✕ 取消",
        desc: "发送 Esc 取消编辑或关闭重命名",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
];

const CATALOG_WINDOW_CONTROL: &[ActionCandidate] = &[
    ActionCandidate {
        action: "mission_control",
        label: "🗂 调度中心",
        desc: "调用系统原生调度中心 (Mission Control) 平铺展示所有窗口并点击切换",
        style: CapsuleActionStyle::Accent,
        default_on: true,
    },
    ActionCandidate {
        action: "ctx:app_expose",
        label: "❐ 应用多窗",
        desc: "调用系统原生 App Exposé 展示当前应用的所有窗口",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "ctx:win_left",
        label: "◧ 左分屏",
        desc: "将当前窗口贴靠至屏幕左半边",
        style: CapsuleActionStyle::Normal,
        default_on: true,
    },
    ActionCandidate {
        action: "ctx:win_right",
        label: "◨ 右分屏",
        desc: "将当前窗口贴靠至屏幕右半边",
        style: CapsuleActionStyle::Normal,
        default_on: true,
    },
    ActionCandidate {
        action: "ctx:win_max_restore",
        label: "⛶ 最大化",
        desc: "铺满桌面可用区；已最大化时自动变为「❐ 还原」原尺寸",
        style: CapsuleActionStyle::Primary,
        default_on: true,
    },
    ActionCandidate {
        action: "ctx:win_center",
        label: "⊡ 居中",
        desc: "将当前窗口适中居中摆放",
        style: CapsuleActionStyle::Normal,
        default_on: true,
    },
    ActionCandidate {
        action: "ctx:win_top",
        label: "⬒ 上半屏",
        desc: "将当前窗口贴靠至屏幕上半边",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "ctx:win_bottom",
        label: "⬓ 下半屏",
        desc: "将当前窗口贴靠至屏幕下半边",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "ctx:win_next_display",
        label: "⇄ 移副屏",
        desc: "多显示器连接时将窗口按比例移至下一块屏幕",
        style: CapsuleActionStyle::Accent,
        default_on: true,
    },
    ActionCandidate {
        action: "ctx:win_fullscreen",
        label: "绿灯全屏",
        desc: "切换 macOS 原生独占全屏空间",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "ctx:win_minimize",
        label: "最小化",
        desc: "将当前窗口最小化至程序坞",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "ctx:win_close",
        label: "✕ 关窗",
        desc: "关闭当前焦点窗口",
        style: CapsuleActionStyle::Danger,
        default_on: true,
    },
];

const REFRESH_PAGE: ActionCandidate = ActionCandidate {
    action: "key:CMD+R",
    label: "刷新 ⌘R",
    desc: "刷新页面或重新加载 (⌘R)",
    style: CapsuleActionStyle::Primary,
    default_on: false,
};

/// 跨应用通用快捷动作库（供「应用专属场景」及所有场景在动作库中一键选用）
pub const UNIVERSAL_ACTION_CATALOG: &[ActionCandidate] = &[
    ActionCandidate {
        action: "key:CMD+[",
        label: "← 后退",
        desc: "浏览器 / 文档 / Finder 历史后退 (⌘[)",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "key:CMD+]",
        label: "→ 前进",
        desc: "浏览器 / 文档 / Finder 历史前进 (⌘])",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    REFRESH_PAGE,
    ActionCandidate {
        action: "new_tab",
        label: "+ 新页",
        desc: "新建标签页 (⌘T)",
        style: CapsuleActionStyle::Accent,
        default_on: false,
    },
    ActionCandidate {
        action: "close_tab",
        label: "✕ 关页",
        desc: "关闭当前标签页 (⌘W)",
        style: CapsuleActionStyle::Danger,
        default_on: false,
    },
    ActionCandidate {
        action: "key:SHIFT+CMD+T",
        label: "恢复页",
        desc: "恢复刚关闭的浏览器标签页 (⇧⌘T)",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "find",
        label: "🔍 查找",
        desc: "打开页内查找 (⌘F)",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "save",
        label: "保存 ⌘S",
        desc: "保存当前文档 (⌘S)",
        style: CapsuleActionStyle::Success,
        default_on: false,
    },
    ActionCandidate {
        action: "copy",
        label: "📋 复制",
        desc: "复制当前内容 (⌘C)",
        style: CapsuleActionStyle::Primary,
        default_on: false,
    },
    ActionCandidate {
        action: "paste",
        label: "📋 粘贴",
        desc: "粘贴剪贴板内容 (⌘V)",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "cut",
        label: "✂ 剪切",
        desc: "剪切当前内容 (⌘X)",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "select_all",
        label: "全选 ⌘A",
        desc: "全选当前内容 (⌘A)",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "undo",
        label: "↶ 撤销",
        desc: "撤销上一步操作 (⌘Z)",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "redo",
        label: "重做",
        desc: "重做上一步操作 (⇧⌘Z)",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "key:CMD+EQUAL",
        label: "放大 +",
        desc: "放大视图或字号 (⌘+)",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "key:CMD+MINUS",
        label: "缩小 −",
        desc: "缩小视图或字号 (⌘-)",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "voice",
        label: "🎤 语音",
        desc: "按住说话、松开停止语音输入",
        style: CapsuleActionStyle::Accent,
        default_on: false,
    },
    ActionCandidate {
        action: "ctx:toggle_nine_grid",
        label: "⌨ 九宫格",
        desc: "按需展开或收起手机式 T9 九宫格输入法",
        style: CapsuleActionStyle::Primary,
        default_on: false,
    },
    ActionCandidate {
        action: "ctx:toggle_keyboard",
        label: "⌨ 键盘",
        desc: "按需展开或收起 87 键软键盘",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "right_click",
        label: "右键菜单",
        desc: "在目标位置触发鼠标右键点击",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "key:SHIFT+CMD+4",
        label: "区域截图",
        desc: "调用 macOS 区域选框截图 (⇧⌘4)",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "ctx:win_left",
        label: "◧ 左分屏",
        desc: "窗口贴靠屏幕左半边",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "ctx:win_right",
        label: "◨ 右分屏",
        desc: "窗口贴靠屏幕右半边",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "ctx:win_max_restore",
        label: "⛶ 最大化",
        desc: "铺满桌面或还原原窗口尺寸",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "mission_control",
        label: "🗂 调度中心",
        desc: "调用系统原生调度中心 (Mission Control) 平铺展示所有窗口",
        style: CapsuleActionStyle::Accent,
        default_on: false,
    },
    ActionCandidate {
        action: "ctx:app_expose",
        label: "❐ 应用多窗",
        desc: "调用系统原生 App Exposé 展示当前应用的所有窗口",
        style: CapsuleActionStyle::Normal,
        default_on: false,
    },
    ActionCandidate {
        action: "ctx:touch_select",
        label: "🖍 触屏划词",
        desc: "开启单次触屏防滚动选词并显示双水滴拖动手柄",
        style: CapsuleActionStyle::Primary,
        default_on: false,
    },
];

pub fn scene_action_catalog(scene: ContextSceneId) -> &'static [ActionCandidate] {
    match scene {
        ContextSceneId::FinderFile => CATALOG_FINDER_FILE,
        ContextSceneId::FinderFolder => CATALOG_FINDER_FOLDER,
        ContextSceneId::FinderArchive => CATALOG_FINDER_ARCHIVE,
        ContextSceneId::FinderMulti => CATALOG_FINDER_MULTI,
        ContextSceneId::FinderEmpty => CATALOG_FINDER_EMPTY,
        ContextSceneId::FinderVolume => CATALOG_FINDER_VOLUME,
        ContextSceneId::FinderTrash => CATALOG_FINDER_TRASH,
        ContextSceneId::TextSelection => CATALOG_TEXT_SELECTION,
        ContextSceneId::TextInput => CATALOG_TEXT_INPUT,
        ContextSceneId::WindowControl => CATALOG_WINDOW_CONTROL,
    }
}

/// 获取指定内置场景的可滚动「动作库」（本场景专属动作置顶 + 去重后的通用动作库）
pub fn library_candidates_for_builtin_scene(scene: ContextSceneId) -> Vec<ActionCandidate> {
    let primary = scene_action_catalog(scene);
    let mut out: Vec<ActionCandidate> = primary.to_vec();
    for cand in UNIVERSAL_ACTION_CATALOG {
        if !out.iter().any(|c| c.action == cand.action) {
            out.push(*cand);
        }
    }
    out
}

/// 获取自定义应用专属场景的可滚动「动作库」
pub fn library_candidates_for_app_scene() -> Vec<ActionCandidate> {
    UNIVERSAL_ACTION_CATALOG.to_vec()
}

pub fn default_builtin_scene_items(scene: ContextSceneId) -> Vec<ContextActionItemConfig> {
    scene_action_catalog(scene)
        .iter()
        .filter(|c| c.default_on)
        .map(|c| ContextActionItemConfig::new(c.label, c.action, c.style.to_config_str()))
        .collect()
}

/// 获取指定内置场景当前生效的扇区动作项列表（支持新版 `scene_items` 自定义动作与旧版 `scenes` 自动升级）
pub fn resolved_builtin_scene_items(
    cfg: &SmartContextConfig,
    scene: ContextSceneId,
) -> Vec<ContextActionItemConfig> {
    let key = scene.config_key();
    if let Some(items) = cfg.scene_items.get(key) {
        return items
            .iter()
            .filter(|it| {
                !it.action.trim().is_empty()
                    && !matches!(it.action.as_str(), "ctx:flip_window" | "ctx:back_content")
            })
            .cloned()
            .collect();
    }
    if let Some(legacy_ids) = cfg.scenes.get(key) {
        let catalog = library_candidates_for_builtin_scene(scene);
        let mut out = Vec::with_capacity(legacy_ids.len());
        for act in legacy_ids {
            if matches!(act.as_str(), "ctx:flip_window" | "ctx:back_content") {
                continue;
            }
            if let Some(cand) = catalog.iter().find(|c| c.action == act.as_str()) {
                out.push(ContextActionItemConfig::new(
                    cand.label,
                    cand.action,
                    cand.style.to_config_str(),
                ));
            } else if !act.trim().is_empty() {
                out.push(ContextActionItemConfig::new(act.clone(), act.clone(), "normal"));
            }
        }
        return out;
    }
    default_builtin_scene_items(scene)
}

pub fn is_builtin_scene_enabled(cfg: &SmartContextConfig, scene: ContextSceneId) -> bool {
    let cat_on = match scene {
        ContextSceneId::FinderFile
        | ContextSceneId::FinderFolder
        | ContextSceneId::FinderArchive
        | ContextSceneId::FinderMulti
        | ContextSceneId::FinderEmpty
        | ContextSceneId::FinderVolume
        | ContextSceneId::FinderTrash => cfg.finder_enabled,
        ContextSceneId::TextSelection => cfg.text_selection_enabled,
        ContextSceneId::TextInput => cfg.text_input_enabled,
        ContextSceneId::WindowControl => cfg.window_control_enabled,
    };
    cat_on && !cfg.disabled_scenes.iter().any(|k| k == scene.config_key())
}

pub fn set_builtin_scene_enabled(
    cfg: &mut SmartContextConfig,
    scene: ContextSceneId,
    enabled: bool,
) {
    let key = scene.config_key();
    cfg.disabled_scenes.retain(|k| k != key);
    if enabled {
        match scene {
            ContextSceneId::FinderFile
            | ContextSceneId::FinderFolder
            | ContextSceneId::FinderArchive
            | ContextSceneId::FinderMulti
            | ContextSceneId::FinderEmpty
            | ContextSceneId::FinderVolume
            | ContextSceneId::FinderTrash => cfg.finder_enabled = true,
            ContextSceneId::TextSelection => cfg.text_selection_enabled = true,
            ContextSceneId::TextInput => cfg.text_input_enabled = true,
            ContextSceneId::WindowControl => cfg.window_control_enabled = true,
        }
    } else {
        cfg.disabled_scenes.push(key.to_string());
    }
}

pub fn match_custom_app_scene<'a>(
    cfg: &'a SmartContextConfig,
    snap: &ContextSnapshot,
) -> Option<(usize, &'a CustomAppSceneConfig)> {
    let bid = snap.bundle_id.trim().to_ascii_lowercase();
    let aname = snap.app_name.trim().to_ascii_lowercase();
    if bid.is_empty() && aname.is_empty() {
        return None;
    }
    for (idx, scene) in cfg.app_scenes.iter().enumerate() {
        if !scene.enabled || scene.items.is_empty() {
            continue;
        }
        let pat_raw = scene.app_match.trim();
        if pat_raw.is_empty() {
            continue;
        }
        let matched = pat_raw
            .split([',', '|', ';'])
            .map(|tok| tok.trim().to_ascii_lowercase())
            .filter(|tok| !tok.is_empty())
            .any(|tok| {
                (!bid.is_empty() && bid.contains(&tok))
                    || (!aname.is_empty() && aname.contains(&tok))
            });
        if matched {
            return Some((idx, scene));
        }
    }
    None
}

/// 当前选中文本首尾字符在屏幕坐标系（左上角原点，逻辑像素）下的锚点位置
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SelectionBounds {
    pub start_x: f64,
    pub start_y: f64,
    pub start_mid_y: f64,
    pub end_x: f64,
    pub end_y: f64,
    pub end_mid_y: f64,
}

/// 平台底层采集的原始桌面上下文快照
#[derive(Debug, Clone, PartialEq)]
pub struct ContextSnapshot {
    pub front_pid: i32,
    pub window_hash: u64,
    pub click_seq: u64,
    pub ax_trusted: bool,
    pub bundle_id: String,
    pub app_name: String,
    pub has_window: bool,
    pub hit_window_chrome: bool,
    pub is_finder: bool,
    pub is_desktop_surface: bool,
    pub is_terminal: bool,
    pub is_editable_input: bool,
    pub is_secure_input: bool,
    pub has_selected_text: bool,
    pub clipboard_has_files: bool,
    pub clipboard_has_text: bool,
    pub window_is_maximized: bool,
    pub multiselect_active: bool,
    pub last_click_is_touch: bool,
    pub ax_busy_timeout: bool,
    pub touch_select_armed: bool,
    pub selection_bounds: Option<SelectionBounds>,
    pub display_count: u32,
    pub selected_file_count: u32,
    pub last_click_x: f64,
    pub last_click_y: f64,
    pub current_dir: String,
    pub selected_text: String,
    pub selected_paths: Vec<String>,
}

impl Default for ContextSnapshot {
    fn default() -> Self {
        Self {
            front_pid: 0,
            window_hash: 0,
            click_seq: 0,
            ax_trusted: true,
            bundle_id: String::new(),
            app_name: String::new(),
            has_window: false,
            hit_window_chrome: false,
            is_finder: false,
            is_desktop_surface: false,
            is_terminal: false,
            is_editable_input: false,
            is_secure_input: false,
            has_selected_text: false,
            clipboard_has_files: false,
            clipboard_has_text: false,
            window_is_maximized: false,
            multiselect_active: false,
            last_click_is_touch: false,
            ax_busy_timeout: false,
            touch_select_armed: false,
            selection_bounds: None,
            display_count: 1,
            selected_file_count: 0,
            last_click_x: 0.0,
            last_click_y: 0.0,
            current_dir: String::new(),
            selected_text: String::new(),
            selected_paths: Vec::new(),
        }
    }
}

// 划词支持阅读器和宽松匹配。刷新会发送 ⌘R，只匹配浏览器本身，避免误中 Archive 等应用。
fn is_browser_window(snap: &ContextSnapshot) -> bool {
    if snap.is_finder || snap.is_terminal || !snap.has_window {
        return false;
    }
    const BROWSERS: &[(&str, &str)] = &[
        ("com.apple.Safari", "Safari"),
        (
            "com.apple.SafariTechnologyPreview",
            "Safari Technology Preview",
        ),
        ("com.microsoft.edgemac", "Microsoft Edge"),
        ("com.google.Chrome", "Google Chrome"),
        ("org.chromium.Chromium", "Chromium"),
        ("org.mozilla.firefox", "Firefox"),
        ("company.thebrowser.Browser", "Arc"),
        ("com.brave.Browser", "Brave Browser"),
        ("com.vivaldi.Vivaldi", "Vivaldi"),
        ("com.operasoftware.Opera", "Opera"),
        ("com.kagi.kagimacOS", "Orion"),
        ("app.zen-browser.zen", "Zen"),
        ("com.sigmaos.sigmaos.macos", "SigmaOS"),
        ("com.duckduckgo.macos.browser", "DuckDuckGo"),
        ("net.waterfox.waterfox", "Waterfox"),
    ];
    let bundle = snap.bundle_id.trim();
    if bundle.is_empty() {
        BROWSERS
            .iter()
            .any(|(_, name)| snap.app_name.trim().eq_ignore_ascii_case(name))
    } else {
        BROWSERS
            .iter()
            .any(|(id, _)| bundle.eq_ignore_ascii_case(id))
    }
}

pub fn is_web_or_reader_app(snap: &ContextSnapshot) -> bool {
    if snap.is_finder || snap.is_terminal || !snap.has_window {
        return false;
    }
    let bid = snap.bundle_id.trim().to_ascii_lowercase();
    let aname = snap.app_name.trim().to_ascii_lowercase();
    const PATTERNS: &[&str] = &[
        "safari",
        "chrome",
        "chromium",
        "company.thebrowser",
        "arc",
        "firefox",
        "mozilla",
        "edgemac",
        "microsoft edge",
        "brave",
        "vivaldi",
        "opera",
        "orion",
        "zen-browser",
        "sigmaos",
        "duckduckgo",
        "waterfox",
        "com.apple.preview",
        "com.apple.ibooks",
        "skim",
        "pdfexpert",
        "acrobat",
        "devonthink",
        "obsidian",
        "notion",
        "readwise",
        "netnewswire",
        "reeder",
    ];
    if PATTERNS
        .iter()
        .any(|p| (!bid.is_empty() && bid.contains(p)) || (!aname.is_empty() && aname.contains(p)))
    {
        return true;
    }
    matches!(
        snap.app_name.trim(),
        "预览" | "Preview" | "图书" | "Books"
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinderItemKind {
    File,
    MediaOrDoc,
    Folder,
    Archive,
    Volume,
    AppBundle,
    DiskImage,
}

pub fn is_trash_path(path: &str) -> bool {
    if path.is_empty() {
        return false;
    }
    path.contains("/.Trash/")
        || path.ends_with("/.Trash")
        || path.contains("/.Trashes/")
        || path.ends_with("/.Trashes")
}

pub fn classify_finder_path(path: &str) -> FinderItemKind {
    let p = Path::new(path);
    if path.starts_with("/Volumes/") && p.parent() == Some(Path::new("/Volumes")) {
        return FinderItemKind::Volume;
    }

    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".app") {
        return FinderItemKind::AppBundle;
    }
    if lower.ends_with(".dmg") || lower.ends_with(".iso") || lower.ends_with(".pkg") {
        return FinderItemKind::DiskImage;
    }
    for ext in [
        ".zip", ".tar.gz", ".tgz", ".tar.bz2", ".tbz2", ".tar.xz", ".txz", ".tar.zst", ".tar",
        ".7z", ".rar", ".gz", ".bz2", ".xz",
    ] {
        if lower.ends_with(ext) {
            return FinderItemKind::Archive;
        }
    }

    if let Ok(meta) = fs::metadata(p) {
        if meta.is_dir()
            && !lower.ends_with(".bundle")
            && !lower.ends_with(".framework")
            && !lower.ends_with(".xcodeproj")
            && !lower.ends_with(".xcworkspace")
        {
            return FinderItemKind::Folder;
        }
    }

    for ext in [
        ".png", ".jpg", ".jpeg", ".gif", ".webp", ".heic", ".svg", ".bmp", ".tiff", ".pdf",
        ".mp4", ".mov", ".mkv", ".mp3", ".wav", ".m4a", ".flac",
    ] {
        if lower.ends_with(ext) {
            return FinderItemKind::MediaOrDoc;
        }
    }

    FinderItemKind::File
}

/// 智能情境感应状态机（跨平台纯逻辑层，驱动自适应环状轮盘与浮球角标）
pub struct ContextEngine {
    pub last_snapshot: ContextSnapshot,
    last_seen_click_seq: u64,
    last_front_pid: i32,
    last_window_hash: u64,
    last_content_signature: String,
    /// 是否处于「窗口控制层」（由点击窗口标题栏空白处自动切入，或点击 `[🪟 窗口]` 扇区/角标切入）
    pub window_mode_latched: bool,
    /// 用户是否点击了中心圆盘临时将当前感应环收拢回浮球角标
    pub manual_collapsed: bool,
    /// 桌面壁纸待命态下用户是否主动点开桌面快捷环
    pub desktop_expanded: bool,
    /// 「按一下说话」模式下当前是否处于持续语音录音激活态
    pub voice_recording_active: bool,
    /// 删除文件后的临时防误触撤销护盾截止时间
    pub undo_delete_until: Option<Instant>,
    /// 当前是否属于需即时透出的强安全/授权护盾（如 4s 撤销删除或辅助功能未授权，在静默微标模式下亦即时浮现）
    pub immediate_shield: bool,
    pub orb_visual: BallOrbVisual,
    pub ring: Option<ContextRingModel>,
}

impl Default for ContextEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl ContextEngine {
    pub fn new() -> Self {
        Self {
            last_snapshot: ContextSnapshot::default(),
            last_seen_click_seq: 0,
            last_front_pid: 0,
            last_window_hash: 0,
            last_content_signature: String::new(),
            window_mode_latched: false,
            manual_collapsed: false,
            desktop_expanded: false,
            voice_recording_active: false,
            undo_delete_until: None,
            immediate_shield: false,
            orb_visual: BallOrbVisual::default(),
            ring: None,
        }
    }

    pub fn arm_undo_delete_shield(&mut self, duration: Duration) {
        self.undo_delete_until = Some(Instant::now() + duration);
        self.manual_collapsed = false;
        self.window_mode_latched = false;
    }

    pub fn clear_undo_delete_shield(&mut self) {
        self.undo_delete_until = None;
    }

    pub fn flip_to_window_mode(&mut self) {
        if self.last_snapshot.has_window {
            self.window_mode_latched = true;
            self.manual_collapsed = false;
        }
    }

    pub fn back_to_content_mode(&mut self) {
        self.window_mode_latched = false;
        self.manual_collapsed = false;
    }

    pub fn collapse_ring(&mut self) {
        if self.window_mode_latched && !self.has_underlying_content(&self.last_snapshot) {
            self.window_mode_latched = false;
            self.manual_collapsed = false;
        } else if self.desktop_expanded {
            self.desktop_expanded = false;
        } else {
            self.manual_collapsed = true;
        }
    }

    fn content_signature(snap: &ContextSnapshot) -> String {
        let first_path = snap.selected_paths.first().map(String::as_str).unwrap_or("");
        format!(
            "{}:{}:{}:{}:{}:{}:{}:{}:{}:{}",
            snap.ax_trusted,
            snap.front_pid,
            snap.is_finder,
            snap.is_desktop_surface,
            snap.is_editable_input,
            snap.is_secure_input,
            snap.has_selected_text,
            snap.selected_file_count,
            first_path,
            snap.current_dir
        )
    }

    fn has_underlying_content(&self, snap: &ContextSnapshot) -> bool {
        snap.is_secure_input
            || snap.is_editable_input
            || snap.has_selected_text
            || (snap.is_finder
                && (!snap.is_desktop_surface
                    || snap.selected_file_count > 0
                    || snap.clipboard_has_files))
    }

    pub fn evaluate(
        &mut self,
        snap: ContextSnapshot,
        cfg: &SmartContextConfig,
        keyboard_open: bool,
        now: Instant,
    ) {
        self.immediate_shield = false;
        if !cfg.enabled {
            self.last_snapshot = snap;
            self.orb_visual = BallOrbVisual::default();
            self.ring = None;
            return;
        }

        let anchor = if snap.last_click_x > 1.0 || snap.last_click_y > 1.0 {
            Some((snap.last_click_x, snap.last_click_y))
        } else {
            None
        };

        // 0. 辅助功能权限未就绪时：明确提示一键前往开启授权，绝不静默失效（系统级安全输入激活时优先进入密码护盾态）
        if !snap.ax_trusted && !snap.is_secure_input {
            self.immediate_shield = true;
            let orb = BallOrbVisual {
                center_icon: Some('!'),
                tint: Some(ContextThemeTint::UndoShield),
                badge_text: Some("!".into()),
                badge_clickable_to_expand: true,
            };
            if self.manual_collapsed {
                self.orb_visual = orb;
                self.ring = None;
            } else {
                self.orb_visual = orb;
                self.ring = Some(ContextRingModel {
                    center_icon: '!',
                    tag: "需授权".into(),
                    tint: ContextThemeTint::UndoShield,
                    items: vec![
                        RingSectorItem::new(
                            "去开权限",
                            "ctx:open_ax_settings",
                            CapsuleActionStyle::Warning,
                        ),
                        RingSectorItem::new(
                            "重新检测",
                            "ctx:recheck_ax",
                            CapsuleActionStyle::Primary,
                        ),
                    ],
                    anchor_click: anchor,
                });
            }
            self.last_snapshot = snap;
            return;
        }

        // 1. 检查撤销删除护盾是否到期或已切出 Finder
        if let Some(until) = self.undo_delete_until {
            if now >= until || !snap.is_finder {
                self.undo_delete_until = None;
            }
        }

        // 2. 处理窗口切换与新外部点击的意图切换（精准区分「点了文件/内容」vs「点了窗口标题栏」）
        let sig = Self::content_signature(&snap);
        let app_or_win_changed =
            snap.front_pid != self.last_front_pid || snap.window_hash != self.last_window_hash;
        let new_click = snap.click_seq != self.last_seen_click_seq;

        let win_ctrl_on = is_builtin_scene_enabled(cfg, ContextSceneId::WindowControl);
        if new_click {
            self.last_seen_click_seq = snap.click_seq;
            if snap.hit_window_chrome && snap.has_window && win_ctrl_on {
                self.window_mode_latched = true;
                self.manual_collapsed = false;
            } else {
                self.window_mode_latched = false;
                if sig != self.last_content_signature {
                    self.manual_collapsed = false;
                }
                if !(snap.is_finder && snap.is_desktop_surface) {
                    self.desktop_expanded = false;
                }
            }
        } else if app_or_win_changed {
            if snap.hit_window_chrome && snap.has_window && win_ctrl_on {
                self.window_mode_latched = true;
            } else {
                self.window_mode_latched = false;
            }
            self.manual_collapsed = false;
            self.desktop_expanded = false;
        } else if sig != self.last_content_signature {
            self.manual_collapsed = false;
        }

        self.last_front_pid = snap.front_pid;
        self.last_window_hash = snap.window_hash;
        self.last_content_signature = sig;

        // 3. 最高优先级：删除后 4 秒防误触撤销护盾环
        if self.undo_delete_until.is_some() && snap.is_finder {
            self.immediate_shield = true;
            self.orb_visual = BallOrbVisual {
                center_icon: Some('↶'),
                tint: Some(ContextThemeTint::UndoShield),
                badge_text: Some("↶".into()),
                badge_clickable_to_expand: false,
            };
            self.ring = Some(ContextRingModel {
                center_icon: '↶',
                tag: "已删".into(),
                tint: ContextThemeTint::UndoShield,
                items: vec![
                    RingSectorItem::new(
                        "↶ 撤销删除",
                        "ctx:undo_delete",
                        CapsuleActionStyle::Warning,
                    ),
                    RingSectorItem::new("✓ 知道了", "ctx:dismiss_undo", CapsuleActionStyle::Normal),
                ],
                anchor_click: anchor,
            });
            self.last_snapshot = snap;
            return;
        }

        // 3.5 触屏单次划词就绪态：圆环保持收起不遮挡网页正文，悬浮球自身亮起翡翠绿光圈与 `🖍` 图标
        if snap.touch_select_armed && !snap.is_secure_input {
            self.orb_visual = BallOrbVisual {
                center_icon: Some('🖍'),
                tint: Some(ContextThemeTint::MultiSelect),
                badge_text: None,
                badge_clickable_to_expand: false,
            };
            self.ring = None;
            self.last_snapshot = snap;
            return;
        }

        // 4. 次高优先级：窗口控制环（纯粹通过点击窗口标题栏空白处或待命角标切入，不夹杂跨层返回钮）
        if self.window_mode_latched && snap.has_window && win_ctrl_on {
            let win_ring = Self::build_window_ring(&snap, cfg, anchor);
            if self.manual_collapsed || win_ring.items.is_empty() {
                self.orb_visual = BallOrbVisual {
                    center_icon: Some('🪟'),
                    tint: Some(ContextThemeTint::Window),
                    badge_text: Some("🪟".into()),
                    badge_clickable_to_expand: true,
                };
                self.ring = None;
            } else {
                self.orb_visual = BallOrbVisual {
                    center_icon: Some('🪟'),
                    tint: Some(ContextThemeTint::Window),
                    badge_text: Some("🪟".into()),
                    badge_clickable_to_expand: true,
                };
                self.ring = Some(win_ring);
            }
            self.last_snapshot = snap;
            return;
        }

        // 5. 内容与应用专属感应环（输入框 > 选中文本 > 应用专属场景 / Finder 全场景）
        let content_built = Self::build_content_ring(
            &snap,
            cfg,
            keyboard_open,
            self.voice_recording_active,
            anchor,
            self.desktop_expanded,
        );
        if let Some((orb, ring_model)) = content_built {
            if self.manual_collapsed || ring_model.items.is_empty() {
                let mut folded_orb = orb;
                if folded_orb.badge_text.is_none() {
                    folded_orb.badge_text = Some("⋯".into());
                }
                folded_orb.badge_clickable_to_expand = true;
                self.orb_visual = folded_orb;
                self.ring = None;
            } else {
                self.orb_visual = orb;
                self.ring = Some(ring_model);
            }
            self.last_snapshot = snap;
            return;
        }

        // 6. 桌面壁纸空白待命态（不常驻遮挡壁纸，留出 `+ 桌面` 快捷胶囊按需点开）
        if snap.is_finder
            && snap.is_desktop_surface
            && is_builtin_scene_enabled(cfg, ContextSceneId::FinderEmpty)
        {
            self.orb_visual = BallOrbVisual {
                center_icon: None,
                tint: None,
                badge_text: Some("+".into()),
                badge_clickable_to_expand: true,
            };
            self.ring = None;
            self.last_snapshot = snap;
            return;
        }

        // 6.5 浏览器 / PDF 阅读器待命态：不遮挡阅读区域，由浮球下方大尺寸「🖍 划词」胶囊一键触发单次触屏选词
        if is_web_or_reader_app(&snap) && is_builtin_scene_enabled(cfg, ContextSceneId::TextSelection)
        {
            self.orb_visual = BallOrbVisual {
                center_icon: None,
                tint: None,
                badge_text: Some("🖍".into()),
                badge_clickable_to_expand: true,
            };
            self.ring = None;
            self.last_snapshot = snap;
            return;
        }

        // 7. 默认纯净单球待命态：无选中内容时收起轮盘，仅留一颗干净悬浮球，单击按需展开智能快捷圆环
        if snap.has_window && win_ctrl_on {
            self.orb_visual = BallOrbVisual {
                center_icon: None,
                tint: None,
                badge_text: Some("🪟".into()),
                badge_clickable_to_expand: true,
            };
            self.ring = None;
        } else {
            self.orb_visual = BallOrbVisual::default();
            self.ring = None;
        }
        self.last_snapshot = snap;
    }

    /// 单击浮球时按前台窗口补充操作，保留用户已配置的刷新名称和位置。
    fn context_shortcuts(
        &self,
        cfg: &SmartContextConfig,
        radial_items: &[crate::config::RadialItemConfig],
    ) -> Vec<RingSectorItem> {
        let snap = &self.last_snapshot;
        let mut items = Vec::with_capacity((radial_items.len() + 3).max(7));
        if !cfg.enabled || snap.is_secure_input {
            return items;
        }

        if is_web_or_reader_app(snap)
            && is_builtin_scene_enabled(cfg, ContextSceneId::TextSelection)
        {
            items.push(RingSectorItem::new(
                "🖍 划词",
                "ctx:touch_select",
                CapsuleActionStyle::Primary,
            ));
        } else if snap.is_finder
            && snap.is_desktop_surface
            && snap.selected_file_count == 0
            && is_builtin_scene_enabled(cfg, ContextSceneId::FinderEmpty)
        {
            items.push(RingSectorItem::new(
                "+ 桌面操作",
                "ctx:expand_desktop",
                CapsuleActionStyle::Primary,
            ));
        }

        // 按实际按键去重，兼容 key:COMMAND+R 等等价写法。
        if is_browser_window(snap)
            && !radial_items.iter().any(|item| {
                item.action
                    .trim()
                    .strip_prefix("key:")
                    .and_then(crate::action::parse_key_chord)
                    == Some((crate::input::MOD_SUPER, crate::input::KEY_R))
            })
        {
            items.push(RingSectorItem::new(
                REFRESH_PAGE.label,
                REFRESH_PAGE.action,
                REFRESH_PAGE.style,
            ));
        }
        items
    }

    /// 构建仿 iOS 小白点的「单击悬浮球按需展开」智能快捷圆环（按当前窗口动态组合高频大扇区，点完即收）
    pub fn build_quick_ring_model(
        &self,
        cfg: &SmartContextConfig,
        panels_open: bool,
    ) -> ContextRingModel {
        let snap = &self.last_snapshot;
        let mut items = self.context_shortcuts(cfg, &[]);
        items.push(RingSectorItem::new(
            if cfg!(target_os = "macos") {
                "🗂 调度中心"
            } else {
                "🗂 多窗口"
            },
            "mission_control",
            if items.is_empty() {
                CapsuleActionStyle::Primary
            } else {
                CapsuleActionStyle::Normal
            },
        ));

        if cfg.enabled
            && snap.has_window
            && is_builtin_scene_enabled(cfg, ContextSceneId::WindowControl)
        {
            items.push(RingSectorItem::new(
                "🪟 窗口分屏",
                "ctx:flip_window",
                CapsuleActionStyle::Normal,
            ));
            #[cfg(target_os = "macos")]
            if items.len() < 3 {
                items.push(RingSectorItem::new(
                    "❐ 应用多窗",
                    "ctx:app_expose",
                    CapsuleActionStyle::Normal,
                ));
            }
        }

        items.push(RingSectorItem::new(
            if panels_open {
                "⌨ 收起面板"
            } else {
                "⌨ 展开面板"
            },
            "ctx:toggle_last_panel",
            if panels_open {
                CapsuleActionStyle::ActiveToggle
            } else {
                CapsuleActionStyle::Accent
            },
        ));

        items.push(RingSectorItem::new(
            "❐ 切换布局",
            "layouts",
            CapsuleActionStyle::Normal,
        ));

        items.push(RingSectorItem::new(
            "⚙ 设置",
            "settings",
            CapsuleActionStyle::Subtle,
        ));

        ContextRingModel {
            center_icon: '✦',
            tag: "快捷".into(),
            tint: ContextThemeTint::Content,
            items,
            anchor_click: None,
        }
    }

    /// 构建「三环合一」全局默认灵动圆环（合并用户可编辑的 `config.radial.items` 与浏览器划词等动态增强项）
    pub fn build_unified_global_ring_model(
        &self,
        cfg: &SmartContextConfig,
        radial_items: &[crate::config::RadialItemConfig],
        panels_open: bool,
    ) -> ContextRingModel {
        let snap = &self.last_snapshot;
        let mut items = self.context_shortcuts(cfg, radial_items);
        let push_unique = |list: &mut Vec<RingSectorItem>, item: RingSectorItem| {
            let norm = item.action.trim().to_ascii_lowercase();
            let exists = list
                .iter()
                .any(|e| e.action.trim().eq_ignore_ascii_case(&norm));
            if !exists {
                list.push(item);
            }
        };

        for r in radial_items {
            let act_trim = r.action.trim();
            if act_trim.is_empty()
                || (snap.is_secure_input && is_forbidden_in_secure_input(act_trim))
            {
                continue;
            }
            let lower = act_trim.to_ascii_lowercase();
            if matches!(
                lower.as_str(),
                "layouts"
                    | "layout"
                    | "layout_menu"
                    | "layout_picker"
                    | "switch_layout"
                    | "modes"
                    | "switch_mode"
                    | "ctx:toggle_last_panel"
            ) {
                push_unique(
                    &mut items,
                    RingSectorItem::new(
                        if panels_open {
                            "⌨ 收起工作台"
                        } else {
                            "⌨ 工作台"
                        },
                        "ctx:toggle_last_panel",
                        if panels_open {
                            CapsuleActionStyle::ActiveToggle
                        } else {
                            CapsuleActionStyle::Accent
                        },
                    ),
                );
                continue;
            }
            let style = match lower.as_str() {
                "copy" | "ctx:touch_select" => CapsuleActionStyle::Primary,
                "close_window" | "close_tab" => CapsuleActionStyle::Danger,
                "settings" | "setting" | "preferences" | "config" => CapsuleActionStyle::Subtle,
                _ => CapsuleActionStyle::Normal,
            };
            push_unique(&mut items, RingSectorItem::new(r.label.clone(), act_trim, style));
        }

        if cfg.enabled
            && snap.has_window
            && is_builtin_scene_enabled(cfg, ContextSceneId::WindowControl)
        {
            push_unique(
                &mut items,
                RingSectorItem::new("🪟 窗口分屏", "ctx:flip_window", CapsuleActionStyle::Normal),
            );
        }

        if items.is_empty() {
            return self.build_quick_ring_model(cfg, panels_open);
        }

        ContextRingModel {
            center_icon: '✦',
            tag: "快捷".into(),
            tint: ContextThemeTint::Content,
            items,
            anchor_click: None,
        }
    }

    fn materialize_item(
        scene: Option<ContextSceneId>,
        item: &ContextActionItemConfig,
        snap: &ContextSnapshot,
        keyboard_open: bool,
        voice_recording: bool,
    ) -> Option<RingSectorItem> {
        let action_id = item.action.trim();
        if action_id.is_empty() || matches!(action_id, "ctx:flip_window" | "ctx:back_content") {
            return None;
        }
        if action_id == "ctx:win_next_display" && snap.display_count <= 1 {
            return None;
        }
        if scene == Some(ContextSceneId::FinderEmpty) {
            if matches!(action_id, "paste" | "key:ALT+CMD+V") && !snap.clipboard_has_files {
                return None;
            }
            if action_id == "key:CMD+UP" && snap.is_desktop_surface {
                return None;
            }
        }
        if scene == Some(ContextSceneId::FinderTrash)
            && matches!(action_id, "key:CMD+BACKSPACE" | "key:SPACE" | "ctx:toggle_multiselect")
            && snap.selected_file_count == 0
        {
            return None;
        }

        let mut label = if item.label.trim().is_empty() {
            action_id.to_string()
        } else {
            item.label.clone()
        };
        let mut style = CapsuleActionStyle::from_config_str(&item.style);

        match action_id {
            "ctx:touch_select" => {
                if snap.touch_select_armed {
                    label = "🖍 请划选…".into();
                    style = CapsuleActionStyle::ActiveToggle;
                }
            }
            "voice" | "voice_input" => {
                if voice_recording {
                    label = "🔴 停止语音".into();
                    style = CapsuleActionStyle::Danger;
                }
            }
            "ctx:toggle_multiselect" => {
                if snap.multiselect_active {
                    label = "☑ 连选中".into();
                    style = CapsuleActionStyle::ActiveToggle;
                } else {
                    label = "☐ 多选".into();
                }
            }
            "ctx:finder_delete" => {
                if snap.selected_file_count >= 2 {
                    label = format!("🗑 删({})", snap.selected_file_count);
                }
            }
            "ctx:toggle_keyboard" => {
                if keyboard_open {
                    style = CapsuleActionStyle::ActiveToggle;
                }
            }
            "ctx:win_max_restore" => {
                if snap.window_is_maximized {
                    label = "❐ 还原".into();
                    style = CapsuleActionStyle::Accent;
                }
            }
            "ctx:web_search" => {
                let t = snap.selected_text.trim();
                if t.starts_with("http://") || t.starts_with("https://") {
                    label = "↗ 打开链接".into();
                }
            }
            "key:ENTER"
                if scene == Some(ContextSceneId::TextInput)
                    && snap.is_finder
                    && !snap.is_secure_input =>
            {
                if label == "✓ 回车" {
                    label = "✓ 完成".into();
                }
            }
            _ => {}
        }

        Some(RingSectorItem::new(label, action_id, style))
    }

    fn build_scene_sectors(
        scene: ContextSceneId,
        snap: &ContextSnapshot,
        cfg: &SmartContextConfig,
        keyboard_open: bool,
        voice_recording: bool,
    ) -> Vec<RingSectorItem> {
        let items = resolved_builtin_scene_items(cfg, scene);
        items
            .iter()
            .filter_map(|it| {
                Self::materialize_item(Some(scene), it, snap, keyboard_open, voice_recording)
            })
            .collect()
    }

    fn build_custom_app_ring(
        app_scene: &CustomAppSceneConfig,
        snap: &ContextSnapshot,
        keyboard_open: bool,
        voice_recording: bool,
        anchor: Option<(f64, f64)>,
    ) -> Option<(BallOrbVisual, ContextRingModel)> {
        let items: Vec<RingSectorItem> = app_scene
            .items
            .iter()
            .filter_map(|it| Self::materialize_item(None, it, snap, keyboard_open, voice_recording))
            .collect();
        if items.is_empty() {
            return None;
        }
        let icon = app_scene.icon.chars().next().unwrap_or('✦');
        let tag = if app_scene.name.trim().is_empty() {
            if snap.app_name.trim().is_empty() {
                "应用".to_string()
            } else {
                snap.app_name.clone()
            }
        } else {
            app_scene.name.clone()
        };
        let orb = BallOrbVisual {
            center_icon: Some(icon),
            tint: Some(ContextThemeTint::Content),
            badge_text: None,
            badge_clickable_to_expand: false,
        };
        let ring = ContextRingModel {
            center_icon: icon,
            tag,
            tint: ContextThemeTint::Content,
            items,
            anchor_click: anchor,
        };
        Some((orb, ring))
    }

    fn build_window_ring(
        snap: &ContextSnapshot,
        cfg: &SmartContextConfig,
        anchor: Option<(f64, f64)>,
    ) -> ContextRingModel {
        let items =
            Self::build_scene_sectors(ContextSceneId::WindowControl, snap, cfg, false, false);
        ContextRingModel {
            center_icon: '🪟',
            tag: "窗口".into(),
            tint: ContextThemeTint::Window,
            items,
            anchor_click: anchor,
        }
    }

    fn build_secure_input_sectors(
        snap: &ContextSnapshot,
        cfg: &SmartContextConfig,
        keyboard_open: bool,
    ) -> Vec<RingSectorItem> {
        let configured = resolved_builtin_scene_items(cfg, ContextSceneId::TextInput);
        let mut out: Vec<RingSectorItem> = configured
            .iter()
            .filter(|it| !is_forbidden_in_secure_input(&it.action))
            .filter_map(|it| {
                Self::materialize_item(
                    Some(ContextSceneId::TextInput),
                    it,
                    snap,
                    keyboard_open,
                    false,
                )
            })
            .collect();

        const REQUIRED_SECURE_ACTIONS: &[(&str, &str, &str)] = &[
            ("📋 粘贴", "paste", "primary"),
            ("⌨ 87键", "ctx:toggle_keyboard", "normal"),
            ("✓ 回车", "key:ENTER", "success"),
            ("全选", "select_all", "normal"),
            ("清空", "clear_input", "danger"),
        ];
        for &(label, action, style) in REQUIRED_SECURE_ACTIONS {
            let exists = out.iter().any(|it| {
                it.action.trim().eq_ignore_ascii_case(action)
                    || (action == "key:ENTER"
                        && it
                            .action
                            .trim()
                            .strip_prefix("key:")
                            .and_then(crate::action::parse_key_chord)
                            == Some((0, crate::input::KEY_ENTER)))
            });
            if !exists {
                let fallback = ContextActionItemConfig::new(label, action, style);
                if let Some(sector) = Self::materialize_item(
                    Some(ContextSceneId::TextInput),
                    &fallback,
                    snap,
                    keyboard_open,
                    false,
                ) {
                    out.push(sector);
                }
            }
        }
        out
    }

    fn build_content_ring(
        snap: &ContextSnapshot,
        cfg: &SmartContextConfig,
        keyboard_open: bool,
        voice_recording: bool,
        anchor: Option<(f64, f64)>,
        desktop_expanded: bool,
    ) -> Option<(BallOrbVisual, ContextRingModel)> {
        // 0. 密码框与系统级 SecureEventInput 安全护盾态（含终端 sudo/ssh 等 is_editable_input 为 false 的场景）
        if snap.is_secure_input {
            let items = Self::build_secure_input_sectors(snap, cfg, keyboard_open);
            let orb = BallOrbVisual {
                center_icon: Some('🔒'),
                tint: Some(ContextThemeTint::UndoShield),
                badge_text: None,
                badge_clickable_to_expand: false,
            };
            let ring = ContextRingModel {
                center_icon: '🔒',
                tag: "密码".into(),
                tint: ContextThemeTint::UndoShield,
                items,
                anchor_click: anchor,
            };
            return Some((orb, ring));
        }

        // 1. 可编辑文本输入框聚焦态
        if snap.is_editable_input && is_builtin_scene_enabled(cfg, ContextSceneId::TextInput) {
            let tag = if snap.is_finder {
                "改名".to_string()
            } else {
                "输入".to_string()
            };
            let items = Self::build_scene_sectors(
                ContextSceneId::TextInput,
                snap,
                cfg,
                keyboard_open,
                voice_recording,
            );
            let orb = BallOrbVisual {
                center_icon: Some('⌨'),
                tint: Some(ContextThemeTint::Content),
                badge_text: None,
                badge_clickable_to_expand: false,
            };
            let ring = ContextRingModel {
                center_icon: '⌨',
                tag,
                tint: ContextThemeTint::Content,
                items,
                anchor_click: anchor,
            };
            return Some((orb, ring));
        }

        // 2. 全局选中文本态
        if snap.has_selected_text && is_builtin_scene_enabled(cfg, ContextSceneId::TextSelection) {
            let items = Self::build_scene_sectors(
                ContextSceneId::TextSelection,
                snap,
                cfg,
                keyboard_open,
                voice_recording,
            );
            let orb = BallOrbVisual {
                center_icon: Some('T'),
                tint: Some(ContextThemeTint::Content),
                badge_text: Some("T".into()),
                badge_clickable_to_expand: false,
            };
            let ring = ContextRingModel {
                center_icon: 'T',
                tag: "文本".into(),
                tint: ContextThemeTint::Content,
                items,
                anchor_click: anchor,
            };
            return Some((orb, ring));
        }

        // 3. 非 Finder 应用优先匹配用户自定义的「应用专属场景」
        if !snap.is_finder {
            if let Some((_, app_scene)) = match_custom_app_scene(cfg, snap) {
                return Self::build_custom_app_ring(
                    app_scene,
                    snap,
                    keyboard_open,
                    voice_recording,
                    anchor,
                );
            }
        }

        // 4. Finder 七大细分场景感应
        if snap.is_finder && cfg.finder_enabled {
            if snap.is_desktop_surface
                && snap.selected_file_count == 0
                && !snap.clipboard_has_files
                && !desktop_expanded
            {
                return None;
            }
            if let Some(res) =
                Self::build_finder_ring(snap, cfg, keyboard_open, voice_recording, anchor)
            {
                return Some(res);
            }
        }

        // 5. 若 Finder 内置场景被单独停用且用户定义了 Finder 自定义应用规则，则兜底匹配
        if snap.is_finder {
            if let Some((_, app_scene)) = match_custom_app_scene(cfg, snap) {
                return Self::build_custom_app_ring(
                    app_scene,
                    snap,
                    keyboard_open,
                    voice_recording,
                    anchor,
                );
            }
        }

        None
    }

    fn build_finder_ring(
        snap: &ContextSnapshot,
        cfg: &SmartContextConfig,
        keyboard_open: bool,
        voice_recording: bool,
        anchor: Option<(f64, f64)>,
    ) -> Option<(BallOrbVisual, ContextRingModel)> {
        let count = snap.selected_file_count;
        let first_path = snap.selected_paths.first().map(String::as_str).unwrap_or("");
        let in_trash = is_trash_path(&snap.current_dir) || is_trash_path(first_path);
        let tint = if snap.multiselect_active {
            ContextThemeTint::MultiSelect
        } else {
            ContextThemeTint::Content
        };

        let (scene, center_icon, tag, badge_text) = if in_trash {
            (
                ContextSceneId::FinderTrash,
                '🗑',
                "废纸篓".to_string(),
                (count > 0).then(|| count.to_string()),
            )
        } else if count == 0 {
            (
                ContextSceneId::FinderEmpty,
                '📁',
                if snap.is_desktop_surface {
                    "桌面".to_string()
                } else {
                    "目录".to_string()
                },
                None,
            )
        } else if count >= 2 {
            (
                ContextSceneId::FinderMulti,
                '☑',
                format!("已选 {}", count),
                Some(count.to_string()),
            )
        } else {
            match classify_finder_path(first_path) {
                FinderItemKind::Volume => (
                    ContextSceneId::FinderVolume,
                    '⏏',
                    "外接卷".to_string(),
                    Some("1".into()),
                ),
                FinderItemKind::Folder => (
                    ContextSceneId::FinderFolder,
                    '📁',
                    "文件夹".to_string(),
                    Some("1".into()),
                ),
                FinderItemKind::Archive => (
                    ContextSceneId::FinderArchive,
                    '📦',
                    "压缩包".to_string(),
                    Some("1".into()),
                ),
                FinderItemKind::AppBundle => (
                    ContextSceneId::FinderFile,
                    '📄',
                    "应用".to_string(),
                    Some("1".into()),
                ),
                FinderItemKind::DiskImage => (
                    ContextSceneId::FinderFile,
                    '📄',
                    "镜像包".to_string(),
                    Some("1".into()),
                ),
                FinderItemKind::File | FinderItemKind::MediaOrDoc => (
                    ContextSceneId::FinderFile,
                    '📄',
                    "文件".to_string(),
                    Some("1".into()),
                ),
            }
        };

        if !is_builtin_scene_enabled(cfg, scene) {
            return None;
        }
        let items = Self::build_scene_sectors(scene, snap, cfg, keyboard_open, voice_recording);
        let orb = BallOrbVisual {
            center_icon: Some(center_icon),
            tint: Some(tint),
            badge_text,
            badge_clickable_to_expand: false,
        };
        let ring = ContextRingModel {
            center_icon,
            tag,
            tint,
            items,
            anchor_click: anchor,
        };
        Some((orb, ring))
    }
}

pub fn is_forbidden_in_secure_input(action: &str) -> bool {
    let trimmed = action.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "voice"
            | "voice_input"
            | "copy"
            | "cut"
            | "ctx:toggle_nine_grid"
            | "ctx:touch_select"
            | "ctx:web_search"
            | "ctx:send_to_agent"
    ) {
        return true;
    }
    if crate::action::is_action_blocked_in_secure_input(trimmed) {
        return true;
    }
    if let Some(seq_body) = lower.strip_prefix("seq:") {
        if seq_body
            .split(';')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .any(is_forbidden_in_secure_input)
        {
            return true;
        }
    }
    if let Some(crate::modes::LayoutAction::Apply { panels, .. }) =
        crate::modes::parse_layout_action(trimmed)
    {
        if panels.contains(&crate::modes::ModeId::NineGrid) {
            return true;
        }
    }
    if lower.starts_with("key:") {
        if let Some((mods, key)) = crate::action::parse_key_chord(&trimmed[4..]) {
            if mods == crate::input::MOD_SUPER
                && (key == crate::input::KEY_C || key == crate::input::KEY_X)
            {
                return true;
            }
        }
    }
    false
}

/// 从 macOS 底层桥接采集一次当前上下文快照（Linux 下返回默认空快照）
#[cfg(target_os = "macos")]
pub fn poll_platform_context() -> ContextSnapshot {
    let mut raw = crate::macos::GgMacContextRaw::default();
    let mut buf = vec![0u8; 8192];
    let written = unsafe {
        crate::macos::gg_macos_query_context(&mut raw as *mut _, buf.as_mut_ptr(), buf.len())
    };
    let slice = &buf[..written.min(buf.len())];
    let mut parts = slice.split(|&b| b == 0);
    let mut next_str = || -> String {
        parts
            .next()
            .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
            .unwrap_or_default()
    };

    let bundle_id = next_str();
    let app_name = next_str();
    let current_dir = next_str();
    let selected_text = next_str();
    let mut selected_paths = Vec::new();
    for seg in parts {
        if !seg.is_empty() {
            selected_paths.push(String::from_utf8_lossy(seg).into_owned());
        }
    }

    ContextSnapshot {
        front_pid: raw.front_pid,
        window_hash: raw.window_hash,
        click_seq: raw.click_seq,
        ax_trusted: raw.ax_trusted != 0,
        bundle_id,
        app_name,
        has_window: raw.has_window != 0,
        hit_window_chrome: raw.hit_window_chrome != 0,
        is_finder: raw.is_finder != 0,
        is_desktop_surface: raw.is_desktop_surface != 0,
        is_terminal: raw.is_terminal != 0,
        is_editable_input: raw.is_editable_input != 0,
        is_secure_input: raw.is_secure_input != 0,
        has_selected_text: raw.has_selected_text != 0,
        clipboard_has_files: raw.clipboard_has_files != 0,
        clipboard_has_text: raw.clipboard_has_text != 0,
        window_is_maximized: raw.window_is_maximized != 0,
        multiselect_active: raw.multiselect_active != 0,
        last_click_is_touch: raw.last_click_is_touch != 0,
        ax_busy_timeout: raw.ax_busy_timeout != 0,
        touch_select_armed: raw.touch_select_armed != 0,
        selection_bounds: (raw.sel_bounds_valid != 0).then_some(SelectionBounds {
            start_x: raw.sel_start_x,
            start_y: raw.sel_start_y,
            start_mid_y: raw.sel_start_mid_y,
            end_x: raw.sel_end_x,
            end_y: raw.sel_end_y,
            end_mid_y: raw.sel_end_mid_y,
        }),
        display_count: raw.display_count.max(1),
        selected_file_count: raw.selected_file_count,
        last_click_x: raw.last_click_x,
        last_click_y: raw.last_click_y,
        current_dir,
        selected_text,
        selected_paths,
    }
}

#[cfg(not(target_os = "macos"))]
pub fn poll_platform_context() -> ContextSnapshot {
    ContextSnapshot::default()
}

pub fn resolve_finder_target_dir(snap: &ContextSnapshot) -> Option<PathBuf> {
    if let Some(first) = snap.selected_paths.first() {
        let p = Path::new(first);
        if p.is_dir() && !first.to_ascii_lowercase().ends_with(".app") {
            return Some(p.to_path_buf());
        }
        if let Some(parent) = p.parent() {
            return Some(parent.to_path_buf());
        }
    }
    if !snap.current_dir.is_empty() {
        let p = Path::new(&snap.current_dir);
        if p.exists() {
            return Some(p.to_path_buf());
        }
    }
    None
}

pub fn spawn_terminal_at_dir(dir: &Path) {
    let candidates = [
        "/Applications/Ghostty.app",
        "/Applications/iTerm.app",
        "/Applications/WezTerm.app",
        "/Applications/kitty.app",
        "/Applications/Warp.app",
        "/Applications/Alacritty.app",
    ];
    let chosen = candidates
        .iter()
        .copied()
        .find(|app_path| Path::new(app_path).exists())
        .unwrap_or("/System/Applications/Utilities/Terminal.app");

    let _ = Command::new("open")
        .arg("-a")
        .arg(chosen)
        .arg(dir)
        .spawn();
}

pub fn spawn_compress_paths_to_zip(paths: Vec<String>) {
    if paths.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        let first = Path::new(&paths[0]);
        let Some(parent) = first.parent() else {
            return;
        };
        let base_stem = if paths.len() == 1 {
            first
                .file_stem()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("Archive")
                .to_string()
        } else {
            "归档".to_string()
        };

        let mut dest = parent.join(format!("{}.zip", base_stem));
        let mut suffix = 2u32;
        while dest.exists() && suffix < 1000 {
            dest = parent.join(format!("{} {}.zip", base_stem, suffix));
            suffix += 1;
        }

        if paths.len() == 1 {
            let _ = Command::new("/usr/bin/ditto")
                .args(["-c", "-k", "--sequesterRsrc", "--keepParent"])
                .arg(&paths[0])
                .arg(&dest)
                .status();
        } else {
            let stage_dir =
                std::env::temp_dir().join(format!("gg_zip_{}_{}", std::process::id(), suffix));
            if fs::create_dir_all(&stage_dir).is_ok() {
                for src in &paths {
                    let sp = Path::new(src);
                    if let Some(name) = sp.file_name() {
                        let _ = Command::new("/bin/cp")
                            .arg("-R")
                            .arg(sp)
                            .arg(stage_dir.join(name))
                            .status();
                    }
                }
                let _ = Command::new("/usr/bin/ditto")
                    .args(["-c", "-k", "--sequesterRsrc"])
                    .arg(&stage_dir)
                    .arg(&dest)
                    .status();
                let _ = fs::remove_dir_all(&stage_dir);
            }
        }
    });
}

pub fn spawn_web_search_or_open(raw_text: &str) {
    let trimmed = raw_text.trim();
    if trimmed.is_empty() {
        return;
    }
    let url = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        let encoded = percent_encode_query(trimmed);
        format!("https://www.google.com/search?q={}", encoded)
    };
    let _ = Command::new("open").arg(url).spawn();
}

fn percent_encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            b' ' => out.push('+'),
            other => {
                out.push_str(&format!("%{:02X}", other));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_finder_snap() -> ContextSnapshot {
        ContextSnapshot {
            front_pid: 120,
            window_hash: 0xABCD,
            click_seq: 1,
            ax_trusted: true,
            bundle_id: "com.apple.finder".into(),
            app_name: "Finder".into(),
            has_window: true,
            is_finder: true,
            current_dir: "/Users/test/Downloads".into(),
            display_count: 1,
            ..ContextSnapshot::default()
        }
    }

    #[test]
    fn finder_file_ring_is_pure_without_cross_layer_buttons_and_supports_custom_items_and_app_scenes() {
        let mut cfg = SmartContextConfig::default();
        let mut engine = ContextEngine::new();
        let t0 = Instant::now();

        let mut snap = base_finder_snap();
        snap.selected_file_count = 1;
        snap.selected_paths = vec!["/Users/test/Downloads/report.pdf".into()];
        engine.evaluate(snap.clone(), &cfg, false, t0);

        let ring = engine.ring.as_ref().expect("file ring");
        assert_eq!(ring.tag, "文件");
        assert_eq!(ring.tint, ContextThemeTint::Content);
        assert!(ring.items.iter().any(|i| i.action == "ctx:finder_delete"));
        // 文件环中不再混入「🪟 窗口」按钮
        assert!(!ring.items.iter().any(|i| i.action == "ctx:flip_window"));

        // 自定义「文件」场景支持任意自定义快捷键 / 外部命令动作项
        cfg.scene_items.insert(
            ContextSceneId::FinderFile.config_key().into(),
            vec![
                ContextActionItemConfig::new("🗑 删除", "ctx:finder_delete", "danger"),
                ContextActionItemConfig::new("用 Cursor 开", "exec:open -a Cursor .", "accent"),
            ],
        );
        engine.evaluate(snap.clone(), &cfg, false, t0);
        let custom_ring = engine.ring.as_ref().expect("custom file ring");
        assert_eq!(custom_ring.items.len(), 2);
        assert_eq!(custom_ring.items[1].label, "用 Cursor 开");
        assert_eq!(custom_ring.items[1].action, "exec:open -a Cursor .");

        // 点击窗口标题栏空白处 -> 切换为纯粹的「窗口」控制环（不含 `↩ 返回`），再次点回文件区域立即切回文件环
        snap.click_seq = 2;
        snap.hit_window_chrome = true;
        engine.evaluate(snap.clone(), &cfg, false, t0);

        let win_ring = engine.ring.as_ref().expect("window ring");
        assert_eq!(win_ring.tag, "窗口");
        assert_eq!(win_ring.tint, ContextThemeTint::Window);
        assert!(!win_ring.items.iter().any(|i| i.action == "ctx:back_content"));

        snap.click_seq = 3;
        snap.hit_window_chrome = false;
        engine.evaluate(snap, &cfg, false, t0);
        assert_eq!(engine.ring.as_ref().map(|r| r.tag.as_str()), Some("文件"));

        // 按 App 新增专属场景（如 Safari）-> 自动匹配展开专属环，划选文字或点标题栏仍自动切对应环
        cfg.app_scenes.push(CustomAppSceneConfig {
            name: "Safari".into(),
            app_match: "com.apple.safari".into(),
            enabled: true,
            icon: "✦".into(),
            items: vec![
                ContextActionItemConfig::new("← 后退", "key:CMD+[", "normal"),
                ContextActionItemConfig::new("刷新 ⌘R", "key:CMD+R", "primary"),
            ],
        });
        let safari_snap = ContextSnapshot {
            front_pid: 512,
            window_hash: 0x2222,
            click_seq: 4,
            ax_trusted: true,
            bundle_id: "com.apple.Safari".into(),
            app_name: "Safari".into(),
            has_window: true,
            display_count: 1,
            ..ContextSnapshot::default()
        };
        engine.evaluate(safari_snap, &cfg, false, t0);
        let app_ring = engine.ring.as_ref().expect("safari app ring");
        assert_eq!(app_ring.tag, "Safari");
        assert_eq!(app_ring.items.len(), 2);
        assert_eq!(app_ring.items[1].action, "key:CMD+R");
    }

    #[test]
    fn untrusted_accessibility_shows_explicit_permission_ring_instead_of_dead_actions() {
        let cfg = SmartContextConfig::default();
        let mut engine = ContextEngine::new();
        let mut snap = base_finder_snap();
        snap.ax_trusted = false;
        engine.evaluate(snap, &cfg, false, Instant::now());

        let ring = engine.ring.as_ref().expect("permission ring");
        assert_eq!(ring.tag, "需授权");
        assert_eq!(ring.items[0].action, "ctx:open_ax_settings");
    }

    #[test]
    fn normal_window_uses_option1_standby_badge_and_expands_on_badge_tap() {
        let cfg = SmartContextConfig::default();
        let mut engine = ContextEngine::new();
        let t0 = Instant::now();

        let snap = ContextSnapshot {
            front_pid: 400,
            window_hash: 0x9999,
            click_seq: 1,
            ax_trusted: true,
            bundle_id: "com.apple.Notes".into(),
            app_name: "Notes".into(),
            has_window: true,
            display_count: 2,
            ..ContextSnapshot::default()
        };
        engine.evaluate(snap.clone(), &cfg, false, t0);

        assert!(engine.ring.is_none());
        assert_eq!(engine.orb_visual.center_icon, None);

        let quick = engine.build_quick_ring_model(&cfg, false);
        assert!(quick.items.iter().any(|m| m.action == "mission_control"));
        assert!(quick.items.iter().any(|m| m.action == "ctx:flip_window"));

        engine.flip_to_window_mode();
        engine.evaluate(snap, &cfg, false, t0);
        let ring = engine.ring.as_ref().expect("window ring after flip_to_window_mode");
        assert_eq!(ring.tag, "窗口");
        assert!(ring
            .items
            .iter()
            .any(|m| m.action == "ctx:win_next_display"));
        assert!(ring.items.iter().any(|m| m.action == "mission_control"));
    }

    #[test]
    fn browser_refresh_is_only_added_to_browser_shortcuts() {
        let cfg = SmartContextConfig::default();
        let radial = crate::config::RadialConfig::default();
        let mut engine = ContextEngine::new();
        for (bundle, name, expected) in [
            ("com.apple.Safari", "Safari", true),
            ("com.microsoft.edgemac", "Microsoft Edge", true),
            ("com.google.Chrome", "Google Chrome", true),
            ("org.mozilla.firefox", "Firefox", true),
            ("company.thebrowser.Browser", "Arc", true),
            ("", "Microsoft Edge", true),
            ("com.apple.Preview", "预览", false),
            ("com.apple.archiveutility", "Archive Utility", false),
            ("com.apple.Notes", "Notes", false),
        ] {
            let snap = ContextSnapshot {
                bundle_id: bundle.into(),
                app_name: name.into(),
                has_window: true,
                ..ContextSnapshot::default()
            };
            engine.evaluate(snap, &cfg, false, Instant::now());
            for ring in [
                engine.build_quick_ring_model(&cfg, false),
                engine.build_unified_global_ring_model(&cfg, &radial.items, false),
            ] {
                let refresh = ring.items.iter().filter(|i| i.action == "key:CMD+R");
                assert_eq!(refresh.count(), usize::from(expected), "{name}");
                if expected || name == "预览" {
                    assert_eq!(ring.items[0].action, "ctx:touch_select");
                }
                if expected {
                    assert_eq!(ring.items[1].label, "刷新 ⌘R");
                    assert_eq!(ring.items[1].action, "key:CMD+R");
                }
            }
        }
    }

    #[test]
    fn browser_refresh_needs_a_window_and_smart_context_but_not_text_selection() {
        let mut cfg = SmartContextConfig {
            text_selection_enabled: false,
            ..SmartContextConfig::default()
        };
        let radial = crate::config::RadialConfig::default();
        let mut engine = ContextEngine::new();
        engine.last_snapshot.bundle_id = "com.microsoft.edgemac".into();
        engine.last_snapshot.has_window = true;
        let ring = engine.build_unified_global_ring_model(&cfg, &radial.items, true);
        assert_eq!(ring.items[0].action, "key:CMD+R");
        assert!(!ring.items.iter().any(|i| i.action == "ctx:touch_select"));

        cfg.enabled = false;
        let ring = engine.build_unified_global_ring_model(&cfg, &radial.items, false);
        assert!(!ring.items.iter().any(|i| i.action == "key:CMD+R"));
        cfg.enabled = true;
        engine.last_snapshot.has_window = false;
        let ring = engine.build_unified_global_ring_model(&cfg, &radial.items, false);
        assert!(!ring.items.iter().any(|i| i.action == "key:CMD+R"));
    }

    #[test]
    fn browser_refresh_respects_custom_shortcuts_and_focused_input() {
        let cfg = SmartContextConfig::default();
        let mut engine = ContextEngine::new();
        let mut snap = ContextSnapshot {
            bundle_id: "com.microsoft.edgemac".into(),
            has_window: true,
            ..ContextSnapshot::default()
        };
        engine.evaluate(snap.clone(), &cfg, false, Instant::now());
        for action in ["key:CMD+R", "key:cmd+r", "key:COMMAND + R"] {
            let items = [crate::config::RadialItemConfig {
                label: "重新载入".into(),
                action: action.into(),
            }];
            let ring = engine.build_unified_global_ring_model(&cfg, &items, false);
            assert_eq!(ring.items[1].label, "重新载入");
            assert_eq!(ring.items[1].action, action);
            assert!(!ring.items.iter().any(|i| i.label == "刷新 ⌘R"));
        }

        snap.is_editable_input = true;
        engine.evaluate(snap, &cfg, false, Instant::now());
        let input = engine.ring.as_ref().expect("focused input ring");
        assert_eq!(input.tag, "输入");
        assert!(!input.items.iter().any(|i| i.action == "key:CMD+R"));
    }

    #[test]
    fn web_browser_standby_keeps_ring_closed_and_quick_ring_exposes_touch_select_and_mission_control() {
        let cfg = SmartContextConfig::default();
        let mut engine = ContextEngine::new();
        let t0 = Instant::now();

        let mut snap = ContextSnapshot {
            front_pid: 420,
            window_hash: 0x8888,
            click_seq: 1,
            ax_trusted: true,
            bundle_id: "com.apple.Safari".into(),
            app_name: "Safari".into(),
            has_window: true,
            display_count: 1,
            ..ContextSnapshot::default()
        };
        engine.evaluate(snap.clone(), &cfg, false, t0);

        // 待命态下圆环完全收起，球体无中心杂项图标
        assert!(engine.ring.is_none());
        assert_eq!(engine.orb_visual.center_icon, None);

        // 单击悬浮球展开的快捷圆环在浏览器下自动首位提供 `🖍 划词` 与 `🗂 调度中心`、`🪟 窗口分屏`、`⌨ 展开面板`
        let quick = engine.build_quick_ring_model(&cfg, false);
        assert_eq!(quick.items[0].action, "ctx:touch_select");
        assert!(quick.items.iter().any(|i| i.action == "mission_control"));
        assert!(quick.items.iter().any(|i| i.action == "ctx:flip_window"));
        assert!(quick.items.iter().any(|i| i.action == "ctx:toggle_last_panel"));

        // 点完 `🖍 划词` 后圆环保持收起，球体自身亮起绿圈与 `🖍` 图标
        snap.touch_select_armed = true;
        engine.evaluate(snap, &cfg, false, t0);
        assert!(engine.ring.is_none());
        assert_eq!(engine.orb_visual.center_icon, Some('🖍'));
        assert_eq!(engine.orb_visual.tint, Some(ContextThemeTint::MultiSelect));
    }

    #[test]
    fn secure_input_shows_amber_password_shield_and_filters_sensitive_sectors() {
        let mut cfg = SmartContextConfig::default();
        let mut engine = ContextEngine::new();
        let t0 = Instant::now();

        // 1. 浏览器 / 原生 AXSecureTextField 密码框：琥珀警示色调 + 🔒 密码标签 + 过滤敏感动作
        let web_pwd_snap = ContextSnapshot {
            front_pid: 610,
            window_hash: 0x7711,
            click_seq: 1,
            ax_trusted: true,
            bundle_id: "com.apple.Safari".into(),
            app_name: "Safari".into(),
            has_window: true,
            is_editable_input: true,
            is_secure_input: true,
            display_count: 1,
            ..ContextSnapshot::default()
        };
        engine.evaluate(web_pwd_snap.clone(), &cfg, false, t0);
        assert!(!engine.immediate_shield);
        assert_eq!(engine.orb_visual.center_icon, Some('🔒'));
        assert_eq!(engine.orb_visual.tint, Some(ContextThemeTint::UndoShield));

        let ring = engine.ring.as_ref().expect("secure password ring");
        assert_eq!(ring.center_icon, '🔒');
        assert_eq!(ring.tag, "密码");
        assert_eq!(ring.tint, ContextThemeTint::UndoShield);

        let actions: Vec<&str> = ring.items.iter().map(|i| i.action.as_str()).collect();
        for required in [
            "paste",
            "ctx:toggle_keyboard",
            "key:ENTER",
            "select_all",
            "clear_input",
        ] {
            assert!(
                actions.contains(&required),
                "secure ring must retain {required}, got {actions:?}"
            );
        }
        for forbidden in ["voice", "voice_input", "ctx:toggle_nine_grid", "copy", "cut"] {
            assert!(
                !actions.contains(&forbidden),
                "secure ring must filter out {forbidden}, got {actions:?}"
            );
        }

        // 87 键全键盘已展开时，`ctx:toggle_keyboard` 扇区应呈激活高亮态
        engine.evaluate(web_pwd_snap, &cfg, true, t0);
        let kb_sector = engine
            .ring
            .as_ref()
            .unwrap()
            .items
            .iter()
            .find(|i| i.action == "ctx:toggle_keyboard")
            .unwrap();
        assert_eq!(kb_sector.style, CapsuleActionStyle::ActiveToggle);

        // 2. 终端 sudo / ssh 等待密码（is_editable_input = false, is_secure_input = true），
        // 且用户自定义了含复制/剪切/语音/九宫格/文本注入的输入框与终端场景时：仍强制进入 🔒 密码态并补齐核心动作
        cfg.scene_items.insert(
            ContextSceneId::TextInput.config_key().into(),
            vec![
                ContextActionItemConfig::new("🎤 语音", "voice", "accent"),
                ContextActionItemConfig::new("⌨ 九宫格", "ctx:toggle_nine_grid", "primary"),
                ContextActionItemConfig::new("📋 复制", "copy", "normal"),
                ContextActionItemConfig::new("✂ 剪切", "cut", "normal"),
                ContextActionItemConfig::new("快捷键复制", "key:CMD+C", "normal"),
                ContextActionItemConfig::new("灌入命令", "submit:ls -la", "normal"),
            ],
        );
        cfg.app_scenes.push(CustomAppSceneConfig {
            name: "Ghostty".into(),
            app_match: "com.mitchellh.ghostty".into(),
            enabled: true,
            icon: "✦".into(),
            items: vec![
                ContextActionItemConfig::new("🎤 语音", "voice", "accent"),
                ContextActionItemConfig::new("灌入提示词", "submit:git status", "primary"),
            ],
        });

        let sudo_snap = ContextSnapshot {
            front_pid: 612,
            window_hash: 0x7722,
            click_seq: 2,
            ax_trusted: true,
            bundle_id: "com.mitchellh.ghostty".into(),
            app_name: "Ghostty".into(),
            has_window: true,
            is_terminal: true,
            is_editable_input: false,
            is_secure_input: true,
            display_count: 1,
            ..ContextSnapshot::default()
        };
        engine.evaluate(sudo_snap, &cfg, false, t0);
        let sudo_ring = engine.ring.as_ref().expect("terminal sudo secure ring");
        assert_eq!(sudo_ring.center_icon, '🔒');
        assert_eq!(sudo_ring.tag, "密码");
        assert_eq!(sudo_ring.tint, ContextThemeTint::UndoShield);
        let sudo_actions: Vec<&str> = sudo_ring.items.iter().map(|i| i.action.as_str()).collect();
        assert_eq!(
            sudo_actions,
            vec![
                "paste",
                "ctx:toggle_keyboard",
                "key:ENTER",
                "select_all",
                "clear_input"
            ]
        );
    }
}
