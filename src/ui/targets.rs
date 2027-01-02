//! Native selectors shared by Daily, Tools and Connection Settings.
use super::*;
use maa_xxl::ports::Instance;
use profiles::{AccountKind, DeviceProfiles};

const PROFILE_FILE: &str = "device-profiles.json";
const ROLES: [Option<AccountKind>; 3] = [None, Some(AccountKind::Large), Some(AccountKind::Small)];

#[derive(Default)]
pub(super) struct Picker {
    instances: RefCell<Vec<Instance>>,
    apps: RefCell<Vec<GameApp>>,
    profiles: RefCell<DeviceProfiles>,
    pub(super) app: Cell<Option<GameApp>>,
}

fn load_profiles() -> std::io::Result<DeviceProfiles> {
    use std::io::{Error, ErrorKind};
    let file = config_path(PROFILE_FILE).ok_or_else(|| Error::other("找不到配置目录"))?;
    match std::fs::read(file) {
        Ok(data) => Ok(serde_json::from_slice(&data)?),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(DeviceProfiles::new()),
        Err(e) => Err(e),
    }
}

impl App {
    pub(super) unsafe fn place_picker(&self, field: B4, compact: bool) {
        let left = field.x;
        let right = field.right();
        let y = field.y - 34;
        let top = if compact { y - 32 } else { y };
        let roles_x = right - 100;
        let app_x = if compact {
            left + 70
        } else {
            roles_x - 48 - 162
        };
        let instance_end = if compact { right } else { app_x - 50 };
        for (id, x, y, w) in [
            (DEV_LABEL, left, top, 68),
            (APP_LABEL, if compact { left } else { app_x - 38 }, y, 36),
            (ROLE_LABEL, roles_x - 38, y, 36),
        ] {
            self.place(
                id,
                B4 {
                    x,
                    y: y + 4,
                    w,
                    h: 22,
                },
            );
        }
        for (id, x, y, w) in [
            (INSTANCE, left + 70, top, instance_end - left - 70),
            (APPLICATION, app_x, y, roles_x - 48 - app_x),
            (ROLE, roles_x, y, 100),
        ] {
            let hwnd = self.control(id);
            let mut rect = mem::zeroed();
            GetWindowRect(hwnd, &mut rect);
            let center = sp(y + 14) - (rect.bottom - rect.top) / 2;
            self.move_control(id, sp(x), center, sp(w), sp(230));
            let width = sp(w.max(if id == INSTANCE { 360 } else { 160 })) as usize;
            if SendMessageW(hwnd, CB_GETDROPPEDWIDTH, 0, 0) as usize != width {
                SendMessageW(hwnd, CB_SETDROPPEDWIDTH, width, 0);
            }
        }
    }

    pub(super) unsafe fn draw_instance(&self, ds: &DRAWITEMSTRUCT) {
        let enabled = ds.itemID == 0
            || self
                .picker
                .instances
                .borrow()
                .get(ds.itemID as usize - 1)
                .is_some_and(|i| i.device_index(&self.devices.borrow()).is_some());
        let selected = enabled && ds.itemState & ODS_SELECTED_RAW != 0;
        let mut r = ds.rcItem;
        let gp = gfx(ds.hDC);
        if !gp.is_null() {
            if selected {
                let mut mark = r;
                InflateRect(&mut mark, -5, -2);
                gp_round_rect(
                    gp,
                    mark,
                    7.0,
                    Some((ACCENT_SOFT, 255)),
                    Some((ACCENT_LINE, 255, 1.0)),
                );
                gp_check(
                    gp,
                    (r.right - 22) as f32,
                    ((r.top + r.bottom) / 2 - 5) as f32,
                    10.0,
                    ACCENT,
                    1.8,
                );
            }
            GdipDeleteGraphics(gp);
        }
        r.left += 12;
        r.right -= 26;
        let color = if !enabled {
            DISABLED_TEXT
        } else if selected {
            ACCENT_DEEP
        } else {
            INK
        };
        draw_text(
            ds.hDC,
            &list_item_text(ds),
            r,
            color,
            self.fonts().regular,
            DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
    }

    pub(super) unsafe fn add_option(&self, id: usize, label: &str) {
        SendMessageW(
            self.control(id),
            CB_ADDSTRING,
            0,
            wide(label).as_ptr() as isize,
        );
    }

    pub(super) unsafe fn choose_option(&self, id: usize, index: usize) {
        SendMessageW(self.control(id), CB_SETCURSEL, index, 0);
    }

    pub(super) unsafe fn init_picker(&self) {
        for role in ROLES {
            self.add_option(ROLE, role.map_or("未标记", AccountKind::label));
        }
        self.clear_picker();
    }

    pub(super) unsafe fn clear_picker(&self) {
        self.picker.instances.borrow_mut().clear();
        self.render_instances();
        self.clear_apps();
    }

    pub(super) unsafe fn app_unavailable(&self) {
        SendMessageW(self.control(APPLICATION), CB_RESETCONTENT, 0, 0);
        self.add_option(APPLICATION, "应用不可用");
        self.choose_option(APPLICATION, 0);
    }

    unsafe fn clear_apps(&self) {
        self.picker.app.set(None);
        self.picker.apps.borrow_mut().clear();
        SendMessageW(self.control(APPLICATION), CB_RESETCONTENT, 0, 0);
        self.add_option(APPLICATION, "请先选择设备");
        self.choose_option(APPLICATION, 0);
        self.choose_option(ROLE, 0);
    }

    pub(super) unsafe fn populate_instances(&self, instances: Vec<Instance>) -> bool {
        self.picker.instances.replace(instances);
        self.picker
            .profiles
            .replace(load_profiles().unwrap_or_default());
        self.render_targets()
    }

    unsafe fn render_instances(&self) {
        SendMessageW(self.control(INSTANCE), CB_RESETCONTENT, 0, 0);
        let rows = self.picker.instances.borrow();
        self.add_option(
            INSTANCE,
            if rows.is_empty() {
                "从下方设备列表选择"
            } else {
                "选择 MuMu 实例"
            },
        );
        let devices = self.devices.borrow();
        let profiles = self.picker.profiles.borrow();
        for row in rows.iter() {
            let roles = row.device_index(&devices).map_or("", |i| {
                profiles::saved_roles(&profiles, Some(row), &devices[i].serial)
            });
            self.add_option(
                INSTANCE,
                &format!("{} · {}{roles}", row.label(), row.status(&devices)),
            );
        }
        self.choose_option(INSTANCE, 0);
    }

    unsafe fn render_targets(&self) -> bool {
        self.render_instances();
        let list = self.control(DEVICES);
        let selected = SendMessageW(list, LB_GETCURSEL, 0, 0);
        SendMessageW(list, LB_RESETCONTENT, 0, 0);
        let ok = self.devices.borrow().iter().all(|device| {
            let instances = self.picker.instances.borrow();
            let instance = self.instance_index(device).map(|i| &instances[i]);
            let name = instance
                .map(Instance::label)
                .unwrap_or_else(|| device.model.clone());
            let roles =
                profiles::saved_roles(&self.picker.profiles.borrow(), instance, &device.serial);
            let label = wide(&format!(
                "{}   [{}]   {name}{roles}",
                device.serial, device.state
            ));
            SendMessageW(list, LB_ADDSTRING, 0, label.as_ptr() as isize) >= 0
        });
        if !ok {
            self.reset_devices();
            self.connection_feedback("无法显示设备列表，请重新刷新。");
            return false;
        }
        SendMessageW(list, LB_SETCURSEL, selected as usize, 0);
        self.sync_picker();
        true
    }

    pub(super) unsafe fn enable_picker(&self, idle: bool) {
        EnableWindow(
            self.control(INSTANCE),
            (idle && !self.picker.instances.borrow().is_empty()) as i32,
        );
        EnableWindow(
            self.control(APPLICATION),
            (idle && self.picker.apps.borrow().len() > 1) as i32,
        );
        EnableWindow(
            self.control(ROLE),
            (idle && self.picker.app.get().is_some()) as i32,
        );
    }

    pub(super) fn instance_index_for_port(&self, port: u16) -> Option<u64> {
        self.picker
            .instances
            .borrow()
            .iter()
            .find(|i| i.port == Some(port))
            .map(|i| i.index)
    }

    pub(super) unsafe fn choose_app_by_package(&self, package: &str) -> Option<GameApp> {
        let app = self
            .picker
            .apps
            .borrow()
            .iter()
            .copied()
            .find(|a| a.package == package)?;
        self.picker.app.set(Some(app));
        self.sync_picker();
        InvalidateRect(self.control(APPLICATION), ptr::null(), 1);
        Some(app)
    }

    fn instance_index(&self, device: &Device) -> Option<usize> {
        let port = ports::local_port(&device.serial)?;
        self.picker
            .instances
            .borrow()
            .iter()
            .position(|i| i.port == Some(port))
    }

    fn profile_key(&self, device: &Device, app: GameApp) -> String {
        let index = self.instance_index(device);
        let instances = self.picker.instances.borrow();
        app.profile_key(index.and_then(|i| instances.get(i)), &device.serial)
    }

    fn role(&self, device: &Device, app: GameApp) -> Option<AccountKind> {
        self.picker
            .profiles
            .borrow()
            .get(&self.profile_key(device, app))
            .copied()
    }

    fn app_label(&self, device: &Device, app: GameApp) -> String {
        let role = self
            .role(device, app)
            .map(|r| format!(" · {}", r.label()))
            .unwrap_or_default();
        format!("{}{role}", app.label())
    }

    pub(super) fn target_label(&self, device: &Device) -> String {
        let base = device_label(device);
        match self.picker.app.get() {
            Some(app) => format!("{base} · {}", self.app_label(device, app)),
            None if self.picker.apps.borrow().is_empty() => format!("{base} · 应用未确认"),
            None => format!("{base} · 请选择应用"),
        }
    }

    pub(super) unsafe fn sync_picker(&self) {
        let device = self.selected();
        let instance = device.as_ref().and_then(|d| self.instance_index(d));
        self.choose_option(INSTANCE, instance.map_or(0, |i| i + 1));
        let app = self.picker.app.get();
        let index = app.and_then(|app| self.picker.apps.borrow().iter().position(|&a| a == app));
        self.choose_option(APPLICATION, index.map_or(0, |i| i + 1));
        let role = device.as_ref().zip(app).and_then(|(d, a)| self.role(d, a));
        self.choose_option(ROLE, ROLES.iter().position(|&r| r == role).unwrap_or(0));
    }

    pub(super) unsafe fn clear_device_selection(&self) {
        SendMessageW(self.control(DEVICES), LB_SETCURSEL, usize::MAX, 0);
        self.clear_apps();
        self.choose_option(INSTANCE, 0);
        self.enable_actions();
    }

    pub(super) unsafe fn select_device(&self) {
        self.clear_apps();
        self.sync_picker();
        InvalidateRect(self.control(DEVICES), ptr::null(), 1);
        if let Some(device) = self.selected() {
            self.set(
                PORT,
                &ports::local_port(&device.serial)
                    .map(|p| p.to_string())
                    .unwrap_or_default(),
            );
            if device.state == "device" {
                self.start(Request::Apps(device));
                return;
            }
            let hint = if device.state == "unauthorized" {
                "设备未授权，请在模拟器里确认调试授权后刷新。"
            } else {
                "设备离线或未就绪，请检查后刷新。"
            };
            self.connection_feedback(&format!("已选择 {}。{hint}", device.serial));
        }
        self.enable_actions();
    }

    pub(super) unsafe fn populate_apps(&self, device: &Device, apps: Vec<GameApp>) {
        self.picker.app.set(if self.startup_panel_active() {
            let package = self.startup.borrow().desired_package();
            apps.iter().copied().find(|a| a.package == package)
        } else {
            match apps.as_slice() {
                [only] => Some(*only),
                _ => None,
            }
        });
        self.picker.apps.replace(apps);
        let profiles = load_profiles();
        let readable = profiles.is_ok();
        let profiles = profiles.unwrap_or_default();
        if profiles != *self.picker.profiles.borrow() {
            self.picker.profiles.replace(profiles);
            if !self.render_targets() {
                return;
            }
        }
        self.refresh_app_options(device);
        let hint = match self.picker.app.get() {
            Some(app) => format!("XXL {}。请核对账号后运行。", self.app_label(device, app)),
            None if self.startup_panel_active() => format!(
                "未检测到所选客户端（{}），请确认已安装后刷新。",
                self.startup.borrow().client_name()
            ),
            None => "检测到多个应用，请先选择目标应用。".to_owned(),
        };
        self.connection_feedback(&format!("已选择 {}。{hint}", device.serial));
        if !readable {
            self.connection_feedback("无法读取账号标记，未覆盖原文件。请检查配置文件与权限。");
        }
    }

    unsafe fn refresh_app_options(&self, device: &Device) {
        SendMessageW(self.control(APPLICATION), CB_RESETCONTENT, 0, 0);
        self.add_option(APPLICATION, "请选择应用");
        for &app in self.picker.apps.borrow().iter() {
            self.add_option(APPLICATION, &self.app_label(device, app));
        }
        self.sync_picker();
    }

    pub(super) unsafe fn change_picker(&self, id: usize) {
        let index = SendMessageW(self.control(id), CB_GETCURSEL, 0, 0) as usize;
        if id == INSTANCE {
            if index == 0 {
                self.clear_device_selection();
                self.set(PORT, "");
                self.connection_feedback("请选择目标实例。");
                return;
            }
            let target = self
                .picker
                .instances
                .borrow()
                .get(index - 1)
                .and_then(|i| i.device_index(&self.devices.borrow()));
            let Some(i) = target else {
                self.sync_picker();
                self.connection_feedback("该实例未启动或无法唯一匹配就绪设备，请检查后刷新。");
                return;
            };
            if SendMessageW(self.control(DEVICES), LB_GETCURSEL, 0, 0) != i as isize {
                SendMessageW(self.control(DEVICES), LB_SETCURSEL, i, 0);
                self.select_device();
            }
            return;
        }
        let Some(device) = self.selected() else {
            self.sync_picker();
            return;
        };
        if id == APPLICATION {
            let app = index
                .checked_sub(1)
                .and_then(|i| self.picker.apps.borrow().get(i).copied());
            if self.picker.app.replace(app) != app {
                self.connection_feedback(&format!("已选择 {}。", self.target_label(&device)));
            }
        } else if let (Some(app), Some(&role)) = (self.picker.app.get(), ROLES.get(index)) {
            if self.role(&device, app) != role {
                let key = self.profile_key(&device, app);
                let result = load_profiles().and_then(|mut profiles| {
                    if let Some(role) = role {
                        profiles.insert(key, role);
                    } else {
                        profiles.remove(&key);
                    }
                    save_config(PROFILE_FILE, &serde_json::to_string_pretty(&profiles)?)?;
                    Ok(profiles)
                });
                match result {
                    Ok(profiles) => {
                        self.picker.profiles.replace(profiles);
                        if !self.render_targets() {
                            return;
                        }
                        self.refresh_app_options(&device);
                        self.connection_feedback(&format!(
                            "已保存 {} 的账号标记。",
                            self.target_label(&device)
                        ));
                    }
                    Err(_) => self.connection_feedback(
                        "无法保存账号标记，已保留原状态。请检查配置文件与权限。",
                    ),
                }
            }
        }
        self.sync_picker();
        self.enable_actions();
    }
}
