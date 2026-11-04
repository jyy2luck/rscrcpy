# Rscrcpy 项目约定

本文件只作用于 Rscrcpy 仓库。同级 `../escrcpy/` 是原版参考项目，修改实现时以本仓库为目标。

## 界面设计技能

涉及界面原型、视觉方案、排版、配色、动效设计或设计评审时，先阅读并使用 [huashu-design](.agents/skills/huashu-design/SKILL.md)。普通 Rust 后端修复、设备协议和构建任务不需要加载此技能。

技能用于设计探索与评审；实际产品实现沿用 Rust + Tauri 2 + Vue 3 + Element Plus，复用现有组件、真实设备状态和 Rscrcpy 品牌资产。HTML／React 示例作为设计参考，落地到现有 Vue 组件；原型放在 `design-demos/` 中。设计方向的确认遵循技能说明及用户在当前会话中的明确授权。

运行技能脚本时，工作目录设为 Rscrcpy 仓库根目录，并设置 `HUASHU_DESIGN_HOME` 为该根目录下的 `.huashu-design/`。例如：

```sh
export HUASHU_DESIGN_HOME="$PWD/.huashu-design"
python3 .agents/skills/huashu-design/scripts/learn.py Rscrcpy
python3 .agents/skills/huashu-design/scripts/design_lint.py ledger
python3 .agents/skills/huashu-design/scripts/capabilities.py
```

这样偏好与外观记录只保存在本项目内，`.huashu-design/` 已加入 Git 忽略。

技能来源为 https://github.com/alchaincyf/huashu-design，以 Git 子模块固定版本，保留完整的 `references/`、`assets/`、`scripts/` 和 `demos/`。新克隆仓库后先执行：

```sh
git submodule update --init .agents/skills/huashu-design
```
