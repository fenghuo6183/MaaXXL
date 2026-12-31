//! 主线章节/关卡编号的离线 OCR 与普通关卡费用 NCC 核验。
//!
//! 算法移植自公开素材库 Higanoneko-MAAXXL（MIT）的 `agent/battle/story.py`：
//! 720x1280 基准帧上提取亮色连通域，按形状筛出数字与连字符，与 30x36 归一化
//! 数字组件掩码做平均绝对误差匹配。原始数字掩码与 `event_ten` 模板来自同一公开仓库。
use crate::adb::{decode, Frame};
use std::sync::OnceLock;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OcrLabel {
    pub chapter: u32,
    pub stage: u32,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

struct Component {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

/// 目标像素覆盖源像素区间的重叠面积权重（OpenCV INTER_AREA 的一维形式）。
fn area_weights(src_len: usize, dst_len: usize) -> Vec<Vec<(usize, f64)>> {
    let ratio = src_len as f64 / dst_len as f64;
    (0..dst_len)
        .map(|d| {
            let lo = d as f64 * ratio;
            let hi = (d + 1) as f64 * ratio;
            let mut row = Vec::new();
            let mut i = lo.floor() as i64;
            while (i as f64) < hi && (i as usize) < src_len {
                if i >= 0 {
                    let a = lo.max(i as f64);
                    let b = hi.min(i as f64 + 1.0);
                    if b > a {
                        row.push((i as usize, b - a));
                    }
                }
                i += 1;
            }
            row
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn resize_channel(
    src: &[u8],
    src_w: usize,
    src_h: usize,
    x0: usize,
    y0: usize,
    bw: usize,
    bh: usize,
    dst_w: usize,
    dst_h: usize,
) -> Vec<f32> {
    let xw = area_weights(bw, dst_w);
    let yw = area_weights(bh, dst_h);
    let mut out = vec![0.0_f32; dst_w * dst_h];
    for dy in 0..dst_h {
        for dx in 0..dst_w {
            let mut acc = 0.0_f64;
            let mut total = 0.0_f64;
            for (sy, wy) in &yw[dy] {
                let sy = (y0 + *sy).min(src_h - 1);
                for (sx, wx) in &xw[dx] {
                    let sx = (x0 + *sx).min(src_w - 1);
                    let w = wy * wx;
                    acc += src[sy * src_w + sx] as f64 * w;
                    total += w;
                }
            }
            out[dy * dst_w + dx] = if total > 0.0 {
                (acc / total / 255.0) as f32
            } else {
                0.0
            };
        }
    }
    out
}

/// 将 1080x1920 截图按面积平均缩到 720x1280（与参考实现的缩放口径一致）。
pub(crate) fn downscale_720(src: &Frame) -> Frame {
    if src.width == 720 && src.height == 1280 {
        return src.clone();
    }
    let (sw, sh) = (src.width as usize, src.height as usize);
    let xw = area_weights(sw, 720);
    let yw = area_weights(sh, 1280);
    let mut out = Frame {
        width: 720,
        height: 1280,
        bgra: vec![0; 720 * 1280 * 4],
    };
    for (dy, y_weights) in yw.iter().enumerate() {
        for (dx, x_weights) in xw.iter().enumerate() {
            let mut acc = [0.0_f64; 4];
            let mut total = 0.0_f64;
            for (sy, wy) in y_weights {
                for (sx, wx) in x_weights {
                    let w = wy * wx;
                    let si = (*sy * sw + *sx) * 4;
                    for k in 0..4 {
                        acc[k] += src.bgra[si + k] as f64 * w;
                    }
                    total += w;
                }
            }
            let di = (dy * 720 + dx) * 4;
            for k in 0..3 {
                out.bgra[di + k] = (acc[k] / total).round().clamp(0.0, 255.0) as u8;
            }
            out.bgra[di + 3] = 255;
        }
    }
    out
}

fn ink_mask(frame: &Frame) -> Vec<u8> {
    let mut mask = vec![0_u8; (frame.width * frame.height) as usize];
    for (i, px) in frame.bgra.as_chunks::<4>().0.iter().enumerate() {
        if px[0] >= 203 && px[1] >= 218 && px[2] >= 230 {
            mask[i] = 255;
        }
    }
    mask
}

fn components(mask: &[u8], w: u32, h: u32, rx: i32, ry: i32, rw: i32, rh: i32) -> Vec<Component> {
    let x0 = rx.max(0);
    let y0 = ry.max(0);
    let x1 = (rx + rw).min(w as i32);
    let y1 = (ry + rh).min(h as i32);
    if x0 >= x1 || y0 >= y1 {
        return Vec::new();
    }
    let (rw, rh) = (x1 - x0, y1 - y0);
    let mut seen = vec![false; (rw * rh) as usize];
    let mut out = Vec::new();
    let mut stack: Vec<(i32, i32)> = Vec::new();
    for sy in 0..rh {
        for sx in 0..rw {
            let start = (sy * rw + sx) as usize;
            if seen[start] {
                continue;
            }
            let gx = x0 + sx;
            let gy = y0 + sy;
            if mask[(gy * w as i32 + gx) as usize] == 0 {
                continue;
            }
            seen[start] = true;
            stack.push((sx, sy));
            let (mut minx, mut miny, mut maxx, mut maxy) = (sx, sy, sx, sy);
            while let Some((cx, cy)) = stack.pop() {
                minx = minx.min(cx);
                miny = miny.min(cy);
                maxx = maxx.max(cx);
                maxy = maxy.max(cy);
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let nx = cx + dx;
                        let ny = cy + dy;
                        if nx < 0 || ny < 0 || nx >= rw || ny >= rh {
                            continue;
                        }
                        let ni = (ny * rw + nx) as usize;
                        if seen[ni] {
                            continue;
                        }
                        seen[ni] = true;
                        if mask[((y0 + ny) * w as i32 + (x0 + nx)) as usize] != 0 {
                            stack.push((nx, ny));
                        }
                    }
                }
            }
            out.push(Component {
                x: x0 + minx,
                y: y0 + miny,
                w: maxx - minx + 1,
                h: maxy - miny + 1,
            });
        }
    }
    out
}

struct Patterns {
    chapter: Vec<Vec<Vec<f32>>>,
    stage: Vec<Vec<Vec<f32>>>,
}

fn pattern_from_png(bytes: &[u8]) -> Result<Vec<f32>, String> {
    let frame = decode(bytes).map_err(|_| "内置数字字模 PNG 解码失败。".to_string())?;
    let (w, h) = (frame.width as usize, frame.height as usize);
    let mut gray = vec![0_u8; w * h];
    for (i, px) in frame.bgra.as_chunks::<4>().0.iter().enumerate() {
        gray[i] = px[0];
    }
    Ok(resize_channel(&gray, w, h, 0, 0, w, h, 30, 36))
}

fn patterns() -> Result<&'static Patterns, String> {
    static PATTERNS: OnceLock<Result<Patterns, String>> = OnceLock::new();
    PATTERNS
        .get_or_init(|| {
            const CHAPTER: [&[u8]; 10] = [
                include_bytes!("../assets/story/target/raw/chapter_0.png"),
                include_bytes!("../assets/story/target/raw/chapter_1.png"),
                include_bytes!("../assets/story/target/raw/chapter_2.png"),
                include_bytes!("../assets/story/target/raw/chapter_3.png"),
                include_bytes!("../assets/story/target/raw/chapter_4.png"),
                include_bytes!("../assets/story/target/raw/chapter_5.png"),
                include_bytes!("../assets/story/target/raw/chapter_6.png"),
                include_bytes!("../assets/story/target/raw/chapter_7.png"),
                include_bytes!("../assets/story/target/raw/chapter_8.png"),
                include_bytes!("../assets/story/target/raw/chapter_9.png"),
            ];
            const STAGE: [&[u8]; 10] = [
                include_bytes!("../assets/story/target/raw/stage_0.png"),
                include_bytes!("../assets/story/target/raw/stage_1.png"),
                include_bytes!("../assets/story/target/raw/stage_2.png"),
                include_bytes!("../assets/story/target/raw/stage_3.png"),
                include_bytes!("../assets/story/target/raw/stage_4.png"),
                include_bytes!("../assets/story/target/raw/stage_5.png"),
                include_bytes!("../assets/story/target/raw/stage_6.png"),
                include_bytes!("../assets/story/target/raw/stage_7.png"),
                include_bytes!("../assets/story/target/raw/stage_8.png"),
                include_bytes!("../assets/story/target/raw/stage_9.png"),
            ];
            let chapter = CHAPTER
                .iter()
                .map(|b| pattern_from_png(b).map(|p| vec![p]))
                .collect::<Result<Vec<_>, _>>()?;
            let mut stage: Vec<Vec<Vec<f32>>> = STAGE
                .iter()
                .map(|b| pattern_from_png(b).map(|p| vec![p]))
                .collect::<Result<Vec<_>, _>>()?;
            stage[6].push(pattern_from_png(include_bytes!(
                "../assets/story/target/raw/stage_6_shift.png"
            ))?);
            Ok(Patterns { chapter, stage })
        })
        .as_ref()
        .map_err(|e| e.clone())
}

fn digit_distance(sample: &[f32], pattern: &[f32]) -> f64 {
    let mut total = 0.0_f64;
    for (a, b) in sample.iter().zip(pattern.iter()) {
        total += (*a as f64 - *b as f64).abs();
    }
    total / sample.len() as f64
}

fn number(
    mask: &[u8],
    w: u32,
    h: u32,
    boxes: &[Component],
    pats: &[Vec<Vec<f32>>],
    is_chapter: bool,
) -> Option<u32> {
    if boxes.is_empty() {
        return None;
    }
    let limit = if is_chapter { 0.06 } else { 0.17 };
    let mut value = 0_u32;
    for b in boxes {
        let sample = resize_channel(
            mask,
            w as usize,
            h as usize,
            b.x as usize,
            b.y as usize,
            b.w as usize,
            b.h as usize,
            30,
            36,
        );
        let mut scores: Vec<(f64, u32)> = pats
            .iter()
            .enumerate()
            .map(|(n, variants)| {
                let best = variants
                    .iter()
                    .map(|p| digit_distance(&sample, p))
                    .fold(f64::INFINITY, f64::min);
                (((best * 1e5).round()) / 1e5, n as u32)
            })
            .collect();
        scores.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (best, digit) = scores[0];
        let second = scores.get(1).map(|s| s.0).unwrap_or(f64::INFINITY);
        if best > limit || second - best < 0.06 {
            return None;
        }
        value = value * 10 + digit;
    }
    Some(value)
}

/// 在 720 帧上用已定位的章节星标（720 坐标）读取章节编号。
pub(crate) fn chapters(frame: &Frame, stars: &[(u32, u32)]) -> Result<Vec<OcrLabel>, String> {
    let (w, h) = (frame.width, frame.height);
    let mask = ink_mask(frame);
    let pats = patterns()?;
    let mut out = Vec::new();
    for &(sx, sy) in stars {
        if sy < 308 || sx < 48 || sy < 181 {
            continue;
        }
        let (rx, ry, rw, rh) = (sx as i32 - 48, sy as i32 - 181, 169, 105);
        if rx + rw > w as i32 || ry + rh > h as i32 {
            continue;
        }
        let mut boxes: Vec<Component> = components(&mask, w, h, rx, ry, rw, rh)
            .into_iter()
            .filter(|c| (39..=72).contains(&c.w) && (70..=83).contains(&c.h))
            .collect();
        boxes.sort_by_key(|c| c.x);
        if boxes.len() != 2 {
            continue;
        }
        let Some(chapter) = number(&mask, w, h, &boxes, &pats.chapter, true) else {
            continue;
        };
        if chapter != 0 {
            out.push(OcrLabel {
                chapter,
                stage: 0,
                x: sx,
                y: sy,
                w: 36,
                h: 34,
            });
        }
    }
    Ok(out)
}

/// 在 720 帧上识别关卡编号（形如 `12-4`），返回连字符框位置。
pub(crate) fn stages(frame: &Frame) -> Result<Vec<OcrLabel>, String> {
    let (w, h) = (frame.width, frame.height);
    let mask = ink_mask(frame);
    let pats = patterns()?;
    let glyphs = components(&mask, w, h, 250, 141, 318, 936);
    let mut digits: Vec<Component> = glyphs
        .iter()
        .filter(|c| (7..=23).contains(&c.w) && (20..=25).contains(&c.h))
        .map(|c| Component {
            x: c.x,
            y: c.y,
            w: c.w,
            h: c.h,
        })
        .collect();
    digits.sort_by_key(|c| (c.x, c.y, c.w, c.h));
    let mut labels = Vec::new();
    for hy in &glyphs {
        if !((7..=11).contains(&hy.w) && (2..=5).contains(&hy.h)) {
            continue;
        }
        let same: Vec<Component> = digits
            .iter()
            .filter(|d| (d.y + 12 - hy.y).abs() <= 2)
            .map(|d| Component {
                x: d.x,
                y: d.y,
                w: d.w,
                h: d.h,
            })
            .collect();
        let mut left: Vec<Component> = Vec::new();
        let mut previous = hy.x;
        for b in same.iter().filter(|d| d.x < hy.x).rev() {
            let gap = previous - (b.x + b.w);
            if (0..=8).contains(&gap) {
                left.insert(
                    0,
                    Component {
                        x: b.x,
                        y: b.y,
                        w: b.w,
                        h: b.h,
                    },
                );
                previous = b.x;
            } else {
                break;
            }
        }
        let mut right: Vec<Component> = Vec::new();
        let mut previous = hy.x + hy.w;
        for b in same.iter().filter(|d| d.x > hy.x) {
            let gap = b.x - previous;
            if (0..=8).contains(&gap) {
                right.push(Component {
                    x: b.x,
                    y: b.y,
                    w: b.w,
                    h: b.h,
                });
                previous = b.x + b.w;
            } else {
                break;
            }
        }
        if !(1..=2).contains(&left.len()) || !(1..=3).contains(&right.len()) {
            continue;
        }
        let Some(chapter) = number(&mask, w, h, &left, &pats.stage, false) else {
            continue;
        };
        let Some(stage) = number(&mask, w, h, &right, &pats.stage, false) else {
            continue;
        };
        if chapter != 0 && stage != 0 {
            labels.push(OcrLabel {
                chapter,
                stage,
                x: hy.x as u32,
                y: hy.y as u32,
                w: hy.w as u32,
                h: hy.h as u32,
            });
        }
    }
    labels.sort_by_key(|l| l.y);
    Ok(labels)
}

/// 滑动前后同一页的判定：编号数量、章节/关卡与各框坐标差不超过 4 像素。
pub(crate) fn same_page(a: &[OcrLabel], b: &[OcrLabel]) -> bool {
    !a.is_empty()
        && a.len() == b.len()
        && a.iter().zip(b.iter()).all(|(x, y)| {
            x.chapter == y.chapter
                && x.stage == y.stage
                && x.x.abs_diff(y.x) <= 4
                && x.y.abs_diff(y.y) <= 4
                && x.w.abs_diff(y.w) <= 4
                && x.h.abs_diff(y.h) <= 4
        })
}

/// 在 720 帧的 ROI 内搜索模板，按 BGR 三通道联合零均值 NCC 判定。
pub(crate) fn ncc_matches(image: &Frame, template: &Frame, roi: [u32; 4], min_ncc: f64) -> bool {
    let [rx, ry, rw, rh] = roi;
    if template.width == 0
        || template.height == 0
        || rw < template.width
        || rh < template.height
        || rx + rw > image.width
        || ry + rh > image.height
    {
        return false;
    }
    let tw = template.width as usize;
    let th = template.height as usize;
    let n = (tw * th * 3) as f64;
    let mut tvals = Vec::with_capacity(tw * th * 3);
    let mut tmean = 0.0_f64;
    for ty in 0..th {
        for tx in 0..tw {
            let ti = (ty * tw + tx) * 4;
            for k in 0..3 {
                let v = template.bgra[ti + k] as f64;
                tvals.push(v);
                tmean += v;
            }
        }
    }
    tmean /= n;
    let t_norm: f64 = tvals
        .iter()
        .map(|v| (v - tmean) * (v - tmean))
        .sum::<f64>()
        .sqrt();
    if t_norm == 0.0 {
        return false;
    }
    let x_max = rx + rw - template.width;
    let y_max = ry + rh - template.height;
    let mut best = f64::NEG_INFINITY;
    for oy in ry..=y_max {
        for ox in rx..=x_max {
            let mut ivals = Vec::with_capacity(tw * th * 3);
            let mut imean = 0.0_f64;
            for ty in 0..th {
                for tx in 0..tw {
                    let si = (((oy as usize + ty) * image.width as usize) + (ox as usize + tx)) * 4;
                    for k in 0..3 {
                        let v = image.bgra[si + k] as f64;
                        ivals.push(v);
                        imean += v;
                    }
                }
            }
            imean /= n;
            let mut dot = 0.0_f64;
            let mut i_sq = 0.0_f64;
            for idx in 0..ivals.len() {
                let a = ivals[idx] - imean;
                let b = tvals[idx] - tmean;
                dot += a * b;
                i_sq += a * a;
            }
            if i_sq > 0.0 {
                let ncc = dot / (i_sq.sqrt() * t_norm);
                if ncc > best {
                    best = ncc;
                }
            }
        }
    }
    best >= min_ncc
}
