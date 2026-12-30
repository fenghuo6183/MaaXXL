//! Win32 UI. Only the window thread owns controls and preview pixels.
//! Workers receive a copy of the selected device and return data over a channel.
use maa_xxl::adb::{find_adb, Adb, Device, Frame, Program, Version, MIN_API};
use maa_xxl::ports::{self, Discovery};
use std::{
    cell::{Cell, RefCell},
    mem, ptr,
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
};
use windows_sys::{
    w,
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Controls::Dialogs::{
                GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST,
                OPENFILENAMEW,
            },
            Input::KeyboardAndMouse::{EnableWindow, GetKeyState},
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
const TIMER: usize = 1;

enum Request {
    Refresh,
    Connect(String),
    Diagnose(Device),
    Capture(Device),
}
enum Response {
    Devices(Discovery, bool),
    Version(Device, Version),
    Image(Device, Frame),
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
            Self::Capture(device) => {
                let frame = adb.capture(&device)?;
                Ok(Response::Image(device, frame))
            }
        }
    }
}

struct App {
    hwnd: HWND,
    devices: RefCell<Vec<Device>>,
    image: RefCell<Option<Frame>>,
    fit: Cell<bool>,
    pending: RefCell<Option<Receiver<Outcome>>>,
    discard: Cell<bool>,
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
            w!("MaaXXL · 本机 ADB 只读截图"),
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
        let app = App {
            hwnd,
            devices: RefCell::default(),
            image: RefCell::default(),
            fit: Cell::new(true),
            pending: RefCell::default(),
            discard: Cell::new(false),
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
        if ports::is_mumu(std::path::Path::new(&app.text(PATH))) {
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
                if msg.wParam == 9 && IsDialogMessageW(hwnd, &msg) != 0 {
                    continue;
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
        min.x = 790;
        min.y = 480;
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
            WM_SIZE => app.layout(),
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
            paint_frame(hdc, &rect, frame, app.fit.get());
        } else {
            SetBkMode(hdc, TRANSPARENT as i32);
            SetTextColor(hdc, 0x00826E5D);
            let previous = SelectObject(
                hdc,
                SendMessageW(app.control(REFRESH), WM_GETFONT, 0, 0) as HGDIOBJ,
            );
            DrawTextW(
                hdc,
                w!("选中设备后，点击“截图”查看画面"),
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

unsafe fn paint_frame(hdc: HDC, rect: &RECT, frame: &Frame, fit: bool) {
    let scale = if fit {
        ((rect.right - 24).max(1) as f64 / frame.width as f64)
            .min((rect.bottom - 24).max(1) as f64 / frame.height as f64)
            .min(1.0)
    } else {
        1.0
    };
    let width = ((frame.width as f64 * scale).round() as i32).max(1);
    let height = ((frame.height as f64 * scale).round() as i32).max(1);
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
        (rect.right - width) / 2,
        (rect.bottom - height) / 2,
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
}

impl App {
    unsafe fn control(&self, id: usize) -> HWND {
        GetDlgItem(self.hwnd, id as i32)
    }

    unsafe fn create_controls(&self, body: HFONT, heading: HFONT) -> Result<(), String> {
        let edit = WS_TABSTOP | ES_AUTOHSCROLL as u32;
        let button = WS_TABSTOP | BS_PUSHBUTTON as u32;
        let items = [
            (HEADER, w!("STATIC"), "本机模拟器预览", 0),
            (
                HINT,
                w!("STATIC"),
                "只读模式    仅获取单张截图，不操作游戏。",
                0,
            ),
            (PATH_LABEL, w!("STATIC"), "ADB 路径", 0),
            (PATH, w!("EDIT"), "", edit),
            (BROWSE, w!("BUTTON"), "浏览…", button),
            (PORT_LABEL, w!("STATIC"), "本机端口", 0),
            (PORT, w!("EDIT"), "", edit),
            (CONNECT, w!("BUTTON"), "连接端口", button),
            (REFRESH, w!("BUTTON"), "刷新", button),
            (
                DEVICES,
                w!("LISTBOX"),
                "",
                WS_TABSTOP | WS_VSCROLL | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT) as u32,
            ),
            (DIAGNOSE, w!("BUTTON"), "诊断", button),
            (CAPTURE, w!("BUTTON"), "截图", button),
            (ZOOM, w!("BUTTON"), "原始尺寸", button),
            (CLEAR, w!("BUTTON"), "清空", button),
            (PREVIEW, w!("MaaXXLPreview"), "", 0),
            (STATUS, w!("EDIT"), "", (ES_READONLY | ES_MULTILINE) as u32),
        ];
        for (id, class, text, style) in items {
            let edge = if matches!(id, PATH | PORT | DEVICES) {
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
        if let Some(path) = find_adb() {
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
        place(HEADER, 20, 14, 180, 33);
        place(HINT, 210, 19, w - 230, 25);
        place(PATH_LABEL, 20, 62, 84, 25);
        place(PATH, 110, 57, w - 236, 30);
        place(BROWSE, w - 116, 56, 96, 32);
        place(PORT_LABEL, 20, 104, 84, 26);
        place(PORT, 110, 99, 95, 30);
        for (id, x, width) in [
            (CONNECT, 215, 100),
            (REFRESH, 323, 84),
            (DIAGNOSE, 415, 76),
            (CAPTURE, 499, 76),
            (ZOOM, 583, 94),
            (CLEAR, 685, 69),
        ] {
            place(id, x, 98, width, 32);
        }
        place(DEVICES, 20, 147, left, h - 219);
        place(PREVIEW, left + 36, 147, w - left - 56, h - 219);
        place(STATUS, 20, h - 58, w - 40, 47);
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

    unsafe fn browse(&self) {
        let mut buf = vec![0u16; 32768];
        let mut dialog = OPENFILENAMEW {
            lStructSize: mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.hwnd,
            lpstrFilter: w!("ADB (adb.exe)\0adb.exe\0程序 (*.exe)\0*.exe\0"),
            lpstrTitle: w!("选择本机 adb.exe"),
            lpstrFile: buf.as_mut_ptr(),
            nMaxFile: buf.len() as u32,
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
            ..mem::zeroed()
        };
        if GetOpenFileNameW(&mut dialog) != 0 {
            SetWindowTextW(self.control(PATH), buf.as_ptr());
        }
    }

    unsafe fn selected(&self) -> Option<Device> {
        let index = SendMessageW(self.control(DEVICES), LB_GETCURSEL, 0, 0);
        self.devices.borrow().get(index as usize).cloned()
    }

    unsafe fn enable_actions(&self) {
        let idle = self.pending.borrow().is_none();
        for id in [CONNECT, REFRESH, PORT] {
            EnableWindow(self.control(id), idle as i32);
        }
        let selected = self.selected();
        EnableWindow(self.control(DIAGNOSE), (idle && selected.is_some()) as i32);
        let ready = selected.is_some_and(|d| d.state == "device");
        EnableWindow(self.control(CAPTURE), (idle && ready) as i32);
        EnableWindow(self.control(ZOOM), self.image.borrow().is_some() as i32);
    }

    unsafe fn set_image(&self, image: Option<Frame>) {
        self.image.replace(image);
        InvalidateRect(self.control(PREVIEW), ptr::null(), 0);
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
            (BROWSE, 0) => self.browse(),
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
            (CLEAR, 0) => {
                self.discard.set(true);
                self.set_image(None);
                self.enable_actions();
                self.set(STATUS, "截图已清空。未完成的请求结果也会丢弃。");
            }
            (ZOOM, 0) => {
                self.fit.set(!self.fit.get());
                self.set(
                    ZOOM,
                    if self.fit.get() {
                        "原始尺寸"
                    } else {
                        "适应窗口"
                    },
                );
                InvalidateRect(self.control(PREVIEW), ptr::null(), 0);
            }
            _ => {}
        }
    }

    unsafe fn start(&self, request: Request) {
        if self.pending.borrow().is_some() {
            return;
        }
        if matches!(request, Request::Refresh) {
            self.set(PORT, "");
        }
        if matches!(request, Request::Refresh | Request::Connect(_)) {
            self.reset_devices();
        } else {
            self.set_image(None);
        }
        let path = self.text(PATH);
        let path = path.trim().trim_matches('"');
        if path.is_empty() {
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
        self.pending.replace(Some(receive));
        self.enable_actions();
        self.set(STATUS, "正在等待本机 ADB 响应…");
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
            None | Some(Err(TryRecvError::Empty)) => return,
            Some(Err(TryRecvError::Disconnected)) => Err("后台任务未完成，请重试。".into()),
            Some(Ok(value)) => value,
        };
        KillTimer(self.hwnd, TIMER);
        self.pending.take();
        if !self.discard.get() {
            match outcome {
                Err(error) => self.set(STATUS, &format!("错误：{error}")),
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
                    let text = format!(
                        "{}  ·  已加载只读截图 {}×{}。",
                        d.serial, frame.width, frame.height
                    );
                    self.set_image(Some(frame));
                    self.set(STATUS, &text);
                }
                _ => self.set(STATUS, "选择已变化，结果已丢弃。"),
            }
        }
        self.enable_actions();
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
