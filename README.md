# Rscrcpy

使用 **Rust + Tauri 2 + Vue 3 + Element Plus** 重构 Escrcpy。重构版位于 `rscrcpy/`，与原 Electron 项目 `escrcpy/` 同级，各自使用独立 Git 仓库。原版通过 `../escrcpy/` 提供参考和工具资源，以下命令均在 `rscrcpy/` 内执行。

当前已实现的核心功能（与原版的细节差异及待办见[功能对齐清单](docs/feature-parity.md)）：

| 模块 | 已实现 |
| --- | --- |
| 设备与无线 | USB／无线设备、状态与搜索、备注、详情与屏幕预览、历史记录与配置迁移、批量操作、手动连接、配对码、二维码、mDNS 发现、USB 转无线、启动重连与自动投屏 |
| 控制栏 | 返回／主页／最近任务、通知、音量、亮灭屏、横竖屏、截图并复制图片、应用／文件／终端入口、重启确认、拖动排序、置顶浮动窗口 |
| 屏幕录制 | MP4／MKV、录制声音、方向、时限、画面／声音回放开关、一键开始／停止、正常停止与退出保存、状态／日志、保存提示与文件定位 |
| APK／应用 | 多 APK 安装任务、启动器应用列表与名称、按 Android 用户显示、手机内启动、独立虚拟显示器、方向与应用独立配置 |
| 文件管理 | 路径／面包屑／前进后退、搜索与排序、收藏与最近路径、新建／重命名／复制／移动／删除、UTF-8 文本编辑与冲突检测、预览、文件和目录递归上传下载、桌面拖入、进度与取消 |
| 终端 | xterm + Rust PTY，本机与设备终端、多标签、输入／Ctrl-C／缩放、切换页面保留会话、关闭时清理前台进程 |
| 配置体系 | 全局 → 设备 → 应用继承、逐项独立设置、恢复继承、视频／音频／设备／输入／窗口／虚拟显示器参数、追加参数与环境变量、JSON 导入导出、原 Electron 常用配置与应用配置迁移 |

投屏仍使用外部 scrcpy / SDL 窗口，Rust 管理工具进程与任务。技术对比与架构见 [调研与选型记录](docs/architecture.md)。

## 录屏

连接设备后，在设备行或控制栏点击「录屏」立即开始，再点「停止录屏」结束并保存；启动时不弹出设置对话框，也不切换页面。启用浮动控制栏偏好时，开始录屏会自动打开控制栏。录屏参数统一在「偏好设置 → 录屏」设置，支持全局／设备配置继承，包括 MP4／MKV、方向、最长时长与画面／声音回放开关。声音、音源和画质沿用「音频」「画面」配置，保存位置在「文件与工具」中设置。未指定音频编码时使用 AAC。

视频保存到设备配置的保存目录，文件名含设备、时间和会话 ID，每台设备同时允许一个录屏会话。普通投屏可继续运行，但会增加设备编码负载。「停止录屏」及正常退出应用会先请求 scrcpy 完成封装，最多等待 10 秒；强制停止或断连时保留已有文件并标记异常。只有进程退出、收到录制完成日志且文件非空，才显示「已保存」。

不提供独立录屏页面或历史列表。完成后显示保存路径，点击提示可在系统文件管理器中定位视频；文件会持续保存在磁盘。设备「更多 → 投屏／录屏日志」可查看当前运行期间的日志、保存路径和异常原因。摄像头录制、纯音频录制、系统文件剪贴板及暂停／续录暂未接入。

## 开发与构建

需要 Node.js 22.12+、pnpm 10、Rust stable，以及 [Tauri 平台开发依赖](https://v2.tauri.app/start/prerequisites/)。macOS 需要 Xcode；Windows 需要 C++ Build Tools / WebView2；Linux 需要 WebKitGTK 4.1 等依赖。

```sh
pnpm install
pnpm dev
pnpm check
pnpm tauri build --bundles app
```

`pnpm dev:web` 仅预览界面，没有设备控制能力。`pnpm check` 准备工具、检查 Rust 格式、运行后端测试并构建前端；额外可执行 `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`。

产物位于 `src-tauri/target/release/bundle/`。工具从 `../escrcpy/desktop/electron/resources/extra/` 按目标平台复制，因此开发和构建时需保留同级参考目录；打包后无需 Node.js 或参考目录。Linux 需在对应平台构建。

### macOS 本地包

Apple Silicon 产物为 `src-tauri/target/release/bundle/macos/Rscrcpy.app`，双击可运行；同目录的 `Rscrcpy_0.1.0_macos_arm64.zip` 可完整解压后运行。此包包含 macOS 版 adb／scrcpy，适用于本机验证。

未配置开发者证书时，可在构建后补齐本地临时签名并校验资源封装；这不等于 Developer ID 签名或公证：

```sh
codesign --force --deep --sign - src-tauri/target/release/bundle/macos/Rscrcpy.app
codesign --verify --deep --strict src-tauri/target/release/bundle/macos/Rscrcpy.app
```

### Windows x64 安装包

在安装了 Rust MSVC 工具链和 C++ Build Tools 的 Windows 上运行：

```sh
pnpm install
pnpm build:windows
```

也可在 macOS 上通过 LLVM 和 cargo-xwin 交叉编译（需要已安装 uv）：

```sh
brew install llvm nsis
uv tool install cargo-xwin
rustup target add x86_64-pc-windows-msvc
PATH="$(brew --prefix llvm)/bin:$PATH" pnpm build:windows --runner cargo-xwin
```

确保 `cargo-xwin` 在 PATH 中；首次构建会下载 Windows SDK／CRT。安装包位于 `src-tauri/target/x86_64-pc-windows-msvc/release/bundle/nsis/`，提供简体中文／英文安装界面，安装到当前用户目录，并包含 Windows 版 adb、scrcpy 和所需 DLL。目标系统缺少 WebView2 时，安装器会联网下载安装运行时。当前未配置代码签名。

### Windows x64 免安装版

当前免安装 ZIP 位于 `src-tauri/target/x86_64-pc-windows-msvc/release/bundle/portable/Rscrcpy_0.1.0_x64-portable.zip`。完整解压后双击 `rscrcpy.exe`，保留同目录下的 `tools/`，无需安装本应用、Node.js、Rust 或 adb／scrcpy。

适用于 Windows 10／11 x64，界面需要系统已有 Microsoft Edge WebView2 Runtime；此 ZIP 未包含运行时，缺少时需另行安装。配置仍保存在当前用户的 AppData 中，与安装版共用。压缩包内附使用说明。

当前源码中的录屏与终端依赖 ConPTY，要求 Windows 10 1809 或更新系统。本轮已更新 macOS 包及 Windows 免安装 ZIP，Windows NSIS 安装包尚未更新。

## 验证

2026-11-04 针对 Windows 实测录屏日志为空、停止 10 秒后被强制结束的问题，修正录屏终端通道：启动子进程前开启读取并异步应答 ConPTY 查询，按数据流提取日志，不再等待换行；进程退出后先关闭终端并排空输出，再判断文件是否完成封装。日志增加启动路径、进程退出码和文件大小，便于复测定位。`pnpm check`（29 项后端测试）、Clippy 和 Windows x64 全目标编译检查通过，新增 Windows 原生 ConPTY 启动测试但未在本机执行。在当前连接的三星 SM-X205C 上，MP4 定时停止、MKV 手动停止及带 AAC 音轨 MP4 退出保存均通过 ffprobe 和 FFmpeg 完整解码；Windows＋小米 Android 16 的录屏仍需使用新包复测。

本轮已重建包含此修复的 Windows x64 免安装 ZIP（14.97 MiB），16 个文件解压后与打包源逐字节一致，程序架构与 DLL 导入依赖检查通过。macOS 包及 Windows NSIS 安装包未重建。

2026-11-04 Windows x64 免安装 ZIP 已基于 `9c6b00e` 重新生成，包含一键录屏交互和左下角文案调整。主程序通过 Windows MSVC Release 交叉编译；ZIP 解压后的全部 16 个文件与打包源逐字节一致，已检查主程序／scrcpy 的 x64 架构、ADB 与其 DLL 的位数匹配及工具依赖。尚未在 Windows 实机启动，录屏的 ConPTY 停止流程仍待实机验证。

2026-11-04 录屏交互改为直接使用已保存偏好的一键开始／停止，移除设置弹窗与独立录屏页；左下角仅保留版本号。`pnpm check` 通过，新增交互自检覆盖主窗口／浮动栏、设备有效偏好、重复点击、失败重试、停止状态与文件定位回调。在同一台三星真机上从设备行和浮动栏分别录制并停止，两段带 AAC 音轨的 MP4 均通过 ffprobe 检查和按原始时间基准完整解码；浮动栏启动录制时主窗口保持在偏好设置。当时 Mac 包与 ZIP 已更新，Windows 包尚未更新。

2026-11-04 录屏实现通过 27 项后端测试、Clippy、前端构建及 Windows x64 MSVC 交叉编译检查。在三星 SM-X205C（Android 14）上验证了 MP4 定时停止、MKV 手动停止、带 AAC 音轨的 MP4 退出保存；全部文件通过 ffprobe 时长／轨道检查及 FFmpeg 完整解码。更新后的 macOS Release 包已启动并检查录屏页面、选项对话框及保存结果，本机包生成的两段带声音 MP4 也通过完整解码。Mac ZIP 已解压并通过严格签名完整性校验。Windows 的 ConPTY 停止流程尚未实机验证。

2026-11-04 完成 Rscrcpy 改名后的 `pnpm check`（24 项测试通过，3 项真机测试默认跳过），生成 macOS arm64 Release 应用。本机实际启动并核对主窗口／侧栏名称，检查五个页面切换、已有配置与设备历史读取，验证本机 PTY 粘贴命令回显及退出时清理 shell。应用补做本地临时签名后通过严格完整性校验并重新启动；ZIP 解压后再次通过签名校验，内置 adb／scrcpy 可运行。本轮 `adb devices` 未发现在线设备，未重测真机投屏、安装和文件传输。

2026-11-03 在 macOS arm64 上完成 24 项后端自动化测试、Clippy 和浏览器模拟 IPC 界面检查；已启动 Release 应用，核对真机列表、应用列表、设备终端的 Ctrl-C／粘贴输入／命令回显、浮动控制栏和退出清理。在已授权的三星 SM-X205C（Android 14）上通过：设备信息、PNG 截图、USB 投屏启停、包含中文和引号的文件名、递归上传下载、文本编辑与冲突检测、重命名与复制、设备 PTY 输入／缩放／退出、测试 APK 安装与应用名称、手机启动与独立虚拟显示器投屏。测试数据和无权限测试应用已清理。

同日通过 macOS 交叉编译生成 Windows x64 NSIS 安装包，并完成归档完整性检查、解包比对主程序及全部 12 个工具文件；尚未在 Windows 上安装或运行验证。

免安装 ZIP 使用同一份独立主程序和 Windows 工具，已通过 ZIP 完整性检查及全部文件逐字节比对，尚未在 Windows 上运行验证。

无线 TCP/IP 实测返回 `Host is down`，已恢复 USB 模式；不能据此认定无线投屏已通过。二维码／配对码流程已实现并检查界面与参数校验，尚未完成真实配对；多 Android 用户仅有模拟验证。Windows／Linux、音频与全部控制键尚未实机验证。

可重复运行的真机测试（普通测试默认跳过）：

```sh
ESCRCPY_SMOKE_SERIAL=设备序列号 \
ESCRCPY_SMOKE_TOOLS="$PWD/src-tauri/resources/tools" \
cargo test --manifest-path src-tauri/Cargo.toml real_device_smoke -- --ignored --nocapture
```

`real_device_workspace` 还需 `ESCRCPY_SMOKE_APK` 指向包名为 `io.github.escrcpy.rebuild.smoketest` 的临时可启动 APK；会创建专用目录、安装并启动测试应用，然后清理。若该包名已存在则拒绝替换。`real_device_wireless` 会临时启用 TCP/IP 调试并在结束时恢复 USB，请单独运行，要求电脑与设备网络互通。

使用同样的设备／工具环境变量运行 `real_device_recording -- --ignored --nocapture` 可验证录屏，另需 PATH 中可执行 `ffprobe` 和 `ffmpeg`；测试只在临时目录保存视频，并在结束时清理。

## 数据与边界

配置位于 Tauri 应用配置目录的 `settings.json`，设置页显示完整路径。默认保存到系统图片目录下的 `Rscrcpy`。旧 Electron 配置仅在主动导入时读取；导入替换 Rust 当前配置，建议先导出备份。原文件不会被修改。未知旧版扩展字段未承诺兼容。

Rscrcpy 沿用重构版早期的应用标识 `io.github.escrcpy-rebuild.desktop`，以继续读取已有配置；已有配置中的保存目录也会保留。原版引用、版权署名与真机测试 APK 标识继续使用其原名称。

文本编辑上限 1 MiB，预览上限 32 MiB。传输不自动跟随符号链接；默认拒绝覆盖同名文件。取消或失败会保留已完成项，清理正在写入的临时文件。工具和文件操作按当前用户权限运行。

尚未迁移反向供网、摄像头投屏／录制、纯音频录制、托盘、自动更新、全局快捷键和窗口编排。内嵌投屏、AI、自动化所需部分源码未在参考仓库中提供，需单独实现；本轮不代表原版全功能对齐。

沿用原仓库 Apache-2.0 许可。产品图标采用 Rscrcpy「铜铸投屏」设计，以 r 表达 Rust 重构，投屏构成参考 Escrcpy；可编辑源文件为 `src-tauri/icons/icon.svg`。工具来自 Escrcpy；重新分发还需保留 adb、scrcpy、SDL、FFmpeg 等依赖要求的许可声明。当前生成本地应用，尚未配置分发签名与公证。
