//! All coordinates are search regions on the measured portrait reference canvas.
//! No image files, screenshots, account identifiers or OCR text are persisted.
use super::{classify_outfit, Entry};
use crate::adb::Frame;
use windows::{
    core::h,
    Globalization::Language,
    Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Security::Cryptography::CryptographicBuffer,
};

pub(crate) type Area = [u32; 4]; // left, top, right, bottom (exclusive)
pub(super) const HEADER: Area = [0, 0, 530, 330];
pub(super) const ACTION: Area = [418, 1777, 662, 1862];
pub(super) const SELECTED: Area = [456, 1600, 624, 1690];
pub(super) const NEXT: Area = [638, 1572, 797, 1669];
pub(super) const PREV: Area = [285, 1630, 445, 1734];
pub(super) const HELD: Area = [150, 1000, 380, 1100];
pub(super) const ITEM_NAME: Area = [225, 657, 855, 771];
pub(super) const PARTNER: Area = [120, 178, 665, 288];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Page {
    Bag,
    Item,
    Roster,
    Wardrobe,
    Character,
    Lobby,
    Unknown,
}

pub(crate) struct Reader(OcrEngine);

pub(super) fn validate(f: &Frame) -> Result<(), String> {
    if !(720..=2160).contains(&f.width)
        || f.width * 16 != f.height * 9
        || f.bgra.len() != f.width as usize * f.height as usize * 4
    {
        return Err("请使用 9∶16 竖屏，宽度 720 至 2160 像素。".into());
    }
    Ok(())
}

fn pixel(f: &Frame, x: u32, y: u32) -> &[u8] {
    let ix = (x * f.width / 1080).min(f.width - 1);
    let iy = (y * f.height / 1920).min(f.height - 1);
    let i = ((iy * f.width + ix) * 4) as usize;
    &f.bgra[i..i + 3]
}

fn gray(f: &Frame, x: u32, y: u32) -> u8 {
    let p = pixel(f, x, y);
    ((29 * p[0] as u32 + 150 * p[1] as u32 + 77 * p[2] as u32) >> 8) as u8
}

pub(super) fn similar(a: &Frame, b: &Frame, [l, t, r, d]: Area) -> bool {
    if (a.width, a.height) != (b.width, b.height) {
        return false;
    }
    let (mut sum, mut n) = (0u64, 0u64);
    for y in (t..d).step_by(3) {
        for x in (l..r).step_by(3) {
            sum += gray(a, x, y).abs_diff(gray(b, x, y)) as u64;
            n += 1;
        }
    }
    sum <= n * 4
}

fn lit(f: &Frame) -> bool {
    let mut n = 0;
    for y in (1785..1850).step_by(3) {
        for x in (430..650).step_by(3) {
            let c = pixel(f, x, y);
            if c[2] > 205 && c[1] > 90 && c[1] < 225 && c[0] < 100 {
                n += 1;
            }
        }
    }
    n > 350
}

fn bright_header(f: &Frame) -> bool {
    (50..185)
        .step_by(4)
        .flat_map(|y| (97..388).step_by(4).map(move |x| gray(f, x, y)))
        .filter(|x| *x > 205)
        .take(65)
        .count()
        == 65
}

#[derive(Debug)]
pub(crate) struct Label {
    pub text: String,
    pub center: (u32, u32),
}

impl Reader {
    pub fn new() -> Result<Self, String> {
        Language::CreateLanguage(h!("zh-Hans-CN"))
            .and_then(|l| OcrEngine::TryCreateFromLanguage(&l))
            .map(Self)
            .map_err(|_| {
                "Windows 简体中文文字识别不可用，请在语言选项中安装中文 OCR 后重试。".into()
            })
    }

    pub fn labels(
        &self,
        f: &Frame,
        [l, t, r, b]: Area,
        invert: bool,
        zoom: u32,
    ) -> Result<Vec<Label>, String> {
        let (w, h) = ((r - l) * zoom / 10 + 40, (b - t) * zoom / 10 + 30);
        let mut data = vec![255u8; (w * h * 4) as usize];
        for y in 15..h - 15 {
            for x in 20..w - 20 {
                let g = gray(f, l + (x - 20) * 10 / zoom, t + (y - 15) * 10 / zoom);
                let i = ((y * w + x) * 4) as usize;
                data[i..i + 3].fill(if invert { 255 - g } else { g });
            }
        }
        let recognize = || -> windows::core::Result<Vec<Label>> {
            let bytes = CryptographicBuffer::CreateFromByteArray(&data)?;
            let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
                &bytes,
                BitmapPixelFormat::Bgra8,
                w as i32,
                h as i32,
                BitmapAlphaMode::Ignore,
            )?;
            let result = self.0.RecognizeAsync(&bitmap)?.get()?;
            let mut out = Vec::new();
            for line in result.Lines()? {
                let words = line.Words()?;
                if words.Size()? == 0 {
                    continue;
                }
                let a = words.GetAt(0)?.BoundingRect()?;
                let z = words.GetAt(words.Size()? - 1)?.BoundingRect()?;
                let text = line
                    .Text()?
                    .to_string()
                    .split_whitespace()
                    .collect::<String>()
                    .replace(['‧', '．', '•', '・'], "·");
                let x = ((a.X + z.X + z.Width) / 2. - 20.).max(0.) as u32;
                let y = ((a.Y + z.Y + z.Height) / 2. - 15.).max(0.) as u32;
                out.push(Label {
                    text,
                    center: (l + x * 10 / zoom, t + y * 10 / zoom),
                });
            }
            Ok(out)
        };
        recognize().map_err(|_| "系统文字识别失败，已停止。".to_string())
    }

    pub fn single(
        &self,
        f: &Frame,
        area: Area,
        invert: bool,
        zoom: u32,
    ) -> Result<Option<Label>, String> {
        let mut labels = self.labels(f, area, invert, zoom)?;
        if labels.len() != 1 {
            return Ok(None);
        }
        Ok(labels.pop().filter(|label| {
            let s = &label.text;
            (2..=32).contains(&s.chars().count())
                && s.chars().any(|c| ('一'..='鿿').contains(&c))
                && !s.contains(['@', '/', '\\', '\n', '\r'])
        }))
    }

    pub(super) fn page(&self, f: &Frame) -> Result<Page, String> {
        validate(f)?;
        let labels = self.labels(f, HEADER, false, 10)?;
        let has = |s: &str| labels.iter().any(|l| l.text == s);
        if has("背包")
            && labels
                .iter()
                .any(|l| l.text.trim_start_matches('，') == "BAG")
        {
            return Ok(if bright_header(f) {
                Page::Bag
            } else {
                Page::Item
            });
        }
        if has("伙伴") && has("BUDDIES") && has("编辑队伍") && bright_header(f) {
            return Ok(Page::Roster);
        }
        if has("时装") && (has("WARDROBE") || has("WARDROB")) && bright_header(f) {
            return Ok(Page::Wardrobe);
        }
        if hanger(f).is_some() {
            let controls = self.labels(f, [130, 1630, 960, 1740], false, 15)?;
            if ["进化", "升级", "符纹"]
                .iter()
                .all(|s| controls.iter().any(|v| v.text == *s))
            {
                return Ok(Page::Character);
            }
        }
        let lobby = self.labels(f, [175, 1410, 954, 1850], false, 10)?;
        if ["市集", "MATES", "召唤"]
            .iter()
            .all(|s| lobby.iter().any(|v| v.text == *s))
        {
            return Ok(Page::Lobby);
        }
        Ok(Page::Unknown)
    }

    pub(super) fn entry(&self, f: &Frame, page: Page, partner: &str) -> Result<Entry, String> {
        let get = |area, inv, z| {
            self.single(f, area, inv, z)?
                .map(|l| l.text)
                .ok_or_else(|| "文字未能可靠识别，请检查遮挡后重试。".to_string())
        };
        match page {
            Page::Item => {
                let name = get(ITEM_NAME, false, 15)?;
                let line = get(HELD, false, 15)?;
                let count = line
                    .strip_prefix("持有")
                    .and_then(parse_count)
                    .ok_or("未能确认道具持有数量。")?;
                Ok(Entry::Item { name, count })
            }
            Page::Wardrobe => {
                let name = get(SELECTED, true, 10)?;
                let action = [
                    (false, 15),
                    (true, 10),
                    (false, 10),
                    (true, 15),
                    (false, 20),
                    (true, 20),
                ]
                .into_iter()
                .find_map(|(inv, z)| get(ACTION, inv, z).ok())
                .or_else(|| {
                    self.labels(f, [365, 1750, 715, 1890], false, 16)
                        .ok()?
                        .into_iter()
                        .map(|l| l.text.trim_matches(['《', '／', '/']).to_owned())
                        .find(|s| s == "着装中")
                })
                .ok_or("未读到造型操作，请保持衣柜静止。")?;
                let state = classify_outfit(&action, lit(f));
                let partner = if partner.is_empty() {
                    name.split_once('·')
                        .map(|(s, _)| s)
                        .ok_or("此造型未显示伙伴名，请从角色卡进入识别。")?
                } else {
                    partner
                };
                if name.ends_with("·脱衣") && name.strip_suffix("·脱衣") != Some(partner) {
                    return Err("伙伴名与造型名不一致，请复核。".into());
                }
                Ok(Entry::Outfit {
                    partner: partner.into(),
                    name,
                    state,
                    action,
                })
            }
            _ => Err("请打开背包的道具详情，或从伙伴角色卡右上角衣架进入时装并选中造型。".into()),
        }
    }
}

pub(super) fn parse_count(text: &str) -> Option<u64> {
    if text.is_empty() || text.len() > 12 || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

// Luminance masks of the navigation glyphs, reduced to 16 × 16 cells.
// The hit point is the centre of the best match, never a fallback coordinate.
fn glyph(f: &Frame, center: (u32, u32), mask: [u16; 16], max: u32) -> Option<(u32, u32)> {
    let mut best = (u32::MAX, None);
    for y in (center.1 - 10..=center.1 + 10).step_by(2) {
        for x in (center.0 - 12..=center.0 + 12).step_by(2) {
            let mut score = 0;
            for (j, row) in mask.iter().enumerate() {
                let mut v = 0u16;
                for i in 0..16 {
                    let (a, b) = (x - 32 + i * 4, y - 32 + j as u32 * 4);
                    let mut sum = 0;
                    for dy in 0..4 {
                        for dx in 0..4 {
                            sum += gray(f, a + dx, b + dy) as u32;
                        }
                    }
                    v = v << 1 | u16::from(sum > 215 * 16);
                }
                score += (row ^ v).count_ones();
                if score > best.0 {
                    break;
                }
            }
            if score < best.0 {
                best = (score, Some((x, y)));
            }
        }
    }
    best.1.filter(|_| best.0 <= max)
}

pub(super) fn hanger(f: &Frame) -> Option<(u32, u32)> {
    glyph(
        f,
        (1008, 274),
        [
            0x7ffc, 0xfffe, 0xfe3f, 0xfc3f, 0xfe3f, 0xfc3f, 0xf00f, 0xc003, 0x8001, 0, 0x8000,
            0xe007, 0xe007, 0xe007, 0xffff, 0xffff,
        ],
        18,
    )
}
pub(super) fn back(f: &Frame) -> Option<(u32, u32)> {
    glyph(
        f,
        (49, 1819),
        [
            0, 0, 0, 0, 0x300, 0x700, 0xf00, 0x1fe6, 0x3fe6, 0x7fe6, 0xffe6, 0xffe6, 0, 0, 0, 0,
        ],
        18,
    )
}

/// Offline verification uses exactly the same page and detail readers as the device path.
pub fn read_selection(f: &Frame) -> Result<Entry, String> {
    let reader = Reader::new()?;
    reader.entry(f, reader.page(f)?, "")
}

// Match the level badge on complete roster cards. The artwork itself has
// no bearing on whether a costume is earned.
pub(super) fn cards(f: &Frame) -> Vec<(u32, u32)> {
    const BADGE: [u8; 15] = [
        0, 0, 8, 0xa0, 0x5f, 0xc0, 0x1d, 0xa0, 0x33, 0x80, 0xdf, 0xc0, 0, 0, 0,
    ];
    let matches = |x: u32, y: u32| {
        let mut m = [0u8; 15];
        for j in 0..8 {
            for i in 0..15 {
                let k = (j * 15 + i) as usize;
                let mut sum = 0;
                for dy in 0..4 {
                    for dx in 0..4 {
                        sum += gray(f, x - 30 + 4 * i + dx, y - 16 + 4 * j + dy) as u32;
                    }
                }
                if sum > 150 * 16 {
                    m[k / 8] |= 1 << (7 - k % 8);
                }
            }
        }
        m.iter()
            .zip(BADGE)
            .map(|(a, b)| (a ^ b).count_ones())
            .sum::<u32>()
            <= 13
    };
    let mut out = Vec::new();
    let mut y = 585;
    while y < 1770 {
        let start = out.len();
        for col in 0..6 {
            let x = 73 + col * 170;
            if matches(x, y) {
                out.push((x + 41, y - 111));
            }
        }
        if out.len() - start >= 2 {
            y += 330;
        } else {
            out.truncate(start);
            y += 2;
        }
    }
    out
}
