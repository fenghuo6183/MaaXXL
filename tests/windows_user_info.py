"""Exercise the native tools page with isolated, local screenshot fixtures."""
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont
import windows_preview as ui

START, REMOVED_DEVICE_TAB, TITLE, HELP, OUTFITS, ITEMS, CURRENT, STOP, CLEAR, STATUS, RESULTS = range(178, 189)
UPDATE, SYNC_ROLES, SYNC_BAG = 190, 191, 192


def daily_replay(adb, frames):
    """Bounded synthetic lists on copies of local frames. No full-account claims."""
    folder = adb.parent
    for name in ("lobby_final", "card", "item"):
        shutil.copyfile(frames / f"{name}.png", folder / f"{name}.png")
    # Two complete cards (the same profile replayed twice), one outfit per visit.
    with Image.open(frames / "roster.png") as image:
        image.paste("black", (330, 340, 1080, 1787))
        image.paste("black", (0, 680, 330, 1787))
        image.save(folder / "roster.png")
    with Image.open(frames / "wardrobe.png") as image:
        image.paste("black", (638, 1572, 797, 1669))
        image.save(folder / "wardrobe.png")
    # The original grid and detail deliberately mismatch in the Rust negative test.
    with Image.open(frames / "bag.png") as image:
        image.paste("white", (0, 332, 1080, 1650))
        font = ImageFont.truetype(str(Path(os.environ["WINDIR"]) / "Fonts/arialbd.ttf"), 28)
        ImageDraw.Draw(image).text((137, 369), "10008", font=font, anchor="mm", fill="black")
        image.save(folder / "bag.png")
    back = "47 1819 16 "
    visit = ["1005 272 42 wardrobe", back + "card", back + "roster"]
    roles = ["799 1587 40 roster", "114 506 35 card", *visit, "284 506 35 card", *visit, back + "lobby_final"]
    bag = ["63 840 20 bag", "137 311 16 item", "164 149 55 bag", back + "lobby_final"]
    route, step, unknown = (folder / name for name in ("info_route", "info_step", "unknown_tap"))
    for use_roles, use_bag in [(True, False), (False, True), (True, True)]:
        taps = (roles if use_roles else []) + (bag if use_bag else [])
        for i, value in [(SYNC_ROLES, use_roles), (SYNC_BAG, use_bag)]:
            if bool(ui.send(i, ui.BM_GETCHECK)) != value:
                ui.click(i)
        shutil.copyfile(folder / "lobby_final.png", folder / "screen.png")
        route.write_text("\n".join(taps), encoding="ascii")
        step.write_text("0", encoding="ascii")
        ui.click(ui.CLEAR)
        ui.click(ui.LOGIN)
        ui.wait(lambda: ui.enabled(ui.LOGIN), "daily replay", 120)
        log = ui.read(ui.LOG)
        assert not unknown.exists(), unknown.read_text()
        assert int(step.read_text()) == len(taps) and "已返回大厅" in log, (step.read_text(), log[-360:])
        assert ("2 位伙伴" in log) == use_roles and ("1 个道具" in log) == use_bag, log[-360:]
        ui.click(ui.TAB_TOOLS)
        for tab, name, included in [(OUTFITS, "初始造型", use_roles), (ITEMS, "金酒铃", use_bag)]:
            ui.click(tab)
            assert (name in ui.read(RESULTS)) == included, ui.read(RESULTS)
            if included:
                ui.click(CLEAR)
        ui.click(ui.TAB_DAILY)
        print("PASS verified daily route, lobby return and per-tab results", use_roles, use_bag)
    route.unlink()
    Image.new("RGB", (720, 1280), "black").save(folder / "screen.png")


def exercise(adb, frames):
    ui.wait(lambda: ui.enabled(ui.REFRESH), "ready")
    assert not ui.visible(UPDATE)
    ui.add_task("更新数据")
    assert ui.visible(UPDATE) and ui.read(ui.PANEL_TITLE) == "任务设置 · 更新数据"
    assert not ui.send(UPDATE, ui.BM_GETCHECK)
    assert all(ui.client_rect(i)[1] < ui.client_rect(UPDATE)[1] for i in ui.TASKS if ui.visible(i))
    assert [ui.ctrl_text(i) for i in (SYNC_ROLES, SYNC_BAG)] == ["角色识别", "背包识别"]
    assert all(ui.visible(i) and ui.send(i, ui.BM_GETCHECK) for i in (SYNC_ROLES, SYNC_BAG))
    ui.check_visible_layout("daily-sync")
    ui.screenshot("daily-update.png")
    ui.click(ui.NONE)
    ui.click(UPDATE)
    assert "（1）" in ui.ctrl_text(ui.LOGIN)
    ui.click(SYNC_ROLES)
    assert not ui.send(SYNC_ROLES, ui.BM_GETCHECK) and ui.send(SYNC_BAG, ui.BM_GETCHECK)
    ui.click(ui.TAB_TOOLS)
    assert not {176, 177, REMOVED_DEVICE_TAB}.intersection(ui.all_child_ids())
    assert [ui.ctrl_text(i) for i in (OUTFITS, ITEMS)] == ["角色识别", "背包识别"]
    assert all(ui.visible(i) for i in (OUTFITS, ITEMS, START, RESULTS))
    assert not any(ui.visible(i) for i in (ui.DEVICES, ui.PATH, ui.REFRESH, ui.CONNECT, ui.DIAGNOSE))
    tabs = [ui.client_rect(i) for i in (OUTFITS, ITEMS)]
    assert tabs[0][1] == tabs[1][1] and tabs[0][2] < tabs[1][0]
    assert abs(tabs[0][0] + tabs[1][2] - ui.client_size()[0]) <= 3
    assert "连接设置" in ui.ctrl_text(STATUS)
    assert tabs[0][1] > ui.client_rect(ui.TAB_TOOLS)[1]
    assert ui.client_rect(RESULTS)[3] < ui.client_rect(START)[1]
    assert ui.client_rect(CURRENT)[2] < ui.client_rect(START)[0]
    assert ui.ctrl_text(START) == "开始识别" and not ui.enabled(START)
    ui.check_visible_layout("tools-roles")
    ui.screenshot("tools-roles.png")
    ui.click(ITEMS)
    assert "背包" in ui.ctrl_text(TITLE) and not ui.enabled(START)
    ui.check_visible_layout("tools-bag")
    ui.screenshot("tools-bag.png")
    ui.click(ui.TAB_SETTINGS)
    ui.click(ui.NAV_CONNECTION)
    assert Path(ui.read(ui.PATH)) == adb
    ui.check_visible_layout("recognition-connection-settings")
    ui.click(ui.REFRESH)
    ui.wait(lambda: ui.enabled(ui.REFRESH), "refresh")
    ui.select_device(1)
    ui.wait(lambda: ui.enabled(ui.REFRESH), "target")
    ui.click(ui.TAB_DAILY)
    assert ui.enabled(ui.LOGIN)
    ui.click(SYNC_BAG)
    assert not ui.enabled(ui.LOGIN)
    ui.click(SYNC_ROLES)
    assert ui.enabled(ui.LOGIN)
    for roles, bag, expected in [(1, 0, "角色识别"), (0, 1, "背包识别"), (1, 1, "角色识别、背包识别")]:
        for i, checked in ((SYNC_ROLES, roles), (SYNC_BAG, bag)):
            if bool(ui.send(i, ui.BM_GETCHECK)) != bool(checked):
                ui.click(i)
        ui.click(ui.CLEAR)
        ui.click(ui.LOGIN)
        ui.wait(lambda: ui.enabled(ui.LOGIN), "daily recognition returned")
        assert "更新数据" in ui.read(ui.LOG) and expected in ui.read(ui.LOG), ui.read(ui.LOG)[-350:]
    if frames:
        daily_replay(adb, frames)
    ui.click(341)
    assert not ui.visible(UPDATE)
    ui.add_task("更新数据")
    assert ui.visible(UPDATE) and not ui.send(UPDATE, ui.BM_GETCHECK)
    ui.click(ui.TAB_TOOLS)
    ui.click(OUTFITS)
    ui.click(CURRENT)
    flag = adb.with_name("hold_capture")
    flag.touch()
    try:
        ui.click(START)
        ui.wait(lambda: ui.enabled(STOP), "stop available")
        assert not ui.enabled(START)
        ui.click(STOP)
    finally:
        flag.unlink(missing_ok=True)
    ui.wait(lambda: ui.enabled(START), "stopped")
    assert "已停止" in ui.read(STATUS), ui.read(STATUS)
    ui.click(START)
    ui.wait(lambda: ui.enabled(START), "unknown frame")
    assert not ui.enabled(CLEAR) and "选中" in ui.read(STATUS), ui.read(STATUS)
    print("PASS daily optional update, checkboxes, all 3 requests, horizontal tools, cancellation and unknown screen")
    if frames:
        for file, text in (("preview_meng", "未获得"), ("preview_stable", "已获得 · 待解锁"), ("item", "金酒铃    × 10008")):
            if file == "item":
                ui.click(ITEMS)
                assert "孟叔" not in ui.read(RESULTS)
                if not ui.send(CURRENT, ui.BM_GETCHECK):
                    ui.click(CURRENT)
            shutil.copyfile(frames / (file + ".png"), adb.with_name("screen.png"))
            ui.click(START)
            ui.wait(lambda: ui.enabled(START), "selection read")
            assert text in ui.read(RESULTS), (ui.read(STATUS), ui.read(RESULTS))
        ui.click(OUTFITS)
        assert ui.read(RESULTS).count("孟叔") == 1
        assert "未获得" not in ui.read(RESULTS) and "金酒铃" not in ui.read(RESULTS)
        ui.click(ITEMS)
        assert "金酒铃" in ui.read(RESULTS)
        ui.click(ui.TAB_SETTINGS)
        ui.click(ui.NAV_CONNECTION)
        ui.select_device(0)
        ui.click(ui.TAB_TOOLS)
        ui.click(ITEMS)
        assert not ui.enabled(START) and "金酒铃" not in ui.read(RESULTS)
        print("PASS local wardrobe, pending vs unavailable, item, per-tab records, dedup and target isolation")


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
