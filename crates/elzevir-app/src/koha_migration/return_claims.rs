// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's open return claims (`return_claims`) for the switch
//! (docs/specs/circulation/return-claims.md, items 30 to 32). The settled ones stay in Koha,
//! counted by the list of what does not come.

use std::collections::{BTreeMap, BTreeSet};

use jiff::Zoned;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use super::circulation::{barcodes, row_item, zoned_from_utc};
use super::dump::{Row, Table};
use super::{CirculationLeftover, KohaItem, KohaPlan, number, text};
use crate::return_claims::MAX_NOTE_CHARS;

/// An open claim, by Koha's numbers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaClaim {
    /// `id`.
    pub id: u64,
    /// `borrowernumber`.
    pub borrowernumber: u64,
    /// The Item, still on loan to the patron.
    pub item: KohaItem,
    /// `created_on`, in the library's zone.
    pub made_at: String,
    /// `notes`, up to [`MAX_NOTE_CHARS`] characters.
    pub note: Option<String>,
    /// Whether the loan was charged for the loss before the claim, so the Item was already
    /// lost and the claim did not give it its lost status.
    pub lost_before: bool,
    /// Whether the claim charged the patron for the loss.
    pub charged: bool,
}

/// Reads the open claims whose loan is still open into the plan.
///
/// Koha: `Koha::Checkout::claim_returned`.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, zone: &TimeZone, plan: &mut KohaPlan) {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    let barcodes = barcodes(tables);
    let issue = |row: &Row| number(text(row, "issue_id").as_deref());
    let open: BTreeSet<u64> = rows(Table::Issues).iter().filter_map(issue).collect();
    // The first moment each loan was charged for the loss.
    let mut losses: BTreeMap<u64, Zoned> = BTreeMap::new();
    for row in rows(Table::AccountLines) {
        if text(row, "debit_type_code").as_deref() != Some("LOST") {
            continue;
        }
        let at = moment(row, "date", zone).or_else(|| moment(row, "timestamp", zone));
        if let (Some(loan), Some(at)) = (issue(row), at) {
            let first = losses.entry(loan).or_insert_with(|| at.clone());
            if at < *first {
                *first = at;
            }
        }
    }
    for row in rows(Table::ReturnClaims) {
        let id = number(text(row, "id").as_deref()).unwrap_or(0);
        let read = (
            number(text(row, "borrowernumber").as_deref()),
            row_item(row, &barcodes),
            moment(row, "created_on", zone),
        );
        let (Some(borrowernumber), Some(item), Some(made_at)) = read else {
            plan.claims_left.push((id, CirculationLeftover::Incomplete));
            continue;
        };
        let Some(loan) = issue(row).filter(|loan| open.contains(loan)) else {
            plan.claims_left.push((id, CirculationLeftover::LoanEnded));
            continue;
        };
        let charged_at = losses.get(&loan);
        let note = text(row, "notes").map(|note| {
            if note.chars().count() > MAX_NOTE_CHARS {
                plan.claim_notes_cut += 1;
            }
            note.chars().take(MAX_NOTE_CHARS).collect()
        });
        plan.claims.push(KohaClaim {
            id,
            borrowernumber,
            item,
            note,
            lost_before: charged_at.is_some_and(|at| *at < made_at),
            charged: charged_at.is_some_and(|at| *at >= made_at),
            made_at: made_at.to_string(),
        });
    }
}

/// A Koha `TIMESTAMP` as a moment, to compare two of them.
fn moment(row: &Row, column: &str, zone: &TimeZone) -> Option<Zoned> {
    zoned_from_utc(text(row, column).as_deref(), zone)?
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::koha_migration::plan as read_plan;

    /// Loans 1 to 3 are open and loan 9 ended; loan 2 was charged for the loss two days
    /// before its claim, and loan 3 by its claim.
    fn plan() -> KohaPlan {
        let long = "x".repeat(MAX_NOTE_CHARS + 1);
        let dump = format!(
            "CREATE TABLE `borrowers` (`borrowernumber` int);\n\
             CREATE TABLE `items` (`itemnumber` int, `barcode` varchar(20));\n\
             INSERT INTO `items` VALUES (100,'B100'),(101,'B101'),(102,'B102');\n\
             CREATE TABLE `issues` (`issue_id` int, `borrowernumber` int, `itemnumber` int, \
             `date_due` datetime, `branchcode` varchar(10), `issuedate` datetime);\n\
             INSERT INTO `issues` VALUES \
             (1,1,100,'2026-11-20 23:59:00','CTR','2026-11-05 10:00:00'),\
             (2,1,101,'2026-11-20 23:59:00','CTR','2026-11-05 10:00:00'),\
             (3,2,102,'2026-11-20 23:59:00','CTR','2026-11-05 10:00:00');\n\
             CREATE TABLE `accountlines` (`accountlines_id` int, `issue_id` int, \
             `borrowernumber` int, `date` timestamp, `amount` decimal(28,6), \
             `debit_type_code` varchar(80), `amountoutstanding` decimal(28,6), \
             `timestamp` timestamp);\n\
             INSERT INTO `accountlines` VALUES \
             (1,1,1,'2026-11-26 13:00:00','2.0','OVERDUE','2.0','2026-11-26 13:00:00'),\
             (2,2,1,'2026-11-24 13:00:00','9.0','LOST','9.0','2026-11-24 13:00:00'),\
             (3,3,2,'2026-11-26 13:00:00','9.0','LOST','9.0','2026-11-26 13:00:00');\n\
             CREATE TABLE `return_claims` (`id` int, `itemnumber` int, `issue_id` int, \
             `borrowernumber` int, `notes` mediumtext, `created_on` timestamp, \
             `resolution` varchar(80));\n\
             INSERT INTO `return_claims` VALUES \
             (1,100,1,1,'In the book drop','2026-11-26 13:00:00',NULL),\
             (2,101,2,1,NULL,'2026-11-26 13:00:00',NULL),\
             (3,102,3,2,'{long}','2026-11-26 13:00:00',''),\
             (4,100,9,2,NULL,'2026-10-01 13:00:00',NULL),\
             (5,100,NULL,2,NULL,'2026-10-01 13:00:00',NULL),\
             (6,100,1,1,NULL,NULL,NULL),\
             (7,100,8,2,NULL,'2026-10-01 13:00:00','FOUND');\n"
        );
        let zone = TimeZone::get("America/Sao_Paulo").unwrap();
        read_plan(dump.as_bytes(), jiff::civil::date(2026, 11, 27), &zone).unwrap()
    }

    #[test]
    fn an_open_claim_comes_with_its_loan_and_what_it_did() {
        let plan = plan();
        let read: Vec<_> = plan
            .claims
            .iter()
            .map(|claim| (claim.id, claim.lost_before, claim.charged))
            .collect();
        assert_eq!(
            read,
            [(1, false, false), (2, true, false), (3, false, true)]
        );
        assert_eq!(
            plan.claims[0],
            KohaClaim {
                id: 1,
                borrowernumber: 1,
                item: KohaItem {
                    itemnumber: 100,
                    barcode: Some("B100".into()),
                },
                made_at: "2026-11-26T10:00:00-03:00[America/Sao_Paulo]".into(),
                note: Some("In the book drop".into()),
                lost_before: false,
                charged: false,
            }
        );
        let cut = plan.claims[2].note.as_ref().unwrap();
        assert_eq!(cut.chars().count(), MAX_NOTE_CHARS);
        assert_eq!(plan.claim_notes_cut, 1);
    }

    #[test]
    fn a_claim_without_an_open_loan_is_left_out_with_the_reason() {
        assert_eq!(
            plan().claims_left,
            [
                (4, CirculationLeftover::LoanEnded),
                (5, CirculationLeftover::LoanEnded),
                (6, CirculationLeftover::Incomplete),
            ]
        );
    }
}
