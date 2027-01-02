// SPDX-License-Identifier: GPL-3.0-or-later
//! Where an Item goes next on a rotation, and which branch a returned Item that floats goes to
//! under the limits (docs/specs/circulation/rotation.md).

use jiff::Span;
use jiff::civil::Date;

use crate::catalog::BranchId;

/// A stage of a rotation (`rotation_stages.id`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StageId(pub i64);

/// Most days an Item stands at a stage.
pub const MAX_STAGE_DAYS: u16 = 3_650;

/// A branch where the Items of a rotation stand for some days.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stage {
    /// The stage.
    pub id: StageId,
    /// The branch.
    pub branch: BranchId,
    /// For how many days.
    pub days: u16,
}

/// The plan of a rotation.
#[derive(Debug, Clone, Copy)]
pub struct Plan<'a> {
    /// The stages, in order.
    pub stages: &'a [Stage],
    /// Whether the first stage follows the last one (Koha: `cyclical`).
    pub starts_again: bool,
}

/// Where an Item is on its rotation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Standing {
    /// The stage it is at, or on its way to.
    pub stage: StageId,
    /// The day it arrived there; `None` while it did not.
    pub since: Option<Date>,
    /// Whether it stays there for the same days once more (Koha: `indemand`).
    pub longer: bool,
}

/// Why an Item moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveReason {
    /// Its days at the stage are over (Koha: `StockrotationAdvance`).
    DaysOver,
    /// It stands at another branch (Koha: `StockrotationRepatriation`, or the first advance).
    OutOfPlace,
}

/// What the rotation does with an Item that is not travelling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// It stays where it is.
    Stays,
    /// It arrived at its stage, whose days start now.
    Arrives,
    /// It goes on to `stage`, whose branch may be the same one.
    Goes {
        /// The stage.
        stage: Stage,
        /// Why.
        reason: MoveReason,
    },
    /// Its days at the last stage are over, and it leaves the rotation.
    Ends,
}

impl Plan<'_> {
    fn place(&self, stage: StageId) -> Option<usize> {
        self.stages.iter().position(|one| one.id == stage)
    }

    /// The stage an Item is at.
    #[must_use]
    pub fn stage(&self, stage: StageId) -> Option<Stage> {
        self.place(stage)
            .and_then(|at| self.stages.get(at))
            .copied()
    }

    /// The stage after this one.
    ///
    /// Koha: `Koha::StockRotationItem::advance`
    #[must_use]
    pub fn after(&self, stage: StageId) -> Option<Stage> {
        let at = self.place(stage)?;
        let next = self.stages.get(at + 1);
        next.or_else(|| self.stages.first().filter(|_| self.starts_again))
            .copied()
    }

    /// The stage before this one.
    ///
    /// Koha: `Koha::StockRotationItem::toggle_indemand`
    #[must_use]
    pub fn before(&self, stage: StageId) -> Option<Stage> {
        let at = self.place(stage)?;
        match at.checked_sub(1) {
            Some(before) => self.stages.get(before).copied(),
            None => self.stages.last().filter(|_| self.starts_again).copied(),
        }
    }

    /// The first day the Item is due to leave its stage; `None` while it did not arrive.
    #[must_use]
    pub fn leaves_on(&self, item: &Standing) -> Option<Date> {
        let days = i64::from(self.stage(item.stage)?.days);
        let days = if item.longer { days * 2 } else { days };
        item.since?.checked_add(Span::new().days(days)).ok()
    }

    /// What becomes today of an Item that stands at `place` (items 6 to 8).
    ///
    /// Koha: `Koha::StockRotationItem::investigate`, `needs_advancing`, `needs_repatriating`
    #[must_use]
    pub fn next(&self, item: &Standing, place: BranchId, today: Date) -> Next {
        let Some(stage) = self.stage(item.stage) else {
            return Next::Stays;
        };
        // An Item whose days are over goes on from wherever it is (edge case 1).
        let over = self.leaves_on(item).is_some_and(|leaves| leaves <= today);
        if over {
            return self
                .after(item.stage)
                .map_or(Next::Ends, |stage| Next::Goes {
                    stage,
                    reason: MoveReason::DaysOver,
                });
        }
        if place != stage.branch {
            return Next::Goes {
                stage,
                reason: MoveReason::OutOfPlace,
            };
        }
        if item.since.is_none() {
            Next::Arrives
        } else {
            Next::Stays
        }
    }

    /// The Item after the staff ask for it to stay longer, or take that back (item 14);
    /// `None` when it is on its way to its first stage and there is none to go back to.
    ///
    /// Koha: `Koha::StockRotationItem::toggle_indemand`
    #[must_use]
    pub fn kept_longer(&self, item: &Standing, today: Date) -> Option<Standing> {
        if item.since.is_none() {
            return self.before(item.stage).map(|stage| Standing {
                stage: stage.id,
                since: Some(today),
                longer: false,
            });
        }
        let over = self.leaves_on(item).is_some_and(|leaves| leaves <= today);
        Some(if over && !item.longer {
            Standing {
                since: Some(today),
                ..*item
            }
        } else {
            Standing {
                longer: !item.longer,
                ..*item
            }
        })
    }
}

/// A branch that may take a returned Item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Share {
    /// The branch.
    pub branch: BranchId,
    /// The Items of the policy that stand there and are not on loan, with those on their way
    /// to it and without those on their way from it; the one being returned is at the desk's.
    pub items: i64,
    /// Its limit; zero is a branch that takes none.
    pub limit: u32,
}

/// The branch a returned Item goes to, of `shares` in the order that decides a tie: the one with
/// the smallest share of its limit that it `may_go` to, and the desk's own in a tie with it
/// (items 21 to 23). `None` when no branch takes it.
///
/// Koha: `Koha::Library::FloatLimits::lowest_ratio_library`, which draws a tie of two others.
#[must_use]
pub fn emptiest(
    desk: BranchId,
    shares: &[Share],
    may_go: impl Fn(BranchId) -> bool,
) -> Option<BranchId> {
    // `a / b < c / d`, in whole numbers.
    let share = |one: &Share, other: &Share| {
        (i128::from(one.items) * i128::from(other.limit))
            .cmp(&(i128::from(other.items) * i128::from(one.limit)))
            .then_with(|| (other.branch == desk).cmp(&(one.branch == desk)))
    };
    (shares.iter())
        .filter(|one| one.limit > 0 && (one.branch == desk || may_go(one.branch)))
        .min_by(|one, other| share(one, other))
        .map(|one| one.branch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    const A: BranchId = BranchId(1);
    const B: BranchId = BranchId(2);
    const C: BranchId = BranchId(3);
    const D: BranchId = BranchId(4);
    const TODAY: Date = date(2027, 1, 31);

    const STAGES: [Stage; 3] = [
        Stage {
            id: StageId(1),
            branch: A,
            days: 10,
        },
        Stage {
            id: StageId(2),
            branch: B,
            days: 20,
        },
        Stage {
            id: StageId(3),
            branch: C,
            days: 30,
        },
    ];

    fn plan(starts_again: bool) -> Plan<'static> {
        Plan {
            stages: &STAGES,
            starts_again,
        }
    }

    fn letter(number: i64) -> &'static str {
        ["", "A", "B", "C"][usize::try_from(number).unwrap()]
    }

    /// An Item that arrived at the stage so many days ago.
    fn at(stage: i64, days: i64) -> Standing {
        Standing {
            stage: StageId(stage),
            since: Some(TODAY.checked_sub(Span::new().days(days)).unwrap()),
            longer: false,
        }
    }

    fn waiting(stage: i64) -> Standing {
        Standing {
            stage: StageId(stage),
            since: None,
            longer: false,
        }
    }

    /// The columns of a case of the recording.
    fn recorded(part: &str, case: &str) -> Vec<Vec<&'static str>> {
        let all = include_str!("../tests/data/koha-collection-balance-oracle.tsv");
        let rows: Vec<Vec<_>> = (all.lines())
            .map(|line| line.split('\t').collect())
            .filter(|row: &Vec<_>| row.first() == Some(&part) && row.get(1) == Some(&case))
            .collect();
        assert!(!rows.is_empty(), "{case} was not recorded");
        rows
    }

    /// The stage after what the plan says, as the recording writes it.
    fn stage_after(plan: &Plan<'_>, item: &Standing, place: BranchId) -> String {
        let stage = match plan.next(item, place, TODAY) {
            Next::Stays | Next::Arrives => plan.stage(item.stage),
            Next::Goes { stage, .. } => Some(stage),
            Next::Ends => None,
        };
        stage.map_or_else(
            || "none".to_owned(),
            |stage| format!("{}{}", stage.id.0, letter(stage.id.0)),
        )
    }

    #[test]
    fn an_item_goes_to_the_stage_koha_sends_it_to() {
        let line = plan(false);
        for (case, plan, item, place) in [
            ("the first run", line, waiting(1), A),
            ("the run again", line, at(1, 0), A),
            ("9 days at A", line, at(1, 9), A),
            ("10 days at A", line, at(1, 10), A),
            ("the run, at B", line, at(2, 0), B),
            ("the first run, at D", line, waiting(1), D),
            ("the last stage, 29 days", line, at(3, 29), C),
            ("the last stage, 30 days", line, at(3, 30), C),
            (
                "the last stage of a round, 30 days",
                plan(true),
                at(3, 30),
                C,
            ),
            ("at B, found at D without a transfer", line, at(2, 5), D),
            ("on loan, returned at A", line, at(1, 10), A),
            ("on loan, returned at B", line, at(1, 10), B),
            ("on loan, returned at D", line, at(1, 10), D),
        ] {
            let rows = recorded("rota", case);
            // The first "the run again" is the one of the first stage.
            assert_eq!(stage_after(&plan, &item, place), rows[0][3], "{case}");
        }
    }

    #[test]
    fn an_item_kept_longer_stands_for_the_same_days_once_more() {
        let line = plan(false);
        let asked = line.kept_longer(&at(2, 5), TODAY).unwrap();
        assert!(asked.longer);
        assert_eq!(
            recorded("rota", "kept longer, 5 days at B")[0][3],
            "2B asked"
        );
        assert!(!line.kept_longer(&asked, TODAY).unwrap().longer);
        let longer = |days| Standing {
            longer: true,
            ..at(2, days)
        };
        for (case, days) in [("kept longer, 20 days at B", 20), ("then 20 days more", 40)] {
            let row = &recorded("rota", case)[0];
            assert_eq!(stage_after(&line, &longer(days), B), row[3], "{case}");
        }
        // Its days were over already: they start again.
        assert_eq!(line.kept_longer(&at(2, 25), TODAY), Some(at(2, 0)));
        // On its way to the third stage, it goes back to the second.
        assert_eq!(line.kept_longer(&waiting(3), TODAY), Some(at(2, 0)));
        assert_eq!(recorded("rota", "kept longer while leaving")[0][3], "2B");
        assert_eq!(line.kept_longer(&waiting(1), TODAY), None);
        assert_eq!(
            plan(true).kept_longer(&waiting(1), TODAY),
            Some(at(3, 0)),
            "the first stage follows the last one"
        );
    }

    #[test]
    fn a_round_of_one_stage_starts_its_days_again() {
        let one = Plan {
            stages: &STAGES[..1],
            starts_again: true,
        };
        assert_eq!(
            one.next(&at(1, 10), A, TODAY),
            Next::Goes {
                stage: STAGES[0],
                reason: MoveReason::DaysOver
            }
        );
        assert_eq!(one.next(&waiting(1), A, TODAY), Next::Arrives);
        assert_eq!(one.next(&waiting(9), A, TODAY), Next::Stays);
    }

    /// Where the desk of A sends an Item, as the recording writes it.
    fn sent(desk: BranchId, shares: &[(BranchId, i64, u32)], barred: Option<BranchId>) -> String {
        let shares: Vec<_> = (shares.iter())
            .map(|(branch, items, limit)| Share {
                branch: *branch,
                items: *items,
                limit: *limit,
            })
            .collect();
        match emptiest(desk, &shares, |to| Some(to) != barred) {
            Some(to) if to != desk => {
                format!("NeedsTransfer={}", letter(to.0))
            }
            _ => "stays".to_owned(),
        }
    }

    /// The numbers count the Item at the desk, as item 21 says.
    #[test]
    fn a_returned_item_goes_to_the_branch_koha_sends_it_to() {
        for (case, shares, barred) in [
            ("the emptiest wins", vec![(A, 4, 4), (B, 1, 4)], None),
            (
                "the share counts, not the number",
                vec![(A, 4, 10), (B, 1, 2)],
                None,
            ),
            ("a tie with this branch", vec![(A, 2, 4), (B, 2, 4)], None),
            (
                "the Item itself counts here",
                vec![(A, 2, 4), (B, 1, 4)],
                None,
            ),
            ("the Item came from B", vec![(A, 3, 4), (B, 2, 4)], None),
            (
                "the Item came from B, more",
                vec![(A, 3, 4), (B, 3, 4)],
                None,
            ),
            (
                "this branch has the limit zero",
                vec![(A, 5, 0), (B, 0, 4)],
                None,
            ),
            (
                "another has the limit zero",
                vec![(A, 5, 4), (B, 0, 0)],
                None,
            ),
            (
                "every one is over its limit",
                vec![(A, 10, 2), (B, 5, 2)],
                None,
            ),
            ("below its own limit", vec![(A, 3, 9), (B, 0, 9)], None),
            ("one of A goes to B", vec![(A, 3, 4), (B, 2, 4)], None),
            (
                "not allowed to go to the emptiest",
                vec![(A, 5, 4), (B, 0, 4), (C, 1, 4)],
                Some(B),
            ),
        ] {
            let row = &recorded("float", case)[0];
            let koha = (row[5].split(' ')).find(|word| word.starts_with("NeedsTransfer"));
            assert_eq!(sent(A, &shares, barred), koha.unwrap_or("stays"), "{case}");
        }
    }

    #[test]
    fn a_tie_of_two_others_goes_to_the_first() {
        let shares = [(A, 5, 4), (B, 1, 4), (C, 1, 4)];
        assert_eq!(sent(A, &shares, None), "NeedsTransfer=B");
        // Koha draws: both answers were recorded.
        assert_eq!(recorded("float", "a tie of two others").len(), 2);
        assert_eq!(sent(A, &[], None), "stays");
    }
}
