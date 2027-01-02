//! Matching works exclusively in the pixel space of the current PNG.
//! Reference offsets narrow a search. No offset is ever returned as an action.
use crate::adb::Frame;
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(transparent)]
pub(super) struct Stamp(pub Vec<u8>);

const W: usize = 24;
const H: usize = 16;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Ink {
    Gold,
    Light,
    Aqua,
    Violet,
    Selected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn center(self) -> [i32; 2] {
        [self.x + self.w / 2, self.y + self.h / 2]
    }

    fn fits(self, f: &Frame) -> bool {
        self.x >= 0
            && self.y >= 0
            && self.w >= 10
            && self.h >= 8
            && self.x + self.w <= f.width as i32
            && self.y + self.h <= f.height as i32
    }

    pub fn scale(self, [width, height]: [i32; 2]) -> Option<f32> {
        let scale = self.w as f32 / width as f32;
        ((0.4..=3.0).contains(&scale)
            && (self.h as f32 - scale * height as f32).abs() <= 2.5 + scale * height as f32 * 0.035)
            .then_some(scale)
    }

    pub fn relative(self, scale: f32, [dx, dy]: [i32; 2], [w, h]: [i32; 2]) -> Self {
        let px = |v: i32| (scale * v as f32).round() as i32;
        Self {
            x: self.x + px(dx),
            y: self.y + px(dy),
            w: px(w),
            h: px(h),
        }
    }
}

#[derive(Debug)]
pub(super) struct Blob {
    pub ink: Ink,
    pub rect: Rect,
    pub fill: f32,
}

// Connected components give the position and scale of the UI, including the
// actual card borders and buttons, even with desktop chrome and side bars.
pub(super) fn components(frame: &Frame) -> Result<Vec<Blob>, String> {
    let width = frame.width as usize;
    let n = width * frame.height as usize;
    let mut mask = Vec::with_capacity(n);
    for p in frame.bgra.as_chunks::<4>().0 {
        let (b, g, r) = (p[0], p[1], p[2]);
        let mut marks = 0u8;
        if r > 205 && g > 168 && b < 110 {
            marks |= 1 << Ink::Gold as u8
        }
        if r.min(g).min(b) > 182 {
            marks |= 1 << Ink::Light as u8
        }
        if b > 177 && r < 168 && g > 174 {
            marks |= 1 << Ink::Aqua as u8
        }
        if r > 160 && b > 105 && g < 95 {
            marks |= 1 << Ink::Violet as u8
        }
        if b > 120 && g > 90 && r < 90 {
            marks |= 1 << Ink::Selected as u8
        }
        mask.push(marks);
    }
    let mut blobs = Vec::new();
    let mut queue = Vec::new();
    for start in 0..n {
        if mask[start] == 0 {
            continue;
        }
        for ink in [Ink::Gold, Ink::Light, Ink::Aqua, Ink::Violet, Ink::Selected] {
            let flag = 1 << ink as u8;
            if mask[start] & flag == 0 {
                continue;
            }
            let (mut l, mut t) = (start % width, start / width);
            let (mut r, mut b) = (l, t);
            let mut count = 0;
            mask[start] &= !flag;
            queue.push(start);
            while let Some(pos) = queue.pop() {
                count += 1;
                let (x, y) = (pos % width, pos / width);
                l = l.min(x);
                r = r.max(x);
                t = t.min(y);
                b = b.max(y);
                for row in y.saturating_sub(1)..=(y + 1).min(frame.height as usize - 1) {
                    for col in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                        let next = row * width + col;
                        if mask[next] & flag != 0 {
                            mask[next] &= !flag;
                            queue.push(next);
                        }
                    }
                }
            }
            if count < 64 || r - l < 15 || b - t < 10 {
                continue;
            }
            let rect = Rect {
                x: l as i32,
                y: t as i32,
                w: (r - l + 1) as i32,
                h: (b - t + 1) as i32,
            };
            blobs.push(Blob {
                ink,
                rect,
                fill: count as f32 / (rect.w * rect.h) as f32,
            });
            if blobs.len() > 4096 {
                return Err("画面过于复杂，无法唯一定位".into());
            }
        }
    }
    Ok(blobs)
}

impl Stamp {
    pub fn valid(&self) -> bool {
        self.0.len() == W * H * 3 && self.0.iter().min() != self.0.iter().max()
    }

    // Average over each cell, rather than point-sampling the edge of a glyph.
    fn read(f: &Frame, rect: Rect) -> Self {
        let mut rgb = Vec::with_capacity(W * H * 3);
        for j in 0..H {
            for i in 0..W {
                let mut sum = [0u32; 3];
                let mut count = 0;
                let bounds = |p: usize, size: i32, div: usize| (p * size as usize + div / 2) / div;
                let y0 = bounds(j, rect.h, H);
                let x0 = bounds(i, rect.w, W);
                for y in y0..bounds(j + 1, rect.h, H).max(y0 + 1) {
                    for x in x0..bounds(i + 1, rect.w, W).max(x0 + 1) {
                        let col = (x as i32).min(rect.w - 1) + rect.x;
                        let row = (y as i32).min(rect.h - 1) + rect.y;
                        let k = (row as usize * f.width as usize + col as usize) * 4;
                        for c in 0..3 {
                            sum[c] += f.bgra[k + 2 - c] as u32
                        }
                        count += 1;
                    }
                }
                rgb.extend(sum.map(|n| (n / count) as u8));
            }
        }
        Self(rgb)
    }

    // At small scales a single raster pixel straddles adjacent cells.
    // Pool both sides identically before comparing fine lettering and arrows.
    fn pooled(&self) -> Self {
        let mut pixels = self.0.clone();
        for y in (0..H).step_by(2) {
            for x in (0..W).step_by(2) {
                for c in 0..3 {
                    let k = (y * W + x) * 3 + c;
                    let group = [k, k + 3, k + 3 * W, k + 3 * W + 3];
                    let mean = group.iter().map(|&i| self.0[i] as u16).sum::<u16>() / 4;
                    for i in group {
                        pixels[i] = mean as u8;
                    }
                }
            }
        }
        Self(pixels)
    }

    fn distance(&self, other: &Stamp) -> u32 {
        self.0
            .iter()
            .zip(&other.0)
            .map(|(a, b)| a.abs_diff(*b) as u32)
            .sum::<u32>()
            / (W * H * 3) as u32
    }

    // A good global mean must not hide a solid patch covering a button label.
    fn worst(&self, other: &Stamp) -> u32 {
        let mut blocks = [0; 24];
        for (i, (a, b)) in self.0.iter().zip(&other.0).enumerate() {
            blocks[i / (W * 3 * 4) * 6 + i / 12 % 6] += a.abs_diff(*b) as u32;
        }
        blocks.into_iter().max().unwrap() / 48
    }
}

#[derive(Deserialize)]
pub(super) struct Check {
    pub offset: [i32; 2],
    pub size: [i32; 2],
    pub pixels: Stamp,
}

impl Check {
    pub fn matches(&self, frame: &Frame, anchor: Rect, scale: f32) -> bool {
        let target = anchor.relative(scale, self.offset, self.size);
        let range = |d: i32| 2 + (d.abs() as f32 * 0.007 * scale).ceil() as i32;
        let small = target.w < 36 || target.h < 25;
        let pooled = small.then(|| self.pixels.pooled());
        let reference = pooled.as_ref().unwrap_or(&self.pixels);
        let mut best = (u32::MAX, u32::MAX);
        for dy in -range(self.offset[1])..=range(self.offset[1]) {
            for dx in -range(self.offset[0])..=range(self.offset[0]) {
                let rect = Rect {
                    x: target.x + dx,
                    y: target.y + dy,
                    ..target
                };
                if !rect.fits(frame) {
                    continue;
                }
                let sample = Stamp::read(frame, rect);
                let sample = if small { sample.pooled() } else { sample };
                let loss = reference.distance(&sample);
                if loss <= best.0 {
                    best = best.min((loss, reference.worst(&sample)));
                    if best.0 <= 5 && best.1 < 24 {
                        return true;
                    }
                }
            }
        }
        best.0 <= 13 && best.1 <= 40
    }
}

pub(super) fn identify_card(
    f: &Frame,
    rect: Rect,
    refs: &BTreeMap<u32, Stamp>,
) -> Result<u32, String> {
    let scale = rect.scale([172, 229]).ok_or("牌框比例异常")?;
    let inner = rect.relative(scale, [18, 20], [136, 189]);
    if !inner.fits(f) {
        return Err("卡面不全".into());
    }
    let art = Stamp::read(f, inner);
    let mut ranks: Vec<_> = refs.iter().map(|(&id, t)| (art.distance(t), id)).collect();
    ranks.sort_unstable();
    let (loss, id) = ranks[0];
    if loss > 14 || ranks[1].0 < loss + 5 || art.worst(&refs[&id]) > 41 {
        return Err("卡面不清、遮挡或存在多解".into());
    }
    Ok(id)
}

#[derive(Deserialize)]
pub(super) struct Look {
    pub stripped: bool,
    pub pixels: Stamp,
}

#[derive(Deserialize)]
pub(super) struct Role {
    pub name: String,
    pub likes: Option<[u32; 3]>,
    pub looks: Vec<Look>,
}

// Search for the chosen portrait at any position below the roster controls.
// Sparse rejection is followed by a full comparison against *all* identities.
pub(super) fn portrait(
    f: &Frame,
    anchor: Rect,
    scale: f32,
    roles: &BTreeMap<u32, Role>,
    id: u32,
) -> Result<(Rect, Option<bool>), String> {
    let template = anchor.relative(scale, [0, 0], [130, 197]);
    let step = (5.0 * scale).round().max(2.) as usize;
    let mut matches = Vec::new();
    let mut probes = 0;
    let left = (anchor.x - (40. * scale) as i32).max(0);
    let right = (anchor.x + (1050. * scale) as i32).min(f.width as i32) - template.w;
    let bottom = (anchor.y + (1510. * scale) as i32).min(f.height as i32) - template.h;
    for y in (anchor.y + anchor.h..=bottom).step_by(step) {
        for x in (left..=right).step_by(step) {
            let rect = Rect { x, y, ..template };
            let possible = roles[&id].looks.iter().any(|look| {
                let mut loss = 0;
                for i in 0..24 {
                    let (u, v) = ((i * 7) % W, (i * 5) % H);
                    let col = x + ((2 * u + 1) as i32 * rect.w) / (2 * W as i32);
                    let row = y + ((2 * v + 1) as i32 * rect.h) / (2 * H as i32);
                    let k = (row as usize * f.width as usize + col as usize) * 4;
                    for c in 0..3 {
                        loss +=
                            look.pixels.0[(v * W + u) * 3 + c].abs_diff(f.bgra[k + 2 - c]) as u32;
                    }
                    if loss > 24 * 3 * 36 {
                        return false;
                    }
                }
                true
            });
            if !possible {
                continue;
            }
            probes += 1;
            if probes > 600 {
                return Err("相似角色区域过多".into());
            }
            let art = Stamp::read(f, rect);
            let score = roles[&id]
                .looks
                .iter()
                .map(|v| v.pixels.distance(&art))
                .min()
                .unwrap();
            if score < 24 {
                matches.push((score, rect))
            }
        }
    }
    let &(_, candidate) = matches
        .iter()
        .min_by_key(|m| m.0)
        .ok_or("未唯一识别所选角色")?;
    if matches.iter().any(|(_, r)| {
        (r.x - candidate.x).abs() > template.w / 2 || (r.y - candidate.y).abs() > template.h / 2
    }) {
        return Err("检测到多个相同角色".into());
    }
    let mut best = None;
    for dy in -(step as i32)..=step as i32 {
        for dx in -(step as i32)..=step as i32 {
            let rect = Rect {
                x: candidate.x + dx,
                y: candidate.y + dy,
                ..candidate
            };
            if !rect.fits(f) {
                continue;
            }
            let art = Stamp::read(f, rect);
            let loss = roles[&id]
                .looks
                .iter()
                .map(|v| v.pixels.distance(&art))
                .min()
                .unwrap();
            if best.as_ref().is_none_or(|(d, _, _)| loss < *d) {
                best = Some((loss, rect, art))
            }
        }
    }
    let (score, rect, art) = best.ok_or("角色卡不完整")?;
    if score > 21
        || roles.iter().any(|(&key, r)| {
            key != id && r.looks.iter().any(|v| v.pixels.distance(&art) < score + 9)
        })
    {
        return Err("角色相似或不符".into());
    }
    let looks = &roles[&id].looks;
    let first = looks
        .iter()
        .min_by_key(|v| v.pixels.distance(&art))
        .unwrap();
    if art.worst(&first.pixels) > 67 {
        return Err("角色卡面局部被遮挡".into());
    }
    let state = looks
        .iter()
        .filter(|v| v.stripped != first.stripped)
        .map(|v| v.pixels.distance(&art))
        .min()
        .filter(|d| *d >= score + 6)
        .map(|_| first.stripped);
    Ok((rect, state))
}
