//! 公会：从大厅进入公会，确认进入公会时自动弹出的每日签到收据（只关闭收据，
//! 不消耗任何资源），再到公会任务页领取达标档位的「一键领取」，最后返回游戏大厅。
//!
//! 识别基于 720×1280 基准画面（16:9 模拟器画面等比缩小）。流程：
//! 1. 从游戏大厅按旗帜模板进入公会，已确认不支持入口的离线构建直接跳过；
//! 2. 若出现公会每日签到收据（暗底靶心、人数、币种、确认键与黄色填色齐全），
//!    只点击一次确认键关闭收据；不进入许愿池、不捐献、不聊天、不公会战；
//! 3. 在公会大厅点击任务入口（靶心图标），核对公会任务页（公会标识、重置时钟、
//!    底部公会页签亮紫、返回与主页按钮）后判定「一键领取」：
//!    - 两端金色角标 + 黄色填色：点击一次，等待并关闭奖励弹窗，复核转为灰色；
//!    - 两端灰色角标且无黄色填色：暂无达标档位或今日已领取，跳过；
//!    - 其它状态：报错且不点击；
//! 4. 点击公会任务页右下角主页按钮返回游戏大厅（返回失败只记录提示）。
//!
//! 模板块来自 Higanoneko-MAAXXL（MIT）按当前版本画面（2026-12-27/28 截图，
//! 720×1280 基准）裁剪的模板，详见 docs/GUILD.md。
use crate::adb::{Adb, Device, Frame, Transport};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

pub const PAGE_WIDTH: u32 = 720;
pub const PAGE_HEIGHT: u32 = 1280;

/// 大厅打工入口图标（大厅判定）的最低 NCC。
const TPL_NCC: f64 = 0.90;
/// 大厅公会入口图标的最低 NCC（与参考项目 GuildHomeFlag 一致）。
const ENTRY_NCC: f64 = 0.92;
/// 公会大厅 / 签到收据 / 公会任务页各部件的最低 NCC（参考项目 0.92–0.94，取 0.92）。
const PART_NCC: f64 = 0.92;
/// 一键领取按钮两端角标的最低 NCC（参考项目 0.94）。
const CORNER_NCC: f64 = 0.94;
/// 签到收据确认键黄色填色的最少像素数。
const SIGN_MIN_YELLOW: u32 = 4600;
/// 公会任务「一键领取」黄色填色的最少像素数。
const CLAIM_MIN_YELLOW: u32 = 4600;
/// 公会任务页底部公会页签亮紫填色的最少像素数。
const CHECKIN_TAB_MIN: u32 = 26000;
/// 奖励弹窗两条绿色斜纹带各自的最少像素数（沿用打工模块 720 基准阈值）。
const POPUP_STRIPE_MIN_GREEN: u32 = 2800;

const TITLE_ROI: [u32; 4] = [0, 32, 85, 100];
const NAV_BACK_ROI: [u32; 4] = [0, 1174, 87, 76];
const NAV_HOME_ROI: [u32; 4] = [640, 1174, 80, 76];
/// 大厅判定用打工入口图标所在区域（与打工模块一致）。
const LOBBY_WORK_ROI: [u32; 4] = [590, 420, 130, 150];
/// 大厅公会入口（旗帜图标）搜索区域，允许模板在 ROI 内偏移。
const GUILD_ENTRY_ROI: [u32; 4] = [75, 1030, 91, 91];
const RESET_ROI: [u32; 4] = [484, 1028, 65, 68];
const CHECKIN_TAB_ROI: [u32; 4] = [0, 1108, 720, 48];
const LOBBY_TARGET_ROI: [u32; 4] = [453, 245, 124, 103];
const LOBBY_GEAR_ROI: [u32; 4] = [634, 81, 77, 79];
const SIGN_TARGET_ROI: [u32; 4] = [453, 245, 124, 103];
const SIGN_PEOPLE_ROI: [u32; 4] = [145, 501, 51, 57];
/// 三件与四件签到收据的币位不同，ROI 覆盖两种位置。
const SIGN_COIN_ROI: [u32; 4] = [175, 637, 123, 76];
const SIGN_BUTTON_ROI: [u32; 4] = [274, 788, 47, 68];
const SIGN_FILL_ROI: [u32; 4] = [283, 799, 153, 46];
const CLAIM_LEFT_ROI: [u32; 4] = [270, 1178, 50, 67];
const CLAIM_RIGHT_ROI: [u32; 4] = [400, 1178, 50, 67];
const CLAIM_FILL_ROI: [u32; 4] = [283, 1188, 153, 46];
const POPUP_TOP_STRIPE_ROI: [u32; 4] = [0, 484, 720, 16];
const POPUP_BOTTOM_STRIPE_ROI: [u32; 4] = [0, 784, 720, 16];

const YELLOW_FILL: ([u8; 3], [u8; 3]) = ([233, 205, 50], [255, 239, 85]);
const CHECKIN_TAB_MAGENTA: ([u8; 3], [u8; 3]) = ([190, 0, 208], [216, 15, 237]);
const GREEN_STRIPE: ([u8; 3], [u8; 3]) = ([0, 162, 100], [48, 248, 224]);

/// 点击点（720×1280 基准坐标）：签到收据确认键填色中心、公会任务
/// 「一键领取」填色中心、奖励弹窗空白处（与参考项目 QuestCloseReward 一致）。
const SIGN_CONFIRM_TAP: (u32, u32) = (359, 822);
const CLAIM_TAP: (u32, u32) = (359, 1211);
const POPUP_CLOSE_TAP: (u32, u32) = (362, 901);

const WAIT_ENTRY_MS: u64 = 8000;
const WAIT_TARGET_MS: u64 = 8000;
const WAIT_SIGN_MS: u64 = 6000;
const WAIT_POPUP_MS: u64 = 5000;
const WAIT_CLOSE_MS: u64 = 6000;
const WAIT_RETURN_MS: u64 = 8000;
const POLL_MS: u64 = 250;

/// 一轮公会的执行结果。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GuildOutcome {
    pub elapsed_ms: u128,
    /// 点击公会每日签到收据确认键的次数（确认收据记 1，未出现或未点击记 0）。
    pub sign_actions: u32,
    /// 点击公会任务「一键领取」的次数（已点击记 1，跳过记 0）。
    pub claim_actions: u32,
    /// 当前版本不支持公会入口，或点击后未进入公会大厅（未加入公会、停在推荐/搜索/申请页，或离线版入口不可用/无响应）时记录原因；此时未执行任何加入、申请、创建或领取动作，后续任务继续执行。
    pub skipped_reason: Option<String>,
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

fn load_rgba(name: &str, data: &[u8]) -> Result<Rgba, String> {
    let mut decoder = png::Decoder::new(data);
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|_| format!("公会素材损坏：{name}"))?;
    let info = reader.info();
    let (w, h) = (info.width, info.height);
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 4_000_000 {
        return Err(format!("公会素材尺寸异常：{name}"));
    }
    let mut buf = vec![0; reader.output_buffer_size()];
    let frame = reader
        .next_frame(&mut buf)
        .map_err(|_| format!("公会素材损坏：{name}"))?;
    reader
        .finish()
        .map_err(|_| format!("公会素材损坏：{name}"))?;
    let samples = frame.color_type.samples();
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for chunk in buf[..frame.buffer_size()].chunks_exact(samples) {
        match chunk {
            [v] => px.extend_from_slice(&[*v, *v, *v, 255]),
            [v, a] => px.extend_from_slice(&[*v, *v, *v, *a]),
            [r, g, b] => px.extend_from_slice(&[*r, *g, *b, 255]),
            [r, g, b, a] => px.extend_from_slice(&[*r, *g, *b, *a]),
            _ => return Err(format!("公会素材格式不支持：{name}")),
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
    lobby_work: RgbTpl,
    entry: RgbTpl,
    lobby_target: RgbTpl,
    gear: RgbTpl,
    title: RgbTpl,
    reset: RgbTpl,
    sign_target: RgbTpl,
    sign_people: RgbTpl,
    sign_coin: RgbTpl,
    sign_button: RgbTpl,
    claim_gold_left: RgbTpl,
    claim_gold_right: RgbTpl,
    claim_gray_left: RgbTpl,
    claim_gray_right: RgbTpl,
    nav_back: RgbTpl,
    nav_home: RgbTpl,
}

fn load_templates() -> Result<Templates, String> {
    // 公会流程随单文件程序分发，运行时不应依赖构建机器上的源码目录。
    macro_rules! template {
        ($name:literal) => {
            RgbTpl::from_rgba(&load_rgba(
                $name,
                include_bytes!(concat!("../assets/guild/", $name)),
            )?)
        };
    }
    Ok(Templates {
        lobby_work: template!("lobby_work.png"),
        entry: template!("home_flag.png"),
        lobby_target: template!("target.png"),
        gear: template!("gear.png"),
        title: template!("title.png"),
        reset: template!("reset.png"),
        sign_target: template!("sign_target.png"),
        sign_people: template!("sign_people.png"),
        sign_coin: template!("sign_coin.png"),
        sign_button: template!("sign_button.png"),
        claim_gold_left: template!("claim_gold_left.png"),
        claim_gold_right: template!("claim_gold_right.png"),
        claim_gray_left: template!("claim_gray_left.png"),
        claim_gray_right: template!("claim_gray_right.png"),
        nav_back: template!("nav_back.png"),
        nav_home: template!("nav_home.png"),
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
        return Err("截图尺寸异常，无法识别公会页面。".into());
    }
    let ratio = raw.height as f64 / raw.width as f64;
    let target = 16.0 / 9.0;
    if (ratio - target).abs() > 0.03 {
        return Err(format!(
            "当前画面为 {}×{}，公会流程仅支持 16:9 画面（如 1080×1920 或 720×1280）。",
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

fn yellow_fill(frame: &Frame, roi: [u32; 4]) -> u32 {
    count_range(frame, roi, YELLOW_FILL.0, YELLOW_FILL.1)
}

fn page_title(frame: &Frame, tpls: &Templates) -> bool {
    ncc_ok(frame, &tpls.title, TITLE_ROI, PART_NCC)
}

fn checkin_tab_lit(frame: &Frame) -> bool {
    count_range(
        frame,
        CHECKIN_TAB_ROI,
        CHECKIN_TAB_MAGENTA.0,
        CHECKIN_TAB_MAGENTA.1,
    ) >= CHECKIN_TAB_MIN
}

/// 大厅判定用打工入口图标本身（与打工模块一致，不依赖市集按钮的状态）。
fn frame_lobby_ready(shot: &Shot, tpls: &Templates) -> bool {
    matches!(best_ncc(&shot.img, &tpls.lobby_work, LOBBY_WORK_ROI, 2), Some((s, _, _)) if s >= TPL_NCC)
}

/// 公会大厅：亮态靶心（任务入口）+ 齿轮 + 返回按钮。
fn guild_lobby(frame: &Frame, tpls: &Templates) -> bool {
    ncc_ok(frame, &tpls.lobby_target, LOBBY_TARGET_ROI, PART_NCC)
        && ncc_ok(frame, &tpls.gear, LOBBY_GEAR_ROI, PART_NCC)
        && ncc_ok(frame, &tpls.nav_back, NAV_BACK_ROI, PART_NCC)
}

/// 签到收据：暗底靶心、人数、币种、确认键模板与黄色填色齐全才成立。
fn sign_receipt(frame: &Frame, tpls: &Templates) -> bool {
    ncc_ok(frame, &tpls.sign_target, SIGN_TARGET_ROI, PART_NCC)
        && ncc_ok(frame, &tpls.sign_people, SIGN_PEOPLE_ROI, PART_NCC)
        && ncc_ok(frame, &tpls.sign_coin, SIGN_COIN_ROI, PART_NCC)
        && ncc_ok(frame, &tpls.sign_button, SIGN_BUTTON_ROI, PART_NCC)
        && yellow_fill(frame, SIGN_FILL_ROI) >= SIGN_MIN_YELLOW
}

/// 公会任务页：公会标识、重置时钟、底部公会页签亮紫、返回与主页按钮齐全。
fn guild_quests_page(frame: &Frame, tpls: &Templates) -> bool {
    page_title(frame, tpls)
        && ncc_ok(frame, &tpls.reset, RESET_ROI, PART_NCC)
        && checkin_tab_lit(frame)
        && ncc_ok(frame, &tpls.nav_back, NAV_BACK_ROI, PART_NCC)
        && ncc_ok(frame, &tpls.nav_home, NAV_HOME_ROI, PART_NCC)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ClaimState {
    /// 金色角标 + 黄色填色：可点击一次「一键领取」。
    Ready,
    /// 灰色角标且无黄色填色：暂无达标档位或今日已领取。
    Empty,
    /// 其余组合（含被遮罩压暗、版式变化）：不点击，报错。
    Unknown,
}

/// 判定公会任务页「一键领取」状态：金色/灰色角标与黄色填色必须自洽。
fn claim_state(frame: &Frame, tpls: &Templates) -> ClaimState {
    let gold = ncc_ok(frame, &tpls.claim_gold_left, CLAIM_LEFT_ROI, CORNER_NCC)
        && ncc_ok(frame, &tpls.claim_gold_right, CLAIM_RIGHT_ROI, CORNER_NCC);
    let gray = ncc_ok(frame, &tpls.claim_gray_left, CLAIM_LEFT_ROI, CORNER_NCC)
        && ncc_ok(frame, &tpls.claim_gray_right, CLAIM_RIGHT_ROI, CORNER_NCC);
    let fill = yellow_fill(frame, CLAIM_FILL_ROI) >= CLAIM_MIN_YELLOW;
    match (gold, gray, fill) {
        (true, false, true) => ClaimState::Ready,
        (false, true, false) => ClaimState::Empty,
        _ => ClaimState::Unknown,
    }
}

fn reward_popup(frame: &Frame) -> bool {
    let top = count_range(frame, POPUP_TOP_STRIPE_ROI, GREEN_STRIPE.0, GREEN_STRIPE.1);
    let bottom = count_range(
        frame,
        POPUP_BOTTOM_STRIPE_ROI,
        GREEN_STRIPE.0,
        GREEN_STRIPE.1,
    );
    top >= POPUP_STRIPE_MIN_GREEN && bottom >= POPUP_STRIPE_MIN_GREEN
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
        sleep_ms(POLL_MS);
    }
}

// ---------------------------------------------------------------------------
// 流程
// ---------------------------------------------------------------------------

/// 点击大厅公会入口后的结果：进入可执行的公会页面，或明确跳过（不加入/不申请/不创建）。
enum GuildEntry {
    Page(Shot),
    Skipped(String),
}

fn entry_skip_reason(still_in_lobby: bool) -> &'static str {
    if still_in_lobby {
        "点击大厅的公会入口后游戏仍停留在游戏大厅：当前账号可能未加入公会，或离线版公会入口不可用/无响应。未执行加入、申请、创建或任何领取操作，已跳过公会任务；请先在游戏中加入公会（或确认公会页面能正常打开）后再重试。"
    } else {
        "点击大厅的公会入口后未进入公会大厅：当前账号可能未加入公会（停留在推荐/搜索/申请页面），或公会页面未被识别/仍被弹窗遮挡。未执行加入、申请、创建或任何领取操作，已跳过公会任务；请人工核对公会页面后再试。"
    }
}

fn tap_template_center<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    shot: &Shot,
    tpl: &RgbTpl,
    roi: [u32; 4],
    min_score: f64,
    missing: &str,
) -> Result<(), String> {
    let Some((score, x, y)) = best_ncc(&shot.img, tpl, roi, 2) else {
        return Err(missing.to_string());
    };
    if score < min_score {
        return Err(missing.to_string());
    }
    let bx = x + tpl.w / 2;
    let by = y + tpl.h / 2;
    tap_base(adb, device, shot.raw_w, shot.raw_h, bx, by)
}

/// 确认当前处于稳定的公会任务页（或公会大厅）：必要时关闭残留奖励弹窗、
/// 确认签到收据、从游戏大厅点击公会入口、从公会大厅点击任务入口。
fn establish_guild_page<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    tpls: &Templates,
    notes: &mut Vec<String>,
    sign_actions: &mut u32,
) -> Result<GuildEntry, String> {
    let mut shot = capture_shot(adb, device)?;
    let mut entry_tapped_at: Option<Instant> = None;
    let mut target_tapped_at: Option<Instant> = None;
    let initial_deadline = Instant::now() + Duration::from_millis(2500);
    let mut residual_popup_closed = false;
    loop {
        if reward_popup(&shot.img) {
            if residual_popup_closed {
                return Err("公会页面残留的奖励弹窗未能关闭，无法继续。".into());
            }
            tap_base(
                adb,
                device,
                shot.raw_w,
                shot.raw_h,
                POPUP_CLOSE_TAP.0,
                POPUP_CLOSE_TAP.1,
            )?;
            let closed = wait_for(adb, device, WAIT_CLOSE_MS, |s| !reward_popup(&s.img))?;
            match closed {
                Some(next) => {
                    shot = next;
                    residual_popup_closed = true;
                    notes.push("已关闭残留的奖励弹窗。".into());
                    continue;
                }
                None => {
                    return Err("公会页面残留的奖励弹窗未能关闭，无法继续。".into());
                }
            }
        }
        if sign_receipt(&shot.img, tpls) {
            if *sign_actions > 0 {
                return Err(
                    "已确认过公会签到收据，但签到弹窗仍停留在画面上；已停止，请人工核对。".into(),
                );
            }
            tap_base(
                adb,
                device,
                shot.raw_w,
                shot.raw_h,
                SIGN_CONFIRM_TAP.0,
                SIGN_CONFIRM_TAP.1,
            )?;
            *sign_actions = 1;
            let next = wait_for(adb, device, WAIT_SIGN_MS, |s| {
                !sign_receipt(&s.img, tpls)
                    && (guild_lobby(&s.img, tpls) || guild_quests_page(&s.img, tpls))
            })?;
            match next {
                Some(next) => {
                    notes.push(
                        "已确认公会每日签到收据（进入公会时自动签到，仅关闭收据，不消耗资源）。"
                            .into(),
                    );
                    shot = next;
                    target_tapped_at = None;
                    continue;
                }
                None => {
                    return Err(
                        "已确认公会签到收据，但未检测到公会大厅或公会任务页；已停止，请人工核对。"
                            .into(),
                    );
                }
            }
        }
        if guild_quests_page(&shot.img, tpls) {
            return Ok(GuildEntry::Page(shot));
        }
        if target_tapped_at.is_none() && guild_lobby(&shot.img, tpls) {
            tap_template_center(
                adb,
                device,
                &shot,
                &tpls.lobby_target,
                LOBBY_TARGET_ROI,
                PART_NCC,
                "公会大厅的任务入口识别失败；未执行点击，请人工核对。",
            )?;
            target_tapped_at = Some(Instant::now());
            sleep_ms(400);
            shot = capture_shot(adb, device)?;
            continue;
        }
        if entry_tapped_at.is_none() && target_tapped_at.is_none() && frame_lobby_ready(&shot, tpls)
        {
            // 只在游戏大厅判断版本。已打开的公会页、签到收据和任务页优先按画面处理。
            if adb.is_foreground_build(device, "com.nightfun.xxl.offplus", 19, "1.7.3")? {
                return Ok(GuildEntry::Skipped(
                    "离线 Plus 版 1.7.3（构建 19）未接入大厅的公会入口。未点击、未签到、未领取。若能手动打开公会大厅或公会任务页，可在该页单独运行公会。".into(),
                ));
            }
            tap_template_center(
                adb,
                device,
                &shot,
                &tpls.entry,
                GUILD_ENTRY_ROI,
                ENTRY_NCC,
                "当前在游戏大厅，但未识别到公会入口；请确认游戏版本与画面后重试。",
            )?;
            entry_tapped_at = Some(Instant::now());
            sleep_ms(400);
            shot = capture_shot(adb, device)?;
            continue;
        }
        let deadline = target_tapped_at
            .map(|t| t + Duration::from_millis(WAIT_TARGET_MS))
            .or_else(|| entry_tapped_at.map(|t| t + Duration::from_millis(WAIT_ENTRY_MS)))
            .unwrap_or(initial_deadline);
        if Instant::now() >= deadline {
            if let Some(tapped_at) = target_tapped_at {
                let _ = tapped_at;
                return Err(if guild_lobby(&shot.img, tpls) {
                    "已点击公会大厅的任务入口，但游戏仍停留在公会大厅；请确认模拟器能正常进入公会任务页后重试。"
                        .into()
                } else {
                    "已点击公会大厅的任务入口，但未检测到公会任务页；已停止，请人工核对。".into()
                });
            }
            if entry_tapped_at.is_some() {
                return Ok(GuildEntry::Skipped(
                    entry_skip_reason(frame_lobby_ready(&shot, tpls)).into(),
                ));
            }
            return Err(
                "当前画面既不是公会页面也不是游戏大厅（或页面仍被未识别的弹窗遮挡）：请先完成登录或手动打开公会页面后重试。"
                    .into(),
            );
        }
        sleep_ms(POLL_MS);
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
    let (label, roi, target) = if guild_quests_page(&shot.img, tpls) {
        ("公会任务页的“主页”按钮", NAV_HOME_ROI, &tpls.nav_home)
    } else if guild_lobby(&shot.img, tpls) {
        ("公会大厅的返回按钮", NAV_BACK_ROI, &tpls.nav_back)
    } else {
        notes.push(
            "当前画面已不在公会页面，未执行返回大厅的点击，请人工核对是否已回到游戏大厅。".into(),
        );
        return;
    };
    let back = best_ncc(&shot.img, target, roi, 1);
    match back {
        Some((score, x, y)) if score >= PART_NCC => {
            let bx = x + target.w / 2;
            let by = y + target.h / 2;
            if tap_base(adb, device, shot.raw_w, shot.raw_h, bx, by).is_ok() {
                let deadline = Instant::now() + Duration::from_millis(WAIT_RETURN_MS);
                let mut returned = false;
                while Instant::now() < deadline {
                    if let Ok(s) = capture_shot(adb, device) {
                        if frame_lobby_ready(&s, tpls) {
                            returned = true;
                            break;
                        }
                    }
                    sleep_ms(POLL_MS);
                }
                if returned {
                    notes.push(format!("已点击{label}并确认回到游戏大厅。"));
                } else {
                    notes.push(format!("已点击{label}，但未确认回到游戏大厅，请人工核对。"));
                }
            } else {
                notes.push(format!("点击{label}失败，请手动返回游戏大厅。"));
            }
        }
        _ => notes.push(format!("未找到{label}，请手动返回游戏大厅。")),
    }
}

/// 从游戏大厅（或已在公会页面）执行一轮：确认签到收据，进入公会任务页领取一次
/// 达标档位奖励，最后返回游戏大厅。
pub fn run<T: Transport>(adb: &Adb<T>, device: &Device) -> Result<GuildOutcome, String> {
    let started = Instant::now();
    let tpls = templates()?;
    let mut notes: Vec<String> = Vec::new();
    let mut sign_actions = 0u32;
    let mut claim_actions = 0u32;

    let shot = match establish_guild_page(adb, device, tpls, &mut notes, &mut sign_actions)? {
        GuildEntry::Page(shot) => shot,
        GuildEntry::Skipped(reason) => {
            return Ok(GuildOutcome {
                elapsed_ms: started.elapsed().as_millis(),
                skipped_reason: Some(reason),
                ..GuildOutcome::default()
            });
        }
    };
    let mut shot = shot;

    match claim_state(&shot.img, tpls) {
        ClaimState::Empty => {
            notes.push(
                "公会任务“一键领取”当前为灰色不可用（暂无达标档位或今日已领取），跳过领取。".into(),
            );
        }
        ClaimState::Unknown => {
            return Err(
                "公会任务页的“一键领取”按钮状态不明确（既非亮色可领，也非灰色已领），未执行领取点击；请人工核对。"
                    .into(),
            );
        }
        ClaimState::Ready => {
            claim_actions = 1;
            tap_base(
                adb,
                device,
                shot.raw_w,
                shot.raw_h,
                CLAIM_TAP.0,
                CLAIM_TAP.1,
            )?;
            let popup = wait_for(adb, device, WAIT_POPUP_MS, |s| reward_popup(&s.img))?;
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
                    let closed = wait_for(adb, device, WAIT_CLOSE_MS, |s| {
                        !reward_popup(&s.img) && guild_quests_page(&s.img, tpls)
                    })?;
                    let Some(stable) = closed else {
                        return Err(
                            "已点击公会“一键领取”并出现奖励弹窗，但弹窗未能关闭或未回到公会任务页；已停止，请人工核对。"
                                .into(),
                        );
                    };
                    notes.push("已点击公会任务“一键领取”，奖励弹窗已出现并关闭。".into());
                    shot = stable;
                    match claim_state(&shot.img, tpls) {
                        ClaimState::Empty => {
                            notes.push("关闭奖励弹窗后“一键领取”已转为灰色不可用。".into());
                        }
                        ClaimState::Ready => {
                            notes.push(
                                "关闭奖励弹窗后“一键领取”仍为可用状态，已完成档位可能尚未结算，请人工核对。"
                                    .into(),
                            );
                        }
                        ClaimState::Unknown => {
                            notes.push(
                                "关闭奖励弹窗后“一键领取”按钮状态不明确，请人工核对（不会重复点击）。"
                                    .into(),
                            );
                        }
                    }
                }
                None => {
                    let check = capture_shot(adb, device)?;
                    if guild_quests_page(&check.img, tpls)
                        && claim_state(&check.img, tpls) == ClaimState::Empty
                    {
                        notes.push(
                            "已点击公会任务“一键领取”，未出现奖励弹窗，但按钮已转为不可用。".into(),
                        );
                        shot = check;
                    } else {
                        return Err(
                            "已点击公会任务“一键领取”，但未检测到奖励弹窗，无法确认领取结果；已停止，请人工核对。"
                                .into(),
                        );
                    }
                }
            }
        }
    }

    return_to_lobby(adb, device, &shot, tpls, &mut notes);

    Ok(GuildOutcome {
        elapsed_ms: started.elapsed().as_millis(),
        sign_actions,
        claim_actions,
        skipped_reason: None,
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

    // 模板在 720×1280 合成帧中的摆放位置（按参考项目 ROI 与模板尺寸内缩取整数）。
    const LOBBY_WORK_AT: (u32, u32) = (628, 470);
    const GUILD_ENTRY_AT: (u32, u32) = (87, 1053);
    const TARGET_AT: (u32, u32) = (478, 267);
    const GEAR_AT: (u32, u32) = (647, 96);
    const NAV_BACK_AT: (u32, u32) = (2, 1196);
    const NAV_HOME_AT: (u32, u32) = (656, 1190);
    const TITLE_AT: (u32, u32) = (8, 54);
    const RESET_AT: (u32, u32) = (499, 1044);
    const SIGN_PEOPLE_AT: (u32, u32) = (155, 511);
    const SIGN_COIN_AT: (u32, u32) = (185, 647);
    const SIGN_BUTTON_AT: (u32, u32) = (283, 798);
    const GOLD_LEFT_AT: (u32, u32) = (280, 1186);
    const GOLD_RIGHT_AT: (u32, u32) = (410, 1186);

    // 模板中心（720×1280 基准）：公会入口、公会大厅任务入口、任务页主页键、返回键。
    const ENTRY_TAP: (u32, u32) = (114, 1078);
    const TARGET_TAP: (u32, u32) = (518, 299);
    const HOME_TAP: (u32, u32) = (680, 1211);
    const BACK_TAP: (u32, u32) = (29, 1213);

    #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
    enum Mode {
        Home,
        Receipt,
        GuildLobby,
        QuestsClaim,
        QuestsClaimed,
        QuestsUnknown,
        QuestObscured,
        ReceiptNoCoin,
        Popup,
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

    fn home_frame(t: &Templates) -> Frame {
        let mut c = Canvas::new(PAGE_WIDTH, PAGE_HEIGHT, [40, 44, 42]);
        blit_tpl(&mut c, LOBBY_WORK_AT.0, LOBBY_WORK_AT.1, &t.lobby_work);
        blit_tpl(&mut c, GUILD_ENTRY_AT.0, GUILD_ENTRY_AT.1, &t.entry);
        c.image()
    }

    fn guild_lobby_frame(t: &Templates) -> Frame {
        let mut c = Canvas::new(PAGE_WIDTH, PAGE_HEIGHT, [30, 24, 46]);
        blit_tpl(&mut c, TARGET_AT.0, TARGET_AT.1, &t.lobby_target);
        blit_tpl(&mut c, GEAR_AT.0, GEAR_AT.1, &t.gear);
        blit_tpl(&mut c, NAV_BACK_AT.0, NAV_BACK_AT.1, &t.nav_back);
        c.image()
    }

    fn receipt_frame(t: &Templates, coin: bool) -> Frame {
        let mut c = Canvas::new(PAGE_WIDTH, PAGE_HEIGHT, [18, 14, 26]);
        blit_tpl(&mut c, TARGET_AT.0, TARGET_AT.1, &t.sign_target);
        blit_tpl(&mut c, SIGN_PEOPLE_AT.0, SIGN_PEOPLE_AT.1, &t.sign_people);
        if coin {
            blit_tpl(&mut c, SIGN_COIN_AT.0, SIGN_COIN_AT.1, &t.sign_coin);
        }
        c.rect(
            SIGN_FILL_ROI[0],
            SIGN_FILL_ROI[1],
            SIGN_FILL_ROI[2],
            SIGN_FILL_ROI[3],
            [255, 227, 70],
        );
        blit_tpl(&mut c, SIGN_BUTTON_AT.0, SIGN_BUTTON_AT.1, &t.sign_button);
        c.image()
    }

    fn quests_base(t: &Templates) -> Canvas {
        let mut c = Canvas::new(PAGE_WIDTH, PAGE_HEIGHT, [16, 22, 30]);
        blit_tpl(&mut c, TITLE_AT.0, TITLE_AT.1, &t.title);
        blit_tpl(&mut c, RESET_AT.0, RESET_AT.1, &t.reset);
        c.rect(
            CHECKIN_TAB_ROI[0],
            CHECKIN_TAB_ROI[1],
            CHECKIN_TAB_ROI[2],
            CHECKIN_TAB_ROI[3],
            [200, 8, 220],
        );
        blit_tpl(&mut c, NAV_BACK_AT.0, NAV_BACK_AT.1, &t.nav_back);
        blit_tpl(&mut c, NAV_HOME_AT.0, NAV_HOME_AT.1, &t.nav_home);
        c
    }

    fn quests_claim_frame(t: &Templates) -> Frame {
        let mut c = quests_base(t);
        c.rect(
            CLAIM_FILL_ROI[0],
            CLAIM_FILL_ROI[1],
            CLAIM_FILL_ROI[2],
            CLAIM_FILL_ROI[3],
            [255, 227, 70],
        );
        blit_tpl(&mut c, GOLD_LEFT_AT.0, GOLD_LEFT_AT.1, &t.claim_gold_left);
        blit_tpl(
            &mut c,
            GOLD_RIGHT_AT.0,
            GOLD_RIGHT_AT.1,
            &t.claim_gold_right,
        );
        c.image()
    }

    fn quests_obscured_frame(t: &Templates) -> Frame {
        let mut c = quests_base(t);
        c.rect(
            CLAIM_FILL_ROI[0],
            CLAIM_FILL_ROI[1],
            CLAIM_FILL_ROI[2],
            CLAIM_FILL_ROI[3],
            [90, 90, 86],
        );
        blit_tpl(&mut c, GOLD_LEFT_AT.0, GOLD_LEFT_AT.1, &t.claim_gold_left);
        blit_tpl(
            &mut c,
            GOLD_RIGHT_AT.0,
            GOLD_RIGHT_AT.1,
            &t.claim_gold_right,
        );
        c.image()
    }

    fn quests_claimed_frame(t: &Templates) -> Frame {
        let mut c = quests_base(t);
        blit_tpl(&mut c, GOLD_LEFT_AT.0, GOLD_LEFT_AT.1, &t.claim_gray_left);
        blit_tpl(
            &mut c,
            GOLD_RIGHT_AT.0,
            GOLD_RIGHT_AT.1,
            &t.claim_gray_right,
        );
        c.image()
    }

    fn popup_frame(t: &Templates) -> Frame {
        let mut c = quests_base(t);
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
        foreground: &'static str,
        plus_version: &'static str,
        after_entry: Mode,
        after_sign: Mode,
        after_target: Mode,
        after_claim: Mode,
        after_popup: Mode,
        after_home: Mode,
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
                foreground: "",
                plus_version: "",
                after_entry: Mode::Receipt,
                after_sign: Mode::GuildLobby,
                after_target: Mode::QuestsClaim,
                after_claim: Mode::Popup,
                after_popup: Mode::QuestsClaimed,
                after_home: Mode::Home,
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
                Mode::Home => home_frame(t),
                Mode::Receipt => receipt_frame(t, true),
                Mode::GuildLobby => guild_lobby_frame(t),
                Mode::QuestsClaim => quests_claim_frame(t),
                Mode::QuestsClaimed => quests_claimed_frame(t),
                Mode::QuestsUnknown => quests_base(t).image(),
                Mode::QuestObscured => quests_obscured_frame(t),
                Mode::ReceiptNoCoin => receipt_frame(t, false),
                Mode::Popup => popup_frame(t),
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
            let m = st.mode;
            let after_entry = st.after_entry;
            let after_sign = st.after_sign;
            let after_target = st.after_target;
            let after_claim = st.after_claim;
            let after_popup = st.after_popup;
            let after_home = st.after_home;
            let next = match m {
                Mode::Home if (x, y) == ENTRY_TAP => after_entry,
                Mode::Receipt if (x, y) == SIGN_CONFIRM_TAP => after_sign,
                Mode::GuildLobby if (x, y) == TARGET_TAP => after_target,
                Mode::GuildLobby if (x, y) == BACK_TAP => after_home,
                Mode::QuestsClaim if (x, y) == CLAIM_TAP => after_claim,
                Mode::Popup if (x, y) == POPUP_CLOSE_TAP => after_popup,
                Mode::QuestsClaimed if (x, y) == HOME_TAP => after_home,
                _ => m,
            };
            st.mode = next;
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
                ["-s", SERIAL, "shell", "dumpsys", "activity", "activities"] => {
                    Ok(self.0.state.borrow().foreground.as_bytes().to_vec())
                }
                ["-s", SERIAL, "shell", "dumpsys", "package", "com.nightfun.xxl.offplus"] => {
                    Ok(self.0.state.borrow().plus_version.as_bytes().to_vec())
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

    fn capture_from(frame: &Frame) -> Shot {
        Shot {
            raw_w: frame.width,
            raw_h: frame.height,
            img: to_canvas(frame).unwrap(),
        }
    }

    #[test]
    fn page_markers_distinguish_lobby_receipt_quests_and_popup() {
        let t = templates().unwrap();
        let home = capture_from(&home_frame(t));
        assert!(frame_lobby_ready(&home, t));
        assert!(!guild_lobby(&home.img, t));
        assert!(!sign_receipt(&home.img, t));
        assert!(!guild_quests_page(&home.img, t));
        assert_eq!(
            best_ncc(&home.img, &t.entry, GUILD_ENTRY_ROI, 2).map(|(s, x, y)| (
                s >= ENTRY_NCC,
                x + t.entry.w / 2,
                y + t.entry.h / 2
            )),
            Some((true, ENTRY_TAP.0, ENTRY_TAP.1))
        );

        let lobby = capture_from(&guild_lobby_frame(t));
        assert!(guild_lobby(&lobby.img, t));
        assert!(!frame_lobby_ready(&lobby, t));
        assert!(!sign_receipt(&lobby.img, t));
        assert!(!guild_quests_page(&lobby.img, t));
        assert_eq!(
            best_ncc(&lobby.img, &t.lobby_target, LOBBY_TARGET_ROI, 2).map(|(s, x, y)| (
                s >= PART_NCC,
                x + t.lobby_target.w / 2,
                y + t.lobby_target.h / 2
            )),
            Some((true, TARGET_TAP.0, TARGET_TAP.1))
        );

        let receipt = capture_from(&receipt_frame(t, true));
        assert!(sign_receipt(&receipt.img, t));
        assert!(!guild_lobby(&receipt.img, t));
        assert!(!guild_quests_page(&receipt.img, t));
        assert!(!reward_popup(&receipt.img));

        let claim = capture_from(&quests_claim_frame(t));
        assert!(guild_quests_page(&claim.img, t));
        assert_eq!(claim_state(&claim.img, t), ClaimState::Ready);
        assert!(!reward_popup(&claim.img));
        assert!(!guild_lobby(&claim.img, t));

        let claimed = capture_from(&quests_claimed_frame(t));
        assert!(guild_quests_page(&claimed.img, t));
        assert_eq!(claim_state(&claimed.img, t), ClaimState::Empty);

        let obscured = capture_from(&quests_obscured_frame(t));
        assert!(guild_quests_page(&obscured.img, t));
        assert_eq!(claim_state(&obscured.img, t), ClaimState::Unknown);

        let popup = capture_from(&popup_frame(t));
        assert!(reward_popup(&popup.img));

        let other = Canvas::new(PAGE_WIDTH, PAGE_HEIGHT, [20, 20, 20]).image();
        let other = capture_from(&other);
        assert!(!frame_lobby_ready(&other, t));
        assert!(!guild_lobby(&other.img, t));
        assert!(!guild_quests_page(&other.img, t));
    }

    #[test]
    fn full_flow_signs_claims_and_returns_home() {
        let t = templates().unwrap();
        let q = capture_from(&quests_claim_frame(t)).img;
        assert!(
            yellow_fill(&q, CLAIM_FILL_ROI) >= CLAIM_MIN_YELLOW,
            "synthetic claim fill {} < {}",
            yellow_fill(&q, CLAIM_FILL_ROI),
            CLAIM_MIN_YELLOW
        );
        let r = capture_from(&receipt_frame(t, true)).img;
        assert!(
            yellow_fill(&r, SIGN_FILL_ROI) >= SIGN_MIN_YELLOW,
            "synthetic sign fill {} < {}",
            yellow_fill(&r, SIGN_FILL_ROI),
            SIGN_MIN_YELLOW
        );

        let (fake, shared) = sim(Mode::Home);
        let adb = Adb(fake);
        let outcome = run(&adb, &test_device()).unwrap();
        let st = shared.state.borrow();
        assert_eq!(
            st.taps,
            vec![
                ENTRY_TAP,
                SIGN_CONFIRM_TAP,
                TARGET_TAP,
                CLAIM_TAP,
                POPUP_CLOSE_TAP,
                HOME_TAP,
            ]
        );
        assert_eq!(st.mode, Mode::Home);
        assert_eq!(outcome.sign_actions, 1);
        assert_eq!(outcome.claim_actions, 1);
        assert!(has_note(&outcome.notes, "已确认公会每日签到收据"));
        assert!(has_note(&outcome.notes, "奖励弹窗已出现并关闭"));
        assert!(has_note(&outcome.notes, "已转为灰色不可用"));
        assert!(has_note(
            &outcome.notes,
            "已点击公会任务页的“主页”按钮并确认回到游戏大厅"
        ));
        assert!(!has_note(&outcome.notes, "未确认"));
    }

    #[test]
    fn already_signed_and_claimed_skips_every_action() {
        let (fake, shared) = sim(Mode::Home);
        {
            let mut st = shared.state.borrow_mut();
            st.after_entry = Mode::GuildLobby;
            st.after_target = Mode::QuestsClaimed;
        }
        let adb = Adb(fake);
        let outcome = run(&adb, &test_device()).unwrap();
        let st = shared.state.borrow();
        assert_eq!(st.taps, vec![ENTRY_TAP, TARGET_TAP, HOME_TAP]);
        assert_eq!(st.mode, Mode::Home);
        assert_eq!(outcome.sign_actions, 0);
        assert_eq!(outcome.claim_actions, 0);
        assert!(has_note(&outcome.notes, "灰色不可用"));
        assert!(has_note(&outcome.notes, "跳过领取"));
        assert!(!has_note(&outcome.notes, "已确认公会每日签到收据"));
        assert!(!has_note(&outcome.notes, "已点击公会任务“一键领取”"));
    }

    #[test]
    fn starts_on_claimed_quest_page_and_returns_home() {
        let (fake, shared) = sim(Mode::QuestsClaimed);
        let adb = Adb(fake);
        let outcome = run(&adb, &test_device()).unwrap();
        let st = shared.state.borrow();
        assert_eq!(st.taps, vec![HOME_TAP]);
        assert_eq!(st.mode, Mode::Home);
        assert_eq!(outcome.sign_actions, 0);
        assert_eq!(outcome.claim_actions, 0);
    }

    #[test]
    fn starts_in_guild_lobby_enters_quests_without_sign_receipt() {
        let (fake, shared) = sim(Mode::GuildLobby);
        {
            let mut st = shared.state.borrow_mut();
            st.after_target = Mode::QuestsClaim;
            // 无签到收据时应直接进入任务页，后续流程照常领取一次。
            st.after_claim = Mode::Popup;
        }
        let adb = Adb(fake);
        let outcome = run(&adb, &test_device()).unwrap();
        let st = shared.state.borrow();
        assert_eq!(
            st.taps,
            vec![TARGET_TAP, CLAIM_TAP, POPUP_CLOSE_TAP, HOME_TAP]
        );
        assert_eq!(st.mode, Mode::Home);
        assert_eq!(outcome.sign_actions, 0);
        assert_eq!(outcome.claim_actions, 1);
    }

    #[test]
    fn rejects_unknown_claim_state_without_claiming() {
        let (fake, shared) = sim(Mode::Home);
        {
            let mut st = shared.state.borrow_mut();
            st.after_entry = Mode::GuildLobby;
            st.after_target = Mode::QuestsUnknown;
        }
        let adb = Adb(fake);
        let err = run(&adb, &test_device()).unwrap_err();
        let st = shared.state.borrow();
        assert_eq!(st.taps, vec![ENTRY_TAP, TARGET_TAP]);
        assert_eq!(st.mode, Mode::QuestsUnknown);
        assert!(err.contains("按钮状态不明确"), "{err}");
    }

    #[test]
    fn rejects_obscured_claim_button_without_clicking() {
        let t = templates().unwrap();
        let shot = capture_from(&quests_obscured_frame(t));
        assert!(guild_quests_page(&shot.img, t));
        assert_eq!(claim_state(&shot.img, t), ClaimState::Unknown);
        // 弹窗/遮罩压暗按钮但角标仍在时，不得当作可领取；整个流程报错且零领取点击。
        let (fake, shared) = sim(Mode::Home);
        {
            let mut st = shared.state.borrow_mut();
            st.after_entry = Mode::GuildLobby;
            st.after_target = Mode::QuestObscured;
        }
        let adb = Adb(fake);
        let err = run(&adb, &test_device()).unwrap_err();
        let st = shared.state.borrow();
        assert_eq!(st.taps, vec![ENTRY_TAP, TARGET_TAP]);
        assert_eq!(st.mode, Mode::QuestObscured);
        assert!(err.contains("按钮状态不明确"), "{err}");
    }

    #[test]
    fn rejects_unknown_screen_with_zero_clicks() {
        let (fake, shared) = sim(Mode::Other);
        let adb = Adb(fake);
        let err = run(&adb, &test_device()).unwrap_err();
        let st = shared.state.borrow();
        assert!(st.taps.is_empty());
        assert!(err.contains("既不是公会页面也不是游戏大厅"), "{err}");
    }

    #[test]
    fn incomplete_receipt_is_not_confirmed() {
        let t = templates().unwrap();
        let shot = capture_from(&receipt_frame(t, false));
        // 缺少币种模板的收据不成立，即使靶心、人数、确认键与黄色填色都在。
        assert!(!sign_receipt(&shot.img, t));
        assert!(!guild_quests_page(&shot.img, t));
        assert!(!guild_lobby(&shot.img, t));
        assert!(!frame_lobby_ready(&shot, t));
        // 以缺失币种的收据作为当前画面：不确认收据、不点击任何位置，超时报错。
        let (fake, shared) = sim(Mode::ReceiptNoCoin);
        let adb = Adb(fake);
        let err = run(&adb, &test_device()).unwrap_err();
        let st = shared.state.borrow();
        assert!(st.taps.is_empty(), "taps: {:?}", st.taps);
        assert!(err.contains("既不是公会页面也不是游戏大厅"), "{err}");
    }

    #[test]
    fn receipt_without_followup_page_errors_after_single_confirm() {
        let (fake, shared) = sim(Mode::Receipt);
        shared.state.borrow_mut().after_sign = Mode::Other;
        let adb = Adb(fake);
        let err = run(&adb, &test_device()).unwrap_err();
        let st = shared.state.borrow();
        assert_eq!(st.taps, vec![SIGN_CONFIRM_TAP]);
        assert!(
            err.contains("已确认公会签到收据，但未检测到公会大厅或公会任务页"),
            "{err}"
        );
    }

    #[test]
    fn closes_residual_reward_popup_before_claiming() {
        let (fake, shared) = sim(Mode::Popup);
        shared.state.borrow_mut().after_entry = Mode::Home;
        // 已在公会任务页且残留奖励弹窗：先关闭弹窗，再按剩余状态处理。
        shared.state.borrow_mut().after_popup = Mode::QuestsClaimed;
        let adb = Adb(fake);
        let outcome = run(&adb, &test_device()).unwrap();
        let st = shared.state.borrow();
        assert_eq!(st.taps, vec![POPUP_CLOSE_TAP, HOME_TAP]);
        assert_eq!(st.mode, Mode::Home);
        assert!(has_note(&outcome.notes, "已关闭残留的奖励弹窗"));
        assert_eq!(outcome.claim_actions, 0);
    }

    #[test]
    fn claim_without_popup_but_button_gray_is_accepted() {
        let (fake, shared) = sim(Mode::GuildLobby);
        {
            let mut st = shared.state.borrow_mut();
            st.after_target = Mode::QuestsClaim;
            st.after_claim = Mode::QuestsClaimed;
        }
        let adb = Adb(fake);
        let outcome = run(&adb, &test_device()).unwrap();
        let st = shared.state.borrow();
        assert_eq!(st.taps, vec![TARGET_TAP, CLAIM_TAP, HOME_TAP]);
        assert_eq!(st.mode, Mode::Home);
        assert_eq!(outcome.claim_actions, 1);
        assert!(has_note(
            &outcome.notes,
            "未出现奖励弹窗，但按钮已转为不可用"
        ));
    }

    #[test]
    fn claim_without_popup_or_gray_state_errors() {
        let (fake, shared) = sim(Mode::GuildLobby);
        shared.state.borrow_mut().after_claim = Mode::QuestsUnknown;
        let adb = Adb(fake);
        let err = run(&adb, &test_device()).unwrap_err();
        let st = shared.state.borrow();
        assert_eq!(st.taps, vec![TARGET_TAP, CLAIM_TAP]);
        assert!(err.contains("但未检测到奖励弹窗"), "{err}");
    }

    #[test]
    fn return_to_lobby_failure_only_records_note() {
        let (fake, shared) = sim(Mode::QuestsClaimed);
        shared.state.borrow_mut().after_home = Mode::QuestsClaimed;
        let adb = Adb(fake);
        let outcome = run(&adb, &test_device()).unwrap();
        let st = shared.state.borrow();
        assert_eq!(st.taps, vec![HOME_TAP]);
        assert_eq!(st.mode, Mode::QuestsClaimed);
        assert!(has_note(&outcome.notes, "但未确认回到游戏大厅"));
    }

    const PLUS_FOCUS: &str =
        "  topResumedActivity=ActivityRecord{abc u0 com.nightfun.xxl.offplus/.Game t4}";
    const PLUS_BUILD: &str = "  versionCode=19 minSdk=24 targetSdk=36\n  versionName=1.7.3";

    #[test]
    fn unsupported_plus_lobby_skips_without_tapping_or_claiming() {
        let (fake, shared) = sim(Mode::Home);
        {
            let mut st = shared.state.borrow_mut();
            st.foreground = PLUS_FOCUS;
            st.plus_version = PLUS_BUILD;
            st.after_entry = Mode::Home;
        }
        let outcome = run(&Adb(fake), &test_device()).unwrap();
        assert!(shared.state.borrow().taps.is_empty());
        assert_eq!((outcome.sign_actions, outcome.claim_actions), (0, 0));
        let reason = outcome.skipped_reason.unwrap();
        assert!(
            reason.contains("离线 Plus 版") && reason.contains("1.7.3"),
            "{reason}"
        );
        assert!(!reason.contains("未加入"), "{reason}");
    }

    #[test]
    fn already_open_guild_takes_precedence_over_plus_build() {
        let (fake, shared) = sim(Mode::QuestsClaimed);
        {
            let mut st = shared.state.borrow_mut();
            st.foreground = PLUS_FOCUS;
            st.plus_version = PLUS_BUILD;
        }
        let outcome = run(&Adb(fake), &test_device()).unwrap();
        assert_eq!(outcome.skipped_reason, None);
        assert_eq!(shared.state.borrow().taps, [HOME_TAP]);
    }

    #[test]
    fn other_builds_and_background_plus_still_use_the_guild_entry() {
        for (foreground, version) in [
            (PLUS_FOCUS, "versionCode=190\nversionName=1.7.3"),
            (PLUS_FOCUS, "versionCode=19\nversionName=1.7.30"),
            (PLUS_FOCUS, ""),
            ("topResumedActivity=ActivityRecord{abc u0 com.nightfun.xxl.offplus.beta/.Game t4}", PLUS_BUILD),
            ("topResumedActivity=ActivityRecord{abc u0 com.nightfun.xxlwoofia/.Game t4}\nHist #1: ActivityRecord{abc u0 com.nightfun.xxl.offplus/.Game t3}", PLUS_BUILD),
        ] {
            let (fake, shared) = sim(Mode::Home);
            {
                let mut st = shared.state.borrow_mut();
                st.foreground = foreground;
                st.plus_version = version;
                st.after_entry = Mode::QuestsClaimed;
            }
            let outcome = run(&Adb(fake), &test_device()).unwrap();
            assert_eq!(outcome.skipped_reason, None, "{foreground} {version}");
            assert_eq!(shared.state.borrow().taps, [ENTRY_TAP, HOME_TAP]);
        }
    }

    #[test]
    fn unresponsive_guild_entry_skips_without_joining_or_claiming() {
        // 离线版或未加入公会的账号：点击大厅公会入口后仍停留在大厅。
        // 只点击一次入口，不尝试加入/申请/创建，也不领取；返回可跳过的结果并保留后续队列。
        let (fake, shared) = sim(Mode::Home);
        shared.state.borrow_mut().after_entry = Mode::Home;
        let adb = Adb(fake);
        let outcome = run(&adb, &test_device()).unwrap();
        let st = shared.state.borrow();
        assert_eq!(st.taps, vec![ENTRY_TAP]);
        assert_eq!(st.mode, Mode::Home);
        assert_eq!(outcome.sign_actions, 0);
        assert_eq!(outcome.claim_actions, 0);
        assert!(outcome.notes.is_empty());
        let reason = outcome.skipped_reason.expect("应记录跳过原因");
        assert!(reason.contains("仍停留在游戏大厅"), "{reason}");
        assert!(reason.contains("未加入公会"), "{reason}");
        assert!(reason.contains("离线版"), "{reason}");
        assert!(reason.contains("未执行加入、申请、创建"), "{reason}");
    }

    #[test]
    fn entry_skip_reason_covers_guild_search_or_unknown_page() {
        let lobby = entry_skip_reason(true);
        assert!(lobby.contains("仍停留在游戏大厅"), "{lobby}");
        assert!(lobby.contains("离线版"), "{lobby}");
        let other = entry_skip_reason(false);
        assert!(other.contains("未进入公会大厅"), "{other}");
        assert!(other.contains("推荐/搜索/申请"), "{other}");
        assert!(other.contains("未执行加入、申请、创建"), "{other}");
    }

    #[test]
    fn lobby_without_guild_entry_errors_without_clicking() {
        let t = templates().unwrap();
        let mut c = Canvas::new(PAGE_WIDTH, PAGE_HEIGHT, [40, 44, 42]);
        blit_tpl(&mut c, LOBBY_WORK_AT.0, LOBBY_WORK_AT.1, &t.lobby_work);
        let shot = capture_from(&c.image());
        assert!(frame_lobby_ready(&shot, t));
        assert!(
            !matches!(best_ncc(&shot.img, &t.entry, GUILD_ENTRY_ROI, 2), Some((s, _, _)) if s >= ENTRY_NCC)
        );
    }

    #[test]
    fn predicates_survive_1080_frame_resize() {
        let t = templates().unwrap();
        let up = resize_frame_bilinear(&quests_claim_frame(t), 1080, 1920);
        let shot = capture_from(&up);
        assert!(guild_quests_page(&shot.img, t));
        assert_eq!(claim_state(&shot.img, t), ClaimState::Ready);

        let home_up = resize_frame_bilinear(&home_frame(t), 1080, 1920);
        let home_shot = capture_from(&home_up);
        assert!(frame_lobby_ready(&home_shot, t));
        let (score, x, y) = best_ncc(&home_shot.img, &t.entry, GUILD_ENTRY_ROI, 2).unwrap();
        assert!(score >= ENTRY_NCC, "guild entry score {score}");
        assert_eq!((x + t.entry.w / 2, y + t.entry.h / 2), ENTRY_TAP);
    }
}
