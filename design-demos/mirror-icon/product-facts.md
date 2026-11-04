# 事实与接入位置

2026-11-04，本地仓库与 adb 实查：

- 主程序 Rscrcpy 是 Rust + Tauri 2；主图标已替换为铜橙 r。
- `adb devices -l`：三星 SM_X205C，序列号 `R9JT400GJYH`，USB 已授权在线。
- 普通投屏及应用独立投屏共用 `backend.rs::spawn_session`。
- 录屏预览使用 `backend/recording.rs::start_recording`，通过 PTY 启动 scrcpy。
- 两处目前只在使用内置工具时设置 `SCRCPY_ICON_PATH=tools/scrcpy.png`。
- `scripts/prepare-tools.mjs` 每次从原版资源复制 `scrcpy.png`，所以仅手工替换构建目录会在下次准备工具时丢失。

本次不引入外部产品版本或规格断言；项目实现以本地源代码、设备状态和已批准品牌资产为依据。
