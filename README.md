# MaaXXL · 本机截图与只读识别

这是用 Rust 编写的 Windows x64 桌面程序。可自动匹配 MuMu 端口、诊断设备、读取单张截图，或完全离线打开 PNG。选定模板后，程序先核对页面，再逐行显示可领、已领、未完成、付费或无法判断。不会登录、点击游戏、自动领奖或保存设备截图。

**目前只支持简体中文和繁体中文模板。** 窗口使用简体中文。随附的两套示例都是合成图，尚无经过真实 XXL 游戏画面验证的模板。缺少模板时仍可预览图片。屏幕上的判断不能证明奖励已领取。

[开发与验收指南](docs/DEVELOPMENT.md) · [后续设计草案](docs/ROADMAP.md)

## 先试中文示例

在项目根目录打开 PowerShell，运行 `.\dist\MaaXXL.exe --demo`。程序会直接显示简中示例，全程离线。也可以双击 `dist\MaaXXL.exe`，在普通窗口中点击任一示例按钮。

| 点击 | 右侧画面 | 左侧模板和页面 |
| --- | --- | --- |
| **简中示例** | 横屏“日常任务” | 合成示例 · 简体中文 · 日常任务 |
| **繁中示例** | 竖屏“登入獎勵” | 合成示例 · 繁体中文 · 登录奖励 |

1. 在两个示例之间切换。图片与模板会一起更换，预览会自动适应窗口。预览上方会一直显示图片来源、原始尺寸和文件名。左侧第 1 至 5 行应依次显示 **可领、已领、未完成、付费、无法判断**。最后一行模拟加载中。
2. 在左侧选一行，右侧会用青色和深色双框标出对应按钮。按 ↑ 或 ↓ 切换行，按 Esc 取消定位。第 5 行也能定位，方便查看无法判断的原因。按 Tab 可从列表进入完整报告，选中文字后按 Ctrl+C 复制。再按 Tab 可移到下一个控件，按 Shift+Tab 可返回列表。
3. 点 **简中示例**，再点 **打开 PNG…**，选择 `dist\demo\zh-Hans\wrong-page.png`。右上角的标记被遮住，五行结果应消失，左侧显示“无法判断 · 页面标记 2 不符”。
4. 换回同一页面的完整图片，或点 **加载模板…** 选择与画面对应的模板，即可重新识别。也可以再点示例按钮。更换图片或模板后需要重新选行。点 **移除模板** 会保留图片并清除判断和定位框。

## 离线打开 PNG

以下命令均不调用 ADB。第一条打开空白窗口，第二条直接打开繁中示例和对应模板。

```powershell
.\dist\MaaXXL.exe --offline
.\dist\MaaXXL.exe --offline .\dist\demo\zh-Hant\sample.png .\dist\demo\zh-Hant\profile.json
```

使用自己的图片时，如已加载示例，先点 **移除模板**，再点 **打开 PNG…**。如果同时打开的模板损坏或丢失，图片仍可预览。此时旧判断会清除。如有对应字形和页面的本机模板，点 **加载模板…** 选择 `profile.json`。程序按照模板匹配图像，不会自动识别文字或切换字形。详见[怎样准备本机模板](docs/DEVELOPMENT.md#怎样准备本机模板)。移动程序时请保留旁边的 `demo` 目录。

## 读取真实模拟器

1. 在离线窗口中看不到设备控件。要连接设备，请不带参数启动程序。启动目标模拟器并等到安卓桌面出现，不用进入游戏。
2. 双击 `dist\MaaXXL.exe`。核对自动填入的 **ADB 路径**。为空或不对时，点 **浏览…**，选择你信任的本机 `adb.exe`。
3. 使用已注册的 MuMu 自带 ADB 时，打开程序就会自动匹配正在运行的实例。先开了程序再启动模拟器，点 **刷新** 或按 F5 即可。单台会自动填入端口，多开时点目标行，端口会跟着切换。其他 ADB 会从已列出的本机地址提取端口。未匹配时仍可手填模拟器显示的端口数字，点 **连接端口**。无需开放远程访问。
4. 用鼠标或方向键明确选中目标行，核对序列号和端口。点 **诊断**，确认状态为 `device`，Android API 至少为 29。离线或未授权时，请按状态栏提示处理后刷新。
5. 点 **截图**。核对预览上方的设备号和尺寸，以及右侧画面。加载或移除模板不会改变这些信息。看左下方是否标明“设备截图”。可在截图前或之后加载本机模板，程序会重新判定。合成模板不用于设备截图。画面不会自动更新，再点一次可重新获取。

**原始尺寸** 按 1∶1 显示。选行后画面移到对应按钮。青色实线标出按钮边界，放不下的边用虚线标在预览区边缘。点 **适应窗口** 可保留选行并查看完整边框。按 Esc 取消定位，画面恢复居中。

**清空** 会移除画面并丢弃未完成的结果。刷新、修改 ADB 路径、连接端口、诊断或切换设备也会移除旧图。支持 Tab、方向键和 F5 刷新。

## 从源码构建

已有可执行文件时可以跳过。仅构建 Windows x64，以下命令使用 `x86_64-pc-windows-gnu` 工具链。在含 `Cargo.toml` 的源码目录打开 PowerShell。若本机离线工具链在其他位置，将 `$tools` 改为包含 `local\rust` 和 `local\cargo` 的目录。环境变量只影响本次进程。覆盖前请备份旧程序和 `dist\demo`，将旧样例移到单独的备份位置。

```powershell
$tools = $PWD
$env:PATH="$tools\local\rust\bin;$env:PATH"
$env:CARGO_HOME="$tools\local\cargo"
$env:CARGO_TARGET_DIR="$PWD\target"
$env:CARGO_BUILD_TARGET="x86_64-pc-windows-gnu"
cargo fmt --all -- --check
if ($LASTEXITCODE -ne 0) { throw '格式检查失败' }
cargo clippy --offline --locked --all-targets -- -D warnings
if ($LASTEXITCODE -ne 0) { throw '静态检查失败' }
cargo test --offline --locked
if ($LASTEXITCODE -ne 0) { throw '测试失败' }
cargo build --release --offline --locked
if ($LASTEXITCODE -ne 0) { throw '构建失败' }
New-Item -ItemType Directory -Path dist -Force | Out-Null
$built = "$env:CARGO_TARGET_DIR\$env:CARGO_BUILD_TARGET\release\maa-xxl.exe"
Copy-Item -LiteralPath $built -Destination dist\MaaXXL.exe -ErrorAction Stop
if ((Get-FileHash $built).Hash -ne (Get-FileHash dist\MaaXXL.exe).Hash) { throw '程序校验失败' }
# 构建示例包需要 Windows 字体、Python 3 和 Pillow
python -X utf8 -B tests/make_demo.py
if ($LASTEXITCODE -ne 0) { throw '生成中文示例失败' }
```

本机的 `local`、`dist` 和 `target` 均不入库。全新检出时使用已安装的 x64 GNU 版 Rust 和 Cargo，可跳过前三行工具路径设置，保留目标目录和架构设置。首次获取锁定依赖时省略 `--offline`。构建后按[开发者验收步骤](docs/DEVELOPMENT.md#开发者怎样复跑验收)检查程序架构和窗口功能。
