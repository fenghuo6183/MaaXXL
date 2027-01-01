//! 任务（每日任务）：进入任务界面，领取进度 20 的 20 体力绿宝箱，并点击一次「一键领取」，最后返回大厅。
//!
//! 所有页面与按钮均先用模板或颜色判据确认再点击；「一键领取」和宝箱点击只触发一次，
//! 结果不明时直接报错停止，不重复点击。奖励弹层判据与关闭点沿用当前版本市集实测值。
use crate::adb::{decode, Adb, Device, Frame, Transport, MIN_API};
use crate::login::match_rms;
use crate::sortie;
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

const CANVAS: (u32, u32) = (1080, 1920);

// 模板区域（1080×1920 基准，来自当前版本实拍任务页 / 大厅）。
const HEADER_AREA: [u32; 4] = [0, 55, 360, 130];
const BACK_AREA: [u32; 4] = [0, 1768, 124, 100];
const ONEKEY_AREA: [u32; 4] = [418, 1775, 244, 82];
const CHEST20_AREA: [u32; 4] = [329, 475, 48, 40];
const LOBBY_QUEST_AREA: [u32; 4] = [942, 535, 68, 110];
const CHEST20_GLOW_ROI: [u32; 4] = [303, 457, 99, 68];
const DAILY_TAB_ROI: [u32; 4] = [0, 1660, 360, 80];
const REWARD_TOP_ROI: [u32; 4] = [0, 726, 1080, 24];
const REWARD_BOTTOM_ROI: [u32; 4] = [0, 1176, 1080, 24];
const CLAIM_ROWS_ROI: [u32; 4] = [650, 560, 380, 1080];

// 点击点（由匹配到的模板区域中心 / 当前版本实测按钮中心换算）。
const fn area_center(area: [u32; 4]) -> (u32, u32) {
    (area[0] + area[2] / 2, area[1] + area[3] / 2)
}
const LOBBY_QUEST_POINT: (u32, u32) = area_center(LOBBY_QUEST_AREA);
const ONEKEY_POINT: (u32, u32) = area_center(ONEKEY_AREA);
const BACK_POINT: (u32, u32) = area_center(BACK_AREA);
const REWARD_CLOSE_POINT: (u32, u32) = (540, 1824);

const PAGE_MAX_RMS: f64 = 30.0;
const PLAIN_MAX_RMS: f64 = 20.0;
const CHEST_LOCATE_MAX_RMS: f64 = 60.0;
const CHEST_SHIFT_RADIUS: i32 = 10;
const LOBBY_QUEST_MAX_RMS: f64 = 35.0;
const DAILY_TAB_MIN_RATIO: f64 = 0.4;
const CHEST20_GLOW_MIN_1080: u32 = 270;
const REWARD_STRIPE_MIN_1080: u32 = 4500;
const ROW_MIN_WIDTH_1080: u32 = 120;
const ROW_MIN_HEIGHT_1080: u32 = 40;
const ROW_MIN_AREA_1080: u32 = 2500;

const POLL: Duration = Duration::from_millis(350);
const STEP_TIMEOUT: Duration = Duration::from_secs(15);
const FLOW_TIMEOUT: Duration = Duration::from_secs(150);
const POPUP_TIMEOUT: Duration = Duration::from_secs(8);
const POST_TAP_SETTLE: Duration = Duration::from_millis(900);
const CLAIM_VERIFY_TIMEOUT: Duration = Duration::from_secs(5);

/// 一次任务流程的结果。
#[derive(Clone, Debug)]
pub struct QuestOutcome {
    pub elapsed: Duration,
    /// 流程结束时是否已确认进度 20 宝箱为已领取状态（即已拿到 20 体力）。
    pub chest20_claimed: bool,
    /// 本次流程是否实际点击并领取了进度 20 宝箱（已领取时跳过，不点击）。
    pub chest20_clicked: bool,
    /// 进度 20 宝箱在流程开始时是否已经是已领取状态。
    pub chest20_initially_claimed: bool,
    /// 是否已点击一次「一键领取」。
    pub onekey_clicked: bool,
    /// 点击「一键领取」后是否识别到奖励弹层。
    pub onekey_reward_popup: bool,
    pub notes: Vec<String>,
}

struct Templates {
    header: Frame,
    back: Frame,
    onekey: Frame,
    chest_plain: Frame,
    lobby_quest: Frame,
}

fn templates() -> Result<&'static Templates, String> {
    static TEMPLATES: OnceLock<Result<Templates, String>> = OnceLock::new();
    TEMPLATES
        .get_or_init(|| {
            Ok(Templates {
                header: decode(crate::resources::template("quest/quest_header.png")?)
                    .map_err(|e| format!("任务页头模板损坏：{e}"))?,
                back: decode(crate::resources::template("quest/quest_back.png")?)
                    .map_err(|e| format!("任务返回按钮模板损坏：{e}"))?,
                onekey: decode(crate::resources::template("quest/quest_onekey.png")?)
                    .map_err(|e| format!("一键领取按钮模板损坏：{e}"))?,
                chest_plain: decode(crate::resources::template("quest/quest_chest_plain.png")?)
                    .map_err(|e| format!("进度宝箱模板损坏：{e}"))?,
                lobby_quest: decode(crate::resources::template("quest/lobby_quest.png")?)
                    .map_err(|e| format!("大厅任务入口模板损坏：{e}"))?,
            })
        })
        .as_ref()
        .map_err(Clone::clone)
}

fn area_matches(frame: &Frame, template: &Frame, area: [u32; 4], max_rms: f64) -> bool {
    match_rms(frame, template, area, CANVAS) <= max_rms
}

fn frame_roi(frame: &Frame, roi: [u32; 4]) -> (u32, u32, u32, u32) {
    if frame.width == 0 || frame.height == 0 {
        return (0, 0, 0, 0);
    }
    let map_x = |v: u32, ceil: bool| -> u32 {
        let raw = v as f64 * frame.width as f64 / CANVAS.0 as f64;
        let v = if ceil { raw.ceil() } else { raw.floor() };
        v.clamp(0.0, frame.width as f64) as u32
    };
    let map_y = |v: u32, ceil: bool| -> u32 {
        let raw = v as f64 * frame.height as f64 / CANVAS.1 as f64;
        let v = if ceil { raw.ceil() } else { raw.floor() };
        v.clamp(0.0, frame.height as f64) as u32
    };
    (
        map_x(roi[0], false),
        map_y(roi[1], false),
        map_x(roi[0].saturating_add(roi[2]), true),
        map_y(roi[1].saturating_add(roi[3]), true),
    )
}

fn count_where<F: Fn(u8, u8, u8) -> bool>(frame: &Frame, roi: [u32; 4], pred: F) -> u64 {
    let (x0, y0, x1, y1) = frame_roi(frame, roi);
    let mut count = 0_u64;
    for y in y0..y1 {
        for x in x0..x1 {
            let p = ((y * frame.width + x) * 4) as usize;
            let (b, g, r) = (frame.bgra[p], frame.bgra[p + 1], frame.bgra[p + 2]);
            if pred(r, g, b) {
                count += 1;
            }
        }
    }
    count
}

fn area_ratio(frame: &Frame) -> f64 {
    (frame.width as f64 / CANVAS.0 as f64) * (frame.height as f64 / CANVAS.1 as f64)
}

fn scaled_min(base_1080: u32, frame: &Frame) -> u64 {
    ((base_1080 as f64) * area_ratio(frame)).round().max(1.0) as u64
}

fn daily_tab_magenta_ratio(frame: &Frame) -> f64 {
    let (x0, y0, x1, y1) = frame_roi(frame, DAILY_TAB_ROI);
    let total = (x1.saturating_sub(x0) as u64).saturating_mul(y1.saturating_sub(y0) as u64);
    if total == 0 {
        return 0.0;
    }
    let hits = count_where(frame, DAILY_TAB_ROI, |r, g, b| {
        (190..=216).contains(&r) && g <= 15 && (208..=237).contains(&b)
    });
    hits as f64 / total as f64
}

fn is_daily_page(tpl: &Templates, frame: &Frame) -> bool {
    area_matches(frame, &tpl.header, HEADER_AREA, PAGE_MAX_RMS)
        && area_matches(frame, &tpl.back, BACK_AREA, PAGE_MAX_RMS)
        && daily_tab_magenta_ratio(frame) >= DAILY_TAB_MIN_RATIO
}

fn is_quest_entry(tpl: &Templates, frame: &Frame) -> bool {
    area_matches(
        frame,
        &tpl.lobby_quest,
        LOBBY_QUEST_AREA,
        LOBBY_QUEST_MAX_RMS,
    )
}

fn reward_popup(frame: &Frame) -> bool {
    let green =
        |r: u8, g: u8, b: u8| r <= 48 && (162..=248).contains(&g) && (100..=224).contains(&b);
    let need = scaled_min(REWARD_STRIPE_MIN_1080, frame);
    count_where(frame, REWARD_TOP_ROI, green) >= need
        && count_where(frame, REWARD_BOTTOM_ROI, green) >= need
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChestState {
    Claimed,
    Claimable { point: (u32, u32) },
    Locked,
}

fn shift_area(area: [u32; 4], dx: i32, dy: i32) -> Option<[u32; 4]> {
    let x = i64::from(area[0]) + i64::from(dx);
    let y = i64::from(area[1]) + i64::from(dy);
    if x < 0 || y < 0 {
        return None;
    }
    Some([x as u32, y as u32, area[2], area[3]])
}

/// 小范围平移搜索模板最佳位置，返回 (RMS, dx, dy)。
fn match_rms_near(
    image: &Frame,
    template: &Frame,
    area: [u32; 4],
    radius: i32,
) -> Option<(f64, i32, i32)> {
    let mut best = f64::INFINITY;
    let mut at = (0_i32, 0_i32);
    let mut found = false;
    let mut dy = -radius;
    while dy <= radius {
        let mut dx = -radius;
        while dx <= radius {
            if let Some(shifted) = shift_area(area, dx, dy) {
                let rms = match_rms(image, template, shifted, CANVAS);
                if rms < best {
                    best = rms;
                    at = (dx, dy);
                    found = true;
                }
            }
            dx += 2;
        }
        dy += 2;
    }
    for fy in -1..=1 {
        for fx in -1..=1 {
            if let Some(shifted) = shift_area(area, at.0 + fx, at.1 + fy) {
                let rms = match_rms(image, template, shifted, CANVAS);
                if rms < best {
                    best = rms;
                    at = (at.0 + fx, at.1 + fy);
                    found = true;
                }
            }
        }
    }
    found.then_some((best, at.0, at.1))
}

fn chest20_state(tpl: &Templates, frame: &Frame) -> ChestState {
    let Some((rms, dx, dy)) =
        match_rms_near(frame, &tpl.chest_plain, CHEST20_AREA, CHEST_SHIFT_RADIUS)
    else {
        return ChestState::Locked;
    };
    if rms > CHEST_LOCATE_MAX_RMS {
        return ChestState::Locked;
    }
    let glow = count_where(frame, CHEST20_GLOW_ROI, |r, g, b| {
        r <= 140 && (165..=255).contains(&g) && (145..=245).contains(&b)
    }) >= scaled_min(CHEST20_GLOW_MIN_1080, frame);
    if glow {
        let cx =
            (CHEST20_AREA[0] as i64 + i64::from(dx) + i64::from(CHEST20_AREA[2] / 2)).max(0) as u32;
        let cy =
            (CHEST20_AREA[1] as i64 + i64::from(dy) + i64::from(CHEST20_AREA[3] / 2)).max(0) as u32;
        return ChestState::Claimable { point: (cx, cy) };
    }
    if rms <= PLAIN_MAX_RMS {
        ChestState::Claimed
    } else {
        ChestState::Locked
    }
}

/// 右侧任务列表里是否存在黄色「领取」按钮（宽 >=120、高 >=40、像素 >=2500 的连通块，
/// 1080×1920 基准，按当前帧分辨率缩放）。
fn has_claimable_row(frame: &Frame) -> bool {
    let (x0, y0, x1, y1) = frame_roi(frame, CLAIM_ROWS_ROI);
    let w = x1.saturating_sub(x0) as usize;
    let h = y1.saturating_sub(y0) as usize;
    if w == 0 || h == 0 {
        return false;
    }
    let mut mask = vec![false; w * h];
    for ry in 0..h {
        for rx in 0..w {
            let x = x0 + rx as u32;
            let y = y0 + ry as u32;
            let p = ((y * frame.width + x) * 4) as usize;
            let (b, g, r) = (frame.bgra[p], frame.bgra[p + 1], frame.bgra[p + 2]);
            if r > 200 && g > 150 && b < 110 {
                mask[ry * w + rx] = true;
            }
        }
    }
    let sx = frame.width as f64 / CANVAS.0 as f64;
    let sy = frame.height as f64 / CANVAS.1 as f64;
    let min_w = ((ROW_MIN_WIDTH_1080 as f64) * sx).round().max(1.0) as usize;
    let min_h = ((ROW_MIN_HEIGHT_1080 as f64) * sy).round().max(1.0) as usize;
    let min_area = ((ROW_MIN_AREA_1080 as f64) * sx * sy).round().max(1.0) as usize;
    let mut seen = vec![false; w * h];
    for start in 0..w * h {
        if !mask[start] || seen[start] {
            continue;
        }
        seen[start] = true;
        let mut stack = vec![start];
        let (mut min_x, mut max_x, mut min_y, mut max_y) = (w, 0_usize, h, 0_usize);
        let mut area = 0_usize;
        while let Some(idx) = stack.pop() {
            area += 1;
            let rx = idx % w;
            let ry = idx / w;
            min_x = min_x.min(rx);
            max_x = max_x.max(rx);
            min_y = min_y.min(ry);
            max_y = max_y.max(ry);
            let neighbors = [
                (rx.wrapping_sub(1), ry),
                (rx + 1, ry),
                (rx, ry.wrapping_sub(1)),
                (rx, ry + 1),
            ];
            for (nx, ny) in neighbors {
                if nx < w && ny < h {
                    let ni = ny * w + nx;
                    if mask[ni] && !seen[ni] {
                        seen[ni] = true;
                        stack.push(ni);
                    }
                }
            }
        }
        let cw = max_x - min_x + 1;
        let ch = max_y - min_y + 1;
        if cw >= min_w && ch >= min_h && area >= min_area {
            return true;
        }
    }
    false
}

fn settle() -> Duration {
    if cfg!(test) {
        Duration::from_millis(10)
    } else {
        POST_TAP_SETTLE
    }
}

fn popup_timeout() -> Duration {
    if cfg!(test) {
        Duration::from_millis(160)
    } else {
        POPUP_TIMEOUT
    }
}

fn claim_verify_timeout() -> Duration {
    if cfg!(test) {
        Duration::from_millis(160)
    } else {
        CLAIM_VERIFY_TIMEOUT
    }
}

fn wait_stage<T: Transport, F: Fn(&Frame) -> bool>(
    adb: &Adb<T>,
    device: &Device,
    deadline: Instant,
    stage: &str,
    matches: F,
) -> Result<Frame, String> {
    let step_deadline = deadline.min(Instant::now() + STEP_TIMEOUT);
    loop {
        let frame = adb.screenshot(device)?;
        if matches(&frame) {
            return Ok(frame);
        }
        let now = Instant::now();
        if now >= step_deadline {
            if now >= deadline {
                return Err(format!(
                    "任务流程超过 {} 秒仍未完成，等待{}时已停止。请确认 XXL 停留在正确画面后重试。",
                    FLOW_TIMEOUT.as_secs(),
                    stage
                ));
            }
            return Err(format!(
                "等待{}超时（{} 秒）。请确认模拟器已连接、XXL 在前台并停在正确画面后重试。",
                stage,
                STEP_TIMEOUT.as_secs()
            ));
        }
        thread::sleep(POLL.min(step_deadline - now));
    }
}

fn wait_reward_popup<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    deadline: Instant,
) -> Result<Option<Frame>, String> {
    let step_deadline = deadline.min(Instant::now() + popup_timeout());
    loop {
        let frame = adb.screenshot(device)?;
        if reward_popup(&frame) {
            return Ok(Some(frame));
        }
        let now = Instant::now();
        if now >= step_deadline {
            return Ok(None);
        }
        thread::sleep(POLL.min(step_deadline - now));
    }
}

/// 关闭奖励弹层并等待回到每日任务页（弹层已消失）。调用前必须已确认看到奖励弹层；
/// 若等候后画面已不是弹层，则只接受已经回到每日任务页，否则报错不盲点。
fn close_reward_popup<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    tpl: &Templates,
    deadline: Instant,
) -> Result<(), String> {
    thread::sleep(settle());
    let now = adb.screenshot(device)?;
    if reward_popup(&now) {
        sortie::tap_canvas(adb, device, &now, REWARD_CLOSE_POINT)?;
    } else if !is_daily_page(tpl, &now) {
        return Err(
            "奖励弹层出现后画面发生变化，无法确认关闭位置，已停止。请确认画面后重试。".into(),
        );
    }
    wait_stage(
        adb,
        device,
        deadline,
        "关闭奖励弹层后的每日任务页面",
        |f| is_daily_page(tpl, f) && !reward_popup(f),
    )
    .map(|_| ())
}

fn claim_chest20<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    tpl: &Templates,
    deadline: Instant,
    frame: &Frame,
    point: (u32, u32),
) -> Result<(), String> {
    sortie::tap_canvas(adb, device, frame, point)?;
    if wait_reward_popup(adb, device, deadline)?.is_none() {
        let now = adb.screenshot(device)?;
        if !reward_popup(&now) {
            return Err("已点击进度 20 体力宝箱，但未识别到奖励弹层，结果不确定，已停止且不会重复点击。请确认画面后重试。".into());
        }
    }
    close_reward_popup(adb, device, tpl, deadline)?;
    wait_stage(
        adb,
        device,
        deadline,
        "已变为已领取状态的进度 20 体力宝箱",
        |f| {
            is_daily_page(tpl, f)
                && !reward_popup(f)
                && chest20_state(tpl, f) == ChestState::Claimed
        },
    )?;
    Ok(())
}

fn wait_claimables_cleared<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    tpl: &Templates,
    deadline: Instant,
) -> Result<(), String> {
    let step_deadline = deadline.min(Instant::now() + claim_verify_timeout());
    loop {
        let frame = adb.screenshot(device)?;
        if is_daily_page(tpl, &frame) && !reward_popup(&frame) && !has_claimable_row(&frame) {
            return Ok(());
        }
        let now = Instant::now();
        if now >= step_deadline {
            return Err("已点击一次“一键领取”并关闭奖励弹层，但任务列表仍有可领取的“领取”按钮：已停止，不会重复点击。".into());
        }
        thread::sleep(POLL.min(step_deadline - now));
    }
}

fn finish_onekey_popup<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    tpl: &Templates,
    deadline: Instant,
    had_claimable: bool,
) -> Result<Frame, String> {
    close_reward_popup(adb, device, tpl, deadline)?;
    if had_claimable {
        wait_claimables_cleared(adb, device, tpl, deadline)?;
    }
    let stable = adb.screenshot(device)?;
    if !is_daily_page(tpl, &stable) || reward_popup(&stable) {
        return Err(
            "已点击“一键领取”并关闭奖励弹层，但未回到每日任务页面：无法确认结果，已停止。".into(),
        );
    }
    Ok(stable)
}

/// 点击一次「一键领取」，返回 (是否看到奖励弹层, 稳定后的每日任务页面)。
fn claim_onekey<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    tpl: &Templates,
    deadline: Instant,
    frame: &Frame,
) -> Result<(bool, Frame), String> {
    let had_claimable = has_claimable_row(frame);
    let onekey_enabled = area_matches(frame, &tpl.onekey, ONEKEY_AREA, PAGE_MAX_RMS);
    if had_claimable && !onekey_enabled {
        return Err(
            "任务列表显示有可领取奖励，但“一键领取”按钮不是可点击状态：已停止，不会点击。请确认画面后重试。"
                .into(),
        );
    }
    sortie::tap_canvas(adb, device, frame, ONEKEY_POINT)?;
    if wait_reward_popup(adb, device, deadline)?.is_some() {
        let stable = finish_onekey_popup(adb, device, tpl, deadline, had_claimable)?;
        return Ok((true, stable));
    }
    let now = adb.screenshot(device)?;
    if reward_popup(&now) {
        let stable = finish_onekey_popup(adb, device, tpl, deadline, had_claimable)?;
        return Ok((true, stable));
    }
    if !is_daily_page(tpl, &now) {
        return Err("已点击“一键领取”，但未识别到奖励弹层且画面不是每日任务页面：无法确认结果，已停止且不会重复点击。请确认画面后重试。".into());
    }
    if has_claimable_row(&now) {
        return Err("已点击一次“一键领取”，但未识别到奖励弹层且任务仍显示可领取：结果不确定，已停止且不会重复点击。请确认画面后重试。".into());
    }
    if had_claimable {
        return Err("已点击一次“一键领取”，但未识别到奖励弹层，无法确认奖励是否到账：已停止且不会重复点击。请确认画面后重试。".into());
    }
    Ok((false, now))
}

/// 从大厅或每日任务页进入任务流程：领取进度 20 宝箱（20 体力）、点击一次「一键领取」，返回大厅。
pub fn run<T: Transport>(adb: &Adb<T>, device: &Device) -> Result<QuestOutcome, String> {
    let version = adb.diagnose(device)?;
    if version.api < MIN_API {
        return Err("系统版本过低，请换用 Android 10（API 29）或更高版本。".into());
    }
    let started = Instant::now();
    let deadline = started + FLOW_TIMEOUT;
    let tpl = templates()?;
    let mut notes: Vec<String> = Vec::new();

    let first = adb.screenshot(device)?;
    let mut frame;
    if is_daily_page(tpl, &first) {
        frame = first;
        notes.push("已在每日任务页面。".into());
    } else if is_quest_entry(tpl, &first) {
        sortie::tap_canvas(adb, device, &first, LOBBY_QUEST_POINT)?;
        frame = wait_stage(adb, device, deadline, "每日任务页面", |f| {
            is_daily_page(tpl, f)
        })?;
        notes.push("已从大厅进入每日任务页面。".into());
    } else if sortie::is_lobby_frame(&first) {
        return Err(
            "当前在游戏大厅，但未识别到“任务”入口图标：请确认游戏版本与当前模板一致后重试。".into(),
        );
    } else {
        return Err("当前画面既不是每日任务页面也不是游戏大厅：请先完成登录并停留在大厅，或手动打开每日任务页面后重试。".into());
    }

    let mut chest20_initially_claimed = false;
    let mut chest20_clicked = false;
    let mut chest20_claimed = false;
    match chest20_state(tpl, &frame) {
        ChestState::Claimed => {
            chest20_initially_claimed = true;
            chest20_claimed = true;
            notes.push("进度 20 体力宝箱已是已领取状态，跳过点击。".into());
        }
        ChestState::Claimable { point } => {
            claim_chest20(adb, device, tpl, deadline, &frame, point)?;
            chest20_clicked = true;
            chest20_claimed = true;
            notes.push("已领取进度 20 体力宝箱（20 体力），并关闭奖励弹层。".into());
            frame = adb.screenshot(device)?;
            if !is_daily_page(tpl, &frame) {
                return Err("领取进度 20 宝箱后画面不是每日任务页面：无法继续，已停止。".into());
            }
        }
        ChestState::Locked => {
            notes.push("进度 20 体力宝箱尚未解锁或状态无法确认，先执行“一键领取”。".into());
        }
    }

    let (onekey_reward_popup, stable) = claim_onekey(adb, device, tpl, deadline, &frame)?;
    notes.push(if onekey_reward_popup {
        "已点击一次“一键领取”，识别到奖励弹层并关闭。".into()
    } else {
        "已点击一次“一键领取”，当前没有可领取的任务奖励。".into()
    });
    frame = stable;

    match chest20_state(tpl, &frame) {
        ChestState::Claimable { point } => {
            if chest20_clicked {
                return Err("进度 20 体力宝箱已领取后仍显示可领取：已停止，不会重复点击。".into());
            }
            claim_chest20(adb, device, tpl, deadline, &frame, point)?;
            chest20_clicked = true;
            chest20_claimed = true;
            notes.push("一键领取后进度 20 体力宝箱已可领取，已领取 20 体力并关闭奖励弹层。".into());
            frame = adb.screenshot(device)?;
            if !is_daily_page(tpl, &frame) {
                return Err("领取进度 20 宝箱后画面不是每日任务页面：无法继续，已停止。".into());
            }
        }
        ChestState::Claimed => {
            if !chest20_claimed {
                chest20_claimed = true;
                notes.push("一键领取后进度 20 体力宝箱已变为已领取状态。".into());
            }
        }
        ChestState::Locked => {
            if chest20_claimed {
                return Err("进度 20 体力宝箱已领取后状态无法确认：已停止。".into());
            }
            return Err("进度 20 体力宝箱尚未解锁，无法领取 20 体力；已停止任务流程。请先完成任务提升活跃度后重试。".into());
        }
    }

    if !is_daily_page(tpl, &frame) || reward_popup(&frame) {
        return Err("返回大厅前未能确认每日任务页面：已停止。".into());
    }
    sortie::tap_canvas(adb, device, &frame, BACK_POINT)?;
    wait_stage(adb, device, deadline, "返回后的游戏大厅", |frame| {
        sortie::is_lobby_frame(frame) || is_quest_entry(tpl, frame)
    })?;
    notes.push("已返回游戏大厅。".into());

    Ok(QuestOutcome {
        elapsed: started.elapsed(),
        chest20_claimed,
        chest20_clicked,
        chest20_initially_claimed,
        onekey_clicked: true,
        onekey_reward_popup,
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const SERIAL: &str = "127.0.0.1:16384";

    fn opaque_frame(width: u32, height: u32) -> Frame {
        Frame {
            width,
            height,
            bgra: vec![40, 40, 40, 255]
                .into_iter()
                .cycle()
                .take((width * height * 4) as usize)
                .collect(),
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

    fn fill_rect(dst: &mut Frame, roi: [u32; 4], bgra: [u8; 4]) {
        for y in roi[1]..roi[1] + roi[3] {
            for x in roi[0]..roi[0] + roi[2] {
                let i = ((y * dst.width + x) * 4) as usize;
                dst.bgra[i..i + 4].copy_from_slice(&bgra);
            }
        }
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

    fn lobby_frame(tpl: &Templates) -> Frame {
        let avatar = decode(include_bytes!("../assets/sortie/lobby_avatar.png")).unwrap();
        let mut shot = opaque_frame(CANVAS.0, CANVAS.1);
        paste(&mut shot, &avatar, 60, 60);
        paste(
            &mut shot,
            &tpl.lobby_quest,
            LOBBY_QUEST_AREA[0],
            LOBBY_QUEST_AREA[1],
        );
        shot
    }

    fn daily_frame(tpl: &Templates, chest: ChestStateKind, claimable_row: bool) -> Frame {
        let mut shot = opaque_frame(CANVAS.0, CANVAS.1);
        paste(&mut shot, &tpl.header, HEADER_AREA[0], HEADER_AREA[1]);
        paste(&mut shot, &tpl.onekey, ONEKEY_AREA[0], ONEKEY_AREA[1]);
        paste(&mut shot, &tpl.back, BACK_AREA[0], BACK_AREA[1]);
        fill_rect(&mut shot, DAILY_TAB_ROI, [220, 5, 200, 255]);
        match chest {
            ChestStateKind::Plain => {
                paste(
                    &mut shot,
                    &tpl.chest_plain,
                    CHEST20_AREA[0],
                    CHEST20_AREA[1],
                );
            }
            ChestStateKind::Glow => {
                fill_rect(&mut shot, CHEST20_GLOW_ROI, [180, 200, 10, 255]);
                paste(
                    &mut shot,
                    &tpl.chest_plain,
                    CHEST20_AREA[0],
                    CHEST20_AREA[1],
                );
            }
            ChestStateKind::None => {}
        }
        if claimable_row {
            fill_rect(&mut shot, [720, 763, 170, 60], [40, 190, 240, 255]);
        }
        shot
    }

    #[derive(Clone, Copy)]
    enum ChestStateKind {
        Plain,
        Glow,
        None,
    }

    fn popup_frame() -> Frame {
        let mut shot = opaque_frame(CANVAS.0, CANVAS.1);
        fill_rect(&mut shot, REWARD_TOP_ROI, [160, 200, 10, 255]);
        fill_rect(&mut shot, REWARD_BOTTOM_ROI, [160, 200, 10, 255]);
        shot
    }

    #[test]
    fn bundled_templates_and_pixel_rules_identify_screens_and_chest_states() {
        let tpl = templates().unwrap();
        let plain = daily_frame(tpl, ChestStateKind::Plain, true);
        assert!(is_daily_page(tpl, &plain));
        assert!(is_quest_entry(tpl, &lobby_frame(tpl)));
        assert!(!is_quest_entry(tpl, &plain));
        assert!(has_claimable_row(&plain));
        assert_eq!(chest20_state(tpl, &plain), ChestState::Claimed);
        assert!(!reward_popup(&plain));

        let no_row = daily_frame(tpl, ChestStateKind::Plain, false);
        assert!(is_daily_page(tpl, &no_row));
        assert!(!has_claimable_row(&no_row));

        let glow = daily_frame(tpl, ChestStateKind::Glow, true);
        assert!(is_daily_page(tpl, &glow));
        match chest20_state(tpl, &glow) {
            ChestState::Claimable { point } => assert_eq!(point, (353, 495)),
            other => panic!("expected claimable, got {other:?}"),
        }

        let locked = daily_frame(tpl, ChestStateKind::None, true);
        assert_eq!(chest20_state(tpl, &locked), ChestState::Locked);

        let popup = popup_frame();
        assert!(reward_popup(&popup));
        let mut half = opaque_frame(CANVAS.0, CANVAS.1);
        fill_rect(&mut half, REWARD_TOP_ROI, [160, 200, 10, 255]);
        assert!(!reward_popup(&half));
        assert!(!is_daily_page(tpl, &popup));
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Stage {
        Lobby,
        DailyChestClaimable,
        DailyPlainWithRow,
        DailyPlainNoRow,
        DailyDisabledNoRow,
        ChestPopup,
        OneKeyPopup,
    }

    struct FakeScene {
        stage: Stage,
        taps: Vec<(u32, u32)>,
        unexpected: Vec<String>,
        chest_popup_expected: bool,
        onekey_popup_expected: bool,
    }

    struct Fake(RefCell<FakeScene>);

    impl Fake {
        fn new(stage: Stage, chest_popup_expected: bool, onekey_popup_expected: bool) -> Self {
            Fake(RefCell::new(FakeScene {
                stage,
                taps: Vec::new(),
                unexpected: Vec::new(),
                chest_popup_expected,
                onekey_popup_expected,
            }))
        }

        fn screen(&self) -> Vec<u8> {
            let tpl = templates().unwrap();
            let scene = self.0.borrow();
            let shot = match scene.stage {
                Stage::Lobby => lobby_frame(tpl),
                Stage::DailyChestClaimable => daily_frame(tpl, ChestStateKind::Glow, true),
                Stage::DailyPlainWithRow => daily_frame(tpl, ChestStateKind::Plain, true),
                Stage::DailyPlainNoRow => daily_frame(tpl, ChestStateKind::Plain, false),
                Stage::DailyDisabledNoRow => {
                    let mut shot = daily_frame(tpl, ChestStateKind::Plain, false);
                    fill_rect(&mut shot, ONEKEY_AREA, [95, 95, 95, 255]);
                    shot
                }
                Stage::ChestPopup | Stage::OneKeyPopup => popup_frame(),
            };
            png_bytes(&shot)
        }

        fn handle_tap(&self, x: u32, y: u32) {
            let mut scene = self.0.borrow_mut();
            scene.taps.push((x, y));
            let hit = |point: (u32, u32)| {
                (x as i64 - point.0 as i64).abs() <= 8 && (y as i64 - point.1 as i64).abs() <= 8
            };
            let next = match scene.stage {
                Stage::Lobby if hit(LOBBY_QUEST_POINT) => Stage::DailyChestClaimable,
                Stage::DailyChestClaimable if hit((353, 495)) => {
                    if scene.chest_popup_expected {
                        Stage::ChestPopup
                    } else {
                        Stage::DailyChestClaimable
                    }
                }
                Stage::ChestPopup if hit(REWARD_CLOSE_POINT) => Stage::DailyPlainWithRow,
                Stage::DailyPlainWithRow if hit(ONEKEY_POINT) => {
                    if scene.onekey_popup_expected {
                        Stage::OneKeyPopup
                    } else {
                        Stage::DailyPlainWithRow
                    }
                }
                Stage::OneKeyPopup if hit(REWARD_CLOSE_POINT) => Stage::DailyPlainNoRow,
                Stage::DailyPlainNoRow if hit(BACK_POINT) => Stage::Lobby,
                Stage::DailyDisabledNoRow if hit(ONEKEY_POINT) => Stage::DailyDisabledNoRow,
                Stage::DailyDisabledNoRow if hit(BACK_POINT) => Stage::Lobby,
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
    fn quest_flow_claims_20_chest_first_then_onekey_once_and_returns_to_lobby() {
        let adb = Adb(Fake::new(Stage::Lobby, true, true));
        let outcome = run(&adb, &device()).unwrap();
        assert!(outcome.chest20_claimed);
        assert!(outcome.chest20_clicked);
        assert!(!outcome.chest20_initially_claimed);
        assert!(outcome.onekey_clicked);
        assert!(outcome.onekey_reward_popup);
        let scene = adb.0 .0.borrow();
        assert_eq!(scene.stage, Stage::Lobby);
        assert!(scene.unexpected.is_empty(), "{:?}", scene.unexpected);
        assert_eq!(
            scene.taps,
            vec![
                LOBBY_QUEST_POINT,
                (353, 495),
                REWARD_CLOSE_POINT,
                ONEKEY_POINT,
                REWARD_CLOSE_POINT,
                BACK_POINT,
            ]
        );
        let chest_at = scene.taps.iter().position(|t| *t == (353, 495)).unwrap();
        let onekey_at = scene.taps.iter().position(|t| *t == ONEKEY_POINT).unwrap();
        assert!(chest_at < onekey_at);
        assert_eq!(scene.taps.iter().filter(|t| **t == ONEKEY_POINT).count(), 1);
    }

    #[test]
    fn quest_flow_skips_plain_chest_and_claims_onekey_once() {
        let adb = Adb(Fake::new(Stage::DailyPlainWithRow, false, true));
        let outcome = run(&adb, &device()).unwrap();
        assert!(outcome.chest20_claimed);
        assert!(!outcome.chest20_clicked);
        assert!(outcome.chest20_initially_claimed);
        assert!(outcome.onekey_reward_popup);
        let scene = adb.0 .0.borrow();
        assert_eq!(scene.stage, Stage::Lobby);
        assert!(scene.unexpected.is_empty(), "{:?}", scene.unexpected);
        assert_eq!(
            scene.taps,
            vec![ONEKEY_POINT, REWARD_CLOSE_POINT, BACK_POINT]
        );
        assert!(!scene.taps.contains(&(353, 495)));
    }

    #[test]
    fn quest_flow_stops_without_repeat_when_onekey_has_no_reward_popup() {
        let adb = Adb(Fake::new(Stage::DailyPlainWithRow, false, false));
        let err = run(&adb, &device()).unwrap_err();
        assert!(err.contains("未识别到奖励弹层"), "{err}");
        assert!(err.contains("不会重复点击"), "{err}");
        let scene = adb.0 .0.borrow();
        assert_eq!(scene.taps, vec![ONEKEY_POINT]);
        assert_eq!(scene.stage, Stage::DailyPlainWithRow);
        assert!(scene.unexpected.is_empty(), "{:?}", scene.unexpected);
    }

    #[test]
    fn quest_flow_stops_without_repeat_when_chest_click_has_no_reward_popup() {
        let adb = Adb(Fake::new(Stage::DailyChestClaimable, false, true));
        let err = run(&adb, &device()).unwrap_err();
        assert!(err.contains("未识别到奖励弹层"), "{err}");
        assert!(err.contains("不会重复点击"), "{err}");
        let scene = adb.0 .0.borrow();
        assert_eq!(scene.taps, vec![(353, 495)]);
        assert_eq!(scene.stage, Stage::DailyChestClaimable);
        assert!(scene.unexpected.is_empty(), "{:?}", scene.unexpected);
    }

    #[test]
    fn quest_flow_recognizes_daily_page_when_onekey_is_disabled_without_claimable_rows() {
        let adb = Adb(Fake::new(Stage::DailyDisabledNoRow, false, false));
        let outcome = run(&adb, &device()).unwrap();
        assert!(outcome.chest20_initially_claimed);
        assert!(!outcome.chest20_clicked);
        assert!(!outcome.onekey_reward_popup);
        let scene = adb.0 .0.borrow();
        assert_eq!(scene.stage, Stage::Lobby);
        assert_eq!(scene.taps, vec![ONEKEY_POINT, BACK_POINT]);
        assert!(scene.unexpected.is_empty(), "{:?}", scene.unexpected);
    }

    #[test]
    fn quest_flow_refuses_onekey_when_claimable_rows_but_button_template_missing() {
        let adb = Adb(Fake::new(Stage::DailyPlainWithRow, false, false));
        let tpl = templates().unwrap();
        let mut disabled = daily_frame(tpl, ChestStateKind::Plain, true);
        fill_rect(&mut disabled, ONEKEY_AREA, [95, 95, 95, 255]);
        assert!(is_daily_page(tpl, &disabled));
        assert!(has_claimable_row(&disabled));
        assert!(!area_matches(
            &disabled,
            &tpl.onekey,
            ONEKEY_AREA,
            PAGE_MAX_RMS
        ));
        let err = claim_onekey(
            &adb,
            &device(),
            tpl,
            Instant::now() + FLOW_TIMEOUT,
            &disabled,
        )
        .unwrap_err();
        assert!(err.contains("不是可点击状态"), "{err}");
        let scene = adb.0 .0.borrow();
        assert!(scene.taps.is_empty());
    }
}
