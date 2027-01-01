//! Sausage (香肠伯) daily stamina claim on the game lobby.
//!
//! The flow starts from the game lobby: find the 香肠伯 entry on the right side of
//! the lobby, open the page, claim the free daily roll ("掷骰拼一波"), verify the
//! reward receipt and result page, return to the closed page and finally go back to
//! the lobby. The paid "直接领香肠" (+50) button is never clicked. Every click is
//! derived from a template match or colour-confirmed button area; a failed match
//! stops with an error instead of blind tapping.
//!
//! All recognition constants were measured on the offline 1.7.3 build (1080x1920
//! canvas). The lobby anchor and entry area are specific to that layout; see
//! docs/MODULAR_CLICK.md for the collection notes.
use crate::adb::{decode, Adb, Device, Frame, Transport};
use crate::login::match_rms;
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

const CANVAS: (u32, u32) = (1080, 1920);

// Template areas on the 1080x1920 canvas. Measured on the offline 1.7.3 build.
const LOBBY_ANCHOR_AREA: [u32; 4] = [700, 1610, 250, 80]; // lobby bottom "伙伴" button
const ENTRY_AREA: [u32; 4] = [800, 668, 78, 76]; // lobby right-side "香肠伯" entry
const TITLE_AREA: [u32; 4] = [120, 68, 270, 104]; // "EVENTS" title row on the 香肠伯 page
const BOLT_AREA: [u32; 4] = [834, 116, 76, 74]; // stamina bolt in the top-right counter
const BANNER_AREA: [u32; 4] = [280, 1670, 530, 70]; // closed page bottom banner
const BACK_RESULT_AREA: [u32; 4] = [6, 1792, 94, 68]; // result page bottom-left back icon
const BACK_CLOSED_AREA: [u32; 4] = [6, 1792, 94, 68]; // closed page bottom-left back icon
const HOME_ICON_AREA: [u32; 4] = [955, 1775, 125, 110]; // bottom-right home button on non-lobby sub pages

// Colour predicates on the 1080x1920 canvas.
const YELLOW_BUTTON_ROI: [u32; 4] = [589, 1665, 260, 71]; // "掷骰拼一波" button
const YELLOW_BUTTON_MIN: u64 = 6000;
const REWARD_STRIPE_TOP_ROI: [u32; 4] = [0, 726, 1080, 24];
const REWARD_STRIPE_BOTTOM_ROI: [u32; 4] = [0, 1176, 1080, 24];
const REWARD_STRIPE_MIN: u64 = 5000;
const RESULT_BAR_ROI: [u32; 4] = [0, 1440, 1080, 170]; // purple "获得体力" bar on the result page
const RESULT_BAR_MIN: u64 = 30000;

// RGB RMS thresholds: measured matches sit at <= 18, non-matches at >= 35.
const LOBBY_ANCHOR_MAX_RMS: f64 = 20.0;
const ENTRY_MAX_RMS: f64 = 25.0;
const PAGE_MAX_RMS: f64 = 20.0;
const BANNER_MAX_RMS: f64 = 20.0;
const BACK_MAX_RMS: f64 = 20.0;
const HOME_MAX_RMS: f64 = 20.0;

// Click points on the 1080x1920 canvas. Each one is the centre of the matched
// template/ROI or the verified blank area of the reward overlay.
const ENTRY_POINT: (u32, u32) = (839, 706); // centre of ENTRY_AREA
const DICE_POINT: (u32, u32) = (723, 1701); // verified centre of the yellow roll button
const REWARD_DISMISS_POINT: (u32, u32) = (540, 1824); // blank area below the reward receipt
const BACK_POINT: (u32, u32) = (58, 1834); // verified bottom-left back icon
const HOME_POINT: (u32, u32) = (1017, 1830); // centre of HOME_ICON_AREA

#[derive(Clone, Copy, Debug)]
struct Limits {
    step: Duration,
    flow: Duration,
    entry_wait: Duration,
    exit_wait: Duration,
    home_main_wait: Duration,
    main_back_wait: Duration,
    poll: Duration,
}

const DEFAULT_LIMITS: Limits = Limits {
    step: Duration::from_secs(15),
    flow: Duration::from_secs(120),
    entry_wait: Duration::from_secs(5),
    exit_wait: Duration::from_secs(10),
    home_main_wait: Duration::from_secs(5),
    main_back_wait: Duration::from_secs(8),
    poll: Duration::from_millis(350),
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SausageStatus {
    Claimed,
    Closed,
    EntryMissing,
}

impl SausageStatus {
    pub fn label(self) -> &'static str {
        match self {
            SausageStatus::Claimed => "已领取",
            SausageStatus::Closed => "今日已领取或非活动时间",
            SausageStatus::EntryMissing => "未找到入口",
        }
    }

    pub fn summary(self) -> &'static str {
        match self {
            SausageStatus::Claimed => "已通过每日免费掷骰领取一次体力并返回游戏大厅。",
            SausageStatus::Closed => {
                "香肠伯页面显示目前非活动时间或已完成香肠领取，已返回游戏大厅。"
            }
            SausageStatus::EntryMissing => {
                "游戏大厅未找到香肠伯入口（可能今日已领取或活动未开放），未执行领取。"
            }
        }
    }
}

#[derive(Debug)]
pub struct SausageOutcome {
    pub frame: Frame,
    pub elapsed: Duration,
    pub status: SausageStatus,
    pub notes: Vec<String>,
}

struct Templates {
    lobby_party: Frame,
    entry: Frame,
    title: Frame,
    bolt: Frame,
    banner: Frame,
    back_result: Frame,
    back_closed: Frame,
    home: Frame,
}

fn templates() -> Result<&'static Templates, String> {
    static TEMPLATES: OnceLock<Result<Templates, String>> = OnceLock::new();
    TEMPLATES
        .get_or_init(|| {
            Ok(Templates {
                lobby_party: decode(crate::resources::template("sausage/lobby_party.png")?)
                    .map_err(|e| format!("大厅锚点模板损坏：{e}"))?,
                entry: decode(crate::resources::template("sausage/entry.png")?)
                    .map_err(|e| format!("香肠伯入口模板损坏：{e}"))?,
                title: decode(crate::resources::template("sausage/title.png")?)
                    .map_err(|e| format!("香肠伯标题模板损坏：{e}"))?,
                bolt: decode(crate::resources::template("sausage/bolt.png")?)
                    .map_err(|e| format!("香肠伯体力图标模板损坏：{e}"))?,
                banner: decode(crate::resources::template("sausage/banner.png")?)
                    .map_err(|e| format!("香肠伯关闭横幅模板损坏：{e}"))?,
                back_result: decode(crate::resources::template("sausage/back_result.png")?)
                    .map_err(|e| format!("香肠伯结算页返回图标模板损坏：{e}"))?,
                back_closed: decode(crate::resources::template("sausage/back_closed.png")?)
                    .map_err(|e| format!("香肠伯关闭页返回图标模板损坏：{e}"))?,
                home: decode(crate::resources::template("sausage/home.png")?)
                    .map_err(|e| format!("主界面主页按钮模板损坏：{e}"))?,
            })
        })
        .as_ref()
        .map_err(Clone::clone)
}

fn area_matches(image: &Frame, template: &Frame, area: [u32; 4], max_rms: f64) -> bool {
    match_rms(image, template, area, CANVAS) <= max_rms
}

fn is_lobby(tpl: &Templates, frame: &Frame) -> bool {
    area_matches(
        frame,
        &tpl.lobby_party,
        LOBBY_ANCHOR_AREA,
        LOBBY_ANCHOR_MAX_RMS,
    )
}

fn has_entry(tpl: &Templates, frame: &Frame) -> bool {
    area_matches(frame, &tpl.entry, ENTRY_AREA, ENTRY_MAX_RMS)
}

fn is_sausage_page(tpl: &Templates, frame: &Frame) -> bool {
    area_matches(frame, &tpl.title, TITLE_AREA, PAGE_MAX_RMS)
        && area_matches(frame, &tpl.bolt, BOLT_AREA, PAGE_MAX_RMS)
}

fn is_closed_page(tpl: &Templates, frame: &Frame) -> bool {
    is_sausage_page(tpl, frame)
        && area_matches(frame, &tpl.banner, BANNER_AREA, BANNER_MAX_RMS)
        && area_matches(frame, &tpl.back_closed, BACK_CLOSED_AREA, BACK_MAX_RMS)
}

fn home_icon_present(tpl: &Templates, frame: &Frame) -> bool {
    area_matches(frame, &tpl.home, HOME_ICON_AREA, HOME_MAX_RMS)
}

fn map_point(frame: &Frame, x: u32, y: u32) -> (u32, u32) {
    let px = (((x as f64 + 0.5) / CANVAS.0 as f64) * frame.width as f64).floor() as i64;
    let py = (((y as f64 + 0.5) / CANVAS.1 as f64) * frame.height as f64).floor() as i64;
    (
        px.clamp(0, frame.width.saturating_sub(1) as i64) as u32,
        py.clamp(0, frame.height.saturating_sub(1) as i64) as u32,
    )
}

fn tap_canvas<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    frame: &Frame,
    point: (u32, u32),
) -> Result<(), String> {
    let (x, y) = map_point(frame, point.0, point.1);
    adb.tap(device, x, y)
}

/// Counts pixels inside a canvas ROI that satisfy a colour predicate. The ROI is
/// walked in canvas pixels and mapped to frame pixels, so other resolutions work
/// without a separate resize path.
fn count_color<P: Fn(u32, u32, u32) -> bool>(frame: &Frame, roi: [u32; 4], pred: P) -> u64 {
    if frame.width == 0 || frame.height == 0 {
        return 0;
    }
    let [rx, ry, rw, rh] = roi;
    let mut count = 0_u64;
    for dy in 0..rh {
        for dx in 0..rw {
            let (x, y) = map_point(frame, rx + dx, ry + dy);
            let i = ((y as usize) * frame.width as usize + x as usize) * 4;
            let b = frame.bgra[i] as u32;
            let g = frame.bgra[i + 1] as u32;
            let r = frame.bgra[i + 2] as u32;
            if pred(r, g, b) {
                count += 1;
            }
        }
    }
    count
}

fn is_yellow_button(r: u32, g: u32, b: u32) -> bool {
    (233..=255).contains(&r) && (205..=239).contains(&g) && (50..=85).contains(&b)
}

fn is_reward_stripe(r: u32, g: u32, b: u32) -> bool {
    r <= 48 && (162..=248).contains(&g) && (100..=224).contains(&b)
}

fn is_result_bar(r: u32, g: u32, b: u32) -> bool {
    let (r, g, b) = (r as i64, g as i64, b as i64);
    b > r + 25 && r > g + 10 && b > 60
}

fn is_open_page(tpl: &Templates, frame: &Frame) -> bool {
    is_sausage_page(tpl, frame)
        && count_color(frame, YELLOW_BUTTON_ROI, is_yellow_button) >= YELLOW_BUTTON_MIN
}

fn is_reward_overlay(_tpl: &Templates, frame: &Frame) -> bool {
    count_color(frame, REWARD_STRIPE_TOP_ROI, is_reward_stripe) >= REWARD_STRIPE_MIN
        && count_color(frame, REWARD_STRIPE_BOTTOM_ROI, is_reward_stripe) >= REWARD_STRIPE_MIN
}

fn is_result_page(tpl: &Templates, frame: &Frame) -> bool {
    area_matches(frame, &tpl.back_result, BACK_RESULT_AREA, BACK_MAX_RMS)
        && count_color(frame, RESULT_BAR_ROI, is_result_bar) >= RESULT_BAR_MIN
        && !is_reward_overlay(tpl, frame)
}

fn secs_text(d: Duration) -> String {
    if d.subsec_millis() == 0 {
        format!("{}", d.as_secs())
    } else {
        format!("{:.2}", d.as_secs_f64())
    }
}

fn wait_for<T: Transport, F: Fn(&Frame) -> bool>(
    adb: &Adb<T>,
    device: &Device,
    deadline: Instant,
    limits: Limits,
    stage: &str,
    matches: F,
) -> Result<Frame, String> {
    let step_deadline = deadline.min(Instant::now() + limits.step);
    loop {
        let frame = adb.screenshot(device)?;
        if matches(&frame) {
            return Ok(frame);
        }
        let now = Instant::now();
        if now >= step_deadline {
            if now >= deadline {
                return Err(format!(
                    "香肠伯流程超过 {} 秒仍未完成，等待{}时已停止。请确认模拟器已连接、XXL 在前台并停在正确画面后重试。",
                    secs_text(limits.flow),
                    stage
                ));
            }
            return Err(format!(
                "等待{}超时（{} 秒）。请确认模拟器已连接、XXL 在前台并停在正确画面后重试。",
                stage,
                secs_text(limits.step)
            ));
        }
        thread::sleep(limits.poll.min(step_deadline - now));
    }
}

/// Waits for the result of the single roll click. This click submits the daily
/// claim, so it is never repeated: on timeout the flow stops and says so.
fn wait_after_roll<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    deadline: Instant,
    limits: Limits,
    tpl: &Templates,
) -> Result<Frame, String> {
    let step_deadline = deadline.min(Instant::now() + limits.step);
    loop {
        let frame = adb.screenshot(device)?;
        if is_reward_overlay(tpl, &frame)
            || is_result_page(tpl, &frame)
            || is_closed_page(tpl, &frame)
        {
            return Ok(frame);
        }
        let now = Instant::now();
        if now >= step_deadline {
            return Err(format!(
                "已点击一次“掷骰拼一波”，但未在 {} 秒内识别到领奖收据或结算结果页；已停止，不会重复点击，请手动核对游戏画面与体力后重试。",
                secs_text(limits.step)
            ));
        }
        thread::sleep(limits.poll.min(step_deadline - now));
    }
}

fn wait_lobby<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    until: Instant,
    limits: Limits,
    tpl: &Templates,
) -> Result<Option<Frame>, String> {
    loop {
        let frame = adb.screenshot(device)?;
        if is_lobby(tpl, &frame) {
            return Ok(Some(frame));
        }
        let now = Instant::now();
        if now >= until {
            return Ok(None);
        }
        thread::sleep(limits.poll.min(until - now));
    }
}

/// After the closed page's back icon, the official layout returns straight to the
/// lobby. On the offline 1.7.3 build the back icon lands on a sub page with a home
/// button (observed: STORY stage detail); tapping home opens a main tab (observed:
/// SUMMON) and one Android BACK from there returns to the lobby. Only the visible
/// home button is clicked; if neither a lobby nor a home button appears, the flow
/// stops without blind back presses.
fn return_to_lobby<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    deadline: Instant,
    limits: Limits,
    tpl: &Templates,
    notes: &mut Vec<String>,
) -> Result<Frame, String> {
    let exit_deadline = (Instant::now() + limits.exit_wait).min(deadline);
    loop {
        let frame = adb.screenshot(device)?;
        if is_lobby(tpl, &frame) {
            notes.push("已返回游戏大厅。".into());
            return Ok(frame);
        }
        if home_icon_present(tpl, &frame) {
            tap_canvas(adb, device, &frame, HOME_POINT)?;
            notes.push(
                "关闭页返回后进入带主页按钮的中间页（离线版实测为 STORY 关卡详情页），已点击右下主页按钮。"
                    .into(),
            );
            let home_deadline = deadline.min(Instant::now() + limits.home_main_wait);
            if let Some(lobby) = wait_lobby(adb, device, home_deadline, limits, tpl)? {
                notes.push("已返回游戏大厅。".into());
                return Ok(lobby);
            }
            adb.back(device)?;
            notes.push("主页按钮后停留在主界面页签而非大厅，已按一次 Android 返回键。".into());
            let back_deadline = deadline.min(Instant::now() + limits.main_back_wait);
            if let Some(lobby) = wait_lobby(adb, device, back_deadline, limits, tpl)? {
                notes.push("已返回游戏大厅。".into());
                return Ok(lobby);
            }
            return Err(
                "体力领取步骤已结束，但按返回键后仍未识别到游戏大厅；已停止，未继续盲点。请手动返回大厅后核对游戏状态。"
                    .into(),
            );
        }
        let now = Instant::now();
        if now >= exit_deadline {
            return Err(format!(
                "香肠伯页面返回后 {} 秒内未识别到游戏大厅或可用主页按钮；已停止，未继续盲点。请手动返回大厅后核对游戏状态。",
                secs_text(limits.exit_wait)
            ));
        }
        thread::sleep(limits.poll.min(exit_deadline - now));
    }
}

fn finish_closed<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    deadline: Instant,
    limits: Limits,
    tpl: &Templates,
    closed_frame: &Frame,
    notes: &mut Vec<String>,
) -> Result<Frame, String> {
    tap_canvas(adb, device, closed_frame, BACK_POINT)?;
    notes.push("已点击香肠伯关闭页左下返回图标。".into());
    return_to_lobby(adb, device, deadline, limits, tpl, notes)
}

/// Claims today's free sausage-bowl stamina once and returns to the game lobby.
///
/// Starting from the lobby it opens the 香肠伯 page; starting on the 香肠伯 page
/// itself it continues there. A lobby without the entry returns
/// SausageStatus::EntryMissing without tapping anything. Any other screen is an
/// error, as is a missing receipt after the roll button was clicked.
pub fn run<T: Transport>(adb: &Adb<T>, device: &Device) -> Result<SausageOutcome, String> {
    run_with_limits(adb, device, DEFAULT_LIMITS)
}

fn run_with_limits<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    limits: Limits,
) -> Result<SausageOutcome, String> {
    let tpl = templates()?;
    let started = Instant::now();
    let deadline = started + limits.flow;
    let mut notes: Vec<String> = Vec::new();

    let first = adb.screenshot(device)?;
    let _frame = if is_lobby(tpl, &first) {
        let entry_deadline = (Instant::now() + limits.entry_wait).min(deadline);
        let mut current = first;
        loop {
            if !is_lobby(tpl, &current) {
                return Err("等待香肠伯入口期间离开了游戏大厅：请停留在游戏大厅后重试。".into());
            }
            if has_entry(tpl, &current) {
                break;
            }
            let now = Instant::now();
            if now >= entry_deadline {
                notes.push(
                    "游戏大厅未出现香肠伯入口（可能今日已领取或活动未开放），未点击任何按钮。"
                        .into(),
                );
                return Ok(SausageOutcome {
                    frame: current,
                    elapsed: started.elapsed(),
                    status: SausageStatus::EntryMissing,
                    notes,
                });
            }
            thread::sleep(limits.poll.min(entry_deadline - now));
            current = adb.screenshot(device)?;
        }
        tap_canvas(adb, device, &current, ENTRY_POINT)?;
        notes.push("已点击游戏大厅右侧“香肠伯”入口。".into());
        wait_for(adb, device, deadline, limits, "香肠伯页面", |f| {
            is_sausage_page(tpl, f)
        })?
    } else if is_sausage_page(tpl, &first) {
        notes.push("当前已停留在香肠伯页面，未点击大厅入口。".into());
        first
    } else {
        return Err(
            "当前画面既不是游戏大厅也不是香肠伯页面：请先完成登录并停留在游戏大厅（或手动打开香肠伯页面）后重试。"
                .into(),
        );
    };

    let state_frame = wait_for(
        adb,
        device,
        deadline,
        limits,
        "香肠伯页面加载完成（出现领奖按钮或已领取横幅）",
        |f| is_open_page(tpl, f) || is_closed_page(tpl, f),
    )?;

    let (status, closed_frame) = if is_open_page(tpl, &state_frame) {
        // Only the free roll button is clicked. The paid "直接领香肠" button is
        // never touched: no orange-button predicate exists in this module.
        tap_canvas(adb, device, &state_frame, DICE_POINT)?;
        notes.push("已点击“掷骰拼一波”一次（每日免费，体力 +20~180），未使用“直接领香肠”。".into());
        let mut outcome = wait_after_roll(adb, device, deadline, limits, tpl)?;
        if is_reward_overlay(tpl, &outcome) {
            tap_canvas(adb, device, &outcome, REWARD_DISMISS_POINT)?;
            notes.push("已核对“获得奖励”收据（两条绿色虚线条）并点击空白处关闭。".into());
            outcome = wait_for(
                adb,
                device,
                deadline,
                limits,
                "关闭收据后的体力结算结果页",
                |f| {
                    !is_reward_overlay(tpl, f) && (is_result_page(tpl, f) || is_closed_page(tpl, f))
                },
            )?;
        }
        if is_result_page(tpl, &outcome) {
            tap_canvas(adb, device, &outcome, BACK_POINT)?;
            notes.push("已核对体力结算结果页（含“获得体力”紫色条）并点击左下返回。".into());
            let closed = wait_for(
                adb,
                device,
                deadline,
                limits,
                "返回后的香肠伯关闭页（“目前非活动时间或已完成香肠领取”）",
                |f| is_closed_page(tpl, f),
            )?;
            notes.push("已确认香肠伯页面显示“目前非活动时间或已完成香肠领取”。".into());
            (SausageStatus::Claimed, closed)
        } else {
            notes.push(
                "点击“掷骰拼一波”后未观察到领奖收据或结算结果页，页面直接显示“目前非活动时间或已完成香肠领取”；本次是否获得体力未得到画面确认，请自行核对体力。"
                    .into(),
            );
            (SausageStatus::Closed, outcome)
        }
    } else {
        notes.push("香肠伯页面显示“目前非活动时间或已完成香肠领取”，未点击任何领奖按钮。".into());
        (SausageStatus::Closed, state_frame)
    };

    let lobby = finish_closed(
        adb,
        device,
        deadline,
        limits,
        tpl,
        &closed_frame,
        &mut notes,
    )?;
    Ok(SausageOutcome {
        frame: lobby,
        elapsed: started.elapsed(),
        status,
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adb::{Adb, Device, Frame, Transport};
    use std::cell::RefCell;

    const SERIAL: &str = "127.0.0.1:16384";

    fn opaque_frame() -> Frame {
        let mut bgra = Vec::with_capacity((CANVAS.0 * CANVAS.1 * 4) as usize);
        for _ in 0..(CANVAS.0 * CANVAS.1) {
            bgra.extend_from_slice(&[40, 40, 40, 255]);
        }
        Frame {
            width: CANVAS.0,
            height: CANVAS.1,
            bgra,
        }
    }

    fn paste(dst: &mut Frame, src: &Frame, x: u32, y: u32) {
        for sy in 0..src.height {
            for sx in 0..src.width {
                let di = (((y + sy) * dst.width + x + sx) * 4) as usize;
                let si = ((sy * src.width + sx) * 4) as usize;
                dst.bgra[di..di + 4].copy_from_slice(&src.bgra[si..si + 4]);
            }
        }
    }

    fn fill(dst: &mut Frame, roi: [u32; 4], bgra: [u8; 4]) {
        let [rx, ry, rw, rh] = roi;
        for y in ry..ry + rh {
            for x in rx..rx + rw {
                let i = ((y * dst.width + x) * 4) as usize;
                dst.bgra[i..i + 4].copy_from_slice(&bgra);
            }
        }
    }

    fn page(tpl: &Templates, parts: &[(&Frame, [u32; 4])]) -> Frame {
        let _ = tpl;
        let mut shot = opaque_frame();
        for (src, area) in parts {
            paste(&mut shot, src, area[0], area[1]);
        }
        shot
    }

    fn open_frame(tpl: &Templates) -> Frame {
        let mut shot = page(tpl, &[(&tpl.title, TITLE_AREA), (&tpl.bolt, BOLT_AREA)]);
        // RGB(245, 220, 60): the yellow roll button "掷骰拼一波".
        fill(&mut shot, YELLOW_BUTTON_ROI, [60, 220, 245, 255]);
        shot
    }

    fn overlay_frame() -> Frame {
        let mut shot = opaque_frame();
        // RGB(16, 220, 150): the two green dashed stripes of the reward receipt.
        fill(&mut shot, REWARD_STRIPE_TOP_ROI, [150, 220, 16, 255]);
        fill(&mut shot, REWARD_STRIPE_BOTTOM_ROI, [150, 220, 16, 255]);
        shot
    }

    fn result_frame(tpl: &Templates) -> Frame {
        let mut shot = page(tpl, &[(&tpl.back_result, BACK_RESULT_AREA)]);
        // RGB(130, 60, 220): the purple "获得体力" bar on the result page.
        fill(&mut shot, RESULT_BAR_ROI, [220, 60, 130, 255]);
        shot
    }

    fn closed_frame(tpl: &Templates) -> Frame {
        page(
            tpl,
            &[
                (&tpl.title, TITLE_AREA),
                (&tpl.bolt, BOLT_AREA),
                (&tpl.banner, BANNER_AREA),
                (&tpl.back_closed, BACK_CLOSED_AREA),
            ],
        )
    }

    fn png_bytes(shot: &Frame) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut enc = png::Encoder::new(&mut bytes, shot.width, shot.height);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().unwrap();
        let mut rgb = Vec::with_capacity((shot.width * shot.height * 3) as usize);
        for px in shot.bgra.as_chunks::<4>().0 {
            rgb.extend_from_slice(&[px[2], px[1], px[0]]);
        }
        writer.write_image_data(&rgb).unwrap();
        writer.finish().unwrap();
        bytes
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Stage {
        Lobby,
        LobbyNoEntry,
        Open,
        Overlay,
        Result,
        Closed,
        StoryWithHome,
        MainTab,
        Unknown,
    }

    struct FakeScene {
        stage: Stage,
        direct_exit: bool,
        entry_to_closed: bool,
        roll_stuck: bool,
        roll_to_closed: bool,
        taps: Vec<(u32, u32)>,
        backs: u32,
        unexpected: Vec<String>,
    }

    struct Fake(RefCell<FakeScene>);

    impl Fake {
        fn new(stage: Stage) -> Self {
            Fake(RefCell::new(FakeScene {
                stage,
                direct_exit: false,
                entry_to_closed: false,
                roll_stuck: false,
                roll_to_closed: false,
                taps: Vec::new(),
                backs: 0,
                unexpected: Vec::new(),
            }))
        }

        fn screen(&self) -> Vec<u8> {
            let tpl = templates().unwrap();
            let scene = self.0.borrow();
            let shot = match scene.stage {
                Stage::Lobby => page(
                    tpl,
                    &[
                        (&tpl.lobby_party, LOBBY_ANCHOR_AREA),
                        (&tpl.entry, ENTRY_AREA),
                    ],
                ),
                Stage::LobbyNoEntry => page(tpl, &[(&tpl.lobby_party, LOBBY_ANCHOR_AREA)]),
                Stage::Open => open_frame(tpl),
                Stage::Overlay => overlay_frame(),
                Stage::Result => result_frame(tpl),
                Stage::Closed => closed_frame(tpl),
                Stage::StoryWithHome => page(tpl, &[(&tpl.home, HOME_ICON_AREA)]),
                Stage::MainTab | Stage::Unknown => opaque_frame(),
            };
            png_bytes(&shot)
        }

        fn hit(point: (u32, u32), target: (u32, u32)) -> bool {
            (point.0 as i64 - target.0 as i64).abs() <= 8
                && (point.1 as i64 - target.1 as i64).abs() <= 8
        }

        fn handle_tap(&self, x: u32, y: u32) {
            let mut scene = self.0.borrow_mut();
            scene.taps.push((x, y));
            let stage = scene.stage;
            let point = (x, y);
            let next = match stage {
                Stage::Lobby if Self::hit(point, ENTRY_POINT) => {
                    if scene.entry_to_closed {
                        Stage::Closed
                    } else {
                        Stage::Open
                    }
                }
                Stage::Open if Self::hit(point, DICE_POINT) => {
                    if scene.roll_stuck {
                        Stage::Open
                    } else if scene.roll_to_closed {
                        Stage::Closed
                    } else {
                        Stage::Overlay
                    }
                }
                Stage::Overlay if Self::hit(point, REWARD_DISMISS_POINT) => Stage::Result,
                Stage::Result if Self::hit(point, BACK_POINT) => Stage::Closed,
                Stage::Closed if Self::hit(point, BACK_POINT) => {
                    if scene.direct_exit {
                        Stage::Lobby
                    } else {
                        Stage::StoryWithHome
                    }
                }
                Stage::StoryWithHome if Self::hit(point, HOME_POINT) => Stage::MainTab,
                stage => {
                    scene
                        .unexpected
                        .push(format!("tap ({x}, {y}) on {stage:?}"));
                    stage
                }
            };
            scene.stage = next;
        }
    }

    impl Transport for Fake {
        fn run(&self, args: &[&str]) -> Result<Vec<u8>, String> {
            if args == ["devices", "-l"] {
                let list = format!(
                    "List of devices attached\n{SERIAL} device model:Pixel transport_id:5\n"
                );
                return Ok(list.into_bytes());
            }
            if args.len() < 2 || args[1] != SERIAL {
                return Err(format!("unexpected adb command: {}", args.join(" ")));
            }
            let rest = &args[2..];
            match rest {
                ["get-state"] => Ok(b"device".to_vec()),
                ["shell", "getprop", "ro.build.version.sdk"] => Ok(b"34".to_vec()),
                ["shell", "getprop", "ro.build.version.release"] => Ok(b"14".to_vec()),
                ["exec-out", "screencap", "-p"] => Ok(self.screen()),
                ["shell", "input", "tap", x, y] => {
                    let x: u32 = x.parse().map_err(|_| "bad tap x".to_owned())?;
                    let y: u32 = y.parse().map_err(|_| "bad tap y".to_owned())?;
                    self.handle_tap(x, y);
                    Ok(Vec::new())
                }
                ["shell", "input", "keyevent", "4"] => {
                    let mut scene = self.0.borrow_mut();
                    scene.backs += 1;
                    if scene.stage == Stage::MainTab {
                        scene.stage = Stage::Lobby;
                    } else {
                        let stage = scene.stage;
                        scene.unexpected.push(format!("back on {stage:?}"));
                    }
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

    fn fast_limits() -> Limits {
        Limits {
            step: Duration::from_millis(120),
            flow: Duration::from_secs(5),
            entry_wait: Duration::from_millis(80),
            exit_wait: Duration::from_millis(150),
            home_main_wait: Duration::from_millis(120),
            main_back_wait: Duration::from_millis(120),
            poll: Duration::from_millis(10),
        }
    }

    #[test]
    fn bundled_templates_identify_each_screen() {
        let tpl = templates().unwrap();
        let lobby = page(tpl, &[(&tpl.lobby_party, LOBBY_ANCHOR_AREA)]);
        assert!(is_lobby(tpl, &lobby));
        assert!(!has_entry(tpl, &lobby));
        assert!(!is_sausage_page(tpl, &lobby));
        assert!(!is_closed_page(tpl, &lobby));
        assert!(!is_result_page(tpl, &lobby));

        let lobby_entry = page(
            tpl,
            &[
                (&tpl.lobby_party, LOBBY_ANCHOR_AREA),
                (&tpl.entry, ENTRY_AREA),
            ],
        );
        assert!(is_lobby(tpl, &lobby_entry));
        assert!(has_entry(tpl, &lobby_entry));

        let open = open_frame(tpl);
        assert!(is_open_page(tpl, &open));
        assert!(!is_closed_page(tpl, &open));
        assert!(!is_reward_overlay(tpl, &open));
        assert!(!is_result_page(tpl, &open));
        assert!(!is_lobby(tpl, &open));

        let overlay = overlay_frame();
        assert!(is_reward_overlay(tpl, &overlay));
        assert!(!is_result_page(tpl, &overlay));

        let result = result_frame(tpl);
        assert!(is_result_page(tpl, &result));
        assert!(!is_reward_overlay(tpl, &result));
        assert!(!is_open_page(tpl, &result));
        assert!(!is_closed_page(tpl, &result));

        let closed = closed_frame(tpl);
        assert!(is_sausage_page(tpl, &closed));
        assert!(is_closed_page(tpl, &closed));
        assert!(!is_open_page(tpl, &closed));
        assert!(!is_result_page(tpl, &closed));
        assert!(!is_lobby(tpl, &closed));

        let home = page(tpl, &[(&tpl.home, HOME_ICON_AREA)]);
        assert!(home_icon_present(tpl, &home));
        assert!(!is_lobby(tpl, &home));
    }

    #[test]
    fn claims_free_roll_once_and_returns_via_offline_home_path() {
        let adb = Adb(Fake::new(Stage::Lobby));
        let out = run_with_limits(&adb, &device(), fast_limits()).unwrap();
        assert_eq!(out.status, SausageStatus::Claimed);
        assert_eq!(out.status.label(), "已领取");
        assert!(is_lobby(templates().unwrap(), &out.frame));
        assert!(out.notes.iter().any(|n| n.contains("已确认香肠伯页面显示")));
        assert!(out.notes.iter().any(|n| n.contains("已返回游戏大厅")));
        let scene = adb.0 .0.borrow();
        assert!(scene.unexpected.is_empty(), "{:?}", scene.unexpected);
        assert_eq!(scene.stage, Stage::Lobby);
        assert_eq!(
            scene.taps,
            vec![
                ENTRY_POINT,
                DICE_POINT,
                REWARD_DISMISS_POINT,
                BACK_POINT,
                BACK_POINT,
                HOME_POINT
            ]
        );
        assert_eq!(scene.backs, 1);
    }

    #[test]
    fn claims_free_roll_and_returns_directly_when_back_reaches_lobby() {
        let fake = Fake::new(Stage::Lobby);
        fake.0.borrow_mut().direct_exit = true;
        let adb = Adb(fake);
        let out = run_with_limits(&adb, &device(), fast_limits()).unwrap();
        assert_eq!(out.status, SausageStatus::Claimed);
        let scene = adb.0 .0.borrow();
        assert!(scene.unexpected.is_empty(), "{:?}", scene.unexpected);
        assert_eq!(scene.stage, Stage::Lobby);
        assert_eq!(
            scene.taps,
            vec![
                ENTRY_POINT,
                DICE_POINT,
                REWARD_DISMISS_POINT,
                BACK_POINT,
                BACK_POINT
            ]
        );
        assert_eq!(scene.backs, 0);
    }

    #[test]
    fn starts_on_open_page_and_claims_without_tapping_lobby_entry() {
        let adb = Adb(Fake::new(Stage::Open));
        let out = run_with_limits(&adb, &device(), fast_limits()).unwrap();
        assert_eq!(out.status, SausageStatus::Claimed);
        let scene = adb.0 .0.borrow();
        assert!(scene.unexpected.is_empty(), "{:?}", scene.unexpected);
        assert_eq!(
            scene.taps,
            vec![
                DICE_POINT,
                REWARD_DISMISS_POINT,
                BACK_POINT,
                BACK_POINT,
                HOME_POINT
            ]
        );
        assert_eq!(scene.backs, 1);
    }

    #[test]
    fn enters_from_lobby_closed_page_neither_rolls_nor_uses_paid_button() {
        let fake = Fake::new(Stage::Lobby);
        {
            let mut scene = fake.0.borrow_mut();
            scene.entry_to_closed = true;
            scene.direct_exit = true;
        }
        let adb = Adb(fake);
        let out = run_with_limits(&adb, &device(), fast_limits()).unwrap();
        assert_eq!(out.status, SausageStatus::Closed);
        assert!(out.notes.iter().any(|n| n.contains("未点击任何领奖按钮")));
        let scene = adb.0 .0.borrow();
        assert!(scene.unexpected.is_empty(), "{:?}", scene.unexpected);
        assert_eq!(scene.stage, Stage::Lobby);
        assert_eq!(scene.taps, vec![ENTRY_POINT, BACK_POINT]);
        assert_eq!(scene.backs, 0);
    }

    #[test]
    fn lobby_without_entry_reports_entry_missing_without_tapping() {
        let adb = Adb(Fake::new(Stage::LobbyNoEntry));
        let out = run_with_limits(&adb, &device(), fast_limits()).unwrap();
        assert_eq!(out.status, SausageStatus::EntryMissing);
        assert!(is_lobby(templates().unwrap(), &out.frame));
        assert!(out.notes.iter().any(|n| n.contains("未点击任何按钮")));
        let scene = adb.0 .0.borrow();
        assert!(scene.unexpected.is_empty(), "{:?}", scene.unexpected);
        assert!(scene.taps.is_empty());
        assert_eq!(scene.backs, 0);
    }

    #[test]
    fn rejects_other_screen_without_touching_device() {
        let adb = Adb(Fake::new(Stage::Unknown));
        let err = run_with_limits(&adb, &device(), fast_limits()).unwrap_err();
        assert!(
            err.contains("当前画面既不是游戏大厅也不是香肠伯页面"),
            "{err}"
        );
        let scene = adb.0 .0.borrow();
        assert!(scene.unexpected.is_empty(), "{:?}", scene.unexpected);
        assert!(scene.taps.is_empty());
        assert_eq!(scene.backs, 0);
    }

    #[test]
    fn roll_timeout_stops_after_single_click_without_retry() {
        let fake = Fake::new(Stage::Open);
        fake.0.borrow_mut().roll_stuck = true;
        let adb = Adb(fake);
        let err = run_with_limits(&adb, &device(), fast_limits()).unwrap_err();
        assert!(err.contains("已点击一次“掷骰拼一波”"), "{err}");
        assert!(err.contains("不会重复点击"), "{err}");
        let scene = adb.0 .0.borrow();
        assert!(scene.unexpected.is_empty(), "{:?}", scene.unexpected);
        assert_eq!(scene.taps, vec![DICE_POINT]);
        assert_eq!(scene.backs, 0);
    }

    #[test]
    fn roll_ending_on_closed_page_without_receipt_is_not_reported_as_verified() {
        let fake = Fake::new(Stage::Open);
        fake.0.borrow_mut().roll_to_closed = true;
        let adb = Adb(fake);
        let out = run_with_limits(&adb, &device(), fast_limits()).unwrap();
        assert_eq!(out.status, SausageStatus::Closed);
        assert!(out.notes.iter().any(|n| n.contains("未得到画面确认")));
        let scene = adb.0 .0.borrow();
        assert!(scene.unexpected.is_empty(), "{:?}", scene.unexpected);
        assert_eq!(scene.taps, vec![DICE_POINT, BACK_POINT, HOME_POINT]);
        assert_eq!(scene.backs, 1);
    }
}
