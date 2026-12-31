//! Sortie (出击) automated flow for XXL on an explicitly selected local emulator.
//!
//! The 活动 branch (出击 → 活动 → the bottom activity ticket → 出发, finds the 出包-4 level card
//! in the level list, scrolling to both ends when it is not on the current screen), opens its
//! preparation page, uses 速通 once, returns to the lobby and tops the energy
//! back up to full (items first, then diamonds). Every click position is
//! derived from a template match first; a failed match stops with an error.
//! 主线 (困难速通) and 支线 (观光工坊素材关) live in `crate::story`.
use crate::adb::{decode, Adb, Device, Frame, Transport, MIN_API};
use crate::login::match_rms;
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

const CANVAS: (u32, u32) = (1080, 1920);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortieMode {
    Story,
    Side,
    Activity,
    Challenge,
}

impl SortieMode {
    pub const ALL: [SortieMode; 4] = [
        SortieMode::Story,
        SortieMode::Side,
        SortieMode::Activity,
        SortieMode::Challenge,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SortieMode::Story => "主线",
            SortieMode::Side => "支线",
            SortieMode::Activity => "活动",
            SortieMode::Challenge => "挑战",
        }
    }

    pub fn available(self) -> bool {
        !matches!(self, SortieMode::Challenge)
    }
}

pub fn unsupported_reason(mode: SortieMode) -> String {
    format!(
        "出击模式「{}」尚未接入：当前支持「主线」（普通三星关卡速通刷取升级材料、困难三星关卡速通刷取角色碎片与突破材料等，可指定章节与关卡）、「支线」（观光工坊果冻工坊 LV1 升级材料）与「活动」（出包-4 速通）；「挑战」中的其他入口仍在开发。",
        mode.label()
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoryDifficulty {
    Normal,
    Hard,
}

impl StoryDifficulty {
    pub const ALL: [StoryDifficulty; 2] = [StoryDifficulty::Normal, StoryDifficulty::Hard];

    pub fn label(self) -> &'static str {
        match self {
            StoryDifficulty::Normal => "普通",
            StoryDifficulty::Hard => "困难",
        }
    }

    /// What the difficulty is farmed for, shown in the UI and logs.
    pub fn reward_label(self) -> &'static str {
        match self {
            StoryDifficulty::Normal => "升级材料",
            StoryDifficulty::Hard => "角色碎片与突破材料等",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoryTarget {
    pub chapter: u16,
    pub stage: u16,
}

impl StoryTarget {
    pub fn label(self) -> String {
        format!("{}-{}", self.chapter, self.stage)
    }

    pub fn validate(self) -> Result<(), String> {
        if !(1..=99).contains(&self.chapter) || !(1..=999).contains(&self.stage) {
            return Err(format!(
                "目标关卡「{}」无效：章节需为 1-99，关卡需为 1-999。",
                self.label()
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SortieSettings {
    pub mode: SortieMode,
    pub story_difficulty: StoryDifficulty,
    pub story_target: Option<StoryTarget>,
}

impl Default for SortieSettings {
    fn default() -> Self {
        Self {
            mode: SortieMode::Activity,
            story_difficulty: StoryDifficulty::Normal,
            story_target: None,
        }
    }
}

#[derive(Debug)]
pub struct SortieOutcome {
    pub frame: Frame,
    pub elapsed: Duration,
    pub mode: SortieMode,
    pub method: SortieMethod,
    pub refills: u32,
    pub item_refills: u32,
    pub gem_refills: u32,
    /// Set for story runs: which difficulty was selected.
    pub story_difficulty: Option<StoryDifficulty>,
    /// Set for story runs: requested chapter-stage target, if any.
    pub story_target: Option<StoryTarget>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortieMethod {
    Sweep,
    Battle,
}

// Template areas measured on real 1080x1920 screenshots of v1.8.3.
const LOBBY_AVATAR_AREA: [u32; 4] = [60, 60, 350, 160];
const SORTIE_MENU_AREA: [u32; 4] = [70, 1260, 480, 310];
const EVENT_LIST_AREA: [u32; 4] = [320, 300, 440, 300];
const EVENT_LOBBY_AREA: [u32; 4] = [740, 1215, 140, 80];
const EVENT_HEADER_AREA: [u32; 4] = [280, 80, 520, 80];
const PREPARE_SWEEP_AREA: [u32; 4] = [275, 1785, 275, 65];
const SWEEP_TITLE_AREA: [u32; 4] = [470, 570, 150, 85];
const SWEEP_CONFIRM_AREA: [u32; 4] = [580, 1160, 220, 75];
const SWEEP_DONE_AREA: [u32; 4] = [425, 1425, 230, 80];
const ENERGY_ITEM_TITLE_AREA: [u32; 4] = [430, 430, 250, 80];
const ENERGY_ITEM_CONFIRM_AREA: [u32; 4] = [570, 1285, 240, 75];
const ENERGY_GEM_TITLE_AREA: [u32; 4] = [430, 525, 250, 85];
const ENERGY_GEM_CONFIRM_AREA: [u32; 4] = [570, 1185, 240, 75];

// RGB RMS ceilings measured against all real screenshots of the probe set.
const PAGE_MAX_RMS: f64 = 25.0;
const HEADER_MAX_RMS: f64 = 15.0;
const ROW_MAX_RMS: f64 = 22.0;
const ROW_COARSE_RMS: f64 = 40.0;
const ROW_SCAN_X: u32 = 410;
const ROW_SCAN_MIN_Y: u32 = 200;
const ROW_SCAN_MAX_Y: u32 = 1780;
const ROW_SCAN_STEP: u32 = 4;
const ROW_SCAN_CANDIDATES: usize = 8;

// Tap positions in canvas coordinates, verified on the real device.
const LOBBY_SORTIE_POINT: (u32, u32) = (540, 1720);
const MENU_EVENT_POINT: (u32, u32) = (300, 1350);
const EVENT_TICKET_POINT: (u32, u32) = (540, 450);
const EVENT_GO_POINT: (u32, u32) = (815, 1230);
const ROW_TAP_X: u32 = 540;
const ROW_TAP_DY: u32 = 80;
const SWEEP_POINT: (u32, u32) = (410, 1818);
const SWEEP_CONFIRM_POINT: (u32, u32) = (690, 1196);
const SWEEP_DONE_POINT: (u32, u32) = (540, 1457);
const HOME_POINT: (u32, u32) = (1014, 1830);
const ENERGY_PLUS_POINT: (u32, u32) = (640, 1808);
const ITEM_CONFIRM_POINT: (u32, u32) = (690, 1320);
const ITEM_CANCEL_POINT: (u32, u32) = (390, 1320);
const GEM_CONFIRM_POINT: (u32, u32) = (690, 1222);
const GEM_CANCEL_POINT: (u32, u32) = (390, 1222);

/// Downward pull on the level list to reveal the upper part of the list.
const SWIPE_FROM: (u32, u32) = (729, 604);
const SWIPE_TO: (u32, u32) = (729, 1084);
const SWIPE_MS: u32 = 900;

/// While looking for the 出包-4 event level: scroll the list in one direction up to
/// this many gestures, then reverse and scroll to the other end. Only report the
/// level as missing once both ends have been reached.
const EVENT_SCROLL_MAX_SWIPES: usize = 30;
/// Comparison window for the scrolling level list (1080x1920 canvas, excluding the
/// header and bottom buttons). Sub-sampled with EVENT_SCROLL_STEP.
const EVENT_SCROLL_AREA: [u32; 4] = [40, 170, 1000, 1590];
const EVENT_SCROLL_STEP: u32 = 8;
/// Mean absolute RGB difference above which two frames count as different (real
/// scroll steps measure ~35-47; a still list with the side arrow animation ~0.3).
const EVENT_SCROLL_MAX_DIFF: f64 = 2.0;
#[cfg(test)]
const EVENT_SETTLE_WAIT: Duration = Duration::from_millis(1);
#[cfg(not(test))]
const EVENT_SETTLE_WAIT: Duration = Duration::from_millis(350);
#[cfg(test)]
const EVENT_STABLE_WINDOW: Duration = Duration::from_secs(60);
#[cfg(not(test))]
const EVENT_STABLE_WINDOW: Duration = Duration::from_secs(4);
#[cfg(test)]
const EVENT_SCROLL_POLL: Duration = Duration::from_millis(5);
#[cfg(not(test))]
const EVENT_SCROLL_POLL: Duration = Duration::from_millis(150);

/// Lobby energy number region and yellow-pixel test for "energy is full".
const ENERGY_AREA: [u32; 4] = [495, 1785, 120, 30];
const ENERGY_FULL_MIN_PIXELS: u64 = 150;

const POLL: Duration = Duration::from_millis(350);
const STEP_TIMEOUT: Duration = Duration::from_secs(15);
const FLOW_TIMEOUT: Duration = Duration::from_secs(150);
const POST_TAP_SETTLE: Duration = Duration::from_millis(900);
const MAX_REFILLS: u32 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EnergyDialog {
    Item,
    Gem,
}

struct Templates {
    lobby_avatar: Frame,
    sortie_menu: Frame,
    event_list: Frame,
    event_lobby: Frame,
    event_level_header: Frame,
    event_level_row: Frame,
    prepare_sweep: Frame,
    sweep_title: Frame,
    sweep_confirm: Frame,
    sweep_done: Frame,
    energy_item_title: Frame,
    energy_item_confirm: Frame,
    energy_gem_title: Frame,
    energy_gem_confirm: Frame,
}

fn templates() -> Result<&'static Templates, String> {
    static TEMPLATES: OnceLock<Result<Templates, String>> = OnceLock::new();
    TEMPLATES
        .get_or_init(|| {
            Ok(Templates {
                lobby_avatar: decode(include_bytes!("../assets/sortie/lobby_avatar.png"))
                    .map_err(|e| format!("大厅头像模板损坏：{e}"))?,
                sortie_menu: decode(include_bytes!("../assets/sortie/sortie_menu.png"))
                    .map_err(|e| format!("出击菜单模板损坏：{e}"))?,
                event_list: decode(include_bytes!("../assets/sortie/event_list.png"))
                    .map_err(|e| format!("活动列表模板损坏：{e}"))?,
                event_lobby: decode(include_bytes!("../assets/sortie/event_lobby.png"))
                    .map_err(|e| format!("活动页模板损坏：{e}"))?,
                event_level_header: decode(include_bytes!(
                    "../assets/sortie/event_level_header.png"
                ))
                .map_err(|e| format!("活动关卡页顶栏模板损坏：{e}"))?,
                event_level_row: decode(include_bytes!("../assets/sortie/event_level_row.png"))
                    .map_err(|e| format!("活动关卡行模板损坏：{e}"))?,
                prepare_sweep: decode(include_bytes!("../assets/sortie/prepare_sweep.png"))
                    .map_err(|e| format!("准备页速通模板损坏：{e}"))?,
                sweep_title: decode(include_bytes!("../assets/sortie/sweep_dialog_title.png"))
                    .map_err(|e| format!("速通弹窗标题模板损坏：{e}"))?,
                sweep_confirm: decode(include_bytes!("../assets/sortie/sweep_dialog_confirm.png"))
                    .map_err(|e| format!("速通弹窗确定模板损坏：{e}"))?,
                sweep_done: decode(include_bytes!("../assets/sortie/sweep_result_done.png"))
                    .map_err(|e| format!("速通结果完成模板损坏：{e}"))?,
                energy_item_title: decode(include_bytes!("../assets/sortie/energy_item_title.png"))
                    .map_err(|e| format!("补充能量道具标题模板损坏：{e}"))?,
                energy_item_confirm: decode(include_bytes!(
                    "../assets/sortie/energy_item_confirm.png"
                ))
                .map_err(|e| format!("补充能量道具确定模板损坏：{e}"))?,
                energy_gem_title: decode(include_bytes!("../assets/sortie/energy_gem_title.png"))
                    .map_err(|e| format!("补充能量钻石标题模板损坏：{e}"))?,
                energy_gem_confirm: decode(include_bytes!(
                    "../assets/sortie/energy_gem_confirm.png"
                ))
                .map_err(|e| format!("补充能量钻石确定模板损坏：{e}"))?,
            })
        })
        .as_ref()
        .map_err(Clone::clone)
}

fn area_matches(image: &Frame, template: &Frame, area: [u32; 4], max_rms: f64) -> bool {
    match_rms(image, template, area, CANVAS) <= max_rms
}

fn is_lobby(tpl: &Templates, frame: &Frame) -> bool {
    area_matches(frame, &tpl.lobby_avatar, LOBBY_AVATAR_AREA, PAGE_MAX_RMS)
}

fn is_sortie_menu(tpl: &Templates, frame: &Frame) -> bool {
    area_matches(frame, &tpl.sortie_menu, SORTIE_MENU_AREA, PAGE_MAX_RMS)
}

fn is_event_list(tpl: &Templates, frame: &Frame) -> bool {
    area_matches(frame, &tpl.event_list, EVENT_LIST_AREA, PAGE_MAX_RMS)
}

fn is_event_lobby(tpl: &Templates, frame: &Frame) -> bool {
    area_matches(frame, &tpl.event_lobby, EVENT_LOBBY_AREA, PAGE_MAX_RMS)
}

fn is_event_level(tpl: &Templates, frame: &Frame) -> bool {
    area_matches(
        frame,
        &tpl.event_level_header,
        EVENT_HEADER_AREA,
        HEADER_MAX_RMS,
    )
}

fn is_prepare(tpl: &Templates, frame: &Frame) -> bool {
    area_matches(frame, &tpl.prepare_sweep, PREPARE_SWEEP_AREA, PAGE_MAX_RMS)
}

fn is_sweep_dialog(tpl: &Templates, frame: &Frame) -> bool {
    area_matches(frame, &tpl.sweep_title, SWEEP_TITLE_AREA, PAGE_MAX_RMS)
        && area_matches(frame, &tpl.sweep_confirm, SWEEP_CONFIRM_AREA, PAGE_MAX_RMS)
}

fn is_sweep_result(tpl: &Templates, frame: &Frame) -> bool {
    area_matches(frame, &tpl.sweep_done, SWEEP_DONE_AREA, PAGE_MAX_RMS)
}

fn energy_dialog(tpl: &Templates, frame: &Frame) -> Option<EnergyDialog> {
    if area_matches(
        frame,
        &tpl.energy_item_title,
        ENERGY_ITEM_TITLE_AREA,
        PAGE_MAX_RMS,
    ) && area_matches(
        frame,
        &tpl.energy_item_confirm,
        ENERGY_ITEM_CONFIRM_AREA,
        PAGE_MAX_RMS,
    ) {
        return Some(EnergyDialog::Item);
    }
    if area_matches(
        frame,
        &tpl.energy_gem_title,
        ENERGY_GEM_TITLE_AREA,
        PAGE_MAX_RMS,
    ) && area_matches(
        frame,
        &tpl.energy_gem_confirm,
        ENERGY_GEM_CONFIRM_AREA,
        PAGE_MAX_RMS,
    ) {
        return Some(EnergyDialog::Gem);
    }
    None
}

fn map_point(frame: &Frame, x: u32, y: u32) -> (u32, u32) {
    let px = (((x as f64 + 0.5) / CANVAS.0 as f64) * frame.width as f64).floor() as i64;
    let py = (((y as f64 + 0.5) / CANVAS.1 as f64) * frame.height as f64).floor() as i64;
    (
        px.clamp(0, frame.width.saturating_sub(1) as i64) as u32,
        py.clamp(0, frame.height.saturating_sub(1) as i64) as u32,
    )
}

/// Yellow energy digits in the lobby are the "full energy" indicator; the
/// white digits of a non-full lobby contain no such pixels.
pub(crate) fn energy_full(frame: &Frame) -> bool {
    if frame.width == 0 || frame.height == 0 {
        return false;
    }
    let [ax, ay, aw, ah] = ENERGY_AREA;
    let mut yellow = 0_u64;
    for dy in 0..ah {
        for dx in 0..aw {
            let (x, y) = map_point(frame, ax + dx, ay + dy);
            let i = ((y as usize) * frame.width as usize + x as usize) * 4;
            let b = frame.bgra[i] as u32;
            let g = frame.bgra[i + 1] as u32;
            let r = frame.bgra[i + 2] as u32;
            if r > 150 && g > 110 && b < 100 {
                yellow += 1;
            }
        }
    }
    yellow >= ENERGY_FULL_MIN_PIXELS
}

fn row_area(tpl: &Templates, y: u32) -> [u32; 4] {
    [
        ROW_SCAN_X,
        y,
        tpl.event_level_row.width,
        tpl.event_level_row.height,
    ]
}

/// Coarse RGB RMS used to shortlist vertical positions of the level row.
fn coarse_rms(image: &Frame, template: &Frame, area: [u32; 4]) -> f64 {
    let [ax, ay, aw, ah] = area;
    if template.width != aw || template.height != ah || image.width == 0 || image.height == 0 {
        return f64::INFINITY;
    }
    let (img_w, img_h) = (image.width as f64, image.height as f64);
    let (can_w, can_h) = (CANVAS.0 as f64, CANVAS.1 as f64);
    let (tpl_w, tpl_h) = (template.width as usize, template.height as usize);
    let mut total = 0.0_f64;
    let mut compared = 0_u64;
    for ty in (0..tpl_h).step_by(4) {
        let y = (((ay as f64 + ty as f64 + 0.5) / can_h) * img_h).floor() as i64;
        let y = y.clamp(0, image.height as i64 - 1) as usize;
        for tx in (0..tpl_w).step_by(4) {
            let x = (((ax as f64 + tx as f64 + 0.5) / can_w) * img_w).floor() as i64;
            let x = x.clamp(0, image.width as i64 - 1) as usize;
            let i = (y * image.width as usize + x) * 4;
            let t = (ty * tpl_w + tx) * 4;
            for k in 0..3 {
                let d = image.bgra[i + k] as f64 - template.bgra[t + k] as f64;
                total += d * d;
                compared += 1;
            }
        }
    }
    if compared == 0 {
        f64::INFINITY
    } else {
        (total / compared as f64).sqrt()
    }
}

/// Scan the whole frame vertically for the complete 出包-4 row. Returns the
/// canvas y of the row's top edge, or None when no complete row is visible.
fn find_event_row(tpl: &Templates, image: &Frame) -> Option<u32> {
    let row = &tpl.event_level_row;
    let mut coarse: Vec<(f64, u32)> = Vec::new();
    let mut y = ROW_SCAN_MIN_Y;
    while y <= ROW_SCAN_MAX_Y {
        let area = [ROW_SCAN_X, y, row.width, row.height];
        let score = coarse_rms(image, row, area);
        if score <= ROW_COARSE_RMS {
            coarse.push((score, y));
        }
        y += ROW_SCAN_STEP;
    }
    coarse.sort_by(|a, b| a.0.total_cmp(&b.0));
    coarse.truncate(ROW_SCAN_CANDIDATES);
    let mut best = f64::INFINITY;
    let mut found = None;
    for (_, center) in coarse {
        let lo = center.saturating_sub(ROW_SCAN_STEP).max(ROW_SCAN_MIN_Y);
        let hi = (center + ROW_SCAN_STEP).min(ROW_SCAN_MAX_Y);
        for yy in lo..=hi {
            let score = match_rms(image, row, row_area(tpl, yy), CANVAS);
            if score < best {
                best = score;
                found = Some(yy);
            }
        }
    }
    if best <= ROW_MAX_RMS {
        found
    } else {
        None
    }
}

/// Whether the event level list content moved between two frames. The comparison
/// ignores the side arrows and top/bottom chrome so their animation never looks
/// like a scroll.
fn event_list_changed(before: &Frame, after: &Frame) -> bool {
    if before.width != after.width || before.height != after.height {
        return true;
    }
    if before.width == 0 || before.height == 0 {
        return true;
    }
    let expected = before.width as usize * before.height as usize * 4;
    if before.bgra.len() < expected || after.bgra.len() < expected {
        return true;
    }
    let [ax, ay, aw, ah] = EVENT_SCROLL_AREA;
    let mut total = 0.0_f64;
    let mut compared = 0_u64;
    let mut dy = 0;
    while dy < ah {
        let mut dx = 0;
        while dx < aw {
            let (x1, y1) = map_point(before, ax + dx, ay + dy);
            let (x2, y2) = map_point(after, ax + dx, ay + dy);
            let i = ((y1 as usize) * before.width as usize + x1 as usize) * 4;
            let j = ((y2 as usize) * after.width as usize + x2 as usize) * 4;
            for k in 0..3 {
                total += (before.bgra[i + k] as f64 - after.bgra[j + k] as f64).abs();
                compared += 1;
            }
            dx += EVENT_SCROLL_STEP;
        }
        dy += EVENT_SCROLL_STEP;
    }
    compared == 0 || total / compared as f64 > EVENT_SCROLL_MAX_DIFF
}

/// Wait until the level list stops moving: two consecutive screenshots have
/// the same list content. `before` is the reference frame from before the
/// swipe (or the frame where the level page was first recognised).
fn wait_event_list_stable<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    deadline: Instant,
    before: Frame,
) -> Result<Frame, String> {
    let until = (Instant::now() + EVENT_STABLE_WINDOW).min(deadline);
    let mut prev = before;
    loop {
        let now = Instant::now();
        if now >= deadline {
            return Err(format!(
                "出击流程超过 {} 秒仍未完成，等待活动关卡列表稳定时已停止。请确认 XXL 停留在正确画面后重试。",
                FLOW_TIMEOUT.as_secs()
            ));
        }
        if now >= until {
            return Err(format!(
                "活动关卡列表画面在 {} 秒内持续变化，未能确认滑动后的位置。已停止，未点击任何关卡。",
                EVENT_STABLE_WINDOW.as_secs()
            ));
        }
        thread::sleep(EVENT_SCROLL_POLL.min(until - now));
        let next = adb.screenshot(device)?;
        if !event_list_changed(&prev, &next) {
            return Ok(next);
        }
        prev = next;
    }
}

pub(crate) fn tap_canvas<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    frame: &Frame,
    point: (u32, u32),
) -> Result<(), String> {
    let (x, y) = map_point(frame, point.0, point.1);
    adb.tap(device, x, y)
}

fn swipe_canvas<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    frame: &Frame,
    from: (u32, u32),
    to: (u32, u32),
    duration_ms: u32,
) -> Result<(), String> {
    let (x1, y1) = map_point(frame, from.0, from.1);
    let (x2, y2) = map_point(frame, to.0, to.1);
    adb.swipe(device, x1, y1, x2, y2, duration_ms)
}

pub(crate) fn wait_for<T: Transport, F: Fn(&Frame) -> bool>(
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
                    "出击流程超过 {} 秒仍未完成，等待{}时已停止。请确认 XXL 停留在正确画面后重试。",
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

fn wait_energy_outcome<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    tpl: &Templates,
    deadline: Instant,
) -> Result<(Frame, Option<EnergyDialog>), String> {
    let step_deadline = deadline.min(Instant::now() + STEP_TIMEOUT);
    loop {
        let frame = adb.screenshot(device)?;
        if is_lobby(tpl, &frame) {
            return Ok((frame, None));
        }
        if let Some(dialog) = energy_dialog(tpl, &frame) {
            return Ok((frame, Some(dialog)));
        }
        let now = Instant::now();
        if now >= step_deadline {
            return Err(format!(
                "确认补充能量后等待{}超时（{} 秒）。请确认 XXL 停留在正确画面后重试。",
                "“游戏大厅”或“补充能量”弹窗",
                STEP_TIMEOUT.as_secs()
            ));
        }
        thread::sleep(POLL.min(step_deadline - now));
    }
}

pub(crate) fn is_lobby_frame(frame: &Frame) -> bool {
    templates().is_ok_and(|tpl| is_lobby(tpl, frame))
}

pub(crate) fn is_prepare_sweep_frame(frame: &Frame) -> bool {
    templates().is_ok_and(|tpl| is_prepare(tpl, frame))
}

pub(crate) fn is_sweep_dialog_frame(frame: &Frame) -> bool {
    templates().is_ok_and(|tpl| is_sweep_dialog(tpl, frame))
}

pub(crate) fn is_sweep_result_frame(frame: &Frame) -> bool {
    templates().is_ok_and(|tpl| is_sweep_result(tpl, frame))
}

pub(crate) struct RefillOutcome {
    pub frame: Frame,
    pub refills: u32,
    pub item_refills: u32,
    pub gem_refills: u32,
}

/// Top up lobby energy to full: items first, then diamonds; cancel a sticky
/// dialog back to the lobby and report how many refills were performed.
pub(crate) fn refill_energy<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    deadline: Instant,
    start_frame: &Frame,
) -> Result<RefillOutcome, String> {
    let tpl = templates()?;
    let mut frame = start_frame.clone();
    let mut refills = 0_u32;
    let mut item_refills = 0_u32;
    let mut gem_refills = 0_u32;
    loop {
        if energy_full(&frame) {
            break;
        }
        if refills >= MAX_REFILLS {
            return Err(format!(
                "已连续补充能量 {MAX_REFILLS} 次，仍未检测到体力已满，已停止（请检查游戏内能量或补充道具/钻石）。"
            ));
        }
        tap_canvas(adb, device, &frame, ENERGY_PLUS_POINT)?;
        let dialog_frame = wait_for(adb, device, deadline, "“补充能量”弹窗", |f| {
            energy_dialog(tpl, f).is_some()
        })?;
        let dialog = energy_dialog(tpl, &dialog_frame)
            .ok_or("未能识别“补充能量”弹窗的消耗类型（道具或钻石），已停止。")?;
        match dialog {
            EnergyDialog::Item => {
                tap_canvas(adb, device, &dialog_frame, ITEM_CONFIRM_POINT)?;
                item_refills += 1;
            }
            EnergyDialog::Gem => {
                tap_canvas(adb, device, &dialog_frame, GEM_CONFIRM_POINT)?;
                gem_refills += 1;
            }
        }
        refills += 1;
        thread::sleep(POST_TAP_SETTLE.min(POLL.max(Duration::from_millis(700))));
        let (after, still_dialog) = wait_energy_outcome(adb, device, tpl, deadline)?;
        frame = after;
        if let Some(dialog) = still_dialog {
            match dialog {
                EnergyDialog::Item => {
                    tap_canvas(adb, device, &frame, ITEM_CANCEL_POINT)?;
                }
                EnergyDialog::Gem => {
                    tap_canvas(adb, device, &frame, GEM_CANCEL_POINT)?;
                }
            }
            frame = wait_for(
                adb,
                device,
                deadline,
                "取消补充能量后的“游戏大厅”",
                |f| is_lobby(tpl, f),
            )?;
        }
    }
    Ok(RefillOutcome {
        frame,
        refills,
        item_refills,
        gem_refills,
    })
}

/// Run the sortie flow from the game lobby for the selected mode.
pub fn sortie<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    settings: SortieSettings,
) -> Result<SortieOutcome, String> {
    if !settings.mode.available() {
        return Err(unsupported_reason(settings.mode));
    }
    let version = adb.diagnose(device)?;
    if version.api < MIN_API {
        return Err("系统版本过低，请换用 Android 10（API 29）或更高版本。".into());
    }
    let started = Instant::now();
    match settings.mode {
        SortieMode::Story => {
            return crate::story::sortie_story(
                adb,
                device,
                started,
                settings.story_difficulty,
                settings.story_target,
            )
        }
        SortieMode::Side => return crate::story::sortie_side(adb, device, started),
        SortieMode::Challenge => return Err(unsupported_reason(settings.mode)),
        SortieMode::Activity => {}
    }
    let tpl = templates()?;
    let deadline = started + FLOW_TIMEOUT;

    let mut frame = wait_for(
        adb,
        device,
        deadline,
        "“游戏大厅”（请先运行“登录”任务并停留在游戏大厅）",
        |f| is_lobby(tpl, f),
    )?;

    // 大厅 → 出击 → 活动 → 活动列表 → 活动页 → 出发
    tap_canvas(adb, device, &frame, LOBBY_SORTIE_POINT)?;
    wait_for(adb, device, deadline, "“出击”菜单", |f| {
        is_sortie_menu(tpl, f)
    })?;
    tap_canvas(adb, device, &frame, MENU_EVENT_POINT)?;
    wait_for(adb, device, deadline, "“活动”列表", |f| {
        is_event_list(tpl, f)
    })?;
    tap_canvas(adb, device, &frame, EVENT_TICKET_POINT)?;
    wait_for(
        adb,
        device,
        deadline,
        "活动页（“出发”按钮所在画面）",
        |f| is_event_lobby(tpl, f),
    )?;
    tap_canvas(adb, device, &frame, EVENT_GO_POINT)?;
    frame = wait_for(adb, device, deadline, "活动关卡列表", |f| {
        is_event_level(tpl, f)
    })?;

    let y = find_event_level_row(adb, device, tpl, deadline, &mut frame)?;
    tap_canvas(adb, device, &frame, (ROW_TAP_X, y + ROW_TAP_DY))?;

    // 准备页 → 速通弹窗 → 确定 → 速通结果 → 完成 → 回到准备页 → 回大厅
    wait_for(
        adb,
        device,
        deadline,
        "关卡准备页（“速通”按钮所在画面）",
        |f| is_prepare(tpl, f),
    )?;
    tap_canvas(adb, device, &frame, SWEEP_POINT)?;
    wait_for(adb, device, deadline, "“速通”弹窗", |f| {
        is_sweep_dialog(tpl, f)
    })?;
    tap_canvas(adb, device, &frame, SWEEP_CONFIRM_POINT)?;
    wait_for(adb, device, deadline, "“速通结果”弹窗", |f| {
        is_sweep_result(tpl, f)
    })?;
    tap_canvas(adb, device, &frame, SWEEP_DONE_POINT)?;
    wait_for(adb, device, deadline, "结算后的关卡准备页", |f| {
        is_prepare(tpl, f)
    })?;
    tap_canvas(adb, device, &frame, HOME_POINT)?;
    frame = wait_for(
        adb,
        device,
        deadline,
        "返回后的“游戏大厅”",
        |f| is_lobby(tpl, f),
    )?;

    // 补充能量直到满：优先消耗道具，没有道具后用钻石，弹窗停留时点取消回大厅。
    let refill = refill_energy(adb, device, deadline, &frame)?;

    Ok(SortieOutcome {
        frame: refill.frame,
        elapsed: started.elapsed(),
        mode: settings.mode,
        method: SortieMethod::Sweep,
        refills: refill.refills,
        item_refills: refill.item_refills,
        gem_refills: refill.gem_refills,
        story_difficulty: None,
        story_target: None,
    })
}

/// Find the 出包-4 row in the activity level list. Wait for the list to settle
/// after opening or swiping, search the full frame, and if the row is absent
/// scroll in one direction to the end, then reverse to the other end. Only
/// report the row missing once both ends have been confirmed.
fn find_event_level_row<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    tpl: &Templates,
    deadline: Instant,
    frame: &mut Frame,
) -> Result<u32, String> {
    thread::sleep(EVENT_SETTLE_WAIT.min(deadline.saturating_duration_since(Instant::now())));
    *frame = wait_event_list_stable(adb, device, deadline, frame.clone())?;
    let mut row_y = find_event_row(tpl, frame);
    let mut reached_ends = [false; 2];
    if row_y.is_none() {
        let directions = [(SWIPE_FROM, SWIPE_TO), (SWIPE_TO, SWIPE_FROM)];
        'scan: for (dir, (from, to)) in directions.into_iter().enumerate() {
            for _ in 0..EVENT_SCROLL_MAX_SWIPES {
                let before = frame.clone();
                swipe_canvas(adb, device, frame, from, to, SWIPE_MS)?;
                let settle =
                    EVENT_SETTLE_WAIT.min(deadline.saturating_duration_since(Instant::now()));
                thread::sleep(settle);
                let settled = wait_event_list_stable(adb, device, deadline, before.clone())?;
                let moved = event_list_changed(&before, &settled);
                *frame = settled;
                if let Some(y) = find_event_row(tpl, frame) {
                    row_y = Some(y);
                    break 'scan;
                }
                if !moved {
                    reached_ends[dir] = true;
                    break;
                }
            }
        }
    }
    let Some(y) = row_y else {
        if reached_ends == [true, true] {
            return Err("已将活动关卡列表向上、向下都滑到尽头，仍未找到完整的「出包-4」关卡卡片（未点击任何关卡）。请确认当前活动与游戏版本包含该关卡后重试。".into());
        }
        return Err("未能在活动关卡列表中找到完整的「出包-4」关卡卡片，且未确认到达列表两端（未点击任何关卡）。请确认游戏已进入当前活动关卡页后重试。".into());
    };
    Ok(y)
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

    fn fill_yellow_energy(dst: &mut Frame) {
        let [ax, ay, aw, ah] = ENERGY_AREA;
        for y in ay..ay + ah {
            for x in ax..ax + aw {
                let i = ((y * dst.width + x) * 4) as usize;
                dst.bgra[i..i + 4].copy_from_slice(&[11, 184, 233, 255]);
            }
        }
    }

    fn page(_tpl: &Templates, parts: &[(&Frame, [u32; 4])]) -> Frame {
        let mut shot = opaque_frame(CANVAS.0, CANVAS.1);
        for (src, area) in parts {
            paste(&mut shot, src, area[0], area[1]);
        }
        shot
    }

    fn dialog_frame(tpl: &Templates, dialog: EnergyDialog) -> Frame {
        match dialog {
            EnergyDialog::Item => page(
                tpl,
                &[
                    (&tpl.energy_item_title, ENERGY_ITEM_TITLE_AREA),
                    (&tpl.energy_item_confirm, ENERGY_ITEM_CONFIRM_AREA),
                ],
            ),
            EnergyDialog::Gem => page(
                tpl,
                &[
                    (&tpl.energy_gem_title, ENERGY_GEM_TITLE_AREA),
                    (&tpl.energy_gem_confirm, ENERGY_GEM_CONFIRM_AREA),
                ],
            ),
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

    #[test]
    fn bundled_templates_identify_each_screen() {
        let tpl = templates().unwrap();
        let lobby = page(tpl, &[(&tpl.lobby_avatar, LOBBY_AVATAR_AREA)]);
        assert!(is_lobby(tpl, &lobby));
        assert!(!is_sortie_menu(tpl, &lobby));
        assert!(!is_event_list(tpl, &lobby));
        assert!(!is_event_lobby(tpl, &lobby));
        assert!(!is_event_level(tpl, &lobby));
        assert!(!is_prepare(tpl, &lobby));
        assert!(!is_sweep_dialog(tpl, &lobby));
        assert!(!is_sweep_result(tpl, &lobby));
        assert_eq!(energy_dialog(tpl, &lobby), None);
        assert!(!energy_full(&lobby));

        let mut lobby_full = lobby;
        fill_yellow_energy(&mut lobby_full);
        assert!(is_lobby(tpl, &lobby_full));
        assert!(energy_full(&lobby_full));

        let menu = page(tpl, &[(&tpl.sortie_menu, SORTIE_MENU_AREA)]);
        assert!(is_sortie_menu(tpl, &menu));
        assert!(!is_lobby(tpl, &menu));

        let list = page(tpl, &[(&tpl.event_list, EVENT_LIST_AREA)]);
        assert!(is_event_list(tpl, &list));
        assert!(!is_event_level(tpl, &list));

        let lobby_page = page(tpl, &[(&tpl.event_lobby, EVENT_LOBBY_AREA)]);
        assert!(is_event_lobby(tpl, &lobby_page));

        let level = page(
            tpl,
            &[
                (&tpl.event_level_header, EVENT_HEADER_AREA),
                (
                    &tpl.event_level_row,
                    [
                        ROW_SCAN_X,
                        980,
                        tpl.event_level_row.width,
                        tpl.event_level_row.height,
                    ],
                ),
            ],
        );
        assert!(is_event_level(tpl, &level));
        assert_eq!(find_event_row(tpl, &level), Some(980));

        let prepare = page(tpl, &[(&tpl.prepare_sweep, PREPARE_SWEEP_AREA)]);
        assert!(is_prepare(tpl, &prepare));
        assert!(!is_lobby(tpl, &prepare));

        let sweep_dialog = page(
            tpl,
            &[
                (&tpl.sweep_title, SWEEP_TITLE_AREA),
                (&tpl.sweep_confirm, SWEEP_CONFIRM_AREA),
            ],
        );
        assert!(is_sweep_dialog(tpl, &sweep_dialog));
        assert!(!is_prepare(tpl, &sweep_dialog));
        assert!(!is_sweep_result(tpl, &sweep_dialog));

        let sweep_result = page(tpl, &[(&tpl.sweep_done, SWEEP_DONE_AREA)]);
        assert!(is_sweep_result(tpl, &sweep_result));

        let item = dialog_frame(tpl, EnergyDialog::Item);
        assert_eq!(energy_dialog(tpl, &item), Some(EnergyDialog::Item));
        let gem = dialog_frame(tpl, EnergyDialog::Gem);
        assert_eq!(energy_dialog(tpl, &gem), Some(EnergyDialog::Gem));
        assert!(energy_dialog(tpl, &prepare).is_none());
    }

    #[test]
    fn event_list_change_ignores_arrow_motion_and_detects_scrolled_pages() {
        let base = opaque_frame(CANVAS.0, CANVAS.1);
        let mut arrow = base.clone();
        for y in 890..990 {
            for x in 10..92 {
                let i = ((y * arrow.width + x) * 4) as usize;
                arrow.bgra[i..i + 4].copy_from_slice(&[230, 230, 230, 255]);
            }
        }
        assert!(!event_list_changed(&base, &arrow));
        let mut scrolled = base.clone();
        for y in 400..800 {
            for x in 100..900 {
                let i = ((y * scrolled.width + x) * 4) as usize;
                scrolled.bgra[i..i + 4].copy_from_slice(&[150, 150, 150, 255]);
            }
        }
        assert!(event_list_changed(&base, &scrolled));
    }

    #[test]
    fn row_scan_rejects_absent_or_clipped_rows_and_finds_shifted_ones() {
        let tpl = templates().unwrap();
        let header_only = page(tpl, &[(&tpl.event_level_header, EVENT_HEADER_AREA)]);
        assert!(is_event_level(tpl, &header_only));
        assert_eq!(find_event_row(tpl, &header_only), None);

        let at_665 = page(
            tpl,
            &[(
                &tpl.event_level_row,
                [
                    ROW_SCAN_X,
                    665,
                    tpl.event_level_row.width,
                    tpl.event_level_row.height,
                ],
            )],
        );
        assert_eq!(find_event_row(tpl, &at_665), Some(665));

        // A row whose lower part is covered (as in the initial bottom view) must be rejected.
        let mut clipped = page(
            tpl,
            &[(
                &tpl.event_level_row,
                [
                    ROW_SCAN_X,
                    900,
                    tpl.event_level_row.width,
                    tpl.event_level_row.height,
                ],
            )],
        );
        for y in 950..995 {
            for x in 0..CANVAS.0 {
                let i = ((y * clipped.width + x) * 4) as usize;
                clipped.bgra[i..i + 4].copy_from_slice(&[40, 40, 40, 255]);
            }
        }
        assert_eq!(find_event_row(tpl, &clipped), None);
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Stage {
        Lobby,
        SortieMenu,
        EventList,
        EventLobby,
        EventLevelBottom,
        EventLevelAfterSwipe,
        EventLevelScan,
        Prepare,
        SweepDialog,
        SweepResult,
        EnergyItemDialog,
        EnergyGemDialog,
    }

    struct FakeScene {
        stage: Stage,
        energy_full: bool,
        item_available: bool,
        gem_refills_needed: u32,
        event_pages: usize,
        event_page: usize,
        event_row_page: Option<usize>,
        item_refills: u32,
        gem_refills: u32,
        taps: Vec<(u32, u32)>,
        swipes: Vec<(u32, u32, u32, u32, u32)>,
        unexpected: Vec<String>,
    }

    struct Fake(RefCell<FakeScene>);

    impl Fake {
        fn new(energy_full: bool, item_available: bool, gem_refills_needed: u32) -> Self {
            Fake(RefCell::new(FakeScene {
                stage: Stage::Lobby,
                energy_full,
                item_available,
                gem_refills_needed,
                event_pages: 0,
                event_page: 0,
                event_row_page: None,
                item_refills: 0,
                gem_refills: 0,
                taps: Vec::new(),
                swipes: Vec::new(),
                unexpected: Vec::new(),
            }))
        }

        fn screen(&self) -> Vec<u8> {
            let tpl = templates().unwrap();
            let scene = self.0.borrow();
            let shot = match scene.stage {
                Stage::Lobby => {
                    let mut shot = page(tpl, &[(&tpl.lobby_avatar, LOBBY_AVATAR_AREA)]);
                    if scene.energy_full {
                        fill_yellow_energy(&mut shot);
                    }
                    shot
                }
                Stage::SortieMenu => page(tpl, &[(&tpl.sortie_menu, SORTIE_MENU_AREA)]),
                Stage::EventList => page(tpl, &[(&tpl.event_list, EVENT_LIST_AREA)]),
                Stage::EventLobby => page(tpl, &[(&tpl.event_lobby, EVENT_LOBBY_AREA)]),
                Stage::EventLevelBottom => {
                    page(tpl, &[(&tpl.event_level_header, EVENT_HEADER_AREA)])
                }
                Stage::EventLevelAfterSwipe => page(
                    tpl,
                    &[
                        (&tpl.event_level_header, EVENT_HEADER_AREA),
                        (
                            &tpl.event_level_row,
                            [
                                ROW_SCAN_X,
                                980,
                                tpl.event_level_row.width,
                                tpl.event_level_row.height,
                            ],
                        ),
                    ],
                ),
                Stage::EventLevelScan => {
                    let mut shot = page(tpl, &[(&tpl.event_level_header, EVENT_HEADER_AREA)]);
                    let base = match scene.event_page % 3 {
                        0 => 60,
                        1 => 120,
                        _ => 190,
                    };
                    for y in 300..900 {
                        for x in 100..900 {
                            let i = ((y * shot.width + x) * 4) as usize;
                            let color = if ((x / 40) + (y / 40)) % 2 == 0 {
                                base
                            } else {
                                255 - base
                            };
                            shot.bgra[i..i + 4].copy_from_slice(&[color, color, color, 255]);
                        }
                    }
                    if scene.event_row_page == Some(scene.event_page) {
                        paste(&mut shot, &tpl.event_level_row, ROW_SCAN_X, 980);
                    }
                    shot
                }
                Stage::Prepare => page(tpl, &[(&tpl.prepare_sweep, PREPARE_SWEEP_AREA)]),
                Stage::SweepDialog => page(
                    tpl,
                    &[
                        (&tpl.sweep_title, SWEEP_TITLE_AREA),
                        (&tpl.sweep_confirm, SWEEP_CONFIRM_AREA),
                    ],
                ),
                Stage::SweepResult => page(tpl, &[(&tpl.sweep_done, SWEEP_DONE_AREA)]),
                Stage::EnergyItemDialog => dialog_frame(tpl, EnergyDialog::Item),
                Stage::EnergyGemDialog => dialog_frame(tpl, EnergyDialog::Gem),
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
                Stage::Lobby if hit(LOBBY_SORTIE_POINT) => Stage::SortieMenu,
                Stage::SortieMenu if hit(MENU_EVENT_POINT) => Stage::EventList,
                Stage::EventList if hit(EVENT_TICKET_POINT) => Stage::EventLobby,
                Stage::EventLobby if hit(EVENT_GO_POINT) => {
                    if scene.event_pages > 0 {
                        Stage::EventLevelScan
                    } else {
                        Stage::EventLevelBottom
                    }
                }
                Stage::EventLevelAfterSwipe if hit((ROW_TAP_X, 980 + ROW_TAP_DY)) => Stage::Prepare,
                Stage::EventLevelScan
                    if scene.event_row_page == Some(scene.event_page)
                        && hit((ROW_TAP_X, 980 + ROW_TAP_DY)) =>
                {
                    Stage::Prepare
                }
                Stage::Prepare if hit(SWEEP_POINT) => Stage::SweepDialog,
                Stage::SweepDialog if hit(SWEEP_CONFIRM_POINT) => Stage::SweepResult,
                Stage::SweepResult if hit(SWEEP_DONE_POINT) => Stage::Prepare,
                Stage::Prepare if hit(HOME_POINT) => Stage::Lobby,
                Stage::Lobby if hit(ENERGY_PLUS_POINT) => {
                    if scene.item_available && scene.item_refills == 0 {
                        Stage::EnergyItemDialog
                    } else {
                        Stage::EnergyGemDialog
                    }
                }
                Stage::EnergyItemDialog if hit(ITEM_CONFIRM_POINT) => {
                    scene.item_refills += 1;
                    scene.energy_full = true;
                    Stage::Lobby
                }
                Stage::EnergyItemDialog if hit(ITEM_CANCEL_POINT) => Stage::Lobby,
                Stage::EnergyGemDialog if hit(GEM_CONFIRM_POINT) => {
                    scene.gem_refills += 1;
                    if scene.gem_refills >= scene.gem_refills_needed {
                        scene.energy_full = true;
                    }
                    Stage::EnergyGemDialog
                }
                Stage::EnergyGemDialog if hit(GEM_CANCEL_POINT) => Stage::Lobby,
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
                ["shell", "input", "swipe", x1, y1, x2, y2, duration] => {
                    let x1: u32 = x1.parse().map_err(|_| "bad swipe x1".to_owned())?;
                    let y1: u32 = y1.parse().map_err(|_| "bad swipe y1".to_owned())?;
                    let x2: u32 = x2.parse().map_err(|_| "bad swipe x2".to_owned())?;
                    let y2: u32 = y2.parse().map_err(|_| "bad swipe y2".to_owned())?;
                    let duration: u32 = duration
                        .parse()
                        .map_err(|_| "bad swipe duration".to_owned())?;
                    let mut scene = self.0.borrow_mut();
                    scene.swipes.push((x1, y1, x2, y2, duration));
                    if scene.stage == Stage::EventLevelBottom {
                        scene.stage = Stage::EventLevelAfterSwipe;
                    } else if scene.stage == Stage::EventLevelScan {
                        let last = scene.event_pages.saturating_sub(1);
                        if y2 > y1 {
                            scene.event_page = (scene.event_page + 1).min(last);
                        } else if y2 < y1 {
                            scene.event_page = scene.event_page.saturating_sub(1);
                        }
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

    #[test]
    fn sortie_defaults_to_activity_and_rejects_other_modes_without_touching_device() {
        assert_eq!(SortieSettings::default().mode, SortieMode::Activity);
        let adb = Adb(Fake::new(true, false, 0));
        let mode = SortieMode::Challenge;
        let err = sortie(
            &adb,
            &device(),
            SortieSettings {
                mode,
                ..SortieSettings::default()
            },
        )
        .unwrap_err();
        assert!(err.contains("尚未接入"), "{err}");
        assert!(err.contains(mode.label()), "{err}");
        let scene = adb.0 .0.borrow();
        assert!(scene.taps.is_empty());
        assert!(scene.swipes.is_empty());
        assert!(scene.unexpected.is_empty());
    }

    #[test]
    fn sortie_activity_flow_uses_item_refill_and_returns_to_full_lobby() {
        let adb = Adb(Fake::new(false, true, 0));
        let out = sortie(&adb, &device(), SortieSettings::default()).unwrap();
        assert_eq!(out.mode, SortieMode::Activity);
        assert_eq!(out.refills, 1);
        assert_eq!(out.item_refills, 1);
        assert_eq!(out.gem_refills, 0);
        let scene = adb.0 .0.borrow();
        assert!(scene.unexpected.is_empty(), "{:?}", scene.unexpected);
        assert_eq!(scene.stage, Stage::Lobby);
        assert_eq!(
            scene.taps,
            vec![
                LOBBY_SORTIE_POINT,
                MENU_EVENT_POINT,
                EVENT_TICKET_POINT,
                EVENT_GO_POINT,
                (ROW_TAP_X, 980 + ROW_TAP_DY),
                SWEEP_POINT,
                SWEEP_CONFIRM_POINT,
                SWEEP_DONE_POINT,
                HOME_POINT,
                ENERGY_PLUS_POINT,
                ITEM_CONFIRM_POINT,
            ]
        );
        assert_eq!(
            scene.swipes,
            vec![(SWIPE_FROM.0, SWIPE_FROM.1, SWIPE_TO.0, SWIPE_TO.1, SWIPE_MS)]
        );
        assert!(energy_full(&out.frame));
    }

    #[test]
    fn sortie_activity_flow_uses_gem_refills_and_cancels_sticky_dialog() {
        let adb = Adb(Fake::new(false, false, 2));
        let out = sortie(&adb, &device(), SortieSettings::default()).unwrap();
        assert_eq!(out.refills, 2);
        assert_eq!(out.item_refills, 0);
        assert_eq!(out.gem_refills, 2);
        let scene = adb.0 .0.borrow();
        assert!(scene.unexpected.is_empty(), "{:?}", scene.unexpected);
        assert_eq!(scene.stage, Stage::Lobby);
        assert_eq!(
            scene.taps,
            vec![
                LOBBY_SORTIE_POINT,
                MENU_EVENT_POINT,
                EVENT_TICKET_POINT,
                EVENT_GO_POINT,
                (ROW_TAP_X, 980 + ROW_TAP_DY),
                SWEEP_POINT,
                SWEEP_CONFIRM_POINT,
                SWEEP_DONE_POINT,
                HOME_POINT,
                ENERGY_PLUS_POINT,
                GEM_CONFIRM_POINT,
                GEM_CANCEL_POINT,
                ENERGY_PLUS_POINT,
                GEM_CONFIRM_POINT,
                GEM_CANCEL_POINT,
            ]
        );
        assert!(energy_full(&out.frame));
    }

    #[test]
    fn sortie_skips_refill_when_energy_is_already_full_after_sweep() {
        let adb = Adb(Fake::new(true, true, 0));
        let out = sortie(&adb, &device(), SortieSettings::default()).unwrap();
        assert_eq!(out.refills, 0);
        assert_eq!(out.item_refills, 0);
        assert_eq!(out.gem_refills, 0);
        let scene = adb.0 .0.borrow();
        assert!(scene.unexpected.is_empty(), "{:?}", scene.unexpected);
        assert!(!scene.taps.contains(&ENERGY_PLUS_POINT));
        assert_eq!(scene.taps.last(), Some(&HOME_POINT));
    }

    #[test]
    fn activity_scan_reaches_both_list_ends_before_reporting_missing_row() {
        let adb = Adb(Fake::new(true, false, 0));
        {
            let mut scene = adb.0 .0.borrow_mut();
            scene.event_pages = 3;
            scene.event_page = 0;
            scene.event_row_page = None;
        }
        let err = sortie(&adb, &device(), SortieSettings::default()).unwrap_err();
        assert!(err.contains("未找到"), "{err}");
        assert!(err.contains("尽头"), "{err}");
        let scene = adb.0 .0.borrow();
        assert!(scene.unexpected.is_empty(), "{:?}", scene.unexpected);
        assert_eq!(scene.stage, Stage::EventLevelScan);
        let mut expected = vec![(SWIPE_FROM.0, SWIPE_FROM.1, SWIPE_TO.0, SWIPE_TO.1, SWIPE_MS); 3];
        expected.extend(vec![
            (
                SWIPE_TO.0,
                SWIPE_TO.1,
                SWIPE_FROM.0,
                SWIPE_FROM.1,
                SWIPE_MS
            );
            3
        ]);
        assert_eq!(scene.swipes, expected);
        assert!(!scene.taps.contains(&SWEEP_POINT));
        assert!(!scene.taps.contains(&(ROW_TAP_X, 980 + ROW_TAP_DY)));
    }

    #[test]
    fn activity_scan_finds_row_when_first_direction_hits_end_then_reverses() {
        let adb = Adb(Fake::new(true, false, 0));
        {
            let mut scene = adb.0 .0.borrow_mut();
            scene.event_pages = 3;
            scene.event_page = 2;
            scene.event_row_page = Some(0);
        }
        let out = sortie(&adb, &device(), SortieSettings::default()).unwrap();
        assert_eq!(out.mode, SortieMode::Activity);
        let scene = adb.0 .0.borrow();
        assert!(scene.unexpected.is_empty(), "{:?}", scene.unexpected);
        assert_eq!(scene.stage, Stage::Lobby);
        assert_eq!(
            scene.swipes,
            vec![
                (SWIPE_FROM.0, SWIPE_FROM.1, SWIPE_TO.0, SWIPE_TO.1, SWIPE_MS),
                (SWIPE_TO.0, SWIPE_TO.1, SWIPE_FROM.0, SWIPE_FROM.1, SWIPE_MS),
                (SWIPE_TO.0, SWIPE_TO.1, SWIPE_FROM.0, SWIPE_FROM.1, SWIPE_MS),
            ]
        );
        assert!(scene.taps.contains(&LOBBY_SORTIE_POINT));
        assert!(scene.taps.contains(&(ROW_TAP_X, 980 + ROW_TAP_DY)));
        assert!(scene.taps.contains(&SWEEP_POINT));
    }
}
