# Rscrcpy 界面重设计

已选 C，并已落地到正式 Vue 界面；用户原话与授权见 direction-approved.md。图标继续采用之前选定的 A。

index.html 保留三个完整原型与六个候选探索板。dir-1.html、dir-2.html、dir-3.html 是可独立打开的交互原型，其中设备、传输与终端输出均为演示状态。

正式实现使用现有 Rust + Tauri 2 + Vue 3 + Element Plus，无新增依赖。顶部工具导航、设备表格、右侧检查器、批量操作栏、任务中心、应用作用域入口和分组设置已接入真实功能；默认跟随系统深浅主题，也支持手动选择。

`implemented-fixture-*.png` 是正式 Vue 界面使用独立 QA 数据的截图；`implemented-empty-light.png` 为无 Tauri 浏览器空状态。QA 数据不进入产品。验证方法、结果和限制见 verification.md。

设计依据见 spec.md、interaction-audit.md、brand-spec.md、product-facts.md。原型入口不替代正式桌面应用。
