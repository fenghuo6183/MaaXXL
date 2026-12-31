"""Windows-only packaged-app test. All ADB commands go to the local fixture."""
import ctypes as C
from ctypes import wintypes as W
from pathlib import Path
import hashlib
import json
import os
import struct
import subprocess
import sys
import tempfile
import shutil
import time

from PIL import Image, ImageChops, ImageDraw, ImageFont, ImageGrab

ROOT = Path.cwd()
EXE = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else ROOT / "dist" / "MaaXXL.exe"
DEMO = EXE.parent / "demo"
SAMPLES = {"zh-Hans": ("简体中文", "日常任务"), "zh-Hant": ("繁体中文", "登录奖励")}
OPEN_PNG, LOAD_PROFILE, UNLOAD, HANS, PROFILE, RESULT, RESULT_TITLE, HANT = range(116, 124)
SOURCE, ROWS, ROW_HINT = 124, 125, 126
CYAN, DARK = (0, 229, 255), (20, 38, 62)
LARGE_BUTTON = (800, 380, 300, 200)
LB_GETCURSEL, LB_GETTEXT, LB_GETTEXTLEN, LB_GETCOUNT = range(0x188, 0x18c)
LB_GETITEMRECT = 0x198
VK_UP, VK_DOWN, VK_ESCAPE, VK_TAB = 0x26, 0x28, 0x1b, 0x09
ART = ROOT / "local" / "preview-check" / "rust-native"
ART.mkdir(exist_ok=True, parents=True)
SUITE = ART / "suite.json"
U = C.windll.user32
U.GetDlgItem.restype = W.HWND
U.SendMessageW.argtypes = [W.HWND, W.UINT, W.WPARAM, W.LPARAM]
U.SendMessageW.restype = W.LPARAM
U.PostMessageW.argtypes = U.SendMessageW.argtypes
callback = C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
PATH, PORT, CONNECT, REFRESH, DIAG, SHOT, CLEAR, ZOOM, LIST, STATUS, PREVIEW = range(100, 111)
checks = []
if not __debug__:
    raise RuntimeError("Do not run these checks with -O")

def passed(description):
    print("PASS", description, flush=True)
    checks.append(description)

def require_x64(path):
    with path.open("rb") as binary:
        dos = binary.read(64)
        assert len(dos) == 64 and dos[:2] == b"MZ", f"{path.name}: invalid DOS header"
        offset, = struct.unpack_from("<I", dos, 0x3c)
        binary.seek(offset)
        header = binary.read(26)
    assert len(header) == 26 and header[:4] == b"PE\0\0", f"{path.name}: invalid PE header"
    machine, = struct.unpack_from("<H", header, 4)
    magic, = struct.unpack_from("<H", header, 24)
    assert (machine, magic) == (0x8664, 0x020b), f"{path.name}: expected Windows x64 (AMD64 / PE32+)"

def check_demo():
    assert {p.name for p in DEMO.iterdir()} == set(SAMPLES), "演示目录应只包含简中和繁中"
    for code in SAMPLES:
        folder = DEMO / code
        assert {p.name for p in folder.iterdir()} == {
            "profile.json", "sample.png", "wrong-page.png", "anchor1.png", "anchor2.png",
            "claimable.png", "claimed.png", "incomplete.png", "paid.png",
        }, code
        profile = json.loads((folder / "profile.json").read_text(encoding="utf-8"))
        assert profile["source"] == "synthetic" and profile["language"] == code, code
    passed("only two Chinese synthetic packs, complete and correctly labelled")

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
    # ImageGrab can return part of the previous composite just after a resize.
    # Finish pending paints without invalidating the preview on behalf of the app.
    U.UpdateWindow(handle(PREVIEW))
    C.windll.dwmapi.DwmFlush()
    return ImageGrab.grab(window=handle(PREVIEW))


def check_empty_rows():
    assert send(ROWS, LB_GETCOUNT) == 0 and send(ROWS, LB_GETCURSEL) == -1
    assert not U.IsWindowVisible(handle(ROWS))
    assert "第 1 行" not in read(RESULT)
    assert count(grab(), CYAN) == 0, "old highlight still visible"


def check_row_controls():
    item_height = send(ROWS, 0x1a1, 0)  # LB_GETITEMHEIGHT
    assert item_height > 0
    for control, name in [(ROWS, "listbox"), (RESULT, "edit")]:
        hwnd = handle(control)
        cls, rect = C.create_unicode_buffer(64), W.RECT()
        assert U.GetClassNameW(hwnd, cls, len(cls)) and cls.value.lower() == name
        assert U.IsWindowVisible(hwnd) and enabled(control)
        assert U.GetClientRect(hwnd, C.byref(rect)) and rect.right > 0 and rect.bottom >= item_height
        assert U.GetWindowLongW(hwnd, -16) & 0x10000, name  # WS_TABSTOP
    style = U.GetWindowLongW(handle(ROWS), -16)  # GWL_STYLE
    assert style & 1  # LBS_NOTIFY
    assert not style & (0x0008 | 0x0800 | 0x4000)  # MULTIPLESEL, EXTENDEDSEL, NOSEL
    assert U.GetWindowLongW(handle(RESULT), -16) & 0x800  # ES_READONLY


def check_row_list():
    """Read native controls, including the report selection, without touching the clipboard."""
    check_row_controls()
    report = read(RESULT)
    assert send(ROWS, LB_GETCOUNT) == 5 and send(ROWS, LB_GETCURSEL) == -1
    labels = report.splitlines()[1:]
    assert len(labels) == 5, report
    for i, expected in enumerate(labels):
        length = send(ROWS, LB_GETTEXTLEN, i)
        assert 0 < length < 256
        text = C.create_unicode_buffer(length + 1)
        assert send(ROWS, LB_GETTEXT, i, C.addressof(text)) > 0
        assert text.value == expected, (i, text.value, expected)
    send(RESULT, 0xb1, 0, -1)  # EM_SETSEL, EM_GETSEL on the short Chinese report
    assert send(RESULT, 0xb0) == len(report) << 16, "report must be selectable in full"
    send(RESULT, 0xb1, 0, 0)
    assert count(grab(), CYAN) == 0, "unexpected initial highlight"


def click_first_row():
    # Let the LISTBOX handle hit testing and send its own LBN_SELCHANGE.
    rect = W.RECT()
    assert send(ROWS, LB_GETITEMRECT, 0, C.addressof(rect)) != -1
    assert rect.top >= 0 and rect.bottom > rect.top
    point = (rect.left + 8) | (((rect.top + rect.bottom) // 2) << 16)
    assert U.PostMessageW(handle(ROWS), 0x201, 1, point)  # WM_LBUTTONDOWN, MK_LBUTTON
    assert U.PostMessageW(handle(ROWS), 0x202, 0, point)  # WM_LBUTTONUP
    wait(lambda: send(ROWS, LB_GETCURSEL) == 0, "mouse selects first row")


def post_key(control, key):
    assert U.PostMessageW(handle(control), 0x100, key, 1)  # WM_KEYDOWN
    assert U.PostMessageW(handle(control), 0x101, key, 0xc0000001)  # WM_KEYUP


def row_key(key, index):
    post_key(ROWS, key)
    wait(lambda: send(ROWS, LB_GETCURSEL) == index, f"key {key} selects index {index}")


class GuiThreadInfo(C.Structure):
    _fields_ = [
        ("cbSize", W.DWORD), ("flags", W.DWORD), ("active", W.HWND), ("focus", W.HWND),
        ("capture", W.HWND), ("menuOwner", W.HWND), ("moveSize", W.HWND),
        ("caret", W.HWND), ("caretRect", W.RECT),
    ]


def check_tab_cycle():
    # Read the test window's own focus, even if the desktop foreground changes.
    thread = U.GetWindowThreadProcessId(W.HWND(window), None)
    assert thread
    info = GuiThreadInfo(cbSize=C.sizeof(GuiThreadInfo))

    def focused(control):
        assert U.GetGUIThreadInfo(thread, C.byref(info))
        return info.focus == handle(control)

    click_first_row()
    wait(lambda: focused(ROWS), "row list has focus")
    previous = ROWS
    for target in (RESULT, ZOOM, CLEAR, OPEN_PNG, LOAD_PROFILE, UNLOAD, HANS, HANT, ROWS):
        post_key(previous, VK_TAB)
        wait(lambda: focused(target), f"Tab from {previous} to {target}", timeout=3)
        if target == RESULT:
            assert send(ROWS, LB_GETCURSEL) == 0 and count(grab(), CYAN)
            post_key(RESULT, VK_ESCAPE)
            wait(lambda: send(ROWS, LB_GETCURSEL) == -1, "Escape from the report")
            assert focused(RESULT) and not count(grab(), CYAN)
        previous = target
    # Escape cleared the selection. Down starts at the first row again.
    row_key(VK_DOWN, 0)
    check_focus("zh-Hans", 0)
    row_key(VK_DOWN, 1)
    check_focus("zh-Hans", 1)
    row_key(VK_ESCAPE, -1)
    passed("offline Tab cycle through the report, Escape and arrow navigation")


def highlight_interior(frame):
    """Measure the cyan extent across the entire preview, including any stale marks."""
    diff = ImageChops.difference(frame, Image.new("RGB", frame.size, CYAN))
    r, g, b = diff.split()
    mask = ImageChops.lighter(ImageChops.lighter(r, g), b).point(lambda v: 0 if v else 255)
    bounds = mask.getbbox()
    assert bounds, "selection did not draw a cyan frame"
    x, y, right, bottom = bounds
    assert x >= 2 and y >= 2 and right + 2 <= frame.width and bottom + 2 <= frame.height, bounds
    inner = (x + 2, y + 2, right - 2, bottom - 2)
    assert mask.crop(inner).getbbox() is None, "highlight obscures the button"
    return inner


def check_focus(code, index, *, before=None, original=False):
    assert send(ROWS, LB_GETCURSEL) == index, index
    frame = grab().convert("RGB")
    inner = highlight_interior(frame)
    expected = (before if before is not None else frame).copy()
    folder = DEMO / code
    profile = json.loads((folder / "profile.json").read_text(encoding="utf-8"))
    x, y, w, h = profile["buttons"][index]
    if original:
        # Panning at 1:1 is allowed. Compare the entire visible button to the independent PNG.
        with Image.open(folder / "sample.png") as sample:
            button = sample.crop((x, y, x + w, y + h)).convert("RGB")
        assert frame.crop(inner).size == button.size, (code, index, inner)
        expected.paste(button, inner)
    else:
        width, height = profile["canvas"]
        scale = min(1, (frame.width - 24) / width, (frame.height - 24) / height)
        dw, dh = int(width * scale + 0.5), int(height * scale + 0.5)
        left, top = (frame.width - dw) // 2, (frame.height - dh) // 2
        # The fitted frame has a 12px margin. Round the button's two edges outwards.
        target = (left + x * dw // width, top + y * dh // height,
                  left + ((x + w) * dw + width - 1) // width,
                  top + ((y + h) * dh + height - 1) // height)
        assert inner == target, (code, index, frame.size, inner, target)
    # PIL uses inclusive endpoints. Neither 2px stroke may cross into the button.
    draw = ImageDraw.Draw(expected)
    left, top, right, bottom = inner
    for pad, color in [(4, DARK), (2, CYAN)]:
        box = (left - pad, top - pad, right + pad - 1, bottom + pad - 1)
        draw.rectangle(box, outline=color, width=2)
    changed = ImageChops.difference(frame, expected).getbbox()
    assert changed is None, (code, index, "border or button pixels differ", changed)
    return frame


def exercise_focus(code):
    report = read(RESULT), read(RESULT_TITLE), read(SOURCE)
    before = grab().convert("RGB")
    click_first_row()
    first = check_focus(code, 0, before=before)
    row_key(VK_DOWN, 1)
    check_focus(code, 1, before=before)
    row_key(VK_UP, 0)
    assert check_focus(code, 0, before=before).tobytes() == first.tobytes()
    row_key(VK_ESCAPE, -1)
    assert grab().convert("RGB").tobytes() == before.tobytes(), "Escape must remove both strokes"
    click_first_row()
    passed(f"{code} native mouse, arrows, Escape, report and two-tone frame")

    rect = W.RECT()
    assert U.GetWindowRect(window, C.byref(rect))
    size = rect.right - rect.left, rect.bottom - rect.top
    compact = (814, 558) if size != (814, 558) else (960, 680)
    try:
        assert U.SetWindowPos(window, 0, 0, 0, *compact, 0x16)  # no move, z-order or activation
        check_row_controls()
        assert check_focus(code, 0).size != first.size
        row_key(VK_ESCAPE, -1)
        click(ZOOM)
        assert read(ZOOM) == "适应窗口"
        centered = grab().convert("RGB")
        click_first_row()
        check_focus(code, 0, original=True)
        for index in range(1, 5):  # include paid and unknown rows
            row_key(VK_DOWN, index)
            check_focus(code, index, original=True)
        row_key(VK_ESCAPE, -1)
        assert grab().convert("RGB").tobytes() == centered.tobytes(), "Escape must recenter 1:1"
        row_key(0x23, 4)  # End
        check_focus(code, 4, original=True)
        click(ZOOM)
        assert read(ZOOM) == "原始尺寸"
        check_focus(code, 4)
    finally:
        assert U.SetWindowPos(window, 0, 0, 0, *size, 0x16)
    assert U.RedrawWindow(handle(PREVIEW), None, None, 0x101)  # INVALIDATE | UPDATENOW
    check_focus(code, 4, before=before)
    assert (read(RESULT), read(RESULT_TITLE), read(SOURCE)) == report
    passed(f"{code} resize, 1:1 pan, unknown row, fit and repaint preserve the selection")


def test(adb):
    if Path(read(PATH)) != adb or enabled(SHOT):
        raise RuntimeError("Isolated test ADB not selected")
    click(HANS)
    status("离线 PNG")
    check_rows("zh-Hans")
    click_first_row()
    check_focus("zh-Hans", 0)
    click(UNLOAD)
    assert "无法判断" in read(RESULT) and "可领" not in read(RESULT)
    assert enabled(ZOOM)
    check_empty_rows()
    click(CLEAR)
    assert not enabled(ZOOM) and "可领" not in read(RESULT)
    check_empty_rows()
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
    click(HANS)
    status("离线 PNG")
    check_rows("zh-Hans")
    adb.with_name("sample.png").write_bytes((DEMO / "zh-Hans/sample.png").read_bytes())
    click(SHOT)
    status("已加载只读截图")
    source = read(SOURCE)
    assert "设备截图" in source and "1280×720" in source and read(PORT) in source
    assert "设备截图需本机模板" in read(RESULT) and "可领" not in read(RESULT)
    check_empty_rows()
    click(UNLOAD)
    passed("synthetic profile cannot classify a device screenshot")
    # This pack is marked local only inside the isolated mock. Never attach it to a real device.
    pack = adb.parent / "本机模拟模板"
    shutil.copytree(DEMO / "zh-Hans", pack)
    config = pack / "profile.json"
    config.write_text(config.read_text(encoding="utf-8").replace('"synthetic"', '"local"'), encoding="utf-8")
    choose(LOAD_PROFILE, config)
    status("已加载模板")
    assert read(SOURCE) == source
    assert "设备截图" in read(RESULT_TITLE) and "可领" in read(RESULT) and "付费" in read(RESULT)
    check_row_list()
    click_first_row()
    check_focus("zh-Hans", 0)
    click(SHOT)
    status("已加载只读截图")
    assert "可领" in read(RESULT)
    check_row_list()
    click_first_row()
    check_focus("zh-Hans", 0)
    choose(OPEN_PNG, pack / "wrong-page.png")
    status("离线 PNG")
    assert "离线 PNG" in read(SOURCE) and "wrong-page.png" in read(SOURCE)
    assert "页面标记" in read(RESULT) and "可领" not in read(RESULT) and "离线 PNG" in read(RESULT_TITLE)
    check_mismatch()
    choose(OPEN_PNG, pack / "sample.png")
    wait(lambda: "可领" in read(RESULT), "valid sample")
    check_row_list()
    click_first_row()
    check_focus("zh-Hans", 0)
    (pack / "paid.png").unlink()
    choose(LOAD_PROFILE, config)
    status("错误")
    assert "无法判断" in read(RESULT) and not enabled(UNLOAD) and "可领" not in read(RESULT)
    check_empty_rows()
    passed("file dialogs, mock device reclassification, bad pack invalidates old verdict")
    colors = []
    cases = [("简体中文 画面预览", "测试画面", "msyh.ttc"),
             ("繁體中文 畫面預覽", "測試畫面", "msjh.ttc")]
    for i, (text, caption, font) in enumerate(cases):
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
        draw.text((x, y+64), caption, anchor="mm", fill="#82dcd7",
                  font=ImageFont.truetype(str(fonts/font), 26))
        image.save(adb.with_name("sample.png"))
        click(SHOT)
        status(f"{w}×{h}")
        wait(lambda: count(grab(), color)>10000,"preview")
        preview = grab()
        preview.save(ART / f"lang{i}.png")
        total = count(preview, color)
        # The portrait preview is smaller in the tabbed layout, so fewer pure-white text pixels survive scaling.
        assert total > 10000 and count(preview, (255,255,255)) > 10, (text, total, preview.size)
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
    assert "尚未载入" in read(SOURCE)
    assert not enabled(SHOT) and "未授权" in read(STATUS) and count(grab(), color) == 0
    check_empty_rows()
    passed("a late frame cannot replace a new selection")

    # A delayed *matching* image could resurrect all five rows if Clear loses the race.
    adb.with_name("slow").unlink()
    adb.with_name("started").unlink()
    shutil.copyfile(DEMO / "zh-Hans/paid.png", pack / "paid.png")
    shutil.copyfile(pack / "sample.png", adb.with_name("sample.png"))
    select(1)
    choose(LOAD_PROFILE, config)
    status("已加载模板")
    click(SHOT)
    status("已加载只读截图")
    check_row_list()
    click_first_row()
    check_focus("zh-Hans", 0)
    adb.with_name("slow").touch()
    click(SHOT)
    wait(lambda: adb.with_name("started").exists(), "matching capture started")
    assert send(ROWS, LB_GETCOUNT) == 0 and not U.IsWindowVisible(handle(ROWS))
    click(CLEAR)
    assert not enabled(REFRESH), "clear must occur before the delayed capture returns"
    check_empty_rows()
    wait(lambda: enabled(REFRESH), "discarded late matching capture")
    assert "尚未载入" in read(SOURCE) and not enabled(ZOOM)
    check_empty_rows()
    passed("clear discards a late matching frame, rows, selection and highlight")


def check_mismatch():
    check_empty_rows()
    report = read(RESULT)
    assert "打开" in report and "加载" in report and "模板" in report, report


def check_rows(code):
    language, page = SAMPLES[code]
    assert read(PROFILE) == f"合成示例 · {language} · {page}", read(PROFILE)
    rows = read(RESULT)
    assert page in rows and "双标记匹配" in rows, rows
    for i, state in enumerate(["可领", "已领", "未完成", "付费", "无法判断"], 1):
        assert f"第 {i} 行 · {state}" in rows, rows
    check_row_list()


def check_switching(scratch):
    status("1280×720")
    check_rows("zh-Hans")
    check_tab_cycle()
    assert read(HANS) == "简中示例" and read(HANT) == "繁中示例"
    click(ZOOM)
    assert read(ZOOM) == "适应窗口"
    for code, button, size, name in [
        ("zh-Hant", HANT, "720×1024", "inspection-demo-hant.png"),
        ("zh-Hans", HANS, "1280×720", "inspection-demo.png"),
    ]:
        click(button)
        status(size)
        check_rows(code)
        assert read(ZOOM) == "原始尺寸", "切换示例应恢复全图预览"
        wait(lambda: count(grab(), (20, 38, 62)) > 10000, "synthetic demo pixels")
        ImageGrab.grab(window=window).save(ART / name)
        exercise_focus(code)
    passed("offline --demo, switch between both Chinese samples and back")
    choose(OPEN_PNG, DEMO / "zh-Hant/sample.png")
    status("720×1024")
    assert "比例或尺寸不符" in read(RESULT) and "可领" not in read(RESULT)
    check_mismatch()
    choose(LOAD_PROFILE, DEMO / "zh-Hant/profile.json")
    status("已加载模板")
    check_rows("zh-Hant")
    click_first_row()
    check_focus("zh-Hant", 0)
    passed("wrong layout clears old rows, matching traditional Chinese pack restores them")
    old_pack = scratch / "old-pack"
    shutil.copytree(DEMO / "zh-Hant", old_pack)
    config = old_pack / "profile.json"
    data = json.loads(config.read_text(encoding="utf-8"))
    data["language"] = "en"
    config.write_text(json.dumps(data), encoding="utf-8")
    choose(LOAD_PROFILE, config)
    status("模板仅支持简体中文")
    assert "繁体中文" in read(STATUS) and read(PROFILE) == "未加载模板"
    assert enabled(ZOOM) and not enabled(UNLOAD)
    assert "无法判断" in read(RESULT) and "可领" not in read(RESULT)
    check_empty_rows()
    passed("unsupported language preserves preview and removes prior verdict")


def oversized_sample(scratch):
    """Enlarge a synthetic button and scene without changing the distributed pack."""
    pack = scratch / "oversized"
    shutil.copytree(DEMO / "zh-Hans", pack)
    config = pack / "profile.json"
    data = json.loads(config.read_text(encoding="utf-8"))
    data["buttons"] = [LARGE_BUTTON]
    config.write_text(json.dumps(data), encoding="utf-8")
    for state in ("claimable", "claimed", "incomplete", "paid"):
        path = pack / f"{state}.png"
        with Image.open(path) as image:
            button = image.resize(LARGE_BUTTON[2:], Image.Resampling.NEAREST)
        button.save(path)
    png = pack / "large.png"
    with Image.open(pack / "sample.png") as sample, Image.open(pack / "claimable.png") as button:
        sample.paste(button, LARGE_BUTTON[:2])
        sample.resize((3840, 2160), Image.Resampling.NEAREST).save(png)
    return png, config


def check_oversized(png):
    assert send(ROWS, LB_GETCOUNT) == 1 and "第 1 行 · 可领" in read(RESULT), read(RESULT)
    report, source, hint = read(RESULT), read(SOURCE), read(ROW_HINT)
    with Image.open(png) as image:
        original = image.convert("RGB")
    assert U.SetWindowPos(window, 0, 0, 0, 814, 558, 0x16)
    fitted = grab().convert("RGB")
    click(ZOOM)
    assert read(ZOOM) == "适应窗口"
    centered = grab().convert("RGB")
    assert centered.width < 900 and centered.height < 600 and not count(centered, CYAN)
    row_key(0x24, 0)  # Home
    # Change one axis at a time without reselecting. Only cropped edges are dashed.
    for size in [(814, 558), (814, 920), (1420, 920), (1420, 558), (814, 558)]:
        assert U.SetWindowPos(window, 0, 0, 0, *size, 0x16)
        assert send(ROWS, LB_GETCURSEL) == 0 and U.IsWindowVisible(handle(ROW_HINT))
        frame = grab().convert("RGB")
        w, h = frame.size
        x, y, right, bottom = highlight_interior(frame)
        # Center the 3× target, reserving 4 px per side for the two strokes.
        bx, by, bw, bh = (v * 3 for v in LARGE_BUTTON)
        dx, dy = (w - bw + 1) // 2, (h - bh + 1) // 2
        left, top = bx - dx, by - dy
        expected = (max(4, dx), max(4, dy), min(w - 4, dx + bw), min(h - 4, dy + bh))
        assert (x, y, right, bottom) == expected, (frame.size, expected)
        pixels = original.crop((left + x, top + y, left + right, top + bottom))
        assert frame.crop(expected).tobytes() == pixels.tobytes(), "1:1 content changed"
        clip_x, clip_y = w < bw + 8, h < bh + 8
        for box, dashed in [
            ((x - 2, y, x, bottom), clip_x), ((right, y, right + 2, bottom), clip_x),
            ((x, y - 2, right, y), clip_y), ((x, bottom, right, bottom + 2), clip_y),
        ]:
            edge = frame.crop(box)
            cyan, dark = count(edge, CYAN), count(edge, DARK)
            assert cyan + dark == edge.width * edge.height and cyan > 0, box
            assert (dark > 0) == dashed, (box, dashed)
        if clip_x or clip_y:
            assert "虚线" in read(ROW_HINT) and "适应窗口" in read(ROW_HINT)
        else:
            assert read(ROW_HINT) == hint
    ImageGrab.grab(window=window).save(ART / "oversized-selection.png")
    assert U.RedrawWindow(handle(PREVIEW), None, None, 0x101)
    assert grab().convert("RGB").tobytes() == frame.tobytes()
    row_key(VK_ESCAPE, -1)
    assert read(ROW_HINT) == hint and grab().convert("RGB").tobytes() == centered.tobytes()
    click_first_row()
    # LB_GETCURSEL can change before the mouse notification finishes painting.
    wait(lambda: grab().convert("RGB").tobytes() == frame.tobytes(), "mouse matches Home at 1:1")
    click(ZOOM)
    assert send(ROWS, LB_GETCURSEL) == 0 and read(ROW_HINT) == hint
    x, y, right, bottom = highlight_interior(grab().convert("RGB"))
    assert x > 4 and y > 4 and right < fitted.width - 4 and bottom < fitted.height - 4
    row_key(VK_ESCAPE, -1)
    assert grab().convert("RGB").tobytes() == fitted.tobytes()
    assert (read(RESULT), read(SOURCE)) == (report, source)
    passed("oversized 1:1 selection, dashed clipped edges, resize, repaint, Escape and fit")


def offline(png=None, profile=None, error=None, *, demo_scratch=None, template_error=False,
            check_preview=None):
    global proc, window
    args = [str(EXE), "--demo" if demo_scratch else "--offline"]
    if png:
        args.append(str(png))
    if profile:
        args.append(str(profile))
    proc = subprocess.Popen(args, env=fixture_env)
    window = None
    try:
        window = wait(find, "offline window")
        assert not enabled(REFRESH) and not enabled(SHOT) and not enabled(CONNECT)
        assert not any(U.IsWindowVisible(handle(i)) for i in (PATH, PORT, LIST, CONNECT, SHOT))
        assert not read(PATH) and send(LIST, 0x18b) == 0
        blank = not demo_scratch and not png
        status(error or ("离线模式" if blank else "离线 PNG"))
        assert enabled(ZOOM) == (not blank and (error is None or template_error))
        if template_error:
            assert "720×1024" in read(SOURCE) and "sample.png" in read(SOURCE)
            assert "离线 PNG" in read(SOURCE) and "已保留图片" in read(STATUS)
            assert not enabled(UNLOAD) and "请加载模板" in read(RESULT)
            check_empty_rows()
            source = read(SOURCE)
            choose(LOAD_PROFILE, DEMO / "zh-Hant/profile.json")
            status("已加载模板")
            check_rows("zh-Hant")
            assert source == read(SOURCE)
            click(UNLOAD)
            assert source == read(SOURCE) and "可领" not in read(RESULT)
            click(CLEAR)
            assert "尚未载入" in read(SOURCE) and not enabled(ZOOM)
            passed("missing template keeps the preview, source and size through recovery")
        elif error or blank:
            assert "尚未载入" in read(SOURCE)
            check_empty_rows()
        if error:
            assert "可领" not in read(RESULT)
        elif demo_scratch:
            check_switching(demo_scratch)
        elif check_preview:
            check_preview(png)
        elif blank:
            assert not enabled(UNLOAD) and "等待画面" in read(RESULT)
            click(HANT)
            status("720×1024")
            check_rows("zh-Hant")
            click_first_row()
            check_focus("zh-Hant", 0)
            click(CLEAR)
            check_empty_rows()
            assert enabled(UNLOAD) and not enabled(ZOOM)
            passed("empty --offline window, no device controls, traditional Chinese example")
        elif png.name == "sample.png" and profile:
            check_rows(profile.parent.name)
        else:
            assert "无法判断" in read(RESULT) and "可领" not in read(RESULT), read(RESULT)
            if profile:
                assert "页面标记 2 不符" in read(RESULT), read(RESULT)
                check_mismatch()
            else:
                check_empty_rows()
    finally:
        if window:
            U.PostMessageW(window, 0x10, 0, 0)
        proc.wait(timeout=6)
    assert proc.returncode == 0


SUITE.unlink(missing_ok=True)  # A failed run must not leave an earlier pass in place.
require_x64(EXE)
exe_hash = hashlib.sha256(EXE.read_bytes()).hexdigest()
check_demo()
with tempfile.TemporaryDirectory(prefix="Mock SDK ", dir=ART) as tmp:
    sdk = Path(tmp)
    adb = sdk / "platform-tools" / "adb.exe"
    adb.parent.mkdir()
    csc = Path(os.environ["WINDIR"]) / "Microsoft.NET/Framework64/v4.0.30319/csc.exe"
    subprocess.run([str(csc), "/nologo", "/target:exe", "/platform:x64", f"/out:{adb}",
                    str(Path(__file__).with_name("mock_adb.cs"))], check=True)
    require_x64(adb)
    passed("Windows x64 app and isolated fixture (AMD64 / PE32+)")
    fixture_env = {**os.environ, "ANDROID_SDK_ROOT": str(sdk)}
    offline(*oversized_sample(sdk), check_preview=check_oversized)
    offline(demo_scratch=sdk)
    offline()
    proc = subprocess.Popen([str(EXE)], env=fixture_env)
    window = None
    try:
        window = wait(find, "main window")
        # The default view is the task home; existing recognition checks live in the Tools tab.
        click(130)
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
    for code in SAMPLES:
        folder = DEMO / code
        offline(folder / "sample.png", folder / "profile.json")
        offline(folder / "wrong-page.png", folder / "profile.json")
        passed(f"{code} offline profile, mixed states and wrong-page rejection")
    offline(DEMO / "zh-Hans/sample.png")
    bad = sdk / "broken.png"
    bad.write_bytes(b"broken")
    offline(bad, error="错误")
    offline(DEMO / "zh-Hant/sample.png", sdk / "missing.json", error="错误", template_error=True)
    passed("no profile, corrupt file and missing profile")
assert hashlib.sha256(EXE.read_bytes()).hexdigest() == exe_hash, "app changed during tests"
SUITE.write_text(json.dumps(dict(tests=len(checks), skipped=0, failures=0, errors=0,
                                 exe_sha256=exe_hash)), encoding="utf-8")
