//! Per-selection inventory. A wardrobe preview is never evidence of ownership.
pub mod catalog;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Ownership {
    Wearing,
    Owned,
    Pending,
    Unavailable,
    #[default]
    Unknown,
}

impl Ownership {
    pub fn label(self) -> &'static str {
        match self {
            Self::Wearing => "已解锁 · 着装中",
            Self::Owned => "已解锁 · 未穿戴",
            Self::Pending => "已获得 · 待解锁",
            Self::Unavailable => "未获得",
            Self::Unknown => "待核实",
        }
    }
}

/// Read only the action on the currently selected outfit. A disabled or
/// unreadable unlock button cannot establish that the item has been earned.
pub fn classify_outfit(action: &str, highlighted: bool) -> Ownership {
    match (action, highlighted) {
        ("着装中" | "已穿戴", false) => Ownership::Wearing,
        ("着装" | "穿戴" | "换装", true) => Ownership::Owned,
        ("解锁", true) => Ownership::Pending,
        ("培欲获得" | "培育获得" | "市集获得" | "公会市集获得" | "活动获得", false) => {
            Ownership::Unavailable
        }
        _ => Ownership::Unknown,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    Item {
        name: String,
        count: u64,
    },
    Outfit {
        partner: String,
        name: String,
        state: Ownership,
        action: String,
    },
}

impl Entry {
    pub fn same_selection(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Item { name: a, .. }, Self::Item { name: b, .. }) => a == b,
            (
                Self::Outfit {
                    partner: a,
                    name: x,
                    ..
                },
                Self::Outfit {
                    partner: b,
                    name: y,
                    ..
                },
            ) => a == b && x == y,
            _ => false,
        }
    }

    pub fn display(&self) -> String {
        match self {
            Self::Item { name, count } => format!("道具    {name}    × {count}"),
            Self::Outfit {
                partner,
                name,
                state,
                action,
            } => {
                let prefix = if partner.is_empty() || name.starts_with(partner) {
                    String::new()
                } else {
                    format!("{partner} · ")
                };
                format!(
                    "外观    {prefix}{name}    {}    （{action}）",
                    state.label()
                )
            }
        }
    }
}

#[cfg(windows)]
mod scan;
#[cfg(windows)]
pub(crate) mod vision;
#[cfg(windows)]
pub use scan::{scan, Mode, Progress};
#[cfg(windows)]
pub use vision::read_selection;
/// A queue entry owns this snapshot, even when the editor switches to another entry.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ScanOptions {
    pub name: String,
    pub roles: bool,
    pub bag: bool,
    pub only: bool,
    pub names: Vec<String>,
    pub skills: bool,
    pub runes: bool,
    pub categories: [bool; 3],
}
impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            name: String::new(),
            roles: true,
            bag: true,
            only: false,
            names: vec![],
            skills: false,
            runes: false,
            categories: [true; 3],
        }
    }
}
impl ScanOptions {
    pub fn title(&self, number: usize) -> String {
        if !self.name.trim().is_empty() {
            self.name.clone()
        } else if number == 1 {
            "更新数据".into()
        } else {
            format!("更新数据 {number}")
        }
    }
    pub fn valid(&self) -> bool {
        (self.roles || self.bag)
            && (!self.roles || !self.only || !self.names.is_empty())
            && (!self.bag || self.categories.contains(&true))
    }
    pub fn note(&self) -> String {
        let mut parts = Vec::new();
        if self.roles {
            let who = if self.only {
                if self.names.is_empty() {
                    "请在高级设置中指定伙伴".into()
                } else {
                    self.names.join("、")
                }
            } else {
                "全部伙伴".into()
            };
            parts.push(format!(
                "伙伴识别 · {who}\r\n基础资料、脱衣状态{}{}",
                if self.skills {
                    "、技能等级（普攻、必杀、被动）"
                } else {
                    ""
                },
                if self.runes { "、符文进度" } else { "" }
            ));
        }
        if self.bag {
            let labels = self
                .categories
                .iter()
                .zip(["消耗品", "素材", "伙伴碎片"])
                .filter_map(|(on, s)| on.then_some(s))
                .collect::<Vec<_>>();
            parts.push(format!(
                "背包识别 · {}",
                if labels.is_empty() {
                    "请至少选择一类道具".into()
                } else {
                    labels.join("、")
                }
            ));
        }
        if parts.is_empty() {
            parts.push("请至少勾选一项识别。".into());
        }
        parts.push(
            "从大厅开始。识别结果在“工具”中查看。仅提示养成条件，不升级、不解锁、不消耗道具。"
                .into(),
        );
        parts.join("\r\n\r\n")
    }
}
