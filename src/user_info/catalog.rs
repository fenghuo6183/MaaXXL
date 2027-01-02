//! A profile is a set of dated observations. Missing values are never negative evidence.
use super::{Ownership, ScanOptions};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Category {
    Consumable,
    Material,
    Fragment,
}
impl Category {
    pub fn label(self) -> &'static str {
        match self {
            Self::Consumable => "消耗品",
            Self::Material => "素材",
            Self::Fragment => "伙伴碎片",
        }
    }
    pub fn index(self) -> usize {
        match self {
            Self::Consumable => 0,
            Self::Material => 1,
            Self::Fragment => 2,
        }
    }
}
#[derive(Default, Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RuneInfo {
    pub unlocked: u16,
    pub total: u16,
    pub nodes: Vec<String>,
    pub next: Vec<(String, u64)>,
}
#[derive(Default, Debug, Clone, Serialize, Deserialize)]
pub struct Fact<T> {
    pub value: Option<T>,
    pub at: u64,
    pub stale: bool,
}
impl<T: PartialEq + Clone> Fact<T> {
    pub fn current(&self) -> Option<&T> {
        self.value.as_ref().filter(|_| !self.stale)
    }
    fn observe(&mut self, value: Option<T>, at: u64) -> Option<(T, T)> {
        if self.at > at {
            return None;
        }
        let Some(v) = value else {
            self.stale = true;
            return None;
        };
        self.at = at;
        self.stale = false;
        self.value
            .replace(v.clone())
            .filter(|old| old != &v)
            .map(|old| (old, v))
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Dress {
    Unlocked,
    Pending,
    Unavailable,
    #[default]
    Unknown,
}
impl Dress {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Unlocked => "已脱衣",
            Self::Pending => "未脱衣 · 待解锁",
            Self::Unavailable => "未脱衣",
            Self::Unknown => "待核实",
        }
    }
}
#[derive(Default, Clone, Debug)]
pub struct Observation {
    pub name: String,
    pub owned: Option<bool>,
    pub stars: Option<u8>,
    pub level: Option<u16>,
    pub hearts: Option<u8>,
    pub skills: Option<[u16; 3]>,
    pub runes: Option<RuneInfo>,
    pub shards: Option<u64>,
    pub skill_cost: Option<Vec<(String, u64)>>,
    pub costumes: BTreeMap<String, Ownership>,
}
impl Observation {
    pub fn owned(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            owned: Some(true),
            ..Self::default()
        }
    }
}
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Partner {
    pub owned: Fact<bool>,
    pub stars: Fact<u8>,
    pub level: Fact<u16>,
    pub hearts: Fact<u8>,
    pub skills: Fact<[u16; 3]>,
    pub runes: Fact<RuneInfo>,
    pub shards: Fact<u64>,
    pub skill_cost: Fact<Vec<(String, u64)>>,
    pub costumes: BTreeMap<String, Fact<Ownership>>,
    pub display: Option<String>,
    pub wearing: Fact<String>,
}
impl Partner {
    pub fn outfit(&self) -> Dress {
        if self.owned.value != Some(true) {
            return Dress::Unknown;
        }
        match self
            .costumes
            .iter()
            .find(|(s, _)| is_dress(s))
            .and_then(|(_, v)| v.value)
        {
            Some(Ownership::Owned | Ownership::Wearing) => Dress::Unlocked,
            Some(Ownership::Pending) => Dress::Pending,
            Some(Ownership::Unavailable) => Dress::Unavailable,
            _ => Dress::Unknown,
        }
    }
    pub fn outfit_stale(&self) -> bool {
        self.costumes.iter().any(|(n, f)| is_dress(n) && f.stale)
    }
    pub fn can_display(&self, name: &str) -> bool {
        self.owned.value == Some(true)
            && self
                .costumes
                .get(name)
                .is_some_and(|s| matches!(s.value, Some(Ownership::Wearing | Ownership::Owned)))
    }
    pub fn shown(&self) -> Option<&str> {
        self.display
            .as_deref()
            .filter(|s| self.can_display(s))
            .or(self.wearing.value.as_deref())
    }
    pub fn has_update_gap(&self) -> bool {
        self.owned.stale
            || self.stars.stale
            || self.level.stale
            || self.hearts.stale
            || self.skills.stale
            || self.runes.stale
            || self.outfit_stale()
    }
}
fn is_dress(name: &str) -> bool {
    name == "脱衣" || name.ends_with("·脱衣")
}
#[derive(Default, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub count: Fact<u64>,
    pub category: Option<Category>,
    pub partner: Option<String>,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct Change {
    pub at: u64,
    pub name: String,
    pub change: String,
}
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Book {
    pub partners: BTreeMap<String, Partner>,
    pub items: BTreeMap<String, Item>,
    pub history: Vec<Change>,
    pub resources: BTreeMap<String, Fact<u64>>,
}
fn fmt_costs(costs: &[(String, u64)]) -> String {
    costs
        .iter()
        .map(|(s, n)| format!("{s} ×{n}"))
        .collect::<Vec<_>>()
        .join("、")
}
impl Book {
    pub fn record(&mut self, p: Observation, options: &ScanOptions, at: u64) {
        if !options.roles
            || p.name.trim().is_empty()
            || (options.only && !options.names.contains(&p.name))
        {
            return;
        }
        let new = !self.partners.contains_key(&p.name);
        let hero = self.partners.entry(p.name.clone()).or_default();
        if new && p.owned.is_some() {
            self.history.push(Change {
                at,
                name: p.name.clone(),
                change: "首次记录伙伴".into(),
            });
        }
        let mut add = |change: String| {
            self.history.push(Change {
                at,
                name: p.name.clone(),
                change,
            })
        };
        macro_rules! field {
            ($field:ident,$val:expr,$label:expr,$show:expr) => {
                if let Some((a, b)) = hero.$field.observe($val, at) {
                    let show = $show;
                    add(format!("{}  {} → {}", $label, show(a), show(b)));
                }
            };
            ($field:ident,$val:expr,$label:expr) => {
                if let Some((a, b)) = hero.$field.observe($val, at) {
                    add(format!("{}  {a} → {b}", $label));
                }
            };
        }
        field!(owned, p.owned, "伙伴", |owned: bool| if owned {
            "已解锁"
        } else {
            "未解锁"
        });
        field!(stars, p.stars.filter(|v| (1..=5).contains(v)), "星级");
        if p.shards.is_some() {
            field!(shards, p.shards.filter(|n| *n > 0), "所需碎片");
        }
        if p.owned != Some(true) {
            return;
        }
        field!(level, p.level.filter(|v| *v > 0), "等级");
        field!(hearts, p.hearts.filter(|v| *v <= 3), "契合度");
        if options.skills {
            field!(
                skills,
                p.skills,
                "普攻 / 必杀 / 被动",
                |v: [u16; 3]| format!("{} / {} / {}", v[0], v[1], v[2])
            );
            field!(skill_cost, p.skill_cost, "技能材料", |v: Vec<(
                String,
                u64
            )>| {
                fmt_costs(&v)
            });
        }
        if options.runes {
            field!(
                runes,
                p.runes.filter(|r| r.total > 0 && r.unlocked <= r.total),
                "符文",
                |v: RuneInfo| format!(
                    "{}/{} {} {}",
                    v.unlocked,
                    v.total,
                    v.nodes.join("、"),
                    fmt_costs(&v.next)
                )
            );
        }
        let wearing = p
            .costumes
            .iter()
            .find(|(_, s)| **s == Ownership::Wearing)
            .map(|(n, _)| n.clone());
        field!(wearing, wearing, "游戏穿戴");
        for (name, fact) in &mut hero.costumes {
            if !p.costumes.contains_key(name) {
                fact.stale = true;
            }
        }
        for (name, value) in p.costumes {
            let entry = hero.costumes.entry(name.clone()).or_default();
            if let Some((a, b)) = entry.observe((value != Ownership::Unknown).then_some(value), at)
            {
                add(format!("{name}  {} → {}", a.label(), b.label()));
            }
        }
    }
    pub fn item(&mut self, name: &str, count: u64, category: Option<Category>, at: u64) {
        if name.trim().is_empty() {
            return;
        }
        let new = !self.items.contains_key(name);
        let entry = self.items.entry(name.to_owned()).or_default();
        if let Some(kind) = category {
            entry.category = Some(kind);
            entry.partner = if kind == Category::Fragment {
                shard_name(name).map(str::to_owned)
            } else {
                None
            };
        }
        let old = entry.count.observe(Some(count), at);
        if new || old.is_some() {
            self.history.push(Change {
                at,
                name: name.to_owned(),
                change: old.map_or_else(
                    || format!("首次记录 ×{count}"),
                    |(a, b)| format!("数量  {a} → {b}"),
                ),
            });
        }
    }
    pub fn fragment(&self, name: &str) -> Option<(&str, &Item)> {
        self.items
            .iter()
            .find(|(_, v)| {
                v.category == Some(Category::Fragment) && v.partner.as_deref() == Some(name)
            })
            .map(|(s, v)| (s.as_str(), v))
    }
    fn material_hint(&self, costs: &[(String, u64)], label: &str) -> Option<String> {
        if costs.is_empty() {
            return None;
        }
        let mut need = BTreeMap::<&str, u64>::new();
        for (name, n) in costs {
            if *n == 0 {
                return None;
            }
            let amount = need.entry(name).or_default();
            *amount = amount.checked_add(*n)?;
        }
        let mut missing = vec![];
        for (name, n) in need {
            let have = *self.items.get(name)?.count.current()?;
            if have < n {
                missing.push(format!("{name} 还差 {}", n - have));
            }
        }
        Some(if missing.is_empty() {
            format!("可{label}（材料满足）")
        } else {
            format!("{label} · {}", missing.join("、"))
        })
    }
    pub fn hints(&self, name: &str) -> String {
        let Some(hero) = self.partners.get(name) else {
            return "伙伴资料待核实".into();
        };
        let mut hints = Vec::new();
        if let (Some(owned), Some(n), Some((_, shards))) = (
            hero.owned.current(),
            hero.shards.current(),
            self.fragment(name),
        ) {
            if let Some(have) = shards.count.current() {
                let action = if *owned { "升星" } else { "合成" };
                if *n > 0 && (!*owned || hero.stars.current().is_some_and(|v| *v < 5)) {
                    hints.push(if have >= n {
                        format!("可{action} · 碎片 {have}/{n}")
                    } else {
                        format!("{action} · 碎片 {have}/{n}，还差 {}", n - have)
                    });
                }
            }
        }
        if hero.owned.current() == Some(&true) {
            if hero.outfit() == Dress::Pending && !hero.outfit_stale() {
                hints.push("脱衣造型已获得，待解锁".to_owned());
            }
            if let Some(r) = hero.runes.current().filter(|r| r.unlocked < r.total) {
                if let Some(h) = self.material_hint(&r.next, "解锁符文") {
                    hints.push(h);
                }
            }
            if let Some(costs) = hero
                .skill_cost
                .current()
                .filter(|_| hero.skills.current().is_some())
            {
                if let Some(h) = self.material_hint(costs, "升级技能") {
                    hints.push(h);
                }
            }
        }
        if hints.is_empty() {
            "暂无可确认的养成提示".into()
        } else {
            hints.join("\r\n")
        }
    }
}
pub fn shard_name(s: &str) -> Option<&str> {
    s.strip_suffix("碎片")
        .or_else(|| s.strip_prefix("伙伴碎片·"))
        .map(|v| v.trim_matches(['·', ' ', '的', '「', '」']))
        .filter(|s| !s.is_empty() && *s != "伙伴")
}
impl ScanOptions {
    pub fn add_partners(&mut self, names: &[String]) -> bool {
        if (self.roles && !self.only) || names.is_empty() {
            return false;
        }
        let mut changed = !self.roles;
        self.roles = true;
        self.only = true;
        for n in names {
            if !n.trim().is_empty() && !self.names.contains(n) {
                self.names.push(n.clone());
                changed = true;
            }
        }
        changed
    }
}

/// Account keys come from a confirmed local profile, never from the selected gallery tab.
#[derive(Default, Debug, Serialize, Deserialize)]
pub struct Library {
    pub accounts: BTreeMap<String, Account>,
}
#[derive(Default, Debug, Serialize, Deserialize)]
pub struct Account {
    pub label: String,
    pub book: Book,
}
impl Library {
    pub fn profile(&mut self, key: Option<&str>, label: &str) -> Option<&mut Book> {
        let id = key.filter(|s| !s.trim().is_empty())?;
        let account = self.accounts.entry(id.to_owned()).or_default();
        account.label = label.to_owned();
        Some(&mut account.book)
    }
}
