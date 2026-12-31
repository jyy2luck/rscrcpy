## Case 记录与执行

用户提出 case 时，先在对话中逐条编号，记录问题和预期效果，持续维护待处理清单。可以进行只读调研，分析原因和解决方案。用户明确说「开始」之前，不得修改代码或其他文件。

## 界面设计技能

涉及界面原型、视觉方案、排版、配色、动效设计或设计评审时，先阅读并使用 [huashu-design](.agents/skills/huashu-design/SKILL.md)。普通 Rust 后端修复、设备协议和构建任务不需要加载此技能。

技能用于设计探索与评审；实际产品实现使用 Rust + CPUI，复用真实设备状态和 Rscrcpy 品牌资产。HTML／React 示例只作为设计参考，正式界面落地到 CPUI；原型放在 `design-demos/` 中。设计方向的确认遵循技能说明及用户在当前会话中的明确授权。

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
