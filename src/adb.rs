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

    /// Start the game's launcher activity through Android's monkey command.
    /// The caller must have explicit authorization to open the game.
    pub fn launch(&self, d: &Device, package: &str) -> Result<(), String> {
        if package.is_empty()
            || package.len() > 128
            || !package
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_')
        {
            return Err("无效的应用包名。".into());
        }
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

    /// Type printable ASCII text one character at a time through `input text`, so
    /// shell metacharacters and `%s` are never interpreted. Spaces use KEYCODE_SPACE.
    pub fn input_text(&self, d: &Device, text: &str) -> Result<(), String> {
        self.check(d)?;
        let s = &d.serial;
        for ch in text.chars() {
            if ch == ' ' {
                self.0.run(&["-s", s, "shell", "input", "keyevent", "62"])?;
                continue;
            }
            if !ch.is_ascii_graphic() {
                return Err("输入内容仅支持可打印半角字符。".into());
            }
            let escaped = ch.to_string().replace('\'', "'\\''");
            let command = format!("input text '{escaped}'");
            self.0.run(&["-s", s, "shell", &command])?;
        }
        Ok(())
    }

    /// Select all text in the focused field (Ctrl+A) and delete it.
    pub fn clear_text(&self, d: &Device) -> Result<(), String> {
        self.check(d)?;
        let s = &d.serial;
        self.0
            .run(&["-s", s, "shell", "input", "keycombination", "113", "29"])?;
        thread::sleep(Duration::from_millis(120));
        self.0.run(&["-s", s, "shell", "input", "keyevent", "67"])?;
        Ok(())
    }

    /// Find the emulator touchscreen input device from `getevent -pl`.
    pub fn touch_device(&self, d: &Device) -> Result<String, String> {
        self.check(d)?;
        let out = self.text(&["-s", &d.serial, "shell", "getevent", "-pl"])?;
        for block in out.split("add device ").skip(1) {
            let Some((_, path)) = block.lines().next().unwrap_or("").split_once(": ") else {
                continue;
            };
            let path = path.trim();
            let valid = path
                .strip_prefix("/dev/input/event")
                .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
            if valid && block.contains("ABS_MT_POSITION_X") && block.contains("ABS_MT_POSITION_Y") {
                return Ok(path.to_owned());
            }
        }
        Ok("/dev/input/event4".into())
    }

    /// Drag on the touchscreen through raw `sendevent` writes. `adb shell input
    /// swipe` does not move the game's puzzle piece on MuMu, so the login flow
    /// pushes a short script and runs it with root shell privileges.
    pub fn sendevent_swipe(
        &self,
        d: &Device,
        input: &str,
        from: (i32, i32),
        to: (i32, i32),
    ) -> Result<(), String> {
        let Some(number) = input
            .strip_prefix("/dev/input/event")
            .filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        else {
            return Err("无法确定触摸屏输入设备。".into());
        };
        let _ = number;
        self.check(d)?;
        const STEPS: i32 = 30;
        let mut script = String::new();
        use std::fmt::Write as _;
        let line = |script: &mut String, kind: u8, code: u16, value: i32| {
            let _ = writeln!(script, "sendevent {input} {kind} {code} {value}");
        };
        line(&mut script, 3, 47, 0);
        line(&mut script, 3, 57, 801);
        line(&mut script, 3, 53, from.0);
        line(&mut script, 3, 54, from.1);
        line(&mut script, 1, 330, 1);
        line(&mut script, 1, 325, 1);
        line(&mut script, 0, 0, 0);
        for i in 1..=STEPS {
            let f = i as f64 / STEPS as f64;
            let x = (from.0 as f64 + (to.0 - from.0) as f64 * f).round() as i32;
            let y = (from.1 as f64 + (to.1 - from.1) as f64 * f).round() as i32;
            line(&mut script, 3, 53, x);
            line(&mut script, 3, 54, y);
            line(&mut script, 0, 0, 0);
            script.push_str("sleep 0.025\n");
        }
        script.push_str("sleep 0.3\n");
        line(&mut script, 3, 57, -1);
        line(&mut script, 1, 330, 0);
        line(&mut script, 1, 325, 0);
        line(&mut script, 0, 0, 0);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|v| v.as_nanos())
            .unwrap_or(0);
        let local =
            std::env::temp_dir().join(format!("maaxxl-swipe-{}-{stamp}.sh", std::process::id()));
        std::fs::write(&local, script.as_bytes())
            .map_err(|e| format!("无法写入滑块拖动脚本：{e}"))?;
        let local = local
            .to_str()
            .map(str::to_owned)
            .ok_or("临时目录路径包含无法传递给 ADB 的字符。")?;
        const REMOTE: &str = "/data/local/tmp/maaxxl-swipe.sh";
        let s = &d.serial;
        let pushed = self.0.run(&["-s", s, "push", &local, REMOTE]);
        let ran = pushed.and_then(|_| self.0.run(&["-s", s, "shell", "sh", REMOTE]));
        let _ = self.0.run(&["-s", s, "shell", "rm", "-f", REMOTE]);
        let _ = std::fs::remove_file(&local);
        ran?;
        self.check(d)?;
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

/// Suggest a local executable, leaving the actual connection to the user.
pub fn find_adb() -> Option<PathBuf> {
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
    #[cfg(windows)]
    candidates.extend(mumu_adb());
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
pub(crate) fn mumu_adb() -> Option<PathBuf> {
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
                let mut versioned = std::fs::read_dir(root.join("nx_device"))
                    .ok()
                    .into_iter()
                    .flatten()
                    .filter_map(|entry| entry.ok())
                    .map(|entry| entry.path().join("shell/adb.exe"))
                    .filter(|path| path.is_file())
                    .collect::<Vec<_>>();
                versioned.sort();
                if let Some(path) = versioned.pop() {
                    if path.is_absolute() && !path.to_string_lossy().starts_with("\\\\") {
                        return Some(path);
                    }
                }
                let path = root.join("nx_main/adb.exe");
                if path.is_absolute()
                    && !path.to_string_lossy().starts_with("\\\\")
                    && path.is_file()
                {
                    return Some(path);
                }
            }
        }
    }
    None
}
