//! 培欲策略与离线识别。
//!
//! 本文件负责参数校验、每日一局的去重决策和三回合选卡策略。
//! 它不读取画面、不操作设备，也不持久化账号或游戏状态。

mod matching;
pub mod replay;
pub mod vision;

/// One of the three rooms shown in the cultivation list.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TargetRoom {
    Room1,
    Room2,
    Room3,
}

/// User-controlled cultivation options.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PetOptions {
    pub daily_round: bool,
    pub target_room: Option<TargetRoom>,
}

impl PetOptions {
    pub const fn settlement_only() -> Self {
        Self {
            daily_round: false,
            target_room: None,
        }
    }

    pub const fn daily_round(target_room: Option<TargetRoom>) -> Self {
        Self {
            daily_round: true,
            target_room,
        }
    }

    pub const fn validate(self) -> Result<(), PetPolicyError> {
        if self.daily_round && self.target_room.is_none() {
            Err(PetPolicyError::RoomRequired)
        } else {
            Ok(())
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PetPolicyError {
    RoomRequired,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DailyEligibility {
    Eligible,
    Completed,
    Uncertain,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DailyDrawDecision {
    Disabled,
    Start { room: TargetRoom },
    SkipCompleted,
    SkipUncertain,
}

/// Decide whether the optional daily round may start.
pub fn daily_draw_decision(
    options: PetOptions,
    eligibility: DailyEligibility,
) -> Result<DailyDrawDecision, PetPolicyError> {
    options.validate()?;
    if !options.daily_round {
        return Ok(DailyDrawDecision::Disabled);
    }
    let room = options
        .target_room
        .expect("validated daily-round options must have a room");
    Ok(match eligibility {
        DailyEligibility::Eligible => DailyDrawDecision::Start { room },
        DailyEligibility::Completed => DailyDrawDecision::SkipCompleted,
        DailyEligibility::Uncertain => DailyDrawDecision::SkipUncertain,
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CardKnowledge {
    Correct,
    Incorrect,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RoundResult {
    Hit,
    Miss,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CardChoice {
    pub index: usize,
    pub knowledge: CardKnowledge,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CardPolicyError {
    InvalidRound,
    MissingHistory,
    UnknownCard,
}

/// Choose one of three cards without treating an unknown card as a known result.
pub fn choose_card(
    round: u8,
    cards: [CardKnowledge; 3],
    history: &[RoundResult],
) -> Result<CardChoice, CardPolicyError> {
    if !(1..=3).contains(&round) {
        return Err(CardPolicyError::InvalidRound);
    }
    if round == 3 && history.len() != 2 {
        return Err(CardPolicyError::MissingHistory);
    }

    let both_previous_rounds_hit = history.iter().all(|result| *result == RoundResult::Hit);
    let preferred = if round < 3 || both_previous_rounds_hit {
        CardKnowledge::Correct
    } else {
        CardKnowledge::Incorrect
    };
    if let Some((index, knowledge)) = cards
        .iter()
        .copied()
        .enumerate()
        .find(|(_, knowledge)| *knowledge == preferred)
    {
        return Ok(CardChoice { index, knowledge });
    }

    let all_incorrect = cards
        .iter()
        .all(|knowledge| *knowledge == CardKnowledge::Incorrect);
    let all_correct = cards
        .iter()
        .all(|knowledge| *knowledge == CardKnowledge::Correct);
    if (round < 3 || both_previous_rounds_hit) && all_incorrect {
        return Ok(CardChoice {
            index: 0,
            knowledge: CardKnowledge::Incorrect,
        });
    }
    if round == 3 && !both_previous_rounds_hit && all_correct {
        return Ok(CardChoice {
            index: 0,
            knowledge: CardKnowledge::Correct,
        });
    }
    Err(CardPolicyError::UnknownCard)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settlement_only_does_not_require_a_room() {
        let options = PetOptions::settlement_only();
        assert_eq!(options.validate(), Ok(()));
        assert_eq!(
            daily_draw_decision(options, DailyEligibility::Eligible),
            Ok(DailyDrawDecision::Disabled)
        );
    }

    #[test]
    fn daily_round_requires_one_of_three_rooms() {
        let options = PetOptions::daily_round(None);
        assert_eq!(options.validate(), Err(PetPolicyError::RoomRequired));
        assert_eq!(
            PetOptions::daily_round(Some(TargetRoom::Room2)).validate(),
            Ok(())
        );
    }

    #[test]
    fn completed_or_uncertain_day_never_starts_another_round() {
        let options = PetOptions::daily_round(Some(TargetRoom::Room1));
        assert_eq!(
            daily_draw_decision(options, DailyEligibility::Completed),
            Ok(DailyDrawDecision::SkipCompleted)
        );
        assert_eq!(
            daily_draw_decision(options, DailyEligibility::Uncertain),
            Ok(DailyDrawDecision::SkipUncertain)
        );
    }

    #[test]
    fn first_two_rounds_choose_the_leftmost_correct_card() {
        let cards = [
            CardKnowledge::Incorrect,
            CardKnowledge::Correct,
            CardKnowledge::Correct,
        ];
        assert_eq!(
            choose_card(1, cards, &[]),
            Ok(CardChoice {
                index: 1,
                knowledge: CardKnowledge::Correct
            })
        );
        assert_eq!(
            choose_card(
                2,
                [
                    CardKnowledge::Correct,
                    CardKnowledge::Incorrect,
                    CardKnowledge::Correct
                ],
                &[]
            ),
            Ok(CardChoice {
                index: 0,
                knowledge: CardKnowledge::Correct
            })
        );
    }

    #[test]
    fn first_two_rounds_reject_unknown_when_no_correct_card_is_confirmed() {
        let cards = [
            CardKnowledge::Incorrect,
            CardKnowledge::Unknown,
            CardKnowledge::Incorrect,
        ];
        assert_eq!(
            choose_card(1, cards, &[]),
            Err(CardPolicyError::UnknownCard)
        );
    }

    #[test]
    fn third_round_prefers_wrong_card_after_any_previous_miss() {
        let cards = [
            CardKnowledge::Correct,
            CardKnowledge::Incorrect,
            CardKnowledge::Unknown,
        ];
        let history = [RoundResult::Hit, RoundResult::Miss];
        assert_eq!(
            choose_card(3, cards, &history),
            Ok(CardChoice {
                index: 1,
                knowledge: CardKnowledge::Incorrect
            })
        );
    }

    #[test]
    fn third_round_prefers_correct_card_when_both_previous_rounds_hit() {
        let cards = [
            CardKnowledge::Incorrect,
            CardKnowledge::Correct,
            CardKnowledge::Correct,
        ];
        let history = [RoundResult::Hit, RoundResult::Hit];
        assert_eq!(
            choose_card(3, cards, &history),
            Ok(CardChoice {
                index: 1,
                knowledge: CardKnowledge::Correct
            })
        );
    }

    #[test]
    fn third_round_does_not_treat_unknown_as_an_all_correct_result() {
        let cards = [
            CardKnowledge::Correct,
            CardKnowledge::Correct,
            CardKnowledge::Unknown,
        ];
        let history = [RoundResult::Miss, RoundResult::Hit];
        assert_eq!(
            choose_card(3, cards, &history),
            Err(CardPolicyError::UnknownCard)
        );
    }
}
