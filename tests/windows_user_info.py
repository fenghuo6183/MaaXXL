"""Exercise the native tools page with isolated, local screenshot fixtures."""
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from PIL import Image
import windows_preview as ui

OPEN, DEVICES, TITLE, HELP, OUTFITS, ITEMS, CURRENT, STOP, CLEAR, STATUS, RESULTS = range(178, 189)


def exercise(adb, frames):
    ui.wait(lambda: ui.enabled(ui.REFRESH), "ready")
    ui.click(ui.TAB_TOOLS)
    ui.check_visible_layout("tools")
    assert Path(ui.read(ui.PATH)) == adb
    ui.click(OPEN)
    ui.check_visible_layout("info-no-device")
    assert not any(ui.enabled(i) for i in (CURRENT, ITEMS, OUTFITS, STOP))
    ui.click(DEVICES)
    ui.click(ui.REFRESH)
    ui.wait(lambda: ui.enabled(ui.REFRESH), "refresh")
    ui.select_device(1)
    ui.wait(lambda: ui.enabled(ui.REFRESH), "target")
    ui.click(OPEN)
    assert ui.visible(RESULTS)
    assert all(ui.enabled(i) for i in (CURRENT, ITEMS, OUTFITS)), ui.read(STATUS)
    ui.check_visible_layout("info-ready")
    flag = adb.with_name("hold_capture")
    flag.touch()
    try:
        ui.click(CURRENT)
        ui.wait(lambda: ui.enabled(STOP), "stop available")
        assert not ui.enabled(CURRENT)
        ui.click(STOP)
    finally:
        flag.unlink(missing_ok=True)
    ui.wait(lambda: ui.enabled(CURRENT), "stopped")
    assert "已停止" in ui.read(STATUS), ui.read(STATUS)
    ui.click(CURRENT)
    ui.wait(lambda: ui.enabled(CURRENT), "unknown frame")
    assert not ui.enabled(CLEAR) and "选中" in ui.read(STATUS), ui.read(STATUS)
    print("PASS tools layout, selection guard, cancellation and unknown screen")
    if frames:
        for file, text in (("preview_meng", "未获得"), ("preview_stable", "已获得 · 待解锁"), ("item", "金酒铃    × 10008")):
            shutil.copyfile(frames / (file + ".png"), adb.with_name("screen.png"))
            ui.click(CURRENT)
            ui.wait(lambda: ui.enabled(CURRENT), "selection read")
            assert text in ui.read(RESULTS), (ui.read(STATUS), ui.read(RESULTS))
        assert ui.read(RESULTS).count("孟叔") == 1
        assert "未获得" not in ui.read(RESULTS)
        assert "外观 1" in ui.ctrl_text(TITLE) and "道具 1" in ui.ctrl_text(TITLE)
        ui.click(DEVICES)
        ui.select_device(0)
        ui.click(OPEN)
        assert not ui.enabled(CURRENT) and "金酒铃" not in ui.read(RESULTS)
        print("PASS local wardrobe, pending vs unavailable, item, dedup and target isolation")


def main():
    frames = Path(sys.argv[2]) if len(sys.argv) > 2 else None
    with tempfile.TemporaryDirectory(dir=ui.ART, prefix="Info ", ignore_cleanup_errors=True) as tmp:
        sdk = Path(tmp)
        app = sdk / "app"
        app.mkdir()
        exe = app / "MaaXXL.exe"
        shutil.copyfile(ui.EXE, exe)
        adb = sdk / "platform-tools" / "adb.exe"
        adb.parent.mkdir()
        csc = Path(os.environ["WINDIR"]) / "Microsoft.NET/Framework64/v4.0.30319/csc.exe"
        subprocess.run([str(csc), "/nologo", "/codepage:65001", "/target:exe", "/platform:x64",
                        f"/out:{adb}", str(Path(__file__).with_name("mock_adb.cs"))], check=True)
        Image.new("RGB", (720, 1280), "black").save(adb.with_name("screen.png"))
        prefs = sdk / "userdata" / "MaaXXL"
        prefs.mkdir(parents=True)
        (prefs / "auto-detect.txt").write_text("off", encoding="utf-8")
        env = {**os.environ, "ANDROID_SDK_ROOT": str(sdk), "ANDROID_HOME": str(sdk),
               "LOCALAPPDATA": str(prefs.parent), "MAAXXL_NO_AUTO_UPDATE": "1",
               "PATH": str(adb.parent) + os.pathsep + str(Path(os.environ["WINDIR"]) / "System32")}
        ui.proc = subprocess.Popen([str(exe)], cwd=app, env=env)
        ui.window = ui.wait(ui.find, "main window")
        try:
            exercise(adb, frames)
        finally:
            if ui.proc.poll() is None:
                ui.wait(lambda: ui.enabled(ui.REFRESH), "idle")
                ui.U.PostMessageW(ui.window, 0x10, 0, 0)
                assert ui.proc.wait(timeout=8) == 0


if __name__ == "__main__":
    main()
