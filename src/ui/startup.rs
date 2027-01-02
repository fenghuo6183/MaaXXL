//! Startup options inside the daily login task panel: persistent launch configuration,
//! MuMu capture and screenshot test.
use super::*;
use serde::{Deserialize, Serialize};

pub(super) const ST_HINT: usize = 351;
pub(super) const ST_TAB_GENERAL: usize = 352;
pub(super) const ST_TAB_ADVANCED: usize = 353;
pub(super) const ST_CLIENT_LABEL: usize = 354;
pub(super) const ST_CLIENT: usize = 355;
pub(super) const ST_LAUNCH: usize = 356;
pub(super) const ST_PROFILE_LABEL: usize = 357;
pub(super) const ST_PROFILE: usize = 358;
pub(super) const ST_TOUCH_LABEL: usize = 359;
pub(super) const ST_TOUCH: usize = 360;
pub(super) const ST_ENHANCE: usize = 361;
pub(super) const ST_MUMU_LABEL: usize = 362;
pub(super) const ST_MUMU_PATH: usize = 363;
pub(super) const ST_MUMU_BROWSE: usize = 364;
pub(super) const ST_BRIDGE: usize = 365;
pub(super) const ST_BRIDGE_LABEL: usize = 366;
pub(super) const ST_BRIDGE_INDEX: usize = 367;
pub(super) const ST_SCREENSHOT: usize = 368;
pub(super) const ST_REPORT: usize = 369;
pub(super) const ST_STATUS: usize = 370;
pub(super) const ST_MUMU_HINT: usize = 371;

pub(super) const STARTUP_COMBOS: [usize; 3] = [ST_CLIENT, ST_PROFILE, ST_TOUCH];
pub(super) const STARTUP_CHECKS: [usize; 3] = [ST_LAUNCH, ST_ENHANCE, ST_BRIDGE];

pub(super) const CLIENT_OPTIONS: [&str; 2] = ["官服", "国际服"];
pub(super) const PROFILE_OPTIONS: [&str; 2] = ["通用模式", "MuMu 模拟器"];
pub(super) const TOUCH_OPTIONS: [&str; 4] = [
    "ADB Input（默认）",
    "Minitouch（未接入）",
    "MaaTouch（未接入）",
    "MuMu 触控增强（未接入）",
];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct StartupState {
    pub(super) client: u8,
    pub(super) launch_client: bool,
    pub(super) profile: u8,
    pub(super) touch: u8,
    pub(super) enhance: bool,
    pub(super) bridge: bool,
    pub(super) mumu_path: String,
    pub(super) bridge_index: String,
    pub(super) advanced: bool,
}

impl Default for StartupState {
    fn default() -> Self {
        Self {
            client: 0,
            launch_client: true,
            profile: 1,
            touch: 0,
            enhance: false,
            bridge: false,
            mumu_path: String::new(),
            bridge_index: "0".into(),
            advanced: false,
        }
    }
}

impl StartupState {
    pub(super) fn desired_package(&self) -> &'static str {
        if self.client == 0 {
            profiles::PACKAGE
        } else {
            profiles::GLOBAL_PACKAGE
        }
    }

    pub(super) fn client_name(&self) -> &'static str {
        CLIENT_OPTIONS[(self.client as usize).min(CLIENT_OPTIONS.len() - 1)]
    }

    pub(super) fn paint_key(&self) -> u64 {
        (self.advanced as u64)
            | ((self.client as u64 & 0x7) << 1)
            | ((self.profile as u64 & 0x7) << 4)
            | ((self.touch as u64 & 0x7) << 7)
            | ((self.enhance as u64) << 10)
            | ((self.bridge as u64) << 11)
            | ((self.launch_client as u64) << 12)
    }
}

pub(super) fn load_startup() -> StartupState {
    let mut state = config_path("startup-options.json")
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| serde_json::from_str::<StartupState>(&text).ok())
        .unwrap_or_default();
    if state.mumu_path.trim().is_empty() {
        if let Some(root) = maa_xxl::adb::find_mumu_root() {
            state.mumu_path = root.to_string_lossy().into_owned();
        }
    }
    if state.bridge_index.trim().is_empty() {
        state.bridge_index = "0".into();
    }
    if state.touch != 0 {
        state.touch = 0;
    }
    state
}

#[derive(Clone, Copy)]
struct StartupLayout {
    hint: B4,
    client_label: B4,
    client: B4,
    launch: B4,
    auto_detect: B4,
    profile_label: B4,
    profile: B4,
    path_label: B4,
    path_box: B4,
    browse: B4,
    port_label: B4,
    port_box: B4,
    connect: B4,
    refresh: B4,
    touch_label: B4,
    touch: B4,
    enhance: B4,
    mumu_label: B4,
    mumu_box: B4,
    mumu_browse: B4,
    bridge: B4,
    bridge_label: B4,
    bridge_index: B4,
    mumu_hint: B4,
    screenshot: B4,
    tab_general: B4,
    tab_advanced: B4,
    status_box: B4,
    status: B4,
    report: B4,
}

fn startup_layout(panel: B4, _advanced: bool) -> StartupLayout {
    let inner = panel.inset(14, 10);
    let col = ((inner.w - 12) / 2).max(120);
    let x2 = inner.right() - col;
    let row = 32;
    let step = 38;
    let label_w = 76;
    let profile_label_w = 56;
    let auto_w = (col - 24).max(110);
    let profile_group_w = 200.min((inner.w - auto_w - 8).max(120));
    let profile_x = inner.right() - profile_group_w;
    let browse_w = 64;
    let button_w = 64;
    let refresh_w = 60;
    let gap = 6;
    let hint = B4 {
        x: inner.x,
        y: inner.y,
        w: inner.w,
        h: 16,
    };
    let y0 = inner.y + 20;
    let y1 = y0 + step;
    let y2 = y1 + step;
    let y3 = y2 + step;
    let y4 = y3 + step;
    let path_w = (inner.w - label_w - gap - browse_w).max(80);
    let path_box = B4 {
        x: inner.x + label_w + gap,
        y: y2,
        w: path_w,
        h: row,
    };
    let browse = B4 {
        x: path_box.right() + gap,
        y: y2,
        w: browse_w,
        h: row,
    };
    let port_w = (inner.w - label_w - gap - button_w - gap - refresh_w).max(90);
    let port_box = B4 {
        x: inner.x + label_w + gap,
        y: y3,
        w: port_w,
        h: row,
    };
    let connect = B4 {
        x: port_box.right() + gap,
        y: y3,
        w: button_w,
        h: row,
    };
    let refresh = B4 {
        x: connect.right() + gap,
        y: y3,
        w: refresh_w,
        h: row,
    };
    let mumu_label_w = 96;
    let mumu_browse_w = 40;
    let mumu_gap = 2;
    let mumu_w = (inner.w - mumu_label_w - mumu_gap - mumu_browse_w).max(80);
    let mumu_box = B4 {
        x: inner.x + mumu_label_w + mumu_gap,
        y: y1,
        w: mumu_w,
        h: row,
    };
    let mumu_browse = B4 {
        x: mumu_box.right() + mumu_gap,
        y: y1,
        w: mumu_browse_w,
        h: row,
    };
    let bridge_label_w = 92;
    let bridge_index_w = (col - bridge_label_w).max(56);
    let bridge = B4 {
        x: inner.x,
        y: y2,
        w: col,
        h: row,
    };
    let bridge_label = B4 {
        x: x2,
        y: y2 + 5,
        w: bridge_label_w,
        h: 22,
    };
    let bridge_index = B4 {
        x: x2 + bridge_label_w,
        y: y2,
        w: bridge_index_w,
        h: row,
    };
    let report = B4 {
        x: inner.x,
        y: inner.bottom() - 32,
        w: 132,
        h: 32,
    };
    let status_box = B4 {
        x: inner.x,
        y: report.y - 8 - 68,
        w: inner.w,
        h: 68,
    };
    let tab_y = status_box.y - 8 - 30;
    let tab_general = B4 {
        x: inner.x,
        y: tab_y,
        w: 100,
        h: 30,
    };
    let tab_advanced = B4 {
        x: inner.x + 106,
        y: tab_y,
        w: 100,
        h: 30,
    };
    let screenshot = B4 {
        x: inner.x,
        y: tab_y - 8 - 32,
        w: 132,
        h: 32,
    };
    StartupLayout {
        hint,
        client_label: B4 {
            x: inner.x,
            y: y0 + 5,
            w: label_w,
            h: 22,
        },
        client: B4 {
            x: inner.x + label_w + gap,
            y: y0,
            w: col - label_w - gap,
            h: row,
        },
        launch: B4 {
            x: x2,
            y: y0,
            w: col,
            h: row,
        },
        auto_detect: B4 {
            x: inner.x,
            y: y1,
            w: auto_w,
            h: row,
        },
        profile_label: B4 {
            x: profile_x,
            y: y1 + 5,
            w: profile_label_w,
            h: 22,
        },
        profile: B4 {
            x: profile_x + profile_label_w + 4,
            y: y1,
            w: profile_group_w - profile_label_w - 4,
            h: row,
        },
        path_label: B4 {
            x: inner.x,
            y: y2 + 5,
            w: label_w,
            h: 22,
        },
        path_box,
        browse,
        port_label: B4 {
            x: inner.x,
            y: y3 + 5,
            w: label_w,
            h: 22,
        },
        port_box,
        connect,
        refresh,
        touch_label: B4 {
            x: inner.x,
            y: y4 + 5,
            w: label_w,
            h: 22,
        },
        touch: B4 {
            x: inner.x + label_w + gap,
            y: y4,
            w: inner.w - label_w - gap,
            h: row,
        },
        enhance: B4 {
            x: inner.x,
            y: y0,
            w: inner.w,
            h: row,
        },
        mumu_label: B4 {
            x: inner.x,
            y: y1 + 5,
            w: mumu_label_w,
            h: 22,
        },
        mumu_box,
        mumu_browse,
        bridge,
        bridge_label,
        bridge_index,
        mumu_hint: B4 {
            x: inner.x,
            y: y2 + row + 10,
            w: inner.w,
            h: 62,
        },
        screenshot,
        tab_general,
        tab_advanced,
        status_box,
        status: status_box.inset(10, 4),
        report,
    }
}

impl App {
    pub(super) unsafe fn init_startup(&self) {
        self.set(ST_HINT, "以下选项为多任务共用");
        self.set(ST_TAB_GENERAL, "常规设置");
        self.set(ST_TAB_ADVANCED, "高级设置");
        self.set(ST_CLIENT_LABEL, "客户端类型");
        self.set(ST_LAUNCH, "启动客户端");
        self.set(ST_PROFILE_LABEL, "连接配置");
        self.set(ST_TOUCH_LABEL, "触控模式");
        self.set(ST_ENHANCE, "启用 MuMu 截屏增强");
        self.set(ST_MUMU_LABEL, "MuMu 安装路径");
        self.set(ST_MUMU_BROWSE, "选择");
        self.set(ST_BRIDGE, "MuMu 网络桥接模式");
        self.set(ST_BRIDGE_LABEL, "网桥实例序号");
        self.set(ST_SCREENSHOT, "截图测试");
        self.set(ST_REPORT, "作战日报");
        self.set(
            ST_MUMU_HINT,
            "安装路径填写包含 nx_main 的 MuMu 根目录，例如 D:\\Program Files\\Netease\\MuMu；端口 7555 请改为 16384；网络桥接时填写实例序号。建议开启截屏增强后立即运行截图测试。",
        );
        self.set(ST_STATUS, "就绪；修改会自动保存。");
        for option in CLIENT_OPTIONS {
            self.add_option(ST_CLIENT, option);
        }
        for option in PROFILE_OPTIONS {
            self.add_option(ST_PROFILE, option);
        }
        for option in TOUCH_OPTIONS {
            self.add_option(ST_TOUCH, option);
        }
        let state = self.startup.borrow().clone();
        self.choose_option(ST_CLIENT, state.client as usize);
        self.choose_option(ST_PROFILE, state.profile as usize);
        self.choose_option(ST_TOUCH, state.touch as usize);
        self.set(ST_MUMU_PATH, &state.mumu_path);
        self.set(ST_BRIDGE_INDEX, &state.bridge_index);
        set_check_state(ST_LAUNCH, state.launch_client);
        set_check_state(ST_ENHANCE, state.enhance);
        set_check_state(ST_BRIDGE, state.bridge);
        InvalidateRect(self.control(ST_LAUNCH), ptr::null(), 1);
        InvalidateRect(self.control(ST_ENHANCE), ptr::null(), 1);
        InvalidateRect(self.control(ST_BRIDGE), ptr::null(), 1);
    }

    pub(super) unsafe fn save_startup(&self) -> bool {
        let text = match serde_json::to_string_pretty(&*self.startup.borrow()) {
            Ok(text) => text,
            Err(_) => return false,
        };
        save_config("startup-options.json", &text).is_ok()
    }

    pub(super) unsafe fn startup_notice(&self, message: &str) {
        self.set(ST_STATUS, message);
    }

    pub(super) unsafe fn startup_feedback(&self, message: &str) {
        self.set(ST_STATUS, message);
        self.append_log(message);
    }

    unsafe fn startup_save_or_warn(&self) -> bool {
        if self.save_startup() {
            true
        } else {
            self.startup_feedback("未能保存启动选项，请检查配置目录权限。");
            false
        }
    }

    pub(super) unsafe fn startup_sync_client(&self) -> Option<GameApp> {
        let package = self.startup.borrow().desired_package();
        self.choose_app_by_package(package)
    }

    pub(super) unsafe fn set_startup_advanced(&self, advanced: bool) {
        {
            let mut state = self.startup.borrow_mut();
            if state.advanced == advanced {
                return;
            }
            state.advanced = advanced;
        }
        self.startup_save_or_warn();
        self.layout();
        self.enable_actions();
        InvalidateRect(self.hwnd, ptr::null(), 0);
        self.startup_notice(if advanced {
            "已切换到高级设置。"
        } else {
            "已切换到常规设置。"
        });
    }

    pub(super) unsafe fn startup_client_changed(&self) {
        let index = SendMessageW(self.control(ST_CLIENT), CB_GETCURSEL, 0, 0) as usize;
        let client = if index == 1 { 1 } else { 0 };
        {
            let mut state = self.startup.borrow_mut();
            state.client = client;
        }
        self.startup_save_or_warn();
        let name = self.startup.borrow().client_name();
        let message = match self.startup_sync_client() {
            Some(app) => format!(
                "客户端类型：{name}（{}）。后续任务将使用所选客户端。",
                app.label()
            ),
            None => {
                self.picker.app.set(None);
                self.sync_picker();
                InvalidateRect(self.control(APPLICATION), ptr::null(), 1);
                format!("客户端类型：{name}。当前设备未检测到该客户端，已取消目标应用选择；请确认已安装并刷新。")
            }
        };
        self.startup_feedback(&message);
        self.enable_actions();
    }

    pub(super) unsafe fn startup_profile_changed(&self) {
        let index = SendMessageW(self.control(ST_PROFILE), CB_GETCURSEL, 0, 0) as usize;
        let profile = if index == 1 { 1 } else { 0 };
        {
            let mut state = self.startup.borrow_mut();
            state.profile = profile;
        }
        self.startup_save_or_warn();
        if profile == 0 {
            self.startup_feedback("连接配置：通用模式。请手动确认 ADB 路径与连接地址。");
            return;
        }
        let has_path = !self.text(ST_MUMU_PATH).trim().is_empty();
        if !has_path {
            if let Some(root) = maa_xxl::adb::find_mumu_root() {
                self.set(ST_MUMU_PATH, &root.to_string_lossy());
                let _ = self.save_startup();
            }
        }
        if check_state(AUTO_DETECT) {
            self.startup_feedback("连接配置：MuMu 模拟器。正在自动检测连接…");
            self.refresh_mumu();
        } else {
            self.startup_feedback(
                "连接配置：MuMu 模拟器。自动检测连接已关闭，可手动刷新或开启自动检测。",
            );
        }
    }

    pub(super) unsafe fn startup_touch_changed(&self) {
        let index = SendMessageW(self.control(ST_TOUCH), CB_GETCURSEL, 0, 0) as usize;
        if index == 0 {
            {
                self.startup.borrow_mut().touch = 0;
            }
            self.startup_save_or_warn();
            self.startup_feedback("触控模式：ADB Input（默认）。");
            return;
        }
        let label = TOUCH_OPTIONS.get(index).copied().unwrap_or("未知模式");
        self.choose_option(ST_TOUCH, 0);
        InvalidateRect(self.control(ST_TOUCH), ptr::null(), 1);
        {
            self.startup.borrow_mut().touch = 0;
        }
        self.startup_save_or_warn();
        self.startup_feedback(&format!(
            "触控模式“{label}”尚未接入，尚未启用，已保持 ADB Input。"
        ));
    }

    pub(super) unsafe fn startup_toggle(&self, id: usize) {
        let enabled = !check_state(id);
        set_check_state(id, enabled);
        {
            let mut state = self.startup.borrow_mut();
            match id {
                ST_LAUNCH => state.launch_client = enabled,
                ST_ENHANCE => state.enhance = enabled,
                ST_BRIDGE => state.bridge = enabled,
                _ => {}
            }
        }
        let saved = self.startup_save_or_warn();
        InvalidateRect(self.control(id), ptr::null(), 1);
        let message = match id {
            ST_LAUNCH if enabled => "是否启动客户端：已开启。任务开始前若客户端未在前台，将自动启动所选客户端。",
            ST_LAUNCH => "是否启动客户端：已关闭。任务需要客户端已经在前台运行。",
            ST_ENHANCE if enabled => "MuMu 截屏增强：已开启。截图测试与任务截图将优先通过 MuMu 渲染 IPC 获取；请确认安装路径并运行截图测试。",
            ST_ENHANCE => "MuMu 截屏增强：已关闭。截图将使用 ADB。",
            ST_BRIDGE if enabled => "MuMu 网络桥接模式：已开启。请填写网桥实例序号并确认已在 MuMu 中开启网络桥接。",
            ST_BRIDGE => "MuMu 网络桥接模式：已关闭。将使用当前设备对应实例。",
            _ => "启动选项已更新。",
        };
        if saved {
            self.startup_feedback(message);
        }
        self.enable_actions();
    }

    pub(super) unsafe fn startup_mumu_path_changed(&self) {
        let path = self.text(ST_MUMU_PATH);
        {
            let mut state = self.startup.borrow_mut();
            if state.mumu_path == path {
                return;
            }
            state.mumu_path = path;
        }
        self.startup_save_or_warn();
    }

    pub(super) unsafe fn startup_bridge_index_changed(&self) {
        let index = self.text(ST_BRIDGE_INDEX);
        {
            let mut state = self.startup.borrow_mut();
            if state.bridge_index == index {
                return;
            }
            state.bridge_index = index;
        }
        self.startup_save_or_warn();
    }

    pub(super) unsafe fn startup_choose_mumu(&self) {
        if let Some(path) = self.choose_folder("选择 MuMu 安装目录（包含 nx_main 的根目录）")
        {
            let text = path.to_string_lossy().into_owned();
            self.set(ST_MUMU_PATH, &text);
            self.startup_mumu_path_changed();
            let message = match mumu_capture::validate_root(&path) {
                Ok(()) => format!("已选择 MuMu 安装路径：{text}。"),
                Err(error) => format!("已选择路径，但{error}"),
            };
            self.startup_feedback(&message);
        }
    }

    pub(super) unsafe fn startup_capture_for(
        &self,
        device: Option<&Device>,
    ) -> Option<Result<CaptureConfig, String>> {
        let (enhance, root_text, bridge, bridge_index) = {
            let state = self.startup.borrow();
            (
                state.enhance,
                state.mumu_path.clone(),
                state.bridge,
                state.bridge_index.clone(),
            )
        };
        if !enhance {
            return None;
        }
        let root = PathBuf::from(root_text.trim());
        if let Err(error) = mumu_capture::validate_root(&root) {
            return Some(Err(format!("MuMu 截屏增强不可用：{error}")));
        }
        let instance = if bridge {
            match bridge_index.trim().parse::<u64>() {
                Ok(index) => index,
                Err(_) => {
                    return Some(Err(
                        "MuMu 网络桥接模式需要填写有效的实例序号（非负整数）。".into()
                    ));
                }
            }
        } else {
            let Some(device) = device else {
                return Some(Err(
                    "未选择设备，无法定位 MuMu 实例；请先选择设备或开启网络桥接并填写序号。".into(),
                ));
            };
            let Some(port) = ports::local_port(&device.serial) else {
                return Some(Err(format!(
                    "无法从设备地址 {} 解析本地端口，无法定位 MuMu 实例。",
                    device.serial
                )));
            };
            match self.instance_index_for_port(port) {
                Some(index) => index,
                None => {
                    return Some(Err(format!(
                        "未在 MuMu 实例列表中找到端口 {port}，请刷新设备或开启网络桥接并填写序号。"
                    )));
                }
            }
        };
        Some(Ok(CaptureConfig { root, instance }))
    }

    pub(super) unsafe fn startup_run_options(&self, device: Option<&Device>) -> RunOptions {
        RunOptions {
            launch_client: self.startup.borrow().launch_client,
            capture: self.startup_capture_for(device),
        }
    }

    pub(super) unsafe fn startup_screenshot(&self) {
        let mut device = self.selected().filter(|d| d.state == "device");
        if device.is_none() {
            let position = {
                self.devices
                    .borrow()
                    .iter()
                    .position(|d| d.state == "device")
            };
            if let Some(position) = position {
                SendMessageW(self.control(DEVICES), LB_SETCURSEL, position, 0);
                self.sync_picker();
                if let Some(selected) = self.selected() {
                    self.set(
                        PORT,
                        &ports::local_port(&selected.serial)
                            .map(|p| p.to_string())
                            .unwrap_or_default(),
                    );
                }
                device = self.selected().filter(|d| d.state == "device");
            }
        }
        let Some(device) = device else {
            self.startup_feedback("截图测试失败：没有就绪设备，请先连接模拟器并刷新。");
            return;
        };
        let capture = self.startup_capture_for(Some(&device));
        let enhanced = self.startup.borrow().enhance;
        self.startup_feedback(if enhanced {
            "正在通过 MuMu 截屏增强执行截图测试…"
        } else {
            "正在通过 ADB 执行截图测试…"
        });
        self.start(Request::Screenshot(device, capture));
    }

    pub(super) unsafe fn startup_report(&self) {
        let mut time = mem::zeroed::<SYSTEMTIME>();
        GetLocalTime(&mut time);
        let state = self.startup.borrow().clone();
        let device = self
            .selected()
            .map(|d| d.serial)
            .unwrap_or_else(|| "未选择设备".into());
        let app = self
            .picker
            .app
            .get()
            .map(|app| app.label())
            .unwrap_or("未选择客户端");
        let tasks: Vec<&str> = self
            .daily
            .selected()
            .into_iter()
            .filter_map(|index| TASKS.get(index).map(|task| task.name))
            .collect();
        let task_text = if tasks.is_empty() {
            "未选择任务".to_owned()
        } else {
            tasks.join("、")
        };
        let client = state.client_name();
        let client_part = if app == client {
            client.to_owned()
        } else {
            format!("{client}（{app}）")
        };
        let touch = TOUCH_OPTIONS
            .get(state.touch as usize)
            .copied()
            .unwrap_or(TOUCH_OPTIONS[0]);
        let touch = touch.split('（').next().unwrap_or(touch);
        let profile_short = if state.profile == 1 { "MuMu" } else { "通用" };
        let report = format!(
            "作战日报 {:04}-{:02}-{:02} {:02}:{:02}\n{}｜启动：{}｜触控：{}｜任务：{}\n{}｜{}｜截屏增强：{}｜桥接：{}",
            time.wYear,
            time.wMonth,
            time.wDay,
            time.wHour,
            time.wMinute,
            client_part,
            if state.launch_client { "是" } else { "否" },
            touch,
            task_text,
            device,
            profile_short,
            if state.enhance { "开" } else { "关" },
            if state.bridge { "开" } else { "关" },
        );
        self.set(ST_STATUS, &report);
        self.append_log(&report);
    }

    unsafe fn choose_folder(&self, title: &str) -> Option<PathBuf> {
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;
        use windows_sys::Win32::System::Com::{
            CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED,
            COINIT_DISABLE_OLE1DDE,
        };
        use windows_sys::Win32::UI::Shell::{
            SHBrowseForFolderW, SHGetPathFromIDListW, BIF_EDITBOX, BIF_RETURNONLYFSDIRS,
            BROWSEINFOW,
        };
        let title_wide: Vec<u16> = title.encode_utf16().chain([0]).collect();
        let mut display = [0u16; 260];
        let init = CoInitializeEx(
            ptr::null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        );
        let info = BROWSEINFOW {
            hwndOwner: self.hwnd,
            pidlRoot: ptr::null_mut(),
            pszDisplayName: display.as_mut_ptr(),
            lpszTitle: title_wide.as_ptr(),
            ulFlags: BIF_RETURNONLYFSDIRS | BIF_EDITBOX,
            lpfn: None,
            lParam: 0,
            iImage: 0,
        };
        let pidl = SHBrowseForFolderW(&info);
        if pidl.is_null() {
            if init == 0 || init == 1 {
                CoUninitialize();
            }
            return None;
        }
        let mut buffer = [0u16; 1024];
        let ok = SHGetPathFromIDListW(pidl, buffer.as_mut_ptr());
        let result = if ok != 0 {
            let len = buffer.iter().position(|v| *v == 0).unwrap_or(buffer.len());
            Some(PathBuf::from(OsString::from_wide(&buffer[..len])))
        } else {
            None
        };
        CoTaskMemFree(pidl.cast());
        if init == 0 || init == 1 {
            CoUninitialize();
        }
        result
    }

    pub(super) unsafe fn layout_startup_panel(&self, panel: B4) {
        let advanced = self.startup.borrow().advanced;
        let l = startup_layout(panel, advanced);
        self.place(ST_HINT, l.hint);
        self.place(ST_TAB_GENERAL, l.tab_general);
        self.place(ST_TAB_ADVANCED, l.tab_advanced);
        self.place(ST_SCREENSHOT, l.screenshot);
        self.place(ST_REPORT, l.report);
        self.place(ST_STATUS, l.status);
        if advanced {
            self.place(ST_ENHANCE, l.enhance);
            self.place(ST_MUMU_LABEL, l.mumu_label);
            self.place(ST_MUMU_PATH, l.mumu_box.inset(6, 3));
            self.place(ST_MUMU_BROWSE, l.mumu_browse);
            self.place(ST_BRIDGE, l.bridge);
            self.place(ST_BRIDGE_LABEL, l.bridge_label);
            self.place(ST_BRIDGE_INDEX, l.bridge_index.inset(6, 3));
            self.place(ST_MUMU_HINT, l.mumu_hint);
        } else {
            self.place(ST_CLIENT_LABEL, l.client_label);
            self.place(ST_CLIENT, l.client);
            self.place(ST_LAUNCH, l.launch);
            self.place(AUTO_DETECT, l.auto_detect);
            self.place(ST_PROFILE_LABEL, l.profile_label);
            self.place(ST_PROFILE, l.profile);
            self.place(PATH_LABEL, l.path_label);
            self.place(PATH, l.path_box.inset(10, 3));
            self.place(BROWSE, l.browse);
            self.place(PORT_LABEL, l.port_label);
            self.place_port(l.port_box);
            self.place(CONNECT, l.connect);
            self.place(REFRESH, l.refresh);
            self.place(ST_TOUCH_LABEL, l.touch_label);
            self.place(ST_TOUCH, l.touch);
        }
    }

    pub(super) unsafe fn paint_startup_panel(&self, hdc: HDC, panel: B4) {
        let advanced = self.startup.borrow().advanced;
        let l = startup_layout(panel, advanced);
        let gp = gfx(hdc);
        if !gp.is_null() {
            gp_round_rect(
                gp,
                rect_of(l.status_box),
                10.0,
                Some((INNER_BG, 255)),
                Some((HAIRLINE, 255, 1.0)),
            );
            let field = if advanced { l.mumu_box } else { l.path_box };
            gp_round_rect(
                gp,
                rect_of(field),
                10.0,
                Some((INNER_BG, 255)),
                Some((HAIRLINE, 255, 1.0)),
            );
            GdipDeleteGraphics(gp);
        }
        if !advanced {
            self.paint_port(hdc, l.port_box);
        }
    }
}
