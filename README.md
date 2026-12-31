# MaaXXL · 本机 MuMu 自动化

这是用 Rust 编写的 Windows x64 桌面程序，面向本机 MuMu 模拟器。界面采用原创「静序」布局：第一行是独立的标题栏（左侧标识与 **MaaXXL** 标题，右上角是主操作按钮 **「运行任务」**）；第二行是 **「日常」「设置」** 标签；「日常」页为三栏结构——左侧任务列表、中间任务设置、右侧运行日志；「设置」页保留连接设置与使用说明，右侧日志持续可用。当前唯一接入执行的自动化模块是 **登录**（启动 XXL，停在稳定标题封面 `TAP TO START`）；不会点击开始、不会进入大厅，其余模块为待开发占位，也不会自动领奖、定时运行或保存设备截图。

旧版「识别」页以及 `--demo`、`--offline` 命令行入口已移除；当前程序不使用命令行参数。图像识别内核（`src/inspect.rs`）与合成示例仍保留在代码与测试中，作为后续模块的基础，但窗口不再提供离线 PNG 预览或模板加载入口。界面中重复的顶栏状态小字、任务栏底部提示框以及设置页副标题均已删除，保持层级简洁。

[开发与验收指南](docs/DEVELOPMENT.md) · [逐步执行计划](docs/PLAN.md) · [原始设计草案](docs/ROADMAP.md)

## 界面说明

- **标题栏与标签**：第一行左侧为标识与「MaaXXL」标题，右上角为「运行任务」主按钮；第二行独立放置「日常」「设置」两个标签，下方以细分隔线隔开内容区。
- **日常 · 任务列表**：8 个任务依次为 登录、公会、培欲、出击、打工、召唤、任务、市集。只有「登录」已接入且默认勾选；其余 7 项置灰并标注「待开发」。「全选」只会勾选可执行任务（当前仅登录），「清空」清除勾选；取消登录勾选后「运行任务」禁用。点击任一任务可在中间查看说明；未接入任务只显示计划步骤预览，不发送任何操作。
- **日常 · 任务设置**：选中「登录」时显示该任务的说明、执行设备列表、ADB 路径与「浏览…」、本机端口与「连接端口 / 刷新 / 诊断」以及底部状态「停在此画面：TAP TO START」。只有同时满足 **当前在「日常」页、焦点在「登录」任务、登录已勾选、已明确选择状态为 `device` 的设备、没有在途请求** 时，右上角「运行任务」才会启用；其余情况按钮始终可见但为浅绿禁用状态（在「设置」页或浏览未接入任务时同样保持可见、不可点击）。
- **运行日志**：右侧常驻，按本地时间记录刷新、选择、诊断、执行与错误，跨标签保留，可用「清空日志」清除。
- **设置**：卡片显示「连接设置」「使用说明」以及同一套 ADB 路径、端口、连接、刷新、诊断控件；不显示任务列表或执行设备列表。右上角「运行任务」保持可见但禁用。

界面使用原生 Win32 控件句柄（BUTTON / EDIT / LISTBOX / STATIC）和自绘外观，保留 Tab 顺序与键盘操作。默认窗口 1184×761，最小 1080×700。

## 连接模拟器并执行登录

1. 先启动目标 MuMu 实例并等安卓桌面出现，再双击 `dist\MaaXXL.exe`（或在交付目录运行 `.\dist\MaaXXL.exe`）。
2. 核对「ADB 路径」。通常会自动填入本机 MuMu 自带的 `adb.exe`；为空或不对时点「浏览…」选择你信任的本机 ADB。也可在「设置」页修改，两个页面共用同一路径。
3. 点「刷新」。使用已注册的 MuMu ADB 时，程序会匹配正在运行的本机实例；多开时点设备列表中的目标行，端口会自动跟随。未匹配时可手动填写模拟器显示的 1–65535 端口，再点「连接端口」扫描本机回环端口。列表为空或 ADB 路径改变后需重新刷新。
4. 明确选中目标设备（即使只有一台也要选中）。可点「诊断」确认状态为 `device`、Android API 至少 29；未授权、离线或版本过低的设备会在日志中说明原因并禁用执行。
5. 保持左侧「登录」已勾选，并点击「登录」任务让中间区域回到任务设置，再点右上角「运行任务」。执行中相关控件短暂禁用，完成后恢复。

登录流程会检查 Android API ≥ 29，用 `monkey` 拉起 `com.nightfun.xxlwoofia`，每 350 ms 截图一次，最长等待 120 秒。只有标题徽标、`TAP TO START` 文本与干净角标三处模板同时满足 RMS ≤ 40 才判定到达稳定封面；开场动画阶段不会提前返回。等待期间，只有界面转储同时证明存在「更新 / 新版本」上下文且按钮可点击地写着「确认 / 确认更新 / 确定」时才点击确认，最多 4 次。程序不会点击 `TAP TO START`，完成后在日志记录用时和更新确认点击次数。

**验证边界**：当前新布局（含标题/标签分行与常驻「运行任务」按钮）已通过 16 项窗口自动化检查（使用隔离的模拟 ADB，覆盖设备刷新、选择、诊断、登录、更新确认、布局缩放与退出），Rust 单元测试 23 项、集成测试 9 项。登录模块在旧界面上曾对真实 MuMu 完成一次 27.7 秒冷启动到稳定封面且未进入大厅；新三栏界面尚未重新做真实设备端到端复核，模板匹配也未验证所有游戏版本与机型。

## 从源码构建

以下命令在含 `Cargo.toml` 的源码目录 `local\maa-studio` 中运行。本机共享工具链在工作区根目录（当前为 `..\..`）的 `local\rust` 与 `local\cargo`；若工具链安装在其他位置，改成实际路径即可。已安装的 x64 GNU 版 Rust 主机目标为 `x86_64-pc-windows-gnu`，因此不需要额外设置构建目标。

```powershell
$source = $PWD
$tools = (Resolve-Path ..\..).Path
$env:PATH = "$tools\local\rust\bin;$env:PATH"
$env:CARGO_HOME = "$tools\local\cargo"
$env:CARGO_TARGET_DIR = "$source\target"
cargo fmt --all -- --check
if ($LASTEXITCODE -ne 0) { throw '格式检查失败' }
cargo clippy --offline --locked --all-targets -- -D warnings
if ($LASTEXITCODE -ne 0) { throw '静态检查失败' }
cargo test --offline --locked
if ($LASTEXITCODE -ne 0) { throw '测试失败' }
cargo build --release --offline --locked
if ($LASTEXITCODE -ne 0) { throw '构建失败' }
New-Item -ItemType Directory -Path dist -Force | Out-Null
$built = Join-Path $env:CARGO_TARGET_DIR 'release\maa-xxl.exe'
Copy-Item -LiteralPath $built -Destination dist\MaaXXL.exe -Force
if ((Get-FileHash $built).Hash -ne (Get-FileHash dist\MaaXXL.exe).Hash) { throw '程序校验失败' }
```

仅首次获取锁定依赖时需要省略 `--offline`。若本机 Rust 主机目标不同，可设置 `CARGO_BUILD_TARGET=x86_64-pc-windows-gnu`，产物会位于 `target\x86_64-pc-windows-gnu\release\maa-xxl.exe`。本机的 `local`、`dist` 与 `target` 不入库。构建后按[开发者验收步骤](docs/DEVELOPMENT.md#开发者怎样复跑验收)运行窗口测试并核对 `suite.json`。
