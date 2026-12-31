# MaaXXL 开发与验收指南

[返回使用说明](../README.md) · [逐步执行计划](PLAN.md) · [窗口测试](../tests/windows_preview.py)

## 当前界面与入口

MaaXXL 是无命令行参数的 Windows x64 桌面程序。当前界面只有「日常」「设置」两个标签：第一行是标识、**MaaXXL** 标题和右上角的 **「运行任务」** 主按钮；第二行是标签页；「日常」为任务列表、任务设置、运行日志三栏，「设置」保留连接设置与使用说明，右侧日志常驻。「日常」已包含 8 个任务槽位，只有「登录」已接入执行。

旧版「识别」页、`--demo`、`--offline`、离线 PNG 预览、模板加载和框选定位入口已从窗口移除。图像识别内核（`src/inspect.rs`）与合成样例保留给后续模块和 Rust 集成测试使用，程序启动时不再读取命令行参数。

「运行任务」始终显示在标题栏右上角（在「设置」页和浏览未接入任务时也可见，但为禁用样式）。它只在同时满足以下条件时启用：当前在「日常」页、焦点在「登录」任务、左侧「登录」已勾选、已明确选择状态为 `device` 的设备、没有在途请求。

## 不接设备先看界面

1. 在交付目录运行 `.\dist\MaaXXL.exe`，无需任何参数。启动后默认显示「日常」页，日志记录启动时间，任务列表仅“登录”可勾选。
2. 未选择模拟器时设备列表为空，中间显示“未发现设备，点击“刷新”重试”，右上角「运行任务」禁用；点击公会、培欲等其他任务可在中栏查看待开发计划说明，不向设备发送操作。
3. 点击「设置」可看到连接设置与使用说明；两个页面共用同一套 ADB 路径、端口和连接控件，任务勾选与焦点保持不变，日志在右侧持续记录。
4. 关闭程序不会修改游戏或保存设备截图。本机真实使用步骤见 [README](../README.md)。

## 当前版本做到了什么

| 能力 | 已验证的证据 | 仍需验证 |
| --- | --- | --- |
| Windows 原生程序 | 从 release 构建实际运行窗口测试：`tests/windows_preview.py` 17 项全部 PASS，退出码 0；PE 检查为 Windows x64（AMD64 / PE32+） | 不同 DPI、字体缩放与真实桌面人工验收 |
| 原创「静序」界面 | 标题与标签分行、无顶栏状态小字/任务栏提示框/设置副标题、右上角常驻「运行任务」主按钮；自绘按钮保留原生 BUTTON / EDIT / LISTBOX / STATIC 句柄、控件 ID 与 WS_TABSTOP；三栏布局在 1184×761、最小 1080×700 与 1400×900 下无重叠、不越界 | 各设备真实桌面上的观感与高对比度检查 |
| 设备连接 | 隔离的模拟 ADB 返回四台设备：离线、未授权、Android 9 均被拒绝并禁用运行；选择设备自动更新端口，手动端口 16384 连接成功，非法端口和空列表有独立提示；ADB 路径编辑会失效设备列表，文件对话框可用 | MuMu 不同版本、真实多开与断线恢复 |
| 登录（模拟 + 早先真机单次） | `login::tests` 9 项：标题/大厅模板解码与空帧拒绝、RMS 区域匹配、更新确认上下文与可点击按钮判定、平台会员表单/滑块验证/已登入提示识别，以及点击 `TAP TO START` 一次进入大厅、更新确认后进入大厅、平台会员表单报错暂停的模拟流程。窗口测试覆盖等待标题、进入大厅与平台会员表单报错暂停；早先真实 MuMu 冷启动 27.7 秒到达稳定标题封面并停止，未点击 `TAP TO START`、未进入大厅 | 新流程在真实设备上的端到端复核；更新弹窗、平台会员表单真机样本和其他版本/机型；大厅仍可能出现的公告/签到弹窗处理尚未实现 |
| 其余 7 个模块 | 仅在「日常」任务列表中显示「待开发」并可查看计划说明，不发送操作 | 公会、培欲、出击、打工、召唤、任务、市集的页面资料、识别与操作均未开始 |

当前登录流程：核对 Android API ≥ 29，用 `monkey` 冷启动 `com.nightfun.xxlwoofia`，每 350 ms 截图，最长等待 120 秒；只有标题徽标、`TAP TO START` 文本和干净角标三处模板 RMS 均 ≤ 40 才判定到达稳定标题封面。在点击开始前，仅在界面转储同时存在「更新 / 新版本」上下文且按钮 clickable 为「确认 / 确认更新 / 确定」时才点击，最多 4 次。到达稳定封面后点击一次 `TAP TO START`（540,1765），等待大厅市场区域模板 RMS ≤ 25。每次界面转储先检查阻断提示：出现「平台会员登录」表单、滑块验证「拖动拼图至空缺内完成验证」或「已登入，如需更换账号请先登出。」提示时，直接以明确错误结束并暂停，不点击登录、注册、访客登录、验证或确认按钮。

## 识别内核与模板（当前未接入窗口）

`src/inspect.rs` 仍保留每日任务模板格式供后续模块复用：每个模板目录描述一种中文字形（`zh-Hans` / `zh-Hant`）、一个页面（`daily` / `login`）和一组布局。`profile.json` 字段包括 `canvas`、两处互不重叠的 `anchors`、1 至 12 个单帧可见 `buttons` 槽位，以及可选的 `states` 数组（取值 `claimable`、`claimed`、`incomplete`、`paid`）。省略 `states` 时要求四类按钮图全齐；显式声明实际存在的状态时只加载并判定这些状态。模板图片按对应区域裁剪，输入 PNG 不超过 128 MB 和 3200 万像素，宽度缩放在 0.5 至 3 倍之间。

判定方法：按像素中心投影区域，比较 RGB 均方根误差与局部 8×8 区块误差；页面标记不超过 0.075，按钮取最低误差且需与次低误差保持分离，否则该行无法判断。这些阈值只在合成样本上验证，不代表真实游戏准确率。窗口当前不提供加载模板或查看结果行入口，后续接入新模块时应重新设计展示与验收。

`dist\demo` 中保留的简中/繁中合成图是测试素材，不是真实 XXL 画面，也不由当前程序界面加载。

## 代码从哪里读

| 文件 | 入口与职责 |
| --- | --- |
| [src/main.rs](../src/main.rs) | Windows GUI 入口与启动错误提示（`#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`）。 |
| [src/ui.rs](../src/ui.rs) | 主窗口与控件。`place_topbar` 放置独立标题行、标签行和右上角「运行任务」；`Geometry` 计算三栏与设置布局；`apply_visibility` 只控制可见性，`enable_actions` 按标签、任务焦点、勾选、设备状态和是否空闲启用按钮；`paint_surface`/`draw_*` 负责双缓冲背景与 owner-draw 外观；`start`/`poll` 在窗口线程收发后台请求。 |
| [src/adb.rs](../src/adb.rs) | `find_adb` 尝试 SDK、MuMu 与 PATH；过滤本机序列号、连接回环端口、诊断系统属性、`capture` 截图、`launch`/`dump_ui`/`tap` 供登录流程使用。 |
| [src/login.rs](../src/login.rs) | 登录流程：标题模板匹配 `title_ready`、大厅模板匹配 `lobby_ready`、阻断提示识别 `blocking_login_prompt`、更新确认定位 `update_confirm_point`、点击 `TAP TO START` 并轮询。 |
| [src/ports.rs](../src/ports.rs) | 读取已注册 MuMu 实例的本机端口，只接受已启动且公开回环端口的实例。 |
| [src/inspect.rs](../src/inspect.rs) | PNG 解码、模板加载与每日任务逐行判定（当前窗口不使用）。 |
| [src/tests.rs](../src/tests.rs) · [tests/inspection.rs](../tests/inspection.rs) | 模拟 ADB 行为与识别内核的单元/集成测试。 |
| [tests/windows_preview.py](../tests/windows_preview.py) · [tests/mock_adb.cs](../tests/mock_adb.cs) | 隔离启动 release EXE，用编译的模拟 ADB 和合成的标题/大厅素材做 17 项窗口端到端检查；Python 与 C# 仅用于测试。 |

## 开发者怎样复跑验收

先按 [README 的构建步骤](../README.md#从源码构建) 生成 `target\release\maa-xxl.exe`，把文件复制为 `dist\MaaXXL.exe` 并校验哈希。关闭旧版本后运行以下命令（需要交互式 Windows 桌面、64 位 Python 3、Pillow 与 .NET Framework 64 位 C# 编译器）。测试会用隔离的模拟 ADB 启动程序并把截图写入 `local\preview-check\rust-native`。

```powershell
$env:PYTHONUTF8 = '1'
& 'C:\Users\34455\AppData\Local\Programs\Python\Python312\python.exe' tests\windows_preview.py dist\MaaXXL.exe
if ($LASTEXITCODE -ne 0) { throw '窗口验收未通过' }
Get-Content -Encoding utf8 local/preview-check/rust-native/suite.json
Get-FileHash dist\MaaXXL.exe -Algorithm SHA256
```

- Rust 单元测试 28 项（含登录模块 9 项）、集成测试 9 项。`cargo fmt --all -- --check`、`cargo clippy --offline --locked --all-targets -- -D warnings` 与 `cargo test --offline --locked` 均需通过。
- 窗口脚本输出应包含 `ALL 17 CHECKS PASSED`，退出码为 0；`suite.json` 中 `tests` 为 17，`skipped`、`failures`、`errors` 均为 0，且 `exe_sha256` 与 `Get-FileHash` 一致。
- 窗口检查覆盖：X64 PE 检查、启动文案与被移除控件、原生控件语义、三栏几何、任务勾选与焦点、设置页共享控件和常驻日志、模拟设备刷新与四态诊断、登录等待与点击 `TAP TO START` 一次进入大厅、更新弹窗确认一次后进入大厅、平台会员表单报错暂停、端口连接与非法端口、空设备提示、ADB 路径编辑与文件对话框、最小/宽窗口缩放、空刷新恢复、进程干净退出。
- 脚本只操作它自己启动的窗口和隔离的模拟 ADB；模拟端口不能当作真实设备配置。普通运行不会自动保存设备截图。

### 可选的本机复核

有原始参考目录时可运行 `cargo run --offline --locked --example check_reference`，只在内存中读取三张参考图并输出尺寸与拒绝原因；普通构建和测试不依赖这些私有文件。真实设备只读取图可用 `cargo run --offline --locked --example check_mumu -- "<MuMu安装目录>\nx_main\adb.exe" <实例编号>`，仅当目标唯一且编号相符时输出编号、API、尺寸与设备核验情况。

## 下一阶段

1. **复核并续做登录流程**：当前模拟流程已能从稳定标题封面点击 `TAP TO START` 并在识别到大厅后完成，遇到平台会员登录表单/滑块验证/已登入提示会报错暂停；需先在真实设备上复核该流程，再确认公告/签到等弹窗处理与大厅后的动作。每个新动作前后截图核验，未知弹窗停止并报告。
2. **逐模块扩展**：用户确认的顺序是 登录 → 公会 → 培欲 → 出击 → 打工 → 召唤 → 任务 → 市集；每个模块的具体动作、每日次数与资源规则由用户单独说明，不套用未确认的策略，不修改存档或绕过游戏校验。
3. **独立验收**：新模块在模拟替身通过后再做真实设备小范围验证；未执行的步骤不得记为已完成。
