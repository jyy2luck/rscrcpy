<img src="src-tauri/icons/icon.png" alt="Rscrcpy 图标" width="108" height="108">

# Rscrcpy

Rscrcpy 是一个使用 **Rust + CPUI** 构建的 Android 设备工作空间。它通过 adb 和 scrcpy 完成设备连接、投屏、录屏、应用管理、文件操作和终端会话。CPUI 负责原生桌面窗口和界面渲染，不依赖浏览器、JavaScript 或 WebView。

## 当前状态

- CPUI 原生窗口与系统浅色／深色主题
- USB 和无线设备刷新、连接、配对
- 设备选择、投屏、截图
- 应用列表和启动
- 设备文件浏览与预览
- 本机／设备终端会话基础能力
- 录屏任务状态和分层配置基础界面
- Rust backend 单元测试

功能正在从原有桌面版本迁移到 CPUI。迁移过程中会优先保持设备、投屏、录屏和文件操作的安全校验。

## 开发环境

- Rust 1.89 或更新版本
- CPUI 0.4.3
- macOS 13、Windows 10、Linux glibc 2.28 或更新版本
- adb 和 scrcpy。发布包会随应用提供对应工具

## 运行

```bash
cargo run --manifest-path src-tauri/Cargo.toml
```

设备连接后，应用会自动刷新设备列表。点击设备后可以进入应用、文件、终端和设置页面。

## 测试

```bash
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo test --manifest-path src-tauri/Cargo.toml --lib
cargo check --manifest-path src-tauri/Cargo.toml --all-targets
```

真机工作区测试需要设置 `ESCRCPY_SMOKE_SERIAL`、`ESCRCPY_SMOKE_TOOLS` 和相关测试资源，并显式运行被忽略的测试。

## 工具准备

`scripts/prepare-tools.mjs` 用于下载并校验 scrcpy 官方工具包。应用本身不依赖 Node.js 运行。

## 目录

- `src-tauri/src/lib.rs` CPUI 应用入口和页面状态
- `src-tauri/src/backend.rs` 设备、进程、配置和文件服务
- `src-tauri/src/backend/` 设备、文件、录屏和终端实现
- `src-tauri/src/native_mirror/` Rust 投屏窗口
- `design-demos/` 设计探索和历史原型

## 许可

Apache-2.0。Rscrcpy 基于 Escrcpy 的功能范围进行 Rust 重构，设备协议与投屏能力依赖 adb 和 scrcpy。
