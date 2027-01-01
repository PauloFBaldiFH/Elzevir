// SPDX-License-Identifier: GPL-3.0-or-later
//! `patrons.anonymize` (docs/specs/circulation/lgpd.md, items 1 to 7): the patron's personal
//! data leaves the record, the reading history and the audit log, for good.

use std::collections::BTreeSet;

use elzevir_app::commands::WriteRefusal;
use elzevir_app::patrons::{HistoryPart, PatronOutput, PatronRefusal};
use elzevir_data::personal_data::PERSONAL_TABLES;
use elzevir_domain::patron::PatronId;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;

use crate::patrons::refused;
use crate::{CommandFailed, StoreError};

/// The keys of the patron's personal data in a logged command, whatever its shape: the
/// patron form and Koha's migrated patron use the same names.
const PERSONAL_KEYS: &[&str] = &[
    "cardnumber",
    "surname",
    "first_name",
    "preferred_name",
    "cpf",
    "external_id",
    "date_of_birth",
    "email",
    "second_email",
    "phone",
    "mobile_number",
    "address",
    "staff_note",
    "extra",
    "password_hash",
    // The restrictions of a patron who came from Koha, with what the staff wrote.
    "restrictions",
];

/// Item 2: refused while the patron has loans or holds; else every personal field goes,
/// the card number becomes `anon-` and the id, and the OPAC access ends.
///
/// The patron's lists go with their entries, sharees and links, they stop sharing other
/// lists, and entries they added elsewhere stay without them (docs/specs/opac/lists.md,
/// item 27). Koha: `Koha::Virtualshelves::disown_or_delete` with
/// `ListOwnershipUponPatronDeletion` at `delete`, its default.
pub(crate) fn anonymize(
    connection: &Connection,
    patron: PatronId,
) -> Result<PatronOutput, CommandFailed<WriteRefusal>> {
    let has = |sql: &str| -> Result<bool, StoreError> {
        Ok(connection
            .query_row(sql, [patron.0], |_| Ok(()))
            .optional()?
            .is_some())
    };
    if !has("SELECT 1 FROM patrons WHERE id = ?1 AND anonymized_at IS NULL")? {
        return Err(refused(PatronRefusal::UnknownPatron));
    }
    if has("SELECT 1 FROM loans WHERE patron_id = ?1")? {
        return Err(refused(PatronRefusal::HasLoans));
    }
    if has("SELECT 1 FROM holds WHERE patron_id = ?1
            UNION ALL SELECT 1 FROM bookings WHERE patron_id = ?1")?
    {
        return Err(refused(PatronRefusal::HasHolds));
    }
    forget_identity(connection, patron)?;
    // A kept result that shows them is a copy of their data (reports.md, "Kept results").
    crate::reports::library::kept::forget_patron(connection, patron).map_err(StoreError::from)?;
    crate::manual_restrictions::scrub_history(connection, patron).map_err(StoreError::from)?;
    crate::discharges::scrub_history(connection, patron).map_err(StoreError::from)?;
    crate::accounts::scrub_history(connection, patron).map_err(StoreError::from)?;
    crate::return_claims::scrub_history(connection, patron).map_err(StoreError::from)?;
    crate::interlibrary::privacy::forget_patron(connection, patron).map_err(StoreError::from)?;
    // Item 35: their loans and holds in the log, all ended by now.
    crate::patron_loan_log::forget(
        connection,
        patron,
        (HistoryPart::All, crate::patron_loan_log::Reach::Usual),
    )?;
    // Before the ended loans lose the patron, which is how their notes are found.
    crate::loan_notes::forget_patron(connection, patron).map_err(StoreError::from)?;
    // The tables whose treatment the declaration of personal data decides alone (items 22
    // to 27): the history and the ended holds stay without the patron (item 3), a notice
    // keeps what it was about and not where it went (item 4), and the rest goes.
    for sql in PERSONAL_TABLES.iter().filter_map(|table| table.statement) {
        connection
            .execute(sql, [patron.0])
            .map_err(StoreError::from)?;
    }
    crate::hold_cancellation_notice::forget_patron(connection, patron).map_err(StoreError::from)?;
    // Item 2: the record itself stays for statistics and the account.
    connection
        .execute(
            "UPDATE patrons SET cardnumber = 'anon-' || id, surname = '', first_name = NULL,
                    preferred_name = NULL,
                    cpf = NULL, external_id = NULL, date_of_birth = NULL, email = NULL,
                    second_email = NULL, phone = NULL,
                    mobile_number = NULL, address = NULL, staff_note = NULL,
                    password_hash = NULL, password_set_by_staff = 0,
                    notice_language = NULL,
                    reading_history = 0,
                    anonymized_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'),
                    row_version = row_version + 1
             WHERE id = ?1",
            [patron.0],
        )
        .map_err(StoreError::from)?;
    // Their places on routing lists, with each list numbered again
    // (docs/specs/serials/routing-lists.md, item 19).
    crate::routing_list_privacy::anonymize(connection, patron).map_err(StoreError::from)?;
    Ok(PatronOutput::Anonymized(patron))
}

/// Item 5: the audit log loses the personal fields of the patron, found by the card numbers
/// and CPFs they have and had.
pub(crate) fn forget_identity(connection: &Connection, patron: PatronId) -> Result<(), StoreError> {
    let (cardnumber, cpf): (String, Option<String>) = connection.query_row(
        "SELECT cardnumber, cpf FROM patrons WHERE id = ?1",
        [patron.0],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let mut identifiers = BTreeSet::from([cardnumber.clone()]);
    identifiers.extend(cpf);
    identifiers.extend(former_identifiers(connection, patron)?);
    let cards = former_cards(connection, patron)?;
    crate::offline::forget_cards(connection, cards.iter().chain([&cardnumber]))?;
    identifiers.extend(cards);
    scrub_audit_log(connection, identifiers)
}

/// The card numbers and CPFs the patron had before: the logged updates of the record name
/// them.
fn former_identifiers(
    connection: &Connection,
    patron: PatronId,
) -> Result<Vec<String>, StoreError> {
    let mut statement = connection.prepare_cached(
        "SELECT json_extract(command, '$.Patrons.Update.fields.cardnumber'),
                json_extract(command, '$.Patrons.Update.fields.cpf')
         FROM audit_log
         WHERE kind = 'patrons.update'
           AND json_extract(command, '$.Patrons.Update.patron') = ?1",
    )?;
    let rows = statement.query_map([patron.0], |row| {
        Ok([row.get::<_, Option<String>>(0)?, row.get(1)?])
    })?;
    let mut found = Vec::new();
    for pair in rows {
        found.extend(pair?.into_iter().flatten());
    }
    Ok(found)
}

/// The numbers of the patron's replaced cards (docs/specs/circulation/patrons.md, item 30).
fn former_cards(connection: &Connection, patron: PatronId) -> Result<Vec<String>, StoreError> {
    let mut statement = connection
        .prepare_cached("SELECT cardnumber FROM patron_former_cards WHERE patron_id = ?1")?;
    let numbers = statement
        .query_map([patron.0], |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    Ok(numbers)
}

/// Item 5: every logged command that names one of the identifiers loses the personal
/// fields of the patron it describes; the rest of the command stays. An object that is the
/// patron may carry another identifier of theirs (an old card number beside the CPF), which
/// is searched in turn.
fn scrub_audit_log(
    connection: &Connection,
    identifiers: BTreeSet<String>,
) -> Result<(), StoreError> {
    let mut known = identifiers.clone();
    let mut pending: Vec<String> = identifiers.into_iter().collect();
    while let Some(identifier) = pending.pop() {
        let mut changed = Vec::new();
        {
            let mut statement = connection.prepare_cached(
                "SELECT seq, command FROM audit_log WHERE instr(command, ?1) > 0",
            )?;
            let rows = statement.query_map([&identifier], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })?;
            for row in rows {
                let (seq, command) = row?;
                // A command the log cannot parse back was not written by the store; it is
                // left as it is.
                let Ok(mut json) = serde_json::from_str::<Value>(&command) else {
                    continue;
                };
                let mut found = BTreeSet::new();
                if scrub(&mut json, &known, &mut found) {
                    changed.push((seq, json.to_string()));
                }
                for other in found {
                    if known.insert(other.clone()) {
                        pending.push(other);
                    }
                }
            }
        }
        for (seq, command) in changed {
            connection.execute(
                "UPDATE audit_log SET command = ?1 WHERE seq = ?2",
                params![command, seq],
            )?;
        }
    }
    Ok(())
}

/// Empties the personal fields of each object that is the patron (its card number or CPF
/// is one of the identifiers), keeping in `found` the identifiers it had; whether anything
/// changed.
fn scrub(value: &mut Value, identifiers: &BTreeSet<String>, found: &mut BTreeSet<String>) -> bool {
    match value {
        Value::Object(object) => {
            let names_the_patron = ["cardnumber", "cpf"].iter().any(|key| {
                object
                    .get(*key)
                    .and_then(Value::as_str)
                    .is_some_and(|text| identifiers.contains(text))
            });
            let mut changed = false;
            if names_the_patron {
                for key in ["cardnumber", "cpf"] {
                    if let Some(text) = object.get(key).and_then(Value::as_str) {
                        found.insert(text.to_owned());
                    }
                }
                for key in PERSONAL_KEYS {
                    if let Some(field) = object.get_mut(*key)
                        && !field.is_null()
                    {
                        *field = Value::Null;
                        changed = true;
                    }
                }
            }
            for child in object.values_mut() {
                changed |= scrub(child, identifiers, found);
            }
            changed
        }
        Value::Array(items) => {
            // Every item is walked, so no short-circuit.
            let mut changed = false;
            for item in items {
                changed |= scrub(item, identifiers, found);
            }
            changed
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_patron_loses_the_personal_fields() {
        let mut json: Value = serde_json::from_str(
            r#"{"patrons":[{"cardnumber":"A1","surname":"Silva","email":"a@example.org","branch":1},
                          {"cardnumber":"B2","surname":"Silva"}]}"#,
        )
        .unwrap();
        let mut found = BTreeSet::new();
        assert!(scrub(
            &mut json,
            &BTreeSet::from(["A1".to_owned()]),
            &mut found
        ));
        assert_eq!(found, BTreeSet::from(["A1".to_owned()]));
        assert_eq!(
            json.to_string(),
            r#"{"patrons":[{"branch":1,"cardnumber":null,"email":null,"surname":null},{"cardnumber":"B2","surname":"Silva"}]}"#
        );
        assert!(!scrub(
            &mut json,
            &BTreeSet::from(["A1".to_owned()]),
            &mut found
        ));
    }
}
