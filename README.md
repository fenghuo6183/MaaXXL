# MaaXXL · 本机模拟器截图预览

这是《XXL 猛漢町》日常助手的第一阶段。当前 Windows 程序用 Rust 编写，可以列出本机模拟器、检查 Android 版本、预览一张截图。程序不会替你登录、点击或领取奖励。截图仅在内存中显示，可能含有当前屏幕上的个人信息。

## 第一次使用

1. 启动目标模拟器，等到安卓桌面出现。第一次可以停在桌面，不用进入游戏。
2. 双击 `dist\MaaXXL.exe`。核对自动填入的 **ADB 路径**。为空或不对时，点 **浏览…**，选择你信任的本机 `adb.exe`。
3. 点 **刷新**。列表为空时，在模拟器中查看本机 ADB 端口，只填端口数字，再点 **连接端口**。不要填写 IP 或网址，无需开放远程访问。
4. 用鼠标或方向键明确选中目标行，核对序列号和端口。点 **诊断**，确认状态为 `device`，Android API 至少为 29。离线或未授权时，请按状态栏提示处理后刷新。
5. 点 **截图**。验收时同时看底部的设备号、像素尺寸和右侧画面，三者都应与目标实例一致。画面不会自动更新，再点一次可重新获取。

**原始尺寸** 按 1∶1 居中显示，超出窗口的部分会被裁切。点 **适应窗口** 可看全图。**清空** 会移除画面并丢弃未完成的结果。刷新、修改 ADB 路径、连接端口、诊断或切换设备也会移除旧图。支持 Tab、方向键和 F5 刷新。

## 从源码构建

已有可执行文件时可以跳过。本机工作区已备好离线工具链。在仓库根目录的 PowerShell 中运行以下命令，环境变量只影响本次进程。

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
```

本机的 `local`、`dist` 和 `target` 均不入库。全新检出时请使用已安装的 Rust 和 Cargo，省略本机环境变量，首次获取锁定依赖时省略 `--offline`。

## 后续开发设想（尚未实现）

下文保留最初的技术方案和可选命令行示例。其中手动保存 PNG 的示例独立于桌面程序。实际验收范围以上面的只读预览为准。

目标是在 Windows 上选择一个安卓模拟器实例，识别《XXL WOOFIA》的登录奖励和已完成的日常任务，领取后核对结果。当前仓库提供实现方案和可复制的诊断示例，尚未接入游戏。第一项验收是从指定实例获取截图，准确区分「可领」「已领」「无法判断」，全程不点击。

## 1. 先确认能运行游戏

[游戏发行页](https://www.playhorny.com/game-list/11)列出的最低系统为 Android 10，推荐 Android 13。先在模拟器中手动启动并进入游戏，确认实际画面和语言。自动操作前请核对[平台条款](https://www.playhorny.com/terms-of-service)和游戏现行规则，尚未确认运营方允许第三方自动领奖。

| Windows 模拟器 | 首轮验证方式 |
| --- | --- |
| [MuMu 12 / MuMu 5 / MuMu 6](https://www.mumuplayer.com/update/) | 用 Android 12 或更高版本的实例。查看当前实例的 ADB 端口，入口随版本不同而变化。 |
| [雷电 9](https://www.ldplayer.net/support/ldplayer9-faster-higher-smother-android-emulator.html) | 支持纳入连接检测。标准 Android 9 实例低于官方最低配置，应明确提示版本过低。若有更高版本的实例，再单独做游戏验证。 |
| [BlueStacks 5 / 蓝叠](https://support.bluestacks.com/hc/en-us/articles/360058931031-How-to-utilize-the-different-Android-versions-available-on-BlueStacks-5) | 优先选 Android 13 实例，在高级设置检查 ADB。Pie 实例对应 Android 9。 |
| 其他支持 ADB 的模拟器 | 允许手动指定本机地址或已有设备序列号，执行同样的版本和截图检查。 |

在模拟器中启用本机 ADB，不需要开放远程访问。安装 [Android SDK Platform-Tools](https://developer.android.com/tools/releases/platform-tools)，让 PowerShell 能找到 `adb.exe`。在仓库根目录执行 `adb devices -l`。目标尚未列出时，在下面第一段输入模拟器显示的实际端口。目标已列出就跳过这一段。

```powershell
$port = [int](Read-Host '本机模拟器 ADB 端口')
if ($port -lt 1 -or $port -gt 65535) { throw '端口范围错误' }
adb connect "127.0.0.1:$port"
adb devices -l
```

从输出中复制状态为 `device` 的目标序列号。多开时逐个确认实例，不能默认使用第一台。下面的示例需要 Python 3 和 [ADB](https://developer.android.com/tools/adb)，使用二进制方式保存截图，兼容 Windows PowerShell 5.1。截图保存在已被 Git 忽略的目录中。

```powershell
$serial = (Read-Host '目标设备序列号').Trim()
if (-not $serial -or (adb -s $serial get-state) -ne 'device') { throw '设备未就绪' }
$sdk = adb -s $serial shell getprop ro.build.version.sdk
if ($LASTEXITCODE -ne 0 -or $sdk -notmatch '^\d+$') { throw '未读到 Android API 级别' }
if ([int]$sdk -lt 29) { throw '低于游戏最低配置 Android 10' }
@'
import subprocess, sys, uuid
from pathlib import Path

data = subprocess.check_output(
    ['adb', '-s', sys.argv[1], 'exec-out', 'screencap', '-p'], timeout=15
)
if not data.startswith(bytes.fromhex('89504e470d0a1a0a')) or not data.endswith(bytes.fromhex('49454e44ae426082')):
    sys.exit('Invalid or incomplete PNG')
path = Path('captures') / (uuid.uuid4().hex + '.png')
path.parent.mkdir(exist_ok=True)
path.write_bytes(data)
print(path)
'@ | python - $serial
if ($LASTEXITCODE -ne 0) { throw '截图失败' }
```

打开输出的 PNG，核对是否为所选游戏画面。黑屏、方向错误或画面不符时，先修复截图。账户标识、聊天、完整截图和设备配置都只留在本机。

## 2. 用一套流程覆盖五种语言

在新分支里参考 [MaaPracticeBoilerplate](https://github.com/MaaXYZ/MaaPracticeBoilerplate) 组织资源。Windows 界面可先用 [MaaFramework 列出的 MFAAvalonia](https://github.com/MaaXYZ/MaaFramework#社区项目)，由 ADB 控制器获取安卓画面。开发时用 MaaDebugger 或 VS Code 的 Maa 扩展单独测试识别节点。

| 计划文件 | 负责的事情 |
| --- | --- |
| `assets/interface.json` | 声明控制器、资源选择和「只识别」「登录奖励」「日常任务」入口。 |
| `assets/resource/pipeline/` | 用 JSON 分别描述首页、签到和任务状态。共用同一套跳转条件。 |
| `assets/resource/image/` | 放不带文字的稳定图标及页面标记。排除角色立绘、倒计时、玩家昵称和活动背景。 |
| `assets/locales/<语言>/` | 分开存放简中、繁中、英语、日语、韩语的按钮模板和识别词。由所选资源包加载对应文件。 |

第一版手选游戏语言，分别对应 `zh-Hans`、`zh-Hant`、`en`、`ja`、`ko`。助手菜单语言单独设置。先用图标定位页面，再限定按钮识别区域（ROI），采用模板匹配，必要时用相应语言的 OCR 模型交叉判断。每种语言都要采集实际的可领、已领、未完成和付费按钮样本。不要按「领取」子串点击，它也可能出现在「已领取」中。

以下是只读的 [Pipeline](https://github.com/MaaXYZ/MaaFramework/blob/main/docs/zh_cn/3.1-任务流水线协议.md) 示例。先从实际游戏画面裁出三张不同状态的模板，放入所选资源包的 `image/daily/`。从 `InspectDaily` 启动，在调试器查看最终节点。模板缺失时不能运行。示例只用于验证单个标记，实际操作前还要限定页面和按钮区域。

```json
{
  "InspectDaily": {
    "next": ["DailyPage"],
    "timeout": 5000
  },
  "DailyPage": {
    "recognition": "TemplateMatch",
    "template": "daily/page.png",
    "next": ["DailyAllClaimed", "DailyClaimAvailable"],
    "timeout": 3000
  },
  "DailyAllClaimed": {
    "recognition": "TemplateMatch",
    "template": "daily/all_claimed.png"
  },
  "DailyClaimAvailable": {
    "recognition": "TemplateMatch",
    "template": "daily/claim_enabled.png"
  }
}
```

`all_claimed.png` 必须能代表整页领完。若只有每行的已领标志，改成逐行判断，任何一行已领都不能推断整页完成。超时归为「无法判断」，保留现场供排查。实际界面是否有统一的领完标记或一键领取按钮，仍需截图确认。

## 3. 从识别走到领奖

1. **手动登录并确认首页。** 绑定所选实例，确认游戏在前台。账号登录、验证码、强制更新、维护或未知弹窗都停下提示。只处理经过验证的页面。
2. **逐项检查登录奖励。** [社区攻略站](https://sectionhunk.moe/)首页会同时列出多个登录活动。活动名称、数量和图片会变，以客户端当下状态为准。若登录即发奖，只记录并核对结果。若需手动领，仅在当天免费奖励可领时点一次。禁止补签、兑换和购买。
3. **领取日常任务奖励。** 先确认选中日常页，排除周常、付费通行证和商店。只处理已完成的免费项目。优先验证是否存在安全的批量领取入口，否则逐行检查。滚动后重新识别，不复用上一屏坐标。
4. **每次操作都要复核。** 同一帧确认页面、目标可用且无费用提示后，再点匹配框。等待奖励确认或目标状态变化，返回列表复查。若超时，重新取图核实，禁止盲目重试。每个项目只允许一次未确认的点击，设置总超时和停止按钮。
5. **汇总结果。** 分别报告已领、原本已领、未完成、无法确认和阻断原因。当天重复运行时，不应再次尝试已领取的项目。

## 4. 验收顺序

- **连接**　分别测试三类模拟器。多开时截图必须来自指定实例。离线、未授权或系统过低时停止并说明原因。
- **离线识别**　对五种语言分别留出未参与模板制作的截图。覆盖不同分辨率、混合状态列表、付费弹窗、加载中和活动更换，记录误判与漏判。任何付费误判都阻止开启点击。
- **单步操作**　在允许使用自动化的环境中，先核验一次免费领取和一次重复运行，再检查多活动、断网、延迟与重连。没有观察到领取结果时不得报告成功。
- **兼容性记录**　逐项记录模拟器版本、安卓版本、游戏版本、语言、截图与领取结果。分别标明「仅连接」「只读识别」「领取已验证」或「未通过」。不能从一个组合推断其他组合已通过。
