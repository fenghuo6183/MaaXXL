# MaaXXL · 本机截图与只读识别

这是用 Rust 编写的 Windows 桌面程序。可自动匹配 MuMu 端口、诊断设备、读取单张截图，或完全离线打开 PNG。选定模板后，程序先核对页面，再逐行显示可领、已领、未完成、付费或无法判断。不会登录、点击游戏、自动领奖或保存设备截图。

**当前没有经真实 XXL 游戏画面验证的模板。** 随附五语示例仅用来试用识别流程。无模板也能预览。请勿把屏幕上的判断当作领取记录。

[开发与验收指南](docs/DEVELOPMENT.md) · [后续设计草案](docs/ROADMAP.md)

## 先用合成图试一次

双击 `dist\MaaXXL.exe`，点 **体验示例**。左边应出现“合成示例 · zh-Hans · 日常任务”和五行结果，右边是合成画面。点 **打开 PNG…** 选择 `dist\demo\zh-Hans\wrong-page.png`，结果应切换到“无法判断”。点 **移除模板** 会保留画面。

如果只想看示例或本地图片，在项目根目录的 PowerShell 中任选一条运行。以下模式均不调用 ADB。

```powershell
.\dist\MaaXXL.exe --demo
.\dist\MaaXXL.exe --offline
.\dist\MaaXXL.exe --offline .\dist\demo\en\sample.png .\dist\demo\en\profile.json
```

加载自己的样本时，点 **打开 PNG…**，再点 **加载模板…** 选择对应语言和页面的 `profile.json`。详见[怎样准备本机模板](docs/DEVELOPMENT.md#怎样准备本机模板)。若移动程序，请保留旁边的 `demo` 目录。

## 读取真实模拟器

1. 启动目标模拟器，等到安卓桌面出现。第一次可以停在桌面，不用进入游戏。
2. 双击 `dist\MaaXXL.exe`。核对自动填入的 **ADB 路径**。为空或不对时，点 **浏览…**，选择你信任的本机 `adb.exe`。
3. 使用已注册的 MuMu 自带 ADB 时，打开程序就会自动匹配正在运行的实例。先开了程序再启动模拟器，点 **刷新** 或按 F5 即可。单台会自动填入端口，多开时点目标行，端口会跟着切换。其他 ADB 会从已列出的本机地址提取端口。未匹配时仍可手填模拟器显示的端口数字，点 **连接端口**。无需开放远程访问。
4. 用鼠标或方向键明确选中目标行，核对序列号和端口。点 **诊断**，确认状态为 `device`，Android API 至少为 29。离线或未授权时，请按状态栏提示处理后刷新。
5. 点 **截图**。核对底部设备号、尺寸和右侧画面。看左下方是否标明“设备截图”。可在截图前或之后加载本机模板，程序会重新判定。合成模板不用于设备截图。画面不会自动更新，再点一次可重新获取。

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
# 构建示例包需要 Windows 字体、Python 3 和 Pillow
python -X utf8 -B tests/make_demo.py
```

本机的 `local`、`dist` 和 `target` 均不入库。全新检出时请使用已安装的 Rust 和 Cargo，省略本机环境变量，首次获取锁定依赖时省略 `--offline`。
