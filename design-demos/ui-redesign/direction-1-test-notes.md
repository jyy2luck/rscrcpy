# Direction A · 安静的设备工作台

交付：`dir-1.html`。单文件 HTML，内嵌真实品牌图标，无外部资源、库、设备命令或网络请求。所有内容与反馈均为演示数据，刷新重置。

## 自动自检

- Inline JS parsed with Node `vm.Script`.
- `window.__prototype.selfCheck()`：12 个断言，验证 IPv4、端口边界、配对/连接端口分离、配对码、文件名信任边界、HTML escaping、完整备份往返校验、非法枚举/空历史/单作用域导入拒绝。
- VM DOM stub 状态流：9 个断言，验证投屏启动、录屏启动、关闭投屏不停止录屏、停止后 saving→saved、未授权/离线视图恢复入口、全局重置保留设备覆盖。
- 浏览器实际渲染、1440×900 / 375×812 布局与全视图视觉验证由主代理执行；本代理未另启浏览器。

## 稳定交互定位

| 流程 | 定位 / 操作 |
| --- | --- |
| 五工具区 | `[data-view="devices\|apps\|files\|terminal\|settings"]`，值分别使用单个英文名 |
| 选设备 | `[data-device="pixel\|xiaomi\|galaxy\|oneplus"]` |
| 连接 | `[data-action="connect"]`；弹窗内 `[data-connect-mode="usb\|wifi\|pair\|qr"]` |
| 无线验证 | `#conn-ip`、`#conn-port`；配对额外 `#conn-pair-port`、`#conn-code`；提交 `[data-action="submit-connect"]`；错误 `#conn-error` |
| 授权恢复 | `[data-action="retry"]` 或连接弹窗 `[data-action="usb-check"]` |
| 投屏 / 录屏 | `[data-action="mirror"]` / `[data-action="record"]`；停止录屏后 3 秒保存完成 |
| 截图 / 控制条 | `[data-action="screenshot"]` / `[data-action="floating"]` |
| 完整浮动控制 | `float-mirror`、`float-shot`、`float-record`、`float-back`、`float-home`、`float-recent`、`float-notification`、`float-power`、`float-screen`、`float-rotate`、`float-volume-up`、`float-volume-down`、`float-reboot`（均为 `data-action`） |
| 批量 | `[data-action="batch-toggle"]` → `[data-select-device="pixel"]` 等复选框 → `batch-mirror` / `batch-shot` / `batch-apk` / `batch-upload` |
| 演示上传/安装 | `[data-action="demo-upload"]` / `[data-action="demo-apk"]`；也可选本地文件，仅取文件名 |
| 应用 | `#app-search`；`app-launch` / `app-window` / `app-config` 搭配 `data-app` 包名 |
| 文件 | `[data-path="/sdcard"]`；`open-file` 搭配 `data-name`；`[data-file-select="设备笔记.txt"]` |
| 文件操作 | `new-folder` / `copy` / `cut` / `paste` / `rename` / `move` / `edit-file` / `delete-file` / `download`；删除需 `confirm-delete` |
| 文本编辑 | `#file-editor` → `[data-action="save-text"]` |
| 终端 | `#terminal-input` 输入 `help` / `pwd` / `ls` / `echo ...` / `clear` 后 Enter；切页保留；关闭标签需确认 |
| 设置作用域 | `[data-scope="global\|device\|app"]`；`#app-scope` 选应用 |
| 设置分组 | `[data-group="video\|record\|audio\|input\|window\|device\|paths\|advanced"]` |
| 继承 / 保存 | `[data-inherit="fps"]` 取消勾选后 `#setting-fps` 可编辑；`[data-action="save-settings"]` 显示“下次启动生效” |
| 配置管理 | `settings-more` → `backup-settings` / `demo-import` / `import-settings` / `reset-settings`；导入替换需确认，覆盖全部设置作用域与整个设备历史；备份导出相同完整结构。重置单独确认，仅影响当前作用域 |
| 任务 | `[data-action="tasks"]` → `[data-action="cancel-task"]`；在线/离线批量结果分别保留 |
| 离线历史 | OnePlus → `device-options` → `migrate-config` / `remove-device`；删除再确认 |
| 弹窗关闭 | `#modal .modal-head [data-action="close"]` 或 Escape；页脚取消同样关闭 |

## 演示边界

未调用真实 ADB、scrcpy、Shell 或传输。屏幕始终标注“截图预览示意”，二维码是明确占位。文件操作仅改变内存状态；下载与截图通过任务反馈模拟，完整配置备份可下载 JSON，包含所有已保存作用域与设备历史，并可重新导入恢复。演示导入会替换所有覆盖项并移除 OnePlus 离线历史；全局重置仍保留设备及应用独立配置。离线/未授权设备无法打开实时工具或新建远程会话；此前终端内容仍保留。

追加自检：完整备份导出数据通过导入验证；演示替换同时更新全部配置作用域与设备历史；原完整备份可恢复此前配置与历史；全局重置保持独立覆盖。

## 系统深色主题

- 默认 `system` 自动跟随 `prefers-color-scheme`；首次绘制前设置 `html[data-theme="light|dark"]` 与 `color-scheme`。
- 顶栏 `#theme-mode` / `select[aria-label="界面主题"]` 可选 `system`、`light`、`dark`。只将主题预览偏好保存到独立键 `rscrcpy-demo-a-theme`。
- 自动模式监听 `matchMedia` change，即时跟随系统变化；手动浅色/深色不受系统变化覆盖。
- 五工具视图、表格、路径、输入、禁用按钮、弹窗、任务、设置继承及预览说明均适配深色；原手机截图示意保留原有图像色彩。
- 追加 VM 断言：系统深色首次加载、自动模式实时切换、手动覆盖保持、独立偏好键保存。
- 建议浏览器验证：先选“自动”，CDP emulate `prefers-color-scheme: dark`，检查 `document.documentElement.dataset.theme === 'dark'`，逐个点击五视图与连接弹窗；再系统切回 light 验证实时跟随。截图由主代理输出。
