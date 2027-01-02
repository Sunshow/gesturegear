<div align="center">

<img src="docs/images/logo.png" alt="GestureGear Logo" width="108" height="108" />

# GestureGear

**专为 macOS 与 Linux（Wayland / Hyprland）打造的零抢焦点「智能情境感应悬浮球」—— 集成自适应感应环状轮盘、手机式底部小白条全局手势、内置中英 T9 九宫格输入法、虚拟触控板、可缩放 87 键键盘与全自定义 AI Agent 键盘**

纯 **Rust** 单二进制构建：macOS 端直接基于 Cocoa `NSPanel` 非激活浮层、Accessibility 无障碍实时感应（`AXObserver` + `AXUIElement`）与 CoreGraphics `CGEvent`；Linux 端直接基于 Wayland 原生协议（`zwlr_layer_shell_v1` · `zwlr_virtual_pointer_v1` · `zwp_virtual_keyboard_v1`，无需 root 或 `/dev/uinput`）。<br/>**全局置顶且绝不抢占原窗口焦点**——无论是把便携触控副屏 / iPad Sidecar 接入原生无触屏支持的 macOS（自动感应 Finder 选中文件/目录/压缩包/外接盘、划选文字、聚焦输入框及窗口分屏控制），还是在无物理键鼠的平板上单手 Vibe Coding，都能一指直达。

<p>
  <img src="https://img.shields.io/badge/%E6%9E%B6%E6%9E%84-Rust%20%E5%8D%95%E4%BA%8C%E8%BF%9B%E5%88%B6-c2410c?style=flat-square" alt="Rust Single Binary" />
  <img src="https://img.shields.io/badge/%E5%B9%B3%E5%8F%B0-Wayland%20%7C%20Hyprland%20%7C%20macOS-07182e?style=flat-square" alt="Wayland Hyprland macOS" />
  <img src="https://img.shields.io/badge/%E6%9D%83%E9%99%90-%E5%85%8D%20Root%20%2F%20%E9%9B%B6%E6%8A%A2%E7%84%A6%E7%82%B9-0284c7?style=flat-square" alt="Rootless Non-activating" />
  <img src="https://img.shields.io/badge/%E5%BC%80%E6%BA%90%E5%8D%8F%E8%AE%AE-MIT-10b981?style=flat-square" alt="License MIT" />
</p>

<p>
  <a href="#why">痛点与设计</a> ·
  <a href="#features">功能亮点</a> ·
  <a href="#gestures">手势速查</a> ·
  <a href="#install">编译与安装</a> ·
  <a href="#config">配置与扩展</a> ·
  <a href="#faq">常见问题</a>
</p>

<br/>

<img src="docs/images/hero-overview.png" alt="GestureGear 桌面总览：桌面悬浮球、长按环形轮盘与悬浮虚拟触控板" width="100%" />

</div>

---

<a id="why"></a>

## 👋 为什么需要 GestureGear？

无论是在接入便携触控副屏 / iPad Sidecar 的 **macOS** 上，还是在运行 Ubuntu / Arch + **Hyprland（Wayland）** 的无键鼠触屏平板上，传统桌面一旦离开物理鼠标和键盘，日常操作往往立刻寸步难行：

- **macOS 原生完全没有触屏交互适配**：在 Finder 里选中文件后，单按 `Delete` 根本删不掉（必须按 `⌘+Delete`）、预览要按 `Space`、重命名要按 `Enter`、不按住 `⌘` 没法多选文件、移动文件更是反直觉的 `⌘C` ➔ `⌥⌘V`；对窗口做左右分屏或最大化还原也没有顺手的单指入口。
- **绝大多数桌面软件没有触屏选词适配**：Wayland 底层的 `libinput` 不会把触屏长按转换为右键，也不会把单指滑动转换为鼠标框选。在终端（`foot`、`ghostty`、`alacritty`、`kitty`）、代码编辑器、Electron 或 XWayland 软件里，手指划过要么变成滚屏、要么只算单次点击——**根本选不中跨行文字**。
- **选完也没法零抢焦点复制粘贴**：没有物理键盘的 `⌘C / ⌘V` 或 `Ctrl+C / Ctrl+V`（Linux 终端里还是 `Ctrl+Shift+C / V`），普通浮窗工具一旦点击还会**抢走当前窗口的输入焦点**，导致刚刚选中的高亮文字或文件焦点瞬间消失。

**GestureGear** 用手机上最顺手的**「桌面悬浮球」**形态，一次性补齐了 Linux Wayland 平板与 macOS 触控副屏 / 单手 Vibe Coding 的交互闭环：

1. **全程零焦点抢占**：Linux 挂载于 `zwlr_layer_shell_v1` 的 `Overlay` 置顶层并设定 `KeyboardInteractivity::None`；macOS 基于 `NSWindowStyleMaskNonactivatingPanel` 置顶浮层（跨全屏空间与台前调度常驻、不抢 Key Window）——无论点按轮盘、搓动虚拟触控板还是敲击软键盘，底层终端与浏览器的焦点和文本选区都纹丝不动。
2. **原生虚拟键鼠与跨平台快捷键智能适配**：Linux 通过 `zwlr_virtual_pointer_v1` / `zwp_virtual_keyboard_v1` 注入事件；macOS 通过 CoreGraphics `CGEvent` 注入全键位事件（含物理同款 `FlagsChanged` 左右修饰键/Fn 语音长按事件），并自动将复制/粘贴/撤销/全选等动作切换为 macOS 标准 `⌘ Command` 快捷键。
3. **极低资源占用**：2x / 3x Retina HiDPI 矢量直绘（`tiny-skia` + `ab_glyph`），平时仅渲染 `68×68` 逻辑像素微表面，静置时事件循环完全休眠（`0.0%` CPU 占用）。

---

<a id="features"></a>

## ✨ 功能亮点

### 0. [macOS] 智能情境感应浮球 & 自适应感应环状轮盘（Smart Context Ring）

macOS 原生没有针对触屏交互做适配：在 Finder 里单按 `Delete` 删不掉文件（必须按 `⌘+Delete`）、重命名要按 `Enter`、预览要按 `Space`、不按住 `⌘` 根本没法多选文件、移动文件更是反直觉的 `⌘C` ➔ `⌥⌘V`。

GestureGear 在 **100% 保留原有悬浮球与多面板功能** 的基础上，将悬浮球升级为 **「懂你当前选中了什么的智能感应环状中枢」**（零新增权限弹窗，内置辅助功能权限状态自检与实时恢复，静置 `0.0%` CPU）：

- **自适应环状轮盘直接呈现（`360°` / 贴边 `180°` / 角落 `90°`）**：
  - 无需再点二级更多菜单——选中文件/文本/窗口后直接围绕浮球（或点击处）展开自适应环状扇区，贴近屏幕边缘或角落时自动折叠为向内 `180°` 半环或 `90°` 象限扇形，并与长按全局快捷轮盘严格互斥，**彻底杜绝界面重叠与边缘裁切**；
  - 点按感应环中心圆盘即可一键折叠回紧凑浮球；按住中心圆盘拖动可 120Hz 同步拖移浮球与感应环，长按 `320ms` 仍可无缝切入全局快捷轮盘。
- **十大细分场景实时自动感应 & 可视化动作自由定制**：
  1. **📁 Finder 七大细分场景（覆盖图标 / 列表 / 分栏 / 画廊四视图与桌面图标，自动过滤左侧边栏干扰）**：
     - **📄 单个文件**（默认：`👁 预览` · `打开` · `☐ 多选` · `✎ 改名` · `🗑 删除` · `📋 拷贝`，可选配拷贝路径、压缩 ZIP、终端打开、显示简介 `⌘I`、创建副本、显示隐藏文件或任意自定义命令）；
     - **📁 文件夹**（默认：`进入` · `☐ 多选` · `终端` · `✎ 改名` · `🗑 删除` · `📦 压缩`）；
     - **📦 压缩包 (`.zip/.tar.gz/.7z`) & ⏏ 外接磁盘卷**：压缩包直出 `📦 解压`；U 盘与挂载卷直出 `⏏ 推出(⌘E)`；
     - **☑ 多选批量态 (`已选 N`)**：直出 `🗑 删(N)` · `📁 新文件夹归档(⌃⌘N)` · `📦 压缩` · `📋 拷贝` · `👁 预览`；
     - **目录空白处 & 🗑 废纸篓**：直出 `+ 新建目录(⇧⌘N)` · `上级 ⌘↑` · `终端` · `全选`；当剪贴板中已拷贝文件时自动浮出 **`📋 粘贴`** 与 **`✂ 移至此(⌥⌘V)`**；废纸篓内自动切换为 **`↩ 放回原处`** 与 **`🧹 清空篓`**。
  2. **⌨ 输入框聚焦态（含 Finder 内联重命名框、浏览器搜索栏、编辑器）**：直出 `📋 粘贴` · `🎤 按住语音` · `⌨ 软键盘（按需点开）` · `全选` · `清空`（Finder 改名时直出 `✓ 完成` / `✕ 取消`）。
  3. **🔤 全局选中文本态 & 网页/文档手机式水滴选词手柄**：
     - 在浏览器、PDF 或文档中划选文字后自动展开 `📋 复制` · `🔍 搜索（URL 自动变 ↗ 打开链接）` · `✦ 发给 Agent` · `全选`；
     - **触屏单次防滚屏划词 + 双 `💧` 水滴手柄**：在 Safari / Chrome / Arc / Edge / 预览 PDF 等应用中单击浮球选择 **`🖍 划词`**，圆环立即收起、浮球亮起绿圈 `🖍` 提示就绪——随后在网页上单指点按即选词、划过即框选段落，并在选区首尾浮出手机同款双 **`💧` 水滴拖动手柄**，按住水滴即可跨行实时伸缩选区。
  4. **🪟 窗口分屏控制 & 原生调度中心多窗口切换**：
     - 通过 `AXUIElementCopyElementAtPosition` 命中测试，即使 Finder 底下仍有高亮选中的文件，只要点击**窗口标题栏 / 工具栏空白处**，立即切换为纯粹的紫金色 **`窗口`** 控制环：`◧ 左分屏` · `◨ 右分屏` · `⛶ 最大化 / ❐ 一键还原` · `⊡ 居中` · `🗂 调度中心` · `✕ 关窗`（还可在设置中心添加上/下半屏、绿灯全屏、最小化、跨显示器移动、`❐ 应用多窗 App Exposé`）；再点回文件或内容区即自动切回对应内容环。
  5. **✦ 三种情境感知触发模式自由切换 + 扁平化五分组偏好设置中心**：
     - 支持在偏好设置中实时切换三种情境感知触发方式：
       - **静默微标球 (`"calm"`，默认推荐)** 感知到文件、文本或输入框时，浮球仅更新图标与柔光。单击浮球展开对应情境圆环。macOS 上长按浮球或圆环中心始终打开全局快捷轮盘，可滑选「布局」「设置」等已配置的动作。Wayland 保留从微标球长按滑选情境动作的行为。删除后 4 秒的撤销提示与权限异常提示仍会即时显示。
       - **轻量横向胶囊条 (`"pill"`)**：仿 PopClip 在选区或点击上方自动浮现紧凑横向毛玻璃胶囊短条（自动避让选中文字与双水滴手柄）；
       - **自动弹圆环 (`"auto"`)**：感知到情境时自动展开一体式毛玻璃情境圆环。
     - 点击任意面板 `⚙`（或系统菜单栏 `偏好设置… ⌘,`）打开 **扁平化五分组偏好设置中心**（`🎨 外观与浮球` · `◎ 圆环与情境` · `⌨ 输入与 Agent` · `🖱 触控与小白条` · `↑ 更新与关于`）：支持可视化编辑全局快捷圆环与十大细分场景（Finder 七大场景折叠为横向二级胶囊条）、按 App 新增专属场景、新建任意自定义快捷键 (`key:`) / 脚本命令 (`exec:`) / 文本动作 (`submit:`)。
- **专为触屏打磨的微交互保护**：
  - **`[☑ 多选]` 免按 `⌘` 触屏连选**：点亮后在 Finder 内单指点选文件即可连续加选/取消，执行批量动作或切出 Finder 时自动安全释放 `⌘`，绝不卡键；
  - **删除后 4 秒原位变 `[↶ 撤销删除]`**：点删除后立即切换为琥珀色防手滑撤销护盾环，4 秒内一键 `⌘Z` 找回；
  - **辅助功能权限异常自检**：当系统 TCC 权限未授权或签名变更失效时，浮球自动显示琥珀色 **`! 需授权`** 环，一键直达系统设置并在开启后自动无感恢复；
  - **双位置模式（统一设置一键切换）**：默认 **「贴浮球」**（围绕悬浮球向屏幕内侧展开并跟随拖动），可选 **「随点击」**（在手指点击处就近展开）。

---

### 1. [macOS] 手机风格底部小白条全局手势（Bottom Home Bar）

把 iOS / Android 最直觉的底部小白条多任务手势带入 macOS 桌面（支持多显示器独立小白条、零焦点抢占、不与系统通知中心侧滑冲突、静置 `0.0%` CPU）：

- **底部居中 iOS 小白条（完美兼容「窗口最大化 + 自动隐藏 Dock」）**：
  - **上拉进出多任务（`≥ 26pt`）**：按住屏幕底边小白条向上一拉，即刻呼出或退出 macOS **调度中心（Mission Control）**（可在设置中心切换为 `App Exposé` 或 `显示桌面`）；采用离底 `4pt` 的非激活直接拖拽层设计，在窗口铺满全屏且 Dock 自动隐藏时**既不会误触窗口底边 `↕` 缩放手柄，也不会提前惊动自动隐藏的 Dock**，而未按键移至最底 `1px` 或两侧区域仍可正常唤出 Dock；
  - **上拉悬停（`≥ 48pt` 停顿 `~235ms`）**：上拉后略作停顿，小白条上方实时浮现胶囊状态提示并直接触发 **当前应用多窗口（App Exposé）**（支持切换为 **原地呼出快捷圆环**、**开关上次面板** 或 **显示桌面**）；
  - **底部左右横滑（`≥ 38pt`）**：沿小白条横向一划即可快速切换左右相邻 **macOS 桌面空间（Spaces，`Ctrl+← / →`）** 或 **`⌘+Tab` 切回上个应用**；
  - **原地短按无损穿透**：在小白条上普通轻点（`< 300ms`、位移 `< 8pt`）会自动穿透回放到底层按钮或 Dock，绝不死挡底部界面；
  - **多显示器范围 & 全屏防误触保护**：自动识别上下拼接多屏内缝并支持选择「全部屏幕 / 仅外接副屏 / 仅主屏幕」；支持开启「仅触屏与手写笔触发」以及「全屏应用二次上拉确认」（首次上拉仅唤醒高亮小白条，`2.2s` 内二次上拉才触发动作）。

---

### 2. 手机风格桌面悬浮球 & 四大面板同屏平铺布局记忆

- **120Hz 零抖动自由拖放与近边自动吸附**：基于 Hyprland 触控原点精准追踪触点，手指按住即可丝滑拖动并停放在屏幕中间任意顺手位置（在屏幕内侧可完整展开 `360°` 环形轮盘）；仅当拖到靠近屏幕边缘（默认 `42px` 内）松手时自动贴边吸附，坐标持久化保存至 `~/.local/state/gesturegear/state.toml`。
- **三合一输入工作台 + 独立极简触控板同屏记忆**：**AI Agent 操控台**、**T9 九宫格输入法** 与 **87 键全键盘** 收敛为共享统一顶栏分段胶囊（`[ ✦ Agent | 九宫格 | 全键盘 ]`）的三合一输入台，点击即可原地无缝切换形态，并可通过右侧 `[ 🖱 ]` 开关与独立极简虚拟触控板并排同屏；所有面板去除冗余顶栏缩放按钮，统一采用**右下角圆弧无级拖拽缩放 + 双击圆弧复位 100%**，每套布局在 `state.toml` 中独立记忆坐标与缩放比例。
- **现代毛玻璃视觉主题 & 系统外观实时跟随**：内置 `跟随系统 (Auto)`（实时监听 macOS 浅色/暗色外观切换及 Linux Waybar 配色）、`曜石 (Obsidian)`、`晨雾 (Daylight)`、`钛灰 (Titanium)`、`暖珀 (Ember)` 五套现代微渐变毛玻璃主题（带 1px 顶边镜面高光与无粗框微立体键帽，并无损兼容 `config.toml` 自定义 Hex 配色）。
- **仿 iOS 小白点单双击分工（支持设置中心自由切换）**：默认单击悬浮球按当前前台窗口展开**大扇区智能快捷圆环**（如 `🖍 划词` · `🗂 调度中心` · `🪟 窗口分屏` · `⌨ 展开/收起面板`，点完或点外部立刻收回单球），**快速双击（`≤ 320ms`）** 秒开/秒关整套上次面板布局；也可在设置中心切回「单击直接开关面板」或「循环切换布局」，面板顶栏按钮（`[九宫]` / `[87键]` / `[Agent]` / `[触控板]`）同样支持随时叠加同屏面板。
- **顶部状态栏 / 系统托盘一键隐藏与恢复悬浮球**：macOS 菜单栏（`NSStatusItem`）与 Linux 顶栏托盘（Waybar / Hyprpanel / Swaybar / KDE 原生 D-Bus `StatusNotifierItem`）及设置中心均内置 **`隐藏悬浮球`** 开关，全屏演示或观影时可一键彻底隐去悬浮球及所有浮层，随时从系统顶栏图标点回显示（Linux 下左键点击顶栏图标可直接展开/收起工作台，右键菜单可切换隐藏悬浮球、开机自动启动、偏好设置、检查更新、重置位置与退出）。

---

### 3. 长按滑选环形轮盘 & 屏幕边缘自适应扇形

按住悬浮球 `320ms` 立即围绕手指展开环形快捷轮盘，把最常用的桌面高频动作浓缩在一指滑动之间：

<p align="center">
  <img src="docs/images/radial-menu.png" alt="360° 全向环形轮盘与屏幕边缘 180° / 角落 90° 自适应内向扇形" width="100%" />
</p>

- **「长按滑选」与「松手点选」双模式无缝兼容**：
  - **一气呵成**：长按弹出轮盘后**手指无需抬起**，直接滑入目标扇区松手即可触发动作；
  - **从容点选**：若长按后在中心圆盘内原地松手，轮盘会自动转为粘滞展开态，可慢慢点选任意扇区（点中心或外部空白处关闭）。
- **二级「布局」快速选择器**：长按轮盘的 **`布局`** 扇区，会展开二级轮盘直接点选单面板或多面板同屏平铺预设（**`触控板` / `九宫格` / `87键` / `Agent` / `Agent+九宫` / `Agent+87` / `触控+九宫` / `触控+Agent` / `触控+87` / `全展开`**，当前激活布局带 `✓` 高亮标识）；二级菜单内容可通过 `[[radial.layout_items]]` 自由定制（也支持 `layout:my_duo=agent+nine_grid` 自定义独立记忆的命名布局），或直接在主轮盘 `[[radial.items]]` 中写 `action = "layout:agent+nine_grid"` 一键直达双面板同屏。
- **边缘 `180°` / 角落 `90°` 智能自适应**：当悬浮球贴近屏幕四边或四个角落停放时，轮盘会自动切换为向屏幕内侧展开的 `180°` 半圆或 `90°` 象限扇形（窄角度下自动错位排布文字），**零画面裁切，手指无需往屏幕边框外硬滑**。
- **终端窗口智能感知复制/粘贴**：触发 `复制` / `粘贴` 时，自动通过 Hyprland UNIX Socket 极速识别当前焦点窗口类型——在 `foot`、`ghostty`、`alacritty`、`kitty`、`wezterm` 等终端中自动发送 **`Ctrl+Shift+C / V`**（绝不误发 `^C` 中断进程），在浏览器与常规软件中自动发送 **`Ctrl+C / V`**。

---

### 4. 悬浮虚拟触控板（鼠标形态）

单击悬浮球切入**鼠标形态**，屏幕旁即刻展开一块顺手的不抢焦点虚拟触控板，彻底解决传统桌面软件的微操、悬停（Hover）与跨行框选难题：

<p align="center">
  <img src="docs/images/virtual-trackpad.png" alt="悬浮虚拟触控板分区手势解剖与跨行文本框选复制工作流" width="100%" />
</p>

- **悬浮快捷栏** 位于标题栏上方，随触控板一起移动和缩放。默认提供 `Esc`、`复制`、`粘贴`、`截图` 和 `回车`。在原按键上松手即可执行，滑出按键取消。点触控板的 **⚙ → 快捷栏**，或从 **偏好设置 → 触控与小白条 → 快捷栏** 进入编辑器，可增删、排序、修改名称、动作和配色。超过六个按键时，点最右侧的页码循环翻页。关闭快捷栏会保留按键配置。
- **macOS 选区截图** 点「截图」后，按键保持高亮，触控区显示框选提示。按住左键拖动框选，松开后选区会复制到剪贴板，可直接点「粘贴」或按 `⌘V`。按 `Esc` 取消截图。
- **三种无痛跨行文本框选方式**：
  1. **一键拖选锁定**。点底部「拖选锁定」按住鼠标左键，抬手后可分多笔继续框选。点「拖选中…」「左键」或轻点主触控区即可松开。拖选触摸被系统取消或连续 6 秒没有拖选操作时会自动松开。也可点快捷栏的 `Esc`，macOS 上还可按实体键盘的 `Esc`。
  2. **双指实体按键配合**：一指按住底部 `[左键]` 不放，另一指在主触控区滑动框选；
  3. **单指双击拖动**：单指轻点后 `280ms` 内再次按下并滑动即可触发左键拖拽。
- **单手独立滚轮条 + 双指多点手势**：右侧设有专属**单指滚轮条**（单手握持平板时大拇指上下搓动即可滚屏）；主触控区同时支持**单指速度加速移标**、**单指轻触左键**、**双指平滑滚动**以及**双指轻触右键**。
- **Hyprland 光标防闪烁自动联动**：Hyprland 默认开启 `cursor:hide_on_touch`（手指一碰屏幕就隐藏鼠标箭头）。GestureGear 切入鼠标形态时会自动通过 Hyprland IPC（原生支持 **Hyprland 0.57+ Lua `eval hl.config`** 及旧版 `keyword`）临时保持光标常亮不闪烁，收起触控板或退出程序时自动恢复原设置。

---

### 5. 内置中英 T9 九宫格输入法（九宫格形态 · 零系统输入法冲突）

专为触控副屏、平板单手握持与免物理键盘中文输入打造的原生悬浮 **T9 九宫格输入法**，无需依赖或切换操作系统输入法即可在终端、代码编辑器与浏览器中单指高速输入中英文：

- **内置离线词库 + 整句 Viterbi 拼音解码 + 个人词频自学习**：
  - 单二进制内嵌 MIT 预编译压缩词库（覆盖 **416 个标准汉语拼音音节、10.6 万中文词条、3.6 万二元语法搭配与 2.8 万高频英文词**，`OnceLock` 按需秒级解压）；
  - 基于音节有向无环图（DAG）与归一化 Viterbi 整句预测，支持**连续敲击数字整句组词**、**简拼首字母混输**、**手动 `'` 分词符**、**左侧栏拼音音节精准锁定**、**`▾` 展开多行全屏候选面板**以及**分段选词过程中的 `⌫` 退格无损回滚**；
  - 选词后自动更新 `~/.local/state/gesturegear/t9_user.tsv` 个人词频与自造词记忆，越用越顺手。
- **四大输入子模式 + 手机级微手势交互**：
  - **`中文` / `英文`（支持 T9 单词预测与 `Multitap` 多击选字母一键切换 + `Shift` 大小写粘滞/锁定） / `123` 数字计算盘 / `符` 分类符号库** 四态无缝切换；
  - **上划直出数字（Flick Up）**：在中文或英文九宫格任意 `1~9` 键向上轻划直接上屏对应数字，免切 `123` 面板；
  - **长按 `195ms` 悬浮气泡滑选**：按住按键弹出字母与标点气泡，手指左右横滑即可精准选定单个字母、数字或标点；
  - **空格键滑动移光标**：按住底部 `空格` 键左右拖动即化身触控光标轨，实时精确微调目标输入框内的文本光标位置。
- **零按键泄漏 · 零系统输入法冲突直注管线**：
  - 组字全程在面板内部完成，**绝不向系统发送 `A~Z` 物理字母键码**，彻底杜绝唤醒或误触系统自带中文输入法候选框；
  - **macOS**：统一采用单次快照防竞态 + `NSPasteboard` `TransientType` / `AutoGeneratedType` 隐身标记 + 硬件级 `⌘V` 直注并在静置后无感还原原剪贴板，100% 免疫任何中英文输入法拦截并通用于原生 Cocoa、Chromium/Electron、WebView 与终端；
  - **Linux（Wayland）**：非 ASCII 汉字与 Fcitx5 中文激活态下优先走单次快照防竞态剪贴板粘贴并无感还原（无 `wl-copy` 环境或纯英文态自动走动态高端键码 `memfd` XKB `Uxxxx` Unicode Keysym 零剪贴板直注）。

---

### 6. 可缩放完整 87 键虚拟键盘 & 常用快捷键栏（键盘形态）

切换到**全键盘**即可展开 87 键悬浮软键盘。键盘保留独立的六键编辑区和倒 T 形方向键，输入时焦点留在原应用。

- **macOS** 的底行从左到右为 `fn`、`⌃ Ctrl`、`⌥ Opt`、`⌘ Cmd`、空格、`⌘ Cmd`、`⌥ Opt`、`⌃ Ctrl`。右上角是 `F13` 至 `F15`，主键区的 `Delete ⌫` 向后删除，编辑区的 `⌦ Del` 向前删除。
- **Mac 顶行** 默认显示系统功能图标。`F1–F2` 调低和调高亮度，`F3–F6` 依次打开调度中心、聚焦、听写和勿扰模式，`F7–F9` 控制上一首、播放或暂停、下一首，`F10–F12` 控制静音、调低和调高音量。长按亮度或音量调节键可连续调整。
- **按住 `fn`** 可切换到标准 `F1–F12`，松开恢复，键帽随之切换。若在 macOS「键盘」设置中开启「将 F1、F2 等键用作标准功能键」，顶行默认发送标准功能键，按住 `fn` 才使用系统功能。`F13–F15` 始终保留。
- **Linux** 采用标准 ANSI TKL 布局，底行保留 `Ctrl / Super / Alt / 空格 / Alt / Super / Menu / Ctrl`，右上角是 `PrtSc / ScrLk / Pause`。
- **顶部快捷键栏** 提供复制、粘贴、剪切、全选、撤销、重做、保存、查找、新页和关页。macOS 使用 `⌘` 组合键，Linux 会在终端中为复制、粘贴、新页和关页自动加上 `Shift`。可在 `config.toml` 中自定义。
- **左右修饰键** 分别高亮并发送各自的键码。轻点一次只对下一个按键生效，快速双击同一侧可锁定，再点该侧解除。也可以用一根手指按住修饰键，另一根手指按字母或操作触控板。
- **长按连发** 适用于字母、数字、退格、空格、向前删除和方向键。
- **拖动右下角圆弧** 可在 `55% ~ 190%` 之间调整键盘大小，双击圆弧恢复默认比例。位置和比例按布局保存在 `state.toml` 中。

---

### 7. 无传统按键 · 全区域可自定义 AI Agent 键盘（Agent 形态）

针对 AI Coding Agent / Vibe Coding 工作流，彻底摒弃传统 A–Z 字母键位，把高频动作浓缩为**「审批控制 + 中文意图胶囊直发 + `/` 斜杠指令台（含每套预设内置 `/new` 开启新会话）+ 单指 Diff 拨轮」**：

- **全区域数据驱动自定义**：顶栏多预设标签（内置 **`AGY`**、**`Pi / Claude`**、**`IDE`** 三套预设，可任意增删改）、左侧主控区（`left_zone`）、主工作区任意数量的自定义分区（`zones`：自定义区块标题、列数 `cols`、卡片跨列 `span`、行高权重 `row_weight` 与语义配色 `success / danger / warning / primary / accent / normal`）、右侧滚轮条（`scroll_strip`：可开关、可切换 `wheel` 平滑滚屏 / `up_down` 方向键拨轮 / `page` 翻页模式）均可在 `config.toml` 中自由拼装；任一区域留空时其余区域自动扩展铺满。
- **整行 / 整个输入区一键清空**：所有默认预设左侧操作区均内置醒目的 **`清空输入`** 卡片（`action = "clear_input"`），通过 `Ctrl+U` + `Ctrl+K` 一次清空当前整行文字或 Agent 整个输入区；也可在配置界面的动作预设中给任意卡片一键绑定 `清空`。
- **零抢焦点中英文直注引擎（`submit:` / `draft:`）**：
  - 纯 ASCII 短指令（如 `/plan`、`@`）直接走 Wayland 虚拟键盘极速键入，原生触发终端 TUI 的 `/` 与 `@` 交互补全（含空格的多词短语如 `commit and push` 自动走剪贴板粘贴，确保词间空格完整保留）；
  - 中文与长句短语（如 `submit:先给我一个方案，暂时不要修改代码`）自动暂存当前剪贴板 → 写入并智能粘贴至终端或编辑器 → 自动回车提交 → 后台无感恢复原剪贴板。
- **🎤 语音输入快捷键自定义录制 + 「按住 / 按一下」双模式**：Agent 键盘在确认卡片正下方内置醒目的 **`🎤 说话`** 大按钮，同时保留顶栏与输入框感应环语音入口。既支持 **`按住说` (`voice_mode = "hold"`)** 按住开始录音、松开立即停止，也支持 **`按一下` (`voice_mode = "tap"`)** 点击亮起录音高亮态、再点停止；映射按键支持 `右Opt` / `右Cmd` / `Fn` / `双击Fn` (`FN*2`) 预设以及**物理键盘直接录制按键**（默认 **`RIGHTALT`**，兼容 macOS 语音工具与 Linux fcitx5 vinput）。
- **⚙ 可视化配置界面（无需手写 TOML）**：点击 Agent 顶栏 **`配置`** 直接进入全触控配置面板：可视化切换语音绑定键、增删改预设/分区/卡片、点选编辑分区标题 / 卡片标签 / 副文案 / 动作 / 语义样式，调整跨列、行高权重与长按连发；卡片列表支持 **`删卡片`**、整行删除 **`删整行`**、上移/下移，分区行支持 **`+分区`** 与 **`删整区`**（删除整个输入区，包括清空左区），误删后可按底部 **`撤销`** 一次恢复；点击底部 **`恢复预设`** 可将当前选中的预设（`AGY` / `Pi / Claude` / `IDE`）一键还原为内置默认（同样支持 `撤销`）；点击文本字段会自动弹出内置 87 键键盘输入并实时保存回 `config.toml`。
- **无级缩放与同屏并排开关**：同样支持右下角 `◢` 拖拽缩放、顶栏 `[-][100%][+]` 缩放，以及点击顶栏 `[87键]` / `[触控]` 在当前界面旁一键叠加展开或收起对应面板（高亮显示已同屏展开的面板）。

### 8. 统一可扩展设置中心（所有模式顶栏 `⚙` 与系统菜单栏直达）

每个面板顶栏的 **`⚙`** 图标、长按轮盘的 **`设置`** 扇区以及系统顶栏托盘图标（macOS 菜单栏 / Linux Waybar 等 SNI 顶栏）均直达统一的 **「GestureGear 设置中心」**（采用 **`左侧可滚动导航栏 + 右侧主配置区`** 可扩展架构，左栏、已启用扇区栏与动作库栏全部支持滚轮 / 触控板双指滚动及 `▲ / ▼` 翻页）：

- **⚙ 通用与面板设置页**：
  - 在「外观与浮球」中向右拖动 **全局透明度** 滑杆，就能看清浮层下方的内容。透明度可在 0% 到 80% 之间调整，悬浮球、圆环、键盘、触控板、Agent 和设置中心会一起变淡。松手自动保存，点「恢复默认」回到 0%。按键和手势仍可正常使用。
  - **同屏平铺面板 & 一键重排**：直接点按 **`触控板`**、**`九宫格`**、**`87键`**、**`Agent`** 任意组合同屏展开或关闭，点击 **`重排`** 将当前组合复位为零重叠默认平铺；
  - **启动恢复布局 & 单击悬浮球行为**：开关重启自动恢复上次布局；在 **`快捷圆环`**（默认，双击开关面板）、**`开关面板`** 与 **`循环布局`** 间一键切换；
  - **语音输入触发 & 按键录制**：一键切换 **`按住说`** / **`按一下`** 模式，循环预设键位或点击 **`录制按键`** 直接捕获物理按键 / 组合键；
  - **智能情境感应总控与缩放**：一键开关智能情境感应、切换 **「贴浮球」** / **「随点击」** 展开位置，并通过 **`[ − ]` `100%` `[ + ]`** 在 `75% ~ 150%` 间实时缩放感应环尺寸；
  - **隐藏悬浮球、Agent 卡片配置跳转、重置所有位置与安全退出**：一键隐藏/显示悬浮球、打开 Agent 分区/卡片编辑器、复位所有浮窗默认坐标或退出程序。
- **⇄ 手机边缘手势设置页（macOS 状态栏菜单亦支持「手机边缘手势设置…」一键直达）**：
  - 可视化实时开关**底部边缘手势总控**及**常驻 iOS 小白条显示 / 仅滑动时显示**；
  - 一键切换**底部快滑上拉动作**（调度中心 / App Exposé / 显示桌面）、**底部上拉悬停动作**（App Exposé / 快捷圆环 / 开关上次面板 / 显示桌面）与**底部左右横滑动作**（切换左右桌面 Space / `⌘+Tab` 切应用 / 关闭）；
  - 按需设定**生效显示器范围**（全部屏幕 / 仅外接触控副屏 / 仅主屏幕），以及开启**仅触屏与手写笔触发**和**全屏应用二次上拉防误触**。
- **↑ 版本与自动更新页（内置安全校验与无缝覆盖重启）**：
  - **静默自动检查与状态栏实时提醒**：默认启动 8 秒后及后台每 6 小时自动检查 GitHub Releases 最新稳定版（可随时开关 `auto_check_updates`）；发现新版本时，设置中心左侧导航自动高亮提示 **`↑ 版本更新 (新 vX.Y.Z)`**，macOS 与 Linux 顶部状态栏托盘菜单同步切换为 **`发现新版本 vX.Y.Z…`**；
  - **流式进度、SHA-256 校验与一键无缝重启**：内置 Release Notes 滚动预览、实时下载进度条与随时取消下载；下载完成后严格核对 `checksums.txt` 的 **SHA-256** 摘要：
    - **macOS**：静默挂载 `.dmg`、解包暂存、清除隔离属性并执行 `codesign --verify --deep --strict` 代码签名完整性校验，通过后原子备份替换原 `GestureGear.app`（失败自动回滚）并无缝重启（全程保持 Apple Developer ID 签名与辅助功能 TCC 授权延续）；
    - **Linux**：从 `.tar.gz` 安全解包并校验 `\x7fELF` 魔数后原子替换可执行文件并自动重启（若安装目录只读则智能引导前往发布页或包管理器升级）。
- **📄 内置 10 大感应场景 + ✦ 按 App 无限扩展专属场景**：
  - **按应用一键新增场景**：由于 GestureGear 全程零抢焦点，在任意应用（如 Safari、Chrome、预览、Cursor）下打开设置中心，左下角按钮会自动识别并显示 **`+ 新增应用 (当前应用名)`**，点一下即自动填好应用名与 `Bundle ID` 匹配规则（也支持随时点击 **`拾取前台`** 或用逗号匹配多个应用）；
  - **已启用轮盘扇区排序与自由编辑**：对任意场景可单独启用/停用、恢复默认、`↑ / ↓` 调整顺时针扇区顺序、`✕` 移除扇区；
  - **可滚动动作库 + 全自定义动作编辑器**：右侧既可从「场景动作 + 跨应用通用动作库」一键 **`+ 添加`**，也可点击 **`+ 新建自定义动作`** 直接通过内置不抢焦点 87 键软键盘（或点右侧 **`粘贴`** 一键粘入中文标签/长命令）编辑任意 `key:` 快捷键、`exec:` 外部脚本、`submit:` 文本指令及 6 种扇区语义配色，所有修改即时写回 `config.toml` 并实时刷新屏幕上的感应环。

---

<a id="gestures"></a>

## 👆 手势操作速查

### 悬浮球与智能情境感应环手势

| 操作手势 | 触发效果 |
| --- | --- |
| **单击悬浮球（短按 `< 320ms`）** | 默认展开当前窗口的**智能快捷圆环**（含 `🖍 划词`、`🗂 调度中心`、`🪟 窗口分屏`、`⌨ 展开/收起面板`、`❐ 切换布局`、`⚙ 设置`），点完动作或点外部空白处立即缩回纯净单球；若处于 `🖍` 绿圈划词就绪态则单击直接取消（也可在设置中心改为单击直接开关面板） |
| **快速双击悬浮球（`≤ 320ms`）** | 直接展开或收起**上次使用的完整面板布局**（单面板或多面板同屏平铺组合） |
| **[macOS] 浏览网页时单击悬浮球 → `刷新 ⌘R`** | 在 Safari、Edge、Chrome 等浏览器中刷新当前页面。开启智能情境后，默认快捷圆环会自动提供此操作。输入框、选中文本和自定义应用场景仍优先显示各自的操作。 |
| **[macOS] 浏览器 / 阅读器点 `🖍 划词` + 拖动 `💧` 水滴手柄** | 圆环收起、浮球变绿圈 `🖍` 后，在网页文字上单指点按即选词、划过即选段；抬手自动出现首尾双 **`💧` 水滴手柄**，按住水滴跨行实时伸缩选区 |
| **[macOS] 选中文件 / 划选文本 / 点输入框 / 切入专属 App** | 无需点浮球，自动展开对应场景的自适应环状轮盘（屏幕内侧 `360°`、贴边 `180°`、角落 `90°`），点按扇区即刻执行动作 |
| **[macOS] 点击任意窗口顶部标题栏 / 工具栏空白处** | 即使底下仍有选中文件，也精准识别为窗口控制意图，自动切换为紫金色「窗口分屏 / 最大化还原 / 居中 / 关窗」环；点回文件或内容区自动切回内容环 |
| **单击感应环中心圆盘（短按 `< 320ms`）** | 一键将当前展开的智能感应环临时折叠回紧凑悬浮球，不遮挡阅读 |
| **按住悬浮球或感应环中心圆盘拖动** | 120Hz 实时同步移动悬浮球与感应环位置（贴近边缘实时平滑变形），松手自动记忆坐标 |
| **长按悬浮球或感应环中心圆盘（`≥ 320ms`）** | 自动收起感应环并无缝展开**全局快捷轮盘**（彻底互斥不重叠）：不松手滑向扇区松开立即触发动作；在中心原地松手则转为粘滞点选态 |

### [macOS] 手机风格底部小白条全局手势

| 边缘区域 / 手势 | 触发效果 |
| --- | --- |
| **底部小白条快滑上拉（`≥ 26pt`）** | 呼出或退出 macOS **调度中心（Mission Control）**（可在设置中心改为 `App Exposé` 或 `显示桌面`；窗口最大化 + 自动隐藏 Dock 下亦可稳定拉出） |
| **底部小白条上拉并停顿（`≥ 48pt` 悬停 `~235ms`）** | 小白条上方浮现胶囊反馈并直接触发 **当前应用多窗口（App Exposé）**（可改为原地呼出快捷圆环、开关上次面板或显示桌面） |
| **沿底部小白条左右横滑（`≥ 38pt`）** | 快速切换左右相邻 **macOS 桌面空间（Spaces，`Ctrl+← / →`）** 或 `⌘+Tab` 切回上个应用 |
| **底部小白条位置原地轻点（`< 300ms`、`< 8pt`）** | 自动无损穿透回放点击至底层窗口或 Dock，不遮挡正常点按 |

### 内置中英 T9 九宫格输入法手势

| 触控区域 / 手势 | 触发效果 |
| --- | --- |
| **九宫格 `2~9` 数字键点击** | 中文态进行整句拼音 T9 联想与简拼预测；英文态进行单词预测（点亮 `En` 多击按钮后按传统连按选字母） |
| **九宫格 `1~9` 任意键向上轻划（Flick Up）** | 无需切换 `123` 模式，直接上屏对应数字 `1~9` |
| **九宫格 `1~9` 任意键长按（`≥ 195ms`）并左右横滑** | 弹出悬浮字母/标点气泡，滑动高亮后松手精准输入单字母、数字或常用标点 |
| **左侧拼音音节栏点选 / 候选栏右侧 `▾`** | 锁定当前音节重算整句候选 / 展开或收起多行全屏候选面板并支持翻页选词 |
| **退格键 `⌫` 点击 / 长按** | 分段选词未完成时优先无损回退上一段已选词组；组字区为空时向目标窗口发送退格键及长按连发 |
| **底部 `空格` 键按住左右拖动** | 化身触控光标轨，实时左右移动目标输入框内的文本光标 |
| **底部 `中/英` · `123` · `符` & 顶栏 `[87键]/[Agent]/[触控]`** | 切换中英文、数字计算盘、分类符号库；或同屏叠加展开其他面板并按布局独立记忆坐标与 `62% ~ 185%` 缩放倍率 |

### 悬浮虚拟触控板手势

| 触控区域 / 手势 | 触发效果 |
| --- | --- |
| **顶部标题抓手栏拖动** | 自由移动虚拟触控板面板位置并自动按当前布局独立记忆；点击右上角 **`×`** 仅关闭触控板（其余同屏面板保持展开） |
| **顶栏语音键 / 键盘键 / ⚙** | 触发语音输入、展开或收起输入台、打开「触控与小白条」设置 |
| **标题栏上方的悬浮快捷栏** | 直接给当前应用发送按键或启动系统截图。触控板和全键盘的快捷栏分别配置 |
| **右键或长按快捷栏** | 按住按键可直接编辑该键，松手不会执行动作。右键或长按栏内空白、翻页键可打开快捷栏动作库。长按时长由 `long_press_ms` 控制，默认 320 毫秒 |
| **右下角斜纹抓手 `◢` 拖动** | `55% ~ 190%` 实时等比无级缩放触控板，缩放比例与位置自动持久化 |
| **主触控区 · 单指滑动 / 单指轻触** | 带速度增益曲线相对移动鼠标指针 / 鼠标左键单击 |
| **主触控区 · 双指滑动 / 双指轻触** | 纵向与横向像素级平滑滚轮 / 鼠标右键单击 |
| **主触控区 · 单指双击不松手滑动** | 临时按住鼠标左键拖拽 / 框选文字，松手自动释放 |
| **右侧独立滚轮条 · 单指上下滑动** | 单手单指平滑滚轮滚动（支持自然滚动方向配置） |
| **底部 `[左键]` / `[拖选锁定]` / `[右键]`** | 左键点按（支持按住配合另一指滑动） / 切换左键长按拖选锁定 / 右键单击 |

### 悬浮 87 键虚拟键盘手势

| 触控区域 / 手势 | 触发效果 |
| --- | --- |
| **顶部标题栏拖动 / `[Agent]` / `[触控板]` / `[×]`** | 自由移动虚拟键盘位置并按当前布局独立记忆；点击 `[Agent]` 或 `[触控板]` 同屏叠加展开/收起对应面板；点击 **`×`** 仅关闭 87 键键盘 |
| **右下角圆弧拖动 / 双击** | `55% ~ 190%` 实时缩放 / 恢复默认比例 |
| **常用快捷键栏按钮点击** | 一键执行复制、粘贴、剪切、全选、撤销、重做、保存、查找、新标签、关标签等动作 |
| **左右修饰键轻点 / 双击 / 按住** | 轻点单次粘滞 / 同侧双击持续锁定 / 双指按住实时组合输入 |
| **macOS `fn` 轻点 / 双击 / 按住** | 轻点仅对下一键生效，双击锁定后再点解除，按住临时切换。单独轻点不会触发系统地球键操作 |
| **macOS `fn` + `Delete ⌫` / `←` / `→` / `↑` / `↓`** | 分别为向前删除、`Home`、`End`、`Page Up`、`Page Down`，不受标准功能键设置影响 |
| **字母、退格、空格、方向键等长按** | 超出初始延迟后自动连续重复输入 |

### 悬浮 AI Agent 键盘手势

| 触控区域 / 手势 | 触发效果 |
| --- | --- |
| **顶栏预设标签 (`[AGY]` / `[Pi/Claude]` / `[IDE]`)** | 一键切换不同 Agent 工具的专属自定义分区与卡片布局（自动记忆当前预设） |
| **确认卡下方 `🎤 按住说话` / 顶栏 `🎤 语音`** | **按住开始语音输入、松开立即停止**（与物理按键行为一致）；触发键默认右 Alt，可在配置界面改为右 Super / 左 Alt / 自定义组合键；任意卡片也可用 `action = "voice"` |
| **顶栏 `配置` 按钮** | 打开全触控可视化配置界面，编辑语音绑定键、预设、分区与卡片，自动保存回 `config.toml` |
| **顶栏 `[87键]` / `[触控]` / `[-][100%][+]` / `[×]`** | 同屏并排展开或收起 87 键键盘 / 触控板（与 Agent 键盘同时使用） / 缩放面板 / 仅关闭 Agent 面板 |
| **语义动作卡片点击 / 长按** | 一键发送审批（`Enter` / `Shift+Tab` / `Esc` / `^C`）、注入中英文意图短语或触发 `/` 斜杠指令 |
| **右侧 `Diff` 独立滚轮条上下搓动** | 单指平滑滚动审阅长篇 Diff（可在配置中切换为 `up_down` 方向键选单拨轮或 `page` 翻页拨轮） |
| **右下角斜纹抓手 `◢` 拖动** | `60% ~ 185%` 实时等比无级缩放面板尺寸 |

---

<a id="install"></a>

## 📥 编译与安装

### 1. 环境要求

- **Linux（Wayland）**：
  - 运行支持 `wlr-layer-shell`、`wlr-virtual-pointer` 与 `virtual-keyboard` 协议的 Wayland 合成器（如 **Hyprland**、Sway 等）
  - 构建依赖：Rust 工具链（`cargo` / `rustc 1.75+`）与 `libwayland-dev`（无需 GTK / Qt 头文件依赖）：
    ```bash
    # Ubuntu / Debian
    sudo apt install build-essential pkg-config libwayland-dev

    # Arch Linux
    sudo pacman -S --needed base-devel pkgconf wayland
    ```
- **macOS**：
  - **macOS 12.0+**（原生支持 Apple Silicon `arm64` 与 Intel `x86_64`，完美适配 Retina HiDPI、全屏 Spaces 与台前调度 Stage Manager）
  - 构建依赖：Xcode Command Line Tools（`xcode-select --install`）与 Rust 工具链（零第三方 GUI 框架依赖）
  - **权限说明**：首次启动会提示授予 **「系统设置 -> 隐私与安全性 -> 辅助功能 (Accessibility)」** 权限，勾选允许 `GestureGear.app`（或运行它的终端）即可启用虚拟鼠标与快捷键注入。
- **字体建议**：自动匹配系统中的中文字体（Linux 优先 `Maple Mono NF CN` / `Noto Sans CJK SC`；macOS 自动匹配 `Maple Mono NF CN` / `Hiragino Sans GB` / `STHeiti` / `Apple Symbols`）。

### 2. 下载安装包或源码编译

- **直接下载预编译包（推荐）**：
  前往 **[GitHub Releases](https://github.com/Sunshow/gesturegear/releases)** 下载最新版本：
  - **macOS（已完成 Apple Developer ID 签名与公证）**：`GestureGear_<version>_darwin_arm64.dmg`（Apple Silicon）或 `GestureGear_<version>_darwin_x64.dmg`（Intel），打开 DMG 将 `GestureGear.app` 拖入 `Applications` 即可；
  - **Linux（Wayland / Hyprland）**：`GestureGear_<version>_linux_x64.tar.gz` 或 `arm64.tar.gz`，解压单二进制 `gesturegear` 至 `~/.local/bin/` 即可。

- **从源码一键编译与安装**：

```bash
git clone https://github.com/Sunshow/gesturegear.git
cd gesturegear

# Linux / macOS 通用：编译并安装 CLI 单二进制至 ~/.local/bin/gesturegear
make install

# macOS 推荐：打包原生无 Dock 图标应用包并安装至 /Applications/GestureGear.app
make install-app
```

其他常用命令：

```bash
make build      # 仅编译 Release 二进制
make app        # [macOS] 构建 target/release/GestureGear.app 应用包
make test       # 运行单元测试（形态状态机、边缘扇形几何、键位映射与触控分区检测）
make run        # 编译并直接在前台启动调试
make run-app    # [macOS] 构建并通过 open 启动 GestureGear.app
```

### 3. 配置开机自启

- **内置一键开启（推荐）**：
  - 打开 **「偏好设置 → 🎨 外观与浮球 → 开机自动启动」** 点击 **`开启`**（亦可直接勾选系统顶栏托盘菜单中的 **「开机自动启动」**）：
    - **macOS**：优先通过原生 `SMAppService` 注册至「系统设置 → 通用 → 登录项与扩展」（并自动兼容 `~/Library/LaunchAgents` 回退）；
    - **Linux**：自动写入 `$XDG_CONFIG_HOME/autostart/gesturegear.desktop`（默认 `~/.config/autostart/gesturegear.desktop`）。
- **Linux · Hyprland 手动自启配置（未启用 XDG Autostart 时可选）**：
  - Hyprland 0.57+（Lua 配置 `~/.config/hypr/autostart.lua`）：
    ```lua
    hl.exec_cmd("/home/sunshow/.local/bin/gesturegear")
    ```
  - 传统配置（`~/.config/hypr/hyprland.conf`）：
    ```ini
    exec-once = ~/.local/bin/gesturegear
    ```

命令行参数：

```text
gesturegear [选项]
  -c, --config <PATH>   指定自定义配置文件路径 (默认: ~/.config/gesturegear/config.toml)
  --reset-pos           重置悬浮球及所有已保存布局（单面板与多面板组合）的屏幕坐标与缩放比例
  -h, --help            查看帮助说明
```

---

<a id="config"></a>

## ⚙️ 配置文件与自定义扩展

首次启动会自动生成 `~/.config/gesturegear/config.toml`。你可以自由调整悬浮球尺寸、长按触发时间、触控板大小与灵敏度，或为环形轮盘挂载自定义快捷键和外部程序（例如一键唤起 [ClipGear](https://github.com/Sunshow/clipgear) 剪贴板历史）：

```toml
ball_diameter = 54          # 悬浮球直径（逻辑像素）
idle_opacity = 0.68         # 静置时的不透明度 (0.15 ~ 1.0)
idle_timeout_ms = 3000      # 进入静置半透明的等待毫秒数
long_press_ms = 320         # 长按展开环形轮盘或打开触控板快捷栏设置的触发毫秒数
drag_threshold_px = 7.0     # 判定拖动悬浮球的位移阈值
edge_snap = true            # 靠近屏幕边缘松手时自动贴边吸附（屏幕中间区域自由停放）
edge_snap_distance_px = 42  # 触发贴边自动吸附的边缘距离阈值（逻辑像素）
modes = ["ball", "mouse", "nine_grid", "keyboard", "agent"] # 启用的形态及顺序
restore_last_mode = true    # 启动时自动恢复上次打开的完整布局（state.toml 记忆 last_layout 与各布局独立坐标/缩放）
auto_check_updates = true   # 启动 8 秒后及每 6 小时静默检查 GitHub Releases 新版本（支持 SHA-256 校验与一键无缝覆盖重启）
ball_tap_mode = "ring"      # 单击悬浮球: "ring" 默认展开智能快捷圆环(双击开关面板), "last" 单击开关上次面板, "cycle" 循环切换面板

[edge_gesture]
enabled = true              # [macOS] 是否启用手机式底部小白条全局手势总开关
bottom_enabled = true       # 底部小白条手势（上拉多任务 / 上拉悬停 / 底部横滑切桌面）
show_home_bar = true        # 是否在屏幕底部常驻显示半透明 iOS 小白条（false 则仅在滑动时浮现反馈）
touch_only = false          # true 仅响应触屏与手写笔事件；false 触屏与鼠标拖拽均可触发（短按自动无损穿透）
fullscreen_double_swipe = false # 全屏应用防误触：true 时全屏下首次上拉仅唤醒小白条，2.2s 内二次上拉才触发
display_scope = "all"       # 生效屏幕范围: "all" 全部屏幕 | "external" 仅外接副屏(单屏回退主屏) | "primary" 仅主屏幕
swipe_up_action = "mission_control"   # 底部快滑上拉: "mission_control" | "app_expose" | "show_desktop"
swipe_up_hold_action = "app_expose"   # 底部上拉悬停(~235ms): "app_expose" | "quick_ring" | "toggle_panels" | "show_desktop"
bottom_horiz_action = "switch_space"  # 底部左右横滑: "switch_space" (切左右 Space) | "switch_app" (⌘+Tab) | "none"

[nine_grid]
scale = 1.0                 # 内置 T9 九宫格输入法初始缩放倍率 (0.62 ~ 1.85)
scale_step = 0.12           # 点击顶栏 [-]/[+] 的单步缩放倍率
repeat_delay_ms = 380       # 长按退格键触发连发的等待毫秒数
repeat_interval_ms = 52     # 退格键连发触发间隔毫秒数
default_sub_mode = "zh"     # 初始子模式: "zh" (中文 T9) | "en" (英文 T9) | "123"

[smart_context]
enabled = true              # [macOS] 是否启用智能情境感应浮球与自适应感应环状轮盘
position_mode = "ball"      # "ball" 默认围绕浮球向屏幕内侧展开 | "cursor" 跟随手指点击处就近展开
finder_enabled = true       # Finder 文件/目录/压缩包/外接卷/废纸篓与触屏多选感应
text_selection_enabled = true # 全局选中文本感应（复制/搜索/发给 Agent）
text_input_enabled = true   # 全局输入框聚焦感应（粘贴/语音/按需点开软键盘/清空）
window_control_enabled = true # 窗口标题栏点击与浮球角标分屏/最大化还原控制
scale = 1.0                 # 智能感应环状轮盘缩放倍率 (0.75 ~ 1.50)

# 可选：内置场景自定义扇区（含任意自定义快捷键 / 外部命令）与按应用匹配的专属场景（推荐直接在设置中心可视化编辑）
# [[smart_context.scene_items.finder_file]]
# label = "用 Cursor 打开"
# action = "exec:open -a Cursor ."
# style = "accent"
#
# [[smart_context.app_scenes]]
# name = "Safari"
# app_match = "com.apple.safari"
# enabled = true
# items = [
#   { label = "← 后退", action = "key:CMD+[" },
#   { label = "刷新 ⌘R", action = "key:CMD+R", style = "primary" },
# ]

[trackpad]
width = 376                 # 虚拟触控板 1.0x 基准宽度（逻辑像素）
height = 276                # 1.0x 基准高度，不含快捷栏和底部缩放区
scale = 1.0                 # 虚拟触控板初始缩放倍率 (0.55 ~ 1.90)
scale_step = 0.10           # 点击顶部 [-]/[+] 的单步缩放倍率
sensitivity = 2.25          # 指针基础灵敏度
acceleration = 0.65         # 快速滑动时的指针加速系数
scroll_speed = 1.0          # 滚轮滚动速度倍率
natural_scroll = true       # 自然滚动方向
scroll_strip_width = 38.0   # 右侧独立单指滚轮条宽度
show_shortcut_bar = true    # 设为 false 可隐藏快捷栏并保留配置
# 自左向右排列。省略 shortcuts 使用默认五键，设为 [] 则隐藏整行
shortcuts = [
  { label = "Esc", action = "key:ESC" },
  { label = "复制", action = "copy" },
  { label = "粘贴", action = "paste" },
  { label = "截图", action = "screenshot" },
  { label = "回车", action = "key:ENTER", style = "primary" },
]

[keyboard]
scale = 1.0                 # 87 键虚拟键盘初始缩放倍率 (0.55 ~ 1.90)
scale_step = 0.10           # 点击顶部 [-]/[+] 的单步缩放倍率
repeat_delay_ms = 380       # 长按触发连发的等待毫秒数
repeat_interval_ms = 55     # 长按连发的触发间隔毫秒数

# 虚拟键盘顶部常用快捷键栏（可自由增删改，留空数组 shortcuts = [] 则隐藏快捷键栏）
[[keyboard.shortcuts]]
label = "复制 ^C"
action = "copy"

[[keyboard.shortcuts]]
label = "粘贴 ^V"
action = "paste"

[[keyboard.shortcuts]]
label = "剪切 ^X"
action = "cut"

[[keyboard.shortcuts]]
label = "全选 ^A"
action = "select_all"

[[keyboard.shortcuts]]
label = "撤销 ^Z"
action = "undo"

[[keyboard.shortcuts]]
label = "重做 ^Y"
action = "redo"

[[keyboard.shortcuts]]
label = "保存 ^S"
action = "save"

[[keyboard.shortcuts]]
label = "查找 ^F"
action = "find"

[[keyboard.shortcuts]]
label = "新页 ^T"
action = "new_tab"

[[keyboard.shortcuts]]
label = "关页 ^W"
action = "close_tab"

[agent]
width = 564                 # Agent 键盘 1.0x 基准宽度
height = 344                # Agent 键盘 1.0x 基准高度
scale = 1.0                 # 初始缩放倍率 (0.60 ~ 1.85)
left_zone_ratio = 0.30      # 左侧控制区宽度占比（left_zone.items 为空时自动隐藏左区）
voice_key = "RIGHTALT"      # 语音输入快捷键（默认右 Alt/Opt；支持 RIGHTSUPER / FN / FN*2 或在设置中心直接录制物理组合键）
voice_mode = "hold"         # "hold" 按住开始说话松开结束 | "tap" 按一下开始说话再按一下结束

[agent.scroll_strip]
enabled = true              # 是否显示右侧滚轮条（false 则隐藏并将宽度让给卡片区）
width = 40.0
label = "Diff"
mode = "wheel"              # "wheel" 平滑滚轮 | "up_down" 上下方向键拨轮 | "page" 翻页拨轮

# 可自由定义 1..N 套预设页，每套预设的 left_zone 与多个 zones 均可任意定制列数、跨列与样式
[[agent.profiles]]
name = "AGY"

[agent.profiles.left_zone]
title = "审批控制"
cols = 2
items = [
  { label = "✓ 确认 / 发送", sub = "Enter", action = "key:ENTER", style = "success", span = 2, row_weight = 1.65 },
  { label = "⚡ 模式切换", sub = "Shift+Tab", action = "key:SHIFT+TAB", style = "accent", span = 2 },
  { label = "✕ 取消", sub = "Esc", action = "key:ESC" },
  { label = "⏹ 中断", sub = "Ctrl+C", action = "key:CTRL+C", style = "danger" },
]

[[agent.profiles.zones]]
title = "意图直发"
cols = 2
items = [
  { label = "继续推进 ↵", action = "submit:继续", style = "primary" },
  { label = "先给方案", action = "submit:先给我一个方案，暂时不要修改代码", style = "accent" },
  { label = "跑测试修错 ↵", action = "submit:运行测试并修复所有报错" },
  { label = "Commit & Push ↵", action = "submit:commit and push" },
]

[theme]
auto_waybar_theme = true    # 自动读取 ~/.config/waybar/style.css 主题配色
bg_hex = "#0b192c"          # 未启用自动主题时的背景色
fg_hex = "#f6dcac"          # 文字与图标前景色
accent_hex = "#faa968"      # 高亮与激活态强调色
panel_alpha = 0.92          # 面板背景不透明度
global_transparency_percent = 0  # 整个浮层的额外透明度，整数 0–80，0 保留原有外观

[radial]
outer_radius = 136.0        # 轮盘外圈半径
inner_radius = 36.0         # 中心死区半径

[[radial.items]]
label = "复制"
action = "copy"             # 智能区分终端 (Ctrl+Shift+C) 与常规窗口 (Ctrl+C)

[[radial.items]]
label = "粘贴"
action = "paste"            # 智能区分终端 (Ctrl+Shift+V) 与常规窗口 (Ctrl+V)

[[radial.items]]
label = "右键"
action = "right_click"      # 在当前光标处触发鼠标右键点击

[[radial.items]]
label = "全选"
action = "select_all"

[[radial.items]]
label = "剪切"
action = "cut"

[[radial.items]]
label = "撤销"
action = "undo"

[[radial.items]]
label = "布局"
action = "layouts"          # 展开二级布局选择轮盘（单面板 + Agent+87 / 触控+Agent / 触控+87 / 全展开）

[[radial.items]]
label = "调度中心"
action = "mission_control"  # 一键呼出 macOS 原生调度中心多窗口视图（Linux Hyprland 触发工作区概览）

[[radial.items]]
label = "设置"
action = "settings"         # 打开统一设置面板

# 可选：自定义二级「布局」菜单（留空则自动生成所有单面板与多面板平铺组合预设）
# [[radial.layout_items]]
# label = "双键盘"
# action = "layout:agent+keyboard"
#
# [[radial.layout_items]]
# label = "写作台"
# action = "layout:writing=agent+keyboard"   # 自定义命名布局（拥有独立的位置与缩放记忆）
#
# [[radial.layout_items]]
# label = "全展开"
# action = "layout:all"

# 也可以按需自由追加更多轮盘扇区，例如：
# [[radial.items]]
# label = "剪贴板"
# action = "exec:clipgear toggle"
#
# [[radial.items]]
# label = "关窗口"
# action = "close_window"
```

### 轮盘、智能感应环、触控板快捷栏、键盘快捷键栏与 Agent 键盘支持的 `action` 动作类型

| 动作写法 | 说明 |
| --- | --- |
| `submit:<文本>` | 零抢焦点向当前窗口注入任意中英文文本并自动回车提交（短 ASCII 走原生键码，中文走剪贴板暂存粘贴并无感还原） |
| `draft:<文本>` | 零抢焦点注入任意中英文文本但不回车（如 `draft:@` 唤起文件补全，或填入提示词前缀） |
| `voice` | 按 `agent.voice_mode` 触发 `agent.voice_key` 语音快捷键（`hold` 模式按住说话松开停止，`tap` 模式按一下开始、高亮录音态、再按停止；支持 `FN` / `FN*2` 等） |
| `clear_input` / `clear_line` | 一次清空当前整行文字或整个输入区（终端内发送 `Ctrl+U` + `Ctrl+K`，macOS GUI 应用内自动发送 `⌘A` + `Backspace`） |
| `seq:<动作1>;<动作2>` | 按顺序组合执行多个动作（如 `seq:key:CTRL+U;submit:/compact`） |
| `copy` / `paste` | 跨平台智能复制粘贴（macOS 发送 `⌘C/V`；Linux 终端发 `Ctrl+Shift+C/V`，普通应用发 `Ctrl+C/V`） |
| `screenshot` | macOS 发送 `⌃⇧⌘4`，把选区复制到剪贴板。如需保存文件可将动作改为 `key:SHIFT+CMD+4`。Linux 发送 `Print`，截图去向由桌面环境决定，Hyprland 可绑定 `hyprshot -m region --clipboard-only` |
| `cut` / `select_all` / `save` / `find` | macOS 发送 `⌘X / ⌘A / ⌘S / ⌘F`；Linux 发送 `Ctrl+X / A / S / F` |
| `new_tab` / `close_tab` | macOS 发送 `⌘T / ⌘W`；Linux 终端发 `Ctrl+Shift+T/W`，普通应用发 `Ctrl+T/W` |
| `undo` / `redo` | macOS 发送 `⌘Z / ⇧⌘Z`；Linux 发送 `Ctrl+Z` / 重做（普通窗口 `Ctrl+Shift+Z`，终端 `Ctrl+Y`） |
| `right_click` / `middle_click` | 在目标光标位置触发虚拟鼠标右键 / 中键点击 |
| `close_window` | 关闭当前活动窗口（Linux 走 Hyprland IPC；macOS 走 Accessibility 窗口关闭按钮并回退 `⌘W`） |
| `key:CTRL+SHIFT+T` | 发送任意自定义组合键（修饰键支持 `CTRL`、`SHIFT`、`ALT`/`OPT`、`SUPER`/`CMD`，单键还支持 `RIGHTALT`/`RIGHTOPT`、`RIGHTSUPER`/`RIGHTCMD`、`FN`） |
| `exec:<命令>` | 异步执行任意外部命令或脚本（如 `exec:open -a Cursor .` 或 `exec:clipgear toggle`） |
| `ctx:finder_delete` / `ctx:toggle_multiselect` | [macOS] Finder 删除选中文件（`⌘⌫`）并自动开启 4 秒防手滑撤销护盾 / 切换 Finder 触屏免按 `⌘` 连选锁定 |
| `ctx:finder_compress` / `ctx:finder_eject` | [macOS] 将 Finder 选中文件或目录打包为同目录 `.zip` / 安全推出外接磁盘或 DMG 卷（`⌘E`） |
| `ctx:copy_path` / `ctx:open_terminal` | [macOS] 复制当前选中文件（或当前目录）的完整 POSIX 路径 / 在选中文件夹（或所在目录）打开终端 |
| `ctx:web_search` / `ctx:send_to_agent` / `ctx:toggle_keyboard` | [macOS] 浏览器搜索选中文本（URL 直接打开链接） / 复制选中文本并展开 Agent 面板 / 按需展开或收起 87 键软键盘 |
| `ctx:win_left` / `ctx:win_right` / `ctx:win_top` / `ctx:win_bottom` | [macOS] 原生无障碍驱动当前窗口左半屏 / 右半屏 / 上半屏 / 下半屏贴靠 |
| `ctx:win_max_restore` / `ctx:win_center` / `ctx:win_next_display` | [macOS] 铺满桌面可用区（再次点击还原原窗口尺寸） / 适中居中窗口 / 多显示器间跨屏移窗 |
| `mission_control` / `ctx:app_expose` | 一键呼出系统原生多窗口切换（macOS 调度中心 Mission Control / 当前应用多窗口 App Exposé；Linux Hyprland 概览） |
| `nav_back` / `nav_forward` | 跨平台后退 / 前进导航（macOS 发送 `⌘+[` / `⌘+]`；Linux 发送 `Alt+Left` / `Alt+Right`） |
| `switch_space_left` / `switch_space_right` | 切换左 / 右相邻桌面工作区（macOS 发送 `Ctrl+←` / `Ctrl+→` 切换 Space；Linux Hyprland 切换 `workspace e-1` / `e+1`） |
| `show_desktop` / `launchpad` | 显示桌面（macOS 原生 Show Desktop / Linux Hyprland 特殊工作区） / 呼出 macOS 启动台 Launchpad |
| `ctx:touch_select` | [macOS] 开启单次触屏防滚屏划词就绪态（球体亮起绿圈 `🖍`，选词后浮出双 `💧` 水滴拖动手柄） |
| `ctx:win_fullscreen` / `ctx:win_minimize` / `ctx:win_close` | [macOS] 切换绿灯原生独占全屏 / 最小化窗口 / 关闭当前焦点窗口 |
| `layouts` | 展开二级平铺布局选择轮盘（默认包含单面板与 `Agent+九宫`、`Agent+87`、`触控+九宫`、`触控+Agent`、`全展开` 等组合，可由 `[[radial.layout_items]]` 自定义） |
| `layout:agent+nine_grid` / `layout:all` | 从轮盘一键直达指定单面板或多面板同屏平铺布局（支持 `+` 任意组合 `mouse`/`nine_grid`/`keyboard`/`agent`，或 `layout:自定义名=agent+nine_grid` 拥有独立坐标记忆） |
| `settings` | 打开 GestureGear 设置中心（也兼容 `setting` / `preferences` / `config`） |
| `quit` / `exit` | 安全退出 GestureGear 进程 |

---

<a id="faq"></a>

## ❓ 常见问题

**Q：macOS 下升级版本或本地重新编译后点击动作无反应怎么办？**  
A：官方 Release 与 `make app` 默认使用固定的 Apple Developer ID 签名，升级可直接沿用原有的辅助功能授权。若曾运行过不同签名的开发构建导致 macOS TCC 缓存失效，悬浮球会自动亮起琥珀色 **`! 需授权`** 环——点击 **`去开权限`** 在「系统设置 -> 隐私与安全性 -> 辅助功能」中重新开关一次 `GestureGear`（或执行 `tccutil reset Accessibility com.sunshow.gesturegear` 后重新勾选），无需重启即可在 1 秒内自动恢复。

**Q：Linux 下需要把用户加入 `input` 组或配置 `/dev/uinput` 权限吗？**  
A：**完全不需要。** GestureGear 不直接读写底层硬件节点，而是使用 Wayland 合成器原生提供的虚拟指针与虚拟键盘协议，普通桌面用户权限开箱即用。

**Q：为什么在 GNOME / KDE Plasma 下无法直接运行？**  
A：GNOME（Mutter）与 KDE（KWin）未完整实现 wlroots 生态的 `zwlr_virtual_pointer_v1` / `zwp_virtual_keyboard_v1` 协议；GestureGear 专门针对 **Hyprland**、Sway 等支持上述协议的 Wayland 合成器优化设计。

**Q：在虚拟键盘上点击打字或点 `Ctrl+C` 会抢走原窗口焦点、导致刚框选好的文本高亮消失吗？**  
A：**完全不会。** 虚拟键盘同样运行于 `zwlr_layer_shell_v1` 的 `Overlay` 置顶层并固定 `KeyboardInteractivity::None`，通过 `zwp_virtual_keyboard_v1` 直接注入完整 87 键 XKB 硬件级键码事件，原终端与编辑器的焦点和选区全程保持不变。

---

## 📄 开源协议

本项目基于 **[MIT License](LICENSE)** 开源发布，欢迎自由使用、分享与提交 Issue / PR 参与改进。
