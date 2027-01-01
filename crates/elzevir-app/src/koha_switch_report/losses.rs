// SPDX-License-Identifier: GPL-3.0-or-later
//! What of the patrons and of the desk does not come, with the reason, for the report of
//! the switch (docs/specs/migration/koha-cutover.md, item 11c). Before the switch it is
//! read from the dump alone; after it, from what the writer said.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::notices::{SwitchNotice, count};
use crate::import::koha_sql::Completed;
use crate::koha_migration::{CirculationLeftover, KohaHold, KohaPlan, Leftover, StaffLeftover};

/// Why a patron stays in Koha, in the words of the report.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatronsLeft {
    /// Without a card number, or with one too long.
    pub without_card: u64,
    /// Without a name, or with one too long.
    pub without_name: u64,
    /// Of a branch or a category the dump does not have.
    pub unknown_place: u64,
    /// With the card number of another patron.
    pub card_taken: u64,
}

impl PatronsLeft {
    /// How many in all.
    #[must_use]
    pub const fn total(&self) -> u64 {
        self.without_card
            .saturating_add(self.without_name)
            .saturating_add(self.unknown_place)
            .saturating_add(self.card_taken)
    }
}

/// Why loans or holds stay in Koha, in the words of the report.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CirculationLeft {
    /// Their patron does not come.
    pub patron: u64,
    /// Their Item, or their record, does not come.
    pub item: u64,
    /// Their branch is not in the dump.
    pub branch: u64,
    /// The row lacks a number or a date, or repeats another.
    pub incomplete: u64,
}

impl CirculationLeft {
    /// How many in all.
    #[must_use]
    pub const fn total(&self) -> u64 {
        self.patron
            .saturating_add(self.item)
            .saturating_add(self.branch)
            .saturating_add(self.incomplete)
    }

    fn of(left: impl IntoIterator<Item = CirculationLeftover>) -> Self {
        let mut found = Self::default();
        for why in left {
            *match why {
                CirculationLeftover::Patron => &mut found.patron,
                CirculationLeftover::Item | CirculationLeftover::Record => &mut found.item,
                CirculationLeftover::Branch => &mut found.branch,
                CirculationLeftover::Incomplete
                | CirculationLeftover::ItemOnLoan
                | CirculationLeftover::UnnumberedHold
                | CirculationLeftover::UnknownState
                | CirculationLeftover::LoanEnded => &mut found.incomplete,
            } += 1;
        }
        found
    }
}

/// What the writer left out, known only after the switch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outcome {
    /// Patrons whose card number another patron has.
    pub cards_taken: usize,
    /// The loans left out, whoever left them.
    pub loans: Vec<CirculationLeftover>,
    /// The holds left out, whoever left them.
    pub holds: Vec<CirculationLeftover>,
    /// Requests with missing members.
    pub partial_groups: usize,
    /// Groups that could not form requests.
    pub unformed_groups: usize,
    /// Records refused besides those that cannot be read.
    pub records: usize,
    /// Items refused besides those without a branch or a type.
    pub items: usize,
    /// The staff profiles that got a permission given knowingly (staff-profiles.md, item 48).
    pub profiles_to_confirm: Vec<String>,
}

/// What is left out as far as the dump tells.
fn foreseen(plan: &KohaPlan, items: &Completed) -> Outcome {
    let patrons: BTreeSet<u64> = plan.patrons.iter().map(|one| one.borrowernumber).collect();
    let branches: BTreeSet<&str> = plan.branches.iter().map(|one| one.code.as_str()).collect();
    let mut loans: Vec<_> = plan.loans_left.iter().map(|(_, why)| *why).collect();
    loans.extend(plan.loans.iter().filter_map(|loan| {
        if !patrons.contains(&loan.borrowernumber) {
            Some(CirculationLeftover::Patron)
        } else if !items.items.contains(&loan.item.itemnumber) {
            Some(CirculationLeftover::Item)
        } else {
            (!branches.contains(loan.branch.as_str())).then_some(CirculationLeftover::Branch)
        }
    }));
    // A recall comes as a hold (koha-circulation.md, item 25).
    let mut holds: Vec<_> = (plan.holds_left.iter())
        .chain(&plan.recalls.left)
        .map(|(_, why)| *why)
        .collect();
    let mut present = BTreeSet::new();
    let left = |hold: &KohaHold| {
        let item_left =
            (hold.item.as_ref()).is_some_and(|item| !items.items.contains(&item.itemnumber));
        if !patrons.contains(&hold.borrowernumber) {
            Some(CirculationLeftover::Patron)
        } else if !items.records.contains(&hold.biblionumber) || item_left {
            Some(CirculationLeftover::Record)
        } else {
            (!branches.contains(hold.pickup.as_str())).then_some(CirculationLeftover::Branch)
        }
    };
    for hold in &plan.holds {
        match left(hold) {
            Some(why) => holds.push(why),
            None => _ = present.insert(hold.reserve_id),
        }
    }
    holds.extend(
        plan.recalls
            .open
            .iter()
            .filter_map(|recall| left(&recall.hold)),
    );
    let mut partial_groups = 0;
    let mut unformed_groups = 0;
    for group in &plan.hold_groups {
        let members = group
            .reserve_ids
            .iter()
            .filter(|id| present.contains(*id))
            .count();
        if members < 2 {
            unformed_groups += 1;
        } else if members < group.reserve_ids.len() {
            partial_groups += 1;
        }
    }
    Outcome {
        loans,
        holds,
        partial_groups,
        unformed_groups,
        ..Outcome::default()
    }
}

/// The notices of what does not come; `outcome` is what the writer said, after the switch.
pub(super) fn notices(
    plan: &KohaPlan,
    items: &Completed,
    outcome: Option<&Outcome>,
) -> Vec<SwitchNotice> {
    let read;
    let outcome = if let Some(outcome) = outcome {
        outcome
    } else {
        read = foreseen(plan, items);
        &read
    };
    let mut notices = Vec::new();
    let records = items.unreadable.saturating_add(count(outcome.records));
    if records > 0 {
        notices.push(SwitchNotice::RecordsLeft { records });
    }
    if outcome.items > 0 {
        notices.push(SwitchNotice::ItemsRefused {
            items: count(outcome.items),
        });
    }
    let patrons = patrons_left(plan, outcome.cards_taken);
    if patrons.total() > 0 {
        notices.push(SwitchNotice::PatronsLeft(patrons));
    }
    let loans = CirculationLeft::of(outcome.loans.iter().copied());
    if loans.total() > 0 {
        notices.push(SwitchNotice::LoansLeft(loans));
    }
    let holds = CirculationLeft::of(outcome.holds.iter().copied());
    if holds.total() > 0 {
        notices.push(SwitchNotice::HoldsLeft(holds));
    }
    if outcome.partial_groups > 0 || outcome.unformed_groups > 0 {
        notices.push(SwitchNotice::HoldGroups {
            partial: count(outcome.partial_groups),
            unformed: count(outcome.unformed_groups),
        });
    }
    notices.extend(categories_separated(plan));
    notices.extend(account_lines_left(plan));
    notices.extend(charges_as_manual(plan));
    notices.extend(fines_off(plan));
    if !plan.overdue_read.by_phone.is_empty() {
        notices.push(SwitchNotice::OverdueByPhone {
            notices: count(plan.overdue_read.by_phone.len()),
        });
    }
    notices.extend(staff(plan, outcome));
    notices
}

fn patrons_left(plan: &KohaPlan, cards_taken: usize) -> PatronsLeft {
    let mut left = PatronsLeft {
        card_taken: count(cards_taken),
        ..PatronsLeft::default()
    };
    for (_, why) in &plan.left {
        *match why {
            Leftover::NoNumber | Leftover::Cardnumber => &mut left.without_card,
            Leftover::Name => &mut left.without_name,
            Leftover::UnknownBranch | Leftover::UnknownCategory => &mut left.unknown_place,
        } += 1;
    }
    left
}

/// Categories with the same name keep their own codes and rules.
fn categories_separated(plan: &KohaPlan) -> Option<SwitchNotice> {
    let mut names: BTreeMap<String, (&str, usize)> = BTreeMap::new();
    for category in &plan.categories {
        names
            .entry(category.name.to_lowercase())
            .or_insert((category.name.as_str(), 0))
            .1 += 1;
    }
    let names: Vec<String> = names
        .into_values()
        .filter(|(_, codes)| *codes > 1)
        .map(|(name, _)| name.to_owned())
        .collect();
    (!names.is_empty()).then_some(SwitchNotice::CategoriesSeparated { names })
}

fn account_lines_left(plan: &KohaPlan) -> Option<SwitchNotice> {
    let read = &plan.accounts_read;
    (!read.lines_left.is_empty()).then(|| SwitchNotice::AccountLinesLeft {
        unreadable: count(read.lines_left.len().saturating_sub(read.lines_of_nobody)),
        of_nobody: count(read.lines_of_nobody),
    })
}

fn charges_as_manual(plan: &KohaPlan) -> Option<SwitchNotice> {
    let kinds = &plan.accounts_read.other_types;
    (!kinds.is_empty()).then(|| SwitchNotice::ChargesAsManual {
        kinds: kinds.keys().cloned().collect(),
        lines: count(kinds.values().sum()),
    })
}

fn fines_off(plan: &KohaPlan) -> Option<SwitchNotice> {
    (!plan.fines_off.is_empty()).then(|| SwitchNotice::FinesOff {
        values: count(plan.fines_off.len()),
    })
}

fn staff(plan: &KohaPlan, outcome: &Outcome) -> Vec<SwitchNotice> {
    let left = |why| plan.staff_left.get(&why).copied().unwrap_or(0);
    let without_login = left(StaffLeftover::NoLogin) + left(StaffLeftover::InvalidLogin);
    let accounts = &plan.staff_accounts.accounts;
    let without_password = accounts
        .iter()
        .filter(|account| account.password_hash.is_none())
        .count();
    let mut notices = Vec::new();
    if without_login > 0 || without_password > 0 {
        notices.push(SwitchNotice::StaffToSetUp {
            without_login: count(without_login),
            without_password: count(without_password),
        });
    }
    if !outcome.profiles_to_confirm.is_empty() {
        notices.push(SwitchNotice::ProfilesToConfirm {
            profiles: outcome.profiles_to_confirm.clone(),
        });
    }
    notices
}
