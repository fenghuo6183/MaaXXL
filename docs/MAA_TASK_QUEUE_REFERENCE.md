# MAA 如何编排任务，MaaXXL 可以借鉴什么

这份笔记对照 MAA 的 WPF 源码与 MaaXXL 的 Windows 实现。建议部分尚未接入界面，也没有操作模拟器。

## 一次日常运行

假设列表按顺序显示「登录、公会、市集」，只勾选「登录、市集」。点「公会」看设置时，运行范围仍是「登录、市集」。空闲时把「市集」拖到「公会」之前，再勾选「公会」，下次运行顺序就应是「登录、市集、公会」。

这个例子体现了 MAA 的三个独立操作。行上正在查看的设置、是否参加本轮和所在位置，分别由不同的状态决定。

| 用户动作 | MAA 源码中的行为 | 对 MaaXXL 的建议 |
| --- | --- | --- |
| 点击任务或切换设置 | 设置单选项绑定 `EnableSetting`，复选框单独绑定 `IsEnable`。[任务行](https://github.com/MaaAssistantArknights/MaaAssistantArknights/blob/88e654690eace45535588fba9efd904277d7384a/src/MaaWpfGui/Views/UI/TaskQueueView.xaml#L125-L226) | 点击行或齿轮只查看参数。点击复选框才改变执行范围。 |
| 调整顺序 | 列表支持拖放，移动时调用 `TaskQueue.Move` 并更新索引。[列表](https://github.com/MaaAssistantArknights/MaaAssistantArknights/blob/88e654690eace45535588fba9efd904277d7384a/src/MaaWpfGui/Views/UI/TaskQueueView.xaml#L71-L83)与[移动处理](https://github.com/MaaAssistantArknights/MaaAssistantArknights/blob/88e654690eace45535588fba9efd904277d7384a/src/MaaWpfGui/ViewModels/UI/TaskQueueViewModel.cs#L155-L181) | 拖动修改实际执行列表。保留键盘上移和下移操作。把参数绑定到任务，防止重排后配置错位。 |
| 只运行一次 | 临时启用这一项，单独启动后还原原有勾选。[单次运行](https://github.com/MaaAssistantArknights/MaaAssistantArknights/blob/88e654690eace45535588fba9efd904277d7384a/src/MaaWpfGui/ViewModels/UI/TaskQueueViewModel.cs#L2014-L2044) | 用于单步检查。沿用资源确认和前置条件，结束后保持原计划。 |
| 从这里开始 | 从当前索引截取后续列表，再交给统一的执行流程。被禁用的任务仍会被跳过。[截取队列](https://github.com/MaaAssistantArknights/MaaAssistantArknights/blob/88e654690eace45535588fba9efd904277d7384a/src/MaaWpfGui/ViewModels/UI/TaskQueueViewModel.cs#L2047-L2063) | 明确显示即将执行的任务，避免把上次已完成的消耗操作重跑一遍。 |
| 开始运行 | 按序检查启用状态并准备任务。序列化出错时标记出错行，整轮不启动。没有有效任务时也不启动。[准备与启动](https://github.com/MaaAssistantArknights/MaaAssistantArknights/blob/88e654690eace45535588fba9efd904277d7384a/src/MaaWpfGui/ViewModels/UI/TaskQueueViewModel.cs#L2650-L2742) | 一次确认本轮队列和参数。运行中锁定勾选和顺序，允许查看设置、查看日志和停止。 |
| 查看进展 | 行状态区分进行中、已完成、出错、已跳过。运行和停止各有独立命令。[行状态](https://github.com/MaaAssistantArknights/MaaAssistantArknights/blob/88e654690eace45535588fba9efd904277d7384a/src/MaaWpfGui/Views/UI/TaskQueueView.xaml#L88-L110)与[运行控制](https://github.com/MaaAssistantArknights/MaaAssistantArknights/blob/88e654690eace45535588fba9efd904277d7384a/src/MaaWpfGui/Views/UI/TaskQueueView.xaml#L540-L582) | 用图标和文字给出每行结果。右侧日志保留时间、失败原因和未执行项。 |

## MaaXXL 当前实现与优先级

在 MaaXXL 的 `ec6f446` 基线上，[任务收集与批量启动](../src/ui.rs#L3594-L3660) 按固定序列收集已勾选项，依次为登录、公会、任务、打工、香肠伯、召唤、市集、出击。[队列完成处理](../src/ui.rs#L4038-L4069) 在取消或失败时清除后续项，成功才取下一项。[设计稿](design/maaxxl-ui-style/README.md) 中的拖动演示尚不能改变真实执行顺序。

建议优先让任务列表和执行器共用一个有序列表。沿用左侧任务、中间设置、右侧日志。运行按钮下显示本轮实际任务数。列表重排与运行结果经核实后，再增加「仅运行此项」和「从这里开始」。保留现有的失败即停机制，禁止自动重试结果不明的购买、召唤或领取。

## 交互验收用例

1. 只勾选两项，打开第三项设置。运行预览仍然只有原先的两项，取消全部勾选后运行按钮禁用。
2. 在空闲时调整两项顺序，确认列表、重启后的顺序、预览与首条运行日志一致，参数仍归属原任务。
3. 仅运行未勾选的一项，结束或失败后原勾选保持不变。从未勾选项开始时，跳过它，执行后面已启用的任务。
4. 中途停止或制造一次可控失败，验证后续任务没有启动。界面分别标出失败、已取消及未执行的条目，停止处理期间不允许重复启动。

参考来源为 MaaAssistantArknights 仓库的 `dev-v2` 分支快照 `88e654690eac`。上游 WPF 源码标明许可为 AGPL-3.0-only。以上为源码行为分析及本项目建议，未复制上游实现或素材。
