"""Windows-only packaged-app test for the MaaXXL three-column UI."""
import ctypes as C
from ctypes import wintypes as W
from pathlib import Path
import hashlib
import json
import os
import re
import struct
import subprocess
import sys
import tempfile
import time

from PIL import Image, ImageGrab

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
U.GetDpiForWindow.argtypes = [W.HWND]
U.GetDpiForWindow.restype = W.UINT
callback = C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)

(PATH, PORT, CONNECT, REFRESH, DIAGNOSE, CLEAR, DEVICES, LOG, BROWSE, HEADER,
 HINT, PATH_LABEL, PORT_LABEL, REPORT_TITLE, LOGIN, TAB_DAILY, TAB_SETTINGS,
 CHECK_LOGIN, CHECK_GUILD, CHECK_PET, CHECK_SORTIE, CHECK_WORK, CHECK_SUMMON,
 CHECK_QUEST, CHECK_MARKET, ALL, NONE, DONE_LABEL, TASKS_TITLE, TASK_NOTE,
 PANEL_TITLE, PANEL_DESC, DEV_LABEL, SETTINGS_TITLE, SETTINGS_BODY,
 SETTINGS_HELP_TITLE, SETTINGS_HELP, DETAIL_BODY, DEV_EMPTY, ACCOUNT, PASSWORD, SAVE,
 ACCOUNT_LABEL, PASSWORD_LABEL, SORTIE_MODE_STORY, SORTIE_MODE_ACTIVITY,
 SORTIE_MODE_CHALLENGE, SORTIE_ACTION) = (
 100, 101, 102, 103, 104, 106, 108, 109, 111, 112, 113, 114, 115, 127, 128,
 129, 131, 132, 133, 134, 135, 136, 137, 138, 139, 140, 141, 142, 143, 144,
 145, 146, 147, 148, 149, 150, 151, 152, 153, 154, 155, 156, 157, 158,
 160, 161, 162, 163)
TASKS = [CHECK_LOGIN, CHECK_GUILD, CHECK_PET, CHECK_SORTIE, CHECK_WORK,
         CHECK_SUMMON, CHECK_QUEST, CHECK_MARKET]
TASK_NAMES = ["登录", "公会", "培欲", "出击", "打工", "召唤", "任务", "市集"]
OWNER_BUTTONS = [TAB_DAILY, TAB_SETTINGS, CONNECT, REFRESH, DIAGNOSE, CLEAR,
                 BROWSE, LOGIN, ALL, NONE, SAVE, SORTIE_MODE_STORY,
                 SORTIE_MODE_ACTIVITY, SORTIE_MODE_CHALLENGE, SORTIE_ACTION] + TASKS
REMOVED = [105, 107, 110, 113, 116, 117, 118, 119, 120, 121, 122, 123, 124, 125, 126, 144, 149]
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
    ids = [i for i in range(100, 170) if U.GetDlgItem(window, i) and visible(i)]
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
    assert U.RedrawWindow(window, None, None, 0x185)  # invalidate, erase, children, now
    C.windll.dwmapi.DwmFlush()
    image = ImageGrab.grab(window=window)
    image.save(ART / name)
    colors = image.convert("RGB").getcolors(4_000_000) or []
    assert len(colors) > 20, (name, len(colors))
    return image

def select_device(index):
    assert send(DEVICES, LB_SETCURSEL, index) == index
    U.SendMessageW(window, 0x111, DEVICES | (1 << 16), handle(DEVICES))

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
    wait(lambda: not U.IsWindow(dialog), "file selected", 5)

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

def test(adb, appdata):
    # Initial state: startup fill of the isolated ADB path, default daily tab.
    log_has("已载入 ADB：")
    assert Path(read(PATH)) == adb, read(PATH)
    wait(lambda: enabled(REFRESH), "startup idle")
    assert visible(LOGIN) and not enabled(LOGIN)
    assert visible(ACCOUNT) and visible(PASSWORD) and visible(SAVE)
    assert visible(ACCOUNT_LABEL) and visible(PASSWORD_LABEL)
    assert read(ACCOUNT) == "" and read(PASSWORD) == ""
    assert "已载入保存的登录账号。" not in read(LOG), "isolated LOCALAPPDATA must start without saved credentials"
    assert ctrl_text(ACCOUNT_LABEL) == "账号" and ctrl_text(PASSWORD_LABEL) == "密码"
    assert ctrl_text(SAVE) == "保存" and enabled(SAVE)
    assert ctrl_text(HEADER) == "MaaXXL"
    assert ctrl_text(TAB_DAILY) == "日常" and ctrl_text(TAB_SETTINGS) == "设置"
    assert ctrl_text(LOGIN) == "运行任务"
    assert ctrl_text(TASKS_TITLE) == "任务列表" and ctrl_text(REPORT_TITLE) == "运行日志"
    assert ctrl_text(PANEL_TITLE) == "任务设置 · 登录"
    assert "TAP TO START" in ctrl_text(PANEL_DESC)
    assert "今日不再显示" in ctrl_text(PANEL_DESC)
    assert "平台会员登录表单" in ctrl_text(PANEL_DESC)
    assert "停在此画面：游戏大厅" == ctrl_text(DONE_LABEL)
    text = read(LOG)
    assert re.search(r"\[\d{2}:\d{2}:\d{2}\] MaaXXL 已启动。", text), text
    for i in REMOVED:
        assert not U.GetDlgItem(window, i), f"removed control {i} still exists"
    for i in all_child_ids():
        label = ctrl_text(i)
        assert "识别" not in label and "雷霆" not in label and "●" not in label, (i, label)
    passed("startup tab texts, login panel, log timestamp and removed recognition controls")

    # Native control contract: owner-drawn buttons keep BUTTON semantics; log stays a memo.
    for i in OWNER_BUTTONS:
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
    assert class_name(PATH) == "Edit" and class_name(PORT) == "Edit"
    assert class_name(ACCOUNT) == "Edit" and class_name(PASSWORD) == "Edit"
    assert style(PASSWORD) & 0x20, "password field must use ES_PASSWORD"
    assert not (style(ACCOUNT) & 0x20), "account field must stay visible"
    for i, expected in [(SETTINGS_TITLE, "连接设置"), (SETTINGS_HELP_TITLE, "使用说明")]:
        assert ctrl_text(i) == expected
    passed("native control classes, owner-draw styles, tab stops and log memo semantics")

    # Three-column geometry at startup (no devices).
    rects, cw, ch = check_visible_layout("daily-login")
    for a, b in [(CHECK_LOGIN, PANEL_TITLE)]:
        assert rects[a][2] <= rects[b][0], (rects[a], rects[b])
    assert rects[TASKS_TITLE][1] < rects[CHECK_LOGIN][1] and rects[TASKS_TITLE][2] <= rects[CHECK_LOGIN][2]
    assert max(rects[i][2] for i in [CHECK_LOGIN, ALL, NONE]) < min(rects[i][0] for i in [PANEL_TITLE, PANEL_DESC, PATH_LABEL, PORT_LABEL, DONE_LABEL])
    assert max(rects[i][2] for i in [PANEL_TITLE, PANEL_DESC, DEVICES, PATH_LABEL, PATH, BROWSE, PORT_LABEL, PORT, ACCOUNT_LABEL, ACCOUNT, PASSWORD_LABEL, PASSWORD, SAVE, CONNECT, REFRESH, DIAGNOSE, DONE_LABEL]) < rects[LOG][0]
    assert rects[SAVE][3] <= rects[CONNECT][1], "credentials row sits above connection buttons"
    assert rects[ACCOUNT_LABEL][1] >= rects[PORT][3] and rects[PASSWORD_LABEL][1] >= rects[PORT][3]
    scale = dpi_scale()
    assert rects[LOG][0] > rects[TAB_SETTINGS][0] and rects[LOG][3] > ch - round(110 * scale)
    ys = [rects[i][1] for i in TASKS]
    gaps = [b - a for a, b in zip(ys, ys[1:])]
    assert ys == sorted(ys) and len(set(ys)) == 8 and max(gaps) - min(gaps) <= 1, (ys, gaps, cw, ch)
    assert rects[HEADER][3] <= rects[TAB_DAILY][1], "tabs sit on their own row below the title"
    assert rects[LOGIN][1] >= rects[TAB_DAILY][3], "run task button sits in the bottom bar"
    assert rects[LOGIN][2] > rects[LOG][0] and rects[LOGIN][1] > rects[LOG][3], "run task button sits below the log card"
    assert rects[LOGIN][3] > ch - round(80 * scale) and rects[LOGIN][3] <= ch, "run task button lives in the footer bar"
    assert rects[TAB_DAILY][3] < rects[TASKS_TITLE][1] and rects[TAB_SETTINGS][3] < rects[TASKS_TITLE][1]
    assert visible(DEV_EMPTY) and ctrl_text(DEV_EMPTY) == "未发现设备，点击“刷新”重试" and not visible(DETAIL_BODY)
    shot = screenshot("ui-daily-empty.png")
    assert shot.width >= 900 and shot.height >= 600, shot.size
    passed(f"daily three-column geometry {cw}x{ch}: top bar, task rail, task settings, log")

    # Checkbox state, task focus, preview detail and ALL/NONE.
    assert send(CHECK_LOGIN, BM_GETCHECK) == 1
    for i in TASKS[1:]:
        assert send(i, BM_GETCHECK) == 0, i
    click(CHECK_GUILD)
    assert read(PANEL_TITLE) == "任务设置 · 公会"
    assert "进入公会界面" in read(PANEL_DESC)
    assert visible(DETAIL_BODY) and enabled(DETAIL_BODY)
    detail = read(DETAIL_BODY)
    assert "【待开发】“公会”尚未接入真实流程。" in detail and "1. 从大厅进入公会界面" in detail
    assert "不会向模拟器发送任何操作" in detail
    assert visible(LOGIN) and not enabled(LOGIN) and not visible(DEVICES) and not visible(PATH) and not visible(DEV_LABEL)
    for i in [ACCOUNT_LABEL, ACCOUNT, PASSWORD_LABEL, PASSWORD, SAVE]:
        assert not visible(i), (i, "credentials row hides for non-login tasks")
    assert send(CHECK_GUILD, BM_GETCHECK) == 0 and send(CHECK_LOGIN, BM_GETCHECK) == 1
    check_visible_layout("daily-guild")
    screenshot("ui-daily-guild.png")
    click(CHECK_LOGIN)
    assert read(PANEL_TITLE) == "任务设置 · 登录"
    assert send(CHECK_LOGIN, BM_GETCHECK) == 0, "clicking focused login toggles it off"
    log_has("已取消勾选“登录”；运行任务已禁用。")
    assert visible(LOGIN) and not enabled(LOGIN)
    click(CHECK_LOGIN)
    assert send(CHECK_LOGIN, BM_GETCHECK) == 1
    log_has("已勾选“登录”。")
    click(NONE)
    assert send(CHECK_LOGIN, BM_GETCHECK) == 0 and send(CHECK_SORTIE, BM_GETCHECK) == 0
    log_has("已清空任务勾选。")
    click(ALL)
    assert send(CHECK_LOGIN, BM_GETCHECK) == 1 and send(CHECK_SORTIE, BM_GETCHECK) == 1
    log_has("已全选可执行任务（“登录”“出击”）。")

    click(CHECK_SORTIE)
    assert read(PANEL_TITLE) == "任务设置 · 出击"
    assert send(CHECK_SORTIE, BM_GETCHECK) == 0
    log_has("已取消勾选“出击”。")
    for i in [SORTIE_MODE_STORY, SORTIE_MODE_ACTIVITY, SORTIE_MODE_CHALLENGE, SORTIE_ACTION]:
        assert visible(i), i
    assert ctrl_text(SORTIE_MODE_STORY) == "主线" and ctrl_text(SORTIE_MODE_ACTIVITY) == "活动"
    assert ctrl_text(SORTIE_MODE_CHALLENGE) == "挑战" and ctrl_text(SORTIE_ACTION) == "出发"
    detail = read(DETAIL_BODY)
    assert "当前模式：活动" in detail and "出包-4" in detail and "速通" in detail
    assert visible(LOGIN) and not enabled(LOGIN)
    assert not enabled(SORTIE_ACTION), "no device selected yet"
    check_visible_layout("daily-sortie")
    screenshot("ui-daily-sortie.png")
    click(SORTIE_MODE_STORY)
    detail = read(DETAIL_BODY)
    assert "当前模式：主线" in detail and "尚未接入" in detail
    log_has("出击模式已选择“主线”。")
    click(SORTIE_MODE_CHALLENGE)
    assert "当前模式：挑战" in read(DETAIL_BODY) and "尚未接入" in read(DETAIL_BODY)
    click(SORTIE_MODE_ACTIVITY)
    assert "当前模式：活动" in read(DETAIL_BODY)
    click(CHECK_GUILD)
    assert not visible(SORTIE_MODE_STORY) and not visible(SORTIE_ACTION) and visible(DETAIL_BODY)
    click(CHECK_LOGIN)
    assert send(CHECK_LOGIN, BM_GETCHECK) == 0
    click(CHECK_LOGIN)
    assert send(CHECK_LOGIN, BM_GETCHECK) == 1
    assert read(PANEL_TITLE) == "任务设置 · 登录"
    passed("task rows: focus preview, login/sortie toggles, sortie modes, ALL/NONE")

    # Settings tab shares connection controls and keeps the log; focus persists.
    click(CHECK_GUILD)
    before_log = read(LOG)
    click(TAB_SETTINGS)
    assert visible(SETTINGS_TITLE) and visible(SETTINGS_HELP) and ctrl_text(SETTINGS_TITLE) == "连接设置"
    assert "回到“日常”页，确认已勾选“登录”" in ctrl_text(SETTINGS_HELP)
    for i in TASKS + [ALL, NONE, TASKS_TITLE, PANEL_TITLE, PANEL_DESC, DETAIL_BODY, DEV_LABEL, DEVICES,
                      ACCOUNT_LABEL, ACCOUNT, PASSWORD_LABEL, PASSWORD, SAVE,
                      SORTIE_MODE_STORY, SORTIE_MODE_ACTIVITY, SORTIE_MODE_CHALLENGE, SORTIE_ACTION]:
        assert not visible(i), (i, "should be hidden on settings tab")
    assert visible(LOGIN) and not enabled(LOGIN), "run task stays visible but disabled on settings"
    for i in [PATH_LABEL, PATH, BROWSE, PORT_LABEL, PORT, CONNECT, REFRESH, DIAGNOSE]:
        assert visible(i), (i, "shared connection controls")
    assert visible(LOG) and read(LOG) == before_log
    rects, _, _ = check_visible_layout("settings")
    assert rects[SETTINGS_TITLE][0] < rects[LOG][0] and rects[PATH][2] < rects[LOG][0]
    assert rects[SETTINGS_HELP_TITLE][1] > rects[SETTINGS_TITLE][1]
    screenshot("ui-settings.png")
    click(TAB_DAILY)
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

    # Offline / unauthorized / old Android diagnostics, selected port update.
    select_device(0)
    assert read(PORT) == "" and enabled(DIAGNOSE) and not enabled(LOGIN)
    assert "已选择 emulator-5554" in read(LOG)
    click(DIAGNOSE)
    log_has("失败：设备离线或未就绪")
    select_device(1)
    assert read(PORT) == "16384" and enabled(LOGIN) and enabled(DIAGNOSE)
    click(DIAGNOSE)
    log_has("127.0.0.1:16384 · Android 15 · API 35 · 连接检查通过。")
    wait(lambda: enabled(LOGIN) and enabled(REFRESH), "diagnose idle")
    # Sortie mode selection with a ready device enables 出发; restore login-only selection.
    click(CHECK_SORTIE)
    assert read(PANEL_TITLE) == "任务设置 · 出击" and send(CHECK_SORTIE, BM_GETCHECK) == 1
    assert visible(SORTIE_ACTION) and enabled(SORTIE_ACTION)
    click(CHECK_SORTIE)
    click(CHECK_LOGIN)
    assert send(CHECK_LOGIN, BM_GETCHECK) == 0
    click(CHECK_LOGIN)
    assert send(CHECK_LOGIN, BM_GETCHECK) == 1 and read(PANEL_TITLE) == "任务设置 · 登录"
    select_device(2)
    assert read(PORT) == "15555" and not enabled(LOGIN)
    click(DIAGNOSE)
    log_has("设备未授权，请在模拟器里确认调试授权后刷新。")
    log_has("失败：设备未授权，请在模拟器内确认 ADB 调试授权。")
    wait(lambda: enabled(REFRESH) and enabled(DIAGNOSE), "unauthorized diagnose idle")
    assert not enabled(LOGIN), "unauthorized device keeps login disabled"
    select_device(3)
    assert read(PORT) == "15556" and enabled(LOGIN)
    click(LOGIN)
    log_has("失败：系统版本过低，请换用 Android 10（API 29）或更高版本。")
    wait(lambda: enabled(DIAGNOSE), "android 9 diagnose idle")
    wait(lambda: enabled(LOGIN), "login re-enabled after version error")
    passed("device selection updates port; offline, unauthorized and Android 9 rejected")

    # Real login flow against mock: background wait, title tap, then lobby.
    shot = screenshot("ui-daily-ready.png")
    assert shot.width >= 900
    select_device(1)
    clear = adb.parent
    for name in ["update", "tapped", "title_tapped", "loginform", "unknown_tap",
                 "popup", "popup_prechecked", "popup_ticked", "popup_closed"]:
        (clear / name).unlink(missing_ok=True)
    (clear / "slow").touch()
    click(LOGIN)
    wait(lambda: not enabled(REFRESH), "login running", 4)
    assert "自动账号密码登录未配置" in read(LOG)
    assert not enabled(ALL) and not enabled(NONE) and not enabled(CONNECT) and not enabled(LOGIN)
    assert enabled(CHECK_GUILD) and enabled(CLEAR), "tasks and clear remain responsive while waiting"
    log_has("登录流程完成：已进入 XXL 游戏大厅（1080×1920）。", 15)
    log_has("更新确认点击 0 次，点击 TAP TO START 1 次，主页推荐弹窗点击 0 次，账号密码自动登录 0 次。")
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
    log_has("更新确认点击 1 次，点击 TAP TO START 1 次，主页推荐弹窗点击 0 次，账号密码自动登录 0 次。", 15)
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
    log_has("主页推荐弹窗点击 2 次，账号密码自动登录 0 次。", 15)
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
    log_has("主页推荐弹窗点击 1 次，账号密码自动登录 0 次。", 15)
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

    # Credentials UI: validation messages, masked password and DPAPI save under isolated LOCALAPPDATA.
    click(CLEAR)
    wait(lambda: read(LOG) == "", "log cleared for credentials flow")
    saved_file = appdata / "MaaXXL" / "credentials.dat"
    click(SAVE)
    log_has("失败：账号不能为空，且仅支持不含空格的半角字母、数字和符号。")
    edit(ACCOUNT, "player@example.com")
    edit(PASSWORD, "short")
    click(SAVE)
    log_has("失败：密码需为 8~20 位英数混合，可含符号，不含空格。")
    assert not saved_file.exists(), "invalid credentials must not be written"
    edit(PASSWORD, "Abcd1234!")
    click(SAVE)
    log_has("账号密码已保存（Windows DPAPI 保护，仅当前用户可解密）。")
    wait(lambda: saved_file.exists(), "credentials file saved")
    raw = saved_file.read_bytes()
    assert len(raw) > 0 and b"player@example.com" not in raw and b"Abcd1234!" not in raw, "saved credentials must be encrypted"
    assert read(ACCOUNT) == "player@example.com"
    edit(PASSWORD, "short")
    assert enabled(LOGIN)
    click(LOGIN)
    log_has("失败：密码需为 8~20 位英数混合，可含符号，不含空格。")
    assert enabled(LOGIN), "invalid credentials are rejected before starting a task"
    assert not (clear / "unknown_tap").exists(), "invalid credentials must not touch the device"
    edit(ACCOUNT, "")
    edit(PASSWORD, "")
    passed("credentials row validates, masks password and saves DPAPI-encrypted file; invalid login stops early")

    # Connect port on Settings tab, invalid port, empty list.
    click(TAB_SETTINGS)
    edit(PORT, "16384")
    click(CONNECT)
    log_has("端口已连接，发现 4 台本机设备。")
    assert send(DEVICES, LB_GETCOUNT) == 4 and send(DEVICES, LB_GETCURSEL) == -1
    assert read(PORT) == "16384" and not enabled(DIAGNOSE)
    wait(lambda: enabled(REFRESH) and enabled(CONNECT), "connect idle")
    click(TAB_DAILY)
    select_device(1)
    edit(PORT, "65536")
    click(CONNECT)
    log_has("失败：请输入 1 到 65535 的本机端口号。")
    assert send(DEVICES, LB_GETCOUNT) == 0 and send(DEVICES, LB_GETCURSEL) == -1
    assert visible(DEV_EMPTY) and not enabled(DIAGNOSE) and not enabled(LOGIN)
    wait(lambda: enabled(REFRESH), "bad port idle")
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
    click(REFRESH)
    log_has("已刷新，发现 4 台本机设备。")
    assert send(DEVICES, LB_GETCOUNT) == 4
    wait(lambda: enabled(REFRESH), "quoted path refresh idle")
    passed("path edit invalidates devices; file dialog selects mock adb; quoted path works")

    # Resize to minimum and wide; controls stay inside client and never overlap.
    try:
        scale = dpi_scale()
        assert U.SetWindowPos(window, 0, 0, 0, round(1080 * scale), round(700 * scale), 0x16)
        wait(lambda: client_size()[0] < round(1070 * scale), "min resize", 3)
        time.sleep(0.2)
        rects, cw, ch = check_visible_layout("daily-min")
        assert rects[LOGIN][1] < ch and rects[LOGIN][2] <= cw + 1 and rects[LOG][3] > ch - round(110 * scale)
        assert rects[LOGIN][1] > rects[LOG][3], "run task button stays below the log card at minimum size"
        screenshot("ui-min.png")
        assert U.SetWindowPos(window, 0, 0, 0, round(1400 * scale), round(900 * scale), 0x16)
        wait(lambda: client_size()[0] > round(1360 * scale), "wide resize", 3)
        time.sleep(0.2)
        check_visible_layout("daily-wide")
        screenshot("ui-wide.png")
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
    global proc, window, path_file
    SUITE.unlink(missing_ok=True)
    require_x64(EXE)
    exe_hash = hashlib.sha256(EXE.read_bytes()).hexdigest()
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
        passed("Windows x64 app and compiled ADB fixture")
        appdata = sdk / "appdata"
        appdata.mkdir()
        fixture_env = {**os.environ, "ANDROID_SDK_ROOT": str(sdk), "LOCALAPPDATA": str(appdata)}
        proc = subprocess.Popen([str(EXE)], env=fixture_env)
        window = None
        try:
            window = wait(find, "main window")
            test(adb, appdata)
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
    SUITE.write_text(json.dumps(dict(tests=len(checks), skipped=0, failures=0, errors=0,
                                     exe_sha256=exe_hash)), encoding="utf-8")
    print(f"ALL {len(checks)} CHECKS PASSED", flush=True)

if __name__ == "__main__":
    main()
