//! Login flow for XXL on an explicitly selected local emulator.
//!
//! This step only launches the game and waits for the settle title screen
//! (`TAP TO START`). It never taps the title screen and never enters the lobby.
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
/// RGB RMS ceiling: the same cover at a later moment scores ~14-18; the
/// opening animation scores >=104 in the badge area.
const TITLE_MAX_RMS: f64 = 40.0;
const POLL: Duration = Duration::from_millis(350);
const TIMEOUT: Duration = Duration::from_secs(120);
const MAX_UPDATE_TAPS: u32 = 4;

struct Templates {
    badge: Frame,
    tap: Frame,
    clean: Frame,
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

#[derive(Debug)]
pub struct LoginOutcome {
    pub frame: Frame,
    pub elapsed: Duration,
    pub update_taps: u32,
}

/// Launch XXL and wait until the settled title cover is visible. Only update
/// confirmation dialogs may be clicked; `TAP TO START` is never clicked.
pub fn login<T: Transport>(adb: &Adb<T>, device: &Device) -> Result<LoginOutcome, String> {
    let version = adb.diagnose(device)?;
    if version.api < MIN_API {
        return Err("系统版本过低，请换用 Android 10（API 29）或更高版本。".into());
    }
    adb.launch(device, PACKAGE)?;
    let started = Instant::now();
    let deadline = started + TIMEOUT;
    let mut update_taps = 0_u32;
    let mut last: Option<Frame> = None;
    let mut stable = 0_u32;
    let mut last_dump: Option<Instant> = None;
    let mut last_tap: Option<Instant> = None;
    loop {
        let frame = adb.screenshot(device)?;
        if title_ready(&frame) {
            return Ok(LoginOutcome {
                frame,
                elapsed: started.elapsed(),
                update_taps,
            });
        }
        let now = Instant::now();
        if now >= deadline {
            return Err(format!(
                "等待 XXL 标题画面超时（{} 秒）。请确认 XXL 已在前台、网络正常后重试。",
                TIMEOUT.as_secs()
            ));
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
        if now + POLL < deadline {
            std::thread::sleep(POLL);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
