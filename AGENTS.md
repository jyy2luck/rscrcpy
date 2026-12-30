# Rscrcpy 项目约定

本文件只作用于 Rscrcpy 仓库。同级 `../escrcpy/` 是原版参考项目，修改实现时以本仓库为目标。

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

## CPUI 迁移约定

- 打开 `main` 分支的原界面，按相同窗口尺寸、主题、数据逐页对比布局与交互。对照对应 Vue 组件和调用链，核对入口、加载、空状态、错误提示、确认与取消。已迁移的页面同样复查。
- 当前产品采用纯 Rust + CPUI。所有正式桌面界面必须落在 CPUI，产品名保持 `Rscrcpy`。
- 遇到差异先查锁定版本的 CPUI 组件、示例和源码。有匹配组件就直接使用，发现既有手写替代实现就换掉。禁止自行绘制或拼装已有通用控件，例如用按钮组模拟标签页、用循环布局模拟表格或自行管理弹层。CPUI 缺少专用能力时，复用成熟库处理领域逻辑，用 CPUI 组件呈现，并说明能力边界。
- 每完成一个页面，至少核对默认状态、空状态、错误状态、加载状态和主要操作路径，并用现有 Rust 测试或真机验证能验证的部分。
- 迁移清单必须覆盖 `main` 中的页面、子组件、后端命令和资源引用。删除 Vue/Tauri 后，更新对应文档、脚本、测试和打包入口。
