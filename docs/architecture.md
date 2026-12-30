# Rscrcpy 架构说明

Rscrcpy 当前使用 Rust + CPUI 构建纯原生桌面应用。CPUI 负责窗口、输入、主题和控件，backend 负责设备协议、进程、文件、录屏、终端和配置。两者通过 Rust 状态和消息通道连接。

```text
CPUI App
  ├── 页面状态、导航、主题、弹层
  ├── 设备、应用、文件、终端、设置、任务视图
  └── mpsc + CPUI Waker
          ↓
Rust Backend
  ├── adb / scrcpy 进程
  ├── 文件传输与路径校验
  ├── portable-pty 终端
  ├── 录屏生命周期
  └── JSON 配置与设备历史
```

## 设计边界

- backend 不依赖 CPUI。长耗时操作在线程中执行，通过 `mpsc` 回传结果。
- 高频传输和终端输出使用 `EventSink<T>`，UI 层提供具体发送实现。
- CPUI 的 `App::ui` 只读取当前状态并声明界面，后台任务完成后调用 `Waker::wake` 请求重绘。
- 投屏仍由 scrcpy 或 Rust native mirror 进程提供独立窗口，主窗口只管理生命周期和设备上下文。
- 文件路径、设备序列号、录屏输出和配置导入继续在 backend 信任边界校验。

## 运行时路径

开发运行时使用当前可执行文件旁的 `tools/`。发布包需要将 adb、scrcpy、scrcpy-server 和 native mirror 一起放入对应平台的资源目录，并由构建流程复制到应用旁边。

## 测试边界

`cargo test --lib` 覆盖配置、路径校验、设备解析、文件传输、录屏生命周期和 PTY 终端。真机测试通过环境变量显式启用，避免测试自动修改用户设备或文件。
