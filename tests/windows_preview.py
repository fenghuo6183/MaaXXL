"""Windows-only packaged-app test. All ADB commands go to the local fixture."""
import ctypes as C
from ctypes import wintypes as W
from pathlib import Path
import json
import os
import subprocess
import tempfile
import time

from PIL import Image, ImageDraw, ImageFont, ImageGrab

ROOT = Path.cwd()
EXE = ROOT / "dist" / "MaaXXL.exe"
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

def count(image, rgb):
    return sum(n for n, c in (image.convert("RGB").getcolors(2000000) or []) if c == rgb)

def grab():
    return ImageGrab.grab(window=handle(PREVIEW))

def test(adb):
    if Path(read(PATH)) != adb or enabled(SHOT):
        raise RuntimeError("Isolated test ADB not selected")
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
(ART / "suite.json").write_text(json.dumps(dict(tests=len(checks), skipped=0, failures=0, errors=0)))
