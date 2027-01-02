# 常见问题

[回到首页](../README.md) · [平板安装](#tablet) · [macOS 授权](#accessibility) · [Linux 安装](#wayland) · [找回浮球](#orb) · [输入与隐私](#secure) · [开机自启](#autostart) · [更新](#updates)

<a id="tablet"></a>

## 平板上先装什么？怎么选包？

先按照适用于你这款平板的移植指南安装 macOS 或 Linux 和触屏驱动。能用平板自带的触屏操作桌面后，就可以安装 GestureGear，使用悬浮球、触控板和屏幕键盘。

如果平板装了多个系统，请在每个系统里分别安装对应版本。在当前系统的终端里执行 `uname -m`，输出 `arm64` 或 `aarch64` 就选 ARM64，输出 `x86_64` 就选 x64。[查看安装包对照表](../README.md#install)

<a id="accessibility"></a>

## 在 macOS 上能看到面板，为什么点按没有反应？

第一次运行时，macOS 会询问是否允许 GestureGear 使用「辅助功能」。移动鼠标、发送快捷键和识别前台选区都需要这项权限。

1. 把 GestureGear 从 DMG 拖到「应用程序」，从那里启动。若浮球提示需授权，可直接点提示前往系统设置。
2. 在 macOS 13 及以上打开「系统设置 → 隐私与安全性 → 辅助功能」。macOS 12 的入口在「系统偏好设置 → 安全性与隐私 → 隐私 → 辅助功能」。
3. 允许正在使用的 GestureGear。如果是从终端直接运行命令行程序，检查系统提示的终端应用。回到文本编辑器里，用全键盘试输入一个字母。

从发布版切换到本地构建后，系统可能把它当成另一个应用。若开关已打开但仍无效，先退出旧实例，再重新授权当前副本。详见[本地签名说明](build.md#signing)。

### 为什么某个应用里没有情境操作？

默认只更新浮球图标，单击才显示操作。请检查「圆环与情境」是否启用，对应场景是否关闭。部分应用无法通过 macOS 辅助功能提供选区或窗口信息，这时仍可长按浮球使用全局轮盘。

### 触屏只能单指操作怎么办？

多指操作依赖平板的触屏驱动。在 macOS 上，驱动需要向应用报告多个直接触点。如果系统只能识别单指，可以用「拖选锁定」分段框选，用右侧滚轮条滚动，或先点修饰键再点字母来输入组合键。

### 为什么平板的屏幕键盘弹出时，浮球会移动？

在 macOS 上，GestureGear 检测到 Erhai 屏幕键盘时，会临时挪开可能被挡住的浮球、轮盘和触控板。收起键盘后会回到原来的位置，已保存的布局不受影响。

<a id="wayland"></a>

## Linux 可以在哪些桌面运行？

请在 **Wayland** 会话中启动，推荐 Hyprland。Sway 等合成器也需提供下列协议。仅运行 X11 时无法使用。GNOME 和 KDE 的 Wayland 会话即使能显示托盘图标，也可能缺少虚拟键鼠协议。

| 能力 | `wayland-info` 中的协议名 |
| --- | --- |
| 显示悬浮面板 | `zwlr_layer_shell_v1` |
| 用触控板控制指针 | `zwlr_virtual_pointer_manager_v1` |
| 发送按键和快捷键 | `zwp_virtual_keyboard_manager_v1` |

如果装有 `wayland-utils`，可在当前桌面的终端中检查。无需加入 `input` 组、配置 `/dev/uinput` 或用 root 启动。

```sh
wayland-info | grep -E 'zwlr_layer_shell_v1|zwlr_virtual_pointer_manager_v1|zwp_virtual_keyboard_manager_v1'
```

### 如何把 Linux 版装到固定位置？

在文件管理器里解压[发布包](https://github.com/Sunshow/gesturegear/releases/latest)，进入包含 `gesturegear` 的目录，再打开终端执行以下命令。

```sh
mkdir -p "$HOME/.local/bin"
install -m 755 ./gesturegear "$HOME/.local/bin/gesturegear"
"$HOME/.local/bin/gesturegear"
```

如果原地运行提示权限不足，上面的安装命令也会给目标文件添加执行权限。确认可用后再[开启自启](#autostart)。中文显示为空框时，请安装包含中文字形的字体，如 Noto Sans CJK。

<a id="terminal"></a>

### 为什么 Linux 终端的复制键变成了中断？

GestureGear 通过 Hyprland 识别当前窗口。识别出 foot、kitty、Ghostty 等终端时，「复制」会发送 Ctrl+Shift+C。无法识别时会发送普通的 Ctrl+C，终端可能把它解释为中断。

经常使用其他合成器或未识别的终端时，长按触控板快捷栏按键，单独绑定 `key:CTRL+SHIFT+C` 和 `key:CTRL+SHIFT+V`。请先确认终端使用这组快捷键。

<a id="orb"></a>

## 找不到悬浮球，怎样恢复？

- **macOS**　点菜单栏的 GestureGear 图标，取消勾选「隐藏悬浮球」。
- **Linux**　右键点系统托盘图标，选「显示悬浮球」。左键可开关工作台。Waybar 等面板需要启用系统托盘（StatusNotifierItem）模块。
- **位置不对**　从菜单栏或托盘进入「偏好设置 → 外观与浮球」，点「重置位置」。如果只想整理当前组合，点「重排」即可。

程序同一时间只运行一个实例。再次启动后没有新窗口时，先检查菜单栏或托盘。命令行用户还可在退出程序后使用 [`--reset-pos`](configuration.md#cli) 重置布局状态。

<a id="secure"></a>

## 为什么在 macOS 的密码框里九宫格变成了全键盘？

当 macOS 报告密码框或系统安全输入时，GestureGear 会清空正在拼写的内容，暂停个人词库学习，停止语音触发，并拦截 `submit:`、`draft:` 和 `text:` 文本动作。九宫格会临时换成全键盘，不覆盖原来的布局记忆。终端要求输入密码时也可能触发这项保护。

离开安全输入环境后，如果你没有手动切换布局，九宫格会恢复。这项识别依赖 macOS 和前台应用提供的信号。请勿把密码保存在短语卡片或配置文件里。

<a id="privacy"></a>

## 文字会经过剪贴板吗？个人词库在哪里？

九宫格在本机完成拼音解码和选词，个人词频保存在 [`t9_user.tsv`](configuration.md#files)。正常输入时，所选文字可能短暂经过系统剪贴板。

- **macOS**　九宫格用临时剪贴板和 ⌘V 送出文字。恢复前会检查剪贴板是否已被其他操作更新。剪贴板历史工具是否忽略临时内容，取决于该工具。
- **Linux**　中文九宫格会尝试使用剪贴板，失败时可回退到虚拟键盘。Agent 发送中文或含空格的短语需要 `wl-clipboard` 提供的 `wl-copy` 和 `wl-paste`。原剪贴板包含多种格式或较大文件时，内容可能无法完整恢复。

macOS 上点「搜索」会在浏览器里用 Google 搜索选中文字。选中的是 HTTP 或 HTTPS 链接时会直接打开网址。点 Agent 的发送卡片前，请先确认当前输入框属于你要使用的应用。

<a id="autostart"></a>

## 怎样在登录时自动启动？

打开「偏好设置 → 外观与浮球 → 开机自动启动」，或勾选菜单栏、托盘中的同名选项。把程序移到新位置后，建议关闭再开启一次。

- **macOS**　如果系统要求批准，前往「系统设置 → 通用 → 登录项与扩展」允许启动。必要时程序会使用 `~/Library/LaunchAgents` 下的登录项。
- **Linux**　程序会在 `$XDG_CONFIG_HOME/autostart`（默认 `~/.config/autostart`）下创建 `gesturegear.desktop`。桌面会话需要支持 XDG 自动启动。

如果 Hyprland 会话没有运行 XDG 自动启动，可改用一种手动配置。以下示例假定已安装到 `~/.local/bin`。

在 Lua 启动配置中使用以下语句。

```lua
hl.exec_cmd(os.getenv("HOME") .. "/.local/bin/gesturegear")
```

使用传统 `hyprland.conf` 时，添加这一行。

```ini
exec-once = ~/.local/bin/gesturegear
```

<a id="updates"></a>

## 怎样更新？安装目录只读怎么办？

从菜单栏或托盘选择「检查更新」，也可打开「偏好设置 → 更新与关于」。默认在启动 8 秒后首次检查，之后每 6 小时检查一次。可以关闭自动检查。

更新时会下载对应平台的安装包，发布页提供 `checksums.txt` 时会核对 SHA-256。macOS 还会验证应用签名。若安装目录不可写，请用原来的安装方式更新，或到[发布页](https://github.com/Sunshow/gesturegear/releases/latest)手动下载安装。Linux 内置更新需要 `curl`。
