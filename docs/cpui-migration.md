# CPUI 迁移核对表

基准为 main 的 `24e02b7`。使用该版本的 Vue 页面和 `design-demos/ui-redesign/qa-fixture.js` 核对主线界面。Rust 端使用 CPUI 0.4.3 的 Context、Offscreen、无障碍树和指针事件复查。

| 主线入口 | Rust 文件与 CPUI 组件 | 核对重点 |
| --- | --- | --- |
| App、workspace、theme | lib.rs · Tabs、Select、Toast、Alert | 五页切换、主题、当前设备、定时刷新、连接与任务入口 |
| DevicesPage | devices.rs · Segmented、Table、Checkbox、DescriptionList、Collapsible、Dialog | 状态计数、设备筛选、勾选与检查器分离、预览、日志、批量操作、迁移历史 |
| 连接设备 | wireless.rs · Dialog、Tabs、Image、NumberInput | USB、手动、配对码、二维码、mDNS 与取消轮询 |
| ControlBar | controls.rs · Window、Button、Flow、拖放接口、AlertDialog | 18 项控制、拖拽顺序、离线禁用、重启确认、返回主窗口 |
| AppsPanel | apps.rs · Table、Switch、Dialog、Textarea | 用户与包名搜索、独立窗口、方向、JSON 和作用域跳转 |
| FileBrowser | files.rs · Table、Breadcrumb、DropdownMenu、FileDialog、Dialog | 历史、收藏、排序、选中、拖入、传输、编辑冲突和删除确认 |
| TerminalPanel | terminal.rs · 可关闭 Tabs、RichText、AlertDialog | 本机与设备会话、输入法、快捷键、窗口缩放、退出 |
| SettingsPanel、settings | settings.rs · Form、Field、Checkbox、Switch、Select、NumberInput、FileDialog | 10 组 58 项、分层覆盖、自动保存、导入导出和重置 |
| TaskList | tasks.rs · Sheet、Progress、Toast | 从右侧展开、录屏与传输状态、取消、定位和清理 |

## 复测

在仓库根目录执行以下命令。测试数据使用虚构设备，画面仅包含测试数据。真机测试另行通过环境变量启用。

```sh
mkdir -p src-tauri/target/ui
RSCRCPY_UI_SNAPSHOTS="$PWD/src-tauri/target/ui" cargo test --manifest-path src-tauri/Cargo.toml --lib ui_tests
```

检查 1140 × 780 浅色和 780 × 580 深色视图、空状态和弹窗。原生控件保留 CPUI 的字号、间距和焦点行为。主导航使用带下划线的文字标签。CPUI 的 Drawer 从底部展开，右侧任务面板使用 Sheet。

## 组件边界

- CPUI 的 Reorderable 仅支持单行或单列。多行按钮沿用 Flow、DragSource 和 DropTarget。
- CPUI 缺少终端仿真组件。由 portable-pty 连接进程，vt100 处理转义序列，CPUI 富文本负责呈现与选择。custom_area 仅接收键盘及输入法事件。
- 二维码交给 qrcode 编码并通过 CPUI Image 显示。原生目录选择器单次选择一个目录，多个目录可以一起拖入。
- 设备和文件操作复用 backend 的参数校验、进程和传输逻辑。资源使用 src-tauri/icons 下的应用和投屏品牌图标。打包与工具准备由 scripts 下的 Rust 程序执行。
