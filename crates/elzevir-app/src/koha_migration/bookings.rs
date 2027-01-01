// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's bookings (`bookings`) and what it lets be booked, read for the migration
//! (docs/specs/migration/koha-circulation.md, items 30 to 34).

use std::collections::BTreeMap;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use super::circulation::{barcodes, zoned_from_utc};
use super::dump::{Row, Table};
use super::{CirculationLeftover, KohaItem, KohaPlan, number, text};

/// The authorised value category of the reasons.
const REASONS: &str = "BOOKING_CANCELLATION";

/// How a booking ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum KohaBookingEnd {
    /// `completed`: the patron borrowed the Item.
    Collected,
    /// `cancelled`, with the reason's name.
    Cancelled {
        /// The reason.
        reason: Option<String>,
    },
    /// Still `new` after its last day, which Koha leaves so for ever.
    NotCollected,
}

/// A booking (`bookings`), item 31.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaBooking {
    /// `booking_id`.
    pub booking_id: u64,
    /// `patron_id`.
    pub borrowernumber: u64,
    /// `biblio_id`.
    pub biblionumber: u64,
    /// `item_id`.
    pub item: KohaItem,
    /// `pickup_library_id`.
    pub pickup: String,
    /// The day of `start_date`.
    pub first: Date,
    /// The day of `end_date`.
    pub last: Date,
    /// `creation_date`, from UTC to the library's zone.
    pub made_at: String,
    /// When it ended, and how; `None` while it is open.
    pub end: Option<(String, KohaBookingEnd)>,
}

/// What reading the bookings gave.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaBookings {
    /// Whether the module is on after the switch (item 30).
    pub used: bool,
    /// The bookings, open or ended, by their number.
    pub rows: Vec<KohaBooking>,
    /// Bookings the dump does not describe well enough, by `booking_id`.
    pub left: Vec<(u64, CirculationLeftover)>,
    /// Bookings still open in a Koha with the bookings off, where nobody sees them.
    pub asleep: usize,
    /// The item types whose Items are for booking (item 33).
    pub item_types: Vec<String>,
    /// The Items that say so for themselves.
    pub items: Vec<(KohaItem, bool)>,
}

/// Koha ships with `EnableBooking` on and nothing to book, so the module is on only where
/// something may be booked or is (item 30).
///
/// Koha: `Koha::Booking`, `Koha::Item::effective_bookable`
pub(super) fn read(
    tables: &BTreeMap<Table, Vec<Row>>,
    (today, zone): (Date, &TimeZone),
    plan: &mut KohaPlan,
) {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    let on = super::transfer_limits::preference(tables, "EnableBooking").as_deref() == Some("1");
    let barcodes = barcodes(tables);
    let item = |number: u64| KohaItem {
        itemnumber: number,
        barcode: barcodes.get(&number).cloned(),
    };
    let mut read = KohaBookings::default();
    let reasons: BTreeMap<String, String> = rows(Table::AuthorisedValues)
        .iter()
        .filter(|row| text(row, "category").as_deref() == Some(REASONS))
        .filter_map(|row| Some((text(row, "authorised_value")?, text(row, "lib")?)))
        .collect();
    for row in rows(Table::Bookings) {
        let booking_id = number(text(row, "booking_id").as_deref()).unwrap_or(0);
        match booking(row, booking_id, today, zone, &reasons) {
            Some((number, mut booking)) => {
                if booking.end.is_none() && !on {
                    read.asleep += 1;
                    continue;
                }
                booking.item = item(number);
                read.rows.push(booking);
            }
            None => read
                .left
                .push((booking_id, CirculationLeftover::Incomplete)),
        }
    }
    read.rows.sort_by_key(|booking| booking.booking_id);
    read.item_types = rows(Table::ItemTypes)
        .iter()
        .filter(|row| text(row, "bookable").as_deref() == Some("1"))
        .filter_map(|row| text(row, "itemtype"))
        .collect();
    read.items = rows(Table::Items)
        .iter()
        .filter_map(|row| {
            let bookable = text(row, "bookable")? == "1";
            Some((item(number(text(row, "itemnumber").as_deref())?), bookable))
        })
        .collect();
    read.used = on
        && (!read.item_types.is_empty()
            || read.items.iter().any(|(_, bookable)| *bookable)
            || read.rows.iter().any(|booking| booking.end.is_none()));
    plan.bookings = read;
}

/// The `item_id` and the booking of a row.
fn booking(
    row: &Row,
    booking_id: u64,
    today: Date,
    zone: &TimeZone,
    reasons: &BTreeMap<String, String>,
) -> Option<(u64, KohaBooking)> {
    let day = |column: &str| super::date(text(row, column).as_deref());
    let (first, last) = (day("start_date")?, day("end_date")?);
    if booking_id == 0 || last < first {
        return None;
    }
    let made_at = zoned_from_utc(text(row, "creation_date").as_deref(), zone)?;
    let ended = || {
        zoned_from_utc(text(row, "modification_date").as_deref(), zone)
            .unwrap_or_else(|| made_at.clone())
    };
    let end = match text(row, "status").as_deref() {
        Some("completed") => Some((ended(), KohaBookingEnd::Collected)),
        Some("cancelled") => {
            // Koha shows the code itself when no value names it.
            let reason = text(row, "cancellation_reason")
                .map(|code| reasons.get(&code).cloned().unwrap_or(code));
            Some((ended(), KohaBookingEnd::Cancelled { reason }))
        }
        Some("new") if last < today => {
            let over = last.at(23, 59, 59, 0).to_zoned(zone.clone()).ok()?;
            Some((over.to_string(), KohaBookingEnd::NotCollected))
        }
        Some("new") => None,
        _ => return None,
    };
    let item = number(text(row, "item_id").as_deref())?;
    Some((
        item,
        KohaBooking {
            booking_id,
            borrowernumber: number(text(row, "patron_id").as_deref())?,
            biblionumber: number(text(row, "biblio_id").as_deref())?,
            item: KohaItem {
                itemnumber: item,
                barcode: None,
            },
            pickup: text(row, "pickup_library_id")?,
            first,
            last,
            made_at,
            end,
        },
    ))
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    const DUMP: &str = "\
CREATE TABLE `borrowers` (`borrowernumber` int, `surname` text);
CREATE TABLE `systempreferences` (`variable` varchar(50) NOT NULL, `value` mediumtext);
INSERT INTO `systempreferences` VALUES ('EnableBooking','1');
CREATE TABLE `itemtypes` (`itemtype` varchar(10), `description` text, `bookable` int);
INSERT INTO `itemtypes` VALUES ('FICTSIM','Sim',1),('FICTNAO','Não',0);
CREATE TABLE `items` (`itemnumber` int, `biblionumber` int, `barcode` varchar(20),
  `itype` varchar(10), `bookable` tinyint(1));
INSERT INTO `items` VALUES (7,10,'F7','FICTSIM',NULL),(8,10,'F8','FICTSIM',0),
  (9,10,'F9','FICTNAO',1);
CREATE TABLE `authorised_values` (`id` int, `category` varchar(32),
  `authorised_value` varchar(80), `lib` varchar(200));
INSERT INTO `authorised_values` VALUES (1,'BOOKING_CANCELLATION','MUDOU','Mudou de ideia');
CREATE TABLE `bookings` (`booking_id` int, `patron_id` int, `biblio_id` int, `item_id` int,
  `pickup_library_id` varchar(10), `start_date` datetime, `end_date` datetime,
  `creation_date` timestamp, `modification_date` timestamp, `status` varchar(20),
  `cancellation_reason` varchar(80));
INSERT INTO `bookings` VALUES
  (4,1,10,7,'FICA','2026-12-20 00:00:00','2026-12-22 23:59:59','2026-12-01 12:00:00','2026-12-01 12:00:00','new',NULL),
  (1,1,10,7,'FICA','2026-12-01 00:00:00','2026-12-03 23:59:59','2026-11-01 12:00:00','2026-12-01 13:00:00','completed',NULL),
  (2,1,10,9,'FICA','2026-12-05 00:00:00','2026-12-06 23:59:59','2026-11-01 12:00:00','2026-11-02 12:00:00','cancelled','MUDOU'),
  (3,1,10,7,'FICA','2026-12-08 00:00:00','2026-12-09 23:59:59','2026-11-01 12:00:00','2026-11-01 12:00:00','new',NULL),
  (5,1,10,NULL,'FICA','2026-12-24 00:00:00','2026-12-24 23:59:59','2026-12-01 12:00:00','2026-12-01 12:00:00','new',NULL);
";

    fn plan(dump: &str) -> KohaBookings {
        let zone = TimeZone::get("America/Sao_Paulo").unwrap();
        crate::koha_migration::plan(dump.as_bytes(), date(2026, 12, 15), &zone)
            .unwrap()
            .bookings
    }

    #[test]
    fn each_booking_comes_open_or_as_it_ended() {
        let read = plan(DUMP);
        assert!(read.used);
        let ends: Vec<_> = (read.rows.iter())
            .map(|one| {
                let end = one.end.as_ref();
                let end = end.map(|(at, end)| (at.get(..19).unwrap(), end.clone()));
                (one.booking_id, end)
            })
            .collect();
        let reason = Some("Mudou de ideia".to_owned());
        assert_eq!(
            ends,
            [
                (1, Some(("2026-12-01T10:00:00", KohaBookingEnd::Collected))),
                (
                    2,
                    Some(("2026-11-02T09:00:00", KohaBookingEnd::Cancelled { reason }))
                ),
                (
                    3,
                    Some(("2026-12-09T23:59:59", KohaBookingEnd::NotCollected))
                ),
                (4, None),
            ]
        );
        assert_eq!(read.left, [(5, CirculationLeftover::Incomplete)]);
        assert_eq!(read.rows[3].first, date(2026, 12, 20));
        assert_eq!(read.rows[3].item.barcode.as_deref(), Some("F7"));
    }

    #[test]
    fn what_may_be_booked_comes_from_the_types_and_the_items() {
        let read = plan(DUMP);
        assert_eq!(read.item_types, ["FICTSIM"]);
        let items: Vec<_> = (read.items.iter())
            .map(|(item, bookable)| (item.itemnumber, *bookable))
            .collect();
        assert_eq!(items, [(8, false), (9, true)]);
    }

    #[test]
    fn a_koha_that_books_nothing_leaves_the_module_off() {
        let nothing = "\
CREATE TABLE `borrowers` (`borrowernumber` int, `surname` text);
CREATE TABLE `systempreferences` (`variable` varchar(50) NOT NULL, `value` mediumtext);
INSERT INTO `systempreferences` VALUES ('EnableBooking','1');
";
        assert_eq!(plan(nothing), KohaBookings::default());
        let off = plan(&DUMP.replace("'EnableBooking','1'", "'EnableBooking','0'"));
        assert_eq!((off.used, off.asleep, off.rows.len()), (false, 1, 3));
    }
}
