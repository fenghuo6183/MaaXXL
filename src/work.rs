//! 打工：先识别并执行「一键领取」，再识别并执行「一键打工」。
//!
//! 识别只基于 720×1280 基准画面（16:9 模拟器画面等比缩小）。流程：
//! 1. 从大厅点击打工入口（或在打工页直接开始），先清理残留的奖励弹窗 / 确认面板；
//! 2. 一键领取：匹配黄色按钮两端与黄色填色，点击一次，等待并关闭奖励弹窗；
//!    关闭后按钮仍可用时只记录提示，不重复点击；
//! 3. 一键打工：匹配橙色按钮两端与橙色填色，点击一次，在确认面板中校验
//!    标题、勾选列、取消与提交按钮后点击一次提交，复核按钮转为不可用；
//! 4. 两者都不可用时不做任何点击；结束后点击返回按钮回到游戏大厅。
//!
//! 模板与阈值均来自当前离线版 v1.7.3（BD202612292006）真机 1080×1920 截图
//! 缩放后的 720×1280 帧（见 docs/agents/DEVELOPMENT.md）。
use crate::adb::{Adb, Device, Frame, Transport};
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

pub const PAGE_WIDTH: u32 = 720;
pub const PAGE_HEIGHT: u32 = 1280;

/// 页面模板（标题、返回按钮、大厅入口）的最低 NCC。
const TPL_NCC: f64 = 0.90;
/// 按钮两端模板的最低 NCC。
const BUTTON_CORNER: f64 = 0.94;
/// 确认面板各部件模板的最低 NCC。
const PANEL_PART: f64 = 0.92;
/// 一键打工橙色填色最少像素数。
const WORK_MIN_ORANGE: u32 = 5000;
/// 一键领取黄色填色最少像素数。
const CLAIM_MIN_YELLOW: u32 = 4600;
/// 确认面板提交按钮橙色填色最少像素数。
const SUBMIT_MIN_ORANGE: u32 = 5000;
/// 奖励弹窗两条绿色斜纹带各自的最少像素数。
const POPUP_STRIPE_MIN_GREEN: u32 = 2800;

const TITLE_ROI: [u32; 4] = [0, 35, 90, 100];
const NAV_BACK_ROI: [u32; 4] = [0, 1174, 87, 76];
const LOBBY_WORK_ROI: [u32; 4] = [590, 420, 130, 150];
const CLAIM_LEFT_ROI: [u32; 4] = [363, 1178, 50, 67];
const CLAIM_RIGHT_ROI: [u32; 4] = [493, 1178, 50, 67];
const CLAIM_FILL_ROI: [u32; 4] = [376, 1188, 153, 46];
const WORK_LEFT_ROI: [u32; 4] = [178, 1178, 50, 67];
const WORK_RIGHT_ROI: [u32; 4] = [308, 1178, 50, 67];
const WORK_FILL_ROI: [u32; 4] = [190, 1188, 153, 46];
const PANEL_CANCEL_ROI: [u32; 4] = [172, 999, 49, 73];
const PANEL_HEADER_ROI: [u32; 4] = [134, 127, 80, 76];
const PANEL_TICK_ROI: [u32; 4] = [104, 277, 62, 696];
const PANEL_SUBMIT_LEFT_ROI: [u32; 4] = [370, 996, 62, 76];
const PANEL_SUBMIT_RIGHT_ROI: [u32; 4] = [490, 996, 62, 76];
const PANEL_SUBMIT_FILL_ROI: [u32; 4] = [383, 1012, 153, 46];
const POPUP_TOP_STRIPE_ROI: [u32; 4] = [0, 484, 720, 16];
const POPUP_BOTTOM_STRIPE_ROI: [u32; 4] = [0, 784, 720, 16];

const YELLOW_FILL: ([u8; 3], [u8; 3]) = ([233, 205, 50], [255, 239, 85]);
const ORANGE_FILL: ([u8; 3], [u8; 3]) = ([218, 85, 0], [255, 171, 75]);
const GREEN_STRIPE: ([u8; 3], [u8; 3]) = ([0, 162, 100], [48, 248, 224]);

/// 点击点（720×1280 基准坐标）：一键领取填色中心、一键打工填色中心、
/// 确认面板取消按钮中心、确认面板提交按钮中心、奖励弹窗空白处。
const CLAIM_TAP: (u32, u32) = (452, 1211);
const WORK_TAP: (u32, u32) = (266, 1211);
const PANEL_CANCEL_TAP: (u32, u32) = (260, 1035);
const PANEL_SUBMIT_TAP: (u32, u32) = (459, 1035);
const POPUP_CLOSE_TAP: (u32, u32) = (360, 1100);

/// 一轮打工的执行结果。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkOutcome {
    pub elapsed_ms: u128,
    /// 点击「一键领取」的次数（成功或已提交时记 1，未点击记 0）。
    pub claim_actions: u32,
    /// 点击「一键打工」并确认提交的次数（进入确认后记 1，未点击记 0）。
    pub work_actions: u32,
    pub notes: Vec<String>,
}

struct Shot {
    img: Frame,
    raw_w: u32,
    raw_h: u32,
}

// ---------------------------------------------------------------------------
// 图像与模板
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct Rgba {
    w: u32,
    h: u32,
    px: Vec<u8>,
}

fn load_rgba(name: &str) -> Result<Rgba, String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("assets")
        .join("work")
        .join(name);
    let data = std::fs::read(&path).map_err(|_| format!("缺少打工素材：{name}"))?;
    let mut decoder = png::Decoder::new(&data[..]);
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|_| format!("打工素材损坏：{name}"))?;
    let info = reader.info();
    let (w, h) = (info.width, info.height);
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 4_000_000 {
        return Err(format!("打工素材尺寸异常：{name}"));
    }
    let mut buf = vec![0; reader.output_buffer_size()];
    let frame = reader
        .next_frame(&mut buf)
        .map_err(|_| format!("打工素材损坏：{name}"))?;
    reader
        .finish()
        .map_err(|_| format!("打工素材损坏：{name}"))?;
    let samples = frame.color_type.samples();
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for chunk in buf[..frame.buffer_size()].chunks_exact(samples) {
        match chunk {
            [v] => px.extend_from_slice(&[*v, *v, *v, 255]),
            [v, a] => px.extend_from_slice(&[*v, *v, *v, *a]),
            [r, g, b] => px.extend_from_slice(&[*r, *g, *b, 255]),
            [r, g, b, a] => px.extend_from_slice(&[*r, *g, *b, *a]),
            _ => return Err(format!("打工素材格式不支持：{name}")),
        }
    }
    Ok(Rgba { w, h, px })
}

struct RgbTpl {
    w: u32,
    h: u32,
    rgb: Vec<f32>,
    sum_t: f64,
    var_t: f64,
    count: f64,
}

impl RgbTpl {
    fn from_rgba(img: &Rgba) -> Self {
        let mut rgb = Vec::with_capacity((img.w * img.h * 3) as usize);
        for px in img.px.as_chunks::<4>().0 {
            let a = px[3] as f64 / 255.0;
            for &v in &px[..3] {
                rgb.push((v as f64 * a) as f32);
            }
        }
        let mut sum = 0.0f64;
        let mut sum2 = 0.0f64;
        for v in &rgb {
            let v = *v as f64;
            sum += v;
            sum2 += v * v;
        }
        let count = rgb.len() as f64;
        RgbTpl {
            w: img.w,
            h: img.h,
            rgb,
            sum_t: sum,
            var_t: (sum2 - sum * sum / count).max(1e-9),
            count,
        }
    }
}

struct Templates {
    title: RgbTpl,
    nav_back: RgbTpl,
    lobby_work: RgbTpl,
    btn_work_left: RgbTpl,
    btn_work_right: RgbTpl,
    btn_claim_left: RgbTpl,
    btn_claim_right: RgbTpl,
    confirm_cancel: RgbTpl,
    confirm_header: RgbTpl,
    confirm_tick: RgbTpl,
    confirm_submit_left: RgbTpl,
    confirm_submit_right: RgbTpl,
}

fn rgb_template(name: &str) -> Result<RgbTpl, String> {
    Ok(RgbTpl::from_rgba(&load_rgba(name)?))
}

fn load_templates() -> Result<Templates, String> {
    Ok(Templates {
        title: rgb_template("title.png")?,
        nav_back: rgb_template("nav_back.png")?,
        lobby_work: rgb_template("lobby_work.png")?,
        btn_work_left: rgb_template("btn_work_left.png")?,
        btn_work_right: rgb_template("btn_work_right.png")?,
        btn_claim_left: rgb_template("btn_claim_left.png")?,
        btn_claim_right: rgb_template("btn_claim_right.png")?,
        confirm_cancel: rgb_template("confirm_cancel.png")?,
        confirm_header: rgb_template("confirm_header.png")?,
        confirm_tick: rgb_template("confirm_tick.png")?,
        confirm_submit_left: rgb_template("confirm_submit_left.png")?,
        confirm_submit_right: rgb_template("confirm_submit_right.png")?,
    })
}

fn templates() -> Result<&'static Templates, String> {
    static CACHE: OnceLock<Result<Templates, String>> = OnceLock::new();
    CACHE
        .get_or_init(load_templates)
        .as_ref()
        .map_err(Clone::clone)
}

// ---------------------------------------------------------------------------
// 画面缩放与坐标
// ---------------------------------------------------------------------------

fn resize_frame_area(src: &Frame, dw: u32, dh: u32) -> Frame {
    let sx = src.width as f64 / dw as f64;
    let sy = src.height as f64 / dh as f64;
    let mut out = vec![0u8; (dw * dh * 4) as usize];
    for dy in 0..dh {
        for dx in 0..dw {
            let x0 = (dx as f64 * sx) as u32;
            let y0 = (dy as f64 * sy) as u32;
            let x1 = (((dx + 1) as f64 * sx).ceil() as u32).min(src.width);
            let y1 = (((dy + 1) as f64 * sy).ceil() as u32).min(src.height);
            let o = ((dy * dw + dx) * 4) as usize;
            let mut sum = [0u64; 4];
            let mut n = 0u64;
            for y in y0..y1.max(y0 + 1).min(src.height) {
                for x in x0..x1.max(x0 + 1).min(src.width) {
                    let p = ((y * src.width + x) * 4) as usize;
                    for (c, s) in sum.iter_mut().enumerate() {
                        *s += u64::from(src.bgra[p + c]);
                    }
                    n += 1;
                }
            }
            for (c, s) in sum.iter().enumerate() {
                out[o + c] = s.checked_div(n).unwrap_or(0).min(255) as u8;
            }
        }
    }
    Frame {
        width: dw,
        height: dh,
        bgra: out,
    }
}

#[cfg(test)]
fn resize_frame_bilinear(src: &Frame, dw: u32, dh: u32) -> Frame {
    let mut out = vec![0u8; (dw * dh * 4) as usize];
    for dy in 0..dh {
        let fy = ((dy as f64 + 0.5) * src.height as f64 / dh as f64 - 0.5).max(0.0);
        let y0 = (fy.floor() as u32).min(src.height - 1);
        let y1 = (y0 + 1).min(src.height - 1);
        let wy = fy - y0 as f64;
        for dx in 0..dw {
            let fx = ((dx as f64 + 0.5) * src.width as f64 / dw as f64 - 0.5).max(0.0);
            let x0 = (fx.floor() as u32).min(src.width - 1);
            let x1 = (x0 + 1).min(src.width - 1);
            let wx = fx - x0 as f64;
            let o = ((dy * dw + dx) * 4) as usize;
            for c in 0..4usize {
                let p00 = src.bgra[((y0 * src.width + x0) * 4 + c as u32) as usize] as f64;
                let p01 = src.bgra[((y0 * src.width + x1) * 4 + c as u32) as usize] as f64;
                let p10 = src.bgra[((y1 * src.width + x0) * 4 + c as u32) as usize] as f64;
                let p11 = src.bgra[((y1 * src.width + x1) * 4 + c as u32) as usize] as f64;
                let top = p00 + (p01 - p00) * wx;
                let bot = p10 + (p11 - p10) * wx;
                out[o + c] = (top + (bot - top) * wy).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    Frame {
        width: dw,
        height: dh,
        bgra: out,
    }
}

fn to_canvas(raw: &Frame) -> Result<Frame, String> {
    if raw.width == 0 || raw.height == 0 || raw.bgra.len() < (raw.width * raw.height * 4) as usize {
        return Err("截图尺寸异常，无法识别打工页面。".into());
    }
    let ratio = raw.height as f64 / raw.width as f64;
    let target = 16.0 / 9.0;
    if (ratio - target).abs() > 0.03 {
        return Err(format!(
            "当前画面为 {}×{}，打工流程仅支持 16:9 画面（如 1080×1920 或 720×1280）。",
            raw.width, raw.height
        ));
    }
    if raw.width == PAGE_WIDTH && raw.height == PAGE_HEIGHT {
        Ok(raw.clone())
    } else {
        Ok(resize_frame_area(raw, PAGE_WIDTH, PAGE_HEIGHT))
    }
}

fn capture_shot<T: Transport>(adb: &Adb<T>, device: &Device) -> Result<Shot, String> {
    let raw = adb.capture(device)?;
    let img = to_canvas(&raw)?;
    Ok(Shot {
        raw_w: raw.width,
        raw_h: raw.height,
        img,
    })
}

fn tap_base<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    raw_w: u32,
    raw_h: u32,
    bx: u32,
    by: u32,
) -> Result<(), String> {
    let x = ((bx as f64 * raw_w as f64) / PAGE_WIDTH as f64).round() as u32;
    let y = ((by as f64 * raw_h as f64) / PAGE_HEIGHT as f64).round() as u32;
    adb.tap(
        device,
        x.min(raw_w.saturating_sub(1)),
        y.min(raw_h.saturating_sub(1)),
    )
}

fn sleep_ms(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

// ---------------------------------------------------------------------------
// 匹配与颜色判定
// ---------------------------------------------------------------------------

fn ncc_at(frame: &Frame, tpl: &RgbTpl, x: u32, y: u32) -> f64 {
    let mut sum_i = 0.0f64;
    let mut sum_i2 = 0.0f64;
    let mut sum_it = 0.0f64;
    let mut ti = 0usize;
    for dy in 0..tpl.h {
        let row = ((y + dy) * frame.width + x) as usize * 4;
        for dx in 0..tpl.w {
            let p = row + dx as usize * 4;
            let r = frame.bgra[p + 2] as f64;
            let g = frame.bgra[p + 1] as f64;
            let b = frame.bgra[p] as f64;
            sum_i += r + g + b;
            sum_i2 += r * r + g * g + b * b;
            sum_it +=
                r * tpl.rgb[ti] as f64 + g * tpl.rgb[ti + 1] as f64 + b * tpl.rgb[ti + 2] as f64;
            ti += 3;
        }
    }
    let cov = sum_it - sum_i * tpl.sum_t / tpl.count;
    let var_i = sum_i2 - sum_i * sum_i / tpl.count;
    if var_i <= 1e-9 {
        0.0
    } else {
        cov / (var_i * tpl.var_t).sqrt()
    }
}

/// 在 ROI 内搜索模板的最佳 NCC 匹配；step > 1 时先粗扫再在最佳点附近细扫。
fn best_ncc(frame: &Frame, tpl: &RgbTpl, roi: [u32; 4], step: u32) -> Option<(f64, u32, u32)> {
    let rx = roi[0].min(frame.width);
    let ry = roi[1].min(frame.height);
    let rx1 = (roi[0].saturating_add(roi[2])).min(frame.width);
    let ry1 = (roi[1].saturating_add(roi[3])).min(frame.height);
    if rx1 <= rx || ry1 <= ry || tpl.w > rx1 - rx || tpl.h > ry1 - ry {
        return None;
    }
    let max_x = rx1 - tpl.w;
    let max_y = ry1 - tpl.h;
    let step = step.max(1);
    let mut best = (-2.0f64, rx, ry);
    let mut y = ry;
    loop {
        let mut x = rx;
        loop {
            let s = ncc_at(frame, tpl, x, y);
            if s > best.0 {
                best = (s, x, y);
            }
            if max_x - x < step {
                break;
            }
            x += step;
        }
        if max_y - y < step {
            break;
        }
        y += step;
    }
    if step > 1 {
        let r = step - 1;
        let bx = best.1 as i64;
        let by = best.2 as i64;
        for dy in -(r as i64)..=(r as i64) {
            for dx in -(r as i64)..=(r as i64) {
                let nx = (bx + dx).clamp(rx as i64, max_x as i64) as u32;
                let ny = (by + dy).clamp(ry as i64, max_y as i64) as u32;
                let s = ncc_at(frame, tpl, nx, ny);
                if s > best.0 {
                    best = (s, nx, ny);
                }
            }
        }
    }
    Some(best)
}

fn ncc_ok(frame: &Frame, tpl: &RgbTpl, roi: [u32; 4], min: f64) -> bool {
    matches!(best_ncc(frame, tpl, roi, 2), Some((s, _, _)) if s >= min)
}

fn count_range(frame: &Frame, roi: [u32; 4], lo: [u8; 3], hi: [u8; 3]) -> u32 {
    let x0 = roi[0].min(frame.width);
    let y0 = roi[1].min(frame.height);
    let x1 = roi[0].saturating_add(roi[2]).min(frame.width);
    let y1 = roi[1].saturating_add(roi[3]).min(frame.height);
    let mut count = 0u32;
    for y in y0..y1 {
        for x in x0..x1 {
            let p = ((y * frame.width + x) * 4) as usize;
            let (r, g, b) = (frame.bgra[p + 2], frame.bgra[p + 1], frame.bgra[p]);
            if (lo[0]..=hi[0]).contains(&r)
                && (lo[1]..=hi[1]).contains(&g)
                && (lo[2]..=hi[2]).contains(&b)
            {
                count += 1;
            }
        }
    }
    count
}

fn yellow_fill(frame: &Frame) -> u32 {
    count_range(frame, CLAIM_FILL_ROI, YELLOW_FILL.0, YELLOW_FILL.1)
}

fn orange_fill(frame: &Frame) -> u32 {
    count_range(frame, WORK_FILL_ROI, ORANGE_FILL.0, ORANGE_FILL.1)
}

fn submit_orange(frame: &Frame) -> u32 {
    count_range(frame, PANEL_SUBMIT_FILL_ROI, ORANGE_FILL.0, ORANGE_FILL.1)
}

fn count_green_stripe(frame: &Frame, roi: [u32; 4]) -> u32 {
    count_range(frame, roi, GREEN_STRIPE.0, GREEN_STRIPE.1)
}

fn page_ready(frame: &Frame, tpls: &Templates) -> bool {
    ncc_ok(frame, &tpls.title, TITLE_ROI, TPL_NCC)
        && ncc_ok(frame, &tpls.nav_back, NAV_BACK_ROI, TPL_NCC)
}

fn claim_corners(frame: &Frame, tpls: &Templates) -> bool {
    ncc_ok(frame, &tpls.btn_claim_left, CLAIM_LEFT_ROI, BUTTON_CORNER)
        && ncc_ok(frame, &tpls.btn_claim_right, CLAIM_RIGHT_ROI, BUTTON_CORNER)
}

fn work_corners(frame: &Frame, tpls: &Templates) -> bool {
    ncc_ok(frame, &tpls.btn_work_left, WORK_LEFT_ROI, BUTTON_CORNER)
        && ncc_ok(frame, &tpls.btn_work_right, WORK_RIGHT_ROI, BUTTON_CORNER)
}

fn claim_ready(frame: &Frame, tpls: &Templates) -> bool {
    claim_corners(frame, tpls) && yellow_fill(frame) >= CLAIM_MIN_YELLOW
}

fn work_ready(frame: &Frame, tpls: &Templates) -> bool {
    work_corners(frame, tpls) && orange_fill(frame) >= WORK_MIN_ORANGE
}

fn panel_open(frame: &Frame, tpls: &Templates) -> bool {
    ncc_ok(frame, &tpls.confirm_cancel, PANEL_CANCEL_ROI, PANEL_PART)
        && ncc_ok(frame, &tpls.confirm_header, PANEL_HEADER_ROI, PANEL_PART)
        && ncc_ok(frame, &tpls.confirm_tick, PANEL_TICK_ROI, PANEL_PART)
        && ncc_ok(
            frame,
            &tpls.confirm_submit_left,
            PANEL_SUBMIT_LEFT_ROI,
            PANEL_PART,
        )
        && ncc_ok(
            frame,
            &tpls.confirm_submit_right,
            PANEL_SUBMIT_RIGHT_ROI,
            PANEL_PART,
        )
        && submit_orange(frame) >= SUBMIT_MIN_ORANGE
}

fn reward_popup(frame: &Frame, _tpls: &Templates) -> bool {
    count_green_stripe(frame, POPUP_TOP_STRIPE_ROI) >= POPUP_STRIPE_MIN_GREEN
        && count_green_stripe(frame, POPUP_BOTTOM_STRIPE_ROI) >= POPUP_STRIPE_MIN_GREEN
}

/// 按钮两端模板命中、但填色不可用：通常是被压暗的弹窗 / 遮罩盖住页面。
fn buttons_obscured(frame: &Frame, tpls: &Templates) -> bool {
    let claim = claim_corners(frame, tpls);
    let work = work_corners(frame, tpls);
    (claim || work) && !claim_ready(frame, tpls) && !work_ready(frame, tpls)
}

fn page_normal(frame: &Frame, tpls: &Templates) -> bool {
    page_ready(frame, tpls)
        && !panel_open(frame, tpls)
        && !reward_popup(frame, tpls)
        && !buttons_obscured(frame, tpls)
}

/// 大厅判定用打工入口图标本身（不依赖市集按钮）：市集按钮带红点提醒时
/// `login::lobby_ready` 的整块 RMS 会超过阈值，但打工入口模板匹配仍然稳定。
fn frame_lobby_ready(shot: &Shot, tpls: &Templates) -> bool {
    matches!(best_ncc(&shot.img, &tpls.lobby_work, LOBBY_WORK_ROI, 2), Some((s, _, _)) if s >= TPL_NCC)
}

fn wait_for<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    timeout_ms: u64,
    mut pred: impl FnMut(&Shot) -> bool,
) -> Result<Option<Shot>, String> {
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        let shot = capture_shot(adb, device)?;
        if pred(&shot) {
            return Ok(Some(shot));
        }
        if Instant::now() >= deadline {
            return Ok(None);
        }
        sleep_ms(250);
    }
}

// ---------------------------------------------------------------------------
// 流程
// ---------------------------------------------------------------------------

/// 确认当前处于稳定的打工页面：必要时关闭残留弹窗或取消残留面板、从大厅进入打工页。
fn establish_work_page<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    tpls: &Templates,
    notes: &mut Vec<String>,
) -> Result<Shot, String> {
    let mut shot = capture_shot(adb, device)?;
    let mut entry_tapped_at: Option<Instant> = None;
    let initial_deadline = Instant::now() + Duration::from_millis(2000);
    loop {
        if reward_popup(&shot.img, tpls) {
            tap_base(
                adb,
                device,
                shot.raw_w,
                shot.raw_h,
                POPUP_CLOSE_TAP.0,
                POPUP_CLOSE_TAP.1,
            )?;
            let closed = wait_for(adb, device, 6000, |s| {
                !reward_popup(&s.img, tpls) && page_ready(&s.img, tpls)
            })?;
            match closed {
                Some(next) => {
                    shot = next;
                    notes.push("已关闭残留的奖励弹窗。".into());
                    continue;
                }
                None => return Err("打工页面残留的奖励弹窗未能关闭，无法开始领取与打工。".into()),
            }
        }
        if panel_open(&shot.img, tpls) {
            tap_base(
                adb,
                device,
                shot.raw_w,
                shot.raw_h,
                PANEL_CANCEL_TAP.0,
                PANEL_CANCEL_TAP.1,
            )?;
            let closed = wait_for(adb, device, 4000, |s| !panel_open(&s.img, tpls))?;
            match closed {
                Some(next) => {
                    shot = next;
                    notes.push("已取消残留的一键打工确认面板。".into());
                    continue;
                }
                None => return Err("打工页面残留的确认面板未能关闭，无法继续。".into()),
            }
        }
        if page_normal(&shot.img, tpls) {
            return Ok(shot);
        }
        if entry_tapped_at.is_none() && frame_lobby_ready(&shot, tpls) {
            {
                let Some((score, x, y)) = best_ncc(&shot.img, &tpls.lobby_work, LOBBY_WORK_ROI, 2)
                else {
                    return Err(
                        "当前在游戏大厅，但未识别到打工入口；请确认游戏版本与画面后重试。".into(),
                    );
                };
                if score < TPL_NCC {
                    return Err(
                        "当前在游戏大厅，但未识别到打工入口；请确认游戏版本与画面后重试。".into(),
                    );
                }
                let bx = x + tpls.lobby_work.w / 2;
                let by = y + tpls.lobby_work.h / 2;
                tap_base(adb, device, shot.raw_w, shot.raw_h, bx, by)?;
                entry_tapped_at = Some(Instant::now());
                sleep_ms(400);
                shot = capture_shot(adb, device)?;
                continue;
            }
        }
        let deadline = entry_tapped_at
            .map(|t| t + Duration::from_millis(8000))
            .unwrap_or(initial_deadline);
        if Instant::now() >= deadline {
            return Err(if entry_tapped_at.is_some() {
                if frame_lobby_ready(&shot, tpls) {
                    "已点击大厅的打工入口，但游戏仍停留在游戏大厅；请确认模拟器能正常进入打工页面后重试。"
                        .into()
                } else {
                    "已点击大厅的打工入口，但未检测到打工页面；请确认模拟器仍停留在游戏大厅后重试。"
                        .into()
                }
            } else {
                "当前画面既不是打工页面也不是游戏大厅（或页面仍被未识别的弹窗遮挡）：请先完成登录或手动打开打工页面后重试。".into()
            });
        }
        sleep_ms(250);
        shot = capture_shot(adb, device)?;
    }
}

fn return_to_lobby<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    shot: &Shot,
    tpls: &Templates,
    notes: &mut Vec<String>,
) {
    let back = best_ncc(&shot.img, &tpls.nav_back, NAV_BACK_ROI, 1);
    match back {
        Some((score, x, y)) if score >= PANEL_PART => {
            let bx = x + tpls.nav_back.w / 2;
            let by = y + tpls.nav_back.h / 2;
            if tap_base(adb, device, shot.raw_w, shot.raw_h, bx, by).is_ok() {
                let deadline = Instant::now() + Duration::from_millis(8000);
                let mut returned = false;
                while Instant::now() < deadline {
                    if let Ok(s) = capture_shot(adb, device) {
                        if frame_lobby_ready(&s, tpls) {
                            returned = true;
                            break;
                        }
                    }
                    sleep_ms(250);
                }
                if !returned {
                    notes.push(
                        "已点击打工页面的返回按钮，但未确认回到游戏大厅，请人工核对。".into(),
                    );
                }
            } else {
                notes.push("点击打工页面的返回按钮失败，请手动返回游戏大厅。".into());
            }
        }
        _ => notes.push("未找到打工页面的返回按钮，请手动返回游戏大厅。".into()),
    }
}

/// 从游戏大厅（或已在打工页）执行一轮：先一键领取，再一键打工，最后返回大厅。
pub fn run<T: Transport>(adb: &Adb<T>, device: &Device) -> Result<WorkOutcome, String> {
    let started = Instant::now();
    let tpls = templates()?;
    let mut notes: Vec<String> = Vec::new();
    let mut claim_actions = 0u32;
    let mut work_actions = 0u32;

    let mut shot = establish_work_page(adb, device, tpls, &mut notes)?;

    // 1) 先识别并执行「一键领取」。
    if claim_ready(&shot.img, tpls) {
        claim_actions = 1;
        tap_base(
            adb,
            device,
            shot.raw_w,
            shot.raw_h,
            CLAIM_TAP.0,
            CLAIM_TAP.1,
        )?;
        let popup = wait_for(adb, device, 5000, |s| reward_popup(&s.img, tpls))?;
        match popup {
            Some(popup_shot) => {
                tap_base(
                    adb,
                    device,
                    popup_shot.raw_w,
                    popup_shot.raw_h,
                    POPUP_CLOSE_TAP.0,
                    POPUP_CLOSE_TAP.1,
                )?;
                let closed = wait_for(adb, device, 6000, |s| {
                    !reward_popup(&s.img, tpls)
                        && page_ready(&s.img, tpls)
                        && !panel_open(&s.img, tpls)
                })?;
                if closed.is_none() {
                    return Err("已点击“一键领取”并出现奖励弹窗，但弹窗未能关闭或未回到打工页面；已停止，请人工核对。".into());
                }
                notes.push("已点击“一键领取”，奖励弹窗已出现并关闭。".into());
                let stable = wait_for(adb, device, 2000, |s| page_normal(&s.img, tpls))?;
                let Some(stable) = stable else {
                    return Err(
                        "关闭奖励弹窗后未能确认已回到稳定的打工页面；已停止，请人工核对。".into(),
                    );
                };
                shot = stable;
                if claim_ready(&shot.img, tpls) {
                    notes.push(
                        "关闭奖励弹窗后“一键领取”仍为可用状态，已完成任务可能尚未结算，请人工核对。".into(),
                    );
                }
            }
            None => {
                let check = capture_shot(adb, device)?;
                if page_normal(&check.img, tpls) && !claim_ready(&check.img, tpls) {
                    notes.push("已点击“一键领取”，未出现奖励弹窗，但按钮已转为不可用。".into());
                    shot = check;
                } else {
                    return Err("已点击“一键领取”，但未检测到奖励弹窗，无法确认领取结果；已停止，请人工核对。".into());
                }
            }
        }
    } else {
        notes.push("“一键领取”当前不可用，跳过领取。".into());
    }

    // 2) 再识别并执行「一键打工」。
    if work_ready(&shot.img, tpls) {
        tap_base(adb, device, shot.raw_w, shot.raw_h, WORK_TAP.0, WORK_TAP.1)?;
        let panel = wait_for(adb, device, 4000, |s| panel_open(&s.img, tpls))?;
        let Some(panel_shot) = panel else {
            return Err(
                "已点击“一键打工”，但未检测到确认面板，无法确认操作结果；已停止，请人工核对。"
                    .into(),
            );
        };
        work_actions = 1;
        tap_base(
            adb,
            device,
            panel_shot.raw_w,
            panel_shot.raw_h,
            PANEL_SUBMIT_TAP.0,
            PANEL_SUBMIT_TAP.1,
        )?;
        let closed = wait_for(adb, device, 6000, |s| {
            !panel_open(&s.img, tpls) && page_ready(&s.img, tpls) && !reward_popup(&s.img, tpls)
        })?;
        if closed.is_none() {
            return Err(
                "已点击确认“打工”，但未确认面板关闭并回到打工页面；已停止，请人工核对。".into(),
            );
        }
        let stable = wait_for(adb, device, 2000, |s| page_normal(&s.img, tpls))?;
        let Some(stable) = stable else {
            return Err(
                "提交“一键打工”后未能确认已回到稳定的打工页面；已停止，请人工核对。".into(),
            );
        };
        shot = stable;
        if work_ready(&shot.img, tpls) {
            notes.push(
                "已点击“一键打工”并确认提交，但“一键打工”按钮仍为可用状态，请人工核对。".into(),
            );
        } else {
            notes.push("已点击“一键打工”并确认提交，按钮已转为不可用。".into());
        }
    } else {
        notes.push("“一键打工”当前不可用，跳过打工。".into());
    }

    if claim_actions == 0 && work_actions == 0 {
        notes.push("“一键领取”与“一键打工”均不可用，未执行任何点击。".into());
    }

    return_to_lobby(adb, device, &shot, tpls, &mut notes);

    Ok(WorkOutcome {
        elapsed_ms: started.elapsed().as_millis(),
        claim_actions,
        work_actions,
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;

    const SERIAL: &str = "127.0.0.1:16384";
    const BACK_TAP: (u32, u32) = (29, 1213);
    const LOBBY_WORK_TAP: (u32, u32) = (989, 747);

    #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
    enum Mode {
        Lobby,
        Ready { claim: bool, work: bool },
        ClaimPopup,
        Panel,
        Running,
        StuckClaim,
        StuckPanel,
        Other,
    }

    struct Canvas {
        w: u32,
        h: u32,
        px: Vec<[u8; 3]>,
    }

    impl Canvas {
        fn new(w: u32, h: u32, bg: [u8; 3]) -> Self {
            Self {
                w,
                h,
                px: vec![bg; (w * h) as usize],
            }
        }

        fn set(&mut self, x: i64, y: i64, rgb: [u8; 3]) {
            if x >= 0 && y >= 0 && (x as u32) < self.w && (y as u32) < self.h {
                self.px[(y as u32 * self.w + x as u32) as usize] = rgb;
            }
        }

        fn rect(&mut self, x: u32, y: u32, w: u32, h: u32, rgb: [u8; 3]) {
            for yy in y..y.saturating_add(h) {
                for xx in x..x.saturating_add(w) {
                    self.set(xx as i64, yy as i64, rgb);
                }
            }
        }

        fn image(&self) -> Frame {
            let mut bgra = Vec::with_capacity(self.px.len() * 4);
            for [r, g, b] in &self.px {
                bgra.extend_from_slice(&[*b, *g, *r, 255]);
            }
            Frame {
                width: self.w,
                height: self.h,
                bgra,
            }
        }
    }

    fn blit_tpl(c: &mut Canvas, x: u32, y: u32, t: &RgbTpl) {
        for dy in 0..t.h {
            for dx in 0..t.w {
                let i = ((dy * t.w + dx) * 3) as usize;
                c.set(
                    (x + dx) as i64,
                    (y + dy) as i64,
                    [
                        t.rgb[i].round().clamp(0.0, 255.0) as u8,
                        t.rgb[i + 1].round().clamp(0.0, 255.0) as u8,
                        t.rgb[i + 2].round().clamp(0.0, 255.0) as u8,
                    ],
                );
            }
        }
    }

    fn page_canvas(t: &Templates) -> Canvas {
        let mut c = Canvas::new(PAGE_WIDTH, PAGE_HEIGHT, [18, 28, 22]);
        blit_tpl(&mut c, 19, 49, &t.title);
        blit_tpl(&mut c, 2, 1196, &t.nav_back);
        c
    }

    fn frame_ready(t: &Templates, claim: bool, work: bool) -> Frame {
        let mut c = page_canvas(t);
        if claim {
            c.rect(
                CLAIM_FILL_ROI[0],
                CLAIM_FILL_ROI[1],
                CLAIM_FILL_ROI[2],
                CLAIM_FILL_ROI[3],
                [255, 227, 70],
            );
            blit_tpl(&mut c, 374, 1186, &t.btn_claim_left);
            blit_tpl(&mut c, 501, 1186, &t.btn_claim_right);
        }
        if work {
            c.rect(
                WORK_FILL_ROI[0],
                WORK_FILL_ROI[1],
                WORK_FILL_ROI[2],
                WORK_FILL_ROI[3],
                [255, 129, 41],
            );
            blit_tpl(&mut c, 180, 1186, &t.btn_work_left);
            blit_tpl(&mut c, 310, 1186, &t.btn_work_right);
        }
        c.image()
    }

    fn frame_obscured(t: &Templates, claim: bool, work: bool) -> Frame {
        let mut c = page_canvas(t);
        if claim {
            c.rect(
                CLAIM_FILL_ROI[0],
                CLAIM_FILL_ROI[1],
                CLAIM_FILL_ROI[2],
                CLAIM_FILL_ROI[3],
                [90, 90, 86],
            );
            blit_tpl(&mut c, 374, 1186, &t.btn_claim_left);
            blit_tpl(&mut c, 501, 1186, &t.btn_claim_right);
        }
        if work {
            c.rect(
                WORK_FILL_ROI[0],
                WORK_FILL_ROI[1],
                WORK_FILL_ROI[2],
                WORK_FILL_ROI[3],
                [90, 90, 86],
            );
            blit_tpl(&mut c, 180, 1186, &t.btn_work_left);
            blit_tpl(&mut c, 310, 1186, &t.btn_work_right);
        }
        c.image()
    }

    fn frame_popup() -> Frame {
        let t = templates().unwrap();
        let mut c = page_canvas(t);
        c.rect(
            POPUP_TOP_STRIPE_ROI[0],
            POPUP_TOP_STRIPE_ROI[1],
            POPUP_TOP_STRIPE_ROI[2],
            POPUP_TOP_STRIPE_ROI[3],
            [24, 220, 160],
        );
        c.rect(
            POPUP_BOTTOM_STRIPE_ROI[0],
            POPUP_BOTTOM_STRIPE_ROI[1],
            POPUP_BOTTOM_STRIPE_ROI[2],
            POPUP_BOTTOM_STRIPE_ROI[3],
            [24, 220, 160],
        );
        c.image()
    }

    fn frame_panel() -> Frame {
        let t = templates().unwrap();
        let mut c = page_canvas(t);
        c.rect(183, 1011, 149, 48, [249, 239, 227]);
        blit_tpl(&mut c, 182, 1010, &t.confirm_cancel);
        blit_tpl(&mut c, 144, 137, &t.confirm_header);
        blit_tpl(&mut c, 116, 348, &t.confirm_tick);
        c.rect(
            PANEL_SUBMIT_FILL_ROI[0],
            PANEL_SUBMIT_FILL_ROI[1],
            PANEL_SUBMIT_FILL_ROI[2],
            PANEL_SUBMIT_FILL_ROI[3],
            [255, 129, 41],
        );
        blit_tpl(&mut c, 381, 1009, &t.confirm_submit_left);
        blit_tpl(&mut c, 508, 1010, &t.confirm_submit_right);
        c.image()
    }

    fn read_png_rgba(path: &std::path::Path) -> (u32, u32, Vec<[u8; 4]>) {
        let file = std::fs::File::open(path).unwrap();
        let mut dec = png::Decoder::new(std::io::BufReader::new(file));
        dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = dec.read_info().unwrap();
        let mut buf = vec![0u8; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buf).unwrap();
        let bytes = &buf[..info.buffer_size()];
        let mut px = Vec::with_capacity((info.width * info.height) as usize);
        match info.color_type {
            png::ColorType::Rgba => {
                for c in bytes.as_chunks::<4>().0 {
                    px.push(*c);
                }
            }
            png::ColorType::Rgb => {
                for c in bytes.as_chunks::<3>().0 {
                    px.push([c[0], c[1], c[2], 255]);
                }
            }
            other => panic!("unexpected png color type: {other:?}"),
        }
        (info.width, info.height, px)
    }

    fn lobby_raw(t: &Templates) -> Frame {
        let mut base = Canvas::new(PAGE_WIDTH, PAGE_HEIGHT, [40, 44, 42]);
        blit_tpl(&mut base, 628, 470, &t.lobby_work);
        let up = resize_frame_bilinear(&base.image(), 1080, 1920);
        let mut c = Canvas::new(1080, 1920, [50, 50, 50]);
        for (i, p) in up.bgra.as_chunks::<4>().0.iter().enumerate() {
            c.set(
                (i as u32 % 1080) as i64,
                (i as u32 / 1080) as i64,
                [p[2], p[1], p[0]],
            );
        }
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/login/lobby_market.png");
        let (w, h, px) = read_png_rgba(&path);
        assert_eq!((w, h), (220, 100));
        for y in 0..h {
            for x in 0..w {
                let p = px[(y * w + x) as usize];
                c.set(118 + x as i64, 1458 + y as i64, [p[0], p[1], p[2]]);
            }
        }
        c.image()
    }

    fn encode_frame(frame: &Frame) -> Vec<u8> {
        let mut rgba = Vec::with_capacity(frame.bgra.len());
        for p in frame.bgra.as_chunks::<4>().0 {
            rgba.extend_from_slice(&[p[2], p[1], p[0], 255]);
        }
        let mut cursor = std::io::Cursor::new(Vec::new());
        {
            let mut enc = png::Encoder::new(&mut cursor, frame.width, frame.height);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().unwrap().write_image_data(&rgba).unwrap();
        }
        cursor.into_inner()
    }

    struct SimState {
        mode: Mode,
        after_claim: Mode,
        after_cancel: Mode,
        after_submit: Mode,
        lobby_entry: Mode,
        taps: Vec<(u32, u32)>,
    }

    struct Shared {
        state: RefCell<SimState>,
        cache: RefCell<HashMap<Mode, Vec<u8>>>,
    }

    #[derive(Clone)]
    struct Fake(Rc<Shared>);

    fn sim(mode: Mode) -> (Fake, Rc<Shared>) {
        let shared = Rc::new(Shared {
            state: RefCell::new(SimState {
                mode,
                after_claim: Mode::Ready {
                    claim: false,
                    work: false,
                },
                after_cancel: Mode::Ready {
                    claim: false,
                    work: false,
                },
                after_submit: Mode::Running,
                lobby_entry: Mode::Ready {
                    claim: false,
                    work: false,
                },
                taps: Vec::new(),
            }),
            cache: RefCell::new(HashMap::new()),
        });
        (Fake(shared.clone()), shared)
    }

    impl Shared {
        fn frame(&self, mode: Mode) -> Frame {
            let t = templates().unwrap();
            match mode {
                Mode::Lobby => lobby_raw(t),
                Mode::Ready { claim, work } => frame_ready(t, claim, work),
                Mode::ClaimPopup => frame_popup(),
                Mode::Panel => frame_panel(),
                Mode::Running => frame_ready(t, false, false),
                Mode::StuckClaim => frame_ready(t, true, false),
                Mode::StuckPanel => frame_ready(t, false, true),
                Mode::Other => Canvas::new(PAGE_WIDTH, PAGE_HEIGHT, [20, 20, 20]).image(),
            }
        }

        fn screencap(&self) -> Vec<u8> {
            let mode = self.state.borrow().mode;
            if let Some(bytes) = self.cache.borrow().get(&mode) {
                return bytes.clone();
            }
            let bytes = encode_frame(&self.frame(mode));
            self.cache.borrow_mut().insert(mode, bytes.clone());
            bytes
        }

        fn tap(&self, x: u32, y: u32) {
            let mut st = self.state.borrow_mut();
            st.taps.push((x, y));
            let after_claim = st.after_claim;
            let after_cancel = st.after_cancel;
            let after_submit = st.after_submit;
            let lobby_entry = st.lobby_entry;
            st.mode = match st.mode {
                Mode::Ready { claim, work } => {
                    if claim && (x, y) == CLAIM_TAP {
                        Mode::ClaimPopup
                    } else if work && (x, y) == WORK_TAP {
                        Mode::Panel
                    } else if (x, y) == BACK_TAP {
                        Mode::Lobby
                    } else {
                        st.mode
                    }
                }
                Mode::ClaimPopup if (x, y) == POPUP_CLOSE_TAP => after_claim,
                Mode::Panel if (x, y) == PANEL_SUBMIT_TAP => after_submit,
                Mode::Panel if (x, y) == PANEL_CANCEL_TAP => after_cancel,
                Mode::Running if (x, y) == BACK_TAP => Mode::Lobby,
                Mode::Lobby if (x, y) == LOBBY_WORK_TAP => lobby_entry,
                other => other,
            };
        }
    }

    impl Transport for Fake {
        fn run(&self, args: &[&str]) -> Result<Vec<u8>, String> {
            match args {
                ["devices", "-l"] => Ok(
                    b"List of devices attached\n127.0.0.1:16384\tdevice model:Test transport_id:1\n"
                        .to_vec(),
                ),
                ["-s", SERIAL, "get-state"] => Ok(b"device".to_vec()),
                ["-s", SERIAL, "shell", "getprop", "ro.build.version.sdk"] => Ok(b"31".to_vec()),
                ["-s", SERIAL, "shell", "getprop", "ro.build.version.release"] => {
                    Ok(b"12".to_vec())
                }
                ["-s", SERIAL, "exec-out", "screencap", "-p"] => Ok(self.0.screencap()),
                ["-s", SERIAL, "shell", "input", "tap", x, y] => {
                    let x = x.parse::<u32>().map_err(|e| e.to_string())?;
                    let y = y.parse::<u32>().map_err(|e| e.to_string())?;
                    self.0.tap(x, y);
                    Ok(Vec::new())
                }
                other => Err(format!("unexpected adb command: {other:?}")),
            }
        }
    }

    fn test_device() -> Device {
        Device {
            serial: SERIAL.to_string(),
            state: "device".to_string(),
            model: "Test".to_string(),
            transport: "1".to_string(),
        }
    }

    fn has_note(notes: &[String], part: &str) -> bool {
        notes.iter().any(|n| n.contains(part))
    }

    #[test]
    fn page_predicates_distinguish_ready_obscured_panel_and_popup() {
        let t = templates().unwrap();
        let ready = capture_from(&frame_ready(t, true, true)).img;
        assert!(page_ready(&ready, t));
        assert!(claim_ready(&ready, t));
        assert!(work_ready(&ready, t));
        assert!(!panel_open(&ready, t));
        assert!(!reward_popup(&ready, t));
        assert!(!buttons_obscured(&ready, t));
        assert!(page_normal(&ready, t));

        let claim_only = capture_from(&frame_ready(t, true, false)).img;
        assert!(claim_ready(&claim_only, t));
        assert!(!work_ready(&claim_only, t));
        assert!(page_normal(&claim_only, t));

        let work_only = capture_from(&frame_ready(t, false, true)).img;
        assert!(!claim_ready(&work_only, t));
        assert!(work_ready(&work_only, t));
        assert!(page_normal(&work_only, t));

        let disabled = capture_from(&frame_ready(t, false, false)).img;
        assert!(page_normal(&disabled, t));
        assert!(!claim_ready(&disabled, t));
        assert!(!work_ready(&disabled, t));
        assert!(!buttons_obscured(&disabled, t));

        let obscured = capture_from(&frame_obscured(t, true, true)).img;
        assert!(page_ready(&obscured, t));
        assert!(claim_corners(&obscured, t));
        assert!(work_corners(&obscured, t));
        assert!(!claim_ready(&obscured, t));
        assert!(!work_ready(&obscured, t));
        assert!(buttons_obscured(&obscured, t));
        assert!(!page_normal(&obscured, t));

        let panel = capture_from(&frame_panel()).img;
        assert!(page_ready(&panel, t));
        assert!(panel_open(&panel, t));
        assert!(!claim_ready(&panel, t));
        assert!(!work_ready(&panel, t));
        assert!(!page_normal(&panel, t));

        let popup = capture_from(&frame_popup()).img;
        assert!(page_ready(&popup, t));
        assert!(reward_popup(&popup, t));
        assert!(!page_normal(&popup, t));

        let other = Canvas::new(PAGE_WIDTH, PAGE_HEIGHT, [20, 20, 20]).image();
        assert!(!page_ready(&other, t));
        assert!(!page_normal(&other, t));
    }

    #[test]
    fn lobby_frame_is_recognized_and_entry_icon_is_located() {
        let t = templates().unwrap();
        let raw = lobby_raw(t);
        let shot = Shot {
            raw_w: raw.width,
            raw_h: raw.height,
            img: to_canvas(&raw).unwrap(),
        };
        assert!(frame_lobby_ready(&shot, t));
        let (score, x, y) = best_ncc(&shot.img, &t.lobby_work, LOBBY_WORK_ROI, 2).unwrap();
        assert!(score >= TPL_NCC, "lobby work icon score {score}");
        assert_eq!((x, y), (628, 470));
        // 大厅判定只看打工入口图标：市集按钮不在（或被红点提醒改写）时仍应成立。
        let mut bare = Canvas::new(PAGE_WIDTH, PAGE_HEIGHT, [40, 44, 42]);
        blit_tpl(&mut bare, 628, 470, &t.lobby_work);
        let bare_shot = Shot {
            raw_w: PAGE_WIDTH,
            raw_h: PAGE_HEIGHT,
            img: bare.image(),
        };
        assert!(frame_lobby_ready(&bare_shot, t));
    }

    #[test]
    fn claims_then_works_and_returns_to_lobby() {
        let (fake, shared) = sim(Mode::Ready {
            claim: true,
            work: true,
        });
        // 离线版实测：关闭奖励弹窗后按钮仍可用，此时才轮到一键打工。
        shared.state.borrow_mut().after_claim = Mode::Ready {
            claim: true,
            work: true,
        };
        let adb = Adb(fake);
        let outcome = run(&adb, &test_device()).unwrap();
        let st = shared.state.borrow();
        assert_eq!(
            st.taps,
            vec![
                CLAIM_TAP,
                POPUP_CLOSE_TAP,
                WORK_TAP,
                PANEL_SUBMIT_TAP,
                BACK_TAP,
            ]
        );
        assert_eq!(st.mode, Mode::Lobby);
        assert_eq!(outcome.claim_actions, 1);
        assert_eq!(outcome.work_actions, 1);
        assert!(has_note(
            &outcome.notes,
            "已点击“一键领取”，奖励弹窗已出现并关闭。"
        ));
        assert!(has_note(
            &outcome.notes,
            "关闭奖励弹窗后“一键领取”仍为可用状态"
        ));
        assert!(has_note(
            &outcome.notes,
            "已点击“一键打工”并确认提交，按钮已转为不可用。"
        ));
        assert!(!has_note(&outcome.notes, "跳过"));
        assert!(!has_note(&outcome.notes, "未确认回到游戏大厅"));
    }

    #[test]
    fn claims_only_when_work_button_is_unavailable() {
        let (fake, shared) = sim(Mode::Ready {
            claim: true,
            work: false,
        });
        let adb = Adb(fake);
        let outcome = run(&adb, &test_device()).unwrap();
        let st = shared.state.borrow();
        assert_eq!(st.taps, vec![CLAIM_TAP, POPUP_CLOSE_TAP, BACK_TAP]);
        assert_eq!(st.mode, Mode::Lobby);
        assert_eq!(outcome.claim_actions, 1);
        assert_eq!(outcome.work_actions, 0);
        assert!(has_note(&outcome.notes, "“一键打工”当前不可用，跳过打工。"));
        assert!(!has_note(&outcome.notes, "仍为可用状态"));
    }

    #[test]
    fn works_only_when_claim_button_is_unavailable() {
        let (fake, shared) = sim(Mode::Ready {
            claim: false,
            work: true,
        });
        let adb = Adb(fake);
        let outcome = run(&adb, &test_device()).unwrap();
        let st = shared.state.borrow();
        assert_eq!(st.taps, vec![WORK_TAP, PANEL_SUBMIT_TAP, BACK_TAP]);
        assert_eq!(st.mode, Mode::Lobby);
        assert_eq!(outcome.claim_actions, 0);
        assert_eq!(outcome.work_actions, 1);
        assert!(has_note(&outcome.notes, "“一键领取”当前不可用，跳过领取。"));
    }

    #[test]
    fn does_nothing_when_both_buttons_are_unavailable() {
        let (fake, shared) = sim(Mode::Ready {
            claim: false,
            work: false,
        });
        let adb = Adb(fake);
        let outcome = run(&adb, &test_device()).unwrap();
        let st = shared.state.borrow();
        assert_eq!(st.taps, vec![BACK_TAP]);
        assert_eq!(st.mode, Mode::Lobby);
        assert_eq!(outcome.claim_actions, 0);
        assert_eq!(outcome.work_actions, 0);
        assert!(has_note(&outcome.notes, "均不可用，未执行任何点击。"));
    }

    #[test]
    fn enters_work_page_from_lobby_and_returns() {
        let (fake, shared) = sim(Mode::Lobby);
        let adb = Adb(fake);
        let outcome = run(&adb, &test_device()).unwrap();
        let st = shared.state.borrow();
        assert_eq!(st.taps, vec![LOBBY_WORK_TAP, BACK_TAP]);
        assert_eq!(st.mode, Mode::Lobby);
        assert_eq!(outcome.claim_actions, 0);
        assert_eq!(outcome.work_actions, 0);
    }

    #[test]
    fn closes_residual_popup_before_recognizing_page() {
        let (fake, shared) = sim(Mode::ClaimPopup);
        let adb = Adb(fake);
        let outcome = run(&adb, &test_device()).unwrap();
        let st = shared.state.borrow();
        assert_eq!(st.taps, vec![POPUP_CLOSE_TAP, BACK_TAP]);
        assert_eq!(st.mode, Mode::Lobby);
        assert!(has_note(&outcome.notes, "已关闭残留的奖励弹窗。"));
        assert_eq!(outcome.claim_actions, 0);
    }

    #[test]
    fn cancels_residual_confirm_panel_instead_of_submitting() {
        let (fake, shared) = sim(Mode::Panel);
        let adb = Adb(fake);
        let outcome = run(&adb, &test_device()).unwrap();
        let st = shared.state.borrow();
        assert_eq!(st.taps, vec![PANEL_CANCEL_TAP, BACK_TAP]);
        assert_eq!(st.mode, Mode::Lobby);
        assert!(has_note(&outcome.notes, "已取消残留的一键打工确认面板。"));
        assert_eq!(outcome.work_actions, 0);
    }

    #[test]
    fn stops_when_claim_shows_no_reward_popup() {
        let (fake, shared) = sim(Mode::StuckClaim);
        let adb = Adb(fake);
        let err = run(&adb, &test_device()).unwrap_err();
        let st = shared.state.borrow();
        assert_eq!(st.taps, vec![CLAIM_TAP]);
        assert!(err.contains("但未检测到奖励弹窗"), "{err}");
    }

    #[test]
    fn stops_when_work_tap_shows_no_confirm_panel() {
        let (fake, shared) = sim(Mode::StuckPanel);
        let adb = Adb(fake);
        let err = run(&adb, &test_device()).unwrap_err();
        let st = shared.state.borrow();
        assert_eq!(st.taps, vec![WORK_TAP]);
        assert!(err.contains("但未检测到确认面板"), "{err}");
    }

    #[test]
    fn rejects_unknown_screen_without_clicking() {
        let (fake, shared) = sim(Mode::Other);
        let adb = Adb(fake);
        let err = run(&adb, &test_device()).unwrap_err();
        let st = shared.state.borrow();
        assert!(st.taps.is_empty());
        assert!(err.contains("既不是打工页面也不是游戏大厅"), "{err}");
    }

    fn capture_from(frame: &Frame) -> Shot {
        Shot {
            raw_w: frame.width,
            raw_h: frame.height,
            img: to_canvas(frame).unwrap(),
        }
    }
}
