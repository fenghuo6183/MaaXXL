//! Each update has a stable slot. Its position in the rail is independent of its identity.
use super::*;
use maa_xxl::user_info::ScanOptions;
use serde::{Deserialize, Serialize};

pub(super) const UPDATE_SLOTS: usize = 32;
pub(super) const COUNT: usize = UPDATE_INDEX + UPDATE_SLOTS;
pub(super) const UPDATE_NAME: usize = 372;
pub(super) const UPDATE_RUN: usize = 373;
pub(super) const UPDATE_GENERAL: usize = 385;
pub(super) const UPDATE_ADV: usize = 374;
pub(super) const ONLY: usize = 375;
pub(super) const NAMES: usize = 376;
pub(super) const SKILLS: usize = 377;
pub(super) const RUNES: usize = 378;
pub(super) const CONSUMABLE: usize = 379;
pub(super) const MATERIAL: usize = 380;
pub(super) const FRAGMENT: usize = 381;
pub(super) const NAME_CAPTION: usize = 382;
pub(super) const BAG_CAPTION: usize = 383;
pub(super) const RANGE_HINT: usize = 384;
pub(super) const FILE: &str = "daily-list.json";
pub(super) const BACKUP: &str = "daily-list.backup.json";
pub(super) const EXTRA_CHECKS: [usize; 6] = [ONLY, SKILLS, RUNES, CONSUMABLE, MATERIAL, FRAGMENT];
pub(super) const SAVE_TIMER: usize = 6;

pub(super) const fn remove_id(i: usize) -> usize {
    if i <= UPDATE_INDEX {
        REMOVE_TASK + i
    } else {
        450 + i - UPDATE_INDEX - 1
    }
}
pub(super) fn removed_index(id: usize) -> Option<usize> {
    if (REMOVE_TASK..=REMOVE_TASK + UPDATE_INDEX).contains(&id) {
        Some(id - REMOVE_TASK)
    } else if (450..450 + UPDATE_SLOTS - 1).contains(&id) {
        Some(UPDATE_INDEX + 1 + id - 450)
    } else {
        None
    }
}
pub(super) fn update_slot(i: usize) -> bool {
    (UPDATE_INDEX..COUNT).contains(&i)
}
#[derive(Clone, Debug, Deserialize, Serialize)]
struct Row {
    slot: usize,
    checked: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    update: Option<ScanOptions>,
}
#[derive(Deserialize, Serialize)]
struct Settings {
    version: u8,
    rows: Vec<Row>,
    mode: usize,
    hard: bool,
    chapter: String,
    stage: String,
}
impl Settings {
    fn parse(raw: &str) -> Option<Self> {
        let data: Self = serde_json::from_str(raw).ok()?;
        let mut used = BTreeSet::new();
        if data.version != 1
            || mode_from_control(data.mode).is_none()
            || data.rows.iter().any(|row| {
                row.slot >= COUNT
                    || !used.insert(row.slot)
                    || row.update.is_some() != update_slot(row.slot)
                    || row.update.as_ref().is_some_and(|s| {
                        s.name.chars().count() > 32
                            || s.names.len() > 512
                            || s.names.iter().any(|n| n.chars().count() > 100)
                    })
            })
        {
            return None;
        }
        Some(data)
    }
}

#[derive(Default)]
pub(super) struct Config {
    updates: RefCell<HashMap<usize, ScanOptions>>,
    pub(super) advanced: Cell<bool>,
    dirty: Cell<bool>,
    last: RefCell<Option<String>>,
}
impl App {
    pub(super) unsafe fn restore_daily(&self) {
        let read = |file| config_path(file).and_then(|p| std::fs::read_to_string(p).ok());
        let primary = read(FILE);
        let existing = primary.is_some() || config_path(FILE).is_some_and(|p| p.exists());
        let mut raw = primary.clone();
        let mut data = raw.as_deref().and_then(Settings::parse);
        if data.is_none() && existing {
            raw = read(BACKUP);
            data = raw.as_deref().and_then(Settings::parse);
            self.append_log(if data.is_some() {
                "日常配置损坏，已载入上次备份。"
            } else {
                "日常配置无法读取，使用默认列表。原件保留至下次修改。"
            });
        }
        self.config.last.replace(primary);
        let Some(data) = data else { return };
        for i in 0..COUNT {
            self.daily.set_removed(i, true);
        }
        for row in data.rows {
            self.daily.set_removed(row.slot, false);
            set_check_state(TASK_CONTROLS[row.slot], row.checked);
            if let Some(opts) = row.update {
                self.set_update(row.slot, opts);
            }
        }
        self.sortie_mode
            .set(mode_from_control(data.mode).unwrap_or(SortieMode::Activity));
        self.sortie_difficulty.set(if data.hard {
            StoryDifficulty::Hard
        } else {
            StoryDifficulty::Normal
        });
        self.set(SORTIE_CHAPTER, &data.chapter);
        self.set(SORTIE_STAGE, &data.stage);
        self.refresh_add_task();
        self.set_focus_task(self.daily.indices().next().unwrap_or(NO_TASK));
    }
    pub(super) unsafe fn daily_changed(&self) {
        self.config.dirty.set(true);
        SetTimer(self.hwnd, SAVE_TIMER, 300, None);
    }
    pub(super) unsafe fn save_daily(&self) {
        KillTimer(self.hwnd, SAVE_TIMER);
        if !self.config.dirty.get() {
            return;
        }
        let data = Settings {
            version: 1,
            rows: self
                .daily
                .indices()
                .map(|slot| Row {
                    slot,
                    checked: check_state(TASK_CONTROLS[slot]),
                    update: self.config.updates.borrow().get(&slot).cloned(),
                })
                .collect(),
            mode: SORTIE_MODE_CONTROLS
                .into_iter()
                .find(|&id| mode_from_control(id) == Some(self.sortie_mode.get()))
                .unwrap_or(SORTIE_MODE_ACTIVITY),
            hard: self.sortie_difficulty.get() == StoryDifficulty::Hard,
            chapter: self.text(SORTIE_CHAPTER),
            stage: self.text(SORTIE_STAGE),
        };
        // Never persist market spending or completion actions. A second window must not overwrite a newer file.
        let result = (|| -> std::io::Result<()> {
            let path = config_path(FILE).ok_or_else(|| std::io::Error::other("找不到配置目录"))?;
            let raw = serde_json::to_string_pretty(&data)?;
            let old = match std::fs::read_to_string(&path) {
                Ok(s) => Some(s),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => return Err(e),
            };
            if old != *self.config.last.borrow() {
                return Err(std::io::Error::other(
                    "其他窗口已更新日常列表，请重新打开程序",
                ));
            }
            if let Some(prev) = old.filter(|p| p != &raw) {
                if Settings::parse(&prev).is_some() {
                    save_config(BACKUP, &prev)?;
                } else {
                    std::fs::copy(
                        &path,
                        path.with_extension(format!("damaged-{}.json", std::process::id())),
                    )?;
                }
            }
            save_config(FILE, &raw)?;
            self.config.last.replace(Some(raw));
            self.config.dirty.set(false);
            Ok(())
        })();
        if let Err(e) = result {
            self.append_log(&format!("日常设置未保存：{e}"));
        }
    }
    pub(super) fn update_options(&self, i: usize) -> Option<ScanOptions> {
        self.config.updates.borrow().get(&i).cloned()
    }
    pub(super) fn row_name(&self, i: usize) -> String {
        self.update_options(i)
            .map(|c| c.title(i - UPDATE_INDEX + 1))
            .unwrap_or_else(|| TASKS[i.min(UPDATE_INDEX)].name.to_owned())
    }
    pub(super) unsafe fn set_update(&self, i: usize, opts: ScanOptions) {
        let title = opts.title(i - UPDATE_INDEX + 1);
        self.config.updates.borrow_mut().insert(i, opts);
        self.set(TASK_CONTROLS[i], &title);
        self.set(remove_id(i), &format!("移除{title}"));
    }
    pub(super) fn remove_update(&self, i: usize) {
        self.config.updates.borrow_mut().remove(&i);
    }
    pub(super) fn valid_updates(&self) -> bool {
        self.daily
            .selected()
            .filter(|&i| update_slot(i))
            .all(|i| self.update_options(i).is_some_and(|o| o.valid()))
    }
    pub(super) unsafe fn show_update(&self, i: usize) {
        let Some(opts) = self.update_options(i) else {
            return;
        };
        self.set(UPDATE_NAME, &opts.name);
        self.set(NAMES, &opts.names.join("、"));
        for (id, value) in [
            UPDATE_ROLES,
            UPDATE_BAG,
            ONLY,
            SKILLS,
            RUNES,
            CONSUMABLE,
            MATERIAL,
            FRAGMENT,
        ]
        .into_iter()
        .zip([
            opts.roles,
            opts.bag,
            opts.only,
            opts.skills,
            opts.runes,
            opts.categories[0],
            opts.categories[1],
            opts.categories[2],
        ]) {
            set_check_state(id, value);
            InvalidateRect(self.control(id), ptr::null(), 0);
        }
        self.set(DETAIL_BODY, &opts.note());
    }
    pub(super) unsafe fn update_controls(&self, visible: &mut [bool; CONTROL_LIMIT]) {
        let advanced = self.config.advanced.get();
        visible[UPDATE_GENERAL] = true;
        visible[UPDATE_ADV] = true;
        for id in [UPDATE_NAME, NAME_CAPTION, UPDATE_ROLES, UPDATE_BAG] {
            visible[id] = !advanced;
        }
        for id in EXTRA_CHECKS
            .into_iter()
            .chain([NAMES, BAG_CAPTION, RANGE_HINT])
        {
            visible[id] = advanced;
        }
        visible[DETAIL_BODY] = true;
        visible[UPDATE_RUN] = !self.info.is_running();
        visible[INFO_STOP] = self.info.is_running();
    }
    pub(super) unsafe fn layout_update(&self, b: B4) {
        let width = b.w - self.scrollbar_gap();
        let dy = -self.viewport.top.get() * PITCH;
        let place = |id, x, y, w, h| {
            self.place(
                id,
                B4 {
                    x: b.x + x,
                    y: b.y + y,
                    w,
                    h,
                },
            )
        };
        let row = |id, y| place(id, 0, y, b.w, 32);
        // Share the fixed tab baseline and footer of the startup options panel.
        let tabs = b.h - TAB_FOOTER;
        place(UPDATE_GENERAL, 0, tabs, 100, 28);
        place(UPDATE_ADV, 106, tabs, 100, 28);
        place(DETAIL_BODY, 0, tabs + 34, b.w, 66);
        if self.config.advanced.get() {
            for (n, id) in [
                ONLY,
                NAMES,
                RANGE_HINT,
                SKILLS,
                RUNES,
                BAG_CAPTION,
                CONSUMABLE,
                MATERIAL,
                FRAGMENT,
            ]
            .into_iter()
            .enumerate()
            {
                place(
                    id,
                    0,
                    dy + n as i32 * PITCH,
                    width,
                    if id == NAMES { 30 } else { 32 },
                );
            }
        } else {
            place(NAME_CAPTION, 0, dy + 4, 76, 26);
            place(UPDATE_NAME, 80, dy, width - 80, 30);
            place(UPDATE_ROLES, 0, dy + PITCH, width, 34);
            place(UPDATE_BAG, 0, dy + PITCH * 2, width, 34);
        }
        row(
            if self.info.is_running() {
                INFO_STOP
            } else {
                UPDATE_RUN
            },
            b.h - 34,
        );
    }
    pub(super) unsafe fn enable_update(&self, idle: bool, ready: bool) {
        let index = self.focus_task.get();
        let can = idle && self.tab.get() == PAGE_DAILY && update_slot(index);
        let roles = can && check_state(UPDATE_ROLES);
        for id in [UPDATE_NAME, UPDATE_GENERAL, UPDATE_ROLES, UPDATE_BAG] {
            self.set_enabled(id, can);
        }
        // No recognition target means there are no advanced settings to edit.
        self.set_enabled(
            UPDATE_ADV,
            can && (check_state(UPDATE_ROLES) || check_state(UPDATE_BAG)),
        );
        self.set_enabled(
            UPDATE_GENERAL,
            idle && self.tab.get() == PAGE_DAILY && (1..COUNT).contains(&index),
        );
        for id in [SKILLS, RUNES, ONLY] {
            self.set_enabled(id, roles);
        }
        self.set_enabled(NAMES, roles && check_state(ONLY));
        for id in [CONSUMABLE, MATERIAL, FRAGMENT] {
            self.set_enabled(id, can && check_state(UPDATE_BAG));
        }
        self.set_enabled(
            UPDATE_RUN,
            can && ready && self.update_options(index).is_some_and(|o| o.valid()),
        );
    }
    pub(super) unsafe fn edit_update(&self, id: usize) {
        let i = self.focus_task.get();
        if !update_slot(i)
            || self.tab.get() != PAGE_DAILY
            || IsWindowEnabled(self.control(id)) == 0
            || SETTING_TEXT.with(Cell::get) > 0
        {
            return;
        }
        if matches!(id, UPDATE_GENERAL | UPDATE_ADV) {
            self.viewport.reset();
            self.config.advanced.set(id == UPDATE_ADV);
            self.layout();
            for tab in [UPDATE_GENERAL, UPDATE_ADV] {
                InvalidateRect(self.control(tab), ptr::null(), 0);
            }
            return;
        }
        if id == UPDATE_RUN {
            if let (Some(device), Some(opts)) = (self.selected(), self.update_options(i)) {
                if opts.valid() {
                    self.start_batch(
                        vec![self.info_request(&device, i, opts)],
                        self.text(PATH).trim().trim_matches('"').into(),
                        None,
                    );
                }
            }
            return;
        }
        if EXTRA_CHECKS.contains(&id) || UPDATE_OPTIONS.contains(&id) {
            set_check_state(id, !check_state(id));
            InvalidateRect(self.control(id), ptr::null(), 0);
        }
        let mut names = Vec::new();
        for n in self
            .text(NAMES)
            .split(['、', ',', '，', ';', '；'])
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            if !names.iter().any(|s| s == n) {
                names.push(n.to_owned());
            }
        }
        let opts = ScanOptions {
            name: self.text(UPDATE_NAME).trim().to_string(),
            roles: check_state(UPDATE_ROLES),
            bag: check_state(UPDATE_BAG),
            only: check_state(ONLY),
            names,
            skills: check_state(SKILLS),
            runes: check_state(RUNES),
            categories: [CONSUMABLE, MATERIAL, FRAGMENT].map(check_state),
        };
        self.set(DETAIL_BODY, &opts.note());
        self.set_update(i, opts);
        self.set(PANEL_TITLE, &format!("任务设置 · {}", self.row_name(i)));
        self.invalidate_task_row(i);
        self.daily_changed();
        self.enable_actions();
    }
}
