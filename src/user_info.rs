//! Per-selection inventory. A wardrobe preview is never evidence of ownership.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ownership {
    Wearing,
    Owned,
    Pending,
    Unavailable,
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
