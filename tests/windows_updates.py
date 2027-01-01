"""Packaged Win32 update test. Uses disposable user data and never runs the staged EXE."""
import hashlib
import json
import os
from pathlib import Path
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


def main():
    resources = Path(sys.argv[2]).resolve()
    exe_bytes = ui.EXE.read_bytes()
    with tempfile.TemporaryDirectory(dir=ui.ART, prefix="Updates ") as tmp:
        base = Path(tmp)
        profile = base / "MaaXXL"
        profile.mkdir()
        pref = profile / "auto-detect.txt"
        pref.write_text("off", encoding="utf8")
        env = {**os.environ, "LOCALAPPDATA": tmp, "APPDATA": tmp}
        target = profile / "updates"
        app = base / "MaaXXL.exe"
        app.write_bytes(exe_bytes)
        write_manifest(app, "program", "91.0.2")
        pack = base / "MaaXXL-resources.zip"
        with ZipFile(resources) as src, ZipFile(pack, "w", ZIP_STORED) as out:
            for name in src.namelist():
                out.writestr(name, b"92.1.0" if name == "VERSION" else src.read(name))
        write_manifest(pack, "resources", "92.1.0")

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
            pick(ui.RESOURCES_LOCAL, pack)
            assert "92.1.0" in ui.read(ui.RESOURCES_STATUS), ui.read(ui.RESOURCES_STATUS)
            assert ui.enabled(ui.PROGRAM_APPLY) and ui.enabled(ui.RESOURCES_APPLY)
            ui.screenshot("updates-ready.png")
            ui.click(ui.PROGRAM_APPLY)
            ui.wait(lambda: ui.enabled(ui.PROGRAM_CHECK), "side-by-side save")
            assert ui.read(ui.PROGRAM_APPLY) == "打开新版目录", ui.read(ui.PROGRAM_STATUS)
            assert (target / "versions/91.0.2/MaaXXL.exe").read_bytes() == exe_bytes
            assert not (target / "resources.zip").exists()
            print("PASS program staged separately, update choices independent")
            valid = pack.read_bytes()
            pack.write_bytes(valid[:-1] + bytes([valid[-1] ^ 1]))
            ui.click(ui.RESOURCES_APPLY)
            ui.wait(lambda: ui.enabled(ui.RESOURCES_CHECK), "bad package rejection")
            assert "校验失败" in ui.read(ui.RESOURCES_STATUS), ui.read(ui.RESOURCES_STATUS)
            assert not (target / "resources.zip").exists()
            assert ui.read(ui.PROGRAM_APPLY) == "打开新版目录"
            print("PASS changed bytes rejected after package selection")
            pack.write_bytes(valid)
            pick(ui.RESOURCES_LOCAL, pack)
            ui.click(ui.RESOURCES_APPLY)
            ui.wait(lambda: ui.enabled(ui.RESTORE_RESOURCES), "resource activation pending")
            assert ui.read(ui.RESOURCES_TITLE) == original
            assert "重启" in ui.read(ui.RESOURCES_STATUS)
            assert (target / "resources.zip").read_bytes() == valid
            ui.screenshot("updates-staged.png")
            close()
            launch()
            assert "92.1.0" in ui.read(ui.RESOURCES_TITLE)
            ui.click(ui.RESTORE_RESOURCES)
            ui.wait(lambda: ui.enabled(ui.PROGRAM_CHECK), "restore pending")
            assert "重启" in ui.read(ui.RESOURCES_STATUS)
            close()
            launch()
            assert ui.read(ui.RESOURCES_TITLE) == original
            assert (target / "resources.previous.zip").read_bytes() == valid
            print("PASS resource activation and rollback across restarts")
            close()
            (target / "resources.zip").write_bytes(b"invalid")
            launch()
            assert ui.read(ui.RESOURCES_TITLE) == original
            assert "已使用内置资源" in ui.read(ui.RESOURCES_STATUS)
            assert pref.read_bytes() == b"off" and ui.EXE.read_bytes() == exe_bytes
            print("PASS damaged installed resource fallback, EXE and preferences unchanged")
        finally:
            if ui.window and ui.proc.poll() is None:
                close()


if __name__ == "__main__":
    main()
