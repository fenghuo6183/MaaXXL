//! Login flow for XXL on an explicitly selected local emulator.
//!
//! This step launches the offline edition when available (falling back to the
//! official package), waits for the settled title screen, taps `TAP TO START`
//! once and then clears the popups shown after entering the game: the account
//! unbound notice, check-in panel/reward, event splashes, and finally the
//! 主页推荐 popup (ensure `今日不再显示` is ticked by tapping the checkbox only
//! when it is not, then tap the lower-left close button) before waiting for the
//! lobby. System permission and health-warning gates are checked on every
//! frame first and stop with an error for manual handling. If a platform
//! member login form, a slider captcha or an "already logged in" dialog appears,
//! the flow returns an error and stops without touching any login control.
use crate::adb::{decode, Adb, Device, Frame, Transport, MIN_API};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// Game package whose launcher activity is opened after the user clicks the button.
pub const PACKAGE: &str = "com.nightfun.xxlwoofia";
/// Offline edition package, tried first; falls back to `PACKAGE` when it is not
/// installed or cannot be launched.
pub const OFFLINE_PACKAGE: &str = "com.nightfun.xxl.offline";
/// Screenshot coordinate space the title crops were taken from.
const CANVAS: (u32, u32) = (1080, 1920);
/// `XXL猛汉特区` logo area on the settled title cover.
const BADGE_AREA: [u32; 4] = [270, 1285, 530, 395];
/// `TAP TO START` text area on the settled title cover.
const TAP_AREA: [u32; 4] = [345, 1748, 390, 74];
/// Top-left corner that holds the `SKIP` button only while the opening
/// animation or its transition is still on screen.
const CLEAN_AREA: [u32; 4] = [30, 95, 160, 70];
/// Hotspot inside the matched `TAP TO START` template, as a fraction of the
/// template's width and height. The real click point is derived from wherever
/// the template matches in the current frame, never from a fixed coordinate.
const TAP_HOTSPOT: (f64, f64) = (0.5, 17.0 / 74.0);
/// Search radius around the expected title area so a shifted cover still
/// yields the actual click position.
const TITLE_SHIFT: i32 = 16;
/// Lower-left `市集` button on the settled lobby screen.
const LOBBY_AREA: [u32; 4] = [118, 1458, 220, 100];
/// RGB RMS ceiling: the same cover at a later moment scores ~14-18; the
/// opening animation scores >=104 in the badge area.
const TITLE_MAX_RMS: f64 = 40.0;
/// RGB RMS ceiling for the settled lobby: measured lobby frames score 4.7-10.9,
/// the loading-to-lobby transition scores ~39.5 and non-lobby screens >=87.7.
const LOBBY_MAX_RMS: f64 = 25.0;
/// `今日不再显示` text row at the bottom of the 主页推荐 popup (1080x1920
/// canvas coordinates, measured from the popup screenshot of 2026-12-31).
const POPUP_TEXT_AREA: [u32; 4] = [484, 1798, 184, 42];
/// Checkbox left of `今日不再显示` inside the 主页推荐 popup. Clicking uses
/// this area shifted by the matched popup position.
const POPUP_BOX_AREA: [u32; 4] = [424, 1794, 52, 52];
/// Lower-left grey close button of the popup, expressed as an offset from the
/// centre of the matched `今日不再显示` text template.
const POPUP_CLOSE_OFFSET: (f64, f64) = (-513.0, -8.0);
/// The popup text template was cut from a 1080x1920 canvas; accept a few
/// pixels of translation so re-encoded or slightly shifted frames still match.
const POPUP_SHIFT: i32 = 16;
/// Best RGB RMS ceiling for the popup text row: the same art re-encoded scores
/// ~20, while lobby and platform-login frames score >= 77.
const POPUP_MAX_RMS: f64 = 40.0;
/// Minimum count of green tick pixels in `POPUP_BOX_AREA`: checked frames
/// measure 220+, unchecked or non-popup frames measure 0.
const POPUP_CHECK_MIN_PIXELS: u64 = 30;
const MAX_POPUP_TICKS: u32 = 2;
const MAX_POPUP_CLOSES: u32 = 3;
const POPUP_TICK_COOLDOWN: Duration = Duration::from_millis(650);
const POPUP_CLOSE_RETRY: Duration = Duration::from_millis(900);
/// Post-title popups observed on the 2026-12-31 offline build (12-29 hot
/// update). All areas are on the 1080x1920 canvas and clicks are derived from
/// the matched template area plus the measured offset, never fixed pixels.
const EVENT_YEAR_END_AREA: [u32; 4] = [215, 830, 650, 95];
const EVENT_WINTER_AREA: [u32; 4] = [200, 900, 690, 110];
const EVENT_WELCOME_AREA: [u32; 4] = [390, 745, 530, 165];
const CHECKIN_COMPLETE_AREA: [u32; 4] = [130, 920, 820, 140];
const CHECKIN_CARD08_AREA: [u32; 4] = [440, 1235, 435, 215];
const CHECKIN_CLAIMABLE_AREA: [u32; 4] = [205, 745, 225, 235];
const CHECKIN_CLAIMED_AREA: [u32; 4] = [205, 735, 225, 215];
const CHECKIN_REWARD_AREA: [u32; 4] = [405, 610, 295, 80];
const ACCOUNT_UNBOUND_AREA: [u32; 4] = [215, 845, 650, 100];
const HEALTH_WARNING_AREA: [u32; 4] = [380, 435, 320, 165];
const NOTIFY_PERMISSION_AREA: [u32; 4] = [240, 840, 600, 60];
const ACCOUNT_UNBOUND_CONFIRM_OFFSET: (f64, f64) = (2.0, 187.0);
const CHECKIN_REWARD_CLOSE_OFFSET: (f64, f64) = (-12.5, 1100.0);
const CHECKIN_CLAIM_OFFSET: (f64, f64) = (-1.5, -24.5);
const CHECKIN_CLAIMED_CLOSE_OFFSET: (f64, f64) = (-117.5, 407.5);
/// RGB RMS ceilings measured on real frames: claimable hits 0-31.7 and its
/// next transition scores 44.6; event_winter scores 36.9-37.2 on replay frames
/// (negatives >=85.7); system gates have negatives >=49.6.
const NEW_POPUP_MAX_RMS: f64 = 40.0;
const EVENT_WINTER_MAX_RMS: f64 = 45.0;
const CHECKIN_CLAIMABLE_MAX_RMS: f64 = 36.0;
const SYSTEM_GATE_MAX_RMS: f64 = 35.0;
const MAX_ACCOUNT_UNBOUND_TAPS: u32 = 1;
const MAX_CHECKIN_CLAIMS: u32 = 1;
const MAX_CHECKIN_REWARD_TAPS: u32 = 2;
const MAX_CHECKIN_PANEL_TAPS: u32 = 2;
const MAX_EVENT_BACKS: u32 = 3;
const NEW_POPUP_COOLDOWN: Duration = Duration::from_millis(900);
const EVENT_BACK_COOLDOWN: Duration = Duration::from_millis(1200);
const POLL: Duration = Duration::from_millis(350);
const TIMEOUT: Duration = Duration::from_secs(120);
const MAX_UPDATE_TAPS: u32 = 4;

/// Stopping reasons for native login surfaces. Each one pauses the flow with
/// an explicit error; none of them clicks a login or verification control.
pub const PLATFORM_LOGIN_ERROR: &str = "检测到「平台会员登录」表单：登录流程已报错并暂停，不会自动登录或通过验证。请先在模拟器中手动登录后重试。";
pub const LOGIN_CAPTCHA_ERROR: &str = "检测到滑块验证「拖动拼图至空缺内完成验证」：登录流程已报错并暂停，不会自动完成验证。请先在模拟器中手动登录后重试。";
pub const ALREADY_LOGGED_IN_ERROR: &str =
    "检测到「已登入」提示对话框：登录流程已报错并暂停，不会点击确认或切换账号。";
pub const NOTIFY_PERMISSION_ERROR: &str = "检测到系统通知权限弹窗：请在模拟器中手动点击「允许」或「不允许」后重试（MaaXXL 不会自动处理系统权限）。";
pub const HEALTH_WARNING_ERROR: &str =
    "检测到健康游戏忠告页：请在模拟器中手动点击「同意」后重试（MaaXXL 不会自动处理健康忠告确认）。";

struct Templates {
    badge: Frame,
    tap: Frame,
    clean: Frame,
    lobby: Frame,
    recommend_text: Frame,
    event_year_end: Frame,
    event_winter: Frame,
    event_welcome: Frame,
    checkin_complete: Frame,
    checkin_card08: Frame,
    checkin_claimable: Frame,
    checkin_claimed: Frame,
    checkin_reward: Frame,
    account_unbound: Frame,
    health_warning: Frame,
    notify_permission: Frame,
}

fn templates() -> Result<&'static Templates, String> {
    static TEMPLATES: OnceLock<Result<Templates, String>> = OnceLock::new();
    TEMPLATES
        .get_or_init(|| {
            Ok(Templates {
                badge: decode(crate::resources::template("login/title_badge.png")?)
                    .map_err(|e| format!("标题徽标模板损坏：{e}"))?,
                tap: decode(crate::resources::template("login/title_tap.png")?)
                    .map_err(|e| format!("标题文字模板损坏：{e}"))?,
                clean: decode(crate::resources::template("login/title_clean.png")?)
                    .map_err(|e| format!("标题静帧模板损坏：{e}"))?,
                lobby: decode(crate::resources::template("login/lobby_market.png")?)
                    .map_err(|e| format!("大厅模板损坏：{e}"))?,
                recommend_text: decode(crate::resources::template("login/recommend_text.png")?)
                    .map_err(|e| format!("主页推荐弹窗文字模板损坏：{e}"))?,
                event_year_end: decode(crate::resources::template("login/event_year_end.png")?)
                    .map_err(|e| format!("岁末同乐会弹窗模板损坏：{e}"))?,
                event_winter: decode(crate::resources::template("login/event_winter.png")?)
                    .map_err(|e| format!("冬日签到弹窗模板损坏：{e}"))?,
                event_welcome: decode(crate::resources::template("login/event_welcome.png")?)
                    .map_err(|e| format!("欢迎活动弹窗模板损坏：{e}"))?,
                checkin_complete: decode(crate::resources::template("login/checkin_complete.png")?)
                    .map_err(|e| format!("签到完成弹窗模板损坏：{e}"))?,
                checkin_card08: decode(crate::resources::template("login/checkin_card08.png")?)
                    .map_err(|e| format!("签到面板模板损坏：{e}"))?,
                checkin_claimable: decode(crate::resources::template(
                    "login/checkin_claimable.png",
                )?)
                .map_err(|e| format!("签到可领取模板损坏：{e}"))?,
                checkin_claimed: decode(crate::resources::template("login/checkin_claimed.png")?)
                    .map_err(|e| format!("签到已领取模板损坏：{e}"))?,
                checkin_reward: decode(crate::resources::template("login/checkin_reward.png")?)
                    .map_err(|e| format!("签到奖励弹窗模板损坏：{e}"))?,
                account_unbound: decode(crate::resources::template("login/account_unbound.png")?)
                    .map_err(|e| format!("账号未绑定弹窗模板损坏：{e}"))?,
                health_warning: decode(crate::resources::template("login/health_warning.png")?)
                    .map_err(|e| format!("健康游戏忠告模板损坏：{e}"))?,
                notify_permission: decode(crate::resources::template(
                    "login/notify_permission.png",
                )?)
                .map_err(|e| format!("通知权限弹窗模板损坏：{e}"))?,
            })
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// Compare a template crop (sampled onto its canvas area) with the matching
/// relative area of the candidate frame. Returns RGB root-mean-square error.
pub(crate) fn match_rms(
    image: &Frame,
    template: &Frame,
    area: [u32; 4],
    canvas: (u32, u32),
) -> f64 {
    let [ax, ay, aw, ah] = area;
    if template.width != aw || template.height != ah || image.width == 0 || image.height == 0 {
        return f64::INFINITY;
    }
    let (img_w, img_h) = (image.width as f64, image.height as f64);
    let (can_w, can_h) = (canvas.0 as f64, canvas.1 as f64);
    let (tpl_w, tpl_h) = (template.width as usize, template.height as usize);
    let mut total = 0.0_f64;
    let mut compared = 0_u64;
    for ty in 0..tpl_h {
        let y = (((ay as f64 + ty as f64 + 0.5) / can_h) * img_h).floor() as i64;
        let y = y.clamp(0, image.height as i64 - 1) as usize;
        for tx in 0..tpl_w {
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

/// Convert a point expressed in the 1080x1920 template canvas into the current
/// frame's pixel space, so clicks follow whatever screenshot size the device
/// produces instead of assuming a fixed resolution.
fn canvas_to_frame_point(image: &Frame, x: f64, y: f64) -> (u32, u32) {
    if image.width == 0 || image.height == 0 {
        return (0, 0);
    }
    let px = (x * image.width as f64 / CANVAS.0 as f64).round();
    let py = (y * image.height as f64 / CANVAS.1 as f64).round();
    let max_x = image.width as f64 - 1.0;
    let max_y = image.height as f64 - 1.0;
    (px.clamp(0.0, max_x) as u32, py.clamp(0.0, max_y) as u32)
}

/// Locate the `TAP TO START` template within its small search area and return
/// (RMS, shift-x, shift-y) so the click position comes from the matched artwork.
fn title_tap_match(image: &Frame) -> Option<(f64, i32, i32)> {
    let tpl = templates().ok()?;
    match_rms_near(image, &tpl.tap, TAP_AREA, CANVAS, TITLE_SHIFT)
}

/// Both the title badge and `TAP TO START` must match. The tap text sometimes
/// scores low during the opening animation, but the badge does not; requiring
/// both avoids reporting ready while the animation is still playing.
pub fn title_ready(image: &Frame) -> bool {
    let Ok(tpl) = templates() else {
        return false;
    };
    title_tap_match(image).is_some_and(|(rms, _, _)| rms <= TITLE_MAX_RMS)
        && match_rms(image, &tpl.badge, BADGE_AREA, CANVAS) <= TITLE_MAX_RMS
        && match_rms(image, &tpl.clean, CLEAN_AREA, CANVAS) <= TITLE_MAX_RMS
}

/// Position of the `TAP TO START` hotspot derived from the template match and
/// converted into the current frame's pixel coordinates.
pub fn title_tap_point(image: &Frame) -> Option<(u32, u32)> {
    let (rms, dx, dy) = title_tap_match(image)?;
    if rms > TITLE_MAX_RMS {
        return None;
    }
    let x = f64::from(TAP_AREA[0]) + f64::from(dx) + TAP_HOTSPOT.0 * f64::from(TAP_AREA[2]);
    let y = f64::from(TAP_AREA[1]) + f64::from(dy) + TAP_HOTSPOT.1 * f64::from(TAP_AREA[3]);
    Some(canvas_to_frame_point(image, x, y))
}

/// The settled lobby shows the `市集` button in the lower-left corner.
pub fn lobby_ready(image: &Frame) -> bool {
    let Ok(tpl) = templates() else {
        return false;
    };
    match_rms(image, &tpl.lobby, LOBBY_AREA, CANVAS) <= LOBBY_MAX_RMS
}

fn shift_area(area: [u32; 4], dx: i32, dy: i32) -> Option<[u32; 4]> {
    let x = i64::from(area[0]) + i64::from(dx);
    let y = i64::from(area[1]) + i64::from(dy);
    if x < 0 || y < 0 {
        return None;
    }
    Some([x as u32, y as u32, area[2], area[3]])
}

/// Best RGB RMS of `template` over small canvas-space translations around
/// `area`: a coarse step-2 scan of `-radius..=radius`, then a step-1 refinement
/// around the best coarse offset.
fn match_rms_near(
    image: &Frame,
    template: &Frame,
    area: [u32; 4],
    canvas: (u32, u32),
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
                let rms = match_rms(image, template, shifted, canvas);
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
                let rms = match_rms(image, template, shifted, canvas);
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

#[derive(Debug, Clone, Copy)]
struct PopupMatch {
    dx: i32,
    dy: i32,
}

fn popup_view(image: &Frame) -> Option<PopupMatch> {
    let tpl = templates().ok()?;
    let (rms, dx, dy) = match_rms_near(
        image,
        &tpl.recommend_text,
        POPUP_TEXT_AREA,
        CANVAS,
        POPUP_SHIFT,
    )?;
    (rms <= POPUP_MAX_RMS).then_some(PopupMatch { dx, dy })
}

/// Detect the 主页推荐 popup auto-shown after `TAP TO START` (the 乖孩子的礼物
/// I / II variants share the same bottom dismiss row). The template covers only
/// `今日不再显示` and deliberately excludes the checkbox so both ticked and
/// unticked frames match.
pub fn recommend_popup(image: &Frame) -> bool {
    popup_view(image).is_some()
}

/// Whether the `今日不再显示` checkbox inside the popup currently shows the
/// bright green tick. Green is unique to the tick in that area, so counting
/// green pixels distinguishes "already ticked" from "unticked" without
/// risking a blind tap that would untick it.
fn popup_box_checked_at(image: &Frame, view: PopupMatch) -> bool {
    if image.width == 0 || image.height == 0 {
        return false;
    }
    let Some([ax, ay, aw, ah]) = shift_area(POPUP_BOX_AREA, view.dx, view.dy) else {
        return false;
    };
    let (img_w, img_h) = (image.width as f64, image.height as f64);
    let (can_w, can_h) = (CANVAS.0 as f64, CANVAS.1 as f64);
    let mut green = 0_u64;
    for ty in 0..ah {
        let y = (((ay as f64 + ty as f64 + 0.5) / can_h) * img_h).floor() as i64;
        let y = y.clamp(0, image.height as i64 - 1) as usize;
        for tx in 0..aw {
            let x = (((ax as f64 + tx as f64 + 0.5) / can_w) * img_w).floor() as i64;
            let x = x.clamp(0, image.width as i64 - 1) as usize;
            let i = (y * image.width as usize + x) * 4;
            let b = i64::from(image.bgra[i]);
            let g = i64::from(image.bgra[i + 1]);
            let r = i64::from(image.bgra[i + 2]);
            if g > 140 && g > r + 35 && g > b + 35 {
                green += 1;
                if green >= POPUP_CHECK_MIN_PIXELS {
                    return true;
                }
            }
        }
    }
    false
}

pub fn popup_box_checked(image: &Frame) -> bool {
    let Some(view) = popup_view(image) else {
        return false;
    };
    popup_box_checked_at(image, view)
}

fn popup_checkbox_point_at(image: &Frame, view: PopupMatch) -> (u32, u32) {
    let area = shift_area(POPUP_BOX_AREA, view.dx, view.dy).unwrap_or(POPUP_BOX_AREA);
    let x = f64::from(area[0]) + f64::from(area[2]) / 2.0;
    let y = f64::from(area[1]) + f64::from(area[3]) / 2.0;
    canvas_to_frame_point(image, x, y)
}

fn popup_close_point_at(image: &Frame, view: PopupMatch) -> (u32, u32) {
    let area = shift_area(POPUP_TEXT_AREA, view.dx, view.dy).unwrap_or(POPUP_TEXT_AREA);
    let x = f64::from(area[0]) + f64::from(area[2]) / 2.0 + POPUP_CLOSE_OFFSET.0;
    let y = f64::from(area[1]) + f64::from(area[3]) / 2.0 + POPUP_CLOSE_OFFSET.1;
    canvas_to_frame_point(image, x, y)
}

/// Checkbox click position derived from the matched popup position and scaled
/// to the current frame size.
pub fn popup_checkbox_point(image: &Frame) -> Option<(u32, u32)> {
    popup_view(image).map(|view| popup_checkbox_point_at(image, view))
}

/// Close-button click position derived from the matched popup position and
/// scaled to the current frame size.
pub fn popup_close_point(image: &Frame) -> Option<(u32, u32)> {
    popup_view(image).map(|view| popup_close_point_at(image, view))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SystemGate {
    NotifyPermission,
    HealthWarning,
}

impl SystemGate {
    fn error(self) -> &'static str {
        match self {
            SystemGate::NotifyPermission => NOTIFY_PERMISSION_ERROR,
            SystemGate::HealthWarning => HEALTH_WARNING_ERROR,
        }
    }
}

/// Detect Android permission / health-warning gates that must be handled by a
/// person. The dimmed health-warning page behind the permission dialog does
/// not match, and the permission dialog is checked first.
fn system_gate(image: &Frame) -> Option<SystemGate> {
    let tpl = templates().ok()?;
    if match_rms(
        image,
        &tpl.notify_permission,
        NOTIFY_PERMISSION_AREA,
        CANVAS,
    ) <= SYSTEM_GATE_MAX_RMS
    {
        Some(SystemGate::NotifyPermission)
    } else if match_rms(image, &tpl.health_warning, HEALTH_WARNING_AREA, CANVAS)
        <= SYSTEM_GATE_MAX_RMS
    {
        Some(SystemGate::HealthWarning)
    } else {
        None
    }
}

/// Click point derived from the centre of `area` plus `offset` and scaled to
/// the current frame size.
fn centered_point(image: &Frame, area: [u32; 4], offset: (f64, f64)) -> (u32, u32) {
    let x = f64::from(area[0]) + f64::from(area[2]) / 2.0 + offset.0;
    let y = f64::from(area[1]) + f64::from(area[3]) / 2.0 + offset.1;
    canvas_to_frame_point(image, x, y)
}

fn account_unbound_dialog(image: &Frame) -> bool {
    templates().ok().is_some_and(|tpl| {
        match_rms(image, &tpl.account_unbound, ACCOUNT_UNBOUND_AREA, CANVAS) <= NEW_POPUP_MAX_RMS
    })
}

fn account_unbound_confirm_point(image: &Frame) -> Option<(u32, u32)> {
    account_unbound_dialog(image)
        .then(|| centered_point(image, ACCOUNT_UNBOUND_AREA, ACCOUNT_UNBOUND_CONFIRM_OFFSET))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CheckinView {
    /// 签到完成 banner shown after claiming; wait for it to close by itself.
    Complete,
    /// Reward overlay with a blank-area close point.
    Reward,
    /// Day-01 card is claimable; tap the card once.
    Claimable,
    /// Day-01 card already claimed; tap blank space to close the panel.
    Claimed,
    /// Panel is animating between states; wait without tapping.
    Transition,
}

fn checkin_view(image: &Frame) -> Option<CheckinView> {
    let tpl = templates().ok()?;
    if match_rms(image, &tpl.checkin_complete, CHECKIN_COMPLETE_AREA, CANVAS) <= NEW_POPUP_MAX_RMS {
        return Some(CheckinView::Complete);
    }
    if match_rms(image, &tpl.checkin_reward, CHECKIN_REWARD_AREA, CANVAS) <= NEW_POPUP_MAX_RMS {
        return Some(CheckinView::Reward);
    }
    if match_rms(image, &tpl.checkin_card08, CHECKIN_CARD08_AREA, CANVAS) > NEW_POPUP_MAX_RMS {
        return None;
    }
    if match_rms(
        image,
        &tpl.checkin_claimable,
        CHECKIN_CLAIMABLE_AREA,
        CANVAS,
    ) <= CHECKIN_CLAIMABLE_MAX_RMS
    {
        Some(CheckinView::Claimable)
    } else if match_rms(image, &tpl.checkin_claimed, CHECKIN_CLAIMED_AREA, CANVAS)
        <= NEW_POPUP_MAX_RMS
    {
        Some(CheckinView::Claimed)
    } else {
        Some(CheckinView::Transition)
    }
}

fn checkin_claim_point(image: &Frame) -> Option<(u32, u32)> {
    (checkin_view(image) == Some(CheckinView::Claimable))
        .then(|| centered_point(image, CHECKIN_CLAIMABLE_AREA, CHECKIN_CLAIM_OFFSET))
}

fn checkin_reward_close_point(image: &Frame) -> Option<(u32, u32)> {
    (checkin_view(image) == Some(CheckinView::Reward))
        .then(|| centered_point(image, CHECKIN_REWARD_AREA, CHECKIN_REWARD_CLOSE_OFFSET))
}

fn checkin_claimed_close_point(image: &Frame) -> Option<(u32, u32)> {
    (checkin_view(image) == Some(CheckinView::Claimed))
        .then(|| centered_point(image, CHECKIN_CARD08_AREA, CHECKIN_CLAIMED_CLOSE_OFFSET))
}

/// Event splash popups are dismissed with the Android BACK key; there are no
/// tap targets, and BACK may only be sent a bounded number of times.
fn event_splash(image: &Frame) -> bool {
    let Ok(tpl) = templates() else {
        return false;
    };
    match_rms(image, &tpl.event_year_end, EVENT_YEAR_END_AREA, CANVAS) <= NEW_POPUP_MAX_RMS
        || match_rms(image, &tpl.event_winter, EVENT_WINTER_AREA, CANVAS) <= EVENT_WINTER_MAX_RMS
        || match_rms(image, &tpl.event_welcome, EVENT_WELCOME_AREA, CANVAS) <= NEW_POPUP_MAX_RMS
}

/// The frames are close enough to be considered an unchanged screen. Used only
/// to throttle temporary UI dumps while waiting for an update dialog.
fn frames_close(a: &Frame, b: &Frame) -> bool {
    if a.width != b.width || a.height != b.height || a.bgra.len() != b.bgra.len() {
        return false;
    }
    let pixels = a.width as usize * a.height as usize;
    if pixels == 0 {
        return true;
    }
    let step = (pixels / 6000).max(1);
    let mut sum = 0_u64;
    let mut compared = 0_u64;
    let mut i = 0;
    while i < pixels {
        let off = i * 4;
        for k in 0..3 {
            sum += a.bgra[off + k].abs_diff(b.bgra[off + k]) as u64;
        }
        compared += 3;
        i += step;
    }
    sum as f64 / compared as f64 <= 1.5
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct UiNode {
    text: String,
    desc: String,
    clickable: bool,
    class: String,
    bounds: Option<(u32, u32)>,
    password: bool,
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let pat = format!(" {name}=\"");
    let start = tag.find(&pat)? + pat.len();
    let rest = &tag[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_owned())
}

fn parse_bounds(value: &str) -> Option<(u32, u32)> {
    let nums: Vec<i64> = value
        .split(|c: char| !c.is_ascii_digit() && c != '-')
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse::<i64>().ok())
        .collect();
    if nums.len() != 4 {
        return None;
    }
    let (x1, y1, x2, y2) = (nums[0], nums[1], nums[2], nums[3]);
    if x2 <= x1 || y2 <= y1 || x2 <= 0 || y2 <= 0 {
        return None;
    }
    let cx = ((x1.max(0) + x2) / 2).max(0) as u32;
    let cy = ((y1.max(0) + y2) / 2).max(0) as u32;
    Some((cx, cy))
}

fn ui_nodes(xml: &str) -> Vec<UiNode> {
    let mut nodes = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<node") {
        rest = &rest[start + 5..];
        let Some(end) = rest.find('>') else {
            break;
        };
        let tag = &rest[..end];
        rest = &rest[end + 1..];
        nodes.push(UiNode {
            text: attr(tag, "text").unwrap_or_default(),
            desc: attr(tag, "content-desc").unwrap_or_default(),
            clickable: attr(tag, "clickable").is_some_and(|v| v == "true"),
            class: attr(tag, "class").unwrap_or_default(),
            bounds: attr(tag, "bounds").as_deref().and_then(parse_bounds),
            password: attr(tag, "password").is_some_and(|v| v == "true"),
        });
    }
    nodes
}

/// Return the center of an update dialog's confirm button, if the visible UI
/// hierarchy both mentions an update and exposes a clickable confirm control.
/// The in-game Unity dialog is not visible to UIAutomator; this covers native
/// dialogs only and never clicks a generic confirm without update context.
pub fn update_confirm_point(xml: &str) -> Option<(u32, u32)> {
    let nodes = ui_nodes(xml);
    let update_context = nodes.iter().any(|node| {
        let said = format!("{} {}", node.text, node.desc);
        said.contains("更新") || said.contains("新版本")
    });
    if !update_context {
        return None;
    }
    nodes
        .iter()
        .filter(|node| node.clickable || node.class.contains("Button"))
        .find_map(|node| {
            let label = node.text.trim();
            let desc = node.desc.trim();
            let confirmed = ["确认", "确认更新", "确定"]
                .iter()
                .any(|token| label == *token || desc == *token);
            confirmed.then_some(node.bounds).flatten()
        })
}

fn contains_any(said: &str, tokens: &[&str]) -> bool {
    tokens.iter().any(|token| said.contains(token))
}

fn node_text(node: &UiNode) -> String {
    format!("{} {}", node.text, node.desc)
}

fn is_platform_member_form(said: &str) -> bool {
    if contains_any(
        said,
        &[
            "平台会员登录",
            "平台會員登錄",
            "平台会员登入",
            "平台會員登入",
            "平台账号登录",
            "平台帳號登錄",
        ],
    ) {
        return true;
    }
    let guest = contains_any(said, &["访客登录", "訪客登入", "访客登入", "訪客登錄"]);
    let register = contains_any(said, &["注册会员", "註冊會員", "注册帐号", "註冊帳號"]);
    guest && register
}

fn is_slider_captcha(said: &str) -> bool {
    contains_any(
        said,
        &[
            "拖动拼图",
            "拖動拼圖",
            "拖动滑块",
            "拖動滑塊",
            "拼图验证",
            "拼圖驗證",
            "滑块验证",
            "滑塊驗證",
        ],
    ) || (contains_any(said, &["拖动", "拖動"])
        && contains_any(said, &["拼图", "拼圖"])
        && contains_any(said, &["验证", "驗證"]))
}

fn is_already_logged_in_dialog(said: &str) -> bool {
    contains_any(said, &["已登入", "已登录", "已登錄"])
        && contains_any(said, &["登出", "退出登录", "更换账号", "更換帳號"])
}

/// Inspect a UIAutomator dump for native login surfaces that must stop the
/// flow with an error instead of being solved or confirmed automatically.
pub fn blocking_login_prompt(xml: &str) -> Option<&'static str> {
    let said = ui_said(xml);
    if is_platform_member_form(&said) {
        Some(PLATFORM_LOGIN_ERROR)
    } else if is_slider_captcha(&said) {
        Some(LOGIN_CAPTCHA_ERROR)
    } else if is_already_logged_in_dialog(&said) {
        Some(ALREADY_LOGGED_IN_ERROR)
    } else {
        None
    }
}

fn ui_said(xml: &str) -> String {
    ui_nodes(xml)
        .iter()
        .map(node_text)
        .collect::<Vec<_>>()
        .join("\n")
}

#[derive(Debug)]
pub struct LoginOutcome {
    pub frame: Frame,
    pub elapsed: Duration,
    pub package: &'static str,
    pub update_taps: u32,
    pub title_taps: u32,
    pub popup_taps: u32,
    pub popup_backs: u32,
}

/// Launch XXL (offline package first, official package as fallback), wait for
/// the settled title cover, tap `TAP TO START` once and wait for the lobby.
/// System notification-permission dialogs and the health warning page stop the
/// flow with an error for manual handling. After the title tap, the
/// account-unbound prompt, check-in panel/reward, event splashes, the
/// `今日不再显示` recommendation popup and update confirmation dialogs may be
/// handled with bounded actions; native login forms, captchas, "already logged
/// in" dialogs and other blocking prompts stop the flow with an error.
pub fn login<T: Transport>(adb: &Adb<T>, device: &Device) -> Result<LoginOutcome, String> {
    login_impl(adb, device, None)
}

/// An explicit choice must never fall back to a different app or account.
pub fn login_package<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    package: &'static str,
) -> Result<LoginOutcome, String> {
    login_impl(adb, device, Some(package))
}

fn login_impl<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    selected: Option<&'static str>,
) -> Result<LoginOutcome, String> {
    let version = adb.diagnose(device)?;
    if version.api < MIN_API {
        return Err("系统版本过低，请换用 Android 10（API 29）或更高版本。".into());
    }
    let package = if let Some(package) = selected {
        adb.launch(device, package)?;
        package
    } else if adb.launch(device, OFFLINE_PACKAGE).is_ok() {
        OFFLINE_PACKAGE
    } else {
        adb.launch(device, PACKAGE)?;
        PACKAGE
    };
    let started = Instant::now();
    let deadline = started + TIMEOUT;
    let mut update_taps = 0_u32;
    let mut title_taps = 0_u32;
    let mut popup_ticks = 0_u32;
    let mut popup_closes = 0_u32;
    let mut popup_taps = 0_u32;
    let mut popup_backs = 0_u32;
    let mut account_unbound_taps = 0_u32;
    let mut checkin_claims = 0_u32;
    let mut checkin_reward_taps = 0_u32;
    let mut checkin_panel_taps = 0_u32;
    let mut event_backs = 0_u32;
    let mut last_popup_tick: Option<Instant> = None;
    let mut last_popup_close: Option<Instant> = None;
    let mut last_new_action: Option<Instant> = None;
    let mut last: Option<Frame> = None;
    let mut stable = 0_u32;
    let mut last_dump: Option<Instant> = None;
    let mut last_tap: Option<Instant> = None;
    loop {
        let frame = adb.screenshot(device)?;
        if let Some(gate) = system_gate(&frame) {
            return Err(gate.error().to_owned());
        }
        if title_taps == 0 {
            if title_ready(&frame) {
                if let Some((x, y)) = title_tap_point(&frame) {
                    adb.tap(device, x, y)?;
                    title_taps = 1;
                    last_tap = Some(Instant::now());
                    stable = 0;
                    last = None;
                    last_dump = None;
                }
            }
        } else if account_unbound_dialog(&frame) {
            let due = last_new_action.is_none_or(|t| t.elapsed() >= NEW_POPUP_COOLDOWN);
            if account_unbound_taps < MAX_ACCOUNT_UNBOUND_TAPS && due {
                if let Some((x, y)) = account_unbound_confirm_point(&frame) {
                    adb.tap(device, x, y)?;
                    account_unbound_taps += 1;
                    popup_taps += 1;
                    last_new_action = Some(Instant::now());
                    last_tap = Some(Instant::now());
                    stable = 0;
                    last = None;
                    last_dump = None;
                }
            }
        } else if let Some(view) = checkin_view(&frame) {
            let due = last_new_action.is_none_or(|t| t.elapsed() >= NEW_POPUP_COOLDOWN);
            match view {
                CheckinView::Complete | CheckinView::Transition => {}
                CheckinView::Reward => {
                    if checkin_reward_taps < MAX_CHECKIN_REWARD_TAPS && due {
                        if let Some((x, y)) = checkin_reward_close_point(&frame) {
                            adb.tap(device, x, y)?;
                            checkin_reward_taps += 1;
                            popup_taps += 1;
                            last_new_action = Some(Instant::now());
                            last_tap = Some(Instant::now());
                            stable = 0;
                            last = None;
                            last_dump = None;
                        }
                    }
                }
                CheckinView::Claimable => {
                    if checkin_claims < MAX_CHECKIN_CLAIMS && due {
                        if let Some((x, y)) = checkin_claim_point(&frame) {
                            adb.tap(device, x, y)?;
                            checkin_claims += 1;
                            popup_taps += 1;
                            last_new_action = Some(Instant::now());
                            last_tap = Some(Instant::now());
                            stable = 0;
                            last = None;
                            last_dump = None;
                        }
                    }
                }
                CheckinView::Claimed => {
                    if checkin_panel_taps < MAX_CHECKIN_PANEL_TAPS && due {
                        if let Some((x, y)) = checkin_claimed_close_point(&frame) {
                            adb.tap(device, x, y)?;
                            checkin_panel_taps += 1;
                            popup_taps += 1;
                            last_new_action = Some(Instant::now());
                            last_tap = Some(Instant::now());
                            stable = 0;
                            last = None;
                            last_dump = None;
                        }
                    }
                }
            }
        } else if event_splash(&frame) {
            let due = last_new_action.is_none_or(|t| t.elapsed() >= EVENT_BACK_COOLDOWN);
            if event_backs < MAX_EVENT_BACKS && due {
                adb.back(device)?;
                event_backs += 1;
                popup_backs += 1;
                last_new_action = Some(Instant::now());
                last_tap = Some(Instant::now());
                stable = 0;
                last = None;
                last_dump = None;
            }
        } else if let Some(popup) = popup_view(&frame) {
            if popup_box_checked_at(&frame, popup) {
                let due = last_popup_close.is_none_or(|t| t.elapsed() >= POPUP_CLOSE_RETRY);
                if popup_closes < MAX_POPUP_CLOSES && due {
                    let (x, y) = popup_close_point_at(&frame, popup);
                    adb.tap(device, x, y)?;
                    popup_closes += 1;
                    popup_taps += 1;
                    last_popup_close = Some(Instant::now());
                    stable = 0;
                    last = None;
                    last_dump = None;
                }
            } else {
                let due = last_popup_tick.is_none_or(|t| t.elapsed() >= POPUP_TICK_COOLDOWN);
                if popup_ticks < MAX_POPUP_TICKS && due {
                    let (x, y) = popup_checkbox_point_at(&frame, popup);
                    adb.tap(device, x, y)?;
                    popup_ticks += 1;
                    popup_taps += 1;
                    last_popup_tick = Some(Instant::now());
                    stable = 0;
                    last = None;
                    last_dump = None;
                }
            }
        } else if lobby_ready(&frame) {
            return Ok(LoginOutcome {
                frame,
                elapsed: started.elapsed(),
                package,
                update_taps,
                title_taps,
                popup_taps,
                popup_backs,
            });
        }
        let now = Instant::now();
        if now >= deadline {
            return Err(if title_taps == 0 {
                format!(
                    "等待 XXL 标题画面超时（{} 秒）。请确认 XXL 已在前台、网络正常后重试。",
                    TIMEOUT.as_secs()
                )
            } else if popup_taps > 0 || popup_backs > 0 {
                format!(
                    "处理弹窗后等待进入 XXL 大厅超时（{} 秒）。请确认 XXL 已在前台、网络正常后重试。",
                    TIMEOUT.as_secs()
                )
            } else {
                format!(
                    "点击 TAP TO START 后等待进入 XXL 大厅超时（{} 秒）。请确认 XXL 已在前台、网络正常后重试。",
                    TIMEOUT.as_secs()
                )
            });
        }
        let close = last.as_ref().is_some_and(|prev| frames_close(prev, &frame));
        if close {
            stable += 1;
        } else {
            stable = 0;
        }
        last = Some(frame);
        let tap_quiet = last_tap.is_none_or(|t| t.elapsed() >= Duration::from_millis(1800));
        let dump_due = last_dump.is_none_or(|t| t.elapsed() >= Duration::from_millis(1200));
        if stable >= 1 && tap_quiet && dump_due {
            last_dump = Some(Instant::now());
            if let Ok(xml) = adb.dump_ui(device) {
                if let Some(reason) = blocking_login_prompt(&xml) {
                    return Err(reason.to_owned());
                }
                if title_taps == 0 {
                    if let Some((x, y)) = update_confirm_point(&xml) {
                        if update_taps < MAX_UPDATE_TAPS {
                            adb.tap(device, x, y)?;
                            update_taps += 1;
                            last_tap = Some(Instant::now());
                            stable = 0;
                            last = None;
                            continue;
                        }
                    }
                }
            }
        }
        if now + POLL < deadline {
            std::thread::sleep(POLL);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// Expected canonical click points derived from the bundled templates.
    const TAP_POINT: (u32, u32) = (540, 1765);
    const POPUP_BOX_POINT: (u32, u32) = (450, 1820);
    const POPUP_CLOSE_POINT: (u32, u32) = (63, 1811);

    fn resize_nearest(source: &Frame, width: u32, height: u32) -> Frame {
        let mut out = Frame {
            width,
            height,
            bgra: vec![0; (width * height * 4) as usize],
        };
        for y in 0..height {
            let sy = (y as u64 * u64::from(source.height) / u64::from(height)) as u32;
            for x in 0..width {
                let sx = (x as u64 * u64::from(source.width) / u64::from(width)) as u32;
                let src = ((sy * source.width + sx) * 4) as usize;
                let dst = ((y * width + x) * 4) as usize;
                out.bgra[dst..dst + 4].copy_from_slice(&source.bgra[src..src + 4]);
            }
        }
        out
    }

    fn frame(width: u32, height: u32) -> Frame {
        Frame {
            width,
            height,
            bgra: vec![0; (width * height * 4) as usize],
        }
    }

    fn put(frame: &mut Frame, x: u32, y: u32, b: u8, g: u8, r: u8) {
        let i = ((y * frame.width + x) * 4) as usize;
        frame.bgra[i..i + 4].copy_from_slice(&[b, g, r, 255]);
    }

    #[test]
    fn bundled_title_templates_decode_and_reject_blank_frames() {
        assert!(templates().is_ok());
        assert!(!title_ready(&frame(1080, 1920)));
        assert!(!title_ready(&frame(540, 960)));
    }

    #[test]
    fn match_rms_samples_area_relative_to_canvas() {
        let mut template = frame(2, 2);
        let colors = [(1, 2, 3), (4, 5, 6), (7, 8, 9), (10, 11, 12)];
        let mut tpl_pixels = Vec::new();
        for (ty, row) in [0_u32, 1].iter().enumerate() {
            for (tx, col) in [0_u32, 1].iter().enumerate() {
                let (b, g, r) = colors[ty * 2 + tx];
                put(&mut template, *col, *row, b, g, r);
                tpl_pixels.push((b, g, r));
            }
        }
        let mut image = frame(8, 8);
        // Canvas 4x4, area [2,2,2,2]: template pixels sample image x/y in {5,7}.
        for (ty, row) in [0_usize, 1].iter().enumerate() {
            for (tx, col) in [0_usize, 1].iter().enumerate() {
                let (b, g, r) = tpl_pixels[ty * 2 + tx];
                let x = (5 + 2 * *col) as u32;
                let y = (5 + 2 * *row) as u32;
                put(&mut image, x, y, b, g, r);
            }
        }
        let rms = match_rms(&image, &template, [2, 2, 2, 2], (4, 4));
        assert!(rms.abs() < 1e-9);
        put(&mut image, 5, 5, 255, 255, 255);
        let rms = match_rms(&image, &template, [2, 2, 2, 2], (4, 4));
        assert!(rms > 0.0);
    }

    #[test]
    fn update_confirm_requires_update_context_and_clickable_button() {
        let xml = r#"<hierarchy>
            <node text="发现新版本，是否更新？" clickable="false" bounds="[100,100][980,300]" />
            <node text="确认" clickable="true" class="android.widget.Button" bounds="[500,700][800,800]" />
        </hierarchy>"#;
        assert_eq!(update_confirm_point(xml), Some((650, 750)));
        let no_context = r#"<hierarchy>
            <node text="提示" clickable="false" bounds="[100,100][980,300]" />
            <node text="确认" clickable="true" class="android.widget.Button" bounds="[500,700][800,800]" />
        </hierarchy>"#;
        assert_eq!(update_confirm_point(no_context), None);
        let not_clickable = r#"<hierarchy>
            <node text="版本更新" clickable="false" bounds="[100,100][980,300]" />
            <node text="确认" clickable="false" class="android.widget.TextView" bounds="[500,700][800,800]" />
        </hierarchy>"#;
        assert_eq!(update_confirm_point(not_clickable), None);
        let no_bounds = r#"<hierarchy>
            <node text="版本更新" clickable="false" />
            <node text="确认" clickable="true" />
        </hierarchy>"#;
        assert_eq!(update_confirm_point(no_bounds), None);
    }

    #[test]
    fn parse_bounds_rejects_degenerate_rectangles() {
        assert_eq!(parse_bounds("[500,700][800,800]"), Some((650, 750)));
        assert_eq!(parse_bounds("[800,700][500,800]"), None);
        assert_eq!(parse_bounds("garbage"), None);
    }

    fn opaque_frame(width: u32, height: u32) -> Frame {
        let mut shot = frame(width, height);
        for px in shot.bgra.as_chunks_mut::<4>().0 {
            px[3] = 255;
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
    enum ScreenKind {
        Waiting,
        Title,
        Lobby,
        LoginForm,
        PopupUnchecked,
        PopupChecked,
        AccountUnbound,
        EventYearEnd,
        EventWinter,
        EventWelcome,
        CheckinComplete,
        CheckinClaimable,
        CheckinReward,
        CheckinClaimed,
        CheckinTransition,
        NotifyPermission,
        HealthWarning,
    }

    fn title_frame() -> Frame {
        let tpl = templates().unwrap();
        let mut shot = opaque_frame(CANVAS.0, CANVAS.1);
        paste(&mut shot, &tpl.badge, BADGE_AREA[0], BADGE_AREA[1]);
        paste(&mut shot, &tpl.tap, TAP_AREA[0], TAP_AREA[1]);
        paste(&mut shot, &tpl.clean, CLEAN_AREA[0], CLEAN_AREA[1]);
        shot
    }

    fn lobby_frame() -> Frame {
        let tpl = templates().unwrap();
        let mut shot = opaque_frame(CANVAS.0, CANVAS.1);
        paste(&mut shot, &tpl.lobby, LOBBY_AREA[0], LOBBY_AREA[1]);
        shot
    }

    fn popup_frame(checked: bool) -> Frame {
        let tpl = templates().unwrap();
        let mut shot = opaque_frame(CANVAS.0, CANVAS.1);
        paste(
            &mut shot,
            &tpl.recommend_text,
            POPUP_TEXT_AREA[0],
            POPUP_TEXT_AREA[1],
        );
        if checked {
            // The ticked checkbox art is only needed to build fixtures.
            let box_on = decode(include_bytes!("../assets/login/recommend_box_on.png")).unwrap();
            paste(&mut shot, &box_on, POPUP_BOX_AREA[0], POPUP_BOX_AREA[1]);
        }
        shot
    }

    fn template_frame(template: &Frame, area: [u32; 4]) -> Frame {
        let mut shot = opaque_frame(CANVAS.0, CANVAS.1);
        paste(&mut shot, template, area[0], area[1]);
        shot
    }

    fn screen_frame(kind: ScreenKind) -> Frame {
        let tpl = templates().unwrap();
        match kind {
            ScreenKind::Title => title_frame(),
            ScreenKind::Lobby => lobby_frame(),
            ScreenKind::PopupUnchecked => popup_frame(false),
            ScreenKind::PopupChecked => popup_frame(true),
            ScreenKind::AccountUnbound => {
                template_frame(&tpl.account_unbound, ACCOUNT_UNBOUND_AREA)
            }
            ScreenKind::EventYearEnd => template_frame(&tpl.event_year_end, EVENT_YEAR_END_AREA),
            ScreenKind::EventWinter => template_frame(&tpl.event_winter, EVENT_WINTER_AREA),
            ScreenKind::EventWelcome => template_frame(&tpl.event_welcome, EVENT_WELCOME_AREA),
            ScreenKind::CheckinComplete => {
                template_frame(&tpl.checkin_complete, CHECKIN_COMPLETE_AREA)
            }
            ScreenKind::CheckinClaimable => {
                let mut shot = template_frame(&tpl.checkin_card08, CHECKIN_CARD08_AREA);
                paste(
                    &mut shot,
                    &tpl.checkin_claimable,
                    CHECKIN_CLAIMABLE_AREA[0],
                    CHECKIN_CLAIMABLE_AREA[1],
                );
                shot
            }
            ScreenKind::CheckinClaimed => {
                let mut shot = template_frame(&tpl.checkin_card08, CHECKIN_CARD08_AREA);
                paste(
                    &mut shot,
                    &tpl.checkin_claimed,
                    CHECKIN_CLAIMED_AREA[0],
                    CHECKIN_CLAIMED_AREA[1],
                );
                shot
            }
            ScreenKind::CheckinReward => {
                let mut shot = template_frame(&tpl.checkin_card08, CHECKIN_CARD08_AREA);
                paste(
                    &mut shot,
                    &tpl.checkin_reward,
                    CHECKIN_REWARD_AREA[0],
                    CHECKIN_REWARD_AREA[1],
                );
                shot
            }
            ScreenKind::CheckinTransition => {
                template_frame(&tpl.checkin_card08, CHECKIN_CARD08_AREA)
            }
            ScreenKind::NotifyPermission => {
                template_frame(&tpl.notify_permission, NOTIFY_PERMISSION_AREA)
            }
            ScreenKind::HealthWarning => template_frame(&tpl.health_warning, HEALTH_WARNING_AREA),
            ScreenKind::Waiting | ScreenKind::LoginForm => opaque_frame(CANVAS.0, CANVAS.1),
        }
    }

    fn screen_png(kind: ScreenKind) -> Vec<u8> {
        png_bytes(&screen_frame(kind))
    }

    #[derive(Clone, Copy)]
    enum AfterTap {
        Lobby,
        LoginForm,
        PopupUnchecked,
        PopupChecked,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Stage {
        Title,
        Lobby,
        LoginForm,
        Popup,
    }

    struct FakeScene {
        update: bool,
        update_confirmed: bool,
        after_tap: AfterTap,
        stage: Stage,
        popup_checked: bool,
        popup_ticks: u32,
        popup_closes: u32,
        taps: Vec<(u32, u32)>,
    }

    struct Fake(RefCell<FakeScene>);

    const UPDATE_XML: &str = r#"<hierarchy rotation="0"><node text="发现新版本，是否更新？" class="android.widget.TextView" clickable="false" bounds="[100,100][980,300]" /><node text="确认更新" class="android.widget.Button" clickable="true" bounds="[500,700][800,800]" /></hierarchy>"#;
    const FORM_XML: &str = r#"<hierarchy rotation="0"><node text="平台会员登录" class="android.widget.TextView" clickable="false" bounds="[460,790][621,827]" /><node text="注册会员" class="android.widget.TextView" clickable="true" bounds="[100,900][300,960]" /><node text="访客登录" class="android.widget.TextView" clickable="true" bounds="[100,1000][300,1060]" /><node text="确认" class="android.widget.Button" clickable="true" bounds="[500,700][800,800]" /></hierarchy>"#;

    impl Fake {
        fn new(update: bool, after_tap: AfterTap) -> Self {
            Fake(RefCell::new(FakeScene {
                update,
                update_confirmed: false,
                after_tap,
                stage: Stage::Title,
                popup_checked: false,
                popup_ticks: 0,
                popup_closes: 0,
                taps: Vec::new(),
            }))
        }
    }

    impl Transport for Fake {
        fn run(&self, args: &[&str]) -> Result<Vec<u8>, String> {
            const SERIAL: &str = "127.0.0.1:16384";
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
                ["shell", "getprop", "ro.build.version.sdk"] => Ok(b"35".to_vec()),
                ["shell", "getprop", "ro.build.version.release"] => Ok(b"15".to_vec()),
                ["shell", "monkey", "-p", "com.nightfun.xxlwoofia", "-c", "android.intent.category.LAUNCHER", "1"] => {
                    Ok(b"Events injected: 1".to_vec())
                }
                ["exec-out", "screencap", "-p"] => {
                    let kind = {
                        let scene = self.0.borrow();
                        if scene.update && !scene.update_confirmed {
                            ScreenKind::Waiting
                        } else {
                            match scene.stage {
                                Stage::Title => ScreenKind::Title,
                                Stage::Lobby => ScreenKind::Lobby,
                                Stage::LoginForm => ScreenKind::LoginForm,
                                Stage::Popup => {
                                    if scene.popup_checked {
                                        ScreenKind::PopupChecked
                                    } else {
                                        ScreenKind::PopupUnchecked
                                    }
                                }
                            }
                        }
                    };
                    Ok(screen_png(kind))
                }
                ["shell", "input", "tap", x, y] => {
                    let x: u32 = x.parse().map_err(|_| "bad tap x".to_owned())?;
                    let y: u32 = y.parse().map_err(|_| "bad tap y".to_owned())?;
                    let mut scene = self.0.borrow_mut();
                    scene.taps.push((x, y));
                    if scene.update && !scene.update_confirmed && (x, y) == (650, 750) {
                        scene.update_confirmed = true;
                    } else if (x, y) == TAP_POINT && scene.stage == Stage::Title {
                        scene.stage = match scene.after_tap {
                            AfterTap::Lobby => Stage::Lobby,
                            AfterTap::LoginForm => Stage::LoginForm,
                            AfterTap::PopupUnchecked => {
                                scene.popup_checked = false;
                                Stage::Popup
                            }
                            AfterTap::PopupChecked => {
                                scene.popup_checked = true;
                                Stage::Popup
                            }
                        };
                    } else if scene.stage == Stage::Popup {
                        if (x, y) == POPUP_BOX_POINT {
                            scene.popup_ticks += 1;
                            scene.popup_checked = true;
                        } else if (x, y) == POPUP_CLOSE_POINT {
                            scene.popup_closes += 1;
                            scene.stage = Stage::Lobby;
                        }
                    }
                    Ok(Vec::new())
                }
                ["shell", "uiautomator", "dump", "/data/local/tmp/maaxxl-ui.xml"] => {
                    Ok(b"UI hierchary dumped to: /data/local/tmp/maaxxl-ui.xml".to_vec())
                }
                ["exec-out", "cat", "/data/local/tmp/maaxxl-ui.xml"] => {
                    let scene = self.0.borrow();
                    let xml = if scene.update && !scene.update_confirmed {
                        UPDATE_XML
                    } else if scene.stage == Stage::LoginForm {
                        FORM_XML
                    } else {
                        r#"<hierarchy rotation="0"></hierarchy>"#
                    };
                    Ok(xml.as_bytes().to_vec())
                }
                ["shell", "rm", "-f", "/data/local/tmp/maaxxl-ui.xml"] => Ok(Vec::new()),
                other => Err(format!("unexpected adb command: {other:?}")),
            }
        }
    }

    fn fake_device() -> Device {
        Device {
            serial: "127.0.0.1:16384".into(),
            state: "device".into(),
            model: "Pixel".into(),
            transport: "5".into(),
        }
    }

    #[test]
    fn bundled_lobby_template_matches_only_lobby_frames() {
        assert!(templates().is_ok());
        let lobby = lobby_frame();
        assert!(lobby_ready(&lobby));
        assert!(!title_ready(&lobby));
        let title = title_frame();
        assert!(title_ready(&title));
        assert!(!lobby_ready(&title));
        let mut blank = lobby_frame();
        blank.bgra.fill(0);
        assert!(!lobby_ready(&blank));
        assert!(!lobby_ready(&frame(2, 2)));
    }

    #[test]
    fn blocking_login_prompt_matches_form_captcha_and_logged_in_dialog() {
        assert_eq!(blocking_login_prompt(FORM_XML), Some(PLATFORM_LOGIN_ERROR));
        let captcha = r#"<hierarchy rotation="0"><node text="拖动拼图至空缺内完成验证" class="android.widget.TextView" bounds="[200,700][880,760]" /><node text="刷新CF" class="android.widget.Button" clickable="true" bounds="[900,700][1000,760]" /></hierarchy>"#;
        assert_eq!(blocking_login_prompt(captcha), Some(LOGIN_CAPTCHA_ERROR));
        let logged_in = r#"<hierarchy rotation="0"><node text="已登入，如需更换账号请先登出。" class="android.widget.TextView" bounds="[100,800][980,900]" /><node text="确认" class="android.widget.Button" clickable="true" bounds="[440,1000][640,1080]" /></hierarchy>"#;
        assert_eq!(
            blocking_login_prompt(logged_in),
            Some(ALREADY_LOGGED_IN_ERROR)
        );
        assert_eq!(blocking_login_prompt(UPDATE_XML), None);
        assert_eq!(
            blocking_login_prompt(r#"<hierarchy rotation="0"></hierarchy>"#),
            None
        );
        let traditional = r#"<hierarchy rotation="0"><node text="平台會員登錄" /><node text="訪客登入" /><node text="註冊會員" /></hierarchy>"#;
        assert_eq!(
            blocking_login_prompt(traditional),
            Some(PLATFORM_LOGIN_ERROR)
        );
        let guest_only = r#"<hierarchy rotation="0"><node text="访客登录" /></hierarchy>"#;
        assert_eq!(blocking_login_prompt(guest_only), None);
    }

    #[test]
    fn login_taps_title_once_and_succeeds_when_lobby_settles() {
        let adb = Adb(Fake::new(false, AfterTap::Lobby));
        let outcome = login(&adb, &fake_device()).unwrap();
        assert_eq!(outcome.update_taps, 0);
        assert_eq!(outcome.title_taps, 1);
        assert_eq!((outcome.frame.width, outcome.frame.height), CANVAS);
        let scene = adb.0 .0.borrow();
        assert_eq!(scene.taps, vec![TAP_POINT]);
    }

    #[test]
    fn login_handles_update_confirm_then_taps_title_and_enters_lobby() {
        let adb = Adb(Fake::new(true, AfterTap::Lobby));
        let outcome = login(&adb, &fake_device()).unwrap();
        assert_eq!(outcome.update_taps, 1);
        assert_eq!(outcome.title_taps, 1);
        let scene = adb.0 .0.borrow();
        assert_eq!(scene.taps, vec![(650, 750), TAP_POINT]);
    }

    #[test]
    fn login_stops_with_error_on_platform_member_form() {
        let adb = Adb(Fake::new(false, AfterTap::LoginForm));
        let error = login(&adb, &fake_device()).unwrap_err();
        assert_eq!(error, PLATFORM_LOGIN_ERROR);
        let scene = adb.0 .0.borrow();
        assert_eq!(scene.stage, Stage::LoginForm);
        assert_eq!(scene.taps, vec![TAP_POINT]);
    }

    #[test]
    fn template_matches_drive_click_points_and_follow_shifts_and_resolution() {
        let title = title_frame();
        assert_eq!(title_tap_point(&title), Some(TAP_POINT));
        assert_eq!(popup_checkbox_point(&title), None);
        assert_eq!(popup_close_point(&title), None);

        let unchecked = popup_frame(false);
        assert_eq!(popup_checkbox_point(&unchecked), Some(POPUP_BOX_POINT));
        assert_eq!(popup_close_point(&unchecked), Some(POPUP_CLOSE_POINT));
        let checked = popup_frame(true);
        assert_eq!(popup_checkbox_point(&checked), Some(POPUP_BOX_POINT));
        assert_eq!(popup_close_point(&checked), Some(POPUP_CLOSE_POINT));

        // A shifted popup yields shifted checkbox and close points.
        let mut shifted = opaque_frame(CANVAS.0, CANVAS.1);
        let tpl = templates().unwrap();
        paste(
            &mut shifted,
            &tpl.recommend_text,
            POPUP_TEXT_AREA[0] + 5,
            POPUP_TEXT_AREA[1] - 4,
        );
        let box_on = decode(include_bytes!("../assets/login/recommend_box_on.png")).unwrap();
        paste(
            &mut shifted,
            &box_on,
            POPUP_BOX_AREA[0] + 5,
            POPUP_BOX_AREA[1] - 4,
        );
        assert_eq!(popup_checkbox_point(&shifted), Some((455, 1816)));
        assert_eq!(popup_close_point(&shifted), Some((68, 1807)));
        assert!(popup_box_checked(&shifted));

        // Frame-size changes scale derived click points instead of using fixed pixels.
        let small_title = resize_nearest(&title, 720, 1280);
        assert!(title_ready(&small_title));
        assert_eq!(title_tap_point(&small_title), Some((360, 1177)));
        let small_popup = resize_nearest(&checked, 720, 1280);
        assert!(recommend_popup(&small_popup));
        assert!(popup_box_checked(&small_popup));
        assert_eq!(popup_checkbox_point(&small_popup), Some((300, 1213)));
        assert_eq!(popup_close_point(&small_popup), Some((42, 1207)));
    }

    #[test]
    fn bundled_recommend_popup_template_matches_popup_with_any_tick_state() {
        assert!(templates().is_ok());
        let checked = popup_frame(true);
        assert!(recommend_popup(&checked));
        assert!(popup_box_checked(&checked));
        let unchecked = popup_frame(false);
        assert!(recommend_popup(&unchecked));
        assert!(!popup_box_checked(&unchecked));

        // A re-encoded screenshot with a few pixels of shift still matches.
        let mut shifted = opaque_frame(CANVAS.0, CANVAS.1);
        paste(
            &mut shifted,
            &templates().unwrap().recommend_text,
            POPUP_TEXT_AREA[0] + 5,
            POPUP_TEXT_AREA[1] - 4,
        );
        assert!(recommend_popup(&shifted));

        // The other 乖孩子的礼物 tier differs above the bottom row only.
        let mut variant = popup_frame(false);
        for y in (400..1200).step_by(4) {
            for x in (200..900).step_by(4) {
                put(&mut variant, x, y, 30, 120, 210);
            }
        }
        assert!(recommend_popup(&variant));
        assert!(!popup_box_checked(&variant));

        assert!(!recommend_popup(&lobby_frame()));
        assert!(!recommend_popup(&title_frame()));
        assert!(!recommend_popup(&frame(1080, 1920)));
        assert!(!popup_box_checked(&lobby_frame()));
    }

    #[test]
    fn login_ticks_dismiss_checkbox_then_closes_popup_and_enters_lobby() {
        let adb = Adb(Fake::new(false, AfterTap::PopupUnchecked));
        let outcome = login(&adb, &fake_device()).unwrap();
        assert_eq!(outcome.update_taps, 0);
        assert_eq!(outcome.title_taps, 1);
        assert_eq!(outcome.popup_taps, 2);
        let scene = adb.0 .0.borrow();
        assert_eq!(scene.stage, Stage::Lobby);
        assert_eq!(
            scene.taps,
            vec![TAP_POINT, POPUP_BOX_POINT, POPUP_CLOSE_POINT]
        );
        assert_eq!(scene.popup_ticks, 1);
        assert_eq!(scene.popup_closes, 1);
        assert!(scene.popup_checked);
    }

    #[test]
    fn login_keeps_already_ticked_popup_checkbox_and_only_closes() {
        let adb = Adb(Fake::new(false, AfterTap::PopupChecked));
        let outcome = login(&adb, &fake_device()).unwrap();
        assert_eq!(outcome.update_taps, 0);
        assert_eq!(outcome.title_taps, 1);
        assert_eq!(outcome.popup_taps, 1);
        let scene = adb.0 .0.borrow();
        assert_eq!(scene.stage, Stage::Lobby);
        assert_eq!(scene.taps, vec![TAP_POINT, POPUP_CLOSE_POINT]);
        assert_eq!(scene.popup_ticks, 0);
        assert_eq!(scene.popup_closes, 1);
        assert!(scene.popup_checked);
    }

    use std::collections::VecDeque;

    #[test]
    fn bundled_new_popup_templates_match_expected_screens_and_points() {
        assert!(templates().is_ok());
        let unbound = screen_frame(ScreenKind::AccountUnbound);
        assert_eq!(system_gate(&unbound), None);
        assert!(account_unbound_dialog(&unbound));
        assert_eq!(account_unbound_confirm_point(&unbound), Some((542, 1082)));
        assert_eq!(checkin_view(&unbound), None);
        assert!(!event_splash(&unbound));

        let notify = screen_frame(ScreenKind::NotifyPermission);
        assert_eq!(system_gate(&notify), Some(SystemGate::NotifyPermission));
        let health = screen_frame(ScreenKind::HealthWarning);
        assert_eq!(system_gate(&health), Some(SystemGate::HealthWarning));
        for kind in [
            ScreenKind::Title,
            ScreenKind::Lobby,
            ScreenKind::AccountUnbound,
            ScreenKind::EventYearEnd,
            ScreenKind::EventWinter,
            ScreenKind::EventWelcome,
            ScreenKind::CheckinComplete,
            ScreenKind::CheckinClaimable,
            ScreenKind::CheckinReward,
            ScreenKind::CheckinClaimed,
            ScreenKind::CheckinTransition,
            ScreenKind::PopupUnchecked,
        ] {
            assert_eq!(system_gate(&screen_frame(kind)), None, "{kind:?}");
        }

        let complete = screen_frame(ScreenKind::CheckinComplete);
        assert_eq!(checkin_view(&complete), Some(CheckinView::Complete));
        assert!(!account_unbound_dialog(&complete));
        let claimable = screen_frame(ScreenKind::CheckinClaimable);
        assert_eq!(checkin_view(&claimable), Some(CheckinView::Claimable));
        assert_eq!(checkin_claim_point(&claimable), Some((316, 838)));
        assert_eq!(
            checkin_claim_point(&resize_nearest(&claimable, 720, 1280)),
            Some((211, 559))
        );
        let reward = screen_frame(ScreenKind::CheckinReward);
        assert_eq!(checkin_view(&reward), Some(CheckinView::Reward));
        assert_eq!(checkin_reward_close_point(&reward), Some((540, 1750)));
        let claimed = screen_frame(ScreenKind::CheckinClaimed);
        assert_eq!(checkin_view(&claimed), Some(CheckinView::Claimed));
        assert_eq!(checkin_claimed_close_point(&claimed), Some((540, 1750)));
        let transition = screen_frame(ScreenKind::CheckinTransition);
        assert_eq!(checkin_view(&transition), Some(CheckinView::Transition));
        assert_eq!(checkin_claim_point(&transition), None);
        assert_eq!(checkin_reward_close_point(&transition), None);
        assert_eq!(checkin_claimed_close_point(&transition), None);

        for kind in [
            ScreenKind::EventYearEnd,
            ScreenKind::EventWinter,
            ScreenKind::EventWelcome,
        ] {
            assert!(event_splash(&screen_frame(kind)), "{kind:?}");
        }
        for kind in [
            ScreenKind::Title,
            ScreenKind::Lobby,
            ScreenKind::AccountUnbound,
            ScreenKind::CheckinComplete,
            ScreenKind::CheckinClaimable,
            ScreenKind::CheckinReward,
            ScreenKind::CheckinClaimed,
            ScreenKind::CheckinTransition,
            ScreenKind::PopupUnchecked,
        ] {
            assert!(!event_splash(&screen_frame(kind)), "{kind:?}");
        }

        assert!(!account_unbound_dialog(&screen_frame(ScreenKind::Lobby)));
        assert_eq!(
            account_unbound_confirm_point(&screen_frame(ScreenKind::Lobby)),
            None
        );
        assert_eq!(checkin_view(&screen_frame(ScreenKind::Lobby)), None);
        assert_eq!(checkin_view(&screen_frame(ScreenKind::Title)), None);
        assert_eq!(checkin_claim_point(&screen_frame(ScreenKind::Title)), None);
        assert_eq!(
            checkin_reward_close_point(&screen_frame(ScreenKind::Lobby)),
            None
        );
        assert_eq!(
            checkin_claimed_close_point(&screen_frame(ScreenKind::Title)),
            None
        );
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum FlowStage {
        Title,
        NotifyPermission,
        HealthWarning,
        AccountUnbound,
        EventYearEnd,
        EventWinter,
        EventWelcome,
        CheckinComplete,
        CheckinClaimable,
        CheckinReward,
        CheckinClaimed,
        CheckinTransition,
        Popup,
        Lobby,
    }

    struct FlowScene {
        offline_installed: bool,
        launches: Vec<String>,
        stages: VecDeque<FlowStage>,
        stage: FlowStage,
        popup_checked: bool,
        stage_shots: u32,
        taps: Vec<(u32, u32)>,
        backs: u32,
    }

    impl FlowScene {
        fn new(offline_installed: bool, stages: &[FlowStage]) -> Self {
            let mut queue: VecDeque<FlowStage> = stages.iter().copied().collect();
            let stage = queue.pop_front().unwrap_or(FlowStage::Lobby);
            FlowScene {
                offline_installed,
                launches: Vec::new(),
                stages: queue,
                stage,
                popup_checked: false,
                stage_shots: 0,
                taps: Vec::new(),
                backs: 0,
            }
        }

        fn advance(&mut self) {
            if let Some(next) = self.stages.pop_front() {
                self.stage = next;
            }
            self.stage_shots = 0;
        }

        fn screen(&self) -> ScreenKind {
            match self.stage {
                FlowStage::Title => ScreenKind::Title,
                FlowStage::Lobby => ScreenKind::Lobby,
                FlowStage::NotifyPermission => ScreenKind::NotifyPermission,
                FlowStage::HealthWarning => ScreenKind::HealthWarning,
                FlowStage::AccountUnbound => ScreenKind::AccountUnbound,
                FlowStage::EventYearEnd => ScreenKind::EventYearEnd,
                FlowStage::EventWinter => ScreenKind::EventWinter,
                FlowStage::EventWelcome => ScreenKind::EventWelcome,
                FlowStage::CheckinComplete => ScreenKind::CheckinComplete,
                FlowStage::CheckinClaimable => ScreenKind::CheckinClaimable,
                FlowStage::CheckinReward => ScreenKind::CheckinReward,
                FlowStage::CheckinClaimed => ScreenKind::CheckinClaimed,
                FlowStage::CheckinTransition => ScreenKind::CheckinTransition,
                FlowStage::Popup => {
                    if self.popup_checked {
                        ScreenKind::PopupChecked
                    } else {
                        ScreenKind::PopupUnchecked
                    }
                }
            }
        }
    }

    struct FlowFake(RefCell<FlowScene>);

    impl Transport for FlowFake {
        fn run(&self, args: &[&str]) -> Result<Vec<u8>, String> {
            const SERIAL: &str = "127.0.0.1:16384";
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
                ["shell", "getprop", "ro.build.version.sdk"] => Ok(b"35".to_vec()),
                ["shell", "getprop", "ro.build.version.release"] => Ok(b"15".to_vec()),
                ["shell", "monkey", "-p", pkg, "-c", "android.intent.category.LAUNCHER", "1"] => {
                    let pkg = *pkg;
                    if pkg != OFFLINE_PACKAGE && pkg != PACKAGE {
                        return Err(format!("unexpected package: {pkg}"));
                    }
                    let mut scene = self.0.borrow_mut();
                    scene.launches.push(pkg.to_string());
                    if pkg == OFFLINE_PACKAGE && !scene.offline_installed {
                        Err("** No activities found to run, monkey aborted.".into())
                    } else {
                        Ok(b"Events injected: 1".to_vec())
                    }
                }
                ["exec-out", "screencap", "-p"] => {
                    let kind = {
                        let mut scene = self.0.borrow_mut();
                        if matches!(
                            scene.stage,
                            FlowStage::CheckinComplete | FlowStage::CheckinTransition
                        ) {
                            scene.stage_shots += 1;
                            if scene.stage_shots >= 2 {
                                scene.advance();
                            }
                        }
                        scene.screen()
                    };
                    Ok(screen_png(kind))
                }
                ["shell", "input", "tap", x, y] => {
                    let x: u32 = x.parse().map_err(|_| "bad tap x".to_owned())?;
                    let y: u32 = y.parse().map_err(|_| "bad tap y".to_owned())?;
                    let mut scene = self.0.borrow_mut();
                    scene.taps.push((x, y));
                    let stage = scene.stage;
                    match stage {
                        FlowStage::Title if (x, y) == TAP_POINT => scene.advance(),
                        FlowStage::AccountUnbound if (x, y) == (542, 1082) => scene.advance(),
                        FlowStage::CheckinClaimable if (x, y) == (316, 838) => scene.advance(),
                        FlowStage::CheckinReward if (x, y) == (540, 1750) => scene.advance(),
                        FlowStage::CheckinClaimed if (x, y) == (540, 1750) => scene.advance(),
                        FlowStage::Popup if (x, y) == POPUP_BOX_POINT && !scene.popup_checked => {
                            scene.popup_checked = true;
                        }
                        FlowStage::Popup if (x, y) == POPUP_CLOSE_POINT && scene.popup_checked => {
                            scene.advance();
                        }
                        _ => return Err(format!("unexpected tap ({x}, {y}) during {stage:?}")),
                    }
                    Ok(Vec::new())
                }
                ["shell", "input", "keyevent", "4"] => {
                    let mut scene = self.0.borrow_mut();
                    scene.backs += 1;
                    let stage = scene.stage;
                    match stage {
                        FlowStage::EventYearEnd
                        | FlowStage::EventWinter
                        | FlowStage::EventWelcome => {
                            scene.advance();
                            Ok(Vec::new())
                        }
                        _ => Err(format!("unexpected back during {stage:?}")),
                    }
                }
                ["shell", "uiautomator", "dump", "/data/local/tmp/maaxxl-ui.xml"] => {
                    Ok(b"UI hierchary dumped to: /data/local/tmp/maaxxl-ui.xml".to_vec())
                }
                ["exec-out", "cat", "/data/local/tmp/maaxxl-ui.xml"] => {
                    Ok(br#"<hierarchy rotation="0"></hierarchy>"#.to_vec())
                }
                ["shell", "rm", "-f", "/data/local/tmp/maaxxl-ui.xml"] => Ok(Vec::new()),
                other => Err(format!("unexpected adb command: {other:?}")),
            }
        }
    }

    fn flow_fake(offline_installed: bool, stages: &[FlowStage]) -> Adb<FlowFake> {
        Adb(FlowFake(RefCell::new(FlowScene::new(
            offline_installed,
            stages,
        ))))
    }

    #[test]
    fn explicit_app_does_not_launch_a_different_package_on_failure() {
        let adb = flow_fake(false, &[FlowStage::Title, FlowStage::Lobby]);
        assert!(login_package(&adb, &fake_device(), OFFLINE_PACKAGE).is_err());
        assert_eq!(adb.0 .0.borrow().launches, vec![OFFLINE_PACKAGE]);
    }

    #[test]
    fn login_prefers_offline_package_and_falls_back_to_official() {
        let offline = flow_fake(true, &[FlowStage::Title, FlowStage::Lobby]);
        let outcome = login(&offline, &fake_device()).unwrap();
        assert_eq!(outcome.package, OFFLINE_PACKAGE);
        assert_eq!(outcome.title_taps, 1);
        {
            let scene = offline.0 .0.borrow();
            assert_eq!(scene.launches, vec![OFFLINE_PACKAGE.to_string()]);
            assert_eq!(scene.taps, vec![TAP_POINT]);
        }

        let fallback = flow_fake(false, &[FlowStage::Title, FlowStage::Lobby]);
        let outcome = login(&fallback, &fake_device()).unwrap();
        assert_eq!(outcome.package, PACKAGE);
        assert_eq!(outcome.title_taps, 1);
        {
            let scene = fallback.0 .0.borrow();
            assert_eq!(
                scene.launches,
                vec![OFFLINE_PACKAGE.to_string(), PACKAGE.to_string()]
            );
            assert_eq!(scene.taps, vec![TAP_POINT]);
        }
    }

    #[test]
    fn login_stops_on_notify_permission_and_health_warning_gates() {
        for (stage, expected) in [
            (FlowStage::NotifyPermission, NOTIFY_PERMISSION_ERROR),
            (FlowStage::HealthWarning, HEALTH_WARNING_ERROR),
        ] {
            let adb = flow_fake(true, &[stage, FlowStage::Lobby]);
            let error = login(&adb, &fake_device()).unwrap_err();
            assert_eq!(error, expected);
            let scene = adb.0 .0.borrow();
            assert_eq!(scene.stage, stage);
            assert!(scene.taps.is_empty(), "system gates must not be tapped");
            assert_eq!(scene.backs, 0);
        }
    }

    #[test]
    fn login_clears_new_popups_before_recommend_and_enters_lobby() {
        let adb = flow_fake(
            true,
            &[
                FlowStage::Title,
                FlowStage::AccountUnbound,
                FlowStage::EventYearEnd,
                FlowStage::EventWinter,
                FlowStage::EventWelcome,
                FlowStage::CheckinComplete,
                FlowStage::CheckinClaimable,
                FlowStage::CheckinTransition,
                FlowStage::CheckinReward,
                FlowStage::CheckinClaimed,
                FlowStage::Popup,
                FlowStage::Lobby,
            ],
        );
        let outcome = login(&adb, &fake_device()).unwrap();
        assert_eq!(outcome.package, OFFLINE_PACKAGE);
        assert_eq!(outcome.update_taps, 0);
        assert_eq!(outcome.title_taps, 1);
        assert_eq!(outcome.popup_taps, 6);
        assert_eq!(outcome.popup_backs, 3);
        assert_eq!((outcome.frame.width, outcome.frame.height), CANVAS);
        let scene = adb.0 .0.borrow();
        assert_eq!(scene.stage, FlowStage::Lobby);
        assert_eq!(scene.backs, 3);
        assert_eq!(
            scene.taps,
            vec![
                TAP_POINT,
                (542, 1082),
                (316, 838),
                (540, 1750),
                (540, 1750),
                POPUP_BOX_POINT,
                POPUP_CLOSE_POINT,
            ]
        );
    }
}
