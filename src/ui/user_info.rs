use super::*;
use maa_xxl::user_info::{Entry, Mode, Progress};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

pub(super) const INFO_OPEN: usize = 178;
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
pub(super) const INFO_TIP: usize = 189;
pub(super) const INFO_CONTROLS: [usize; 9] = [
    INFO_TITLE,
    INFO_HELP,
    INFO_OUTFITS,
    INFO_ITEMS,
    INFO_CURRENT,
    INFO_STOP,
    INFO_CLEAR,
    INFO_STATUS,
    INFO_RESULTS,
];

#[derive(Default)]
pub(super) struct InfoPanel {
    pub open: Cell<bool>,
    target: RefCell<Option<(Device, GameApp, String)>>,
    found: RefCell<Vec<Entry>>,
    running: RefCell<Option<(Arc<AtomicBool>, Receiver<Progress>)>>,
}

impl InfoPanel {
    pub(super) fn is_running(&self) -> bool {
        self.running.borrow().is_some()
    }
}

impl App {
    pub(super) unsafe fn layout_info(&self, g: &Geometry) {
        let l = g.left;
        for (i, id) in [INFO_DEVICES, INFO_OPEN].into_iter().enumerate() {
            self.place(
                id,
                B4 {
                    x: l.x + 16,
                    y: l.y + 20 + i as i32 * 52,
                    w: l.w - 32,
                    h: 40,
                },
            );
        }
        self.place(
            INFO_TIP,
            B4 {
                x: l.x + 20,
                y: l.y + 140,
                w: l.w - 40,
                h: 186,
            },
        );
        if !self.info.open.get() {
            return;
        }
        let c = g.set_card;
        let (x, w) = (c.x + 22, c.w - 44);
        self.place(
            INFO_TITLE,
            B4 {
                x,
                y: c.y + 18,
                w,
                h: 29,
            },
        );
        self.place(
            INFO_HELP,
            B4 {
                x,
                y: c.y + 54,
                w,
                h: 58,
            },
        );
        let mut left = x;
        for (id, width) in [
            (INFO_OUTFITS, 138),
            (INFO_ITEMS, 138),
            (INFO_CURRENT, 126),
            (INFO_STOP, 90),
            (INFO_CLEAR, 88),
        ] {
            self.place(
                id,
                B4 {
                    x: left,
                    y: c.y + 120,
                    w: width,
                    h: 36,
                },
            );
            left += width + 10;
        }
        self.place(
            INFO_STATUS,
            B4 {
                x,
                y: c.y + 170,
                w,
                h: 48,
            },
        );
        self.place(
            INFO_RESULTS,
            B4 {
                x,
                y: c.y + 225,
                w,
                h: c.h - 248,
            },
        );
    }

    unsafe fn reset_info(&self) {
        self.info.found.borrow_mut().clear();
        self.set(INFO_TITLE, "获取用户信息");
        self.set(INFO_RESULTS, "还没有记录。选择一种识别方式开始。");
        self.set(INFO_STATUS, "本次结果只保留在窗口中。");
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
        let open = self.info.open.get();
        self.set_enabled(INFO_DEVICES, idle && open);
        self.set_enabled(INFO_OPEN, idle && !open);
        for id in [INFO_OUTFITS, INFO_ITEMS, INFO_CURRENT] {
            self.set_enabled(id, idle && open && ready);
        }
        self.set_enabled(INFO_CLEAR, idle && !self.info.found.borrow().is_empty());
        self.set_enabled(
            INFO_STOP,
            self.info
                .running
                .borrow()
                .as_ref()
                .is_some_and(|(stop, _)| !stop.load(Ordering::Acquire)),
        );
        if !ready {
            self.set(INFO_STATUS, "先在“设备工具”连接设备并选择目标应用。");
        }
    }

    pub(super) unsafe fn info_command(&self, id: usize) {
        if self.tab.get() != PAGE_TOOLS || IsWindowEnabled(self.control(id)) == 0 {
            return;
        }
        match id {
            INFO_DEVICES | INFO_OPEN => {
                self.info.open.set(id == INFO_OPEN);
                self.layout();
                self.enable_actions();
            }
            INFO_CLEAR => {
                self.reset_info();
                self.enable_actions();
            }
            INFO_STOP => self.cancel_info(),
            INFO_ITEMS | INFO_OUTFITS | INFO_CURRENT if self.info.open.get() => {
                let Some(d) = self.selected() else { return };
                if self.picker.app.get().is_none() || self.pending.borrow().is_some() {
                    return;
                }
                let mode = match id {
                    INFO_ITEMS => Mode::Items,
                    INFO_OUTFITS => Mode::Outfits,
                    _ => Mode::Current,
                };
                let cancel = Arc::new(AtomicBool::new(false));
                let (tx, rx) = mpsc::channel();
                self.info.running.replace(Some((cancel.clone(), rx)));
                self.set(INFO_STATUS, "正在核对游戏画面，请暂时不要操作模拟器。");
                self.start(Request::Info(d, mode, cancel, tx));
                if self.pending.borrow().is_none() {
                    self.info.running.take();
                    self.set(INFO_STATUS, "未能开始，请在设备工具中检查连接。");
                    self.enable_actions();
                }
            }
            _ => {}
        }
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
        let mut results = self.info.found.borrow_mut();
        for event in rx.try_iter() {
            match event {
                Progress::Status(s) => self.set(INFO_STATUS, &s),
                Progress::Found(entry) => {
                    results.retain(|v| !v.same_selection(&entry));
                    results.insert(0, entry);
                    changed = true;
                }
            }
        }
        if changed {
            let outfits = results
                .iter()
                .filter(|v| matches!(v, Entry::Outfit { .. }))
                .count();
            self.set(
                INFO_TITLE,
                &format!(
                    "获取用户信息    ·    外观 {outfits}    道具 {}",
                    results.len() - outfits
                ),
            );
            self.set(
                INFO_RESULTS,
                &results
                    .iter()
                    .map(Entry::display)
                    .collect::<Vec<_>>()
                    .join("\r\n"),
            );
        }
    }

    pub(super) unsafe fn finish_info(&self, result: &Outcome, discard: bool) {
        if self.info.running.borrow().is_none() {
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
    }
}
