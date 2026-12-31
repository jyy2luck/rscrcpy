<img src="src-tauri/icons/icon.png" alt="Rscrcpy 图标" width="108" height="108">

# Rscrcpy

Rscrcpy 是一个使用 **Rust + CPUI** 构建的 Android 设备工作空间。它通过 adb 和 scrcpy 完成设备连接、投屏、录屏、应用管理、文件操作和终端会话。CPUI 负责原生桌面窗口和界面渲染，不依赖浏览器、JavaScript 或 WebView。

## 工作空间

- 设备总览支持状态与连接方式筛选、备注、屏幕预览、独立配置、历史迁移及批量操作。
- 连接窗口提供 USB 指引、手动连接、配对码与二维码配对。可以发现同一网络中的无线调试服务。
- 投屏支持单独停止窗口。设备检查器和浮动控制栏共享快捷操作与排序。
- 应用页支持安装 APK、在手机打开、独立窗口、窗口方向和应用配置。
- 文件页支持导航、收藏、拖入上传、下载、复制移动、文件预览与文本编辑。覆盖和删除前会确认。
- 本机和设备终端支持多个会话，切换页面时保留连接。
- 设置支持全局、设备、应用三级继承、自动保存、导入导出和重置。
- 任务中心显示录屏、传输和安装进度，可取消传输和定位已保存的录屏。

## 开发环境

- Rust 1.89 或更新版本
- CPUI 0.4.3
- macOS 13、Windows 10、Linux glibc 2.28 或更新版本
- adb 和 scrcpy。发布包会随应用提供对应工具

## 运行

使用系统已有的 adb 和 scrcpy 时可直接执行第二条命令。第一条命令为本机准备配套工具，校验下载文件后写入 `scripts/target/tools`。

```bash
cargo run --manifest-path scripts/Cargo.toml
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

## 打包

```sh
cargo run --manifest-path scripts/Cargo.toml -- --self-test
cargo run --manifest-path scripts/Cargo.toml -- --package
```

打包命令构建发布版本并生成 `scripts/target/dist/<平台>/`。默认使用 scrcpy 投屏，需包含可选 Rust 投屏程序时追加 `--native-mirror`。跨平台构建通过 `RSCRCPY_TARGET_TRIPLE` 指定已安装工具链的目标。构建脚本调用系统下载、校验和解压工具。

界面核对方式、组件选择和当前差异见 [CPUI 迁移核对表](docs/cpui-migration.md)。

## 目录

- `src-tauri/src/lib.rs` CPUI 应用入口和页面状态
- `src-tauri/src/backend.rs` 设备、进程、配置和文件服务
- `src-tauri/src/backend/` 设备、文件、录屏和终端实现
- `src-tauri/src/native_mirror/` Rust 投屏窗口
- `design-demos/` 设计探索和历史原型

## 许可

Apache-2.0。Rscrcpy 基于 Escrcpy 的功能范围进行 Rust 重构，设备协议与投屏能力依赖 adb 和 scrcpy。

在「设置 → 关于 → 开源许可与致谢」中点击组件名，可离线查看和复制许可全文。原文来自 [LICENSE](LICENSE)、[第三方声明](THIRD_PARTY_NOTICES.md) 和 [licenses](licenses/)。升级随包工具时，请同步更新对应版本的声明和各平台的 Android Platform-Tools 许可。
