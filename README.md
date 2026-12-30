# MaaXXL · 本机模拟器截图预览

这是《XXL 猛漢町》日常助手的第一阶段。当前 Windows 程序用 Rust 编写，可以列出本机模拟器、检查 Android 版本、预览一张截图。程序不会替你登录、点击或领取奖励。截图仅在内存中显示，可能含有当前屏幕上的个人信息。

[开发与验收指南](docs/DEVELOPMENT.md) · [后续设计草案](docs/ROADMAP.md)

## 第一次使用

1. 启动目标模拟器，等到安卓桌面出现。第一次可以停在桌面，不用进入游戏。
2. 双击 `dist\MaaXXL.exe`。核对自动填入的 **ADB 路径**。为空或不对时，点 **浏览…**，选择你信任的本机 `adb.exe`。
3. 使用已注册的 MuMu 自带 ADB 时，打开程序就会自动匹配正在运行的实例。先开了程序再启动模拟器，点 **刷新** 或按 F5 即可。单台会自动填入端口，多开时点目标行，端口会跟着切换。其他 ADB 会从已列出的本机地址提取端口。未匹配时仍可手填模拟器显示的端口数字，点 **连接端口**。无需开放远程访问。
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
