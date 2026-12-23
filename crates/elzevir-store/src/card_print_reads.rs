// SPDX-License-Identifier: GPL-3.0-or-later
//! What a print of cards reads of each patron (docs/specs/circulation/patron-cards.md,
//! items 14 and 39): the parts a design may print, never another patron datum.

use elzevir_app::card_batches::{PatronCardData, PrintedValue};
use elzevir_domain::patron::PatronId;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension};

/// The patron's parts, while the patron exists and is not anonymized.
const PATRON: &str =
    "SELECT coalesce(p.preferred_name, p.first_name), p.surname, p.cardnumber, c.name, b.name,
        p.enrolled, p.expires
    FROM patrons p
    JOIN patron_categories c ON c.id = p.category_id
    JOIN branches b ON b.id = p.branch_id
    WHERE p.id = ?1 AND p.anonymized_at IS NULL";

/// The patron's values of the fields printed on cards (item 15), a list field's by its
/// option's label, in the order they were registered.
const FIELDS: &str = "SELECT v.field_id, f.kind, coalesce(o.label, v.text)
    FROM patron_field_values v
    JOIN card_printed_fields printed ON printed.field_id = v.field_id
    JOIN patron_fields f ON f.id = v.field_id
    LEFT JOIN patron_field_options o ON o.id = v.option_id
    WHERE v.patron_id = ?1
    ORDER BY v.field_id, v.id";

/// `patron_fields.kind` of a date field.
const DATE_FIELD: i64 = 2;

/// For each patron, what a card prints of them, or `None` when the patron is gone or
/// anonymized (item 39).
pub(crate) fn read_card_data(
    connection: &Connection,
    patrons: &[PatronId],
) -> Result<Vec<Option<PatronCardData>>, rusqlite::Error> {
    let mut patron_statement = connection.prepare_cached(PATRON)?;
    let mut field_statement = connection.prepare_cached(FIELDS)?;
    let mut read = Vec::with_capacity(patrons.len());
    for patron in patrons {
        let found = patron_statement
            .query_row([patron.0], |row| {
                Ok(PatronCardData {
                    given_name: row.get(0)?,
                    surname: row.get(1)?,
                    card_number: row.get(2)?,
                    category: row.get(3)?,
                    home_branch: row.get(4)?,
                    enrolled: date(&row.get::<_, String>(5)?)?,
                    expires: row
                        .get::<_, Option<String>>(6)?
                        .map(|text| date(&text))
                        .transpose()?,
                    fields: Vec::new(),
                })
            })
            .optional()?;
        let Some(mut data) = found else {
            read.push(None);
            continue;
        };
        let values = field_statement.query_map([patron.0], |row| {
            let field: i64 = row.get(0)?;
            let text: String = row.get(2)?;
            let value = match text.parse::<Date>() {
                Ok(day) if row.get::<_, i64>(1)? == DATE_FIELD => PrintedValue::Date(day),
                _ => PrintedValue::Text(text),
            };
            Ok((field, value))
        })?;
        for value in values {
            let (field, value) = value?;
            match data.fields.last_mut() {
                Some((last, printed)) if *last == field => printed.push(value),
                _ => data.fields.push((field, vec![value])),
            }
        }
        read.push(Some(data));
    }
    Ok(read)
}

/// A stored date (`2027-03-12`).
fn date(text: &str) -> Result<Date, rusqlite::Error> {
    text.parse().map_err(|error: jiff::Error| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(error))
    })
}
