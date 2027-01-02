//! The tools tabs and daily update share a reader and device-scoped records.
use super::*;
use maa_xxl::user_info::{Entry, Mode, Progress};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

pub(super) const INFO_START: usize = 178;
pub(super) const INFO_DEVICES: usize = 179;
pub(super) const INFO_TITLE: usize = 180;
pub(super) const INFO_HELP: usize = 181;
pub(super) const INFO_OUTFITS: usize = 182;
pub(super) const INFO_ITEMS: usize = 183;
pub(super) const INFO_CURRENT: usize = 184;
pub(super) const INFO_STOP: usize = 185;
pub(super) const INFO_CLEAR: usize = 186;
pub(super) const INFO_STATUS: usize = 187;
pub(super) const INFO_RESULTS: usize = 188;
pub(super) const INFO_TABS: [usize; 3] = [INFO_OUTFITS, INFO_ITEMS, INFO_DEVICES];
pub(super) const INFO_CONTROLS: [usize; 8] = [
    INFO_TITLE,
    INFO_HELP,
    INFO_START,
    INFO_CURRENT,
    INFO_STOP,
    INFO_CLEAR,
    INFO_STATUS,
    INFO_RESULTS,
];

pub(super) type InfoChannel = (Arc<AtomicBool>, mpsc::Sender<Progress>);

pub(super) struct InfoPanel {
    pub tab: Cell<usize>,
    target: RefCell<Option<(Device, GameApp, String)>>,
    found: RefCell<Vec<Entry>>,
    running: RefCell<Option<(Arc<AtomicBool>, Receiver<Progress>)>>,
}

impl Default for InfoPanel {
    fn default() -> Self {
        Self {
            tab: Cell::new(INFO_OUTFITS),
            target: RefCell::default(),
            found: RefCell::default(),
            running: RefCell::default(),
        }
    }
}

impl InfoPanel {
    pub(super) fn is_running(&self) -> bool {
        self.running.borrow().is_some()
    }
    pub(super) fn recognition(&self) -> bool {
        self.tab.get() != INFO_DEVICES
    }
    fn matches(&self, entry: &Entry) -> bool {
        matches!(
            (self.tab.get(), entry),
            (INFO_OUTFITS, Entry::Outfit { .. }) | (INFO_ITEMS, Entry::Item { .. })
        )
    }
}

pub(super) fn update_label(roles: bool, bag: bool) -> &'static str {
    match (roles, bag) {
        (true, true) => "角色识别、背包识别",
        (true, false) => "角色识别",
        (false, true) => "背包识别",
        (false, false) => "请至少选择一项",
    }
}

pub(super) fn update_mode() -> Option<Mode> {
    let (roles, bag) = (check_state(UPDATE_ROLES), check_state(UPDATE_BAG));
    (roles || bag).then_some(Mode::Daily { roles, bag })
}

pub(super) fn update_note() -> String {
    let choice = update_label(check_state(UPDATE_ROLES), check_state(UPDATE_BAG));
    format!("{choice}\r\n\r\n从大厅开始，逐个核对当前屏幕的完整条目，完成后返回大厅。\r\n\r\n角色的造型状态和道具持有数可在“工具”里分别查看。不会使用道具、解锁或换装。")
}

impl Geometry {
    /// Reserve a subtab row under the existing main tabs. Reuse the settings
    /// form's spacing and available width for the device tab.
    pub(super) fn for_tools(mut self) -> Self {
        let shift = self.set_card.x - self.left.x;
        let dy = 50;
        self.set_card.x -= shift;
        self.set_card.w += shift;
        self.set_card.y += dy;
        self.set_card.h -= dy;
        for field in [
            &mut self.set_path_box,
            &mut self.set_port_box,
            &mut self.set_connect,
            &mut self.set_refresh,
            &mut self.set_diagnose,
            &mut self.set_devices,
        ] {
            field.y += dy;
            field.x -= shift;
        }
        self.set_path_box.w += shift;
        self.set_browse.y += dy;
        self.set_devices.w += shift;
        self.set_devices.h = self
            .set_devices
            .h
            .min(self.set_card.bottom() - self.set_devices.y - 18);
        self
    }
}

pub(super) fn info_results_box(c: B4) -> B4 {
    B4 {
        x: c.x + 20,
        y: c.y + 60,
        w: c.w - 40,
        h: c.h - 172,
    }
}

impl App {
    pub(super) unsafe fn draw_info_tab(&self, ds: &DRAWITEMSTRUCT, id: usize) {
        let active = self.info.tab.get() == id;
        let hot = hover_id() == id;
        let r = ds.rcItem;
        let gp = gfx(ds.hDC);
        if !gp.is_null() {
            if active || hot {
                let color = if active { ACCENT_SOFT } else { INNER_BG };
                gp_round_rect(
                    gp,
                    r,
                    9.0,
                    Some((color, if active { 235 } else { 162 })),
                    None,
                );
            }
            if active {
                gp_line(
                    gp,
                    (r.left + 25) as f32,
                    (r.bottom - 2) as f32,
                    (r.right - 25) as f32,
                    (r.bottom - 2) as f32,
                    ACCENT,
                    245,
                    2.5,
                );
            }
            GdipDeleteGraphics(gp);
        }
        draw_text(
            ds.hDC,
            &self.text(id),
            r,
            if active { ACCENT_DEEP } else { INK_2 },
            if active {
                self.fonts().semibold
            } else {
                self.fonts().medium
            },
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
    }

    pub(super) unsafe fn layout_info(&self, g: &Geometry) {
        let c = g.set_card;
        let x = c.x + (c.w - 3 * 124 - 2 * 10) / 2;
        for (i, id) in INFO_TABS.into_iter().enumerate() {
            self.place(
                id,
                B4 {
                    x: x + i as i32 * 134,
                    y: c.y - 46,
                    w: 124,
                    h: 36,
                },
            );
        }
        if !self.info.recognition() {
            return;
        }
        let (left, right) = (c.x + 24, c.right() - 24);
        self.place(
            INFO_TITLE,
            B4 {
                x: left,
                y: c.y + 16,
                w: 255,
                h: 28,
            },
        );
        self.place(
            INFO_STATUS,
            B4 {
                x: left + 268,
                y: c.y + 19,
                w: c.w - 316,
                h: 30,
            },
        );
        self.place(INFO_RESULTS, info_results_box(c).inset(10, 9));
        let bottom = c.bottom();
        self.place(
            INFO_CURRENT,
            B4 {
                x: left,
                y: bottom - 90,
                w: 148,
                h: 32,
            },
        );
        self.place(
            INFO_CLEAR,
            B4 {
                x: left + 166,
                y: bottom - 90,
                w: 100,
                h: 32,
            },
        );
        self.place(
            INFO_HELP,
            B4 {
                x: left,
                y: bottom - 48,
                w: c.w - 370,
                h: 42,
            },
        );
        self.place(
            INFO_STOP,
            B4 {
                x: right - 306,
                y: bottom - 73,
                w: 110,
                h: 40,
            },
        );
        self.place(
            INFO_START,
            B4 {
                x: right - 180,
                y: bottom - 80,
                w: 180,
                h: 54,
            },
        );
    }

    unsafe fn render_info(&self) {
        if !self.info.recognition() {
            return;
        }
        let entries = self.info.found.borrow();
        let lines = entries
            .iter()
            .filter(|e| self.info.matches(e))
            .map(Entry::display)
            .collect::<Vec<_>>();
        let roles = self.info.tab.get() == INFO_OUTFITS;
        let title = if roles {
            "角色识别"
        } else {
            "背包识别"
        };
        let unit = if roles { "个造型" } else { "种道具" };
        self.set(
            INFO_TITLE,
            &format!("{title}    ·    {} {unit}", lines.len()),
        );
        let help = match (roles, check_state(INFO_CURRENT)) {
            (true, false) => {
                "从大厅或伙伴列表开始。依次打开伙伴卡和右上角衣架，查看本屏可识别的造型。"
            }
            (false, false) => "从大厅或背包开始。逐个核对本屏道具的名称和持有数量，翻页后可继续。",
            (true, true) => "打开伙伴卡右上角的衣架，选中带有伙伴名的造型后开始识别。",
            (false, true) => "在背包中点开一件道具的详情，再开始识别。",
        };
        self.set(INFO_HELP, help);
        let content = if lines.is_empty() {
            if roles {
                "暂无角色记录。识别后将在这里显示伙伴、造型和解锁状态。"
            } else {
                "暂无背包记录。识别后将在这里显示道具名称和持有数量。"
            }
            .to_string()
        } else {
            lines.join("\r\n")
        };
        self.set(INFO_RESULTS, &content);
    }

    unsafe fn reset_info(&self) {
        self.info.found.borrow_mut().clear();
        self.set(INFO_STATUS, "本次记录仅保留在窗口中。");
        self.render_info();
    }

    pub(super) unsafe fn enable_info(&self, idle: bool, ready: bool) {
        let target = self
            .selected()
            .zip(self.picker.app.get())
            .map(|(d, a)| (d, a, self.text(PATH)));
        if *self.info.target.borrow() != target {
            self.cancel_info();
            self.info.target.replace(target);
            self.reset_info();
        }
        let active = self.info.recognition();
        for id in INFO_TABS {
            self.set_enabled(id, idle);
        }
        self.set_enabled(INFO_START, idle && active && ready);
        self.set_enabled(INFO_CURRENT, idle && active);
        self.set_enabled(
            INFO_CLEAR,
            idle && active
                && self
                    .info
                    .found
                    .borrow()
                    .iter()
                    .any(|e| self.info.matches(e)),
        );
        self.set_enabled(
            INFO_STOP,
            self.info
                .running
                .borrow()
                .as_ref()
                .is_some_and(|(stop, _)| !stop.load(Ordering::Acquire)),
        );
        if !ready {
            self.set(INFO_STATUS, "请先在“设备工具”连接设备并选择目标应用。");
        }
    }

    pub(super) unsafe fn info_command(&self, id: usize) {
        if IsWindowEnabled(self.control(id)) == 0 {
            return;
        }
        if id == INFO_STOP {
            self.cancel_info();
            return;
        }
        if self.tab.get() != PAGE_TOOLS {
            return;
        }
        match id {
            INFO_OUTFITS | INFO_ITEMS | INFO_DEVICES => {
                self.info.tab.set(id);
                self.set(INFO_STATUS, "本次记录仅保留在窗口中。");
                self.render_info();
                self.layout();
                for tab in INFO_TABS {
                    InvalidateRect(self.control(tab), ptr::null(), 0);
                }
                self.enable_actions();
            }
            INFO_CURRENT => {
                set_check_state(id, !check_state(id));
                InvalidateRect(self.control(id), ptr::null(), 0);
                self.render_info();
            }
            INFO_CLEAR => {
                self.info
                    .found
                    .borrow_mut()
                    .retain(|v| !self.info.matches(v));
                self.render_info();
                self.set(INFO_STATUS, "已清空当前分类的记录。");
                self.enable_actions();
            }
            INFO_START if self.info.recognition() => {
                let Some(d) = self.selected() else {
                    return;
                };
                if self.picker.app.get().is_none() || self.pending.borrow().is_some() {
                    return;
                }
                let mode = match (self.info.tab.get(), check_state(INFO_CURRENT)) {
                    (INFO_OUTFITS, true) => Mode::CurrentOutfit,
                    (INFO_ITEMS, true) => Mode::CurrentItem,
                    (INFO_OUTFITS, false) => Mode::Outfits,
                    _ => Mode::Items,
                };
                self.start(Request::Info(d, mode, None));
                if self.pending.borrow().is_none() {
                    self.set(INFO_STATUS, "无法启动，请检查设备连接。");
                }
            }
            _ => {}
        }
    }

    // Only start the receiver once this task reaches the front of the queue.
    pub(super) unsafe fn begin_info(&self, mode: Mode) -> InfoChannel {
        let flag = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        self.info.running.replace(Some((flag.clone(), rx)));
        if let Mode::Daily { roles, .. } = mode {
            self.info
                .tab
                .set(if roles { INFO_OUTFITS } else { INFO_ITEMS });
            self.render_info();
        }
        self.set(INFO_STATUS, "正在核对游戏画面，请暂时不要操作模拟器。");
        self.layout();
        (flag, tx)
    }

    pub(super) unsafe fn cancel_info(&self) {
        if let Some((flag, _)) = self.info.running.borrow().as_ref() {
            flag.store(true, Ordering::Release);
            self.set_enabled(INFO_STOP, false);
            self.set(INFO_STATUS, "正在停止，不再进入下一项。");
        }
    }

    pub(super) unsafe fn info_progress(&self) {
        let run = self.info.running.borrow();
        let Some((_, rx)) = run.as_ref() else {
            return;
        };
        let mut changed = false;
        for event in rx.try_iter() {
            match event {
                Progress::Status(s) => self.set(INFO_STATUS, &s),
                Progress::Found(entry) => {
                    let mut results = self.info.found.borrow_mut();
                    results.retain(|v| !v.same_selection(&entry));
                    results.insert(0, entry);
                    changed = true;
                }
            }
        }
        if changed {
            self.render_info();
        }
    }

    pub(super) unsafe fn finish_info(&self, result: &Outcome, discard: bool) {
        if !self.info.is_running() {
            return;
        }
        if !discard {
            self.info_progress();
        }
        self.info.running.take();
        let message = match result {
            Ok(Response::Info(Ok(s) | Err(s))) if !discard => s.as_str(),
            Err(e) if !discard => e.as_str(),
            _ => {
                self.reset_info();
                "设备或应用已变化，请核对后重新识别。"
            }
        };
        self.set(INFO_STATUS, message);
        self.layout();
    }
}
