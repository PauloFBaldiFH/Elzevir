// SPDX-License-Identifier: GPL-3.0-or-later
//! Reads who is outside the ages of their category
//! (docs/specs/circulation/category-ages.md, items 10 to 14).
//!
//! Koha: `Koha::Patrons::search_patrons_to_update_category`, `too_old` and `too_young`.

use elzevir_app::outside_ages::{AgesFilter, CategoryOutside, OutsideAgesReader};
use elzevir_app::pending::PendingError;
use elzevir_domain::category_ages::AgeRange;
use elzevir_domain::patron::PatronCategoryId;
use jiff::civil::Date;
use rusqlite::{Connection, named_params};

use crate::ElzevirStore;

/// Whether patron `p` is over the greatest age of category `c` on the day of [`year`] and
/// [`rest`]: they were born on that day of the year they completed one more, or before it.
/// The texts compare as the days do, and 29 February counts from 1 March on, as in
/// [`elzevir_domain::patron::age_on`].
pub(crate) const OVER: &str = "(c.age_to IS NOT NULL
    AND p.date_of_birth <= printf('%04d-%s', :year - c.age_to - 1, :rest))";

/// The same for the least age.
pub(crate) const UNDER: &str = "(c.age_from IS NOT NULL
    AND p.date_of_birth > printf('%04d-%s', :year - c.age_from, :rest))";

/// The year of `day`, for [`OVER`] and [`UNDER`].
pub(crate) fn year(day: Date) -> i64 {
    i64::from(day.year())
}

/// The month and the day of `day`, for [`OVER`] and [`UNDER`].
pub(crate) fn rest(day: Date) -> String {
    day.strftime("%m-%d").to_string()
}

/// The patrons counted (item 14).
const COUNTED: &str = "p.category_id = c.id AND p.anonymized_at IS NULL
    AND (:branch IS NULL OR p.branch_id = :branch)";

impl OutsideAgesReader for ElzevirStore {
    fn outside_ages(&self, filter: AgesFilter) -> Result<Vec<CategoryOutside>, PendingError> {
        self.readers()
            .read(|c| by_category(c, filter))
            .map_err(|error: rusqlite::Error| PendingError(error.to_string()))
    }

    fn grown_patrons(&self, filter: AgesFilter) -> Result<u64, PendingError> {
        self.readers()
            .read(|c| grown(c, filter))
            .map_err(|error: rusqlite::Error| PendingError(error.to_string()))
    }
}

fn by_category(
    connection: &Connection,
    filter: AgesFilter,
) -> rusqlite::Result<Vec<CategoryOutside>> {
    let whole = |number: i64| u64::try_from(number).unwrap_or(0);
    connection
        .prepare_cached(&format!(
            "SELECT c.id, c.name, c.age_from, c.age_to, n.id, n.name,
                    (SELECT count(*) FROM patrons p WHERE {COUNTED} AND {OVER}),
                    (SELECT count(*) FROM patrons p WHERE {COUNTED} AND {UNDER}),
                    (SELECT count(*) FROM patrons p
                      WHERE {COUNTED} AND p.date_of_birth IS NULL)
             FROM patron_categories c
             LEFT JOIN patron_categories n ON n.id = c.next_category_id
             WHERE (c.age_from IS NOT NULL OR c.age_to IS NOT NULL)
               AND (:waiting IS NULL OR c.id <> :waiting)
             ORDER BY c.name COLLATE NAMES, c.id"
        ))?
        .query_map(
            named_params! {
                ":year": year(filter.day),
                ":rest": rest(filter.day),
                ":branch": filter.branch.map(|branch| branch.0),
                ":waiting": filter.waiting.map(|category| category.0),
            },
            |row| {
                let next: Option<i64> = row.get(4)?;
                Ok(CategoryOutside {
                    category: PatronCategoryId(row.get(0)?),
                    name: row.get(1)?,
                    range: AgeRange {
                        from: row.get(2)?,
                        to: row.get(3)?,
                    },
                    next: match next {
                        Some(next) => Some((PatronCategoryId(next), row.get(5)?)),
                        None => None,
                    },
                    over: whole(row.get(6)?),
                    under: whole(row.get(7)?),
                    unknown: whole(row.get(8)?),
                })
            },
        )?
        .collect()
}

fn grown(connection: &Connection, filter: AgesFilter) -> rusqlite::Result<u64> {
    // The categories come first: each is a range of `patrons_by_category_and_birth`.
    let found: i64 = connection
        .prepare_cached(&format!(
            "SELECT count(*) FROM patron_categories c CROSS JOIN patrons p
             WHERE c.next_category_id IS NOT NULL
               AND (:waiting IS NULL OR c.id <> :waiting)
               AND {COUNTED} AND {OVER}"
        ))?
        .query_row(
            named_params! {
                ":year": year(filter.day),
                ":rest": rest(filter.day),
                ":branch": filter.branch.map(|branch| branch.0),
                ":waiting": filter.waiting.map(|category| category.0),
            },
            |row| row.get(0),
        )?;
    Ok(u64::try_from(found).unwrap_or(0))
}
