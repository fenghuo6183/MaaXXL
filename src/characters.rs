//! Match the visible **owned** buddies against the offline library.
//! Library entries alone say nothing about acquisition or costume unlocks.
use crate::adb::{Adb, Device, Frame, Transport};
use serde::Deserialize;
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

#[derive(Debug, Deserialize)]
pub struct Card {
    pub id: u32,
    pub name: String,
    pub slot: u8,
    pub kind: String,
    pub label: String,
    pub path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Buddy {
    pub id: u32,
    pub name: String,
    pub state: &'static str,
}

pub struct Library {
    pub cards: Vec<Card>,
    samples: Vec<u8>,
}

// Sampling coordinates share the 1080 × 1920 reference canvas with build_cards.py.
// When matching badges, the original templates have a 720 × 1280 canvas.
const CARD_BYTES: usize = 29 * 26 * 3;
const TITLE: usize = 22 * 21 * 3;
const SORT: usize = 18 * 18 * 3;
const HEADER: usize = TITLE + SORT + 23 * 21 * 3;

fn validate(frame: &Frame) -> Result<(), String> {
    if frame.width != 1080 || frame.height != 1920 || frame.bgra.len() != 1080 * 1920 * 4 {
        return Err("伙伴识别需要 1080 × 1920 的竖屏原始截图。".into());
    }
    Ok(())
}

fn error(a: &[u8], b: &[u8]) -> u32 {
    a.iter()
        .zip(b)
        .map(|(a, b)| a.abs_diff(*b) as u32)
        .sum::<u32>()
        / a.len() as u32
}

fn badge_error(frame: &Frame, source: &[u8], width: usize, x: usize, y: usize) -> u32 {
    let mut total = 0;
    for (n, p) in source.as_chunks::<3>().0.iter().enumerate() {
        let col = ((x + 3 * (n % width)) * 3).div_ceil(2);
        let row = ((y + 3 * (n / width)) * 3).div_ceil(2);
        let k = (row * 1080 + col) * 4;
        total += error(&frame.bgra[k..k + 3], p);
    }
    total * 3 / source.len() as u32
}

fn extract(frame: &Frame, x: usize, y: usize) -> Vec<u8> {
    let mut result = Vec::with_capacity(CARD_BYTES);
    for row in (44..241).step_by(7) {
        for col in (13..143).step_by(5) {
            let k = ((row + y) * 1080 + x + col) * 4;
            result.extend_from_slice(&frame.bgra[k..k + 3]);
        }
    }
    result
}

impl Library {
    pub fn open(root: &Path) -> Result<Self, String> {
        let missing = "未找到完整的本机角色库，请重新生成 characters 索引。";
        let index = fs::read(root.join("cards.json")).map_err(|_| missing)?;
        let cards: Vec<Card> = serde_json::from_slice(&index).map_err(|_| missing)?;
        let samples = fs::read(root.join("reference.bin")).map_err(|_| missing)?;
        let mut keys = BTreeSet::new();
        if cards.is_empty()
            || cards.len() > 4096
            || samples.len() != HEADER + cards.len() * CARD_BYTES
            || cards
                .iter()
                .any(|c| c.name.is_empty() || !keys.insert((c.id, c.slot)) || !c.path.is_file())
        {
            return Err(missing.into());
        }
        Ok(Self { cards, samples })
    }

    fn is_roster(&self, f: &Frame) -> bool {
        badge_error(f, &self.samples[..TITLE], 21, 9, 48) < 12
            && badge_error(f, &self.samples[TITLE..TITLE + SORT], 18, 653, 135) < 12
    }

    /// The moving lobby backdrop changes the brightness of the translucent
    /// shop panel. Compare its centered colors while also bounding the mean shift.
    fn shop_visible(f: &Frame) -> bool {
        let Ok(t) = crate::adb::decode(include_bytes!("../assets/login/lobby_market.png")) else {
            return false;
        };
        let mut a = 0.;
        let mut b = 0.;
        let mut ab = 0.;
        let mut aa = 0.;
        let mut bb = 0.;
        let mut n = 0.;
        for y in (0..t.height as usize).step_by(3) {
            for x in (0..t.width as usize).step_by(3) {
                let i = ((1458 + y) * 1080 + 118 + x) * 4;
                let j = (y * 220 + x) * 4;
                for channel in 0..3 {
                    let u = f64::from(f.bgra[i + channel]);
                    let v = f64::from(t.bgra[j + channel]);
                    a += u;
                    b += v;
                    aa += u * u;
                    bb += v * v;
                    ab += u * v;
                    n += 1.;
                }
            }
        }
        let denom = ((n * aa - a * a) * (n * bb - b * b)).sqrt();
        denom > 0. && (a - b).abs() < n * 32. && (n * ab - a * b) / denom > 0.90
    }

    fn entrance(&self, f: &Frame) -> Option<(u32, u32)> {
        if !Self::shop_visible(f) {
            return None;
        }
        let t = &self.samples[TITLE + SORT..HEADER];
        // Take the minimum over the entire search area, not the first acceptable
        // pixel. The animated background can shift a threshold crossing by 1px.
        let (loss, x, y) = (571..=583)
            .flat_map(|x| (1038..=1046).map(move |y| (badge_error(f, t, 21, x, y), x, y)))
            .min()?;
        (loss < 8).then_some((((x + 31) * 3 / 2) as u32, ((y + 34) * 3 / 2) as u32))
    }

    fn classify(&self, query: &[u8]) -> Option<(Buddy, u32)> {
        let scores = self
            .cards
            .iter()
            .zip(self.samples[HEADER..].as_chunks::<CARD_BYTES>().0.iter())
            .map(|(card, t)| (card, error(query, t)))
            .collect::<Vec<_>>();
        let &(best, score) = scores.iter().min_by_key(|(_, score)| *score)?;
        // Real captures: 13..17 for the matching identity, >=47 for a different
        // identity. Compare clothes separately: initial and five-star may tie.
        if score > 26
            || scores
                .iter()
                .any(|(c, v)| c.id != best.id && *v < score + 9)
        {
            return None;
        }
        let state = if scores.iter().any(|(c, v)| {
            c.id == best.id && *v < score + 6 && (c.kind == "脱衣") != (best.kind == "脱衣")
        }) || !self
            .cards
            .iter()
            .any(|c| c.id == best.id && c.kind == "脱衣")
        {
            "着装待核对"
        } else if best.kind == "脱衣" {
            "已脱衣"
        } else {
            "未脱衣"
        };
        Some((
            Buddy {
                id: best.id,
                name: best.name.clone(),
                state,
            },
            score,
        ))
    }

    /// Search for the start of a card row, including lists left midway through a scroll.
    /// A match on the first complete card supplies the vertical alignment for its peers.
    fn rows(&self, f: &Frame) -> Result<Vec<(Buddy, usize, usize)>, String> {
        validate(f)?;
        if !self.is_roster(f) {
            return Err("未确认伙伴列表和排序图标，请打开游戏的伙伴页。".into());
        }
        let mut found = Vec::new();
        let mut y = 300;
        while y <= 1425 {
            let q = extract(f, 38, y);
            // Skip flat gaps before doing a full-library comparison.
            let contrast = q
                .as_chunks::<3>()
                .0
                .iter()
                .step_by(13)
                .filter(|p| p[0].abs_diff(p[2]) > 24)
                .count();
            if contrast < 3 {
                y += 4;
                continue;
            }
            let probe = &q[78 * 3..78 * 14];
            let promising = self.samples[HEADER..]
                .as_chunks::<CARD_BYTES>()
                .0
                .iter()
                .any(|t| error(probe, &t[78 * 3..78 * 14]) < 30);
            if !promising {
                y += 4;
                continue;
            }
            let candidate = (y.saturating_sub(4)..=y + 6)
                .filter_map(|top| {
                    self.classify(&extract(f, 38, top))
                        .map(|(c, e)| (top, c, e))
                })
                .min_by_key(|a| a.2);
            let Some((top, first, _)) = candidate else {
                y += 4;
                continue;
            };
            found.push((first, 38, top));
            for column in 1..6 {
                let x = 38 + 170 * column;
                if let Some((c, _)) = self.classify(&extract(f, x, top)) {
                    found.push((c, x, top));
                }
            }
            y = top + 330;
        }
        if found.is_empty() {
            return Err("没有可确认的完整卡面，请检查遮挡和素材版本。".into());
        }
        Ok(found)
    }

    pub fn identify(&self, f: &Frame) -> Result<Vec<Buddy>, String> {
        self.rows(f)
            .map(|rows| rows.into_iter().map(|(c, _, _)| c).collect())
    }

    /// One optional navigation tap, no inventory or costume actions.
    /// Use the raw capture path to avoid automatically dismissing any overlays.
    pub fn scan<T: Transport>(&self, adb: &Adb<T>, device: &Device) -> Result<Vec<Buddy>, String> {
        let capture = || {
            adb.check(device)?;
            let f = adb.raw_screencap(device)?;
            validate(&f)?;
            Ok::<_, String>(f)
        };
        let mut f = capture()?;
        if !self.is_roster(&f) {
            let pos = self
                .entrance(&f)
                .ok_or("请先进入大厅或伙伴列表，未执行操作。")?;
            if self.entrance(&capture()?) != Some(pos) {
                return Err("伙伴入口未稳定，未点击。".into());
            }
            adb.tap(device, pos.0, pos.1)?;
            thread::sleep(Duration::from_millis(1400));
            f = capture()?;
        }
        let mut result: Vec<Buddy> = Vec::new();
        let mut previous = Vec::new();
        for _ in 0..40 {
            let page = self.rows(&f)?;
            let check = self.rows(&capture()?)?;
            if check != page {
                return Err("列表仍在变化，已停止识别。".into());
            }
            if page == previous {
                return Ok(result);
            }
            for (c, _, _) in &page {
                if let Some(old) = result.iter().find(|v| v.id == c.id) {
                    if c != old {
                        return Err("同一伙伴的卡面状态发生变化，请重新识别。".into());
                    }
                } else {
                    result.push(c.clone())
                }
            }
            // Only swipe between confirmed cards. A short first page needs no gesture.
            let (_, x, y) = page.last().unwrap();
            let start = *y + 120;
            if *y < 1080 {
                return Ok(result);
            }
            let end = page[0].2 + 120;
            if start <= end + 200 {
                return Err("未找到可靠的滑动范围。".into());
            }
            adb.swipe(
                device,
                (*x + 75) as u32,
                start as u32,
                (*x + 75) as u32,
                end as u32,
                770,
            )?;
            thread::sleep(Duration::from_millis(1000));
            previous = page;
            f = capture()?;
        }
        Err("超过 40 屏，未能确认列表末尾。".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library() -> Library {
        let cards = [(1, 0, "初始"), (1, 1, "脱衣"), (2, 0, "初始")]
            .map(|(id, slot, kind)| Card {
                id,
                slot,
                kind: kind.into(),
                label: kind.into(),
                path: PathBuf::new(),
                name: format!("伙伴{id}"),
            })
            .into();
        let mut samples = vec![0; HEADER];
        for n in [10, 40, 90] {
            samples.extend(vec![n; CARD_BYTES]);
        }
        Library { cards, samples }
    }
    #[test]
    fn ownership_and_attire_have_separate_evidence() {
        let lib = library();
        assert_eq!(lib.classify(&[11; CARD_BYTES]).unwrap().0.state, "未脱衣");
        assert_eq!(lib.classify(&[39; CARD_BYTES]).unwrap().0.state, "已脱衣");
        assert_eq!(
            lib.classify(&[25; CARD_BYTES]).unwrap().0.state,
            "着装待核对"
        );
        assert_eq!(
            lib.classify(&[90; CARD_BYTES]).unwrap().0.state,
            "着装待核对"
        );
        assert!(lib.classify(&[66; CARD_BYTES]).is_none());
        assert!(lib.classify(&[255; CARD_BYTES]).is_none());
    }
    #[test]
    #[ignore = "requires private real lobby frames and a local library"]
    fn stable_entrance_despite_lobby_background() {
        let lib = Library::open(Path::new("dist/characters")).unwrap();
        let entry = |name: &str| {
            let f =
                crate::inspect::open_png(&Path::new("work/character").join(format!("{name}.png")))
                    .unwrap();
            lib.entrance(&f)
        };
        let pos = entry("plus").expect("initial lobby");
        for name in ["home3", "liveA", "liveB", "liveC"] {
            assert_eq!(entry(name), Some(pos), "{name}");
        }
        for name in ["roster", "detail", "evolve", "bond", "looks2"] {
            assert_eq!(entry(name), None, "{name}");
        }
    }
    #[test]
    fn reject_short_frame_before_reading_pixels() {
        assert!(library()
            .identify(&Frame {
                bgra: vec![],
                width: 1080,
                height: 1920
            })
            .is_err());
    }
}
