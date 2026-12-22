// SPDX-License-Identifier: GPL-3.0-or-later
//! The "not for loan" status an Item gets when it passes the desk
//! (docs/specs/circulation/lost-items.md, item 2a).

use serde::{Deserialize, Serialize};

use crate::catalog::PolicyId;

/// When the Item passes the desk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeskMoment {
    /// It is checked in (Koha: `UpdateNotForLoanStatusOnCheckin`).
    CheckIn,
    /// It is lent (Koha: `UpdateNotForLoanStatusOnCheckout`).
    CheckOut,
}

/// What the desk does to one status at one moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeskStatusRule {
    /// When.
    pub moment: DeskMoment,
    /// The circulation policy of the Items; `None` for the policies without a rule of their
    /// own at this moment.
    pub policy: Option<PolicyId>,
    /// The status the Item has.
    pub from: i64,
    /// The status it gets; `None` only tells the staff (Koha: `ONLYMESSAGE`).
    pub to: Option<i64>,
}

/// What passing the desk did to the status of an Item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusMove {
    /// The status it had.
    pub from: i64,
    /// The status it got; `None` when it kept its own and the staff are only told.
    pub to: Option<i64>,
}

/// What `rules` do to an Item of `policy` whose status is `current`. A policy with any rule
/// at this moment follows only its own.
///
/// Koha: `C4::Circulation::AddReturn` and `AddIssue`.
#[must_use]
pub fn at_the_desk(
    rules: &[DeskStatusRule],
    moment: DeskMoment,
    policy: PolicyId,
    current: i64,
) -> Option<StatusMove> {
    let of = |wanted: Option<PolicyId>| {
        rules
            .iter()
            .filter(move |rule| rule.moment == moment && rule.policy == wanted)
    };
    let own = of(Some(policy)).next().is_some();
    let scope = own.then_some(policy);
    of(scope)
        .find(|rule| rule.from == current)
        .map(|rule| StatusMove {
            from: current,
            to: rule.to,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWN: PolicyId = PolicyId(1);
    const OTHER: PolicyId = PolicyId(2);

    fn rule(
        moment: DeskMoment,
        policy: Option<PolicyId>,
        from: i64,
        to: Option<i64>,
    ) -> DeskStatusRule {
        DeskStatusRule {
            moment,
            policy,
            from,
            to,
        }
    }

    #[test]
    fn a_policy_with_a_rule_follows_only_its_own() {
        let rules = [
            rule(DeskMoment::CheckIn, None, -1, Some(0)),
            rule(DeskMoment::CheckIn, Some(OWN), 2, Some(0)),
            rule(DeskMoment::CheckOut, None, 3, Some(4)),
        ];
        let at = |moment, policy, current| at_the_desk(&rules, moment, policy, current);
        let to = |from, to| Some(StatusMove { from, to: Some(to) });
        assert_eq!(at(DeskMoment::CheckIn, OTHER, -1), to(-1, 0));
        assert_eq!(at(DeskMoment::CheckIn, OWN, -1), None);
        assert_eq!(at(DeskMoment::CheckIn, OWN, 2), to(2, 0));
        assert_eq!(at(DeskMoment::CheckIn, OTHER, 2), None);
        // The rules of one moment say nothing of the other.
        assert_eq!(at(DeskMoment::CheckOut, OWN, 3), to(3, 4));
        assert_eq!(at(DeskMoment::CheckIn, OTHER, 3), None);
    }

    #[test]
    fn a_rule_may_only_tell_the_staff() {
        let rules = [rule(DeskMoment::CheckIn, None, 1, None)];
        assert_eq!(
            at_the_desk(&rules, DeskMoment::CheckIn, OWN, 1),
            Some(StatusMove { from: 1, to: None })
        );
    }

    /// The rules of a recorded case: `all:-1>0,1>2;1:2>0`, by item type.
    fn recorded(moment: DeskMoment, written: &str) -> Vec<DeskStatusRule> {
        let mut rules = Vec::new();
        for scope in written.split(';').filter(|scope| *scope != "none") {
            let (policy, moves) = scope.split_once(':').unwrap();
            let policy = (policy != "all").then(|| PolicyId(policy.parse().unwrap()));
            for (from, to) in moves.split(',').map(|moved| moved.split_once('>').unwrap()) {
                rules.push(rule(moment, policy, from.parse().unwrap(), to.parse().ok()));
            }
        }
        rules
    }

    /// Every case of `tools/koha-parity/desk_status.pl`.
    #[test]
    fn the_status_moves_as_koha_moves_it() {
        let mut compared = 0;
        for line in include_str!("../tests/data/koha-desk-status-oracle.tsv")
            .lines()
            .filter(|line| !line.starts_with('#'))
        {
            let [moment, written, item_type, before, after, told] =
                line.split('\t').collect::<Vec<_>>()[..]
            else {
                panic!("{line:?}");
            };
            let moment = if moment == "in" {
                DeskMoment::CheckIn
            } else {
                DeskMoment::CheckOut
            };
            let before: i64 = before.parse().unwrap();
            let policy = PolicyId(item_type.parse().unwrap());
            let moved = at_the_desk(&recorded(moment, written), moment, policy, before);
            let now = moved.and_then(|moved| moved.to).unwrap_or(before);
            assert_eq!(now.to_string(), after, "{line}");
            // Koha tells the desk only at the check-in.
            if moment == DeskMoment::CheckIn {
                let said = moved.map_or_else(
                    || "-".to_owned(),
                    |StatusMove { from, to }| {
                        format!(
                            "{from}>{}",
                            to.map_or("msg".to_owned(), |to| to.to_string())
                        )
                    },
                );
                assert_eq!(said, told, "{line}");
            }
            compared += 1;
        }
        assert_eq!(compared, 65);
    }
}
