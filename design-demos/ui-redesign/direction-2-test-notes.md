# B 会话操作台 · 验证说明

交付：`dir-2.html`，内嵌真实品牌图标，无外部依赖。所有设备与任务均为本地演示；刷新恢复初始数据，不执行 ADB、终端命令或真实安装。

## 定位与核心路径

- 主题预览：`#theme-mode` / `aria-label="界面主题"`，`system|light|dark`，默认跟随系统。`html[data-theme="light|dark"]` 表示当前解析后的主题；系统偏好实时变化仅在 system 模式同步。浅色与深色覆盖全部工具和弹窗。

- 工具导航：`[data-view="devices|apps|files|terminal|settings"]`；切换工具保留设备上下文。
- 设备会话：`[data-device="pixel|xiaomi|galaxy|oneplus"]`。Galaxy 未授权、OnePlus 离线，实时按钮禁用；`[data-action="recover"]` 提供恢复入口。
- 浮动控制条：`[data-action="floating"]`，包含返回、主屏幕、最近任务、通知栏、电源键、关闭设备屏幕、旋转、音量增减，统一 `[data-action="device-control"]`；`[data-action="device-reboot"]` 必须确认。仅本地演示反馈。
- 投屏/录屏：`[data-action="mirror"]`、`[data-action="record"]`、`[data-action="screenshot"]`。先录屏再切换设备，状态归属原设备；停止录屏后为 saving，再由任务完成恢复 idle。投屏开关独立。
- 连接：`[data-action="connect"]` → `[data-connect-mode="usb|direct|code|qr"]`。无线表单 `#connect-ip`、`#connect-port`、`#pair-port`、`#pair-code`；`#connect-error` 显示校验问题。二维码仅明确标注的不可扫描占位。
- 设备批量：设备工具中 `[data-device-check]` 选择，`[data-action="batch-mirror|batch-shot|batch-install|batch-upload"]`。不可用设备被跳过并说明原因。
- 应用：`#app-search` 名称/包名/用户搜索；`[data-action="app-open|app-window|app-options|install"]`；应用选项提供方向和独立配置入口。
- 文件：`[data-path]` 路径跳转、`#file-search`、`[data-file-check]` 选择；`[data-action="file-open|new-folder|upload|file-download|file-copy|file-cut|file-paste|file-more|file-delete"]`。`file-more` 提供重命名、移动、文本编辑。删除/覆盖确认；复制或剪切后到其他目录粘贴会改变文件状态，同名冲突会停止且保留既有项。
- 终端：`[data-term="device|host"]`、`#terminal-command`、`#terminal-form`。支持 help/pwd/ls/echo/clear 本地回显；切工具保留输出。关闭标签先解释结束进程影响并确认。
- 设置：`[data-scope="global|device|app"]`、`[data-setting-group]`、`[data-inherit]`、`[data-setting]`。保存明确“下次启动生效”。完整配置导入确认替换所有配置与离线历史；全局重置保留设备/应用独立配置。备份导出为本地 JSON。
- 任务：`[data-action="all-tasks|cancel-task|task-detail"]`、`[data-task-id]`。进行中传输可取消，失败记录解释冲突和已完成项保留。
- 弹窗：原生 `dialog`、`[data-action="close"]`，支持 Esc、键盘焦点与点击外部关闭。

## 已执行

- 主题 6 项状态断言通过：系统浅色、系统深色、系统实时变化、手动浅色/深色覆盖及返回系统。
- `node --check` 通过；图标内嵌、无占位字符串、文件少于 1000 行检查通过。
- Node VM + DOM stub 状态断言通过：IP/端口校验、不同设备录屏与保存归属、全局→设备→应用继承、全局重置保留设备配置、跨目录复制、任务取消、不可用设备禁用及恢复、完整配置导入。
- 计时稳定性回归通过：录屏时钟只更新 `#record-elapsed`，任务计时只更新 `[data-task-progress]` 与 `[data-task-bar]`；tick 不重绘按钮、保留焦点，完成状态才更新区域。Node VM 验证录屏/投屏切换、切换设备、传输与保存 tick 期间区域 `innerHTML` 写入次数不增加。
- 可在浏览器调用 `window.__prototype.selfCheck()` 获取 5 项轻量自检；`getState()` 仅用于查看演示状态。

作者未运行浏览器，视觉与完整点击 QA 由主代理执行。文本文件内容只在内存内保存，上传只记录所选文件名；实际 scrcpy 浮窗、真实二维码与硬件连接留给正式应用。
