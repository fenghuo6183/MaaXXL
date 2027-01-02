"""Windows-only packaged-app test for the MaaXXL three-column UI."""
import ctypes as C
from ctypes import wintypes as W
from pathlib import Path
import hashlib
import json
import math
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import time

from PIL import Image, ImageDraw, ImageGrab

ROOT = Path.cwd()
EXE = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else ROOT / "dist" / "MaaXXL.exe"
ART = ROOT / "local" / "preview-check" / "rust-native"
ART.mkdir(exist_ok=True, parents=True)
SUITE = ART / "suite.json"
U = C.windll.user32
# Match the Per-Monitor V2 awareness the app opts into; otherwise Windows
# virtualizes HWND rectangles and child rows drift by a pixel.
U.SetProcessDpiAwarenessContext.argtypes = [C.c_void_p]
U.SetProcessDpiAwarenessContext.restype = W.BOOL
assert U.SetProcessDpiAwarenessContext(C.c_void_p(-4))
U.GetDlgItem.argtypes = [W.HWND, C.c_int]
U.GetDlgItem.restype = W.HWND
U.SendMessageW.argtypes = [W.HWND, W.UINT, W.WPARAM, W.LPARAM]
U.SendMessageW.restype = W.LPARAM
U.PostMessageW.argtypes = [W.HWND, W.UINT, W.WPARAM, W.LPARAM]
U.PostMessageW.restype = W.BOOL
U.GetWindowRect.argtypes = [W.HWND, C.POINTER(W.RECT)]
U.GetWindowRect.restype = W.BOOL
U.GetClientRect.argtypes = [W.HWND, C.POINTER(W.RECT)]
U.GetClientRect.restype = W.BOOL
U.GetWindowLongW.argtypes = [W.HWND, C.c_int]
U.GetWindowLongW.restype = W.LONG
U.IsWindowVisible.argtypes = [W.HWND]
U.IsWindowVisible.restype = W.BOOL
U.IsIconic.argtypes = [W.HWND]
U.IsIconic.restype = W.BOOL
U.ShowWindow.argtypes = [W.HWND, C.c_int]
U.ShowWindow.restype = W.BOOL
U.IsWindowEnabled.argtypes = [W.HWND]
U.IsWindowEnabled.restype = W.BOOL
U.GetWindowTextW.argtypes = [W.HWND, W.LPWSTR, C.c_int]
U.GetWindowTextW.restype = C.c_int
U.GetClassNameW.argtypes = [W.HWND, W.LPWSTR, C.c_int]
U.GetClassNameW.restype = C.c_int
U.GetParent.argtypes = [W.HWND]
U.GetParent.restype = W.HWND
U.MapWindowPoints.argtypes = [W.HWND, W.HWND, C.POINTER(W.POINT), W.UINT]
U.MapWindowPoints.restype = C.c_int
U.IsWindow.argtypes = [W.HWND]
U.IsWindow.restype = W.BOOL
U.RedrawWindow.argtypes = [W.HWND, C.c_void_p, C.c_void_p, W.UINT]
U.RedrawWindow.restype = W.BOOL
U.UpdateWindow.argtypes = [W.HWND]
U.UpdateWindow.restype = W.BOOL
U.GetCapture.argtypes = []
U.GetCapture.restype = W.HWND
U.ReleaseCapture.argtypes = []
U.ReleaseCapture.restype = W.BOOL
class GUITHREADINFO(C.Structure):
    _fields_ = [("cbSize", W.DWORD), ("flags", W.DWORD), ("hwndActive", W.HWND),
                ("hwndFocus", W.HWND), ("hwndCapture", W.HWND), ("hwndMenuOwner", W.HWND),
                ("hwndMoveSize", W.HWND), ("hwndCaret", W.HWND), ("rcCaret", W.RECT)]
U.GetWindowThreadProcessId.argtypes = [W.HWND, C.POINTER(W.DWORD)]
U.GetWindowThreadProcessId.restype = W.DWORD
U.GetGUIThreadInfo.argtypes = [W.DWORD, C.POINTER(GUITHREADINFO)]
U.GetGUIThreadInfo.restype = W.BOOL
def captured():
    pid = W.DWORD()
    tid = U.GetWindowThreadProcessId(window, C.byref(pid))
    info = GUITHREADINFO()
    info.cbSize = C.sizeof(GUITHREADINFO)
    if not U.GetGUIThreadInfo(tid, C.byref(info)):
        return None
    return info.hwndCapture
U.GetDpiForWindow.argtypes = [W.HWND]
U.GetDpiForWindow.restype = W.UINT
callback = C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)

(PATH, PORT, CONNECT, REFRESH, DIAGNOSE, CLEAR, DEVICES, LOG, BROWSE, HEADER,
 HINT, PATH_LABEL, PORT_LABEL, REPORT_TITLE, LOGIN, TAB_DAILY, TAB_SETTINGS,
 CHECK_LOGIN, CHECK_GUILD, CHECK_PET, CHECK_SORTIE, CHECK_WORK, CHECK_SUMMON,
 CHECK_QUEST, CHECK_MARKET, OPT_SILVER_20, OPT_SILVER_50, OPT_GOLD_20,
 OPT_GOLD_50, OPT_COIN_SILVER, OPT_COIN_GOLD, ALL, NONE, DONE_LABEL,
 TASKS_TITLE, TASK_NOTE, PANEL_TITLE, PANEL_DESC, DEV_LABEL, SETTINGS_TITLE,
 SETTINGS_BODY, SETTINGS_HELP_TITLE, SETTINGS_HELP, DETAIL_BODY, DEV_EMPTY,
 SORTIE_MODE_STORY, SORTIE_MODE_SIDE, SORTIE_MODE_ACTIVITY,
 SORTIE_MODE_CHALLENGE, SORTIE_ACTION,
 SORTIE_DIFF_NORMAL, SORTIE_DIFF_HARD, SORTIE_TARGET_CAPTION,
 SORTIE_CHAPTER, SORTIE_STAGE, CHECK_SAUSAGE,
 TAB_BATTLE, TAB_TOOLS, BATTLE_TITLE, BATTLE_HINT, BATTLE_DETAIL) = (
 100, 101, 102, 103, 104, 106, 108, 109, 111, 112, 113, 114, 115, 127, 128,
 129, 131, 132, 133, 134, 135, 136, 137, 138, 139, 116, 117, 118, 119, 120,
 121, 140, 141, 142, 143, 144, 145, 146, 147, 148, 149, 150, 151, 152, 153,
 160, 161, 162, 163, 164, 165, 166, 167, 168, 169, 170,
 171, 172, 173, 174, 175)
QUICK_PET, QUICK_STORY, QUICK_STOP = 193, 194, 195
TASKS = [CHECK_LOGIN, CHECK_GUILD, CHECK_PET, CHECK_SORTIE, CHECK_WORK,
         CHECK_SUMMON, CHECK_QUEST, CHECK_MARKET, CHECK_SAUSAGE]
TASK_NAMES = ["登录", "公会", "培欲", "出击", "打工", "召唤", "任务", "市集", "香肠伯"]
MARKET_OPTIONS = [OPT_SILVER_20, OPT_SILVER_50, OPT_GOLD_20, OPT_GOLD_50,
                  OPT_COIN_SILVER, OPT_COIN_GOLD]
SORTIE_MODES = [SORTIE_MODE_STORY, SORTIE_MODE_SIDE, SORTIE_MODE_ACTIVITY,
                SORTIE_MODE_CHALLENGE]
SORTIE_LABELS = ["主线", "支线", "活动", "挑战"]
SORTIE_DIFFS = [SORTIE_DIFF_NORMAL, SORTIE_DIFF_HARD]
SORTIE_TARGETS = [SORTIE_TARGET_CAPTION, SORTIE_CHAPTER, SORTIE_STAGE]
SORTIE_PANEL = SORTIE_MODES + [SORTIE_ACTION] + SORTIE_DIFFS + SORTIE_TARGETS
MARKET_LABELS = ["20%OFF 银酒铃", "50%OFF 银酒铃", "20%OFF 金酒铃",
                 "50%OFF 金酒铃", "金币 银酒铃", "金币 金酒铃"]
NAV_CONNECTION, NAV_WALLPAPER, NAV_HELP = 314, 315, 316
NAV_UPDATES, UPDATES_TITLE, PROGRAM_TITLE, PROGRAM_DESC, PROGRAM_STATUS, PROGRAM_CHECK, PROGRAM_LOCAL, PROGRAM_APPLY, RESOURCES_TITLE, RESOURCES_DESC, RESOURCES_STATUS, RESOURCES_CHECK, RESOURCES_LOCAL, RESOURCES_APPLY, RESTORE_RESOURCES = range(200, 215)
SETTINGS_NAV = [NAV_CONNECTION, NAV_WALLPAPER, NAV_UPDATES, NAV_HELP]
CONNECTION_STATUS = 318
WALLPAPER_TITLE = 319
AUTO_DETECT = 320
OPACITY_LABEL = 215
OPACITY_OPAQUE = 216
OPACITY_LIGHT = 217
OPACITY_MEDIUM = 218
OPACITY_HIGH = 219
OPACITY_BUTTONS = [OPACITY_OPAQUE, OPACITY_LIGHT, OPACITY_MEDIUM, OPACITY_HIGH]
INSTANCE, APPLICATION, ROLE, APP_LABEL, ROLE_LABEL = range(325, 330)
ST_HINT, ST_TAB_GENERAL, ST_TAB_ADVANCED = 351, 352, 353
ST_CLIENT_LABEL, ST_CLIENT, ST_LAUNCH = 354, 355, 356
ST_PROFILE_LABEL, ST_PROFILE, ST_TOUCH_LABEL, ST_TOUCH = 357, 358, 359, 360
ST_ENHANCE, ST_MUMU_LABEL, ST_MUMU_PATH, ST_MUMU_BROWSE = 361, 362, 363, 364
ST_BRIDGE, ST_BRIDGE_LABEL, ST_BRIDGE_INDEX = 365, 366, 367
ST_SCREENSHOT, ST_REPORT, ST_STATUS, ST_MUMU_HINT = 368, 369, 370, 371

OWNER_BUTTONS = [TAB_DAILY, TAB_BATTLE, TAB_TOOLS, TAB_SETTINGS, CONNECT, REFRESH, DIAGNOSE, CLEAR,
                 BROWSE, LOGIN, ALL, NONE, ST_TAB_GENERAL, ST_TAB_ADVANCED, ST_MUMU_BROWSE, ST_SCREENSHOT, ST_REPORT] + TASKS + MARKET_OPTIONS + SORTIE_MODES + [SORTIE_ACTION] + SORTIE_DIFFS
REMOVED = [176, 177, 179, 105, 107, 110, 113, 122, 123, 124, 125, 126, 144, 149, 154, 155, 156, 157, 158]
LB_GETCURSEL, LB_GETTEXT, LB_GETTEXTLEN, LB_GETCOUNT = range(0x188, 0x18c)
BM_GETCHECK, BM_CLICK = 0xF0, 0xF5
LB_SETCURSEL = 0x186
checks = []
proc = None
window = None
path_file = None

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
        if pid.value == proc.pid and U.IsWindowVisible(h) and U.GetDlgItem(h, LOG):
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
    buf = C.create_unicode_buffer(32768)
    send(i, 13, len(buf), C.addressof(buf))
    return buf.value

def edit(i, value):
    buf = C.create_unicode_buffer(value)
    assert send(i, 12, 0, C.addressof(buf))

def type_edit(i, value):
    # Real WM_CHAR typing fires EN_CHANGE, matching the user path used by the startup panel.
    send(i, 0x00B1, 0, -1)  # EM_SETSEL
    if not value:
        send(i, 0x0303, 0, 0)  # WM_CLEAR
    for ch in value:
        send(i, 0x0102, ord(ch), 0)  # WM_CHAR

def enabled(i):
    return bool(U.IsWindowEnabled(handle(i)))

def visible(i):
    return bool(U.IsWindowVisible(handle(i)))

def click(i):
    assert enabled(i), (i, read(LOG)[-200:])
    send(i, BM_CLICK)

def log_has(s, timeout=12):
    try:
        wait(lambda: s in read(LOG), s, timeout)
    except AssertionError:
        print("actual log:\n", read(LOG))
        raise

def class_name(i):
    buf = C.create_unicode_buffer(128)
    assert U.GetClassNameW(handle(i), buf, len(buf))
    return buf.value

def ctrl_text(i):
    buf = C.create_unicode_buffer(4096)
    U.GetWindowTextW(handle(i), buf, len(buf))
    return buf.value

def style(i):
    return U.GetWindowLongW(handle(i), -16) & 0xFFFFFFFF

def client_rect(i):
    rc = W.RECT()
    assert U.GetWindowRect(handle(i), C.byref(rc))
    pts = (W.POINT * 2)()
    pts[0].x, pts[0].y = rc.left, rc.top
    pts[1].x, pts[1].y = rc.right, rc.bottom
    U.MapWindowPoints(W.HWND(0), window, pts, 2)
    return pts[0].x, pts[0].y, pts[1].x, pts[1].y

def client_size():
    rc = W.RECT()
    assert U.GetClientRect(window, C.byref(rc))
    return rc.right, rc.bottom

def dpi_scale():
    dpi = U.GetDpiForWindow(window)
    return dpi / 96.0 if dpi else 1.0

def all_child_ids():
    ids = []
    @callback
    def collect(h, _):
        if U.GetParent(h) == window:
            ids.append(U.GetDlgCtrlID(h) if hasattr(U, "GetDlgCtrlID") else 0)
            cid = C.windll.user32.GetDlgCtrlID(h)
            if cid:
                ids[-1] = cid
        return True
    U.EnumChildWindows(window, collect, 0)
    return [i for i in ids if i]

def check_visible_layout(label):
    cw, ch = client_size()
    child_ids = all_child_ids()
    assert len(child_ids) == len(set(child_ids)), ("duplicate control IDs", label)
    ids = [i for i in child_ids if visible(i)]
    wallpaper_ids = set(range(300, 304))
    daily = TASKS_TITLE in ids
    assert set(ids) & wallpaper_ids == (wallpaper_ids if WALLPAPER_TITLE in ids else set()), label
    opacity_ids = {OPACITY_LABEL, *OPACITY_BUTTONS}
    assert set(ids) & opacity_ids == (opacity_ids if WALLPAPER_TITLE in ids else set()), label
    assert all((i in ids) == daily for i in (REPORT_TITLE, LOG, CLEAR)), label
    settings = any(i in ids for i in (SETTINGS_TITLE, WALLPAPER_TITLE, UPDATES_TITLE, SETTINGS_HELP_TITLE))
    assert all((i in ids) == settings for i in SETTINGS_NAV), label
    if settings:
        assert sum(i in ids for i in (SETTINGS_TITLE, WALLPAPER_TITLE, UPDATES_TITLE, SETTINGS_HELP_TITLE)) == 1, label
    else:
        assert not daily or not any(i in ids for i in (BATTLE_TITLE, BATTLE_HINT, BATTLE_DETAIL, 188)), label
    assert RUN_STATUS in ids and not set(ids).intersection(range(305, 314)), label
    rects = {i: client_rect(i) for i in ids}
    for i, (x1, y1, x2, y2) in rects.items():
        assert x1 >= 0 and y1 >= 0 and x2 <= cw + 1 and y2 <= ch + 1, (label, i, rects[i], cw, ch)
        assert x2 > x1 and y2 > y1, (label, i, rects[i])
    for a in range(len(ids)):
        for b in range(a + 1, len(ids)):
            ia, ib = ids[a], ids[b]
            if {ia, ib} == {DEVICES, DEV_EMPTY}:
                continue
            ra, rb = rects[ia], rects[ib]
            overlap = min(ra[2], rb[2]) > max(ra[0], rb[0]) and min(ra[3], rb[3]) > max(ra[1], rb[1])
            assert not overlap, (label, "controls overlap", ia, ra, ib, rb)
    return rects, cw, ch

def screenshot(name):
    time.sleep(0.08)
    if U.IsIconic(window):
        U.ShowWindow(window, 4)  # SW_SHOWNOACTIVATE: restore our own preview window without focus theft.
        wait(lambda: not U.IsIconic(window), f"{name} window restored", 3)
    assert U.RedrawWindow(window, None, None, 0x185)  # invalidate, erase, children, now
    C.windll.dwmapi.DwmFlush()
    grab_errors = []
    def read_client():
        try:
            return ImageGrab.grab(window=window)
        except OSError as exc:
            grab_errors[:] = [repr(exc)]
            if not U.IsWindow(window) or not U.IsWindowVisible(window):
                raise
            if U.IsIconic(window):
                U.ShowWindow(window, 4)
            C.windll.dwmapi.DwmFlush()
            return None
    try:
        image = wait(read_client, f"native screenshot {name}", 3)
    except AssertionError as exc:
        raise AssertionError(f"{exc}; iconic={bool(U.IsIconic(window))}; grab={grab_errors[-1] if grab_errors else 'none'}") from exc
    image.save(ART / name)
    colors = image.convert("RGB").getcolors(4_000_000) or []
    assert len(colors) > 20, (name, len(colors))
    return image

def choose_option(control, index):
    assert enabled(control)
    assert send(control, 0x14E, index) == index
    U.SendMessageW(window, 0x111, control | (1 << 16), handle(control))

def combo_items(control):
    count = send(control, 0x146)
    items = []
    for i in range(count):
        length = send(control, 0x149, i)
        buf = C.create_unicode_buffer(length + 1)
        send(control, 0x148, i, C.addressof(buf))
        items.append(buf.value)
    return items

def select_device(index):
    idle = enabled(REFRESH)
    assert send(DEVICES, LB_SETCURSEL, index) == index
    U.SendMessageW(window, 0x111, DEVICES | (1 << 16), handle(DEVICES))
    if idle:
        wait(lambda: enabled(REFRESH), "app discovery idle")

def check_port_alignment():
    # The native combo decides its closed height after WM_SETFONT.
    # It must line up with the other controls in the address row.
    _, top, _, bottom = client_rect(PORT)
    _, y1, _, y2 = client_rect(CONNECT)
    assert abs((top + bottom) - (y1 + y2)) <= 2, ("port not centered", top, bottom, y1, y2)

def check_port_choices():
    # Exercise the real drop-down and keep editing independent of device selection.
    assert send(PORT, 0x146) == 3  # CB_GETCOUNT
    assert send(PORT, 0x154) >= round(28 * dpi_scale())  # CB_GETITEMHEIGHT
    class ComboInfo(C.Structure):
        _fields_ = [("size", W.DWORD), ("item", W.RECT), ("button", W.RECT),
                    ("state", W.DWORD), ("combo", W.HWND), ("edit", W.HWND), ("list", W.HWND)]
    info = ComboInfo()
    info.size = C.sizeof(info)
    assert U.GetComboBoxInfo(W.HWND(handle(PORT)), C.byref(info))
    button = info.button
    point = ((button.top + button.bottom) // 2 << 16) | ((button.left + button.right) // 2)
    send(PORT, 0x201, 1, point)  # WM_LBUTTONDOWN on the actual combo arrow
    send(PORT, 0x202, 0, point)
    try:
        assert send(PORT, 0x157)  # CB_GETDROPPEDSTATE
        for index, port in enumerate(("15555", "15556", "16384")):
            assert send(PORT, 0x14E, index) == index  # CB_SETCURSEL
            assert read(PORT) == port
        for key in (0x26, 0x0D):  # Up, Enter
            assert U.PostMessageW(info.edit, 0x100, key, 0)
            assert U.PostMessageW(info.edit, 0x101, key, 0)
        wait(lambda: read(PORT) == "15556" and not send(PORT, 0x157), "confirm a port by keyboard")
    finally:
        send(PORT, 0x14F, 0)
    edit(PORT, "23456")
    assert read(PORT) == "23456" and not send(PORT, 0x157)
    assert send(DEVICES, LB_GETCURSEL) == -1 and not enabled(LOGIN)
    edit(PORT, "")
    passed("native port choices, custom input and independent device selection")

def list_text(index):
    length = send(DEVICES, LB_GETTEXTLEN, index)
    buf = C.create_unicode_buffer(length + 1)
    assert send(DEVICES, LB_GETTEXT, index, C.addressof(buf)) > 0
    return buf.value

def choose(button, path):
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
    U.PostMessageW(handle(button), BM_CLICK, 0, 0)
    dialog = wait(find_dialog, "file dialog")
    if path is None:
        U.PostMessageW(dialog, 0x10, 0, 0)
        wait(lambda: not U.IsWindow(dialog), "file selection cancelled", 5)
        return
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
    U.PostMessageW(U.GetDlgItem(dialog, 1), BM_CLICK, 0, 0)
    wait(lambda: not (U.IsWindow(dialog) and U.IsWindowVisible(dialog)), "file selected", 5)
    wait(lambda: U.IsWindowEnabled(window), "dialog released window")

def base_cover(template_dir):
    canvas = Image.new("RGB", (1080, 1920), (15, 22, 30))
    for filename, x, y in [("title_badge.png", 270, 1285), ("title_tap.png", 345, 1748),
                           ("title_clean.png", 30, 95)]:
        with Image.open(template_dir / filename) as tpl:
            canvas.paste(tpl.convert("RGB"), (x, y))
    return canvas

def base_lobby(template_dir):
    canvas = Image.new("RGB", (1080, 1920), (15, 22, 30))
    with Image.open(template_dir / "lobby_market.png") as tpl:
        canvas.paste(tpl.convert("RGB"), (118, 1458))
    icon = work_tpl("lobby_work.png").resize((93, 84), Image.BILINEAR)
    canvas.paste(icon, (942, 705))
    return canvas

def base_popup(template_dir, checked):
    canvas = base_lobby(template_dir)
    with Image.open(template_dir / "recommend_text.png") as tpl:
        canvas.paste(tpl.convert("RGB"), (484, 1798))
    with Image.open(template_dir / "recommend_box_on.png") as tpl:
        box = tpl.convert("RGB")
    if not checked:
        # Simulate an unticked checkbox: remove the green tick, keep the frame.
        px = box.load()
        for y in range(box.height):
            for x in range(box.width):
                r, g, b = px[x, y]
                if g > 140 and g > r + 35 and g > b + 35:
                    px[x, y] = (60, 66, 60)
    canvas.paste(box, (424, 1794))
    return canvas

MARKET_DIR = ROOT / "assets" / "market"
MARKET_COLS = [13, 156, 299, 442, 585]
MARKET_PRICE_TOPS = [572, 757, 943]
ASSET_CACHE = {}
PREMULT_CACHE = {}
BELL_CACHE = {}

def asset_rgba(name):
    if name not in ASSET_CACHE:
        with Image.open(MARKET_DIR / name) as src:
            ASSET_CACHE[name] = src.convert("RGBA")
    return ASSET_CACHE[name]

def premult_from_rgba(im):
    out = Image.new("RGB", im.size)
    sp = im.load()
    dp = out.load()
    for y in range(im.height):
        for x in range(im.width):
            r, g, b, a = sp[x, y]
            dp[x, y] = (int(r * a / 255), int(g * a / 255), int(b * a / 255))
    return out

def premult_rgb(name):
    if name not in PREMULT_CACHE:
        PREMULT_CACHE[name] = premult_from_rgba(asset_rgba(name))
    return PREMULT_CACHE[name]

def blit_rgb(img, name, x, y):
    img.paste(premult_rgb(name), (x, y))

def blit_simple(img, name, x, y):
    img.paste(premult_rgb(name), (x, y))

def round_u8(v):
    return max(0, min(255, int(v + 0.5)))

def area_resize_rgba(im, dw, dh):
    sp = im.load()
    sw, sh = im.size
    out = Image.new("RGBA", (dw, dh))
    dp = out.load()
    for dy in range(dh):
        y0 = dy * sh / dh
        y1 = min((dy + 1) * sh / dh, sh)
        iy0 = math.floor(y0)
        iy1 = min(math.ceil(y1), sh)
        for dx in range(dw):
            x0 = dx * sw / dw
            x1 = min((dx + 1) * sw / dw, sw)
            ix0 = math.floor(x0)
            ix1 = min(math.ceil(x1), sw)
            acc = [0.0, 0.0, 0.0, 0.0]
            wsum = 0.0
            for y in range(iy0, iy1):
                wy = min(y + 1.0, y1) - max(float(y), y0)
                if wy <= 0.0:
                    continue
                for x in range(ix0, ix1):
                    wx = min(x + 1.0, x1) - max(float(x), x0)
                    if wx <= 0.0:
                        continue
                    wgt = wx * wy
                    px = sp[x, y]
                    for c in range(4):
                        acc[c] += px[c] * wgt
                    wsum += wgt
            if wsum > 0.0:
                dp[dx, dy] = tuple(round_u8(acc[c] / wsum) for c in range(4))
    return out

def bilinear_resize_rgba(im, dw, dh):
    sp = im.load()
    sw, sh = im.size
    out = Image.new("RGBA", (dw, dh))
    dp = out.load()
    for dy in range(dh):
        fy = max((dy + 0.5) * sh / dh - 0.5, 0.0)
        y0 = min(math.floor(fy), sh - 1)
        y1 = min(y0 + 1, sh - 1)
        wy = fy - y0
        for dx in range(dw):
            fx = max((dx + 0.5) * sw / dw - 0.5, 0.0)
            x0 = min(math.floor(fx), sw - 1)
            x1 = min(x0 + 1, sw - 1)
            wx = fx - x0
            p00, p01 = sp[x0, y0], sp[x1, y0]
            p10, p11 = sp[x0, y1], sp[x1, y1]
            vals = []
            for c in range(4):
                top = p00[c] + (p01[c] - p00[c]) * wx
                bot = p10[c] + (p11[c] - p10[c]) * wx
                vals.append(round_u8(top + (bot - top) * wy))
            dp[dx, dy] = tuple(vals)
    return out

def bell_variant(kind):
    if kind not in BELL_CACHE:
        name = "bell_silver.png" if kind == "silver" else "bell_gold.png"
        resized = area_resize_rgba(asset_rgba(name), 77, 77)
        rp = resized.load()
        points = []
        min_x = min_y = 10 ** 9
        max_x = max_y = -1
        for y in range(77):
            for x in range(77):
                r, g, b, a = rp[x, y]
                if a > 240:
                    points.append((x, y, r, g, b))
                    min_x = min(min_x, x)
                    min_y = min(min_y, y)
                    max_x = max(max_x, x)
                    max_y = max(max_y, y)
        rel = [(x - min_x, y - min_y, r, g, b) for x, y, r, g, b in points]
        BELL_CACHE[kind] = (max_x - min_x + 1, max_y - min_y + 1, rel)
    return BELL_CACHE[kind]

def paint_bell(img, x, y, variant):
    px = img.load()
    for dx, dy, r, g, b in variant[2]:
        px[x + dx, y + dy] = (r, g, b)

def fill_rect(img, x, y, w, h, color):
    ImageDraw.Draw(img).rectangle([x, y, x + w - 1, y + h - 1], fill=color)

def market_page(page):
    plain = (None, None, None)
    if page == 0:
        return [
            [("free", None, None), ("20", "silver", "diamond"),
             ("50", "gold", "diamond"), ("50", "silver", "diamond"),
             ("20", "gold", "diamond")],
            [plain, (None, "gold", "diamond"), (None, "silver", "diamond"), plain, plain],
            [plain] * 5,
        ]
    return [
        [(None, "silver", "coin"), (None, "gold", "coin"),
         (None, "gold", "diamond"), plain, plain],
        [plain] * 5,
        [plain] * 5,
    ]

def market_grid_frame(page, mask):
    img = Image.new("RGB", (720, 1280), (47, 50, 48))
    draw = ImageDraw.Draw(img)
    cards = market_page(page)
    badges = {"free": "badge_free.png", "20": "badge_20off.png", "50": "badge_50off.png"}
    for row, price_top in enumerate(MARKET_PRICE_TOPS):
        for col, (badge, bell, currency) in enumerate(cards[row]):
            if mask & (1 << (row * 5 + col)):
                badge = bell = currency = None
            x = MARKET_COLS[col]
            w = 143 if col < 4 else 720 - x
            y = price_top - 135
            draw.rectangle([x, y, x + w - 1, y + 159], fill=(190, 80, 230))
            draw.rectangle([x + 4, y + 4, x + w - 5, y + 155], fill=(85, 70, 110))
            draw.rectangle([x + 5, price_top - 5, x + w - 6, price_top - 2], fill=(240, 120, 60))
            draw.rectangle([x + 5, price_top, x + 115, price_top + 24], fill=(38, 40, 35))
            if currency:
                blit_simple(img, "currency_coin.png" if currency == "coin" else "currency_diamond.png",
                            x + 10, price_top + 3)
            if badge:
                bt = premult_rgb(badges[badge])
                img.paste(bt, (x + 15 - bt.width // 2, y + 11 - bt.height // 2))
            if bell:
                variant = bell_variant(bell)
                paint_bell(img, x + (w - variant[0]) // 2, y + 18, variant)
    blit_rgb(img, "market_bag.png", 8, 53)
    blit_rgb(img, "market_daily_tab.png", 113, 1158)
    blit_rgb(img, "nav_back.png", 10, 1195)
    return img.resize((1080, 1920), Image.BILINEAR)

def market_panel_frame(kind):
    img = Image.new("RGB", (720, 1280), (60, 50, 40))
    blit_rgb(img, "nav_cancel.png", 180, 781)
    blit_rgb(img, "nav_panel.png", 133, 367)
    blit_rgb(img, "nav_quantity.png", 511, 689)
    if kind == "free":
        blit_rgb(img, "price_free.png", 437, 752)
    else:
        name = "currency_coin.png" if kind == "coin" else "currency_diamond.png"
        icon = bilinear_resize_rgba(asset_rgba(name), 22, 22)
        img.paste(premult_from_rgba(icon), (400, 756))
    fill_rect(img, 383, 786, 153, 46, (250, 220, 60))
    blit_rgb(img, "buy_left.png", 370, 774)
    blit_rgb(img, "buy_right.png", 495, 774)
    return img.resize((1080, 1920), Image.BILINEAR)

def market_reward_frame():
    img = Image.new("RGB", (720, 1280), (15, 30, 30))
    fill_rect(img, 0, 484, 720, 16, (20, 200, 140))
    fill_rect(img, 0, 784, 720, 16, (20, 200, 140))
    return img.resize((1080, 1920), Image.BILINEAR)

def write_market_frames(adb):
    for page, masks in [(0, [0, 1, 3, 7, 15, 31]), (1, [0, 1, 3])]:
        for mask in masks:
            market_grid_frame(page, mask).save(adb.with_name(f"market-grid-{page}-{mask}.png"))
    for kind in ["free", "coin", "diamond"]:
        market_panel_frame(kind).save(adb.with_name(f"market-panel-{kind}.png"))
    market_reward_frame().save(adb.with_name("market-reward.png"))
SAUSAGE_DIR = ROOT / "assets" / "sausage"

def sausage_frame(parts=(), rects=()):
    img = Image.new("RGB", (1080, 1920), (30, 34, 38))
    for name, x, y in parts:
        with Image.open(SAUSAGE_DIR / name) as tpl:
            img.paste(tpl.convert("RGB"), (x, y))
    for x, y, w, h, color in rects:
        fill_rect(img, x, y, w, h, color)
    return img

def write_sausage_frames(adb):
    # Synthetic frames mirror the measured recognition regions of src/sausage.rs.
    sausage_frame([("lobby_party.png", 700, 1610), ("entry.png", 800, 668)]).save(adb.with_name("sausage-lobby.png"))
    sausage_frame([("title.png", 120, 68), ("bolt.png", 834, 116)],
                  [(589, 1665, 260, 71, (245, 220, 60))]).save(adb.with_name("sausage-open.png"))
    sausage_frame(rects=[(0, 726, 1080, 24, (16, 220, 150)), (0, 1176, 1080, 24, (16, 220, 150))]).save(adb.with_name("sausage-overlay.png"))
    sausage_frame([("back_result.png", 6, 1792)],
                  [(0, 1440, 1080, 170, (130, 60, 220))]).save(adb.with_name("sausage-result.png"))
    sausage_frame([("title.png", 120, 68), ("bolt.png", 834, 116), ("banner.png", 280, 1670),
                   ("back_closed.png", 6, 1792)]).save(adb.with_name("sausage-closed.png"))
    sausage_frame([("home.png", 955, 1775)]).save(adb.with_name("sausage-story.png"))
    sausage_frame().save(adb.with_name("sausage-main.png"))

QUEST_DIR = ROOT / "assets" / "quest"

def quest_template(name):
    with Image.open(QUEST_DIR / name) as src:
        return src.convert("RGB")

def quest_lobby_frame():
    img = Image.new("RGB", (1080, 1920), (40, 40, 40))
    with Image.open(ROOT / "assets" / "sortie" / "lobby_avatar.png") as src:
        avatar = src.convert("RGB")
    img.paste(avatar, (60, 60))
    img.paste(quest_template("lobby_quest.png"), (942, 535))
    with Image.open(ROOT / "assets" / "work" / "lobby_work.png") as src:
        icon = src.convert("RGB").resize((93, 84), Image.BILINEAR)
    img.paste(icon, (942, 705))
    with Image.open(ROOT / "assets" / "login" / "lobby_market.png") as src:
        img.paste(src.convert("RGB"), (118, 1458))
    return img

def quest_daily_frame(chest, claimable_row):
    img = Image.new("RGB", (1080, 1920), (40, 40, 40))
    img.paste(quest_template("quest_header.png"), (0, 55))
    img.paste(quest_template("quest_onekey.png"), (418, 1775))
    img.paste(quest_template("quest_back.png"), (0, 1768))
    fill_rect(img, 0, 1660, 360, 80, (200, 5, 220))
    if chest == "glow":
        fill_rect(img, 303, 457, 99, 68, (10, 200, 180))
        img.paste(quest_template("quest_chest_plain.png"), (329, 475))
    elif chest == "plain":
        img.paste(quest_template("quest_chest_plain.png"), (329, 475))
    if claimable_row:
        fill_rect(img, 720, 763, 170, 60, (240, 190, 40))
    return img

def quest_popup_frame():
    img = Image.new("RGB", (1080, 1920), (40, 40, 40))
    fill_rect(img, 0, 726, 1080, 24, (10, 200, 160))
    fill_rect(img, 0, 1176, 1080, 24, (10, 200, 160))
    return img

def write_quest_frames(adb):
    quest_lobby_frame().save(adb.with_name("quest-lobby.png"))
    quest_daily_frame("glow", True).save(adb.with_name("quest-daily-chest.png"))
    quest_daily_frame("plain", True).save(adb.with_name("quest-daily-row.png"))
    quest_daily_frame("plain", False).save(adb.with_name("quest-daily-plain.png"))
    quest_popup_frame().save(adb.with_name("quest-popup.png"))

WORK_DIR = ROOT / "assets" / "work"
WORK_TPL_CACHE = {}

def work_tpl(name):
    if name not in WORK_TPL_CACHE:
        with Image.open(WORK_DIR / name) as src:
            WORK_TPL_CACHE[name] = src.convert("RGB")
    return WORK_TPL_CACHE[name]

def blit_work(img, name, x, y):
    img.paste(work_tpl(name), (x, y))

def work_page_base():
    img = Image.new("RGB", (720, 1280), (18, 28, 22))
    blit_work(img, "title.png", 19, 49)
    blit_work(img, "nav_back.png", 2, 1196)
    return img

def work_page_frame(claim, work):
    img = work_page_base()
    if claim:
        fill_rect(img, 376, 1188, 153, 46, (255, 227, 70))
        blit_work(img, "btn_claim_left.png", 374, 1186)
        blit_work(img, "btn_claim_right.png", 501, 1186)
    if work:
        fill_rect(img, 190, 1188, 153, 46, (255, 129, 41))
        blit_work(img, "btn_work_left.png", 180, 1186)
        blit_work(img, "btn_work_right.png", 310, 1186)
    return img.resize((1080, 1920), Image.BILINEAR)

def work_popup_frame():
    img = work_page_base()
    fill_rect(img, 0, 484, 720, 16, (24, 220, 160))
    fill_rect(img, 0, 784, 720, 16, (24, 220, 160))
    return img.resize((1080, 1920), Image.BILINEAR)

def work_panel_frame():
    img = work_page_base()
    fill_rect(img, 183, 1011, 149, 48, (249, 239, 227))
    blit_work(img, "confirm_cancel.png", 182, 1010)
    blit_work(img, "confirm_header.png", 144, 137)
    blit_work(img, "confirm_tick.png", 116, 348)
    fill_rect(img, 383, 1012, 153, 46, (255, 129, 41))
    blit_work(img, "confirm_submit_left.png", 381, 1009)
    blit_work(img, "confirm_submit_right.png", 508, 1010)
    return img.resize((1080, 1920), Image.BILINEAR)

def write_work_frames(adb):
    work_page_frame(True, True).save(adb.with_name("work-page.png"))
    work_page_frame(False, False).save(adb.with_name("work-running.png"))
    work_popup_frame().save(adb.with_name("work-popup.png"))
    work_panel_frame().save(adb.with_name("work-panel.png"))

GUILD_DIR = ROOT / "assets" / "guild"
GUILD_TPL_CACHE = {}

def guild_tpl(name):
    if name not in GUILD_TPL_CACHE:
        with Image.open(GUILD_DIR / name) as src:
            GUILD_TPL_CACHE[name] = src.convert("RGB")
    return GUILD_TPL_CACHE[name]

def blit_guild(img, name, x, y):
    img.paste(guild_tpl(name), (x, y))

def guild_page_base():
    img = Image.new("RGB", (720, 1280), (18, 22, 30))
    blit_guild(img, "nav_back.png", 2, 1196)
    return img

def guild_quests_frame(claimable):
    img = guild_page_base()
    blit_guild(img, "title.png", 8, 54)
    blit_guild(img, "reset.png", 499, 1044)
    fill_rect(img, 0, 1108, 720, 48, (200, 8, 220))
    blit_guild(img, "nav_home.png", 656, 1190)
    if claimable:
        fill_rect(img, 283, 1188, 153, 46, (255, 227, 70))
        blit_guild(img, "claim_gold_left.png", 280, 1186)
        blit_guild(img, "claim_gold_right.png", 410, 1186)
    else:
        blit_guild(img, "claim_gray_left.png", 280, 1186)
        blit_guild(img, "claim_gray_right.png", 410, 1186)
    return img

def guild_popup_frame():
    img = guild_quests_frame(True)
    fill_rect(img, 0, 484, 720, 16, (24, 220, 160))
    fill_rect(img, 0, 784, 720, 16, (24, 220, 160))
    return img

def write_guild_frames(adb):
    # Synthetic frames mirror the measured 720x1280 regions of src/guild.rs, upscaled as device captures.
    home = guild_page_base()
    blit_guild(home, "lobby_work.png", 628, 470)
    blit_guild(home, "home_flag.png", 87, 1053)
    home_resized = home.resize((1080, 1920), Image.BILINEAR)
    with Image.open(ROOT / "assets" / "login" / "lobby_market.png") as lobby_market:
        home_resized.paste(lobby_market.convert("RGB"), (118, 1458))
    home_resized.save(adb.with_name("guild-home.png"))
    receipt = guild_page_base()
    blit_guild(receipt, "sign_target.png", 478, 267)
    blit_guild(receipt, "sign_people.png", 155, 511)
    blit_guild(receipt, "sign_coin.png", 185, 647)
    fill_rect(receipt, 283, 799, 153, 46, (255, 227, 70))
    blit_guild(receipt, "sign_button.png", 283, 798)
    receipt.resize((1080, 1920), Image.BILINEAR).save(adb.with_name("guild-receipt.png"))
    hall = guild_page_base()
    blit_guild(hall, "target.png", 478, 267)
    blit_guild(hall, "gear.png", 647, 96)
    hall.resize((1080, 1920), Image.BILINEAR).save(adb.with_name("guild-lobby.png"))
    guild_quests_frame(True).resize((1080, 1920), Image.BILINEAR).save(adb.with_name("guild-quests-claim.png"))
    guild_quests_frame(False).resize((1080, 1920), Image.BILINEAR).save(adb.with_name("guild-quests-claimed.png"))
    guild_popup_frame().resize((1080, 1920), Image.BILINEAR).save(adb.with_name("guild-popup.png"))

RUN_STATUS = 304


def task_pointer(i, checkbox=False):
    """Target the visible name or the separate check area within one native row."""
    if U.IsIconic(window):
        U.ShowWindow(window, 4)
        wait(lambda: not U.IsIconic(window), "pointer window restored", 3)
    cid = TASKS[i]
    assert visible(cid)
    x1, y1, x2, y2 = client_rect(cid)
    x = round(21 * dpi_scale()) if checkbox else (x2 - x1) // 2
    y = (y2 - y1) // 2
    target = handle(cid)
    if not enabled(cid):
        # Windows routes input over disabled children to their parent.
        target = window
        x, y = x + x1, y + y1
    if checkbox and target != window:
        # BM_CLICK toggles the check box without racing a queued physical mouse move
        # against the default BUTTON's SetCapture between separate DOWN and UP messages.
        send(cid, BM_CLICK)
        return
    point = (y << 16) | x
    U.SendMessageW(target, 0x201, 1, point)
    if not checkbox and target != window:
        # The row captures the pointer on the main window; release lands there.
        target, point = window, ((y + y1) << 16) | (x + x1)
    U.SendMessageW(target, 0x202, 0, point)


ADD_TASK, TASK_SCROLL = 330, 331
REMOVE_TASK = list(range(332, 341))


def add_task(name):
    assert visible(ADD_TASK) and enabled(ADD_TASK)
    label = C.create_unicode_buffer(name)
    index = send(ADD_TASK, 0x158, -1, C.addressof(label))  # CB_FINDSTRINGEXACT
    assert index > 0, (name, index)
    assert send(ADD_TASK, 0x14E, index) == index
    U.SendMessageW(window, 0x111, ADD_TASK | (9 << 16), handle(ADD_TASK))  # CBN_SELENDOK


def visible_task_order():
    rows = [(client_rect(TASKS[i])[1], i) for i in range(len(TASKS)) if visible(TASKS[i])]
    return [i for _, i in sorted(rows)]


def task_drag_start(i):
    cid = TASKS[i]
    assert visible(cid) and enabled(cid)
    x1, y1, x2, y2 = client_rect(cid)
    w, h = x2 - x1, y2 - y1
    send(cid, 0x201, 1, ((h // 2) << 16) | (w // 2))
    assert captured() == window
    return x1 + w // 2, y1 + h // 2


def task_drag_move(x, y):
    U.SendMessageW(window, 0x200, 1, ((y & 0xffff) << 16) | (x & 0xffff))


def task_drag_drop(x, y):
    U.SendMessageW(window, 0x202, 0, ((y & 0xffff) << 16) | (x & 0xffff))


def drag_task_to_top(i):
    x, _ = task_drag_start(i)
    first = min((client_rect(cid)[1], cid) for cid in TASKS if visible(cid))[1]
    dest = client_rect(first)[1] + 3
    task_drag_move(x, dest)
    task_drag_drop(x, dest)
    wait(lambda: captured() != window, "drag drop releases capture")


def check_daily_membership():
    assert visible(ADD_TASK) and enabled(ADD_TASK)
    add, select, clear = map(client_rect, (ADD_TASK, ALL, NONE))
    assert add[2] < select[0] and select[2] < clear[0]
    assert add[2] - add[0] <= round(40 * dpi_scale()) and read(ADD_TASK) == "添加任务"
    assert max(abs(add[edge] - select[edge]) for edge in (1, 3)) <= 1, (add, select)
    assert all(visible(i) and enabled(i) for i in REMOVE_TASK), [(i, visible(i), enabled(i)) for i in REMOVE_TASK]
    click(REMOVE_TASK[0])
    assert not visible(CHECK_LOGIN) and not visible(REMOVE_TASK[0])
    assert read(PANEL_TITLE) == "任务设置 · 公会"
    assert not send(CHECK_LOGIN, BM_GETCHECK) and "（0）" in read(LOGIN)
    assert send(ADD_TASK, 0x146) == 3 and read(ADD_TASK) == "添加任务"  # placeholder, removed login and optional update
    click(ALL)
    assert not send(CHECK_LOGIN, BM_GETCHECK) and "（8）" in read(LOGIN)
    assert "登录" not in read(RUN_STATUS).split("执行顺序")[-1]
    check_visible_layout("daily-one-removed")
    screenshot("daily-removed.png")
    click(NONE)
    send(ADD_TASK, 0x14F, 1)  # CB_SHOWDROPDOWN
    assert send(ADD_TASK, 0x157)
    for key in (0x28, 0x0D):  # down then Enter in the real drop-down
        send(ADD_TASK, 0x100, key)
        send(ADD_TASK, 0x101, key)
    assert not send(ADD_TASK, 0x157)
    assert visible(CHECK_LOGIN) and not send(CHECK_LOGIN, BM_GETCHECK)
    assert enabled(ADD_TASK) and read(ADD_TASK) == "添加任务"
    assert send(ADD_TASK, 0x146) == 2 and send(ADD_TASK, 0x147) == 0
    assert read(PANEL_TITLE) == "任务设置 · 登录"
    log_has("已添加“登录”，尚未勾选。")
    assert client_rect(CHECK_LOGIN)[1] > client_rect(CHECK_MARKET)[1]
    task_pointer(0, checkbox=True)
    passed("daily list: removing unchecks and excludes from select-all, adding restores one unchecked row")


def check_daily_empty(restart):
    task_pointer(7)
    click(OPT_SILVER_20)
    for i in reversed(range(len(TASKS))):
        click(REMOVE_TASK[i])
    assert not any(visible(i) for i in TASKS + REMOVE_TASK + [DEVICES, DETAIL_BODY])
    assert "为空" in read(PANEL_TITLE) and "添加任务" in read(PANEL_DESC)
    assert visible(ADD_TASK) and enabled(ADD_TASK) and send(ADD_TASK, 0x146) == 11
    assert read(ADD_TASK) == "添加任务"
    assert not any(enabled(i) for i in (ALL, NONE, LOGIN))
    assert not any(send(i, BM_GETCHECK) for i in TASKS + MARKET_OPTIONS)
    check_visible_layout("daily-empty")
    screenshot("daily-empty.png")
    click(TAB_SETTINGS)
    assert not any(visible(i) for i in REMOVE_TASK + [ADD_TASK, TASK_SCROLL])
    click(TAB_DAILY)
    add_task("培欲")
    assert visible(CHECK_PET) and enabled(ALL) and "只结算" in read(DETAIL_BODY)
    for i in reversed(range(len(TASKS))):
        if i != 2:
            add_task(TASK_NAMES[i])
    assert not any(send(i, BM_GETCHECK) for i in TASKS + MARKET_OPTIONS)
    assert enabled(ADD_TASK) and read(ADD_TASK) == "添加任务"
    assert send(ADD_TASK, 0x146) == 2 and send(ADD_TASK, 0x147) == 0
    assert visible_task_order() == [2, 8, 7, 6, 5, 4, 3, 1, 0]
    task_pointer(0, checkbox=True)
    passed("empty list recovers via add, appends in add order, cultivation is runnable and paid options stay off")
    restart()
    assert visible_task_order() == [0, 1, 2, 6, 4, 8, 5, 7, 3]
    assert all(visible(i) for i in TASKS) and not visible(TASK_SCROLL)


def check_daily_scroll():
    scale = dpi_scale()
    bounds = W.RECT()
    assert U.GetWindowRect(window, C.byref(bounds))
    def resize(w, h):
        assert U.SetWindowPos(window, 0, 0, 0, w, h, 0x16)
    resize(round(1080 * scale), round(700 * scale))
    assert visible(TASK_SCROLL) and visible(CHECK_LOGIN) and not visible(CHECK_SORTIE)
    task_pointer(1)
    assert "公会" in read(PANEL_TITLE)
    task_pointer(0)
    assert "登录" in read(PANEL_TITLE)
    screenshot("daily-scroll-top.png")
    check_visible_layout("daily-scroll-top")
    def wheel(cid, delta):
        rect = W.RECT()
        assert U.GetWindowRect(handle(cid), C.byref(rect))
        point = (((rect.top + rect.bottom) // 2) << 16) | (((rect.left + rect.right) // 2) & 0xffff)
        U.SendMessageW(window, 0x20A, (delta & 0xffff) << 16, point)
    wheel(LOG, -360)
    assert visible(CHECK_LOGIN)
    wheel(CHECK_GUILD, -60)
    assert visible(CHECK_LOGIN)
    wheel(CHECK_GUILD, -60)
    assert not visible(CHECK_LOGIN)
    wheel(CHECK_WORK, -360)
    assert visible(CHECK_SORTIE) and visible(REMOVE_TASK[3])
    assert "登录" in read(RUN_STATUS) and read(LOGIN).endswith("（1）")
    check_visible_layout("daily-scroll-bottom")
    screenshot("daily-scroll-bottom.png")
    wheel(CHECK_WORK, 360)
    assert visible(CHECK_LOGIN)
    send(TASK_SCROLL, 0x100, 0x28)  # arrow down on the native scrollbar
    send(TASK_SCROLL, 0x101, 0x28)
    assert not visible(CHECK_LOGIN)
    U.SendMessageW(window, 0x115, 7, handle(TASK_SCROLL))  # SB_BOTTOM
    assert visible(CHECK_SAUSAGE)
    click(REMOVE_TASK[-1])
    assert visible(CHECK_MARKET) and not visible(CHECK_SAUSAGE)
    add_task("香肠伯")
    assert visible(CHECK_SAUSAGE) and "香肠伯" in read(PANEL_TITLE)
    U.SendMessageW(window, 0x115, 6, handle(TASK_SCROLL))  # SB_TOP
    assert visible(CHECK_LOGIN)
    resize(bounds.right - bounds.left, bounds.bottom - bounds.top)
    assert all(visible(i) for i in TASKS + REMOVE_TASK) and not visible(TASK_SCROLL)
    task_pointer(0)
    passed("daily list scroll: wheel routing, partial deltas, scrollbar, bounds and resize")


def check_task_drag_add(restart):
    scale = dpi_scale()
    restart()
    default_order = [0, 1, 2, 6, 4, 8, 5, 7, 3]
    assert visible_task_order() == default_order
    assert all(visible(i) and enabled(i) for i in TASKS + REMOVE_TASK)
    assert visible(ADD_TASK) and enabled(ADD_TASK)
    assert read(ADD_TASK) == "添加任务"
    assert send(ADD_TASK, 0x146) == 2 and send(ADD_TASK, 0x147) == 0
    send(ADD_TASK, 0x14F, 1)
    assert send(ADD_TASK, 0x157)
    screenshot("task-add-update.png")
    for key in (0x28, 0x0D):
        send(ADD_TASK, 0x100, key)
        send(ADD_TASK, 0x101, key)
    wait(lambda: visible(190) and not send(ADD_TASK, 0x157), "add update via keyboard")
    assert ctrl_text(190) == "更新数据" and not send(190, BM_GETCHECK)
    assert visible(341) and read(ADD_TASK) == "全部任务已在列表"
    assert send(ADD_TASK, 0x146) == 1 and send(ADD_TASK, 0x147) == 0
    send(ADD_TASK, 0x14F, 1)
    assert send(ADD_TASK, 0x157)
    screenshot("task-add-all-present.png")
    for key in (0x28, 0x0D):
        send(ADD_TASK, 0x100, key)
        send(ADD_TASK, 0x101, key)
    wait(lambda: not send(ADD_TASK, 0x157), "empty add menu closes after Enter")
    assert read(ADD_TASK) == "全部任务已在列表"
    click(341)
    assert visible_task_order() == default_order and read(ADD_TASK) == "添加任务"
    passed("optional update appends unchecked, all-present menu remains usable and removal restores defaults")

    click(REMOVE_TASK[4])
    assert not visible(CHECK_WORK) and read(ADD_TASK) == "添加任务"
    assert send(ADD_TASK, 0x146) == 3 and send(ADD_TASK, 0x147) == 0
    send(ADD_TASK, 0x14F, 1)
    assert send(ADD_TASK, 0x157)
    for key in (0x28, 0x0D):
        send(ADD_TASK, 0x100, key)
        send(ADD_TASK, 0x101, key)
    wait(lambda: visible(CHECK_WORK) and not send(ADD_TASK, 0x157), "add back via real drop-down")
    assert visible_task_order() == [0, 1, 2, 6, 8, 5, 7, 3, 4]
    assert not send(CHECK_WORK, BM_GETCHECK)
    assert read(PANEL_TITLE) == "任务设置 · 打工"
    log_has("已添加“打工”，尚未勾选。")
    assert enabled(ADD_TASK) and read(ADD_TASK) == "添加任务"
    assert send(ADD_TASK, 0x146) == 2 and send(ADD_TASK, 0x147) == 0
    passed("add task appends unchecked at the end and keeps the optional update available")

    x, y = task_drag_start(4)
    dest = client_rect(CHECK_LOGIN)[1] + 3
    task_drag_move(x, dest)
    time.sleep(0.05)
    screenshot("task-drag-insertion.png")
    assert visible_task_order() == [0, 1, 2, 6, 8, 5, 7, 3, 4]  # 松手前尚未落位
    task_drag_drop(x, dest)
    wait(lambda: captured() != window, "drag drop releases capture")
    assert visible_task_order() == [4, 0, 1, 2, 6, 8, 5, 7, 3]
    assert not send(CHECK_WORK, BM_GETCHECK)
    assert read(PANEL_TITLE) == "任务设置 · 打工"
    log_has("已调整任务顺序：“打工”现在排在第 1 项。")
    task_pointer(4, checkbox=True)
    assert send(CHECK_WORK, BM_GETCHECK) == 1
    assert "打工 → 登录" in read(RUN_STATUS)
    task_pointer(4, checkbox=True)
    assert not send(CHECK_WORK, BM_GETCHECK) and "登录" in read(RUN_STATUS)
    passed("drag reorder moves rows, redraws insertion line and updates execution order")

    before = visible_task_order()
    x, _ = task_drag_start(0)
    last = max((client_rect(TASKS[i])[3] for i in range(len(TASKS)) if visible(TASKS[i])))
    dest = last + 4
    task_drag_move(x, dest)
    assert captured() == window
    U.PostMessageW(window, 0x100, 0x1B, 0)  # Esc cancels an active drag
    wait(lambda: captured() != window, "Escape cancels task drag", 3)
    time.sleep(0.05)
    assert visible_task_order() == before
    assert read(PANEL_TITLE) == "任务设置 · 打工"
    click(TAB_SETTINGS)
    click(TAB_DAILY)
    assert visible_task_order() == before
    passed("Escape cancels drag without reordering; tab switches keep session order")

    bounds = W.RECT()
    assert U.GetWindowRect(window, C.byref(bounds))
    assert U.SetWindowPos(window, 0, 0, 0, round(1080 * scale), round(700 * scale), 0x16)
    wait(lambda: visible(TASK_SCROLL) and visible(CHECK_WORK) and not visible(CHECK_SORTIE), "drag auto-scroll viewport")
    x, _ = task_drag_start(4)
    last_visible = max(client_rect(TASKS[i]) for i in range(len(TASKS)) if visible(TASKS[i]))
    dest = last_visible[3] - 3
    task_drag_move(x, dest)
    wait(lambda: not visible(CHECK_WORK), "drag auto-scroll advances the list", 3)
    assert visible_task_order() == [0, 1, 2, 6, 8, 5, 7, 3]
    task_drag_drop(x, dest)
    wait(lambda: captured() != window, "auto-scroll drop releases capture")
    assert visible(CHECK_WORK) and visible_task_order() == [1, 2, 6, 8, 5, 7, 3, 4]
    assert read(PANEL_TITLE) == "任务设置 · 打工"
    log_has("已调整任务顺序：“打工”现在排在第 9 项。")
    assert U.SetWindowPos(window, 0, 0, 0, bounds.right - bounds.left, bounds.bottom - bounds.top, 0x16)
    wait(lambda: not visible(TASK_SCROLL) and all(visible(i) for i in TASKS), "restore full list after drag")
    assert visible_task_order() == [0, 1, 2, 6, 8, 5, 7, 3, 4]
    passed("dragging near the list bottom auto-scrolls and commits at the dropped position")
    restart()
    assert visible_task_order() == default_order
    assert all(visible(i) and enabled(i) for i in TASKS + REMOVE_TASK)
    assert visible(ADD_TASK) and enabled(ADD_TASK) and read(ADD_TASK) == "添加任务"
    passed("task order is per-session and restores the default sequence after restart")


def check_task_text():
    # WM_GETFONT returns a process-local handle. Use the same YaHei UI size
    # as the application's regular font and wrap inside the actual child width.
    scale = dpi_scale()
    gdi = C.windll.gdi32
    gdi.CreateFontW.restype = W.HANDLE
    gdi.SelectObject.argtypes = [W.HDC, W.HANDLE]
    gdi.SelectObject.restype = W.HANDLE
    gdi.DeleteObject.argtypes = [W.HANDLE]
    U.GetDC.restype = W.HDC
    U.ReleaseDC.argtypes = [W.HWND, W.HDC]
    U.DrawTextW.argtypes = [W.HDC, W.LPCWSTR, C.c_int, C.POINTER(W.RECT), W.UINT]
    font = gdi.CreateFontW(-int(13 * scale + 0.5), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0,
                           "Microsoft YaHei UI")
    dc = U.GetDC(None)
    old = gdi.SelectObject(dc, font)
    assert font and dc and old
    original = W.RECT()
    assert U.GetWindowRect(window, C.byref(original))
    def resize(w, h):
        assert U.SetWindowPos(window, 0, 0, 0, w, h, 0x16)
    w, h = original.right - original.left, original.bottom - original.top
    try:
        line = U.DrawTextW(dc, "字", -1, C.byref(W.RECT()), 0x400)
        for i, name in enumerate(TASK_NAMES):
            task_pointer(i)
            for width, height in [(w, h), (round(1080 * scale), round(700 * scale))]:
                resize(width, height)
                rects, _, _ = check_visible_layout("task text " + name)
                assert read(PANEL_TITLE) == "任务设置 · " + name
                x1, y1, x2, y2 = rects[PANEL_DESC]
                rect = W.RECT(0, 0, x2 - x1, 0)
                # DT_CALCRECT | DT_NOPREFIX | DT_WORDBREAK | DT_EDITCONTROL
                need = U.DrawTextW(dc, read(PANEL_DESC), -1, C.byref(rect), 0x2410)
                assert 0 < need <= y2 - y1, (name, "clipped description", need, y2 - y1)
                if DETAIL_BODY in rects:
                    if i != 7:  # Longer help can scroll. Market instructions must fit above the options.
                        send(DETAIL_BODY, 0x115, 7)  # WM_VSCROLL, SB_BOTTOM
                    last = send(DETAIL_BODY, 0xD6, send(DETAIL_BODY, 0x0E) - 1)
                    x, y = C.c_short(last).value, C.c_short(last >> 16).value
                    left, top, right, bottom = rects[DETAIL_BODY]
                    assert 0 <= x < right - left and 0 <= y <= bottom - top - line, (name, "last line", x, y)
                    send(DETAIL_BODY, 0x115, 6)  # SB_TOP
            resize(w, h)
    finally:
        gdi.SelectObject(dc, old)
        gdi.DeleteObject(font)
        U.ReleaseDC(None, dc)
        resize(w, h)
    task_pointer(0)
    passed("all daily descriptions fit at default and minimum size, final detail lines reachable")


def check_daily_rows():
    assert not any(U.GetDlgItem(window, i) for i in range(305, 314)), "extra row action buttons"
    assert not any(word in read(i) for i in all_child_ids() if visible(i)
                   for word in ("查看设置", "查看说明", "雷霆"))
    initial = [send(i, BM_GETCHECK) for i in TASKS]
    for i in range(len(TASKS)):
        task_pointer(i)
        assert read(PANEL_TITLE) == "任务设置 · " + TASK_NAMES[i]
        assert [send(j, BM_GETCHECK) for j in TASKS] == initial
    screenshot("daily-name.png")
    task_pointer(1, checkbox=True)
    wait(lambda: send(CHECK_GUILD, BM_GETCHECK) == 1, "guild checkbox click")
    screenshot("daily-check.png")
    task_pointer(1)
    assert send(CHECK_GUILD, BM_GETCHECK) == 1
    task_pointer(1, checkbox=True)
    wait(lambda: send(CHECK_GUILD, BM_GETCHECK) == 0, "guild checkbox second click")
    task_pointer(0)
    assert [send(j, BM_GETCHECK) for j in TASKS] == initial
    passed("plain task rows: name opens details, only the checkbox toggles selection")

def check_pet_settings():
    before = [send(i, BM_GETCHECK) for i in TASKS]
    task_pointer(2)
    assert read(PANEL_TITLE) == "任务设置 · 培欲"
    assert "契合度" in read(PANEL_DESC) and "未接入" not in read(PANEL_DESC)
    assert "不消耗 PLAY" in read(DETAIL_BODY) and "只结算" in read(DETAIL_BODY)
    assert "教程" in read(DETAIL_BODY) and "每日一局" not in read(DETAIL_BODY)
    assert not any(U.GetDlgItem(window, cid) for cid in (321, 322, 323, 324))
    assert [send(i, BM_GETCHECK) for i in TASKS] == before
    check_visible_layout("daily-pet")
    screenshot("ui-daily-pet.png")
    passed("cultivation: settlement only, no PLAY or room controls")


def check_task_views():
    click(NONE)
    task_pointer(2, checkbox=True)
    assert send(CHECK_PET, BM_GETCHECK)
    assert "培欲" in read(RUN_STATUS) and "（1）" in read(LOGIN)
    task_pointer(2, checkbox=True)
    assert not send(CHECK_PET, BM_GETCHECK) and "（0）" in read(LOGIN)
    click(CHECK_QUEST)
    click(CHECK_SORTIE)
    expected = [int(i in (CHECK_QUEST, CHECK_SORTIE)) for i in TASKS]
    for i in (6, 0, 3):
        task_pointer(i)
        assert read(PANEL_TITLE) == "任务设置 · " + TASK_NAMES[i]
        assert [send(j, BM_GETCHECK) for j in TASKS] == expected
        assert read(LOGIN) == "运行所选任务（2）"
        assert "任务 → 出击" in read(RUN_STATUS)
    assert read(SORTIE_ACTION) == "仅运行出击"
    screenshot("after-view.png")
    click(SORTIE_MODE_STORY)
    edit(SORTIE_CHAPTER, "2")
    edit(SORTIE_STAGE, "")
    click(CLEAR)
    click(LOGIN)
    assert "需要同时填写" in read(LOG) and "运行任务“" not in read(LOG) and enabled(LOGIN)
    screenshot("after-invalid.png")
    edit(SORTIE_CHAPTER, "")
    click(SORTIE_MODE_ACTIVITY)
    click(NONE)
    task_pointer(0)
    assert not send(CHECK_LOGIN, BM_GETCHECK) and visible(ST_HINT) and not visible(DEVICES)
    screenshot("after-target.png")
    passed("independent task views preserve selection and batch validation precedes execution")


def startup_settled(path=None):
    log = read(LOG)
    decided = "MaaXXL 已启动。" in log and ("正在刷新设备列表…" in log or "自动检测已关闭" in log or "未检测到已注册的 MuMu" in log)
    if not decided or not enabled(REFRESH) or not enabled(DONE_LABEL):
        return False
    return path is None or Path(read(PATH)) == path

def check_completion_options():
    wait(startup_settled, "startup idle")
    assert class_name(DONE_LABEL).lower() == "combobox" and visible(DONE_LABEL)
    assert send(DONE_LABEL, 0x146) == 4 and send(DONE_LABEL, 0x147) == 0
    for index, label in enumerate(("停在游戏大厅", "关闭游戏（所选模拟器）", "电脑熄屏", "电脑关机")):
        choose_option(DONE_LABEL, index)
        assert read(DONE_LABEL) == label
    task_pointer(1)
    assert visible(DONE_LABEL) and read(DONE_LABEL) == "电脑关机"
    click(TAB_BATTLE)
    assert not visible(DONE_LABEL)
    click(TAB_DAILY)
    choose_option(DONE_LABEL, 0)
    task_pointer(0)
    passed("daily completion explicitly distinguishes the selected emulator and the PC")


def check_queue_guard(adb, capture=screenshot):
    """Use a bounded barrier in the mock, never a real ADB endpoint."""
    folder = adb.parent
    assert Path(read(PATH)) == adb
    locked = TASKS + REMOVE_TASK + MARKET_OPTIONS + [DONE_LABEL, ADD_TASK, INSTANCE, APPLICATION, ROLE, ALL, NONE, PATH, BROWSE, DEVICES, PORT, CONNECT,
                                       REFRESH, DIAGNOSE, SORTIE_ACTION]
    click(NONE)
    click(CHECK_QUEST)
    click(CHECK_MARKET)
    assert all(not send(i, BM_GETCHECK) for i in MARKET_OPTIONS)
    click(OPT_SILVER_20)
    assert "任务 → 市集" in read(RUN_STATUS)
    for scenario in ("disconnected", "replaced", "late", "complete"):
        if send(DEVICES, LB_GETCURSEL) != 1:
            click(REFRESH)
            wait(lambda: enabled(REFRESH) and send(DEVICES, LB_GETCOUNT) == 4, "restore devices")
            assert send(DEVICES, LB_GETCURSEL) == -1 and not enabled(LOGIN)
            select_device(1)
        for name in ("quest_taps", "quest_state", "quest_returned", "quest_popup",
                     "market_taps", "unknown_tap", "capture_started"):
            (folder / name).unlink(missing_ok=True)
        (folder / "quest_active").touch()
        (folder / "title_tapped").touch()
        hold = folder / "hold_capture"
        hold.touch()
        assert send(DONE_LABEL, 0x147) == 0
        choose_option(DONE_LABEL, 1)
        click(CLEAR)
        click(LOGIN)
        try:
            wait(lambda: (folder / "capture_started").exists(), "capture barrier")
            assert not (folder / "stop_requests").exists()
            assert send(DONE_LABEL, 0x14E, 0) == 0
            U.SendMessageW(window, 0x111, DONE_LABEL | (1 << 16), handle(DONE_LABEL))
            assert send(DONE_LABEL, 0x147) == 1
            assert not any(map(enabled, locked)), [i for i in locked if enabled(i)]
            status = read(RUN_STATUS)
            assert all(x in status for x in ("16384", "1/2", "任务", "购买设置 1 项", "待执行  市集")), status
            if scenario in ("disconnected", "replaced"):
                (folder / scenario).touch()
            elif scenario == "late":
                # Simulate a stale selection with no notification, then deliver the original result.
                assert send(DEVICES, LB_SETCURSEL, 3) == 3
            else:
                for i in (CHECK_MARKET, OPT_SILVER_20, NONE, ALL, REMOVE_TASK[7]):
                    send(i, BM_CLICK)
                    send(i, 0x100, 0x20)
                    send(i, 0x101, 0x20)
                    send(i, 0xF1, 0)
                    U.SendMessageW(window, 0x111, i, handle(i))
                assert visible(CHECK_MARKET) and send(CHECK_MARKET, BM_GETCHECK) == send(OPT_SILVER_20, BM_GETCHECK) == 1
                assert "已关闭" not in read(LOG) and "已取消勾选" not in read(LOG)
                select_device(3)
                assert send(DEVICES, LB_GETCURSEL) == 1
                capture("after-market.png")
                # A previously visible settings button must never intercept a locked row.
                click(TAB_SETTINGS)
                click(TAB_DAILY)
                task_pointer(0, checkbox=True)
                assert not send(CHECK_LOGIN, BM_GETCHECK) and "市集" in read(PANEL_TITLE)
                task_pointer(2)
                assert "只结算" in read(DETAIL_BODY) and not enabled(CHECK_PET)
                assert not send(CHECK_PET, BM_GETCHECK)
                task_pointer(1)
                assert "公会" in read(PANEL_TITLE) and not send(CHECK_GUILD, BM_GETCHECK)
                task_pointer(0)
                assert not visible(DEVICES) and not enabled(DEVICES) and visible(ST_HINT)
                assert read(RUN_STATUS) == status and not send(CHECK_LOGIN, BM_GETCHECK)
                capture("after-locked-login.png")
                task_pointer(7)
                assert "市集" in read(PANEL_TITLE)
                click(TAB_SETTINGS)
                edit(PATH, str(folder / "unused.exe"))
                assert Path(read(PATH)) == adb
                assert visible(DEVICES) and not any(enabled(i) for i in (PATH, PORT, DEVICES, BROWSE, CONNECT, REFRESH))
                assert read(RUN_STATUS) == status and visible(RUN_STATUS) and not visible(CLEAR)
                original = read(LOG)
                U.SendMessageW(window, 0x111, CLEAR, handle(CLEAR))
                assert original and read(LOG) == original
                capture("after-device.png")
                click(NAV_WALLPAPER)
                assert visible(302) and not enabled(302) and not visible(LOG)
                click(NAV_UPDATES)
                assert all(not enabled(i) for i in (PROGRAM_CHECK, PROGRAM_LOCAL, RESOURCES_CHECK, RESOURCES_LOCAL))
                click(NAV_HELP)
                assert visible(SETTINGS_HELP) and read(RUN_STATUS) == status
                click(NAV_CONNECTION)
                click(TAB_DAILY)
                assert visible(LOG) and read(LOG) == original
                click(CLEAR)
                assert not read(LOG) and read(RUN_STATUS) == status and visible(RUN_STATUS)
        finally:
            hold.unlink(missing_ok=True)
        if scenario == "complete":
            wait(lambda: "2/2" in read(RUN_STATUS), "second task", 35)
            assert not (folder / "stop_requests").exists()
            assert "付费项：20%OFF 银酒铃" in read(LOG)
            capture("after-next.png")
        wait(lambda: enabled(REFRESH), scenario, 75)
        restored = TASKS + MARKET_OPTIONS + [PATH, DEVICES, BROWSE, ALL, NONE]
        wait(lambda: all(enabled(i) for i in restored), "restore all editable controls", 3)
        assert "本轮已锁定" not in read(RUN_STATUS)
        if scenario != "complete":
            (folder / scenario).unlink(missing_ok=True)
            assert "当前项结果待核对" in read(LOG) and "运行任务“市集”" not in read(LOG), read(LOG)
            assert not (folder / "market_taps").exists() and send(DEVICES, LB_GETCOUNT) == 0
            assert not enabled(LOGIN)
            capture(f"after-{scenario}.png")
        else:
            assert "市集流程完成" in read(LOG) and "购买付费铃铛 1 件" in read(LOG), read(LOG)
            assert (folder / "market_taps").is_file() and not (folder / "unknown_tap").exists()
            capture("after-result.png")
            click(OPT_SILVER_20)
            assert "购买设置 0 项" in read(RUN_STATUS)
        assert send(DONE_LABEL, 0x147) == 0 and enabled(DONE_LABEL)
        if scenario == "complete":
            assert (folder / "stop_requests").read_text().splitlines() == [
                "-t 2 shell am force-stop --user 0 com.nightfun.xxlwoofia"
            ]
            assert read(LOG).index("市集流程完成") < read(LOG).index("已发送关闭游戏请求")
        else:
            assert not (folder / "stop_requests").exists()
        passed("queue guard: " + scenario)
    # A missing mock process is a real launch failure in the isolated temporary SDK.
    assert adb.parent.name == "platform-tools" and adb.parent.parent.is_relative_to(ROOT / "local")
    offline = adb.with_suffix(".offline")
    adb.rename(offline)
    try:
        click(CLEAR)
        click(LOGIN)
        wait(lambda: "当前项结果待核对" in read(LOG) and enabled(REFRESH), "failed launch")
        assert not enabled(LOGIN) and "运行任务“市集”" not in read(LOG)
        assert all(enabled(i) for i in restored)
        capture("after-start-failure.png")
    finally:
        offline.rename(adb)
    passed("missing mock executable restores controls and cancels pending work")
    click(NONE)


def assert_help_end_visible():
    assert visible(SETTINGS_HELP) and "7. 运行时锁定" in read(SETTINGS_HELP)
    send(SETTINGS_HELP, 0x115, 7)  # WM_VSCROLL, SB_BOTTOM
    # Wide layouts may already fit the whole document. Check the last character itself.
    last = send(SETTINGS_HELP, 0x0E) - 1  # WM_GETTEXTLENGTH
    pos = send(SETTINGS_HELP, 0xD6, last)  # EM_POSFROMCHAR
    assert pos != -1
    x, y = pos & 0xFFFF, (pos >> 16) & 0xFFFF
    left, top, right, bottom = client_rect(SETTINGS_HELP)
    assert x < right - left and y + round(14 * dpi_scale()) <= bottom - top, (x, y, right-left, bottom-top)


def check_settings_navigation():
    original = read(LOG)
    assert original and visible(LOG)
    assert all(not visible(i) for i in SETTINGS_NAV)
    screenshot("nav-daily-before.png")
    click(TAB_SETTINGS)
    screenshot("nav-connection.png")
    assert not any(visible(i) for i in (REPORT_TITLE, CLEAR, LOG)), "settings must hide the log"
    assert visible(PATH) and not visible(301) and not visible(SETTINGS_HELP)
    assert [read(i) for i in SETTINGS_NAV] == ["连接设置", "界面壁纸", "更新", "使用说明"]
    for button, content in [(NAV_WALLPAPER, 301), (NAV_UPDATES, UPDATES_TITLE), (NAV_HELP, SETTINGS_HELP), (NAV_CONNECTION, PATH)]:
        click(button)
        assert all(visible(i) and enabled(i) for i in SETTINGS_NAV)
        assert [i for i in (PATH, 301, UPDATES_TITLE, SETTINGS_HELP) if visible(i)] == [content]
        assert not any(visible(i) for i in (REPORT_TITLE, CLEAR, LOG))
        if button == NAV_UPDATES:
            assert read(PROGRAM_TITLE).startswith("程序更新    v")
            assert read(RESOURCES_TITLE).startswith("资源更新    v") and "内置" in read(RESOURCES_TITLE)
            assert all(enabled(i) for i in (PROGRAM_CHECK, PROGRAM_LOCAL, RESOURCES_CHECK, RESOURCES_LOCAL))
            assert not any(enabled(i) for i in (PROGRAM_APPLY, RESOURCES_APPLY, RESTORE_RESOURCES))
            assert read(PROGRAM_STATUS) == "尚未检查程序更新" and read(RESOURCES_STATUS) == "尚未检查资源更新"
        check_visible_layout(f"category-{button}")
        assert client_rect(button)[2] < client_rect(content)[0]
        screenshot(f"nav-{button}.png")
    click(TAB_DAILY)
    assert visible(LOG) and visible(REPORT_TITLE) and visible(CLEAR) and read(LOG) == original
    screenshot("nav-daily-after.png")
    passed("settings navigation separates connection, wallpaper, updates and help and preserves the daily log")


def check_auto_detect(adb, pref, restart):
    """Use an isolated SDK. Never auto-connect this suite to an installed emulator."""
    assert Path(read(PATH)) == adb and visible(AUTO_DETECT) and not send(AUTO_DETECT, BM_GETCHECK)
    assert send(DEVICES, LB_GETCOUNT) == 0 and "正在刷新" not in read(LOG)
    click(TAB_SETTINGS)
    assert visible(AUTO_DETECT) and not send(AUTO_DETECT, BM_GETCHECK)
    assert "自动检测已关闭" in read(CONNECTION_STATUS)
    edit(PATH, f'"{adb}"')
    edit(PORT, "16384")
    click(REFRESH)
    assert not enabled(AUTO_DETECT)
    wait(lambda: enabled(AUTO_DETECT) and send(DEVICES, LB_GETCOUNT) == 4, "manual refresh")
    assert read(PORT) == "16384" and send(DEVICES, LB_GETCURSEL) == -1
    click(AUTO_DETECT)
    assert send(AUTO_DETECT, BM_GETCHECK) and pref.read_text() == "on"
    assert read(PATH) == f'"{adb}"' and read(PORT) == "16384" and enabled(REFRESH)
    check_visible_layout("auto-detect-on")
    screenshot("auto-detect-on.png")
    click(AUTO_DETECT)
    assert not send(AUTO_DETECT, BM_GETCHECK) and pref.read_text() == "off"
    assert read(PORT) == "16384" and send(DEVICES, LB_GETCURSEL) == -1
    click(NAV_HELP)
    assert not visible(AUTO_DETECT)
    click(NAV_CONNECTION)
    check_visible_layout("auto-detect-off")
    screenshot("auto-detect-off.png")
    restart()
    assert not send(AUTO_DETECT, BM_GETCHECK) and not read(PORT)
    assert send(DEVICES, LB_GETCOUNT) == 0 and "正在刷新" not in read(LOG)
    passed("manual SDK refresh preserves input, detection toggle persists without selecting a device")

    # A directory at the preference path must leave the switch off and allow retries.
    pref.unlink()
    pref.mkdir()
    click(TAB_SETTINGS)
    click(AUTO_DETECT)
    assert not send(AUTO_DETECT, BM_GETCHECK)
    assert "无法保存自动检测设置" in read(CONNECTION_STATUS) and enabled(REFRESH)
    pref.rmdir()
    pref.write_text("off", encoding="utf-8")
    restart()
    passed("detection preference write failure stays in manual mode")


def check_wallpaper_recovery(sdk, config_dir, restart):
    """The test owns this SDK, its synthetic files and its isolated config directory."""
    config = config_dir / "wallpaper.txt"
    assert not config.exists()
    pic = sdk / "sample.png"
    Image.new("RGB", (240, 140), "black").save(pic)
    bad = sdk / "damaged.png"
    bad.write_bytes(b"invalid")
    click(TAB_SETTINGS)
    click(NAV_WALLPAPER)
    assert visible(300) and visible(302) and not visible(LOG)
    choose(302, None)
    assert not read(301) and not enabled(303)
    choose(302, pic)
    wait(lambda: enabled(303) and "已设置并保存" in read(LOG), "picture persisted")
    assert Path(config.read_text(encoding="utf-8")) == pic
    screenshot("after-dark.png")
    choose(302, bad)
    wait(lambda: "已保留原壁纸" in read(LOG), "bad image retained previous wallpaper")
    assert str(pic) not in read(LOG) and str(bad) not in read(LOG)
    assert Path(read(301)) == pic and "已保留原壁纸" in read(300)
    screenshot("after-bad.png")
    restart()
    click(TAB_SETTINGS)
    click(NAV_WALLPAPER)
    assert visible(300) and visible(302) and not visible(LOG)
    assert Path(read(301)) == pic and enabled(303)
    restart(lambda: pic.rename(sdk / "moved.png"))
    click(TAB_SETTINGS)
    click(NAV_WALLPAPER)
    assert visible(300) and visible(302) and not visible(LOG)
    assert "原图片不可用" in read(300) and enabled(303) and read(302) == "重新选择"
    assert str(pic) not in read(LOG)
    screenshot("after-missing.png")
    click(303)
    assert not enabled(303) and not config.exists() and not read(301)
    restart()
    click(TAB_SETTINGS)
    click(NAV_WALLPAPER)
    assert visible(300) and visible(302) and not visible(LOG)
    assert not read(301) and "原图片不可用" not in read(LOG)
    screenshot("after-default.png")
    passed("wallpaper cancel, invalid image, restart, missing image, restore and restart")

    # A directory in the file slot makes both write and delete fail without changing ACLs.
    config.mkdir()
    choose(302, sdk / "moved.png")
    wait(lambda: "本次有效，未能保存" in read(LOG), "write failure")
    assert "本次有效，未能保存" in read(300)
    assert config.is_dir() and enabled(303) and read(301) and "已设置并保存" not in read(LOG)
    screenshot("after-write.png")
    click(303)
    assert "未能清除" in read(300) and "未能清除" in read(LOG) and enabled(303) and read(301)
    screenshot("after-delete.png")
    config.rmdir()
    click(303)
    assert not read(301) and not enabled(303)
    passed("wallpaper failed persistence, failed deletion and retry")
    click(TAB_DAILY)


def check_ui_opacity(sdk, config_dir, restart):
    """Glass transparency choices live in the wallpaper section and persist separately."""
    config = config_dir / "ui-transparency.txt"
    assert not config.exists()
    click(TAB_SETTINGS)
    click(NAV_WALLPAPER)
    assert visible(OPACITY_LABEL) and all(visible(i) and enabled(i) for i in OPACITY_BUTTONS)
    assert read(OPACITY_LABEL) == "UI 透明度 · 当前 50%"
    assert [read(i) for i in OPACITY_BUTTONS] == ["不透明", "25%", "50%", "75%"]
    check_visible_layout("opacity-wallpaper")
    click(NAV_CONNECTION)
    assert all(not visible(i) for i in [OPACITY_LABEL] + OPACITY_BUTTONS)
    click(NAV_WALLPAPER)
    steps = list(zip(OPACITY_BUTTONS, ("不透明", "25%", "50%", "75%"), ("0", "25", "50", "75")))
    for button, name, level in steps:
        click(button)
        wait(lambda: read(OPACITY_LABEL) == f"UI 透明度 · 当前 {name}", f"opacity label {name}")
        log_has(f"已设置 UI 透明度：{name}。")
        assert config.read_text(encoding="utf-8") == level
        check_visible_layout(f"opacity-{level}")
        screenshot(f"opacity-{level}-plain.png")
    restart()
    click(TAB_SETTINGS)
    click(NAV_WALLPAPER)
    assert read(OPACITY_LABEL) == "UI 透明度 · 当前 75%"
    assert config.read_text(encoding="utf-8") == "75"
    passed("UI transparency four levels, visibility, persistence and restore")

    restart(lambda: config.write_text("123", encoding="utf-8"))
    click(TAB_SETTINGS)
    click(NAV_WALLPAPER)
    assert read(OPACITY_LABEL) == "UI 透明度 · 当前 50%"
    click(OPACITY_LIGHT)
    wait(lambda: read(OPACITY_LABEL) == "UI 透明度 · 当前 25%", "opacity overwrite invalid")
    assert config.read_text(encoding="utf-8") == "25"
    passed("invalid transparency config falls back to 50% and is repaired on choice")

    config.unlink()
    config.mkdir()
    click(OPACITY_MEDIUM)
    wait(lambda: read(OPACITY_LABEL) == "UI 透明度 · 未能保存，本次有效", "opacity save failure")
    log_has("UI 透明度本次有效，未能保存。请检查配置目录后重试。")
    assert config.is_dir() and all(enabled(i) for i in OPACITY_BUTTONS)
    screenshot("opacity-save-failed.png")
    config.rmdir()
    click(OPACITY_OPAQUE)
    wait(lambda: read(OPACITY_LABEL) == "UI 透明度 · 当前 不透明", "opacity retry save")
    assert config.read_text(encoding="utf-8") == "0"
    passed("transparency write failure stays effective in-session and retries cleanly")

    pic = sdk / "opacity-black.png"
    Image.new("RGB", (240, 140), "black").save(pic)
    choose(302, pic)
    wait(lambda: enabled(303) and "已设置并保存" in read(LOG), "opacity wallpaper persisted")
    def mean_luma(image):
        rgb = image.convert("RGB").resize((96, 60))
        pixels = list(rgb.getdata())
        return sum(0.299 * r + 0.587 * g + 0.114 * b for r, g, b in pixels) / len(pixels)
    means = []
    for button, name, level in steps:
        click(button)
        wait(lambda: read(OPACITY_LABEL) == f"UI 透明度 · 当前 {name}", f"opacity pixel {level}")
        means.append(mean_luma(screenshot(f"opacity-{level}-black.png")))
    assert means[0] > means[1] > means[2] > means[3], ("transparency luminance", means)
    assert means[0] - means[3] > 20, ("transparency contrast", means)
    passed("transparent glass reveals dark wallpaper more as transparency rises: " +
           ", ".join(f"{name}={value:.1f}" for (_, name, _), value in zip(steps, means)))

    click(303)
    wait(lambda: not enabled(303), "opacity wallpaper restore")
    click(OPACITY_MEDIUM)
    wait(lambda: read(OPACITY_LABEL) == "UI 透明度 · 当前 50%", "opacity default restore")
    assert config.read_text(encoding="utf-8") == "50"
    click(TAB_DAILY)


def check_four_tabs():
    labels = [(TAB_DAILY, "日常"), (TAB_BATTLE, "一键功能"), (TAB_TOOLS, "工具"), (TAB_SETTINGS, "设置")]
    for i, label in labels:
        assert visible(i) and enabled(i) and ctrl_text(i) == label, (i, ctrl_text(i))
    rects, cw, ch = check_visible_layout("four-tabs-daily")
    assert rects[TAB_DAILY][0] < rects[TAB_BATTLE][0] < rects[TAB_TOOLS][0] < rects[TAB_SETTINGS][0]
    boxes = [rects[i] for i, _ in labels]
    gaps = [b[0] - a[2] for a, b in zip(boxes, boxes[1:])]
    assert min(gaps) > 0 and max(gaps) - min(gaps) <= 1, gaps
    assert len({r[2] - r[0] for r in boxes}) == 1 and boxes[-1][2] > cw * 0.95
    assert visible(LOG) and not visible(BATTLE_TITLE) and not visible(188)

    # Independent shortcuts and the original sortie controls.
    click(TAB_BATTLE)
    assert visible(BATTLE_TITLE) and visible(BATTLE_HINT) and visible(BATTLE_DETAIL)
    assert ctrl_text(BATTLE_TITLE) == "一键功能"
    assert "不补体力" in ctrl_text(BATTLE_HINT)
    for button, title in ((QUICK_PET, "一键培欲"), (QUICK_STORY, "一键过主线"), (QUICK_STOP, "停止推图")):
        assert visible(button) and ctrl_text(button) == title and not enabled(button), button
    for i in SORTIE_MODES + [SORTIE_ACTION]:
        assert visible(i), i
    assert visible(SORTIE_MODE_STORY) and enabled(SORTIE_MODE_STORY)
    assert not visible(LOG) and not visible(TASKS_TITLE) and not visible(DETAIL_BODY)
    assert not visible(188) and not visible(PATH) and not visible(DEVICES)
    assert visible(LOGIN) and not enabled(LOGIN), "batch run button stays disabled on battle tab"
    detail = read(BATTLE_DETAIL)
    assert "活动" in detail, detail
    check_visible_layout("battle-activity")
    screenshot("ui-battle.png")

    click(SORTIE_MODE_STORY)
    assert visible(SORTIE_DIFF_NORMAL) and visible(SORTIE_DIFF_HARD) and visible(SORTIE_CHAPTER) and visible(SORTIE_STAGE)
    assert enabled(SORTIE_DIFF_NORMAL) and enabled(SORTIE_CHAPTER) and enabled(SORTIE_STAGE)
    assert "主线" in read(BATTLE_DETAIL)
    check_visible_layout("battle-story")
    click(SORTIE_MODE_ACTIVITY)
    assert not visible(SORTIE_DIFF_NORMAL) and not visible(SORTIE_CHAPTER)
    assert not enabled(SORTIE_ACTION), "sortie action needs a ready device"

    # Only the two recognition tools occupy the secondary tab row.
    click(TAB_TOOLS)
    assert not any(visible(i) for i in (QUICK_PET, QUICK_STORY, QUICK_STOP))
    assert all(visible(i) and enabled(i) for i in (182, 183))
    assert [ctrl_text(i) for i in (182, 183)] == ["角色识别", "背包识别"]
    assert not {176, 177, 179}.intersection(all_child_ids())
    assert not visible(LOGIN) and not enabled(LOGIN)
    for tab in (182, 183):
        click(tab)
        assert visible(188) and ctrl_text(tab) in ctrl_text(180)
        assert visible(178) and not enabled(178) and ctrl_text(178) == "开始识别"
        assert "连接设置" in ctrl_text(187)
        assert not any(visible(i) for i in (PATH, BROWSE, PORT, CONNECT, REFRESH, DIAGNOSE, DEVICES))
        check_visible_layout(f"recognition-{tab}")
    click(182)
    screenshot("ui-tools.png")

    click(TAB_SETTINGS)
    assert visible(SETTINGS_TITLE) and visible(NAV_CONNECTION)
    click(NAV_CONNECTION)
    assert all(visible(i) for i in (PATH, BROWSE, PORT, CONNECT, REFRESH, DIAGNOSE, DEVICES))
    check_port_alignment()
    check_visible_layout("recognition-to-settings")
    click(TAB_DAILY)
    assert visible(LOG) and visible(TASKS_TITLE) and not visible(BATTLE_TITLE) and not visible(188)
    passed("four tabs order, battle sortie controls, two recognition tools and return to daily")


def check_startup_options(appdata, config_dir):
    """Startup options are embedded in the daily login panel and auto-save."""
    config = config_dir / "startup-options.json"
    def saved():
        return json.loads(config.read_text(encoding="utf-8")) if config.exists() else {}
    wait(lambda: enabled(REFRESH) and visible(ST_HINT), "startup panel ready")
    assert visible(TAB_DAILY) and visible(ST_HINT)
    assert ctrl_text(ST_HINT) == "以下选项为多任务共用"
    assert ctrl_text(ST_TAB_GENERAL) == "常规设置" and ctrl_text(ST_TAB_ADVANCED) == "高级设置"
    assert combo_items(ST_CLIENT) == ["官服", "国际服"]
    assert combo_items(ST_PROFILE) == ["通用模式", "MuMu 模拟器"]
    assert combo_items(ST_TOUCH) == ["ADB Input", "Minitouch（未接入）", "MaaTouch（未接入）", "MuMu 触控增强（未接入）"]
    assert send(ST_CLIENT, 0x147) == 0 and send(ST_PROFILE, 0x147) == 1 and send(ST_TOUCH, 0x147) == 0
    assert send(ST_LAUNCH, BM_GETCHECK) == 1
    assert send(ST_ENHANCE, BM_GETCHECK) == 0 and send(ST_BRIDGE, BM_GETCHECK) == 0
    assert not send(AUTO_DETECT, BM_GETCHECK)
    assert "自动检测已关闭" in read(ST_STATUS)
    assert all(visible(i) for i in (ST_ENHANCE, ST_MUMU_LABEL, ST_MUMU_PATH, ST_MUMU_BROWSE, ST_BRIDGE, ST_BRIDGE_LABEL, ST_BRIDGE_INDEX, ST_MUMU_HINT))
    assert enabled(ST_TAB_GENERAL) and not enabled(ST_TAB_ADVANCED)
    assert not visible(DEVICES) and not visible(DIAGNOSE) and not visible(DEV_EMPTY)
    check_visible_layout("startup-all")
    screenshot("startup-general.png")
    status_before = read(ST_STATUS)
    U.SendMessageW(handle(ST_TAB_ADVANCED), BM_CLICK, 0, 0)
    time.sleep(0.1)
    assert read(ST_STATUS) == status_before
    assert not enabled(ST_TAB_ADVANCED) and visible(ST_TAB_GENERAL)
    assert all(visible(i) for i in (ST_CLIENT, ST_PROFILE, ST_TOUCH, ST_ENHANCE, ST_MUMU_PATH, ST_BRIDGE, ST_BRIDGE_INDEX, ST_SCREENSHOT, ST_REPORT))
    passed("startup panel: all option boxes visible together; advanced tab disabled and never jumps away")

    initial_mumu = read(ST_MUMU_PATH)
    initial_bridge = read(ST_BRIDGE_INDEX)
    # Advanced options stay beside the general options and persist directly.
    screenshot("startup-advanced.png")
    click(ST_ENHANCE)
    assert send(ST_ENHANCE, BM_GETCHECK) == 1 and saved().get("enhance") is True
    assert "MuMu 截屏增强：已开启" in read(ST_STATUS)
    click(ST_BRIDGE)
    assert send(ST_BRIDGE, BM_GETCHECK) == 1 and saved().get("bridge") is True
    assert "MuMu 网络桥接模式：已开启" in read(ST_STATUS)
    type_edit(ST_BRIDGE_INDEX, "7")
    assert read(ST_BRIDGE_INDEX) == "7"
    wait(lambda: saved().get("bridge_index") == "7", "bridge index saved")
    temp_mumu = str(appdata / "FakeMuMu")
    type_edit(ST_MUMU_PATH, temp_mumu)
    assert read(ST_MUMU_PATH) == temp_mumu
    wait(lambda: saved().get("mumu_path") == temp_mumu, "mumu path saved")
    type_edit(ST_MUMU_PATH, initial_mumu)
    wait(lambda: saved().get("mumu_path") == initial_mumu, "mumu path restored")
    type_edit(ST_BRIDGE_INDEX, initial_bridge)
    wait(lambda: saved().get("bridge_index") == initial_bridge, "bridge index restored")
    click(ST_ENHANCE)
    click(ST_BRIDGE)
    assert send(ST_ENHANCE, BM_GETCHECK) == 0 and saved().get("enhance") is False
    assert send(ST_BRIDGE, BM_GETCHECK) == 0 and saved().get("bridge") is False
    wait(lambda: "截屏增强：已关闭" in read(ST_STATUS) or "已关闭" in read(ST_STATUS), "advanced toggles off")
    passed("advanced startup options: capture enhancement, path, bridge mode and instance index persist")

    # General options remain visible alongside the advanced options.
    assert visible(ST_CLIENT) and visible(ST_TOUCH) and visible(ST_ENHANCE)
    click(ST_LAUNCH)
    assert send(ST_LAUNCH, BM_GETCHECK) == 0 and saved().get("launch_client") is False
    assert "是否启动客户端：已关闭" in read(ST_STATUS)
    click(ST_LAUNCH)
    assert send(ST_LAUNCH, BM_GETCHECK) == 1 and saved().get("launch_client") is True
    choose_option(ST_PROFILE, 0)
    wait(lambda: saved().get("profile") == 0 and "连接配置：通用模式" in read(ST_STATUS), "generic profile")
    choose_option(ST_PROFILE, 1)
    wait(lambda: saved().get("profile") == 1 and "连接配置：MuMu 模拟器" in read(ST_STATUS), "mumu profile")
    assert "自动检测连接已关闭" in read(ST_STATUS)
    choose_option(ST_TOUCH, 1)
    wait(lambda: "尚未接入" in read(ST_STATUS), "touch fallback notice")
    assert send(ST_TOUCH, 0x147) == 0 and saved().get("touch") == 0 and "ADB Input" in read(ST_STATUS)
    choose_option(ST_CLIENT, 1)
    wait(lambda: saved().get("client") == 1 and "客户端类型：国际服" in read(ST_STATUS), "international client")
    assert "未检测到该客户端" in read(ST_STATUS)
    choose_option(ST_CLIENT, 0)
    wait(lambda: saved().get("client") == 0 and "客户端类型：官服" in read(ST_STATUS), "official client")
    passed("general startup options: launch switch, connection profile, touch fallback and client switch")

    # Screenshot test without a ready device, then the three-line report.
    assert send(DEVICES, LB_GETCOUNT) == 0 and not enabled(LOGIN)
    click(ST_SCREENSHOT)
    wait(lambda: read(ST_STATUS) == "截图测试失败：没有就绪设备，请先连接模拟器并刷新。", "screenshot no device")
    log_has("截图测试失败：没有就绪设备，请先连接模拟器并刷新。")
    click(ST_REPORT)
    wait(lambda: read(ST_STATUS).startswith("作战日报 "), "battle report")
    report = read(ST_STATUS).splitlines()
    assert len(report) == 3, report
    assert re.match(r"^作战日报 \d{4}-\d{2}-\d{2} \d{2}:\d{2}$", report[0]), report[0]
    assert report[1] == "官服（未选择客户端）｜启动：是｜触控：ADB Input｜任务：登录", report[1]
    assert report[2] == "未选择设备｜MuMu｜截屏增强：关｜桥接：关", report[2]
    assert all(line in read(LOG) for line in report)
    screenshot("startup-report.png")
    passed("screenshot test reports missing device; battle report shows all startup options and selected tasks")

def test(adb, appdata, config_dir):
    # Initial state: startup fill of the isolated ADB path, default daily tab.
    log_has("已载入 ADB：")
    assert Path(read(PATH)) == adb, read(PATH)
    wait(lambda: enabled(REFRESH), "startup idle")
    assert visible(LOGIN) and not enabled(LOGIN)
    assert ctrl_text(HEADER) == "MaaXXL"
    check_four_tabs()
    assert ctrl_text(LOGIN) == "运行所选任务（1）"
    assert ctrl_text(TASKS_TITLE) == "任务列表" and ctrl_text(REPORT_TITLE) == "运行日志"
    assert ctrl_text(PANEL_TITLE) == "任务设置 · 登录"
    assert ctrl_text(PANEL_DESC) == "配置启动客户端、连接、触控与 MuMu；修改自动保存。"
    assert all(visible(i) for i in (ST_HINT, ST_TAB_GENERAL, ST_TAB_ADVANCED, ST_SCREENSHOT, ST_REPORT, ST_STATUS, ST_CLIENT_LABEL, ST_CLIENT, ST_LAUNCH, AUTO_DETECT, ST_PROFILE_LABEL, ST_PROFILE, PATH_LABEL, PATH, BROWSE, PORT_LABEL, PORT, CONNECT, REFRESH, ST_TOUCH_LABEL, ST_TOUCH, ST_ENHANCE, ST_MUMU_LABEL, ST_MUMU_PATH, ST_MUMU_BROWSE, ST_BRIDGE, ST_BRIDGE_LABEL, ST_BRIDGE_INDEX, ST_MUMU_HINT))
    assert enabled(ST_TAB_GENERAL) and not enabled(ST_TAB_ADVANCED)
    assert all(not visible(i) for i in (DEVICES, DEV_EMPTY, DEV_LABEL, DIAGNOSE, DETAIL_BODY, INSTANCE, APPLICATION, ROLE, APP_LABEL, ROLE_LABEL))
    assert read(DONE_LABEL) == "停在游戏大厅"
    text = read(LOG)
    assert re.search(r"\[\d{2}:\d{2}:\d{2}\] MaaXXL 已启动。", text), text
    for i in REMOVED:
        assert not U.GetDlgItem(window, i), f"removed control {i} still exists"
    for i in all_child_ids():
        label = ctrl_text(i)
        assert ("识别" not in label or i in (178, 180, 181, 182, 183, 185, 187, 188, 191, 192)) and "雷霆" not in label and "●" not in label, (i, label)
    passed("startup tab texts, login panel, log timestamp and removed recognition controls")

    # Native control contract: owner-drawn buttons keep BUTTON semantics; log stays a memo.
    for i in OWNER_BUTTONS + SETTINGS_NAV + [178, 182, 183, 184, 185, 186, 190, 191, 192, 341, 302, 303, PROGRAM_CHECK, PROGRAM_LOCAL, PROGRAM_APPLY, RESOURCES_CHECK, RESOURCES_LOCAL, RESOURCES_APPLY, RESTORE_RESOURCES]:
        assert class_name(i) == "Button", (i, class_name(i))
        st = style(i)
        assert st & 0xF == 0xB, (i, hex(st))  # BS_OWNERDRAW
        assert st & 0x10000, (i, "WS_TABSTOP")
    for i in TASKS:
        assert visible(i) and enabled(i)
        assert ctrl_text(i).startswith(TASK_NAMES[TASKS.index(i)]), (i, ctrl_text(i))
    assert class_name(LOG) == "Edit" and class_name(DETAIL_BODY) == "Edit"
    log_style = style(LOG)
    assert log_style & 0x800 and log_style & 0x4 and log_style & 0x10000 and log_style & 0x00200000
    assert class_name(DEVICES) == "ListBox"
    dev_style = style(DEVICES)
    assert dev_style & 0x1 and dev_style & 0x10 and dev_style & 0x40 and dev_style & 0x10000
    assert class_name(PATH) == "Edit" and class_name(PORT) == "ComboBox"
    assert style(PORT) & 3 == 2 and style(PORT) & 0x10000  # editable CBS_DROPDOWN, WS_TABSTOP
    for i, expected in [(SETTINGS_TITLE, "连接设置"), (SETTINGS_HELP_TITLE, "使用说明")]:
        assert ctrl_text(i) == expected
    passed("native control classes, owner-draw styles, tab stops and log memo semantics")

    # Three-column geometry at startup (no devices).
    rects, cw, ch = check_visible_layout("daily-login")
    for a, b in [(CHECK_LOGIN, PANEL_TITLE)]:
        assert rects[a][2] <= rects[b][0], (rects[a], rects[b])
    assert rects[TASKS_TITLE][1] < rects[CHECK_LOGIN][1] and rects[TASKS_TITLE][2] <= rects[CHECK_LOGIN][2]
    left = [CHECK_LOGIN, ADD_TASK, ALL, NONE, DONE_LABEL, LOGIN]
    middle = [PANEL_TITLE, PANEL_DESC, PATH_LABEL, PATH, BROWSE, PORT_LABEL, PORT, CONNECT, REFRESH, ST_HINT, ST_TAB_GENERAL, ST_SCREENSHOT, ST_REPORT, ST_STATUS]
    assert max(rects[i][2] for i in left) < min(rects[i][0] for i in middle)
    assert rects[LOGIN][0] <= rects[DONE_LABEL][0] < rects[DONE_LABEL][2] <= rects[LOGIN][2] + 1
    assert max(rects[i][2] for i in [PANEL_TITLE, PANEL_DESC, PATH_LABEL, PATH, BROWSE, PORT_LABEL, PORT, CONNECT, REFRESH, ST_HINT, ST_TAB_GENERAL, ST_SCREENSHOT, ST_REPORT, ST_STATUS, DONE_LABEL]) < rects[LOG][0]
    assert min(rects[PORT][3], rects[CONNECT][3]) > max(rects[PORT][1], rects[CONNECT][1]) and rects[PORT][2] <= rects[CONNECT][0], "port and connect share the address row"
    scale = dpi_scale()
    assert rects[LOG][0] < rects[TAB_SETTINGS][2] and rects[LOG][3] > ch - round(110 * scale)
    ys = [rects[TASKS[i]][1] for i in [0, 1, 2, 6, 4, 8, 5, 7, 3]]
    gaps = [b - a for a, b in zip(ys, ys[1:])]
    assert ys == sorted(ys) and len(set(ys)) == len(TASKS) and max(gaps) - min(gaps) <= 1, (ys, gaps, cw, ch)
    assert not visible(HEADER) and rects[TAB_DAILY][1] <= round(8 * scale), "one navigation row below the native title"
    assert rects[LOGIN][1] >= rects[TAB_DAILY][3], "run task button sits in the bottom bar"
    assert rects[LOGIN][2] < rects[PANEL_TITLE][0] and rects[LOGIN][1] > rects[LOG][3]
    assert rects[ALL][3] < rects[DONE_LABEL][1] < rects[LOGIN][1], "task actions, completion and run"
    assert rects[LOGIN][3] > ch - round(80 * scale) and rects[LOGIN][3] <= ch, "run task button lives in the footer bar"
    assert rects[TAB_DAILY][3] < rects[TASKS_TITLE][1] and rects[TAB_SETTINGS][3] < rects[TASKS_TITLE][1]
    assert not visible(DEV_EMPTY) and not visible(DETAIL_BODY)
    shot = screenshot("ui-daily-empty.png")
    assert shot.width >= 900 and shot.height >= 600, shot.size
    passed(f"daily three-column geometry {cw}x{ch}: top bar, task rail, task settings, log")

    # Checkbox state, task focus, preview detail and ALL/NONE.
    assert send(CHECK_LOGIN, BM_GETCHECK) == 1
    for i in TASKS[1:]:
        assert send(i, BM_GETCHECK) == 0, i
    click(CHECK_GUILD)
    assert read(PANEL_TITLE) == "任务设置 · 公会"
    log_has("已勾选“公会”。")
    desc = read(PANEL_DESC)
    assert "进入公会" in desc and "每日签到收据" in desc and "不许愿、不捐献" in desc
    assert visible(DETAIL_BODY) and enabled(DETAIL_BODY)
    detail = read(DETAIL_BODY)
    for needle in ["每日签到收据", "一键领取", "免费边界", "不许愿", "不捐献", "结果复核", "不会重复点击"]:
        assert needle in detail, needle
    for needle in ["【待开发】", "尚未接入真实流程", "不会向模拟器发送任何操作"]:
        assert needle not in detail, needle
    assert visible(LOGIN) and not enabled(LOGIN) and not visible(DEVICES) and not visible(PATH) and not visible(DEV_LABEL)
    assert send(CHECK_GUILD, BM_GETCHECK) == 1 and send(CHECK_LOGIN, BM_GETCHECK) == 1
    check_visible_layout("daily-guild")
    screenshot("ui-daily-guild.png")
    click(CHECK_GUILD)
    assert send(CHECK_GUILD, BM_GETCHECK) == 0 and send(CHECK_LOGIN, BM_GETCHECK) == 1
    log_has("已取消勾选“公会”；其他已勾选任务仍会继续执行。")
    click(CHECK_LOGIN)
    assert read(PANEL_TITLE) == "任务设置 · 登录"
    assert send(CHECK_LOGIN, BM_GETCHECK) == 0, "clicking focused login toggles it off"
    log_has("已取消勾选“登录”；运行任务已禁用。")
    assert visible(LOGIN) and not enabled(LOGIN)
    click(CHECK_LOGIN)
    assert send(CHECK_LOGIN, BM_GETCHECK) == 1
    log_has("已勾选“登录”。")
    click(NONE)
    assert send(CHECK_LOGIN, BM_GETCHECK) == 0
    log_has("已清空任务勾选。")
    click(ALL)
    assert send(CHECK_LOGIN, BM_GETCHECK) == 1
    assert send(CHECK_GUILD, BM_GETCHECK) == 1
    assert send(CHECK_PET, BM_GETCHECK) == 1
    log_has("已全选可执行任务（登录、公会、培欲、任务、打工、香肠伯、召唤、市集、出击）。")
    assert send(CHECK_SAUSAGE, BM_GETCHECK) == 1
    assert send(CHECK_MARKET, BM_GETCHECK) == 1
    assert send(CHECK_SORTIE, BM_GETCHECK) == 1
    assert send(CHECK_SUMMON, BM_GETCHECK) == 1
    assert send(CHECK_QUEST, BM_GETCHECK) == 1
    assert send(CHECK_WORK, BM_GETCHECK) == 1
    assert send(CHECK_SAUSAGE, BM_GETCHECK) == 1
    passed("task rows: focus preview, login toggle, only-login check state, ALL/NONE")
    click(CHECK_SUMMON)
    assert read(PANEL_TITLE) == "任务设置 · 召唤"
    assert "常驻召唤" in read(PANEL_DESC) and "每日 1 次免费单抽" in read(PANEL_DESC)
    detail = read(DETAIL_BODY)
    assert "常驻召唤" in detail and "Free" in detail and "1 次" in detail and "揭示" in detail
    assert visible(LOGIN) and not enabled(LOGIN)
    passed("summon task panel: description, free daily single-pull notes and disabled run before device selection")

    # ALL was used above. It must never enable a resource-consuming option.
    check_pet_settings()

    # Settings tab shares connection controls and keeps the log; focus persists.
    click(CHECK_GUILD)
    before_log = read(LOG)
    click(TAB_SETTINGS)
    assert visible(SETTINGS_TITLE) and not visible(SETTINGS_HELP) and ctrl_text(SETTINGS_TITLE) == "连接设置"
    settings_help = ctrl_text(SETTINGS_HELP)
    assert "点击左下角“运行所选任务”" in settings_help and "仅运行出击" in settings_help
    assert class_name(SETTINGS_HELP) == "Edit" and style(SETTINGS_HELP) & 0x800
    assert "按住任务名上下拖动可调整列表顺序（运行顺序与列表一致）" in settings_help
    assert "按列表从上到下执行" in settings_help
    assert "公会已加入时只确认每日免费签到收据并领取一次达标档位奖励，未加入或入口无响应时跳过公会并继续后续任务（不自动加入/申请/创建），不许愿、不捐献、不参与公会战。" in settings_help
    for i in TASKS + MARKET_OPTIONS + SORTIE_PANEL + [ALL, NONE, TASKS_TITLE, PANEL_TITLE, PANEL_DESC, DETAIL_BODY]:
        assert not visible(i), (i, "should be hidden on settings tab")
    assert visible(LOGIN) and not enabled(LOGIN), "run task stays visible but disabled on settings"
    for i in [PATH_LABEL, PATH, BROWSE, PORT_LABEL, PORT, CONNECT, REFRESH, DIAGNOSE]:
        assert visible(i), (i, "shared connection controls")
    assert not visible(LOG) and read(LOG) == before_log and visible(DEVICES) and visible(DEV_LABEL)
    rects, _, _ = check_visible_layout("settings")
    assert rects[SETTINGS_TITLE][0] > rects[NAV_CONNECTION][2]
    check_port_alignment()
    screenshot("ui-settings.png")
    click(NAV_HELP)
    assert visible(SETTINGS_HELP) and not visible(DEVICES) and not visible(PATH)
    click(NAV_CONNECTION)
    click(TAB_DAILY)
    assert visible(LOG) and read(LOG) == before_log
    assert read(PANEL_TITLE) == "任务设置 · 公会" and visible(DETAIL_BODY) and visible(LOGIN) and not enabled(LOGIN)
    click(CHECK_LOGIN)
    assert read(PANEL_TITLE) == "任务设置 · 登录" and visible(LOGIN)
    if send(CHECK_LOGIN, BM_GETCHECK) == 0:
        click(CHECK_LOGIN)
    assert send(CHECK_LOGIN, BM_GETCHECK) == 1
    passed("settings tab visibility, shared controls, persistent log and task focus")

    # Clear log, then refresh through the isolated ADB fixture.
    click(CLEAR)
    wait(lambda: read(LOG) == "", "log cleared")
    click(TAB_SETTINGS)
    click(REFRESH)
    log_has("已刷新，发现 4 台本机设备。")
    assert send(DEVICES, LB_GETCOUNT) == 4 and send(DEVICES, LB_GETCURSEL) == -1
    assert read(PORT) == "" and not enabled(DIAGNOSE) and not enabled(LOGIN)
    assert visible(DEVICES) and not visible(DEV_EMPTY)
    rows = [list_text(i) for i in range(4)]
    assert "emulator-5554" in rows[0] and "[offline]" in rows[0], rows
    assert "127.0.0.1:16384" in rows[1] and "[device]" in rows[1] and "Test_Emulator" in rows[1], rows
    assert "127.0.0.1:15555" in rows[2] and "[unauthorized]" in rows[2], rows
    assert "127.0.0.1:15556" in rows[3] and "[device]" in rows[3], rows
    wait(lambda: enabled(REFRESH) and enabled(CONNECT), "refresh idle")
    assert visible(DEVICES) and not visible(DEV_EMPTY)
    passed("refresh lists four local devices without implicit selection")
    check_port_choices()

    # A shared ADB serial is insufficient to identify a game app or a role.
    assert not enabled(INSTANCE) and not enabled(ROLE)
    two_apps = adb.with_name("two_apps")
    two_apps.touch()
    select_device(1)
    assert enabled(APPLICATION) and not enabled(ROLE) and not enabled(LOGIN)
    assert read(APPLICATION) == "请选择应用"
    choose_option(APPLICATION, 1)
    assert enabled(APPLICATION) and read(ROLE) == "未标记"
    choose_option(ROLE, 1)
    assert "官服 · 大号" in read(RUN_STATUS)
    choose_option(APPLICATION, 2)
    assert read(ROLE) == "未标记"
    choose_option(ROLE, 2)
    assert "离线版 · 小号" in read(RUN_STATUS)
    assert "大号 / 小号" in list_text(1) and "小号" not in list_text(3)
    click(TAB_DAILY)
    click(LOGIN)
    log_has("无法启动 XXL")
    wait(lambda: enabled(REFRESH) and enabled(ROLE), "explicit app launch error")
    assert adb.with_name("selected_launches").read_text() == "offline"
    click(TAB_SETTINGS)
    passed("explicit offline package failure stops without switching to the official app")
    prefs = config_dir / "device-profiles.json"
    saved = prefs.read_bytes()
    assert set(json.loads(saved).values()) == {"large", "small"}
    select_device(1)
    assert not enabled(LOGIN) and not enabled(ROLE)
    choose_option(APPLICATION, 1)
    assert read(ROLE) == "大号"
    choose_option(ROLE, 0)
    assert read(ROLE) == "未标记" and len(json.loads(prefs.read_bytes())) == 1
    assert "大号" not in list_text(1) and "小号" in list_text(1)
    choose_option(APPLICATION, 2)
    assert read(ROLE) == "小号"
    prefs.write_text("{", encoding="utf-8")
    choose_option(ROLE, 1)
    assert read(ROLE) == "小号" and prefs.read_bytes() == b"{"
    log_has("无法保存账号标记")
    prefs.unlink()
    two_apps.unlink()
    missing = adb.with_name("no_supported_app")
    missing.touch()
    select_device(1)
    assert not any(enabled(i) for i in (LOGIN, APPLICATION, ROLE))
    assert enabled(DIAGNOSE) and read(APPLICATION) == "应用不可用"
    log_has("未找到受支持的 XXL 应用")
    missing.unlink()
    passed("same-device package choice, independent role persistence, clear and write failure")

    # Offline / unauthorized / old Android diagnostics, selected port update.
    select_device(0)
    assert read(PORT) == "" and enabled(DIAGNOSE) and not enabled(LOGIN)
    assert "已选择 emulator-5554" in read(LOG)
    click(DIAGNOSE)
    log_has("失败：设备离线或未就绪")
    wait(lambda: enabled(REFRESH) and enabled(DIAGNOSE), "offline diagnose idle")
    select_device(1)
    assert read(PORT) == "16384" and enabled(ROLE) and enabled(DIAGNOSE)
    click(DIAGNOSE)
    log_has("127.0.0.1:16384 · Android 15 · API 35 · 连接检查通过。")
    wait(lambda: enabled(ROLE) and enabled(REFRESH), "diagnose idle")
    select_device(2)
    assert read(PORT) == "15555" and not enabled(LOGIN)
    click(DIAGNOSE)
    log_has("设备未授权，请在模拟器里确认调试授权后刷新。")
    log_has("失败：设备未授权，请在模拟器内确认 ADB 调试授权。")
    wait(lambda: enabled(REFRESH) and enabled(DIAGNOSE), "unauthorized diagnose idle")
    assert not enabled(ROLE), "unauthorized device keeps target role disabled"
    select_device(3)
    assert read(PORT) == "15556"
    click(TAB_DAILY)
    assert enabled(LOGIN)
    click(LOGIN)
    log_has("失败：系统版本过低，请换用 Android 10（API 29）或更高版本。")
    wait(lambda: enabled(LOGIN) and enabled(REFRESH), "login re-enabled after version error")
    click(TAB_SETTINGS)
    passed("device selection updates port; offline, unauthorized and Android 9 rejected")

    # Real login flow against mock: background wait, title tap, then lobby.
    click(TAB_DAILY)
    shot = screenshot("ui-daily-ready.png")
    assert shot.width >= 900
    click(TAB_SETTINGS)
    select_device(1)
    click(TAB_DAILY)
    click(NONE)
    log_has("已清空任务勾选。")
    click(CHECK_LOGIN)
    log_has("已勾选“登录”。")
    assert send(CHECK_LOGIN, BM_GETCHECK) == 1
    for i in [CHECK_SORTIE, CHECK_SUMMON, CHECK_QUEST, CHECK_MARKET]:
        assert send(i, BM_GETCHECK) == 0, i
    clear = adb.parent
    for name in ["update", "tapped", "title_tapped", "loginform", "unknown_tap",
                 "popup", "popup_prechecked", "popup_ticked", "popup_closed"]:
        (clear / name).unlink(missing_ok=True)
    (clear / "slow").touch()
    click(LOGIN)
    wait(lambda: not enabled(REFRESH), "login running", 4)
    assert not enabled(ALL) and not enabled(NONE) and not enabled(CONNECT) and not enabled(LOGIN)
    assert not any(map(enabled, TASKS + MARKET_OPTIONS)) and enabled(CLEAR)
    log_has("登录流程完成：已进入 XXL 游戏大厅（1080×1920）。", 15)
    log_has("本次启动：XXL 正式版（com.nightfun.xxlwoofia）。")
    log_has("更新确认点击 0 次，点击 TAP TO START 1 次，弹窗点击 0 次，弹窗返回 0 次。")
    assert (clear / "title_tapped").read_text() == "540 1765"
    assert not (clear / "tapped").exists() and not (clear / "unknown_tap").exists()
    (clear / "slow").unlink(missing_ok=True)
    wait(lambda: enabled(REFRESH) and enabled(LOGIN), "login idle")
    screenshot("ui-login-done.png")
    passed("login waits in background, taps TAP TO START once and reports the settled lobby")

    # Update dialog: only a clickable confirm with update context is tapped.
    click(CLEAR)
    wait(lambda: read(LOG) == "", "log cleared for update flow")
    (clear / "update").touch()
    for name in ["tapped", "title_tapped", "slow", "unknown_tap"]:
        (clear / name).unlink(missing_ok=True)
    click(LOGIN)
    log_has("更新确认点击 1 次，点击 TAP TO START 1 次，弹窗点击 0 次，弹窗返回 0 次。", 15)
    assert (clear / "tapped").read_text() == "540 1000", (clear / "tapped").read_text()
    assert (clear / "title_tapped").read_text() == "540 1765"
    assert "登录流程完成：已进入 XXL 游戏大厅（1080×1920）。" in read(LOG)
    for name in ["update", "tapped", "title_tapped", "unknown_tap"]:
        (clear / name).unlink(missing_ok=True)
    wait(lambda: enabled(REFRESH) and enabled(LOGIN), "update login idle")
    passed("update dialog context taps the confirmed button once then enters the lobby")

    # 主页推荐 popup (unticked): tick 今日不再显示, then close via the lower-left button.
    click(CLEAR)
    wait(lambda: read(LOG) == "", "log cleared for popup flow")
    (clear / "popup").touch()
    click(LOGIN)
    log_has("登录流程完成：已进入 XXL 游戏大厅（1080×1920）。", 15)
    log_has("弹窗点击 2 次，弹窗返回 0 次。", 15)
    assert (clear / "title_tapped").read_text() == "540 1765"
    assert (clear / "popup_ticked").read_text() == "450 1820"
    assert (clear / "popup_closed").read_text() == "63 1811"
    assert not (clear / "unknown_tap").exists() and not (clear / "tapped").exists()
    wait(lambda: enabled(REFRESH) and enabled(LOGIN), "popup login idle")
    screenshot("ui-login-popup.png")
    for name in ["popup", "popup_ticked", "popup_closed", "title_tapped"]:
        (clear / name).unlink(missing_ok=True)

    # Already ticked popup: leave the checkbox alone (a blind tap would untick it), only close.
    click(CLEAR)
    wait(lambda: read(LOG) == "", "log cleared for prechecked popup flow")
    (clear / "popup").touch()
    (clear / "popup_prechecked").touch()
    click(LOGIN)
    log_has("登录流程完成：已进入 XXL 游戏大厅（1080×1920）。", 15)
    log_has("弹窗点击 1 次，弹窗返回 0 次。", 15)
    assert not (clear / "popup_ticked").exists(), "checked checkbox must not be tapped"
    assert (clear / "popup_closed").read_text() == "63 1811"
    assert not (clear / "unknown_tap").exists()
    wait(lambda: enabled(REFRESH) and enabled(LOGIN), "prechecked popup login idle")
    for name in ["popup", "popup_prechecked", "popup_closed", "title_tapped"]:
        (clear / name).unlink(missing_ok=True)
    passed("主页推荐 popup: ticks 今日不再显示 only when unticked, then closes and enters the lobby")

    # Platform member login form: error and pause without attempting any login or captcha.
    click(CLEAR)
    wait(lambda: read(LOG) == "", "log cleared for platform form flow")
    (clear / "loginform").touch()
    for name in ["tapped", "title_tapped", "unknown_tap"]:
        (clear / name).unlink(missing_ok=True)
    click(LOGIN)
    log_has("失败：检测到「平台会员登录」表单：登录流程已报错并暂停，不会自动登录或通过验证。请先在模拟器中手动登录后重试。", 15)
    assert (clear / "title_tapped").read_text() == "540 1765"
    assert not (clear / "tapped").exists() and not (clear / "unknown_tap").exists()
    for name in ["loginform", "title_tapped"]:
        (clear / name).unlink(missing_ok=True)
    wait(lambda: enabled(REFRESH) and enabled(LOGIN), "platform form login idle")
    passed("platform member login form errors and pauses without clicking login or verification")

    # 市集 task: market option checkboxes only appear on its daily panel and default to off.
    click(CLEAR)
    wait(lambda: read(LOG) == "", "log cleared for market options")
    click(CHECK_MARKET)
    assert read(PANEL_TITLE) == "任务设置 · 市集"
    assert send(CHECK_MARKET, BM_GETCHECK) == 1
    log_has("已勾选“市集”。")
    assert enabled(LOGIN)
    assert "每日市集" in read(PANEL_DESC) and "FREE" in read(PANEL_DESC)
    detail = read(DETAIL_BODY)
    for needle in ["免费商品", "FREE", "默认全部不勾选", "每次购买只买 1 件", "钻石"]:
        assert needle in detail, needle
    for i, label in zip(MARKET_OPTIONS, MARKET_LABELS):
        assert visible(i) and enabled(i) and ctrl_text(i) == label, (i, ctrl_text(i))
        assert send(i, BM_GETCHECK) == 0, i
    rects, _, _ = check_visible_layout("daily-market")
    for i in MARKET_OPTIONS:
        assert rects[i][0] >= rects[DETAIL_BODY][0] and rects[i][2] <= rects[DETAIL_BODY][2], (i, rects[i], rects[DETAIL_BODY])
        assert rects[i][1] >= rects[DETAIL_BODY][3], (i, rects[i], rects[DETAIL_BODY])
    screenshot("ui-daily-market.png")
    click(CHECK_MARKET)
    assert send(CHECK_MARKET, BM_GETCHECK) == 0
    log_has("已取消勾选“市集”；其他已勾选任务仍会继续执行。")
    assert enabled(LOGIN), "login remains runnable while market is unchecked"
    click(CHECK_MARKET)
    assert send(CHECK_MARKET, BM_GETCHECK) == 1
    log_has("已勾选“市集”。")
    assert enabled(LOGIN)
    for i, label in zip(MARKET_OPTIONS, MARKET_LABELS):
        assert send(i, BM_GETCHECK) == 0, i
        click(i)
        assert send(i, BM_GETCHECK) == 1, i
        log_has(f"已开启市集购买项：{label}（每类至多购买 1 件）。")
        click(i)
        assert send(i, BM_GETCHECK) == 0, i
        log_has(f"已关闭市集购买项：{label}。")
    passed("market task panel: description, six labelled options, layout, default off and independent toggles")

    # Market options follow the daily market panel and disappear on the settings tab.
    before_log = read(LOG)
    click(TAB_SETTINGS)
    for i in MARKET_OPTIONS:
        assert not visible(i), (i, "should be hidden on settings tab")
    assert visible(LOGIN) and not enabled(LOGIN) and read(LOG) == before_log
    click(TAB_DAILY)
    assert read(PANEL_TITLE) == "任务设置 · 市集"
    for i in MARKET_OPTIONS:
        assert visible(i), i
    assert send(CHECK_MARKET, BM_GETCHECK) == 1 and enabled(LOGIN)
    check_visible_layout("daily-market-restored")
    passed("market options hide on the settings tab and return with the focused market panel")

    # Queue runs every checked task, so deselect login before single-task market runs.
    click(CHECK_LOGIN)
    assert send(CHECK_LOGIN, BM_GETCHECK) == 0
    log_has("已取消勾选“登录”；其他已勾选任务仍会继续执行。")
    assert send(CHECK_MARKET, BM_GETCHECK) == 1 and enabled(LOGIN)

    market_files = ["market_active", "market_mode", "market_page", "market_mask0", "market_mask1",
                    "market_kind", "market_pending", "market_swipes", "market_taps", "market_swipes_log"]

    # 市集 default run: claims the first FREE item only, scrolls the grid and returns to the lobby.
    for i in MARKET_OPTIONS:
        assert send(i, BM_GETCHECK) == 0, i
    click(CLEAR)
    wait(lambda: read(LOG) == "", "log cleared for market default run")
    for name in ["update", "tapped", "title_tapped", "loginform", "unknown_tap", "popup",
                 "popup_prechecked", "popup_ticked", "popup_closed"] + market_files:
        (clear / name).unlink(missing_ok=True)
    (clear / "title_tapped").touch()
    click(LOGIN)
    log_has("运行任务“市集”：127.0.0.1:16384（免费领取；付费项：仅免费领取）")
    log_has("市集流程完成：领取免费商品 1 件，购买付费铃铛 0 件，跳过 0 项。", 30)
    log_has("· 已领取免费商品（第 1 行第 1 列），购买 1 件。")
    wait(lambda: enabled(LOGIN) and enabled(REFRESH), "market default idle", 10)
    assert "本轮已购买" not in read(LOG)
    assert (clear / "market_taps").read_text().splitlines() == ["126 782", "689 1214", "540 1824", "56 1818"]
    assert (clear / "market_swipes_log").read_text().splitlines() == ["540 1500 540 960 400"] * 3
    assert not (clear / "unknown_tap").exists()
    assert (clear / "market_mask0").read_text().strip() == "1"
    assert (clear / "market_mask1").read_text().strip() == "0"
    assert not (clear / "market_active").exists()
    screenshot("ui-market-default.png")
    passed("market default run: claims only FREE, scrolls with swipe, logs result and returns to the lobby")

    # 市集 all options: buys each selected discounted bell and both coin bells, one piece each.
    for i in MARKET_OPTIONS:
        click(i)
        assert send(i, BM_GETCHECK) == 1, i
    click(CLEAR)
    wait(lambda: read(LOG) == "", "log cleared for market all-options run")
    for name in ["unknown_tap"] + market_files:
        (clear / name).unlink(missing_ok=True)
    click(LOGIN)
    log_has("运行任务“市集”：127.0.0.1:16384（免费领取；付费项：20%OFF 银酒铃、50%OFF 银酒铃、20%OFF 金酒铃、50%OFF 金酒铃、金币 银酒铃、金币 金酒铃）")
    log_has("市集流程完成：领取免费商品 1 件，购买付费铃铛 6 件，跳过 0 项。", 60)
    log_has("· 已领取免费商品（第 1 行第 1 列），购买 1 件。")
    for note in ["· 已购买20%OFF 银酒铃 1 件（第 1 行第 2 列）。",
                 "· 已购买50%OFF 金酒铃 1 件（第 1 行第 3 列）。",
                 "· 已购买50%OFF 银酒铃 1 件（第 1 行第 4 列）。",
                 "· 已购买20%OFF 金酒铃 1 件（第 1 行第 5 列）。",
                 "· 已购买金币 银酒铃 1 件（第 1 行第 1 列）。",
                 "· 已购买金币 金酒铃 1 件（第 1 行第 2 列）。"]:
        log_has(note, 5)
    log_has("本轮已购买：已购买20%OFF 银酒铃 1 件（第 1 行第 2 列）；已购买50%OFF 金酒铃 1 件（第 1 行第 3 列）；已购买50%OFF 银酒铃 1 件（第 1 行第 4 列）；已购买20%OFF 金酒铃 1 件（第 1 行第 5 列）；已购买金币 银酒铃 1 件（第 1 行第 1 列）；已购买金币 金酒铃 1 件（第 1 行第 2 列）。")
    wait(lambda: enabled(LOGIN) and enabled(REFRESH), "market all-options idle", 10)
    expected_taps = ["126 782", "689 1214", "540 1824",
                     "341 782", "689 1214", "540 1824",
                     "555 782", "689 1214", "540 1824",
                     "770 782", "689 1214", "540 1824",
                     "978 782", "689 1214", "540 1824",
                     "126 782", "689 1214", "540 1824",
                     "341 782", "689 1214", "540 1824",
                     "56 1818"]
    assert (clear / "market_taps").read_text().splitlines() == expected_taps
    assert (clear / "market_swipes_log").read_text().splitlines() == ["540 1500 540 960 400"] * 3
    assert not (clear / "unknown_tap").exists()
    assert (clear / "market_mask0").read_text().strip() == "31"
    assert (clear / "market_mask1").read_text().strip() == "3"
    assert not (clear / "market_active").exists()
    screenshot("ui-market-all-options.png")
    passed("market all-options run: buys free item, four discounted bells and two coin bells, one each")

    # 打工 task panel and run: claims first, then works, then returns to the lobby.
    work_files = ["work_active", "work_mode", "work_taps"]
    click(CLEAR)
    wait(lambda: read(LOG) == "", "log cleared for work panel")
    assert send(CHECK_WORK, BM_GETCHECK) == 0
    click(CHECK_WORK)
    assert read(PANEL_TITLE) == "任务设置 · 打工"
    assert send(CHECK_WORK, BM_GETCHECK) == 1
    log_has("已勾选“打工”。")
    assert enabled(LOGIN)
    assert "先识别并点击「一键领取」" in read(PANEL_DESC) and "【待开发】" not in read(PANEL_DESC)
    click(CHECK_WORK)
    assert send(CHECK_WORK, BM_GETCHECK) == 0
    log_has("已取消勾选“打工”；其他已勾选任务仍会继续执行。")
    assert enabled(LOGIN), "market remains runnable while work is unchecked"
    click(CHECK_WORK)
    assert send(CHECK_WORK, BM_GETCHECK) == 1
    log_has("已勾选“打工”。")
    assert enabled(LOGIN)
    detail = read(DETAIL_BODY)
    for needle in ["一键领取", "一键打工", "确认面板", "返回游戏大厅", "不会重复点击"]:
        assert needle in detail, needle
    assert "【待开发】" not in detail
    check_visible_layout("daily-work")
    screenshot("ui-daily-work.png")
    passed("work panel: description, checkbox toggle and run enablement")

    for name in ["update", "tapped", "title_tapped", "loginform", "unknown_tap", "popup",
                 "popup_prechecked", "popup_ticked", "popup_closed"] + market_files + work_files:
        (clear / name).unlink(missing_ok=True)
    (clear / "title_tapped").touch()
    # 队列会执行所有已勾选任务，运行打工前清空其余勾选，仅保留打工。
    click(NONE)
    log_has("已清空任务勾选。")
    click(CHECK_WORK)
    assert send(CHECK_WORK, BM_GETCHECK) == 1
    log_has("已勾选“打工”。")
    click(LOGIN)
    log_has("运行任务“打工”：127.0.0.1:16384（先识别并执行一键领取，再识别并执行一键打工）")
    log_has("打工流程完成：执行一键领取 1 次，执行一键打工 1 次。", 40)
    log_has("· 已点击“一键领取”，奖励弹窗已出现并关闭。")
    log_has("· 已点击“一键打工”并确认提交，按钮已转为不可用。")
    wait(lambda: enabled(LOGIN) and enabled(REFRESH), "work run idle", 10)
    work_taps = (clear / "work_taps").read_text().splitlines()
    assert work_taps == ["989 747", "678 1817", "540 1650", "399 1817", "689 1553", "44 1820"], work_taps
    assert not (clear / "unknown_tap").exists()
    assert not (clear / "work_active").exists()
    log_has("· 关闭奖励弹窗后“一键领取”仍为可用状态，已完成任务可能尚未结算，请人工核对。")
    screenshot("ui-work-run.png")
    passed("work run: enters from lobby, claims with popup confirm, then works and returns to the lobby")

    if os.getenv("MAAXXL_PET_REPLAY"):
        fixtures = Path(os.environ["MAAXXL_PET_REPLAY"])
        for stage, frame in [("home", "home"), ("gold", "gold"), ("overlay", "overlay"),
                             ("gray", "v08"), ("returned", "home"), ("blocked", "wrong_label")]:
            (clear / f"pet-{stage}.png").write_bytes((fixtures / f"{frame}.png").read_bytes())
        for stage, result, expected in [
            ("home", "培欲完成：契合度已结算 1 次，已回大厅。", ["home","gold","overlay","gray"]),
            ("gray", "培欲跳过：暂无可结算契合度，已回大厅。", ["gray"]),
            ("blocked", "培欲失败：", []),
        ]:
            click(NONE)
            click(CHECK_PET)
            if stage == "blocked":
                click(CHECK_QUEST)
            click(CLEAR)
            wait(lambda: read(LOG) == "", "clear cultivation run")
            (clear / "pet_stage").write_text(stage)
            (clear / "pet_taps").write_text("")
            (clear / "unknown_tap").unlink(missing_ok=True)
            click(LOGIN)
            log_has(result, 40)
            wait(lambda: enabled(REFRESH), "settlement queue ended")
            assert [row.split()[0] for row in (clear / "pet_taps").read_text().splitlines()] == expected
            assert not (clear / "unknown_tap").exists()
            assert "运行任务“任务”" not in read(LOG)
            (clear / "pet_stage").unlink()
            passed("cultivation desktop queue: " + stage + " with exact tap sequence")
        click(NONE)
        click(CHECK_QUEST)
        click(CLEAR)
        (clear / "pet_stage").write_text("home")
        (clear / "pet_taps").write_text("")
        click(TAB_BATTLE)
        assert enabled(QUICK_PET) and not enabled(QUICK_STOP)
        click(QUICK_PET)
        wait(lambda: not enabled(QUICK_PET) and not enabled(SORTIE_ACTION), "quick action lock")
        log_has("培欲完成：契合度已结算 1 次，已回大厅。", 40)
        wait(lambda: enabled(QUICK_PET), "quick action ended")
        assert [row.split()[0] for row in (clear / "pet_taps").read_text().splitlines()] == ["home", "gold", "overlay", "gray"]
        assert "运行任务“任务”" not in read(LOG) and not (clear / "unknown_tap").exists()
        (clear / "pet_stage").unlink()
        click(TAB_DAILY)
        assert send(CHECK_QUEST, BM_GETCHECK) == 1 and send(CHECK_PET, BM_GETCHECK) == 0
        passed("one-click cultivation leaves daily queue unchanged")
        click(NONE)

    if os.getenv("MAAXXL_STORY_REPLAY"):
        frames = Path(os.environ["MAAXXL_STORY_REPLAY"])
        route = clear / "story_frames"
        taps = clear / "story_taps"
        for names, result, expected in [
            ("new story story confirm confirm prepare off on win lobby entry chapters two prepare on win next refill",
             "未补充体力", ["new", "story", "confirm", "prepare", "off", "win", "lobby",
                         "entry", "chapters", "two", "prepare", "win", "next"]),
            ("new prepare on fail", "战败", ["new", "prepare"]),
            ("new prepare on win new", "重复或倒退", ["new", "prepare", "win"]),
            ("new prepare on", "手动停止", ["new", "prepare"]),
        ]:
            click(CLEAR)
            wait(lambda: not read(LOG), "clear prior story run")
            for name in set(names.split()):
                (clear / f"story-{name}.png").write_bytes((frames / f"{name}.png").read_bytes())
            route.write_text("\n".join(names.split()), encoding="ascii")
            (clear / "story_index").write_text("0")
            taps.write_text("")
            click(TAB_BATTLE)
            assert enabled(QUICK_STORY) and not enabled(QUICK_STOP)
            click(QUICK_STORY)
            wait(lambda: enabled(QUICK_STOP), "story can stop")
            assert not any(enabled(i) for i in [QUICK_PET, QUICK_STORY, SORTIE_ACTION])
            if result == "手动停止":
                wait(lambda: "prepare " in taps.read_text(), "second action", 25)
                click(QUICK_STOP)
            log_has(result, 90)
            wait(lambda: enabled(QUICK_STORY) and not enabled(QUICK_STOP), "story idle")
            assert result in read(BATTLE_DETAIL), read(BATTLE_DETAIL)
            rows = [line.split() for line in taps.read_text().splitlines()]
            assert [r[0] for r in rows] == expected, rows
            if "confirm" in expected:
                assert "12-1 胜利" in read(LOG) and "12-2 胜利" in read(LOG)
                assert "13-1" in read(LOG)
                assert all(25 < int(x) < 150 and 85 < int(y) < 188 for n,x,y in rows if n == "story")
                assert all(575 < int(x) < 805 and 1145 < int(y) < 1228 for n,x,y in rows if n == "confirm")
            assert not (clear / "unknown_tap").exists()
            route.unlink()
            click(TAB_DAILY)
            passed("one-click story: " + result)

    # 公会 run: enters from lobby, confirms the auto sign receipt once, claims one eligible tier reward, closes popup and returns home.
    guild_files = ["guild_active", "guild_stage", "guild_taps"]
    click(NONE)
    log_has("已清空任务勾选。")
    for name in ["unknown_tap"] + guild_files:
        (clear / name).unlink(missing_ok=True)
    (clear / "title_tapped").touch()
    (clear / "guild_active").touch()
    (clear / "guild_stage").write_text("lobby")
    click(CHECK_GUILD)
    assert send(CHECK_GUILD, BM_GETCHECK) == 1
    log_has("已勾选“公会”。")
    assert enabled(LOGIN)
    click(CLEAR)
    wait(lambda: read(LOG) == "", "log cleared for guild run")
    click(LOGIN)
    log_has("运行任务“公会”：127.0.0.1:16384（已加入时确认每日签到收据并领取一次达标档位奖励；未加入或入口无响应时跳过；不许愿、不捐献）")
    log_has("公会流程完成：签到确认 1 次，一键领取 1 次。", 40)
    for note in ["· 已确认公会每日签到收据（进入公会时自动签到，仅关闭收据，不消耗资源）。",
                 "· 已点击公会任务“一键领取”，奖励弹窗已出现并关闭。",
                 "· 关闭奖励弹窗后“一键领取”已转为灰色不可用。",
                 "· 已点击公会任务页的“主页”按钮并确认回到游戏大厅。"]:
        log_has(note, 5)
    wait(lambda: enabled(LOGIN) and enabled(REFRESH), "guild run idle", 10)
    guild_taps = (clear / "guild_taps").read_text().splitlines()
    assert guild_taps == ["171 1617", "539 1233", "777 449", "539 1817", "543 1352", "1020 1817"], guild_taps
    assert not (clear / "unknown_tap").exists()
    assert not (clear / "guild_active").exists()
    screenshot("ui-guild-run.png")
    passed("guild run: confirms sign receipt once, claims once with popup, verifies claimed state and returns to lobby")

    # 公会未加入/离线版入口无响应：点击入口后仍停留在大厅，跳过公会且不加入/申请/创建，队列继续执行后续市集。
    skip_files = ["unknown_tap", "guild_active", "guild_stage", "guild_taps",
                  "market_active", "market_mode", "market_page", "market_mask0", "market_mask1",
                  "market_kind", "market_pending", "market_swipes", "market_taps", "market_swipes_log"]
    for name in skip_files:
        (clear / name).unlink(missing_ok=True)
    click(NONE)
    log_has("已清空任务勾选。")
    (clear / "title_tapped").touch()
    (clear / "guild_active").touch()
    (clear / "guild_stage").write_text("blocked")
    click(CHECK_GUILD)
    log_has("已勾选“公会”。")
    click(CHECK_MARKET)
    assert send(CHECK_MARKET, BM_GETCHECK) == 1
    for i in MARKET_OPTIONS:
        if send(i, BM_GETCHECK) == 1:
            click(i)
            assert send(i, BM_GETCHECK) == 0, i
    click(CLEAR)
    wait(lambda: read(LOG) == "", "log cleared for guild skip run")
    click(LOGIN)
    log_has("任务队列开始：共 2 项，依次执行 公会 → 市集；任一任务失败将停止后续任务。")
    log_has("公会流程跳过：点击大厅的公会入口后游戏仍停留在游戏大厅", 30)
    log_has("当前账号可能未加入公会，或离线版公会入口不可用/无响应", 5)
    log_has("未执行加入、申请、创建或任何领取操作，已跳过公会任务", 5)
    log_has("市集流程完成：领取免费商品 1 件，购买付费铃铛 0 件，跳过 0 项。", 40)
    skip_log = read(LOG)
    assert "公会流程完成" not in skip_log and "失败：" not in skip_log, skip_log
    assert skip_log.index("公会流程跳过") < skip_log.index("市集流程完成")
    assert "任务队列已停止" not in skip_log
    wait(lambda: enabled(LOGIN) and enabled(REFRESH), "guild skip queue idle", 15)
    assert (clear / "guild_taps").read_text().splitlines() == ["171 1617"]
    assert not (clear / "guild_active").exists() and not (clear / "guild_stage").exists()
    assert (clear / "market_taps").read_text().splitlines() == ["126 782", "689 1214", "540 1824", "56 1818"]
    assert not (clear / "unknown_tap").exists()
    screenshot("ui-guild-skip.png")
    passed("guild skip: unresponsive guild entry stays in lobby, skips without joining, and the queue continues to market")
    # 出击 task panel: four sortie modes, default activity, challenge disabled and story/side descriptions.
    click(CLEAR)
    wait(lambda: read(LOG) == "", "log cleared for sortie panel")
    click(NONE)
    log_has("已清空任务勾选。")
    click(CHECK_SORTIE)
    assert read(PANEL_TITLE) == "任务设置 · 出击"
    assert send(CHECK_SORTIE, BM_GETCHECK) == 1
    log_has("已勾选“出击”。")
    assert enabled(LOGIN)
    detail = wait(
        lambda: read(DETAIL_BODY) if "当前模式：活动" in read(DETAIL_BODY) else "",
        "sortie activity detail",
    )
    for needle in ["当前模式：活动", "出包-4", "速通", "补充能量至满"]:
        assert needle in detail, (needle, detail)
    for i, label in zip(SORTIE_MODES, SORTIE_LABELS):
        assert visible(i) and enabled(i) and ctrl_text(i) == label, (i, ctrl_text(i))
    assert visible(SORTIE_ACTION) and ctrl_text(SORTIE_ACTION) == "仅运行出击"
    for i in SORTIE_DIFFS + SORTIE_TARGETS:
        assert not visible(i), (i, "story controls hidden in activity mode")
    check_visible_layout("daily-sortie-activity")
    screenshot("ui-daily-sortie-activity.png")
    click(SORTIE_MODE_STORY)
    log_has("出击模式已选择“主线”。")
    detail = read(DETAIL_BODY)
    for needle in ["当前模式：主线（普通难度", "升级材料", "10 体力", "目标关卡：自动", "已接入"]:
        assert needle in detail, needle
    for i in SORTIE_DIFFS + SORTIE_TARGETS:
        assert visible(i) and enabled(i), (i, "story controls visible in story mode")
    for i, label in zip(SORTIE_DIFFS, ["普通 · 升级材料", "困难 · 角色碎片"]):
        assert ctrl_text(i) == label, (i, ctrl_text(i))
    assert ctrl_text(SORTIE_TARGET_CAPTION) == "指定关卡：左为章节，右为关卡（都留空自动）"
    check_visible_layout("daily-sortie-story")
    screenshot("ui-daily-sortie-story.png")
    click(SORTIE_DIFF_HARD)
    log_has("主线难度已选择“困难”（刷取角色碎片与突破材料等）。")
    detail = read(DETAIL_BODY)
    for needle in ["困难难度", "角色碎片与突破材料等", "20 体力", "1 次本关次数"]:
        assert needle in detail, needle
    click(SORTIE_DIFF_NORMAL)
    log_has("主线难度已选择“普通”（刷取升级材料）。")
    edit(SORTIE_CHAPTER, "2")
    edit(SORTIE_STAGE, "4")
    wait(lambda: "目标关卡：2-4" in read(DETAIL_BODY), "target detail updates")
    edit(SORTIE_STAGE, "")
    wait(lambda: "输入未完成或无效" in read(DETAIL_BODY), "incomplete target flagged")
    click(SORTIE_ACTION)
    log_has("失败：指定关卡需要同时填写章节和关卡编号（例如章节 2、关卡 4）；两者都留空则自动选择已解锁关卡。")
    edit(SORTIE_CHAPTER, "100")
    edit(SORTIE_STAGE, "4")
    wait(lambda: "输入未完成或无效" in read(DETAIL_BODY), "invalid target flagged")
    click(SORTIE_ACTION)
    log_has("失败：目标关卡「100-4」无效：章节需为 1-99，关卡需为 1-999。")
    edit(SORTIE_CHAPTER, "")
    edit(SORTIE_STAGE, "")
    wait(lambda: "目标关卡：自动" in read(DETAIL_BODY), "target detail resets to auto")
    click(SORTIE_DIFF_HARD)
    log_has("主线难度已选择“困难”（刷取角色碎片与突破材料等）。")
    click(SORTIE_MODE_SIDE)
    log_has("出击模式已选择“支线”。")
    assert "当前模式：支线" in read(DETAIL_BODY) and "果冻工坊" in read(DETAIL_BODY)
    for i in SORTIE_DIFFS + SORTIE_TARGETS:
        assert not visible(i), (i, "story controls hidden in side mode")
    check_visible_layout("daily-sortie-side")
    screenshot("ui-daily-sortie-side.png")
    click(SORTIE_MODE_CHALLENGE)
    log_has("出击模式已选择“挑战”。")
    assert "当前模式：挑战" in read(DETAIL_BODY) and "尚未接入" in read(DETAIL_BODY)
    assert not enabled(LOGIN), "challenge mode keeps run disabled"
    click(SORTIE_MODE_SIDE)
    assert enabled(LOGIN), "supported mode enables run for selected device"
    click(CHECK_SORTIE)
    assert send(CHECK_SORTIE, BM_GETCHECK) == 0
    log_has("已取消勾选“出击”；运行任务已禁用。")
    assert not enabled(LOGIN)
    click(SORTIE_MODE_ACTIVITY)
    passed("sortie panel: four modes, story difficulty and target controls, descriptions, check toggle and supported-mode run enablement")

    # 任务 panel: only the progress-20 chest and one-key claim, with no adjustable options.
    click(CLEAR)
    wait(lambda: read(LOG) == "", "log cleared for quest panel")
    click(CHECK_QUEST)
    assert read(PANEL_TITLE) == "任务设置 · 任务"
    assert send(CHECK_QUEST, BM_GETCHECK) == 1
    log_has("已勾选“任务”。")
    assert enabled(LOGIN)
    desc = read(PANEL_DESC)
    for needle in ["进度 20 的绿色宝箱（20 体力）", "一键领取", "只领取进度 20 体力宝箱与“一键领取”"]:
        assert needle in desc, needle
    detail = read(DETAIL_BODY)
    for needle in ["只领取进度 20 宝箱（20 体力）与“一键领取”", "不会重复点击", "随后运行出击即可使用领取到的体力"]:
        assert needle in detail, needle
    check_visible_layout("daily-quest")
    screenshot("ui-daily-quest.png")
    passed("quest panel: description, no options, layout, check toggle and run enablement")

    # 任务 run: enters from the lobby, claims the progress-20 chest first, then clicks one-key once.
    quest_files = ["quest_active", "quest_state", "quest_popup", "quest_taps", "quest_returned"]
    click(CLEAR)
    wait(lambda: read(LOG) == "", "log cleared for quest run")
    for name in ["unknown_tap"] + quest_files:
        (clear / name).unlink(missing_ok=True)
    (clear / "title_tapped").touch()
    (clear / "quest_active").touch()
    click(LOGIN)
    log_has("运行任务“任务”：127.0.0.1:16384（先领取进度 20 体力宝箱，再点击一次“一键领取”；最长等待 150 秒）")
    log_has("任务流程完成：已领取进度 20 体力宝箱（20 体力）；一键领取已点击并识别到奖励弹层。", 30)
    for note in ["· 已从大厅进入每日任务页面。",
                 "· 已领取进度 20 体力宝箱（20 体力），并关闭奖励弹层。",
                 "· 已点击一次“一键领取”，识别到奖励弹层并关闭。",
                 "· 已返回游戏大厅。"]:
        log_has(note, 5)
    wait(lambda: enabled(LOGIN) and enabled(REFRESH), "quest idle", 10)
    assert (clear / "quest_taps").read_text().splitlines() == [
        "976 590", "353 495", "540 1824", "540 1816", "540 1824", "62 1818"]
    assert not (clear / "unknown_tap").exists()
    assert not (clear / "quest_active").exists() and not (clear / "quest_state").exists()
    assert (clear / "quest_returned").exists()
    (clear / "quest_returned").unlink()
    screenshot("ui-quest-default.png")
    passed("quest run: claims progress-20 chest first, clicks one-key once, closes reward popups and returns to the lobby")

    # 香肠伯 task panel: free roll only, toggling and run enablement.
    click(NONE)
    log_has("已清空任务勾选。")
    click(CLEAR)
    wait(lambda: read(LOG) == "", "log cleared for sausage panel")
    click(CHECK_SAUSAGE)
    assert send(CHECK_SAUSAGE, BM_GETCHECK) == 1
    log_has("已勾选“香肠伯”。")
    assert enabled(LOGIN)
    assert read(PANEL_TITLE) == "任务设置 · 香肠伯"
    click(CHECK_SAUSAGE)
    assert send(CHECK_SAUSAGE, BM_GETCHECK) == 0
    log_has("已取消勾选“香肠伯”；运行任务已禁用。")
    assert not enabled(LOGIN)
    assert visible(DETAIL_BODY) and enabled(DETAIL_BODY)
    desc = ctrl_text(PANEL_DESC)
    for needle in ["游戏大厅右侧", "掷骰拼一波", "直接领香肠", "未找到入口"]:
        assert needle in desc, needle
    detail = read(DETAIL_BODY)
    for needle in ["掷骰拼一波", "免费", "直接领香肠", "领奖收据", "返回大厅"]:
        assert needle in detail, needle
    for i in MARKET_OPTIONS + SORTIE_PANEL:
        assert not visible(i), (i, "market/sortie options hidden on sausage panel")
    check_visible_layout("daily-sausage")
    screenshot("ui-daily-sausage.png")
    click(CHECK_SAUSAGE)
    assert send(CHECK_SAUSAGE, BM_GETCHECK) == 1
    log_has("已勾选“香肠伯”。")
    assert enabled(LOGIN)
    passed("sausage panel: free-roll description, check toggle and run enablement")

    # 香肠伯 run: opens the lobby entry, rolls once, verifies receipt and result,
    # returns through a home sub page and one Android BACK to the lobby.
    sausage_files = ["sausage_active", "sausage_stage", "sausage_taps", "sausage_backs"]
    click(NONE)
    log_has("已清空任务勾选。")
    for name in ["unknown_tap"] + sausage_files:
        (clear / name).unlink(missing_ok=True)
    (clear / "sausage_active").touch()
    (clear / "sausage_stage").write_text("lobby")
    click(CHECK_SAUSAGE)
    assert send(CHECK_SAUSAGE, BM_GETCHECK) == 1
    click(CLEAR)
    wait(lambda: read(LOG) == "", "log cleared for sausage run")
    click(LOGIN)
    log_has("运行任务“香肠伯”：127.0.0.1:16384（免费掷骰拼一波领取一次体力，最长等待 120 秒）")
    log_has("香肠伯流程完成：已领取 - 已通过每日免费掷骰领取一次体力并返回游戏大厅。（1080×1920）。", 30)
    for note in ["· 已点击游戏大厅右侧“香肠伯”入口。",
                 "· 已点击“掷骰拼一波”一次（每日免费，体力 +20~180），未使用“直接领香肠”。",
                 "· 已核对“获得奖励”收据（两条绿色虚线条）并点击空白处关闭。",
                 "· 已核对体力结算结果页（含“获得体力”紫色条）并点击左下返回。",
                 "· 已确认香肠伯页面显示“目前非活动时间或已完成香肠领取”。",
                 "· 已点击香肠伯关闭页左下返回图标。",
                 "· 关闭页返回后进入带主页按钮的中间页（离线版实测为 STORY 关卡详情页），已点击右下主页按钮。",
                 "· 主页按钮后停留在主界面页签而非大厅，已按一次 Android 返回键。",
                 "· 已返回游戏大厅。"]:
        log_has(note, 5)
    wait(lambda: enabled(LOGIN) and enabled(REFRESH), "sausage run idle", 10)
    assert (clear / "sausage_taps").read_text().splitlines() == [
        "839 706", "723 1701", "540 1824", "58 1834", "58 1834", "1017 1830"]
    assert (clear / "sausage_backs").read_text().splitlines() == ["4"]
    assert (clear / "sausage_stage").read_text().strip() == "lobby"
    assert not (clear / "unknown_tap").exists()
    screenshot("ui-sausage-done.png")
    for name in sausage_files:
        (clear / name).unlink(missing_ok=True)
    passed("sausage run: free roll once, verify receipt and result, return to lobby via home and back")

    # 多任务队列：按 登录 → 公会 → 培欲 → 任务 → 打工 → 香肠伯 → 召唤 → 市集 → 出击 的顺序执行勾选任务。
    click(NONE)
    log_has("已清空任务勾选。")
    for name in ["unknown_tap", "market_active", "market_mode", "market_page", "market_mask0", "market_mask1",
                 "market_kind", "market_pending", "market_swipes", "market_taps", "market_swipes_log",
                 "quest_active", "quest_state", "quest_popup", "quest_taps", "quest_returned",
                 "guild_active", "guild_stage", "guild_taps"]:
        (clear / name).unlink(missing_ok=True)
    (clear / "title_tapped").touch()
    (clear / "quest_active").touch()
    (clear / "guild_active").touch()
    (clear / "guild_stage").write_text("lobby")
    click(CHECK_MARKET)
    assert send(CHECK_MARKET, BM_GETCHECK) == 1
    for i in MARKET_OPTIONS:
        if send(i, BM_GETCHECK) == 1:
            click(i)
            assert send(i, BM_GETCHECK) == 0, i
    click(CHECK_QUEST)
    assert send(CHECK_QUEST, BM_GETCHECK) == 1
    click(CHECK_GUILD)
    assert send(CHECK_GUILD, BM_GETCHECK) == 1
    assert read(PANEL_TITLE) == "任务设置 · 公会"
    click(CHECK_LOGIN)
    click(REMOVE_TASK[0])
    send(CHECK_LOGIN, 0xF1, 1)  # stale BM_SETCHECK for a removed task
    assert not send(CHECK_LOGIN, BM_GETCHECK) and "公会 → 任务 → 市集" in read(RUN_STATUS)
    click(CLEAR)
    wait(lambda: read(LOG) == "", "log cleared for queue order run")
    click(LOGIN)
    log_has("任务队列开始：共 3 项，依次执行 公会 → 任务 → 市集；任一任务失败将停止后续任务。")
    log_has("公会流程完成：签到确认 1 次，一键领取 1 次。", 40)
    log_has("任务流程完成：已领取进度 20 体力宝箱（20 体力）；一键领取已点击并识别到奖励弹层。", 30)
    log_has("市集流程完成：领取免费商品 1 件，购买付费铃铛 0 件，跳过 0 项。", 40)
    queue_log = read(LOG)
    assert queue_log.index("公会流程完成") < queue_log.index("任务流程完成") < queue_log.index("市集流程完成")
    wait(lambda: enabled(LOGIN) and enabled(REFRESH), "queue order idle", 15)
    assert (clear / "guild_taps").read_text().splitlines() == ["171 1617", "539 1233", "777 449", "539 1817", "543 1352", "1020 1817"]
    assert not (clear / "guild_active").exists()
    assert (clear / "quest_taps").read_text().splitlines() == ["976 590", "353 495", "540 1824", "540 1816", "540 1824", "62 1818"]
    assert (clear / "market_taps").read_text().splitlines() == ["126 782", "689 1214", "540 1824", "56 1818"], (clear / "market_taps").read_text()
    assert (clear / "market_swipes_log").read_text().splitlines() == ["540 1500 540 960 400"] * 3
    assert not (clear / "unknown_tap").exists()
    assert "任务队列已停止" not in queue_log and "取消队列" not in queue_log
    screenshot("ui-queue-order.png")
    add_task("登录")
    assert visible_task_order()[-1] == 0
    drag_task_to_top(0)
    assert visible_task_order() == [0, 1, 2, 6, 4, 8, 5, 7, 3]
    passed("multi-task queue excludes removed login and runs checked guild, quest, market in order")

    # 队列失败即停：登录失败后不再执行后续市集。
    click(NONE)
    log_has("已清空任务勾选。")
    for name in ["unknown_tap", "market_active", "market_mode", "market_page", "market_mask0", "market_mask1",
                 "market_kind", "market_pending", "market_swipes", "market_taps", "market_swipes_log",
                 "quest_active", "quest_state", "quest_popup", "quest_taps", "quest_returned",
                 "tapped", "popup", "popup_prechecked", "popup_ticked", "popup_closed"]:
        (clear / name).unlink(missing_ok=True)
    (clear / "title_tapped").touch()
    (clear / "loginform").touch()
    click(CHECK_MARKET)
    assert send(CHECK_MARKET, BM_GETCHECK) == 1
    click(CHECK_LOGIN)
    assert send(CHECK_LOGIN, BM_GETCHECK) == 1
    assert read(PANEL_TITLE) == "任务设置 · 登录"
    click(CLEAR)
    wait(lambda: read(LOG) == "", "log cleared for queue failure run")
    choose_option(DONE_LABEL, 1)
    click(LOGIN)
    log_has("任务队列开始：共 2 项，依次执行 登录 → 市集；任一任务失败将停止后续任务。")
    log_has("失败：检测到「平台会员登录」表单：登录流程已报错并暂停，不会自动登录或通过验证。请先在模拟器中手动登录后重试。", 15)
    log_has("任务队列已停止，未执行：市集。", 5)
    wait(lambda: enabled(LOGIN) and enabled(REFRESH), "queue failure idle", 10)
    failure_log = read(LOG)
    assert not (clear / "stop_requests").exists() and send(DONE_LABEL, 0x147) == 0
    assert "运行任务“市集”" not in failure_log and "市集流程完成" not in failure_log
    for name in ["market_active", "market_taps", "market_swipes_log", "unknown_tap"]:
        assert not (clear / name).exists(), name
    (clear / "loginform").unlink()
    passed("multi-task queue stops immediately after a failure and skips remaining checked tasks")

    check_task_views()
    check_queue_guard(adb)
    click(REFRESH)
    wait(lambda: enabled(REFRESH) and send(DEVICES, LB_GETCOUNT) == 4, "fresh target")
    select_device(1)

    # Restore the initial login focus before the remaining shared panel checks.
    for i in MARKET_OPTIONS:
        if send(i, BM_GETCHECK) == 1:
            click(i)
            assert send(i, BM_GETCHECK) == 0, i
    click(NONE)
    log_has("已清空任务勾选。")
    assert send(CHECK_LOGIN, BM_GETCHECK) == 0 and send(CHECK_MARKET, BM_GETCHECK) == 0
    assert send(CHECK_SORTIE, BM_GETCHECK) == 0
    assert send(CHECK_QUEST, BM_GETCHECK) == 0
    assert send(CHECK_WORK, BM_GETCHECK) == 0
    assert send(CHECK_SAUSAGE, BM_GETCHECK) == 0
    click(CHECK_LOGIN)
    log_has("已勾选“登录”。")
    assert send(CHECK_LOGIN, BM_GETCHECK) == 1
    assert read(PANEL_TITLE) == "任务设置 · 登录"
    assert enabled(LOGIN)
    passed("market test state resets to the login task")

    # Connect port on Settings tab, invalid port, empty list.
    click(TAB_SETTINGS)
    edit(PORT, "16384")
    click(CONNECT)
    log_has("端口已连接，发现 4 台本机设备。")
    assert send(DEVICES, LB_GETCOUNT) == 4 and send(DEVICES, LB_GETCURSEL) == -1
    assert read(PORT) == "16384" and not enabled(DIAGNOSE)
    assert "端口已连接，发现 4 台本机设备" in read(CONNECTION_STATUS)
    screenshot("settings-connected.png")
    wait(lambda: enabled(REFRESH) and enabled(CONNECT), "connect idle")
    select_device(1)
    assert enabled(DIAGNOSE) and "已选择" in read(CONNECTION_STATUS)
    click(TAB_DAILY)
    assert send(DEVICES, LB_GETCURSEL) == 1 and not visible(DEVICES) and visible(ST_HINT)
    click(TAB_SETTINGS)
    edit(PORT, "65536")
    click(CONNECT)
    log_has("失败：请输入 1 到 65535 的本机端口号。")
    assert send(DEVICES, LB_GETCOUNT) == 0 and send(DEVICES, LB_GETCURSEL) == -1
    assert visible(DEV_EMPTY) and not enabled(DIAGNOSE) and not enabled(LOGIN)
    wait(lambda: enabled(REFRESH), "bad port idle")
    assert visible(CONNECTION_STATUS) and "1 到 65535" in read(CONNECTION_STATUS)
    screenshot("settings-invalid-port.png")
    click(TAB_DAILY)
    assert visible(LOG) and not visible(DEVICES) and visible(ST_HINT)
    click(TAB_SETTINGS)
    passed("settings connect succeeds on 16384 and invalid port is rejected with cleared selection")

    (clear / "empty").touch()
    edit(PORT, "")
    click(REFRESH)
    log_has("未发现本机设备。请启动 MuMu 实例，或在“设置”中填写端口后点击“连接端口”。")
    assert send(DEVICES, LB_GETCOUNT) == 0 and send(DEVICES, LB_GETCURSEL) == -1
    assert visible(DEV_EMPTY) and not enabled(DIAGNOSE) and not enabled(LOGIN)
    (clear / "empty").unlink()
    wait(lambda: enabled(REFRESH), "empty refresh idle")
    passed("empty device list is distinct from errors and shows placeholder")

    # Editing the ADB path invalidates devices; Browse dialog restores the mock path.
    edit(PATH, "")
    log_has("ADB 路径已更改，请确认后刷新设备列表。")
    assert send(DEVICES, LB_GETCOUNT) == 0 and not enabled(DIAGNOSE) and visible(DEV_EMPTY)
    choose(BROWSE, adb)
    wait(lambda: Path(read(PATH)) == adb, "browse selected mock adb")
    log_has("ADB 路径已更改，请确认后刷新设备列表。")
    edit(PATH, f'"{adb}"')
    log_has("ADB 路径已更改，请确认后刷新设备列表。")
    click(TAB_DAILY)
    click(CLEAR)
    click(TAB_SETTINGS)
    click(REFRESH)
    wait(lambda: enabled(REFRESH) and send(DEVICES, LB_GETCOUNT) == 4, "quoted path refresh idle")
    assert "已刷新，发现 4 台本机设备。" in read(LOG)
    passed("path edit invalidates devices; file dialog selects mock adb; quoted path works")

    # Resize to minimum and wide; controls stay inside client and never overlap.
    click(TAB_DAILY)
    try:
        scale = dpi_scale()
        assert U.SetWindowPos(window, 0, 0, 0, round(1080 * scale), round(700 * scale), 0x16)
        wait(lambda: client_size()[0] < round(1070 * scale), "min resize", 3)
        time.sleep(0.2)
        rects, cw, ch = check_visible_layout("daily-min")
        assert rects[LOGIN][1] < ch and rects[LOGIN][2] <= cw + 1 and rects[LOG][3] > ch - round(110 * scale)
        assert rects[LOGIN][1] > rects[LOG][3], "run task button stays below the log card at minimum size"
        screenshot("ui-min.png")
        task_pointer(2)
        assert "只结算" in read(DETAIL_BODY)
        rects, _, _ = check_visible_layout("daily-pet-min")
        last = send(DETAIL_BODY, 0xD6, send(DETAIL_BODY, 0x0E) - 1)  # EM_POSFROMCHAR
        x, y = last & 0xFFFF, (last >> 16) & 0xFFFF
        left, top, right, bottom = rects[DETAIL_BODY]
        assert x < right - left and y + round(14 * scale) <= bottom - top, "clipped cultivation instructions"
        screenshot("ui-pet-min.png")
        task_pointer(0)
        click(TAB_SETTINGS)
        check_visible_layout("settings-min")
        click(NAV_WALLPAPER)
        check_visible_layout("wallpaper-min")
        click(NAV_UPDATES)
        check_visible_layout("updates-min")
        screenshot("ui-updates-min.png")
        click(NAV_HELP)
        check_visible_layout("help-min")
        assert_help_end_visible()
        screenshot("ui-settings-end.png")
        click(TAB_BATTLE)
        check_visible_layout("battle-activity-min")
        click(SORTIE_MODE_STORY)
        check_visible_layout("battle-story-min")
        click(SORTIE_MODE_ACTIVITY)
        click(TAB_TOOLS)
        check_visible_layout("tools-min")
        click(TAB_DAILY)
        assert U.SetWindowPos(window, 0, 0, 0, round(1400 * scale), round(900 * scale), 0x16)
        wait(lambda: client_size()[0] > round(1360 * scale), "wide resize", 3)
        time.sleep(0.2)
        check_visible_layout("daily-wide")
        screenshot("ui-wide.png")
        task_pointer(2)
        check_visible_layout("daily-pet-wide")
        task_pointer(0)
        click(TAB_SETTINGS)
        click(NAV_CONNECTION)
        check_visible_layout("settings-wide")
        click(NAV_WALLPAPER)
        check_visible_layout("wallpaper-wide")
        click(NAV_UPDATES)
        check_visible_layout("updates-wide")
        screenshot("ui-updates-wide.png")
        click(NAV_HELP)
        check_visible_layout("help-wide")
        assert_help_end_visible()
        screenshot("ui-settings-wide.png")
        click(TAB_BATTLE)
        check_visible_layout("battle-wide")
        click(TAB_TOOLS)
        check_visible_layout("tools-wide")
        click(TAB_DAILY)
    finally:
        pass
    passed("minimum and wide resize keep three columns, bounds and non-overlap")

    # Error path and no stale status after failed refresh.
    (clear / "empty").touch()
    click(REFRESH)
    log_has("未发现本机设备。请启动 MuMu 实例，或在“设置”中填写端口后点击“连接端口”。")
    wait(lambda: enabled(REFRESH), "empty refresh idle before recovery")
    (clear / "empty").unlink()
    click(REFRESH)
    log_has("已刷新，发现 4 台本机设备。")
    passed("refresh recovery after empty result")

def main():
    global proc, window, path_file, EXE
    SUITE.unlink(missing_ok=True)
    require_x64(EXE)
    exe_hash = hashlib.sha256(EXE.read_bytes()).hexdigest()
    source_exe = EXE
    with tempfile.TemporaryDirectory(prefix="Mock SDK ", dir=ART, ignore_cleanup_errors=True) as tmp:
        sdk = Path(tmp)
        adb = sdk / "platform-tools" / "adb.exe"
        adb.parent.mkdir()
        csc = Path(os.environ["WINDIR"]) / "Microsoft.NET/Framework64/v4.0.30319/csc.exe"
        subprocess.run([str(csc), "/nologo", "/codepage:65001", "/target:exe", "/platform:x64", f"/out:{adb}",
                        str(Path(__file__).with_name("mock_adb.cs"))], check=True)
        require_x64(adb)
        cover = base_cover(ROOT / "assets" / "login")
        cover.save(adb.with_name("screen.png"))
        base_lobby(ROOT / "assets" / "login").save(adb.with_name("lobby.png"))
        base_popup(ROOT / "assets" / "login", True).save(adb.with_name("popup_on.png"))
        base_popup(ROOT / "assets" / "login", False).save(adb.with_name("popup_off.png"))
        Image.new("RGB", (1080, 1920), (8, 10, 14)).save(adb.with_name("waiting.png"))
        write_market_frames(adb)
        write_quest_frames(adb)
        write_work_frames(adb)
        write_guild_frames(adb)
        write_sausage_frames(adb)
        passed("Windows x64 app and compiled ADB fixture")
        appdata = sdk / "appdata"
        appdata.mkdir()
        portable = ((EXE.parent / "resource" / "resources.json").is_file()
                    and (EXE.parent / "config").is_dir() and (EXE.parent / "data").is_dir())
        if portable:
            # Run from an isolated copy so portable config files never leak between runs
            # and the extracted delivery being checked stays untouched.
            isolated = sdk / "portable"
            (isolated / "config").mkdir(parents=True)
            (isolated / "data").mkdir()
            shutil.copytree(EXE.parent / "resource", isolated / "resource")
            shutil.copy2(EXE, isolated / EXE.name)
            EXE = isolated / EXE.name
        config_dir = (EXE.parent / "config") if portable else (appdata / "MaaXXL")
        config_dir.mkdir(parents=True, exist_ok=True)
        pref = config_dir / "auto-detect.txt"
        pref.write_text("off", encoding="utf-8")
        fixture_env = {**os.environ, "ANDROID_SDK_ROOT": str(sdk), "ANDROID_HOME": str(sdk),
                       "LOCALAPPDATA": str(appdata), "MAAXXL_NO_AUTO_UPDATE": "1",
                       "PATH": str(adb.parent) + os.pathsep + str(Path(os.environ["WINDIR"]) / "System32")}
        # Match Explorer launch. Only the fixture generator uses the source tree.
        proc = subprocess.Popen([str(EXE)], cwd=EXE.parent, env=fixture_env)
        window = None
        try:
            window = wait(find, "main window")
            def restart(between=None):
                global window, proc
                wait(startup_settled, "idle before restart")
                U.PostMessageW(window, 0x10, 0, 0)
                assert proc.wait(timeout=8) == 0
                window = None
                if between:
                    between()
                proc = subprocess.Popen([str(EXE)], cwd=EXE.parent, env=fixture_env)
                window = wait(find, "restart window")
                wait(lambda: startup_settled(adb), "isolated restart")

            check_completion_options()
            check_auto_detect(adb, pref, restart)
            check_task_text()
            check_daily_rows()
            check_daily_membership()
            check_daily_empty(restart)
            check_daily_scroll()
            check_task_drag_add(restart)
            check_settings_navigation()
            check_wallpaper_recovery(sdk, config_dir, restart)
            check_ui_opacity(sdk, config_dir, restart)
            task_pointer(2)
            click(CHECK_PET)
            restart()
            task_pointer(2)
            assert not send(CHECK_PET, BM_GETCHECK) and "只结算" in read(DETAIL_BODY)
            task_pointer(0)
            passed("cultivation: restart never auto-selects settlement")
            check_startup_options(appdata, config_dir)
            test(adb, appdata, config_dir)
        except Exception:
            try:
                print("STATE LOG:\n" + read(LOG), flush=True)
            except Exception:
                pass
            raise
        finally:
            if window:
                U.PostMessageW(window, 0x10, 0, 0)
            try:
                proc.wait(timeout=8)
            except subprocess.TimeoutExpired:
                proc.terminate()
                proc.wait(timeout=3)
                raise
        assert proc.returncode == 0, proc.returncode
        passed("clean process exit")
        assert hashlib.sha256(EXE.read_bytes()).hexdigest() == exe_hash, "app changed during tests"
    assert hashlib.sha256(source_exe.read_bytes()).hexdigest() == exe_hash, "delivery exe changed during tests"
    SUITE.write_text(json.dumps(dict(tests=len(checks), skipped=0, failures=0, errors=0,
                                     exe_sha256=exe_hash)), encoding="utf-8")
    print(f"ALL {len(checks)} CHECKS PASSED", flush=True)

if __name__ == "__main__":
    main()
