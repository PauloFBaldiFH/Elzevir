// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's open transfers (`branchtransfers`) for the switch
//! (docs/specs/circulation/transfers.md, item 17). An Item travels on at most one in the
//! Elzevir: the one Koha's `get_transfer` gives, when it was sent.

use std::collections::BTreeMap;

use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use super::circulation::{barcodes, row_item, zoned, zoned_from_utc};
use super::dump::{Row, Table};
use super::{KohaItem, KohaPlan, number, text};

/// An open transfer that was sent, by Koha's numbers and codes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaTransfer {
    /// `branchtransfer_id`.
    pub id: u64,
    /// The Item.
    pub item: KohaItem,
    /// `frombranch`.
    pub from: String,
    /// `tobranch`.
    pub to: String,
    /// `reason`, as stored; empty when Koha has none.
    pub reason: String,
    /// `datesent`, in the library's zone.
    pub sent_at: String,
}

/// Why an open transfer does not come.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum TransferLeftover {
    /// A row without an Item, a branch or the day it was sent that it needs.
    Incomplete,
    /// Asked for but never sent (`datesent` empty): the Elzevir has no queued transfers.
    NotSent,
    /// Another open transfer of the Item is the one Koha follows.
    Behind,
    /// No Elzevir Item has its `itemnumber` or barcode, or two do.
    Item,
    /// A branch is not in the migration.
    Branch,
}

/// A transfer as read, with what Koha orders the open ones of an Item by.
struct Read {
    transfer: KohaTransfer,
    requested_at: String,
}

/// Reads the open transfers into the plan: for each Item, the most recently sent, as
/// Koha's `get_transfer` orders them (`datesent` descending, then `daterequested`).
///
/// Koha: `Koha::Item::get_transfer`.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, zone: &TimeZone, plan: &mut KohaPlan) {
    let rows = tables.get(&Table::Transfers).map_or(&[][..], Vec::as_slice);
    let barcodes = barcodes(tables);
    let mut current: BTreeMap<u64, Read> = BTreeMap::new();
    // One that arrived is there for the rotations.
    for row in (rows.iter()).filter(|row| text(row, "datearrived").is_none()) {
        let id = number(text(row, "branchtransfer_id").as_deref()).unwrap_or(0);
        let Some(item) = row_item(row, &barcodes) else {
            plan.transfers_left.push((id, TransferLeftover::Incomplete));
            continue;
        };
        let Some(sent_at) = zoned(text(row, "datesent").as_deref(), zone) else {
            let why = if text(row, "datesent").is_some() {
                TransferLeftover::Incomplete
            } else {
                TransferLeftover::NotSent
            };
            plan.transfers_left.push((id, why));
            continue;
        };
        let (Some(from), Some(to)) = (text(row, "frombranch"), text(row, "tobranch")) else {
            plan.transfers_left.push((id, TransferLeftover::Incomplete));
            continue;
        };
        let read = Read {
            requested_at: zoned_from_utc(text(row, "daterequested").as_deref(), zone)
                .unwrap_or_default(),
            transfer: KohaTransfer {
                id,
                item,
                from,
                to,
                reason: text(row, "reason").unwrap_or_default(),
                sent_at,
            },
        };
        let itemnumber = read.transfer.item.itemnumber;
        match current.get(&itemnumber) {
            Some(kept) if !first(&read, kept) => {
                plan.transfers_left.push((id, TransferLeftover::Behind));
            }
            Some(kept) => {
                plan.transfers_left
                    .push((kept.transfer.id, TransferLeftover::Behind));
                current.insert(itemnumber, read);
            }
            None => {
                current.insert(itemnumber, read);
            }
        }
    }
    plan.transfers = current.into_values().map(|read| read.transfer).collect();
}

/// Whether `read` comes before `kept` in Koha's order.
fn first(read: &Read, kept: &Read) -> bool {
    let sent = |read: &Read| elzevir_domain::moment::stored(&read.transfer.sent_at).ok();
    let key = |read: &Read| {
        (
            std::cmp::Reverse(sent(read)),
            read.requested_at.clone(),
            read.transfer.id,
        )
    };
    key(read) < key(kept)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(cells: &[(&'static str, Option<&str>)]) -> Row {
        cells
            .iter()
            .map(|(column, value)| (*column, value.map(|text| text.as_bytes().to_vec())))
            .collect()
    }

    fn transfer(id: &str, item: Option<&str>, sent: Option<&str>) -> Row {
        row(&[
            ("branchtransfer_id", Some(id)),
            ("itemnumber", item),
            ("daterequested", Some("2026-11-30 12:00:00")),
            ("datesent", sent),
            ("frombranch", Some("CTR")),
            ("tobranch", Some("NRT")),
            ("reason", Some("ReturnToHome")),
        ])
    }

    #[test]
    fn each_item_brings_the_transfer_sent_last() {
        let tables = BTreeMap::from([
            (
                Table::Transfers,
                vec![
                    transfer("1", Some("100"), Some("2026-11-30 09:00:00")),
                    transfer("2", Some("100"), Some("2026-12-01 09:00:00")),
                    transfer("3", Some("100"), Some("2026-11-29 09:00:00")),
                    transfer("4", Some("101"), None),
                    transfer("5", None, Some("2026-12-01 09:00:00")),
                    transfer("6", Some("102"), Some("never")),
                ],
            ),
            (
                Table::Items,
                vec![row(&[
                    ("itemnumber", Some("100")),
                    ("barcode", Some("B100")),
                ])],
            ),
        ]);
        let mut plan = KohaPlan::default();
        read(
            &tables,
            &TimeZone::get("America/Sao_Paulo").unwrap(),
            &mut plan,
        );
        assert_eq!(
            plan.transfers,
            [KohaTransfer {
                id: 2,
                item: KohaItem {
                    itemnumber: 100,
                    barcode: Some("B100".to_owned()),
                },
                from: "CTR".to_owned(),
                to: "NRT".to_owned(),
                reason: "ReturnToHome".to_owned(),
                sent_at: "2026-12-01T09:00:00-03:00[America/Sao_Paulo]".to_owned(),
            }]
        );
        let mut left = plan.transfers_left.clone();
        left.sort_unstable();
        assert_eq!(
            left,
            [
                (1, TransferLeftover::Behind),
                (3, TransferLeftover::Behind),
                (4, TransferLeftover::NotSent),
                (5, TransferLeftover::Incomplete),
                (6, TransferLeftover::Incomplete),
            ]
        );
    }
}
