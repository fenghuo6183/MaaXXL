//! Win32 UI: top tabs, task rail, task settings and a running log.
//! Workers receive a copy of the selected device and return data over a channel.
#[cfg(not(target_arch = "x86_64"))]
compile_error!("MaaXXL requires a Windows x64 target.");

use maa_xxl::adb::{find_adb, Adb, Device, Program, Version, MIN_API};
use maa_xxl::login::{self, LoginOutcome};
use maa_xxl::ports::{self, Discovery};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    mem,
    path::PathBuf,
    ptr,
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::Instant,
};
use windows_sys::{
    w,
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, SYSTEMTIME, WPARAM},
        Graphics::Gdi::*,
        System::{LibraryLoader::GetModuleHandleW, SystemInformation::GetLocalTime},
        UI::{
            Controls::Dialogs::{
                GetOpenFileNameW, OFN_DONTADDTORECENT, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR,
                OFN_PATHMUSTEXIST, OPENFILENAMEW,
            },
            Controls::{DRAWITEMSTRUCT, MEASUREITEMSTRUCT},
            Input::KeyboardAndMouse::{EnableWindow, GetKeyState, SetFocus, VK_SHIFT, VK_TAB},
            WindowsAndMessaging::*,
        },
    },
};

const PATH: usize = 100;
const PORT: usize = 101;
const CONNECT: usize = 102;
const REFRESH: usize = 103;
const DIAGNOSE: usize = 104;
const CLEAR: usize = 106;
const DEVICES: usize = 108;
const LOG: usize = 109;
const BROWSE: usize = 111;
const HEADER: usize = 112;
const PATH_LABEL: usize = 114;
const PORT_LABEL: usize = 115;
const REPORT_TITLE: usize = 127;
const LOGIN: usize = 128;
const TAB_DAILY: usize = 129;
const TAB_SETTINGS: usize = 131;
const CHECK_LOGIN: usize = 132;
const CHECK_GUILD: usize = 133;
const CHECK_PET: usize = 134;
const CHECK_SORTIE: usize = 135;
const CHECK_WORK: usize = 136;
const CHECK_SUMMON: usize = 137;
const CHECK_QUEST: usize = 138;
const CHECK_MARKET: usize = 139;
const ALL: usize = 140;
const NONE: usize = 141;
const DONE_LABEL: usize = 142;
const DEV_EMPTY: usize = 153;
const TASKS_TITLE: usize = 143;
const PANEL_TITLE: usize = 145;
const PANEL_DESC: usize = 146;
const DEV_LABEL: usize = 147;
const SETTINGS_TITLE: usize = 148;
const SETTINGS_HELP_TITLE: usize = 150;
const SETTINGS_HELP: usize = 151;
const DETAIL_BODY: usize = 152;
const TASK_CONTROLS: [usize; 8] = [
    CHECK_LOGIN,
    CHECK_GUILD,
    CHECK_PET,
    CHECK_SORTIE,
    CHECK_WORK,
    CHECK_SUMMON,
    CHECK_QUEST,
    CHECK_MARKET,
];
const CHECK_TASKS: [usize; 7] = [
    CHECK_GUILD,
    CHECK_PET,
    CHECK_SORTIE,
    CHECK_WORK,
    CHECK_SUMMON,
    CHECK_QUEST,
    CHECK_MARKET,
];
const BM_GETCHECK: u32 = 0x00F0;
const BM_SETCHECK: u32 = 0x00F1;
const BST_CHECKED: usize = 1;
const BST_UNCHECKED: usize = 0;
const EM_SETSEL_RAW: u32 = 0x00B1;
const EM_SCROLLCARET_RAW: u32 = 0x00B7;
const LOG_LIMIT: usize = 240;
// Static control styles (not exported by WindowsAndMessaging).
const SS_NOPREFIX: u32 = 0x0080;
const TIMER: usize = 1;
const BS_OWNERDRAW_RAW: u32 = 0x000B;
const EM_SETMARGINS_RAW: u32 = 0x00D3;
const EC_LEFTMARGIN: u32 = 0x0001;
const EC_RIGHTMARGIN: u32 = 0x0002;
const ODT_LISTBOX_RAW: u32 = 2;
const ODS_SELECTED_RAW: u32 = 0x0001;
const ODS_DISABLED_RAW: u32 = 0x0004;

const CANVAS: u32 = rgb(242, 244, 239);
const CARD: u32 = rgb(255, 255, 255);
const INK: u32 = rgb(22, 38, 33);
const MUTED: u32 = rgb(96, 113, 104);
const ACCENT: u32 = rgb(23, 107, 89);
const ACCENT_DARK: u32 = rgb(16, 80, 66);
const ACCENT_SOFT: u32 = rgb(231, 243, 237);
const ACCENT_LINE: u32 = rgb(190, 220, 207);
const BORDER: u32 = rgb(221, 229, 223);
const INPUT_BG: u32 = rgb(247, 249, 246);
const PANEL_BG: u32 = rgb(244, 248, 245);
const PILL_BG: u32 = rgb(238, 242, 239);
const DISABLED_TEXT: u32 = rgb(158, 170, 162);

const LOGIN_DESC: &str = "打开 XXL，等待开场动画结束；如出现版本更新确认，只点击确认更新，停在标题画面 TAP TO START，不点击开始。";
const DONE_LABEL_TEXT: &str = "停在此画面：TAP TO START";

const fn rgb(r: u32, g: u32, b: u32) -> u32 {
    r | (g << 8) | (b << 16)
}

struct Task {
    name: &'static str,
    desc: &'static str,
    plan: &'static [&'static str],
}

const TASKS: [Task; 8] = [
    Task {
        name: "登录",
        desc: LOGIN_DESC,
        plan: &[],
    },
    Task {
        name: "公会",
        desc: "进入公会界面，完成每日签到与可用贡献，然后返回大厅。",
        plan: &[
            "从大厅进入公会界面",
            "完成每日签到与可用贡献",
            "返回大厅并记录结果",
        ],
    },
    Task {
        name: "培欲",
        desc: "进入培欲界面，处理每日可用的培欲次数，完成后返回。",
        plan: &[
            "从大厅进入培欲界面",
            "处理每日可用的培欲次数",
            "返回大厅并记录结果",
        ],
    },
    Task {
        name: "出击",
        desc: "按配置的关卡与次数执行出击，消耗体力前先确认剩余次数。",
        plan: &[
            "读取剩余体力与可用次数",
            "按配置选择关卡与次数",
            "执行出击并记录结果",
        ],
    },
    Task {
        name: "打工",
        desc: "进入打工界面，领取已完成收益并安排新的打工。",
        plan: &["进入打工界面", "领取已完成收益", "安排新的打工并记录结果"],
    },
    Task {
        name: "召唤",
        desc: "按配置的召唤类型执行每日免费召唤，次数用尽即停。",
        plan: &[
            "进入召唤界面并确认免费次数",
            "按配置类型执行召唤",
            "次数用尽后停止并返回",
        ],
    },
    Task {
        name: "任务",
        desc: "进入任务界面，领取已解锁且可领取的奖励。",
        plan: &[
            "进入任务界面",
            "识别已解锁且可领取的条目",
            "领取奖励并记录结果",
        ],
    },
    Task {
        name: "市集",
        desc: "进入市集，按配置完成每日免费购买与领取。",
        plan: &[
            "进入市集界面",
            "完成每日免费购买与领取",
            "返回大厅并记录结果",
        ],
    },
];

fn task_index(id: usize) -> Option<usize> {
    match id {
        CHECK_LOGIN => Some(0),
        CHECK_GUILD => Some(1),
        CHECK_PET => Some(2),
        CHECK_SORTIE => Some(3),
        CHECK_WORK => Some(4),
        CHECK_SUMMON => Some(5),
        CHECK_QUEST => Some(6),
        CHECK_MARKET => Some(7),
        _ => None,
    }
}

fn detail_text(task: &Task) -> String {
    let mut text = format!(
        "【待开发】“{}”尚未接入真实流程。\r\n\r\n计划步骤\r\n",
        task.name
    );
    for (index, step) in task.plan.iter().enumerate() {
        text.push_str(&format!("  {}. {step}\r\n", index + 1));
    }
    text.push_str("\r\n当前状态\r\n  此页仅为任务规划预览，不会向模拟器发送任何操作。\r\n  接入真实流程后，这里会显示可调整的选项。");
    text
}

std::thread_local! {
    static CHECK_STATE: RefCell<HashMap<usize, bool>> = RefCell::new(HashMap::new());
    static OLD_PROCS: RefCell<HashMap<isize, isize>> = RefCell::new(HashMap::new());
    static BRUSH_CACHE: RefCell<HashMap<u32, isize>> = RefCell::new(HashMap::new());
}

fn check_state(id: usize) -> bool {
    CHECK_STATE.with(|m| *m.borrow().get(&id).unwrap_or(&false))
}

fn set_check_state(id: usize, on: bool) {
    CHECK_STATE.with(|m| {
        m.borrow_mut().insert(id, on);
    });
}

unsafe fn cached_brush(color: u32) -> isize {
    BRUSH_CACHE.with(|cache| {
        if let Some(brush) = cache.borrow().get(&color) {
            return *brush;
        }
        let brush = CreateSolidBrush(color);
        cache.borrow_mut().insert(color, brush as isize);
        brush as isize
    })
}

#[derive(Clone, Copy)]
struct B4 {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl B4 {
    fn inset(self, dx: i32, dy: i32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            w: (self.w - 2 * dx).max(1),
            h: (self.h - 2 * dy).max(1),
        }
    }
    fn right(self) -> i32 {
        self.x + self.w
    }
    fn bottom(self) -> i32 {
        self.y + self.h
    }
}

#[derive(Clone, Copy)]
struct Geometry {
    left: B4,
    middle: B4,
    right: B4,
    tasks_title_y: i32,
    rows_y: i32,
    row_step: i32,
    row_h: i32,
    all: B4,
    none: B4,
    panel_title_y: i32,
    panel_desc_y: i32,
    detail_box: B4,
    dev_label_y: i32,
    dev_box: B4,
    path_label_y: i32,
    path_box: B4,
    browse: B4,
    port_label_y: i32,
    port_box: B4,
    connect: B4,
    refresh: B4,
    diagnose: B4,
    done_box: B4,
    report_title_y: i32,
    log_box: B4,
    clear: B4,
    set_card: B4,
    set_path_box: B4,
    set_browse: B4,
    set_port_box: B4,
    set_connect: B4,
    set_refresh: B4,
    set_diagnose: B4,
    tips_card: B4,
    help_body: B4,
}

impl Geometry {
    fn new(w: i32, h: i32) -> Self {
        let top = 120;
        let bottom = h - 20;
        let left_w = ((w as f32) * 0.20) as i32;
        let left_w = left_w.clamp(236, 280);
        let right_w = ((w as f32) * 0.30) as i32;
        let right_w = right_w.clamp(320, 430);
        let left = B4 {
            x: 20,
            y: top,
            w: left_w,
            h: bottom - top,
        };
        let right = B4 {
            x: w - 20 - right_w,
            y: top,
            w: right_w,
            h: bottom - top,
        };
        let middle = B4 {
            x: left.right() + 16,
            y: top,
            w: (right.x - 16 - left.right()).max(360),
            h: bottom - top,
        };
        let tasks_title_y = top + 18;
        let rows_y = top + 66;
        let all_y = bottom - 16 - 38;
        let avail = (all_y - 14 - rows_y).max(8 * 42);
        let row_step = (avail / 8).clamp(44, 60);
        let row_h = (row_step - 8).clamp(36, 46);
        let bw = (left.w - 28 - 8) / 2;
        let all = B4 {
            x: left.x + 14,
            y: all_y,
            w: bw,
            h: 38,
        };
        let none = B4 {
            x: all.right() + 8,
            y: all_y,
            w: bw,
            h: 38,
        };
        let panel_title_y = top + 18;
        let panel_desc_y = top + 54;
        let content_top = top + 116;
        let footer_y = bottom - 18 - 44;
        let done_box = B4 {
            x: middle.x + 24,
            y: footer_y,
            w: (middle.w - 48).max(120),
            h: 44,
        };
        let content_bottom = footer_y - 18;
        let dev_label_y = content_top;
        let dev_box_y = content_top + 28;
        let dev_box_h = (content_bottom - dev_box_y - 160).max(96);
        let dev_box = B4 {
            x: middle.x + 24,
            y: dev_box_y,
            w: middle.w - 48,
            h: dev_box_h,
        };
        let path_label_y = dev_box.bottom() + 14;
        let path_row_y = path_label_y + 26;
        let path_box = B4 {
            x: middle.x + 24,
            y: path_row_y,
            w: (middle.w - 48 - 8 - 92).max(180),
            h: 40,
        };
        let browse = B4 {
            x: path_box.right() + 8,
            y: path_row_y,
            w: 92,
            h: 40,
        };
        let port_label_y = path_row_y + 40 + 14;
        let port_row_y = port_label_y + 26;
        let port_box = B4 {
            x: middle.x + 24,
            y: port_row_y,
            w: 96,
            h: 40,
        };
        let connect = B4 {
            x: port_box.right() + 8,
            y: port_row_y,
            w: 90,
            h: 40,
        };
        let refresh = B4 {
            x: connect.right() + 8,
            y: port_row_y,
            w: 78,
            h: 40,
        };
        let diagnose = B4 {
            x: refresh.right() + 8,
            y: port_row_y,
            w: 88,
            h: 40,
        };
        let detail_box = B4 {
            x: middle.x + 24,
            y: content_top,
            w: middle.w - 48,
            h: (bottom - 22 - content_top).max(160),
        };
        let report_title_y = top + 18;
        let log_box = B4 {
            x: right.x + 14,
            y: top + 54,
            w: right.w - 28,
            h: (right.bottom() - 16 - 38 - 12 - (top + 54)).max(120),
        };
        let clear = B4 {
            x: right.x + 16,
            y: right.bottom() - 16 - 38,
            w: 104,
            h: 38,
        };
        let sw = (right.x - 16 - 20).max(560);
        let set_card = B4 {
            x: 20,
            y: top,
            w: sw,
            h: 252,
        };
        let tips_card = B4 {
            x: 20,
            y: set_card.bottom() + 16,
            w: sw,
            h: (bottom - (set_card.bottom() + 16)).max(140),
        };
        let set_path_row = set_card.y + 90;
        let set_path_box = B4 {
            x: set_card.x + 28,
            y: set_path_row,
            w: set_card.w - 56 - 8 - 96,
            h: 40,
        };
        let set_browse = B4 {
            x: set_card.right() - 28 - 96,
            y: set_path_row,
            w: 96,
            h: 40,
        };
        let set_port_row = set_card.y + 174;
        let set_port_box = B4 {
            x: set_card.x + 28,
            y: set_port_row,
            w: 132,
            h: 40,
        };
        let set_connect = B4 {
            x: set_port_box.right() + 10,
            y: set_port_row,
            w: 108,
            h: 40,
        };
        let set_refresh = B4 {
            x: set_connect.right() + 10,
            y: set_port_row,
            w: 84,
            h: 40,
        };
        let set_diagnose = B4 {
            x: set_refresh.right() + 10,
            y: set_port_row,
            w: 92,
            h: 40,
        };
        let help_body = B4 {
            x: tips_card.x + 28,
            y: tips_card.y + 56,
            w: tips_card.w - 56,
            h: (tips_card.h - 80).max(60),
        };
        Self {
            left,
            middle,
            right,
            tasks_title_y,
            rows_y,
            row_step,
            row_h,
            all,
            none,
            panel_title_y,
            panel_desc_y,
            detail_box,
            dev_label_y,
            dev_box,
            path_label_y,
            path_box,
            browse,
            port_label_y,
            port_box,
            connect,
            refresh,
            diagnose,
            done_box,
            report_title_y,
            log_box,
            clear,
            set_card,
            set_path_box,
            set_browse,
            set_port_box,
            set_connect,
            set_refresh,
            set_diagnose,
            tips_card,
            help_body,
        }
    }
}

#[derive(Clone, Copy)]
struct Fonts {
    regular: HFONT,
    semibold: HFONT,
    small: HFONT,
    small_bold: HFONT,
    section: HFONT,
    title: HFONT,
}

impl Fonts {
    unsafe fn new() -> Self {
        Self {
            regular: font(15, FW_NORMAL),
            semibold: font(15, FW_SEMIBOLD),
            small: font(13, FW_NORMAL),
            small_bold: font(13, FW_SEMIBOLD),
            section: font(19, FW_SEMIBOLD),
            title: font(27, FW_SEMIBOLD),
        }
    }

    unsafe fn delete(self) {
        for face in [
            self.regular,
            self.semibold,
            self.small,
            self.small_bold,
            self.section,
            self.title,
        ] {
            DeleteObject(face);
        }
    }
}

enum Request {
    Refresh,
    Connect(String),
    Diagnose(Device),
    Login(Device),
}
enum Response {
    Devices(Discovery, bool),
    Version(Device, Version),
    Login(Device, LoginOutcome),
}
type Outcome = Result<Response, String>;

impl Request {
    fn run(self, adb: Adb<Program>) -> Outcome {
        match self {
            Self::Refresh => Ok(Response::Devices(ports::refresh(&adb)?, false)),
            Self::Connect(port) => Ok(Response::Devices(ports::connect(&adb, &port)?, true)),
            Self::Diagnose(device) => {
                let version = adb.diagnose(&device)?;
                Ok(Response::Version(device, version))
            }
            Self::Login(device) => {
                let outcome = login::login(&adb, &device)?;
                Ok(Response::Login(device, outcome))
            }
        }
    }
}

struct App {
    hwnd: HWND,
    fonts: Fonts,
    tab: Cell<u8>,
    focus_task: Cell<usize>,
    devices: RefCell<Vec<Device>>,
    pending: RefCell<Option<Receiver<Outcome>>>,
    discard: Cell<bool>,
    login_started: Cell<Option<Instant>>,
    login_shown_secs: Cell<u64>,
    log_lines: RefCell<Vec<String>>,
}

pub fn run() -> Result<(), String> {
    // SAFETY: The class name lives for the process lifetime. The address of app
    // stays valid from GWLP_USERDATA assignment until WM_NCDESTROY clears it.
    unsafe {
        let instance = GetModuleHandleW(ptr::null());
        if instance.is_null() {
            return Err("无法获取 Windows 应用实例。".into());
        }
        let main = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            hbrBackground: ptr::null_mut(),
            lpszClassName: w!("MaaXXLMainWindow"),
            ..mem::zeroed()
        };
        if RegisterClassW(&main) == 0 {
            return Err("无法注册窗口。".into());
        }
        let hwnd = CreateWindowExW(
            0,
            main.lpszClassName,
            w!("MaaXXL · XXL 本机自动化"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1200.min(GetSystemMetrics(SM_CXSCREEN) - 36),
            800.min(GetSystemMetrics(SM_CYSCREEN) - 90),
            ptr::null_mut(),
            ptr::null_mut(),
            instance,
            ptr::null(),
        );
        if hwnd.is_null() {
            return Err("无法创建 MaaXXL 窗口。".into());
        }
        let app = App {
            hwnd,
            fonts: Fonts::new(),
            tab: Cell::new(0),
            focus_task: Cell::new(0),
            devices: RefCell::default(),
            pending: RefCell::default(),
            discard: Cell::new(false),
            login_started: Cell::new(None),
            login_shown_secs: Cell::new(0),
            log_lines: RefCell::default(),
        };
        if let Err(e) = app.create_controls() {
            DestroyWindow(hwnd);
            app.fonts.delete();
            return Err(e);
        }
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr::addr_of!(app) as isize);
        app.layout();
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
        app.append_log("MaaXXL 已启动。");
        let path = app.text(PATH);
        if path.trim().is_empty() {
            app.append_log("未找到本机 MuMu ADB，请在“设置”中选择 adb.exe 后刷新。");
        } else {
            app.append_log(&format!("已载入 ADB：{}", path.trim()));
            if ports::is_mumu(std::path::Path::new(path.trim())) {
                app.start(Request::Refresh);
            } else {
                app.append_log("请确认 ADB 路径后点击“刷新”。");
            }
        }
        let mut msg = mem::zeroed::<MSG>();
        let result = loop {
            match GetMessageW(&mut msg, ptr::null_mut(), 0, 0) {
                -1 => {
                    DestroyWindow(hwnd);
                    break Err("读取窗口消息失败。".into());
                }
                0 => break Ok(()),
                _ => {}
            }
            if msg.message == WM_KEYDOWN {
                if msg.wParam == VK_TAB as usize {
                    // Multiline EDIT controls claim Tab even when read-only.
                    if msg.hwnd == app.control(LOG) || msg.hwnd == app.control(DETAIL_BODY) {
                        let backward = GetKeyState(VK_SHIFT as i32) < 0;
                        let next = GetNextDlgTabItem(hwnd, msg.hwnd, backward.into());
                        if !next.is_null() {
                            SetFocus(next);
                            continue;
                        }
                    }
                    if IsDialogMessageW(hwnd, &msg) != 0 {
                        continue;
                    }
                }
                if msg.wParam == 0x74 || (msg.wParam == 0x52 && GetKeyState(0x11) < 0) {
                    app.start(Request::Refresh);
                    continue;
                }
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        };
        app.fonts.delete();
        result
    }
}

unsafe fn font(size: i32, weight: u32) -> HFONT {
    CreateFontW(
        -size,
        0,
        0,
        0,
        weight as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        0,
        0,
        CLEARTYPE_QUALITY as u32,
        0,
        w!("Microsoft YaHei UI"),
    )
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_GETMINMAXINFO {
        let min = &mut (*(lp as *mut MINMAXINFO)).ptMinTrackSize;
        min.x = 1080;
        min.y = 700;
        return 0;
    }
    if msg == WM_NCDESTROY {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
    }
    if msg == WM_DESTROY {
        PostQuitMessage(0);
        return 0;
    }
    if let Some(app) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const App).as_ref() {
        match msg {
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
                app.control_color(msg, wp as HDC, lp as HWND)
            }
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                let mut paint = mem::zeroed::<PAINTSTRUCT>();
                let hdc = BeginPaint(hwnd, &mut paint);
                app.paint_surface(hdc);
                EndPaint(hwnd, &paint);
                0
            }
            WM_DRAWITEM => {
                app.draw_own_item(lp as *const DRAWITEMSTRUCT);
                1
            }
            WM_MEASUREITEM => {
                app.measure_own_item(lp as *mut MEASUREITEMSTRUCT);
                1
            }
            WM_SIZE => {
                app.layout();
                0
            }
            WM_COMMAND => {
                app.command(wp & 0xffff, (wp >> 16) as u32);
                0
            }
            WM_TIMER if wp == TIMER => {
                app.poll();
                0
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    } else {
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

impl App {
    unsafe fn control(&self, id: usize) -> HWND {
        GetDlgItem(self.hwnd, id as i32)
    }

    unsafe fn create_controls(&self) -> Result<(), String> {
        let edit = WS_TABSTOP | ES_AUTOHSCROLL as u32;
        let button = WS_TABSTOP | BS_OWNERDRAW_RAW;
        let list = WS_TABSTOP
            | WS_VSCROLL
            | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT | LBS_OWNERDRAWFIXED | LBS_HASSTRINGS) as u32;
        let memo = (ES_READONLY | ES_MULTILINE | ES_AUTOVSCROLL) as u32 | WS_VSCROLL | WS_TABSTOP;
        let items = [
            (PATH, w!("EDIT"), "", edit),
            (PORT, w!("EDIT"), "", edit),
            (CONNECT, w!("BUTTON"), "连接端口", button),
            (REFRESH, w!("BUTTON"), "刷新", button),
            (DIAGNOSE, w!("BUTTON"), "诊断", button),
            (CLEAR, w!("BUTTON"), "清空日志", button),
            (DEVICES, w!("LISTBOX"), "", list),
            (LOG, w!("EDIT"), "", memo),
            (BROWSE, w!("BUTTON"), "浏览…", button),
            (HEADER, w!("STATIC"), "MaaXXL", 0),
            (PATH_LABEL, w!("STATIC"), "ADB 路径", 0),
            (PORT_LABEL, w!("STATIC"), "本机端口", 0),
            (REPORT_TITLE, w!("STATIC"), "运行日志", 0),
            (LOGIN, w!("BUTTON"), "运行任务", button),
            (TAB_DAILY, w!("BUTTON"), "日常", button),
            (TAB_SETTINGS, w!("BUTTON"), "设置", button),
            (CHECK_LOGIN, w!("BUTTON"), "登录", button),
            (CHECK_GUILD, w!("BUTTON"), "公会 · 待开发", button),
            (CHECK_PET, w!("BUTTON"), "培欲 · 待开发", button),
            (CHECK_SORTIE, w!("BUTTON"), "出击 · 待开发", button),
            (CHECK_WORK, w!("BUTTON"), "打工 · 待开发", button),
            (CHECK_SUMMON, w!("BUTTON"), "召唤 · 待开发", button),
            (CHECK_QUEST, w!("BUTTON"), "任务 · 待开发", button),
            (CHECK_MARKET, w!("BUTTON"), "市集 · 待开发", button),
            (ALL, w!("BUTTON"), "全选", button),
            (NONE, w!("BUTTON"), "清空", button),
            (DONE_LABEL, w!("STATIC"), DONE_LABEL_TEXT, SS_NOPREFIX),
            (TASKS_TITLE, w!("STATIC"), "任务列表", 0),
            (PANEL_TITLE, w!("STATIC"), "任务设置 · 登录", 0),
            (PANEL_DESC, w!("STATIC"), LOGIN_DESC, SS_NOPREFIX),
            (DEV_LABEL, w!("STATIC"), "执行设备", 0),
            (SETTINGS_TITLE, w!("STATIC"), "连接设置", 0),
            (SETTINGS_HELP_TITLE, w!("STATIC"), "使用说明", 0),
            (
                SETTINGS_HELP,
                w!("STATIC"),
                "1. 在 MuMu 中开启本机 ADB 调试。\r\n2. 保持 ADB 路径为 MuMu 自带的 adb.exe。\r\n3. 端口默认留空，自动匹配正在运行的实例；多开时可手动填写后点击“连接端口”。\r\n4. 回到“日常”页，确认已勾选“登录”，选择设备后点击右上角“运行任务”。\r\n5. 执行过程与结果会记录在右侧“运行日志”中，可随时清空。",
                SS_NOPREFIX,
            ),
            (DETAIL_BODY, w!("EDIT"), "", memo),
            (
                DEV_EMPTY,
                w!("STATIC"),
                "未发现设备，点击“刷新”重试",
                0x0001 | SS_NOPREFIX, // SS_CENTER | SS_NOPREFIX
            ),
        ];
        for (id, class, text, style) in items {
            let child = CreateWindowExW(
                0,
                class,
                wide(text).as_ptr(),
                WS_CHILD | WS_VISIBLE | style,
                0,
                0,
                0,
                0,
                self.hwnd,
                id as _,
                GetModuleHandleW(ptr::null()),
                ptr::null(),
            );
            if child.is_null() {
                return Err("无法创建窗口控件。".into());
            }
            let handle = match id {
                HEADER => self.fonts.title,
                TASKS_TITLE | PANEL_TITLE | SETTINGS_TITLE | SETTINGS_HELP_TITLE | REPORT_TITLE => {
                    self.fonts.section
                }
                PANEL_DESC | SETTINGS_HELP | LOG | DETAIL_BODY => self.fonts.regular,
                DEV_EMPTY => self.fonts.small,
                DONE_LABEL => self.fonts.small_bold,
                PATH_LABEL | PORT_LABEL | DEV_LABEL => self.fonts.small_bold,
                _ => self.fonts.regular,
            };
            SendMessageW(child, WM_SETFONT, handle as usize, 0);
            if class == w!("BUTTON") {
                self.attach_widget(child, id);
            }
            if id == DEVICES {
                SendMessageW(child, LB_SETITEMHEIGHT, 0, 40);
            }
            if matches!(id, PATH | PORT | LOG | DETAIL_BODY) {
                let margin = if matches!(id, PATH | PORT) { 10 } else { 12 };
                SendMessageW(
                    child,
                    EM_SETMARGINS_RAW,
                    (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize,
                    ((margin << 16) | margin) as isize,
                );
            }
        }
        SendMessageW(self.control(CHECK_LOGIN), BM_SETCHECK, BST_CHECKED, 0);
        if let Some(path) = find_adb() {
            self.set(PATH, &path.to_string_lossy());
        }
        self.enable_actions();
        Ok(())
    }

    unsafe fn show(&self, id: usize, visible: bool) {
        let hwnd = self.control(id);
        if !hwnd.is_null() {
            ShowWindow(hwnd, if visible { SW_SHOW } else { SW_HIDE });
        }
    }

    unsafe fn apply_visibility(&self) {
        let mut visible = [false; 160];
        visible[HEADER] = true;
        visible[TAB_DAILY] = true;
        visible[TAB_SETTINGS] = true;
        visible[LOGIN] = true;
        visible[REPORT_TITLE] = true;
        visible[LOG] = true;
        visible[CLEAR] = true;
        if self.tab.get() == 0 {
            visible[TASKS_TITLE] = true;
            for id in TASK_CONTROLS {
                visible[id] = true;
            }
            visible[ALL] = true;
            visible[NONE] = true;
            visible[PANEL_TITLE] = true;
            visible[PANEL_DESC] = true;
            if self.focus_task.get() == 0 {
                for id in [
                    DEV_LABEL, DEVICES, PATH_LABEL, PATH, BROWSE, PORT_LABEL, PORT, CONNECT,
                    REFRESH, DIAGNOSE, DONE_LABEL,
                ] {
                    visible[id] = true;
                }
                if self.devices.borrow().is_empty() {
                    visible[DEV_EMPTY] = true;
                }
            } else {
                visible[DETAIL_BODY] = true;
            }
        } else {
            for id in [
                SETTINGS_TITLE,
                SETTINGS_HELP_TITLE,
                SETTINGS_HELP,
                PATH_LABEL,
                PATH,
                BROWSE,
                PORT_LABEL,
                PORT,
                CONNECT,
                REFRESH,
                DIAGNOSE,
            ] {
                visible[id] = true;
            }
        }
        for (id, &is_visible) in visible.iter().enumerate().skip(100) {
            self.show(id, is_visible);
        }
    }

    unsafe fn set_tab(&self, tab: u8) {
        self.tab.set(tab.min(1));
        for id in [TAB_DAILY, TAB_SETTINGS] {
            InvalidateRect(self.control(id), ptr::null(), 1);
        }
        self.layout();
        self.enable_actions();
    }

    unsafe fn set_focus_task(&self, index: usize) {
        if index >= TASKS.len() {
            return;
        }
        self.focus_task.set(index);
        let task = &TASKS[index];
        self.set(PANEL_TITLE, &format!("任务设置 · {}", task.name));
        self.set(PANEL_DESC, task.desc);
        if index > 0 {
            self.set(DETAIL_BODY, &detail_text(task));
        }
        for id in TASK_CONTROLS {
            InvalidateRect(self.control(id), ptr::null(), 1);
        }
        self.layout();
        self.enable_actions();
    }

    unsafe fn layout(&self) {
        let mut rc = mem::zeroed::<RECT>();
        GetClientRect(self.hwnd, &mut rc);
        let w = rc.right.max(1040);
        let h = rc.bottom.max(640);
        self.apply_visibility();
        self.place_topbar(w);
        if self.tab.get() == 0 {
            self.layout_daily(w, h);
        } else {
            self.layout_settings(w, h);
        }
        InvalidateRect(self.hwnd, ptr::null(), 0);
    }

    unsafe fn place(&self, id: usize, b: B4) {
        MoveWindow(self.control(id), b.x, b.y, b.w.max(1), b.h.max(1), 1);
    }

    unsafe fn place_topbar(&self, w: i32) {
        self.place(
            HEADER,
            B4 {
                x: 68,
                y: 8,
                w: 150,
                h: 44,
            },
        );
        self.place(
            TAB_DAILY,
            B4 {
                x: 20,
                y: 58,
                w: 88,
                h: 36,
            },
        );
        self.place(
            TAB_SETTINGS,
            B4 {
                x: 116,
                y: 58,
                w: 88,
                h: 36,
            },
        );
        self.place(
            LOGIN,
            B4 {
                x: w - 20 - 132,
                y: 10,
                w: 132,
                h: 38,
            },
        );
    }

    unsafe fn layout_daily(&self, w: i32, h: i32) {
        let g = Geometry::new(w, h);
        self.place(
            TASKS_TITLE,
            B4 {
                x: g.left.x + 24,
                y: g.tasks_title_y,
                w: g.left.w - 48,
                h: 28,
            },
        );
        let mut row_y = g.rows_y;
        for id in TASK_CONTROLS {
            self.place(
                id,
                B4 {
                    x: g.left.x + 12,
                    y: row_y,
                    w: g.left.w - 24,
                    h: g.row_h,
                },
            );
            row_y += g.row_step;
        }
        self.place(ALL, g.all);
        self.place(NONE, g.none);
        self.place(
            PANEL_TITLE,
            B4 {
                x: g.middle.x + 24,
                y: g.panel_title_y,
                w: g.middle.w - 48 - 84,
                h: 28,
            },
        );
        self.place(
            PANEL_DESC,
            B4 {
                x: g.middle.x + 24,
                y: g.panel_desc_y,
                w: g.middle.w - 48,
                h: 46,
            },
        );
        if self.focus_task.get() == 0 {
            self.place(
                DEV_LABEL,
                B4 {
                    x: g.middle.x + 24,
                    y: g.dev_label_y,
                    w: 200,
                    h: 20,
                },
            );
            self.place(DEVICES, g.dev_box.inset(4, 3));
            self.place(
                DEV_EMPTY,
                B4 {
                    x: g.dev_box.x + 12,
                    y: g.dev_box.y + (g.dev_box.h - 24) / 2,
                    w: g.dev_box.w - 24,
                    h: 24,
                },
            );
            self.place(
                PATH_LABEL,
                B4 {
                    x: g.middle.x + 24,
                    y: g.path_label_y,
                    w: 200,
                    h: 20,
                },
            );
            self.place(PATH, g.path_box.inset(10, 4));
            self.place(BROWSE, g.browse);
            self.place(
                PORT_LABEL,
                B4 {
                    x: g.middle.x + 24,
                    y: g.port_label_y,
                    w: 200,
                    h: 20,
                },
            );
            self.place(PORT, g.port_box.inset(8, 4));
            self.place(CONNECT, g.connect);
            self.place(REFRESH, g.refresh);
            self.place(DIAGNOSE, g.diagnose);
            self.place(
                DONE_LABEL,
                B4 {
                    x: g.done_box.x + 28,
                    y: g.done_box.y + 11,
                    w: (g.done_box.w - 28).max(60),
                    h: 22,
                },
            );
        } else {
            self.place(DETAIL_BODY, g.detail_box.inset(18, 14));
        }
        self.place(
            REPORT_TITLE,
            B4 {
                x: g.right.x + 22,
                y: g.report_title_y,
                w: g.right.w - 44,
                h: 28,
            },
        );
        self.place(LOG, g.log_box.inset(8, 6));
        self.place(CLEAR, g.clear);
    }

    unsafe fn layout_settings(&self, w: i32, h: i32) {
        let g = Geometry::new(w, h);
        let card = g.set_card;
        self.place(
            SETTINGS_TITLE,
            B4 {
                x: card.x + 28,
                y: card.y + 18,
                w: 300,
                h: 28,
            },
        );
        self.place(
            PATH_LABEL,
            B4 {
                x: card.x + 28,
                y: card.y + 66,
                w: 200,
                h: 20,
            },
        );
        self.place(PATH, g.set_path_box.inset(10, 4));
        self.place(BROWSE, g.set_browse);
        self.place(
            PORT_LABEL,
            B4 {
                x: card.x + 28,
                y: card.y + 150,
                w: 200,
                h: 20,
            },
        );
        self.place(PORT, g.set_port_box.inset(8, 4));
        self.place(CONNECT, g.set_connect);
        self.place(REFRESH, g.set_refresh);
        self.place(DIAGNOSE, g.set_diagnose);
        self.place(
            SETTINGS_HELP_TITLE,
            B4 {
                x: g.tips_card.x + 28,
                y: g.tips_card.y + 18,
                w: 300,
                h: 28,
            },
        );
        self.place(SETTINGS_HELP, g.help_body);
        self.place(
            REPORT_TITLE,
            B4 {
                x: g.right.x + 22,
                y: g.report_title_y,
                w: g.right.w - 44,
                h: 28,
            },
        );
        self.place(LOG, g.log_box.inset(8, 6));
        self.place(CLEAR, g.clear);
    }

    unsafe fn attach_widget(&self, child: HWND, _id: usize) {
        let old = SetWindowLongPtrW(child, GWLP_WNDPROC, button_proc as *const () as isize);
        if old != 0 {
            OLD_PROCS.with(|m| {
                m.borrow_mut().insert(child as isize, old);
            });
        }
    }

    unsafe fn control_color(&self, msg: u32, hdc: HDC, child: HWND) -> LRESULT {
        let id = GetDlgCtrlID(child) as usize;
        let (fg, bg, transparent) = if msg == WM_CTLCOLORSTATIC {
            let bg = if id == HEADER {
                CANVAS
            } else if id == DEV_EMPTY {
                INPUT_BG
            } else {
                CARD
            };
            let fg = match id {
                HEADER | TASKS_TITLE | PANEL_TITLE | SETTINGS_TITLE | SETTINGS_HELP_TITLE
                | REPORT_TITLE | PATH_LABEL | PORT_LABEL | DEV_LABEL | DONE_LABEL => INK,
                _ => MUTED,
            };
            (fg, bg, true)
        } else if msg == WM_CTLCOLOREDIT {
            match id {
                PATH | PORT => (INK, INPUT_BG, false),
                LOG | DETAIL_BODY => (INK, PANEL_BG, false),
                _ => (INK, CARD, false),
            }
        } else {
            (INK, INPUT_BG, false)
        };
        SetTextColor(hdc, fg);
        SetBkColor(hdc, bg);
        SetBkMode(
            hdc,
            if transparent {
                TRANSPARENT as i32
            } else {
                OPAQUE as i32
            },
        );
        cached_brush(bg) as LRESULT
    }

    unsafe fn measure_own_item(&self, item: *mut MEASUREITEMSTRUCT) {
        if item.is_null() {
            return;
        }
        let item = &mut *item;
        if item.CtlType == ODT_LISTBOX_RAW && item.CtlID as usize == DEVICES {
            item.itemHeight = 40;
        }
    }

    unsafe fn paint_surface(&self, hdc: HDC) {
        let mut rc = mem::zeroed::<RECT>();
        GetClientRect(self.hwnd, &mut rc);
        let w = rc.right.max(1040);
        let h = rc.bottom.max(640);
        fill_rect_r(
            hdc,
            RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            },
            CANVAS,
        );
        round_box(
            hdc,
            RECT {
                left: 24,
                top: 14,
                right: 56,
                bottom: 46,
            },
            18,
            Some(ACCENT),
            None,
            0,
        );
        polyline(hdc, &[(32, 30), (37, 35), (47, 24)], CARD, 2);
        draw_line(hdc, 20, 106, w - 20, 106, BORDER, 1);
        let g = Geometry::new(w, h);
        self.paint_log_card(hdc, &g);
        if self.tab.get() == 0 {
            self.paint_daily_cards(hdc, &g);
        } else {
            self.paint_settings_cards(hdc, &g);
        }
    }

    unsafe fn paint_log_card(&self, hdc: HDC, g: &Geometry) {
        round_box(hdc, rect_of(g.right), 28, Some(CARD), Some(BORDER), 1);
        accent_bar(hdc, g.right.x, g.report_title_y);
        round_box(hdc, rect_of(g.log_box), 18, Some(PANEL_BG), Some(BORDER), 1);
    }

    unsafe fn paint_daily_cards(&self, hdc: HDC, g: &Geometry) {
        round_box(hdc, rect_of(g.left), 28, Some(CARD), Some(BORDER), 1);
        accent_bar(hdc, g.left.x, g.tasks_title_y);
        draw_line(
            hdc,
            g.left.x + 18,
            g.tasks_title_y + 38,
            g.left.right() - 18,
            g.tasks_title_y + 38,
            BORDER,
            1,
        );
        round_box(hdc, rect_of(g.middle), 28, Some(CARD), Some(BORDER), 1);
        accent_bar(hdc, g.middle.x, g.panel_title_y);
        let (chip_bg, chip_fg, chip_text) = if self.focus_task.get() == 0 {
            (ACCENT_SOFT, ACCENT_DARK, "已接入")
        } else {
            (PILL_BG, MUTED, "待开发")
        };
        let chip = RECT {
            left: g.middle.right() - 24 - 70,
            top: g.middle.y + 22,
            right: g.middle.right() - 24,
            bottom: g.middle.y + 46,
        };
        round_box(hdc, chip, 18, Some(chip_bg), None, 0);
        draw_text(
            hdc,
            chip_text,
            chip,
            chip_fg,
            self.fonts.small,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        if self.focus_task.get() == 0 {
            for b in [g.dev_box, g.path_box, g.port_box] {
                round_box(hdc, rect_of(b), 16, Some(INPUT_BG), Some(BORDER), 1);
            }
            let cy = (g.done_box.y + g.done_box.bottom()) / 2;
            round_box(
                hdc,
                RECT {
                    left: g.done_box.x,
                    top: cy - 9,
                    right: g.done_box.x + 18,
                    bottom: cy + 9,
                },
                18,
                Some(ACCENT_SOFT),
                None,
                0,
            );
            polyline(
                hdc,
                &[
                    (g.done_box.x + 4, cy),
                    (g.done_box.x + 8, cy + 4),
                    (g.done_box.x + 14, cy - 4),
                ],
                ACCENT_DARK,
                2,
            );
        } else {
            round_box(
                hdc,
                rect_of(g.detail_box),
                20,
                Some(PANEL_BG),
                Some(BORDER),
                1,
            );
        }
    }

    unsafe fn paint_settings_cards(&self, hdc: HDC, g: &Geometry) {
        round_box(hdc, rect_of(g.set_card), 28, Some(CARD), Some(BORDER), 1);
        accent_bar(hdc, g.set_card.x, g.set_card.y + 18);
        round_box(
            hdc,
            rect_of(g.set_path_box),
            16,
            Some(INPUT_BG),
            Some(BORDER),
            1,
        );
        round_box(
            hdc,
            rect_of(g.set_port_box),
            16,
            Some(INPUT_BG),
            Some(BORDER),
            1,
        );
        round_box(hdc, rect_of(g.tips_card), 28, Some(CARD), Some(BORDER), 1);
        accent_bar(hdc, g.tips_card.x, g.tips_card.y + 18);
    }

    unsafe fn draw_own_item(&self, item: *const DRAWITEMSTRUCT) {
        if item.is_null() {
            return;
        }
        let ds = &*item;
        if ds.hDC.is_null() {
            return;
        }
        let id = ds.CtlID as usize;
        if id == DEVICES {
            self.draw_list_item(ds);
            return;
        }
        if matches!(id, TAB_DAILY | TAB_SETTINGS) {
            self.draw_tab_item(ds, id);
        } else if id == CHECK_LOGIN || CHECK_TASKS.contains(&id) {
            self.draw_check_item(ds, id);
        } else {
            self.draw_button_item(ds, id);
        }
    }

    unsafe fn draw_tab_item(&self, ds: &DRAWITEMSTRUCT, id: usize) {
        let hdc = ds.hDC;
        let rect = ds.rcItem;
        let selected = match id {
            TAB_DAILY => self.tab.get() == 0,
            _ => self.tab.get() == 1,
        };
        let label = self.text(id);
        if selected {
            round_box(hdc, rect, 28, Some(ACCENT_SOFT), Some(ACCENT_LINE), 1);
            let cy = (rect.top + rect.bottom) / 2;
            round_box(
                hdc,
                RECT {
                    left: rect.left + 12,
                    top: cy - 3,
                    right: rect.left + 18,
                    bottom: cy + 3,
                },
                6,
                Some(ACCENT),
                None,
                0,
            );
            let text_rect = RECT {
                left: rect.left + 22,
                top: rect.top,
                right: rect.right - 6,
                bottom: rect.bottom,
            };
            draw_text(
                hdc,
                &label,
                text_rect,
                ACCENT_DARK,
                self.fonts.semibold,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
        } else {
            let color = if (ds.itemState & ODS_SELECTED_RAW) != 0 {
                INK
            } else {
                MUTED
            };
            draw_text(
                hdc,
                &label,
                rect,
                color,
                self.fonts.regular,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        }
    }

    unsafe fn draw_button_item(&self, ds: &DRAWITEMSTRUCT, id: usize) {
        let hdc = ds.hDC;
        let rect = ds.rcItem;
        let enabled = (ds.itemState & ODS_DISABLED_RAW) == 0;
        let pressed = (ds.itemState & ODS_SELECTED_RAW) != 0;
        let label = self.text(id);
        let primary = id == LOGIN;
        let soft = matches!(id, ALL | NONE | CLEAR);
        let (bg, border, fg) = if primary && !enabled {
            (ACCENT_SOFT, Some(ACCENT_LINE), MUTED)
        } else if !enabled {
            (INPUT_BG, Some(BORDER), DISABLED_TEXT)
        } else if primary {
            (
                if pressed { ACCENT_DARK } else { ACCENT },
                Some(if pressed { ACCENT_DARK } else { ACCENT }),
                CARD,
            )
        } else if soft && id == ALL {
            (
                if pressed { ACCENT_LINE } else { ACCENT_SOFT },
                None,
                ACCENT_DARK,
            )
        } else if soft {
            (if pressed { BORDER } else { PILL_BG }, None, INK)
        } else {
            (
                if pressed { PANEL_BG } else { CARD },
                Some(if pressed { ACCENT_LINE } else { BORDER }),
                INK,
            )
        };
        round_box(hdc, rect, 16, Some(bg), border, 1);
        let text_rect = RECT {
            left: rect.left + 4,
            top: rect.top,
            right: rect.right - 4,
            bottom: rect.bottom,
        };
        let font = if primary || matches!(id, ALL | NONE) {
            self.fonts.semibold
        } else {
            self.fonts.regular
        };
        draw_text(
            hdc,
            &label,
            text_rect,
            fg,
            font,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
    }

    unsafe fn draw_check_item(&self, ds: &DRAWITEMSTRUCT, id: usize) {
        let hdc = ds.hDC;
        let rect = ds.rcItem;
        let enabled = (ds.itemState & ODS_DISABLED_RAW) == 0;
        let login_checked = id == CHECK_LOGIN && check_state(CHECK_LOGIN);
        let focused = task_index(id) == Some(self.focus_task.get());
        let full = self.text(id);
        let (base, badge) = full.split_once(" · ").unwrap_or((full.as_str(), ""));
        let (bg, border, fg) = if !enabled {
            (CARD, None, DISABLED_TEXT)
        } else if login_checked {
            (ACCENT_SOFT, Some(ACCENT_LINE), INK)
        } else if focused {
            (PANEL_BG, Some(ACCENT_LINE), INK)
        } else {
            (CARD, Some(BORDER), INK)
        };
        round_box(hdc, rect, 18, Some(bg), border, 1);
        let cy = (rect.top + rect.bottom) / 2;
        let sx = rect.left + 12;
        let sy = cy - 9;
        if login_checked {
            round_box(
                hdc,
                RECT {
                    left: sx,
                    top: sy,
                    right: sx + 18,
                    bottom: sy + 18,
                },
                10,
                Some(ACCENT),
                None,
                0,
            );
            polyline(
                hdc,
                &[(sx + 4, cy), (sx + 8, cy + 4), (sx + 14, cy - 4)],
                CARD,
                2,
            );
        } else {
            let edge = if !enabled {
                BORDER
            } else if focused {
                ACCENT_LINE
            } else {
                BORDER
            };
            round_box(
                hdc,
                RECT {
                    left: sx,
                    top: sy,
                    right: sx + 18,
                    bottom: sy + 18,
                },
                10,
                Some(CARD),
                Some(edge),
                1,
            );
        }
        let badge_text = if !enabled && !badge.is_empty() {
            badge
        } else if id == CHECK_LOGIN {
            "可执行"
        } else {
            badge
        };
        let mut text_right = rect.right - 10;
        if !badge_text.is_empty() {
            let bw = (text_width(hdc, badge_text, self.fonts.small) + 18).clamp(40, 64);
            let bx = rect.right - 10 - bw;
            let (pill_bg, pill_fg) = if !enabled {
                (PILL_BG, DISABLED_TEXT)
            } else if id == CHECK_LOGIN {
                (if login_checked { CARD } else { PILL_BG }, ACCENT_DARK)
            } else {
                (PILL_BG, MUTED)
            };
            let pill = RECT {
                left: bx,
                top: cy - 10,
                right: bx + bw,
                bottom: cy + 10,
            };
            round_box(hdc, pill, 18, Some(pill_bg), None, 0);
            draw_text(
                hdc,
                badge_text,
                pill,
                pill_fg,
                self.fonts.small,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
            text_right = bx - 4;
        }
        let tr = RECT {
            left: rect.left + 42,
            top: rect.top,
            right: text_right.max(rect.left + 46),
            bottom: rect.bottom,
        };
        let font = if enabled && (login_checked || focused) {
            self.fonts.semibold
        } else {
            self.fonts.regular
        };
        draw_text(
            hdc,
            base,
            tr,
            fg,
            font,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
    }

    unsafe fn draw_list_item(&self, ds: &DRAWITEMSTRUCT) {
        let hdc = ds.hDC;
        let rect = ds.rcItem;
        let selected = (ds.itemState & ODS_SELECTED_RAW) != 0;
        let text = list_item_text(ds.hwndItem, ds.itemID);
        fill_rect_r(hdc, rect, INPUT_BG);
        if selected {
            round_box(
                hdc,
                RECT {
                    left: rect.left + 2,
                    top: rect.top + 2,
                    right: rect.right - 2,
                    bottom: rect.bottom - 2,
                },
                14,
                Some(ACCENT_SOFT),
                None,
                0,
            );
        }
        let (serial, state, model) = text
            .split_once("   [")
            .and_then(|(serial, rest)| {
                rest.split_once("]   ")
                    .map(|(state, model)| (serial, state, model))
            })
            .unwrap_or((text.as_str(), "", ""));
        let cy = (rect.top + rect.bottom) / 2;
        let dot = if state == "device" {
            ACCENT
        } else {
            rgb(186, 128, 62)
        };
        round_box(
            hdc,
            RECT {
                left: rect.left + 11,
                top: cy - 4,
                right: rect.left + 19,
                bottom: cy + 4,
            },
            8,
            Some(dot),
            None,
            0,
        );
        let mut serial_right = rect.right - 8;
        if !state.is_empty() {
            let sw = (text_width(hdc, state, self.fonts.small) + 14).clamp(40, 76);
            let bx = rect.right - 8 - sw;
            let sy = rect.top + 10;
            let (sb, sf) = if state == "device" {
                (ACCENT_SOFT, ACCENT_DARK)
            } else {
                (PILL_BG, MUTED)
            };
            let pill = RECT {
                left: bx,
                top: sy,
                right: bx + sw,
                bottom: sy + 20,
            };
            round_box(hdc, pill, 18, Some(sb), None, 0);
            draw_text(
                hdc,
                state,
                pill,
                sf,
                self.fonts.small,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
            serial_right = bx - 4;
        }
        let sr = RECT {
            left: rect.left + 24,
            top: rect.top + 4,
            right: serial_right.max(rect.left + 30),
            bottom: rect.top + 22,
        };
        draw_text(
            hdc,
            serial,
            sr,
            INK,
            self.fonts.semibold,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
        let mr = RECT {
            left: rect.left + 24,
            top: rect.top + 21,
            right: rect.right - 8,
            bottom: rect.bottom - 2,
        };
        draw_text(
            hdc,
            model,
            mr,
            MUTED,
            self.fonts.small,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
    }

    unsafe fn set(&self, id: usize, text: &str) {
        SetWindowTextW(self.control(id), wide(text).as_ptr());
    }

    unsafe fn text(&self, id: usize) -> String {
        let hwnd = self.control(id);
        let mut buf = vec![0; GetWindowTextLengthW(hwnd).max(0) as usize + 1];
        let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }

    unsafe fn choose(&self) -> Option<PathBuf> {
        use std::os::windows::ffi::OsStringExt;
        let filter = w!("ADB (adb.exe)\0adb.exe\0程序 (*.exe)\0*.exe\0");
        let title = w!("选择本机 adb.exe");
        let mut buf = vec![0u16; 32768];
        let mut dialog = OPENFILENAMEW {
            lStructSize: mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.hwnd,
            lpstrFilter: filter,
            lpstrTitle: title,
            lpstrFile: buf.as_mut_ptr(),
            nMaxFile: buf.len() as u32,
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_DONTADDTORECENT,
            ..mem::zeroed()
        };
        if GetOpenFileNameW(&mut dialog) != 0 {
            let end = buf.iter().position(|&c| c == 0)?;
            return Some(std::ffi::OsString::from_wide(&buf[..end]).into());
        }
        None
    }

    unsafe fn selected(&self) -> Option<Device> {
        let index = SendMessageW(self.control(DEVICES), LB_GETCURSEL, 0, 0);
        self.devices.borrow().get(index as usize).cloned()
    }

    unsafe fn enable_actions(&self) {
        let idle = self.pending.borrow().is_none();
        for id in CHECK_TASKS {
            EnableWindow(self.control(id), 1);
        }
        for id in [CHECK_LOGIN, ALL, NONE, CONNECT, REFRESH, PORT] {
            EnableWindow(self.control(id), idle as i32);
        }
        let selected = self.selected();
        EnableWindow(self.control(DIAGNOSE), (idle && selected.is_some()) as i32);
        let ready = selected.is_some_and(|d| d.state == "device");
        let login_checked = check_state(CHECK_LOGIN);
        EnableWindow(
            self.control(LOGIN),
            (idle && ready && login_checked && self.tab.get() == 0 && self.focus_task.get() == 0)
                as i32,
        );
    }

    unsafe fn reset_devices(&self) {
        self.discard.set(true);
        self.devices.borrow_mut().clear();
        SendMessageW(self.control(DEVICES), LB_RESETCONTENT, 0, 0);
        if self.tab.get() == 0 && self.focus_task.get() == 0 && !self.control(DEV_EMPTY).is_null() {
            ShowWindow(self.control(DEV_EMPTY), SW_SHOW);
        }
        self.enable_actions();
    }

    unsafe fn append_log(&self, message: &str) {
        let mut now = mem::zeroed::<SYSTEMTIME>();
        GetLocalTime(&mut now);
        let prefix = format!("[{:02}:{:02}:{:02}] ", now.wHour, now.wMinute, now.wSecond);
        {
            let mut lines = self.log_lines.borrow_mut();
            if lines.len() >= LOG_LIMIT {
                let drop = lines.len() + 1 - LOG_LIMIT;
                lines.drain(0..drop);
            }
            for line in message.lines() {
                lines.push(format!("{prefix}{line}"));
            }
        }
        self.flush_log();
    }

    unsafe fn flush_log(&self) {
        let hwnd = self.control(LOG);
        if hwnd.is_null() {
            return;
        }
        let text = self.log_lines.borrow().join("\r\n");
        SetWindowTextW(hwnd, wide(&text).as_ptr());
        let end = text.encode_utf16().count();
        SendMessageW(hwnd, EM_SETSEL_RAW, end, end as isize);
        SendMessageW(hwnd, EM_SCROLLCARET_RAW, 0, 0);
    }

    unsafe fn command(&self, id: usize, event: u32) {
        match (id, event) {
            (TAB_DAILY, 0) => self.set_tab(0),
            (TAB_SETTINGS, 0) => self.set_tab(1),
            (id, 0) if id == CHECK_LOGIN || CHECK_TASKS.contains(&id) => {
                if id == CHECK_LOGIN {
                    let checked = !check_state(CHECK_LOGIN);
                    set_check_state(CHECK_LOGIN, checked);
                    InvalidateRect(self.control(CHECK_LOGIN), ptr::null(), 1);
                    self.append_log(if checked {
                        "已勾选“登录”。"
                    } else {
                        "已取消勾选“登录”；运行任务已禁用。"
                    });
                }
                self.set_focus_task(task_index(id).unwrap_or(0));
            }
            (ALL, 0) => {
                set_check_state(CHECK_LOGIN, true);
                InvalidateRect(self.control(CHECK_LOGIN), ptr::null(), 1);
                self.append_log("已全选可执行任务（当前仅“登录”）。");
                self.enable_actions();
            }
            (NONE, 0) => {
                set_check_state(CHECK_LOGIN, false);
                InvalidateRect(self.control(CHECK_LOGIN), ptr::null(), 1);
                self.append_log("已清空任务勾选。");
                self.enable_actions();
            }
            (PATH, EN_CHANGE) => {
                self.set(PORT, "");
                self.reset_devices();
                self.append_log("ADB 路径已更改，请确认后刷新设备列表。");
            }
            (BROWSE, 0) => {
                if let Some(path) = self.choose() {
                    self.set(PATH, &path.to_string_lossy());
                }
            }
            (DEVICES, LBN_SELCHANGE) => {
                InvalidateRect(self.control(DEVICES), ptr::null(), 1);
                if self.pending.borrow().is_some() {
                    self.discard.set(true);
                }
                if let Some(d) = self.selected() {
                    self.set(
                        PORT,
                        &ports::local_port(&d.serial)
                            .map(|p| p.to_string())
                            .unwrap_or_default(),
                    );
                    let hint = match d.state.as_str() {
                        "device" => "可以诊断或运行任务。",
                        "unauthorized" => "设备未授权，请在模拟器里确认调试授权后刷新。",
                        _ => "设备离线或未就绪，请检查后刷新。",
                    };
                    self.append_log(&format!("已选择 {}。{hint}", d.serial));
                }
                self.enable_actions();
            }
            (REFRESH, 0) => self.start(Request::Refresh),
            (CONNECT, 0) => self.start(Request::Connect(self.text(PORT))),
            (DIAGNOSE, 0) => {
                if let Some(d) = self.selected() {
                    self.start(Request::Diagnose(d));
                }
            }
            (LOGIN, 0) => {
                if let Some(d) = self.selected() {
                    if d.state == "device" {
                        self.start(Request::Login(d));
                    }
                }
            }
            (CLEAR, 0) => {
                self.log_lines.borrow_mut().clear();
                self.flush_log();
            }
            _ => {}
        }
    }

    unsafe fn start(&self, request: Request) {
        if self.pending.borrow().is_some() {
            return;
        }
        let login_run = matches!(request, Request::Login(_));
        let start_msg = match &request {
            Request::Refresh => "正在刷新设备列表…".to_string(),
            Request::Connect(port) => format!("正在连接端口 {}…", port.trim()),
            Request::Diagnose(d) => format!("正在诊断 {}…", d.serial),
            Request::Login(d) => {
                format!("运行任务“登录”：{}（最长等待 120 秒）", d.serial)
            }
        };
        if matches!(request, Request::Refresh) {
            self.set(PORT, "");
        }
        if matches!(request, Request::Refresh | Request::Connect(_)) {
            self.reset_devices();
        }
        let path = self.text(PATH);
        let path = path.trim().trim_matches('"');
        if path.is_empty() {
            self.append_log("请先选择本机 adb.exe 的完整路径。");
            self.enable_actions();
            return;
        }
        self.append_log(&start_msg);
        let adb = Adb(Program(path.into()));
        let (send, receive) = mpsc::channel();
        if SetTimer(self.hwnd, TIMER, 40, None) == 0 {
            self.append_log("无法启动状态检查，请重试。");
            return;
        }
        self.discard.set(false);
        self.login_started.set(if login_run {
            Some(Instant::now())
        } else {
            None
        });
        self.login_shown_secs.set(0);
        self.pending.replace(Some(receive));
        self.enable_actions();
        // A dropped receiver discards the result. No HWND or pointer crosses threads.
        if thread::Builder::new()
            .spawn(move || {
                let _ = send.send(request.run(adb));
            })
            .is_err()
        {
            self.poll();
        }
    }

    unsafe fn poll(&self) {
        let outcome = match self.pending.borrow().as_ref().map(Receiver::try_recv) {
            None => return,
            Some(Err(TryRecvError::Empty)) => {
                self.login_progress();
                return;
            }
            Some(Err(TryRecvError::Disconnected)) => Err("后台任务未完成，请重试。".into()),
            Some(Ok(value)) => value,
        };
        KillTimer(self.hwnd, TIMER);
        self.pending.take();
        self.login_started.set(None);
        self.login_shown_secs.set(0);
        if self.discard.get() {
            self.append_log("选择已变化，上一条结果已丢弃。");
        } else {
            match outcome {
                Err(error) => self.append_log(&format!("失败：{error}")),
                Ok(Response::Devices(list, connected)) => self.populate(list, connected),
                Ok(Response::Version(d, v)) if self.selected().as_ref() == Some(&d) => {
                    let hint = if v.api < MIN_API {
                        "系统版本过低，登录需要 Android 10（API 29）或以上。"
                    } else {
                        "连接检查通过。"
                    };
                    self.append_log(&format!(
                        "{} · Android {} · API {} · {hint}",
                        d.serial, v.release, v.api
                    ));
                }
                Ok(Response::Login(d, outcome)) if self.selected().as_ref() == Some(&d) => {
                    self.append_log(&format!(
                        "登录流程完成：已显示 XXL 标题画面 TAP TO START（{}×{}）。",
                        outcome.frame.width, outcome.frame.height
                    ));
                    self.append_log(&format!(
                        "用时 {:.1} 秒，更新确认点击 {} 次；未点击开始，停在此画面。",
                        outcome.elapsed.as_secs_f64(),
                        outcome.update_taps
                    ));
                }
                _ => self.append_log("选择已变化，上一条结果已丢弃。"),
            }
        }
        self.discard.set(false);
        self.enable_actions();
    }

    unsafe fn login_progress(&self) {
        let Some(started) = self.login_started.get() else {
            return;
        };
        let secs = started.elapsed().as_secs();
        let bucket = secs / 5;
        if bucket > self.login_shown_secs.get() {
            self.login_shown_secs.set(bucket);
            self.append_log(&format!(
                "仍在等待 XXL 标题画面…（已等待 {secs} 秒，最长 120 秒）"
            ));
        }
    }

    unsafe fn populate(&self, result: Discovery, connected: bool) {
        let suggestion = result.suggestion();
        if !connected {
            self.set(PORT, &suggestion.map(|p| p.to_string()).unwrap_or_default());
        }
        let Discovery {
            devices: list,
            names,
            failed,
        } = result;
        for device in &list {
            let name = ports::local_port(&device.serial)
                .and_then(|p| names.get(&p))
                .unwrap_or(&device.model);
            let label = wide(&format!(
                "{}   [{}]   {}",
                device.serial, device.state, name
            ));
            if SendMessageW(
                self.control(DEVICES),
                LB_ADDSTRING,
                0,
                label.as_ptr() as isize,
            ) < 0
            {
                self.reset_devices();
                self.append_log("无法显示设备列表，请重新刷新。");
                return;
            }
        }
        let count = list.len();
        self.devices.replace(list);
        if count > 0 {
            ShowWindow(self.control(DEV_EMPTY), SW_HIDE);
        }
        if failed > 0 {
            self.append_log(&format!(
                "已刷新，发现 {count} 台设备；{failed} 个 MuMu 端口未能连接，请检查模拟器后重试。"
            ));
        } else if count == 0 {
            self.append_log(
                "未发现本机设备。请启动 MuMu 实例，或在“设置”中填写端口后点击“连接端口”。",
            );
        } else {
            let action = if connected {
                "端口已连接"
            } else {
                "已刷新"
            };
            self.append_log(&format!("{action}，发现 {count} 台本机设备。"));
            let hint = if !connected && suggestion.is_some() {
                "端口已自动匹配。请选择目标实例后诊断或运行任务。"
            } else {
                "请选择目标实例，端口将随选择更新。"
            };
            self.append_log(hint);
        }
    }
}

fn rect_of(b: B4) -> RECT {
    RECT {
        left: b.x,
        top: b.y,
        right: b.x + b.w,
        bottom: b.y + b.h,
    }
}

unsafe fn accent_bar(hdc: HDC, card_x: i32, title_y: i32) {
    round_box(
        hdc,
        RECT {
            left: card_x + 10,
            top: title_y + 4,
            right: card_x + 14,
            bottom: title_y + 24,
        },
        8,
        Some(ACCENT),
        None,
        0,
    );
}

unsafe fn fill_rect_r(hdc: HDC, rect: RECT, color: u32) {
    let brush = CreateSolidBrush(color);
    if !brush.is_null() {
        let _ = FillRect(hdc, &rect, brush);
        DeleteObject(brush);
    }
}

unsafe fn round_box(
    hdc: HDC,
    rect: RECT,
    diameter: i32,
    fill: Option<u32>,
    border: Option<u32>,
    border_width: i32,
) {
    let brush: HGDIOBJ = match fill {
        Some(color) => CreateSolidBrush(color),
        None => GetStockObject(HOLLOW_BRUSH),
    };
    let pen: HGDIOBJ = match border {
        Some(color) => CreatePen(PS_SOLID, border_width.max(1), color),
        None => GetStockObject(NULL_PEN),
    };
    let old_brush = SelectObject(hdc, brush);
    let old_pen = SelectObject(hdc, pen);
    RoundRect(
        hdc,
        rect.left,
        rect.top,
        rect.right,
        rect.bottom,
        diameter,
        diameter,
    );
    SelectObject(hdc, old_brush);
    SelectObject(hdc, old_pen);
    if fill.is_some() {
        DeleteObject(brush);
    }
    if border.is_some() {
        DeleteObject(pen);
    }
}

unsafe fn draw_line(hdc: HDC, x1: i32, y1: i32, x2: i32, y2: i32, color: u32, width: i32) {
    let pen = CreatePen(PS_SOLID, width.max(1), color);
    if pen.is_null() {
        return;
    }
    let old = SelectObject(hdc, pen);
    MoveToEx(hdc, x1, y1, ptr::null_mut());
    let _ = LineTo(hdc, x2, y2);
    SelectObject(hdc, old);
    DeleteObject(pen);
}

unsafe fn polyline(hdc: HDC, points: &[(i32, i32)], color: u32, width: i32) {
    if points.len() < 2 {
        return;
    }
    let pen = CreatePen(PS_SOLID, width.max(1), color);
    if pen.is_null() {
        return;
    }
    let old = SelectObject(hdc, pen);
    MoveToEx(hdc, points[0].0, points[0].1, ptr::null_mut());
    for p in &points[1..] {
        let _ = LineTo(hdc, p.0, p.1);
    }
    SelectObject(hdc, old);
    DeleteObject(pen);
}

unsafe fn draw_text(hdc: HDC, text: &str, mut rect: RECT, color: u32, font: HFONT, flags: u32) {
    if text.is_empty() {
        return;
    }
    let mut buf: Vec<u16> = text.encode_utf16().collect();
    buf.push(0);
    SetBkMode(hdc, TRANSPARENT as i32);
    SetTextColor(hdc, color);
    let old = SelectObject(hdc, font);
    DrawTextW(
        hdc,
        buf.as_mut_ptr(),
        (buf.len() - 1) as i32,
        &mut rect,
        flags | DT_NOPREFIX,
    );
    SelectObject(hdc, old);
}

unsafe fn text_width(hdc: HDC, text: &str, font: HFONT) -> i32 {
    if text.is_empty() {
        return 0;
    }
    let mut buf: Vec<u16> = text.encode_utf16().collect();
    buf.push(0);
    let old = SelectObject(hdc, font);
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    DrawTextW(
        hdc,
        buf.as_mut_ptr(),
        (buf.len() - 1) as i32,
        &mut rect,
        DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX,
    );
    SelectObject(hdc, old);
    (rect.right - rect.left).max(0)
}

unsafe fn list_item_text(hwnd: HWND, index: u32) -> String {
    let len = SendMessageW(hwnd, LB_GETTEXTLEN, index as usize, 0);
    if len < 0 {
        return String::new();
    }
    let mut buf = vec![0u16; len as usize + 1];
    SendMessageW(hwnd, LB_GETTEXT, index as usize, buf.as_mut_ptr() as isize);
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..n])
}

unsafe extern "system" fn button_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == BM_GETCHECK {
        let id = GetDlgCtrlID(hwnd) as usize;
        return if check_state(id) {
            BST_CHECKED as LRESULT
        } else {
            BST_UNCHECKED as LRESULT
        };
    }
    if msg == BM_SETCHECK {
        let id = GetDlgCtrlID(hwnd) as usize;
        set_check_state(id, wp == BST_CHECKED as WPARAM);
        let _ = InvalidateRect(hwnd, ptr::null(), 1);
        return 0;
    }
    let old = OLD_PROCS
        .with(|m| m.borrow().get(&(hwnd as isize)).copied())
        .unwrap_or(0);
    if old != 0 {
        let prev: WNDPROC = Some(mem::transmute::<
            isize,
            unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
        >(old));
        CallWindowProcW(prev, hwnd, msg, wp, lp)
    } else {
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
