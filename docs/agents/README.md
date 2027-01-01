# MaaXXL 项目文档与开工须知

使用 MaaXXL 请看[使用说明](USAGE.md)，可直接跳到[首次使用](USAGE.md#第一次使用)、[多开和大小号](USAGE.md#多开和大小号)或[从源码构建](USAGE.md#从源码构建)。

## 每个 Agent 开工前必读

本目录适用于 MaaXXL 项目的所有 Agent。新会话、主会话、子 Agent、只读审查者、独立验收者和接手者都要亲自完成以下步骤。每次开始新任务、接手或切换工作树时重新读取。

1. 先核对 Git 根目录、分支、基线和已有改动。所有路径以当前工作树为准。通读[统一开发守则](../AGENT_DEVELOPMENT_GUIDELINES.md)和[项目注意事项](CHECKLIST.md)。
2. 按下表打开任务涉及的文档，核对当前代码、适用版本和验证条件。涉及团队口令、分工、权限或交接时读[团队规则](TEAM.md)。接手时还要读本任务的交接单和列出的关键文件。
3. 开工前明确本次交付、允许的操作、受影响的文件和验收方法。派工或交接时把 `docs/agents/README.md` 和相关专题路径一同交给下一位 Agent。每位接手者都要重新核对授权和在途操作。

必读文件缺失时，先核对仓库和分支。旧工作树可用 `git show main:docs/agents/README.md` 查阅目录，按同样方式读取必读文件，并核对版本差异。仍无法读取时，说明缺失路径并暂停受影响的工作。

## 按任务查资料

| 任务 | 从这里开始 |
| --- | --- |
| 项目规则、分工与交接 | [统一开发守则](../AGENT_DEVELOPMENT_GUIDELINES.md) · [项目注意事项](CHECKLIST.md) · [团队规则与接手流程](TEAM.md) |
| 功能现状、构建与测试 | [使用说明](USAGE.md) · [开发与验收指南](DEVELOPMENT.md) · [复跑验收](DEVELOPMENT.md#开发者怎样复跑验收) |
| 自动化、识别与点击 | [模块化点击](MODULAR_CLICK.md) · [登录弹窗](LOGIN_POPUPS.md) · [玩法说明弹窗](HELP_POPUPS.md) |
| 日常任务与队列 | [任务编排参考](MAA_TASK_QUEUE_REFERENCE.md) · [日常样本准备](DAILY_SAMPLES.md) · [合成图演练](DAILY_REHEARSAL.md) |
| 公会、培欲 | [公会流程与素材](GUILD.md) · [公会资料与离线验收](GUILD_OFFLINE_SPEC.md) · [培欲进度与复跑](CULTIVATION_PROGRESS.md) · [培育模块开发提示词](CULTIVATION_PROMPT.md) |
| 计划与设计沿革 | [逐步执行计划](PLAN.md) · [初始设计草案](ROADMAP.md) |
| 许可、署名与素材 | [项目许可](../../LICENSE) · [版权及出处](../../NOTICE) · [素材说明](USAGE.md#识别与素材) |

## 界面设计与审查

静态稿、提示词和审查记录保留了各自版本的设想。核对当前行为时以目标版本的实现和实测为准。

| 主题 | 资料 |
| --- | --- |
| 松岚 Pine Mist | [风格规范](design/maaxxl-ui-style/README.md) · [实现提示词](design/maaxxl-ui-style/PROMPT.md) · [设计令牌](design/maaxxl-ui-style/tokens.json) |
| 日常出击 | [方案对比](design/daily-sortie/README.md) · [制图说明](design/daily-sortie/PROMPT.md) · [经典 A 精修稿](design/daily-sortie/classic/README.md) · [精修约束](design/daily-sortie/classic/PROMPT.md) |
| Quiet MAA | [原型说明](design/quiet-maa/README.md) · [设计提示词](design/quiet-maa/PROMPT.md) |
| 极光雾境 | [工作台说明](design/aurora-glass/README.md) · [原型与提示词](design/aurora-glass/PROMPT.md) |
| 2027-01-01 界面审查 | [审查范围](reviews/ui-ux-20270101/README.md) · [交互](reviews/ui-ux-20270101/01-interaction.md) · [视觉](reviews/ui-ux-20270101/02-visual.md) · [验收清单](reviews/ui-ux-20270101/03-acceptance.md) · [复审提示词](reviews/ui-ux-20270101/04-prompts.md) |

## 维护这个目录

新增的项目 Markdown、注意事项和审查记录放在 `docs/agents/`，按主题保留配套文件，同步更新本页和引用。通用注意事项改 [CHECKLIST.md](CHECKLIST.md)，团队约定改 [TEAM.md](TEAM.md)。跨工作区共用的统一开发守则保留在原路径，只维护一份。

仓库保留[项目首页](../../README.md)及工具约定的启动入口，包括 [AGENTS.md](../../AGENTS.md)、[Claude Code](../../CLAUDE.md)、[Gemini CLI](../../GEMINI.md)、[Cline](../../.clinerules/00-maaxxl.md) 和 [GitHub Copilot](../../.github/copilot-instructions.md)。这些入口都指向本页。工具要求放在工作区根目录的临时交接单沿用原位置，不把本机任务记录或凭据收进文档。

将新增文档加入 Git 暂存区后，在仓库根目录运行 `python -X utf8 -B tests/check_agent_docs.py`，检查启动入口、已跟踪文档的目录覆盖和本地链接。检查通过只能说明文件可达。确认某个客户端是否加载了规则时，要看该客户端在新任务中实际读取的内容。
