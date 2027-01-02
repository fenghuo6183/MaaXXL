"""Native Windows regression for independent daily components and offline profiles."""
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path
from PIL import Image
import windows_preview as ui


def configure():
    ui.wait(lambda: ui.enabled(ui.REFRESH), "ready")
    assert ui.visible(353) and not ui.enabled(353)
    size = ui.W.RECT()
    ui.U.GetWindowRect(ui.window, ui.C.byref(size))
    scale=ui.U.GetDpiForWindow(ui.window)/96
    assert ui.U.SetWindowPos(ui.window, 0, 0, 0, round(1070*scale), round(690*scale), 0x16)
    ui.wait(lambda: ui.visible(386), "settings scroll bar", 2)
    fixed=[ui.client_rect(i) for i in (352,353,369)]
    assert ui.visible(355) and not ui.visible(368)
    ui.screenshot("daily-settings-top.png")
    pos=ui.W.RECT()
    assert ui.U.GetWindowRect(ui.handle(355),ui.C.byref(pos))
    point=(((pos.top+pos.bottom)//2)<<16)|(((pos.left+pos.right)//2)&0xffff)
    ui.U.SendMessageW(ui.window,0x20A,(-60 & 0xffff)<<16,point)
    assert ui.visible(355)
    ui.U.SendMessageW(ui.window,0x20A,(-60 & 0xffff)<<16,point)
    assert not ui.visible(355) and ui.visible(132)
    ui.U.SendMessageW(ui.window,0x115,7,ui.handle(386))
    assert not ui.visible(355) and ui.visible(368)
    assert [ui.client_rect(i) for i in (352,353,369)] == fixed
    ui.screenshot("daily-settings-bottom.png")
    ui.U.SendMessageW(ui.window,0x115,6,ui.handle(386))
    assert ui.visible(355)
    assert ui.U.SetWindowPos(ui.window, 0, 0, 0, size.right-size.left,size.bottom-size.top,0x16)
    ui.U.SendMessageW(ui.window,0x8001,133,0)
    assert ui.visible(385) and ui.visible(374) and not ui.enabled(374)
    ui.add_task("更新数据")
    assert all(ui.visible(i) and ui.enabled(i) for i in (385, 374))
    assert [ui.ctrl_text(i) for i in (385,374)] == ["常规设置", "高级设置"]
    assert ui.visible(191) and not ui.visible(375)
    before = [ui.client_rect(i) for i in (385, 374)]
    ui.screenshot("daily-basic.png")
    ui.click(191)
    ui.click(192)
    assert ui.visible(374) and not ui.enabled(374)
    assert ui.visible(385) and ui.enabled(385)
    ui.click(191)
    ui.click(192)
    assert ui.enabled(374)
    ui.type_edit(372, "主力伙伴")
    ui.click(192)
    ui.click(374)
    ui.click(375)
    ui.type_edit(376, "孟叔、阿龙")
    ui.click(377)
    ui.click(378)
    assert all(ui.visible(i) and ui.enabled(i) for i in (385, 374))
    assert [ui.client_rect(i) for i in (385,374)] == before
    assert not ui.visible(191) and ui.visible(375)
    if ui.visible(386):
        ui.U.SendMessageW(ui.window,0x115,7,ui.handle(386))
    assert ui.visible(381)
    assert ui.client_rect(381)[3] <= ui.client_rect(374)[1], (ui.client_rect(381),ui.client_rect(374))
    ui.screenshot("daily-advanced.png")
    ui.click(385)
    assert ui.visible(191) and not ui.visible(375)
    assert ui.read(372) == "主力伙伴" and not ui.send(192, ui.BM_GETCHECK)
    ui.click(190)
    assert ui.send(ui.ADD_TASK, 0x146) >= 2, "must allow another update"
    ui.add_task("更新数据")
    assert ui.visible(400) and not ui.send(400, ui.BM_GETCHECK)
    assert ui.send(191, ui.BM_GETCHECK) and ui.send(192, ui.BM_GETCHECK)
    ui.click(191)
    ui.click(400)
    ui.screenshot("daily-second.png")
    ui.click(ui.TAB_SETTINGS)
    ui.click(ui.NAV_CONNECTION)
    ui.click(ui.REFRESH)
    ui.wait(lambda: ui.enabled(ui.REFRESH), "refresh")
    ui.select_device(1)
    ui.wait(lambda: ui.enabled(ui.REFRESH), "target")
    ui.click(ui.TAB_DAILY)
    ui.click(ui.CLEAR)
    assert ui.enabled(373)
    ui.click(373)
    ui.wait(lambda: ui.enabled(373), "standalone")
    log = ui.read(ui.LOG)
    assert "更新数据 2" in log and "背包识别" in log, log[-240:]
    assert "任务队列开始" not in log and "登录流程" not in log
    assert ui.send(190, ui.BM_GETCHECK) and ui.send(400, ui.BM_GETCHECK)
    print("PASS standalone ignores other checked rows")
    ui.click(ui.CLEAR)
    ui.click(ui.NONE)
    ui.click(190)
    ui.click(400)
    ui.click(ui.LOGIN)
    ui.wait(lambda: ui.enabled(ui.LOGIN), "queue")
    log = ui.read(ui.LOG)
    assert "主力伙伴 → 更新数据 2" in log, log[-320:]
    assert "未执行：更新数据 2" in log, log[-320:]
    print("PASS ordered queue and failure stops the second component")


def restored():
    ui.wait(lambda: ui.enabled(ui.REFRESH), "restarted")
    assert ui.send(190, ui.BM_GETCHECK) and ui.send(400, ui.BM_GETCHECK)
    ui.U.SendMessageW(ui.window, 0x115, 7, ui.handle(ui.TASK_SCROLL))
    assert ui.visible(190) and ui.visible(400)
    for task, expected in [(190, (1, 0)), (400, (0, 1))]:
        ui.U.SendMessageW(ui.window, 0x8001, task, 0)
        assert tuple(ui.send(i, ui.BM_GETCHECK) for i in (191, 192)) == expected
        if task == 190:
            assert ui.read(372) == "主力伙伴", ui.read(372)
            ui.click(374)
            assert ui.read(376) == "孟叔、阿龙"
            assert all(ui.send(i, ui.BM_GETCHECK) for i in (375, 377, 378))
        else:
            assert not any(ui.send(i, ui.BM_GETCHECK) for i in (375, 377, 378))
    ui.click(341)
    assert ui.send(400, ui.BM_GETCHECK)
    ui.add_task("更新数据")
    assert not ui.send(190, ui.BM_GETCHECK)
    print("PASS independent update tasks, restart and removal")


class DailyComponents(unittest.TestCase):
    def test_isolated_restart_queue_and_stop(self):
        exercise_native()


def exercise_native():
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
        for exercise in (configure, restored):
            ui.proc = subprocess.Popen([str(exe)], cwd=app, env=env)
            ui.window = ui.wait(ui.find, "main window")
            try:
                exercise()
            finally:
                if ui.proc.poll() is None:
                    ui.wait(lambda: ui.enabled(ui.REFRESH), "idle", 120)
                    ui.U.PostMessageW(ui.window, 0x10, 0, 0)
                    assert ui.proc.wait(timeout=8) == 0


if __name__ == "__main__":
    unittest.main(argv=[__file__])
