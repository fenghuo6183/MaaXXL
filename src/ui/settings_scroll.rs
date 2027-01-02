//! The settings viewport is independent of the task rail. Rows scroll as units,
//! so the fixed tabs never cover an edit, a combo or a partially visible button.
use super::*;
use startup::*;
use windows_sys::Win32::UI::Controls::SetScrollInfo;
pub(super) const PANEL_SCROLL: usize = 386;
pub(super) const PITCH: i32 = 44;
pub(super) const TAB_FOOTER: i32 = 136;

const STARTUP_ROWS: &[&[usize]] = &[
    &[ST_CLIENT_LABEL, ST_CLIENT, ST_LAUNCH],
    &[AUTO_DETECT, ST_PROFILE_LABEL, ST_PROFILE],
    &[PATH_LABEL, PATH, BROWSE],
    &[PORT_LABEL, PORT, CONNECT, REFRESH],
    &[ST_TOUCH_LABEL, ST_TOUCH, ST_ENHANCE],
    &[ST_MUMU_LABEL, ST_MUMU_PATH, ST_MUMU_BROWSE],
    &[ST_BRIDGE, ST_BRIDGE_LABEL, ST_BRIDGE_INDEX],
    &[ST_MUMU_HINT],
    &[ST_SCREENSHOT],
];
const OPTIONS: &[&[usize]] = &[
    &[ONLY],
    &[NAMES],
    &[RANGE_HINT],
    &[SKILLS],
    &[RUNES],
    &[BAG_CAPTION],
    &[CONSUMABLE],
    &[MATERIAL],
    &[FRAGMENT],
];
const BASIC: &[&[usize]] = &[&[NAME_CAPTION, UPDATE_NAME], &[UPDATE_ROLES], &[UPDATE_BAG]];
#[derive(Default)]
pub(super) struct Viewport {
    pub top: Cell<i32>,
    page: Cell<i32>,
    wheel: Cell<i32>,
}
impl Viewport {
    pub fn reset(&self) {
        self.top.set(0);
        self.wheel.set(0);
    }
    pub fn shows(&self, row: i32) -> bool {
        (self.top.get()..self.top.get() + self.page.get()).contains(&row)
    }
}
impl App {
    fn panel_rows(&self) -> &'static [&'static [usize]] {
        match self.focus_task.get() {
            0 => STARTUP_ROWS,
            i if update_slot(i) && self.config.advanced.get() => OPTIONS,
            i if update_slot(i) => BASIC,
            _ => &[],
        }
    }
    fn max_panel_scroll(&self) -> i32 {
        (self.panel_rows().len() as i32 - self.viewport.page.get()).max(0)
    }
    pub(super) fn scrollbar_gap(&self) -> i32 {
        if self.max_panel_scroll() > 0 {
            20
        } else {
            0
        }
    }
    pub(super) unsafe fn size_settings(&self, g: &Geometry) {
        if self.tab.get() != PAGE_DAILY {
            return;
        }
        let inner = self.task_panel(g).1.inset(14, 10);
        let height = inner.h - TAB_FOOTER - 4;
        let page = ((height + 6) / PITCH).max(1);
        self.viewport.page.set(page);
        self.viewport
            .top
            .set(self.viewport.top.get().min(self.max_panel_scroll()));
        if self.max_panel_scroll() > 0 {
            self.place(
                PANEL_SCROLL,
                B4 {
                    x: inner.right() - 16,
                    y: inner.y,
                    w: 16,
                    h: height,
                },
            );
            let info = SCROLLINFO {
                cbSize: mem::size_of::<SCROLLINFO>() as u32,
                fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
                nMin: 0,
                nMax: self.panel_rows().len() as i32 - 1,
                nPage: page as u32,
                nPos: self.viewport.top.get(),
                nTrackPos: 0,
            };
            SetScrollInfo(self.control(PANEL_SCROLL), SB_CTL, &info, 1);
        }
    }
    pub(super) fn limit_settings(&self, visible: &mut [bool; CONTROL_LIMIT]) {
        visible[PANEL_SCROLL] = self.max_panel_scroll() > 0;
        for (row, ids) in self.panel_rows().iter().enumerate() {
            if !self.viewport.shows(row as i32) {
                for &id in *ids {
                    visible[id] = false;
                }
            }
        }
    }
    unsafe fn panel_to(&self, pos: i32) {
        let pos = pos.clamp(0, self.max_panel_scroll());
        if self.viewport.top.replace(pos) != pos {
            self.layout();
        }
    }
    pub(super) unsafe fn panel_scroll(&self, wp: WPARAM) {
        if self.tab.get() != PAGE_DAILY {
            return;
        }
        let top = self.viewport.top.get();
        let page = self.viewport.page.get();
        self.panel_to(match (wp & 0xffff) as i32 {
            SB_LINEUP => top - 1,
            SB_LINEDOWN => top + 1,
            SB_PAGEUP => top - page,
            SB_PAGEDOWN => top + page,
            SB_TOP => 0,
            SB_BOTTOM => self.max_panel_scroll(),
            SB_THUMBPOSITION | SB_THUMBTRACK => ((wp >> 16) & 0xffff) as i32,
            _ => return,
        });
    }
    pub(super) unsafe fn panel_wheel(&self, wp: WPARAM, lp: LPARAM) -> bool {
        if self.tab.get() != PAGE_DAILY || self.max_panel_scroll() == 0 {
            return false;
        }
        let mut pt = POINT {
            x: lp as i16 as i32,
            y: (lp >> 16) as i16 as i32,
        };
        ScreenToClient(self.hwnd, &mut pt);
        let (w, h) = self.client_size();
        let b = self.task_panel(&Geometry::new(w, h)).1;
        if !(sp(b.x)..sp(b.right())).contains(&pt.x)
            || !(sp(b.y)..sp(b.bottom() - TAB_FOOTER - 10)).contains(&pt.y)
        {
            return false;
        }
        let delta = self.viewport.wheel.get() + (wp >> 16) as i16 as i32;
        self.viewport.wheel.set(delta % WHEEL_DELTA as i32);
        self.panel_to(self.viewport.top.get() - delta / WHEEL_DELTA as i32);
        true
    }
}
