# 已核实的事实

核验日期：2026-11-04。

- Rscrcpy 是当前工作区的 Rust + Tauri 2 + Vue 3 应用；依据 `src-tauri/Cargo.toml`、`src-tauri/tauri.conf.json` 与 `package.json`，不依赖网络猜测本地项目事实。
- 原 Escrcpy 图标已直接打开核验：白色圆角底、蓝绿主体、投屏波纹、小写 e。e 代表 Electron 是用户提供的语义要求。
- `src/App.vue` 导入 `src-tauri/icons/icon.png`，侧栏以 38×38px 显示；Tauri 打包读取同目录 PNG、ICNS、ICO。
- Rust 官网 https://rust-lang.org/ 已打开核验，官方标识是齿轮加 R。已下载官方 SVG 到 `refs/rust-official.svg`，官网截图为 `refs/rust-official.png`。
- LocalSend 官网 https://localsend.org/ 已打开核验，图标是环绕中心的分段广播形态；官网下载标识和页面截图已保存在 `refs/`。
- Zed 官网 https://zed.dev/ 已打开核验，首字母被压缩成方形的几何线条标识；页面截图和实际页首 SVG 已保存在 `refs/`。
- 不声称新图标为 Rust 官方标志，也不把自选铜橙声明为官方标准色。

Python Playwright 未安装，参考板改用 ego-browser 对官网真实截图，随后直接看图；未假称运行成功 `ref_board.py`。
