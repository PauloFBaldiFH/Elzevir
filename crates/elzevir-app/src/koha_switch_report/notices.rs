// SPDX-License-Identifier: GPL-3.0-or-later
//! What the switch changes for patrons and Items that Koha did another way, each with how
//! many it touches (docs/specs/migration/koha-cutover.md, item 11c). The three lists speak
//! of settings; this speaks of people and books.

use jiff::civil::{Date, DateTime};
use jiff::{ToSpan, Zoned};
use serde::{Deserialize, Serialize};

use crate::import::koha_sql::{Completed, ItemLeftover};
use crate::koha_migration::{Differences, KohaPlan, PatronMark};
use crate::koha_prefs::{ExpiredPatrons, TurnedOff};
use crate::koha_spelling::CodeKind;
use elzevir_domain::long_overdue::DEFAULT_MAX_DAYS;

use super::losses::{self, CirculationLeft, Outcome, PatronsLeft};

/// The time zone the switch reads the dump's days and hours in (koha-cutover.md, item 4b).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZoneUsed {
    /// Its name, or none for one the computer has without a name.
    pub name: Option<String>,
    /// Whether the library chose it, and not the computer.
    pub chosen: bool,
}

/// One of those changes. It has counts, the names of settings and Koha's codes, and never
/// a patron's value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SwitchNotice {
    /// The time zone every day and hour of the dump is read in.
    TimeZone {
        /// Its name; none for one without a name.
        name: Option<String>,
        /// Whether the library chose it, and not the computer.
        chosen: bool,
    },
    /// Expired patrons are not anonymized until the library turns it on.
    AnonymizationOff {
        /// The days written for the library to turn on.
        days: u32,
        /// Whether Koha locked expired accounts, without which it anonymized none of them.
        locked_first: bool,
        /// The patrons it would reach on the first day.
        patrons: u64,
    },
    /// Items long overdue do not become lost until the library turns it on.
    LongOverdueOff {
        /// The days past due.
        days: u32,
        /// The loans it would reach on the first day.
        loans: u64,
    },
    /// An item type Koha never lent: here each of its Items says so (koha-cutover.md, item
    /// 8c).
    NotForLoanType {
        /// `itemtype`, by which a new Item of the type is known.
        code: String,
        /// `description`.
        name: String,
        /// The Items that got the status.
        marked: u64,
        /// The Items that already had another status, and keep it.
        own_status: u64,
    },
    /// Items that stay in Koha for having no branch or no type, with their loans and holds
    /// (koha-cutover.md, item 8b).
    ItemsWithoutPlace {
        /// Without a branch.
        without_branch: u64,
        /// Without a type.
        without_type: u64,
    },
    /// Patrons with a mark that stopped every loan in Koha: here it is a restriction without
    /// end (koha-patrons.md, item 15b).
    MarkedPatrons {
        /// The mark.
        mark: PatronMark,
        /// The patrons.
        patrons: u64,
    },
    /// Accounts Koha had locked: those of the staff come disabled, and those of the patrons
    /// without the password (koha-patrons.md, item 12c; staff-profiles.md, item 19a).
    LockedAccounts {
        /// Staff accounts.
        staff: u64,
        /// Patrons, those with a staff account included.
        patrons: u64,
    },
    /// Restrictions Koha lifts by itself when the patron pays stay until the staff lift them.
    LiftedByPayment {
        /// The names of their types.
        types: Vec<String>,
        /// The patrons with one.
        patrons: u64,
    },
    /// The limit of loans of an item type counted the types under it together.
    SummedTypes {
        /// The name of the type.
        name: String,
        /// The names of the types under it.
        under: Vec<String>,
    },
    /// Holds for one item type.
    HoldsOfType {
        /// Those that ask for the only Item of the type.
        to_item: u64,
        /// Those that take any Item.
        any: u64,
    },
    /// Holds Koha always kept last, which here take their turn.
    HoldsAlwaysLast {
        /// The holds.
        holds: u64,
    },
    /// Kinds of debt that did not count to the limit, and counted here. Only the reports kept
    /// before migration 488 say it: the switch brings the mark of each kind since.
    DebtsNotCounted {
        /// The names of the kinds.
        kinds: Vec<String>,
        /// The patrons who owe something of them.
        patrons: u64,
    },
    /// Branches where no hold was picked up, which offered it here. Only the reports kept
    /// before migration 487 say it: the switch brings the mark of each branch since.
    BranchesWithoutPickup {
        /// The names of the branches.
        branches: Vec<String>,
    },
    /// Records that stay in Koha: they cannot be read, or were refused.
    RecordsLeft {
        /// The records.
        records: u64,
    },
    /// Items refused while the catalog was written, such as one with a repeated barcode.
    ItemsRefused {
        /// The Items.
        items: u64,
    },
    /// Patrons that stay in Koha, with their loans, holds and debts.
    PatronsLeft(PatronsLeft),
    /// Loans that stay in Koha: here the Item is on the shelf.
    LoansLeft(CirculationLeft),
    /// Holds that stay in Koha.
    HoldsLeft(CirculationLeft),
    /// Groups for which only some of the holds came.
    HoldGroups {
        /// At least two members came.
        partial: u64,
        /// Fewer than two members came.
        unformed: u64,
    },
    /// Categories kept apart by code.
    CategoriesSeparated {
        /// The shared names.
        names: Vec<String>,
    },
    /// Older reports where patron categories of one name became one.
    CategoriesJoined {
        /// The names.
        names: Vec<String>,
    },
    /// Charges and credits of kinds the library made, which come as made by hand.
    ChargesAsManual {
        /// The codes of the kinds.
        kinds: Vec<String>,
        /// The lines.
        lines: u64,
    },
    /// Lines of the accounts that stay in Koha (koha-circulation.md, item 9).
    AccountLinesLeft {
        /// Without an amount, a type or a date that can be read.
        unreadable: u64,
        /// Of no patron: a sale to nobody, or a patron Koha deleted.
        of_nobody: u64,
    },
    /// Koha charged no fines, so the values of its rules do not come (koha-cutover.md, item
    /// 7c).
    FinesOff {
        /// The values.
        values: u64,
    },
    /// Overdue notices Koha sent to the phone, which here have no way to go out (item 7d).
    OverdueByPhone {
        /// The notices of the rules.
        notices: u64,
    },
    /// Staff who get no account, or one without a password (staff-profiles.md, item 20).
    StaffToSetUp {
        /// Without a login the Elzevir accepts.
        without_login: u64,
        /// With an account, but without a password.
        without_password: u64,
    },
    /// Staff profiles that hold a permission given knowingly (staff-profiles.md, item 48).
    ProfilesToConfirm {
        /// Their names, given by the switch or by the library.
        profiles: Vec<String>,
    },
    /// Codes of one kind written in more than one way, brought as their table writes them
    /// (koha-cutover.md, item 4a).
    CodesRespelled {
        /// What the codes name.
        kind: CodeKind,
        /// How many values.
        values: u64,
    },
}

/// The changes the dump tells before anything is written, in the order they are read.
/// `items` is what reading the catalog did to them, and `outcome` what the writer left out,
/// once the switch is over.
#[must_use]
pub fn of_the_dump(
    plan: &KohaPlan,
    off: TurnedOff,
    items: &Completed,
    zone: ZoneUsed,
    outcome: Option<&Outcome>,
) -> Vec<SwitchNotice> {
    let mut notices = vec![SwitchNotice::TimeZone {
        name: zone.name,
        chosen: zone.chosen,
    }];
    if let Some(expired) = off.anonymization {
        notices.push(anonymization(plan, expired));
    }
    if let Some(days) = off.long_overdue {
        notices.push(long_overdue(plan, days));
    }
    notices.extend(items_without_place(items));
    notices.extend(not_for_loan_types(items));
    notices.extend(
        plan.marked
            .iter()
            .map(|(mark, patrons)| SwitchNotice::MarkedPatrons {
                mark: *mark,
                patrons: count(*patrons),
            }),
    );
    notices.extend(locked_accounts(plan));
    differences(&plan.differences, &mut notices);
    notices.extend(losses::notices(plan, items, outcome));
    notices.extend(codes_respelled(plan, items));
    notices
}

fn items_without_place(items: &Completed) -> Option<SwitchNotice> {
    let left = |why| {
        count(
            items
                .left
                .iter()
                .filter(|(_, item)| item.left == Some(why))
                .count(),
        )
    };
    (!items.left.is_empty()).then(|| SwitchNotice::ItemsWithoutPlace {
        without_branch: left(ItemLeftover::NoBranch),
        without_type: left(ItemLeftover::NoType),
    })
}

/// Also the types without Items: a new one of them needs the status too.
fn not_for_loan_types(items: &Completed) -> impl Iterator<Item = SwitchNotice> {
    items
        .not_for_loan
        .iter()
        .map(|found| SwitchNotice::NotForLoanType {
            code: found.code.clone(),
            name: found.name.clone(),
            marked: found.marked,
            own_status: found.own_status,
        })
}

/// What the Elzevir has no place for yet, and the library decides about knowing it.
fn differences(found: &Differences, notices: &mut Vec<SwitchNotice>) {
    if found.patrons_lifted_by_payment > 0 {
        notices.push(SwitchNotice::LiftedByPayment {
            types: found.lifted_by_payment.clone(),
            patrons: count(found.patrons_lifted_by_payment),
        });
    }
    notices.extend(
        found
            .summed_types
            .iter()
            .map(|summed| SwitchNotice::SummedTypes {
                name: summed.name.clone(),
                under: summed.under.clone(),
            }),
    );
    if found.holds_of_type_to_item > 0 || found.holds_of_type > 0 {
        notices.push(SwitchNotice::HoldsOfType {
            to_item: count(found.holds_of_type_to_item),
            any: count(found.holds_of_type),
        });
    }
    if found.holds_always_last > 0 {
        notices.push(SwitchNotice::HoldsAlwaysLast {
            holds: count(found.holds_always_last),
        });
    }
}

fn locked_accounts(plan: &KohaPlan) -> Option<SwitchNotice> {
    let accounts = &plan.staff_accounts.accounts;
    let staff = count(accounts.iter().filter(|account| account.locked).count());
    let patrons = count(plan.locked_patrons);
    (staff > 0 || patrons > 0).then_some(SwitchNotice::LockedAccounts { staff, patrons })
}

fn codes_respelled(plan: &KohaPlan, items: &Completed) -> impl Iterator<Item = SwitchNotice> {
    let mut all = plan.respelled.clone();
    for (kind, values) in &items.respelled {
        *all.entry(*kind).or_default() += values;
    }
    all.into_iter()
        .map(|(kind, values)| SwitchNotice::CodesRespelled { kind, values })
}

pub(super) fn count(items: usize) -> u64 {
    u64::try_from(items).unwrap_or(u64::MAX)
}

/// The day `days` before the dump was read.
fn before(plan: &KohaPlan, days: u32) -> Option<Date> {
    plan.read_on?.checked_sub(i64::from(days).days()).ok()
}

fn anonymization(plan: &KohaPlan, expired: ExpiredPatrons) -> SwitchNotice {
    let days = expired.days();
    let reached = before(plan, days).map_or(0, |limit| {
        plan.patrons
            .iter()
            .filter(|patron| patron.expires.is_some_and(|expires| expires <= limit))
            .count()
    });
    SwitchNotice::AnonymizationOff {
        days,
        locked_first: expired.locked_after.is_some(),
        patrons: count(reached),
    }
}

/// Koha: `misc/cronjobs/longoverdue.pl`, from midnight to midnight.
fn long_overdue(plan: &KohaPlan, days: u32) -> SwitchNotice {
    let (from, until) = (before(plan, DEFAULT_MAX_DAYS), before(plan, days));
    let reached = plan
        .loans
        .iter()
        .filter_map(|loan| due_day(&loan.due))
        .filter(|due| {
            from.is_some_and(|from| *due >= from) && until.is_some_and(|until| *due < until)
        })
        .count();
    SwitchNotice::LongOverdueOff {
        days,
        loans: count(reached),
    }
}

/// The day a loan is due, in the library's zone.
fn due_day(due: &str) -> Option<Date> {
    due.parse::<Zoned>()
        .map(|due| due.date())
        .or_else(|_| due.parse::<DateTime>().map(DateTime::date))
        .ok()
}
