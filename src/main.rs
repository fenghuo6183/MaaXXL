#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod ui;

#[cfg(windows)]
fn main() {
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
