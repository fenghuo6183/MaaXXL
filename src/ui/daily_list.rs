//! The list decides membership only. The existing run order and checkbox state stay separate.
use super::*;

#[derive(Default)]
pub(super) struct DailyList {
    removed: Cell<[bool; TASK_CONTROLS.len()]>,
}

impl DailyList {
    pub(super) fn includes(&self, index: usize) -> bool {
        self.removed.get().get(index) == Some(&false)
    }

    pub(super) fn indices(&self) -> impl DoubleEndedIterator<Item = usize> + '_ {
        (0..TASK_CONTROLS.len()).filter(|&i| self.includes(i))
    }

    pub(super) fn runnable(&self) -> impl Iterator<Item = usize> + '_ {
        RUN_ORDER.into_iter().filter(|&i| self.includes(i))
    }

    pub(super) fn runnable_count(&self, mode: SortieMode) -> usize {
        self.runnable()
            .filter(|&i| check_state(TASK_CONTROLS[i]) && (i != 3 || mode.available()))
            .count()
    }

    fn set_removed(&self, index: usize, removed: bool) {
        let mut items = self.removed.get();
        items[index] = removed;
        self.removed.set(items);
        set_check_state(TASK_CONTROLS[index], false);
    }
}

impl App {
    pub(super) unsafe fn refresh_add_task(&self) {
        let combo = self.control(ADD_TASK);
        SendMessageW(combo, CB_RESETCONTENT, 0, 0);
        SendMessageW(combo, CB_ADDSTRING, 0, wide("添加任务").as_ptr() as isize);
        for (i, task) in TASKS.iter().enumerate() {
            if !self.daily.includes(i) {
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
            EnableWindow(self.control(REMOVE_TASK + index), enabled.into());
        }
        EnableWindow(
            self.control(ADD_TASK),
            (idle && self.daily.removed.get().contains(&true)).into(),
        );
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
        if index >= TASKS.len() || self.daily.includes(index) {
            return;
        }
        self.daily.set_removed(index, false);
        self.refresh_add_task();
        self.set_focus_task(index);
        self.append_log(&format!("已添加“{}”，尚未勾选。", TASKS[index].name));
    }

    pub(super) unsafe fn remove_task(&self, index: usize) {
        if !self.daily.includes(index) {
            return;
        }
        self.daily.set_removed(index, true);
        if TASK_CONTROLS[index] == CHECK_MARKET {
            for id in MARKET_OPTION_IDS {
                set_check_state(id, false);
            }
        }
        self.refresh_add_task();
        let focus = if self.focus_task.get() == index {
            self.daily
                .indices()
                .find(|&i| i > index)
                .or_else(|| self.daily.indices().next_back())
                .unwrap_or(NO_TASK)
        } else {
            self.focus_task.get()
        };
        self.set_focus_task(focus);
        self.append_log(&format!(
            "已移除“{}”，可从“添加任务”加回。",
            TASKS[index].name
        ));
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
        self.place(
            ADD_TASK,
            B4 {
                x: g.left.right() - 102,
                y: g.tasks_title_y - 1,
                w: 90,
                h: 280,
            },
        );
        for (row, index) in self.daily.indices().enumerate() {
            let y = g.rows_y + row as i32 * g.row_step;
            self.place(
                TASK_CONTROLS[index],
                B4 {
                    x: g.left.x + 10,
                    y,
                    w: g.left.w - 68,
                    h: g.row_h,
                },
            );
            self.place(
                REMOVE_TASK + index,
                B4 {
                    x: g.left.right() - 54,
                    y,
                    w: 44,
                    h: g.row_h,
                },
            );
        }
    }
}
