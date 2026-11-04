# 最终浅底图标验证 · 2026-11-04

正式源 `src-tauri/icons/mirror.svg` 和 512×512 RGBA PNG。主程序图标未替换；窗口图标采用用户确认的 A 双屏构成，外底与 r 内屏均为瓷白渐变。

## 接入

`scripts/prepare-tools.mjs` 从正式 `icons/mirror.png` 准备 `tools/scrcpy.png`，替代原项目资源；再次准备工具不会恢复旧图标。Windows 工具准备还使用 `icons/mirror.ico` 替换 `scrcpy.exe` 的 PE 内嵌图标，使资源管理器中的可执行文件图标与投屏窗口一致。普通投屏与应用独立投屏共用 `Backend::spawn_session`，录屏预览使用 `Backend::start_recording`，两处均设置实际支持的 `SCRCPY_ICON_DIR`，覆盖内置／自定义 scrcpy 路径。

发现旧实现的 `SCRCPY_ICON_PATH` 不在内置 scrcpy 二进制中；二进制实际包含 `SCRCPY_ICON_DIR`。已同时读取上游 `https://raw.githubusercontent.com/Genymobile/scrcpy/master/app/src/icon.c` 核对目录与固定文件名拼接逻辑。内置版本的真实调试日志确认新目录被采用，见 `native-icon-log.txt`。server 路径仍只为内置工具设置，保持自定义 scrcpy 的 server 版本匹配。

## 检查

- `pnpm check` 通过；Rust 30 项通过、4 项硬件检查在普通测试中忽略。新增回归实际启动模拟工具，分别检查内置／自定义 scrcpy 的普通投屏、PTY 录屏收到正确图标目录，同时不覆盖自定义 server 路径。
- SM-X205C / `R9JT400GJYH` 已授权 USB 在线。单独运行 `real_device_smoke` 和 `real_device_recording`，两项通过：设备发现、PNG 截图、投屏启停、MP4 定时停止、MKV 手动停止、带 H.264／AAC 的 MP4 退出保存。视频时长均大于 0.5s，并由 ffprobe 检查轨道、FFmpeg 完整解码；只生成测试临时文件并随测试清理。
- 最终 PNG 已实际传给真机 scrcpy，日志确认从 `SCRCPY_ICON_DIR` 加载 `scrcpy.png`，Metal 渲染 640×1024，正常退出且无图标读取错误。日志证明实际加载路径；未抓取系统 Dock 或任务栏的最终图标像素。
- macOS `.app` 已重新打包，包内 `Contents/Resources/tools/scrcpy.png` 与最终正式 PNG 逐字节一致。
- Windows x64 MSVC Release 交叉编译通过；使用 `pnpm tauri build --target x86_64-pc-windows-msvc --runner cargo-xwin --no-bundle`。链接器仅提示 SDK 缺少调试 PDB，无链接失败。最新免安装 ZIP 位于 `src-tauri/target/x86_64-pc-windows-msvc/release/bundle/portable/Rscrcpy_0.1.0_x64-portable-r2.zip`，全部 16 个文件实际解压并与源逐字节比较；工具 DLL 齐全、与调用它的 EXE／DLL 位数匹配。包内 `tools/scrcpy.png` 与最终 PNG 相同，Windows scrcpy 二进制也支持 `SCRCPY_ICON_DIR`。包大小与 SHA-256 记录见 `windows-package-checks.json`。系统需已有 WebView2 Runtime；包内不附该运行时。
- 独立使用 pefile 从 ZIP 内两个 EXE 提取 PE 图标组，再用 Pillow 逐尺寸比较像素：主程序 16／24／32／48／64／256px 均匹配 `icon.ico`；`tools/scrcpy.exe` 的 16／24／32／48／64／128／256px 均匹配 `mirror.ico`。原工具代码／数据节的字节和 RVA、入口点及非资源数据目录保持不变，PE 校验和正确。构建脚本自检同时检查非图标资源和 COFF 符号数据保留。此为资源文件验证，没有替代 Windows 资源管理器的实际显示检查。
- 最终展示板在 Chromium 实际渲染：1440×900／375×812 × 深浅两种背景，共 4 组合；0 红灯、0 横向溢出、0 图片缺失。16／24／32／48px 已肉眼检查。原探索另有 20 组合检查。
- Python Playwright 不可用，技能标准 check 会跳过；通过 ego-browser 执行技能原始 `COLLECT_JS`，再调用原始 `judge()` 判定。事实与结果见 `approved-lint-facts.json`、`approved-lint-results.json`。系统字体黄色提示保留，因为本次展示主角是图标，不另加展示字体。

## Windows 错误 193 与主程序图标修正

用户在 Windows 实测发现原包的 scrcpy 无法启动（错误 193），主程序在资源管理器／任务管理器仍显示旧图标。此前的资源像素比较没有覆盖 PE 节布局；图标替换时删除原 `.rsrc` 再追加新资源，导致 `.tls` 与 `.reloc` 之间缺少 `0xcc000–0xcf000` 的映射。Windows 要求节的虚拟地址按序连续，原打包方法违反此要求。

现保留该地址范围为清零的 `.rpad`，新资源追加在末尾，原代码、导入、重定位和调试数据的 RVA 保持不变。构建时先验证真实节表的地址顺序、连续性、文件对齐、范围与 `SizeOfImage`，再写出 EXE；回归测试已先在旧实现上复现地址空洞失败，再通过修复，同时覆盖人为制造的空洞与乱序。

主程序 EXE 的六个尺寸在原包中已是正式 r 图标，旧图标的实际显示来源尚未在目标系统确认。为覆盖运行时和进程分组，所有 Tauri 窗口现在共用从正式 PNG 解码的默认图标，并在创建窗口前设置 `app.rscrcpy.desktop` 为 Windows AppUserModelID。`build.rs` 显式跟踪 `icons/`，避免仅更新图标时复用旧资源。新版 ZIP 使用 `-r2` 目录，避开原可执行文件路径的 Shell 图标缓存；未修改或清空系统缓存。

最终 ZIP 的所有 EXE／DLL 均由独立的 pefile 校验真实节表顺序、连续性、文件范围、无重叠及映像大小，未发现解析警告。两个 EXE 的全部图标尺寸再次匹配批准资产；主程序包含正式 PNG 和设置 AppUserModelID 的实际 API 导入。`pnpm check` 通过（Rust 30 通过、4 忽略），设置测试在本机 Node 24.3.0 下出现实验 VM 的 JIT 崩溃，该项显式使用 `--jitless` 后完整断言通过。ZIP 15.07 MiB，SHA-256 为 `75e86efd756caa2251d6b50fef0991dae78e3bf9669001384d2253c1c50735d7`。

## 限制

未在 Windows／Linux 桌面实际启动。尝试本机 Windows VM 的临时快照，但缺少可用的 QEMU guest agent，未能执行程序；已关闭并恢复原来的停止状态。Windows 的窗口／任务管理器／资源管理器图标、投屏启动和 ConPTY 仍需目标系统验证。USB 真机测试没有替代无线配对、多设备、文件传输或安装测试。
