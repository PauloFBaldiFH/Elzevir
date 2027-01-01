// SPDX-License-Identifier: GPL-3.0-or-later
//! The fees of holds: for placing or collecting one, and for not picking one up
//! (docs/specs/circulation/hold-fees.md; ADR 0023).

use elzevir_data::RuleKind;

use crate::account::rule_money;
use crate::catalog::{ItemId, Money};
use crate::circulation_rules::{CirculationRule, RuleScopeKey, effective_rule};
use crate::hold::{HoldItem, HoldPatron, HoldRequestFacts, HoldTarget, may_answer};

/// When a hold is charged (Koha: `HoldFeeMode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldFeeMoment {
    /// When it is placed, only if every Item is on loan and somebody else already waits.
    Queue,
    /// Whenever one is placed.
    Placed,
    /// When the Item is lent to the patron who held it.
    Collected,
}

impl HoldFeeMoment {
    /// The moment of Koha's value; `None` for one Koha does not offer.
    #[must_use]
    pub const fn from_koha(value: &str) -> Option<Self> {
        match value.as_bytes() {
            b"not_always" => Some(Self::Queue),
            b"any_time_is_placed" => Some(Self::Placed),
            b"any_time_is_collected" => Some(Self::Collected),
            _ => None,
        }
    }

    /// Koha's value.
    #[must_use]
    pub const fn koha_name(self) -> &'static str {
        match self {
            Self::Queue => "not_always",
            Self::Placed => "any_time_is_placed",
            Self::Collected => "any_time_is_collected",
        }
    }
}

/// Which fee a hold on the title has when its Items differ (Koha: `TitleHoldFeeStrategy`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TitleHoldFee {
    /// The highest.
    Highest,
    /// The lowest, which is none when one Item has no fee.
    Lowest,
    /// The one most Items have; the highest of those that tie.
    MostCommon,
}

impl TitleHoldFee {
    /// The way of Koha's value; `None` for one Koha does not offer.
    #[must_use]
    pub const fn from_koha(value: &str) -> Option<Self> {
        match value.as_bytes() {
            b"highest" => Some(Self::Highest),
            b"lowest" => Some(Self::Lowest),
            b"most_common" => Some(Self::MostCommon),
            _ => None,
        }
    }

    /// Koha's value.
    #[must_use]
    pub const fn koha_name(self) -> &'static str {
        match self {
            Self::Highest => "highest",
            Self::Lowest => "lowest",
            Self::MostCommon => "most_common",
        }
    }

    /// The fee among `fees`, the ones of the Items that may answer the hold.
    ///
    /// Koha: `Koha::Hold::_calculate_title_hold_fee`, `_get_most_common_fee`.
    #[must_use]
    pub fn of(self, fees: &[Money]) -> Money {
        let how_many = |fee: Money| fees.iter().filter(|other| **other == fee).count();
        let chosen = match self {
            Self::Highest => fees.iter().max(),
            Self::Lowest => fees.iter().min(),
            Self::MostCommon => fees.iter().max_by_key(|fee| (how_many(**fee), **fee)),
        };
        chosen.copied().unwrap_or(Money(0))
    }
}

/// The amount of the rule of `kind` for this patron and Item, at the branch whose rules decide
/// the patron's holds; none is no fee, and so is an amount below zero.
///
/// Koha: `Koha::Item::holds_fee`, `Koha::CirculationRules::get_effective_expire_reserves_charge`.
#[must_use]
pub fn rule_fee(
    rules: &[CirculationRule],
    kind: RuleKind,
    patron: &HoldPatron,
    item: &HoldItem,
) -> Option<Money> {
    let scope = RuleScopeKey {
        branch: Some(patron.rules_branch(item)),
        category: Some(patron.category),
        policy: Some(item.policy),
    };
    effective_rule(rules, kind, &scope)
        .and_then(|rule| rule_money(&rule.value))
        .filter(|fee| fee.0 > 0)
}

/// The fee of a hold of `target`, whenever it is charged: the Item's, or for the title the
/// one `title` picks among the Items that may answer it.
///
/// Koha: `Koha::Hold::calculate_hold_fee`, which counts the hold itself against the limits
/// of the patron and takes lost Items into account (`DEV-0037`).
#[must_use]
pub fn hold_fee(
    facts: &HoldRequestFacts<'_>,
    target: HoldTarget,
    title: TitleHoldFee,
) -> Option<Money> {
    let of_item =
        |item| rule_fee(facts.rules, RuleKind::HoldFee, facts.patron, item).unwrap_or(Money(0));
    let fee = match target {
        HoldTarget::Item(id) => facts
            .items
            .iter()
            .find(|shelved| shelved.item.id == id)
            .map_or(Money(0), |shelved| of_item(&shelved.item)),
        HoldTarget::Record => title.of(&title_fees(facts)),
    };
    (fee.0 > 0).then_some(fee)
}

/// The fees of the Items that may answer a hold on the title; zero for one that has none.
#[must_use]
pub fn title_fees(facts: &HoldRequestFacts<'_>) -> Vec<Money> {
    facts
        .items
        .iter()
        .filter(|shelved| may_answer(facts, shelved))
        .map(|shelved| {
            rule_fee(facts.rules, RuleKind::HoldFee, facts.patron, &shelved.item)
                .unwrap_or(Money(0))
        })
        .collect()
}

/// What the title is like when somebody places a hold on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TitleQueue {
    /// An Item of the title is not on loan, whatever its state.
    pub not_on_loan: bool,
    /// Somebody else has a hold on the title.
    pub others_wait: bool,
}

/// When the patron pays the fee of a hold placed now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HoldFeeDue {
    /// As it is placed.
    Now,
    /// As the Item is lent.
    AtPickup,
}

/// When a hold placed on a title like `queue` is charged; `None` when it is not.
///
/// Koha: `Koha::Hold::should_charge`, `_should_charge_not_always_mode`.
#[must_use]
pub const fn fee_due(moment: HoldFeeMoment, queue: TitleQueue) -> Option<HoldFeeDue> {
    match moment {
        HoldFeeMoment::Placed => Some(HoldFeeDue::Now),
        HoldFeeMoment::Collected => Some(HoldFeeDue::AtPickup),
        HoldFeeMoment::Queue if !queue.not_on_loan && queue.others_wait => Some(HoldFeeDue::Now),
        HoldFeeMoment::Queue => None,
    }
}

/// The one fee of a request for any edition of a Work, and when it is paid: its editions,
/// each with how its queue is and the fees of its Items, count as one title
/// (docs/specs/circulation/any-edition.md, item 5a).
#[must_use]
pub fn request_fee(
    (moment, title): (HoldFeeMoment, TitleHoldFee),
    editions: &[(TitleQueue, Vec<Money>)],
) -> Option<(HoldFeeDue, Money)> {
    let queue = TitleQueue {
        not_on_loan: editions.iter().any(|(queue, _)| queue.not_on_loan),
        others_wait: editions.iter().any(|(queue, _)| queue.others_wait),
    };
    let due = fee_due(moment, queue)?;
    let fees: Vec<Money> = editions
        .iter()
        .flat_map(|(_, fees)| fees.iter().copied())
        .collect();
    let fee = title.of(&fees);
    (fee.0 > 0).then_some((due, fee))
}

/// What each edition of a request is charged as it is placed, in their order, where the
/// library charges every one as Koha does with the holds of a group; zero for none
/// (docs/specs/circulation/any-edition.md, item 5b).
///
/// Koha: `C4::Reserves::AddReserve`, once for each hold.
#[must_use]
pub fn fee_of_each_edition(
    (moment, title): (HoldFeeMoment, TitleHoldFee),
    editions: &[(TitleQueue, Vec<Money>)],
) -> Vec<Money> {
    editions
        .iter()
        .map(|(queue, fees)| match fee_due(moment, *queue) {
            Some(HoldFeeDue::Now) => title.of(fees),
            Some(HoldFeeDue::AtPickup) | None => Money(0),
        })
        .collect()
}

/// What a hold on a title would cost the patron, for the hold form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldFees {
    /// When it is charged.
    pub due: HoldFeeDue,
    /// The fee of a hold on the title.
    pub title: Option<Money>,
    /// The Items whose own hold has a fee.
    pub items: Vec<(ItemId, Money)>,
}

/// The fees of the holds this patron could place on the title now; `None` when none is
/// charged.
#[must_use]
pub fn hold_fees(
    facts: &HoldRequestFacts<'_>,
    (moment, title): (HoldFeeMoment, TitleHoldFee),
    queue: TitleQueue,
) -> Option<HoldFees> {
    let due = fee_due(moment, queue)?;
    let items: Vec<(ItemId, Money)> = facts
        .items
        .iter()
        .filter_map(|shelved| {
            let id = shelved.item.id;
            hold_fee(facts, HoldTarget::Item(id), title).map(|fee| (id, fee))
        })
        .collect();
    (!items.is_empty()).then(|| HoldFees {
        due,
        title: hold_fee(facts, HoldTarget::Record, title),
        items,
    })
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn every_value_of_koha_has_a_name_and_back() {
        for name in ["not_always", "any_time_is_placed", "any_time_is_collected"] {
            assert_eq!(HoldFeeMoment::from_koha(name).unwrap().koha_name(), name);
        }
        for name in ["highest", "lowest", "most_common"] {
            assert_eq!(TitleHoldFee::from_koha(name).unwrap().koha_name(), name);
        }
        assert_eq!(HoldFeeMoment::from_koha(""), None);
        assert_eq!(TitleHoldFee::from_koha("average"), None);
    }

    /// `t/db_dependent/Koha/Hold.t`, `calculate_hold_fee() tests`.
    #[test]
    fn the_title_takes_one_of_the_fees_of_its_items() {
        let fees = |cents: &[i64]| cents.iter().copied().map(Money).collect::<Vec<_>>();
        let three = fees(&[100, 300, 200]);
        assert_eq!(TitleHoldFee::Highest.of(&three), Money(300));
        assert_eq!(TitleHoldFee::Lowest.of(&three), Money(100));
        assert_eq!(TitleHoldFee::MostCommon.of(&three), Money(300));
        let four = fees(&[100, 300, 200, 100]);
        assert_eq!(TitleHoldFee::MostCommon.of(&four), Money(100));
        assert_eq!(TitleHoldFee::Highest.of(&[]), Money(0));
    }

    #[test]
    fn the_editions_of_a_request_count_as_one_title() {
        let queue = |not_on_loan, others_wait| TitleQueue {
            not_on_loan,
            others_wait,
        };
        let highest = |moment| (moment, TitleHoldFee::Highest);
        // Every Item of both is on loan, and somebody waits for one of them.
        let busy = [
            (queue(false, true), vec![Money(100), Money(300)]),
            (queue(false, false), vec![Money(200)]),
        ];
        assert_eq!(
            request_fee(highest(HoldFeeMoment::Queue), &busy),
            Some((HoldFeeDue::Now, Money(300)))
        );
        assert_eq!(
            request_fee((HoldFeeMoment::Placed, TitleHoldFee::Lowest), &busy),
            Some((HoldFeeDue::Now, Money(100)))
        );
        assert_eq!(
            request_fee(highest(HoldFeeMoment::Collected), &busy),
            Some((HoldFeeDue::AtPickup, Money(300)))
        );
        // One edition has an Item on the shelf.
        let easy = [
            (queue(false, true), vec![Money(100)]),
            (queue(true, false), vec![Money(200)]),
        ];
        assert_eq!(request_fee(highest(HoldFeeMoment::Queue), &easy), None);
        // Charged each: only the edition with everything on loan and somebody waiting.
        let each = |moment, editions: &[(TitleQueue, Vec<Money>)]| {
            fee_of_each_edition(highest(moment), editions)
        };
        assert_eq!(each(HoldFeeMoment::Queue, &busy), [Money(300), Money(0)]);
        assert_eq!(each(HoldFeeMoment::Placed, &busy), [Money(300), Money(200)]);
        assert_eq!(each(HoldFeeMoment::Collected, &busy), [Money(0), Money(0)]);
        let free = [(queue(false, true), vec![Money(0)])];
        assert_eq!(request_fee(highest(HoldFeeMoment::Placed), &free), None);
    }

    proptest! {
        #[test]
        fn the_fee_of_a_title_is_one_of_its_items(
            cents in prop::collection::vec(0_i64..500, 1..8)
        ) {
            let fees: Vec<Money> = cents.into_iter().map(Money).collect();
            for way in [TitleHoldFee::Highest, TitleHoldFee::Lowest, TitleHoldFee::MostCommon] {
                let fee = way.of(&fees);
                prop_assert!(fees.contains(&fee));
                prop_assert!(TitleHoldFee::Lowest.of(&fees) <= fee);
                prop_assert!(fee <= TitleHoldFee::Highest.of(&fees));
            }
        }
    }
}
