// SPDX-License-Identifier: GPL-3.0-or-later
//! The ages of the patron categories, on SQLite: the columns, the change, and the check of
//! a registration and of an edit (docs/specs/circulation/category-ages.md, items 1 to 8).

use elzevir_app::commands::WriteRefusal;
use elzevir_app::patrons::{PatronFields, PatronOutput, PatronRefusal};
use elzevir_domain::category_ages::{AgeRange, BadCategoryAges, CategoryAges, OutsideAges};
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::patrons::refused;
use crate::{CommandFailed, StoreError};

/// Migration 290: the ages of each category; each column is added when it is missing, so
/// the migration may run twice. A category deleted takes no other's next one with it: it
/// cannot be deleted while another names it (item 2).
const COLUMNS: [(&str, &str); 3] = [
    (
        "age_from",
        "ALTER TABLE patron_categories ADD COLUMN age_from INTEGER
             CHECK (age_from BETWEEN 1 AND 150)",
    ),
    (
        "age_to",
        "ALTER TABLE patron_categories ADD COLUMN age_to INTEGER
             CHECK (age_to BETWEEN 0 AND 150)",
    ),
    (
        "next_category_id",
        "ALTER TABLE patron_categories ADD COLUMN next_category_id INTEGER
             REFERENCES patron_categories (id)",
    ),
];

/// Adds the columns of [`COLUMNS`] the table lacks.
pub(crate) fn add_columns(connection: &Connection) -> rusqlite::Result<()> {
    for (column, statement) in COLUMNS {
        let present: bool = connection.query_row(
            "SELECT EXISTS (SELECT 1 FROM pragma_table_info('patron_categories')
                             WHERE name = ?1)",
            [column],
            |row| row.get(0),
        )?;
        if !present {
            connection.execute_batch(statement)?;
        }
    }
    Ok(())
}

/// The ages in the three columns of `row` from `first` on, in the order of [`COLUMNS`].
pub(crate) fn ages(row: &Row<'_>, first: usize) -> rusqlite::Result<CategoryAges> {
    Ok(CategoryAges {
        range: AgeRange {
            from: row.get(first)?,
            to: row.get(first + 1)?,
        },
        next: row.get::<_, Option<i64>>(first + 2)?.map(PatronCategoryId),
    })
}

/// Applies `patrons.set_category_ages`: ages already checked, and a next category that is
/// on file.
///
/// Koha: `admin/categories.pl`.
pub(crate) fn set_category(
    connection: &Connection,
    category: PatronCategoryId,
    ages: CategoryAges,
) -> Result<PatronOutput, CommandFailed<WriteRefusal>> {
    if let Some(next) = ages.next {
        let known: bool = connection
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM patron_categories WHERE id = ?1)",
                [next.0],
                |row| row.get(0),
            )
            .map_err(StoreError::from)?;
        if !known {
            return Err(refused(PatronRefusal::BadCategoryAges(
                BadCategoryAges::Next,
            )));
        }
    }
    let changed = connection
        .execute(
            "UPDATE patron_categories
             SET age_from = ?2, age_to = ?3, next_category_id = ?4,
                 row_version = row_version + 1
             WHERE id = ?1",
            params![
                category.0,
                ages.range.from,
                ages.range.to,
                ages.next.map(|next| next.0),
            ],
        )
        .map_err(StoreError::from)?;
    if changed == 0 {
        return Err(refused(PatronRefusal::UnknownCategory));
    }
    Ok(PatronOutput::CategoryChanged(Some(category)))
}

/// The ages Koha has for a category; where who grows past them goes stays as it is while
/// there is a greatest age (item 22).
pub(crate) fn set_range(
    connection: &Connection,
    category: PatronCategoryId,
    range: AgeRange,
) -> Result<(), StoreError> {
    connection.execute(
        "UPDATE patron_categories
         SET age_from = ?2, age_to = ?3,
             next_category_id = CASE WHEN ?3 IS NULL THEN NULL ELSE next_category_id END,
             row_version = row_version + 1
         WHERE id = ?1",
        params![category.0, range.from, range.to],
    )?;
    Ok(())
}

/// The ages of a category; none for a category that is not on file, which its own check
/// refuses.
pub(crate) fn range_of(
    connection: &Connection,
    category: PatronCategoryId,
) -> Result<AgeRange, StoreError> {
    let range = connection
        .prepare_cached("SELECT age_from, age_to FROM patron_categories WHERE id = ?1")?
        .query_row([category.0], |row| {
            Ok(AgeRange {
                from: row.get(0)?,
                to: row.get(1)?,
            })
        })
        .optional()?;
    Ok(range.unwrap_or_default())
}

/// Where a patron stands about the ages of their category on `today` (item 9).
pub(crate) fn outside(
    connection: &Connection,
    patron: PatronId,
    today: Date,
) -> rusqlite::Result<Option<OutsideAges>> {
    let found: Option<(Option<String>, AgeRange)> = connection
        .prepare_cached(
            "SELECT p.date_of_birth, c.age_from, c.age_to
             FROM patrons p JOIN patron_categories c ON c.id = p.category_id
             WHERE p.id = ?1",
        )?
        .query_row([patron.0], |row| {
            Ok((
                row.get(0)?,
                AgeRange {
                    from: row.get(1)?,
                    to: row.get(2)?,
                },
            ))
        })
        .optional()?;
    Ok(found.and_then(|(born, range)| range.outside(born?.parse().ok(), today)))
}

/// Refuses a person whose age on `day` is not one of the category's (item 5).
///
/// Koha: `members/memberentry.pl` and `opac/opac-memberentry.pl`, `ERROR_age_limitations`.
pub(crate) fn check(
    connection: &Connection,
    fields: &PatronFields,
    day: Date,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let range = range_of(connection, fields.category)?;
    match range.outside(fields.date_of_birth, day) {
        Some(outside) => Err(refused(PatronRefusal::OutsideCategoryAges(outside))),
        None => Ok(()),
    }
}

/// The same for a patron on file, only when the category or the date of birth changes
/// (item 6).
pub(crate) fn check_change(
    connection: &Connection,
    patron: PatronId,
    fields: &PatronFields,
    day: Date,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let kept: bool = connection
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM patrons
                             WHERE id = ?1 AND category_id = ?2 AND date_of_birth IS ?3)",
            params![
                patron.0,
                fields.category.0,
                fields.date_of_birth.map(|born| born.to_string()),
            ],
            |row| row.get(0),
        )
        .map_err(StoreError::from)?;
    if kept {
        Ok(())
    } else {
        check(connection, fields, day)
    }
}
