# MaaXXL

> 面向 Windows 的 XXL 游戏桌面自动化助手 —— Rust 编写，原生 Win32 界面，模板识别驱动点击。

MaaXXL 通过 ADB 连接本机 MuMu 模拟器，在 Windows 桌面上用三栏界面配置并运行 XXL 日常任务。所有点击都由当前画面的模板匹配或 OCR 定位，不依赖写死的屏幕坐标；遇到系统权限门禁、验证码或无法确认的画面时会停止并提示人工处理，不绕过游戏校验。

## 已接入功能

| 模块 | 状态 | 说明 |
| --- | --- | --- |
| 登录 | 已接入 | 优先启动 XXL 离线版，未安装或无法启动时回退正式版；自动处理版本更新确认、`TAP TO START`、签到面板、活动开屏与「主页推荐」弹窗后停在大厅；命中系统通知权限弹窗、健康游戏忠告、平台会员登录表单或滑块时默认报错暂停；可选本地保存账号密码，仅在你主动填写并保存后自动登录（Windows DPAPI 加密） |
| 出击 | 已接入 | 主线普通/困难（可指定章节与关卡，留空自动选择已解锁三星战斗关卡，编号由离线 OCR 定位）、支线观光工坊果冻工坊 LV1、活动关卡速通与体力补充；挑战模式仅显示说明并禁用运行 |
| 市集 | 已接入 | 带 FREE 标识的免费商品直接领取 1 件；付费铃铛按设置勾选（默认全不勾选）每类最多购买 1 件，提交前校验购买面板与币种，提交后必须出现奖励弹窗，否则立即停止后续购买 |
| 任务 | 已接入 | 从大厅右侧「任务」入口或已在每日任务页进入；先识别并领取进度条节点 20 的绿色宝箱（20 体力），确认奖励弹层并关闭、确认宝箱变为已领，再点击一次底部「一键领取」并确认奖励弹层与剩余领取行清零，最后返回大厅；只领取这两类奖励，不逐行领取。已在合成帧与模拟 ADB 中验证；2027-01-01 真机实测已进入每日任务页并领取进度 20 宝箱、关闭奖励弹层，随后发现并修复「一键领取」灰色禁用态识别问题，完整真机端到端复核仍待进行 |
| 公会 / 培欲 / 打工 / 召唤 | 待开发 | 任务列表置灰并显示计划说明，不向设备发送任何操作 |

各模块的模板、阈值、已验证与未验证边界见 [开发与验收指南](docs/DEVELOPMENT.md) 与 [登录弹窗识别与素材说明](docs/LOGIN_POPUPS.md)。当前版本主要经模拟 ADB、合成画面与离线真机帧验证，真机端到端复核进度以文档为准。

## 界面

原创「静序」三栏布局，使用原生 Win32 控件自绘，保留 Tab 顺序与键盘操作：

- **顶栏**：MaaXXL 标识与右上角「运行任务」主按钮
- **「日常」页**：任务列表（8 个槽位）｜任务设置（设备、ADB、端口与任务参数）｜运行日志
- **「设置」页**：连接设置与使用说明，右侧日志常驻

默认窗口 1184×761，最小 1080×700，支持 Per-Monitor DPI。程序不保存设备截图，不使用命令行参数。

## 环境要求

- Windows 10/11 x64
- Rust 工具链（`x86_64-pc-windows-gnu` 目标）
- MuMu 模拟器（Android API ≥ 29），已安装并登录 XXL
- 本机可用的 ADB（程序会尝试从 MuMu 安装目录自动发现）

## 从源码构建

```powershell
$env:CARGO_TARGET_DIR = "$PWD\target"
cargo fmt --all -- --check
cargo clippy --offline --locked --all-targets -- -D warnings
cargo test --offline --locked
cargo build --release --offline --locked
New-Item -ItemType Directory -Path dist -Force | Out-Null
Copy-Item -LiteralPath "$env:CARGO_TARGET_DIR\release\maa-xxl.exe" -Destination dist\MaaXXL.exe
```

仓库不包含预编译可执行文件，请自行从源码构建；首次获取锁定依赖时去掉 `--offline`。若设置了 `CARGO_BUILD_TARGET=x86_64-pc-windows-gnu`，产物位于 `target\x86_64-pc-windows-gnu\release\maa-xxl.exe`。

## 使用

1. 启动目标 MuMu 实例并等待安卓桌面出现，运行 `dist\MaaXXL.exe`。
2. 进入「登录」「出击」「市集」或「任务」设置，点「刷新」并明确选中状态为 `device` 的设备；程序会自动匹配已注册的 MuMu 实例，也可填写本机端口后点「连接端口」。
3. 勾选要运行的任务，按需填写任务设置（出击模式/难度/指定关卡、市集付费项等），点击右上角「运行任务」。
4. 运行过程与结果写入右侧日志；遇到系统门禁、验证码、面板校验失败等情况会暂停并提示人工处理。

## 识别与素材

- 运行时模板位于 `assets/`（登录弹窗、出击、任务、市集等），随程序编译进 EXE。
- 游戏贴图、素材索引、公开参考项目模板与错误文案整理在独立仓库 [MaaXXL-Assets](https://github.com/fenghuo6183/MaaXXL-Assets)。游戏美术版权归原权利方所有，仅供个人学习与自动化研究，请勿商用或二次分发；素材库不包含个人登录截图、账号凭据或游戏本体。
- 本仓库只包含代码与模板素材，不包含原始游戏截图、账号信息、APK 或解包贴图。

## 文档

- [开发与验收指南](docs/DEVELOPMENT.md) — 当前能力、验证边界、代码导航、复跑验收
- [登录弹窗识别与素材说明](docs/LOGIN_POPUPS.md)
- [逐步执行计划](docs/PLAN.md) · [原始设计草案](docs/ROADMAP.md)
- [日常演练](docs/DAILY_REHEARSAL.md) · [日常样例](docs/DAILY_SAMPLES.md) · [模块化点击](docs/MODULAR_CLICK.md)
- [XXL 素材库](https://github.com/fenghuo6183/MaaXXL-Assets)

## 说明

- 登录凭据仅在你主动填写并点击保存后，以 Windows DPAPI 加密保存在当前用户的 `%LOCALAPPDATA%\MaaXXL\credentials.dat`；留空则不启用自动登录。自动登录需要模拟器开启 root（通过 `sendevent` 完成滑块拖动）。
- 本项目不修改游戏存档、不绕过游戏校验；识别失败或未接入的模式都会停止或禁用，不会回退到固定坐标点击。
- 游戏素材与第三方参考项目的来源、许可见素材库说明；本仓库代码目前未附带开源许可证。
