"""Windows-only packaged-app test. All ADB commands go to the local fixture."""
import ctypes as C
from ctypes import wintypes as W
from pathlib import Path
import json
import os
import subprocess
import sys
import tempfile
import shutil
import time

from PIL import Image, ImageDraw, ImageFont, ImageGrab
from make_demo import LANGUAGES

ROOT = Path.cwd()
EXE = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else ROOT / "dist" / "MaaXXL.exe"
DEMO = EXE.parent / "demo"
OPEN_PNG, LOAD_PROFILE, UNLOAD, EXAMPLE, PROFILE, RESULT = range(116, 122)
ART = ROOT / "local" / "preview-check" / "rust-native"
ART.mkdir(exist_ok=True, parents=True)
U = C.windll.user32
U.GetDlgItem.restype = W.HWND
U.SendMessageW.argtypes = [W.HWND, W.UINT, W.WPARAM, W.LPARAM]
U.SendMessageW.restype = W.LPARAM
callback = C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
PATH, PORT, CONNECT, REFRESH, DIAG, SHOT, CLEAR, ZOOM, LIST, STATUS, PREVIEW = range(100, 111)
checks = []
if not __debug__:
    raise RuntimeError("Do not run these checks with -O")

def passed(description):
    print("PASS", description, flush=True)
    checks.append(description)

def wait(fn, label, timeout=12):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if proc.poll() is not None:
            raise RuntimeError(f"app exited {proc.returncode}")
        result = fn()
        if result:
            return result
        time.sleep(0.06)
    raise AssertionError(f"timeout: {label}")

def find():
    wins = []
    @callback
    def check(h, _):
        pid = W.DWORD()
        U.GetWindowThreadProcessId(h, C.byref(pid))
        if pid.value == proc.pid and U.IsWindowVisible(h) and U.GetDlgItem(h, STATUS):
            wins.append(h)
        return True
    U.EnumWindows(check, 0)
    return wins[0] if wins else None

def handle(i):
    h = U.GetDlgItem(window, i)
    assert h, i
    return h

def send(i, msg, w=0, l=0):
    return U.SendMessageW(handle(i), msg, w, l)

def read(i):
    buf = C.create_unicode_buffer(4096)
    send(i, 13, len(buf), C.addressof(buf))
    return buf.value

def edit(i, value):
    buf = C.create_unicode_buffer(value)
    assert send(i, 12, 0, C.addressof(buf))

def enabled(i):
    return bool(U.IsWindowEnabled(handle(i)))

def click(i):
    assert enabled(i), (i, read(STATUS))
    send(i, 0xf5)  # BM_CLICK once, including its BN_CLICKED notification

def status(s):
    try:
        wait(lambda: s in read(STATUS), s)
    except AssertionError:
        print("actual status:", read(STATUS))
        raise

def select(index):
    assert send(LIST, 0x186, index) == index
    U.SendMessageW(window, 0x111, LIST | (1 << 16), handle(LIST))


def choose(button, path):
    """Use only our own process's common file dialog."""
    def find_dialog():
        matches = []
        @callback
        def check(h, _):
            pid = W.DWORD()
            U.GetWindowThreadProcessId(h, C.byref(pid))
            if pid.value == proc.pid and U.IsWindowVisible(h) and U.GetDlgItem(h, 1):
                matches.append(h)
            return True
        U.EnumWindows(check, 0)
        return matches[0] if matches else None
    assert enabled(button)
    U.PostMessageW(handle(button), 0xf5, 0, 0)
    dialog = wait(find_dialog, "file dialog")
    def find_edit():
        edits = []
        @callback
        def collect(h, _):
            cls = C.create_unicode_buffer(64)
            U.GetClassNameW(h, cls, len(cls))
            if cls.value == "Edit" and U.IsWindowVisible(h):
                edits.append(h)
            return True
        U.EnumChildWindows(dialog, collect, 0)
        return edits[0] if len(edits) == 1 else None
    field = wait(find_edit, "file name field", 4)
    name = C.create_unicode_buffer(str(path.resolve()))
    assert U.SendMessageW(field, 12, 0, C.addressof(name))
    U.PostMessageW(U.GetDlgItem(dialog, 1), 0xf5, 0, 0)
    wait(lambda: not U.IsWindow(dialog), "file selected", 5)

def count(image, rgb):
    return sum(n for n, c in (image.convert("RGB").getcolors(2000000) or []) if c == rgb)

def grab():
    return ImageGrab.grab(window=handle(PREVIEW))

def test(adb):
    if Path(read(PATH)) != adb or enabled(SHOT):
        raise RuntimeError("Isolated test ADB not selected")
    click(EXAMPLE)
    status("离线 PNG")
    check_rows("zh-Hans")
    click(UNLOAD)
    assert "无法判断" in read(RESULT) and "可领" not in read(RESULT)
    assert enabled(ZOOM)
    click(CLEAR)
    assert not enabled(ZOOM) and "可领" not in read(RESULT)
    passed("native demo, unload pack without losing pixels, clear")
    click(REFRESH)
    status("已刷新")
    assert send(LIST, 0x18b) == 4 and send(LIST, 0x188) == -1 and not enabled(SHOT)
    assert not read(PORT), "Multiple devices must not preselect a port"
    passed("4 local rows, no implicit selection")
    select(0)
    assert not enabled(SHOT)
    click(DIAG)
    status("离线")
    select(1)
    assert enabled(SHOT) and read(PORT) == "16384"
    send(LIST, 0x100, 0x28)
    assert send(LIST, 0x188) == 2 and not enabled(SHOT)
    assert read(PORT) == "15555"
    click(DIAG)
    status("未授权")
    passed("offline, keyboard selection, unauthorized")
    select(3)
    click(DIAG)
    status("API 28")
    if enabled(SHOT):
        click(SHOT)
        status("系统版本过低")
    passed("Android 9 rejected")
    edit(PORT, "16384")
    click(CONNECT)
    status("端口已连接")
    assert send(LIST, 0x188) == -1 and not enabled(SHOT)
    select(1)
    click(DIAG)
    status("API 35")
    assert "127.0.0.1:16384" in read(STATUS)
    passed("connect port + diagnose second device")
    click(EXAMPLE)
    status("离线 PNG")
    check_rows("zh-Hans")
    adb.with_name("sample.png").write_bytes((DEMO / "zh-Hans/sample.png").read_bytes())
    click(SHOT)
    status("已加载只读截图")
    assert "设备截图需本机模板" in read(RESULT) and "可领" not in read(RESULT)
    click(UNLOAD)
    passed("synthetic profile cannot classify a device screenshot")
    # This pack is marked local only inside the isolated mock. Never attach it to a real device.
    pack = adb.parent / "本机模拟模板"
    shutil.copytree(DEMO / "zh-Hans", pack)
    config = pack / "profile.json"
    config.write_text(config.read_text(encoding="utf-8").replace('"synthetic"', '"local"'), encoding="utf-8")
    choose(LOAD_PROFILE, config)
    status("已加载模板")
    assert "设备截图" in read(122) and "可领" in read(RESULT) and "付费" in read(RESULT)
    click(SHOT)
    status("已加载只读截图")
    assert "可领" in read(RESULT)
    choose(OPEN_PNG, pack / "wrong-page.png")
    status("离线 PNG")
    assert "页面标记" in read(RESULT) and "可领" not in read(RESULT) and "离线 PNG" in read(122)
    choose(OPEN_PNG, pack / "sample.png")
    wait(lambda: "可领" in read(RESULT), "valid sample")
    (pack / "paid.png").unlink()
    choose(LOAD_PROFILE, config)
    status("错误")
    assert "无法判断" in read(RESULT) and not enabled(UNLOAD) and "可领" not in read(RESULT)
    passed("file dialogs, mock device reclassification, bad pack invalidates old verdict")
    colors = []
    cases = [("简体中文 画面预览", "msyh.ttc"), ("繁體中文 畫面預覽", "msjh.ttc"),
             ("English preview", "segoeui.ttf"), ("日本語 プレビュー", "YuGothM.ttc"),
             ("한국어 미리보기", "malgun.ttf")]
    for i, (text, font) in enumerate(cases):
        w, h = (720, 1280) if i % 2 else (1280, 720)
        color = (25 + i * 15, 48, 100)
        colors.append(color)
        image = Image.new("RGB", (w, h), color)
        draw = ImageDraw.Draw(image)
        x, y = w // 2, h // 2
        draw.rounded_rectangle((x-312, y-137, x+312, y+137), 28, fill="#284785")
        fonts = Path(os.environ["WINDIR"]) / "Fonts"
        draw.text((x, y-24), text, font=ImageFont.truetype(str(fonts/font), 46),
                  fill="white", anchor="mm")
        draw.text((x, y+64), "MaaXXL   /   TEST FRAME", anchor="mm", fill="#82dcd7",
                  font=ImageFont.truetype(str(fonts/"segoeui.ttf"), 26))
        image.save(adb.with_name("sample.png"))
        click(SHOT)
        status(f"{w}×{h}")
        wait(lambda: count(grab(), color)>10000,"preview")
        preview = grab()
        preview.save(ART / f"lang{i}.png")
        total = count(preview, color)
        assert total > 10000 and count(preview, (255,255,255)) > 45, (text, total, preview.size)
        assert all(count(preview, old) == 0 for old in colors[:-1])
        if i == 0:
            ImageGrab.grab(window=window).save(ART / "mock-window.png")
            click(ZOOM)
            wait(lambda: read(ZOOM) == "适应窗口" and count(grab(), color) != total, "zoom", 2)
            click(ZOOM)
            assert read(ZOOM) == "原始尺寸"
        passed(f"{text} {w}x{h}, actual pixels {total}")
    click(CLEAR)
    status("已清空")
    wait(lambda: count(grab(), color) == 0, "old pixels removed")
    click(SHOT)
    status("已加载")
    wait(lambda: count(grab(), color) > 10000, "restored frame")
    adb.with_name("sample.png").write_bytes(b"bad")
    click(SHOT)
    status("PNG")
    wait(lambda: count(grab(), color) == 0, "old pixels removed")
    passed("clear and corrupt PNG both discard old pixels")
    image.save(adb.with_name("sample.png"))
    click(SHOT)
    status("已加载")
    select(0)
    wait(lambda: count(grab(), color) == 0, "old pixels removed")
    select(1)
    click(SHOT)
    status("已加载")
    click(REFRESH)
    status("已刷新")
    wait(lambda: count(grab(), color) == 0, "old pixels removed")
    assert not enabled(SHOT)
    passed("device switch and refresh invalidate old pixels")
    select(1)
    click(SHOT)
    status("已加载")
    edit(PATH, "")
    assert not enabled(SHOT) and send(LIST, 0x18b) == 0, "stale selection after editing ADB path"
    wait(lambda: count(grab(), color) == 0, "old pixels after path edit")
    edit(PATH, f'"{adb}"')
    click(REFRESH)
    status("已刷新")
    select(1)
    edit(PORT, "65536")
    click(CONNECT)
    status("65535")
    assert not enabled(SHOT) and send(LIST, 0x18b) == 0
    passed("path edit and failed connect invalidate selection, quoted paths accepted")
    marker = adb.with_name("empty")
    marker.touch()
    click(REFRESH)
    status("未发现本机设备")
    assert send(LIST, 0x18b) == 0 and not enabled(SHOT)
    marker.unlink()
    passed("empty list is distinct from an ADB error")
    click(REFRESH)
    status("已刷新")
    select(1)
    adb.with_name("slow").touch()
    click(SHOT)
    wait(lambda: adb.with_name("started").exists(), "capture started")
    assert not enabled(SHOT)
    select(2)
    status("未授权")
    assert not enabled(REFRESH), "UI must respond while capture is running"
    wait(lambda: enabled(REFRESH), "late result returned")
    assert not enabled(SHOT) and "未授权" in read(STATUS) and count(grab(), color) == 0
    passed("a late frame cannot replace a new selection")

def check_rows(code):
    assert code in read(PROFILE) and "合成示例" in read(PROFILE), read(PROFILE)
    rows = read(RESULT)
    assert ("登录奖励" if code in ("zh-Hant", "ja") else "日常任务") in rows, rows
    for i, state in enumerate(["可领", "已领", "未完成", "付费", "无法判断"], 1):
        assert f"第 {i} 行 · {state}" in rows, rows


def offline(png, profile=None, error=None):
    global proc, window
    args = [str(EXE), "--offline", str(png)]
    if profile:
        args.append(str(profile))
    proc = subprocess.Popen(args)
    window = None
    try:
        window = wait(find, "offline window")
        assert not enabled(REFRESH) and not enabled(SHOT) and not enabled(CONNECT)
        status(error or "离线 PNG")
        assert enabled(ZOOM) == (error is None)
        if error:
            assert "可领" not in read(RESULT)
        elif png.name == "sample.png" and profile:
            check_rows(profile.parent.name)
            if profile.parent.name == "zh-Hans":
                assert not read(PATH) and send(LIST, 0x18b) == 0
                wait(lambda: count(grab(), (20, 38, 62)) > 10000, "synthetic demo pixels")
                ImageGrab.grab(window=window).save(ART / "inspection-demo.png")
        else:
            assert "无法判断" in read(RESULT) and "可领" not in read(RESULT), read(RESULT)
    finally:
        if window:
            U.PostMessageW(window, 0x10, 0, 0)
        proc.wait(timeout=6)
    assert proc.returncode == 0


with tempfile.TemporaryDirectory(prefix="Mock SDK ", dir=ART) as tmp:
    sdk = Path(tmp)
    adb = sdk / "platform-tools" / "adb.exe"
    adb.parent.mkdir()
    csc = Path(os.environ["WINDIR"]) / "Microsoft.NET/Framework64/v4.0.30319/csc.exe"
    subprocess.run([str(csc), "/nologo", "/target:exe", f"/out:{adb}",
                    str(Path(__file__).with_name("mock_adb.cs"))], check=True)
    proc = subprocess.Popen([str(EXE)], env={**os.environ, "ANDROID_SDK_ROOT": str(sdk)})
    window = None
    try:
        window = wait(find, "main window")
        test(adb)
    finally:
        if window:
            U.PostMessageW(window, 0x10, 0, 0)
        try:
            proc.wait(timeout=6)
        except subprocess.TimeoutExpired:
            proc.terminate()
            proc.wait(timeout=3)
            raise
    assert proc.returncode == 0
    passed("clean process exit")
    for code in LANGUAGES:
        folder = DEMO / code
        offline(folder / "sample.png", folder / "profile.json")
        offline(folder / "wrong-page.png", folder / "profile.json")
        passed(f"{code} offline profile, mixed states and wrong-page rejection")
    offline(DEMO / "en/sample.png")
    bad = sdk / "broken.png"
    bad.write_bytes(b"broken")
    offline(bad, error="错误")
    offline(DEMO / "en/sample.png", sdk / "missing.json", error="错误")
    passed("no profile, corrupt file and missing profile")
(ART / "suite.json").write_text(json.dumps(dict(tests=len(checks), skipped=0, failures=0, errors=0)))
