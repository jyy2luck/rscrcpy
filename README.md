# Rscrcpy

Rscrcpy 是使用 **Rust + Tauri 2 + Vue 3 + Element Plus** 重构的 Escrcpy，提供 Android 设备投屏、录屏与管理功能。应用通过 adb 连接设备，使用 scrcpy 打开独立投屏窗口。

## 主要功能

| 功能 | 说明 |
| --- | --- |
| 设备连接 | USB 与无线连接、配对码与二维码配对、mDNS 发现、连接历史、设备备注、批量操作 |
| 投屏与控制 | 屏幕投屏、应用独立投屏、浮动控制栏、导航键、音量、亮灭屏、旋转与截图 |
| 屏幕录制 | MP4／MKV、声音录制、方向与时限设置、一键开始与停止、保存位置提示 |
| 应用管理 | 多 APK 安装、应用列表、Android 用户切换、启动应用与应用独立配置 |
| 文件管理 | 文件浏览与预览、搜索排序、收藏路径、上传下载、复制移动、重命名、删除与文本编辑 |
| 终端 | 本机与设备终端、多标签、会话保留、Ctrl-C 与窗口缩放 |
| 偏好设置 | 全局／设备／应用配置继承、JSON 导入导出、原 Electron 配置迁移、跟随系统或手动选择深浅主题 |

与原项目的功能差异见[功能对齐清单](docs/feature-parity.md)，技术选型见[架构说明](docs/architecture.md)。

## 安装与运行

### Windows

支持 Windows 10 1809 及更新版本、Windows 11，x64 架构。

- **免安装版**：完整解压 ZIP 后双击 `rscrcpy.exe`，保留同目录的 `tools/` 文件夹。系统需已安装 [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/)，免安装包不包含该运行时。
- **安装版**：运行 NSIS 安装器，按提示安装到当前用户目录；缺少 WebView2 时，安装器会联网下载运行时。

两种方式均包含 adb、scrcpy 和所需 DLL，无需另行安装 Node.js 或 Rust。部分 Android 设备可能需要厂商提供的 USB 驱动。

### macOS

打开 `Rscrcpy.app` 即可运行，也可将其移入「应用程序」目录。应用包包含对应平台的 adb 和 scrcpy。

应用尚未配置分发签名与 macOS 公证。Linux 需在对应平台从源码构建。

## 连接设备

1. 在 Android 设备中开启「开发者选项」和「USB 调试」。
2. 使用 USB 数据线连接电脑，在设备上允许此电脑调试。
3. 在设备列表中选择设备，点击「投屏」打开投屏窗口。

无线连接可使用配对码、二维码或手动输入地址。电脑与设备需网络互通，设备还需支持并开启相应的无线调试功能；已连接的 USB 设备也可切换为 TCP/IP 连接。

设备行和浮动控制栏提供常用控制操作，应用、文件和终端页面用于管理所选设备。偏好设置修改后自动保存，投屏参数在下次启动会话时应用。

## 录屏

连接设备后，在设备行或浮动控制栏点击「录屏」开始，再次点击「停止录屏」结束并保存。每台设备同时支持一个录屏会话。

在「偏好设置 → 录屏」中设置 MP4／MKV、方向、最长时长以及画面／声音回放；音源和画质沿用「音频」「画面」配置。保存位置在「文件与工具」中设置，默认使用系统图片目录下的 `Rscrcpy` 文件夹，支持设备独立配置。

录制完成后可点击保存提示，在系统文件管理器中定位视频；设备「更多 → 投屏／录屏日志」可查看日志和异常原因。正常停止录屏或退出应用时会等待视频封装完成，强制结束或设备断连可能导致文件不完整。

## 开发

### 环境准备

- Node.js 22.12+、pnpm 10、Rust stable。
- [Tauri 平台开发依赖](https://v2.tauri.app/start/prerequisites/)：macOS 需要 Xcode 开发工具，Windows 需要 C++ Build Tools 和 WebView2，Linux 需要 WebKitGTK 4.1 等依赖。
- 同级目录下的原 Escrcpy 仓库及其工具资源：

```text
workspace/
├── escrcpy/
│   └── desktop/electron/resources/extra/
└── rscrcpy/
```

开发和构建会从 `../escrcpy/desktop/electron/resources/extra/` 复制目标平台的工具；打包后的应用无需该参考目录。以下命令均在 `rscrcpy/` 目录执行。

### 启动与检查

```sh
pnpm install
pnpm dev
```

`pnpm dev:web` 仅预览界面，不提供设备控制能力。

```sh
pnpm check
```

检查包括工具准备脚本、录屏与界面检查、Rust 格式和后端测试，以及前端构建。可额外运行 Clippy：

```sh
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
```

真机测试默认跳过。连接已授权的设备后，可指定设备序列号和工具目录运行基础测试：

```sh
ESCRCPY_SMOKE_SERIAL=设备序列号 \
ESCRCPY_SMOKE_TOOLS="$PWD/src-tauri/resources/tools" \
cargo test --manifest-path src-tauri/Cargo.toml real_device_smoke -- --ignored --nocapture
```

同样的环境变量可用于 `real_device_recording`，该测试还需要 PATH 中的 `ffprobe` 和 `ffmpeg`。`real_device_workspace` 需要通过 `ESCRCPY_SMOKE_APK` 指定包名为 `io.github.escrcpy.rebuild.smoketest` 的测试 APK，会创建并清理测试目录与应用；`real_device_wireless` 会临时启用 TCP/IP 调试后恢复 USB，应单独运行。

## 构建

### macOS

```sh
pnpm tauri build --bundles app
```

应用位于 `src-tauri/target/release/bundle/macos/Rscrcpy.app`。

### Windows x64

在已安装 Rust MSVC 工具链和 C++ Build Tools 的 Windows 上运行：

```sh
pnpm build:windows
```

NSIS 安装包位于 `src-tauri/target/x86_64-pc-windows-msvc/release/bundle/nsis/`，支持简体中文和英文界面。

也可在 macOS 上使用 LLVM 和 cargo-xwin 交叉编译，以下示例使用 uv 安装 cargo-xwin：

```sh
brew install llvm nsis
uv tool install cargo-xwin
rustup target add x86_64-pc-windows-msvc
PATH="$(brew --prefix llvm)/bin:$PATH" pnpm build:windows --runner cargo-xwin
```

需先安装 uv，并确保 `cargo-xwin` 在 PATH 中；首次构建会下载 Windows SDK 和 CRT。如仅需生成可执行文件，将最后一条命令替换为：

```sh
PATH="$(brew --prefix llvm)/bin:$PATH" pnpm tauri build --target x86_64-pc-windows-msvc --runner cargo-xwin --no-bundle
```

免安装版需将生成的 `rscrcpy.exe` 与 Windows 版 `tools/` 放在同一目录后打包；仅复制可执行文件无法运行设备功能。

## 配置与限制

应用标识为 `app.rscrcpy.desktop`，偏好设置页面显示配置文件的完整路径：

| 系统 | 默认配置文件 |
| --- | --- |
| Windows | `%APPDATA%\app.rscrcpy.desktop\settings.json` |
| macOS | `~/Library/Application Support/app.rscrcpy.desktop/settings.json` |
| Linux | `~/.config/app.rscrcpy.desktop/settings.json`（遵循 `XDG_CONFIG_HOME`） |

Windows 免安装版与安装版共用配置，移动应用目录不会移动配置。

旧 Electron 配置需手动导入，导入会替换当前配置，建议先导出备份；原配置文件不会被修改。未知扩展字段不保证兼容。

文本编辑上限为 1 MiB，文件预览上限为 32 MiB。文件传输不自动跟随符号链接，默认拒绝覆盖同名文件；取消或失败时保留已完成项，并清理正在写入的临时文件。

投屏使用外部 scrcpy／SDL 窗口。摄像头投屏与录制、纯音频录制、暂停／续录、反向供网、托盘、自动更新、全局快捷键和窗口编排尚未支持。

## 许可证与致谢

本项目基于 Escrcpy 重构，沿用 [Apache-2.0 许可证](LICENSE)。设备连接与投屏由 adb、scrcpy 及相关组件提供；重新分发时需遵守并保留各第三方组件的许可证与声明。
