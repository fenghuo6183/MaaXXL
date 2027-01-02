//! The list decides membership and display order. Execution follows that order.
use super::*;
use windows_sys::Win32::UI::{
    Controls::{
        SetScrollInfo, TOOLTIPS_CLASSW, TTF_IDISHWND, TTF_SUBCLASS, TTM_ADDTOOLW, TTS_ALWAYSTIP,
        TTS_NOPREFIX, TTTOOLINFOW,
    },
    Input::KeyboardAndMouse::{ReleaseCapture, SetCapture},
};

// IDs 1–4 are shared by the task runner, shutdown and both update timers.
pub(super) const TASK_DRAG_TIMER: usize = 5;
const DEFAULT_ORDER: [usize; TASK_CONTROLS.len()] = {
    let mut v = [0; COUNT];
    let mut i = 0;
    while i < COUNT {
        v[i] = if i < UPDATE_INDEX {
            [0, 1, 2, 6, 4, 8, 5, 7, 3][i]
        } else {
            i
        };
        i += 1;
    }
    v
};

#[derive(Clone, Copy)]
struct Drag {
    task: usize,
    start_y: i32,
    pointer_y: i32,
    moved: bool,
    slot: usize,
}

pub(super) struct DailyList {
    removed: Cell<[bool; TASK_CONTROLS.len()]>,
    order: Cell<[usize; TASK_CONTROLS.len()]>,
    top: Cell<usize>,
    page: Cell<usize>,
    wheel: Cell<i32>,
    drag: Cell<Option<Drag>>,
    drag_scroll: Cell<i32>,
}

impl Default for DailyList {
    fn default() -> Self {
        Self {
            removed: Cell::new(std::array::from_fn(|i| i >= UPDATE_INDEX)),
            order: Cell::new(DEFAULT_ORDER),
            top: Cell::new(0),
            page: Cell::new(0),
            wheel: Cell::new(0),
            drag: Cell::new(None),
            drag_scroll: Cell::new(0),
        }
    }
}

impl DailyList {
    pub(super) fn includes(&self, index: usize) -> bool {
        self.removed.get().get(index) == Some(&false)
    }

    pub(super) fn indices(&self) -> impl DoubleEndedIterator<Item = usize> + '_ {
        self.order.get().into_iter().filter(|&i| self.includes(i))
    }

    pub(super) fn visible_rows(&self) -> impl Iterator<Item = usize> + '_ {
        self.indices().skip(self.top.get()).take(self.page.get())
    }

    pub(super) fn overflow(&self) -> usize {
        self.indices().count().saturating_sub(self.page.get())
    }

    pub(super) fn resize(&self, g: &Geometry) {
        let rows = ((g.all.y - 10 - g.rows_y) / g.row_step).max(1) as usize;
        self.page.set(rows);
        self.top.set(self.top.get().min(self.overflow()));
        if self.overflow() == 0 {
            self.wheel.set(0);
        }
    }

    pub(super) fn reveal(&self, index: usize) {
        if let Some(row) = self.indices().position(|i| i == index) {
            self.top.set(
                self.top
                    .get()
                    .clamp((row + 1).saturating_sub(self.page.get()), row),
            );
        }
    }

    pub(super) fn dragging(&self) -> bool {
        self.drag.get().is_some()
    }

    pub(super) fn moving(&self, index: usize) -> bool {
        self.drag.get().is_some_and(|d| d.moved && d.task == index)
    }

    pub(super) fn pressing(&self, index: usize) -> bool {
        self.drag.get().is_some_and(|d| d.task == index)
    }

    pub(super) fn drop_slot(&self) -> Option<usize> {
        self.drag.get().filter(|d| d.moved).map(|d| d.slot)
    }

    pub(super) fn cancel_drag(&self) {
        self.drag.set(None);
    }

    pub(super) fn runnable(&self) -> impl Iterator<Item = usize> + '_ {
        self.indices()
    }

    // Off-screen rows still participate. Removed rows never do.
    pub(super) fn selected(&self) -> impl Iterator<Item = usize> + '_ {
        self.runnable().filter(|&i| check_state(TASK_CONTROLS[i]))
    }

    pub(super) fn runnable_count(&self, mode: SortieMode) -> usize {
        self.selected()
            .filter(|&i| TASK_CONTROLS[i] != CHECK_SORTIE || mode.available())
            .count()
    }

    pub(super) fn set_removed(&self, index: usize, removed: bool) {
        let mut items = self.removed.get();
        items[index] = removed;
        self.removed.set(items);
        if !removed {
            let mut order = self.order.get();
            if let Some(position) = order.iter().position(|&i| i == index) {
                order.copy_within(position + 1.., position);
                order[TASK_CONTROLS.len() - 1] = index;
                self.order.set(order);
            }
        }
        set_check_state(TASK_CONTROLS[index], false);
    }

    // Reorder within the displayed page; rows outside the page keep their relative order.
    pub(super) fn reorder(&self, task: usize, slot: usize) -> bool {
        let visible: Vec<usize> = self.visible_rows().collect();
        let from = visible.iter().position(|&i| i == task);
        let rest: Vec<usize> = visible.into_iter().filter(|&i| i != task).collect();
        let insert = if from.is_some_and(|f| slot > f) {
            slot - 1
        } else {
            slot
        };
        let insert = insert.min(rest.len());
        if from == Some(insert) {
            return false;
        }
        let current = self.order.get();
        let Some(old) = current.iter().position(|&i| i == task) else {
            return false;
        };
        let mut items = current.to_vec();
        items.remove(old);
        let at = if insert < rest.len() {
            items
                .iter()
                .position(|&i| i == rest[insert])
                .unwrap_or(items.len())
        } else if let Some(&last) = rest.last() {
            items
                .iter()
                .position(|&i| i == last)
                .map_or(items.len(), |p| p + 1)
        } else {
            items.len()
        };
        items.insert(at, task);
        let next: [usize; TASK_CONTROLS.len()] = match items.try_into() {
            Ok(next) => next,
            Err(_) => return false,
        };
        if next == current {
            return false;
        }
        self.order.set(next);
        true
    }
}

impl App {
    pub(super) unsafe fn task_tooltips(&self) {
        // Windows owns the popup for the lifetime of the main window.
        let tip = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            TOOLTIPS_CLASSW,
            ptr::null(),
            WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX,
            0,
            0,
            0,
            0,
            self.hwnd,
            ptr::null_mut(),
            GetModuleHandleW(ptr::null()),
            ptr::null(),
        );
        if tip.is_null() {
            return;
        }
        for id in std::iter::once(ADD_TASK).chain((0..COUNT).map(remove_id)) {
            let tool = TTTOOLINFOW {
                cbSize: mem::size_of::<TTTOOLINFOW>() as u32,
                uFlags: TTF_IDISHWND | TTF_SUBCLASS,
                hwnd: self.hwnd,
                uId: self.control(id) as usize,
                lpszText: if id == ADD_TASK {
                    w!("添加任务")
                } else {
                    w!("从列表移除")
                }
                .cast_mut(),
                ..mem::zeroed()
            };
            SendMessageW(tip, TTM_ADDTOOLW, 0, &tool as *const _ as isize);
        }
    }

    pub(super) unsafe fn refresh_add_task(&self) {
        let combo = self.control(ADD_TASK);
        SendMessageW(combo, CB_RESETCONTENT, 0, 0);
        let vacant = (UPDATE_INDEX..COUNT).find(|&i| !self.daily.includes(i));
        let missing = vacant.is_some() || (0..UPDATE_INDEX).any(|i| !self.daily.includes(i));
        let placeholder = if missing {
            "添加任务"
        } else {
            "全部任务已在列表"
        };
        SendMessageW(combo, CB_ADDSTRING, 0, wide(placeholder).as_ptr() as isize);
        for (i, task) in TASKS.iter().enumerate() {
            let i = if i == UPDATE_INDEX {
                vacant.unwrap_or(NO_TASK)
            } else {
                i
            };
            if i != NO_TASK && !self.daily.includes(i) {
                let row = SendMessageW(combo, CB_ADDSTRING, 0, wide(task.name).as_ptr() as isize);
                SendMessageW(combo, CB_SETITEMDATA, row as usize, i as isize);
            }
        }
        SendMessageW(combo, CB_SETCURSEL, 0, 0);
    }

    pub(super) unsafe fn enable_daily_list(&self, idle: bool) {
        for (index, id) in TASK_CONTROLS.into_iter().enumerate() {
            let enabled = idle && self.daily.includes(index);
            EnableWindow(self.control(id), enabled.into());
            EnableWindow(self.control(remove_id(index)), enabled.into());
        }
        EnableWindow(self.control(ADD_TASK), idle.into());
        let selectable = idle && self.daily.runnable().next().is_some();
        for id in [ALL, NONE] {
            EnableWindow(self.control(id), selectable.into());
        }
    }

    pub(super) unsafe fn add_task(&self) {
        let combo = self.control(ADD_TASK);
        let row = SendMessageW(combo, CB_GETCURSEL, 0, 0);
        if row <= 0 {
            return;
        }
        let index = SendMessageW(combo, CB_GETITEMDATA, row as usize, 0) as usize;
        if index >= COUNT || self.daily.includes(index) {
            return;
        }
        self.daily.set_removed(index, false);
        if update_slot(index) {
            self.set_update(index, ScanOptions::default());
        }
        self.daily.reveal(index);
        self.refresh_add_task();
        self.set_focus_task(index);
        self.append_log(&format!("已添加“{}”，尚未勾选。", self.row_name(index)));
    }

    pub(super) unsafe fn remove_task(&self, index: usize) {
        if !self.daily.includes(index) {
            return;
        }
        let name = self.row_name(index);
        let previous = self.daily.indices().position(|i| i == index);
        self.daily.set_removed(index, true);
        if update_slot(index) {
            self.remove_update(index);
        }
        if TASK_CONTROLS[index] == CHECK_MARKET {
            for id in MARKET_OPTION_IDS {
                set_check_state(id, false);
            }
        }
        self.refresh_add_task();
        let remaining: Vec<usize> = self.daily.indices().collect();
        let focus = if self.focus_task.get() == index {
            previous
                .and_then(|p| remaining.get(p).or_else(|| remaining.last()).copied())
                .unwrap_or(NO_TASK)
        } else {
            self.focus_task.get()
        };
        self.set_focus_task(focus);
        if focus == NO_TASK {
            SetFocus(self.control(ADD_TASK));
        }
        self.append_log(&format!("已移除“{}”，可从“添加任务”加回。", name));
    }

    unsafe fn scroll_to(&self, top: i32) {
        let top = top.clamp(0, self.daily.overflow() as i32) as usize;
        if self.daily.top.replace(top) != top {
            self.layout();
        }
    }

    pub(super) unsafe fn scroll_tasks(&self, wp: WPARAM) {
        if self.tab.get() != PAGE_DAILY {
            return;
        }
        let pos = self.daily.top.get() as i32;
        let page = self.daily.page.get() as i32;
        self.scroll_to(match (wp & 0xffff) as i32 {
            SB_LINEUP => pos - 1,
            SB_LINEDOWN => pos + 1,
            SB_PAGEUP => pos - page,
            SB_PAGEDOWN => pos + page,
            SB_TOP => 0,
            SB_BOTTOM => self.daily.overflow() as i32,
            SB_THUMBPOSITION | SB_THUMBTRACK => ((wp >> 16) & 0xffff) as i32,
            _ => return,
        });
    }

    pub(super) unsafe fn daily_wheel(&self, wp: WPARAM, lp: LPARAM) -> bool {
        if self.panel_wheel(wp, lp) {
            return true;
        }
        if self.tab.get() != PAGE_DAILY || self.daily.overflow() == 0 {
            return false;
        }
        let mut pt = POINT {
            x: lp as i16 as i32,
            y: (lp >> 16) as i16 as i32,
        };
        ScreenToClient(self.hwnd, &mut pt);
        let (w, h) = self.client_size();
        let g = Geometry::new(w, h);
        if !(sp(g.left.x)..sp(g.left.right())).contains(&pt.x)
            || !(sp(g.rows_y)..sp(g.all.y)).contains(&pt.y)
        {
            return false;
        }
        let delta = self.daily.wheel.get() + (wp >> 16) as i16 as i32;
        self.daily.wheel.set(delta % WHEEL_DELTA as i32);
        self.scroll_to(self.daily.top.get() as i32 - delta / WHEEL_DELTA as i32);
        true
    }

    unsafe fn task_drop_slot(&self, y: i32) -> usize {
        let (w, h) = self.client_size();
        let g = Geometry::new(w, h);
        let rows_y = sp(g.rows_y);
        let step = sp(g.row_step);
        let row_h = sp(g.row_h);
        let mut slot = 0;
        for row in 0..self.daily.visible_rows().count() as i32 {
            if y >= rows_y + row * step + row_h / 2 {
                slot = row as usize + 1;
            } else {
                break;
            }
        }
        slot
    }

    unsafe fn task_drag_scroll(&self, y: i32) {
        let direction = if self.daily.overflow() > 0 {
            let (w, h) = self.client_size();
            let g = Geometry::new(w, h);
            let top = sp(g.rows_y);
            let bottom = sp(g.rows_y + g.row_step * self.daily.page.get() as i32 - 6);
            if y < top + sp(14) {
                -1
            } else if y > bottom - sp(14) {
                1
            } else {
                0
            }
        } else {
            0
        };
        if direction != self.daily.drag_scroll.replace(direction) {
            if direction == 0 {
                KillTimer(self.hwnd, TASK_DRAG_TIMER);
            } else if SetTimer(self.hwnd, TASK_DRAG_TIMER, 70, None) == 0 {
                self.daily.drag_scroll.set(0);
            }
        }
    }

    pub(super) unsafe fn task_drag_tick(&self) {
        let Some(mut drag) = self.daily.drag.get() else {
            return;
        };
        let direction = self.daily.drag_scroll.get();
        if !drag.moved || direction == 0 {
            return;
        }
        let before = self.daily.top.get();
        self.scroll_to(before as i32 + direction);
        if self.daily.top.get() == before {
            self.daily.drag_scroll.set(0);
            KillTimer(self.hwnd, TASK_DRAG_TIMER);
            return;
        }
        drag.slot = self.task_drop_slot(drag.pointer_y);
        self.daily.drag.set(Some(drag));
        InvalidateRect(self.hwnd, ptr::null(), 0);
    }

    pub(super) unsafe fn cancel_task_drag(&self) {
        self.daily.cancel_drag();
        if self.daily.drag_scroll.replace(0) != 0 {
            KillTimer(self.hwnd, TASK_DRAG_TIMER);
        }
        InvalidateRect(self.hwnd, ptr::null(), 0);
        RedrawWindow(
            self.hwnd,
            ptr::null(),
            ptr::null_mut(),
            RDW_INVALIDATE | RDW_ALLCHILDREN,
        );
    }

    pub(super) unsafe fn press_task_name(&self, index: usize, y: i32) {
        if !self.daily.visible_rows().any(|i| i == index) {
            return;
        }
        // Enter and disabled rows only browse; no drag can start while a run is pending.
        if y == 0 || IsWindowEnabled(self.control(TASK_CONTROLS[index])) == 0 {
            self.set_focus_task(index);
            return;
        }
        SetCapture(self.hwnd);
        self.daily.drag.set(Some(Drag {
            task: index,
            start_y: y,
            pointer_y: y,
            moved: false,
            slot: 0,
        }));
        // Give immediate pressed feedback under the pointer while capture is held.
        InvalidateRect(self.hwnd, ptr::null(), 0);
        RedrawWindow(
            self.hwnd,
            ptr::null(),
            ptr::null_mut(),
            RDW_INVALIDATE | RDW_ALLCHILDREN,
        );
    }

    pub(super) unsafe fn move_task_pointer(&self, y: i32, released: bool) {
        let Some(mut drag) = self.daily.drag.get() else {
            return;
        };
        let was_moved = drag.moved;
        let old_slot = drag.slot;
        drag.pointer_y = y;
        if (y - drag.start_y).abs() > sp(6) {
            drag.moved = true;
        }
        if drag.moved {
            drag.slot = self.task_drop_slot(y);
            self.daily.drag.set(Some(drag));
            if !released {
                self.task_drag_scroll(y);
                if !was_moved || old_slot != drag.slot {
                    RedrawWindow(
                        self.hwnd,
                        ptr::null(),
                        ptr::null_mut(),
                        RDW_INVALIDATE | RDW_ALLCHILDREN,
                    );
                }
            }
        }
        if released {
            let changed = drag.moved && self.daily.reorder(drag.task, drag.slot);
            self.cancel_task_drag();
            ReleaseCapture();
            if changed {
                self.daily_changed();
                let position = self
                    .daily
                    .indices()
                    .position(|i| i == drag.task)
                    .unwrap_or(0)
                    + 1;
                self.append_log(&format!(
                    "已调整任务顺序：“{}”现在排在第 {position} 项。",
                    self.row_name(drag.task)
                ));
            }
            self.set_focus_task(drag.task);
        }
    }

    pub(super) unsafe fn layout_daily_list(&self, g: &Geometry) {
        self.place(
            TASKS_TITLE,
            B4 {
                x: g.left.x + 16,
                y: g.tasks_title_y,
                w: 78,
                h: 26,
            },
        );
        // A ComboBox includes the popup in its requested height. Account for
        // the native frame so the closed face matches the adjacent buttons.
        let combo = self.control(ADD_TASK);
        let mut rc = mem::zeroed::<RECT>();
        GetWindowRect(combo, &mut rc);
        let field = SendMessageW(combo, CB_GETITEMHEIGHT, usize::MAX, 0);
        let height = field + (sp(g.add_task.h) - (rc.bottom - rc.top)) as isize;
        if height != field {
            SendMessageW(combo, CB_SETITEMHEIGHT, usize::MAX, height);
        }
        let item_height = sp(30) as isize;
        if SendMessageW(combo, CB_GETITEMHEIGHT, 0, 0) != item_height {
            SendMessageW(combo, CB_SETITEMHEIGHT, 0, item_height);
        }
        let dropped_width = sp(144) as usize;
        if SendMessageW(combo, CB_GETDROPPEDWIDTH, 0, 0) as usize != dropped_width {
            SendMessageW(combo, CB_SETDROPPEDWIDTH, dropped_width, 0);
        }
        self.place(
            ADD_TASK,
            B4 {
                h: 320,
                ..g.add_task
            },
        );
        let scroll_width = if self.daily.overflow() > 0 {
            let scroll = self.control(TASK_SCROLL);
            self.place(
                TASK_SCROLL,
                B4 {
                    x: g.left.right() - 24,
                    y: g.rows_y,
                    w: 16,
                    h: g.row_step * self.daily.page.get() as i32 - 6,
                },
            );
            let info = SCROLLINFO {
                cbSize: mem::size_of::<SCROLLINFO>() as u32,
                fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
                nMin: 0,
                nMax: self.daily.indices().count() as i32 - 1,
                nPage: self.daily.page.get() as u32,
                nPos: self.daily.top.get() as i32,
                nTrackPos: 0,
            };
            SetScrollInfo(scroll, SB_CTL, &info, 1);
            18
        } else {
            0
        };
        for (row, index) in self.daily.visible_rows().enumerate() {
            let y = g.rows_y + row as i32 * g.row_step;
            self.place(
                TASK_CONTROLS[index],
                B4 {
                    x: g.left.x + 10,
                    y,
                    w: g.left.w - 56 - scroll_width,
                    h: g.row_h,
                },
            );
            self.place(
                remove_id(index),
                B4 {
                    x: g.left.right() - 42 - scroll_width,
                    y,
                    w: 32,
                    h: g.row_h,
                },
            );
        }
    }
}

// Keep native list navigation, cancellation and accessibility on the combo.
// The closed face is a task action, independent of the highlighted menu item.
pub(super) unsafe fn paint_add_task(hwnd: HWND, dc: HDC, _: &COMBOBOXINFO) {
    let mut rc = mem::zeroed::<RECT>();
    GetClientRect(hwnd, &mut rc);
    let Some(app) = (GetWindowLongPtrW(GetParent(hwnd), GWLP_USERDATA) as *const App).as_ref()
    else {
        return;
    };
    app.paint_child_scene(dc, hwnd);
    let rect = rect_logical(rc);
    let enabled = IsWindowEnabled(hwnd) != 0;
    let active = GetFocus() == hwnd || SendMessageW(hwnd, CB_GETDROPPEDSTATE, 0, 0) != 0;
    let pressed = SendMessageW(hwnd, CB_GETDROPPEDSTATE, 0, 0) != 0;
    let hovered = hover_id() == ADD_TASK;
    let gp = gfx(dc);
    if !gp.is_null() {
        let x = rect.right / 2;
        let y = rect.bottom / 2;
        let disc = RECT {
            left: x - 15,
            top: y - 15,
            right: x + 15,
            bottom: y + 15,
        };
        let fill = if !enabled {
            rgb(214, 221, 234)
        } else if pressed {
            ACCENT_PRESSED
        } else if active || hovered {
            ACCENT_HOVER
        } else {
            ACCENT
        };
        if enabled {
            gp_shadow(gp, disc, 15.0, if pressed { 8 } else { 22 });
        }
        gp_ellipse(gp, disc, Some((fill, 255)), None);
        let (fx, fy) = (x as f32, y as f32);
        let glyph = if enabled { CARD } else { FAINT };
        gp_line(gp, fx - 6.0, fy, fx + 6.0, fy, glyph, 255, 1.9);
        gp_line(gp, fx, fy - 6.0, fx, fy + 6.0, glyph, 255, 1.9);
        if GetFocus() == hwnd {
            gp_ellipse(
                gp,
                RECT {
                    left: disc.left - 3,
                    top: disc.top - 3,
                    right: disc.right + 3,
                    bottom: disc.bottom + 3,
                },
                None,
                Some((ACCENT, 170, 1.5)),
            );
        }
        GdipDeleteGraphics(gp);
    }
}
