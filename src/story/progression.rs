//! One-click normal story progression. Only a NEW row with a readable number can start a run.
use super::*;
#[path = "recognition.rs"]
mod recognition;
use recognition::{center, preparation, story_prompt};
use std::sync::atomic::{AtomicBool, Ordering};

type Point = (u32, u32);
type Level = (u32, u32);

#[derive(Debug, Clone, PartialEq, Eq)]
enum View {
    Lobby(Point),
    Prepare(Point),
    Controls { auto: bool, fast: bool },
    Reward(Point),
    Victory,
    Defeat,
    Low,
    Sweep,
    Skip(Point),
    Confirm(Point),
    Menu,
    Chapters(Option<u32>, Point),
    New(Level, Point),
    List(Vec<OcrLabel>),
    Hard,
    Unknown,
}

fn scaled(x: u32, y: u32) -> Point {
    ((x * 3).div_ceil(2), (y * 3).div_ceil(2))
}

// Compare the contrast of the NEW lettering, not just the cyan background.
// Each cell averages a 4x4 patch inside the 68x22 marker at 720p.
fn new_marker(f: &Frame, label: &OcrLabel) -> Option<Point> {
    const TEXT: [[i32; 13]; 4] = [
        [
            212, 94, 218, 110, 186, 87, 107, 164, 138, 192, 105, 218, 119,
        ],
        [209, 58, 121, 89, 179, 92, 145, 218, 88, 135, 77, 163, 142],
        [209, 104, 118, 63, 179, 108, 177, 221, 107, 87, 155, 66, 198],
        [
            214, 142, 217, 122, 194, 106, 114, 194, 175, 145, 208, 113, 224,
        ],
    ];
    let mut best = None;
    let mut limit = 32 * 32 * 52;
    for y in label.y.saturating_sub(90)..=label.y.saturating_sub(70) {
        for x in label.x.saturating_sub(300)..=label.x.saturating_sub(105) {
            let pixel = |dx: u32, dy: u32| ((x + dx + (y + dy) * f.width) * 4) as usize;
            if ![(3, 3), (64, 3), (3, 18), (64, 18)]
                .iter()
                .all(|&(dx, dy)| {
                    let i = pixel(dx, dy);
                    f.bgra[i] > 158 && f.bgra[i + 1] > 189 && f.bgra[i + 2] < 42
                })
            {
                continue;
            }
            let mut error = 0;
            for (row, values) in TEXT.iter().enumerate() {
                for (col, v) in values.iter().enumerate() {
                    let mut sum = 0;
                    for dy in 0..4 {
                        let i = pixel(8 + col as u32 * 4, 3 + row as u32 * 4 + dy);
                        for dx in 0..4 {
                            sum += i32::from(f.bgra[i + dx * 4 + 1]);
                        }
                    }
                    error += (sum / 16 - v).pow(2);
                }
                if error >= limit {
                    break;
                }
            }
            if error < limit {
                best = Some(scaled(x + 34, y + 11));
                limit = error;
            }
        }
    }
    best
}

fn navigation(t: &Templates, f: &Frame) -> Result<View, String> {
    if let Some(p) = sortie::lobby_sortie_target(f) {
        return Ok(View::Lobby(p));
    }
    if is_story_entry(t, f) && is_challenge_entry(t, f) {
        return Ok(View::Menu);
    }
    if !home_icon_present(t, f) {
        return Ok(View::Unknown);
    }
    let map = is_chapter_page(t, f);
    let chapters = area_matches(f, &t.story_header, STORY_HEADER_AREA, PAGE_MAX_RMS);
    if !(map || chapters) {
        return Ok(View::Unknown);
    }
    if is_hard_mode(t, f) {
        return Ok(View::Hard);
    }
    // Early accounts have no difficulty switch until hard mode unlocks.
    if chapters {
        // Some first-chapter cards have one star group and no readable
        // number. Open only that unambiguous card and require a numbered NEW
        // row on the resulting map. Never fall through to a lower card.
        let stars = find_chapter_stars(t, f);
        let Some(&(x, y)) = stars.first() else {
            return Ok(View::Unknown);
        };
        let star = ((x * 2 + 1) / 3, (y * 2 + 1) / 3);
        let labels = story_ocr::chapters(&story_ocr::downscale_720(f), &[star])?;
        let chapter = labels.first().map(|l| l.chapter);
        if chapter.is_none() && stars.len() != 1 {
            return Ok(View::Unknown);
        }
        return Ok(View::Chapters(
            chapter,
            (
                (i64::from(x) + STORY_CHAPTER_DX) as u32,
                (i64::from(y) + STORY_CHAPTER_DY) as u32,
            ),
        ));
    }
    let small = story_ocr::downscale_720(f);
    let labels = story_ocr::stages(&small)?;
    if labels.is_empty()
        || !labels
            .windows(2)
            .all(|p| p[0].chapter == p[1].chapter && p[0].stage > p[1].stage)
    {
        return Ok(View::Unknown);
    }
    let mut hits = labels
        .iter()
        .filter_map(|l| new_marker(&small, l).map(|point| ((l.chapter, l.stage), point)));
    if let Some((level, point)) = hits.next() {
        if hits.next().is_some() {
            return Ok(View::Unknown);
        }
        return Ok(View::New(level, point));
    }
    Ok(View::List(labels))
}

fn check_stop(stop: &AtomicBool) -> Result<(), String> {
    if stop.load(Ordering::Acquire) {
        Err("已手动停止推图。".into())
    } else {
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Navigate,
    Menu,
    Chapters,
    Map,
    Enter,
    Fight,
    Return,
}

#[derive(Default)]
struct Search {
    previous: Vec<OcrLabel>,
    pixels: Vec<u8>,
    lower: bool,
    swipes: usize,
}

impl Search {
    fn next(&mut self, labels: Vec<OcrLabel>, frame: &Frame) -> Result<Option<bool>, String> {
        // Verify the row artwork as well as OCR before reporting an edge.
        let mut sample = Vec::new();
        for y in (frame.height / 6..frame.height * 5 / 6).step_by(19) {
            for x in (frame.width / 4..frame.width * 3 / 4).step_by(19) {
                sample.push(frame.bgra[((y * frame.width + x) * 4 + 1) as usize]);
            }
        }
        let moved = self
            .pixels
            .iter()
            .zip(&sample)
            .filter(|(a, b)| a.abs_diff(**b) > 28)
            .count();
        let unchanged = sample.len() == self.pixels.len() && moved * 100 < sample.len() * 3;
        self.pixels = sample;
        if unchanged && story_ocr::same_page(&self.previous, &labels) {
            if self.lower {
                return Ok(None);
            }
            self.lower = true;
            self.swipes = 0;
        }
        if self.swipes >= TARGET_SCROLL_MAX {
            return Err("关卡列表未确认到端，已停止推图。".into());
        }
        self.previous = labels;
        self.swipes += 1;
        Ok(Some(!self.lower))
    }
}

fn observe(
    t: &Templates,
    f: &Frame,
    phase: Phase,
    ask: bool,
    controls_ready: bool,
) -> Result<View, String> {
    if sortie::energy_prompt(f) {
        return Ok(View::Low);
    }
    if sortie::is_sweep_dialog_frame(f) || sortie::is_sweep_result_frame(f) {
        return Ok(View::Sweep);
    }
    if matches!(phase, Phase::Navigate | Phase::Enter | Phase::Return) {
        if let Some(point) = recognition::reward_close(t, f) {
            return Ok(View::Reward(point));
        }
    }
    if phase == Phase::Fight {
        if is_result_fail(t, f) {
            return Ok(View::Defeat);
        }
        if is_result_clear(t, f) && home_icon_present(t, f) {
            return Ok(View::Victory);
        }
        if is_battle_wave(t, f) {
            return Ok(if controls_ready {
                View::Unknown
            } else {
                recognition::battle_controls(f)
            });
        }
    }
    if phase == Phase::Enter && sortie::is_prepare_sweep_frame(f) {
        return Ok(View::Sweep);
    }
    if !matches!(phase, Phase::Fight | Phase::Enter) {
        let page = navigation(t, f)?;
        if page != View::Unknown {
            return Ok(page);
        }
    }
    let small = story_ocr::downscale_720(f);
    let story = story_prompt(f, &small, ask)?;
    if story != View::Unknown {
        return Ok(story);
    }
    if phase == Phase::Enter {
        if is_chapter_page(t, f) && !is_material_prepare(t, f) {
            let page = navigation(t, f)?;
            if matches!(page, View::New(..) | View::List(_)) {
                return Ok(page);
            }
        }
        if home_icon_present(t, f) && !is_material_prepare(t, f) {
            return Ok(preparation(t, &small));
        }
    }
    Ok(View::Unknown)
}

fn ensure_next(last: Option<Level>, next: Level) -> Result<(), String> {
    if let Some((c, s)) = last {
        if next <= (c, s) {
            return Err(format!(
                "重复或倒退的关卡 {}-{}，已停止，未再次出击。",
                next.0, next.1
            ));
        }
        if next != (c, s + 1) && next != (c + 1, 1) {
            return Err(format!(
                "关卡编号从 {c}-{s} 跳到 {}-{}，跳关风险，已停止。",
                next.0, next.1
            ));
        }
    }
    Ok(())
}

/// Progress from one confirmed NEW level to the next. The caller supplies an
/// application-guarded transport. No sweep, Android back, purchases or refill.
pub fn push_story<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    stop: &AtomicBool,
    mut progress: impl FnMut(&str),
) -> Result<String, String> {
    check_stop(stop)?;
    let t = templates()?;
    let mut phase = Phase::Navigate;
    let mut previous = View::Unknown;
    let mut current = None;
    let mut last = None;
    let mut chapter = None;
    let mut cleared = 0;
    let mut search = Search::default();
    let mut reward_sent = false;
    // Both preferences persist across battles. Keep evidence local to this run.
    let mut controls_ready = false;
    let mut speed_sent = false;
    let mut auto_sent = false;
    let mut skip_sent = false;
    let mut confirmed = false;
    let mut size = None;
    let mut deadline = Instant::now() + Duration::from_secs(25);
    loop {
        check_stop(stop)?;
        if Instant::now() >= deadline {
            let at = match phase {
                Phase::Fight if !controls_ready && (auto_sent || speed_sent) => {
                    "未确认自动战斗和加速均已开启，未重复点击，请核对战斗画面"
                }
                Phase::Fight => "开战后未确认胜负，请核对游戏结果",
                Phase::Enter => "未确认新关的准备页或剧情结束，请检查队伍、体力和弹窗",
                Phase::Return => "通关后未确认返回大厅或新关",
                _ => "未确认普通主线页面，请从大厅或带 NEW 的关卡列表启动",
            };
            return Err(format!("{at}。已确认通关 {cleared} 关，已停止。"));
        }
        // Do not use the general help-dismiss loop during a spending operation.
        adb.check(device)?;
        let f = adb.raw_screencap(device)?;
        check_stop(stop)?;
        let dims = (f.width, f.height);
        if !matches!(dims, (720, 1280) | (1080, 1920))
            || size.replace(dims).is_some_and(|d| d != dims)
        {
            return Err("请保持 720×1280 或 1080×1920 竖屏，运行中不要切换分辨率。".into());
        }
        let view = observe(t, &f, phase, skip_sent && !confirmed, controls_ready)?;
        check_stop(stop)?;
        if view == View::Unknown || view != previous {
            previous = view;
            thread::sleep(POLL);
            continue;
        }
        let navigating = matches!(phase, Phase::Navigate | Phase::Return);
        let choosing = navigating || phase == Phase::Map;
        let point = match view {
            View::Hard => return Err("当前为困难模式，请先切换到普通主线。".into()),
            View::Low => {
                return Ok(format!(
                    "体力不足或出现补给提示。已通关 {cleared} 关，未补充体力。"
                ))
            }
            View::Sweep => return Err("出现速通或已通关界面，已停止，未速通。".into()),
            View::Reward(p) if !reward_sent => {
                progress("已识别剧情奖励，关闭后重新核对关卡。");
                reward_sent = true;
                Some(p)
            }
            View::Skip(p) if !skip_sent => {
                progress("识别到剧情，正在跳过。");
                skip_sent = true;
                Some(p)
            }
            View::Confirm(p) if skip_sent && !confirmed => {
                confirmed = true;
                progress("已核对跳过事件提示，确认一次。");
                Some(p)
            }
            View::Lobby(p) if navigating => {
                phase = Phase::Menu;
                progress("已确认大厅，进入出击。");
                Some(p)
            }
            View::Menu if navigating || phase == Phase::Menu => {
                phase = Phase::Chapters;
                progress("进入普通主线。");
                Some(center(STORY_ENTRY_AREA))
            }
            View::Chapters(number, p) if navigating || phase == Phase::Chapters => {
                chapter = number;
                phase = Phase::Map;
                if let Some(n) = number {
                    progress(&format!("查看第 {n} 章的新关卡。"));
                } else {
                    progress("已定位唯一开放章节，进入后核对关卡编号。");
                }
                Some(p)
            }
            View::List(labels) if choosing || (phase == Phase::Enter && skip_sent) => {
                if phase == Phase::Enter {
                    last = current.take();
                    chapter = None;
                    skip_sent = false;
                    confirmed = false;
                }
                if chapter.is_some_and(|c| c != labels[0].chapter) {
                    return Err("进入的章节编号不符，已停止。".into());
                }
                chapter = Some(labels[0].chapter);
                let Some(higher) = search.next(labels, &f)? else {
                    return Ok(format!(
                        "本章已双向查找到端，未找到下一关 NEW。已通关 {cleared} 关。"
                    ));
                };
                phase = Phase::Map;
                progress(if higher {
                    "查找更高编号的 NEW 关卡。"
                } else {
                    "向低编号方向复核 NEW 关卡。"
                });
                check_stop(stop)?;
                let (start, end) = if higher {
                    (SWIPE_HIGHER_FROM, SWIPE_HIGHER_TO)
                } else {
                    (SWIPE_HIGHER_TO, SWIPE_HIGHER_FROM)
                };
                let map = |(x, y): Point| (x * f.width / CANVAS.0, y * f.height / CANVAS.1);
                let ((x, y), (x2, y2)) = (map(start), map(end));
                adb.swipe(device, x, y, x2, y2, SWIPE_MS)?;
                thread::sleep(SWIPE_SETTLE_WAIT);
                None
            }
            View::New(level, p)
                if choosing || (phase == Phase::Enter && skip_sent && current != Some(level)) =>
            {
                if phase == Phase::Enter {
                    // A story-only row can unlock a battle without a fight.
                    ensure_next(current, level)?;
                    progress("剧情结束，已解锁新关。");
                } else {
                    if chapter.is_some_and(|c| c != level.0) {
                        return Err("新关与所选章节不符，已停止。".into());
                    }
                    ensure_next(last, level)?;
                }
                reward_sent = false;
                current = Some(level);
                phase = Phase::Enter;
                skip_sent = false;
                confirmed = false;
                search = Search::default();
                progress(&format!(
                    "已识别新关 {}-{}，核对出击条件。",
                    level.0, level.1
                ));
                Some(p)
            }
            View::Prepare(p) if phase == Phase::Enter => {
                let (c, s) = current.ok_or("未确认关卡，拒绝出击。")?;
                progress(&format!("普通主线 {c}-{s}，出击一次，消耗 10 体力。"));
                phase = Phase::Fight;
                skip_sent = false;
                confirmed = false;
                Some(p)
            }
            View::Controls { fast: false, .. } if !speed_sent && !auto_sent => {
                progress("已确认加速关闭，开启一次并复核。");
                speed_sent = true;
                Some(center(recognition::SPEED_ICON))
            }
            View::Controls {
                fast: true,
                auto: false,
            } if !auto_sent => {
                progress("已确认加速开启、自动战斗关闭，开启自动战斗一次并复核。");
                auto_sent = true;
                Some(center(recognition::AUTO_ICON))
            }
            View::Controls {
                fast: true,
                auto: true,
            } => {
                controls_ready = true;
                progress("已确认自动战斗和加速均开启，本轮后续战斗沿用。");
                None
            }
            View::Defeat if phase == Phase::Fight => {
                let (c, s) = current.ok_or("战败画面缺少当前关卡记录。")?;
                return Err(format!(
                    "主线 {c}-{s} 战败，已停止推图。已通关 {cleared} 关，不重试。"
                ));
            }
            View::Victory if phase == Phase::Fight => {
                let level = current.take().ok_or("胜利画面缺少当前关卡记录。")?;
                cleared += 1;
                last = Some(level);
                chapter = None;
                phase = Phase::Return;
                skip_sent = false;
                confirmed = false;
                progress(&format!(
                    "主线 {}-{} 胜利，已通关 {cleared} 关。重新核对下一关 NEW。",
                    level.0, level.1
                ));
                Some(center(HOME_ICON_AREA))
            }
            _ => {
                thread::sleep(POLL);
                continue;
            }
        };
        if let Some(p) = point {
            check_stop(stop)?;
            sortie::tap_canvas(adb, device, &f, p)?;
        }
        previous = View::Unknown;
        deadline = Instant::now()
            + if phase == Phase::Fight && !controls_ready && (speed_sent || auto_sent) {
                Duration::from_secs(12)
            } else if phase == Phase::Fight {
                BATTLE_RESULT_TIMEOUT
            } else {
                Duration::from_secs(25)
            };
        thread::sleep(POLL);
    }
}
