# MaaXXL 开工入口

每次收到用户消息先核对 Git 根目录、分支和工作区状态。每项任务开始前，所有 Agent 都必须打开并通读当前工作树的 [开工目录](docs/agents/README.md)，按其中的顺序读完必读文件和相关专题，再开始分析、改动或验收。主会话、新会话、子 Agent、只读审查者、独立验收者和接手者都要亲自读取。

从子目录启动时，按 Git 根目录解析上述路径。派工或交接时明确传递 `docs/agents/README.md` 和任务范围。必读文件缺失时按同一仓库的 `main` 核对，仍无法读取就说明缺失项，先暂停受影响的工作。

用户最新明确指令优先，随后依次遵循[统一开发守则](docs/AGENT_DEVELOPMENT_GUIDELINES.md)、[项目注意事项](docs/agents/CHECKLIST.md)和[团队规则](docs/agents/TEAM.md)。阅读文档不增加授权。
