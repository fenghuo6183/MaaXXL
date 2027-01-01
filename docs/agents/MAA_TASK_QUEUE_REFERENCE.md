# MAA 如何编排任务，MaaXXL 可以借鉴什么

这份笔记对照 MAA 的 WPF 源码与 MaaXXL 的 Windows 实现。当前实现已接入复选框、设置焦点与任务顺序的分离，以及上移/下移和本机顺序持久化。排序使用 ↑ 和 ↓，拖放、「仅运行此项」和「从这里开始」仍是参考建议。

## 一次日常运行

假设列表按顺序显示「登录、公会、市集」，只勾选「登录、市集」。点「公会」看设置时，运行范围仍是「登录、市集」。空闲时把「市集」拖到「公会」之前，再勾选「公会」，下次运行顺序就应是「登录、市集、公会」。

这个例子体现了 MAA 的三个独立操作。行上正在查看的设置、是否参加本轮和所在位置，分别由不同的状态决定。

| 用户动作 | MAA 源码中的行为 | 对 MaaXXL 的建议 |
| --- | --- | --- |
| 点击任务或切换设置 | 设置单选项绑定 `EnableSetting`，复选框单独绑定 `IsEnable`。[任务行](https://github.com/MaaAssistantArknights/MaaAssistantArknights/blob/88e654690eace45535588fba9efd904277d7384a/src/MaaWpfGui/Views/UI/TaskQueueView.xaml#L125-L226) | MaaXXL 现在用每行「设置」按钮查看参数，左侧复选框才改变执行范围。 |
| 调整顺序 | 列表支持拖放，移动时调用 `TaskQueue.Move` 并更新索引。[列表](https://github.com/MaaAssistantArknights/MaaAssistantArknights/blob/88e654690eace45535588fba9efd904277d7384a/src/MaaWpfGui/Views/UI/TaskQueueView.xaml#L71-L83)与[移动处理](https://github.com/MaaAssistantArknights/MaaAssistantArknights/blob/88e654690eace45535588fba9efd904277d7384a/src/MaaWpfGui/ViewModels/UI/TaskQueueViewModel.cs#L155-L181) | MaaXXL 现在用标题右侧 ↑ / ↓ 修改实际执行列表，并保存到 `%LOCALAPPDATA%\MaaXXL\task-order.txt`。拖放仍未接入。 |
| 只运行一次 | 临时启用这一项，单独启动后还原原有勾选。[单次运行](https://github.com/MaaAssistantArknights/MaaAssistantArknights/blob/88e654690eace45535588fba9efd904277d7384a/src/MaaWpfGui/ViewModels/UI/TaskQueueViewModel.cs#L2014-L2044) | 用于单步检查。沿用资源确认和前置条件，结束后保持原计划。 |
| 从这里开始 | 从当前索引截取后续列表，再交给统一的执行流程。被禁用的任务仍会被跳过。[截取队列](https://github.com/MaaAssistantArknights/MaaAssistantArknights/blob/88e654690eace45535588fba9efd904277d7384a/src/MaaWpfGui/ViewModels/UI/TaskQueueViewModel.cs#L2047-L2063) | 明确显示即将执行的任务，避免把上次已完成的消耗操作重跑一遍。 |
| 开始运行 | 按序检查启用状态并准备任务。序列化出错时标记出错行，整轮不启动。没有有效任务时也不启动。[准备与启动](https://github.com/MaaAssistantArknights/MaaAssistantArknights/blob/88e654690eace45535588fba9efd904277d7384a/src/MaaWpfGui/ViewModels/UI/TaskQueueViewModel.cs#L2650-L2742) | 一次确认本轮队列和参数。运行中锁定勾选和顺序，允许查看设置、查看日志和停止。 |
| 查看进展 | 行状态区分进行中、已完成、出错、已跳过。运行和停止各有独立命令。[行状态](https://github.com/MaaAssistantArknights/MaaAssistantArknights/blob/88e654690eace45535588fba9efd904277d7384a/src/MaaWpfGui/Views/UI/TaskQueueView.xaml#L88-L110)与[运行控制](https://github.com/MaaAssistantArknights/MaaAssistantArknights/blob/88e654690eace45535588fba9efd904277d7384a/src/MaaWpfGui/Views/UI/TaskQueueView.xaml#L540-L582) | 用图标和文字给出每行结果。右侧日志保留时间、失败原因和未执行项。 |

## MaaXXL 当前实现

[任务顺序](../../src/queue_order.rs)按任务编号保存。左侧方框决定本轮范围，点击任务名或「设置」决定中间面板显示哪一项。移动当前项不会修改任何勾选或参数。底栏预览和[执行队列](../../src/ui.rs)共用 `checked_tasks`。未接入任务可以查看说明，不能勾选。

## 已覆盖的窗口用例

[Windows 窗口测试](../../tests/windows_preview.py)使用真实发行版 EXE 和隔离的模拟 ADB。以下结果不涉及游戏账号或真实资源。

1. 勾选任务与打开设置互不影响。首尾禁用越界移动，键盘 Tab 次序跟随列表。清空后运行按钮禁用，重新勾选可用项后恢复。
2. 把市集调到打工之前并重启。付费选项默认关闭。勾选打工和市集，再查看未勾选的任务，底栏预览、启动记录和完成记录均为市集 → 打工。
3. 出击关卡参数随任务保留，参数无效时整批不启动。运行期间锁定勾选、排序与资源选项，仍可查看设置。
4. 默认顺序下连续执行公会 → 任务 → 市集。将市集移到公会前，另起一轮模拟登录失败，日志按新顺序列出未执行的市集、公会。
5. 损坏的顺序文件会回退到默认值。模拟写入失败时列表保持原样，恢复写入后再次移动可保存。

参考来源为 MaaAssistantArknights 仓库的 `dev-v2` 分支快照 `88e654690eac`。上游 WPF 源码标明许可为 AGPL-3.0-only。以上为源码行为分析及本项目建议，未复制上游实现或素材。
