// SPDX-License-Identifier: GPL-3.0-or-later
//! Loans, holds, accounts and returned loans of the dump against the Elzevir
//! (docs/specs/migration/koha-verification.md, items 13 to 16).

use crate::holds::Suspension;
use std::collections::{BTreeMap, BTreeSet};

use crate::koha_migration::{CirculationLeftover, KohaHoldState, KohaPlan};
use crate::patrons::ReadingHistory;

use super::{Cause, Footprint, Table, TableCheck, Unexplained, extras, sorted};

/// A current loan as the Elzevir holds it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FoundLoan {
    /// The patron's `borrowernumber`.
    pub borrowernumber: Option<String>,
    /// Due date and time, as stored.
    pub due: String,
    /// Marked for automatic renewal (automatic-renewal.md, item 20).
    pub auto_renew: bool,
    /// The automatic renewal's stored result, by Koha's name.
    pub auto_renew_result: Option<String>,
}

/// Where a hold of the Elzevir stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldState {
    /// In the queue.
    Queued,
    /// Set aside and waiting at the pickup branch.
    Waiting,
    /// Set aside and travelling to the pickup branch.
    InTransit,
}

/// A current hold as the Elzevir holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundHold {
    /// The hold's own number, absent for a local or older unnumbered hold.
    pub reserve_id: Option<u64>,
    /// The number of the recall it was in Koha (koha-circulation.md, item 25).
    pub recall_id: Option<u64>,
    /// Whether it asks for a loan to be returned sooner.
    pub asks_back: bool,
    /// The patron's `borrowernumber`.
    pub borrowernumber: Option<String>,
    /// Queue or set aside.
    pub state: HoldState,
    /// Place in the queue; 0 when set aside.
    pub priority: i64,
    /// Whether it is suspended, and until when.
    pub suspended: Option<Suspension>,
}

impl From<KohaHoldState> for HoldState {
    fn from(state: KohaHoldState) -> Self {
        match state {
            KohaHoldState::Queued(_) => Self::Queued,
            KohaHoldState::Waiting { .. } => Self::Waiting,
            KohaHoldState::InTransit => Self::InTransit,
        }
    }
}

fn patron_in(found: &Footprint, number: u64) -> bool {
    found.patrons.contains_key(&number.to_string())
}

fn item_in(found: &Footprint, number: u64) -> bool {
    found
        .items
        .get(&number.to_string())
        .is_some_and(|items| !items.is_empty())
}

fn record_in(found: &Footprint, number: &str) -> bool {
    found.records.contains_key(number)
}

pub(super) fn loans(plan: &KohaPlan, found: &Footprint) -> TableCheck {
    let mut check = TableCheck::new(Table::Loans);
    for (number, why) in &plan.loans_left {
        check.in_dump += 1;
        check.explain(Cause::Circulation(*why), &number.to_string());
    }
    // Who each Item is lent to in the dump, to explain a second loan of the same Item.
    let mut lent_to: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
    for loan in &plan.loans {
        lent_to
            .entry(loan.item.itemnumber)
            .or_default()
            .insert(loan.borrowernumber);
    }
    let mut seen = BTreeSet::new();
    for loan in &plan.loans {
        check.in_dump += 1;
        let number = loan.issue_id.to_string();
        let item = loan.item.itemnumber.to_string();
        let stored = found.loans.get(&item).map_or(&[][..], Vec::as_slice);
        let borrower = loan.borrowernumber.to_string();
        if let Some(stored) = stored
            .iter()
            .find(|stored| stored.borrowernumber.as_deref() == Some(borrower.as_str()))
        {
            check.arrived += 1;
            if stored.due != loan.due {
                check.differ(&number, Unexplained::Field("date_due"));
            }
            if stored.auto_renew != loan.auto_renew {
                check.differ(&number, Unexplained::Field("auto_renew"));
            }
            if stored.auto_renew_result != loan.auto_renew_result {
                check.differ(&number, Unexplained::Field("auto_renew_error"));
            }
        } else if !patron_in(found, loan.borrowernumber) {
            check.explain(Cause::PatronLeftOut, &number);
        } else if !item_in(found, loan.item.itemnumber) {
            check.explain(Cause::ItemLeftOut, &number);
        } else if !found.branches.contains_key(&loan.branch) {
            check.explain(Cause::UnknownBranch(loan.branch.clone()), &number);
        } else if stored.iter().any(|stored| {
            stored
                .borrowernumber
                .as_deref()
                .and_then(|other| other.parse().ok())
                .is_some_and(|other| {
                    lent_to
                        .get(&loan.item.itemnumber)
                        .is_some_and(|to| to.contains(&other))
                })
        }) {
            check.explain(Cause::ItemOnLoan, &number);
        } else if stored.is_empty() {
            check.differ(&number, Unexplained::Missing);
        } else {
            check.differ(&number, Unexplained::Field("borrowernumber"));
        }
        seen.insert(item);
    }
    let seen: BTreeSet<&str> = seen.iter().map(String::as_str).collect();
    for (item, _) in found
        .loans
        .iter()
        .filter(|(item, _)| !seen.contains(item.as_str()))
    {
        check.differ(item, Unexplained::ExtraBy("itemnumber"));
    }
    sorted(check)
}

/// Why a hold that the dump brings is not in the Elzevir.
fn hold_cause(plan_hold: &crate::koha_migration::KohaHold, found: &Footprint) -> Option<Cause> {
    let needs_item = plan_hold.item_level || !matches!(plan_hold.state, KohaHoldState::Queued(_));
    if !patron_in(found, plan_hold.borrowernumber) {
        Some(Cause::PatronLeftOut)
    } else if !record_in(found, &plan_hold.biblionumber.to_string()) {
        Some(Cause::RecordLeftOut)
    } else if needs_item
        && plan_hold
            .item
            .as_ref()
            .is_some_and(|item| !item_in(found, item.itemnumber))
    {
        Some(Cause::ItemLeftOut)
    } else if !found.branches.contains_key(&plan_hold.pickup) {
        Some(Cause::UnknownBranch(plan_hold.pickup.clone()))
    } else {
        None
    }
}

/// Why a booking that the dump brings is not in the Elzevir.
fn booking_cause(booking: &crate::koha_migration::KohaBooking, found: &Footprint) -> Option<Cause> {
    if !patron_in(found, booking.borrowernumber) {
        Some(Cause::PatronLeftOut)
    } else if !record_in(found, &booking.biblionumber.to_string()) {
        Some(Cause::RecordLeftOut)
    } else if !item_in(found, booking.item.itemnumber) {
        Some(Cause::ItemLeftOut)
    } else if !found.branches.contains_key(&booking.pickup) {
        Some(Cause::UnknownBranch(booking.pickup.clone()))
    } else {
        None
    }
}

pub(super) fn holds(plan: &KohaPlan, found: &Footprint) -> TableCheck {
    let mut check = TableCheck::new(Table::Holds);
    for (number, why) in &plan.holds_left {
        check.in_dump += 1;
        check.explain(Cause::Circulation(*why), &number.to_string());
    }
    let mut held = BTreeSet::new();
    // Compare the queue positions of the same holds, including two of the same patron.
    let mut queues: BTreeMap<String, Vec<(u32, u64, i64)>> = BTreeMap::new();
    for hold in &plan.holds {
        check.in_dump += 1;
        let number = hold.reserve_id.to_string();
        let record = hold.biblionumber.to_string();
        let borrower = hold.borrowernumber.to_string();
        if !held.insert((record.clone(), hold.reserve_id)) {
            check.explain(Cause::AlreadyHeld, &number);
            continue;
        }
        let stored = found.holds.get(&record).and_then(|holds| {
            holds
                .iter()
                .find(|stored| stored.reserve_id == Some(hold.reserve_id))
        });
        let Some(stored) = stored else {
            match hold_cause(hold, found) {
                Some(cause) => check.explain(cause, &number),
                None => check.differ(&number, Unexplained::Missing),
            }
            continue;
        };
        check.arrived += 1;
        if stored.borrowernumber.as_deref() != Some(borrower.as_str()) {
            check.differ(&number, Unexplained::Field("borrowernumber"));
        } else if stored.state != HoldState::from(hold.state) {
            check.differ(&number, Unexplained::Field("found"));
        } else if stored.suspended != hold.suspended {
            check.differ(&number, Unexplained::Field("suspend"));
        } else if let KohaHoldState::Queued(priority) = hold.state {
            queues
                .entry(record)
                .or_default()
                .push((priority, hold.reserve_id, stored.priority));
        }
    }
    for mut expected in queues.into_values() {
        expected.sort_unstable();
        let mut stored = expected.clone();
        stored.sort_by_key(|(_, _, priority)| *priority);
        for ((_, reserve, _), (_, actual, _)) in expected.iter().zip(stored) {
            if *reserve != actual {
                check.differ(&reserve.to_string(), Unexplained::Field("priority"));
            }
        }
    }
    for (record, holds) in &found.holds {
        for hold in holds.iter().filter(|hold| hold.recall_id.is_none()) {
            if !hold
                .reserve_id
                .is_some_and(|id| held.contains(&(record.clone(), id)))
            {
                check.differ(record, Unexplained::ExtraBy("biblionumber"));
            }
        }
    }
    sorted(check)
}

/// The open recalls, each a hold here (koha-circulation.md, item 25). Its place in the queue is
/// not compared: Koha has none for it.
pub(super) fn recalls(plan: &KohaPlan, found: &Footprint) -> TableCheck {
    let mut check = TableCheck::new(Table::Recalls);
    for (number, why) in &plan.recalls.left {
        check.in_dump += 1;
        check.explain(Cause::Circulation(*why), &number.to_string());
    }
    let mut seen = BTreeSet::new();
    for recall in &plan.recalls.open {
        let hold = &recall.hold;
        check.in_dump += 1;
        seen.insert(hold.reserve_id);
        let number = hold.reserve_id.to_string();
        let stored = (found.holds.get(&hold.biblionumber.to_string()).into_iter())
            .flatten()
            .find(|stored| stored.recall_id == Some(hold.reserve_id));
        let Some(stored) = stored else {
            match hold_cause(hold, found) {
                Some(cause) => check.explain(cause, &number),
                None => check.differ(&number, Unexplained::Missing),
            }
            continue;
        };
        check.arrived += 1;
        if stored.borrowernumber.as_deref() != Some(hold.borrowernumber.to_string().as_str()) {
            check.differ(&number, Unexplained::Field("patron_id"));
        } else if stored.state != HoldState::from(hold.state) {
            check.differ(&number, Unexplained::Field("status"));
        } else if !stored.asks_back
            && stored.state == HoldState::Queued
            && hold.item_level
            && (hold.item.as_ref()).is_some_and(|item| {
                found
                    .loans
                    .get(&item.itemnumber.to_string())
                    .is_some_and(|loans| {
                        (loans.iter()).any(|loan| loan.borrowernumber != stored.borrowernumber)
                    })
            })
        {
            check.differ(&number, Unexplained::Field("item_id"));
        }
    }
    let known = found
        .holds
        .values()
        .flatten()
        .filter_map(|one| one.recall_id);
    for number in known.filter(|number| !seen.contains(number)) {
        check.differ(&number.to_string(), Unexplained::Extra);
    }
    sorted(check)
}

/// The Items in their kits (koha-circulation.md, item 35).
pub(super) fn kits(plan: &KohaPlan, found: &Footprint) -> TableCheck {
    let mut check = TableCheck::new(Table::ItemBundles);
    for (number, why) in &plan.kits.left {
        check.in_dump += 1;
        check.explain(Cause::Circulation(*why), &number.to_string());
    }
    for row in &plan.kits.rows {
        check.in_dump += 1;
        let number = row.item.itemnumber.to_string();
        match found.kits.get(&row.item.itemnumber) {
            Some(kit) => {
                check.arrived += 1;
                if *kit != row.kit.itemnumber {
                    check.differ(&number, Unexplained::Field("host"));
                }
            }
            None if [&row.item, &row.kit]
                .iter()
                .any(|item| !item_in(found, item.itemnumber)) =>
            {
                check.explain(Cause::ItemLeftOut, &number);
            }
            None => check.differ(&number, Unexplained::Missing),
        }
    }
    sorted(check)
}

/// A booking that came from Koha.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FoundBooking {
    /// Its first and last day; `None` once it ended here.
    pub days: Option<(String, String)>,
    /// The patron's `borrowernumber`.
    pub borrowernumber: Option<String>,
}

/// The open bookings (koha-circulation.md, item 31). One the library ended since then is there
/// by its number.
pub(super) fn bookings(plan: &KohaPlan, found: &Footprint) -> TableCheck {
    let mut check = TableCheck::new(Table::Bookings);
    for (number, why) in &plan.bookings.left {
        check.in_dump += 1;
        check.explain(Cause::Circulation(*why), &number.to_string());
    }
    for booking in plan.bookings.rows.iter().filter(|one| one.end.is_none()) {
        check.in_dump += 1;
        let number = booking.booking_id.to_string();
        let Some(stored) = found.bookings.get(&booking.booking_id) else {
            match booking_cause(booking, found) {
                Some(cause) => check.explain(cause, &number),
                None => check.differ(&number, Unexplained::Missing),
            }
            continue;
        };
        check.arrived += 1;
        let Some(days) = &stored.days else {
            continue;
        };
        if stored.borrowernumber.as_deref() != Some(booking.borrowernumber.to_string().as_str()) {
            check.differ(&number, Unexplained::Field("patron_id"));
        } else if *days != (booking.first.to_string(), booking.last.to_string()) {
            check.differ(&number, Unexplained::Field("start_date"));
        }
    }
    sorted(check)
}

/// Each account's balance as Koha computes it, the sum of `amountoutstanding`.
///
/// Koha: `Koha::Account::balance`
pub(super) fn accounts(plan: &KohaPlan, found: &Footprint) -> TableCheck {
    let mut check = TableCheck::new(Table::Accounts);
    let mut seen = BTreeSet::new();
    let numbers: Vec<String> = plan
        .accounts
        .iter()
        .map(|account| account.borrowernumber.to_string())
        .collect();
    for (account, number) in plan.accounts.iter().zip(&numbers) {
        check.in_dump += 1;
        seen.insert(number.as_str());
        let balance: i64 = account.lines.iter().map(|line| line.outstanding.0).sum();
        match found.accounts.get(number) {
            None if account.lines.is_empty() => check.arrived += 1,
            None if !patron_in(found, account.borrowernumber) => {
                check.explain(Cause::PatronLeftOut, number);
            }
            None => check.differ(number, Unexplained::Missing),
            Some(lines) => {
                check.arrived += 1;
                if lines.iter().map(|(_, owed)| owed).sum::<i64>() != balance {
                    check.differ(number, Unexplained::Field("amountoutstanding"));
                }
                if lines.len() != account.lines.len() {
                    check.differ(number, Unexplained::Field("accountlines"));
                }
            }
        }
    }
    extras(&mut check, found.accounts.iter(), &seen);
    sorted(check)
}

/// Each line of the accounts, by what it was worth and what it still owes. The Elzevir does not
/// keep the number Koha gave a line, so each is looked for among those of its patron.
pub(super) fn account_lines(plan: &KohaPlan, found: &Footprint) -> TableCheck {
    let mut check = TableCheck::new(Table::AccountLines);
    for number in &plan.accounts_read.lines_left {
        check.in_dump += 1;
        check.explain(
            Cause::Circulation(CirculationLeftover::Incomplete),
            &number.to_string(),
        );
    }
    for account in &plan.accounts {
        check.in_dump += account.lines.len();
        let Some(stored) = found.accounts.get(&account.borrowernumber.to_string()) else {
            let left_out = !patron_in(found, account.borrowernumber);
            for line in &account.lines {
                let number = line.accountlines_id.to_string();
                if left_out {
                    check.explain(Cause::PatronLeftOut, &number);
                } else {
                    check.differ(&number, Unexplained::Missing);
                }
            }
            continue;
        };
        let mut stored_lines: BTreeMap<(i64, i64), usize> = BTreeMap::new();
        for line in stored {
            *stored_lines.entry(*line).or_default() += 1;
        }
        let mut unmatched = Vec::new();
        for line in &account.lines {
            if take(&mut stored_lines, (line.amount.0, line.outstanding.0)) {
                check.arrived += 1;
            } else {
                unmatched.push(line);
            }
        }
        for line in unmatched {
            let (amount, owed) = (line.amount.0, line.outstanding.0);
            let nearest = (stored_lines.keys().copied())
                .find(|(other, _)| *other == amount)
                .map(|pair| (pair, "amountoutstanding"))
                .or_else(|| {
                    (stored_lines.keys().copied())
                        .find(|(_, other)| *other == owed)
                        .map(|pair| (pair, "amount"))
                });
            let number = line.accountlines_id.to_string();
            match nearest {
                Some((pair, column)) => {
                    take(&mut stored_lines, pair);
                    check.arrived += 1;
                    check.differ(&number, Unexplained::Field(column));
                }
                None => check.differ(&number, Unexplained::Missing),
            }
        }
    }
    sorted(check)
}

/// Takes one line with these amounts away, and says whether there was one.
fn take(lines: &mut BTreeMap<(i64, i64), usize>, amounts: (i64, i64)) -> bool {
    let Some(left) = lines.get_mut(&amounts) else {
        return false;
    };
    *left -= 1;
    if *left == 0 {
        lines.remove(&amounts);
    }
    true
}

pub(super) fn returned(plan: &KohaPlan, found: &Footprint) -> TableCheck {
    let mut check = TableCheck::new(Table::Returned);
    for (number, why) in &plan.returned_left {
        check.in_dump += 1;
        check.explain(Cause::Circulation(*why), &number.to_string());
    }
    let keeping: BTreeSet<u64> = plan
        .patrons
        .iter()
        .filter(|patron| patron.reading_history == ReadingHistory::Kept)
        .map(|patron| patron.borrowernumber)
        .collect();
    let numbers: Vec<String> = plan
        .returned
        .iter()
        .map(|loan| loan.issue_id.to_string())
        .collect();
    let mut seen = BTreeSet::new();
    for (loan, number) in plan.returned.iter().zip(&numbers) {
        check.in_dump += 1;
        seen.insert(number.as_str());
        let Some(with_patron) = found.returned.get(number) else {
            if item_in(found, loan.item.itemnumber) {
                check.differ(number, Unexplained::Missing);
            } else {
                check.explain(Cause::ItemLeftOut, number);
            }
            continue;
        };
        check.arrived += 1;
        let patron = loan
            .borrowernumber
            .and_then(|b| found.patrons.get(&b.to_string()));
        if patron.is_some_and(|patron| patron.anonymized) {
            continue;
        }
        let expected = patron.is_some()
            && loan
                .borrowernumber
                .is_some_and(|number| keeping.contains(&number));
        if *with_patron != expected {
            check.differ(number, Unexplained::Field("borrowernumber"));
        }
    }
    extras(&mut check, found.returned.iter(), &seen);
    sorted(check)
}
