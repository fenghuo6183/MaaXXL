//! The settlement runner has no actions for rooms, cards, purchases or PLAY.
use super::vision::{color_count, Marker, SettlementButton, SettlementState};
use crate::{
    adb::{decode, Adb, Device, Frame, Transport, MIN_API},
    help, resources,
    story_ocr::downscale_720,
};
use std::time::{Duration, Instant};

type Point = (u32, u32);

#[derive(Debug, PartialEq, Eq)]
pub enum Settlement {
    Claimed,
    Empty,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Lobby(Point),
    List(SettlementState, Point, Point),
    Receipt(Point),
}

impl Page {
    fn stable(self, previous: Self) -> bool {
        let close = |a: Point, b: Point| a.0.abs_diff(b.0) <= 2 && a.1.abs_diff(b.1) <= 2;
        match (self, previous) {
            (Self::Lobby(a), Self::Lobby(b)) | (Self::Receipt(a), Self::Receipt(b)) => close(a, b),
            (Self::List(s, a, back), Self::List(t, b, old)) => {
                s == t && close(a, b) && back.1 == old.1 && back.0.abs_diff(old.0) <= 6
            }
            _ => false,
        }
    }
}

// Per-cell intensity averages (8 columns, 6 rows), measured on the 1.7.3
// Simplified Chinese UI. No external template directory or full screenshots.
// Anchors are search origins only. A miss never yields an input target.
struct Pattern {
    center: Point,
    cell: Point,
    values: [u8; 48],
}

impl Pattern {
    fn error(&self, f: &Frame, center: Point, gain: f32, offset: f32, limit: u32) -> Option<u32> {
        let (w, h) = self.cell;
        let left = center.0 - 4 * w;
        let top = center.1 - 3 * h;
        let mut error = 0;
        for (i, &value) in self.values.iter().enumerate() {
            let x = left + i as u32 % 8 * w;
            let y = top + i as u32 / 8 * h;
            let mut sum = 0u32;
            for yy in y..y + h {
                let a = ((yy * 720 + x) * 4) as usize;
                for px in f.bgra[a..a + 4 * w as usize].as_chunks::<4>().0 {
                    sum += u32::from(px[0]) + u32::from(px[1]) + u32::from(px[2]);
                }
            }
            let actual = sum as f32 / (3 * w * h) as f32;
            let expected = value as f32 * gain + offset;
            error += (actual - expected).powi(2) as u32;
            if error > limit {
                return None;
            }
        }
        Some(error)
    }

    fn find(&self, f: &Frame, radius: u32, rms: u32) -> Option<Point> {
        self.search(f, self.center, (radius, radius), rms, 1., 0.)
    }

    fn search(
        &self,
        f: &Frame,
        around: Point,
        radius: Point,
        rms: u32,
        gain: f32,
        offset: f32,
    ) -> Option<Point> {
        let mut best = None;
        let mut limit = rms * rms * 48;
        let (w, h) = self.cell;
        for y in
            around.1.saturating_sub(radius.1).max(3 * h)..=(around.1 + radius.1).min(1280 - 3 * h)
        {
            for x in around.0.saturating_sub(radius.0).max(4 * w)
                ..=(around.0 + radius.0).min(720 - 4 * w)
            {
                if let Some(e) = self.error(f, (x, y), gain, offset, limit) {
                    best = Some((x, y));
                    if e == 0 {
                        return best;
                    }
                    limit = e - 1;
                }
            }
        }
        best
    }
}

const ENTRY: Pattern = Pattern {
    center: (120, 1192),
    cell: (10, 10),
    values: [
        81, 82, 81, 130, 110, 82, 130, 107, 92, 86, 137, 119, 103, 152, 107, 145, 164, 125, 158,
        102, 151, 95, 140, 106, 169, 146, 136, 139, 95, 106, 106, 153, 146, 170, 141, 128, 152,
        125, 157, 102, 116, 131, 116, 120, 124, 153, 112, 127,
    ],
};
const ENTRY_LABEL: Pattern = Pattern {
    center: (206, 1183),
    cell: (10, 9),
    values: [
        97, 112, 116, 112, 113, 109, 116, 98, 99, 119, 109, 116, 120, 110, 115, 106, 139, 114, 162,
        111, 120, 134, 133, 122, 199, 165, 140, 151, 133, 161, 179, 190, 160, 175, 175, 163, 153,
        161, 170, 165, 204, 163, 159, 157, 151, 178, 136, 219,
    ],
};
const TITLE: Pattern = Pattern {
    center: (38, 80),
    cell: (8, 8),
    values: [
        38, 38, 76, 66, 42, 94, 45, 38, 38, 86, 155, 117, 152, 140, 146, 42, 38, 132, 105, 161,
        106, 121, 134, 57, 42, 115, 153, 65, 40, 122, 158, 71, 137, 105, 86, 159, 126, 138, 67,
        144, 45, 38, 38, 70, 110, 40, 38, 38,
    ],
};
const LOCK: Pattern = Pattern {
    center: (360, 990),
    cell: (6, 10),
    values: [
        39, 39, 80, 134, 137, 88, 37, 36, 39, 127, 193, 105, 105, 176, 153, 37, 70, 182, 162, 162,
        168, 155, 188, 63, 106, 238, 225, 144, 146, 215, 238, 95, 103, 238, 221, 166, 178, 207,
        238, 91, 43, 87, 94, 94, 94, 94, 84, 41,
    ],
};
const STRIP: Pattern = Pattern {
    center: (144, 207),
    cell: (12, 3),
    values: [
        38, 38, 38, 38, 38, 38, 38, 38, 65, 60, 43, 66, 60, 43, 66, 60, 74, 67, 45, 75, 67, 46, 76,
        66, 74, 67, 45, 75, 67, 46, 76, 66, 74, 67, 45, 75, 67, 46, 76, 66, 52, 49, 40, 52, 49, 40,
        52, 49,
    ],
};
const BOND: Pattern = Pattern {
    center: (452, 1211),
    cell: (14, 4),
    values: [
        171, 181, 181, 184, 179, 176, 180, 178, 120, 115, 130, 136, 112, 100, 107, 108, 113, 118,
        77, 109, 102, 87, 119, 111, 135, 132, 112, 139, 124, 96, 119, 111, 117, 112, 116, 125, 112,
        119, 100, 105, 138, 145, 99, 136, 121, 121, 131, 154,
    ],
};
const SKIP: Pattern = Pattern {
    center: (360, 913),
    cell: (20, 4),
    values: [
        45, 11, 19, 14, 60, 50, 45, 28, 46, 45, 64, 65, 80, 73, 68, 37, 52, 53, 62, 50, 77, 77, 69,
        39, 49, 48, 41, 54, 71, 76, 63, 36, 48, 54, 58, 62, 78, 65, 60, 39, 39, 14, 11, 11, 34, 26,
        28, 28,
    ],
};
const SORTIE: Pattern = Pattern {
    center: (360, 1155),
    cell: (9, 6),
    values: [
        96, 165, 141, 114, 114, 206, 225, 210, 164, 206, 195, 136, 100, 80, 172, 99, 135, 192, 129,
        103, 154, 193, 219, 199, 81, 165, 105, 161, 94, 109, 157, 72, 93, 171, 116, 162, 135, 147,
        169, 108, 223, 226, 226, 159, 130, 226, 228, 220,
    ],
};

struct Detector {
    work: Marker,
    back: Marker,
    button: SettlementButton,
}

impl Detector {
    fn load() -> Result<Self, String> {
        Ok(Self {
            work: Marker::new(decode(resources::template("work/lobby_work.png")?)?, 25),
            back: Marker::new(decode(resources::template("guild/nav_back.png")?)?, 17),
            button: SettlementButton::load()?,
        })
    }

    fn classify(&self, f: &Frame) -> Option<Page> {
        // Repeated perforations move horizontally. Match both rows at their
        // own height so a room or the picker cannot pass for the list.
        let strip = |y| STRIP.search(f, (80, y), (26, 2), 5, 1., 0.).is_some();
        if TITLE.find(f, 3, 10).is_some() {
            let (state, button) = self.button.locate(f)?;
            let back = self.back.locate(f, [0, 1174, 87, 76])?;
            if !strip(207)
                || !(strip(528) || LOCK.search(f, (360, 669), (3, 3), 12, 1., 0.).is_some())
                || !(strip(849) || LOCK.find(f, 3, 12).is_some())
            {
                return None;
            }
            // The gray button reverses the contrast of the same label.
            let (gain, offset) = match state {
                SettlementState::Available => (1., 0.),
                SettlementState::Unavailable => (-0.8, 275.),
                SettlementState::Unknown => return None,
            };
            BOND.search(f, button, (2, 2), 12, gain, offset)?;
            return Some(Page::List(state, button, (back.0 + 27, back.1 + 17)));
        }
        if let Some(entry) = ENTRY.find(f, 4, 12) {
            ENTRY_LABEL.find(f, 4, 14)?;
            if self.work.locate(f, [590, 420, 130, 150]).is_some()
                || SORTIE.find(f, 4, 23).is_some()
            {
                return Some(Page::Lobby(entry));
            }
            return None;
        }
        // A mini-game receipt has the same stripes and footer. Require
        // *both* dimmed list markers underneath, never just the common footer.
        TITLE.search(f, TITLE.center, (3, 3), 6, 0.37, -3.)?;
        for y in [435, 831] {
            if color_count(f, [13, y, 694, 17], [183, 0, 110], [255, 73, 255]) < 2400 {
                return None;
            }
        }
        // The receipt covers the second row. The exposed upper strip
        // and the bottom lock / far right strip must still identify the list.
        STRIP.search(f, (80, 207), (26, 2), 3, 0.36, -2.)?;
        if LOCK.search(f, LOCK.center, (3, 3), 7, 0.36, -2.).is_none() {
            STRIP.search(f, (644, 849), (24, 2), 3, 0.36, -2.)?;
        }
        SKIP.find(f, 4, 10).map(Page::Receipt)
    }
}

const WAIT: Duration = Duration::from_secs(12);

struct Session<'a, T> {
    adb: &'a Adb<T>,
    device: &'a Device,
    detector: Detector,
    width: Option<u32>,
}

impl<T: Transport> Session<'_, T> {
    fn wait(&mut self, accept: impl Fn(Page) -> bool) -> Result<Page, String> {
        let start = Instant::now();
        let mut previous = None;
        loop {
            self.adb.check(self.device)?;
            // No generic help/confirm clicks while checking for a receipt.
            let raw = self.adb.raw_screencap(self.device)?;
            self.adb.check(self.device)?;
            if !matches!((raw.width, raw.height), (720, 1280) | (1080, 1920))
                || self.width.is_some_and(|w| w != raw.width)
            {
                return Err("仅支持稳定的 720×1280 或 1080×1920 竖屏。".into());
            }
            self.width = Some(raw.width);
            if help::detect(&raw)? != help::HelpState::None {
                return Err("遇到培欲说明或教程，请手动完成后再运行。".into());
            }
            let frame = if raw.width == 720 {
                raw
            } else {
                downscale_720(&raw)
            };
            let current = self.detector.classify(&frame);
            if start.elapsed() >= WAIT {
                return Err("未能确认稳定画面，请检查弹窗、教程或当前页面。".into());
            }
            if let (Some(page), Some(last)) = (current, previous) {
                if page.stable(last) && accept(page) {
                    return Ok(page);
                }
            }
            previous = current;
            if !cfg!(test) {
                std::thread::sleep(Duration::from_millis(220));
            }
        }
    }
    fn tap(&self, p: Point) -> Result<(), String> {
        let width = self.width.ok_or("没有可靠画面")?;
        let scale = |c| (c * width + 360) / 720;
        self.adb.tap(self.device, scale(p.0), scale(p.1))
    }

    fn claim(&mut self, button: Point) -> Result<Point, String> {
        // No transition can return here: submit once, even after a timeout.
        self.tap(button)?;
        let mut receipt_closed = false;
        loop {
            match self.wait(|p| {
                matches!(
                    p,
                    Page::Receipt(_) | Page::List(SettlementState::Unavailable, ..)
                )
            })? {
                Page::List(SettlementState::Unavailable, _, back) => return Ok(back),
                Page::Receipt(close) if !receipt_closed => {
                    self.tap(close)?;
                    receipt_closed = true;
                }
                _ => return Err("结果弹窗仍在，未重复关闭。".into()),
            }
        }
    }
}

/// Settle all configured rooms together; a successful return guarantees a
/// newly observed stable lobby. No room-specific actions are part of this API.
pub fn run<T: Transport>(adb: &Adb<T>, device: &Device) -> Result<Settlement, String> {
    if adb.diagnose(device)?.api < MIN_API {
        return Err("培欲需要 Android 10 或更高版本。".into());
    }
    let mut session = Session {
        adb,
        device,
        detector: Detector::load()?,
        width: None,
    };
    let mut page = session
        .wait(|_| true)
        .map_err(|e| format!("无法确认大厅或培欲列表。{e}"))?;
    if let Page::Lobby(entry) = page {
        session.tap(entry)?;
        page = session
            .wait(|p| matches!(p, Page::List(..)))
            .map_err(|e| format!("未确认进入培欲列表，未重复点击。{e}"))?;
    }
    let (outcome, back) = match page {
        Page::List(SettlementState::Available, button, _) => {
            let back = session
                .claim(button)
                .map_err(|e| format!("契合度结算结果待核实，未补点。{e}"))?;
            (Settlement::Claimed, back)
        }
        Page::List(SettlementState::Unavailable, _, back) => (Settlement::Empty, back),
        _ => return Err("请从大厅或稳定的培欲列表开始，未执行结算。".into()),
    };
    let mut leave = || -> Result<(), String> {
        session.tap(back)?;
        session.wait(|p| matches!(p, Page::Lobby(_)))?;
        Ok(())
    };
    leave().map_err(|e| {
        format!(
            "{}，但未确认回到大厅，停止后续任务。{e}",
            if outcome == Settlement::Claimed {
                "契合度已结算"
            } else {
                "暂无可结算契合度"
            }
        )
    })?;
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn blank() -> Frame {
        Frame {
            width: 720,
            height: 1280,
            bgra: [0, 0, 0, 255].repeat(720 * 1280),
        }
    }
    fn paint(f: &mut Frame, x: u32, y: u32, bgr: [u8; 3]) {
        let off = ((y * 720 + x) * 4) as usize;
        f.bgra[off..off + 3].copy_from_slice(&bgr);
    }
    fn stamp(f: &mut Frame, pattern: &Pattern, cx: u32, cy: u32, gain: f32, offset: f32) {
        let (w, h) = pattern.cell;
        for (i, &v) in pattern.values.iter().enumerate() {
            let l = cx - 4 * w + i as u32 % 8 * w;
            let t = cy - 3 * h + i as u32 / 8 * h;
            for dy in 0..h {
                for dx in 0..w {
                    paint(f, l + dx, t + dy, [(v as f32 * gain + offset) as u8; 3]);
                }
            }
        }
    }
    #[test]
    fn common_reward_art_alone_does_not_authorize_a_receipt_tap() {
        let det = Detector::load().unwrap();
        let mut f = blank();
        stamp(&mut f, &TITLE, 38, 80, 0.37, -3.);
        stamp(&mut f, &SKIP, 360, 913, 1., 0.);
        for y in [435, 831] {
            for j in 0..8 {
                for x in 13..707 {
                    paint(&mut f, x, y + j, [220, 25, 215]);
                }
            }
        }
        assert_eq!(det.classify(&f), None);
        stamp(&mut f, &STRIP, 80, 207, 0.36, -2.);
        assert_eq!(det.classify(&f), None);
        stamp(&mut f, &LOCK, 360, 990, 0.36, -2.);
        assert_eq!(det.classify(&f), Some(Page::Receipt((360, 913))));
    }
    #[test]
    fn an_entry_requires_both_label_and_lobby_evidence() {
        let det = Detector::load().unwrap();
        let mut f = blank();
        stamp(&mut f, &ENTRY, 122, 1192, 1., 0.);
        stamp(&mut f, &ENTRY_LABEL, 206, 1183, 1., 0.);
        assert_eq!(det.classify(&f), None);
        stamp(&mut f, &SORTIE, 360, 1155, 1., 0.);
        assert_eq!(det.classify(&f), Some(Page::Lobby((122, 1192))));
        stamp(&mut f, &TITLE, 38, 80, 1., 0.);
        assert_eq!(det.classify(&f), None);
    }
    #[test]
    fn a_change_in_button_state_or_location_breaks_the_pair() {
        let list = |state, x, y| Page::List(state, (x, 1211), (y, 1212));
        let gold = list(SettlementState::Available, 452, 30);
        assert!(gold.stable(list(SettlementState::Available, 452, 35)));
        assert!(!gold.stable(list(SettlementState::Unavailable, 452, 30)));
        assert!(!gold.stable(list(SettlementState::Available, 460, 30)));
        assert!(!gold.stable(Page::Lobby((120, 1192))));
    }
}
