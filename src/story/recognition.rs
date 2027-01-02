use super::*;

// Coordinates are reference regions, never an unconditional device action.
pub(super) fn center([x, y, w, h]: [u32; 4]) -> Point {
    (x + w / 2, y + h / 2)
}

fn patch_error(f: &Frame, [x, y, w, h]: [u32; 4], profile: &[u8], cols: u32) -> u32 {
    let rows = profile.len() as u32 / cols;
    let mut error = 0;
    for r in 0..rows {
        for c in 0..cols {
            let mut sum = 0;
            let mut n = 0;
            for j in y + r * h / rows..y + (r + 1) * h / rows {
                for i in x + c * w / cols..x + (c + 1) * w / cols {
                    let k = ((j * f.width + i) * 4) as usize;
                    sum += (29 * f.bgra[k] as u32
                        + 150 * f.bgra[k + 1] as u32
                        + 77 * f.bgra[k + 2] as u32)
                        / 256;
                    n += 1;
                }
            }
            error += (sum / n)
                .abs_diff(profile[(r * cols + c) as usize] as u32)
                .pow(2);
        }
    }
    error / profile.len() as u32
}

fn pixels(f: &Frame, [x, y, w, h]: [u32; 4], accept: impl Fn(u8, u8, u8) -> bool) -> u32 {
    let mut count = 0;
    for j in y..y + h {
        for i in x..x + w {
            let k = ((j * f.width + i) * 4) as usize;
            count += u32::from(accept(f.bgra[k + 2], f.bgra[k + 1], f.bgra[k]));
        }
    }
    count
}

// A story-only stage can put a receipt over the next NEW marker. Match both
// the shared reward title and the separate “点击空白处关闭” lettering. Never
// act on the item, amount, or the map visible through the dim overlay.
pub(super) fn reward_close(t: &Templates, original: &Frame) -> Option<Point> {
    if match_rms(original, &t.reward_title, [405, 610, 295, 80], CANVAS) > 68.0 {
        return None;
    }
    const CLOSE: &[u8] = &[
        4, 29, 46, 51, 33, 10, 12, 39, 25, 8, 26, 12, 4, 25, 25, 4, 22, 21, 7, 27, 40, 30, 23, 69,
        79, 43, 79, 55, 36, 57, 68, 38, 54, 53, 22, 81, 68, 12, 46, 72, 19, 50, 64, 46, 36, 70, 64,
        36, 55, 45, 20, 55, 51, 22, 59, 59, 29, 73, 42, 24, 53, 88, 27, 60, 66, 39, 53, 67, 48, 30,
        56, 58, 20, 56, 45, 25, 55, 55, 27, 48, 54, 28, 51, 26, 32, 37, 34, 41,
    ];
    let small = story_ocr::downscale_720(original);
    let (error, area) = (862..=870)
        .flat_map(|y| (291..=297).map(move |x| [x, y, 132, 20]))
        .map(|area| (patch_error(&small, area, CLOSE, 22), area))
        .min()?;
    let (x, y) = center(area);
    (error < 12 * 12).then(|| scaled(x, y))
}

// Inner glyphs on the 1080 reference canvas. The translucent corners show
// the battlefield and cannot distinguish an unlit button from an active one.
pub(super) const AUTO_ICON: [u32; 4] = [702, 112, 56, 56];
pub(super) const SPEED_ICON: [u32; 4] = [795, 112, 56, 56];

// Compare the distribution of dark strokes in 8×8 cells independently of
// the button fill. A missing or covered button is neither off nor on.
fn toggle(f: &Frame, [x, y, _, _]: [u32; 4], glyph: &[u8; 64], rotating: bool) -> Option<bool> {
    let (mut green, mut white, mut error) = (0u32, 0u32, 0u32);
    for (cell, &expected) in glyph.iter().enumerate() {
        let left = x + cell as u32 % 8 * 7;
        let top = y + cell as u32 / 8 * 7;
        let mut dark = 0u32;
        for j in top..top + 7 {
            for i in left..left + 7 {
                let sx = (2 * i + 1) * f.width / (2 * CANVAS.0);
                let sy = (2 * j + 1) * f.height / (2 * CANVAS.1);
                let k = ((sy * f.width + sx) * 4) as usize;
                let (b, g, r) = (f.bgra[k], f.bgra[k + 1], f.bgra[k + 2]);
                dark += u32::from(g < 110);
                green += u32::from(r < 45 && g > 185 && (100..175).contains(&b));
                white += u32::from(r > 210 && g > 205 && b > 190);
            }
        }
        error += ((dark * 100 + 24) / 49)
            .abs_diff(u32::from(expected))
            .pow(2);
    }
    let on = match (green, white) {
        (1300.., 0..=80) => true,
        (0..=80, 1300..) => false,
        _ => return None,
    };
    // Only the lit auto glyph animates its outer arrows.
    let limit: u32 = if rotating && on { 32 } else { 12 };
    (error < 64 * limit.pow(2)).then_some(on)
}

pub(super) fn battle_controls(f: &Frame) -> View {
    const AUTO: [u8; 64] = [
        0, 10, 59, 65, 65, 61, 16, 0, 10, 67, 10, 0, 0, 8, 63, 16, 57, 10, 0, 29, 27, 0, 6, 67, 12,
        0, 0, 63, 65, 0, 27, 98, 96, 41, 27, 80, 80, 24, 0, 22, 67, 14, 45, 4, 4, 45, 6, 65, 10,
        67, 8, 0, 0, 8, 63, 16, 0, 10, 59, 65, 65, 61, 16, 0,
    ];
    const FAST: [u8; 64] = [
        0, 0, 0, 0, 0, 0, 0, 0, 0, 29, 12, 14, 27, 0, 0, 0, 0, 57, 92, 55, 98, 49, 0, 0, 0, 57,
        100, 100, 100, 100, 67, 2, 0, 57, 100, 100, 100, 100, 63, 2, 0, 57, 90, 51, 98, 43, 0, 0,
        0, 24, 10, 12, 22, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ];
    match (
        toggle(f, AUTO_ICON, &AUTO, true),
        toggle(f, SPEED_ICON, &FAST, false),
    ) {
        (Some(auto), Some(fast)) => View::Controls { auto, fast },
        _ => View::Unknown,
    }
}

fn gold(r: u8, g: u8, b: u8) -> bool {
    r >= 235 && (203..=245).contains(&g) && (40..=102).contains(&b)
}

// Two independently measured preparation anchors, shared by the standard battle layouts.
// Require the uncompleted row transition too. An already-open team page never starts a run.
pub(super) fn preparation(t: &Templates, f: &Frame) -> View {
    const TEAM: &[u8] = &[
        39, 39, 45, 114, 116, 39, 54, 136, 200, 177, 132, 50, 58, 143, 200, 172, 133, 52, 39, 39,
        47, 121, 121, 39,
    ];
    const HEADER: &[u8] = &[
        88, 64, 69, 62, 65, 70, 84, 61, 56, 56, 52, 42, 84, 50, 65, 50, 58, 48, 36, 36, 41, 36, 36,
        40,
    ];
    if !(0..=20).any(|x| patch_error(f, [x, 1004, 43, 49], TEAM, 6) < 20 * 20)
        || !(164..=194).any(|y| patch_error(f, [566, y, 49, 36], HEADER, 6) < 13 * 13)
    {
        return View::Unknown;
    }
    let roi = [459, 1192, 87, 41];
    if story_ocr::ncc_matches(f, &t.event_ten_red, roi, NORMAL_FEE_MAX_NCC) {
        return View::Low;
    }
    if pixels(f, [376, 1185, 160, 52], gold) < 2400 {
        return View::Unknown;
    }
    if let Some((x, y)) = story_ocr::ncc_location(f, &t.event_ten, roi, NORMAL_FEE_MAX_NCC) {
        return View::Prepare(scaled(
            x + t.event_ten.width / 2,
            y + t.event_ten.height / 2,
        ));
    }
    View::Unknown
}

#[cfg(windows)]
fn skip_question(f: &Frame) -> Result<bool, String> {
    let reader = crate::user_info::vision::Reader::new()?;
    for zoom in [15, 10, 20] {
        let words = reader.labels(f, [150, 674, 930, 761], false, zoom)?;
        let text = words.iter().map(|w| w.text.as_str()).collect::<String>();
        if matches!(
            text.trim_end_matches(['?', '？']),
            "确定跳过事件吗" | "确定跳过剧情吗" | "確定跳過事件嗎"
        ) {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(not(windows))]
fn skip_question(_: &Frame) -> Result<bool, String> {
    Ok(false)
}

pub(super) fn story_prompt(original: &Frame, f: &Frame, waiting: bool) -> Result<View, String> {
    // Left SKIP and right menu on the same story screen. A dimmed SKIP behind a
    // prompt cannot authorize another tap. Never match a generic yellow OK.
    const MENU: &[u8] = &[
        192, 234, 240, 240, 240, 240, 240, 236, 240, 207, 157, 106, 105, 105, 202, 236, 240, 199,
        141, 88, 87, 87, 196, 236, 239, 237, 234, 229, 229, 229, 236, 235,
    ];
    const SKIP: &[u8] = &[
        1, 3, 4, 3, 3, 4, 4, 3, 5, 154, 90, 149, 93, 126, 152, 112, 5, 129, 144, 160, 113, 134,
        157, 59, 1, 4, 5, 5, 5, 5, 5, 4,
    ];
    let button = [383, 767, 154, 49];
    if pixels(f, button, gold) > 4900 {
        if waiting
            && pixels(f, [182, 767, 155, 49], |r, g, b| {
                r > 219 && g > 209 && b > 193
            }) > 5100
            && pixels(f, [168, 382, 384, 42], |r, g, b| {
                r >= 165 && g < 60 && b >= 174
            }) > 8500
            && pixels(f, [122, 508, 478, 154], |r, g, b| {
                r >= 177 && g >= 170 && b >= 145
            }) > 25500
            && skip_question(original)?
        {
            let (x, y) = center(button);
            return Ok(View::Confirm(scaled(x, y)));
        }
        return Ok(View::Unknown);
    }
    if patch_error(f, [648, 68, 49, 49], MENU, 8) < 21 * 21 {
        let hint = [24, 78, 58, 32];
        if patch_error(f, hint, SKIP, 8) < 21 * 21 {
            let (x, y) = center(hint);
            return Ok(View::Skip(scaled(x, y)));
        }
        #[cfg(windows)]
        if pixels(f, [20, 70, 85, 48], |r, g, b| r > 192 && g > 192 && b > 192) > 55 {
            let reader = crate::user_info::vision::Reader::new()?;
            for word in reader.labels(original, [20, 92, 190, 185], true, 16)? {
                if matches!(
                    word.text.to_ascii_uppercase().as_str(),
                    "跳过" | "跳過" | "SKIP" | "SKIP>I" | "SKIP>|"
                ) {
                    return Ok(View::Skip(word.center));
                }
            }
        }
    }
    Ok(View::Unknown)
}
