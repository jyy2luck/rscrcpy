# Rscrcpy 图标的品牌依据

## 已有真实资产

原项目图标来源：`../../escrcpy/desktop/electron/resources/build/logo@1024x1024.png`。当前图标来源：`../src-tauri/icons/icon.png`。两者已实际打开比对。保留投屏波纹的可识别性，允许重构轮廓及色彩。

Rust 官方案例：https://rust-lang.org/static/images/rust-logo-blk.svg 。该真实标识仅用于研究 R 与机械齿轮的关联，不将它拼贴为新的产品图标。官方标识位于 `refs/rust-official.svg`。

LocalSend 与 Zed 的真实资产仅用于比较小尺寸软件标识的形状简化，不进入新图标。

## 构成约束

- 明确移除 Electron 的 e，用 r／R 表达 Rust 和 Rscrcpy。
- 投屏语义至少保留广播弧线、屏幕或它们的结构融合。
- 优先靠轮廓识别，颜色是辅助，避免多个小徽章。
- 首轮保留三种不同路线：传承式屏幕、字母与信号融合、齿轮与信号融合。
- 新色候选：铜橙 `#E66B3D`、炭灰 `#20272B`、瓷白 `#F8F9FA`；可保留原蓝绿作为传承对照，不把这些设为 UI 的全局改色。
- 使用路径绘制字母，图标不依赖系统字体。不在图标内部放项目全名。

## 使用场景

图标主源：1024×1024 SVG 与 PNG；透明外沿适配桌面。侧栏实际尺寸 38px。Windows、macOS 与 Linux 正式导出在方向选定后执行。

## 已选定的正式资源

用户选择 A「铜铸投屏」，原话见 `direction-approved.md`。正式可编辑源文件为 `../src-tauri/icons/icon.svg`，与初稿 `assets/icon-a-copper.svg` 保持一致。Tauri 图标工具生成 `icon.png`（512×512 RGBA）、`icon.icns` 和 `icon.ico`；高清 1024px PNG 仍保留于 `assets/icon-a-copper.png`。应用侧栏与 Linux 图标共用正式 PNG，macOS / Windows 使用相应系统格式。
