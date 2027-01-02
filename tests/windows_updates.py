"""Packaged Win32 update test. Uses disposable user data and never runs the staged EXE."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
from zipfile import ZipFile, ZIP_STORED

import windows_preview as ui

C, W, U = ui.C, ui.W, ui.U


def pick(button, source):
    """Use only the native file picker owned by this test's MaaXXL process."""
    def dialog():
        dialogs = []

        @ui.callback
        def collect(h, _):
            pid = W.DWORD()
            U.GetWindowThreadProcessId(h, C.byref(pid))
            name = C.create_unicode_buffer(64)
            U.GetClassNameW(h, name, len(name))
            if pid.value == ui.proc.pid and name.value == "#32770" and U.IsWindowVisible(h):
                dialogs.append(h)
            return True

        U.EnumWindows(collect, 0)
        return dialogs[0] if len(dialogs) == 1 else None

    assert ui.enabled(button)
    assert U.PostMessageW(ui.handle(button), ui.BM_CLICK, 0, 0)
    hwnd = ui.wait(dialog, "local update picker")
    fields = []

    @ui.callback
    def collect(h, _):
        name = C.create_unicode_buffer(64)
        U.GetClassNameW(h, name, len(name))
        if name.value == "Edit" and U.IsWindowVisible(h):
            fields.append(h)
        return True

    U.EnumChildWindows(hwnd, collect, 0)
    assert len(fields) == 1, fields
    buf = C.create_unicode_buffer(str(source))
    assert U.SendMessageW(fields[0], 12, 0, C.addressof(buf))
    assert U.PostMessageW(U.GetDlgItem(hwnd, 1), ui.BM_CLICK, 0, 0)
    ui.wait(lambda: not U.IsWindow(hwnd), "file picker closed")
    # The picker can disappear before its callback has started the check.
    # A re-enabled picker alone can therefore still belong to the previous state.
    apply = ui.PROGRAM_APPLY if button == ui.PROGRAM_LOCAL else ui.RESOURCES_APPLY
    ui.wait(lambda: ui.enabled(button) and ui.enabled(apply), "package ready for confirmation")


def write_manifest(path, kind, version):
    data = path.read_bytes()
    manifest = dict(kind=kind, version=version, size=len(data), sha256=hashlib.sha256(data).hexdigest())
    path.with_name(kind + ".json").write_text(json.dumps(manifest), encoding="utf8")


def rewrite_pack(source, destination, version):
    """Copy one delivered category pack with only VERSION changed for the fixture."""
    with ZipFile(source) as src, ZipFile(destination, "w", ZIP_STORED) as out:
        for name in src.namelist():
            out.writestr(name, version.encode() if name == "VERSION" else src.read(name))


def main():
    delivered = Path(sys.argv[2]).resolve()
    manifest = json.loads((delivered / "resources.json").read_text(encoding="utf8"))
    assert manifest["kind"] == "resources", manifest
    chosen = [p for p in manifest["packs"] if p["id"] in ("guild", "help")]
    assert len(chosen) == 2, [p["id"] for p in manifest["packs"]]
    exe_bytes = ui.EXE.read_bytes()
    with tempfile.TemporaryDirectory(dir=ui.ART, prefix="Updates ") as tmp:
        base = Path(tmp)
        source_dir = ui.EXE.parent
        packaged = ((source_dir / "resource/resources.json").is_file()
                    and (source_dir / "config").is_dir() and (source_dir / "data").is_dir())
        if packaged:
            # Exercise the folder layout on a disposable copy of the delivered app.
            root = base / "app"
            (root / "config").mkdir(parents=True)
            (root / "data").mkdir()
            (root / "cache").mkdir()
            (root / "logs").mkdir()
            shutil.copytree(source_dir / "resource", root / "resource")
            shutil.copyfile(source_dir / "MaaXXL.exe", root / "MaaXXL.exe")
            ui.EXE = root / "MaaXXL.exe"
            profile = root
            pref = profile / "config" / "auto-detect.txt"
            target = profile / "data" / "updates"
        else:
            profile = base / "MaaXXL"
            profile.mkdir()
            pref = profile / "auto-detect.txt"
            target = profile / "updates"
        pref.write_text("off", encoding="utf8")
        env = {**os.environ, "LOCALAPPDATA": tmp, "APPDATA": tmp, "MAAXXL_NO_AUTO_UPDATE": "1"}
        app = base / "MaaXXL.exe"
        app.write_bytes(exe_bytes)
        write_manifest(app, "program", "91.0.2")

        delivery = base / "delivery"
        delivery.mkdir()
        versions = {"guild": "92.1.0", "help": "93.2.0"}
        packs = []
        for item in chosen:
            destination = delivery / item["file"]
            rewrite_pack(delivered / item["file"], destination, versions[item["id"]])
            data = destination.read_bytes()
            packs.append({**item, "version": versions[item["id"]], "size": len(data),
                          "sha256": hashlib.sha256(data).hexdigest()})
        (delivery / "resources.json").write_text(
            json.dumps({"kind": "resources", "packs": packs}, ensure_ascii=False), encoding="utf8")
        guild = delivery / next(p["file"] for p in packs if p["id"] == "guild")
        help_pack = delivery / next(p["file"] for p in packs if p["id"] == "help")
        guild_valid = guild.read_bytes()

        def launch():
            ui.proc = subprocess.Popen([str(ui.EXE)], cwd=base, env=env)
            ui.window = ui.wait(ui.find, "MaaXXL main window")
            ui.wait(lambda: "MaaXXL 已启动" in ui.read(ui.LOG), "startup log")
            ui.click(ui.TAB_SETTINGS)
            ui.click(ui.NAV_UPDATES)
            ui.check_visible_layout("updates")
            print(ui.read(ui.PROGRAM_TITLE), ui.read(ui.RESOURCES_TITLE), ui.read(ui.RESOURCES_STATUS))

        def close():
            assert U.PostMessageW(ui.window, 0x10, 0, 0)
            assert ui.proc.wait(timeout=8) == 0
            ui.window = None

        try:
            launch()
            original = ui.read(ui.RESOURCES_TITLE)
            assert "内置" in original
            pick(ui.PROGRAM_LOCAL, app)
            assert "91.0.2" in ui.read(ui.PROGRAM_STATUS), ui.read(ui.PROGRAM_STATUS)
            assert not target.exists(), "checking must not install"
            assert ui.enabled(ui.PROGRAM_APPLY) and not ui.enabled(ui.RESOURCES_APPLY)
            pick(ui.RESOURCES_LOCAL, guild)
            status = ui.read(ui.RESOURCES_STATUS)
            assert "2 个资源包" in status and "本地包" in status, status
            assert ui.read(ui.RESOURCES_APPLY) == "安装全部", ui.read(ui.RESOURCES_APPLY)
            assert ui.enabled(ui.PROGRAM_APPLY) and ui.enabled(ui.RESOURCES_APPLY)
            ui.screenshot("updates-ready.png")
            ui.click(ui.PROGRAM_APPLY)
            ui.wait(lambda: ui.enabled(ui.PROGRAM_CHECK), "side-by-side save")
            assert ui.read(ui.PROGRAM_APPLY) == "打开新版目录", ui.read(ui.PROGRAM_STATUS)
            assert (target / "versions/91.0.2/MaaXXL.exe").read_bytes() == exe_bytes
            assert not (target / "packs").exists() and not (target / "resources.zip").exists()
            print("PASS program staged separately, update choices independent")

            # Corrupt one selected pack after the manifest was checked: the other pack
            # must still install while the failure is reported for the damaged one.
            guild.write_bytes(guild_valid[:-1] + bytes([guild_valid[-1] ^ 1]))
            ui.click(ui.RESOURCES_APPLY)
            ui.wait(lambda: ui.enabled(ui.RESTORE_RESOURCES), "partial resource install")
            status = ui.read(ui.RESOURCES_STATUS)
            assert "帮助模板 v93.2.0" in status and "部分失败：公会模板" in status, status
            assert "校验失败" in status and "重启" in status, status
            assert (target / "packs/help-93.2.0.zip").exists()
            assert not (target / "packs/guild-92.1.0.zip").exists()
            assert not ui.enabled(ui.RESOURCES_APPLY) and not ui.enabled(ui.RESOURCES_CHECK)
            assert ui.read(ui.PROGRAM_APPLY) == "打开新版目录"
            ui.screenshot("updates-partial.png")
            print("PASS damaged selected pack rejected while another pack still installs")
            close()

            launch()
            title = ui.read(ui.RESOURCES_TITLE)
            assert "v93.2.0" in title and "已安装 · 1 个包" in title, title
            ui.click(ui.RESTORE_RESOURCES)
            ui.wait(lambda: "重启" in ui.read(ui.RESOURCES_STATUS), "restore pending")
            assert not ui.enabled(ui.RESTORE_RESOURCES)
            close()
            launch()
            assert ui.read(ui.RESOURCES_TITLE) == original
            assert (target / "packs.previous.json").exists()
            assert not (target / "resources.previous.zip").exists()
            print("PASS partial pack activation and rollback across restarts")

            guild.write_bytes(guild_valid)
            pick(ui.RESOURCES_LOCAL, guild)
            status = ui.read(ui.RESOURCES_STATUS)
            assert "2 个资源包" in status, status
            ui.click(ui.RESOURCES_APPLY)
            ui.wait(lambda: ui.enabled(ui.RESTORE_RESOURCES), "both packs staged")
            status = ui.read(ui.RESOURCES_STATUS)
            assert "2 个资源包已就绪" in status and "部分失败" not in status, status
            assert "公会模板 v92.1.0" in status and "帮助模板 v93.2.0" in status, status
            assert (target / "packs/guild-92.1.0.zip").read_bytes() == guild_valid
            assert (target / "packs/help-93.2.0.zip").exists()
            assert not (target / "resources.zip").exists()
            ui.screenshot("updates-staged.png")
            close()
            launch()
            title = ui.read(ui.RESOURCES_TITLE)
            assert "v93.2.0" in title and "已安装 · 2 个包" in title, title
            assert pref.read_bytes() == b"off" and ui.EXE.read_bytes() == exe_bytes
            if packaged:
                assert (profile / "logs" / "MaaXXL.log").is_file()
                assert "MaaXXL 已启动" in (profile / "logs" / "MaaXXL.log").read_text(encoding="utf8")
                assert not (base / "MaaXXL" / "updates").exists()
            print("PASS two category packs install, activate and keep preferences unchanged")
            close()

            (target / "packs/help-93.2.0.zip").write_bytes(b"invalid")
            launch()
            assert ui.read(ui.RESOURCES_TITLE) == original
            assert "已使用内置资源" in ui.read(ui.RESOURCES_STATUS)
            assert pref.read_bytes() == b"off" and ui.EXE.read_bytes() == exe_bytes
            print("PASS damaged installed pack fallback, EXE and preferences unchanged")
        finally:
            if ui.window and ui.proc.poll() is None:
                close()


if __name__ == "__main__":
    main()
