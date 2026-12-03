// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's returned loans (`old_issues`), read for the migration, and the writes of the
//! history (docs/specs/migration/koha-circulation.md, items 14 to 23).

use std::collections::BTreeMap;

use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use super::circulation::{barcodes, row_item, zoned};
use super::dump::{Row, Table};
use super::ended_holds::KohaEndedHold;
use super::local_uses::KohaLocalUse;
use super::{CirculationLeftover, KohaItem, KohaPlan, number, text};

/// Most returned loans, or ended holds, in one write command.
pub const RETURNED_PER_COMMAND: usize = 500;

/// A returned loan (`old_issues`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaReturnedLoan {
    /// `issue_id`.
    pub issue_id: u64,
    /// `borrowernumber`; kept only for a patron who keeps a reading history.
    pub borrowernumber: Option<u64>,
    /// The Item.
    pub item: KohaItem,
    /// `branchcode`, where it was lent.
    pub branch: String,
    /// `checkin_library`, where it came back; else where it was lent.
    pub return_branch: String,
    /// `issuedate`, in the library's zone.
    pub issued_at: String,
    /// `date_due`, in the library's zone.
    pub due: String,
    /// `returndate`, in the library's zone.
    pub returned_at: String,
    /// `renewals_count`.
    pub renewals: u32,
    /// `onsite_checkout`.
    pub on_site: bool,
}

/// One write of returned loans, ended holds and cancellation reasons.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaHistoryBatch {
    /// The returned loans to add.
    pub returned: Vec<KohaReturnedLoan>,
    /// The cancellation reasons to add, by name (item 20).
    #[serde(default)]
    pub reasons: Vec<String>,
    /// The ended holds to add (item 18).
    #[serde(default)]
    pub ended_holds: Vec<KohaEndedHold>,
    /// The in-house uses to add (item 22).
    #[serde(default)]
    pub local_uses: Vec<KohaLocalUse>,
}

/// What a write of returned loans, ended holds and reasons did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaHistoryMigrated {
    /// Returned loans added.
    pub returned: usize,
    /// Of those, the ones that kept their patron.
    pub with_patron: usize,
    /// Returned loans a former run already added.
    pub already_migrated: usize,
    /// Returned loans left out, by `issue_id`.
    pub left: Vec<(u64, CirculationLeftover)>,
    /// Ended holds added.
    pub ended_holds: usize,
    /// Of those, the ones that kept their patron.
    pub ended_with_patron: usize,
    /// Ended holds a former run already added.
    pub ended_already_migrated: usize,
    /// Ended holds left out, by `reserve_id`.
    pub ended_left: Vec<(u64, CirculationLeftover)>,
    /// Cancellation reasons added.
    pub reasons: usize,
    /// Cancellation reasons the library already had, ignoring case.
    pub reasons_existing: usize,
    /// In-house uses added.
    pub local_uses: u64,
    /// In-house uses a former run already added.
    pub local_uses_existing: u64,
    /// In-house uses left out because their Item or branch did not come.
    pub local_uses_left: u64,
}

impl KohaHistoryMigrated {
    /// Adds what another write did.
    pub fn add(&mut self, other: Self) {
        self.returned += other.returned;
        self.with_patron += other.with_patron;
        self.already_migrated += other.already_migrated;
        self.left.extend(other.left);
        self.ended_holds += other.ended_holds;
        self.ended_with_patron += other.ended_with_patron;
        self.ended_already_migrated += other.ended_already_migrated;
        self.ended_left.extend(other.ended_left);
        self.reasons += other.reasons;
        self.reasons_existing += other.reasons_existing;
        self.local_uses += other.local_uses;
        self.local_uses_existing += other.local_uses_existing;
        self.local_uses_left += other.local_uses_left;
    }
}

/// Reads `old_issues` into the plan, oldest first.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, zone: &TimeZone, plan: &mut KohaPlan) {
    let barcodes = barcodes(tables);
    for row in tables.get(&Table::OldIssues).map_or(&[][..], Vec::as_slice) {
        let issue_id = number(text(row, "issue_id").as_deref()).unwrap_or(0);
        match returned(row, issue_id, row_item(row, &barcodes), zone) {
            Some(loan) => plan.returned.push(loan),
            None => plan
                .returned_left
                .push((issue_id, CirculationLeftover::Incomplete)),
        }
    }
    plan.returned.sort_by_key(|loan| loan.issue_id);
}

fn returned(
    row: &Row,
    issue_id: u64,
    item: Option<KohaItem>,
    zone: &TimeZone,
) -> Option<KohaReturnedLoan> {
    let branch = text(row, "branchcode")?;
    Some(KohaReturnedLoan {
        issue_id: (issue_id > 0).then_some(issue_id)?,
        borrowernumber: number(text(row, "borrowernumber").as_deref()),
        item: item?,
        return_branch: text(row, "checkin_library").unwrap_or_else(|| branch.clone()),
        branch,
        issued_at: zoned(text(row, "issuedate").as_deref(), zone)?,
        due: zoned(text(row, "date_due").as_deref(), zone)?,
        returned_at: zoned(text(row, "returndate").as_deref(), zone)?,
        renewals: text(row, "renewals_count")
            .and_then(|count| count.parse().ok())
            .unwrap_or(0),
        on_site: text(row, "onsite_checkout").as_deref() == Some("1"),
    })
}

impl KohaPlan {
    /// The writes of returned loans, then of ended holds, then of in-house uses, at most
    /// [`RETURNED_PER_COMMAND`] each; the first carries the cancellation reasons.
    #[must_use]
    pub fn history_batches(&self) -> Vec<KohaHistoryBatch> {
        let mut batches: Vec<KohaHistoryBatch> =
            self.returned
                .chunks(RETURNED_PER_COMMAND)
                .map(|returned| KohaHistoryBatch {
                    returned: returned.to_vec(),
                    ..KohaHistoryBatch::default()
                })
                .chain(self.ended_holds.chunks(RETURNED_PER_COMMAND).map(|ended| {
                    KohaHistoryBatch {
                        ended_holds: ended.to_vec(),
                        ..KohaHistoryBatch::default()
                    }
                }))
                .chain(
                    self.local_uses
                        .chunks(RETURNED_PER_COMMAND)
                        .map(|uses| KohaHistoryBatch {
                            local_uses: uses.to_vec(),
                            ..KohaHistoryBatch::default()
                        }),
                )
                .collect();
        if !self.cancellation_reasons.is_empty() {
            if batches.is_empty() {
                batches.push(KohaHistoryBatch::default());
            }
            if let Some(first) = batches.first_mut() {
                first.reasons.clone_from(&self.cancellation_reasons);
            }
        }
        batches
    }
}
