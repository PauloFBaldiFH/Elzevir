// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's recalls (`recalls`), read for the migration
//! (docs/specs/migration/koha-circulation.md, items 24 to 29). Koha keeps them beside the
//! holds; here each open one is a hold that asks for a loan to be returned sooner
//! (docs/specs/circulation/recall.md).

use std::collections::BTreeMap;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use super::circulation::{barcodes, zoned, zoned_from_utc};
use super::dump::{Row, Table};
use super::ended_holds::{KohaEndedHold, KohaHoldEnd};
use super::{CirculationLeftover, KohaHold, KohaHoldState, KohaItem, KohaPlan, number, text};

/// An open recall: the hold it becomes, and when it was asked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaRecall {
    /// The hold, whose `reserve_id` is the `recall_id`.
    pub hold: KohaHold,
    /// `created_date`, in the library's zone.
    pub asked_at: String,
}

/// What reading the recalls gave.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaRecalls {
    /// Whether the module is on after the switch: `UseRecalls` is.
    pub used: bool,
    /// The open recalls, oldest first.
    pub open: Vec<KohaRecall>,
    /// Open recalls the dump does not describe well enough, by `recall_id`.
    pub left: Vec<(u64, CirculationLeftover)>,
    /// Recalls that ended, which come among the ended holds.
    pub ended: usize,
    /// Recalls that ended and that the dump does not describe well enough.
    pub ended_left: usize,
    /// Recalls still open in a Koha with the recalls off, where nobody sees them.
    pub asleep: usize,
}

/// The rows of a Koha that has the recalls off say nothing to anyone, so they stay (item 24).
///
/// Koha: `Koha::Recalls::filter_by_current`, `Koha::Item::can_be_recalled` (`UseRecalls`).
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, zone: &TimeZone, plan: &mut KohaPlan) {
    let mut read = KohaRecalls {
        used: super::transfer_limits::preference(tables, "UseRecalls").as_deref() == Some("1"),
        ..KohaRecalls::default()
    };
    let barcodes = barcodes(tables);
    for row in tables.get(&Table::Recalls).into_iter().flatten() {
        let recall_id = number(text(row, "recall_id").as_deref()).unwrap_or(0);
        let item = number(text(row, "item_id").as_deref()).map(|itemnumber| KohaItem {
            itemnumber,
            barcode: barcodes.get(&itemnumber).cloned(),
        });
        let status = text(row, "status").unwrap_or_default();
        let end = match status.as_str() {
            "fulfilled" => Some(KohaHoldEnd::Filled),
            "cancelled" | "expired" => Some(KohaHoldEnd::Cancelled { reason: None }),
            _ => None,
        };
        if let Some(end) = end {
            match ended(row, recall_id, item, zone, end) {
                Some(hold) => {
                    read.ended += 1;
                    plan.ended_holds.push(hold);
                }
                None => read.ended_left += 1,
            }
        } else if !read.used {
            read.asleep += 1;
        } else {
            match open(row, recall_id, &status, item, zone) {
                Some(recall) => read.open.push(recall),
                None => read.left.push((recall_id, CirculationLeftover::Incomplete)),
            }
        }
    }
    // The one asked first takes its place first, as Koha answers them.
    read.open
        .sort_by(|a, b| (&a.asked_at, a.hold.reserve_id).cmp(&(&b.asked_at, b.hold.reserve_id)));
    plan.recalls = read;
}

/// The day a Koha date and time falls on.
fn day(row: &Row, column: &str) -> Option<Date> {
    super::date(text(row, column).as_deref())
}

/// Items 25 and 26: the hold the recall is.
///
/// Koha: `Koha::Item::check_recalls`, `Koha::Recall::set_waiting`
fn open(
    row: &Row,
    recall_id: u64,
    status: &str,
    item: Option<KohaItem>,
    zone: &TimeZone,
) -> Option<KohaRecall> {
    let asked_at = zoned(text(row, "created_date").as_deref(), zone)?;
    let placed_on = day(row, "created_date")?;
    let last = day(row, "expiration_date");
    let state = match status {
        // The place comes from the day it was asked, once the queue is here.
        "requested" | "overdue" => KohaHoldState::Queued(0),
        "in_transit" => KohaHoldState::InTransit,
        "waiting" => KohaHoldState::Waiting {
            since: day(row, "waiting_date").unwrap_or(placed_on),
            until: last,
        },
        _ => return None,
    };
    let queued = matches!(state, KohaHoldState::Queued(_));
    if !queued && item.is_none() {
        return None;
    }
    Some(KohaRecall {
        hold: KohaHold {
            reserve_id: (recall_id > 0).then_some(recall_id)?,
            borrowernumber: number(text(row, "patron_id").as_deref())?,
            biblionumber: number(text(row, "biblio_id").as_deref())?,
            item,
            item_level: text(row, "item_level").as_deref() == Some("1"),
            pickup: text(row, "pickup_library_id")?,
            placed_on,
            starts_on: None,
            created_at: asked_at.clone(),
            state,
            suspended: None,
            cancellation_requested_at: None,
            desk: None,
            volume: None,
            ends_on: last.filter(|_| queued),
            wanted_until: last.filter(|_| queued),
            note: text(row, "notes")
                .map(|note| note.trim().to_owned())
                .filter(|note| !note.is_empty()),
        },
        asked_at,
    })
}

/// Item 28: `completed_date` is the moment it ended, or the last change of the row.
fn ended(
    row: &Row,
    recall_id: u64,
    item: Option<KohaItem>,
    zone: &TimeZone,
    end: KohaHoldEnd,
) -> Option<KohaEndedHold> {
    Some(KohaEndedHold {
        reserve_id: (recall_id > 0).then_some(recall_id)?,
        recall: true,
        borrowernumber: number(text(row, "patron_id").as_deref()),
        biblionumber: number(text(row, "biblio_id").as_deref())?,
        item,
        pickup: text(row, "pickup_library_id")?,
        placed_on: day(row, "created_date")?,
        ended_at: zoned(text(row, "completed_date").as_deref(), zone)
            .or_else(|| zoned_from_utc(text(row, "timestamp").as_deref(), zone))?,
        end,
    })
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    const DUMP: &str = "\
CREATE TABLE `borrowers` (`borrowernumber` int, `surname` text);
CREATE TABLE `systempreferences` (`variable` varchar(50) NOT NULL, `value` mediumtext);
INSERT INTO `systempreferences` VALUES ('UseRecalls','1');
CREATE TABLE `recalls` (`recall_id` int, `patron_id` int, `created_date` datetime,
  `biblio_id` int, `pickup_library_id` varchar(10), `completed_date` datetime,
  `notes` mediumtext, `status` varchar(20), `timestamp` timestamp, `item_id` int,
  `waiting_date` datetime, `expiration_date` datetime, `completed` tinyint(1),
  `item_level` tinyint(1));
INSERT INTO `recalls` VALUES
  (5,2,'2026-12-03 09:00:00',10,'FICA',NULL,NULL,'requested','2026-12-03 12:00:00',NULL,NULL,'2026-12-30 09:00:00',0,0),
  (3,1,'2026-12-01 10:00:00',10,'FICA',NULL,' Para a prova ','overdue','2026-12-01 13:00:00',7,NULL,NULL,0,1),
  (6,1,'2026-12-01 10:00:00',11,'FICA',NULL,NULL,'waiting','2026-12-05 13:00:00',8,'2026-12-05 10:00:00','2026-12-12 10:00:00',0,0),
  (7,1,'2026-12-01 10:00:00',11,'FICA',NULL,NULL,'in_transit','2026-12-05 13:00:00',9,NULL,NULL,0,0),
  (8,1,'2026-12-01 10:00:00',11,'FICA',NULL,NULL,'waiting','2026-12-05 13:00:00',NULL,'2026-12-05 10:00:00',NULL,0,0),
  (9,1,'2026-11-01 10:00:00',12,'FICA','2026-11-09 08:00:00',NULL,'fulfilled','2026-11-09 11:00:00',7,NULL,NULL,1,0),
  (10,1,'2026-11-01 10:00:00',12,'FICA',NULL,NULL,'expired','2026-11-09 11:00:00',NULL,NULL,NULL,1,0),
  (11,1,NULL,12,'FICA',NULL,NULL,'cancelled','2026-11-09 11:00:00',NULL,NULL,NULL,1,0);
";

    fn plan(dump: &str) -> KohaPlan {
        let zone = TimeZone::get("America/Sao_Paulo").unwrap();
        crate::koha_migration::plan(dump.as_bytes(), date(2026, 12, 15), &zone).unwrap()
    }

    #[test]
    fn an_open_recall_is_a_hold_in_the_order_they_were_asked() {
        let read = plan(DUMP).recalls;
        assert!(read.used);
        let ids: Vec<u64> = read.open.iter().map(|one| one.hold.reserve_id).collect();
        assert_eq!(ids, [3, 6, 7, 5]);
        assert_eq!(read.left, [(8, CirculationLeftover::Incomplete)]);
        let first = &read.open[0];
        assert!(first.asked_at.starts_with("2026-12-01T10:00:00"));
        assert_eq!(first.hold.item.as_ref().unwrap().itemnumber, 7);
        assert!(first.hold.item_level);
        assert_eq!(first.hold.note.as_deref(), Some("Para a prova"));
        assert_eq!(first.hold.state, KohaHoldState::Queued(0));
        let until = Some("2026-12-12".parse().unwrap());
        assert_eq!(
            read.open[1].hold.state,
            KohaHoldState::Waiting {
                since: "2026-12-05".parse().unwrap(),
                until,
            }
        );
        assert_eq!(read.open[2].hold.state, KohaHoldState::InTransit);
        assert_eq!(
            read.open[3].hold.ends_on,
            Some("2026-12-30".parse().unwrap())
        );
    }

    #[test]
    fn one_that_ended_comes_among_the_ended_holds() {
        let plan = plan(DUMP);
        assert_eq!((plan.recalls.ended, plan.recalls.ended_left), (2, 1));
        let ended: Vec<_> = (plan.ended_holds.iter())
            .map(|hold| {
                (
                    hold.reserve_id,
                    hold.recall,
                    &hold.end,
                    hold.ended_at.get(..19).unwrap(),
                )
            })
            .collect();
        assert_eq!(
            ended,
            [
                (9, true, &KohaHoldEnd::Filled, "2026-11-09T08:00:00"),
                (
                    10,
                    true,
                    &KohaHoldEnd::Cancelled { reason: None },
                    "2026-11-09T08:00:00"
                )
            ]
        );
    }

    #[test]
    fn with_the_recalls_off_an_open_one_stays_there() {
        let read = plan(&DUMP.replace("'UseRecalls','1'", "'UseRecalls','0'")).recalls;
        assert!(!read.used && read.open.is_empty() && read.left.is_empty());
        assert_eq!((read.asleep, read.ended), (5, 2));
    }
}
