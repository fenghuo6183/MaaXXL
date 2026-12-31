//! 主线（困难模式）与支线（升级材料）出击流程。
//!
//! 主线：大厅 → 出击 → STORY → 切换到困难模式 → 逐章寻找已解锁的困难三星关卡
//! （找不到时按 Android 返回键回章节列表换下一章）→ 核对准备页与速通弹窗的困难
//! 费用标识 → 速通一次 → 回大厅并把体力补满。困难关卡每场消耗 20 体力与 1 次
//! 本关机会，奖励包含角色碎片与突破材料等。
//!
//! 支线：大厅 → 出击 → 挑战 → 观光工坊 → 果冻工坊 LV1 → 准备页。若准备页速通
//! 按钮可用则走速通；否则点击出击并开启自动战斗，结算后返回大厅（成功则补满
//! 体力，失败则报错返回大厅）。所有点击位置都先经模板匹配确认；任一识别失败
//! 直接报错，不盲点消耗按钮。
use crate::adb::{decode, Adb, Device, Frame, Transport};
use crate::login::match_rms;
use crate::sortie::{self, SortieMethod, SortieOutcome};
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

const CANVAS: (u32, u32) = (1080, 1920);
const POLL: Duration = Duration::from_millis(350);

// 以下模板区域与阈值均来自 1080x1920 真机截图校准（v1.8.3 实拍）或素材库
// 720x1280 公开模板按 1.5 倍换算；公开来源模板尚未在解锁账号上实拍复核。
const STORY_ENTRY_AREA: [u32; 4] = [70, 280, 620, 280];
const CHALLENGE_ENTRY_AREA: [u32; 4] = [640, 1000, 360, 380];
const STORY_HEADER_AREA: [u32; 4] = [0, 40, 390, 150];
const STORY_CHAPTER_ICON_AREA: [u32; 4] = [0, 60, 135, 135];
const STORY_HARD_SWITCH_AREA: [u32; 4] = [585, 1776, 87, 84];
const NORMAL_SWITCH_AREA: [u32; 4] = [414, 1775, 99, 84];
const STORY_STAR_ROI: [u32; 4] = [309, 375, 135, 1340];
const HARD_ROW_ROI: [u32; 4] = [141, 220, 810, 1392];
const HARD_BALANCE_ROI: [u32; 4] = [600, 115, 86, 83];
const HARD_UNIT_ROI: [u32; 4] = [706, 1813, 47, 38];
const HARD_TOKEN_ROI: [u32; 4] = [650, 728, 86, 86];
const HARD_TOKEN_AFTER_ROI: [u32; 4] = [650, 864, 86, 86];
const WORKSHOP_CARD_AREA: [u32; 4] = [310, 720, 400, 90];
const JELLY_ROW_AREA: [u32; 4] = [240, 400, 560, 90];
const JELLY_LEVEL1_AREA: [u32; 4] = [235, 530, 700, 245];
const MATERIAL_PREPARE_BANNER_AREA: [u32; 4] = [245, 230, 600, 85];
const MATERIAL_START_AREA: [u32; 4] = [575, 1795, 230, 80];
const BATTLE_WAVE_AREA: [u32; 4] = [8, 92, 82, 50];
const BATTLE_AUTO_OFF_AREA: [u32; 4] = [690, 88, 92, 92];
const RESULT_FAIL_AREA: [u32; 4] = [380, 1310, 320, 100];
const RESULT_CLEAR_AREA: [u32; 4] = [345, 1270, 380, 70];
const HOME_ICON_AREA: [u32; 4] = [955, 1775, 125, 110];

const PAGE_MAX_RMS: f64 = 25.0;
const SWITCH_MAX_RMS: f64 = 33.0;
const STAR_MAX_RMS: f64 = 38.0;
const STAR_COARSE_MAX_RMS: f64 = 40.0;
const HARD_ROW_FINE_MAX_RMS: f64 = 45.0;
const HARD_ROW_COARSE_CANDIDATES: usize = 8;
const HARD_ROW_SCAN_STEP: u32 = 4;
const HARD_ROW_SAMPLE_STEP: u32 = 4;
const HARD_BALANCE_MAX_RMS: f64 = 36.0;
const HARD_UNIT_MAX_RMS: f64 = 42.0;
const HARD_TOKEN_MAX_RMS: f64 = 40.0;
const HARD_TOKEN_AFTER_MAX_RMS: f64 = 40.0;
const BATTLE_WAVE_MAX_RMS: f64 = 30.0;
const BATTLE_AUTO_OFF_MAX_RMS: f64 = 25.0;
const RESULT_FAIL_MAX_RMS: f64 = 30.0;
const RESULT_CLEAR_MAX_RMS: f64 = 30.0;

const LOBBY_SORTIE_POINT: (u32, u32) = (540, 1720);
const STORY_ENTRY_POINT: (u32, u32) = (540, 600);
const CHALLENGE_ENTRY_POINT: (u32, u32) = (820, 1190);
const HARD_SWITCH_POINT: (u32, u32) = (628, 1818);
const STORY_CHAPTER_DX: i64 = 183;
const STORY_CHAPTER_DY: i64 = -182;
const HARD_ROW_TAP_OFFSET: (u32, u32) = (259, 104);
const SWEEP_POINT: (u32, u32) = (410, 1818);
const SWEEP_CONFIRM_POINT: (u32, u32) = (690, 1198);
const SWEEP_DONE_POINT: (u32, u32) = (540, 1457);
const HOME_POINT: (u32, u32) = (1017, 1830);
const WORKSHOP_TAP_POINT: (u32, u32) = (510, 765);
const JELLY_ROW_TAP_POINT: (u32, u32) = (520, 445);
const JELLY_LEVEL1_TAP_POINT: (u32, u32) = (585, 652);
const MATERIAL_START_POINT: (u32, u32) = (690, 1835);
const BATTLE_AUTO_POINT: (u32, u32) = (736, 134);

const FLOW_DEADLINE_SECS: u64 = 600;
const BATTLE_RESULT_TIMEOUT: Duration = Duration::from_secs(180);
const AUTO_ON_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_CHAPTER_ATTEMPTS: usize = 3;

#[cfg(test)]
const HARD_ROW_SCAN_WAIT: Duration = Duration::from_millis(300);
#[cfg(not(test))]
const HARD_ROW_SCAN_WAIT: Duration = Duration::from_secs(6);

struct Templates {
    story_entry: Frame,
    challenge_entry: Frame,
    story_header: Frame,
    story_chapter_icon: Frame,
    story_hard_switch: Frame,
    normal_switch: Frame,
    chapter_star: Frame,
    story_hard_row: Frame,
    story_hard_balance: Frame,
    story_hard_unit: Frame,
    story_hard_token: Frame,
    story_hard_token_after: Frame,
    material_workshop: Frame,
    material_jelly_row: Frame,
    material_jelly_level1: Frame,
    material_prepare_banner: Frame,
    material_start: Frame,
    battle_wave: Frame,
    battle_auto_off: Frame,
    result_fail: Frame,
    result_clear: Frame,
    home_icon: Frame,
}

fn templates() -> Result<&'static Templates, String> {
    static TEMPLATES: OnceLock<Result<Templates, String>> = OnceLock::new();
    TEMPLATES
        .get_or_init(|| {
            let load = |bytes: &[u8], what: &str| -> Result<Frame, String> {
                decode(bytes).map_err(|e| format!("{what}模板损坏：{e}"))
            };
            Ok(Templates {
                story_entry: load(
                    include_bytes!("../assets/story/story_entry.png"),
                    "主线入口",
                )?,
                challenge_entry: load(
                    include_bytes!("../assets/story/challenge_entry.png"),
                    "挑战入口",
                )?,
                story_header: load(
                    include_bytes!("../assets/story/story_header.png"),
                    "主线章节列表顶栏",
                )?,
                story_chapter_icon: load(
                    include_bytes!("../assets/story/story_chapter_icon.png"),
                    "章节页图标",
                )?,
                story_hard_switch: load(
                    include_bytes!("../assets/story/story_hard_switch.png"),
                    "困难开关",
                )?,
                normal_switch: load(
                    include_bytes!("../assets/story/normal_switch.png"),
                    "普通开关",
                )?,
                chapter_star: load(
                    include_bytes!("../assets/story/chapter_star.png"),
                    "章节星标",
                )?,
                story_hard_row: load(
                    include_bytes!("../assets/story/story_hard_row.png"),
                    "困难关卡行",
                )?,
                story_hard_balance: load(
                    include_bytes!("../assets/story/story_hard_balance.png"),
                    "困难体力",
                )?,
                story_hard_unit: load(
                    include_bytes!("../assets/story/story_hard_unit.png"),
                    "困难次数",
                )?,
                story_hard_token: load(
                    include_bytes!("../assets/story/story_hard_token.png"),
                    "困难通行证",
                )?,
                story_hard_token_after: load(
                    include_bytes!("../assets/story/story_hard_token_after.png"),
                    "困难通行证消耗后",
                )?,
                material_workshop: load(
                    include_bytes!("../assets/story/material_workshop.png"),
                    "观光工坊入口",
                )?,
                material_jelly_row: load(
                    include_bytes!("../assets/story/material_jelly_row.png"),
                    "果冻工坊分类",
                )?,
                material_jelly_level1: load(
                    include_bytes!("../assets/story/material_jelly_level1.png"),
                    "果冻工坊 LV1",
                )?,
                material_prepare_banner: load(
                    include_bytes!("../assets/story/material_prepare_banner.png"),
                    "素材关标题",
                )?,
                material_start: load(
                    include_bytes!("../assets/story/material_start.png"),
                    "素材关出击按钮",
                )?,
                battle_wave: load(
                    include_bytes!("../assets/story/battle_wave.png"),
                    "战斗波次",
                )?,
                battle_auto_off: load(
                    include_bytes!("../assets/story/battle_auto_off.png"),
                    "自动战斗按钮",
                )?,
                result_fail: load(
                    include_bytes!("../assets/story/result_fail.png"),
                    "失败结算",
                )?,
                result_clear: load(
                    include_bytes!("../assets/story/result_clear.png"),
                    "通关结算",
                )?,
                home_icon: load(include_bytes!("../assets/story/home_icon.png"), "主页图标")?,
            })
        })
        .as_ref()
        .map_err(Clone::clone)
}

fn area_matches(image: &Frame, template: &Frame, area: [u32; 4], max_rms: f64) -> bool {
    match_rms(image, template, area, CANVAS) <= max_rms
}

fn is_story_list(tpl: &Templates, frame: &Frame) -> bool {
    area_matches(frame, &tpl.story_header, STORY_HEADER_AREA, PAGE_MAX_RMS)
        && (is_normal_mode(tpl, frame) || is_hard_mode(tpl, frame))
}

fn is_normal_mode(tpl: &Templates, frame: &Frame) -> bool {
    area_matches(
        frame,
        &tpl.story_hard_switch,
        STORY_HARD_SWITCH_AREA,
        SWITCH_MAX_RMS,
    )
}

fn is_hard_mode(tpl: &Templates, frame: &Frame) -> bool {
    area_matches(
        frame,
        &tpl.normal_switch,
        NORMAL_SWITCH_AREA,
        SWITCH_MAX_RMS,
    )
}

fn is_chapter_page(tpl: &Templates, frame: &Frame) -> bool {
    area_matches(
        frame,
        &tpl.story_chapter_icon,
        STORY_CHAPTER_ICON_AREA,
        PAGE_MAX_RMS,
    )
}

fn is_story_entry(tpl: &Templates, frame: &Frame) -> bool {
    area_matches(frame, &tpl.story_entry, STORY_ENTRY_AREA, PAGE_MAX_RMS)
}

fn is_challenge_entry(tpl: &Templates, frame: &Frame) -> bool {
    area_matches(
        frame,
        &tpl.challenge_entry,
        CHALLENGE_ENTRY_AREA,
        PAGE_MAX_RMS,
    )
}

fn is_challenge_list(tpl: &Templates, frame: &Frame) -> bool {
    area_matches(
        frame,
        &tpl.material_workshop,
        WORKSHOP_CARD_AREA,
        PAGE_MAX_RMS,
    )
}

fn is_workshop_page(tpl: &Templates, frame: &Frame) -> bool {
    area_matches(frame, &tpl.material_jelly_row, JELLY_ROW_AREA, PAGE_MAX_RMS)
}

fn is_jelly_level_page(tpl: &Templates, frame: &Frame) -> bool {
    area_matches(
        frame,
        &tpl.material_jelly_level1,
        JELLY_LEVEL1_AREA,
        PAGE_MAX_RMS,
    )
}

fn is_material_prepare(tpl: &Templates, frame: &Frame) -> bool {
    area_matches(
        frame,
        &tpl.material_prepare_banner,
        MATERIAL_PREPARE_BANNER_AREA,
        PAGE_MAX_RMS,
    ) && area_matches(
        frame,
        &tpl.material_start,
        MATERIAL_START_AREA,
        PAGE_MAX_RMS,
    )
}

fn is_battle_wave(tpl: &Templates, frame: &Frame) -> bool {
    area_matches(
        frame,
        &tpl.battle_wave,
        BATTLE_WAVE_AREA,
        BATTLE_WAVE_MAX_RMS,
    )
}

fn is_battle_auto_off(tpl: &Templates, frame: &Frame) -> bool {
    area_matches(
        frame,
        &tpl.battle_auto_off,
        BATTLE_AUTO_OFF_AREA,
        BATTLE_AUTO_OFF_MAX_RMS,
    )
}

fn is_result_fail(tpl: &Templates, frame: &Frame) -> bool {
    area_matches(
        frame,
        &tpl.result_fail,
        RESULT_FAIL_AREA,
        RESULT_FAIL_MAX_RMS,
    )
}

fn is_result_clear(tpl: &Templates, frame: &Frame) -> bool {
    area_matches(
        frame,
        &tpl.result_clear,
        RESULT_CLEAR_AREA,
        RESULT_CLEAR_MAX_RMS,
    )
}

fn is_result(tpl: &Templates, frame: &Frame) -> bool {
    is_result_fail(tpl, frame) || is_result_clear(tpl, frame)
}

fn home_icon_present(tpl: &Templates, frame: &Frame) -> bool {
    area_matches(frame, &tpl.home_icon, HOME_ICON_AREA, PAGE_MAX_RMS)
}

fn is_skippable_pixel(px: &[u8]) -> bool {
    // 绿幕透明遮罩：模板里的高饱和纯绿像素不参与比较（BGRA 顺序）。
    (px[0] as u32) < 100 && (px[1] as u32) > 150 && (px[2] as u32) < 100
}

/// 在任意画布坐标 (x, y) 处比较模板与截图的 RGB RMS；`stride` 为采样步长。
/// `skip_green` 用于素材库中带纯绿透明遮罩的模板（如 story_hard_row）。
fn sample_rms(
    image: &Frame,
    template: &Frame,
    x: u32,
    y: u32,
    stride: u32,
    skip_green: bool,
) -> f64 {
    if image.width == 0 || image.height == 0 || template.width == 0 || template.height == 0 {
        return f64::INFINITY;
    }
    let stride = stride.max(1) as usize;
    let (img_w, img_h) = (image.width as f64, image.height as f64);
    let (can_w, can_h) = (CANVAS.0 as f64, CANVAS.1 as f64);
    let (tpl_w, tpl_h) = (template.width as usize, template.height as usize);
    let mut total = 0.0_f64;
    let mut compared = 0_u64;
    let mut ty = 0_usize;
    while ty < tpl_h {
        let py = ((((y as usize + ty) as f64 + 0.5) / can_h) * img_h).floor() as i64;
        let py = py.clamp(0, image.height as i64 - 1) as usize;
        let mut tx = 0_usize;
        while tx < tpl_w {
            let t = (ty * tpl_w + tx) * 4;
            if skip_green && is_skippable_pixel(&template.bgra[t..t + 4]) {
                tx += stride;
                continue;
            }
            let px = ((((x as usize + tx) as f64 + 0.5) / can_w) * img_w).floor() as i64;
            let px = px.clamp(0, image.width as i64 - 1) as usize;
            let i = (py * image.width as usize + px) * 4;
            for k in 0..3 {
                let d = image.bgra[i + k] as f64 - template.bgra[t + k] as f64;
                total += d * d;
                compared += 1;
            }
            tx += stride;
        }
        ty += stride;
    }
    if compared == 0 {
        f64::INFINITY
    } else {
        (total / compared as f64).sqrt()
    }
}

/// 在 ROI 内以小模板全范围搜索，返回最佳匹配左上角及 RMS（仅当达标）。
fn find_in_roi(image: &Frame, template: &Frame, roi: [u32; 4], max_rms: f64) -> Option<(u32, u32)> {
    let [rx, ry, rw, rh] = roi;
    if rw < template.width || rh < template.height {
        return None;
    }
    let x_max = rx + rw - template.width;
    let y_max = ry + rh - template.height;
    let mut coarse = (f64::INFINITY, rx, ry);
    let mut y = ry;
    while y <= y_max {
        let mut x = rx;
        while x <= x_max {
            let s = sample_rms(image, template, x, y, 2, false);
            if s < coarse.0 {
                coarse = (s, x, y);
            }
            x += 2;
        }
        y += 2;
    }
    let (mut best, cx, cy) = coarse;
    let mut bx = cx;
    let mut by = cy;
    let y_lo = cy.saturating_sub(2).max(ry);
    let y_hi = (cy + 2).min(y_max);
    let x_lo = cx.saturating_sub(2).max(rx);
    let x_hi = (cx + 2).min(x_max);
    for yy in y_lo..=y_hi {
        for xx in x_lo..=x_hi {
            let s = sample_rms(image, template, xx, yy, 1, false);
            if s < best {
                best = s;
                bx = xx;
                by = yy;
            }
        }
    }
    if best <= max_rms {
        Some((bx, by))
    } else {
        None
    }
}

fn hard_prepare_fees(tpl: &Templates, frame: &Frame) -> bool {
    find_in_roi(
        frame,
        &tpl.story_hard_balance,
        HARD_BALANCE_ROI,
        HARD_BALANCE_MAX_RMS,
    )
    .is_some()
        && find_in_roi(
            frame,
            &tpl.story_hard_unit,
            HARD_UNIT_ROI,
            HARD_UNIT_MAX_RMS,
        )
        .is_some()
}

fn hard_dialog_costs(tpl: &Templates, frame: &Frame) -> bool {
    find_in_roi(
        frame,
        &tpl.story_hard_token,
        HARD_TOKEN_ROI,
        HARD_TOKEN_MAX_RMS,
    )
    .is_some()
        && find_in_roi(
            frame,
            &tpl.story_hard_token_after,
            HARD_TOKEN_AFTER_ROI,
            HARD_TOKEN_AFTER_MAX_RMS,
        )
        .is_some()
}

/// 扫描主线章节列表中所有可见的章节星标，按从上到下排序。
fn find_chapter_stars(tpl: &Templates, image: &Frame) -> Vec<(u32, u32)> {
    let template = &tpl.chapter_star;
    let [rx, ry, rw, rh] = STORY_STAR_ROI;
    if rw < template.width || rh < template.height {
        return Vec::new();
    }
    let x_max = rx + rw - template.width;
    let y_max = ry + rh - template.height;
    let mut hits: Vec<(u32, u32, f64)> = Vec::new();
    let mut y = ry;
    while y <= y_max {
        let mut x = rx;
        while x <= x_max {
            let coarse = sample_rms(image, template, x, y, 4, false);
            if coarse <= STAR_COARSE_MAX_RMS {
                let mut best = (coarse, x, y);
                let y_lo = y.saturating_sub(2).max(ry);
                let y_hi = (y + 2).min(y_max);
                let x_lo = x.saturating_sub(2).max(rx);
                let x_hi = (x + 2).min(x_max);
                for yy in y_lo..=y_hi {
                    for xx in x_lo..=x_hi {
                        let s = sample_rms(image, template, xx, yy, 1, false);
                        if s < best.0 {
                            best = (s, xx, yy);
                        }
                    }
                }
                if best.0 <= STAR_MAX_RMS {
                    hits.push((best.1, best.2, best.0));
                }
            }
            x += 2;
        }
        y += 2;
    }
    // 修正后的候选可能落在同一星标的相邻像素上：保留匹配误差最小的那个，
    // 再按从上到下的顺序返回。
    hits.sort_by(|a, b| a.2.total_cmp(&b.2));
    let mut kept: Vec<(u32, u32, f64)> = Vec::new();
    for hit in hits {
        if kept
            .iter()
            .any(|k| k.0.abs_diff(hit.0) <= 30 && k.1.abs_diff(hit.1) <= 30)
        {
            continue;
        }
        kept.push(hit);
    }
    kept.sort_by_key(|h| (h.1, h.0));
    kept.into_iter().map(|(x, y, _)| (x, y)).collect()
}

/// 寻找当前困难章节页里已解锁的困难关卡行（绿幕遮罩模板），返回匹配左上角。
fn find_hard_row(tpl: &Templates, image: &Frame) -> Option<(u32, u32)> {
    let template = &tpl.story_hard_row;
    let [rx, ry, rw, rh] = HARD_ROW_ROI;
    if rw < template.width || rh < template.height {
        return None;
    }
    let x_max = rx + rw - template.width;
    let y_max = ry + rh - template.height;
    let mut coarse: Vec<(f64, u32, u32)> = Vec::new();
    let mut y = ry;
    while y <= y_max {
        let mut x = rx;
        while x <= x_max {
            let s = sample_rms(image, template, x, y, HARD_ROW_SAMPLE_STEP, true);
            coarse.push((s, x, y));
            x += HARD_ROW_SCAN_STEP;
        }
        y += HARD_ROW_SCAN_STEP;
    }
    coarse.sort_by(|a, b| a.0.total_cmp(&b.0));
    coarse.truncate(HARD_ROW_COARSE_CANDIDATES);
    let mut best = (f64::INFINITY, 0_u32, 0_u32);
    for (_, cx, cy) in coarse {
        let y_lo = cy.saturating_sub(HARD_ROW_SCAN_STEP).max(ry);
        let y_hi = (cy + HARD_ROW_SCAN_STEP).min(y_max);
        let x_lo = cx.saturating_sub(HARD_ROW_SCAN_STEP).max(rx);
        let x_hi = (cx + HARD_ROW_SCAN_STEP).min(x_max);
        for yy in y_lo..=y_hi {
            for xx in x_lo..=x_hi {
                let s = sample_rms(image, template, xx, yy, 1, true);
                if s < best.0 {
                    best = (s, xx, yy);
                }
            }
        }
    }
    if best.0 <= HARD_ROW_FINE_MAX_RMS {
        Some((best.1, best.2))
    } else {
        None
    }
}

fn wait_stage<T: Transport, F: Fn(&Frame) -> bool>(
    adb: &Adb<T>,
    device: &Device,
    deadline: Instant,
    stage: &str,
    limit: Duration,
    matches: F,
) -> Result<Frame, String> {
    let step_deadline = deadline.min(Instant::now() + limit);
    loop {
        let frame = adb.screenshot(device)?;
        if matches(&frame) {
            return Ok(frame);
        }
        let now = Instant::now();
        if now >= step_deadline {
            if now >= deadline {
                return Err(format!(
                    "出击流程超过 {} 秒仍未完成，等待{}时已停止。请确认 XXL 停留在正确画面后重试。",
                    FLOW_DEADLINE_SECS, stage
                ));
            }
            return Err(format!(
                "等待{}超时（{} 秒）。请确认模拟器已连接、XXL 在前台并停在正确画面后重试。",
                stage,
                limit.as_secs()
            ));
        }
        thread::sleep(POLL.min(step_deadline - now));
    }
}

fn ensure_hard_mode<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    deadline: Instant,
    tpl: &Templates,
) -> Result<Frame, String> {
    let frame = sortie::wait_for(adb, device, deadline, "主线章节列表", |f| {
        is_story_list(tpl, f)
    })?;
    if is_hard_mode(tpl, &frame) {
        return Ok(frame);
    }
    if is_normal_mode(tpl, &frame) {
        sortie::tap_canvas(adb, device, &frame, HARD_SWITCH_POINT)?;
        return sortie::wait_for(
            adb,
            device,
            deadline,
            "困难模式主线章节列表",
            |f| is_story_list(tpl, f) && is_hard_mode(tpl, f),
        );
    }
    Err(
        "主线章节列表未识别到底部难度开关（“普通/困难”）。请确认界面与素材库模板一致后重试。"
            .into(),
    )
}

fn sweep_and_return_to_lobby<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    deadline: Instant,
    tpl: &Templates,
    prepare_frame: &Frame,
    require_hard_costs: bool,
) -> Result<Frame, String> {
    sortie::tap_canvas(adb, device, prepare_frame, SWEEP_POINT)?;
    let dialog = sortie::wait_for(adb, device, deadline, "“速通”弹窗", |f| {
        sortie::is_sweep_dialog_frame(f)
    })?;
    if require_hard_costs && !hard_dialog_costs(tpl, &dialog) {
        return Err("速通弹窗中未识别到困难关卡消耗标识（困难通行证与挑战次数），已停止，未点击“确定”。请确认是困难关卡且素材库模板与当前版本一致后重试。".into());
    }
    sortie::tap_canvas(adb, device, &dialog, SWEEP_CONFIRM_POINT)?;
    let result = sortie::wait_for(adb, device, deadline, "“速通结果”弹窗", |f| {
        sortie::is_sweep_result_frame(f)
    })?;
    sortie::tap_canvas(adb, device, &result, SWEEP_DONE_POINT)?;
    let back_to_prepare = sortie::wait_for(
        adb,
        device,
        deadline,
        "速通结果关闭后的关卡页面（右下角主页按钮）",
        |f| !sortie::is_sweep_result_frame(f) && home_icon_present(tpl, f),
    )?;
    sortie::tap_canvas(adb, device, &back_to_prepare, HOME_POINT)?;
    sortie::wait_for(adb, device, deadline, "“游戏大厅”", |f| {
        sortie::is_lobby_frame(f)
    })
}

pub fn sortie_story<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    started: Instant,
) -> Result<SortieOutcome, String> {
    let tpl = templates()?;
    let deadline = started + Duration::from_secs(FLOW_DEADLINE_SECS);
    let lobby = sortie::wait_for(
        adb,
        device,
        deadline,
        "“游戏大厅”（请先运行“登录”任务并停留在游戏大厅）",
        sortie::is_lobby_frame,
    )?;
    sortie::tap_canvas(adb, device, &lobby, LOBBY_SORTIE_POINT)?;
    let menu = sortie::wait_for(
        adb,
        device,
        deadline,
        "“出击”菜单（STORY 入口）",
        |f| is_story_entry(tpl, f),
    )?;
    sortie::tap_canvas(adb, device, &menu, STORY_ENTRY_POINT)?;
    let mut list = ensure_hard_mode(adb, device, deadline, tpl)?;

    let mut unlocked: Option<(Frame, u32, u32)> = None;
    for attempt in 0..MAX_CHAPTER_ATTEMPTS {
        let stars = find_chapter_stars(tpl, &list);
        if stars.is_empty() {
            return Err("主线章节列表中未识别到章节星标，未点击任何章节。请确认已停留在 STORY 主线章节列表后重试。".into());
        }
        if attempt >= stars.len() {
            break;
        }
        let (sx, sy) = stars[attempt];
        let tap_x = (sx as i64 + STORY_CHAPTER_DX).clamp(0, CANVAS.0 as i64 - 1) as u32;
        let tap_y = (sy as i64 + STORY_CHAPTER_DY).clamp(0, CANVAS.1 as i64 - 1) as u32;
        sortie::tap_canvas(adb, device, &list, (tap_x, tap_y))?;
        let chapter = sortie::wait_for(adb, device, deadline, "困难模式章节页", |f| {
            is_chapter_page(tpl, f) && is_hard_mode(tpl, f)
        })?;
        // 等章节内容渲染；没有已解锁困难行则返回章节列表试下一章。
        let scan_end = (Instant::now() + HARD_ROW_SCAN_WAIT).min(deadline);
        let mut found = find_hard_row(tpl, &chapter);
        let mut last_frame = chapter;
        while found.is_none() && Instant::now() < scan_end {
            let remaining = scan_end.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            thread::sleep(POLL.min(remaining));
            last_frame = adb.screenshot(device)?;
            found = find_hard_row(tpl, &last_frame);
        }
        if let Some((rx, ry)) = found {
            unlocked = Some((last_frame, rx, ry));
            break;
        }
        if attempt + 1 < MAX_CHAPTER_ATTEMPTS {
            adb.back(device)?;
            list = sortie::wait_for(
                adb,
                device,
                deadline,
                "返回后的困难模式主线章节列表",
                |f| is_story_list(tpl, f) && is_hard_mode(tpl, f),
            )?;
        }
    }
    let Some((chapter_frame, rx, ry)) = unlocked else {
        return Err("未能在当前可见的主线章节中找到已解锁的困难关卡（困难关卡通常需要先三星通关对应普通关卡）。已停止，未点击任何关卡、未进行任何消耗。请先在游戏内解锁困难关卡后重试。".into());
    };
    sortie::tap_canvas(
        adb,
        device,
        &chapter_frame,
        (rx + HARD_ROW_TAP_OFFSET.0, ry + HARD_ROW_TAP_OFFSET.1),
    )?;
    let prepare = sortie::wait_for(
        adb,
        device,
        deadline,
        "困难关卡准备页（“速通”按钮所在画面）",
        sortie::is_prepare_sweep_frame,
    )?;
    if !hard_prepare_fees(tpl, &prepare) {
        return Err("困难关卡准备页未识别到困难模式费用标识（困难体力/次数等），可能当前不是困难模式、资源不足，或素材库模板与当前版本不一致；已停止，未点击任何消耗按钮。".into());
    }
    let lobby_after = sweep_and_return_to_lobby(adb, device, deadline, tpl, &prepare, true)?;
    let refill = sortie::refill_energy(adb, device, deadline, &lobby_after)?;
    Ok(SortieOutcome {
        frame: refill.frame,
        elapsed: started.elapsed(),
        mode: crate::sortie::SortieMode::Story,
        method: SortieMethod::Sweep,
        refills: refill.refills,
        item_refills: refill.item_refills,
        gem_refills: refill.gem_refills,
    })
}

pub fn sortie_side<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    started: Instant,
) -> Result<SortieOutcome, String> {
    let tpl = templates()?;
    let deadline = started + Duration::from_secs(FLOW_DEADLINE_SECS);
    let lobby = sortie::wait_for(
        adb,
        device,
        deadline,
        "“游戏大厅”（请先运行“登录”任务并停留在游戏大厅）",
        sortie::is_lobby_frame,
    )?;
    sortie::tap_canvas(adb, device, &lobby, LOBBY_SORTIE_POINT)?;
    let menu = sortie::wait_for(
        adb,
        device,
        deadline,
        "“出击”菜单（挑战入口）",
        |f| is_challenge_entry(tpl, f),
    )?;
    sortie::tap_canvas(adb, device, &menu, CHALLENGE_ENTRY_POINT)?;
    let list = sortie::wait_for(
        adb,
        device,
        deadline,
        "挑战列表（观光工坊入口）",
        |f| is_challenge_list(tpl, f),
    )?;
    sortie::tap_canvas(adb, device, &list, WORKSHOP_TAP_POINT)?;
    let workshop = sortie::wait_for(
        adb,
        device,
        deadline,
        "观光工坊（果冻工坊分类）",
        |f| is_workshop_page(tpl, f),
    )?;
    sortie::tap_canvas(adb, device, &workshop, JELLY_ROW_TAP_POINT)?;
    let level = sortie::wait_for(
        adb,
        device,
        deadline,
        "果冻工坊关卡列表（LV1）",
        |f| is_jelly_level_page(tpl, f),
    )?;
    sortie::tap_canvas(adb, device, &level, JELLY_LEVEL1_TAP_POINT)?;
    let prepare = sortie::wait_for(adb, device, deadline, "果冻工坊 LV1 准备页", |f| {
        is_material_prepare(tpl, f)
    })?;

    if sortie::is_prepare_sweep_frame(&prepare) {
        // 准备页速通按钮可用：直接速通一次。
        let lobby_after = sweep_and_return_to_lobby(adb, device, deadline, tpl, &prepare, false)?;
        let refill = sortie::refill_energy(adb, device, deadline, &lobby_after)?;
        return Ok(SortieOutcome {
            frame: refill.frame,
            elapsed: started.elapsed(),
            mode: crate::sortie::SortieMode::Side,
            method: SortieMethod::Sweep,
            refills: refill.refills,
            item_refills: refill.item_refills,
            gem_refills: refill.gem_refills,
        });
    }

    // 速通不可用（例如工坊票不足或界面锁定）：出击后自动战斗一场。
    sortie::tap_canvas(adb, device, &prepare, MATERIAL_START_POINT)?;
    let wave = sortie::wait_for(
        adb,
        device,
        deadline,
        "支线素材关战斗画面（WAVE）",
        |f| is_battle_wave(tpl, f),
    )?;
    if is_battle_auto_off(tpl, &wave) {
        sortie::tap_canvas(adb, device, &wave, BATTLE_AUTO_POINT)?;
        wait_stage(
            adb,
            device,
            deadline,
            "自动战斗开启后的战斗画面（A 按钮高亮或进入结算）",
            AUTO_ON_TIMEOUT,
            |f| !is_battle_auto_off(tpl, f) || is_result(tpl, f),
        )?;
    }
    let result = wait_stage(
        adb,
        device,
        deadline,
        "支线素材关战斗结算画面（CLEAR 或 FAIL）",
        BATTLE_RESULT_TIMEOUT,
        |f| is_result(tpl, f),
    )?;
    if is_result_fail(tpl, &result) {
        if home_icon_present(tpl, &result) {
            sortie::tap_canvas(adb, device, &result, HOME_POINT)?;
            sortie::wait_for(
                adb,
                device,
                deadline,
                "战斗失败后的“游戏大厅”",
                sortie::is_lobby_frame,
            )?;
        }
        return Err("支线素材关战斗失败（结算显示 FAIL），未获得升级材料；已返回游戏大厅。".into());
    }
    if !is_result_clear(tpl, &result) {
        return Err("支线素材关结算画面不是预期的 CLEAR 或 FAIL，已停止，未点击任何按钮。".into());
    }
    if !home_icon_present(tpl, &result) {
        return Err("支线素材关战斗结算画面未识别到右下角主页按钮，已停止。".into());
    }
    sortie::tap_canvas(adb, device, &result, HOME_POINT)?;
    let lobby_after = sortie::wait_for(
        adb,
        device,
        deadline,
        "战斗结算后的“游戏大厅”",
        sortie::is_lobby_frame,
    )?;
    let refill = sortie::refill_energy(adb, device, deadline, &lobby_after)?;
    Ok(SortieOutcome {
        frame: refill.frame,
        elapsed: started.elapsed(),
        mode: crate::sortie::SortieMode::Side,
        method: SortieMethod::Battle,
        refills: refill.refills,
        item_refills: refill.item_refills,
        gem_refills: refill.gem_refills,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const SERIAL: &str = "127.0.0.1:16384";

    fn frame(width: u32, height: u32) -> Frame {
        Frame {
            width,
            height,
            bgra: vec![0; (width * height * 4) as usize],
        }
    }

    fn opaque_frame(width: u32, height: u32) -> Frame {
        let mut shot = frame(width, height);
        for px in shot.bgra.as_chunks_mut::<4>().0 {
            px.copy_from_slice(&[40, 40, 40, 255]);
        }
        shot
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

    fn page(parts: &[(&Frame, (u32, u32))]) -> Frame {
        let mut shot = opaque_frame(CANVAS.0, CANVAS.1);
        for (src, (x, y)) in parts {
            paste(&mut shot, src, *x, *y);
        }
        shot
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

    fn fill_yellow_energy(dst: &mut Frame) {
        const ENERGY_AREA: [u32; 4] = [495, 1785, 120, 30];
        let [ax, ay, aw, ah] = ENERGY_AREA;
        for y in ay..ay + ah {
            for x in ax..ax + aw {
                let i = ((y * dst.width + x) * 4) as usize;
                dst.bgra[i..i + 4].copy_from_slice(&[11, 184, 233, 255]);
            }
        }
    }

    struct SortieTpl {
        lobby_avatar: Frame,
        prepare_sweep: Frame,
        sweep_title: Frame,
        sweep_confirm: Frame,
        sweep_done: Frame,
        energy_item_title: Frame,
        energy_item_confirm: Frame,
    }

    fn sortie_tpl() -> &'static SortieTpl {
        static TPL: OnceLock<SortieTpl> = OnceLock::new();
        TPL.get_or_init(|| SortieTpl {
            lobby_avatar: decode(include_bytes!("../assets/sortie/lobby_avatar.png")).unwrap(),
            prepare_sweep: decode(include_bytes!("../assets/sortie/prepare_sweep.png")).unwrap(),
            sweep_title: decode(include_bytes!("../assets/sortie/sweep_dialog_title.png")).unwrap(),
            sweep_confirm: decode(include_bytes!("../assets/sortie/sweep_dialog_confirm.png"))
                .unwrap(),
            sweep_done: decode(include_bytes!("../assets/sortie/sweep_result_done.png")).unwrap(),
            energy_item_title: decode(include_bytes!("../assets/sortie/energy_item_title.png"))
                .unwrap(),
            energy_item_confirm: decode(include_bytes!("../assets/sortie/energy_item_confirm.png"))
                .unwrap(),
        })
    }

    const LOBBY_AVATAR_AREA: (u32, u32) = (60, 60);
    const SORTIE_PREPARE_SWEEP_AREA: (u32, u32) = (275, 1785);
    const SWEEP_TITLE_AREA: (u32, u32) = (470, 570);
    const SWEEP_CONFIRM_AREA: (u32, u32) = (580, 1160);
    const SWEEP_DONE_AREA: (u32, u32) = (425, 1425);
    const ENERGY_ITEM_TITLE_AREA: (u32, u32) = (430, 430);
    const ENERGY_ITEM_CONFIRM_AREA: (u32, u32) = (570, 1285);
    const ENERGY_PLUS_POINT: (u32, u32) = (640, 1808);
    const ITEM_CONFIRM_POINT: (u32, u32) = (690, 1320);

    const STAR_DX: i64 = 183;
    const STAR_DY: i64 = -182;
    const ROW_X: u32 = 180;
    const ROW_Y: u32 = 520;
    const STAR_A_Y: u32 = 1116;
    const STAR_B_Y: u32 = 1501;
    const STAR_A_TAP: (u32, u32) = ((355 + STAR_DX) as u32, (STAR_A_Y as i64 + STAR_DY) as u32);
    const STAR_B_TAP: (u32, u32) = ((355 + STAR_DX) as u32, (STAR_B_Y as i64 + STAR_DY) as u32);
    const ROW_TAP: (u32, u32) = (ROW_X + 259, ROW_Y + 104);

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Stage {
        StoryLobby,
        SideLobby,
        StoryMenu,
        StoryListNormal,
        StoryListHard,
        ChapterLocked,
        ChapterUnlocked,
        HardPrepare,
        HardPrepareNoFees,
        HardPrepareHome,
        SweepDialog,
        SweepResult,
        SideMenu,
        ChallengeList,
        Workshop,
        JellyLevel,
        MaterialPrepare,
        MaterialPrepareSweep,
        MaterialPrepareHome,
        BattleWave,
        ResultClear,
        ResultFail,
        EnergyItemDialog,
    }

    struct FakeScene {
        side: bool,
        stage: Stage,
        energy_full: bool,
        side_sweep: bool,
        battle_clear: bool,
        missing_fees: bool,
        missing_dialog_costs: bool,
        taps: Vec<(u32, u32)>,
        backs: usize,
        unexpected: Vec<String>,
    }

    struct Fake(RefCell<FakeScene>);

    impl Fake {
        fn new(side: bool, energy_full: bool) -> Self {
            Fake(RefCell::new(FakeScene {
                side,
                stage: if side {
                    Stage::SideLobby
                } else {
                    Stage::StoryLobby
                },
                energy_full,
                side_sweep: false,
                battle_clear: true,
                missing_fees: false,
                missing_dialog_costs: false,
                taps: Vec::new(),
                backs: 0,
                unexpected: Vec::new(),
            }))
        }

        fn screen(&self) -> Vec<u8> {
            let tpl = templates().unwrap();
            let st = sortie_tpl();
            let scene = self.0.borrow();
            let story_list = |hard: bool| {
                let mut parts: Vec<(&Frame, (u32, u32))> = vec![
                    (
                        &tpl.story_header,
                        (STORY_HEADER_AREA[0], STORY_HEADER_AREA[1]),
                    ),
                    (
                        if hard {
                            &tpl.normal_switch
                        } else {
                            &tpl.story_hard_switch
                        },
                        if hard { (414, 1775) } else { (585, 1776) },
                    ),
                    (&tpl.chapter_star, (355, STAR_A_Y)),
                    (&tpl.chapter_star, (355, STAR_B_Y)),
                ];
                let _ = &mut parts;
                page(&parts)
            };
            let hard_prepare = |fees: bool| {
                let mut parts: Vec<(&Frame, (u32, u32))> =
                    vec![(&st.prepare_sweep, SORTIE_PREPARE_SWEEP_AREA)];
                if fees {
                    parts.push((
                        &tpl.story_hard_balance,
                        (HARD_BALANCE_ROI[0], HARD_BALANCE_ROI[1]),
                    ));
                    parts.push((&tpl.story_hard_unit, (HARD_UNIT_ROI[0], HARD_UNIT_ROI[1])));
                }
                page(&parts)
            };
            let material_prepare = || {
                page(&[
                    (
                        &tpl.material_prepare_banner,
                        (
                            MATERIAL_PREPARE_BANNER_AREA[0],
                            MATERIAL_PREPARE_BANNER_AREA[1],
                        ),
                    ),
                    (
                        &tpl.material_start,
                        (MATERIAL_START_AREA[0], MATERIAL_START_AREA[1]),
                    ),
                ])
            };
            let shot = match scene.stage {
                Stage::StoryLobby | Stage::SideLobby => {
                    let mut shot = page(&[(&st.lobby_avatar, LOBBY_AVATAR_AREA)]);
                    if scene.energy_full {
                        fill_yellow_energy(&mut shot);
                    }
                    shot
                }
                Stage::StoryMenu => {
                    page(&[(&tpl.story_entry, (STORY_ENTRY_AREA[0], STORY_ENTRY_AREA[1]))])
                }
                Stage::StoryListNormal => story_list(false),
                Stage::StoryListHard => story_list(true),
                Stage::ChapterLocked => page(&[
                    (
                        &tpl.story_chapter_icon,
                        (STORY_CHAPTER_ICON_AREA[0], STORY_CHAPTER_ICON_AREA[1]),
                    ),
                    (
                        &tpl.normal_switch,
                        (NORMAL_SWITCH_AREA[0], NORMAL_SWITCH_AREA[1]),
                    ),
                ]),
                Stage::ChapterUnlocked => page(&[
                    (
                        &tpl.story_chapter_icon,
                        (STORY_CHAPTER_ICON_AREA[0], STORY_CHAPTER_ICON_AREA[1]),
                    ),
                    (
                        &tpl.normal_switch,
                        (NORMAL_SWITCH_AREA[0], NORMAL_SWITCH_AREA[1]),
                    ),
                    (&tpl.story_hard_row, (ROW_X, ROW_Y)),
                ]),
                Stage::HardPrepare => hard_prepare(true),
                Stage::HardPrepareNoFees => hard_prepare(false),
                Stage::HardPrepareHome => {
                    let mut shot = hard_prepare(true);
                    paste(
                        &mut shot,
                        &tpl.home_icon,
                        HOME_ICON_AREA[0],
                        HOME_ICON_AREA[1],
                    );
                    shot
                }
                Stage::SweepDialog => {
                    let mut parts: Vec<(&Frame, (u32, u32))> = vec![
                        (&st.sweep_title, SWEEP_TITLE_AREA),
                        (&st.sweep_confirm, SWEEP_CONFIRM_AREA),
                    ];
                    if !scene.missing_dialog_costs {
                        parts.push((
                            &tpl.story_hard_token,
                            (HARD_TOKEN_ROI[0], HARD_TOKEN_ROI[1]),
                        ));
                        parts.push((
                            &tpl.story_hard_token_after,
                            (HARD_TOKEN_AFTER_ROI[0], HARD_TOKEN_AFTER_ROI[1]),
                        ));
                    }
                    page(&parts)
                }
                Stage::SweepResult => page(&[(&st.sweep_done, SWEEP_DONE_AREA)]),
                Stage::SideMenu => page(&[(
                    &tpl.challenge_entry,
                    (CHALLENGE_ENTRY_AREA[0], CHALLENGE_ENTRY_AREA[1]),
                )]),
                Stage::ChallengeList => page(&[(
                    &tpl.material_workshop,
                    (WORKSHOP_CARD_AREA[0], WORKSHOP_CARD_AREA[1]),
                )]),
                Stage::Workshop => page(&[(
                    &tpl.material_jelly_row,
                    (JELLY_ROW_AREA[0], JELLY_ROW_AREA[1]),
                )]),
                Stage::JellyLevel => page(&[(
                    &tpl.material_jelly_level1,
                    (JELLY_LEVEL1_AREA[0], JELLY_LEVEL1_AREA[1]),
                )]),
                Stage::MaterialPrepare => material_prepare(),
                Stage::MaterialPrepareSweep => {
                    let mut shot = material_prepare();
                    paste(
                        &mut shot,
                        &st.prepare_sweep,
                        SORTIE_PREPARE_SWEEP_AREA.0,
                        SORTIE_PREPARE_SWEEP_AREA.1,
                    );
                    shot
                }
                Stage::MaterialPrepareHome => {
                    let mut shot = material_prepare();
                    paste(
                        &mut shot,
                        &tpl.home_icon,
                        HOME_ICON_AREA[0],
                        HOME_ICON_AREA[1],
                    );
                    shot
                }
                Stage::BattleWave => page(&[
                    (&tpl.battle_wave, (BATTLE_WAVE_AREA[0], BATTLE_WAVE_AREA[1])),
                    (
                        &tpl.battle_auto_off,
                        (BATTLE_AUTO_OFF_AREA[0], BATTLE_AUTO_OFF_AREA[1]),
                    ),
                ]),
                Stage::ResultClear => page(&[
                    (
                        &tpl.result_clear,
                        (RESULT_CLEAR_AREA[0], RESULT_CLEAR_AREA[1]),
                    ),
                    (&tpl.home_icon, (HOME_ICON_AREA[0], HOME_ICON_AREA[1])),
                ]),
                Stage::ResultFail => page(&[
                    (&tpl.result_fail, (RESULT_FAIL_AREA[0], RESULT_FAIL_AREA[1])),
                    (&tpl.home_icon, (HOME_ICON_AREA[0], HOME_ICON_AREA[1])),
                ]),
                Stage::EnergyItemDialog => page(&[
                    (&st.energy_item_title, ENERGY_ITEM_TITLE_AREA),
                    (&st.energy_item_confirm, ENERGY_ITEM_CONFIRM_AREA),
                ]),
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
                Stage::StoryLobby | Stage::SideLobby if hit(LOBBY_SORTIE_POINT) => {
                    if scene.side {
                        Stage::SideMenu
                    } else {
                        Stage::StoryMenu
                    }
                }
                Stage::StoryMenu if hit(STORY_ENTRY_POINT) => Stage::StoryListNormal,
                Stage::StoryListNormal if hit(HARD_SWITCH_POINT) => Stage::StoryListHard,
                Stage::StoryListHard if hit(STAR_A_TAP) => Stage::ChapterLocked,
                Stage::StoryListHard if hit(STAR_B_TAP) => Stage::ChapterUnlocked,
                Stage::ChapterUnlocked if hit(ROW_TAP) => {
                    if scene.missing_fees {
                        Stage::HardPrepareNoFees
                    } else {
                        Stage::HardPrepare
                    }
                }
                Stage::HardPrepare if hit(SWEEP_POINT) => Stage::SweepDialog,
                Stage::MaterialPrepareSweep if hit(SWEEP_POINT) => Stage::SweepDialog,
                Stage::SweepDialog if hit(SWEEP_CONFIRM_POINT) => Stage::SweepResult,
                Stage::SweepResult if hit(SWEEP_DONE_POINT) => {
                    if scene.side {
                        Stage::MaterialPrepareHome
                    } else {
                        Stage::HardPrepareHome
                    }
                }
                Stage::HardPrepareHome if hit(HOME_POINT) => Stage::StoryLobby,
                Stage::MaterialPrepareHome if hit(HOME_POINT) => Stage::SideLobby,
                Stage::ResultClear | Stage::ResultFail if hit(HOME_POINT) => {
                    if scene.side {
                        Stage::SideLobby
                    } else {
                        Stage::StoryLobby
                    }
                }
                Stage::SideMenu if hit(CHALLENGE_ENTRY_POINT) => Stage::ChallengeList,
                Stage::ChallengeList if hit(WORKSHOP_TAP_POINT) => Stage::Workshop,
                Stage::Workshop if hit(JELLY_ROW_TAP_POINT) => Stage::JellyLevel,
                Stage::JellyLevel if hit(JELLY_LEVEL1_TAP_POINT) => {
                    if scene.side_sweep {
                        Stage::MaterialPrepareSweep
                    } else {
                        Stage::MaterialPrepare
                    }
                }
                Stage::MaterialPrepare if hit(MATERIAL_START_POINT) => Stage::BattleWave,
                Stage::BattleWave if hit(BATTLE_AUTO_POINT) => {
                    if scene.battle_clear {
                        Stage::ResultClear
                    } else {
                        Stage::ResultFail
                    }
                }
                Stage::StoryLobby | Stage::SideLobby
                    if hit(ENERGY_PLUS_POINT) && !scene.energy_full =>
                {
                    Stage::EnergyItemDialog
                }
                Stage::EnergyItemDialog if hit(ITEM_CONFIRM_POINT) => {
                    scene.energy_full = true;
                    if scene.side {
                        Stage::SideLobby
                    } else {
                        Stage::StoryLobby
                    }
                }
                stage => {
                    scene
                        .unexpected
                        .push(format!("tap ({x}, {y}) on {stage:?}"));
                    stage
                }
            };
            scene.stage = next;
        }

        fn handle_back(&self) {
            let mut scene = self.0.borrow_mut();
            scene.backs += 1;
            if scene.stage == Stage::ChapterLocked {
                scene.stage = Stage::StoryListHard;
            } else {
                let stage = scene.stage;
                scene.unexpected.push(format!("back on {stage:?}"));
            }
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
            match &args[2..] {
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
                    self.handle_back();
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
    fn templates_identify_story_and_side_pages_rows_stars_and_costs() {
        let tpl = templates().unwrap();
        let st = sortie_tpl();

        let normal = page(&[
            (
                &tpl.story_header,
                (STORY_HEADER_AREA[0], STORY_HEADER_AREA[1]),
            ),
            (
                &tpl.story_hard_switch,
                (STORY_HARD_SWITCH_AREA[0], STORY_HARD_SWITCH_AREA[1]),
            ),
            (&tpl.chapter_star, (355, STAR_A_Y)),
            (&tpl.chapter_star, (355, STAR_B_Y)),
        ]);
        assert!(is_story_list(tpl, &normal));
        assert!(is_normal_mode(tpl, &normal));
        assert!(!is_hard_mode(tpl, &normal));
        assert!(!is_chapter_page(tpl, &normal));
        let stars = find_chapter_stars(tpl, &normal);
        assert!(stars.contains(&(355, STAR_A_Y)), "{stars:?}");
        assert!(stars.contains(&(355, STAR_B_Y)), "{stars:?}");
        assert_eq!(
            stars.iter().min_by_key(|p| p.1).copied(),
            Some((355, STAR_A_Y))
        );

        let hard = page(&[
            (
                &tpl.story_header,
                (STORY_HEADER_AREA[0], STORY_HEADER_AREA[1]),
            ),
            (
                &tpl.normal_switch,
                (NORMAL_SWITCH_AREA[0], NORMAL_SWITCH_AREA[1]),
            ),
        ]);
        assert!(is_story_list(tpl, &hard));
        assert!(is_hard_mode(tpl, &hard));
        assert!(!is_normal_mode(tpl, &hard));
        assert!(find_chapter_stars(tpl, &hard).is_empty());

        let locked = page(&[
            (
                &tpl.story_chapter_icon,
                (STORY_CHAPTER_ICON_AREA[0], STORY_CHAPTER_ICON_AREA[1]),
            ),
            (
                &tpl.normal_switch,
                (NORMAL_SWITCH_AREA[0], NORMAL_SWITCH_AREA[1]),
            ),
        ]);
        assert!(is_chapter_page(tpl, &locked));
        assert_eq!(find_hard_row(tpl, &locked), None);

        let mut unlocked = locked;
        paste(&mut unlocked, &tpl.story_hard_row, ROW_X, ROW_Y);
        assert!(is_chapter_page(tpl, &unlocked));
        assert_eq!(find_hard_row(tpl, &unlocked), Some((ROW_X, ROW_Y)));

        let prepare = page(&[(&st.prepare_sweep, SORTIE_PREPARE_SWEEP_AREA)]);
        assert!(sortie::is_prepare_sweep_frame(&prepare));
        assert!(!hard_prepare_fees(tpl, &prepare));
        let paid = page(&[
            (&st.prepare_sweep, SORTIE_PREPARE_SWEEP_AREA),
            (
                &tpl.story_hard_balance,
                (HARD_BALANCE_ROI[0], HARD_BALANCE_ROI[1]),
            ),
            (&tpl.story_hard_unit, (HARD_UNIT_ROI[0], HARD_UNIT_ROI[1])),
        ]);
        assert!(hard_prepare_fees(tpl, &paid));

        let dialog = page(&[
            (&st.sweep_title, SWEEP_TITLE_AREA),
            (&st.sweep_confirm, SWEEP_CONFIRM_AREA),
            (
                &tpl.story_hard_token,
                (HARD_TOKEN_ROI[0], HARD_TOKEN_ROI[1]),
            ),
            (
                &tpl.story_hard_token_after,
                (HARD_TOKEN_AFTER_ROI[0], HARD_TOKEN_AFTER_ROI[1]),
            ),
        ]);
        assert!(sortie::is_sweep_dialog_frame(&dialog));
        assert!(hard_dialog_costs(tpl, &dialog));
        let no_costs = page(&[
            (&st.sweep_title, SWEEP_TITLE_AREA),
            (&st.sweep_confirm, SWEEP_CONFIRM_AREA),
        ]);
        assert!(sortie::is_sweep_dialog_frame(&no_costs));
        assert!(!hard_dialog_costs(tpl, &no_costs));

        let menu = page(&[(&tpl.story_entry, (STORY_ENTRY_AREA[0], STORY_ENTRY_AREA[1]))]);
        assert!(is_story_entry(tpl, &menu));
        assert!(!is_challenge_entry(tpl, &menu));
        let side_menu = page(&[(
            &tpl.challenge_entry,
            (CHALLENGE_ENTRY_AREA[0], CHALLENGE_ENTRY_AREA[1]),
        )]);
        assert!(is_challenge_entry(tpl, &side_menu));
        let challenge = page(&[(
            &tpl.material_workshop,
            (WORKSHOP_CARD_AREA[0], WORKSHOP_CARD_AREA[1]),
        )]);
        assert!(is_challenge_list(tpl, &challenge));
        let workshop = page(&[(
            &tpl.material_jelly_row,
            (JELLY_ROW_AREA[0], JELLY_ROW_AREA[1]),
        )]);
        assert!(is_workshop_page(tpl, &workshop));
        let level = page(&[(
            &tpl.material_jelly_level1,
            (JELLY_LEVEL1_AREA[0], JELLY_LEVEL1_AREA[1]),
        )]);
        assert!(is_jelly_level_page(tpl, &level));
        let material = page(&[
            (
                &tpl.material_prepare_banner,
                (
                    MATERIAL_PREPARE_BANNER_AREA[0],
                    MATERIAL_PREPARE_BANNER_AREA[1],
                ),
            ),
            (
                &tpl.material_start,
                (MATERIAL_START_AREA[0], MATERIAL_START_AREA[1]),
            ),
        ]);
        assert!(is_material_prepare(tpl, &material));
        assert!(!sortie::is_prepare_sweep_frame(&material));
        let mut material_sweep = material;
        paste(
            &mut material_sweep,
            &st.prepare_sweep,
            SORTIE_PREPARE_SWEEP_AREA.0,
            SORTIE_PREPARE_SWEEP_AREA.1,
        );
        assert!(is_material_prepare(tpl, &material_sweep));
        assert!(sortie::is_prepare_sweep_frame(&material_sweep));

        let wave = page(&[(&tpl.battle_wave, (BATTLE_WAVE_AREA[0], BATTLE_WAVE_AREA[1]))]);
        assert!(is_battle_wave(tpl, &wave));
        assert!(!is_battle_auto_off(tpl, &wave));
        let auto_off = page(&[
            (&tpl.battle_wave, (BATTLE_WAVE_AREA[0], BATTLE_WAVE_AREA[1])),
            (
                &tpl.battle_auto_off,
                (BATTLE_AUTO_OFF_AREA[0], BATTLE_AUTO_OFF_AREA[1]),
            ),
        ]);
        assert!(is_battle_auto_off(tpl, &auto_off));
        let clear = page(&[
            (
                &tpl.result_clear,
                (RESULT_CLEAR_AREA[0], RESULT_CLEAR_AREA[1]),
            ),
            (&tpl.home_icon, (HOME_ICON_AREA[0], HOME_ICON_AREA[1])),
        ]);
        assert!(is_result_clear(tpl, &clear));
        assert!(is_result(tpl, &clear));
        assert!(!is_result_fail(tpl, &clear));
        assert!(home_icon_present(tpl, &clear));
        let fail = page(&[
            (&tpl.result_fail, (RESULT_FAIL_AREA[0], RESULT_FAIL_AREA[1])),
            (&tpl.home_icon, (HOME_ICON_AREA[0], HOME_ICON_AREA[1])),
        ]);
        assert!(is_result_fail(tpl, &fail));
        assert!(is_result(tpl, &fail));
        assert!(!is_result_clear(tpl, &fail));
    }

    #[test]
    fn story_hard_flow_switches_mode_skips_locked_chapter_sweeps_and_refills() {
        let adb = Adb(Fake::new(false, false));
        let out = sortie_story(&adb, &device(), Instant::now()).unwrap();
        assert_eq!(out.mode, crate::sortie::SortieMode::Story);
        assert_eq!(out.method, SortieMethod::Sweep);
        assert_eq!(out.refills, 1);
        assert_eq!(out.item_refills, 1);
        assert_eq!(out.gem_refills, 0);
        assert!(sortie::energy_full(&out.frame));
        let scene = adb.0 .0.borrow();
        assert!(scene.unexpected.is_empty(), "{:?}", scene.unexpected);
        assert_eq!(scene.backs, 1);
        assert_eq!(scene.stage, Stage::StoryLobby);
        assert_eq!(
            scene.taps,
            vec![
                LOBBY_SORTIE_POINT,
                STORY_ENTRY_POINT,
                HARD_SWITCH_POINT,
                STAR_A_TAP,
                STAR_B_TAP,
                ROW_TAP,
                SWEEP_POINT,
                SWEEP_CONFIRM_POINT,
                SWEEP_DONE_POINT,
                HOME_POINT,
                ENERGY_PLUS_POINT,
                ITEM_CONFIRM_POINT,
            ]
        );
    }

    #[test]
    fn story_hard_flow_stops_before_sweep_when_prepare_fees_are_missing() {
        let adb = Adb(Fake::new(false, true));
        adb.0 .0.borrow_mut().missing_fees = true;
        let err = sortie_story(&adb, &device(), Instant::now()).unwrap_err();
        assert!(err.contains("费用标识"), "{err}");
        let scene = adb.0 .0.borrow();
        assert!(scene.unexpected.is_empty(), "{:?}", scene.unexpected);
        assert_eq!(scene.stage, Stage::HardPrepareNoFees);
        assert!(!scene.taps.contains(&SWEEP_POINT));
        assert!(!scene.taps.contains(&SWEEP_CONFIRM_POINT));
    }

    #[test]
    fn story_hard_flow_stops_before_confirm_when_dialog_costs_are_missing() {
        let adb = Adb(Fake::new(false, true));
        adb.0 .0.borrow_mut().missing_dialog_costs = true;
        let err = sortie_story(&adb, &device(), Instant::now()).unwrap_err();
        assert!(err.contains("消耗标识"), "{err}");
        let scene = adb.0 .0.borrow();
        assert!(scene.unexpected.is_empty(), "{:?}", scene.unexpected);
        assert_eq!(scene.stage, Stage::SweepDialog);
        assert_eq!(scene.taps.last().copied(), Some(SWEEP_POINT));
        assert!(!scene.taps.contains(&SWEEP_CONFIRM_POINT));
    }

    #[test]
    fn side_manual_battle_success_enables_auto_returns_home_and_refills() {
        let adb = Adb(Fake::new(true, false));
        let out = sortie_side(&adb, &device(), Instant::now()).unwrap();
        assert_eq!(out.mode, crate::sortie::SortieMode::Side);
        assert_eq!(out.method, SortieMethod::Battle);
        assert_eq!(out.refills, 1);
        assert_eq!(out.item_refills, 1);
        assert_eq!(out.gem_refills, 0);
        assert!(sortie::energy_full(&out.frame));
        let scene = adb.0 .0.borrow();
        assert!(scene.unexpected.is_empty(), "{:?}", scene.unexpected);
        assert_eq!(scene.stage, Stage::SideLobby);
        assert_eq!(
            scene.taps,
            vec![
                LOBBY_SORTIE_POINT,
                CHALLENGE_ENTRY_POINT,
                WORKSHOP_TAP_POINT,
                JELLY_ROW_TAP_POINT,
                JELLY_LEVEL1_TAP_POINT,
                MATERIAL_START_POINT,
                BATTLE_AUTO_POINT,
                HOME_POINT,
                ENERGY_PLUS_POINT,
                ITEM_CONFIRM_POINT,
            ]
        );
    }

    #[test]
    fn side_manual_battle_failure_returns_home_with_error_and_does_not_refill() {
        let adb = Adb(Fake::new(true, true));
        adb.0 .0.borrow_mut().battle_clear = false;
        let err = sortie_side(&adb, &device(), Instant::now()).unwrap_err();
        assert!(err.contains("FAIL"), "{err}");
        assert!(err.contains("游戏大厅"), "{err}");
        let scene = adb.0 .0.borrow();
        assert!(scene.unexpected.is_empty(), "{:?}", scene.unexpected);
        assert_eq!(scene.stage, Stage::SideLobby);
        assert_eq!(
            scene.taps,
            vec![
                LOBBY_SORTIE_POINT,
                CHALLENGE_ENTRY_POINT,
                WORKSHOP_TAP_POINT,
                JELLY_ROW_TAP_POINT,
                JELLY_LEVEL1_TAP_POINT,
                MATERIAL_START_POINT,
                BATTLE_AUTO_POINT,
                HOME_POINT,
            ]
        );
        assert!(!scene.taps.contains(&ENERGY_PLUS_POINT));
    }

    #[test]
    fn side_sweep_branch_uses_sweep_when_prepare_sweep_is_available() {
        let adb = Adb(Fake::new(true, true));
        adb.0 .0.borrow_mut().side_sweep = true;
        let out = sortie_side(&adb, &device(), Instant::now()).unwrap();
        assert_eq!(out.mode, crate::sortie::SortieMode::Side);
        assert_eq!(out.method, SortieMethod::Sweep);
        assert_eq!(out.refills, 0);
        let scene = adb.0 .0.borrow();
        assert!(scene.unexpected.is_empty(), "{:?}", scene.unexpected);
        assert_eq!(scene.stage, Stage::SideLobby);
        assert_eq!(
            scene.taps,
            vec![
                LOBBY_SORTIE_POINT,
                CHALLENGE_ENTRY_POINT,
                WORKSHOP_TAP_POINT,
                JELLY_ROW_TAP_POINT,
                JELLY_LEVEL1_TAP_POINT,
                SWEEP_POINT,
                SWEEP_CONFIRM_POINT,
                SWEEP_DONE_POINT,
                HOME_POINT,
            ]
        );
        assert!(!scene.taps.contains(&MATERIAL_START_POINT));
    }
}
