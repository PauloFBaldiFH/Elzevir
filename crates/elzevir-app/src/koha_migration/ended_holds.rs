// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's ended holds (`old_reserves`) and its cancellation reasons
//! (`HOLD_CANCELLATION`), read for the migration
//! (docs/specs/migration/koha-circulation.md, items 18 to 21).

use std::collections::{BTreeMap, BTreeSet};

use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use super::circulation::{barcodes, row_item, zoned_from_utc};
use super::dump::{Row, Table};
use super::{CirculationLeftover, KohaItem, KohaPlan, date, number, text};
use crate::hold_reasons::MAX_REASON_CHARS;

/// The authorised value category of the reasons.
const REASONS: &str = "HOLD_CANCELLATION";

/// How a Koha hold ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum KohaHoldEnd {
    /// `found` `F`: the patron borrowed it.
    Filled,
    /// `cancellationdate`: cancelled at the desk, in the OPAC or on expiry.
    Cancelled {
        /// The reason's name (item 19).
        reason: Option<String>,
    },
}

/// An ended hold (`old_reserves`), item 18.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaEndedHold {
    /// `reserve_id`, or the `recall_id` of a recall.
    pub reserve_id: u64,
    /// Whether it was a recall, whose numbers are another sequence (item 28).
    #[serde(default)]
    pub recall: bool,
    /// `borrowernumber`; kept only for a patron who keeps a reading history.
    pub borrowernumber: Option<u64>,
    /// `biblionumber`.
    pub biblionumber: u64,
    /// `itemnumber`, the Item asked for or the one that filled it.
    pub item: Option<KohaItem>,
    /// `branchcode`, the pickup branch.
    pub pickup: String,
    /// `reservedate`.
    pub placed_on: Date,
    /// `timestamp`, when it ended, from UTC to the library's zone.
    pub ended_at: String,
    /// How it ended.
    pub end: KohaHoldEnd,
}

/// Reads `old_reserves` and the `HOLD_CANCELLATION` values into the plan.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, zone: &TimeZone, plan: &mut KohaPlan) {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    let mut names = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for row in rows(Table::AuthorisedValues) {
        if text(row, "category").as_deref() != Some(REASONS) {
            continue;
        }
        let Some(code) = text(row, "authorised_value") else {
            continue;
        };
        let name = text(row, "lib").unwrap_or_else(|| code.clone());
        names.insert(code, name.clone());
        if name.chars().count() <= MAX_REASON_CHARS && seen.insert(name.to_lowercase()) {
            plan.cancellation_reasons.push(name);
        } else {
            plan.cancellation_reasons_left += 1;
        }
    }
    let barcodes = barcodes(tables);
    for row in rows(Table::OldReserves) {
        let reserve_id = number(text(row, "reserve_id").as_deref()).unwrap_or(0);
        match ended(row, reserve_id, row_item(row, &barcodes), zone, &names) {
            Some(hold) => plan.ended_holds.push(hold),
            None => plan
                .ended_holds_left
                .push((reserve_id, CirculationLeftover::Incomplete)),
        }
    }
    plan.ended_holds.sort_by_key(|hold| hold.reserve_id);
}

fn ended(
    row: &Row,
    reserve_id: u64,
    item: Option<KohaItem>,
    zone: &TimeZone,
    names: &BTreeMap<String, String>,
) -> Option<KohaEndedHold> {
    let end = if text(row, "found").as_deref() == Some("F") {
        KohaHoldEnd::Filled
    } else {
        text(row, "cancellationdate")?;
        // Koha shows the code itself when no value names it (`strings_map`).
        let reason =
            text(row, "cancellation_reason").map(|code| names.get(&code).cloned().unwrap_or(code));
        KohaHoldEnd::Cancelled { reason }
    };
    Some(KohaEndedHold {
        reserve_id: (reserve_id > 0).then_some(reserve_id)?,
        recall: false,
        borrowernumber: number(text(row, "borrowernumber").as_deref()),
        biblionumber: number(text(row, "biblionumber").as_deref())?,
        item,
        pickup: text(row, "branchcode")?,
        placed_on: date(text(row, "reservedate").as_deref())?,
        ended_at: zoned_from_utc(text(row, "timestamp").as_deref(), zone)?,
        end,
    })
}
