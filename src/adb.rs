//! Read-only ADB client for explicitly selected local emulators.
use std::{
    io::Read,
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub const MIN_API: u16 = 29;
pub(crate) const MAX_IMAGE_BYTES: usize = 128_000_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub serial: String,
    pub state: String,
    pub model: String,
    pub transport: String,
}
#[derive(Debug, Clone)]
pub struct Version {
    pub api: u16,
    pub release: String,
}
#[derive(Debug, Clone)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    /// Top-down pixels for a 32-bit Windows DIB.
    pub bgra: Vec<u8>,
}

pub trait Transport {
    fn run(&self, args: &[&str]) -> Result<Vec<u8>, String>;
}
pub struct Program(pub PathBuf);

impl Transport for Program {
    fn run(&self, args: &[&str]) -> Result<Vec<u8>, String> {
        let path = &self.0;
        if !path.is_absolute()
            || path
                .to_string_lossy()
                .replace('/', "\\")
                .starts_with("\\\\")
            || !path
                .extension()
                .is_some_and(|v| v.eq_ignore_ascii_case("exe"))
            || !path.is_file()
        {
            return Err("请选择可信的本机 adb.exe 完整路径。".into());
        }
        let mut cmd = Command::new(path);
        cmd.args(args);
        for key in [
            "ADB_SERVER_SOCKET",
            "ANDROID_ADB_SERVER_ADDRESS",
            "ANDROID_ADB_SERVER_PORT",
            "ANDROID_SERIAL",
        ] {
            cmd.env_remove(key);
        }
        cmd.env("ADB_MDNS_AUTO_CONNECT", "0");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
        }
        execute(cmd, Duration::from_secs(15))
    }
}

fn output_pipe(
    pipe: impl Read + Send + 'static,
    limit: u64,
) -> thread::JoinHandle<Result<Vec<u8>, String>> {
    thread::spawn(move || {
        let mut buf = Vec::new();
        pipe.take(limit + 1)
            .read_to_end(&mut buf)
            .map_err(|_| "读取 ADB 输出失败。")?;
        if buf.len() as u64 > limit {
            return Err("ADB 输出过大，请降低分辨率。".into());
        }
        Ok(buf)
    })
}

pub(crate) fn execute(mut cmd: Command, limit: Duration) -> Result<Vec<u8>, String> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| "无法启动 ADB，请检查路径和执行权限。")?;
    // Drain both pipes while the process is running, including large screencaps.
    let (Some(stdout_pipe), Some(stderr_pipe)) = (child.stdout.take(), child.stderr.take()) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("无法读取 ADB 输出。".into());
    };
    let stdout = output_pipe(stdout_pipe, MAX_IMAGE_BYTES as u64);
    let stderr = output_pipe(stderr_pipe, 64 * 1024);
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) if stdout.is_finished() && stderr.is_finished() => break status,
            Ok(_) if start.elapsed() < limit => thread::sleep(Duration::from_millis(10)),
            result => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(if result.is_err() {
                    "无法读取 ADB 进程状态。"
                } else {
                    "ADB 响应超时，请检查模拟器后重试。"
                }
                .into());
            }
        }
    };
    let out = stdout.join().map_err(|_| "无法读取 ADB 输出。")??;
    let err = stderr.join().map_err(|_| "无法读取 ADB 诊断信息。")??;
    if !status.success() {
        let reason = String::from_utf8_lossy(&err)
            .lines()
            .last()
            .unwrap_or("")
            .chars()
            .take(140)
            .collect::<String>();
        return Err(format!("ADB 执行失败（{status}）。{reason}"));
    }
    Ok(out)
}

pub(crate) fn parse_port(s: &str) -> Option<u16> {
    if s.len() > 5 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse::<u16>().ok().filter(|p| *p != 0)
}

fn local(serial: &str) -> bool {
    ["127.0.0.1:", "localhost:", "[::1]:", "emulator-"]
        .iter()
        .any(|prefix| serial.strip_prefix(prefix).and_then(parse_port).is_some())
}

pub struct Adb<T>(pub T);

impl<T: Transport> Adb<T> {
    fn text(&self, args: &[&str]) -> Result<String, String> {
        Ok(String::from_utf8_lossy(&self.0.run(args)?)
            .trim()
            .to_owned())
    }

    pub fn devices(&self) -> Result<Vec<Device>, String> {
        let text = self.text(&["devices", "-l"])?;
        let mut lines = text.lines();
        if !lines.any(|l| l.trim() == "List of devices attached") {
            return Err("无法读取设备列表，请检查所选 ADB 程序。".into());
        }
        Ok(lines
            .filter_map(|line| {
                let mut fields = line.split_ascii_whitespace();
                let serial = fields.next()?;
                if !local(serial) {
                    return None;
                }
                let state = fields.next()?;
                let mut model = "";
                let mut transport = "";
                for field in fields {
                    if let Some(v) = field.strip_prefix("model:") {
                        model = v
                    }
                    if let Some(v) = field.strip_prefix("transport_id:") {
                        transport = v
                    }
                }
                Some(Device {
                    serial: serial.into(),
                    state: state.into(),
                    model: model.into(),
                    transport: transport.into(),
                })
            })
            .collect())
    }

    pub fn connect(&self, port: &str) -> Result<Vec<Device>, String> {
        let port = parse_port(port.trim()).ok_or("请输入 1 到 65535 的本机端口号。")?;
        let target = format!("127.0.0.1:{port}");
        let answer = self.text(&["connect", &target])?;
        if answer != format!("connected to {target}")
            && answer != format!("already connected to {target}")
        {
            return Err(format!("无法连接 {target}，请检查端口和本机 ADB 开关。"));
        }
        let list = self.devices()?;
        if !list.iter().any(|d| d.serial == target) {
            return Err(format!("{target} 尚未列出，请稍后刷新。"));
        }
        Ok(list)
    }

    fn check(&self, d: &Device) -> Result<(), String> {
        if !local(&d.serial) {
            return Err("请明确选择一个本机实例。".into());
        }
        let mut matches = self
            .devices()?
            .into_iter()
            .filter(|item| item.serial == d.serial);
        let Some(current) = matches.next() else {
            return Err("设备已断开，请刷新列表。".into());
        };
        if matches.next().is_some() || current.transport != d.transport || current.model != d.model
        {
            return Err("设备连接已变化，请刷新并重新选择。".into());
        }
        match current.state.as_str() {
            "device" => Ok(()),
            "unauthorized" => Err("设备未授权，请在模拟器内确认 ADB 调试授权。".into()),
            _ => Err("设备离线或未就绪，请检查模拟器并刷新。".into()),
        }
    }

    pub fn diagnose(&self, d: &Device) -> Result<Version, String> {
        self.check(d)?;
        let s = &d.serial;
        if self.text(&["-s", s, "get-state"])? != "device" {
            return Err("设备未就绪，请检查连接和授权。".into());
        }
        let property = |key| self.text(&["-s", s, "shell", "getprop", key]);
        let api = property("ro.build.version.sdk")?
            .parse::<u16>()
            .ok()
            .filter(|v| (1..=999).contains(v))
            .ok_or("无法读取 Android API 级别。")?;
        let release = property("ro.build.version.release")?;
        if release.is_empty() {
            return Err("无法读取 Android 版本。".into());
        }
        Ok(Version { api, release })
    }

    pub fn capture(&self, d: &Device) -> Result<Frame, String> {
        let version = self.diagnose(d)?;
        if version.api < MIN_API {
            return Err("系统版本过低，请换用 Android 10（API 29）或更高版本。".into());
        }
        self.screencap(d)
    }

    fn raw_screencap(&self, d: &Device) -> Result<Frame, String> {
        let data = self
            .0
            .run(&["-s", &d.serial, "exec-out", "screencap", "-p"])?;
        decode(&data)
    }

    /// 截图并按需自动处理玩法说明弹窗：有弹窗就翻页/关闭后重新截图，直到画面干净。
    fn screencap(&self, d: &Device) -> Result<Frame, String> {
        let frame = self.raw_screencap(d)?;
        self.check(d)?;
        crate::help::dismiss_loop(
            frame,
            || {
                let next = self.raw_screencap(d)?;
                self.check(d)?;
                Ok(next)
            },
            |x, y| self.tap(d, x, y),
        )
    }

    /// Capture after the caller has already checked the device and API level.
    pub(crate) fn screenshot(&self, d: &Device) -> Result<Frame, String> {
        self.check(d)?;
        self.screencap(d)
    }

    fn validate_package(package: &str) -> Result<(), String> {
        if package.is_empty()
            || package.len() > 128
            || !package
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_')
        {
            return Err("无效的应用包名。".into());
        }
        Ok(())
    }

    /// Match only the foreground app. An installed package or a historical activity
    /// is not enough. Missing Android diagnostics leave the normal UI flow intact.
    pub(crate) fn is_foreground_build(
        &self,
        d: &Device,
        package: &str,
        code: u32,
        version: &str,
    ) -> Result<bool, String> {
        Self::validate_package(package)?;
        self.check(d)?;
        let s = &d.serial;
        let Ok(activities) = self.text(&["-s", s, "shell", "dumpsys", "activity", "activities"])
        else {
            return Ok(false);
        };
        let mut resumed = activities.lines().map(str::trim).filter(|line| {
            line.starts_with("topResumedActivity=") || line.starts_with("mResumedActivity:")
        });
        let Some(top) = resumed.next() else {
            return Ok(false);
        };
        if resumed.next().is_some()
            || !top.split_ascii_whitespace().any(|field| {
                field
                    .split_once('/')
                    .is_some_and(|(name, _)| name == package)
            })
        {
            return Ok(false);
        }
        let Ok(info) = self.text(&["-s", s, "shell", "dumpsys", "package", package]) else {
            return Ok(false);
        };
        let version_code = format!("versionCode={code}");
        let version_name = format!("versionName={version}");
        Ok(info
            .lines()
            .any(|line| line.split_ascii_whitespace().next() == Some(&version_code))
            && info.lines().any(|line| line.trim() == version_name))
    }

    /// Start the game's launcher activity through Android's monkey command.
    /// The caller must have explicit authorization to open the game.
    pub fn launch(&self, d: &Device, package: &str) -> Result<(), String> {
        Self::validate_package(package)?;
        self.check(d)?;
        let out = self.text(&[
            "-s",
            &d.serial,
            "shell",
            "monkey",
            "-p",
            package,
            "-c",
            "android.intent.category.LAUNCHER",
            "1",
        ])?;
        if !out.contains("Events injected: 1") {
            let reason = out
                .lines()
                .last()
                .unwrap_or("")
                .chars()
                .take(120)
                .collect::<String>();
            return Err(format!("无法启动 XXL。{reason}"));
        }
        Ok(())
    }

    /// Tap one point on the selected device. Only call this for an explicitly
    /// authorized in-game action such as an update confirmation.
    pub fn tap(&self, d: &Device, x: u32, y: u32) -> Result<(), String> {
        self.check(d)?;
        self.0.run(&[
            "-s",
            &d.serial,
            "shell",
            "input",
            "tap",
            &x.to_string(),
            &y.to_string(),
        ])?;
        Ok(())
    }

    /// Swipe once on the selected device with an explicit duration in
    /// milliseconds. Used for the short downward pull inside a level list.
    pub fn swipe(
        &self,
        d: &Device,
        x1: u32,
        y1: u32,
        x2: u32,
        y2: u32,
        duration_ms: u32,
    ) -> Result<(), String> {
        self.check(d)?;
        let (x1s, y1s, x2s, y2s, dur) = (
            x1.to_string(),
            y1.to_string(),
            x2.to_string(),
            y2.to_string(),
            duration_ms.to_string(),
        );
        self.0.run(&[
            "-s", &d.serial, "shell", "input", "swipe", &x1s, &y1s, &x2s, &y2s, &dur,
        ])?;
        Ok(())
    }

    /// Press the Android BACK key once on the selected device.
    pub fn back(&self, d: &Device) -> Result<(), String> {
        self.check(d)?;
        self.0
            .run(&["-s", &d.serial, "shell", "input", "keyevent", "4"])?;
        Ok(())
    }

    /// Dump the Android accessibility hierarchy, read it, and remove the
    /// temporary on-device file. Unity surfaces expose no in-game text nodes.
    pub fn dump_ui(&self, d: &Device) -> Result<String, String> {
        self.check(d)?;
        const REMOTE: &str = "/data/local/tmp/maaxxl-ui.xml";
        let s = &d.serial;
        let dumped = self.text(&["-s", s, "shell", "uiautomator", "dump", REMOTE]);
        let read = self.text(&["-s", s, "exec-out", "cat", REMOTE]);
        let _ = self.0.run(&["-s", s, "shell", "rm", "-f", REMOTE]);
        dumped?;
        let xml = read?;
        if !xml.contains("<hierarchy") {
            return Err("无法读取界面控件信息。".into());
        }
        Ok(xml)
    }
}

pub(crate) fn decode(data: &[u8]) -> Result<Frame, String> {
    const BAD: &str = "PNG 截图损坏或不完整，请重新获取。";
    if !data.ends_with(b"\x00\x00\x00\x00IEND\xaeB\x60\x82") {
        return Err(BAD.into());
    }
    let mut decoder = png::Decoder::new(data);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|_| BAD)?;
    let info = reader.info();
    if info.animation_control.is_some()
        || u64::from(info.width) * u64::from(info.height) > 32_000_000
    {
        return Err("仅支持单帧 PNG，请降低模拟器分辨率。".into());
    }
    let mut buf = vec![0; reader.output_buffer_size()];
    let frame = reader.next_frame(&mut buf).map_err(|_| BAD)?;
    reader.finish().map_err(|_| BAD)?;
    let mut bgra = Vec::with_capacity((frame.width * frame.height * 4) as usize);
    for px in buf[..frame.buffer_size()].chunks_exact(frame.color_type.samples()) {
        match px {
            [_, alpha] | [_, _, _, alpha] if *alpha != 255 => {
                return Err("PNG 含有透明像素，请使用不透明的原始截图。".into());
            }
            [gray] | [gray, _] => bgra.extend_from_slice(&[*gray, *gray, *gray, 255]),
            [r, g, b, ..] => bgra.extend_from_slice(&[*b, *g, *r, 255]),
            _ => return Err(BAD.into()),
        }
    }
    Ok(Frame {
        width: frame.width,
        height: frame.height,
        bgra,
    })
}

/// Only a registered MuMu installation can enable unattended discovery.
pub fn find_adb() -> Option<PathBuf> {
    #[cfg(windows)]
    if let Some(install) = mumu_install() {
        return Some(install.adb);
    }
    find_manual_adb()
}

/// Suggest an executable for the user to confirm. Never run SDK/PATH candidates at startup.
pub fn find_manual_adb() -> Option<PathBuf> {
    use std::env;
    let mut candidates = Vec::new();
    for key in ["ANDROID_SDK_ROOT", "ANDROID_HOME"] {
        if let Some(root) = env::var_os(key) {
            candidates.push(PathBuf::from(root).join("platform-tools/adb.exe"));
        }
    }
    if let Some(root) = env::var_os("LOCALAPPDATA") {
        candidates.push(PathBuf::from(root).join("Android/Sdk/platform-tools/adb.exe"));
    }
    if let Some(path) = env::var_os("PATH") {
        candidates.extend(env::split_paths(&path).map(|dir| dir.join("adb.exe")));
    }
    candidates.into_iter().find(|path| {
        path.is_absolute()
            && !path
                .to_string_lossy()
                .replace('/', "\\")
                .starts_with("\\\\")
            && path.is_file()
    })
}

#[cfg(windows)]
pub(crate) struct MumuInstall {
    pub adb: PathBuf,
    pub manager: Option<PathBuf>,
}

#[cfg(windows)]
impl MumuInstall {
    fn from_root(root: PathBuf) -> Option<Self> {
        // Reject relative and network locations before doing any filesystem I/O.
        if !root.is_absolute()
            || root
                .to_string_lossy()
                .replace('/', "\\")
                .starts_with("\\\\")
        {
            return None;
        }
        let main = root.join("nx_main");
        let adb = std::fs::read_dir(root.join("nx_device"))
            .ok()
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let version = entry
                    .file_name()
                    .to_str()?
                    .split('.')
                    .map(str::parse::<u32>)
                    .collect::<Result<Vec<_>, _>>()
                    .ok()?;
                let path = entry.path().join("shell/adb.exe");
                path.is_file().then_some((version, path))
            })
            .max()
            .map(|(_, path)| path)
            .unwrap_or_else(|| main.join("adb.exe"));
        if !adb.is_file() {
            return None;
        }
        // Recent MuMu versions split the versioned device shell and the main tools.
        let manager = [
            adb.with_file_name("MuMuManager.exe"),
            main.join("MuMuManager.exe"),
        ]
        .into_iter()
        .find(|path| path.is_file());
        Some(Self { adb, manager })
    }
}

#[cfg(windows)]
pub(crate) fn mumu_install() -> Option<MumuInstall> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt, ptr::null_mut};
    use windows_sys::Win32::System::Registry::*;
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    let key = wide(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\MuMuPlayer");
    let value = wide("InstallLocation");
    for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        for view in [RRF_SUBKEY_WOW6464KEY, RRF_SUBKEY_WOW6432KEY] {
            let mut buffer = [0u16; 1024];
            let mut bytes = std::mem::size_of_val(&buffer) as u32;
            // SAFETY: Both names are NUL-terminated, and bytes is the size of the writable buffer.
            let status = unsafe {
                RegGetValueW(
                    hive,
                    key.as_ptr(),
                    value.as_ptr(),
                    view | RRF_RT_REG_SZ,
                    null_mut(),
                    buffer.as_mut_ptr().cast(),
                    &mut bytes,
                )
            };
            if status == 0 {
                let len = buffer.iter().position(|v| *v == 0).unwrap_or(buffer.len());
                let root = PathBuf::from(OsString::from_wide(&buffer[..len]));
                if let Some(install) = MumuInstall::from_root(root) {
                    return Some(install);
                }
            }
        }
    }
    None
}

#[cfg(all(test, windows))]
mod installation_tests {
    use super::*;

    #[test]
    fn registered_layout_pairs_the_latest_shell_with_its_own_main_tools() {
        use std::fs;
        let root = std::env::temp_dir().join(format!("maa-mumu-layout-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        for shell in ["9.0", "15.0", "other"] {
            let path = root.join("nx_device").join(shell).join("shell");
            fs::create_dir_all(&path).unwrap();
            fs::write(path.join("adb.exe"), []).unwrap();
        }
        let main = root.join("nx_main");
        fs::create_dir(&main).unwrap();
        let manager = main.join("MuMuManager.exe");
        fs::write(&manager, []).unwrap();
        fs::write(main.join("adb.exe"), []).unwrap();
        let install = MumuInstall::from_root(root.clone()).unwrap();
        assert_eq!(install.adb, root.join("nx_device/15.0/shell/adb.exe"));
        assert_eq!(install.manager, Some(manager));
        fs::remove_dir_all(root.join("nx_device")).unwrap();
        let legacy = MumuInstall::from_root(root.clone()).unwrap();
        assert_eq!(legacy.adb, main.join("adb.exe"));
        assert_eq!(legacy.manager, Some(main.join("MuMuManager.exe")));
        fs::remove_dir_all(root).unwrap();
        assert!(MumuInstall::from_root("relative".into()).is_none());
        assert!(MumuInstall::from_root(r"\\host\share".into()).is_none());
    }
}
