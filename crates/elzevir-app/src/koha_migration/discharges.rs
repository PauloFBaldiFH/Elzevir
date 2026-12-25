// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's `discharges`: the statements that a patron owes nothing, and the requests for them
//! (docs/specs/circulation/discharge.md, items 25 and 25a).

use std::collections::BTreeMap;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use super::circulation::zoned_from_utc;
use super::{KohaPatron, Row, number, text};

/// A row of a migrated patron. All of them are closings: Koha has no other kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaDischarge {
    /// `needed`, in the library's zone.
    pub asked: Option<String>,
    /// `validated`, in the library's zone; without it, the request waits.
    pub issued: Option<String>,
    /// When it is said to have been reversed: the day of the switch, for one that no longer
    /// kept the record closed in Koha (item 25a).
    pub reversed: Option<String>,
}

/// The rows by `borrowernumber`, in Koha's order.
type Read = BTreeMap<u64, Vec<KohaDischarge>>;

/// Reads the rows, and how many say neither when they were asked for nor when they were
/// issued.
pub(super) fn read(rows: &[Row], zone: &TimeZone) -> (Read, usize) {
    let mut numbered: Vec<(u64, u64, KohaDischarge)> = Vec::with_capacity(rows.len());
    let mut unreadable = 0;
    for row in rows {
        // `TIMESTAMP`s, in UTC in the dump.
        let moment = |column| zoned_from_utc(text(row, column).as_deref(), zone);
        let discharge = KohaDischarge {
            asked: moment("needed"),
            issued: moment("validated"),
            reversed: None,
        };
        match number(text(row, "borrower").as_deref()) {
            Some(patron) if discharge.asked.is_some() || discharge.issued.is_some() => {
                let order = number(text(row, "discharge_id").as_deref()).unwrap_or(u64::MAX);
                numbered.push((order, patron, discharge));
            }
            _ => unreadable += 1,
        }
    }
    numbered.sort_by_key(|(order, _, _)| *order);
    let mut patrons = Read::new();
    for (_, patron, discharge) in numbered {
        patrons.entry(patron).or_default().push(discharge);
    }
    (patrons, unreadable)
}

/// Gives `patron` its rows: the last statement holds while the restriction does, the others
/// come reversed on `today`, and one request waits, if the record is open. Returns how many
/// requests stay behind.
///
/// Koha: `Koha::Patron::Discharge::is_discharged`, which asks whether the patron is restricted.
pub(super) fn give(
    patron: &mut KohaPatron,
    rows: Vec<KohaDischarge>,
    today: Date,
    zone: &TimeZone,
) -> usize {
    let closed = patron.restrictions.iter().any(|held| held.discharge);
    let last = (rows.iter().enumerate())
        .filter(|(_, row)| row.issued.is_some())
        .max_by_key(|(place, row)| (moment(row.issued.as_deref()), *place))
        .map(|(place, _)| place);
    let switched = today.to_zoned(zone.clone()).ok();
    let mut waits = closed && last.is_some();
    let mut left = 0;
    for (place, mut row) in rows.into_iter().enumerate() {
        if row.issued.is_some() {
            if !(closed && last == Some(place)) {
                // Never before the issue, on the day of the switch itself.
                let issued = moment(row.issued.as_deref());
                row.reversed = switched
                    .iter()
                    .cloned()
                    .chain(issued)
                    .max()
                    .map(|at| at.to_string());
            }
        } else if std::mem::replace(&mut waits, true) {
            left += 1;
            continue;
        }
        patron.discharges.push(row);
    }
    left
}

fn moment(written: Option<&str>) -> Option<jiff::Zoned> {
    written?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, patron: &str, needed: Option<&str>, validated: Option<&str>) -> Row {
        let cell = |value: &str| Some(value.as_bytes().to_vec());
        vec![
            ("discharge_id", cell(id)),
            ("borrower", cell(patron)),
            ("needed", needed.and_then(cell)),
            ("validated", validated.and_then(cell)),
        ]
    }

    #[test]
    fn rows_are_read_in_order_and_in_the_librarys_time() {
        let zone = TimeZone::get("America/Sao_Paulo").unwrap();
        let (read, unreadable) = read(
            &[
                row("2", "7", Some("2026-03-02 01:00:00"), None),
                row("1", "7", None, Some("2026-03-01 15:00:00")),
                row("3", "8", None, None),
            ],
            &zone,
        );
        let [first, second] = &read[&7][..] else {
            panic!("{read:?}");
        };
        assert_eq!(unreadable, 1);
        assert_eq!(
            first.issued.as_deref(),
            Some("2026-03-01T12:00:00-03:00[America/Sao_Paulo]")
        );
        assert_eq!(
            second.asked.as_deref(),
            Some("2026-03-01T22:00:00-03:00[America/Sao_Paulo]")
        );
    }
}
