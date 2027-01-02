//! One optional action for the daily queue, independent of the task being viewed.
use super::*;
use std::os::windows::{ffi::OsStringExt, process::CommandExt};
use std::process::Command;
use std::time::Duration;
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;

pub(super) const SHUTDOWN_TIMER: usize = 2;

#[derive(Default)]
pub(super) struct ShutdownCountdown(Cell<Option<Instant>>);

impl ShutdownCountdown {
    pub(super) fn active(&self) -> bool {
        self.0.get().is_some()
    }

    fn begin(&self, now: Instant) {
        self.0.set(Some(now + Duration::from_secs(30)));
    }

    pub(super) fn remaining(&self, now: Instant) -> Option<u64> {
        let left = self.0.get()?.saturating_duration_since(now);
        Some(left.as_secs() + u64::from(left.subsec_nanos() != 0))
    }

    fn cancel(&self) {
        self.0.set(None);
    }

    fn take_if_due(&self, now: Instant) -> bool {
        if self.remaining(now) != Some(0) {
            return false;
        }
        self.cancel();
        true
    }
}

fn shutdown_command() -> Result<Command, String> {
    let mut directory = [0u16; 512];
    // SAFETY: the size is in UTF-16 code units and the buffer lives through the call.
    let n = unsafe { GetSystemDirectoryW(directory.as_mut_ptr(), directory.len() as u32) } as usize;
    if n == 0 || n >= directory.len() {
        return Err("无法定位 Windows 系统目录，已取消关机。".into());
    }
    let path = PathBuf::from(std::ffi::OsString::from_wide(&directory[..n]));
    let mut cmd = Command::new(path.join("shutdown.exe"));
    // A positive /t implies /f. Keep the grace period inside MaaXXL so
    // unsaved applications aren't forcibly closed and no system timer is left behind.
    cmd.args(["/s", "/t", "0"]).creation_flags(0x08000000);
    Ok(cmd)
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum Completion {
    #[default]
    Stay,
    CloseGame,
    ScreenOff,
    Shutdown,
}

impl Completion {
    const OPTIONS: [Self; 4] = [Self::Stay, Self::CloseGame, Self::ScreenOff, Self::Shutdown];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Stay => "停在游戏大厅",
            Self::CloseGame => "关闭游戏（所选模拟器）",
            Self::ScreenOff => "电脑熄屏",
            Self::Shutdown => "电脑关机",
        }
    }
}

/// The worker has rechecked the instance, Android user, installed package
/// and foreground. Pin the final command to that connection even if its port
/// is immediately reused. Never fall back to an unscoped or all-user stop.
pub(super) fn close_game<T: maa_xxl::adb::Transport>(
    adb: &Adb<T>,
    device: &Device,
    app: GameApp,
) -> Result<(), String> {
    let transport = device
        .transport
        .parse::<u64>()
        .ok()
        .filter(|id| *id != 0)
        .ok_or("无法锁定模拟器连接，已取消关闭游戏。")?;
    let reply = adb.0.run(&[
        "-t",
        &transport.to_string(),
        "shell",
        "am",
        "force-stop",
        "--user",
        &app.user.to_string(),
        app.package,
    ])?;
    if !reply.iter().all(u8::is_ascii_whitespace) {
        return Err("关闭游戏返回异常，请手动核对所选应用。".into());
    }
    Ok(())
}

impl App {
    pub(super) unsafe fn completion(&self) -> Completion {
        let selected = SendMessageW(self.control(DONE_LABEL), CB_GETCURSEL, 0, 0);
        Completion::OPTIONS
            .get(selected as usize)
            .copied()
            .unwrap_or_default()
    }

    pub(super) unsafe fn clear_run(&self) {
        if self
            .active
            .take()
            .is_some_and(|run| run.completion.is_some())
        {
            self.choose_option(DONE_LABEL, 0);
        }
    }

    pub(super) unsafe fn finish_daily(&self) {
        // Consume the action before starting another worker. Its result must
        // not schedule a second action or advance another queue.
        let Some((action, device, program)) = self.active.borrow_mut().as_mut().and_then(|run| {
            let action = mem::take(run.completion.as_mut()?);
            Some((
                action,
                run.device.clone(),
                PathBuf::from(run.path.trim().trim_matches('"')),
            ))
        }) else {
            return;
        };
        match action {
            Completion::Stay => {}
            Completion::CloseGame => self.launch(Request::CloseGame(device), program),
            Completion::ScreenOff => {
                // Let our own window's DefWindowProc handle the Windows display request.
                if PostMessageW(self.hwnd, WM_SYSCOMMAND, SC_MONITORPOWER as usize, 2) != 0 {
                    self.append_log("已向 Windows 发送电脑熄屏请求。");
                } else {
                    self.append_log("失败：无法发送电脑熄屏请求。");
                }
            }
            Completion::Shutdown => {
                if SetTimer(self.hwnd, SHUTDOWN_TIMER, 1000, None) != 0 {
                    self.shutdown.begin(Instant::now());
                    self.append_log(
                        "电脑将在 30 秒后关机。点击“取消电脑关机”或退出 MaaXXL 可取消。",
                    );
                } else {
                    self.append_log("无法启动倒计时，已取消电脑关机。");
                }
            }
        }
    }

    pub(super) unsafe fn cancel_shutdown(&self) {
        KillTimer(self.hwnd, SHUTDOWN_TIMER);
        self.shutdown.cancel();
        self.append_log("已取消电脑关机。");
        self.enable_actions();
    }

    pub(super) unsafe fn tick_shutdown(&self) {
        if !self.shutdown.active() {
            return;
        }
        if !self.shutdown.take_if_due(Instant::now()) {
            self.update_status(None);
            return;
        }
        KillTimer(self.hwnd, SHUTDOWN_TIMER);
        let result = shutdown_command().and_then(|mut cmd| {
            let status = cmd
                .status()
                .map_err(|e| format!("无法启动关机程序（{e}）。"))?;
            if status.success() {
                Ok(())
            } else {
                Err(format!("Windows 未接受关机请求（{status}）。"))
            }
        });
        match result {
            Ok(()) => self.append_log("已向 Windows 发送电脑关机请求。"),
            Err(reason) => self.append_log(&format!("失败：{reason}")),
        }
        self.enable_actions();
    }

    pub(super) unsafe fn init_completion(&self) -> Result<(), String> {
        let combo = self.control(DONE_LABEL);
        for (i, action) in Completion::OPTIONS.iter().enumerate() {
            // A missing entry must never shift a power action into another slot.
            self.add_option(DONE_LABEL, action.label());
            if SendMessageW(combo, CB_GETCOUNT, 0, 0) != (i + 1) as isize {
                return Err("无法初始化完成后选项。".into());
            }
        }
        self.choose_option(DONE_LABEL, 0);
        Ok(())
    }

    pub(super) unsafe fn layout_completion(&self, row: B4) {
        let combo = self.control(DONE_LABEL);
        let mut rc = mem::zeroed();
        GetWindowRect(combo, &mut rc);
        let top = sp(row.y + row.h / 2) - (rc.bottom - rc.top) / 2;
        self.move_control(DONE_LABEL, sp(row.x + 50), top, sp(row.w - 50), sp(180));
        let dropped = sp(200) as usize;
        if SendMessageW(combo, CB_GETDROPPEDWIDTH, 0, 0) as usize != dropped {
            SendMessageW(combo, CB_SETDROPPEDWIDTH, dropped, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_game_targets_one_connection_user_and_package_and_never_retries() {
        #[derive(Default)]
        struct Recorder(RefCell<Vec<Vec<String>>>);
        impl maa_xxl::adb::Transport for Recorder {
            fn run(&self, args: &[&str]) -> Result<Vec<u8>, String> {
                self.0
                    .borrow_mut()
                    .push(args.iter().map(|s| s.to_string()).collect());
                Err("连接失效".into())
            }
        }

        let adb = Adb(Recorder::default());
        let app = GameApp {
            user: 12,
            package: profiles::OFFPLUS_PACKAGE,
        };
        let mut device = Device {
            serial: "127.0.0.1:15556".into(),
            transport: String::new(),
            model: "Test_Emulator".into(),
            state: "device".into(),
        };
        for id in ["", "0", "invalid"] {
            device.transport = id.into();
            assert!(close_game(&adb, &device, app).is_err());
        }
        assert!(adb.0 .0.borrow().is_empty());
        device.transport = "42".into();
        assert_eq!(close_game(&adb, &device, app).unwrap_err(), "连接失效");
        let calls = adb.0 .0.borrow();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0],
            [
                "-t",
                "42",
                "shell",
                "am",
                "force-stop",
                "--user",
                "12",
                "com.nightfun.xxl.offplus"
            ]
        );
    }

    #[test]
    fn shutdown_is_cancellable_and_due_only_once() {
        let start = Instant::now();
        let countdown = ShutdownCountdown::default();
        assert_eq!(countdown.remaining(start), None);
        countdown.begin(start);
        assert_eq!(countdown.remaining(start), Some(30));
        let due = start + std::time::Duration::from_secs(30);
        assert!(!countdown.take_if_due(due - std::time::Duration::from_millis(1)));
        countdown.cancel();
        assert!(!countdown.take_if_due(due));
        countdown.begin(start);
        assert!(countdown.take_if_due(due));
        assert!(!countdown.take_if_due(due));
    }

    #[test]
    fn windows_shutdown_is_local_and_does_not_force_apps_closed() {
        let cmd = shutdown_command().unwrap();
        assert!(std::path::Path::new(cmd.get_program()).is_absolute());
        assert!(std::path::Path::new(cmd.get_program()).ends_with("shutdown.exe"));
        assert!(cmd.get_args().eq(["/s", "/t", "0"]));
    }
}
