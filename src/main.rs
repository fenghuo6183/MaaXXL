#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod ui;

#[cfg(windows)]
fn main() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() == Some(std::ffi::OsStr::new("--pet-replay")) {
        if maa_xxl::pet::replay::command(&args.collect::<Vec<_>>()).is_err() {
            std::process::exit(2);
        }
        return;
    }
    use windows_sys::{
        w,
        Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR},
    };
    if let Err(message) = ui::run() {
        let text = message.encode_utf16().chain([0]).collect::<Vec<_>>();
        // SAFETY: Both strings are nul-terminated and live until the dialog closes.
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                text.as_ptr(),
                w!("MaaXXL"),
                MB_ICONERROR,
            );
        }
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("MaaXXL 的桌面入口只支持 Windows。");
    std::process::exit(1);
}
