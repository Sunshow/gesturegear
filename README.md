# <img src="docs/images/logo.png" alt="" width="40" height="40"> GestureGear

<a id="why"></a>

**一颗悬浮球，随时调出触控板和键盘。**

在 Mac 的外接触控屏或 Linux 平板上，用手指就能移动指针、框选文字、输入中英文。点按面板时，输入焦点留在原来的应用里。

**[下载最新版](https://github.com/Sunshow/gesturegear/releases/latest)** · [选择安装包](#install) · [第一次使用](#start) · [使用手册](docs/gestures.md)

<p align="center">
  <img src="docs/images/hero-overview.png" width="760" alt="悬浮球旁并排打开触控板和九宫格，输入 ni hao 后出现候选词「你好」">
</p>

<a id="install"></a>

## 下载与安装

在[发布页](https://github.com/Sunshow/gesturegear/releases/latest)的 **Assets** 里，按设备选择安装包。

| 设备 | 文件名后缀 |
| --- | --- |
| Mac（Apple 芯片，M 系列） | `darwin_arm64.dmg` |
| Mac（Intel） | `darwin_x64.dmg` |
| Linux（Intel / AMD 64 位） | `linux_x64.tar.gz` |
| Linux（ARM 64 位） | `linux_arm64.tar.gz` |

**macOS 12 及以上**　可在苹果菜单的「关于本机」中查看芯片型号。打开 DMG，把 GestureGear 拖到「应用程序」后启动。首次使用时，按提示在「辅助功能」中允许 GestureGear 控制键盘和鼠标。[找不到授权入口？](docs/faq.md#accessibility)

**Linux（Wayland）**　解压后，在解压目录打开终端，运行 `./gesturegear`。推荐使用 Hyprland。使用 Sway 等其他桌面环境时，请先[检查兼容性](docs/faq.md#wayland)。[设置开机自启](docs/faq.md#autostart)

<a id="start"></a>

## 第一次使用，试着输入「你好」

1. 打开文本编辑器，点一下要输入的位置。
2. **长按悬浮球**，等轮盘出现后在中心松手。点「布局」，再点「触控+九宫格」，就能看到上图的两个面板。
3. 在中文九宫格上依次点 **6 4 4 2 6**，再点候选词「你好」。文字会出现在刚才的编辑器里。
4. **双击悬浮球**收起面板。下次再双击，就能恢复这套布局。

只想用鼠标时，在「布局」里选「触控板」即可。[查看轮盘图解](docs/gestures.md#orb)

<a id="features"></a>
<a id="gestures"></a>

## 常用操作

| 想做什么 | 怎么操作 |
| --- | --- |
| [打开快捷圆环](docs/gestures.md#orb) | 单击悬浮球。选一个操作，或点圆环中心收起。 |
| [复制一段很长的文字](docs/gestures.md#trackpad) | 把指针移到起点，点「拖选锁定」。分几次滑到终点，点「拖选中…」松开，再点「复制」。 |
| [改用 87 键全键盘](docs/gestures.md#keyboard) | 点输入台顶部的「全键盘」。触控板会留在原位。 |
| [设置常用指令](docs/gestures.md#agent) | 切到「Agent」，点「编辑」，再选一张卡片，填入常用短语或快捷键。 |
| [调整面板大小](docs/gestures.md#panels) | 拖动右下角的圆弧，双击圆弧恢复原始大小。 |

**在 Mac 上**，选中文件或文字后，浮球会变换图标。单击就能看到预览、复制等相关操作。还可以从屏幕底部小白条上滑，打开调度中心。[了解 Mac 专属手势](docs/gestures.md#macos)

<a id="config"></a>
<a id="faq"></a>

## 更多帮助

点面板上的齿轮，或从菜单栏、系统托盘打开「偏好设置」。常用选项都能在这里调整。

- [手势与面板图解](docs/gestures.md) · 轮盘、触控板、九宫格、全键盘和 Agent
- [常见问题](docs/faq.md) · 权限、桌面兼容性、密码框、自启和更新
- [配置与动作参考](docs/configuration.md) · 自定义快捷栏、布局和应用专属操作
- [从源码构建](docs/build.md) · 安装开发工具、测试、签名和打包

[反馈问题](https://github.com/Sunshow/gesturegear/issues) · [MIT 许可证](LICENSE)
