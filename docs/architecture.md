# Rust 重构调研与技术选型

调研日期：2026-11-02。参考仓库版本：同级 `../escrcpy/` 的 `3a73e0d4d`，应用版本 3.3.1。结论：采用 Rust + Tauri 2 + Vue 3 / Element Plus，先迁移基础设备管理和独立投屏，再逐步迁移桌面能力。

## 参考代码的真实边界

当前没有 `.codegraph/` 索引，调研直接检查了源码、依赖、资源与打包配置。

| 部分        | 观测结果                                                            | 对迁移的影响                                           |
| ----------- | ------------------------------------------------------------------- | ------------------------------------------------------ |
| Vue 界面    | `desktop/src`、`desktop/pages` 共 192 个源码文件，约 19,776 行      | 保留 Vue 与组件库，允许分功能复用组件和业务规则        |
| Electron 层 | `desktop/electron` 约 6,769 行；另有自建窗口与 IPC 包               | 不能通过替换打包器完成迁移，需要重做系统接口           |
| 前端桥接    | 字面量 `window.$preload` 174 处，分布在 65 个文件                   | 前端依赖包含同步配置、回调、路径工具、窗口与 IPC       |
| 窗口入口    | Vite 和主进程实际注册 main / control / explorer / terminal 四类窗口 | README、AGENTS.md 提到的七窗口架构不能当作现有实现     |
| 投屏        | `createScrcpyProcess` 调用外部 scrcpy，SDL 窗口渲染                 | Rust 可直接管理同一工具，不需要先重写视频链路          |
| ADB         | adbkit + `@escrcpy/adbx`，带 yadb、无线发现与文件传输               | 首版用 adb CLI；传输进度与复杂目录操作需要后续专门实现 |
| 高级扩展    | `packages/wscrcpy`、`packages/madb`、AI / 自动化页面源码缺失        | 无法承诺把这些功能直接移植；打包配置仍有 madb 资源引用 |
| 工具资源    | 各平台未压缩资源约 29–46 MiB，共享资源约 2 MiB                      | 去掉 Electron 后，仍有外部工具的包体积下限             |

行数统计包含源码中的空行和注释；引用统计只计算上述字面量，不等于全部桌面依赖数量。未对原 Electron 项目安装依赖或执行完整打包。

主要证据：[Vite 入口](../../escrcpy/desktop/vite.config.js)、[主进程](../../escrcpy/desktop/electron/main.js)、[preload](../../escrcpy/desktop/electron/middleware/index.js)、[scrcpy](../../escrcpy/desktop/electron/middleware/scrcpy/index.js)、[ADB](../../escrcpy/desktop/electron/middleware/adb/index.js)、[同步配置调用](../../escrcpy/desktop/src/store/preference/index.js)、[本地 PTY](../../escrcpy/desktop/electron/modules/terminal/helpers/providers/local.js)、[打包配置](../../escrcpy/desktop/electron-builder.config.js)。

## GUI 方案比较

| 方案          | 界面实现                          | 适合这个项目的部分                                                       | 主要代价                                              | 决定                       |
| ------------- | --------------------------------- | ------------------------------------------------------------------------ | ----------------------------------------------------- | -------------------------- |
| Tauri 2 + Vue | 系统 WebView；Rust 后端           | 沿用 Vue、Element Plus、xterm 和现有前端开发经验；桌面能力已有框架和插件 | Electron API 必须改造，WebKit / WebView2 需要分别验证 | 采用                       |
| Slint + Rust  | 声明式 `.slint`，编译为原生界面   | 适合重新设计轻量桌面产品，支持 GPU 渲染                                  | Vue 界面重写；文件管理和终端集成另做；需选择合适许可  | 作为未来全面重做界面的候选 |
| Iced          | Rust 声明式组件                   | 适合坚持 Rust 编写全部界面和状态管理的团队                               | 原界面和组件逻辑要重写；桌面功能与组件需要重新集成    | 首版不选                   |
| egui / eframe | Rust 即时模式界面                 | 很适合设备调试工具和快速实验，也便于绘制纹理                             | 产品级表单、文件管理交互和既有视觉体系需重新实现      | 协议实验或内部工具候选     |
| 直接 Wry      | Rust 管理系统 WebView，仍可用 Vue | 可以保留前端，并控制更底层的容器                                         | 窗口生命周期、IPC、权限、打包和插件集成需要自行补齐   | 当前收益不足               |

选择 Tauri 的理由是控制迁移成本与功能风险；Rust 适合进程、I/O 和状态管理，并不要求把成熟的 Vue 界面全部翻译成 Rust。首版重新整理基础页面，为后续逐块移植现有功能建立清晰接口。

## 已实现的架构

```mermaid
flowchart LR
    UI[Vue 3 / Element Plus] -->|invoke：结构化参数| Rust[Rust 命令与状态]
    Rust --> ADB[adb CLI]
    Rust --> Scrcpy[scrcpy / SDL 独立窗口]
    Rust --> Settings[独立 JSON 配置]
    Rust --> PNG[截图与原生图片剪贴板]
    Rust --> PTY[portable-pty]
    UI <-->|Tauri Channel：进度与终端字节| Rust
    PTY --> Shell[本机 Shell / adb shell -tt]
    ADB --> Android[Android 设备]
    Scrcpy --> Android
```

- Rust 拥有投屏进程句柄，按设备和应用会话管理启停；退出时回收自己启动的进程，不执行全局 `adb kill-server`。
- 主机命令使用可执行文件与参数数组，不拼接主机 shell 命令；网络端口、配对码和配置在 Rust 边界校验。
- adb 与 scrcpy 优先使用用户配置，其次使用随包工具，最后查找 PATH。自定义 scrcpy 不被强制绑定到自带的 server 版本。
- 配置按「临时文件 → 同步落盘 → 重命名」保存；截图校验 PNG 签名，用新建文件写入，失败时清理残留。
- 首版每 3 秒刷新设备与会话状态。设备和投屏操作在 Rust 中执行，不依赖界面保持可见。
- 实际构建资源通过 `bundle.resources` 打包，Rust 启动工具；设备／文件命令按结构化参数校验；终端由用户显式打开，以当前用户权限提供完整 Shell。

## 后续迁移的主要难点

1. **配置初始化。** 原界面大量同步调用 `store.get()`；Tauri Store 是异步 API。复用旧组件时应先加载配置快照再挂载组件，并明确 Rust 是写入来源，避免把所有旧调用机械替换成 Promise。
2. **回调和任务。** `electron-ipcx` 的函数回调、取消函数和任务对象不能原样跨 Rust 边界。文件传输 / 终端采用任务或会话 ID，输出使用 Tauri Channel；普通状态事件可用 Event。官方文档明确指出 Event 不适合高吞吐、低延迟流。
3. **终端。** 保留 xterm 前端，设备端可调用 `adb shell -tt`，本地端需要 Rust PTY（如 portable-pty）；普通进程管道不能替代完整本地终端。
4. **文件管理。** CLI 能完成 push / pull / install，但原有递归扫描、字节进度、取消、预览和失败清理需要保留语义。不能直接解析一次 `adb push` 文本就认为完成等价迁移。
5. **系统细节。** 文件拖放的路径来源、文件剪贴板、透明控制栏、多显示器坐标 / DPI、贴边隐藏、Wayland 窗口控制均需平台验证。图片或文本剪贴板 API 不等于文件复制粘贴。
6. **内嵌投屏。** WebView2、WKWebView 和 WebKitGTK 的 WebCodecs / 音频 / 输入能力不能假设一致；原生 GUI 方案也需要视频传输、解码和纹理展示。跨平台嵌入现成 SDL 窗口不应当作通用方案。
7. **发布。** 原 electron-updater 产物不能直接复用。Tauri 更新需要独立签名、元数据和 CI；平台签名、公证与更新签名是不同事项。首版仅生成本地应用，不启用更新服务。

2026-11-03 已完成设备与无线流程、控制栏、APK／应用、文件管理、PTY 终端与配置体系。配置按全局 → 设备 → 应用合并，支持旧版常用字段和应用配置导入；传输使用可取消任务与临时文件，终端直接传输 PTY 字节。三星 Android 14 真机验证通过 USB、文件、PTY 与应用虚拟显示器；无线连接受当前网络可达性阻碍。

后续顺序：托盘 / 快捷键 / 窗口编排 → 发布签名与更新 → 单独验证内嵌投屏。没有实测前，不给出内存、启动时间、投屏延迟或包体积改善百分比。

## 本轮核对的公开资料

- [Tauri 进程模型与系统 WebView](https://v2.tauri.app/concept/process-model/)
- [外部工具打包](https://v2.tauri.app/develop/sidecar/) / [资源路径](https://v2.tauri.app/develop/resources/)
- [Rust → 前端通信及 Channel](https://v2.tauri.app/develop/calling-frontend/) / [二进制 IPC](https://v2.tauri.app/develop/calling-rust/)
- [异步配置 Store](https://v2.tauri.app/plugin/store/) / [权限模型](https://v2.tauri.app/security/capabilities/)
- [更新产物与签名](https://v2.tauri.app/plugin/updater/)
- [Slint](https://slint.dev/) / [Iced](https://iced.rs/) / [egui API](https://docs.rs/egui/latest/egui/) / [Wry API](https://docs.rs/wry/latest/wry/)
- [portable-pty](https://docs.rs/portable-pty/latest/portable_pty/)
