# 配置与动作参考

[回到首页](../README.md) · [文件位置](#files) · [快捷栏](#shortcuts) · [轮盘与布局](#layouts) · [macOS 情境](#context) · [Agent](#agent) · [动作表](#actions) · [命令行](#cli)

先试试面板上的齿轮。也可以从菜单栏或系统托盘打开「偏好设置」。界面上的改动会自动保存。

| 想调整的内容 | 打开哪一页 |
| --- | --- |
| 主题、透明度、尺寸、面板组合、自启、单击方式 | 外观与浮球 |
| 长按轮盘、macOS 情境触发方式、按应用定制 | 圆环与情境 |
| 输入面板、九宫格语言、语音快捷键、卡片 | 输入与 Agent |
| 指针速度、滚动方向、触控板快捷栏、macOS 底部手势 | 触控与小白条 |
| 查看版本、检查或安装更新 | 更新与关于 |

<a id="files"></a>

## 手动编辑前

首次启动会按默认值生成配置。两个平台都使用以下路径，设置了 `XDG_CONFIG_HOME` 或 `XDG_STATE_HOME` 时，会分别替换 `~/.config` 或 `~/.local/state`。

| 默认路径 | 内容 |
| --- | --- |
| `~/.config/gesturegear/config.toml` | 外观、面板、动作和快捷键 |
| `~/.local/state/gesturegear/state.toml` | 浮球和各布局的位置、缩放、上次打开的面板 |
| `~/.local/state/gesturegear/t9_user.tsv` | 九宫格个人词频与自造词 |

完全退出 GestureGear，备份 `config.toml`，修改后重新启动。**下文的 TOML 是独立片段**。找到已有分组，替换对应字段。不要重复写同名分组或同时使用两种写法定义同一个数组。指定数组会替换原列表，要保留其他按键请在原列表上编辑。

文件解析失败时程序会在终端输出错误并使用默认配置。再次从界面保存前，先修正原文件，避免覆盖原有设置。想查看完整默认值，可用 [`--config`](#cli) 指向一个新文件。

## 浮球和外观

以下顶层字段放在第一个 `[分组]` 之前。

| 字段 | 默认值 | 说明 |
| --- | --- | --- |
| `ball_tap_mode` | `"ring"` | 单击展开圆环、双击开关面板。`"last"` 单击开关上次的面板，`"cycle"` 循环布局。 |
| `long_press_ms` | `320` | 长按浮球或触控板快捷栏的触发时间，单位为毫秒。 |
| `ball_diameter` / `drag_threshold_px` | `54` / `7.0` | 浮球直径和进入拖动状态的移动距离。 |
| `idle_opacity` / `idle_timeout_ms` | `0.68` / `3000` | 浮球闲置后的不透明度与等待毫秒数。 |
| `edge_snap` / `edge_snap_distance_px` | `true` / `42` | 是否在边缘吸附及吸附距离。 |
| `modes` | `["ball", "mouse", "nine_grid", "keyboard", "agent"]` | 启用的面板。没有历史布局时，双击打开第一个可用面板。 |
| `default_keyboard` | `"agent"` | 触控板键盘按钮首次打开的输入方式。也可用 `"nine_grid"` 或 `"keyboard"`。 |
| `restore_last_mode` | `true` | 启动时恢复上次退出前仍打开的面板。 |
| `auto_check_updates` | `true` | 自动检查新版本。 |

在 `[theme]` 下，`preset` 默认为 `"auto"`，可跟随 macOS 深浅色外观或读取 Linux Waybar 配色。固定主题有 `"obsidian"`、`"daylight"`、`"titanium"`、`"ember"`。自定义颜色时用 `"custom"`。

```toml
[theme]
preset = "custom"
bg_hex = "#1e212a"
fg_hex = "#f3f5f8"
accent_hex = "#4f8cff"
panel_alpha = 0.91
global_transparency_percent = 0
```

`panel_alpha` 调整背景不透明度。`global_transparency_percent` 同时淡化背景、文字和按钮，取 0 到 80 的整数。0 保持原样。

<a id="shortcuts"></a>

## 触控板、全键盘与九宫格

下面把触控板快捷栏精简为三个键，给全键盘单独放上保存和查找。

```toml
[trackpad]
cursor_locator = "beacon_only"
show_shortcut_bar = true
shortcuts = [
  { label = "Esc", action = "key:ESC" },
  { label = "复制", action = "copy" },
  { label = "粘贴", action = "paste", style = "primary" },
]

[keyboard]
shortcuts = [
  { label = "保存", action = "save" },
  { label = "查找", action = "find" },
]
```

任一栏写 `shortcuts = []` 可清空。触控板上只想临时隐藏可设 `show_shortcut_bar = false`。原文件若以 `[[keyboard.shortcuts]]` 逐键列出，直接修改这些条目即可。

| 分组 | 常用参数与默认值 |
| --- | --- |
| `[trackpad]` | `width = 376`、`height = 276` 为基准尺寸，`sensitivity = 2.25` 控制指针速度，`acceleration = 0.65` 控制加速。 |
| `[trackpad]` | `natural_scroll = true`、`scroll_speed = 1.0`、`scroll_strip_width = 38.0` 分别设置自然滚动、速度和右侧滚轮条宽度。`show_voice_button = true` 显示语音键。 |
| `[trackpad]` | `cursor_locator` 默认 `"beacon_and_halo"`，唤醒时聚拢、待机时显示停泊环。`"beacon_only"` 只显示聚拢动画，`"off"` 关闭。 |
| `[nine_grid]` | `default_sub_mode` 可选 `"zh"`（默认）、`"en"`、`"123"`。`flick_up_number = true` 允许上划输入数字。 |
| `[keyboard]`、`[nine_grid]`、`[agent]` | `repeat_delay_ms` 和 `repeat_interval_ms` 分别控制开始连发前的等待时间和连发间隔。 |

各面板的初始 `scale` 默认为 `1.0`，已保存的布局可有独立比例。触控板和全键盘支持 0.55–1.90，九宫格支持 0.62–1.85，Agent 支持 0.60–1.85。实际尺寸还受可用屏幕空间限制。

<a id="layouts"></a>

## 轮盘与布局

在「圆环与情境 → 全局圆环」调整长按轮盘。想从主轮盘直接打开一套布局，可在已有的 `[[radial.items]]` 条目旁增加下面一项。

```toml
[[radial.items]]
label = "写作"
action = "layout:writing=mouse+nine_grid"
```

- `layout:mouse+nine_grid` 组合触控板和九宫格。加入 `writing=` 后，这套布局单独记住位置和缩放。
- 面板名可用 `mouse`、`agent`、`nine_grid`、`keyboard`，用 `+` 连接。`layout:ball` 收起面板。`layout:all` 对应「全展开」，包含触控板、Agent 和全键盘。要同时打开四个面板，请写 `layout:mouse+agent+nine_grid+keyboard`。
- `layouts` 打开二级布局轮盘。`radial.layout_items` 为空时自动生成可用组合。自定义时用 `[[radial.layout_items]]`，每项填写 `label` 和 `layout:…` 动作。如果文件里已有 `layout_items = []`，先移除该行。
- `[radial]` 下的 `text_direction` 可设为 `"radial"`（默认辐射）、`"horizontal"`（水平）或 `"tangent"`（弧向）。`inner_radius` 和 `outer_radius` 默认分别为 36.0 和 136.0。

<a id="context"></a>

## macOS 情境与底部手势

在「圆环与情境」点「+ 应用」，可用「拾取前台」填入当前应用信息。下面的例子给 Safari 增加后退和刷新操作，并把情境提示改为选区附近的胶囊条。

```toml
[smart_context]
enabled = true
trigger_mode = "pill"
position_mode = "cursor"
scale = 1.0

[[smart_context.app_scenes]]
name = "Safari"
app_match = "com.apple.safari"
enabled = true
items = [
  { label = "后退", action = "nav_back" },
  { label = "刷新", action = "key:CMD+R", style = "primary" },
]
```

- `trigger_mode` 有 `"calm"`（默认静默微标）、`"pill"`（轻量胶囊）和 `"auto"`（自动圆环）。`position_mode` 可选 `"ball"`（默认贴浮球）或 `"cursor"`（随点击）。圆环 `scale` 范围为 0.75–1.50。
- `app_match` 匹配 Bundle ID 或应用名子串，忽略大小写，多个条件用英文逗号分隔。输入框或文本选区的操作优先于应用专属动作。
- `finder_enabled`、`text_selection_enabled`、`text_input_enabled` 和 `window_control_enabled` 分别控制访达、选区、输入框和窗口操作。可用 `disabled_scenes = ["finder_empty"]` 单独停用某个场景。
- 要替换内置场景的整组操作，可用 `[[smart_context.scene_items.finder_file]]`，每项使用上例中的 `label`、`action` 和可选的 `style`。访达场景有 `finder_file`、`finder_folder`、`finder_archive`、`finder_multi`、`finder_empty`、`finder_volume`、`finder_trash`。其他场景有 `text_selection`、`text_input` 和 `window_control`。

在 `[edge_gesture]` 下，`enabled` 是总开关。`bottom_enabled` 控制底部手势，`show_home_bar` 控制是否常驻显示小白条。`touch_only` 和 `fullscreen_double_swipe` 默认关闭。

| 字段 | 可选值，第一项为默认值 |
| --- | --- |
| `display_scope` | `all`、`external`、`primary` |
| `swipe_up_action` | `mission_control`、`app_expose`、`show_desktop` |
| `swipe_up_hold_action` | `app_expose`、`quick_ring`、`toggle_panels`、`show_desktop` |
| `bottom_horiz_action` | `switch_space`、`switch_app`、`none` |

<a id="agent"></a>

## Agent 预设与语音

每个 `[[agent.profiles]]` 是一个预设，包含左侧的 `left_zone` 和一个或多个 `zones`。下面的「审阅」预设包含取消、填入草稿和复制等操作。将新预设追加到已有预设之后即可。

```toml
[[agent.profiles]]
name = "审阅"

[agent.profiles.left_zone]
cols = 1
items = [
  { label = "取消", action = "key:ESC" },
]

[[agent.profiles.zones]]
title = "常用"
cols = 2
items = [
  { label = "解释", action = "draft:请解释这段代码", style = "primary" },
  { label = "新会话", action = "draft:/new" },
  { label = "复制", action = "copy", span = 2 },
]
```

| 分组 | 设置 |
| --- | --- |
| `[agent]` | `width` 和 `height` 默认 564 和 344。`left_zone_ratio` 默认 0.30，左区 `items = []` 可隐藏左区。 |
| `[agent]` | `voice_mode` 可选 `"hold"`（默认按住）或 `"tap"`（点按切换）。`voice_key` 默认为 `"RIGHTALT"`，也支持 `"RIGHTSUPER"`、`"FN"`、`"FN*2"` 和组合键。 |
| `[agent.scroll_strip]` | `enabled` 控制显示，`width` 和 `label` 控制宽度与标题。`mode` 可选 `"wheel"`（默认滚动）、`"up_down"`（方向键）或 `"page"`（翻页）。 |
| 分区 | `title` 是标题，`cols` 是列数，`weight` 调整行高权重，`items` 按顺序排列卡片。 |
| 卡片 | `label` 和 `sub` 是主副标题，`span` 控制跨列，`row_weight` 调整所在行高度，`repeatable = true` 开启长按连发。 |

卡片、情境操作和触控板快捷键的 `style` 可用 `normal`、`primary`、`accent`、`success`、`warning` 或 `danger`。部分旧配置在启动时会自动补齐布局、设置或 `/new` 入口。

<a id="actions"></a>

## 动作速查

### 常用按键和文字

这些动作可用于轮盘、情境操作、触控板快捷栏、全键盘快捷栏和 Agent 卡片。

| `action` 写法 | 用途 |
| --- | --- |
| `copy` / `paste` | 复制 / 粘贴。macOS 使用 ⌘，Linux 通常用 Ctrl，[识别到终端](faq.md#terminal)时增加 Shift。 |
| `cut` / `select_all` / `undo` / `redo` | 剪切、全选、撤销、重做。 |
| `save` / `find` / `new_tab` / `close_tab` | 保存、查找、新建标签页、关闭标签页。 |
| `right_click` / `middle_click` | 在指针位置点右键或中键。 |
| `screenshot` | macOS 发送 ⌃⇧⌘4，选区复制到剪贴板。要保存文件可用 `key:SHIFT+CMD+4`。Linux 发送 Print。 |
| `key:CTRL+SHIFT+T` | 发送指定按键。修饰键支持 `CTRL`、`SHIFT`、`ALT` / `OPT`、`SUPER` / `CMD`。 |
| `draft:内容` / `text:内容` | 向当前应用输入文字，不按回车。 |
| `submit:内容` | 输入后自动按回车。在终端里可能会执行命令。 |
| `voice` | 触发已设置的语音快捷键。持续按住说话建议使用面板上的语音键。 |
| `clear_input` / `clear_line` | macOS 图形应用中发 ⌘A 和退格，会清空整个输入框。macOS 终端及 Linux 上发 Ctrl+U、Ctrl+K。 |
| `seq:select_all;copy` | 用英文分号连接普通动作，依次执行。 |
| `exec:clipgear toggle` | 通过 `sh -c` 启动外部命令。示例需要已安装 ClipGear。仅使用自己信任的命令。 |
| `nav_back` / `nav_forward` | 在支持的应用里后退或前进。 |
| `close_window` / `switch_space_left` / `switch_space_right` | 关闭窗口或切换相邻桌面。Linux 依赖 Hyprland。 |
| `show_desktop` / `launchpad` | macOS 显示桌面或呼出启动台。Hyprland 的 `show_desktop` 切换特殊工作区。 |

### 轮盘与触控板的专用操作

全局轮盘和触控板快捷栏还支持 `settings`、`layouts`、[指定布局](#layouts)、`mission_control` 和 `quit`。macOS 的 `mission_control` 打开调度中心，Hyprland 需要支持 `overview:toggle`。这些操作不适用于 `seq:`、全键盘快捷栏或 Agent 卡片。

### macOS 情境动作

| `action` 写法 | 用途 |
| --- | --- |
| `ctx:toggle_multiselect` / `ctx:finder_delete` | 切换访达多选，或把选中项目移到废纸篓并提示撤销。 |
| `ctx:finder_compress` / `ctx:finder_eject` | 压缩为 ZIP 或推出选中的卷。 |
| `ctx:copy_path` / `ctx:open_terminal` | 复制路径或在对应目录打开终端。 |
| `ctx:touch_select` / `ctx:web_search` | 开始一次触屏划词，或搜索选中的文字、打开选中的链接。 |
| `ctx:send_to_agent` | 复制选中文字并展开 Agent 面板。 |
| `ctx:toggle_nine_grid` / `ctx:toggle_keyboard` / `ctx:toggle_last_panel` | 开关九宫格、全键盘或上次的面板组合。 |
| `ctx:win_left` / `ctx:win_right` / `ctx:win_top` / `ctx:win_bottom` | 让当前窗口占据指定半屏。 |
| `ctx:win_max_restore` / `ctx:win_center` / `ctx:win_next_display` | 最大化或还原、居中、移动到下一显示器。 |
| `ctx:win_fullscreen` / `ctx:win_minimize` / `ctx:win_close` | 切换原生全屏、最小化、关闭当前窗口。 |
| `ctx:app_expose` | 展示当前应用的多个窗口。 |

<a id="cli"></a>

## 命令行参数

已安装 CLI 时使用 `gesturegear`，在解压目录中使用 `./gesturegear`。启动前先退出正在运行的实例。

| 命令 | 作用 |
| --- | --- |
| `gesturegear --help` | 查看帮助，简写为 `-h`。 |
| `gesturegear --config ./demo.toml` | 读取指定配置，不存在时写入默认值。可简写为 `-c`。位置状态和个人词库仍使用原路径。 |
| `gesturegear --reset-pos` | 用默认状态覆盖 `state.toml`，重置浮球、面板位置、缩放和布局记忆。保留 `config.toml` 与个人词库。 |

[手势图解](gestures.md) · [常见问题](faq.md) · [从源码构建](build.md)
