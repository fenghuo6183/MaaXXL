//! Local screenshot replay only. This module has no device, input or network API.
use super::matching::{self, Blob, Check, Ink, Rect, Role, Stamp};
use crate::adb::{decode, Frame};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Page {
    Roster,
    Detail,
    Prompt,
    List,
    Room,
    Accelerate,
    Round,
    Feedback,
    Settlement,
}

#[derive(Deserialize)]
struct Profile {
    kind: Page,
    role: Option<u32>,
    turn: u8,
    card: Option<u32>,
    ink: Ink,
    size: [i32; 2],
    checks: Vec<Check>,
}

#[derive(Deserialize)]
struct Library {
    version: u32,
    roles: BTreeMap<u32, Role>,
    cards: BTreeMap<u32, Stamp>,
    pages: Vec<Profile>,
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub role: u32,
    #[serde(default)]
    pub rounds: bool,
    pub frames: Vec<PathBuf>,
}

fn read(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let meta = fs::metadata(path).map_err(|_| "缺少本地文件")?;
    if !meta.is_file() || meta.len() > limit {
        return Err("文件类型或长度异常".into());
    }
    fs::read(path).map_err(|_| "本地文件无法读取".into())
}

pub fn load_plan(path: &Path) -> Result<Plan, String> {
    serde_json::from_slice(&read(path, 128 * 1024)?)
        .map_err(|_| "回放清单无效，请检查角色和截图列表".into())
}

impl Library {
    fn load(dir: &Path) -> Result<Self, String> {
        let bad = "本机培欲识别库缺失或版本不符";
        let lib: Self = serde_json::from_slice(
            &read(&dir.join("pet-library.json"), 16 * 1024 * 1024).map_err(|_| bad)?,
        )
        .map_err(|_| bad)?;
        if lib.version != 1
            || lib.roles.is_empty()
            || lib.cards.len() < 3
            || lib.pages.is_empty()
            || lib.cards.values().any(|t| !t.valid())
            || lib.roles.values().any(|r| {
                r.name.is_empty()
                    || r.looks.is_empty()
                    || r.looks.iter().any(|l| !l.pixels.valid())
                    || r.likes.is_some_and(|[a, b, c]| {
                        a == b
                            || a == c
                            || b == c
                            || [a, b, c].iter().any(|id| !lib.cards.contains_key(id))
                    })
            })
            || lib.pages.iter().any(|p| {
                p.checks.len() < 2
                    || (!matches!(p.kind, Page::Roster | Page::Accelerate) && p.role.is_none())
                    || (matches!(p.kind, Page::Round | Page::Feedback)
                        && !(1..=3).contains(&p.turn))
                    || (p.kind == Page::Round && (p.ink != Ink::Gold || p.checks.len() < 6))
                    || (p.kind == Page::Feedback
                        && !p.card.is_some_and(|id| lib.cards.contains_key(&id)))
                    || p.role.is_some_and(|r| !lib.roles.contains_key(&r))
                    || p.size.iter().any(|v| !(10..=4096).contains(v))
                    || p.checks.iter().any(|c| {
                        !c.pixels.valid()
                            || c.size.iter().any(|v| !(8..=2048).contains(v))
                            || c.offset.iter().any(|v| !(-4096..=4096).contains(v))
                    })
            })
        {
            return Err(bad.into());
        }
        Ok(lib)
    }

    fn inspect(&self, frame: &Frame, role: u32) -> Result<Observation, String> {
        let blobs = matching::components(frame)?;
        let mut hits = Vec::new();
        for profile in &self.pages {
            for blob in blobs.iter().filter(|b| b.ink == profile.ink) {
                let anchor = blob.rect;
                let Some(scale) = anchor.scale(profile.size) else {
                    continue;
                };
                // A one-pixel rounding error on a small glyph changes its inferred
                // scale appreciably. Refit against every independent patch together.
                let radius = if profile.size[0] < 90 { 4 } else { 0 };
                let Some(scale) = (0..=radius * 2)
                    .map(|i| {
                        let offset = (i + 1) / 2 * if i % 2 == 0 { 1 } else { -1 };
                        scale + offset as f32 * 0.25 / profile.size[0] as f32
                    })
                    .find(|&s| profile.checks.iter().all(|c| c.matches(frame, anchor, s)))
                else {
                    continue;
                };
                if profile.kind == Page::Accelerate {
                    return Ok(Observation::new(profile, anchor));
                }
                hits.push((profile, anchor, scale));
            }
        }
        let [(profile, anchor, scale)] = hits.as_slice() else {
            return Err(if hits.is_empty() {
                "未识别页面、身份或关键标记"
            } else {
                "画面存在多个定位结果"
            }
            .into());
        };
        if profile.role.is_some_and(|id| id != role) {
            return Err("实拍角色与所选角色不符".into());
        }
        let mut obs = Observation::new(profile, *anchor);
        match obs.page {
            Page::Roster => {
                let (portrait, attire) =
                    matching::portrait(frame, *anchor, *scale, &self.roles, role)?;
                obs.portrait = Some(portrait);
                obs.stripped = attire;
            }
            Page::Round => self.hand(frame, &blobs, *scale, &mut obs)?,
            _ => {}
        }
        Ok(obs)
    }

    fn hand(
        &self,
        frame: &Frame,
        blobs: &[Blob],
        scale: f32,
        obs: &mut Observation,
    ) -> Result<(), String> {
        if !(1..=3).contains(&obs.turn) {
            return Err("回合号无效".into());
        }
        let nearby = |rect: Rect| {
            let [x, y] = rect.center();
            let [cx, cy] = obs.anchor.center();
            ((x - cx).abs() as f32) < 420. * scale && ((cy - y) as f32 / scale - 432.).abs() < 28.
        };
        let borders: Vec<_> = blobs
            .iter()
            .filter(|b| {
                b.ink == Ink::Selected
                    && nearby(b.rect)
                    && b.rect
                        .scale([186, 243])
                        .is_some_and(|s| (s / scale - 1.).abs() < 0.05)
                    && b.fill > 0.07
            })
            .collect();
        let [border] = borders.as_slice() else {
            return Err("选框缺失或不唯一".into());
        };
        for blob in blobs
            .iter()
            .filter(|b| b.ink == Ink::Violet && nearby(b.rect))
        {
            let rect = blob.rect;
            if !rect
                .scale([172, 229])
                .is_some_and(|s| (s / scale - 1.).abs() < 0.05)
            {
                continue;
            }
            if !(0.11..0.29).contains(&blob.fill) {
                return Err("牌框被遮挡".into());
            }
            let id = matching::identify_card(frame, rect, &self.cards)?;
            if obs.cards.iter().any(|(key, _)| *key == id) {
                return Err("重复牌面".into());
            }
            if close(rect.center(), border.rect.center(), 3) {
                obs.selected = Some(id)
            }
            obs.cards.push((id, rect));
        }
        obs.cards.sort_by_key(|(_, r)| r.x);
        if obs.cards.len() != usize::from(4 - obs.turn) || obs.selected.is_none() {
            return Err("可见牌数或选中牌与当前回合不符".into());
        }
        Ok(())
    }
}

pub fn roles(dir: &Path) -> Result<Vec<(u32, String)>, String> {
    Ok(Library::load(dir)?
        .roles
        .into_iter()
        .map(|(id, r)| (id, r.name))
        .collect())
}

#[derive(Debug, PartialEq, Eq, Clone)]
struct Observation {
    page: Page,
    turn: u8,
    anchor: Rect,
    portrait: Option<Rect>,
    stripped: Option<bool>,
    cards: Vec<(u32, Rect)>,
    selected: Option<u32>,
    feedback: Option<u32>,
}

fn close(a: [i32; 2], b: [i32; 2], margin: i32) -> bool {
    (a[0] - b[0]).abs() <= margin && (a[1] - b[1]).abs() <= margin
}

impl Observation {
    fn new(p: &Profile, anchor: Rect) -> Self {
        Self {
            page: p.kind,
            turn: p.turn,
            anchor,
            portrait: None,
            stripped: None,
            cards: Vec::new(),
            selected: None,
            feedback: p.card,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Event {
    frame: usize,
    page: Page,
    turn: u8,
    card: Option<u32>,
    action: &'static str,
    // Both points originate in independently segmented visual components.
    card_center: Option<[i32; 2]>,
    target: Option<[i32; 2]>,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub role: u32,
    pub name: String,
    pub events: Vec<Event>,
    pub hits: Vec<u32>,
    pub status: String,
    pub stopped: bool,
}

impl Report {
    pub fn summary(&self) -> String {
        let cards = self
            .hits
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join("、");
        let detail = if cards.is_empty() {
            String::new()
        } else {
            format!(" · 命中 {cards}")
        };
        format!("离线回放 · {}{} · {}", self.name, detail, self.status)
    }
}

#[derive(Default)]
struct Session {
    confirmed: Option<u32>,
    picking: Option<u32>,
    last: Option<Observation>,
}

impl Session {
    fn advance(
        &mut self,
        plan: &Plan,
        role: &Role,
        obs: Observation,
        frame: usize,
        report: &mut Report,
    ) -> Result<bool, String> {
        if self.last.as_ref().is_some_and(|o| {
            o.page == obs.page
                && o.turn == obs.turn
                && o.cards
                    .iter()
                    .map(|v| v.0)
                    .eq(obs.cards.iter().map(|v| v.0))
                && o.selected == obs.selected
        }) {
            return Ok(false);
        }
        if self.last.is_some()
            && !matches!(obs.page, Page::Round | Page::Feedback | Page::Settlement)
            && !(report.hits.len() == 3 && matches!(obs.page, Page::Room | Page::Accelerate))
        {
            return Err("本局尚未完成，页面发生变化".into());
        }
        let mut event = Event {
            frame,
            page: obs.page,
            turn: obs.turn,
            action: "observe",
            card: None,
            card_center: None,
            target: None,
        };
        let mut done = true;
        match obs.page {
            Page::Accelerate => {
                report.status = if report.hits.len() == 3 {
                    "三卡已命中，已停止加速。造型奖励待核实"
                } else {
                    "识别到加速培欲，已停止。未证明造型解锁"
                }
                .into()
            }
            Page::Roster => {
                event.card_center = obs.portrait.map(Rect::center);
                report.status = match (obs.stripped, role.likes) {
                    (Some(true), _) => "已穿脱衣造型，跳过",
                    (_, None) => "无可靠三卡喜好，跳过",
                    (None, _) => "着装存在歧义，停止",
                    _ => "当前穿衣，造型所有权未知，禁止开局",
                }
                .into();
            }
            Page::Detail | Page::Prompt | Page::List => {
                report.status = "已核对角色，缺少脱衣造型锁定证据，停止".into()
            }
            Page::Room => {
                report.status = if report.hits.len() == 3 {
                    "三卡已命中，仍显示抽牌，停止且不重开。奖励待核实"
                } else {
                    "已识别抽牌按钮，不开局、不消耗 PLAY"
                }
                .into()
            }
            Page::Round => {
                if !plan.rounds {
                    return Err("请明确选择已开局回放".into());
                }
                if self.confirmed.is_some() || usize::from(obs.turn) != report.hits.len() + 1 {
                    return Err("缺少上轮命中反馈或回合跳号".into());
                }
                let likes = role.likes.ok_or("角色喜好未收录")?;
                let valid = |id: &u32| likes.contains(id) && !report.hits.contains(id);
                let id = self
                    .picking
                    .or_else(|| obs.selected.filter(valid))
                    .or_else(|| obs.cards.iter().map(|(id, _)| *id).find(valid))
                    .ok_or("未识别到本局尚未使用的正确卡")?;
                let &(_, rect) = obs
                    .cards
                    .iter()
                    .find(|(key, _)| *key == id)
                    .ok_or("待选卡已变化")?;
                event.card = Some(id);
                event.card_center = Some(rect.center());
                if obs.selected == Some(id) {
                    self.picking = None;
                    self.confirmed = Some(id);
                    event.action = "confirm";
                    event.target = Some(obs.anchor.center());
                    report.status = "已模拟确认，等待对应反馈".into();
                } else {
                    if self.picking.is_some() {
                        return Err("目标卡选中状态未确认".into());
                    }
                    self.picking = Some(id);
                    event.action = "select";
                    event.target = Some(rect.center());
                    report.status = "已模拟选牌，等待新截图确认选框".into();
                }
                done = false;
            }
            Page::Feedback => {
                let id = self.confirmed.take().ok_or("缺少已确认的牌")?;
                if obs.feedback != Some(id) || usize::from(obs.turn) != report.hits.len() + 1 {
                    return Err("反馈与已确认的卡牌或回合不符".into());
                }
                report.hits.push(id);
                event.card = Some(id);
                event.action = "hit";
                report.status = if report.hits.len() == 3 {
                    "三张不同卡已命中，结算待核实"
                } else {
                    "已核实命中，等待下一回合"
                }
                .into();
                done = false;
            }
            Page::Settlement => {
                if report.hits.len() != 3 {
                    return Err("未核实本局三次命中，不能认定完成".into());
                }
                report.status = "三卡全对，已识别小游戏结算。脱衣奖励待核实".into();
            }
        }
        report.events.push(event);
        self.last = Some(obs);
        Ok(done)
    }
}

/// Feed PNGs in capture order. Never create an extra observation internally.
/// An incomplete pair, an unknown page, or an out-of-order result ends replay.
pub fn play(dir: &Path, plan: &Plan) -> Result<Report, String> {
    if plan.role == 0 {
        return Err("请先选择角色".into());
    }
    if !(2..=128).contains(&plan.frames.len()) {
        return Err("需要 2 至 128 帧截图".into());
    }
    let library = Library::load(dir)?;
    let role = library.roles.get(&plan.role).ok_or("所选角色不在本地库")?;
    let mut report = Report {
        role: plan.role,
        name: role.name.clone(),
        events: Vec::new(),
        hits: Vec::new(),
        status: String::new(),
        stopped: true,
    };
    let mut session = Session::default();
    let mut previous = None;
    let mut pending = false;
    for (i, file) in plan.frames.iter().enumerate() {
        let step = || -> Result<_, String> {
            if !file
                .components()
                .all(|p| matches!(p, std::path::Component::Normal(_)))
                || !file
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("png"))
            {
                return Err("只允许清单目录内的 PNG".into());
            }
            let frame = decode(&read(&dir.join(file), 32 * 1024 * 1024)?)?;
            Ok((
                frame.width,
                frame.height,
                library.inspect(&frame, plan.role)?,
            ))
        };
        let current = match step() {
            Ok(v) => v,
            Err(reason) => {
                report.status = format!("第 {} 帧停止，{reason}", i + 1);
                return Ok(report);
            }
        };
        if pending
            && previous
                .as_ref()
                .is_some_and(|last: &(u32, u32, Observation)| {
                    last.2.page != current.2.page || last.2.turn != current.2.turn
                })
        {
            report.status = format!("第 {} 帧停止，上一页面未稳定", i + 1);
            return Ok(report);
        }
        if previous.as_ref() != Some(&current) {
            previous = Some(current);
            pending = true;
            continue;
        }
        if !pending {
            continue;
        }
        pending = false;
        match session.advance(plan, role, current.2, i + 1, &mut report) {
            Ok(true) => {
                report.stopped = false;
                return Ok(report);
            }
            Ok(false) => {}
            Err(reason) => {
                report.status = format!("第 {} 帧停止，{reason}", i + 1);
                return Ok(report);
            }
        }
    }
    if pending {
        report.status = "末帧尚未稳定，停止".into()
    }
    Ok(report)
}

/// Run before creating the desktop, probing ADB or starting update checks.
pub fn command(args: &[std::ffi::OsString]) -> Result<(), String> {
    use std::io::Write;
    let [input, output] = args else {
        return Err("请提供回放清单和新的报告路径".into());
    };
    let path = Path::new(input);
    let plan = load_plan(path)?;
    let report = play(path.parent().ok_or("缺少清单目录")?, &plan)?;
    let json = serde_json::to_vec_pretty(&report).map_err(|_| "报告编码失败")?;
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)
        .and_then(|mut f| f.write_all(&json))
        .map_err(|_| "无法新建回放报告")?;
    if report.stopped {
        return Err(report.status);
    }
    Ok(())
}
