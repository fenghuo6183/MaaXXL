# MaaXXL 更新

在「设置 → 更新」选择要检查的项目。点「检查更新」会从本仓库 GitHub Releases 的固定稳定标签读取一份清单，状态栏显示 GitHub 上的最新版本；有更高版本时按钮变为「下载新版」或「下载资源」。下载并校验后才会写入本机。任务执行、关机倒计时和另一次更新期间，更新操作暂时不可用。网络错误时可以稍后重试，未找到清单表示该渠道没有可读取的发布信息。

| 项目 | 何时选择 | 生效与回退 |
| --- | --- | --- |
| 程序更新 | 需要新功能、界面或逻辑修复 | 下载后点「打开新版目录」，退出旧程序，再运行新目录的 MaaXXL.exe。原有 EXE 和设置保留，回退时可重新运行旧程序。 |
| 资源更新 | 游戏界面变化，需要替换 MaaXXL 的图像模板 | 资源写入成功后，下次启动生效。点「恢复内置资源」后重启可撤销。遇到缺失、损坏或不兼容的包会回到内置模板。 |

两个渠道独立比较正式版本号。没有启动时自动下载，不操作模拟器或游戏文件。界面显示当前进程实际使用的版本，待重启的资源版本单独显示在提示里。

## 使用本地包

先把同一来源的清单与文件放在同一目录。在相应行点「选择本地包」，选 EXE 或资源 ZIP，确认来源和版本，再点「保存新版」或「安装资源」。同版或更早的包不会安装。

- 程序需要 `MaaXXL.exe` 与 `program.json`。项目「完成」目录的整包用于解压直接运行，不能当作资源包。
- 资源需要 `MaaXXL-resources.zip` 与 `resources.json`。请保留 ZIP 原样。
- 只使用可信来源。SHA-256 校验清单与文件是否一致，无法证明本地清单的发布者身份。应用不自动启动下载的程序。

更新文件保存在 `%LOCALAPPDATA%\MaaXXL\updates`，没有 LOCALAPPDATA 时使用 APPDATA。不同安装目录下的 MaaXXL 共享本机用户数据。新版主程序在 `versions\<版本>\MaaXXL.exe`。外部资源为 `resources.zip`，恢复内置时移至 `resources.previous.zip`。恢复不清空账号标记、壁纸、UI 透明度或设备设置。程序自带一套模板，外部包须更新、兼容且完整才启用。运行期间所有模块共用启动时的资源，避免已缓存的模板和新模板混用。

## 本地生成与复验

程序版本取自 Cargo.toml 的 package.version；内置模板版本取自 src/resources.rs 的 BUILTIN_VERSION；交付包与 GitHub 稳定版发布的资源包版本取自同文件的 RELEASE_VERSION，必须高于 BUILTIN_VERSION，客户端才会把它识别为可更新。只递增产生变更的渠道，使用三段数字正式版本。程序包应来自相同提交和版本的 x64 Release 构建，打包示例不会替维护者验证输入 EXE 的源码版本。使用新输出目录，避免覆盖现有包。

```powershell
cargo build --release --offline --locked
cargo run --offline --locked --example update_package -- program dist/program target/release/maa-xxl.exe
cargo run --offline --locked --example update_package -- resources dist/resources
cargo test --offline --locked --test updates
python -X utf8 -B tests/windows_updates.py dist/program/MaaXXL.exe dist/resources/MaaXXL-resources.zip
```

窗口复验使用隔离的应用数据和临时测试版本号，通过实际文件选择框确认两个操作互不影响、校验失败不落盘、重启后启用、恢复及损坏回退。不会运行保存的测试版、连接真实设备或发布文件。完整窗口回归另见 [开发与验收指南](DEVELOPMENT.md)。

## 发布 GitHub 稳定版

合并到 `main` 并按上一节完成交付打包后，在已登录且有仓库写权限的 GitHub CLI 环境运行：

```powershell
python -X utf8 -B tools/publish_github.py
```

脚本读取主仓库「完成」目录中保存序号最新的交付 ZIP，核对两份清单与 SHA-256 后，把程序清单和 EXE 上传到固定标签 `program-stable` 对应的 Release，把资源清单和 ZIP 上传到 `resources-stable`。标签不存在时创建，已存在时用 `--clobber` 覆盖该 Release 下的两个附件；不移动标签，不改写提交历史，也不修改仓库代码。实际版本以清单的 `version` 字段为准。可传入 ZIP 路径覆盖默认选择，或用 `--dry-run` 只校验并显示将发布的版本。发布需要单独授权；本地生成和打包不会自动上传。

清单是 UTF-8 JSON，字段为 `kind`（program 或 resources）、`version`、`size`（字节）与 `sha256`。客户端只从本仓库 GitHub Releases 的固定标签 `program-stable` 和 `resources-stable` 读取对应清单和同名附件。清单不接受自定义下载地址。程序上限 128 MiB，资源上限 16 MiB。发布需要单独授权，本地生成不会创建标签或发布。

资源 ZIP 使用 Store 方式，内含 `VERSION` 和 src/resources.rs 允许的全部 PNG，路径相对于 assets。读取时校验名称、尺寸和格式，不将 ZIP 条目解压到文件系统。更改模板名称、裁剪尺寸或程序所需的模板集合时，应先发布配套程序。素材来源与使用限制见 [项目说明](../README.md#识别与素材)。

### 标签触发的自动发布

推送指向 `main` 上提交的 `vX.Y.Z` 标签会触发 [`.github/workflows/release.yml`](../.github/workflows/release.yml)，自动完成构建、测试、打包和发布，不需要本机构建环境：

1. 先把版本改动合并并推送到 `main`。`Cargo.toml` 的 `package.version` 应为本次要发布的正式版本（如 `0.1.2`），`src/resources.rs` 的 `RELEASE_VERSION` 必须高于 `BUILTIN_VERSION`。
2. 在要发布的提交上创建并推送带注释标签，例如 `git tag -a v0.1.2 -m "MaaXXL v0.1.2"` 后 `git push origin v0.1.2`。标签必须先推送 `main`，或确认标签提交已经包含在远端 `main` 中。
3. 工作流先校验标签为 `vX.Y.Z`、与 `Cargo.toml` 版本一致，且标签提交就是当前检出提交并已包含在 `origin/main` 中；然后依次运行 `cargo fmt --all -- --check`、`cargo clippy --locked --all-targets -- -D warnings`、`cargo test --locked` 和 `tools/package.py`。
4. `tools/release_github.py publish` 核对交付包的程序版本、资源版本与 README 中的源码提交后，先创建或更新版本化 Release（标签 `vX.Y.Z`，标题 `MaaXXL vX.Y.Z`，附件 `MaaXXL-vX.Y.Z-win-x64.zip`），再调用 `tools/publish_github.py` 更新固定稳定通道 `program-stable` 与 `resources-stable`。重跑时会覆盖版本化 Release 的同名附件，重复运行不会新建标签或改动提交历史；若稳定通道更新失败，修复后重跑该工作流的发布步骤即可，无需重新打标签。

在 Actions 页面手动运行该工作流（`workflow_dispatch`）只做校验、测试、打包，并运行 `release_github.py preview` 与 `publish_github.py --dry-run` 预演，不创建 Release、不上传文件。工作流使用仓库自带的 `GITHUB_TOKEN`（仅发布作业需要 `contents: write`），不需要额外 Secrets。版本化 Release 不改变客户端使用的固定通道；资源版本未变时，重新发布会用相同版本覆盖稳定通道附件。推送 `v*` 标签属于发布操作，需要单独授权；不要为测试推送版本标签。

本地可用 `python -X utf8 -B -m unittest tests.test_release` 验证标签与发布校验逻辑（不访问 GitHub）；`tools/release_github.py publish vX.Y.Z --dry-run` 只校验本地标签、交付包与 `src/resources.rs` 版本，不发网络请求。
