<img src="src-tauri/icons/icon.png" alt="Rscrcpy 图标" width="108" height="108">

# Rscrcpy

使用图形界面显示和控制 Android 设备，在一个工作空间中完成投屏、录屏、应用与文件管理。

Rscrcpy 基于 [Escrcpy](https://github.com/viarotel-org/escrcpy) 重构，使用 **Rust + Tauri 2** 管理设备、进程和桌面能力，使用 **Vue 3 + Element Plus** 构建界面。设备连接与投屏由 adb 和 [scrcpy](https://github.com/Genymobile/scrcpy) 提供。

当前版本为 **0.1.0**，投屏使用独立窗口。macOS 可在「设置 → 画面」开启「Rust 投屏（USB 画面与点击）」，使用 SDL3 和 FFmpeg 显示 H.264 画面，并将鼠标左键点击传给设备。Rust 模式使用最大尺寸、帧率上限和视频码率设置。需要键盘、音频或高级投屏参数时，关闭该选项使用 scrcpy 客户端。无线投屏和录屏继续使用 scrcpy 客户端。

## 特点

- **投屏与控制**：通过 USB 或网络连接设备，使用键盘和鼠标操作手机；支持画质、帧率、码率、音频及窗口参数设置。
- **屏幕录制**：一键开始与停止，支持 MP4／MKV、声音、录制方向和时长限制，完成后可定位视频文件。
- **无线连接**：支持手动输入地址、配对码、二维码配对、mDNS 发现，以及 USB 转无线和启动重连。
- **多设备管理**：查看连接状态、设备信息与截图预览，设置备注；批量投屏、截图、安装 APK 和推送文件。
- **浮动控制栏**：提供返回、主页、最近任务、音量、亮灭屏、横竖屏、截图与录屏等操作，支持拖拽调整顺序。
- **应用管理**：浏览和搜索应用、查看不同 Android 用户的应用、安装多个 APK、在手机或独立虚拟显示器中启动应用。
- **文件管理**：浏览、筛选、排序与预览文件，上传和下载文件或目录，支持拖入上传、复制移动、重命名、删除、文本编辑与路径收藏。
- **集成终端**：提供本机 Shell 和设备 adb Shell，多标签会话在切换页面时保留，支持 Ctrl-C、粘贴与窗口缩放。
- **分层配置与主题**：全局 → 设备 → 应用逐级继承，设置页修改后自动保存；支持 JSON 导入导出，以及浅色、深色和跟随系统主题。

## 与 Escrcpy 的功能范围

以下按当前版本的实际实现说明，不代表完整兼容原版的全部功能。

| 能力 | Rscrcpy 0.1.0 |
| --- | --- |
| 设备连接与无线配对 | 已实现 USB、手动连接、配对码、二维码与 mDNS 发现 |
| 独立投屏与屏幕录制 | 已实现；录屏支持 MP4／MKV 和声音 |
| 控制栏、应用、文件与终端 | 已实现主要操作；应用、文件和终端集中在主窗口内 |
| 多设备操作 | 已实现批量投屏、截图、APK 安装和文件推送；未实现输入广播和同步群控 |
| 偏好设置 | 已实现分层配置、自动保存及导入导出；旧 Electron 配置仅转换常用字段和应用配置 |
| 内嵌镜像与键位映射 | 尚未实现 |
| 摄像头投屏／录制、纯音频录制、暂停／续录 | 尚未实现 |
| OTG 专用模式与 Gnirehtet 反向供网 | 尚未实现 |
| 可视化窗口编排、全局快捷键 | 尚未实现；投屏窗口位置和尺寸可手动设置 |
| AI／MCP 自动操控、图像识别与自动化脚本 | 尚未实现 |
| 托盘、开机启动与自动更新 | 尚未实现；关闭主窗口会停止投屏、结束录屏并关闭辅助窗口 |
| 界面语言 | 简体中文，尚未提供多语言切换 |

更细的差异和兼容边界见[功能对齐清单](docs/feature-parity.md)。

## 安装与运行

应用包包含对应平台的 adb、scrcpy 及所需工具依赖，使用成品包无需安装 Node.js 或 Rust。

### Windows

适用于 Windows 10 1809 及更新版本、Windows 11，当前提供 x64 构建。

- **免安装版**：完整解压 ZIP，双击 `rscrcpy.exe`。请保留同目录的 `tools/` 文件夹；系统需已安装 [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/)，ZIP 不包含该运行时。
- **安装版**：运行 NSIS 安装器，按提示安装；缺少 WebView2 时，安装器会联网下载运行时。安装包的生成方式见下方[构建说明](#构建)。

部分 Android 设备还需要厂商提供的 Windows USB 驱动。

### macOS

适用于 macOS 11 及更新版本。将 `Rscrcpy.app` 放入「应用程序」目录后打开。当前已有 Apple Silicon 构建；Intel Mac 需要自行构建和验证。

应用尚未配置分发签名与公证，macOS 可能提示无法验证开发者。确认应用来源后，可按系统提示在「系统设置 → 隐私与安全性」中允许打开。

### Linux

当前需在目标系统上从源码构建，并安装 [Tauri 的 Linux 系统依赖](https://v2.tauri.app/start/prerequisites/#linux)。Linux 的打包和桌面运行兼容性仍待验证。

## 快速上手

### 连接并投屏

1. 在 Android 设备的「开发者选项」中开启「USB 调试」。
2. 使用支持数据传输的 USB 线连接电脑，在手机上允许此电脑调试。
3. 在「设备」页选中设备，点击「开始投屏」，在独立窗口中操作手机。
4. 在设备检查器中打开「应用」「文件」「终端」或「浮动控制栏」，继续管理当前设备。

无线连接时，电脑与手机需网络互通。在「连接设备」中选择手动连接、配对码或二维码；配对方式要求设备支持并开启「无线调试」。**配对端口与连接端口通常不同**，使用配对码成功后，请填写无线调试首页显示的连接端口。

已通过 USB 连接的设备也可在检查器中选择「切换无线连接」。自动发现依赖 adb 的 mDNS 服务，发现失败时可手动填写 IP 和端口。

### 录制屏幕

在设备检查器或浮动控制栏点击「开始录屏」，结束时点击「停止录屏」并等待保存完成。每台设备同时支持一个录屏会话；「任务」面板可查看录制状态和保存位置。

- 在「设置 → 录屏」中选择 MP4／MKV、方向、最长时长，以及录制时是否显示画面和播放声音。
- 音源、音频编码和画质沿用「音频」「画面」配置；实际支持情况取决于 Android 版本、设备能力和 scrcpy。
- 在「设置 → 文件与工具」中选择保存位置，默认使用系统图片目录下的 `Rscrcpy` 文件夹。
- 完成后点击保存提示或任务中的「定位文件」，在系统文件管理器中打开视频所在位置。

正常停止录屏或退出应用时会等待视频封装完成；强制结束进程或设备断连可能导致文件不完整。

### 设置与配置文件

设置页修改后自动保存。设备配置覆盖全局配置，应用配置再覆盖设备配置；取消某项独立配置可恢复继承。投屏和录屏参数在下次启动对应会话时应用，主题切换立即生效。

配置文件的完整路径会在设置页显示，默认位置如下：

| 系统 | 配置文件 |
| --- | --- |
| Windows | `%APPDATA%\app.rscrcpy.desktop\settings.json` |
| macOS | `~/Library/Application Support/app.rscrcpy.desktop/settings.json` |
| Linux | `~/.config/app.rscrcpy.desktop/settings.json`（遵循 `XDG_CONFIG_HOME`） |

Windows 安装版与免安装版共用此目录，移动程序不会移动配置。应用不会自动读取旧配置目录；可在设置页手动导入 JSON。导入会替换当前配置，建议先导出备份。旧 Electron 配置仅支持部分字段转换，不能保证完整兼容。

## 常见问题

**设备没有出现或提示未授权？**

确认已开启 USB 调试、数据线支持传输，并在手机上允许调试。Windows 下还需检查设备驱动；无线连接需检查网络、防火墙和手机上的无线调试状态。

**投屏、录屏启动失败？**

在设备检查器中打开「投屏／录屏日志」查看具体原因。使用自定义 adb／scrcpy 时，请检查工具路径、版本和依赖文件；应用优先使用设置中的工具路径，其次使用随包工具，最后查找系统 PATH。

**文件操作有哪些限制？**

文本编辑上限为 1 MiB，文件预览上限为 32 MiB，预览通过系统默认应用打开。文件传输默认不覆盖同名文件，也不自动跟随符号链接；取消或失败时保留已完成项，并清理正在写入的临时文件。

反馈问题时，请提供应用版本、操作系统、Android 版本、连接方式、复现步骤，以及相关的投屏／录屏日志。

## 开发

### 环境准备

- Node.js 22.12+、pnpm 10、Rust stable。
- macOS 需要 Xcode 开发工具，Windows 需要 C++ Build Tools 和 WebView2，Linux 需要 WebKitGTK 4.1 等依赖。[Tauri 平台开发依赖](https://v2.tauri.app/start/prerequisites/)
- macOS 构建还需要 Git 和 CMake。首次准备工具时会从固定版本源码构建 FFmpeg 7.1.6，之后复用构建缓存。应用包随附 FFmpeg 动态库及其许可证。[FFmpeg 源码](https://github.com/FFmpeg/FFmpeg/tree/bfc1195a2bc9b3d88cd4d1fddfb23193a6ef08ee)
- Linux 上运行 `pnpm check` 还需要 `unzip` 解压 Windows 图标检查所用的发布包。

开发和打包会下载目标平台的 scrcpy 4.1 官方发布包，校验 SHA-256 后提取随应用分发的 `adb`、`scrcpy` 和 `scrcpy-server`。首次准备某个平台的工具需要联网，后续使用 `src-tauri/target/tool-downloads/` 中的缓存。以下命令均在 `rscrcpy/` 中执行。[scrcpy 4.1](https://github.com/Genymobile/scrcpy/releases/tag/v4.1)

### 启动与检查

```sh
pnpm install
pnpm dev
```

`pnpm dev:web` 仅预览界面，不提供设备控制能力。

```sh
pnpm check
```

检查包含工具与 Windows 图标资源、录屏交互、设置自动保存、主题切换、Rust 格式和后端测试，以及前端构建。可额外运行：

```sh
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
```

<details>
<summary>真机测试（macOS / Linux）</summary>

真机测试默认跳过。连接已授权的 Android 设备后，可运行：

```sh
pnpm prepare:tools
ESCRCPY_SMOKE_SERIAL=设备序列号 \
ESCRCPY_SMOKE_TOOLS="$PWD/src-tauri/resources/tools" \
cargo test --manifest-path src-tauri/Cargo.toml real_device_smoke -- --ignored --nocapture
```

将测试名替换为 `real_device_recording` 可检查录屏，该测试还需要 PATH 中的 `ffprobe` 和 `ffmpeg`。

`real_device_workspace` 需要通过 `ESCRCPY_SMOKE_APK` 指定包名为 `io.github.escrcpy.rebuild.smoketest` 的测试 APK，会创建并清理测试目录与应用。`real_device_wireless` 会临时启用 TCP/IP 调试后恢复 USB，应单独运行。

</details>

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

NSIS 安装包位于 `src-tauri/target/x86_64-pc-windows-msvc/release/bundle/nsis/`，支持简体中文和英文安装界面。

<details>
<summary>在 macOS 上交叉编译 Windows 版本</summary>

安装 uv 后，准备 LLVM、NSIS、cargo-xwin 和 Rust 目标：

```sh
brew install llvm nsis
uv tool install cargo-xwin
rustup target add x86_64-pc-windows-msvc
PATH="$(brew --prefix llvm)/bin:$PATH" pnpm build:windows --runner cargo-xwin
```

确保 `cargo-xwin` 在 PATH 中，首次构建会下载 Windows SDK 和 CRT。如仅需生成可执行文件，使用：

```sh
PATH="$(brew --prefix llvm)/bin:$PATH" pnpm tauri build --target x86_64-pc-windows-msvc --runner cargo-xwin --no-bundle
```

</details>

免安装版需将生成的 `rscrcpy.exe` 与同次构建输出的 Windows 版 `tools/` 放在同一目录后打包；仅复制 EXE 无法使用设备功能。

### Linux

安装平台开发依赖后，在 Linux 上运行：

```sh
pnpm build
```

Linux ARM64 需要在 ARM64 构建机的 `PATH` 中安装 `adb` 和自行构建的 scrcpy 4.1。打包会复制这两个客户端并下载配套的 `scrcpy-server`。目标机器需要具备这些客户端链接的系统库。[scrcpy 4.1 构建说明](https://github.com/Genymobile/scrcpy/blob/v4.1/doc/build.md)

## 文档

- [功能对齐清单](docs/feature-parity.md)：与 Escrcpy 的细节差异和待完善能力。
- [架构说明](docs/architecture.md)：Rust／Tauri 技术选型、工具调用和配置体系。
- [scrcpy 文档](https://github.com/Genymobile/scrcpy/tree/master/doc)：底层投屏能力、设备要求和参数说明；Rscrcpy 已接入的范围以本文及界面为准。

## 致谢与许可证

感谢 [Escrcpy](https://github.com/viarotel-org/escrcpy) 作者及贡献者提供的项目基础，也感谢以下开源项目：

- [scrcpy](https://github.com/Genymobile/scrcpy) 与 [Android Platform Tools / adb](https://developer.android.com/tools/releases/platform-tools)：设备连接、投屏与控制。
- [Rust](https://www.rust-lang.org/) 与 [Tauri](https://tauri.app/)：后端及桌面应用框架。
- [Vue](https://vuejs.org/) 与 [Element Plus](https://element-plus.org/)：用户界面。
- [xterm.js](https://xtermjs.org/) 与 [portable-pty](https://github.com/wezterm/wezterm/tree/main/pty)：终端显示与 PTY 会话。

本项目采用 [Apache-2.0 许可证](LICENSE)。第三方组件遵循各自许可证，重新分发时应保留相应许可证与声明。
