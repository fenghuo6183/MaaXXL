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
