//! Two rows share the same controls and worker protocol, never status or packages.
use super::*;
use maa_xxl::{
    resources,
    updates::{auto_update_resources, AutoUpdateResult, Channel, Check, Package},
};
use std::path::Path;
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
pub(super) const AUTO_UPDATE_TIMER: usize = 4;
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

#[derive(Clone)]
enum LocalSource {
    /// The selected manifest-companion file for a single-package update.
    File(PathBuf),
    /// The selected file's folder; every listed pack is read from there.
    Directory(PathBuf),
}

#[derive(Default)]
enum Action {
    #[default]
    None,
    Install(Vec<(Package, Option<LocalSource>)>),
    OpenFolder(PathBuf),
}

enum ResultState {
    Checked(Check, Option<PathBuf>),
    Saved {
        packages: Vec<Package>,
        path: Option<PathBuf>,
        error: Option<String>,
    },
    Restored,
}

type Reply = Result<ResultState, String>;

#[derive(Default)]
pub(super) struct Updates {
    program: RefCell<Action>,
    resources: RefCell<Action>,
    worker: RefCell<Option<(Row, Receiver<Reply>)>>,
    auto_worker: RefCell<Option<Receiver<AutoUpdateResult>>>,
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

fn ready_message(packages: &[Package], error: Option<&str>) -> String {
    let mut message = if packages.len() == 1 {
        let package = &packages[0];
        if package.is_listed_resource() {
            format!(
                "资源 {} v{} 已就绪，重启 MaaXXL 后生效。",
                package.pack_name(),
                package.version()
            )
        } else {
            format!("资源 v{} 已就绪，重启 MaaXXL 后生效。", package.version())
        }
    } else {
        let names = packages
            .iter()
            .map(|package| format!("{} v{}", package.pack_name(), package.version()))
            .collect::<Vec<_>>()
            .join("、");
        format!(
            "{} 个资源包已就绪（{}），重启 MaaXXL 后生效。",
            packages.len(),
            names
        )
    };
    if let Some(error) = error {
        message.push_str(&format!(" 部分失败：{error}"));
    }
    message
}

impl App {
    pub(super) unsafe fn init_updates(&self) {
        let dir = config_path("updates");
        let loaded = resources::activate(dir.as_deref());
        self.set(
            PROGRAM_TITLE,
            &format!("程序更新    v{}", env!("CARGO_PKG_VERSION")),
        );
        let source = if loaded.version() == resources::BUILTIN_VERSION {
            "内置".to_owned()
        } else if loaded.packs().is_empty() {
            "已安装".to_owned()
        } else {
            format!("已安装 · {} 个包", loaded.pack_count())
        };
        self.set(
            RESOURCES_TITLE,
            &format!("资源更新    v{} · {source}", loaded.version()),
        );
        self.updates
            .can_restore
            .set(dir.as_deref().is_some_and(resources::can_restore));
        if let Some(warning) = loaded.warning() {
            self.set(RESOURCES_STATUS, &format!("已使用内置资源。{warning}"));
        }
    }

    /// Start a background check of the resources channel when MaaXXL launches.
    /// The program EXE is never downloaded or staged by this path.
    pub(super) unsafe fn start_resource_auto_update(&self) {
        if std::env::var_os("MAAXXL_NO_AUTO_UPDATE").is_some() {
            return;
        }
        let Some(dir) = config_path("updates") else {
            return;
        };
        if self.updates.auto_worker.borrow().is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let spawned = thread::Builder::new()
            .name("resource-auto-update".into())
            .spawn(move || {
                let _ = tx.send(auto_update_resources(&dir));
            })
            .is_ok();
        if !spawned || SetTimer(self.hwnd, AUTO_UPDATE_TIMER, 120, None) == 0 {
            KillTimer(self.hwnd, AUTO_UPDATE_TIMER);
            return;
        }
        self.updates.auto_worker.replace(Some(rx));
    }

    pub(super) unsafe fn poll_auto_update(&self) {
        let result = {
            let worker = self.updates.auto_worker.borrow();
            let Some(rx) = worker.as_ref() else {
                return;
            };
            match rx.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => AutoUpdateResult {
                    total: 0,
                    staged: Vec::new(),
                    error: Some("资源自动更新中断，请稍后重试。".into()),
                },
            }
        };
        KillTimer(self.hwnd, AUTO_UPDATE_TIMER);
        self.updates.auto_worker.take();
        if !result.staged.is_empty() {
            self.updates.pending_restart.set(true);
            self.updates.can_restore.set(true);
            let manual_resources = matches!(
                self.updates.worker.borrow().as_ref(),
                Some((row, _)) if row.channel == Channel::Resources
            );
            if manual_resources {
                self.append_log(&format!(
                    "资源更新 · 后台已下载 {} 个资源包，重启 MaaXXL 后生效。",
                    result.staged.len()
                ));
            } else {
                let message = ready_message(&result.staged, result.error.as_deref());
                self.set(RESOURCES_STATUS, &message);
                self.append_log(&format!("资源更新 · 后台自动检查：{message}"));
            }
        } else if let Some(error) = result.error {
            self.append_log(&format!("资源更新 · 自动检查失败：{error}"));
        } else if result.total == 0 {
            self.append_log("资源更新 · 后台自动检查：未找到已发布的资源清单。");
        } else {
            self.append_log("资源更新 · 后台自动检查：当前资源已是最新版本。");
        }
        self.enable_actions();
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
                self.set_enabled(id, enable);
            }
        }
        self.set_enabled(RESTORE_RESOURCES, idle && self.updates.can_restore.get());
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
                Action::Install(items) => {
                    let local = items.iter().any(|(_, source)| source.is_some());
                    let status = if local {
                        "正在校验本地文件…"
                    } else {
                        "正在下载并校验…"
                    };
                    self.run_update(row, status, move || {
                        let mut packages = Vec::new();
                        let mut last_path = None;
                        let mut errors = Vec::new();
                        for (package, source) in items {
                            let loaded = match source {
                                Some(LocalSource::File(path)) => package.read_local(&path),
                                Some(LocalSource::Directory(folder)) => {
                                    package.read_local(&folder.join(package.asset_file()))
                                }
                                None => package.download(),
                            };
                            let outcome = loaded.and_then(|data| package.stage(&dir, &data));
                            match outcome {
                                Ok(path) => {
                                    last_path = Some(path);
                                    packages.push(package);
                                }
                                Err(failure) => {
                                    if package.is_listed_resource() {
                                        errors.push(format!("{}：{failure}", package.pack_name()));
                                    } else {
                                        errors.push(failure);
                                    }
                                }
                            }
                        }
                        let error = (!errors.is_empty()).then(|| errors.join("；"));
                        if packages.is_empty() {
                            return Err(error.unwrap_or_else(|| "没有可安装的更新包。".into()));
                        }
                        Ok(ResultState::Saved {
                            packages,
                            path: last_path,
                            error,
                        })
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
                        w!("选择可信来源的资源包 · 同目录需有 resources.json 和清单内的资源包"),
                    ),
                };
                let Some(path) = file else {
                    return;
                };
                Some(path)
            } else {
                None
            };
            self.run_update(row, "正在检查更新…", move || {
                let check = match row.channel {
                    Channel::Program => {
                        let version = env!("CARGO_PKG_VERSION");
                        match local.as_deref() {
                            Some(path) => Channel::Program.check_local(version, path)?,
                            None => Channel::Program.check_online(version)?,
                        }
                    }
                    Channel::Resources => {
                        let loaded = resources::activate(Some(dir.as_path()));
                        let current_for =
                            |package: &Package| loaded.pack_version(package.pack_id()).to_owned();
                        match local.as_deref() {
                            Some(path) => {
                                Channel::Resources.check_local_with(path, &current_for)?
                            }
                            None => Channel::Resources.check_online_with(&current_for)?,
                        }
                    }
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
            Ok(ResultState::Checked(check, local)) => match row.channel {
                Channel::Program => match check {
                    Check::Unpublished => "GitHub 上未找到已发布的更新清单。".into(),
                    Check::Current(_) if local.is_some() => {
                        "本地包与当前版本相同或更早，无需更新。".into()
                    }
                    Check::Current(pkg) => {
                        format!("GitHub 最新 v{}，当前已是最新版本。", pkg.version())
                    }
                    Check::Available(pkg) => {
                        let local_package = local.is_some();
                        if local_package {
                            self.set(row.apply, "保存新版");
                        }
                        let source = if local_package {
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
                            .replace(Action::Install(vec![(pkg, local.map(LocalSource::File))]));
                        message
                    }
                    Check::ResourceList { .. } => "更新清单格式不受支持。".into(),
                },
                Channel::Resources => match check {
                    Check::Unpublished => "GitHub 上未找到已发布的更新清单。".into(),
                    Check::Current(_) if local.is_some() => {
                        "本地包与当前版本相同或更早，无需更新。".into()
                    }
                    Check::Current(pkg) => {
                        format!("GitHub 最新 v{}，当前已是最新版本。", pkg.version())
                    }
                    Check::Available(pkg) => {
                        let local_package = local.is_some();
                        self.set(row.apply, "安装资源");
                        let source = if local_package {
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
                            .replace(Action::Install(vec![(pkg, local.map(LocalSource::File))]));
                        message
                    }
                    Check::ResourceList {
                        packages,
                        available,
                    } => {
                        if available.is_empty() {
                            if local.is_some() {
                                "本地资源包与已安装版本相同或更早，无需更新。".into()
                            } else {
                                format!(
                                    "GitHub 资源包共 {} 个，当前均已是最新版本。",
                                    packages.len()
                                )
                            }
                        } else {
                            let count = available.len();
                            let total: u64 = available.iter().map(Package::size).sum();
                            let source = if local.is_some() {
                                "本地包，仅限可信来源"
                            } else {
                                "GitHub 可更新"
                            };
                            self.set(
                                row.apply,
                                if count == 1 {
                                    "安装资源"
                                } else {
                                    "安装全部"
                                },
                            );
                            let folder = local
                                .as_ref()
                                .and_then(|path| path.parent().map(Path::to_owned));
                            let items = available
                                .into_iter()
                                .map(|package| {
                                    let source = folder
                                        .as_ref()
                                        .map(|dir| LocalSource::Directory(dir.clone()));
                                    (package, source)
                                })
                                .collect();
                            self.updates.action(row).replace(Action::Install(items));
                            format!(
                                "{source}    {count} 个资源包  ·  {:.1} MB",
                                total as f64 / 1_000_000.0
                            )
                        }
                    }
                },
            },
            Ok(ResultState::Saved {
                packages,
                path,
                error,
            }) if row.channel == Channel::Program => {
                if let Some(error) = error {
                    error
                } else if let Some(path) = path {
                    let version = packages
                        .first()
                        .map(|package| package.version().to_owned())
                        .unwrap_or_default();
                    self.set(row.apply, "打开新版目录");
                    self.updates.program.replace(Action::OpenFolder(
                        path.parent().unwrap_or_else(|| Path::new(".")).to_owned(),
                    ));
                    format!("v{version} 已保存。先打开新版目录，再退出当前程序并运行新版 EXE。")
                } else {
                    "更新未写入，请检查磁盘空间和目录权限。".into()
                }
            }
            Ok(ResultState::Saved {
                packages, error, ..
            }) => {
                self.updates.pending_restart.set(true);
                self.updates.can_restore.set(true);
                ready_message(&packages, error.as_deref())
            }
            Ok(ResultState::Restored) => {
                let builtin = resources::activate(config_path("updates").as_deref()).version()
                    == resources::BUILTIN_VERSION;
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
