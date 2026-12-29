// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of holds to pull: which Items on the shelves fill a hold in the queue
//! (docs/specs/circulation/holds-to-pull.md).

use std::collections::{BTreeMap, BTreeSet};

use elzevir_data::RuleKind;
use jiff::civil::Date;

use crate::any_edition::{Candidate, edition_to_pull};
use crate::catalog::{BranchId, InstanceId, ItemId, PolicyId};
use crate::circulation_rules::{CirculationRule, RuleScopeKey, effective_rule};
use crate::hold::{HoldId, QueueState, RequestId};
use crate::patron::PatronId;

/// Whether the staff may say, on the list, that an Item is not on the shelf
/// (`CanMarkHoldsToPullAsLost`; holds-to-pull.md, item 10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PullLoss {
    /// `do_not_allow`, Koha's default.
    #[default]
    DoNotAllow,
    /// `allow`.
    Allow,
    /// `allow_and_notify`: and the patron whose hold ends is told.
    AllowAndNotify,
}

impl PullLoss {
    /// Koha's name of the value.
    #[must_use]
    pub const fn koha_name(self) -> &'static str {
        match self {
            Self::DoNotAllow => "do_not_allow",
            Self::Allow => "allow",
            Self::AllowAndNotify => "allow_and_notify",
        }
    }

    /// The value of Koha's name; `None` for a value Koha does not read.
    #[must_use]
    pub fn from_koha(name: &str) -> Option<Self> {
        [Self::DoNotAllow, Self::Allow, Self::AllowAndNotify]
            .into_iter()
            .find(|value| value.koha_name() == name)
    }
}

/// Which branches pull for a hold (`circulation.holds.pull_by`; holds-to-pull.md, item 16).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PullBy {
    /// Every branch with a copy, Koha's list.
    #[default]
    EveryBranch,
    /// The one branch designated for it.
    OneBranch,
}

impl PullBy {
    /// The name of the value.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::EveryBranch => "every_branch",
            Self::OneBranch => "one_branch",
        }
    }

    /// The value of a name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::EveryBranch, Self::OneBranch]
            .into_iter()
            .find(|value| value.name() == name)
    }
}

/// The branch designated for each hold of the queue; `None` for a hold no branch can send. A
/// hold that is missing was not answered yet.
pub type Designated = BTreeMap<HoldId, Option<BranchId>>;

/// A hold not yet filled, as the list reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PullHold {
    /// Which hold.
    pub id: HoldId,
    /// The Instance it is on.
    pub instance: InstanceId,
    /// Who placed it.
    pub patron: PatronId,
    /// The Item it asks for; `None` when any Item of the Instance fills it.
    pub item: Option<ItemId>,
    /// The day it was placed.
    pub placed_on: Date,
    /// Its place in the queue.
    pub priority: u32,
    /// Queued, suspended or set aside.
    pub state: QueueState,
    /// The request for any edition it is part of.
    pub request: Option<PullRequest>,
}

/// A hold's part in a request for any edition (docs/specs/circulation/any-edition.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PullRequest {
    /// The request.
    pub id: RequestId,
    /// The year of this edition, when known.
    pub year: Option<i16>,
}

/// Where an Item stands, the first reason in this order that applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shelf {
    /// On the shelf, free to fill a hold.
    OnShelf,
    /// On loan.
    OnLoan,
    /// Lost, withdrawn, or with a "not for loan" status other than 0.
    OutOfCirculation,
    /// With an open transfer between branches.
    InTransfer,
    /// Waiting for the pickup of a hold.
    WaitingForHold,
}

/// An Item of an Instance with holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PullItem {
    /// Which Item.
    pub id: ItemId,
    /// Its Instance.
    pub instance: InstanceId,
    /// The branch where it is now.
    pub branch: BranchId,
    /// Its circulation policy.
    pub policy: PolicyId,
    /// Where it stands.
    pub shelf: Shelf,
}

/// Which holds and Items the list takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PullFilter {
    /// The first day a counted hold may have been placed.
    pub first: Date,
    /// The last day, included.
    pub last: Date,
    /// Only the Items at this branch; `None` for every branch.
    pub branch: Option<BranchId>,
}

impl PullFilter {
    /// Days before today of the first day when the list opens without a filter.
    ///
    /// Koha: `HoldsToPullStartDate` empty, so `PULL_INTERVAL` in `circ/pendingreserves.pl`.
    pub const DAYS_BACK: i8 = 2;

    /// The filter the list opens with on `today`: every branch, from [`Self::DAYS_BACK`]
    /// days before through `last`, today or the last first day of a hold that counts already
    /// (`CirculationPolicy::holds_counted_until`). The count of the hub page reads the same
    /// rows (interface §22 item 19).
    ///
    /// Where one branch pulls for each hold, `oldest` is the day of the oldest hold in the
    /// queue and the list opens with it: the hold is on the list of one branch alone, so
    /// nobody else would see it (docs/specs/circulation/holds-to-pull.md, item 19a).
    #[must_use]
    pub fn opening(today: Date, last: Date, oldest: Option<Date>) -> Self {
        Self {
            first: oldest.map_or_else(
                || today.saturating_sub(jiff::Span::new().days(Self::DAYS_BACK)),
                |oldest| oldest.min(today),
            ),
            last,
            branch: None,
        }
    }

    /// Whether the list looks at `hold`: in the queue, and placed in these days.
    fn counts(&self, hold: &PullHold) -> bool {
        hold.state == QueueState::Queued && (self.first..=self.last).contains(&hold.placed_on)
    }
}

/// One row of the list: an Instance with Items to pull.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullEntry {
    /// The Instance.
    pub instance: InstanceId,
    /// The counted hold with the lowest queue position.
    pub first_hold: HoldId,
    /// Distinct patrons with a hold neither suspended nor set aside, of any date.
    pub patrons: u32,
    /// The Items that can fill the counted holds, in id order.
    pub items: Vec<ItemId>,
    /// How many to pull: the smaller of the Items and the patrons.
    pub to_pull: u32,
}

/// Whether Items of the policy may fill holds, by the rule for every branch and every
/// patron category alone.
///
/// Koha: `Koha::Items::filter_by_for_hold`, which reads `holdallowed` only where
/// `branchcode` and `categorycode` are `NULL`: a default "not allowed" refuses every item
/// type but those set otherwise, and without it only item types set "not allowed" are
/// refused.
#[must_use]
pub fn policy_fills_holds(rules: &[CirculationRule], policy: PolicyId) -> bool {
    let everywhere = RuleScopeKey {
        branch: None,
        category: None,
        policy: Some(policy),
    };
    effective_rule(rules, RuleKind::Holdallowed, &everywhere)
        .is_none_or(|rule| rule.value != "not_allowed")
}

/// The holds of the requests for any edition that the list leaves out: each request is
/// pulled on one edition only, among those with an Item on the shelf at any branch
/// (any-edition.md, item 9). A branch that prints its own list must not pull another
/// edition of what a second one pulls, so this is decided before the filter by branch. An
/// edition whose hold is not `sent` by any branch is not chosen.
fn pulled_elsewhere(
    holds: &[PullHold],
    items: &[PullItem],
    rules: &[CirculationRule],
    filter: PullFilter,
    sent: impl Fn(&PullHold) -> bool,
) -> BTreeSet<HoldId> {
    let tied = |hold: &&PullHold| hold.request.is_some();
    let counted: Vec<&PullHold> = holds.iter().filter(|hold| filter.counts(hold)).collect();
    let editions: BTreeSet<InstanceId> = counted
        .iter()
        .copied()
        .filter(tied)
        .map(|hold| hold.instance)
        .collect();
    if editions.is_empty() {
        return BTreeSet::new();
    }
    let on_shelf: BTreeSet<InstanceId> = items
        .iter()
        .filter(|item| {
            editions.contains(&item.instance)
                && item.shelf == Shelf::OnShelf
                && policy_fills_holds(rules, item.policy)
        })
        .map(|item| item.instance)
        .collect();
    let mut requests: BTreeMap<RequestId, Vec<Candidate>> = BTreeMap::new();
    for (hold, request) in counted
        .iter()
        .filter_map(|hold| Some((hold, hold.request?)))
        .filter(|(hold, _)| on_shelf.contains(&hold.instance) && sent(hold))
    {
        requests.entry(request.id).or_default().push(Candidate {
            instance: hold.instance,
            position: hold.priority,
            year: request.year,
        });
    }
    let chosen: BTreeMap<RequestId, InstanceId> = requests
        .into_iter()
        .filter_map(|(request, candidates)| Some((request, edition_to_pull(&candidates)?)))
        .collect();
    counted
        .iter()
        .filter(|hold| {
            hold.request
                .is_some_and(|request| chosen.get(&request.id) != Some(&hold.instance))
        })
        .map(|hold| hold.id)
        .collect()
}

/// The list of holds to pull, one entry per Instance, in Instance order.
///
/// Koha: `circ/pendingreserves.pl` with `Koha::Holds::get_items_that_can_fill`.
#[must_use]
pub fn holds_to_pull(
    holds: &[PullHold],
    items: &[PullItem],
    rules: &[CirculationRule],
    filter: PullFilter,
) -> Vec<PullEntry> {
    let elsewhere = pulled_elsewhere(holds, items, rules, filter, |_| true);
    pull_list(holds, items, rules, filter, &elsewhere)
}

/// The list without the holds `elsewhere`.
fn pull_list(
    holds: &[PullHold],
    items: &[PullItem],
    rules: &[CirculationRule],
    filter: PullFilter,
    elsewhere: &BTreeSet<HoldId>,
) -> Vec<PullEntry> {
    let queued = |hold: &&PullHold| hold.state == QueueState::Queued;
    let mut counted: Vec<&PullHold> = holds.iter().filter(|hold| filter.counts(hold)).collect();
    counted.retain(|hold| !elsewhere.contains(&hold.id));
    let any_item: BTreeSet<InstanceId> = counted
        .iter()
        .filter(|hold| hold.item.is_none())
        .map(|hold| hold.instance)
        .collect();
    let asked: BTreeSet<ItemId> = counted.iter().filter_map(|hold| hold.item).collect();
    let mut available: BTreeMap<InstanceId, Vec<ItemId>> = BTreeMap::new();
    for item in items {
        let wanted = any_item.contains(&item.instance) || asked.contains(&item.id);
        if wanted
            && item.shelf == Shelf::OnShelf
            && filter.branch.is_none_or(|branch| branch == item.branch)
            && policy_fills_holds(rules, item.policy)
        {
            available.entry(item.instance).or_default().push(item.id);
        }
    }
    let mut patrons: BTreeMap<InstanceId, BTreeSet<PatronId>> = BTreeMap::new();
    for hold in holds
        .iter()
        .filter(queued)
        .filter(|hold| !elsewhere.contains(&hold.id))
    {
        patrons
            .entry(hold.instance)
            .or_default()
            .insert(hold.patron);
    }
    let mut first_holds: BTreeMap<InstanceId, (u32, HoldId)> = BTreeMap::new();
    for hold in &counted {
        let place = (hold.priority, hold.id);
        first_holds
            .entry(hold.instance)
            .and_modify(|first| *first = place.min(*first))
            .or_insert(place);
    }
    available
        .into_iter()
        .filter_map(|(instance, mut items)| {
            items.sort_unstable();
            items.dedup();
            let (_, first_hold) = *first_holds.get(&instance)?;
            let patrons = patrons
                .get(&instance)
                .map_or(0, |set| u32::try_from(set.len()).unwrap_or(u32::MAX));
            let to_pull = patrons.min(u32::try_from(items.len()).unwrap_or(u32::MAX));
            (to_pull > 0).then_some(PullEntry {
                instance,
                first_hold,
                patrons,
                items,
                to_pull,
            })
        })
        .collect()
}

/// The same list for a library where one branch pulls for each hold: an Instance shows only
/// the holds designated to the branches of the list, with the Items of those branches, and
/// as many to pull as they have holds. An Instance with a hold not answered yet shows as in
/// [`holds_to_pull`], so that no hold waits unseen.
#[must_use]
pub fn holds_to_pull_by_one(
    holds: &[PullHold],
    items: &[PullItem],
    rules: &[CirculationRule],
    filter: PullFilter,
    designated: &Designated,
) -> Vec<PullEntry> {
    // Of a request for any edition, only the hold of the one edition that is pulled.
    let sent = |hold: &PullHold| designated.get(&hold.id) != Some(&None);
    let elsewhere = pulled_elsewhere(holds, items, rules, filter, sent);
    let entries = pull_list(holds, items, rules, filter, &elsewhere);
    let branches: BTreeMap<ItemId, BranchId> =
        items.iter().map(|item| (item.id, item.branch)).collect();
    let mut queues: BTreeMap<InstanceId, Vec<&PullHold>> = BTreeMap::new();
    let listed = |hold: &&PullHold| filter.counts(hold) && !elsewhere.contains(&hold.id);
    for hold in holds.iter().filter(listed) {
        queues.entry(hold.instance).or_default().push(hold);
    }
    entries
        .into_iter()
        .filter_map(|entry| {
            let queue = queues.get(&entry.instance)?;
            if queue.iter().all(|hold| designated.contains_key(&hold.id)) {
                of_designated(entry, queue, &branches, designated)
            } else {
                Some(entry)
            }
        })
        .collect()
}

/// `entry` with only what the branches designated for the holds of `queue` pull; `None` when
/// that is nothing.
fn of_designated(
    mut entry: PullEntry,
    queue: &[&PullHold],
    branches: &BTreeMap<ItemId, BranchId>,
    designated: &Designated,
) -> Option<PullEntry> {
    let mut holds: BTreeMap<BranchId, u32> = BTreeMap::new();
    let mut at_branch: BTreeMap<BranchId, u32> = BTreeMap::new();
    let pulled_by = |hold: &PullHold| designated.get(&hold.id).copied().flatten();
    for branch in queue.iter().filter_map(|hold| pulled_by(hold)) {
        *holds.entry(branch).or_default() += 1;
    }
    entry.items.retain(|item| {
        let branch = branches.get(item).filter(|one| holds.contains_key(one));
        branch.is_some_and(|branch| {
            *at_branch.entry(*branch).or_default() += 1;
            true
        })
    });
    entry.first_hold = queue
        .iter()
        .filter(|hold| pulled_by(hold).is_some_and(|branch| at_branch.contains_key(&branch)))
        .min_by_key(|hold| (hold.priority, hold.id))?
        .id;
    entry.to_pull = at_branch
        .iter()
        .map(|(branch, items)| holds.get(branch).map_or(0, |holds| *holds.min(items)))
        .sum();
    (entry.to_pull > 0).then_some(entry)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CENTRAL: BranchId = BranchId(1);
    const ANNEX: BranchId = BranchId(2);
    const BOOK: PolicyId = PolicyId(1);
    const DVD: PolicyId = PolicyId(2);
    const NOVEL: InstanceId = InstanceId(10);
    const ATLAS: InstanceId = InstanceId(20);

    fn day(text: &str) -> Date {
        text.parse().unwrap()
    }

    fn filter() -> PullFilter {
        PullFilter {
            first: day("2026-12-01"),
            last: day("2026-12-03"),
            branch: None,
        }
    }

    fn hold(id: i64, patron: i64, item: Option<i64>, priority: u32) -> PullHold {
        PullHold {
            id: HoldId(id),
            instance: NOVEL,
            patron: PatronId(patron),
            item: item.map(ItemId),
            placed_on: day("2026-12-02"),
            priority,
            state: QueueState::Queued,
            request: None,
        }
    }

    fn item(id: i64, shelf: Shelf) -> PullItem {
        PullItem {
            id: ItemId(id),
            instance: NOVEL,
            branch: CENTRAL,
            policy: BOOK,
            shelf,
        }
    }

    fn holdallowed(
        policy: Option<PolicyId>,
        branch: Option<BranchId>,
        value: &str,
    ) -> CirculationRule {
        CirculationRule {
            kind: RuleKind::Holdallowed,
            scope: RuleScopeKey {
                branch,
                category: None,
                policy,
            },
            value: value.to_owned(),
        }
    }

    fn pulled(holds: &[PullHold], items: &[PullItem], rules: &[CirculationRule]) -> Vec<PullEntry> {
        holds_to_pull(holds, items, rules, filter())
    }

    #[test]
    fn a_hold_for_any_item_pulls_one_of_the_items_on_the_shelf() {
        let list = pulled(
            &[hold(1, 100, None, 1)],
            &[item(1, Shelf::OnShelf), item(2, Shelf::OnShelf)],
            &[],
        );
        assert_eq!(
            list,
            vec![PullEntry {
                instance: NOVEL,
                first_hold: HoldId(1),
                patrons: 1,
                items: vec![ItemId(1), ItemId(2)],
                to_pull: 1,
            }]
        );
    }

    #[test]
    fn three_patrons_and_one_item_pull_one() {
        let holds = [
            hold(1, 100, None, 1),
            hold(2, 101, None, 2),
            hold(3, 102, None, 3),
        ];
        let list = pulled(&holds, &[item(1, Shelf::OnShelf)], &[]);
        assert_eq!((list[0].patrons, list[0].to_pull), (3, 1));
    }

    #[test]
    fn a_hold_for_one_item_on_loan_pulls_nothing_from_the_shelf() {
        let list = pulled(
            &[hold(1, 100, Some(1), 1)],
            &[item(1, Shelf::OnLoan), item(2, Shelf::OnShelf)],
            &[],
        );
        assert!(list.is_empty());
    }

    #[test]
    fn a_hold_for_one_item_and_one_for_any_count_each_item_once() {
        let list = pulled(
            &[hold(1, 100, Some(1), 1), hold(2, 101, None, 2)],
            &[item(1, Shelf::OnShelf), item(2, Shelf::OnShelf)],
            &[],
        );
        assert_eq!(list[0].items, vec![ItemId(1), ItemId(2)]);
        assert_eq!(list[0].to_pull, 2);
    }

    #[test]
    fn items_out_of_circulation_in_transfer_or_waiting_do_not_count() {
        let items = [
            item(1, Shelf::OnLoan),
            item(2, Shelf::OutOfCirculation),
            item(3, Shelf::InTransfer),
            item(4, Shelf::WaitingForHold),
            item(5, Shelf::OnShelf),
        ];
        let list = pulled(&[hold(1, 100, None, 1)], &items, &[]);
        assert_eq!(list[0].items, vec![ItemId(5)]);
    }

    #[test]
    fn only_holds_placed_within_the_days_count() {
        let mut early = hold(1, 100, None, 1);
        early.placed_on = day("2026-11-30");
        let mut late = hold(2, 101, None, 2);
        late.placed_on = day("2026-12-04");
        assert!(pulled(&[early, late], &[item(1, Shelf::OnShelf)], &[]).is_empty());
        let wider = PullFilter {
            first: day("2026-11-30"),
            ..filter()
        };
        let list = holds_to_pull(&[early, late], &[item(1, Shelf::OnShelf)], &[], wider);
        assert_eq!(list[0].first_hold, HoldId(1));
        // Patrons count every hold in the queue, whatever its day.
        assert_eq!(list[0].patrons, 2);
    }

    #[test]
    fn suspended_and_set_aside_holds_neither_count_nor_add_patrons() {
        let mut suspended = hold(1, 100, None, 1);
        suspended.state = QueueState::Suspended;
        let mut waiting = hold(2, 101, Some(9), 0);
        waiting.state = QueueState::Found(crate::hold::Found::Waiting);
        let holds = [suspended, waiting, hold(3, 102, None, 2)];
        let list = pulled(&holds, &[item(1, Shelf::OnShelf)], &[]);
        assert_eq!((list[0].first_hold, list[0].patrons), (HoldId(3), 1));
        assert!(pulled(&[suspended, waiting], &[item(1, Shelf::OnShelf)], &[]).is_empty());
    }

    #[test]
    fn two_holds_of_one_patron_count_one_patron() {
        let holds = [hold(1, 100, None, 1), hold(2, 100, Some(2), 2)];
        let items = [item(1, Shelf::OnShelf), item(2, Shelf::OnShelf)];
        let list = pulled(&holds, &items, &[]);
        assert_eq!((list[0].patrons, list[0].to_pull), (1, 1));
    }

    #[test]
    fn the_first_hold_is_the_lowest_queue_position_among_the_counted() {
        let holds = [hold(7, 100, None, 2), hold(8, 101, Some(1), 1)];
        let list = pulled(
            &holds,
            &[item(1, Shelf::OnLoan), item(2, Shelf::OnShelf)],
            &[],
        );
        // As in Koha, the first hold may ask for an Item that is not on the shelf.
        assert_eq!(list[0].first_hold, HoldId(8));
    }

    #[test]
    fn swapped_days_count_no_hold() {
        let swapped = PullFilter {
            first: day("2026-12-03"),
            last: day("2026-12-01"),
            branch: None,
        };
        let list = holds_to_pull(
            &[hold(1, 100, None, 1)],
            &[item(1, Shelf::OnShelf)],
            &[],
            swapped,
        );
        assert!(list.is_empty());
    }

    #[test]
    fn a_policy_refused_for_every_branch_leaves_the_list() {
        let dvd = PullItem {
            policy: DVD,
            ..item(2, Shelf::OnShelf)
        };
        let items = [item(1, Shelf::OnShelf), dvd];
        let refused = [holdallowed(Some(DVD), None, "not_allowed")];
        let list = pulled(&[hold(1, 100, None, 1)], &items, &refused);
        assert_eq!(list[0].items, vec![ItemId(1)]);
        // A refusal at one branch alone does not take the Item out.
        let local = [holdallowed(Some(DVD), Some(CENTRAL), "not_allowed")];
        let list = pulled(&[hold(1, 100, None, 1)], &items, &local);
        assert_eq!(list[0].items, vec![ItemId(1), ItemId(2)]);
    }

    #[test]
    fn a_default_refusal_keeps_only_the_policies_allowed_by_name() {
        let dvd = PullItem {
            policy: DVD,
            ..item(2, Shelf::OnShelf)
        };
        let rules = [
            holdallowed(None, None, "not_allowed"),
            holdallowed(Some(DVD), None, "from_any_library"),
        ];
        let list = pulled(
            &[hold(1, 100, None, 1)],
            &[item(1, Shelf::OnShelf), dvd],
            &rules,
        );
        assert_eq!(list[0].items, vec![ItemId(2)]);
    }

    #[test]
    fn a_branch_counts_only_its_own_items() {
        let annex = PullItem {
            branch: ANNEX,
            ..item(2, Shelf::OnShelf)
        };
        let other = PullItem {
            id: ItemId(3),
            instance: ATLAS,
            branch: ANNEX,
            ..item(3, Shelf::OnShelf)
        };
        let holds = [
            hold(1, 100, None, 1),
            hold(2, 101, None, 2),
            PullHold {
                instance: ATLAS,
                ..hold(3, 102, None, 1)
            },
        ];
        let items = [item(1, Shelf::OnShelf), annex, other];
        let all = pulled(&holds, &items, &[]);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].to_pull, 2);
        let central = PullFilter {
            branch: Some(CENTRAL),
            ..filter()
        };
        let list = holds_to_pull(&holds, &items, &[], central);
        assert_eq!(list.len(), 1);
        assert_eq!(
            (list[0].items.clone(), list[0].to_pull),
            (vec![ItemId(1)], 1)
        );
    }

    #[test]
    fn a_request_for_any_edition_is_pulled_once_whatever_the_branch() {
        let request = |id, instance, priority, year| PullHold {
            instance,
            request: Some(PullRequest {
                id: RequestId(1),
                year,
            }),
            ..hold(id, 100, None, priority)
        };
        let of_atlas = PullItem {
            instance: ATLAS,
            branch: ANNEX,
            ..item(2, Shelf::OnShelf)
        };
        let items = [item(1, Shelf::OnShelf), of_atlas];
        let rows = |holds: &[PullHold], branch| -> Vec<(InstanceId, u32)> {
            let filter = PullFilter { branch, ..filter() };
            holds_to_pull(holds, &items, &[], filter)
                .into_iter()
                .map(|row| (row.instance, row.patrons))
                .collect()
        };
        // Fewest people ahead, and then the newest edition.
        let ahead = hold(9, 200, None, 1);
        let holds = [
            ahead,
            request(1, NOVEL, 2, Some(2019)),
            request(2, ATLAS, 1, Some(1985)),
        ];
        assert_eq!(rows(&holds, None), [(NOVEL, 1), (ATLAS, 1)]);
        let holds = [
            request(1, NOVEL, 1, Some(2019)),
            request(2, ATLAS, 1, Some(1985)),
        ];
        assert_eq!(rows(&holds, None), [(NOVEL, 1)]);
        assert_eq!(rows(&holds, Some(CENTRAL)), [(NOVEL, 1)]);
        // The other branch does not bring a second edition.
        assert_eq!(rows(&holds, Some(ANNEX)), []);
        // An edition with nothing on the shelf does not keep the others from the list.
        let lent = [item(1, Shelf::OnLoan), of_atlas];
        let pulled = holds_to_pull(&holds, &lent, &[], filter());
        assert_eq!(
            pulled.iter().map(|row| row.instance).collect::<Vec<_>>(),
            [ATLAS]
        );
    }

    /// One branch pulls: each hold at the branch designated for it, and an Instance with a
    /// hold not answered yet as in the list of every branch.
    #[test]
    fn a_designated_hold_shows_only_at_its_branch() {
        let holds = [
            hold(1, 1, None, 1),
            hold(2, 2, None, 2),
            hold(3, 3, None, 3),
        ];
        let away = PullItem {
            branch: ANNEX,
            ..item(3, Shelf::OnShelf)
        };
        let items = [item(1, Shelf::OnShelf), item(2, Shelf::OnShelf), away];
        let list = |branch: Option<BranchId>, designated: &Designated| {
            let filter = PullFilter { branch, ..filter() };
            holds_to_pull_by_one(&holds, &items, &[], filter, designated)
                .into_iter()
                .map(|entry| (entry.first_hold.0, entry.to_pull, entry.items.len()))
                .collect::<Vec<_>>()
        };
        let mut designated =
            Designated::from([(HoldId(1), Some(ANNEX)), (HoldId(2), Some(CENTRAL))]);
        assert_eq!(list(None, &designated), [(1, 3, 3)]);
        designated.insert(HoldId(3), None);
        assert_eq!(list(None, &designated), [(1, 2, 3)]);
        assert_eq!(list(Some(ANNEX), &designated), [(1, 1, 1)]);
        assert_eq!(list(Some(CENTRAL), &designated), [(2, 1, 2)]);
        // The copy left the shelf of the branch, and no other was designated yet.
        let designated = holds.iter().map(|hold| (hold.id, None)).collect();
        assert!(list(None, &designated).is_empty());
    }

    /// Of a request for any edition, one branch pulls one edition: the one an edition with no
    /// branch to send it does not take.
    #[test]
    fn a_designated_request_for_any_edition_is_pulled_at_one_branch() {
        let request = |id, instance, priority| PullHold {
            instance,
            request: Some(PullRequest {
                id: RequestId(1),
                year: None,
            }),
            ..hold(id, 100, None, priority)
        };
        let holds = [request(1, NOVEL, 1), request(2, ATLAS, 2)];
        let items = [
            item(1, Shelf::OnShelf),
            PullItem {
                instance: ATLAS,
                branch: ANNEX,
                ..item(2, Shelf::OnShelf)
            },
        ];
        let list = |branch: Option<BranchId>, designated: &Designated| {
            let filter = PullFilter { branch, ..filter() };
            holds_to_pull_by_one(&holds, &items, &[], filter, designated)
                .into_iter()
                .map(|entry| (entry.instance, entry.to_pull))
                .collect::<Vec<_>>()
        };
        let both = Designated::from([(HoldId(1), Some(CENTRAL)), (HoldId(2), Some(ANNEX))]);
        assert_eq!(list(None, &both), [(NOVEL, 1)]);
        assert_eq!(list(Some(ANNEX), &both), []);
        let second = Designated::from([(HoldId(1), None), (HoldId(2), Some(ANNEX))]);
        assert_eq!(list(None, &second), [(ATLAS, 1)]);
        assert_eq!(list(Some(ANNEX), &second), [(ATLAS, 1)]);
    }
}
