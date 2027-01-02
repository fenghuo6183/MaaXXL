# MaaXXL 更新

在「设置 → 更新」选择要检查的项目。点「检查更新」会从本仓库 GitHub Releases 的固定稳定标签读取清单：程序渠道读取 `program-stable`，资源渠道读取 `resources-stable`。状态栏显示 GitHub 上的最新版本；有更高版本时按钮变为「下载新版」「安装资源」或「安装全部」。下载或读取本地文件并校验后才会写入本机。任务执行、关机倒计时和另一次更新期间，更新操作暂时不可用。网络错误时可以稍后重试，未找到清单表示该渠道没有可读取的发布信息。

| 项目 | 何时选择 | 生效与回退 |
| --- | --- | --- |
| 程序更新 | 需要新功能、界面或逻辑修复 | 下载后点「打开新版目录」，退出旧程序，再运行新目录的 MaaXXL.exe。原有 EXE 和设置保留，回退时可重新运行旧程序。 |
| 资源更新 | 游戏界面变化，需要替换 MaaXXL 的图像模板 | 资源写入成功后，下次启动生效。点「恢复内置资源」后重启可撤销。遇到缺失、损坏或不兼容的包会回到内置模板。 |

两个渠道独立比较正式版本号。资源清单可以列出多个分类资源包，客户端按每个包自己的 `id` 与已安装版本比较，只下载和安装有更新的包；某个包校验或下载失败不会阻止其余包安装，界面与日志会保留失败原因。程序 EXE 不会自动下载或替换，仍需手动检查、下载并确认。界面显示当前进程实际使用的版本，待重启的资源版本单独显示在提示里。

## 启动时的后台资源检查

MaaXXL 启动后会在后台检查一次 `resources-stable` 资源清单，不需要先打开「设置 → 更新」。检查线程不会阻塞界面；发现比本机更新的资源包时，逐个下载并校验后写入更新目录，状态栏和日志会提示已就绪的包，重启 MaaXXL 后生效。启动自动检查不会自动替换正在运行的程序 EXE，也不会直接改写已加载到内存中的模板。网络失败、清单缺失或校验失败只记录日志，不改变当前资源状态。设置环境变量 `MAAXXL_NO_AUTO_UPDATE=1` 可关闭启动时的自动检查（窗口测试使用该开关隔离网络）。

## 使用本地包

先把同一来源的清单与文件放在同一目录。在相应行点「选择本地包」，程序渠道选 EXE，资源渠道选该目录中的任意一个资源包 ZIP；同目录需有对应清单和清单列出的全部资源包文件。确认来源和版本后，再点「保存新版」「安装资源」或「安装全部」。同版或更早的包不会安装；某个包失败时其余包仍会尝试，已成功的包保留并显示部分失败。

- 程序需要 `MaaXXL.exe` 与 `program.json`。项目「完成」目录的整包用于解压直接运行，不能当作资源包。
- 资源需要 `resources.json` 及清单中列出的每个资源 ZIP，例如 `MaaXXL-resources-guild.zip`。请保留 ZIP 原样。旧版单资源包 `MaaXXL-resources.zip` 与单对象 `resources.json` 仍可被客户端识别，用于兼容已有本地包和旧发布。
- 只使用可信来源。SHA-256 校验清单与文件是否一致，无法证明本地清单的发布者身份。应用不自动启动下载的程序。

## 更新文件与回退

更新文件保存在 `%LOCALAPPDATA%\MaaXXL\updates`，没有 LOCALAPPDATA 时使用 APPDATA。不同安装目录下的 MaaXXL 共享本机用户数据。新版主程序在 `versions\<版本>\MaaXXL.exe`，运行历史保留旧程序。

资源列表安装的包保存在 `packs\<id>-<版本>.zip`，启用的包登记在 `packs.json`；恢复内置资源时把 `packs.json` 改名为 `packs.previous.json`。兼容旧版的全量资源包仍使用 `resources.zip`，恢复时改名为 `resources.previous.zip`。成功安装新包后，旧版本的归档文件会被清理。恢复不清空账号标记、壁纸、UI 透明度或设备设置。程序自带一套模板，外部包须版本更新、字段兼容且完整才启用；任意已登记资源包损坏或缺失时整体回到内置模板并显示提醒。运行期间所有模块共用启动时的资源，避免已缓存的模板和新模板混用。

## 本地生成与复验

程序版本取自 Cargo.toml 的 package.version；内置模板版本取自 src/resources.rs 的 BUILTIN_VERSION；分类资源包的发布版本取自同文件的 RELEASE_VERSION，必须高于内置版本，客户端才会把它识别为可更新。只递增产生变更的渠道或资源包版本，使用三段数字正式版本。程序包应来自相同提交和版本的 x64 Release 构建，打包示例不会替维护者验证输入 EXE 的源码版本。使用新输出目录，避免覆盖现有包。

```powershell
cargo build --release --offline --locked
cargo run --offline --locked --example update_package -- program dist/program target/release/maa-xxl.exe
cargo run --offline --locked --example update_package -- resources dist/resources
cargo test --offline --locked --test updates
python -X utf8 -B tests/windows_updates.py dist/program/MaaXXL.exe dist/resources
python -X utf8 -B tests/windows_auto_update.py dist/program/MaaXXL.exe
```

`resources` 分支会生成 `resources.json` 和全部分类资源包 `MaaXXL-resources-<id>.zip`，每个 ZIP 使用 Store 方式，内含 `VERSION`、`ID` 和该分类目录下的全部允许 PNG。资源清单最多 16 个包，每个包 1 字节至 16 MiB；程序文件上限 128 MiB，清单上限 64 KiB。

窗口复验使用隔离的应用数据和临时测试版本号，并设置 `MAAXXL_NO_AUTO_UPDATE=1` 隔离启动自动检查；通过实际文件选择框确认程序与多分类资源互不影响、部分失败不阻止其余包、校验失败不落盘、重启后启用、恢复以及损坏回退。不会运行保存的测试版、连接真实设备或发布文件。`windows_auto_update.py` 需要能访问 GitHub Releases，不设置该开关，检查真实启动后台检查、下载暂存、状态提示与重启生效；网络不可达时测试失败而不是跳过。完整窗口回归另见 [开发与验收指南](DEVELOPMENT.md)。

## 发布 GitHub 稳定版

合并到 `main` 并按上一节完成交付打包后，在已登录且有仓库写权限的 GitHub CLI 环境运行：

```powershell
python -X utf8 -B tools/publish_github.py
```

脚本读取主仓库「完成」目录中保存序号最新的交付 ZIP，核对清单、分类资源包内容与 SHA-256 后，把程序清单和 EXE 上传到固定标签 `program-stable` 对应的 Release，把资源清单和清单列出的每个资源 ZIP 上传到 `resources-stable`。标签不存在时创建，已存在时上传并覆盖同名的清单与附件；不移动标签，不改写提交历史，也不修改仓库代码。实际版本以清单的 `version` 字段为准。可传入 ZIP 路径覆盖默认选择，或用 `--dry-run` 只校验并显示将发布的版本。发布需要单独授权；本地生成和打包不会自动上传。

清单是 UTF-8 JSON。程序清单是单个对象，字段为 `kind`（program）、`version`、`size`（字节）与 `sha256`，对应附件 `program.json` 与 `MaaXXL.exe`。资源清单为 `{ "kind": "resources", "packs": [...] }`，每个包包含 `id`、`name`、`version`、`file`、`size`、`sha256`；`file` 必须是 `resources-stable` Release 下的 `MaaXXL-resources-<id>.zip` 文件名，不接受路径或自定义下载地址。客户端只从本仓库 GitHub Releases 的固定标签读取对应清单和清单列出的文件；清单不接受自定义下载地址。旧版单对象 `resources.json` 中 `kind` 为 resources 时仍可识别，但不再由本脚本生成。发布需要单独授权，本地生成不会创建标签或发布。

资源 ZIP 使用 Store 方式，内含 `VERSION`、`ID` 和 `src/resources.rs` 允许的对应分类 PNG，路径相对于 assets。读取时校验名称、尺寸、格式和分类，不将 ZIP 条目解压到文件系统。更改模板名称、裁剪尺寸或程序所需的模板集合时，应先发布配套程序。素材来源与使用限制见 [项目说明](../README.md#识别与素材)。
