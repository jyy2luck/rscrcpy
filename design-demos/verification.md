# 首轮图标验证

## 交付

- `index.html`：三个入选方向的比较页，包含 16、24、32、64、128px 与 38px 侧栏预览。
- `dir-1.html`、`dir-2.html`、`dir-3.html`：三个完整独立展示页。
- `thumbs.html`：六个真实初稿；另三稿以名字标注为备选。
- `assets/`：六份可编辑 SVG 与六张 1024×1024 PNG。入选图标分别为 `icon-a-copper`、`icon-b-signal`、`icon-e-forge`。
- `icon-comparison.png`、`dir-1.png`、`dir-2.png`、`dir-3.png`、`thumbs.png`：浏览器真实截图。`comparison-mobile.png`：390px 窄屏对照页。
- `refs/context-a.png`、`context-b.png`、`context-c.png`：在真实 Rscrcpy Vue 页面中临时替换 DOM 图片后截取的 38px 侧栏效果。源代码未改，浏览器已恢复。

## 已验证

- 用 rsvg-convert 真实导出 PNG；XML 与 PNG 头断言确认所有 SVG/PNG 尺寸一致，PNG 保留 alpha，字母均为路径、无字体依赖。
- 用 ego-browser 打开五个 HTML 页面并逐页截图、看图。1440px 下无横向溢出、无破图；390px 比较页无横向溢出、无破图。全部图片内嵌，不依赖外网字体或远程脚本。
- 实际查看三个方向的 16–128px 预览与真实页面中的 38px 品牌位置。C「锻造信号」在 16px 时更密，A/B 更适合小尺寸；32/38px 下三个方向均可辨。
- Python Playwright 未安装，技能原版 `design_lint.py check` 与 `ref_board.py` 启动后报告缺少依赖。参考采集改用 ego-browser；设计体检复用技能原始 `COLLECT_JS`，在真实浏览器中收集事实，再用原始 `judge()` 检查：五页均无红灯、无黄灯。没有把跳过的 CLI 检查报告为成功。
- 图标方向以实际轮廓区分：屏幕加 r、广播构成 R、齿轮融合广播。没有把统一展示板的网格或字体作为设计方向差异。
- 首轮制作时，产品代码与 `src-tauri/icons/` 无变化；原有子模块、AGENTS.md、Git 忽略文件的用户修改均保留。

## 方向确认后的落地

用户已选择「用 A 吧」，选择原话与展示路径见 `direction-approved.md`。

- 将 A 的 SVG 原样保存在 `src-tauri/icons/icon.svg`，使用项目已安装的 Tauri CLI 导出正式 `icon.png`、`icon.icns`、`icon.ico`，复用现有打包配置与侧栏引用。
- PNG 为 512×512 RGBA；ICO 包含 16、24、32、48、64、256px 六档 RGBA 图片；ICNS 经 macOS `iconutil` 解包，确认包含 1024px 图层。
- 断言确认正式 SVG 与选定初稿一致；Vite 构建产物中的 PNG 与正式 PNG 字节一致。
- `pnpm tauri build --bundles app` 通过，生成 `src-tauri/target/release/bundle/macos/Rscrcpy.app`。前端仅报告已有体积警告。
- 同步更新同目录的 `Rscrcpy_0.1.0_macos_arm64.zip`。核对 Info.plist 指定图标、应用包图标、ZIP 内图标与正式 ICNS 字节一致；ZIP 完整性检查通过。
- `git diff --check` 通过。

未运行 Windows / Linux 实机显示检查、设备测试或启动桌面应用；本次修改为品牌资产替换，无设备逻辑变化。
