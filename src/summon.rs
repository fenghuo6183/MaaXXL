//! 每日召唤：常驻召唤每日一次免费单抽。
//!
//! 识别全部基于 720×1280 基准画面（16:9 模拟器画面等比缩小）。所有点击都在
//! 识别确认当前状态后执行：只点击明确显示 Free 标识的常驻召唤单抽按钮一次，
//! 之后按“揭示提示 → 结果页关闭 → 单抽恢复铃铛价格”逐段确认；不点击十连、
//! 不点击铃铛价格按钮，任何状态不明或与预期不符都立即停止，不重复提交。
//!
//! 布局与素材来源：模板与 ROI/阈值取自公开参考项目 Higanoneko/MAAXXL（MIT）
//! 的 16:9 实拍量取结果（assets/resource/base/pipeline/rewards/free_gacha.json），
//! 卡池/单抽/价格/返回等模板已与正式版 v1.7.3 1080×1920 真机截图交叉核对；
//! 本机没有 Free 免费态、揭示页与结果页的实拍，这三段判据按参考模板与合成帧
//! 覆盖，首次真实运行会留下逐条日志供核对。
use crate::adb::{Adb, Device, Frame, Transport};
use crate::login;
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

pub const PAGE_WIDTH: u32 = 720;
pub const PAGE_HEIGHT: u32 = 1280;
const POLL_MS: u64 = 250;
const ENTER_TIMEOUT_MS: u64 = 10_000;
const REVEAL_TIMEOUT_MS: u64 = 15_000;
const REVEAL_PENDING_TIMEOUT_MS: u64 = 20_000;
const RESULT_TIMEOUT_MS: u64 = 30_000;
const PAGE_RETURN_TIMEOUT_MS: u64 = 15_000;
const LOBBY_TIMEOUT_MS: u64 = 8_000;
/// 揭示页触摸提示（ColorMatch 区域 [232,1011,254,92] 的中心）。
const REVEAL_TAP: (u32, u32) = (359, 1057);
/// 结果页关闭条（ColorMatch 区域 [283,1188,153,46] 的中心）。
const RESULT_CLOSE_TAP: (u32, u32) = (359, 1211);

/// 一次召唤流程的结局。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SummonStatus {
    /// 本次执行了每日免费单抽 1 次，并确认结果页关闭、单抽恢复铃铛价格。
    Summoned,
    /// 单抽按钮显示铃铛价格（今日免费次数已用），本次未执行任何召唤。
    AlreadyUsed,
    /// 启动时停留在上次中断留下的揭示 / 结果画面：只收尾关闭并确认页面状态，未点击免费单抽。
    Resumed,
}

/// 一次召唤流程的结果汇总。
#[derive(Clone, Debug)]
pub struct SummonOutcome {
    pub status: SummonStatus,
    pub elapsed_ms: u128,
    pub free_taps: u32,
    pub reveal_taps: u32,
    pub close_taps: u32,
    pub notes: Vec<String>,
}

struct Shot {
    raw: Frame,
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
        .join("summon")
        .join(name);
    let data = std::fs::read(&path).map_err(|_| format!("缺少召唤素材：{name}"))?;
    let mut decoder = png::Decoder::new(&data[..]);
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|_| format!("召唤素材损坏：{name}"))?;
    let info = reader.info();
    let (w, h) = (info.width, info.height);
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 4_000_000 {
        return Err(format!("召唤素材尺寸异常：{name}"));
    }
    let mut buf = vec![0; reader.output_buffer_size()];
    let frame = reader
        .next_frame(&mut buf)
        .map_err(|_| format!("召唤素材损坏：{name}"))?;
    reader
        .finish()
        .map_err(|_| format!("召唤素材损坏：{name}"))?;
    let samples = frame.color_type.samples();
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for chunk in buf[..frame.buffer_size()].chunks_exact(samples) {
        match chunk {
            [v] => px.extend_from_slice(&[*v, *v, *v, 255]),
            [v, a] => px.extend_from_slice(&[*v, *v, *v, *a]),
            [r, g, b] => px.extend_from_slice(&[*r, *g, *b, 255]),
            [r, g, b, a] => px.extend_from_slice(&[*r, *g, *b, *a]),
            _ => return Err(format!("召唤素材格式不支持：{name}")),
        }
    }
    Ok(Rgba { w, h, px })
}

/// 去掉透明像素影响的 RGB 模板（透明部分按黑底合成，与参考实现的判据一致）。
#[derive(Clone)]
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
    info: RgbTpl,
    pool: RgbTpl,
    single: RgbTpl,
    ticket: RgbTpl,
    free: RgbTpl,
    door: RgbTpl,
    wood: RgbTpl,
    ten: RgbTpl,
    ten_light: RgbTpl,
    close_edge: RgbTpl,
    drink: RgbTpl,
    nav_back: RgbTpl,
}

fn rgb_template(t: &Rgba) -> RgbTpl {
    RgbTpl::from_rgba(t)
}

fn load_templates() -> Result<Templates, String> {
    Ok(Templates {
        title: rgb_template(&load_rgba("gacha_title.png")?),
        info: rgb_template(&load_rgba("gacha_info.png")?),
        pool: rgb_template(&load_rgba("gacha_pool.png")?),
        single: rgb_template(&load_rgba("gacha_single.png")?),
        ticket: rgb_template(&load_rgba("gacha_ticket.png")?),
        free: rgb_template(&load_rgba("gache_free.png")?),
        door: rgb_template(&load_rgba("gacha_door.png")?),
        wood: rgb_template(&load_rgba("gacha_wood.png")?),
        ten: rgb_template(&load_rgba("gacha_ten.png")?),
        ten_light: rgb_template(&load_rgba("gacha_ten_light.png")?),
        close_edge: rgb_template(&load_rgba("gacha_close_edge.png")?),
        drink: rgb_template(&load_rgba("drink.png")?),
        nav_back: rgb_template(&load_rgba("nav_back.png")?),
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
// 缩放与坐标
// ---------------------------------------------------------------------------

fn resize_frame_area(src: &Frame, dw: u32, dh: u32) -> Frame {
    let sx = src.width as f64 / dw as f64;
    let sy = src.height as f64 / dh as f64;
    let mut out = vec![0u8; (dw * dh * 4) as usize];
    for dy in 0..dh {
        let y0 = dy as f64 * sy;
        let y1 = ((dy + 1) as f64 * sy).min(src.height as f64);
        let iy0 = y0.floor() as u32;
        let iy1 = (y1.ceil() as u32).min(src.height);
        for dx in 0..dw {
            let x0 = dx as f64 * sx;
            let x1 = ((dx + 1) as f64 * sx).min(src.width as f64);
            let ix0 = x0.floor() as u32;
            let ix1 = (x1.ceil() as u32).min(src.width);
            let mut acc = [0.0f64; 4];
            let mut wsum = 0.0f64;
            for y in iy0..iy1 {
                let wy = (y as f64 + 1.0).min(y1) - (y as f64).max(y0);
                if wy <= 0.0 {
                    continue;
                }
                for x in ix0..ix1 {
                    let wx = (x as f64 + 1.0).min(x1) - (x as f64).max(x0);
                    if wx <= 0.0 {
                        continue;
                    }
                    let wgt = wx * wy;
                    let p = ((y * src.width + x) * 4) as usize;
                    for c in 0..4 {
                        acc[c] += src.bgra[p + c] as f64 * wgt;
                    }
                    wsum += wgt;
                }
            }
            let o = ((dy * dw + dx) * 4) as usize;
            if wsum > 0.0 {
                for c in 0..4 {
                    out[o + c] = (acc[c] / wsum).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
    Frame {
        width: dw,
        height: dh,
        bgra: out,
    }
}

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
        return Err("截图尺寸异常，无法识别召唤页面。".into());
    }
    let ratio = raw.height as f64 / raw.width as f64;
    let target = 16.0 / 9.0;
    if (ratio - target).abs() > 0.03 {
        return Err(format!(
            "当前画面为 {}×{}，召唤流程仅支持 16:9 画面（如 1080×1920 或 720×1280）。",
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
        raw,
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
// 匹配算法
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

/// 在 ROI 内搜索模板的最佳 NCC 匹配。`roi = [x, y, w, h]`；step > 1 时先粗扫再在最佳点附近细扫。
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

fn ncc_hit(frame: &Frame, tpl: &RgbTpl, roi: [u32; 4], threshold: f64) -> Option<(u32, u32)> {
    best_ncc(frame, tpl, roi, 2)
        .filter(|(score, _, _)| *score >= threshold)
        .map(|(_, x, y)| (x, y))
}

fn count_rgb(frame: &Frame, roi: [u32; 4], lower: [u8; 3], upper: [u8; 3]) -> u32 {
    let x0 = roi[0].min(frame.width);
    let y0 = roi[1].min(frame.height);
    let x1 = roi[0].saturating_add(roi[2]).min(frame.width);
    let y1 = roi[1].saturating_add(roi[3]).min(frame.height);
    let mut count = 0u32;
    for y in y0..y1 {
        for x in x0..x1 {
            let p = ((y * frame.width + x) * 4) as usize;
            let (r, g, b) = (frame.bgra[p + 2], frame.bgra[p + 1], frame.bgra[p]);
            if (lower[0]..=upper[0]).contains(&r)
                && (lower[1]..=upper[1]).contains(&g)
                && (lower[2]..=upper[2]).contains(&b)
            {
                count += 1;
            }
        }
    }
    count
}

// ---------------------------------------------------------------------------
// 页面判据
// ---------------------------------------------------------------------------

const ROI_TITLE: [u32; 4] = [0, 32, 85, 100];
const ROI_INFO: [u32; 4] = [624, 146, 80, 84];
const ROI_POOL: [u32; 4] = [260, 1012, 180, 148];
const ROI_SINGLE: [u32; 4] = [106, 875, 71, 95];
const ROI_TICKET: [u32; 4] = [247, 903, 90, 42];
const ROI_FREE: [u32; 4] = [235, 889, 116, 68];
const ROI_DOOR: [u32; 4] = [51, 353, 124, 138];
const ROI_WOOD: [u32; 4] = [252, 83, 207, 169];
const ROI_REVEAL_GLOW: [u32; 4] = [232, 1011, 254, 92];
const ROI_RESULT_ONE: [u32; 4] = [247, 1110, 90, 42];
const ROI_RESULT_TEN: [u32; 4] = [508, 1105, 100, 52];
const ROI_CLOSE_EDGE: [u32; 4] = [274, 1179, 47, 65];
const ROI_CLOSE_FILL: [u32; 4] = [283, 1188, 153, 46];
const ROI_DRINK: [u32; 4] = [554, 1137, 101, 108];
const ROI_NAV_BACK: [u32; 4] = [0, 1174, 87, 76];

const TH_TITLE: f64 = 0.92;
const TH_INFO: f64 = 0.92;
const TH_NAV_BACK: f64 = 0.92;
const TH_POOL: f64 = 0.93;
const TH_SINGLE: f64 = 0.94;
const TH_TICKET: f64 = 0.94;
const TH_FREE: f64 = 0.93;
const TH_DOOR: f64 = 0.94;
const TH_WOOD: f64 = 0.94;
const TH_RESULT: f64 = 0.94;
const TH_CLOSE_EDGE: f64 = 0.94;
const TH_DRINK: f64 = 0.92;
const MIN_REVEAL_GLOW: u32 = 4500;
const MIN_CLOSE_FILL: u32 = 5800;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scene {
    Lobby,
    GachaFree,
    GachaPaid,
    RevealPending,
    Reveal,
    Result,
    Unknown,
}

fn page_ready(frame: &Frame, tpls: &Templates) -> bool {
    ncc_hit(frame, &tpls.title, ROI_TITLE, TH_TITLE).is_some()
        && ncc_hit(frame, &tpls.info, ROI_INFO, TH_INFO).is_some()
        && ncc_hit(frame, &tpls.nav_back, ROI_NAV_BACK, TH_NAV_BACK).is_some()
}

/// 传入已确认是召唤页的画面。仅当常驻召唤卡池被选中且单抽按钮的 Free / 铃铛价格
/// 明确二选一时才给出可操作状态，其余一律视为状态不明。
fn page_state(frame: &Frame, tpls: &Templates) -> Scene {
    if ncc_hit(frame, &tpls.pool, ROI_POOL, TH_POOL).is_none() {
        return Scene::Unknown;
    }
    if ncc_hit(frame, &tpls.single, ROI_SINGLE, TH_SINGLE).is_none() {
        return Scene::Unknown;
    }
    let free = ncc_hit(frame, &tpls.free, ROI_FREE, TH_FREE).is_some();
    let ticket = ncc_hit(frame, &tpls.ticket, ROI_TICKET, TH_TICKET).is_some();
    match (free, ticket) {
        (true, false) => Scene::GachaFree,
        (false, true) => Scene::GachaPaid,
        _ => Scene::Unknown,
    }
}

fn page_unknown_reason(frame: &Frame, tpls: &Templates) -> &'static str {
    if ncc_hit(frame, &tpls.pool, ROI_POOL, TH_POOL).is_none() {
        return "当前未选中常驻召唤卡池（未识别到常驻召唤卡），请先在游戏内切换到常驻召唤。";
    }
    if ncc_hit(frame, &tpls.single, ROI_SINGLE, TH_SINGLE).is_none() {
        return "未能定位常驻召唤的单抽按钮图标。";
    }
    let free = ncc_hit(frame, &tpls.free, ROI_FREE, TH_FREE).is_some();
    let ticket = ncc_hit(frame, &tpls.ticket, ROI_TICKET, TH_TICKET).is_some();
    if free && ticket {
        return "常驻召唤单抽按钮同时匹配到免费标识与铃铛价格，状态矛盾。";
    }
    "常驻召唤单抽按钮状态无法确认（既未识别到 Free 免费标识，也未识别到铃铛价格）。"
}

fn reveal_door_wood(frame: &Frame, tpls: &Templates) -> bool {
    ncc_hit(frame, &tpls.door, ROI_DOOR, TH_DOOR).is_some()
        && ncc_hit(frame, &tpls.wood, ROI_WOOD, TH_WOOD).is_some()
}

fn reveal_glow(frame: &Frame) -> bool {
    count_rgb(frame, ROI_REVEAL_GLOW, [160, 0, 170], [255, 166, 255]) >= MIN_REVEAL_GLOW
}

fn result_ready(frame: &Frame, tpls: &Templates) -> bool {
    let one = ncc_hit(frame, &tpls.ticket, ROI_RESULT_ONE, TH_RESULT).is_some();
    let ten = ncc_hit(frame, &tpls.ten, ROI_RESULT_TEN, TH_RESULT).is_some()
        || ncc_hit(frame, &tpls.ten_light, ROI_RESULT_TEN, TH_RESULT).is_some();
    let edge = ncc_hit(frame, &tpls.close_edge, ROI_CLOSE_EDGE, TH_CLOSE_EDGE).is_some();
    let fill = count_rgb(frame, ROI_CLOSE_FILL, [225, 215, 203], [255, 249, 238]) >= MIN_CLOSE_FILL;
    (one || ten) && edge && fill
}

fn frame_lobby_ready(shot: &Shot) -> bool {
    if shot.raw.width == 1080 && shot.raw.height == 1920 {
        login::lobby_ready(&shot.raw)
    } else {
        let up = resize_frame_bilinear(&shot.raw, 1080, 1920);
        login::lobby_ready(&up)
    }
}

fn scene_of(shot: &Shot, tpls: &Templates) -> Scene {
    let frame = &shot.img;
    if reveal_door_wood(frame, tpls) {
        return if reveal_glow(frame) {
            Scene::Reveal
        } else {
            Scene::RevealPending
        };
    }
    if result_ready(frame, tpls) {
        return Scene::Result;
    }
    if page_ready(frame, tpls) {
        return page_state(frame, tpls);
    }
    if frame_lobby_ready(shot) {
        return Scene::Lobby;
    }
    Scene::Unknown
}

// ---------------------------------------------------------------------------
// 等待与动作
// ---------------------------------------------------------------------------

fn wait_scene<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    timeout_ms: u64,
    tpls: &Templates,
    mut accept: impl FnMut(Scene) -> bool,
) -> Result<Option<(Shot, Scene)>, String> {
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        let shot = capture_shot(adb, device)?;
        let scene = scene_of(&shot, tpls);
        if accept(scene) {
            return Ok(Some((shot, scene)));
        }
        if Instant::now() >= deadline {
            return Ok(None);
        }
        sleep_ms(POLL_MS);
    }
}

fn wait_page<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    timeout_ms: u64,
    tpls: &Templates,
) -> Result<Option<Shot>, String> {
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        let shot = capture_shot(adb, device)?;
        if page_ready(&shot.img, tpls) {
            return Ok(Some(shot));
        }
        if Instant::now() >= deadline {
            return Ok(None);
        }
        sleep_ms(POLL_MS);
    }
}

fn enter_gacha<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    shot: &Shot,
    tpls: &Templates,
) -> Result<Shot, String> {
    let Some((x, y)) = ncc_hit(&shot.img, &tpls.drink, ROI_DRINK, TH_DRINK) else {
        return Err(
            "已识别到游戏大厅，但未找到召唤入口（入口图标识别失败）；已停止，未进行召唤。".into(),
        );
    };
    tap_base(
        adb,
        device,
        shot.raw_w,
        shot.raw_h,
        x + tpls.drink.w / 2,
        y + tpls.drink.h / 2,
    )?;
    let Some((next, _)) = wait_scene(adb, device, ENTER_TIMEOUT_MS, tpls, |s| {
        !matches!(s, Scene::Lobby | Scene::Unknown)
    })?
    else {
        return Err(
            "已点击召唤入口，但未检测到召唤页面；请确认模拟器仍停留在游戏大厅后重试。".into(),
        );
    };
    Ok(next)
}

/// 从游戏大厅或召唤页面执行每日常驻召唤免费单抽，最后尽力返回大厅。
pub fn run<T: Transport>(adb: &Adb<T>, device: &Device) -> Result<SummonOutcome, String> {
    let started = Instant::now();
    let tpls = templates()?;
    let mut outcome = SummonOutcome {
        status: SummonStatus::AlreadyUsed,
        elapsed_ms: 0,
        free_taps: 0,
        reveal_taps: 0,
        close_taps: 0,
        notes: Vec::new(),
    };
    let mut shot = capture_shot(adb, device)?;
    let mut scene = scene_of(&shot, tpls);
    if scene == Scene::Lobby {
        shot = enter_gacha(adb, device, &shot, tpls)?;
        scene = scene_of(&shot, tpls);
    }
    let mut summon_clicked = false;
    let mut reveal_clicked = false;
    let mut close_clicked = false;
    loop {
        match scene {
            Scene::Lobby => {
                return Err(
                    "召唤流程尚未确认完成，画面却返回了游戏大厅；已停止，请人工核对召唤结果。"
                        .into(),
                );
            }
            Scene::GachaFree => {
                if summon_clicked {
                    return Err(
                        "执行过免费单抽后单抽按钮仍显示免费；为避免重复消耗已停止，请人工核对。"
                            .into(),
                    );
                }
                let Some((x, y)) = ncc_hit(&shot.img, &tpls.free, ROI_FREE, TH_FREE) else {
                    return Err("未能定位常驻召唤的免费单抽按钮；已停止，未进行召唤。".into());
                };
                tap_base(
                    adb,
                    device,
                    shot.raw_w,
                    shot.raw_h,
                    x + tpls.free.w / 2,
                    y + tpls.free.h / 2,
                )?;
                summon_clicked = true;
                outcome.free_taps += 1;
                let Some((next, next_scene)) =
                    wait_scene(adb, device, REVEAL_TIMEOUT_MS, tpls, |s| {
                        matches!(s, Scene::RevealPending | Scene::Reveal | Scene::Result)
                    })?
                else {
                    return Err("已点击免费单抽，但未出现召唤揭示或结果画面，无法确认召唤结果；已停止且未重复点击，请人工核对。".into());
                };
                shot = next;
                scene = next_scene;
            }
            Scene::RevealPending => {
                let Some((next, next_scene)) =
                    wait_scene(adb, device, REVEAL_PENDING_TIMEOUT_MS, tpls, |s| {
                        matches!(s, Scene::Reveal | Scene::Result)
                    })?
                else {
                    return Err(
                        "召唤揭示画面已出现，但未等到可点击的发光提示；已停止等待，请人工核对。"
                            .into(),
                    );
                };
                shot = next;
                scene = next_scene;
            }
            Scene::Reveal => {
                if reveal_clicked {
                    return Err("已点击过召唤揭示提示，但画面仍未进入结果页；已停止且未重复点击，请人工核对。".into());
                }
                tap_base(
                    adb,
                    device,
                    shot.raw_w,
                    shot.raw_h,
                    REVEAL_TAP.0,
                    REVEAL_TAP.1,
                )?;
                reveal_clicked = true;
                outcome.reveal_taps += 1;
                let Some((next, _)) =
                    wait_scene(adb, device, RESULT_TIMEOUT_MS, tpls, |s| s == Scene::Result)?
                else {
                    return Err("已点击召唤揭示提示，但未出现可关闭的召唤结果画面；已停止等待，请人工核对。".into());
                };
                shot = next;
                scene = Scene::Result;
            }
            Scene::Result => {
                if close_clicked {
                    return Err(
                        "已关闭过召唤结果，但画面仍未返回召唤页面；已停止，请人工核对。".into(),
                    );
                }
                tap_base(
                    adb,
                    device,
                    shot.raw_w,
                    shot.raw_h,
                    RESULT_CLOSE_TAP.0,
                    RESULT_CLOSE_TAP.1,
                )?;
                close_clicked = true;
                outcome.close_taps += 1;
                let Some(next) = wait_page(adb, device, PAGE_RETURN_TIMEOUT_MS, tpls)? else {
                    return Err(
                        "已关闭召唤结果，但未能确认返回召唤页面；已停止，请人工核对召唤结果。"
                            .into(),
                    );
                };
                shot = next;
                scene = scene_of(&shot, tpls);
                if scene == Scene::GachaFree && summon_clicked {
                    return Err("关闭召唤结果后单抽按钮仍显示免费，无法确认免费次数是否已消耗；已停止且未再次点击，请人工核对。".into());
                }
            }
            Scene::GachaPaid => {
                outcome.status = if summon_clicked {
                    SummonStatus::Summoned
                } else if reveal_clicked || close_clicked {
                    SummonStatus::Resumed
                } else {
                    SummonStatus::AlreadyUsed
                };
                break;
            }
            Scene::Unknown => {
                if summon_clicked || reveal_clicked || close_clicked {
                    if page_ready(&shot.img, tpls) {
                        return Err(format!(
                            "已确认回到召唤页面，但{}；已停止，请人工核对召唤结果。",
                            page_unknown_reason(&shot.img, tpls)
                        ));
                    }
                    return Err("召唤流程进行后画面状态无法确认（未识别到召唤页面、揭示或结果页面）；已停止后续操作，请人工核对。".into());
                }
                return Err(if page_ready(&shot.img, tpls) {
                    format!(
                        "{}已停止，未进行召唤。",
                        page_unknown_reason(&shot.img, tpls)
                    )
                } else {
                    "当前画面既不是召唤页面也不是游戏大厅：请先完成登录或手动打开召唤页面。".into()
                });
            }
        }
    }
    outcome.notes.push(match outcome.status {
        SummonStatus::Summoned => {
            "已执行常驻召唤每日免费单抽 1 次，结果画面已关闭，并确认单抽按钮恢复铃铛价格。".into()
        }
        SummonStatus::AlreadyUsed => {
            "常驻召唤单抽按钮显示铃铛价格（今日免费次数已用），本次未进行召唤。".into()
        }
        SummonStatus::Resumed => {
            "已收尾上次中断留下的召唤揭示或结果画面，并确认单抽按钮为铃铛价格；本次未消耗新的召唤次数。".into()
        }
    });
    // 尽力返回游戏大厅；找不到返回按钮不视为流程失败，只记录提示。
    match ncc_hit(&shot.img, &tpls.nav_back, ROI_NAV_BACK, TH_NAV_BACK) {
        Some((x, y)) => {
            let bx = x + tpls.nav_back.w / 2;
            let by = y + tpls.nav_back.h / 2;
            if tap_base(adb, device, shot.raw_w, shot.raw_h, bx, by).is_ok() {
                let deadline = Instant::now() + Duration::from_millis(LOBBY_TIMEOUT_MS);
                let mut returned = false;
                while Instant::now() < deadline {
                    if let Ok(s) = capture_shot(adb, device) {
                        if frame_lobby_ready(&s) {
                            returned = true;
                            break;
                        }
                    }
                    sleep_ms(POLL_MS);
                }
                if !returned {
                    outcome
                        .notes
                        .push("已点击召唤页面返回按钮，但未确认回到游戏大厅，请人工核对。".into());
                }
            } else {
                outcome
                    .notes
                    .push("点击召唤页面返回按钮失败，请手动返回游戏大厅。".into());
            }
        }
        None => {
            outcome
                .notes
                .push("未找到召唤页面的返回按钮，请手动返回游戏大厅。".into());
        }
    }
    outcome.elapsed_ms = started.elapsed().as_millis();
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;

    const SERIAL: &str = "127.0.0.1:16384";

    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    enum PriceState {
        Free,
        Paid,
        NoPrice,
        NotPool,
    }

    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    enum ResultKind {
        One,
        TenDark,
        TenLight,
    }

    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    enum Mode {
        Lobby,
        Page(PriceState),
        Reveal { pending_frames: u32 },
        Result(ResultKind),
        Other,
    }

    #[derive(Clone, Copy)]
    struct SimConfig {
        reveal_pending_frames: u32,
        result_kind: ResultKind,
        enter_to: PriceState,
        after_close: PriceState,
    }

    impl Default for SimConfig {
        fn default() -> Self {
            Self {
                reveal_pending_frames: 0,
                result_kind: ResultKind::One,
                enter_to: PriceState::Free,
                after_close: PriceState::Paid,
            }
        }
    }

    struct SimState {
        cfg: SimConfig,
        mode: Mode,
        taps: Vec<(u32, u32)>,
    }

    struct Shared {
        state: RefCell<SimState>,
        cache: RefCell<HashMap<String, Vec<u8>>>,
    }

    #[derive(Clone)]
    struct Fake(Rc<Shared>);

    fn sim(mode: Mode, cfg: SimConfig) -> (Fake, Rc<Shared>) {
        let shared = Rc::new(Shared {
            state: RefCell::new(SimState {
                cfg,
                mode,
                taps: Vec::new(),
            }),
            cache: RefCell::new(HashMap::new()),
        });
        (Fake(shared.clone()), shared)
    }

    struct Canvas {
        w: u32,
        h: u32,
        px: Vec<[u8; 3]>,
    }

    impl Canvas {
        fn new(w: u32, h: u32, c: [u8; 3]) -> Self {
            Canvas {
                w,
                h,
                px: vec![c; (w * h) as usize],
            }
        }

        fn set(&mut self, x: i64, y: i64, c: [u8; 3]) {
            if x >= 0 && y >= 0 && (x as u32) < self.w && (y as u32) < self.h {
                self.px[(y as u32 * self.w + x as u32) as usize] = c;
            }
        }

        fn rect(&mut self, x: u32, y: u32, w: u32, h: u32, c: [u8; 3]) {
            for dy in 0..h {
                for dx in 0..w {
                    self.set((x + dx) as i64, (y + dy) as i64, c);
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

    fn round_u8(v: f32) -> u8 {
        v.round().clamp(0.0, 255.0) as u8
    }

    fn blit_rgb(c: &mut Canvas, x: u32, y: u32, t: &RgbTpl) {
        for dy in 0..t.h {
            for dx in 0..t.w {
                let i = ((dy * t.w + dx) * 3) as usize;
                c.set(
                    (x + dx) as i64,
                    (y + dy) as i64,
                    [
                        round_u8(t.rgb[i]),
                        round_u8(t.rgb[i + 1]),
                        round_u8(t.rgb[i + 2]),
                    ],
                );
            }
        }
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

    fn read_rgba(path: &std::path::Path) -> (u32, u32, Vec<[u8; 4]>) {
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
            png::ColorType::Grayscale => {
                for &v in bytes {
                    px.push([v, v, v, 255]);
                }
            }
            png::ColorType::GrayscaleAlpha => {
                for c in bytes.as_chunks::<2>().0 {
                    px.push([c[0], c[0], c[0], c[1]]);
                }
            }
            other => panic!("unexpected png color type: {other:?}"),
        }
        (info.width, info.height, px)
    }

    fn lobby_frame() -> Frame {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/login/lobby_market.png");
        let (w, h, px) = read_rgba(&path);
        assert_eq!((w, h), (220, 100));
        let mut c = Canvas::new(1080, 1920, [50, 50, 50]);
        for y in 0..h {
            for x in 0..w {
                let p = px[(y * w + x) as usize];
                c.set(118 + x as i64, 1458 + y as i64, [p[0], p[1], p[2]]);
            }
        }
        let drink = load_rgba("drink.png").unwrap();
        for dy in 0..107u32 {
            for dx in 0..92u32 {
                let sx = dx * drink.w / 92;
                let sy = dy * drink.h / 107;
                let p = ((sy * drink.w + sx) * 4) as usize;
                c.set(
                    860 + dx as i64,
                    1736 + dy as i64,
                    [drink.px[p], drink.px[p + 1], drink.px[p + 2]],
                );
            }
        }
        c.image()
    }

    fn page_frame(kind: PriceState) -> Frame {
        let t = templates().unwrap();
        let mut c = Canvas::new(PAGE_WIDTH, PAGE_HEIGHT, [45, 40, 60]);
        blit_rgb(&mut c, 8, 49, &t.title);
        blit_rgb(&mut c, 637, 162, &t.info);
        blit_rgb(&mut c, 10, 1195, &t.nav_back);
        if kind != PriceState::NotPool {
            blit_rgb(&mut c, 329, 1048, &t.pool);
        }
        blit_rgb(&mut c, 115, 888, &t.single);
        match kind {
            PriceState::Free => blit_rgb(&mut c, 250, 905, &t.free),
            PriceState::Paid => blit_rgb(&mut c, 255, 909, &t.ticket),
            PriceState::NoPrice | PriceState::NotPool => {}
        }
        c.image()
    }

    fn reveal_frame(glowing: bool) -> Frame {
        let t = templates().unwrap();
        let mut c = Canvas::new(PAGE_WIDTH, PAGE_HEIGHT, [30, 20, 50]);
        blit_rgb(&mut c, 60, 365, &t.door);
        blit_rgb(&mut c, 260, 160, &t.wood);
        if glowing {
            c.rect(232, 1011, 254, 92, [200, 60, 220]);
        }
        c.image()
    }

    fn result_frame(kind: ResultKind) -> Frame {
        let t = templates().unwrap();
        let mut c = Canvas::new(PAGE_WIDTH, PAGE_HEIGHT, [25, 20, 35]);
        match kind {
            ResultKind::One => blit_rgb(&mut c, 255, 1110, &t.ticket),
            ResultKind::TenDark => blit_rgb(&mut c, 514, 1116, &t.ten),
            ResultKind::TenLight => blit_rgb(&mut c, 514, 1116, &t.ten_light),
        }
        c.rect(283, 1188, 153, 46, [240, 230, 220]);
        blit_rgb(&mut c, 275, 1180, &t.close_edge);
        c.image()
    }

    fn other_frame() -> Frame {
        Canvas::new(PAGE_WIDTH, PAGE_HEIGHT, [20, 20, 25]).image()
    }

    impl Shared {
        fn frame_for(&self, mode: Mode) -> Frame {
            match mode {
                Mode::Lobby => lobby_frame(),
                Mode::Page(k) => page_frame(k),
                Mode::Reveal { pending_frames } => reveal_frame(pending_frames == 0),
                Mode::Result(k) => result_frame(k),
                Mode::Other => other_frame(),
            }
        }

        fn screencap(&self) -> Vec<u8> {
            let (mode, key) = {
                let st = self.state.borrow();
                let mode = st.mode;
                let key = match mode {
                    Mode::Lobby => "lobby".to_string(),
                    Mode::Page(k) => format!("page-{k:?}"),
                    Mode::Reveal { pending_frames } => format!("reveal-{pending_frames}"),
                    Mode::Result(k) => format!("result-{k:?}"),
                    Mode::Other => "other".to_string(),
                };
                (mode, key)
            };
            if let Some(bytes) = self.cache.borrow().get(&key) {
                return bytes.clone();
            }
            let frame = self.frame_for(mode);
            if let Mode::Reveal { pending_frames } = mode {
                if pending_frames > 0 {
                    self.state.borrow_mut().mode = Mode::Reveal {
                        pending_frames: pending_frames - 1,
                    };
                }
            }
            let bytes = encode_frame(&frame);
            self.cache.borrow_mut().insert(key, bytes.clone());
            bytes
        }

        fn tap(&self, x: u32, y: u32) {
            let mut st = self.state.borrow_mut();
            let mode = st.mode;
            let (rw, rh) = if matches!(mode, Mode::Lobby) {
                (1080.0, 1920.0)
            } else {
                (720.0, 1280.0)
            };
            let bx = (x as f64 * 720.0 / rw).round() as u32;
            let by = (y as f64 * 1280.0 / rh).round() as u32;
            st.taps.push((bx, by));
            match mode {
                Mode::Lobby => {
                    if (bx as i64 - 603).abs() <= 4 && (by as i64 - 1192).abs() <= 4 {
                        let next = st.cfg.enter_to;
                        st.mode = Mode::Page(next);
                    }
                }
                Mode::Page(PriceState::Free) => {
                    if (bx as i64 - 292).abs() <= 45 && (by as i64 - 923).abs() <= 24 {
                        let pending = st.cfg.reveal_pending_frames;
                        st.mode = Mode::Reveal {
                            pending_frames: pending,
                        };
                    } else if bx <= 75 && by >= 1190 {
                        st.mode = Mode::Lobby;
                    }
                }
                Mode::Page(_) => {
                    if bx <= 75 && by >= 1190 {
                        st.mode = Mode::Lobby;
                    }
                }
                Mode::Reveal { pending_frames } => {
                    if pending_frames == 0
                        && (bx as i64 - REVEAL_TAP.0 as i64).abs() <= 40
                        && (by as i64 - REVEAL_TAP.1 as i64).abs() <= 40
                    {
                        let kind = st.cfg.result_kind;
                        st.mode = Mode::Result(kind);
                    }
                }
                Mode::Result(_) => {
                    if (283..=436).contains(&bx) && (1188..=1234).contains(&by) {
                        let next = st.cfg.after_close;
                        st.mode = Mode::Page(next);
                    }
                }
                Mode::Other => {}
            }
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

    fn run_summon(mode: Mode, cfg: SimConfig) -> (Result<SummonOutcome, String>, Vec<(u32, u32)>) {
        let (fake, shared) = sim(mode, cfg);
        let adb = Adb(fake);
        let res = run(&adb, &test_device());
        let taps = shared.state.borrow().taps.clone();
        (res, taps)
    }

    #[test]
    fn scene_classification_matches_templates_and_thresholds() {
        let tpls = templates().unwrap();
        let page = |kind| {
            let shot = Shot {
                raw: page_frame(kind),
                img: page_frame(kind),
                raw_w: PAGE_WIDTH,
                raw_h: PAGE_HEIGHT,
            };
            scene_of(&shot, tpls)
        };
        assert_eq!(page(PriceState::Free), Scene::GachaFree);
        assert_eq!(page(PriceState::Paid), Scene::GachaPaid);
        assert_eq!(page(PriceState::NoPrice), Scene::Unknown);
        assert_eq!(page(PriceState::NotPool), Scene::Unknown);
        let reveal = |glowing| {
            let shot = Shot {
                raw: reveal_frame(glowing),
                img: reveal_frame(glowing),
                raw_w: PAGE_WIDTH,
                raw_h: PAGE_HEIGHT,
            };
            scene_of(&shot, tpls)
        };
        assert_eq!(reveal(false), Scene::RevealPending);
        assert_eq!(reveal(true), Scene::Reveal);
        for kind in [ResultKind::One, ResultKind::TenDark, ResultKind::TenLight] {
            let shot = Shot {
                raw: result_frame(kind),
                img: result_frame(kind),
                raw_w: PAGE_WIDTH,
                raw_h: PAGE_HEIGHT,
            };
            assert_eq!(scene_of(&shot, tpls), Scene::Result, "{kind:?}");
        }
        let other = other_frame();
        let shot = Shot {
            raw: other.clone(),
            img: other,
            raw_w: PAGE_WIDTH,
            raw_h: PAGE_HEIGHT,
        };
        assert_eq!(scene_of(&shot, tpls), Scene::Unknown);
        let lobby = lobby_frame();
        let shot = Shot {
            raw: lobby.clone(),
            img: to_canvas(&lobby).unwrap(),
            raw_w: 1080,
            raw_h: 1920,
        };
        assert_eq!(scene_of(&shot, tpls), Scene::Lobby);
    }

    #[test]
    fn free_summon_from_lobby_runs_once_and_returns_to_lobby() {
        let cfg = SimConfig {
            reveal_pending_frames: 1,
            ..SimConfig::default()
        };
        let (res, taps) = run_summon(Mode::Lobby, cfg);
        let outcome = res.unwrap();
        assert_eq!(outcome.status, SummonStatus::Summoned);
        assert_eq!(outcome.free_taps, 1);
        assert_eq!(outcome.reveal_taps, 1);
        assert_eq!(outcome.close_taps, 1);
        assert_eq!(taps.len(), 5);
        assert!(
            (taps[0].0 as i64 - 603).abs() <= 6 && (taps[0].1 as i64 - 1192).abs() <= 6,
            "entry tap: {:?}",
            taps[0]
        );
        assert_eq!(
            &taps[1..],
            &[(292, 923), (359, 1057), (359, 1211), (37, 1212)]
        );
        assert_eq!(outcome.notes.len(), 1);
        assert!(outcome.notes[0].contains("已执行常驻召唤每日免费单抽 1 次"));
    }

    #[test]
    fn free_summon_with_ten_light_result_and_no_pending_reveal() {
        let cfg = SimConfig {
            result_kind: ResultKind::TenLight,
            ..SimConfig::default()
        };
        let (res, taps) = run_summon(Mode::Page(PriceState::Free), cfg);
        let outcome = res.unwrap();
        assert_eq!(outcome.status, SummonStatus::Summoned);
        assert_eq!(outcome.free_taps, 1);
        assert_eq!(outcome.reveal_taps, 1);
        assert_eq!(outcome.close_taps, 1);
        assert_eq!(taps, vec![(292, 923), (359, 1057), (359, 1211), (37, 1212)]);
    }

    #[test]
    fn paid_page_reports_already_used_without_summoning() {
        let (res, taps) = run_summon(Mode::Page(PriceState::Paid), SimConfig::default());
        let outcome = res.unwrap();
        assert_eq!(outcome.status, SummonStatus::AlreadyUsed);
        assert_eq!(outcome.free_taps, 0);
        assert_eq!(outcome.reveal_taps, 0);
        assert_eq!(outcome.close_taps, 0);
        assert_eq!(taps, vec![(37, 1212)]);
        assert!(outcome.notes[0].contains("本次未进行召唤"));
    }

    #[test]
    fn lobby_with_used_free_enters_and_stops_without_summoning() {
        let cfg = SimConfig {
            enter_to: PriceState::Paid,
            ..SimConfig::default()
        };
        let (res, taps) = run_summon(Mode::Lobby, cfg);
        let outcome = res.unwrap();
        assert_eq!(outcome.status, SummonStatus::AlreadyUsed);
        assert_eq!(taps.len(), 2);
        assert!(
            (taps[0].0 as i64 - 603).abs() <= 6 && (taps[0].1 as i64 - 1192).abs() <= 6,
            "entry tap: {:?}",
            taps[0]
        );
        assert_eq!(taps[1], (37, 1212));
    }

    #[test]
    fn resume_from_reveal_finishes_without_free_tap() {
        let (res, taps) = run_summon(Mode::Reveal { pending_frames: 0 }, SimConfig::default());
        let outcome = res.unwrap();
        assert_eq!(outcome.status, SummonStatus::Resumed);
        assert_eq!(outcome.free_taps, 0);
        assert_eq!(outcome.reveal_taps, 1);
        assert_eq!(outcome.close_taps, 1);
        assert_eq!(taps, vec![(359, 1057), (359, 1211), (37, 1212)]);
        assert!(outcome.notes[0].contains("上次中断"));
    }

    #[test]
    fn resume_from_result_closes_without_reveal_or_free_tap() {
        let (res, taps) = run_summon(Mode::Result(ResultKind::One), SimConfig::default());
        let outcome = res.unwrap();
        assert_eq!(outcome.status, SummonStatus::Resumed);
        assert_eq!(outcome.free_taps, 0);
        assert_eq!(outcome.reveal_taps, 0);
        assert_eq!(outcome.close_taps, 1);
        assert_eq!(taps, vec![(359, 1211), (37, 1212)]);
    }

    #[test]
    fn pool_not_selected_stops_without_taps() {
        let (res, taps) = run_summon(Mode::Page(PriceState::NotPool), SimConfig::default());
        let err = res.unwrap_err();
        assert!(err.contains("未选中常驻召唤卡池"), "{err}");
        assert!(taps.is_empty());
    }

    #[test]
    fn unclear_price_stops_without_taps() {
        let (res, taps) = run_summon(Mode::Page(PriceState::NoPrice), SimConfig::default());
        let err = res.unwrap_err();
        assert!(err.contains("单抽按钮状态无法确认"), "{err}");
        assert!(taps.is_empty());
    }

    #[test]
    fn unknown_screen_stops_without_taps() {
        let (res, taps) = run_summon(Mode::Other, SimConfig::default());
        let err = res.unwrap_err();
        assert!(err.contains("既不是召唤页面也不是游戏大厅"), "{err}");
        assert!(taps.is_empty());
    }

    #[test]
    fn still_free_after_close_stops_without_second_free_tap() {
        let cfg = SimConfig {
            after_close: PriceState::Free,
            ..SimConfig::default()
        };
        let (res, taps) = run_summon(Mode::Page(PriceState::Free), cfg);
        let err = res.unwrap_err();
        assert!(err.contains("仍显示免费"), "{err}");
        assert_eq!(taps, vec![(292, 923), (359, 1057), (359, 1211)]);
        let free_taps = taps
            .iter()
            .filter(|(x, y)| (*x as i64 - 292).abs() <= 45 && (*y as i64 - 923).abs() <= 24)
            .count();
        assert_eq!(free_taps, 1);
    }
}
