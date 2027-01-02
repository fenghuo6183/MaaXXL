//! Navigation is limited to labelled inventory entries, the hanger, previews
//! and verified back controls. There is deliberately no action-button target.
use super::{vision::*, Entry};
use crate::adb::{Adb, Device, Frame, Transport};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Outfits,
    Items,
    Current,
}
#[derive(Debug)]
pub enum Progress {
    Status(String),
    Found(Entry),
}

type Point = (u32, u32);
struct Walk<'a, T> {
    adb: &'a Adb<T>,
    device: &'a Device,
    reader: Reader,
    stop: Arc<AtomicBool>,
    events: Sender<Progress>,
}

impl<T: Transport> Walk<'_, T> {
    fn check(&self) -> Result<(), String> {
        if self.stop.load(Ordering::Acquire) {
            Err("已停止，保留本次已识别的条目。".into())
        } else {
            Ok(())
        }
    }
    fn send(&self, event: Progress) -> Result<(), String> {
        self.events
            .send(event)
            .map_err(|_| "结果窗口已关闭。".to_owned())
    }
    fn frame(&self) -> Result<Frame, String> {
        self.check()?;
        self.adb.check(self.device)?;
        let f = self.adb.raw_screencap(self.device)?;
        validate(&f)?;
        self.check()?;
        Ok(f)
    }
    fn stable(&self, prior: &Frame, page: Page, areas: &[Area]) -> Result<Frame, String> {
        thread::sleep(Duration::from_millis(150));
        let next = self.frame()?;
        if self.reader.page(&next)? != page || !areas.iter().all(|a| similar(prior, &next, *a)) {
            return Err("页面或选中项已变化，已停止。请等画面稳定后再试。".into());
        }
        Ok(next)
    }
    fn navigate(
        &self,
        prior: &Frame,
        page: Page,
        hit: Point,
        expect: Page,
    ) -> Result<Frame, String> {
        let (x, y) = hit;
        let area = [
            x.saturating_sub(36),
            y.saturating_sub(32),
            (x + 36).min(1080),
            (y + 32).min(1920),
        ];
        let next = self.stable(prior, page, &[area])?;
        self.check()?;
        self.adb
            .tap(self.device, x * next.width / 1080, y * next.height / 1920)?;
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            thread::sleep(Duration::from_millis(450));
            let f = self.frame()?;
            if self.reader.page(&f)? == expect && (page != expect || !similar(prior, &f, SELECTED))
            {
                thread::sleep(Duration::from_millis(300));
                let ready = self.frame()?;
                if self.reader.page(&ready)? == expect {
                    return Ok(ready);
                }
            }
            if Instant::now() > end {
                return Err("未确认目标页面，已停止，请检查遮挡或弹窗。".into());
            }
        }
    }
    fn leave(&self, f: &Frame, page: Page, to: Page) -> Result<Frame, String> {
        self.navigate(f, page, back(f).ok_or("未找到返回图标，已停止。")?, to)
    }
    fn read(&self, f: &Frame, page: Page, partner: &str) -> Result<Entry, String> {
        let areas = match page {
            Page::Item => [HELD, ITEM_NAME],
            Page::Wardrobe => [ACTION, SELECTED],
            _ => return Err("请先选中背包道具，或在衣柜里选中带有伙伴名的造型。".into()),
        };
        let a = self.reader.entry(f, page, partner)?;
        let other = self.stable(f, page, &areas)?;
        if self.reader.entry(&other, page, partner)? != a {
            return Err("两次识别不一致，未记录该项。".into());
        }
        Ok(a)
    }
    fn bag(&self, mut f: Frame) -> Result<String, String> {
        let grid = [0, 207, 1020, 1643];
        let mut hits = self
            .reader
            .labels(&f, grid, false, 10)?
            .into_iter()
            .filter_map(|l| {
                let (x, y) = l.center;
                let count = parse_count(&l.text)?;
                if !(348..=1610).contains(&y) || !(0..6).any(|c| x.abs_diff(137 + c * 161) <= 16) {
                    return None;
                }
                Some((x, y, count))
            })
            .collect::<Vec<_>>();
        // A floating number in an icon does not form a row of quantity labels.
        hits.sort_by_key(|&(x, y, _)| (y, x));
        let mut rows: Vec<Vec<_>> = Vec::new();
        for hit in hits {
            if rows.last().is_none_or(|row| {
                let first: &(u32, u32, u64) = &row[0];
                hit.1.abs_diff(first.1) > 5
            }) {
                rows.push(Vec::new());
            }
            rows.last_mut().unwrap().push(hit);
        }
        let mut targets = Vec::new();
        for mut row in rows {
            if row.len() < 2 && !targets.is_empty() && row[0].0.abs_diff(137) > 16 {
                continue;
            }
            row.sort_by_key(|t| t.0);
            if row.windows(2).any(|p| p[1].0 - p[0].0 < 115) {
                continue;
            }
            targets.extend(row);
        }
        if targets.is_empty() {
            return Err("未找到完整道具行，请打开背包并让列表停稳。".into());
        }
        for (i, &(x, y, n)) in targets.iter().enumerate() {
            self.send(Progress::Status(format!(
                "正在核对道具 {} / {}",
                i + 1,
                targets.len()
            )))?;
            let detail = self.navigate(&f, Page::Bag, (x, y - 58), Page::Item)?;
            let entry = self.read(&detail, Page::Item, "")?;
            if !matches!(entry,Entry::Item{count,..} if count==n) {
                return Err("详情持有数与格子数量不一致，未记录该项。".into());
            }
            self.send(Progress::Found(entry))?;
            // The dimmed BAG heading dismisses the read-only overlay.
            let title = self
                .reader
                .labels(&detail, HEADER, false, 10)?
                .into_iter()
                .find(|l| l.text == "背包")
                .ok_or("无法确认背包标题。")?;
            let list = self.navigate(&detail, Page::Item, title.center, Page::Bag)?;
            if !similar(&f, &list, grid) {
                return Err("背包列表发生变化，已停止。".into());
            }
            f = list;
        }
        Ok(format!(
            "本屏已核对 {} 个道具。可手动翻页后继续。",
            targets.len()
        ))
    }

    fn wardrobe(&self, card: &Frame) -> Result<Frame, String> {
        let name = self
            .reader
            .single(card, PARTNER, true, 10)?
            .ok_or("伙伴姓名不清晰，已停止。")?
            .text;
        let hit = hanger(card).ok_or("未找到角色卡右上角的衣架。")?;
        self.send(Progress::Status(format!("正在查看 {name} 的时装")))?;
        let mut f = self.navigate(card, Page::Character, hit, Page::Wardrobe)?;
        let mut seen = Vec::new();
        let mut direction = NEXT;
        let mut started_at_initial = false;
        for _ in 0..24 {
            let entry = self.read(&f, Page::Wardrobe, &name)?;
            let Entry::Outfit { name: outfit, .. } = &entry else {
                unreachable!()
            };
            if seen.is_empty() {
                started_at_initial = outfit == "初始造型";
            }
            if !seen.contains(outfit) {
                seen.push(outfit.clone());
                self.send(Progress::Found(entry))?;
            }
            let mut label = self.reader.single(&f, direction, true, 10)?;
            if label.is_none() && direction == NEXT && !started_at_initial {
                direction = PREV;
                label = self.reader.single(&f, direction, true, 10)?;
            }
            let Some(label) = label else {
                return self.leave(&f, Page::Wardrobe, Page::Character);
            };
            // Only thumbnail captions can advance the selection. The bottom
            // control (including a yellow unlock button) is never tapped.
            if label.center.1 >= 1740 || !matches!(label.center.0,285..=444|638..=796) {
                return Err("相邻造型位置不可靠，已停止。".into());
            }
            f = self.navigate(&f, Page::Wardrobe, label.center, Page::Wardrobe)?;
        }
        Err("造型切换次数已达上限，已停止。".into())
    }

    fn roster(&self, mut f: Frame) -> Result<String, String> {
        let hits = cards(&f);
        if hits.is_empty() {
            return Err("未能确认完整伙伴卡，请打开伙伴列表并让列表停稳。".into());
        }
        for (i, &(x, y)) in hits.iter().enumerate() {
            self.send(Progress::Status(format!(
                "正在核对伙伴 {} / {}",
                i + 1,
                hits.len()
            )))?;
            let card = self.navigate(&f, Page::Roster, (x, y), Page::Character)?;
            let card = self.wardrobe(&card)?;
            let list = self.leave(&card, Page::Character, Page::Roster)?;
            if !similar(&f, &list, [35, 315, 1010, 1750]) {
                return Err("伙伴顺序或位置已变化，已停止。".into());
            }
            f = list;
        }
        Ok(format!(
            "本屏已查看 {} 位伙伴。可手动翻页后继续。",
            hits.len()
        ))
    }
}

pub fn scan<T: Transport>(
    adb: &Adb<T>,
    device: &Device,
    mode: Mode,
    stop: Arc<AtomicBool>,
    events: Sender<Progress>,
) -> Result<String, String> {
    let walk = Walk {
        adb,
        device,
        reader: Reader::new()?,
        stop,
        events,
    };
    let mut f = walk.frame()?;
    let mut page = walk.reader.page(&f)?;
    if mode != Mode::Current && page == Page::Lobby {
        let (area, word, to) = if mode == Mode::Items {
            ([12, 741, 123, 862], "背包", Page::Bag)
        } else {
            ([175, 1410, 954, 1850], "MATES", Page::Roster)
        };
        let hit = walk
            .reader
            .labels(&f, area, false, 10)?
            .into_iter()
            .find(|l| l.text == word)
            .ok_or("未识别到大厅入口，请展开侧栏或手动打开对应列表。")?;
        f = walk.navigate(&f, page, hit.center, to)?;
        page = to;
    }
    match (mode, page) {
        (Mode::Current, _) | (Mode::Items, Page::Item) | (Mode::Outfits, Page::Wardrobe) => {
            walk.send(Progress::Found(walk.read(&f, page, "")?))?;
            Ok("当前项已核对。选择下一项后可再次读取。".into())
        }
        (Mode::Items, Page::Bag) => walk.bag(f),
        (Mode::Outfits, Page::Roster) => walk.roster(f),
        (Mode::Outfits, Page::Character) => {
            walk.wardrobe(&f)?;
            Ok("已读取当前伙伴可识别的造型。".into())
        }
        (Mode::Items, _) => Err("请先在游戏里打开背包，或在大厅展开左侧菜单。".into()),
        (Mode::Outfits, _) => Err("请先进入大厅、伙伴列表或角色卡。".into()),
    }
}
