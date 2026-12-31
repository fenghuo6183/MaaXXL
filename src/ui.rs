//! Win32 UI. Only the window thread owns controls and preview pixels.
//! Workers receive a copy of the selected device and return data over a channel.
#[cfg(not(target_arch = "x86_64"))]
compile_error!("MaaXXL requires a Windows x64 target.");

use maa_xxl::adb::{find_adb, Adb, Device, Frame, Program, Version, MIN_API};
use maa_xxl::inspect::{open_png, InspectionRow, Profile};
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
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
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
const CAPTURE: usize = 105;
const CLEAR: usize = 106;
const ZOOM: usize = 107;
const DEVICES: usize = 108;
const STATUS: usize = 109;
const PREVIEW: usize = 110;
const BROWSE: usize = 111;
const HEADER: usize = 112;
const HINT: usize = 113;
const PATH_LABEL: usize = 114;
const PORT_LABEL: usize = 115;
const OPEN_PNG: usize = 116;
const LOAD_PROFILE: usize = 117;
const UNLOAD: usize = 118;
const EXAMPLE_HANS: usize = 119;
const PROFILE: usize = 120;
const RESULT: usize = 121;
const RESULT_TITLE: usize = 122;
const EXAMPLE_HANT: usize = 123;
const SOURCE: usize = 124;
const ROWS: usize = 125;
const ROW_HINT: usize = 126;
const REPORT_TITLE: usize = 127;
const LOGIN: usize = 128;
const TAB_DAILY: usize = 129;
const TAB_TOOLS: usize = 130;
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
const TASKS_TITLE: usize = 143;
const TASK_NOTE: usize = 144;
const PANEL_TITLE: usize = 145;
const PANEL_DESC: usize = 146;
const DEV_LABEL: usize = 147;
const SETTINGS_TITLE: usize = 148;
const SETTINGS_BODY: usize = 149;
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
const ROW_HELP: &str = "选行定位   ↑ ↓ 切换   Esc 取消";
const CLIPPED_HELP: &str = "虚线处已裁切 · 点“适应窗口”看全图";
const OUTLINE_PAD: i32 = 4;
// Static control styles (not exported by WindowsAndMessaging).
const SS_NOPREFIX: u32 = 0x0080;
const SS_ENDELLIPSIS: u32 = 0x4000;
const SS_RIGHT: u32 = 0x0002;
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

const fn rgb(r: u32, g: u32, b: u32) -> u32 {
    r | (g << 8) | (b << 16)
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

struct OfflineGeometry {
    open: B4,
    load: B4,
    unload: B4,
    hans: B4,
    hant: B4,
    zoom: B4,
    clear: B4,
    left: B4,
    right: B4,
    result_title_y: i32,
    profile_y: i32,
    results_top: i32,
    results_height: i32,
    source_y: i32,
    preview: B4,
}

struct DailyGeometry {
    lx: i32,
    lw: i32,
    tasks_title_y: i32,
    rows_y: i32,
    row_h: i32,
    row_step: i32,
    all_y: i32,
    note_y: i32,
    mx: i32,
    mw: i32,
    panel_title_y: i32,
    panel_desc_y: i32,
    dev_label_y: i32,
    dev_box: B4,
    path_box: B4,
    browse: B4,
    port_box: B4,
    connect: B4,
    refresh: B4,
    status_panel: B4,
    done_y: i32,
    login: B4,
}

struct ToolsGeometry {
    row1_y: i32,
    zoom: B4,
    clear: B4,
    path_box: B4,
    browse: B4,
    port_box: B4,
    connect: B4,
    refresh: B4,
    diagnose: B4,
    capture: B4,
    left: B4,
    result_title_y: i32,
    profile_y: i32,
    dev_label_y: i32,
    dev_box: B4,
    results_top: i32,
    results_height: i32,
    right: B4,
    source_y: i32,
    preview: B4,
}

struct SettingsGeometry {
    card: B4,
    col_w: i32,
    sx: i32,
    path_box: B4,
    browse: B4,
    port_box: B4,
    connect: B4,
    refresh: B4,
    diagnose: B4,
}

fn offline_geometry(w: i32, h: i32) -> OfflineGeometry {
    let toolbar_y = 78;
    let open = B4 {
        x: 24,
        y: toolbar_y,
        w: 118,
        h: 36,
    };
    let load = B4 {
        x: open.right() + 8,
        y: toolbar_y,
        w: 118,
        h: 36,
    };
    let unload = B4 {
        x: load.right() + 8,
        y: toolbar_y,
        w: 104,
        h: 36,
    };
    let hans = B4 {
        x: unload.right() + 8,
        y: toolbar_y,
        w: 96,
        h: 36,
    };
    let hant = B4 {
        x: hans.right() + 8,
        y: toolbar_y,
        w: 96,
        h: 36,
    };
    let clear = B4 {
        x: w - 24 - 80,
        y: toolbar_y,
        w: 80,
        h: 36,
    };
    let zoom = B4 {
        x: clear.x - 8 - 104,
        y: toolbar_y,
        w: 104,
        h: 36,
    };
    let top = 130;
    let bottom = h - 64;
    let gap = 18;
    let lw = (((w - 48 - gap) as f64) * 0.36).round() as i32;
    let lw = lw.clamp(330, 430);
    let left = B4 {
        x: 24,
        y: top,
        w: lw,
        h: (bottom - top).max(180),
    };
    let right = B4 {
        x: left.right() + gap,
        y: top,
        w: (w - 24 - left.right() - gap).max(320),
        h: left.h,
    };
    let result_title_y = left.y + 18;
    let profile_y = left.y + 50;
    let results_top = left.y + 82;
    let results_height = (left.bottom() - results_top - 14).max(80);
    let source_y = right.y + 18;
    let preview = B4 {
        x: right.x + 14,
        y: right.y + 52,
        w: (right.w - 28).max(100),
        h: (right.h - 66).max(100),
    };
    OfflineGeometry {
        open,
        load,
        unload,
        hans,
        hant,
        zoom,
        clear,
        left,
        right,
        result_title_y,
        profile_y,
        results_top,
        results_height,
        source_y,
        preview,
    }
}

fn daily_geometry(w: i32, h: i32) -> DailyGeometry {
    let top = 70;
    let bottom = h - 22;
    let lx = 24;
    let lw = 286;
    let tasks_title_y = top + 18;
    let rows_y = top + 56;
    let row_step = ((bottom - 14 - 32 - 40 - 24 - rows_y) / 8).clamp(30, 44);
    let row_h = (row_step - 4).max(26);
    let all_y = rows_y + 8 * row_step + 2;
    let note_y = all_y + 46;
    let mx = lx + lw + 18;
    let mw = (w - 24 - mx).max(400);
    let panel_title_y = top + 16;
    let panel_desc_y = top + 46;
    let dev_label_y = top + 104;
    let dev_box = B4 {
        x: mx + 18,
        y: top + 128,
        w: mw - 36,
        h: 88,
    };
    let row_y = dev_box.bottom() + 10;
    let cluster_w = 66 + 8 + 84 + 8 + 88 + 8 + 70;
    let cluster_x = mx + mw - 18 - cluster_w;
    let path_x = mx + 112;
    let browse_x = mx + mw - 18 - 92;
    let path_box = B4 {
        x: path_x,
        y: row_y,
        w: (browse_x - 8 - path_x).max(80),
        h: 36,
    };
    let browse = B4 {
        x: path_box.right() + 8,
        y: row_y - 1,
        w: 92,
        h: 38,
    };
    let port_box = B4 {
        x: cluster_x + 66 + 8,
        y: row_y + 46,
        w: 84,
        h: 36,
    };
    let connect = B4 {
        x: port_box.right() + 8,
        y: port_box.y - 1,
        w: 88,
        h: 38,
    };
    let refresh = B4 {
        x: connect.right() + 8,
        y: port_box.y - 1,
        w: 70,
        h: 38,
    };
    let login_h = 44;
    let login = B4 {
        x: mx + mw - 18 - 168,
        y: bottom - 16 - login_h,
        w: 168,
        h: login_h,
    };
    let status_top = port_box.bottom() + 12;
    let status_panel = B4 {
        x: mx + 18,
        y: status_top,
        w: mw - 36,
        h: (login.y - 14 - status_top).max(44),
    };
    let done_y = login.y + (login_h - 26) / 2;
    DailyGeometry {
        lx,
        lw,
        tasks_title_y,
        rows_y,
        row_h,
        row_step,
        all_y,
        note_y,
        mx,
        mw,
        panel_title_y,
        panel_desc_y,
        dev_label_y,
        dev_box,
        path_box,
        browse,
        port_box,
        connect,
        refresh,
        status_panel,
        done_y,
        login,
    }
}

fn tools_geometry(w: i32, h: i32) -> ToolsGeometry {
    let toolbar_top = 74;
    let row1_y = toolbar_top + 10;
    let zoom = B4 {
        x: w - 24 - 104,
        y: row1_y,
        w: 104,
        h: 36,
    };
    let clear = B4 {
        x: zoom.x - 8 - 80,
        y: row1_y,
        w: 80,
        h: 36,
    };
    let row2_y = row1_y + 46;
    let cluster_w = 66 + 8 + 84 + 8 + 88 + 8 + 70 + 8 + 66 + 8 + 68;
    let cluster_x = w - 40 - cluster_w;
    let path_box = B4 {
        x: 40 + 66 + 8,
        y: row2_y,
        w: (cluster_x - 18 - 80 - 8 - (40 + 66 + 8)).max(80),
        h: 36,
    };
    let browse = B4 {
        x: path_box.right() + 8,
        y: row2_y - 1,
        w: 80,
        h: 38,
    };
    let port_box = B4 {
        x: cluster_x + 66 + 8,
        y: row2_y,
        w: 84,
        h: 36,
    };
    let connect = B4 {
        x: port_box.right() + 8,
        y: row2_y - 1,
        w: 88,
        h: 38,
    };
    let refresh = B4 {
        x: connect.right() + 8,
        y: row2_y - 1,
        w: 70,
        h: 38,
    };
    let diagnose = B4 {
        x: refresh.right() + 8,
        y: row2_y - 1,
        w: 66,
        h: 38,
    };
    let capture = B4 {
        x: diagnose.right() + 8,
        y: row2_y - 1,
        w: 68,
        h: 38,
    };
    let top = 214;
    let bottom = h - 22;
    let gap = 18;
    let lw = (((w - 48 - gap) as f64) * 0.36).round() as i32;
    let lw = lw.clamp(340, 430);
    let left = B4 {
        x: 24,
        y: top,
        w: lw,
        h: (bottom - top).max(220),
    };
    let right = B4 {
        x: left.right() + gap,
        y: top,
        w: (w - 24 - left.right() - gap).max(320),
        h: left.h,
    };
    let result_title_y = left.y + 16;
    let profile_y = left.y + 46;
    let dev_label_y = left.y + 76;
    let dev_box = B4 {
        x: left.x + 14,
        y: left.y + 100,
        w: left.w - 28,
        h: 88,
    };
    let results_top = left.y + 202;
    let results_height = (left.bottom() - results_top - 12).max(100);
    let source_y = right.y + 16;
    let preview = B4 {
        x: right.x + 14,
        y: right.y + 48,
        w: (right.w - 28).max(100),
        h: (right.h - 62).max(100),
    };
    ToolsGeometry {
        row1_y,
        zoom,
        clear,
        path_box,
        browse,
        port_box,
        connect,
        refresh,
        diagnose,
        capture,
        left,
        result_title_y,
        profile_y,
        dev_label_y,
        dev_box,
        results_top,
        results_height,
        right,
        source_y,
        preview,
    }
}

fn settings_geometry(w: i32, h: i32) -> SettingsGeometry {
    let top = 78;
    let bottom = h - 22;
    let card = B4 {
        x: 24,
        y: top,
        w: w - 48,
        h: (bottom - top).max(240),
    };
    let col_w = (((card.w) as f64) * 0.32).round() as i32;
    let col_w = col_w.clamp(250, 360);
    let sx = card.x + col_w + 32;
    let right = card.right() - 24;
    let path_box = B4 {
        x: sx + 84,
        y: card.y + 104,
        w: (right - sx - 84 - 8 - 88).max(120),
        h: 38,
    };
    let browse = B4 {
        x: path_box.right() + 8,
        y: path_box.y - 1,
        w: 88,
        h: 40,
    };
    let port_box = B4 {
        x: sx + 84,
        y: path_box.bottom() + 14,
        w: 96,
        h: 38,
    };
    let connect = B4 {
        x: port_box.right() + 8,
        y: port_box.y - 1,
        w: 92,
        h: 40,
    };
    let refresh = B4 {
        x: connect.right() + 8,
        y: port_box.y - 1,
        w: 72,
        h: 40,
    };
    let diagnose = B4 {
        x: refresh.right() + 8,
        y: port_box.y - 1,
        w: 70,
        h: 40,
    };
    SettingsGeometry {
        card,
        col_w,
        sx,
        path_box,
        browse,
        port_box,
        connect,
        refresh,
        diagnose,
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
    Open(PathBuf, Option<PathBuf>),
    Load(PathBuf),
    Refresh,
    Connect(String),
    Diagnose(Device),
    Capture(Device),
    Login(Device),
}
enum Response {
    Offline(Frame, String, Option<Result<Box<Profile>, String>>),
    Loaded(Box<Profile>),
    Devices(Discovery, bool),
    Version(Device, Version),
    Image(Device, Frame),
    Login(Device, LoginOutcome),
}
type Outcome = Result<Response, String>;

impl Request {
    fn run(self, adb: Adb<Program>) -> Outcome {
        match self {
            Self::Open(path, profile) => {
                // A template failure must not discard a valid preview.
                let image = open_png(&path)?;
                let name = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let loaded = profile.map(|p| Profile::load(&p).map(Box::new));
                Ok(Response::Offline(image, name, loaded))
            }
            Self::Load(path) => Ok(Response::Loaded(Box::new(Profile::load(&path)?))),
            Self::Refresh => Ok(Response::Devices(ports::refresh(&adb)?, false)),
            Self::Connect(port) => Ok(Response::Devices(ports::connect(&adb, &port)?, true)),
            Self::Diagnose(device) => {
                let version = adb.diagnose(&device)?;
                Ok(Response::Version(device, version))
            }
            Self::Capture(device) => {
                let frame = adb.capture(&device)?;
                Ok(Response::Image(device, frame))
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
    offline: bool,
    tab: Cell<u8>,
    from_device: Cell<bool>,
    profile: RefCell<Option<Box<Profile>>>,
    devices: RefCell<Vec<Device>>,
    image: RefCell<Option<Frame>>,
    rows: RefCell<Vec<InspectionRow>>,
    fit: Cell<bool>,
    pending: RefCell<Option<Receiver<Outcome>>>,
    discard: Cell<bool>,
    login_started: Cell<Option<Instant>>,
    login_shown_secs: Cell<u64>,
}

pub fn run() -> Result<(), String> {
    // SAFETY: The class names live for the process lifetime. The address of app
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
        let preview = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(preview_proc),
            hbrBackground: ptr::null_mut(),
            lpszClassName: w!("MaaXXLPreview"),
            ..main
        };
        if RegisterClassW(&main) == 0 || RegisterClassW(&preview) == 0 {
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
        let mut args = std::env::args_os().skip(1);
        let mode = args.next();
        let demo = mode.as_deref() == Some(std::ffi::OsStr::new("--demo"));
        let offline = demo || mode.as_deref() == Some(std::ffi::OsStr::new("--offline"));
        let app = App {
            hwnd,
            fonts: Fonts::new(),
            offline,
            tab: Cell::new(0),
            from_device: Cell::new(false),
            profile: RefCell::default(),
            devices: RefCell::default(),
            image: RefCell::default(),
            rows: RefCell::default(),
            fit: Cell::new(true),
            pending: RefCell::default(),
            discard: Cell::new(false),
            login_started: Cell::new(None),
            login_shown_secs: Cell::new(0),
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
        if demo {
            app.example("zh-Hans");
        } else if offline {
            app.set(
                STATUS,
                "离线模式 · 打开本机 PNG 和模板，或点击“简中示例”“繁中示例”。",
            );
            if let Some(png) = args.next() {
                app.start(Request::Open(png.into(), args.next().map(PathBuf::from)));
            }
        } else if ports::is_mumu(std::path::Path::new(&app.text(PATH))) {
            app.start(Request::Refresh);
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
                if msg.wParam == 0x1b && app.selected_rect().is_some() {
                    SendMessageW(app.control(ROWS), LB_SETCURSEL, usize::MAX, 0);
                    app.redraw_preview();
                    continue;
                }
                if msg.wParam == VK_TAB as usize {
                    // Multiline EDIT controls claim Tab even when read-only.
                    if msg.hwnd == app.control(RESULT) || msg.hwnd == app.control(STATUS) {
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
        min.x = 980;
        min.y = 640;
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
                app.update_row_hint();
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

unsafe extern "system" fn preview_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg != WM_PAINT && msg != WM_PRINTCLIENT {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    let mut paint = mem::zeroed::<PAINTSTRUCT>();
    let hdc = if msg == WM_PAINT {
        BeginPaint(hwnd, &mut paint)
    } else {
        wp as HDC
    };
    let mut rect = mem::zeroed::<RECT>();
    GetClientRect(hwnd, &mut rect);
    let brush = CreateSolidBrush(0x00FBF8F5);
    FillRect(hdc, &rect, brush);
    DeleteObject(brush);
    let data = GetWindowLongPtrW(GetParent(hwnd), GWLP_USERDATA);
    if let Some(app) = (data as *const App).as_ref() {
        if let Some(frame) = app.image.borrow().as_ref() {
            paint_frame(hdc, &rect, frame, app.fit.get(), app.selected_rect());
        } else {
            SetBkMode(hdc, TRANSPARENT as i32);
            SetTextColor(hdc, 0x00826E5D);
            let previous = SelectObject(
                hdc,
                SendMessageW(app.control(REFRESH), WM_GETFONT, 0, 0) as HGDIOBJ,
            );
            DrawTextW(
                hdc,
                if app.offline {
                    w!("打开 PNG 或选择中文示例")
                } else {
                    w!("打开 PNG、选择中文示例或读取设备截图")
                },
                -1,
                &mut rect,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
            SelectObject(hdc, previous);
        }
    }
    if msg == WM_PAINT {
        EndPaint(hwnd, &paint);
    }
    0
}

fn clipped_axes(view: &RECT, fit: bool, [_, _, w, h]: [u32; 4]) -> (bool, bool) {
    // Fit mode always reserves a 12 px margin. At 1:1 both strokes need room.
    (
        !fit && w as i32 + 2 * OUTLINE_PAD > view.right,
        !fit && h as i32 + 2 * OUTLINE_PAD > view.bottom,
    )
}

unsafe fn paint_frame(hdc: HDC, rect: &RECT, frame: &Frame, fit: bool, selected: Option<[u32; 4]>) {
    let scale = if fit {
        ((rect.right - 24).max(1) as f64 / frame.width as f64)
            .min((rect.bottom - 24).max(1) as f64 / frame.height as f64)
            .min(1.0)
    } else {
        1.0
    };
    let width = ((frame.width as f64 * scale).round() as i32).max(1);
    let height = ((frame.height as f64 * scale).round() as i32).max(1);
    let mut left = (rect.right - width) / 2;
    let mut top = (rect.bottom - height) / 2;
    // Use the rounded destination size passed to StretchDIBits on each axis.
    // Round the true edges outwards before accounting for viewport clipping.
    let outline = selected.map(|[x, y, w, h]| {
        let project = |start: u32, len: u32, src: u32, dest: i32, view: i32, offset: &mut i32| {
            let start = start as u64;
            let a = (start * dest as u64 / src as u64) as i32;
            let b = ((start + len as u64) * dest as u64).div_ceil(src as u64) as i32;
            if !fit && dest + 2 * OUTLINE_PAD > view {
                // Keep the target in view while avoiding unnecessary blank margins.
                *offset = ((view - a - b) / 2).clamp(view - dest - OUTLINE_PAD, OUTLINE_PAD);
            }
            (*offset + a, *offset + b)
        };
        let (left, right) = project(x, w, frame.width, width, rect.right, &mut left);
        let (top, bottom) = project(y, h, frame.height, height, rect.bottom, &mut top);
        let (clip_x, clip_y) = clipped_axes(rect, fit, [x, y, w, h]);
        // Only the outline moves to the visible edge. Keep the bitmap at 1:1.
        let bounds = RECT {
            left: left.max(OUTLINE_PAD),
            top: top.max(OUTLINE_PAD),
            right: right.min(rect.right - OUTLINE_PAD),
            bottom: bottom.min(rect.bottom - OUTLINE_PAD),
        };
        (bounds, clip_x, clip_y)
    });
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: frame.width as i32,
            biHeight: -(frame.height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..mem::zeroed()
        },
        bmiColors: [mem::zeroed()],
    };
    // The default monochrome stretch mode ANDs neighboring pixels and erases
    // thin strokes, especially when a portrait screen is scaled down.
    SetStretchBltMode(hdc, HALFTONE);
    SetBrushOrgEx(hdc, 0, 0, ptr::null_mut());
    StretchDIBits(
        hdc,
        left,
        top,
        width,
        height,
        0,
        0,
        frame.width as i32,
        frame.height as i32,
        frame.bgra.as_ptr().cast(),
        &info,
        DIB_RGB_COLORS,
        SRCCOPY,
    );
    if let Some((bounds, clip_x, clip_y)) = outline {
        paint_outline(hdc, bounds, clip_x, clip_y);
    }
}

unsafe fn paint_outline(hdc: HDC, bounds: RECT, clip_x: bool, clip_y: bool) {
    // COLORREF uses BGR byte order. Keep a solid dark backing on busy images.
    let cyan = CreateSolidBrush(0x00FFE500);
    let dark = CreateSolidBrush(0x003E2614);
    let mut outer = bounds;
    for brush in [cyan, dark] {
        for _ in 0..2 {
            InflateRect(&mut outer, 1, 1);
            FrameRect(hdc, &outer, brush);
        }
    }
    // Break only the artificial edges, leaving actual button boundaries solid.
    const DASH: i32 = 8;
    const GAP: i32 = 6;
    let gaps = |start: i32, end: i32| {
        let inset = ((end - start - GAP) / 2).clamp(0, DASH);
        (start + inset..end)
            .step_by((DASH + GAP) as usize)
            .map(move |pos| (pos, GAP.min(end - pos)))
    };
    let gap = |left, top, width, height| {
        let r = RECT {
            left,
            top,
            right: left + width,
            bottom: top + height,
        };
        FillRect(hdc, &r, dark);
    };
    if clip_x {
        for (y, len) in gaps(bounds.top, bounds.bottom) {
            gap(bounds.left - 2, y, 2, len);
            gap(bounds.right, y, 2, len);
        }
    }
    if clip_y {
        for (x, len) in gaps(bounds.left, bounds.right) {
            gap(x, bounds.top - 2, len, 2);
            gap(x, bounds.bottom, len, 2);
        }
    }
    DeleteObject(cyan);
    DeleteObject(dark);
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
        let items = [
            (HEADER, w!("STATIC"), "MaaXXL", 0),
            (HINT, w!("STATIC"), "本机 MuMu 自动化 · 登录已实现", SS_RIGHT | SS_NOPREFIX),
            (TAB_DAILY, w!("BUTTON"), "● 日常", button),
            (TAB_TOOLS, w!("BUTTON"), "识别", button),
            (TAB_SETTINGS, w!("BUTTON"), "设置", button),
            (TASKS_TITLE, w!("STATIC"), "任务列表", 0),
            (CHECK_LOGIN, w!("BUTTON"), "登录", WS_TABSTOP | BS_OWNERDRAW_RAW),
            (CHECK_GUILD, w!("BUTTON"), "公会 · 待开发", WS_TABSTOP | BS_OWNERDRAW_RAW),
            (CHECK_PET, w!("BUTTON"), "培欲 · 待开发", WS_TABSTOP | BS_OWNERDRAW_RAW),
            (CHECK_SORTIE, w!("BUTTON"), "出击 · 待开发", WS_TABSTOP | BS_OWNERDRAW_RAW),
            (CHECK_WORK, w!("BUTTON"), "打工 · 待开发", WS_TABSTOP | BS_OWNERDRAW_RAW),
            (CHECK_SUMMON, w!("BUTTON"), "召唤 · 待开发", WS_TABSTOP | BS_OWNERDRAW_RAW),
            (CHECK_QUEST, w!("BUTTON"), "任务 · 待开发", WS_TABSTOP | BS_OWNERDRAW_RAW),
            (CHECK_MARKET, w!("BUTTON"), "市集 · 待开发", WS_TABSTOP | BS_OWNERDRAW_RAW),
            (ALL, w!("BUTTON"), "全选", button),
            (NONE, w!("BUTTON"), "清空", button),
            (TASK_NOTE, w!("STATIC"), "当前仅“登录”可执行；\r\n其他模块接入真实流程后开放。", SS_NOPREFIX),
            (PANEL_TITLE, w!("STATIC"), "任务设置", 0),
            (PANEL_DESC, w!("STATIC"), "打开 XXL → 等待开场动画；若出现更新确认，\r\n点击确认后停在 TAP TO START，不点开始。", SS_NOPREFIX),
            (DEV_LABEL, w!("STATIC"), "执行设备", 0),
            (DONE_LABEL, w!("STATIC"), "完成后：停在标题画面", SS_NOPREFIX),
            (SETTINGS_TITLE, w!("STATIC"), "连接设置", 0),
            (SETTINGS_BODY, w!("STATIC"), "MaaXXL 通过本机 MuMu 自带的 ADB 连接模拟器。\r\n\r\nADB 路径\r\n在模拟器安装目录中选择 adb.exe。\r\n\r\n本机端口\r\n默认留空，自动匹配正在运行的实例；多开时可手动填写。\r\n\r\n当前版本仅“登录”模块可执行，其余模块待开发。识别功能始终只读。", SS_NOPREFIX),
            (PATH_LABEL, w!("STATIC"), "ADB 路径", 0),
            (PATH, w!("EDIT"), "", edit),
            (BROWSE, w!("BUTTON"), "浏览…", button),
            (PORT_LABEL, w!("STATIC"), "本机端口", 0),
            (PORT, w!("EDIT"), "", edit),
            (CONNECT, w!("BUTTON"), "连接端口", button),
            (REFRESH, w!("BUTTON"), "刷新", button),
            (DEVICES, w!("LISTBOX"), "", list),
            (DIAGNOSE, w!("BUTTON"), "诊断", button),
            (CAPTURE, w!("BUTTON"), "截图", button),
            (LOGIN, w!("BUTTON"), "开始执行", button),
            (ZOOM, w!("BUTTON"), "原始尺寸", button),
            (CLEAR, w!("BUTTON"), "清空", button),
            (OPEN_PNG, w!("BUTTON"), "打开 PNG…", button),
            (LOAD_PROFILE, w!("BUTTON"), "加载模板…", button),
            (UNLOAD, w!("BUTTON"), "移除模板", button),
            (EXAMPLE_HANS, w!("BUTTON"), "简中示例", button),
            (EXAMPLE_HANT, w!("BUTTON"), "繁中示例", button),
            (PROFILE, w!("STATIC"), "未加载模板", SS_NOPREFIX | SS_ENDELLIPSIS),
            (RESULT_TITLE, w!("STATIC"), "识别结果", 0),
            (ROW_HINT, w!("STATIC"), ROW_HELP, 0),
            (ROWS, w!("LISTBOX"), "", list),
            (REPORT_TITLE, w!("STATIC"), "完整报告 · 可选中文本复制", 0),
            (
                RESULT,
                w!("EDIT"),
                "等待画面",
                (ES_READONLY | ES_MULTILINE | ES_AUTOVSCROLL) as u32 | WS_VSCROLL | WS_TABSTOP,
            ),
            (
                SOURCE,
                w!("STATIC"),
                "尚未载入画面",
                SS_NOPREFIX | SS_ENDELLIPSIS,
            ),
            (PREVIEW, w!("MaaXXLPreview"), "", 0),
            (STATUS, w!("EDIT"), "", (ES_READONLY | ES_MULTILINE) as u32),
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
                TASKS_TITLE | PANEL_TITLE | SETTINGS_TITLE | RESULT_TITLE => self.fonts.section,
                PANEL_DESC => self.fonts.regular,
                HINT | TASK_NOTE | PROFILE | ROW_HINT | REPORT_TITLE | SOURCE | DONE_LABEL
                | SETTINGS_BODY => self.fonts.small,
                PATH_LABEL | PORT_LABEL | DEV_LABEL => self.fonts.small_bold,
                _ => self.fonts.regular,
            };
            SendMessageW(child, WM_SETFONT, handle as usize, 0);
            if class == w!("BUTTON") {
                self.attach_widget(child, id);
            }
            if id == DEVICES || id == ROWS {
                SendMessageW(
                    child,
                    LB_SETITEMHEIGHT,
                    0,
                    if id == DEVICES { 38 } else { 32 },
                );
            }
            if matches!(id, PATH | PORT | RESULT | STATUS) {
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
        for id in CHECK_TASKS {
            EnableWindow(self.control(id), 0);
        }
        if self.offline {
            self.set(HINT, "离线 · 不连接设备");
        } else if let Some(path) = find_adb() {
            self.set(PATH, &path.to_string_lossy());
        }
        self.set(
            STATUS,
            "确认 ADB 路径后点击“刷新”。列表为空时，请启动模拟器并填写它显示的本机端口。",
        );
        self.enable_actions();
        Ok(())
    }

    unsafe fn show(&self, id: usize, visible: bool) {
        ShowWindow(self.control(id), if visible { SW_SHOWNA } else { SW_HIDE });
    }

    unsafe fn apply_visibility(&self) {
        let mut visible = [false; 150];
        if self.offline {
            for id in [
                HEADER,
                HINT,
                OPEN_PNG,
                LOAD_PROFILE,
                UNLOAD,
                EXAMPLE_HANS,
                EXAMPLE_HANT,
                PROFILE,
                RESULT_TITLE,
                ROW_HINT,
                ROWS,
                REPORT_TITLE,
                RESULT,
                SOURCE,
                PREVIEW,
                ZOOM,
                CLEAR,
                STATUS,
            ] {
                visible[id] = true;
            }
        } else {
            for id in [HEADER, HINT, TAB_DAILY, TAB_TOOLS, TAB_SETTINGS, STATUS] {
                visible[id] = true;
            }
            match self.tab.get() {
                1 => {
                    for id in [
                        OPEN_PNG,
                        LOAD_PROFILE,
                        UNLOAD,
                        EXAMPLE_HANS,
                        EXAMPLE_HANT,
                        PATH_LABEL,
                        PATH,
                        BROWSE,
                        PORT_LABEL,
                        PORT,
                        CONNECT,
                        REFRESH,
                        DIAGNOSE,
                        DEV_LABEL,
                        DEVICES,
                        CAPTURE,
                        ZOOM,
                        CLEAR,
                        PROFILE,
                        RESULT_TITLE,
                        ROW_HINT,
                        ROWS,
                        REPORT_TITLE,
                        RESULT,
                        SOURCE,
                        PREVIEW,
                    ] {
                        visible[id] = true;
                    }
                }
                2 => {
                    for id in [
                        SETTINGS_TITLE,
                        SETTINGS_BODY,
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
                _ => {
                    for id in [
                        TASKS_TITLE,
                        CHECK_LOGIN,
                        CHECK_GUILD,
                        CHECK_PET,
                        CHECK_SORTIE,
                        CHECK_WORK,
                        CHECK_SUMMON,
                        CHECK_QUEST,
                        CHECK_MARKET,
                        ALL,
                        NONE,
                        TASK_NOTE,
                        PANEL_TITLE,
                        PANEL_DESC,
                        DEV_LABEL,
                        DEVICES,
                        PATH_LABEL,
                        PATH,
                        BROWSE,
                        PORT_LABEL,
                        PORT,
                        CONNECT,
                        REFRESH,
                        DONE_LABEL,
                        LOGIN,
                    ] {
                        visible[id] = true;
                    }
                }
            }
        }
        for (id, &on) in visible.iter().enumerate().skip(100) {
            self.show(id, on);
        }
    }

    unsafe fn set_tab(&self, tab: u8) {
        if self.offline || self.tab.get() == tab {
            return;
        }
        self.tab.set(tab);
        self.set(TAB_DAILY, if tab == 0 { "● 日常" } else { "日常" });
        self.set(TAB_TOOLS, if tab == 1 { "● 识别" } else { "识别" });
        self.set(TAB_SETTINGS, if tab == 2 { "● 设置" } else { "设置" });
        self.set(
            HINT,
            match tab {
                0 => "本机 MuMu 自动化 · 登录已实现",
                1 => "识别只读 · 不操作游戏",
                _ => "连接与执行偏好",
            },
        );
        self.layout();
        self.enable_actions();
        self.redraw_preview();
    }

    unsafe fn layout(&self) {
        let mut rect = mem::zeroed::<RECT>();
        GetClientRect(self.hwnd, &mut rect);
        let w = rect.right.max(860);
        let h = rect.bottom.max(560);
        self.apply_visibility();
        if self.offline {
            self.layout_offline(w, h);
        } else {
            match self.tab.get() {
                1 => self.layout_tools(w, h),
                2 => self.layout_settings(w, h),
                _ => self.layout_daily(w, h),
            }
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
                y: 16,
                w: 150,
                h: 40,
            },
        );
        self.place(
            HINT,
            B4 {
                x: w - 360,
                y: 26,
                w: 334,
                h: 24,
            },
        );
        if !self.offline {
            self.place(
                TAB_DAILY,
                B4 {
                    x: 204,
                    y: 22,
                    w: 78,
                    h: 28,
                },
            );
            self.place(
                TAB_TOOLS,
                B4 {
                    x: 284,
                    y: 22,
                    w: 78,
                    h: 28,
                },
            );
            self.place(
                TAB_SETTINGS,
                B4 {
                    x: 364,
                    y: 22,
                    w: 78,
                    h: 28,
                },
            );
        }
    }

    unsafe fn layout_offline(&self, w: i32, h: i32) {
        let g = offline_geometry(w, h);
        self.place_topbar(w);
        for (id, b) in [
            (OPEN_PNG, g.open),
            (LOAD_PROFILE, g.load),
            (UNLOAD, g.unload),
            (EXAMPLE_HANS, g.hans),
            (EXAMPLE_HANT, g.hant),
            (ZOOM, g.zoom),
            (CLEAR, g.clear),
        ] {
            self.place(id, b);
        }
        let left = g.left;
        let right = g.right;
        self.place(
            RESULT_TITLE,
            B4 {
                x: left.x + 16,
                y: g.result_title_y,
                w: left.w - 32,
                h: 28,
            },
        );
        self.place(
            PROFILE,
            B4 {
                x: left.x + 16,
                y: g.profile_y,
                w: left.w - 32,
                h: 22,
            },
        );
        self.layout_results(left.x + 16, g.results_top, left.w - 32, g.results_height);
        self.place(
            SOURCE,
            B4 {
                x: right.x + 16,
                y: g.source_y,
                w: right.w - 32,
                h: 24,
            },
        );
        self.place(PREVIEW, g.preview);
    }

    unsafe fn layout_daily(&self, w: i32, h: i32) {
        let g = daily_geometry(w, h);
        self.place_topbar(w);
        self.place(
            TASKS_TITLE,
            B4 {
                x: g.lx + 22,
                y: g.tasks_title_y,
                w: g.lw - 44,
                h: 28,
            },
        );
        let mut y = g.rows_y;
        for id in [
            CHECK_LOGIN,
            CHECK_GUILD,
            CHECK_PET,
            CHECK_SORTIE,
            CHECK_WORK,
            CHECK_SUMMON,
            CHECK_QUEST,
            CHECK_MARKET,
        ] {
            self.place(
                id,
                B4 {
                    x: g.lx + 12,
                    y,
                    w: g.lw - 24,
                    h: g.row_h,
                },
            );
            y += g.row_step;
        }
        let bw = (g.lw - 40) / 2;
        self.place(
            ALL,
            B4 {
                x: g.lx + 16,
                y: g.all_y,
                w: bw,
                h: 34,
            },
        );
        self.place(
            NONE,
            B4 {
                x: g.lx + 24 + bw,
                y: g.all_y,
                w: bw,
                h: 34,
            },
        );
        self.place(
            TASK_NOTE,
            B4 {
                x: g.lx + 20,
                y: g.note_y,
                w: g.lw - 40,
                h: 46,
            },
        );
        self.place(
            PANEL_TITLE,
            B4 {
                x: g.mx + 26,
                y: g.panel_title_y,
                w: g.mw - 140,
                h: 30,
            },
        );
        self.place(
            PANEL_DESC,
            B4 {
                x: g.mx + 26,
                y: g.panel_desc_y,
                w: g.mw - 52,
                h: 44,
            },
        );
        self.place(
            DEV_LABEL,
            B4 {
                x: g.mx + 26,
                y: g.dev_label_y,
                w: 200,
                h: 22,
            },
        );
        self.place(DEVICES, g.dev_box.inset(4, 3));
        self.place(
            PATH_LABEL,
            B4 {
                x: g.mx + 26,
                y: g.path_box.y + 6,
                w: 80,
                h: 24,
            },
        );
        self.place(PATH, g.path_box.inset(4, 3));
        self.place(BROWSE, g.browse);
        self.place(
            PORT_LABEL,
            B4 {
                x: g.mx + 26,
                y: g.port_box.y + 6,
                w: 80,
                h: 24,
            },
        );
        self.place(PORT, g.port_box.inset(4, 3));
        self.place(CONNECT, g.connect);
        self.place(REFRESH, g.refresh);
        self.place(STATUS, g.status_panel.inset(16, 12));
        self.place(
            DONE_LABEL,
            B4 {
                x: g.mx + 52,
                y: g.done_y,
                w: (g.login.x - g.mx - 52 - 12).max(100),
                h: 26,
            },
        );
        self.place(LOGIN, g.login);
    }

    unsafe fn layout_tools(&self, w: i32, h: i32) {
        let g = tools_geometry(w, h);
        self.place_topbar(w);
        let mut x = 40;
        for (id, width) in [
            (OPEN_PNG, 108),
            (LOAD_PROFILE, 108),
            (UNLOAD, 92),
            (EXAMPLE_HANS, 88),
            (EXAMPLE_HANT, 88),
        ] {
            self.place(
                id,
                B4 {
                    x,
                    y: g.row1_y,
                    w: width,
                    h: 34,
                },
            );
            x += width + 8;
        }
        self.place(ZOOM, g.zoom);
        self.place(CLEAR, g.clear);
        self.place(
            PATH_LABEL,
            B4 {
                x: 40,
                y: g.path_box.y + 6,
                w: 66,
                h: 24,
            },
        );
        self.place(PATH, g.path_box.inset(4, 3));
        self.place(BROWSE, g.browse);
        self.place(
            PORT_LABEL,
            B4 {
                x: g.port_box.x - 74,
                y: g.port_box.y + 6,
                w: 66,
                h: 24,
            },
        );
        self.place(PORT, g.port_box.inset(4, 3));
        self.place(CONNECT, g.connect);
        self.place(REFRESH, g.refresh);
        self.place(DIAGNOSE, g.diagnose);
        self.place(CAPTURE, g.capture);
        let left = g.left;
        self.place(
            RESULT_TITLE,
            B4 {
                x: left.x + 16,
                y: g.result_title_y,
                w: left.w - 32,
                h: 28,
            },
        );
        self.place(
            PROFILE,
            B4 {
                x: left.x + 16,
                y: g.profile_y,
                w: left.w - 32,
                h: 22,
            },
        );
        self.place(
            DEV_LABEL,
            B4 {
                x: left.x + 16,
                y: g.dev_label_y,
                w: left.w - 32,
                h: 22,
            },
        );
        self.place(DEVICES, g.dev_box.inset(4, 3));
        self.layout_results(left.x + 16, g.results_top, left.w - 32, g.results_height);
        self.place(
            SOURCE,
            B4 {
                x: g.right.x + 16,
                y: g.source_y,
                w: g.right.w - 32,
                h: 24,
            },
        );
        self.place(PREVIEW, g.preview);
    }

    unsafe fn layout_settings(&self, w: i32, h: i32) {
        let g = settings_geometry(w, h);
        self.place_topbar(w);
        self.place(
            SETTINGS_TITLE,
            B4 {
                x: g.card.x + 28,
                y: g.card.y + 24,
                w: g.col_w - 40,
                h: 32,
            },
        );
        self.place(
            SETTINGS_BODY,
            B4 {
                x: g.card.x + 28,
                y: g.card.y + 68,
                w: g.col_w - 48,
                h: g.card.h - 96,
            },
        );
        self.place(
            PATH_LABEL,
            B4 {
                x: g.sx,
                y: g.path_box.y + 6,
                w: 78,
                h: 24,
            },
        );
        self.place(PATH, g.path_box.inset(4, 3));
        self.place(BROWSE, g.browse);
        self.place(
            PORT_LABEL,
            B4 {
                x: g.sx,
                y: g.port_box.y + 6,
                w: 78,
                h: 24,
            },
        );
        self.place(PORT, g.port_box.inset(4, 3));
        self.place(CONNECT, g.connect);
        self.place(REFRESH, g.refresh);
        self.place(DIAGNOSE, g.diagnose);
    }

    unsafe fn layout_results(&self, x: i32, top: i32, width: i32, height: i32) {
        let count = self.rows.borrow().len() as i32;
        let mut y = top;
        let list = self.control(ROWS);
        let hint = self.control(ROW_HINT);
        let title = self.control(REPORT_TITLE);
        if count > 0 {
            let item = SendMessageW(list, LB_GETITEMHEIGHT, 0, 0).max(1) as i32;
            let rows = count.min(((height - 98) / item).max(1)).min(6);
            let list_height = rows * item + 4;
            MoveWindow(hint, x, y, width, 23, 1);
            y += 25;
            MoveWindow(list, x, y, width, list_height, 1);
            y += list_height + 8;
            MoveWindow(title, x, y, width, 23, 1);
            y += 25;
        }
        let show = if count > 0 { SW_SHOWNA } else { SW_HIDE };
        for control in [hint, list, title] {
            ShowWindow(control, show);
        }
        MoveWindow(
            self.control(RESULT),
            x,
            y,
            width.max(1),
            (top + height - y).max(1),
            1,
        );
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
            let bg = if matches!(id, HEADER | HINT) {
                CANVAS
            } else if id == TASK_NOTE {
                PANEL_BG
            } else {
                CARD
            };
            let fg = match id {
                HEADER | TASKS_TITLE | PANEL_TITLE | SETTINGS_TITLE | RESULT_TITLE => INK,
                _ => MUTED,
            };
            (fg, bg, true)
        } else if msg == WM_CTLCOLOREDIT {
            match id {
                PATH | PORT => (INK, INPUT_BG, false),
                STATUS => (INK, PANEL_BG, false),
                _ => (INK, CARD, false),
            }
        } else {
            (INK, CARD, false)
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
        if item.CtlType == ODT_LISTBOX_RAW {
            item.itemHeight = if item.CtlID as usize == DEVICES {
                38
            } else {
                32
            };
        }
    }

    unsafe fn paint_surface(&self, hdc: HDC) {
        let mut rc = mem::zeroed::<RECT>();
        GetClientRect(self.hwnd, &mut rc);
        let w = rc.right.max(860);
        let h = rc.bottom.max(560);
        let memdc = CreateCompatibleDC(hdc);
        let bmp = CreateCompatibleBitmap(hdc, w, h);
        if memdc.is_null() || bmp.is_null() {
            return;
        }
        let old_bmp = SelectObject(memdc, bmp);
        fill_rect_r(
            memdc,
            RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            },
            CANVAS,
        );
        // Brand mark: an original quiet checkmark inside a rounded sage tile.
        round_box(
            memdc,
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
        polyline(memdc, &[(33, 31), (38, 36), (47, 25)], CARD, 2);
        draw_line(memdc, 24, 62, w - 24, 62, BORDER, 1);

        if self.offline {
            let g = offline_geometry(w, h);
            round_box(
                memdc,
                RECT {
                    left: 16,
                    top: 70,
                    right: w - 16,
                    bottom: 122,
                },
                20,
                Some(CARD),
                Some(BORDER),
                1,
            );
            round_box(memdc, rect_of(g.left), 28, Some(CARD), Some(BORDER), 1);
            round_box(memdc, rect_of(g.right), 28, Some(CARD), Some(BORDER), 1);
            draw_line(
                memdc,
                g.right.x + 16,
                g.right.y + 46,
                g.right.right() - 16,
                g.right.y + 46,
                BORDER,
                1,
            );
        } else {
            match self.tab.get() {
                1 => {
                    let g = tools_geometry(w, h);
                    let bottom = g.port_box.bottom() + 8;
                    round_box(
                        memdc,
                        RECT {
                            left: 16,
                            top: g.row1_y - 10,
                            right: w - 16,
                            bottom,
                        },
                        20,
                        Some(CARD),
                        Some(BORDER),
                        1,
                    );
                    round_box(memdc, rect_of(g.left), 28, Some(CARD), Some(BORDER), 1);
                    round_box(memdc, rect_of(g.right), 28, Some(CARD), Some(BORDER), 1);
                    round_box(
                        memdc,
                        rect_of(g.dev_box),
                        16,
                        Some(INPUT_BG),
                        Some(BORDER),
                        1,
                    );
                    round_box(
                        memdc,
                        rect_of(g.path_box),
                        16,
                        Some(INPUT_BG),
                        Some(BORDER),
                        1,
                    );
                    round_box(
                        memdc,
                        rect_of(g.port_box),
                        16,
                        Some(INPUT_BG),
                        Some(BORDER),
                        1,
                    );
                    draw_line(
                        memdc,
                        g.left.x + 16,
                        g.results_top - 9,
                        g.left.right() - 16,
                        g.results_top - 9,
                        BORDER,
                        1,
                    );
                    draw_line(
                        memdc,
                        g.right.x + 16,
                        g.right.y + 45,
                        g.right.right() - 16,
                        g.right.y + 45,
                        BORDER,
                        1,
                    );
                }
                2 => {
                    let g = settings_geometry(w, h);
                    round_box(memdc, rect_of(g.card), 28, Some(CARD), Some(BORDER), 1);
                    draw_line(
                        memdc,
                        g.card.x + g.col_w + 8,
                        g.card.y + 24,
                        g.card.x + g.col_w + 8,
                        g.card.bottom() - 24,
                        BORDER,
                        1,
                    );
                    let title = RECT {
                        left: g.sx,
                        top: g.card.y + 34,
                        right: g.card.right() - 28,
                        bottom: g.card.y + 64,
                    };
                    draw_text(
                        memdc,
                        "模拟器连接",
                        title,
                        INK,
                        self.fonts.section,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    );
                    let note = RECT {
                        left: g.sx,
                        top: g.card.y + 66,
                        right: g.card.right() - 28,
                        bottom: g.card.y + 86,
                    };
                    draw_text(
                        memdc,
                        "填写 MuMu 自带的 ADB 路径与本机端口",
                        note,
                        MUTED,
                        self.fonts.small,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    );
                    round_box(
                        memdc,
                        rect_of(g.path_box),
                        16,
                        Some(INPUT_BG),
                        Some(BORDER),
                        1,
                    );
                    round_box(
                        memdc,
                        rect_of(g.port_box),
                        16,
                        Some(INPUT_BG),
                        Some(BORDER),
                        1,
                    );
                }
                _ => {
                    let g = daily_geometry(w, h);
                    let top = 70;
                    let card_h = (h - 22 - top).max(200);
                    round_box(
                        memdc,
                        RECT {
                            left: g.lx,
                            top,
                            right: g.lx + g.lw,
                            bottom: top + card_h,
                        },
                        28,
                        Some(CARD),
                        Some(BORDER),
                        1,
                    );
                    round_box(
                        memdc,
                        RECT {
                            left: g.mx,
                            top,
                            right: g.mx + g.mw,
                            bottom: top + card_h,
                        },
                        28,
                        Some(CARD),
                        Some(BORDER),
                        1,
                    );
                    round_box(
                        memdc,
                        RECT {
                            left: g.lx + 10,
                            top: g.tasks_title_y + 5,
                            right: g.lx + 13,
                            bottom: g.tasks_title_y + 23,
                        },
                        6,
                        Some(ACCENT),
                        None,
                        0,
                    );
                    draw_line(
                        memdc,
                        g.lx + 18,
                        g.tasks_title_y + 36,
                        g.lx + g.lw - 18,
                        g.tasks_title_y + 36,
                        BORDER,
                        1,
                    );
                    round_box(
                        memdc,
                        RECT {
                            left: g.lx + 14,
                            top: g.note_y - 8,
                            right: g.lx + g.lw - 14,
                            bottom: g.note_y + 46,
                        },
                        20,
                        Some(PANEL_BG),
                        None,
                        0,
                    );
                    round_box(
                        memdc,
                        RECT {
                            left: g.mx + 10,
                            top: g.panel_title_y + 5,
                            right: g.mx + 13,
                            bottom: g.panel_title_y + 23,
                        },
                        6,
                        Some(ACCENT),
                        None,
                        0,
                    );
                    draw_line(
                        memdc,
                        g.mx + 18,
                        g.panel_title_y + 36,
                        g.mx + g.mw - 18,
                        g.panel_title_y + 36,
                        BORDER,
                        1,
                    );
                    round_box(
                        memdc,
                        rect_of(g.dev_box),
                        16,
                        Some(INPUT_BG),
                        Some(BORDER),
                        1,
                    );
                    round_box(
                        memdc,
                        rect_of(g.path_box),
                        16,
                        Some(INPUT_BG),
                        Some(BORDER),
                        1,
                    );
                    round_box(
                        memdc,
                        rect_of(g.port_box),
                        16,
                        Some(INPUT_BG),
                        Some(BORDER),
                        1,
                    );
                    round_box(
                        memdc,
                        rect_of(g.status_panel),
                        20,
                        Some(PANEL_BG),
                        Some(BORDER),
                        1,
                    );
                    round_box(
                        memdc,
                        RECT {
                            left: g.mx + 30,
                            top: g.done_y + 4,
                            right: g.mx + 48,
                            bottom: g.done_y + 22,
                        },
                        18,
                        Some(ACCENT_SOFT),
                        None,
                        0,
                    );
                    polyline(
                        memdc,
                        &[
                            (g.mx + 35, g.done_y + 13),
                            (g.mx + 38, g.done_y + 16),
                            (g.mx + 43, g.done_y + 10),
                        ],
                        ACCENT_DARK,
                        2,
                    );
                }
            }
        }
        let _ = BitBlt(hdc, 0, 0, w, h, memdc, 0, 0, SRCCOPY);
        SelectObject(memdc, old_bmp);
        DeleteObject(bmp);
        DeleteDC(memdc);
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
        if id == DEVICES || id == ROWS {
            self.draw_list_item(ds);
            return;
        }
        if matches!(id, TAB_DAILY | TAB_TOOLS | TAB_SETTINGS) {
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
            TAB_TOOLS => self.tab.get() == 1,
            _ => self.tab.get() == 2,
        };
        let label = self.text(id);
        let label = label.trim_start_matches('●').trim();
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
                label,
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
                label,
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
        let soft = matches!(id, ALL | NONE | ZOOM | CLEAR);
        let (bg, border, fg) = if !enabled {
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
        let checked = check_state(id);
        let full = self.text(id);
        let (base, badge) = full.split_once(" · ").unwrap_or((full.as_str(), ""));
        let (bg, border, fg) = if !enabled {
            (CARD, None, DISABLED_TEXT)
        } else if checked {
            (ACCENT_SOFT, Some(ACCENT_LINE), INK)
        } else {
            (CARD, Some(BORDER), INK)
        };
        round_box(hdc, rect, 18, Some(bg), border, 1);
        let cy = (rect.top + rect.bottom) / 2;
        let sx = rect.left + 12;
        let sy = cy - 9;
        if checked {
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
            let edge = if enabled { ACCENT_LINE } else { BORDER };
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
                (if checked { CARD } else { PILL_BG }, ACCENT_DARK)
            } else {
                (PILL_BG, MUTED)
            };
            round_box(
                hdc,
                RECT {
                    left: bx,
                    top: cy - 10,
                    right: bx + bw,
                    bottom: cy + 10,
                },
                18,
                Some(pill_bg),
                None,
                0,
            );
            let pr = RECT {
                left: bx,
                top: cy - 10,
                right: bx + bw,
                bottom: cy + 10,
            };
            draw_text(
                hdc,
                badge_text,
                pr,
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
        let font = if enabled && id == CHECK_LOGIN {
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
        let id = ds.CtlID as usize;
        let selected = (ds.itemState & ODS_SELECTED_RAW) != 0;
        let text = list_item_text(ds.hwndItem, ds.itemID);
        fill_rect_r(hdc, rect, CARD);
        if id == ROWS {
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
            let dot = if text.contains("可领") {
                ACCENT
            } else if text.contains("付费") {
                rgb(166, 98, 44)
            } else if text.contains("未完成") {
                rgb(47, 111, 143)
            } else if text.contains("已领") {
                rgb(120, 135, 127)
            } else {
                MUTED
            };
            let cy = (rect.top + rect.bottom) / 2;
            round_box(
                hdc,
                RECT {
                    left: rect.left + 14,
                    top: cy - 3,
                    right: rect.left + 20,
                    bottom: cy + 3,
                },
                6,
                Some(dot),
                None,
                0,
            );
            let tr = RECT {
                left: rect.left + 28,
                top: rect.top,
                right: rect.right - 8,
                bottom: rect.bottom,
            };
            let fg = if selected { INK } else { rgb(52, 68, 60) };
            let font = if selected {
                self.fonts.semibold
            } else {
                self.fonts.regular
            };
            draw_text(
                hdc,
                &text,
                tr,
                fg,
                font,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
            return;
        }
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
            let sy = rect.top + 8;
            let (sb, sf) = if state == "device" {
                (ACCENT_SOFT, ACCENT_DARK)
            } else {
                (PILL_BG, MUTED)
            };
            round_box(
                hdc,
                RECT {
                    left: bx,
                    top: sy,
                    right: bx + sw,
                    bottom: sy + 20,
                },
                18,
                Some(sb),
                None,
                0,
            );
            let sr = RECT {
                left: bx,
                top: sy,
                right: bx + sw,
                bottom: sy + 20,
            };
            draw_text(
                hdc,
                state,
                sr,
                sf,
                self.fonts.small,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
            serial_right = bx - 4;
        }
        let sr = RECT {
            left: rect.left + 24,
            top: rect.top + 3,
            right: serial_right.max(rect.left + 30),
            bottom: rect.top + 21,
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
            top: rect.top + 20,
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

    unsafe fn choose(&self, id: usize) -> Option<PathBuf> {
        use std::os::windows::ffi::OsStringExt;
        let (filter, title) = match id {
            OPEN_PNG => (w!("PNG (*.png)\0*.png\0"), w!("打开本机 PNG")),
            LOAD_PROFILE => (
                w!("模板配置 (*.json)\0*.json\0"),
                w!("选择模板目录里的 profile.json"),
            ),
            _ => (
                w!("ADB (adb.exe)\0adb.exe\0程序 (*.exe)\0*.exe\0"),
                w!("选择本机 adb.exe"),
            ),
        };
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

    unsafe fn selected_rect(&self) -> Option<[u32; 4]> {
        let index = SendMessageW(self.control(ROWS), LB_GETCURSEL, 0, 0);
        self.rows.borrow().get(index as usize).map(|row| row.rect)
    }

    unsafe fn update_row_hint(&self) {
        let mut view = mem::zeroed::<RECT>();
        GetClientRect(self.control(PREVIEW), &mut view);
        let clipped = self
            .selected_rect()
            .is_some_and(|row| clipped_axes(&view, self.fit.get(), row) != (false, false));
        let hint = if clipped { CLIPPED_HELP } else { ROW_HELP };
        if self.text(ROW_HINT) != hint {
            self.set(ROW_HINT, hint);
        }
    }

    unsafe fn redraw_preview(&self) {
        self.update_row_hint();
        let preview = self.control(PREVIEW);
        InvalidateRect(preview, ptr::null(), 0);
        UpdateWindow(preview);
    }

    unsafe fn set_fit(&self, fit: bool) {
        self.fit.set(fit);
        self.set(ZOOM, if fit { "原始尺寸" } else { "适应窗口" });
        self.redraw_preview();
    }

    unsafe fn example(&self, language: &str) {
        let Ok(exe) = std::env::current_exe() else {
            self.set(STATUS, "未找到程序目录。");
            return;
        };
        let folder = exe.with_file_name("demo").join(language);
        self.set_fit(true);
        self.start(Request::Open(
            folder.join("sample.png"),
            Some(folder.join("profile.json")),
        ));
    }

    unsafe fn selected(&self) -> Option<Device> {
        let index = SendMessageW(self.control(DEVICES), LB_GETCURSEL, 0, 0);
        self.devices.borrow().get(index as usize).cloned()
    }

    unsafe fn enable_actions(&self) {
        let idle = self.pending.borrow().is_none();
        for id in [CONNECT, REFRESH, PORT] {
            EnableWindow(self.control(id), (idle && !self.offline) as i32);
        }
        EnableWindow(self.control(CHECK_LOGIN), (idle && !self.offline) as i32);
        EnableWindow(self.control(ALL), (idle && !self.offline) as i32);
        EnableWindow(self.control(NONE), (idle && !self.offline) as i32);
        for id in [OPEN_PNG, LOAD_PROFILE, EXAMPLE_HANS, EXAMPLE_HANT] {
            EnableWindow(self.control(id), idle as i32);
        }
        EnableWindow(
            self.control(UNLOAD),
            (idle && self.profile.borrow().is_some()) as i32,
        );
        let selected = self.selected();
        EnableWindow(self.control(DIAGNOSE), (idle && selected.is_some()) as i32);
        let ready = selected.is_some_and(|d| d.state == "device");
        EnableWindow(self.control(CAPTURE), (idle && ready) as i32);
        let login_checked = check_state(CHECK_LOGIN);
        EnableWindow(
            self.control(LOGIN),
            (idle && ready && login_checked && self.tab.get() == 0) as i32,
        );
        EnableWindow(self.control(ZOOM), self.image.borrow().is_some() as i32);
    }

    unsafe fn set_image(&self, image: Option<Frame>) {
        if image.is_none() {
            self.from_device.set(false);
            self.set(SOURCE, "尚未载入画面");
        }
        self.image.replace(image);
        self.recognize();
    }

    unsafe fn recognize(&self) {
        let list = self.control(ROWS);
        self.rows.borrow_mut().clear();
        SendMessageW(list, LB_RESETCONTENT, 0, 0);
        self.set(
            RESULT_TITLE,
            if self.image.borrow().is_none() {
                "识别结果"
            } else if self.from_device.get() {
                "识别结果  /  设备截图"
            } else {
                "识别结果  /  离线 PNG"
            },
        );
        let profile = self.profile.borrow();
        self.set(
            PROFILE,
            &profile
                .as_ref()
                .map_or_else(|| "未加载模板".into(), |p| p.description()),
        );
        let result = match (self.image.borrow().as_ref(), profile.as_ref()) {
            (None, _) => "等待画面".into(),
            (Some(_), None) => "无法判断 · 请加载模板".into(),
            (Some(_), Some(p)) if p.synthetic() && self.from_device.get() => {
                "无法判断 · 设备截图需本机模板".into()
            }
            (Some(image), Some(p)) => {
                let report = p.inspect_rows(image);
                if report.rows.is_empty() {
                    format!(
                        "{}\r\n\r\n请打开同一页面的完整图片，或加载与当前画面匹配的模板。",
                        report.text
                    )
                } else {
                    let mut text = report.text;
                    for (i, row) in report.rows.iter().enumerate() {
                        let label = wide(&format!("第 {} 行 · {}", i + 1, row.label));
                        if SendMessageW(list, LB_ADDSTRING, 0, label.as_ptr() as isize) < 0 {
                            SendMessageW(list, LB_RESETCONTENT, 0, 0);
                            text.push_str("\r\n无法显示定位列表，请重新加载模板。");
                            break;
                        }
                    }
                    if SendMessageW(list, LB_GETCOUNT, 0, 0) == report.rows.len() as isize {
                        self.rows.replace(report.rows);
                    }
                    text
                }
            }
        };
        self.set(RESULT, &result);
        self.layout();
        self.redraw_preview();
    }

    unsafe fn reset_devices(&self) {
        self.discard.set(true);
        self.set_image(None);
        self.devices.borrow_mut().clear();
        SendMessageW(self.control(DEVICES), LB_RESETCONTENT, 0, 0);
        self.enable_actions();
    }

    unsafe fn command(&self, id: usize, event: u32) {
        match (id, event) {
            (TAB_DAILY, 0) => self.set_tab(0),
            (TAB_TOOLS, 0) => self.set_tab(1),
            (TAB_SETTINGS, 0) => self.set_tab(2),
            (CHECK_LOGIN, 0) => {
                let checked = !check_state(CHECK_LOGIN);
                set_check_state(CHECK_LOGIN, checked);
                InvalidateRect(self.control(CHECK_LOGIN), ptr::null(), 1);
                self.set(
                    STATUS,
                    if checked {
                        "登录已勾选：选择设备后点击“开始执行”。"
                    } else {
                        "登录未勾选：开始执行已禁用。"
                    },
                );
                self.enable_actions();
            }
            (ALL, 0) => {
                set_check_state(CHECK_LOGIN, true);
                InvalidateRect(self.control(CHECK_LOGIN), ptr::null(), 1);
                self.enable_actions();
            }
            (NONE, 0) => {
                set_check_state(CHECK_LOGIN, false);
                InvalidateRect(self.control(CHECK_LOGIN), ptr::null(), 1);
                self.enable_actions();
            }
            (PATH, EN_CHANGE) => {
                self.set(PORT, "");
                self.reset_devices();
                self.set(STATUS, "ADB 路径已更改。请确认路径后重新刷新。");
            }
            (ROWS, LBN_SELCHANGE) => {
                InvalidateRect(self.control(ROWS), ptr::null(), 1);
                self.redraw_preview();
            }
            (DEVICES, LBN_SELCHANGE) => {
                InvalidateRect(self.control(DEVICES), ptr::null(), 1);
                self.discard.set(true);
                self.set_image(None);
                if let Some(d) = self.selected() {
                    self.set(
                        PORT,
                        &ports::local_port(&d.serial)
                            .map(|p| p.to_string())
                            .unwrap_or_default(),
                    );
                    let hint = match d.state.as_str() {
                        "device" => "可以诊断或截图。",
                        "unauthorized" => "设备未授权，请在模拟器里确认调试授权后刷新。",
                        _ => "设备离线或未就绪，请检查后刷新。",
                    };
                    self.set(STATUS, &format!("已选择 {}。{hint}", d.serial));
                }
                self.enable_actions();
            }
            (BROWSE | OPEN_PNG | LOAD_PROFILE, 0) => {
                if let Some(path) = self.choose(id) {
                    match id {
                        OPEN_PNG => self.start(Request::Open(path, None)),
                        LOAD_PROFILE => self.start(Request::Load(path)),
                        _ => self.set(PATH, &path.to_string_lossy()),
                    }
                }
            }
            (EXAMPLE_HANS, 0) => self.example("zh-Hans"),
            (EXAMPLE_HANT, 0) => self.example("zh-Hant"),
            (UNLOAD, 0) => {
                self.profile.take();
                self.recognize();
                self.enable_actions();
                self.set(STATUS, "已移除模板。");
            }
            (REFRESH, 0) => self.start(Request::Refresh),
            (CONNECT, 0) => self.start(Request::Connect(self.text(PORT))),
            (DIAGNOSE, 0) | (CAPTURE, 0) => {
                if let Some(d) = self.selected() {
                    if id == DIAGNOSE {
                        self.start(Request::Diagnose(d));
                    } else if d.state == "device" {
                        self.start(Request::Capture(d));
                    }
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
                self.discard.set(true);
                self.set_image(None);
                self.enable_actions();
                self.set(STATUS, "截图已清空。未完成的请求结果也会丢弃。");
            }
            (ZOOM, 0) => self.set_fit(!self.fit.get()),
            _ => {}
        }
    }

    unsafe fn start(&self, request: Request) {
        let local = matches!(request, Request::Open(..) | Request::Load(_));
        let login_run = matches!(request, Request::Login(_));
        if self.pending.borrow().is_some() || (self.offline && !local) {
            return;
        }
        if matches!(request, Request::Load(_) | Request::Open(_, Some(_))) {
            self.profile.take();
        }
        if matches!(request, Request::Refresh) {
            self.set(PORT, "");
        }
        if matches!(request, Request::Refresh | Request::Connect(_)) {
            self.reset_devices();
        } else if matches!(request, Request::Load(_)) {
            self.recognize();
        } else {
            self.set_image(None);
        }
        self.enable_actions();
        let path = self.text(PATH);
        let path = path.trim().trim_matches('"');
        if !local && path.is_empty() {
            self.set(STATUS, "请选择可信的本机 adb.exe 完整路径。");
            return;
        }
        let adb = Adb(Program(path.into()));
        let (send, receive) = mpsc::channel();
        if SetTimer(self.hwnd, TIMER, 40, None) == 0 {
            self.set(STATUS, "无法启动状态检查，请重试。");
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
        self.set(
            STATUS,
            if local {
                "正在读取本机文件…"
            } else if login_run {
                "正在打开 XXL 并等待标题画面（最长 120 秒）…"
            } else {
                "正在等待本机 ADB 响应…"
            },
        );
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
        if !self.discard.get() {
            match outcome {
                Err(error) => self.set(STATUS, &format!("错误：{error}")),
                Ok(Response::Loaded(profile)) => {
                    self.profile.replace(Some(profile));
                    self.recognize();
                    self.set(STATUS, "已加载模板。更换画面时将重新识别。");
                }
                Ok(Response::Offline(frame, name, profile)) => {
                    let size = format!("{}×{}", frame.width, frame.height);
                    let message = match profile.transpose() {
                        Ok(loaded) => {
                            if loaded.is_some() {
                                self.profile.replace(loaded);
                            }
                            format!("离线 PNG  ·  {size}  ·  只读分析，未操作设备。")
                        }
                        Err(error) => format!("模板错误：{error} 已保留图片，请重新加载模板。"),
                    };
                    self.from_device.set(false);
                    self.set(SOURCE, &format!("离线 PNG  ·  {size}  ·  {name}"));
                    self.set_image(Some(frame));
                    self.set(STATUS, &message);
                }
                Ok(Response::Devices(list, connected)) => self.populate(list, connected),
                Ok(Response::Version(d, v)) if self.selected().as_ref() == Some(&d) => {
                    let hint = if v.api < MIN_API {
                        "系统版本过低，截图需要 Android 10 或以上。"
                    } else {
                        "连接检查通过。"
                    };
                    self.set(
                        STATUS,
                        &format!(
                            "{}  ·  Android {}  ·  API {}  ·  {hint}",
                            d.serial, v.release, v.api
                        ),
                    );
                }
                Ok(Response::Image(d, frame)) if self.selected().as_ref() == Some(&d) => {
                    self.from_device.set(true);
                    self.set(
                        SOURCE,
                        &format!(
                            "设备截图  ·  {}×{}  ·  {}",
                            frame.width, frame.height, d.serial
                        ),
                    );
                    let text = format!(
                        "{}  ·  已加载只读截图 {}×{}。",
                        d.serial, frame.width, frame.height
                    );
                    self.set_image(Some(frame));
                    self.set(STATUS, &text);
                }
                Ok(Response::Login(d, outcome)) if self.selected().as_ref() == Some(&d) => {
                    let size = format!("{}×{}", outcome.frame.width, outcome.frame.height);
                    self.from_device.set(true);
                    self.set(
                        SOURCE,
                        &format!("登录结果  ·  TAP TO START  ·  {size}  ·  {}", d.serial),
                    );
                    self.set_image(Some(outcome.frame));
                    self.set(
                        STATUS,
                        &format!(
                            "登录流程完成：已显示 XXL 标题画面 TAP TO START（{size}），用时 {:.1} 秒，更新确认点击 {} 次；未点击开始，停在此画面。",
                            outcome.elapsed.as_secs_f64(),
                            outcome.update_taps
                        ),
                    );
                }
                _ => self.set(STATUS, "选择已变化，结果已丢弃。"),
            }
        }
        self.enable_actions();
    }

    unsafe fn login_progress(&self) {
        let Some(started) = self.login_started.get() else {
            return;
        };
        let secs = started.elapsed().as_secs();
        if secs != self.login_shown_secs.replace(secs) {
            self.set(
                STATUS,
                &format!("正在打开 XXL 并等待标题画面… 已等待 {secs} 秒（最长 120 秒）"),
            );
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
                self.set(STATUS, "无法显示设备列表，请重新刷新。");
                return;
            }
        }
        let count = list.len();
        self.devices.replace(list);
        if failed > 0 {
            self.set(STATUS,&format!("已刷新，发现 {count} 台设备。{failed} 个 MuMu 端口未能连接，请检查本机 ADB 开关后刷新。"));
        } else if count == 0 {
            self.set(STATUS,"未发现本机设备。请启动实例，检查本机 ADB 开关，或填入模拟器显示的端口再点“连接端口”。");
        } else {
            let action = if connected {
                "端口已连接"
            } else {
                "已刷新"
            };
            let hint = if !connected && suggestion.is_some() {
                "端口已自动匹配。请选择设备后诊断或截图。"
            } else {
                "请选择目标实例，端口将随选择更新。"
            };
            self.set(
                STATUS,
                &format!("{action}，发现 {count} 台本机设备。{hint}"),
            );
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
