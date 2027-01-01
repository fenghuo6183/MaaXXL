//! Two rows share the same controls and worker protocol, never status or packages.
use super::*;
use maa_xxl::{
    resources,
    updates::{Channel, Check, Package},
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;

pub(super) const NAV_UPDATES: usize = 200;
pub(super) const UPDATES_TITLE: usize = 201;
pub(super) const PROGRAM_TITLE: usize = 202;
pub(super) const PROGRAM_DESC: usize = 203;
pub(super) const RESOURCES_DESC: usize = 209;
pub(super) const PROGRAM_STATUS: usize = 204;
pub(super) const PROGRAM_CHECK: usize = 205;
pub(super) const PROGRAM_LOCAL: usize = 206;
pub(super) const PROGRAM_APPLY: usize = 207;
pub(super) const RESOURCES_TITLE: usize = 208;
pub(super) const RESOURCES_STATUS: usize = 210;
pub(super) const RESOURCES_CHECK: usize = 211;
pub(super) const RESOURCES_LOCAL: usize = 212;
pub(super) const RESOURCES_APPLY: usize = 213;
pub(super) const RESTORE_RESOURCES: usize = 214;
pub(super) const UPDATE_TIMER: usize = 3;
pub(super) const CONTENT: &[usize] = &[
    UPDATES_TITLE,
    PROGRAM_TITLE,
    PROGRAM_DESC,
    PROGRAM_STATUS,
    PROGRAM_CHECK,
    PROGRAM_LOCAL,
    PROGRAM_APPLY,
    RESOURCES_TITLE,
    RESOURCES_DESC,
    RESOURCES_STATUS,
    RESOURCES_CHECK,
    RESOURCES_LOCAL,
    RESOURCES_APPLY,
    RESTORE_RESOURCES,
];

#[derive(Clone, Copy)]
struct Row {
    channel: Channel,
    title: usize,
    status: usize,
    check: usize,
    local: usize,
    apply: usize,
}

const PROGRAM: Row = Row {
    channel: Channel::Program,
    title: PROGRAM_TITLE,
    status: PROGRAM_STATUS,
    check: PROGRAM_CHECK,
    local: PROGRAM_LOCAL,
    apply: PROGRAM_APPLY,
};
const RESOURCES: Row = Row {
    channel: Channel::Resources,
    title: RESOURCES_TITLE,
    status: RESOURCES_STATUS,
    check: RESOURCES_CHECK,
    local: RESOURCES_LOCAL,
    apply: RESOURCES_APPLY,
};

#[derive(Default)]
enum Action {
    #[default]
    None,
    Install(Package, Option<PathBuf>),
    OpenFolder(PathBuf),
}

enum ResultState {
    Checked(Check, Option<PathBuf>),
    Saved(String, PathBuf),
    Restored,
}

type Reply = Result<ResultState, String>;

#[derive(Default)]
pub(super) struct Updates {
    program: RefCell<Action>,
    resources: RefCell<Action>,
    worker: RefCell<Option<(Row, Receiver<Reply>)>>,
    pending_restart: Cell<bool>,
    can_restore: Cell<bool>,
}

impl Updates {
    fn action(&self, row: Row) -> &RefCell<Action> {
        match row.channel {
            Channel::Program => &self.program,
            Channel::Resources => &self.resources,
        }
    }
    pub(super) fn busy(&self) -> bool {
        self.worker.borrow().is_some()
    }
}

fn current(channel: Channel) -> &'static str {
    match channel {
        Channel::Program => env!("CARGO_PKG_VERSION"),
        Channel::Resources => resources::activate(config_path("updates").as_deref()).version(),
    }
}

impl App {
    pub(super) unsafe fn init_updates(&self) {
        let dir = config_path("updates");
        let loaded = resources::activate(dir.as_deref());
        self.set(
            PROGRAM_TITLE,
            &format!("程序更新    v{}", current(Channel::Program)),
        );
        let source = if loaded.version() == resources::BUILTIN_VERSION {
            "内置"
        } else {
            "已安装"
        };
        self.set(
            RESOURCES_TITLE,
            &format!("资源更新    v{} · {source}", loaded.version()),
        );
        self.updates
            .can_restore
            .set(dir.is_some_and(|d| d.join(resources::ACTIVE_FILE).is_file()));
        if let Some(warning) = loaded.warning() {
            self.set(RESOURCES_STATUS, &format!("已使用内置资源。{warning}"));
        }
    }

    pub(super) unsafe fn place_updates(&self, card: B4) {
        let x = card.x + 24;
        let w = card.w - 48;
        for (row, offset) in [(PROGRAM, 86), (RESOURCES, 252)] {
            let top = card.y + offset;
            for (id, y, h) in [
                (row.title, 0, 26),
                (row.title + 1, 30, 24),
                (row.status, 60, 28),
            ] {
                self.place(
                    id,
                    B4 {
                        x,
                        y: top + y,
                        w,
                        h,
                    },
                );
            }
            for (id, dx, width) in [
                (row.check, 0, 112),
                (row.local, 124, 112),
                (row.apply, 248, 132),
            ] {
                self.place(
                    id,
                    B4 {
                        x: x + dx,
                        y: top + 96,
                        w: width,
                        h: 36,
                    },
                );
            }
        }
        self.place(
            RESTORE_RESOURCES,
            B4 {
                x: x + w - 142,
                y: card.y + 348,
                w: 142,
                h: 36,
            },
        );
    }

    pub(super) unsafe fn enable_updates(&self, idle: bool) {
        for row in [PROGRAM, RESOURCES] {
            let available =
                idle && (row.channel == Channel::Program || !self.updates.pending_restart.get());
            for id in [row.check, row.local, row.apply] {
                let enable = available
                    && (id != row.apply
                        || !matches!(*self.updates.action(row).borrow(), Action::None));
                EnableWindow(self.control(id), enable.into());
                InvalidateRect(self.control(id), ptr::null(), 0);
            }
        }
        EnableWindow(
            self.control(RESTORE_RESOURCES),
            (idle && self.updates.can_restore.get()).into(),
        );
        InvalidateRect(self.control(RESTORE_RESOURCES), ptr::null(), 0);
    }

    pub(super) unsafe fn update_command(&self, id: usize) {
        if self.tab.get() != PAGE_SETTINGS
            || self.settings_section.get() != NAV_UPDATES
            || IsWindowEnabled(self.control(id)) == 0
            || self.updates.busy()
        {
            return;
        }
        let row = if id <= PROGRAM_APPLY {
            PROGRAM
        } else {
            RESOURCES
        };
        let Some(dir) = config_path("updates") else {
            self.set(row.status, "没有可用的本机应用数据目录。");
            return;
        };
        if id == RESTORE_RESOURCES {
            self.run_update(row, "正在恢复内置资源…", move || {
                resources::restore(&dir)?;
                Ok(ResultState::Restored)
            });
        } else if id == row.apply {
            match self.updates.action(row).take() {
                Action::None => (),
                Action::OpenFolder(folder) => {
                    let path = wide(&folder.to_string_lossy());
                    let ok = folder.is_dir()
                        && ShellExecuteW(
                            self.hwnd,
                            w!("open"),
                            path.as_ptr(),
                            ptr::null(),
                            ptr::null(),
                            SW_SHOWNORMAL,
                        ) as isize
                            > 32;
                    if !ok {
                        self.set(row.status, "无法打开新版目录，请重新检查。");
                    }
                    self.updates.action(row).replace(Action::OpenFolder(folder));
                }
                Action::Install(package, local) => {
                    let status = if local.is_some() {
                        "正在校验本地文件…"
                    } else {
                        "正在下载并校验…"
                    };
                    self.run_update(row, status, move || {
                        let data = match local {
                            Some(path) => package.read_local(&path)?,
                            None => package.download()?,
                        };
                        let path = package.stage(&dir, &data)?;
                        Ok(ResultState::Saved(package.version().into(), path))
                    });
                }
            }
        } else if id == row.check || id == row.local {
            let local = if id == row.local {
                let file = match row.channel {
                    Channel::Program => self.choose_file(
                        w!("MaaXXL 程序 (MaaXXL.exe)\0MaaXXL.exe\0"),
                        w!("选择可信来源的 MaaXXL.exe · 同目录需有 program.json"),
                    ),
                    Channel::Resources => self.choose_file(
                        w!("MaaXXL 资源包 (*.zip)\0*.zip\0"),
                        w!("选择可信来源的资源包 · 同目录需有 resources.json"),
                    ),
                };
                let Some(path) = file else {
                    return;
                };
                Some(path)
            } else {
                None
            };
            let version = current(row.channel);
            self.run_update(row, "正在检查更新…", move || {
                let check = match local.as_deref() {
                    Some(path) => row.channel.check_local(version, path)?,
                    None => row.channel.check_online(version)?,
                };
                Ok(ResultState::Checked(check, local))
            });
        }
    }

    unsafe fn run_update(
        &self,
        row: Row,
        status: &str,
        work: impl FnOnce() -> Reply + Send + 'static,
    ) {
        self.updates.action(row).take();
        self.set(
            row.apply,
            if row.channel == Channel::Program {
                "下载新版"
            } else {
                "下载资源"
            },
        );
        let (tx, rx) = mpsc::channel();
        if SetTimer(self.hwnd, UPDATE_TIMER, 80, None) == 0
            || thread::Builder::new()
                .spawn(move || {
                    let _ = tx.send(work());
                })
                .is_err()
        {
            KillTimer(self.hwnd, UPDATE_TIMER);
            self.set(row.status, "无法启动更新，请稍后重试。");
        } else {
            self.updates.worker.replace(Some((row, rx)));
            self.set(row.status, status);
        }
        self.enable_actions();
    }

    pub(super) unsafe fn poll_update(&self) {
        let (row, result) = {
            let worker = self.updates.worker.borrow();
            let Some((row, rx)) = worker.as_ref() else {
                return;
            };
            match rx.try_recv() {
                Ok(result) => (*row, result),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => (*row, Err("更新中断，请重试。".into())),
            }
        };
        KillTimer(self.hwnd, UPDATE_TIMER);
        self.updates.worker.take();
        let status = match result {
            Err(message) => message,
            Ok(ResultState::Checked(Check::Unpublished, _)) => {
                "GitHub 上未找到已发布的更新清单。".into()
            }
            Ok(ResultState::Checked(Check::Current(_), Some(_))) => {
                "本地包与当前版本相同或更早，无需更新。".into()
            }
            Ok(ResultState::Checked(Check::Current(pkg), None)) => {
                format!("GitHub 最新 v{}，当前已是最新版本。", pkg.version())
            }
            Ok(ResultState::Checked(Check::Available(pkg), local)) => {
                let source = if local.is_some() {
                    self.set(
                        row.apply,
                        if row.channel == Channel::Program {
                            "保存新版"
                        } else {
                            "安装资源"
                        },
                    );
                    "本地包，仅限可信来源"
                } else {
                    "GitHub 可更新"
                };
                let message = format!(
                    "{source}    v{}  ·  {:.1} MB",
                    pkg.version(),
                    pkg.size() as f64 / 1_000_000.0
                );
                self.updates
                    .action(row)
                    .replace(Action::Install(pkg, local));
                message
            }
            Ok(ResultState::Saved(version, path)) if row.channel == Channel::Program => {
                self.set(row.apply, "打开新版目录");
                self.updates
                    .program
                    .replace(Action::OpenFolder(path.parent().unwrap().to_owned()));
                format!("v{version} 已保存。先打开新版目录，再退出当前程序并运行新版 EXE。")
            }
            Ok(ResultState::Saved(version, _)) => {
                self.updates.pending_restart.set(true);
                self.updates.can_restore.set(true);
                format!("资源 v{version} 已就绪，重启 MaaXXL 后生效。")
            }
            Ok(ResultState::Restored) => {
                let builtin = current(Channel::Resources) == resources::BUILTIN_VERSION;
                self.updates.can_restore.set(false);
                self.updates.pending_restart.set(!builtin);
                if builtin {
                    "已保留内置资源。".into()
                } else {
                    "重启 MaaXXL 后将恢复内置资源。".into()
                }
            }
        };
        self.set(row.status, &status);
        let title = if row.channel == Channel::Program {
            "程序更新"
        } else {
            "资源更新"
        };
        self.append_log(&format!("{title} · {status}"));
        self.enable_actions();
    }
}
