//! 玩法说明弹窗（UI_Help / HelpMain）：进入任意模式时出现的「怎么玩」提示。
//!
//! 实测（2026-12-31，离线版 1.7.3 / 1080x1920）：弹窗中央是圆角面板，右侧边缘有
//! 米白色右指箭头（NextButtonR，仅当还有下一页），左侧边缘有左指箭头（NextButtonL，
//! 第一页没有）；最后一页（没有右箭头）点面板外空白处关闭。因此处理规则：
//! 有右箭头 -> 点右箭头翻一页；只有左箭头 -> 点面板外空白关闭。
//! 箭头不含文字，按奶油色像素形状模板匹配（F1 + 精确率 + 奶油占比）识别，不依赖
//! OCR 与背景内容；模板取自真机 nav5/nav6 实拍裁剪，见 docs/agents/HELP_POPUPS.md。
//!
//! 统一在截图层（Adb::screencap）处理：每次截图先判断是否有玩法说明弹窗，
//! 有则自动翻页/关闭并重新截图，直到画面干净后再交给调用方。这样所有模式
//! （出击、主线、市集、打工、任务、召唤、香肠伯等）都自动受益，无需各自接入。

use crate::adb::{decode, Frame};
use std::sync::OnceLock;
use std::thread;
use std::time::Duration;

/// 1080x1920 基准画布；与 sortie/story 的 CANVAS 一致。
const CANVAS: (u32, u32) = (1080, 1920);
/// 右箭头（NextButtonR）在 1080x1920 实拍中的外接矩形与点击中心。
const RIGHT_ARROW_ORIGIN: (u32, u32) = (892, 916);
const RIGHT_TAP: (u32, u32) = (928, 960);
/// 左箭头（NextButtonL）外接矩形：只用于判断已经到最后一页。
const LEFT_ARROW_ORIGIN: (u32, u32) = (115, 916);
/// 最后一页点面板外空白关闭（面板约 x 160..920、y 275..1635，避开左箭头区）。
const BLANK_POINT: (u32, u32) = (60, 600);

/// 模板匹配在画布上的搜索半径（像素）；实拍中箭头不会偏离该范围。
const SEARCH_RADIUS: i32 = 6;
/// 形状匹配阈值：实测 1080x1920 正例 F1=1.0，183 张历史/负样本最高 0.68。
const MIN_F1: f64 = 0.84;
const MIN_RECALL: f64 = 0.80;
const MIN_PRECISION: f64 = 0.80;
/// 外接框内奶油色像素数相对模板掩码点数的上限；真实箭头约 1.0，
/// 整块奶油色面板/背景会远大于该值，用于排除高亮背景误判。
const MAX_CREAM_RATIO: f64 = 1.35;
/// 单次截图等待期间最多自动点击次数，防止识别异常时无限点屏。
pub(crate) const MAX_HELP_TAPS: u32 = 16;
/// 点击后留给翻页/关闭动画的时间。
#[cfg(not(test))]
const TAP_SETTLE: Duration = Duration::from_millis(700);
#[cfg(test)]
const TAP_SETTLE: Duration = Duration::from_millis(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HelpState {
    None,
    /// 还有下一页：点右箭头翻页。
    NextPage,
    /// 最后一页（只剩左箭头）：点面板外空白关闭。
    LastPage,
}

struct MaskTemplate {
    origin: (u32, u32),
    width: u32,
    height: u32,
    /// 模板内奶油色像素点（模板局部坐标）。
    points: Vec<(u32, u32)>,
    /// 从掩码点中均匀抽取的少量代表点（下标），用于偏移预筛。
    prime_indices: Vec<usize>,
    /// 外接框内不属于掩码的背景点（模板局部坐标），用于排除大片亮色背景。
    bg_points: Vec<(u32, u32)>,
}

struct Templates {
    right: MaskTemplate,
    left: MaskTemplate,
}

fn templates() -> Result<&'static Templates, String> {
    static CACHE: OnceLock<Result<Templates, String>> = OnceLock::new();
    CACHE
        .get_or_init(|| {
            let right = decode(include_bytes!("../assets/help/right_arrow.png"))?;
            let left = decode(include_bytes!("../assets/help/left_arrow.png"))?;
            let right = build_mask(&right, RIGHT_ARROW_ORIGIN);
            let left = build_mask(&left, LEFT_ARROW_ORIGIN);
            if right.points.is_empty() || left.points.is_empty() {
                return Err("玩法说明箭头模板缺少可识别像素。".into());
            }
            Ok(Templates { right, left })
        })
        .as_ref()
        .map_err(Clone::clone)
}

fn build_mask(tpl: &Frame, origin: (u32, u32)) -> MaskTemplate {
    let mut points = Vec::new();
    let mut in_mask = vec![false; (tpl.width * tpl.height) as usize];
    for y in 0..tpl.height {
        for x in 0..tpl.width {
            let i = ((y * tpl.width + x) * 4) as usize;
            if is_cream(tpl.bgra[i], tpl.bgra[i + 1], tpl.bgra[i + 2]) {
                points.push((x, y));
                in_mask[(y * tpl.width + x) as usize] = true;
            }
        }
    }
    let prime_step = (points.len() / 32).max(1);
    let prime_indices: Vec<usize> = (0..points.len()).step_by(prime_step).collect();
    let area = in_mask.len();
    let bg_step = (area / 64).max(1);
    let mut bg_points = Vec::new();
    for idx in (0..area).step_by(bg_step) {
        if !in_mask[idx] {
            bg_points.push((idx as u32 % tpl.width, idx as u32 / tpl.width));
            if bg_points.len() >= 40 {
                break;
            }
        }
    }
    MaskTemplate {
        origin,
        width: tpl.width,
        height: tpl.height,
        points,
        prime_indices,
        bg_points,
    }
}

/// 箭头为米白/奶油色（实拍约 RGB 247,239,227），背景压暗后明显更暗。
fn is_cream(b: u8, g: u8, r: u8) -> bool {
    let (b, g, r) = (b as i32, g as i32, r as i32);
    r >= 215 && g >= 210 && b >= 190 && (r.max(g).max(b) - r.min(g).min(b)) <= 45
}

fn map_point(frame: &Frame, x: u32, y: u32) -> (i32, i32) {
    let px = (((x as f64 + 0.5) / CANVAS.0 as f64) * frame.width as f64).floor() as i32;
    let py = (((y as f64 + 0.5) / CANVAS.1 as f64) * frame.height as f64).floor() as i32;
    (px, py)
}

fn cream_at(frame: &Frame, x: i32, y: i32) -> bool {
    if x < 0 || y < 0 || x >= frame.width as i32 || y >= frame.height as i32 {
        return false;
    }
    let i = ((y as usize) * frame.width as usize + x as usize) * 4;
    is_cream(frame.bgra[i], frame.bgra[i + 1], frame.bgra[i + 2])
}

struct MatchScore {
    f1: f64,
    precision: f64,
    recall: f64,
    cream: f64,
}

fn score_at(
    frame: &Frame,
    points: &[(i32, i32)],
    region: &[(i32, i32)],
    mask_count: f64,
    box_pixels: f64,
    dx: i32,
    dy: i32,
) -> MatchScore {
    let hits = points
        .iter()
        .filter(|&&(x, y)| cream_at(frame, x + dx, y + dy))
        .count() as f64;
    if hits == 0.0 {
        return MatchScore {
            f1: 0.0,
            precision: 0.0,
            recall: 0.0,
            cream: 0.0,
        };
    }
    let cream = region
        .iter()
        .filter(|&&(x, y)| cream_at(frame, x + dx, y + dy))
        .count() as f64;
    if cream == 0.0 {
        return MatchScore {
            f1: 0.0,
            precision: 0.0,
            recall: 0.0,
            cream: 0.0,
        };
    }
    let recall = hits / mask_count;
    let precision = (hits * box_pixels) / (mask_count * cream);
    let f1 = 2.0 * precision * recall / (precision + recall);
    MatchScore {
        f1,
        precision,
        recall,
        cream,
    }
}

fn best_score(frame: &Frame, frame_points: &[(i32, i32)], tpl: &MaskTemplate) -> MatchScore {
    let mut region = Vec::with_capacity((tpl.width * tpl.height) as usize);
    for y in 0..tpl.height {
        for x in 0..tpl.width {
            region.push(map_point(frame, tpl.origin.0 + x, tpl.origin.1 + y));
        }
    }
    let mask_count = tpl.points.len() as f64;
    let box_pixels = (tpl.width * tpl.height) as f64;
    let scale_x = frame.width as f64 / CANVAS.0 as f64;
    let scale_y = frame.height as f64 / CANVAS.1 as f64;
    let mut best = MatchScore {
        f1: 0.0,
        precision: 0.0,
        recall: 0.0,
        cream: 0.0,
    };
    let mut best_offset = (0_i32, 0_i32);
    // 两级稀疏预筛：先看少量掩码点是否命中，再看外接框内背景点是否过亮，
    // 都通过后才做全量评分，避免在亮色非箭头界面上做大量逐像素扫描。
    let prime: Vec<(i32, i32)> = tpl.prime_indices.iter().map(|&i| frame_points[i]).collect();
    let background: Vec<(i32, i32)> = tpl
        .bg_points
        .iter()
        .map(|&(x, y)| map_point(frame, tpl.origin.0 + x, tpl.origin.1 + y))
        .collect();
    let prime_min = (prime.len() * 4 / 5).max(1);
    let bg_max = background.len() * 2 / 5;
    let consider = |dx: i32, dy: i32, best: &mut MatchScore, best_offset: &mut (i32, i32)| {
        let fdx = (dx as f64 * scale_x).round() as i32;
        let fdy = (dy as f64 * scale_y).round() as i32;
        let prime_hits = prime
            .iter()
            .filter(|&&(x, y)| cream_at(frame, x + fdx, y + fdy))
            .count();
        if prime_hits < prime_min {
            return;
        }
        let bg_hits = background
            .iter()
            .filter(|&&(x, y)| cream_at(frame, x + fdx, y + fdy))
            .count();
        if bg_hits > bg_max {
            return;
        }
        let score = score_at(
            frame,
            frame_points,
            &region,
            mask_count,
            box_pixels,
            fdx,
            fdy,
        );
        if score.f1 > best.f1 {
            *best = score;
            *best_offset = (dx, dy);
        }
    };
    // 粗扫（步长 2，含 0 偏移）后细化 ±1。
    let mut dy = -SEARCH_RADIUS;
    while dy <= SEARCH_RADIUS {
        let mut dx = -SEARCH_RADIUS;
        while dx <= SEARCH_RADIUS {
            consider(dx, dy, &mut best, &mut best_offset);
            dx += 2;
        }
        dy += 2;
    }
    let (bx, by) = best_offset;
    for dy in (by - 1)..=(by + 1) {
        for dx in (bx - 1)..=(bx + 1) {
            consider(dx, dy, &mut best, &mut best_offset);
        }
    }
    best
}

/// 奶油密度预检：在箭头外接框（含搜索半径）内以步长 4 采样，
/// 先排掉绝大多数没有亮色箭头的画面，避免每帧都做完整偏移搜索。
fn has_cream_density(frame: &Frame, tpl: &MaskTemplate) -> bool {
    let rad = SEARCH_RADIUS as u32;
    let (x0, y0) = map_point(
        frame,
        tpl.origin.0.saturating_sub(rad),
        tpl.origin.1.saturating_sub(rad),
    );
    let (x1, y1) = map_point(
        frame,
        (tpl.origin.0 + tpl.width + rad).min(CANVAS.0 - 1),
        (tpl.origin.1 + tpl.height + rad).min(CANVAS.1 - 1),
    );
    let x0 = x0.max(0);
    let y0 = y0.max(0);
    let x1 = x1.min(frame.width as i32 - 1);
    let y1 = y1.min(frame.height as i32 - 1);
    if x1 < x0 || y1 < y0 {
        return false;
    }
    let mut hits = 0u32;
    let mut y = y0;
    while y <= y1 {
        let mut x = x0;
        while x <= x1 {
            if cream_at(frame, x, y) {
                hits += 1;
            }
            x += 4;
        }
        y += 4;
    }
    // 步长 4 采样约覆盖 1/16 像素；正例命中约 mask_count/16，
    // 这里取 0.8% 作为宽容下限，只用来筛掉明显无箭头的暗色画面。
    (hits as f64) >= (tpl.points.len() as f64) * 0.008
}

fn matches(frame: &Frame, tpl: &MaskTemplate) -> bool {
    if frame.width == 0 || frame.height == 0 {
        return false;
    }
    if !has_cream_density(frame, tpl) {
        return false;
    }
    let frame_points: Vec<(i32, i32)> = tpl
        .points
        .iter()
        .map(|&(x, y)| map_point(frame, tpl.origin.0 + x, tpl.origin.1 + y))
        .collect();
    let best = best_score(frame, &frame_points, tpl);
    let mask_count = tpl.points.len() as f64;
    best.f1 >= MIN_F1
        && best.precision >= MIN_PRECISION
        && best.recall >= MIN_RECALL
        && best.cream <= mask_count * MAX_CREAM_RATIO
}

/// 判断当前帧是否为玩法说明弹窗，以及应执行的动作。
pub(crate) fn detect(frame: &Frame) -> Result<HelpState, String> {
    let tpl = templates()?;
    if matches(frame, &tpl.right) {
        return Ok(HelpState::NextPage);
    }
    if matches(frame, &tpl.left) {
        return Ok(HelpState::LastPage);
    }
    Ok(HelpState::None)
}

/// 把 1080x1920 画布上的点击点换算到当前帧坐标，并限制在帧内。
pub(crate) fn tap_point(state: HelpState, frame: &Frame) -> Option<(u32, u32)> {
    let point = match state {
        HelpState::NextPage => RIGHT_TAP,
        HelpState::LastPage => BLANK_POINT,
        HelpState::None => return None,
    };
    let (x, y) = map_point(frame, point.0, point.1);
    let max_x = frame.width.saturating_sub(1) as i32;
    let max_y = frame.height.saturating_sub(1) as i32;
    Some((x.clamp(0, max_x) as u32, y.clamp(0, max_y) as u32))
}

/// 在截图层自动翻页并关闭玩法说明弹窗，返回弹窗消失后的干净画面。
///
/// - `frame`：刚截到的画面。
/// - `recapture`：点击后重新截图的闭包（含设备校验）。
/// - `tap`：按当前帧坐标点击的闭包。
///
/// 每一页只点一次：有右箭头点右箭头翻页；只剩左箭头视为最后一页，点面板外空白关闭；
/// 两条箭头都没有视为无弹窗，原样返回。点击次数上限见 `MAX_HELP_TAPS`。
pub(crate) fn dismiss_loop(
    mut frame: Frame,
    mut recapture: impl FnMut() -> Result<Frame, String>,
    mut tap: impl FnMut(u32, u32) -> Result<(), String>,
) -> Result<Frame, String> {
    let mut taps = 0u32;
    loop {
        let state = detect(&frame)?;
        if state == HelpState::None {
            return Ok(frame);
        }
        if taps >= MAX_HELP_TAPS {
            return Err(format!(
                "玩法说明弹窗自动翻页/关闭已点击 {} 次仍未消失，已停止。请确认游戏画面后重试。",
                MAX_HELP_TAPS
            ));
        }
        let (x, y) = tap_point(state, &frame).ok_or("玩法说明弹窗点击位置计算失败。")?;
        tap(x, y)?;
        taps += 1;
        thread::sleep(TAP_SETTLE);
        frame = recapture()?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adb::{Adb, Device, Transport};
    use std::cell::RefCell;
    use std::rc::Rc;

    fn opaque_frame(width: u32, height: u32) -> Frame {
        let mut shot = Frame {
            width,
            height,
            bgra: vec![0; (width * height * 4) as usize],
        };
        for px in shot.bgra.as_chunks_mut::<4>().0 {
            px.copy_from_slice(&[40, 40, 40, 255]);
        }
        shot
    }

    fn fill(shot: &mut Frame, x0: u32, y0: u32, x1: u32, y1: u32, bgra: [u8; 4]) {
        for y in y0..y1.min(shot.height) {
            for x in x0..x1.min(shot.width) {
                let i = ((y * shot.width + x) * 4) as usize;
                shot.bgra[i..i + 4].copy_from_slice(&bgra);
            }
        }
    }

    fn right_tpl() -> Frame {
        decode(include_bytes!("../assets/help/right_arrow.png")).unwrap()
    }

    fn left_tpl() -> Frame {
        decode(include_bytes!("../assets/help/left_arrow.png")).unwrap()
    }

    fn pasted(origin: (u32, u32), tpl: &Frame) -> Vec<(u32, u32)> {
        let mut pts = Vec::new();
        for y in 0..tpl.height {
            for x in 0..tpl.width {
                let i = ((y * tpl.width + x) * 4) as usize;
                if is_cream(tpl.bgra[i], tpl.bgra[i + 1], tpl.bgra[i + 2]) {
                    pts.push((origin.0 + x, origin.1 + y));
                }
            }
        }
        pts
    }

    fn cream_frame(points: &[(u32, u32)]) -> Frame {
        let mut shot = opaque_frame(1080, 1920);
        for &(x, y) in points {
            let i = ((y * shot.width + x) * 4) as usize;
            shot.bgra[i..i + 4].copy_from_slice(&[227, 239, 247, 255]);
        }
        shot
    }

    fn page1() -> Frame {
        cream_frame(&pasted(RIGHT_ARROW_ORIGIN, &right_tpl()))
    }

    fn page2() -> Frame {
        let mut pts = pasted(RIGHT_ARROW_ORIGIN, &right_tpl());
        pts.extend(pasted(LEFT_ARROW_ORIGIN, &left_tpl()));
        cream_frame(&pts)
    }

    fn last_page() -> Frame {
        cream_frame(&pasted(LEFT_ARROW_ORIGIN, &left_tpl()))
    }

    #[test]
    fn bundled_arrow_templates_have_expected_masks() {
        let tpl = templates().unwrap();
        assert!(
            tpl.right.points.len() > 1500,
            "right mask {}",
            tpl.right.points.len()
        );
        assert!(
            tpl.left.points.len() > 1500,
            "left mask {}",
            tpl.left.points.len()
        );
        assert!(
            (tpl.right.origin, tpl.right.width, tpl.right.height) == (RIGHT_ARROW_ORIGIN, 74, 88)
        );
        assert!((tpl.left.origin, tpl.left.width, tpl.left.height) == (LEFT_ARROW_ORIGIN, 75, 88));
    }

    #[test]
    fn detects_right_arrow_page_and_last_page() {
        assert_eq!(detect(&page1()).unwrap(), HelpState::NextPage);
        assert_eq!(detect(&last_page()).unwrap(), HelpState::LastPage);
        // 中间页两侧箭头都在：仍点右箭头翻页。
        assert_eq!(detect(&page2()).unwrap(), HelpState::NextPage);
        // 纯色/无箭头画面不算弹窗。
        assert_eq!(detect(&opaque_frame(1080, 1920)).unwrap(), HelpState::None);
    }

    #[test]
    fn rejects_shifted_arrow_and_cream_background() {
        // 箭头不在预期边缘位置：不误判。
        let shifted = cream_frame(&pasted((500, 500), &right_tpl()));
        assert_eq!(detect(&shifted).unwrap(), HelpState::None);
        // 整个箭头区域被奶油色面板铺满（其它亮色弹窗背景）：奶油占比守卫拒绝。
        let mut solid = opaque_frame(1080, 1920);
        fill(&mut solid, 860, 880, 1000, 1040, [227, 239, 247, 255]);
        assert_eq!(detect(&solid).unwrap(), HelpState::None);
        // 全屏奶油色也不误判。
        let mut all = opaque_frame(1080, 1920);
        fill(&mut all, 0, 0, 1080, 1920, [227, 239, 247, 255]);
        assert_eq!(detect(&all).unwrap(), HelpState::None);
    }

    #[test]
    fn detects_scaled_720x1280_frame_and_maps_taps() {
        let tpl_right = right_tpl();
        let mut scaled = opaque_frame(720, 1280);
        for (x, y) in pasted(RIGHT_ARROW_ORIGIN, &tpl_right) {
            let (px, py) = map_point(&scaled, x, y);
            let i = ((py as u32 * scaled.width + px as u32) * 4) as usize;
            scaled.bgra[i..i + 4].copy_from_slice(&[227, 239, 247, 255]);
        }
        assert_eq!(detect(&scaled).unwrap(), HelpState::NextPage);
        assert_eq!(tap_point(HelpState::NextPage, &scaled), Some((619, 640)));
        assert_eq!(tap_point(HelpState::LastPage, &scaled), Some((40, 400)));
        assert_eq!(tap_point(HelpState::None, &scaled), None);
    }

    #[test]
    fn dismiss_loop_taps_right_then_blank_and_returns_clean_frame() {
        let pages = [page1(), page2(), last_page(), opaque_frame(1080, 1920)];
        let mut index = 0;
        let mut taps = Vec::new();
        let clean = dismiss_loop(
            pages[0].clone(),
            || {
                index += 1;
                Ok(pages[index].clone())
            },
            |x, y| {
                taps.push((x, y));
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(taps, vec![RIGHT_TAP, RIGHT_TAP, BLANK_POINT]);
        assert_eq!(detect(&clean).unwrap(), HelpState::None);
        assert_eq!(clean.bgra, pages[3].bgra);
    }

    #[test]
    fn dismiss_loop_does_nothing_when_no_popup() {
        let mut taps = 0;
        let plain = opaque_frame(1080, 1920);
        let out = dismiss_loop(
            plain.clone(),
            || -> Result<Frame, String> { panic!("不应重新截图") },
            |_, _| -> Result<(), String> {
                taps += 1;
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(taps, 0);
        assert_eq!(out.bgra, plain.bgra);
    }

    #[test]
    fn dismiss_loop_stops_after_tap_limit() {
        let mut taps = 0u32;
        let err = dismiss_loop(
            page1(),
            || Ok(page1()),
            |_, _| {
                taps += 1;
                Ok(())
            },
        )
        .unwrap_err();
        assert!(err.contains("玩法说明弹窗"), "{err}");
        assert_eq!(taps, MAX_HELP_TAPS);
    }

    const SERIAL: &str = "127.0.0.1:16384";

    fn encode_png(frame: &Frame) -> Vec<u8> {
        let mut rgba = Vec::with_capacity((frame.width * frame.height * 4) as usize);
        for px in frame.bgra.as_chunks::<4>().0 {
            rgba.extend_from_slice(&[px[2], px[1], px[0], 255]);
        }
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, frame.width, frame.height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&rgba).unwrap();
        }
        out
    }

    /// Adb 截图路径用到的假传输：按顺序吐出截图帧，并记录点击。
    struct HelpTransport {
        pages: Rc<RefCell<Vec<Vec<u8>>>>,
        taps: Rc<RefCell<Vec<(u32, u32)>>>,
        screenshots: Rc<RefCell<u32>>,
    }

    impl Transport for HelpTransport {
        fn run(&self, args: &[&str]) -> Result<Vec<u8>, String> {
            if args == ["devices", "-l"] {
                return Ok(format!(
                    "List of devices attached\n{SERIAL} device model:Pixel transport_id:5\n"
                )
                .into_bytes());
            }
            if args.len() < 2 || args[1] != SERIAL {
                return Err(format!("unexpected adb command: {}", args.join(" ")));
            }
            match &args[2..] {
                ["exec-out", "screencap", "-p"] => {
                    *self.screenshots.borrow_mut() += 1;
                    let mut pages = self.pages.borrow_mut();
                    if pages.is_empty() {
                        return Err("测试脚本没有更多截图帧。".into());
                    }
                    Ok(pages.remove(0))
                }
                ["shell", "input", "tap", x, y] => {
                    let x: u32 = x.parse().map_err(|_| "bad tap x".to_owned())?;
                    let y: u32 = y.parse().map_err(|_| "bad tap y".to_owned())?;
                    self.taps.borrow_mut().push((x, y));
                    Ok(Vec::new())
                }
                other => Err(format!("unexpected adb command: {}", other.join(" "))),
            }
        }
    }

    fn device() -> Device {
        Device {
            serial: SERIAL.into(),
            state: "device".into(),
            model: "Pixel".into(),
            transport: "5".into(),
        }
    }

    #[test]
    fn screenshot_dismisses_help_popup_before_returning_frame() {
        let frames = [page1(), last_page(), opaque_frame(1080, 1920)];
        let pages = Rc::new(RefCell::new(frames.iter().map(encode_png).collect()));
        let taps = Rc::new(RefCell::new(Vec::new()));
        let screenshots = Rc::new(RefCell::new(0));
        let transport = HelpTransport {
            pages: pages.clone(),
            taps: taps.clone(),
            screenshots: screenshots.clone(),
        };
        let adb = Adb(transport);
        let frame = adb.screenshot(&device()).unwrap();
        assert_eq!(detect(&frame).unwrap(), HelpState::None);
        assert_eq!(frame.width, 1080);
        assert_eq!(frame.height, 1920);
        assert_eq!(*taps.borrow(), vec![RIGHT_TAP, BLANK_POINT]);
        assert_eq!(*screenshots.borrow(), 3);
    }
}
