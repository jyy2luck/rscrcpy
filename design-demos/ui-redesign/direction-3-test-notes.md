# C 原型交付与自检

输出：`dir-3.html`，自包含 CSS / JavaScript / base64 正式图标，144 行，无依赖与外部请求。只修改原型交付文件，没有修改正式代码。

## 已执行

- Node `vm.Script` JavaScript 语法检查。
- 内置 `window.__prototype.selfCheck()`：12 条断言，覆盖设备样例、IPv4、连接与配对端口、6 位配对码、文件名、导入结构、状态筛选、应用继承设备配置。
- 额外 Node 模型断言：Pixel 录屏依次进入 recording / saving / saved，切换 Xiaomi 不串状态；批量仅操作在线设备；终端输出切页保留，切设备同步会话，未授权恢复提示；目录重命名更新后代路径；屏幕 / 旋转 / 音量更新本地设备状态；重启先确认，确认前不会停止投屏。
- 所有动作仅操作当前页面内存；终端不执行命令；二维码没有可连接编码；镜像明确使用外部窗口。

## 浏览器定位

| 目标 | 定位 |
| --- | --- |
| 五工具导航 | `[data-view="devices\|apps\|files\|terminal\|settings"]`，实际各值单独使用 |
| 当前设备行 | `tr[data-device="pixel\|xiaomi\|galaxy\|oneplus"]` |
| 多选 | `[data-select="pixel"]`、`[data-change="select-all"]` |
| 设备筛选 / 搜索 | `[data-filter="all\|online\|unauthorized\|offline"]`、`[data-input="deviceSearch"]` |
| 批量货架 | `[data-state="batch-shelf"]`；`[data-action="batch-mirror\|batch-shot\|batch-install\|batch-upload"]` |
| 连接与四模式 | `[data-action="connect"]`、`[data-connect-tab="usb\|direct\|code\|qr"]` |
| 连接验证 | `#connect-ip`、`#connect-port`、`#pair-port`、`#pair-code`、`#connect-error` |
| 投屏 / 录屏 / 截图 | `[data-action="mirror\|record\|shot"]`；右检查器中测试可限定 `.inspector` |
| 录屏保存 / 完成 | `[data-state="record-saving"]`、`[data-state="record-saved"]` |
| 窄屏检查器 | `[data-action="inspect"]`，后续操作限定 `#modal` |
| 浮动条 / 控制 | `[data-action="floating"]`、`[data-action="device-controls"]`、`[data-action="control"][data-control="back\|home\|recent\|notifications\|power\|screen-off\|rotate\|volume-up\|volume-down\|reboot"]` |
| 设备异常恢复 | `[data-action="authorize\|retry"]` |
| 历史 / 配置迁移 | `[data-action="device-menu"][data-target="oneplus"]`、`[data-action="migrate\|delete-history"]` |
| 应用 | `[data-input="appSearch"]`、`[data-action="launch-app\|app-window\|app-config"][data-app="chrome"]` |
| 文件 | `[data-path]`、`[data-file-select]`、`[data-action="file-menu\|rename-file\|move-file\|edit-file\|delete-files\|new-folder\|copy\|cut\|paste"]` |
| 传输 | `[data-action="install\|upload"]`，弹窗 `[data-action="demo-file"]` 可直接创建演示任务 |
| 任务 | `[data-action="tasks"]`、`[data-task]`、`[data-action="cancel-task"]` |
| 终端 | `[data-action="new-device-terminal\|new-local-terminal\|close-terminal"]`、`[data-session]`、`#terminal-form input` |
| 设置作用域 / 组 | `[data-change="settings-scope"]`、`[data-group="video\|record\|audio\|input\|window\|device\|paths\|advanced"]` |
| 继承 / 覆盖 / 保存 | `[data-override]`、`[data-setting]`、`[data-action="save-settings"]` |
| 备份 / 导入 / 重置 | `[data-action="backup\|import-settings\|reset-settings"]` |
| 弹窗确认 / 关闭 | `#modal [data-action="confirm"]`、`#modal [data-action="close"]` |

浏览器视觉与实际点击由主代理统一检查。本文件记录的 Node 模型自检不能替代浏览器验证。

任务进度计时器仅更新任务徽标、进度条与单项任务内容，不重建应用或取消按钮。完成时仅更新文件列表 tbody / 设备检查器；新增 Node 断言确认进度与完成不会替换应用根节点。

## 演示边界

配置与文本保存仅在当前页面内存中生效；刷新会恢复样例。安装、传输和录屏保存通过模拟任务呈现，未访问文件内容或真实设备。

正式导入会替换配置与设备历史；本原型导入说明与确认明确这一影响，并明确实际只模拟配置替换、保留当前演示历史。全局重置保留设备与应用独立覆盖及历史。

## 系统主题补充

- 可见选择器：`#theme-mode[aria-label="界面主题"]`，值为 `system` / `light` / `dark`。
- 默认 `system`；以 `matchMedia('(prefers-color-scheme: dark)')` 解析，监听 `change` 实时更新。显式浅色 / 深色不受后续系统事件影响。
- 解析后的主题位于 `html[data-theme="light|dark"]`，同时设置 `color-scheme`。切换只改变主题属性，不重建工作区，不清空输入。
- 覆盖全部五工具页、设备表、检查器、选中与异常状态、原生表单、继承禁用项、弹窗、任务、浮动条与页脚。
- Node 断言已验证默认系统浅色、系统实时转深色、手动覆盖固定、切回系统、五页面选择器存在，以及原有任务计时器稳定性。
- 代表色值对比度自检：主要文字 12.50，次要文字 7.71，铜色强调 6.46，主按钮 5.87，禁用文字 6.65，危险提示 6.83；均大于 4.5。完整渲染检查仍由主代理统一执行。
