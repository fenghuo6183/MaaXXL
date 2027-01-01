//! Local guild practice. No device, saved game, or task queue is involved.
pub const NAMES: [&str; 3] = ["松风社", "星灯塔", "潮汐港"];
const BONUS: u32 = 20;
const REWARDS: [u32; 3] = [120, 80, 60];
const ROSTERS: [&str; 3] = [
    "Lv.12  ·  26/30 人",
    "Lv.9  ·  18/30 人",
    "Lv.7  ·  22/30 人",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Daily {
    New,
    Signed,
    Claimed,
}

impl Daily {
    fn status(self) -> &'static str {
        match self {
            Self::New => "待签到",
            Self::Signed => "待领取",
            Self::Claimed => "已领取",
        }
    }
}

/// A practice round lasts until reset or application exit.
pub struct Simulation {
    selected: Option<usize>,
    daily: [Daily; NAMES.len()],
    earned: [u32; NAMES.len()],
}

impl Default for Simulation {
    fn default() -> Self {
        Self {
            selected: None,
            daily: [Daily::New, Daily::Signed, Daily::Claimed],
            earned: [0; NAMES.len()],
        }
    }
}

impl Simulation {
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub fn coins(&self) -> u32 {
        self.earned.iter().sum()
    }

    fn visit(&mut self, index: usize) -> bool {
        self.selected = Some(index);
        if self.daily[index] == Daily::New {
            self.daily[index] = Daily::Signed;
            self.earned[index] += BONUS;
            return true;
        }
        false
    }

    pub fn enter(&mut self, index: usize) -> Option<String> {
        let name = NAMES.get(index)?;
        let receipt = if self.visit(index) {
            format!("签到 +{BONUS} 模拟币，任务奖励待领取")
        } else if self.can_claim() {
            "今日已签到，任务奖励待领取".to_owned()
        } else {
            "今日已签到，任务奖励已领取".to_owned()
        };
        Some(format!("进入{name}。{receipt}。"))
    }

    pub fn can_claim(&self) -> bool {
        self.selected
            .is_some_and(|i| self.daily[i] == Daily::Signed)
    }

    fn collect(&mut self) -> Option<u32> {
        let index = self.selected?;
        if !self.can_claim() {
            return None;
        }
        self.daily[index] = Daily::Claimed;
        self.earned[index] += REWARDS[index];
        Some(REWARDS[index])
    }

    pub fn claim(&mut self) -> Option<String> {
        let name = NAMES[self.selected?];
        let amount = self.collect()?;
        Some(format!(
            "{name}领取任务奖励 +{amount} 模拟币。本轮共 {} 模拟币。",
            self.coins()
        ))
    }

    /// Run the same visit and claim operations, counting only new actions.
    pub fn run_all(&mut self) -> (usize, usize, u32) {
        let before = self.coins();
        let (mut signs, mut claims) = (0, 0);
        for i in 0..NAMES.len() {
            signs += usize::from(self.visit(i));
            claims += usize::from(self.collect().is_some());
        }
        self.selected = None;
        (signs, claims, self.coins() - before)
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn details(&self) -> String {
        let title = format!("本轮收入    {} 模拟币", self.coins());
        let body = if let Some(i) = self.selected {
            let reward = if self.can_claim() {
                format!("奖励已达标，点击「一键领取」获得 {} 模拟币。", REWARDS[i])
            } else {
                "今日奖励已领取，切换公会不会重复发放。".to_owned()
            };
            format!(
                "{}  ·  {}\r\n\r\n每日签到    已签到\r\n公会任务    {}\r\n\r\n{reward}",
                NAMES[i],
                ROSTERS[i],
                self.daily[i].status()
            )
        } else {
            let mut list = String::new();
            for (i, name) in NAMES.iter().enumerate() {
                list.push_str(&format!(
                    "{name}      {}      +{} 模拟币\r\n",
                    self.daily[i].status(),
                    self.earned[i]
                ));
            }
            let help = if self.daily.iter().all(|state| *state == Daily::Claimed) {
                "三个公会均已完成。重置模拟可重新体验。"
            } else {
                "松风社今日尚未签到，进入即可模拟签到。"
            };
            format!("{list}\r\n{help}")
        };
        format!("{title}\r\n\r\n{body}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switching_guilds_preserves_rewards_and_cannot_pay_twice() {
        let mut demo = Simulation::default();
        assert_eq!(demo.selected(), None);
        assert!(!demo.can_claim());
        assert!(demo.claim().is_none());
        assert!(demo.enter(0).unwrap().contains("签到 +20"));
        assert!(demo.can_claim());
        assert!(demo.claim().unwrap().contains("+120"));
        assert!(demo.claim().is_none());
        assert!(!demo.enter(1).unwrap().contains("签到 +20"));
        assert!(demo.can_claim());
        demo.enter(0);
        assert!(!demo.can_claim());
        assert_eq!(demo.coins(), 140);
        assert!(demo.enter(99).is_none());
        assert_eq!(demo.selected(), Some(0));
        assert!(demo.enter(2).unwrap().contains("已领取"));
        assert!(demo.claim().is_none());
        assert_eq!(demo.coins(), 140);
    }

    #[test]
    fn full_run_uses_the_same_progress_as_manual_visits_and_can_restart() {
        let mut demo = Simulation::default();
        assert_eq!(demo.run_all(), (1, 2, 220));
        assert_eq!(demo.coins(), 220);
        assert_eq!(demo.run_all(), (0, 0, 0));
        let report = demo.details();
        for name in NAMES {
            assert!(report.contains(name));
        }
        assert_eq!(report.matches("已领取").count(), 3);
        for (name, earned) in [("松风社", 140), ("星灯塔", 80), ("潮汐港", 0)] {
            assert!(
                report
                    .lines()
                    .any(|line| line.starts_with(name)
                        && line.ends_with(&format!("+{earned} 模拟币")))
            );
        }
        demo.reset();
        assert_eq!(demo.coins(), 0);
        assert_eq!(demo.selected(), None);
        demo.enter(0);
        assert_eq!(demo.run_all(), (0, 2, 200));
        assert_eq!(demo.coins(), 220);
    }
}
