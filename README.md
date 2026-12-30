# MaaXXL · 本机截图与只读识别

这是用 Rust 编写的 Windows 桌面程序。可自动匹配 MuMu 端口、诊断设备、读取单张截图，或完全离线打开 PNG。选定模板后，程序先核对页面，再逐行显示可领、已领、未完成、付费或无法判断。不会登录、点击游戏、自动领奖或保存设备截图。

**目前只支持简体中文和繁体中文模板。** 窗口使用简体中文。随附的两套示例都是合成图，尚无经过真实 XXL 游戏画面验证的模板。缺少模板时仍可预览图片。屏幕上的判断不能证明奖励已领取。

[开发与验收指南](docs/DEVELOPMENT.md) · [后续设计草案](docs/ROADMAP.md)

## 先试中文示例

在项目根目录打开 PowerShell，运行 `.\dist\MaaXXL.exe --demo`。程序会直接显示简中示例，全程离线。也可以双击 `dist\MaaXXL.exe`，在普通窗口中点击任一示例按钮。

| 点击 | 右侧画面 | 左侧模板和页面 |
| --- | --- | --- |
| **简中示例** | 横屏“日常任务” | 合成示例 · 简体中文 · 日常任务 |
| **繁中示例** | 竖屏“登入獎勵” | 合成示例 · 繁体中文 · 登录奖励 |

1. 在两个示例之间切换。图片与模板会一起更换，预览会自动适应窗口。预览上方会一直显示图片来源、原始尺寸和文件名。左侧第 1 至 5 行应依次显示 **可领、已领、未完成、付费、无法判断**。最后一行模拟加载中。
2. 点 **简中示例**，再点 **打开 PNG…**，选择 `dist\demo\zh-Hans\wrong-page.png`。右上角的标记被遮住，五行结果应消失，左侧显示“无法判断 · 页面标记 2 不符”。
3. 再点示例按钮可恢复画面和判断。点 **移除模板** 会保留图片并清除判断。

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

**原始尺寸** 按 1∶1 居中显示，超出窗口的部分会被裁切。点 **适应窗口** 可看全图。**清空** 会移除画面并丢弃未完成的结果。刷新、修改 ADB 路径、连接端口、诊断或切换设备也会移除旧图。支持 Tab、方向键和 F5 刷新。

## 从源码构建

已有可执行文件时可以跳过。本机工作区已备好离线工具链。在仓库根目录的 PowerShell 中运行以下命令，环境变量只影响本次进程。若 `dist\demo` 已有旧版样例，请先把整个目录移到本机单独的备份位置。生成脚本遇到其他目录会停止，避免混入旧文件。

```powershell
$env:PATH="$PWD\local\rust\bin;$env:PATH"
$env:CARGO_HOME="$PWD\local\cargo"
$env:CARGO_TARGET_DIR="$PWD\target"
cargo fmt --all -- --check
cargo clippy --offline --locked --all-targets -- -D warnings
cargo test --offline --locked
cargo build --release --offline --locked
if ($LASTEXITCODE -ne 0) { throw '构建失败' }
New-Item -ItemType Directory -Path dist -Force | Out-Null
Copy-Item -LiteralPath target\release\maa-xxl.exe -Destination dist\MaaXXL.exe
# 构建示例包需要 Windows 字体、Python 3 和 Pillow
python -X utf8 -B tests/make_demo.py
if ($LASTEXITCODE -ne 0) { throw '生成中文示例失败' }
```

本机的 `local`、`dist` 和 `target` 均不入库。全新检出时请使用已安装的 Rust 和 Cargo，省略本机环境变量，首次获取锁定依赖时省略 `--offline`。
