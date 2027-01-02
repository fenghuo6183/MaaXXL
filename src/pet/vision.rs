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
pub(super) struct Marker {
    image: Frame,
    // Sparse prefilter only. Every surviving candidate is checked on all pixels.
    probes: Vec<(usize, [u8; 3])>,
    rms: u32,
}

impl Marker {
    pub(super) fn new(image: Frame, rms: u32) -> Self {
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
        Self { image, probes, rms }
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
    pub(super) fn locate(&self, frame: &Frame, region: Region) -> Option<Point> {
        self.locate_with_rms(frame, region, self.rms)
    }

    fn locate_with_rms(&self, frame: &Frame, [x, y, w, h]: Region, rms: u32) -> Option<Point> {
        let limit = u64::from(rms * rms * 3);
        let tpl = &self.image;
        let mut best = limit * u64::from(tpl.width * tpl.height) + 1;
        let mut point = None;
        for top in y..=y + h.checked_sub(tpl.height)? {
            'candidate: for left in x..=x + w.checked_sub(tpl.width)? {
                let base = ((top * 720 + left) * 4) as usize;
                let mut score = 0;
                for (offset, pixel) in &self.probes {
                    score += distance(&frame.bgra[base + offset..], pixel);
                    if score > limit * 4 * self.probes.len() as u64 {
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

// The cream plus stays the same over different room art. Compare both ink
// and gaps so a solid highlight or a dimmed plus cannot stand in for it.
fn plus_on_background(template: &Frame, frame: &Frame, region: Region) -> bool {
    fn rows(f: &Frame, [x, y, w, h]: Region) -> Vec<u128> {
        (y..y + h)
            .map(|row| {
                let start = ((row * f.width + x) * 4) as usize;
                f.bgra[start..start + w as usize * 4]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .fold(0, |bits, p| {
                        let cream = p[2] >= 209 && p[1] >= 199 && p[0] >= 185;
                        (bits << 1) | u128::from(cream)
                    })
            })
            .collect()
    }

    let mask = rows(template, [0, 0, template.width, template.height]);
    let ink: u32 = mask.iter().map(|row| row.count_ones()).sum();
    if !(250..=400).contains(&ink) {
        return false;
    }
    let window = rows(frame, region);
    let span = (1u128 << template.width) - 1;
    window.windows(mask.len()).any(|band| {
        (0..=region[2] - template.width).any(|shift| {
            let mut errors = 0;
            band.iter().zip(&mask).all(|(row, expected)| {
                errors += (((row >> shift) & span) ^ expected).count_ones();
                errors * 10 <= ink
            })
        })
    })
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

/// Access observed on the list, independent of account type and PLAY balance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoomAccess {
    Unknown,
    Locked,
    Open,
}

impl RoomState {
    /// An open room may still be idle or unavailable for a daily round.
    /// A film strip without a positive room marker is inconclusive.
    pub const fn access(self) -> RoomAccess {
        match self {
            Self::Unknown => RoomAccess::Unknown,
            Self::NotOpen => RoomAccess::Locked,
            Self::Idle | Self::Cultivating | Self::Cleaning | Self::Maxed => RoomAccess::Open,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettlementState {
    #[default]
    Unknown,
    Available,
    Unavailable,
}

pub(super) fn color_count(
    frame: &Frame,
    [x, y, w, h]: Region,
    low: [u8; 3],
    high: [u8; 3],
) -> usize {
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
    fn center(&self, f: &Frame) -> Option<Point> {
        let (x1, y1) = self.left.locate(f, [363, 1178, 50, 67])?;
        let (x2, y2) = self.right.locate(f, [493, 1178, 50, 67])?;
        // The native cultivation control spans 127 px between corners.
        ((127..=132).contains(&(x2 - x1)) && y1.abs_diff(y2) <= 2).then_some((
            (x1 + x2 + self.right.image.width) / 2,
            (y1 + y2 + self.left.image.height) / 2,
        ))
    }
}

struct ListEvidence {
    width: u32,
    title: Point,
    back: Point,
    films: [Option<Point>; 3],
    locks: [Option<Point>; 3],
    observation: PetObservation,
}

impl ListEvidence {
    fn stable_with(&self, other: &Self) -> bool {
        // On native captures the arrow cycles from x=2 to x=8 at y=1195
        // while the room strips and locks stay put. Keep the old bound elsewhere.
        let in_cycle = |point: Point| matches!(point, (2..=8, 1195));
        self.back.1 == other.back.1
            && (self.back.0.abs_diff(other.back.0) <= 4
                || (in_cycle(self.back) && in_cycle(other.back)))
            && self.title == other.title
            && self.width == other.width
            && self.films == other.films
            && self.locks == other.locks
            && self.observation == other.observation
    }
}

/// Reuse one instance for consecutive captures from the same screen source.
pub struct PetVision {
    home: Marker,
    work: Marker,
    title: Marker,
    film: Marker,
    locked_film: Marker,
    back: Marker,
    picker: Marker,
    locked: Marker,
    enter: Marker,
    empty: Marker,
    empty_dark: Marker,
    cleaning: Option<Marker>,
    maxed: Option<Marker>,
    button: SettlementButton,
    previous: Option<ListEvidence>,
}

impl PetVision {
    /// Load only the local session marker directory. Do not depend on a build path.
    pub fn load(dir: &Path) -> Result<Self, String> {
        let film = Marker::load(dir, "film.png", (112, 20), 10)?;
        // On the captured locked row the strip averages RGB (20,20,20)
        // instead of (54,55,51). Keep the normal strip's strict limit.
        let mut dim = film.image.clone();
        for pixel in dim.bgra.as_chunks_mut::<4>().0 {
            for channel in &mut pixel[..3] {
                *channel = (u16::from(*channel) * 3 / 8) as u8;
            }
        }
        Ok(Self {
            home: Marker::load(dir, "home.png", (84, 61), 24)?,
            work: Marker::new(
                decode(crate::resources::template("work/lobby_work.png")?)?,
                25,
            ),
            title: Marker::load(dir, "link.png", (65, 48), 21)?,
            film,
            locked_film: Marker::new(dim, 5),
            picker: Marker::load(dir, "picker.png", (71, 22), 18)?,
            locked: Marker::load(dir, "locked.png", (49, 59), 20)?,
            enter: Marker::load(dir, "enter.png", (28, 47), 14)?,
            empty: Marker::load(dir, "empty.png", (31, 32), 16)?,
            empty_dark: Marker::load(dir, "empty_dark.png", (31, 32), 18)?,
            cleaning: Marker::label(dir, "cleaning.png", 96)?,
            maxed: Marker::label(dir, "bond_max.png", 210)?,
            back: Marker::new(
                decode(crate::resources::template("guild/nav_back.png")?)?,
                17,
            ),
            button: SettlementButton::load()?,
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
        let stable = previous.is_some_and(|last| last.stable_with(&current));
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
        const LAST_STRIP: Region = [590, 833, 130, 43];
        const LAST_LOCK: Region = [320, 946, 80, 85];
        let mut films =
            [[0, 187, 218, 42], [0, 511, 150, 35], LAST_STRIP].map(|r| self.film.locate(frame, r));
        let mut locks = [
            None,
            self.locked.locate(frame, [320, 625, 80, 85]),
            self.locked.locate(frame, LAST_LOCK),
        ];
        // The last strip is checked at the far edge so a sliding room cannot
        // stand in for a settled one. Locked rooms have their own icon.
        films[0]?;
        films[1].or(locks[1])?;
        if films[2].is_none() && locks[2].is_none() {
            // Compressed captures can blur the lock. Require the exposed
            // dark strip as well; the tutorial covers this edge.
            films[2] = Some(self.locked_film.locate(frame, LAST_STRIP)?);
            locks[2] = Some(self.locked.locate_with_rms(frame, LAST_LOCK, 23)?);
        }
        let rooms = std::array::from_fn(|i| self.room(frame, i, locks[i].is_some()));
        let observation = PetObservation {
            page: PetPage::List,
            settlement: self
                .button
                .locate(frame)
                .map_or(SettlementState::Unknown, |(state, _)| state),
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
            || (i == 0 && self.empty_dark.locate(f, center).is_some())
            || plus_on_background(&self.empty.image, f, center);
        let corners = [297, 401]
            .into_iter()
            .all(|x| color_count(f, [x, 298 + dy, 22, 22], [226, 219, 208], [255; 3]) >= 20);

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
}

pub(super) struct SettlementButton {
    gold: Ends,
    gray: Ends,
}

impl SettlementButton {
    pub(super) fn load() -> Result<Self, String> {
        Ok(Self {
            gold: Ends {
                left: Marker::new(
                    decode(crate::resources::template("guild/claim_gold_left.png")?)?,
                    21,
                ),
                right: Marker::new(
                    decode(crate::resources::template("guild/claim_gold_right.png")?)?,
                    23,
                ),
            },
            gray: Ends {
                left: Marker::new(
                    decode(crate::resources::template("guild/claim_gray_left.png")?)?,
                    18,
                ),
                right: Marker::new(
                    decode(crate::resources::template("guild/claim_gray_right.png")?)?,
                    19,
                ),
            },
        })
    }

    pub(super) fn locate(&self, f: &Frame) -> Option<(SettlementState, Point)> {
        // UI_Yiff/AutoButton is the right-hand control. ImproveButton on the
        // left can have the same artwork, so never broaden this search.
        const FILL: Region = [376, 1188, 153, 46];
        let gold = color_count(f, FILL, [233, 205, 50], [255, 239, 85]) >= 4600;
        let gray = color_count(f, FILL, [116, 112, 109], [143, 138, 139]) >= 4600;
        match (gold, gray) {
            (true, false) => Some((SettlementState::Available, self.gold.center(f)?)),
            (false, true) => Some((SettlementState::Unavailable, self.gray.center(f)?)),
            _ => None,
        }
    }
}
