// SPDX-License-Identifier: GPL-3.0-or-later
//! Reads the enrolments about to end
//! (docs/specs/circulation/expiry-notices.md, items 17 to 22).

use elzevir_app::enrolments_ending::{
    ENDING_PAGE, EndingEnrolment, EndingFilter, EndingOrder, EndingPage, EndingReader,
};
use elzevir_app::pending::PendingError;
use elzevir_domain::patron::PatronId;
use rusqlite::{Connection, named_params};

use crate::ElzevirStore;

/// The patrons on the list, for the rows and for the count; `patrons_by_expiry` finds them.
/// One whose record a discharge closed is not to be renewed
/// (docs/specs/circulation/discharge.md, item 15).
const ON_THE_LIST: &str = "p.anonymized_at IS NULL AND p.expires BETWEEN :from AND :to
      AND (:branch IS NULL OR p.branch_id = :branch)
      AND (:waiting IS NULL OR p.category_id <> :waiting)
      AND NOT EXISTS (SELECT 1 FROM patron_discharges c
                      WHERE c.patron_id = p.id AND c.kind = 'closing'
                        AND c.issued_at IS NOT NULL AND c.reversed_at IS NULL)";

impl EndingReader for ElzevirStore {
    fn enrolments_ending(
        &self,
        filter: EndingFilter,
        order: EndingOrder,
        page: usize,
    ) -> Result<EndingPage, PendingError> {
        self.readers()
            .read(|c| {
                Ok(EndingPage {
                    total: total(c, filter)?,
                    rows: rows(c, filter, order, page)?,
                })
            })
            .map_err(|error: rusqlite::Error| PendingError(error.to_string()))
    }

    fn enrolments_ending_count(&self, filter: EndingFilter) -> Result<u64, PendingError> {
        self.readers()
            .read(|c| total(c, filter))
            .map_err(|error: rusqlite::Error| PendingError(error.to_string()))
    }
}

fn total(connection: &Connection, filter: EndingFilter) -> rusqlite::Result<u64> {
    let found: i64 = connection
        .prepare_cached(&format!(
            "SELECT count(*) FROM patrons p WHERE {ON_THE_LIST}"
        ))?
        .query_row(
            named_params! {
                ":from": filter.from.to_string(),
                ":to": filter.to.to_string(),
                ":branch": filter.branch.map(|branch| branch.0),
                ":waiting": filter.waiting.map(|category| category.0),
            },
            |row| row.get(0),
        )?;
    Ok(u64::try_from(found).unwrap_or(0))
}

fn rows(
    connection: &Connection,
    filter: EndingFilter,
    order: EndingOrder,
    page: usize,
) -> rusqlite::Result<Vec<EndingEnrolment>> {
    let sorted = match order {
        EndingOrder::Day => "p.expires, ",
        EndingOrder::Name => "",
    };
    let whole = |number: usize| i64::try_from(number).unwrap_or(i64::MAX);
    connection
        .prepare_cached(&format!(
            "SELECT p.id, p.surname, coalesce(p.preferred_name, p.first_name), p.cardnumber,
                    c.name, p.expires
             FROM patrons p JOIN patron_categories c ON c.id = p.category_id
             WHERE {ON_THE_LIST}
             ORDER BY {sorted}p.surname COLLATE NAMES, coalesce(p.preferred_name, p.first_name) COLLATE NAMES, p.id
             LIMIT :limit OFFSET :skipped"
        ))?
        .query_map(
            named_params! {
                ":from": filter.from.to_string(),
                ":to": filter.to.to_string(),
                ":branch": filter.branch.map(|branch| branch.0),
                ":waiting": filter.waiting.map(|category| category.0),
                ":limit": whole(ENDING_PAGE),
                ":skipped": whole(page.saturating_sub(1).saturating_mul(ENDING_PAGE)),
            },
            |row| {
                Ok(EndingEnrolment {
                    patron: PatronId(row.get(0)?),
                    surname: row.get(1)?,
                    first_name: row.get(2)?,
                    cardnumber: row.get(3)?,
                    category: row.get(4)?,
                    expires: crate::pending::civil(&row.get::<_, String>(5)?, 5)?.date(),
                })
            },
        )?
        .collect()
}
