# MaaXXL 本地打包

在 Windows 上准备好 Python 3.10+、Git 和 [Rust 构建环境](../README.md#从源码构建)。首次构建先获取锁定的依赖。每次交付在干净的 `main` 根目录运行一次。

```powershell
python -X utf8 -B tools/package.py
```

脚本执行离线 Release 构建，读取 Cargo 返回的程序路径，将程序、版本说明、LICENSE 和 NOTICE 打入 ZIP，逐项回读校验后才改为正式文件名。输出会列出路径和 ZIP 的 SHA-256。所有工作树按共用的 Git 目录定位主仓库下的 `完成`。

- 文件名依次包含 MaaXXL、保存序号、本地日期、时间和提交号。按保存序号保留最近三版，第四版保存成功后删除第一版。只清理文件名与内部标记相符的包。要长期保留，请另存到其他目录。
- 构建或校验失败时保留旧包。旧包被占用导致清理失败时，关闭占用它的程序后检查目录，下一次成功保存会补清超出的版本。
- 验收时将新包解压到独立目录，核对包内 README.md 的提交号与程序摘要，启动 MaaXXL.exe 确认主窗口和启动日志正常。回退时退出程序，解压并运行保留的旧版。各版本共用本机用户设置。

轮换测试使用临时目录，可在仓库根目录运行 `python -X utf8 -B -m unittest discover -s tests -p test_package.py`。
