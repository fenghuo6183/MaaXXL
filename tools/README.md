# MaaXXL 本地打包

在 Windows 上准备好 Python 3.10+、Git 和 [Rust 构建环境](../README.md#从源码构建)。首次构建先获取锁定的依赖。每次交付在干净的 `main` 根目录运行一次。

```powershell
python -X utf8 -B tools/package.py
```

脚本离线构建 Release 程序和项目自带的更新包生成器。每版 ZIP 根目录包含 `MaaXXL.exe`、`program.json`、`README.md`、`LICENSE`、`NOTICE`；`resource/` 包含 `resources.json` 与全部分类资源包 `MaaXXL-resources-<id>.zip`；`config/`、`data/`、`cache/`、`logs/` 各包含说明文件。脚本检查两份清单的类型、长度和 SHA-256，核对每个资源包的版本、ID 与 CRC，再逐项回读外层 ZIP。输出会列出路径和 ZIP 的 SHA-256。所有工作树按共用的 Git 目录定位主仓库下的 `完成`。

完整解压外层 ZIP 后直接运行根目录的 `MaaXXL.exe`。内置模板可直接使用，随附的资源在 `resource/` 中，分类资源包与交付包、GitHub 稳定版发布同版本（`src/resources.rs` 的 `RELEASE_VERSION`），保留 `resources.json` 与每个资源 ZIP 原样即可。文件夹版将设置、更新数据和日志分别保存在旁边的 `config/`、`data/updates/` 与 `logs/`；未采用文件夹布局时沿用 `%LOCALAPPDATA%\MaaXXL`。程序启动后会在后台检查资源渠道更新，主程序 EXE 仍只手动下载；更新方式见[本地包说明](../docs/UPDATES.md)。用[窗口回归](../docs/DEVELOPMENT.md#开发者怎样复跑验收)对解压后的程序验证任务时，区分模拟 ADB 和真机结果。

- 文件名依次包含 MaaXXL、保存序号、本地日期、时间和提交号。按保存序号保留最近三版，第四版保存成功后删除第一版。只清理文件名与内部标记相符的包。要长期保留，请另存到其他目录。
- 构建或校验失败时保留旧包。旧包被占用导致清理失败时，关闭占用它的程序后检查目录，下一次成功保存会补清超出的版本。
- 验收时将新包解压到独立目录，核对包内 README.md 的提交号与程序摘要，确认 `resource/`、`config/`、`data/`、`cache/`、`logs/` 目录存在，启动 MaaXXL.exe 确认主窗口和启动日志正常；文件夹版复验会检查旁边的 `config/`、`data/`、`logs/` 实际写入。回退时退出程序，解压并运行保留的旧版；同一文件夹布局内共享该目录下的设置。

轮换测试使用临时目录，可在仓库根目录运行 `python -X utf8 -B -m unittest discover -s tests -p test_package.py`；发布脚本校验测试运行 `python -X utf8 -B -m unittest tests.test_publish_github`。

交付包通过验收且获得发布授权后，运行 `python -X utf8 -B tools/publish_github.py`，脚本会把「完成」目录中最新交付 ZIP 的程序清单与 EXE、资源清单与每个分类资源包更新到 GitHub 固定稳定标签；规则见[发布 GitHub 稳定版](../docs/UPDATES.md#发布-github-稳定版)。
推送与 `Cargo.toml` 版本一致的 `vX.Y.Z` 标签时，GitHub Actions 的 [release.yml](../.github/workflows/release.yml) 会自动运行测试、打包并发布版本化 Release 以及 `program-stable`、`resources-stable` 固定稳定通道；在 Actions 页面手动触发该工作流只做构建、打包与预演校验，不发布。`tools/release_github.py` 负责标签与交付包校验和发布编排；规则与授权边界见[标签触发的自动发布](../docs/UPDATES.md#标签触发的自动发布)。

## Agent 开发日志校验

统一过程日志位于 [`docs/AGENT_DEVELOPMENT_LOG.md`](../docs/AGENT_DEVELOPMENT_LOG.md)。每次开发前先读取守则和日志，动作开始与结束分别写入 `BEGIN` 和 `END`。校验日志格式与配对记录可运行：

```powershell
python -X utf8 -B tools/validate_agent_development_log.py
python -X utf8 -B tools/validate_agent_development_log.py --strict
```

`--strict` 会拒绝仍有未闭合 `BEGIN` 的日志，适合提交或交付前使用。
