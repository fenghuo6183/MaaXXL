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
const ROW_HELP: &str = "选行定位   ↑ ↓ 切换   Esc 取消";
const CLIPPED_HELP: &str = "虚线处已裁切 · 点“适应窗口”看全图";
const OUTLINE_PAD: i32 = 4;
// Static control styles (not exported by WindowsAndMessaging).
const SS_NOPREFIX: u32 = 0x0080;
const SS_ENDELLIPSIS: u32 = 0x4000;
const TIMER: usize = 1;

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
    offline: bool,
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
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            hbrBackground: GetSysColorBrush(COLOR_WINDOW),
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
            w!("MaaXXL · 本机截图、只读识别与登录"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1100.min(GetSystemMetrics(SM_CXSCREEN) - 36),
            740.min(GetSystemMetrics(SM_CYSCREEN) - 90),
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
            offline,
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
        let body = font(16, FW_NORMAL);
        let heading = font(22, FW_SEMIBOLD);
        if let Err(e) = app.create_controls(body, heading) {
            DestroyWindow(hwnd);
            DeleteObject(body);
            DeleteObject(heading);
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
        DeleteObject(body);
        DeleteObject(heading);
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
        min.x = 814;
        min.y = 558;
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
            WM_SIZE => {
                app.layout();
                app.update_row_hint();
            }
            WM_COMMAND => app.command(wp & 0xffff, (wp >> 16) as u32),
            WM_TIMER if wp == TIMER => app.poll(),
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        return 0;
    }
    DefWindowProcW(hwnd, msg, wp, lp)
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

    unsafe fn create_controls(&self, body: HFONT, heading: HFONT) -> Result<(), String> {
        let edit = WS_TABSTOP | ES_AUTOHSCROLL as u32;
        let button = WS_TABSTOP | BS_PUSHBUTTON as u32;
        let list = WS_TABSTOP | WS_VSCROLL | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT) as u32;
        let items = [
            (HEADER, w!("STATIC"), "MaaXXL", 0),
            (HINT, w!("STATIC"), "识别只读 · 登录仅打开 XXL", 0),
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
            (LOGIN, w!("BUTTON"), "打开 XXL", button),
            (ZOOM, w!("BUTTON"), "原始尺寸", button),
            (CLEAR, w!("BUTTON"), "清空", button),
            (OPEN_PNG, w!("BUTTON"), "打开 PNG…", button),
            (LOAD_PROFILE, w!("BUTTON"), "加载模板…", button),
            (UNLOAD, w!("BUTTON"), "移除模板", button),
            (EXAMPLE_HANS, w!("BUTTON"), "简中示例", button),
            (EXAMPLE_HANT, w!("BUTTON"), "繁中示例", button),
            (PROFILE, w!("STATIC"), "未加载模板", 0),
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
            let edge = if matches!(id, PATH | PORT | DEVICES | ROWS) {
                WS_EX_CLIENTEDGE
            } else {
                0
            };
            let child = CreateWindowExW(
                edge,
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
            let handle = if id == HEADER { heading } else { body };
            SendMessageW(child, WM_SETFONT, handle as usize, 0);
        }
        if self.offline {
            self.set(HINT, "离线 · 不连接设备");
            for id in [
                PATH_LABEL, PATH, BROWSE, PORT_LABEL, PORT, CONNECT, REFRESH, DIAGNOSE, CAPTURE,
                LOGIN, DEVICES,
            ] {
                EnableWindow(self.control(id), 0);
                ShowWindow(self.control(id), SW_HIDE);
            }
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

    unsafe fn layout(&self) {
        let mut rect = mem::zeroed::<RECT>();
        GetClientRect(self.hwnd, &mut rect);
        let w = rect.right.max(760);
        let h = rect.bottom.max(390);
        let left = (w / 3).clamp(290, 415);
        let place = |id, x, y, width, height| {
            MoveWindow(self.control(id), x, y, width, height, 1);
        };
        place(HEADER, 20, 14, 96, 33);
        place(HINT, 122, 19, w - 648, 25);
        for (id, x, width) in [
            (OPEN_PNG, 0, 103),
            (LOAD_PROFILE, 111, 103),
            (UNLOAD, 222, 90),
            (EXAMPLE_HANS, 320, 86),
            (EXAMPLE_HANT, 414, 86),
        ] {
            place(id, w - 520 + x, 13, width, 32);
        }
        place(STATUS, 20, h - 46, w - 40, 42);
        if self.offline {
            let left = left.min(320);
            place(RESULT_TITLE, 20, 66, left, 26);
            place(PROFILE, 20, 99, left, 25);
            self.layout_results(132, left, h - 252);
            place(ZOOM, 20, h - 104, 100, 32);
            place(CLEAR, 128, h - 104, 80, 32);
            place(SOURCE, left + 36, 66, w - left - 56, 25);
            place(PREVIEW, left + 36, 97, w - left - 56, h - 169);
            return;
        }
        place(PATH_LABEL, 20, 62, 84, 25);
        place(PATH, 110, 57, w - 236, 30);
        place(BROWSE, w - 116, 56, 96, 32);
        place(PORT_LABEL, 20, 104, 84, 26);
        place(PORT, 110, 99, 95, 30);
        for (id, x, width) in [
            (CONNECT, 215, 88),
            (REFRESH, 309, 66),
            (DIAGNOSE, 381, 62),
            (CAPTURE, 449, 62),
            (LOGIN, 517, 92),
            (ZOOM, 615, 88),
            (CLEAR, 709, 56),
        ] {
            place(id, x, 98, width, 32);
        }
        let top = 139;
        let middle = top + ((h - top - 70) / 3).clamp(72, 170);
        place(DEVICES, 20, top, left, middle - top);
        place(RESULT_TITLE, 20, middle + 14, left, 26);
        place(PROFILE, 20, middle + 43, left, 25);
        self.layout_results(middle + 74, left, h - middle - 126);
        place(SOURCE, left + 36, top, w - left - 56, 25);
        place(PREVIEW, left + 36, top + 28, w - left - 56, h - top - 80);
    }

    unsafe fn layout_results(&self, top: i32, width: i32, height: i32) {
        let count = self.rows.borrow().len() as i32;
        let mut y = top;
        let list = self.control(ROWS);
        let hint = self.control(ROW_HINT);
        let title = self.control(REPORT_TITLE);
        if count > 0 {
            let item = SendMessageW(list, LB_GETITEMHEIGHT, 0, 0).max(1) as i32;
            // Keep the report scrollable and at least two rows usable at minimum size.
            let rows = count.min(((height - 80) / (2 * item)).max(2));
            let list_height = rows * item + 4;
            MoveWindow(hint, 20, y, width, 23, 1);
            y += 25;
            MoveWindow(list, 20, y, width, list_height, 1);
            y += list_height + 8;
            MoveWindow(title, 20, y, width, 23, 1);
            y += 25;
        }
        let show = if count > 0 { SW_SHOWNA } else { SW_HIDE };
        for control in [hint, list, title] {
            ShowWindow(control, show);
        }
        MoveWindow(
            self.control(RESULT),
            20,
            y,
            width,
            (top + height - y).max(1),
            1,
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
        EnableWindow(self.control(LOGIN), (idle && ready) as i32);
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
            (PATH, EN_CHANGE) => {
                self.set(PORT, "");
                self.reset_devices();
                self.set(STATUS, "ADB 路径已更改。请确认路径后重新刷新。");
            }
            (ROWS, LBN_SELCHANGE) => self.redraw_preview(),
            (DEVICES, LBN_SELCHANGE) => {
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

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
