//! MuMu external renderer screenshot channel.
//!
//! The IPC returns a bottom-up RGBA frame; callers receive a top-down PNG
//! that matches the rest of the capture pipeline.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureConfig {
    pub root: PathBuf,
    pub instance: u64,
}

#[derive(Clone, Debug)]
pub struct CapturedPng {
    pub width: u32,
    pub height: u32,
    pub png: Vec<u8>,
}

pub fn validate_root(root: &Path) -> Result<(), String> {
    let text = root.to_string_lossy();
    if text.trim().is_empty() {
        return Err("请先填写 MuMu 安装路径。".into());
    }
    if !root.is_absolute() || text.replace('/', "\\").starts_with("\\\\") {
        return Err("MuMu 安装路径必须是本机绝对路径。".into());
    }
    if !root.is_dir() {
        return Err("MuMu 安装路径不存在，请填写 MuMu 安装目录的根目录。".into());
    }
    let dll = root
        .join("nx_main")
        .join("sdk")
        .join("external_renderer_ipc.dll");
    if !dll.is_file() {
        return Err(
            "未找到 MuMu 截屏组件（nx_main/sdk/external_renderer_ipc.dll），请检查安装路径。"
                .into(),
        );
    }
    Ok(())
}

/// Reverse rows in place: MuMu IPC rows are bottom-up, DIB/PNG are top-down.
pub fn flip_rows_vertical(width: u32, height: u32, pixels: &mut [u8]) -> Result<(), String> {
    let row = width as usize * 4;
    let total = row
        .checked_mul(height as usize)
        .ok_or("MuMu 截图尺寸过大。")?;
    if total != pixels.len() {
        return Err("MuMu 截图像素长度与尺寸不一致。".into());
    }
    let mut scratch = vec![0u8; row];
    for y in 0..height as usize / 2 {
        let top = y * row;
        let bottom = (height as usize - 1 - y) * row;
        scratch.copy_from_slice(&pixels[top..top + row]);
        pixels.copy_within(bottom..bottom + row, top);
        pixels[bottom..bottom + row].copy_from_slice(&scratch);
    }
    Ok(())
}

pub fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or("MuMu 截图尺寸过大。")?;
    if width == 0 || height == 0 || rgba.len() != expected {
        return Err("MuMu 截图像素长度与尺寸不一致。".into());
    }
    let mut png = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|_| "MuMu 截图 PNG 编码失败。")?;
        writer
            .write_image_data(rgba)
            .map_err(|_| "MuMu 截图 PNG 写入失败。")?;
    }
    Ok(png)
}

/// Encode a top-down BGRA frame (the app's screenshot buffer) as RGBA PNG.
pub fn encode_bgra_png(width: u32, height: u32, bgra: &[u8]) -> Result<Vec<u8>, String> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or("截图尺寸过大。")?;
    if width == 0 || height == 0 || bgra.len() != expected {
        return Err("截图像素长度与尺寸不一致。".into());
    }
    let mut rgba = bgra.to_vec();
    for px in rgba.chunks_exact_mut(4) {
        px.swap(0, 2);
        px[3] = 255;
    }
    encode_rgba_png(width, height, &rgba)
}

/// Convert raw IPC RGBA rows (bottom-up) to a top-down PNG.
pub fn rgba_to_png(width: u32, height: u32, mut rgba: Vec<u8>) -> Result<CapturedPng, String> {
    flip_rows_vertical(width, height, &mut rgba)?;
    let png = encode_rgba_png(width, height, &rgba)?;
    Ok(CapturedPng { width, height, png })
}

#[cfg(windows)]
pub fn capture_png(config: &CaptureConfig) -> Result<CapturedPng, String> {
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::FreeLibrary;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    type Connect = unsafe extern "system" fn(*const u16, i32) -> i32;
    type Capture = unsafe extern "system" fn(i32, i32, i32, *mut i32, *mut i32, *mut u8) -> i32;
    type Disconnect = unsafe extern "system" fn(i32) -> i32;

    const FIRST_BUFFER: usize = 32 * 1024 * 1024;
    const RETRY_BUFFER: usize = 96 * 1024 * 1024;

    validate_root(&config.root)?;
    if config.instance > i32::MAX as u64 {
        return Err("MuMu 实例序号超出支持范围。".into());
    }
    let dll = config
        .root
        .join("nx_main")
        .join("sdk")
        .join("external_renderer_ipc.dll");
    let wide = |s: &std::ffi::OsStr| -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        s.encode_wide().chain([0]).collect()
    };
    let dll_wide = wide(dll.as_os_str());
    let root_wide = wide(config.root.as_os_str());
    // SAFETY: The path is NUL-terminated and the module handle is checked before use.
    let module = unsafe { LoadLibraryW(dll_wide.as_ptr()) };
    if module.is_null() {
        return Err("无法加载 MuMu 截屏组件，请确认 MuMu 已安装且版本受支持。".into());
    }
    struct Module(*mut c_void);
    impl Drop for Module {
        fn drop(&mut self) {
            unsafe {
                FreeLibrary(self.0);
            }
        }
    }
    let module = Module(module);

    unsafe fn symbol<T: Copy>(module: *mut c_void, name: &[u8]) -> Result<T, String> {
        let proc = unsafe { GetProcAddress(module, name.as_ptr()) }
            .ok_or_else(|| "MuMu 截屏组件缺少所需接口，请更新 MuMu。".to_string())?;
        Ok(unsafe { std::mem::transmute_copy(&proc) })
    }
    // SAFETY: Each symbol is copied into the exact signature used by the DLL.
    let connect: Connect = unsafe { symbol(module.0, b"nemu_connect\0") }?;
    let capture: Capture = unsafe { symbol(module.0, b"nemu_capture_display\0") }?;
    let disconnect: Disconnect = unsafe { symbol(module.0, b"nemu_disconnect\0") }?;

    // SAFETY: root_wide is NUL-terminated; instance is checked to fit i32 above.
    let handle = unsafe { connect(root_wide.as_ptr(), config.instance as i32) };
    if handle <= 0 {
        return Err("无法连接 MuMu 截屏通道，请确认该实例正在运行且序号匹配。".into());
    }
    struct Session {
        handle: i32,
        disconnect: Disconnect,
    }
    impl Drop for Session {
        fn drop(&mut self) {
            unsafe {
                (self.disconnect)(self.handle);
            }
        }
    }
    let session = Session { handle, disconnect };

    let try_capture = |bytes: usize| -> Result<(i32, i32, Vec<u8>), String> {
        let mut pixels = vec![0u8; bytes];
        let mut width = 0i32;
        let mut height = 0i32;
        // SAFETY: The buffer is writable for `bytes`, and out pointers are valid locals.
        let status = unsafe {
            capture(
                session.handle,
                0,
                bytes as i32,
                &mut width,
                &mut height,
                pixels.as_mut_ptr(),
            )
        };
        if status != 0 {
            return Err("MuMu 截屏失败，请确认游戏画面已渲染并重新测试。".into());
        }
        if width <= 0 || height <= 0 {
            return Err("MuMu 截屏返回了无效尺寸。".into());
        }
        let needed = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or("MuMu 截图尺寸过大。")?;
        if needed > bytes {
            return Err("MuMu 截图尺寸超过缓冲区。".into());
        }
        pixels.truncate(needed);
        Ok((width, height, pixels))
    };

    let (width, height, pixels) = match try_capture(FIRST_BUFFER) {
        Ok((w, h, mut px)) => {
            let all_zero = px.iter().all(|&b| b == 0);
            if all_zero {
                // A too-small buffer can still report success with zeroed pixels.
                match try_capture(RETRY_BUFFER) {
                    Ok((rw, rh, rp)) if !rp.iter().all(|&b| b == 0) => (rw, rh, rp),
                    _ => (w, h, std::mem::take(&mut px)),
                }
            } else {
                (w, h, px)
            }
        }
        Err(first) => match try_capture(RETRY_BUFFER) {
            Ok((w, h, px)) => (w, h, px),
            Err(_) => return Err(first),
        },
    };
    if pixels.iter().all(|&b| b == 0) {
        return Err("MuMu 截屏返回全黑画面，请确认模拟器画面正常或降低分辨率后重试。".into());
    }
    let captured = rgba_to_png(width as u32, height as u32, pixels)?;
    Ok(captured)
}

#[cfg(not(windows))]
pub fn capture_png(_config: &CaptureConfig) -> Result<CapturedPng, String> {
    Err("MuMu 截屏增强仅支持 Windows。".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vertical_flip_moves_rows_and_keeps_columns() {
        let mut pixels = vec![
            1, 2, 3, 4, 5, 6, 7, 8, // bottom row in IPC order
            9, 10, 11, 12, 13, 14, 15, 16, // middle
            17, 18, 19, 20, 21, 22, 23, 24, // top row in IPC order
        ];
        flip_rows_vertical(2, 3, &mut pixels).unwrap();
        assert_eq!(&pixels[..8], &[17, 18, 19, 20, 21, 22, 23, 24]);
        assert_eq!(&pixels[8..16], &[9, 10, 11, 12, 13, 14, 15, 16]);
        assert_eq!(&pixels[16..], &[1, 2, 3, 4, 5, 6, 7, 8]);
    }

    #[test]
    fn ipc_frame_becomes_top_down_opaque_png() {
        // width=2, height=2: IPC bottom row is red/green, top row is blue/white.
        let rgba = vec![
            255, 0, 0, 255, 0, 255, 0, 255, // bottom
            0, 0, 255, 255, 255, 255, 255, 255, // top
        ];
        let captured = rgba_to_png(2, 2, rgba).unwrap();
        assert_eq!((captured.width, captured.height), (2, 2));
        let frame = crate::adb::decode(&captured.png).unwrap();
        assert_eq!(frame.width, 2);
        assert_eq!(frame.height, 2);
        // Top row BGRA: blue, white.
        assert_eq!(&frame.bgra[..8], &[255, 0, 0, 255, 255, 255, 255, 255]);
        // Bottom row BGRA: red, green.
        assert_eq!(&frame.bgra[8..], &[0, 0, 255, 255, 0, 255, 0, 255]);
    }

    #[test]
    fn invalid_dimensions_are_rejected() {
        assert!(encode_rgba_png(2, 2, &[0; 3]).is_err());
        assert!(flip_rows_vertical(2, 2, &mut [0; 3]).is_err());
        assert!(encode_rgba_png(0, 1, &[]).is_err());
    }

    #[test]
    fn bgra_frame_encodes_back_to_bgra() {
        let frame = crate::adb::Frame {
            width: 2,
            height: 1,
            bgra: vec![10, 20, 30, 255, 40, 50, 60, 255],
        };
        let png = encode_bgra_png(2, 1, &frame.bgra).unwrap();
        let decoded = crate::adb::decode(&png).unwrap();
        assert_eq!(decoded.width, 2);
        assert_eq!(decoded.height, 1);
        assert_eq!(decoded.bgra, frame.bgra);
    }
}
