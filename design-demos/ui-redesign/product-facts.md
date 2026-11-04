# 核实的产品事实 · 2026-11-04

## 本项目（源代码是事实来源）
App.vue / workspace.js：共享设备上下文、3 秒轮询、设备、会话、录屏、任务状态。AppsPanel.vue：安装、启动、独立窗口和独立配置。FileBrowser.vue：文件与目录管理、同名冲突停止、文本编辑。SettingsPanel.vue / settings.js：全局→设备→应用继承，设置下次启动生效。投屏由外部 scrcpy 窗口承载，不支持产品内嵌直播。

README 列出的未迁移功能不加入设计：反向共享网络、摄像头/纯音频投屏录屏、托盘、自动更新、全局热键、窗口排列等。原型不会假造 AI、自动化、应用商店或性能监测。

## 现实桌面界面参照（已在浏览器打开并查看截图）
1. Android Studio Device Manager：官方文档 https://developer.android.com/studio/run/managing-avds ，真实界面 https://developer.android.com/static/studio/images/run/device-manager.png 。参考图 refs/android-device-list.png；借鉴设备行的名称/系统/连接属性层次及行尾主操作，不借其虚拟设备创建功能。
2. Zed：官方 https://zed.dev 和 https://zed.dev/docs/terminal 。官网真实编辑器视频海报 https://images.zed.dev/video-posters/debugger.webp ；参考图 refs/zed-debugger.png、refs/zed-workspace-page.png。借鉴稳定上下文、工具页签、主工作区与底部可保留面板，不引入其 AI/代码功能。

Python Playwright 不在环境中，ref_board.py 的同等截图工作使用已安装 ego-browser 完成。参考图片不出现在产品 UI，避免品牌混用；真实 logo 继续复用 Rscrcpy 自有资产。
