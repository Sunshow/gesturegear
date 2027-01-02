# 从源码构建

如果只想使用 GestureGear，可直接[下载安装包](../README.md#install)。下面的步骤适合开发和本地测试。

## 准备环境

两端都需要 Git、Make 和 [Rust 稳定版](https://rustup.rs/)。使用 rustup 管理工具链时，可运行 `rustup update stable`。项目 CI 也使用 stable。

- **macOS 12 及以上**　运行 `xcode-select --install` 安装 Xcode Command Line Tools。构建会编译 Rust 核心和 Objective-C 桥接层。
- **Linux**　当前锁定的托盘依赖 `ksni` 和 `zbus` 要求 Rust 1.89 或更新版本。安装下方对应发行版的依赖。运行时还需要[兼容的 Wayland 会话](faq.md#wayland)。

**Debian / Ubuntu**

```sh
sudo apt install build-essential pkg-config libwayland-dev
```

**Arch Linux**

```sh
sudo pacman -S --needed base-devel pkgconf wayland
```

Linux 上建议另装 `wl-clipboard` 用于中文和长文本粘贴，安装 `curl` 用于检查更新。

## 编译和测试

```sh
git clone https://github.com/Sunshow/gesturegear.git
cd gesturegear
make test
```

`make test` 会运行 `cargo test`。在 macOS 上还会编译并运行 AppKit 多点触控回归测试。以下路径假定使用默认的 Cargo 输出目录。

| 目的 | 命令 | 产物或行为 |
| --- | --- | --- |
| 编译命令行程序 | `make build` | `target/release/gesturegear` |
| 在终端运行 | `make run` | 构建并启动 Release 二进制 |
| 安装命令行程序 | `make install` | `~/.local/bin/gesturegear` |
| 构建 macOS 应用 | `make app` | `target/release/GestureGear.app` |
| 试运行 macOS 应用 | `make run-app` | 构建后用 `open` 启动 |
| 安装 macOS 应用 | `make install-app` | 替换 `/Applications/GestureGear.app` |

试运行前请先退出已有实例。在 macOS 上首次启动需要[授予辅助功能权限](faq.md#accessibility)。命令行参数和自定义配置路径见[配置参考](configuration.md#cli)。

<a id="signing"></a>

## macOS 签名和打包

`make app` 会组装应用并校验签名。可通过 `CODESIGN_IDENTITY` 指定证书。如未指定，脚本会在钥匙串中查找 Developer ID Application 证书，找不到时使用临时签名。只做本地测试时可显式运行 `make app CODESIGN_IDENTITY=-`。

临时签名和发布版签名可能对应不同的系统授权。重新编译或更换签名后，如果点击无效，请重新检查辅助功能权限。

| 命令 | `dist/` 下的产物 |
| --- | --- |
| `make dmg` | 当前架构的 DMG |
| `make dmg-all` | arm64、x64 两个 DMG 和 `checksums.txt` |
| `make dmg-universal` | 同时包含两个架构的通用 DMG |

跨架构打包前，使用 `rustup target add aarch64-apple-darwin x86_64-apple-darwin` 安装两个目标。只想本地打包时，可运行 `make dmg CODESIGN_IDENTITY=-`。

如需签名和公证，可参考 [`.env.signing.example`](../.env.signing.example) 配置本地 `.env.signing`，优先使用钥匙串中的 `NOTARY_PROFILE`。不要提交签名凭据。打包脚本只在配置了有效签名和公证凭据时提交公证。具体行为见[应用签名脚本](../macos/sign_app.sh)和 [DMG 打包脚本](../macos/package_dmg.sh)。

[返回首页](../README.md) · [CI 测试](../.github/workflows/ci.yml) · [发布包构建](../.github/workflows/release.yml)
