//! 培欲列表的只读检测。每次离线回放使用一个独立实例。
use crate::{
    adb::{decode, Frame},
    help,
    inspect::open_png,
    story_ocr::downscale_720,
};
use std::path::Path;

type Region = [u32; 4];
type Point = (u32, u32);

/// All regions use the portrait 720 × 1280 reference canvas. No device coordinates
/// or action targets leave this module.
struct Marker {
    image: Frame,
    // Sparse prefilter only. Every surviving candidate is checked on all pixels.
    probes: Vec<(usize, [u8; 3])>,
    limit: u64,
}

impl Marker {
    fn new(image: Frame, rms: u32) -> Self {
        let mut probes = Vec::new();
        for y in (1..image.height).step_by(6) {
            for x in (1..image.width).step_by(6) {
                let pos = ((y * image.width + x) * 4) as usize;
                probes.push((
                    ((y * 720 + x) * 4) as usize,
                    image.bgra[pos..pos + 3].try_into().unwrap(),
                ));
            }
        }
        Self {
            image,
            probes,
            limit: u64::from(rms * rms * 3),
        }
    }

    fn load(dir: &Path, name: &str, dimensions: (u32, u32), rms: u32) -> Result<Self, String> {
        let image = Self::read(dir, name)?;
        if (image.width, image.height) != dimensions {
            return Err(format!(
                "培欲模板 {name} 尺寸应为 {}×{}。",
                dimensions.0, dimensions.1
            ));
        }
        Ok(Self::new(image, rms))
    }

    fn read(dir: &Path, name: &str) -> Result<Frame, String> {
        let image =
            open_png(&dir.join(name)).map_err(|e| format!("培欲模板 {name} 无法加载：{e}"))?;
        if !crate::inspect::has_detail(&image) {
            return Err(format!("培欲模板 {name} 缺少有效图案。"));
        }
        Ok(image)
    }

    fn label(dir: &Path, name: &str, max_width: u32) -> Result<Option<Self>, String> {
        if !dir
            .join(name)
            .try_exists()
            .map_err(|_| format!("无法检查培欲模板 {name}。"))?
        {
            return Ok(None);
        }
        let image = Self::read(dir, name)?;
        if !(32..=max_width).contains(&image.width) || !(12..=29).contains(&image.height) {
            return Err(format!("培欲状态标签 {name} 尺寸不符。"));
        }
        Ok(Some(Self::new(image, 14)))
    }

    /// RGB RMS retains brightness. Normalized correlation alone accepts the same
    /// icon behind a modal. Search every offset, including both ROI edges.
    fn locate(&self, frame: &Frame, [x, y, w, h]: Region) -> Option<Point> {
        let tpl = &self.image;
        let mut best = self.limit * u64::from(tpl.width * tpl.height) + 1;
        let mut point = None;
        for top in y..=y + h.checked_sub(tpl.height)? {
            'candidate: for left in x..=x + w.checked_sub(tpl.width)? {
                let base = ((top * 720 + left) * 4) as usize;
                let mut score = 0;
                for (offset, pixel) in &self.probes {
                    score += distance(&frame.bgra[base + offset..], pixel);
                    if score > self.limit * 4 * self.probes.len() as u64 {
                        continue 'candidate;
                    }
                }
                score = 0;
                for (dy, row) in tpl.bgra.chunks_exact(tpl.width as usize * 4).enumerate() {
                    let pos = base + dy * 720 * 4;
                    for (a, b) in frame.bgra[pos..pos + row.len()]
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .zip(row.as_chunks::<4>().0)
                    {
                        score += distance(a, b);
                    }
                    if score >= best {
                        continue 'candidate;
                    }
                }
                best = score;
                point = Some((left, top));
                if score == 0 {
                    return point;
                }
            }
        }
        point
    }
}

fn distance(a: &[u8], b: &[u8]) -> u64 {
    let d = |i: usize| (i32::from(a[i]) - i32::from(b[i])).pow(2) as u64;
    d(0) + d(1) + d(2)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PetPage {
    #[default]
    Unknown,
    Lobby,
    List,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PetObservation {
    pub page: PetPage,
    pub settlement: SettlementState,
    pub rooms: [RoomState; 3],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RoomState {
    #[default]
    Unknown,
    Cultivating,
    Idle,
    NotOpen,
    Cleaning,
    Maxed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettlementState {
    #[default]
    Unknown,
    Available,
    Unavailable,
}

fn color_count(frame: &Frame, [x, y, w, h]: Region, low: [u8; 3], high: [u8; 3]) -> usize {
    let mut count = 0;
    for row in y..y + h {
        let start = ((row * 720 + x) * 4) as usize;
        for px in frame.bgra[start..start + w as usize * 4].as_chunks::<4>().0 {
            if (0..3).all(|i| (low[i]..=high[i]).contains(&px[2 - i])) {
                count += 1;
            }
        }
    }
    count
}

struct Ends {
    left: Marker,
    right: Marker,
}

impl Ends {
    fn aligned(&self, f: &Frame) -> bool {
        let Some((x1, y1)) = self.left.locate(f, [363, 1178, 50, 67]) else {
            return false;
        };
        let Some((x2, y2)) = self.right.locate(f, [493, 1178, 50, 67]) else {
            return false;
        };
        (x1 + 130).abs_diff(x2) <= 2 && y1.abs_diff(y2) <= 2
    }
}

#[derive(PartialEq, Eq)]
struct ListEvidence {
    width: u32,
    title: Point,
    back: Point,
    films: [Option<Point>; 3],
    locks: [Option<Point>; 3],
    observation: PetObservation,
}

/// Reuse one instance for consecutive captures from the same screen source.
pub struct PetVision {
    home: Marker,
    work: Marker,
    title: Marker,
    film: Marker,
    back: Marker,
    picker: Marker,
    locked: Marker,
    enter: Marker,
    empty: Marker,
    empty_dark: Marker,
    cleaning: Option<Marker>,
    maxed: Option<Marker>,
    gold: Ends,
    gray: Ends,
    previous: Option<ListEvidence>,
}

impl PetVision {
    /// Load only the local session marker directory. Do not depend on a build path.
    pub fn load(dir: &Path) -> Result<Self, String> {
        Ok(Self {
            home: Marker::load(dir, "home.png", (84, 61), 24)?,
            work: Marker::new(
                decode(include_bytes!("../../assets/work/lobby_work.png"))?,
                25,
            ),
            title: Marker::load(dir, "link.png", (65, 48), 18)?,
            film: Marker::load(dir, "film.png", (112, 20), 10)?,
            picker: Marker::load(dir, "picker.png", (71, 22), 18)?,
            locked: Marker::load(dir, "locked.png", (49, 59), 20)?,
            enter: Marker::load(dir, "enter.png", (28, 47), 14)?,
            empty: Marker::load(dir, "empty.png", (31, 32), 16)?,
            empty_dark: Marker::load(dir, "empty_dark.png", (31, 32), 18)?,
            cleaning: Marker::label(dir, "cleaning.png", 96)?,
            maxed: Marker::label(dir, "bond_max.png", 210)?,
            back: Marker::new(
                decode(include_bytes!("../../assets/guild/nav_back.png"))?,
                17,
            ),
            gold: Ends {
                left: Marker::new(
                    decode(include_bytes!("../../assets/guild/claim_gold_left.png"))?,
                    14,
                ),
                right: Marker::new(
                    decode(include_bytes!("../../assets/guild/claim_gold_right.png"))?,
                    14,
                ),
            },
            gray: Ends {
                left: Marker::new(
                    decode(include_bytes!("../../assets/guild/claim_gray_left.png"))?,
                    12,
                ),
                right: Marker::new(
                    decode(include_bytes!("../../assets/guild/claim_gray_right.png"))?,
                    12,
                ),
            },
            previous: None,
        })
    }

    /// Only the second consistent list frame yields a reading. Invalid frames,
    /// overlays, other pages and gaps must break the sequence.
    pub fn inspect_frame(&mut self, raw: &Frame) -> Result<PetObservation, String> {
        let previous = self.previous.take();
        if !matches!((raw.width, raw.height), (720, 1280) | (1080, 1920))
            || raw.bgra.len() != (raw.width * raw.height * 4) as usize
        {
            return Err("培欲识别需要完整的 720×1280 或 1080×1920 竖屏帧。".into());
        }
        if help::detect(raw)? != help::HelpState::None {
            return Ok(PetObservation::default());
        }
        let scaled;
        let frame = if raw.width == 720 {
            raw
        } else {
            scaled = downscale_720(raw);
            &scaled
        };
        let entry = self.home.locate(frame, [57, 1134, 132, 111]).is_some();
        let title = self.title.locate(frame, [0, 37, 85, 90]);
        if entry {
            return Ok(
                if title.is_none() && self.work.locate(frame, [590, 420, 130, 150]).is_some() {
                    PetObservation {
                        page: PetPage::Lobby,
                        ..PetObservation::default()
                    }
                } else {
                    PetObservation::default()
                },
            );
        }
        let Some(current) = title.and_then(|p| self.list(frame, raw.width, p)) else {
            return Ok(PetObservation::default());
        };
        let stable = previous.as_ref() == Some(&current);
        let result = current.observation;
        self.previous = Some(current);
        Ok(if stable {
            result
        } else {
            PetObservation::default()
        })
    }

    fn list(&self, frame: &Frame, width: u32, title: Point) -> Option<ListEvidence> {
        let back = self.back.locate(frame, [0, 1174, 87, 76])?;
        // The room picker shares the title, first film strip and back button.
        if self.picker.locate(frame, [302, 460, 116, 47]).is_some() {
            return None;
        }
        let films = [[0, 187, 218, 42], [0, 511, 150, 35], [590, 833, 130, 43]]
            .map(|r| self.film.locate(frame, r));
        let locks = [
            None,
            self.locked.locate(frame, [320, 625, 80, 85]),
            self.locked.locate(frame, [320, 946, 80, 85]),
        ];
        // The last strip is checked at the far edge so a sliding room cannot
        // stand in for a settled one. Locked rooms have their own icon.
        films[0]?;
        for i in 1..3 {
            films[i].or(locks[i])?;
        }
        let rooms = std::array::from_fn(|i| self.room(frame, i, locks[i].is_some()));
        let observation = PetObservation {
            page: PetPage::List,
            settlement: self.settlement(frame),
            rooms,
        };
        Some(ListEvidence {
            width,
            title,
            back,
            films,
            locks,
            observation,
        })
    }

    fn room(&self, f: &Frame, i: usize, locked: bool) -> RoomState {
        // SessionPlan uses different vertical rounding for the right-hand
        // play button and the center of the room.
        let top = [381, 701, 1022][i];
        let edge = self.enter.locate(f, [542, top - 8, 50, 64]).is_some();
        let fill = color_count(f, [550, top, 156, 48], [169, 0, 176], [223, 55, 247]) >= 4600;
        let dy = i as u32 * 321;
        let center = [327, 315 + dy, 68, 66];
        let plus = self.empty.locate(f, center).is_some()
            || (i == 0 && self.empty_dark.locate(f, center).is_some());
        let corners = [297, 401]
            .into_iter()
            .all(|x| color_count(f, [x, 298 + dy, 22, 22], [226, 219, 208], [255; 3]) >= 30);

        // Only calibrated, fixed text may identify these states. The prefab
        // aligns CoolingText with Bar/Level. Stars and exchange icons belong
        // to other pages and are deliberately not used.
        let cleaning = self
            .cleaning
            .as_ref()
            .is_some_and(|m| m.locate(f, [204, 435 + dy, 96, 29]).is_some());
        let maxed = self
            .maxed
            .as_ref()
            .is_some_and(|m| m.locate(f, [307, 435 + dy, 210, 29]).is_some());
        match (locked, plus, edge || fill, cleaning, maxed) {
            (true, false, false, false, false) => RoomState::NotOpen,
            (false, true, false, false, false) if corners => RoomState::Idle,
            (false, false, true, false, false) if edge && fill => RoomState::Cultivating,
            (false, false, false, true, false) => RoomState::Cleaning,
            (false, false, false, false, true) => RoomState::Maxed,
            _ => RoomState::Unknown,
        }
    }

    fn settlement(&self, f: &Frame) -> SettlementState {
        // UI_Yiff/AutoButton is the right-hand control. ImproveButton on the
        // left can have the same artwork, so never broaden this search.
        const FILL: Region = [376, 1188, 153, 46];
        let gold = color_count(f, FILL, [233, 205, 50], [255, 239, 85]) >= 4600;
        let gray = color_count(f, FILL, [116, 112, 109], [143, 138, 139]) >= 4600;
        match (gold, gray) {
            (true, false) if self.gold.aligned(f) => SettlementState::Available,
            (false, true) if self.gray.aligned(f) => SettlementState::Unavailable,
            _ => SettlementState::Unknown,
        }
    }
}
