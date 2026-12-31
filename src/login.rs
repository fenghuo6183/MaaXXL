//! Login flow for XXL on an explicitly selected local emulator.
//!
//! This step launches the game, waits for the settled title screen, taps
//! `TAP TO START` once and then waits for the lobby. If a platform member
//! login form, a slider captcha or an "already logged in" dialog appears, the
//! flow returns an error and stops without touching any login control.
use crate::adb::{decode, Adb, Device, Frame, Transport, MIN_API};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// Game package whose launcher activity is opened after the user clicks the button.
pub const PACKAGE: &str = "com.nightfun.xxlwoofia";
/// Screenshot coordinate space the title crops were taken from.
const CANVAS: (u32, u32) = (1080, 1920);
/// `XXL猛汉特区` logo area on the settled title cover.
const BADGE_AREA: [u32; 4] = [270, 1285, 530, 395];
/// `TAP TO START` text area on the settled title cover.
const TAP_AREA: [u32; 4] = [345, 1748, 390, 74];
/// Top-left corner that holds the `SKIP` button only while the opening
/// animation or its transition is still on screen.
const CLEAN_AREA: [u32; 4] = [30, 95, 160, 70];
/// Point proven on a real device to hit the `TAP TO START` text (the text rows
/// sit in the upper half of `TAP_AREA`).
const TAP_POINT: (u32, u32) = (540, 1765);
/// Lower-left `市集` button on the settled lobby screen.
const LOBBY_AREA: [u32; 4] = [118, 1458, 220, 100];
/// RGB RMS ceiling: the same cover at a later moment scores ~14-18; the
/// opening animation scores >=104 in the badge area.
const TITLE_MAX_RMS: f64 = 40.0;
/// RGB RMS ceiling for the settled lobby: measured lobby frames score 4.7-10.9,
/// the loading-to-lobby transition scores ~39.5 and non-lobby screens >=87.7.
const LOBBY_MAX_RMS: f64 = 25.0;
const POLL: Duration = Duration::from_millis(350);
const TIMEOUT: Duration = Duration::from_secs(120);
const MAX_UPDATE_TAPS: u32 = 4;

/// Stopping reasons for native login surfaces. Each one pauses the flow with
/// an explicit error; none of them clicks a login or verification control.
pub const PLATFORM_LOGIN_ERROR: &str = "检测到「平台会员登录」表单：登录流程已报错并暂停，不会自动登录或通过验证。请先在模拟器中手动登录后重试。";
pub const LOGIN_CAPTCHA_ERROR: &str = "检测到滑块验证「拖动拼图至空缺内完成验证」：登录流程已报错并暂停，不会自动完成验证。请先在模拟器中手动登录后重试。";
pub const ALREADY_LOGGED_IN_ERROR: &str =
    "检测到「已登入」提示对话框：登录流程已报错并暂停，不会点击确认或切换账号。";

struct Templates {
    badge: Frame,
    tap: Frame,
    clean: Frame,
    lobby: Frame,
}

fn templates() -> Result<&'static Templates, String> {
    static TEMPLATES: OnceLock<Result<Templates, String>> = OnceLock::new();
    TEMPLATES
        .get_or_init(|| {
            Ok(Templates {
                badge: decode(include_bytes!("../assets/login/title_badge.png"))
                    .map_err(|e| format!("标题徽标模板损坏：{e}"))?,
                tap: decode(include_bytes!("../assets/login/title_tap.png"))
                    .map_err(|e| format!("标题文字模板损坏：{e}"))?,
                clean: decode(include_bytes!("../assets/login/title_clean.png"))
                    .map_err(|e| format!("标题静帧模板损坏：{e}"))?,
                lobby: decode(include_bytes!("../assets/login/lobby_market.png"))
                    .map_err(|e| format!("大厅模板损坏：{e}"))?,
            })
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// Compare a template crop (sampled onto its canvas area) with the matching
/// relative area of the candidate frame. Returns RGB root-mean-square error.
fn match_rms(image: &Frame, template: &Frame, area: [u32; 4], canvas: (u32, u32)) -> f64 {
    let [ax, ay, aw, ah] = area;
    if template.width != aw || template.height != ah || image.width == 0 || image.height == 0 {
        return f64::INFINITY;
    }
    let (img_w, img_h) = (image.width as f64, image.height as f64);
    let (can_w, can_h) = (canvas.0 as f64, canvas.1 as f64);
    let (tpl_w, tpl_h) = (template.width as usize, template.height as usize);
    let mut total = 0.0_f64;
    let mut compared = 0_u64;
    for ty in 0..tpl_h {
        let y = (((ay as f64 + ty as f64 + 0.5) / can_h) * img_h).floor() as i64;
        let y = y.clamp(0, image.height as i64 - 1) as usize;
        for tx in 0..tpl_w {
            let x = (((ax as f64 + tx as f64 + 0.5) / can_w) * img_w).floor() as i64;
            let x = x.clamp(0, image.width as i64 - 1) as usize;
            let i = (y * image.width as usize + x) * 4;
            let t = (ty * tpl_w + tx) * 4;
            for k in 0..3 {
                let d = image.bgra[i + k] as f64 - template.bgra[t + k] as f64;
                total += d * d;
                compared += 1;
            }
        }
    }
    if compared == 0 {
        f64::INFINITY
    } else {
        (total / compared as f64).sqrt()
    }
}

/// Both the title badge and `TAP TO START` must match. The tap text sometimes
/// scores low during the opening animation, but the badge does not; requiring
/// both avoids reporting ready while the animation is still playing.
pub fn title_ready(image: &Frame) -> bool {
    let Ok(tpl) = templates() else {
        return false;
    };
    match_rms(image, &tpl.badge, BADGE_AREA, CANVAS) <= TITLE_MAX_RMS
        && match_rms(image, &tpl.tap, TAP_AREA, CANVAS) <= TITLE_MAX_RMS
        && match_rms(image, &tpl.clean, CLEAN_AREA, CANVAS) <= TITLE_MAX_RMS
}

/// The settled lobby shows the `市集` button in the lower-left corner.
pub fn lobby_ready(image: &Frame) -> bool {
    let Ok(tpl) = templates() else {
        return false;
    };
    match_rms(image, &tpl.lobby, LOBBY_AREA, CANVAS) <= LOBBY_MAX_RMS
}

/// The frames are close enough to be considered an unchanged screen. Used only
/// to throttle temporary UI dumps while waiting for an update dialog.
fn frames_close(a: &Frame, b: &Frame) -> bool {
    if a.width != b.width || a.height != b.height || a.bgra.len() != b.bgra.len() {
        return false;
    }
    let pixels = a.width as usize * a.height as usize;
    if pixels == 0 {
        return true;
    }
    let step = (pixels / 6000).max(1);
    let mut sum = 0_u64;
    let mut compared = 0_u64;
    let mut i = 0;
    while i < pixels {
        let off = i * 4;
        for k in 0..3 {
            sum += a.bgra[off + k].abs_diff(b.bgra[off + k]) as u64;
        }
        compared += 3;
        i += step;
    }
    sum as f64 / compared as f64 <= 1.5
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct UiNode {
    text: String,
    desc: String,
    clickable: bool,
    class: String,
    bounds: Option<(u32, u32)>,
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let pat = format!(" {name}=\"");
    let start = tag.find(&pat)? + pat.len();
    let rest = &tag[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_owned())
}

fn parse_bounds(value: &str) -> Option<(u32, u32)> {
    let nums: Vec<i64> = value
        .split(|c: char| !c.is_ascii_digit() && c != '-')
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse::<i64>().ok())
        .collect();
    if nums.len() != 4 {
        return None;
    }
    let (x1, y1, x2, y2) = (nums[0], nums[1], nums[2], nums[3]);
    if x2 <= x1 || y2 <= y1 || x2 <= 0 || y2 <= 0 {
        return None;
    }
    let cx = ((x1.max(0) + x2) / 2).max(0) as u32;
    let cy = ((y1.max(0) + y2) / 2).max(0) as u32;
    Some((cx, cy))
}

fn ui_nodes(xml: &str) -> Vec<UiNode> {
    let mut nodes = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<node") {
        rest = &rest[start + 5..];
        let Some(end) = rest.find('>') else {
            break;
        };
        let tag = &rest[..end];
        rest = &rest[end + 1..];
        nodes.push(UiNode {
            text: attr(tag, "text").unwrap_or_default(),
            desc: attr(tag, "content-desc").unwrap_or_default(),
            clickable: attr(tag, "clickable").is_some_and(|v| v == "true"),
            class: attr(tag, "class").unwrap_or_default(),
            bounds: attr(tag, "bounds").as_deref().and_then(parse_bounds),
        });
    }
    nodes
}

/// Return the center of an update dialog's confirm button, if the visible UI
/// hierarchy both mentions an update and exposes a clickable confirm control.
/// The in-game Unity dialog is not visible to UIAutomator; this covers native
/// dialogs only and never clicks a generic confirm without update context.
pub fn update_confirm_point(xml: &str) -> Option<(u32, u32)> {
    let nodes = ui_nodes(xml);
    let update_context = nodes.iter().any(|node| {
        let said = format!("{} {}", node.text, node.desc);
        said.contains("更新") || said.contains("新版本")
    });
    if !update_context {
        return None;
    }
    nodes
        .iter()
        .filter(|node| node.clickable || node.class.contains("Button"))
        .find_map(|node| {
            let label = node.text.trim();
            let desc = node.desc.trim();
            let confirmed = ["确认", "确认更新", "确定"]
                .iter()
                .any(|token| label == *token || desc == *token);
            confirmed.then_some(node.bounds).flatten()
        })
}

fn contains_any(said: &str, tokens: &[&str]) -> bool {
    tokens.iter().any(|token| said.contains(token))
}

fn node_text(node: &UiNode) -> String {
    format!("{} {}", node.text, node.desc)
}

fn is_platform_member_form(said: &str) -> bool {
    if contains_any(
        said,
        &[
            "平台会员登录",
            "平台會員登錄",
            "平台会员登入",
            "平台會員登入",
            "平台账号登录",
            "平台帳號登錄",
        ],
    ) {
        return true;
    }
    let guest = contains_any(said, &["访客登录", "訪客登入", "访客登入", "訪客登錄"]);
    let register = contains_any(said, &["注册会员", "註冊會員", "注册帐号", "註冊帳號"]);
    guest && register
}

fn is_slider_captcha(said: &str) -> bool {
    contains_any(
        said,
        &[
            "拖动拼图",
            "拖動拼圖",
            "拖动滑块",
            "拖動滑塊",
            "拼图验证",
            "拼圖驗證",
            "滑块验证",
            "滑塊驗證",
        ],
    ) || (contains_any(said, &["拖动", "拖動"])
        && contains_any(said, &["拼图", "拼圖"])
        && contains_any(said, &["验证", "驗證"]))
}

fn is_already_logged_in_dialog(said: &str) -> bool {
    contains_any(said, &["已登入", "已登录", "已登錄"])
        && contains_any(said, &["登出", "退出登录", "更换账号", "更換帳號"])
}

/// Inspect a UIAutomator dump for native login surfaces that must stop the
/// flow with an error instead of being solved or confirmed automatically.
pub fn blocking_login_prompt(xml: &str) -> Option<&'static str> {
    let said = ui_nodes(xml)
        .iter()
        .map(node_text)
        .collect::<Vec<_>>()
        .join("\n");
    if is_platform_member_form(&said) {
        Some(PLATFORM_LOGIN_ERROR)
    } else if is_slider_captcha(&said) {
        Some(LOGIN_CAPTCHA_ERROR)
    } else if is_already_logged_in_dialog(&said) {
        Some(ALREADY_LOGGED_IN_ERROR)
    } else {
        None
    }
}

#[derive(Debug)]
pub struct LoginOutcome {
    pub frame: Frame,
    pub elapsed: Duration,
    pub update_taps: u32,
    pub title_taps: u32,
}

/// Launch XXL, wait for the settled title cover, tap `TAP TO START` once and
/// wait for the lobby. Only update confirmation dialogs and that single title
/// tap may be sent; native login forms, captchas and "already logged in"
/// dialogs stop the flow with an error.
pub fn login<T: Transport>(adb: &Adb<T>, device: &Device) -> Result<LoginOutcome, String> {
    let version = adb.diagnose(device)?;
    if version.api < MIN_API {
        return Err("系统版本过低，请换用 Android 10（API 29）或更高版本。".into());
    }
    adb.launch(device, PACKAGE)?;
    let started = Instant::now();
    let deadline = started + TIMEOUT;
    let mut update_taps = 0_u32;
    let mut title_taps = 0_u32;
    let mut last: Option<Frame> = None;
    let mut stable = 0_u32;
    let mut last_dump: Option<Instant> = None;
    let mut last_tap: Option<Instant> = None;
    loop {
        let frame = adb.screenshot(device)?;
        if title_taps == 0 {
            if title_ready(&frame) {
                adb.tap(device, TAP_POINT.0, TAP_POINT.1)?;
                title_taps = 1;
                last_tap = Some(Instant::now());
                stable = 0;
                last = None;
                last_dump = None;
            }
        } else if lobby_ready(&frame) {
            return Ok(LoginOutcome {
                frame,
                elapsed: started.elapsed(),
                update_taps,
                title_taps,
            });
        }
        let now = Instant::now();
        if now >= deadline {
            return Err(if title_taps == 0 {
                format!(
                    "等待 XXL 标题画面超时（{} 秒）。请确认 XXL 已在前台、网络正常后重试。",
                    TIMEOUT.as_secs()
                )
            } else {
                format!(
                    "点击 TAP TO START 后等待进入 XXL 大厅超时（{} 秒）。请确认 XXL 已在前台、网络正常后重试。",
                    TIMEOUT.as_secs()
                )
            });
        }
        let close = last.as_ref().is_some_and(|prev| frames_close(prev, &frame));
        if close {
            stable += 1;
        } else {
            stable = 0;
        }
        last = Some(frame);
        let tap_quiet = last_tap.is_none_or(|t| t.elapsed() >= Duration::from_millis(1800));
        let dump_due = last_dump.is_none_or(|t| t.elapsed() >= Duration::from_millis(1200));
        if stable >= 1 && tap_quiet && dump_due {
            last_dump = Some(Instant::now());
            if let Ok(xml) = adb.dump_ui(device) {
                if let Some(reason) = blocking_login_prompt(&xml) {
                    return Err(reason.to_owned());
                }
                if title_taps == 0 {
                    if let Some((x, y)) = update_confirm_point(&xml) {
                        if update_taps < MAX_UPDATE_TAPS {
                            adb.tap(device, x, y)?;
                            update_taps += 1;
                            last_tap = Some(Instant::now());
                            stable = 0;
                            last = None;
                            continue;
                        }
                    }
                }
            }
        }
        if now + POLL < deadline {
            std::thread::sleep(POLL);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn frame(width: u32, height: u32) -> Frame {
        Frame {
            width,
            height,
            bgra: vec![0; (width * height * 4) as usize],
        }
    }

    fn put(frame: &mut Frame, x: u32, y: u32, b: u8, g: u8, r: u8) {
        let i = ((y * frame.width + x) * 4) as usize;
        frame.bgra[i..i + 4].copy_from_slice(&[b, g, r, 255]);
    }

    #[test]
    fn bundled_title_templates_decode_and_reject_blank_frames() {
        assert!(templates().is_ok());
        assert!(!title_ready(&frame(1080, 1920)));
        assert!(!title_ready(&frame(540, 960)));
    }

    #[test]
    fn match_rms_samples_area_relative_to_canvas() {
        let mut template = frame(2, 2);
        let colors = [(1, 2, 3), (4, 5, 6), (7, 8, 9), (10, 11, 12)];
        let mut tpl_pixels = Vec::new();
        for (ty, row) in [0_u32, 1].iter().enumerate() {
            for (tx, col) in [0_u32, 1].iter().enumerate() {
                let (b, g, r) = colors[ty * 2 + tx];
                put(&mut template, *col, *row, b, g, r);
                tpl_pixels.push((b, g, r));
            }
        }
        let mut image = frame(8, 8);
        // Canvas 4x4, area [2,2,2,2]: template pixels sample image x/y in {5,7}.
        for (ty, row) in [0_usize, 1].iter().enumerate() {
            for (tx, col) in [0_usize, 1].iter().enumerate() {
                let (b, g, r) = tpl_pixels[ty * 2 + tx];
                let x = (5 + 2 * *col) as u32;
                let y = (5 + 2 * *row) as u32;
                put(&mut image, x, y, b, g, r);
            }
        }
        let rms = match_rms(&image, &template, [2, 2, 2, 2], (4, 4));
        assert!(rms.abs() < 1e-9);
        put(&mut image, 5, 5, 255, 255, 255);
        let rms = match_rms(&image, &template, [2, 2, 2, 2], (4, 4));
        assert!(rms > 0.0);
    }

    #[test]
    fn update_confirm_requires_update_context_and_clickable_button() {
        let xml = r#"<hierarchy>
            <node text="发现新版本，是否更新？" clickable="false" bounds="[100,100][980,300]" />
            <node text="确认" clickable="true" class="android.widget.Button" bounds="[500,700][800,800]" />
        </hierarchy>"#;
        assert_eq!(update_confirm_point(xml), Some((650, 750)));
        let no_context = r#"<hierarchy>
            <node text="提示" clickable="false" bounds="[100,100][980,300]" />
            <node text="确认" clickable="true" class="android.widget.Button" bounds="[500,700][800,800]" />
        </hierarchy>"#;
        assert_eq!(update_confirm_point(no_context), None);
        let not_clickable = r#"<hierarchy>
            <node text="版本更新" clickable="false" bounds="[100,100][980,300]" />
            <node text="确认" clickable="false" class="android.widget.TextView" bounds="[500,700][800,800]" />
        </hierarchy>"#;
        assert_eq!(update_confirm_point(not_clickable), None);
        let no_bounds = r#"<hierarchy>
            <node text="版本更新" clickable="false" />
            <node text="确认" clickable="true" />
        </hierarchy>"#;
        assert_eq!(update_confirm_point(no_bounds), None);
    }

    #[test]
    fn parse_bounds_rejects_degenerate_rectangles() {
        assert_eq!(parse_bounds("[500,700][800,800]"), Some((650, 750)));
        assert_eq!(parse_bounds("[800,700][500,800]"), None);
        assert_eq!(parse_bounds("garbage"), None);
    }

    fn opaque_frame(width: u32, height: u32) -> Frame {
        let mut shot = frame(width, height);
        for px in shot.bgra.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        shot
    }

    fn paste(dst: &mut Frame, src: &Frame, x: u32, y: u32) {
        for sy in 0..src.height {
            for sx in 0..src.width {
                let di = (((y + sy) * dst.width + x + sx) * 4) as usize;
                let si = ((sy * src.width + sx) * 4) as usize;
                dst.bgra[di..di + 4].copy_from_slice(&src.bgra[si..si + 4]);
            }
        }
    }

    fn png_bytes(shot: &Frame) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut enc = png::Encoder::new(&mut bytes, shot.width, shot.height);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().unwrap();
        let mut rgb = Vec::with_capacity((shot.width * shot.height * 3) as usize);
        for px in shot.bgra.as_chunks::<4>().0 {
            rgb.extend_from_slice(&[px[2], px[1], px[0]]);
        }
        writer.write_image_data(&rgb).unwrap();
        writer.finish().unwrap();
        bytes
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum ScreenKind {
        Waiting,
        Title,
        Lobby,
        LoginForm,
    }

    fn title_frame() -> Frame {
        let tpl = templates().unwrap();
        let mut shot = opaque_frame(CANVAS.0, CANVAS.1);
        paste(&mut shot, &tpl.badge, BADGE_AREA[0], BADGE_AREA[1]);
        paste(&mut shot, &tpl.tap, TAP_AREA[0], TAP_AREA[1]);
        paste(&mut shot, &tpl.clean, CLEAN_AREA[0], CLEAN_AREA[1]);
        shot
    }

    fn lobby_frame() -> Frame {
        let tpl = templates().unwrap();
        let mut shot = opaque_frame(CANVAS.0, CANVAS.1);
        paste(&mut shot, &tpl.lobby, LOBBY_AREA[0], LOBBY_AREA[1]);
        shot
    }

    fn screen_png(kind: ScreenKind) -> Vec<u8> {
        let shot = match kind {
            ScreenKind::Title => title_frame(),
            ScreenKind::Lobby => lobby_frame(),
            ScreenKind::Waiting | ScreenKind::LoginForm => opaque_frame(CANVAS.0, CANVAS.1),
        };
        png_bytes(&shot)
    }

    #[derive(Clone, Copy)]
    enum AfterTap {
        Lobby,
        LoginForm,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Stage {
        Title,
        Lobby,
        LoginForm,
    }

    struct FakeScene {
        update: bool,
        update_confirmed: bool,
        after_tap: AfterTap,
        stage: Stage,
        taps: Vec<(u32, u32)>,
    }

    struct Fake(RefCell<FakeScene>);

    const UPDATE_XML: &str = r#"<hierarchy rotation="0"><node text="发现新版本，是否更新？" class="android.widget.TextView" clickable="false" bounds="[100,100][980,300]" /><node text="确认更新" class="android.widget.Button" clickable="true" bounds="[500,700][800,800]" /></hierarchy>"#;
    const FORM_XML: &str = r#"<hierarchy rotation="0"><node text="平台会员登录" class="android.widget.TextView" clickable="false" bounds="[460,790][621,827]" /><node text="注册会员" class="android.widget.TextView" clickable="true" bounds="[100,900][300,960]" /><node text="访客登录" class="android.widget.TextView" clickable="true" bounds="[100,1000][300,1060]" /><node text="确认" class="android.widget.Button" clickable="true" bounds="[500,700][800,800]" /></hierarchy>"#;

    impl Fake {
        fn new(update: bool, after_tap: AfterTap) -> Self {
            Fake(RefCell::new(FakeScene {
                update,
                update_confirmed: false,
                after_tap,
                stage: Stage::Title,
                taps: Vec::new(),
            }))
        }
    }

    impl Transport for Fake {
        fn run(&self, args: &[&str]) -> Result<Vec<u8>, String> {
            const SERIAL: &str = "127.0.0.1:16384";
            if args == ["devices", "-l"] {
                let list = format!(
                    "List of devices attached\n{SERIAL} device model:Pixel transport_id:5\n"
                );
                return Ok(list.into_bytes());
            }
            if args.len() < 2 || args[1] != SERIAL {
                return Err(format!("unexpected adb command: {}", args.join(" ")));
            }
            let rest = &args[2..];
            match rest {
                ["get-state"] => Ok(b"device".to_vec()),
                ["shell", "getprop", "ro.build.version.sdk"] => Ok(b"35".to_vec()),
                ["shell", "getprop", "ro.build.version.release"] => Ok(b"15".to_vec()),
                ["shell", "monkey", "-p", "com.nightfun.xxlwoofia", "-c", "android.intent.category.LAUNCHER", "1"] => {
                    Ok(b"Events injected: 1".to_vec())
                }
                ["exec-out", "screencap", "-p"] => {
                    let kind = {
                        let scene = self.0.borrow();
                        if scene.update && !scene.update_confirmed {
                            ScreenKind::Waiting
                        } else {
                            match scene.stage {
                                Stage::Title => ScreenKind::Title,
                                Stage::Lobby => ScreenKind::Lobby,
                                Stage::LoginForm => ScreenKind::LoginForm,
                            }
                        }
                    };
                    Ok(screen_png(kind))
                }
                ["shell", "input", "tap", x, y] => {
                    let x: u32 = x.parse().map_err(|_| "bad tap x".to_owned())?;
                    let y: u32 = y.parse().map_err(|_| "bad tap y".to_owned())?;
                    let mut scene = self.0.borrow_mut();
                    scene.taps.push((x, y));
                    if scene.update && !scene.update_confirmed && (x, y) == (650, 750) {
                        scene.update_confirmed = true;
                    } else if (x, y) == TAP_POINT && scene.stage == Stage::Title {
                        scene.stage = match scene.after_tap {
                            AfterTap::Lobby => Stage::Lobby,
                            AfterTap::LoginForm => Stage::LoginForm,
                        };
                    }
                    Ok(Vec::new())
                }
                ["shell", "uiautomator", "dump", "/data/local/tmp/maaxxl-ui.xml"] => {
                    Ok(b"UI hierchary dumped to: /data/local/tmp/maaxxl-ui.xml".to_vec())
                }
                ["exec-out", "cat", "/data/local/tmp/maaxxl-ui.xml"] => {
                    let scene = self.0.borrow();
                    let xml = if scene.update && !scene.update_confirmed {
                        UPDATE_XML
                    } else if scene.stage == Stage::LoginForm {
                        FORM_XML
                    } else {
                        r#"<hierarchy rotation="0"></hierarchy>"#
                    };
                    Ok(xml.as_bytes().to_vec())
                }
                ["shell", "rm", "-f", "/data/local/tmp/maaxxl-ui.xml"] => Ok(Vec::new()),
                other => Err(format!("unexpected adb command: {other:?}")),
            }
        }
    }

    fn fake_device() -> Device {
        Device {
            serial: "127.0.0.1:16384".into(),
            state: "device".into(),
            model: "Pixel".into(),
            transport: "5".into(),
        }
    }

    #[test]
    fn bundled_lobby_template_matches_only_lobby_frames() {
        assert!(templates().is_ok());
        let lobby = lobby_frame();
        assert!(lobby_ready(&lobby));
        assert!(!title_ready(&lobby));
        let title = title_frame();
        assert!(title_ready(&title));
        assert!(!lobby_ready(&title));
        let mut blank = lobby_frame();
        blank.bgra.fill(0);
        assert!(!lobby_ready(&blank));
        assert!(!lobby_ready(&frame(2, 2)));
    }

    #[test]
    fn blocking_login_prompt_matches_form_captcha_and_logged_in_dialog() {
        assert_eq!(blocking_login_prompt(FORM_XML), Some(PLATFORM_LOGIN_ERROR));
        let captcha = r#"<hierarchy rotation="0"><node text="拖动拼图至空缺内完成验证" class="android.widget.TextView" bounds="[200,700][880,760]" /><node text="刷新CF" class="android.widget.Button" clickable="true" bounds="[900,700][1000,760]" /></hierarchy>"#;
        assert_eq!(blocking_login_prompt(captcha), Some(LOGIN_CAPTCHA_ERROR));
        let logged_in = r#"<hierarchy rotation="0"><node text="已登入，如需更换账号请先登出。" class="android.widget.TextView" bounds="[100,800][980,900]" /><node text="确认" class="android.widget.Button" clickable="true" bounds="[440,1000][640,1080]" /></hierarchy>"#;
        assert_eq!(
            blocking_login_prompt(logged_in),
            Some(ALREADY_LOGGED_IN_ERROR)
        );
        assert_eq!(blocking_login_prompt(UPDATE_XML), None);
        assert_eq!(
            blocking_login_prompt(r#"<hierarchy rotation="0"></hierarchy>"#),
            None
        );
        let traditional = r#"<hierarchy rotation="0"><node text="平台會員登錄" /><node text="訪客登入" /><node text="註冊會員" /></hierarchy>"#;
        assert_eq!(
            blocking_login_prompt(traditional),
            Some(PLATFORM_LOGIN_ERROR)
        );
        let guest_only = r#"<hierarchy rotation="0"><node text="访客登录" /></hierarchy>"#;
        assert_eq!(blocking_login_prompt(guest_only), None);
    }

    #[test]
    fn login_taps_title_once_and_succeeds_when_lobby_settles() {
        let adb = Adb(Fake::new(false, AfterTap::Lobby));
        let outcome = login(&adb, &fake_device()).unwrap();
        assert_eq!(outcome.update_taps, 0);
        assert_eq!(outcome.title_taps, 1);
        assert_eq!((outcome.frame.width, outcome.frame.height), CANVAS);
        let scene = adb.0 .0.borrow();
        assert_eq!(scene.taps, vec![TAP_POINT]);
    }

    #[test]
    fn login_handles_update_confirm_then_taps_title_and_enters_lobby() {
        let adb = Adb(Fake::new(true, AfterTap::Lobby));
        let outcome = login(&adb, &fake_device()).unwrap();
        assert_eq!(outcome.update_taps, 1);
        assert_eq!(outcome.title_taps, 1);
        let scene = adb.0 .0.borrow();
        assert_eq!(scene.taps, vec![(650, 750), TAP_POINT]);
    }

    #[test]
    fn login_stops_with_error_on_platform_member_form() {
        let adb = Adb(Fake::new(false, AfterTap::LoginForm));
        let error = login(&adb, &fake_device()).unwrap_err();
        assert_eq!(error, PLATFORM_LOGIN_ERROR);
        let scene = adb.0 .0.borrow();
        assert_eq!(scene.stage, Stage::LoginForm);
        assert_eq!(scene.taps, vec![TAP_POINT]);
    }
}
