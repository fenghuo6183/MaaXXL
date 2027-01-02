"""Network-backed startup auto-update regression. Uses disposable user data and never publishes."""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

import windows_preview as ui


def main():
    exe = Path(sys.argv[1]).resolve()
    exe_bytes = exe.read_bytes()
    packaged = ((exe.parent / "resource/resources.json").is_file()
                and (exe.parent / "config").is_dir() and (exe.parent / "data").is_dir())
    with tempfile.TemporaryDirectory(dir=ui.ART, prefix="AutoUpdate ") as tmp:
        base = Path(tmp)
        if packaged:
            root = base / "app"
            (root / "config").mkdir(parents=True)
            (root / "data").mkdir()
            (root / "cache").mkdir()
            (root / "logs").mkdir()
            shutil.copytree(exe.parent / "resource", root / "resource")
            shutil.copyfile(exe, root / "MaaXXL.exe")
            exe = root / "MaaXXL.exe"
            profile = root
            pref = profile / "config" / "auto-detect.txt"
            updates = profile / "data" / "updates"
        else:
            profile = base / "MaaXXL"
            profile.mkdir()
            pref = profile / "auto-detect.txt"
            updates = profile / "updates"
        pref.write_text("off", encoding="utf8")
        env = {**os.environ, "LOCALAPPDATA": tmp, "APPDATA": tmp}
        env.pop("MAAXXL_NO_AUTO_UPDATE", None)

        def launch():
            ui.proc = subprocess.Popen([str(exe)], cwd=base, env=env)
            ui.window = ui.wait(ui.find, "MaaXXL main window")
            ui.wait(lambda: "MaaXXL 已启动" in ui.read(ui.LOG), "startup log")
            ui.click(ui.TAB_SETTINGS)
            ui.click(ui.NAV_UPDATES)
            ui.check_visible_layout("updates")

        def close():
            assert ui.U.PostMessageW(ui.window, 0x10, 0, 0)
            assert ui.proc.wait(timeout=8) == 0
            ui.window = None

        try:
            launch()
            assert "内置" in ui.read(ui.RESOURCES_TITLE)
            markers = ("资源更新 · 后台自动检查：", "资源更新 · 后台已下载", "资源更新 · 自动检查失败")
            ui.wait(lambda: any(m in ui.read(ui.LOG) for m in markers), "background check finished", timeout=60)
            log = ui.read(ui.LOG)
            assert "资源更新 · 自动检查失败" not in log, log[-800:]
            staged = ("resources.zip" if (updates / "resources.zip").exists() else None)
            if not staged and (updates / "packs").exists():
                packs = sorted((updates / "packs").glob("*.zip"))
                assert packs, list(updates.rglob("*"))
                staged = "packs"
            if "当前资源已是最新版本" in log or "未找到已发布的资源清单" in log:
                print("PASS startup automatic check completed without a newer release")
                return
            assert staged, (log[-800:], list(updates.rglob("*")) if updates.exists() else [])
            assert "已就绪" in ui.read(ui.RESOURCES_STATUS) or "重启 MaaXXL 后生效" in ui.read(ui.RESOURCES_STATUS), ui.read(ui.RESOURCES_STATUS)
            assert "重启 MaaXXL 后生效" in log, log[-800:]
            close()
            launch()
            title = ui.read(ui.RESOURCES_TITLE)
            assert "内置" not in title, title
            assert pref.read_bytes() == b"off" and exe.read_bytes() == exe_bytes
            if packaged:
                assert (profile / "logs" / "MaaXXL.log").is_file()
                assert "MaaXXL 已启动" in (profile / "logs" / "MaaXXL.log").read_text(encoding="utf8")
            print("PASS startup background download verified and activated after restart:", title)
        finally:
            if ui.window and ui.proc.poll() is None:
                close()


if __name__ == "__main__":
    main()
