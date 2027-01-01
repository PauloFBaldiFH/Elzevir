// SPDX-License-Identifier: GPL-3.0-or-later
//! `patrons.import_sheet`: a Koha patron spreadsheet, line by line, each in its own
//! savepoint; a preview rolls everything back (docs/specs/circulation/patron-sheet.md).

use std::borrow::Cow;

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::commands::WriteRefusal;
use elzevir_app::patron_fields::{ExtraProblem, ExtraValue, PatronExtra};
use elzevir_app::patron_sheet::{
    EXTERNAL_ID, ExpiryUpdate, GuarantorLeft, LineOutcome, LineRefusal, Matchpoint, SheetImport,
    SheetLine, SheetReport,
};
use elzevir_app::patrons::{
    PatronField, PatronFields, PatronOutput, PatronRefusal, PatronUpdate, ReadingHistory,
};
use elzevir_app::staff_profiles::Reach;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::guarantor::{GuaranteeRule, Guarantor, MAX_GUARANTORS};
use elzevir_domain::patron::{
    Enrolment, PatronCategoryId, PatronFieldId, PatronFieldOptionId, PatronId,
};
use elzevir_domain::patron_form::FormField;
use elzevir_domain::suspension::RestrictionOrigin;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, params};

use crate::cached::CachedStatements;
use crate::koha_migration::{Keyed, key};
use crate::places::{Coded, by_code};
use crate::{CommandFailed, StoreError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;

/// The unit separator between a type's code and an authorised value in `koha_keys`.
const SEPARATOR: char = '\u{1f}';

/// How a line ended, short of a store failure.
enum Ended {
    Done(LineOutcome),
    Refused(LineRefusal),
}

/// A refusal of the patron writer, as the line's.
fn line_refusal(failed: Failed) -> Result<LineRefusal, Failed> {
    let CommandFailed::Rejected(WriteRefusal::Patrons(refusal)) = &failed else {
        return Err(failed);
    };
    Ok(match refusal {
        PatronRefusal::BadField(PatronField::Cardnumber)
        | PatronRefusal::CardnumberTaken
        | PatronRefusal::CardnumberLength => LineRefusal::Cardnumber,
        PatronRefusal::BadField(field) => LineRefusal::Field(*field),
        PatronRefusal::RequiredField(field) => LineRefusal::Required(*field),
        PatronRefusal::CpfTaken => LineRefusal::Field(PatronField::Cpf),
        PatronRefusal::ExternalIdTaken => LineRefusal::Field(PatronField::ExternalId),
        PatronRefusal::UnknownBranch => LineRefusal::Branch,
        PatronRefusal::UnknownCategory => LineRefusal::Category,
        PatronRefusal::BadExtra(_, ExtraProblem::Repeated) => LineRefusal::AttributeRepeated,
        PatronRefusal::BadExtra(_, ExtraProblem::Taken) => LineRefusal::AttributeTaken,
        PatronRefusal::BadExtra(..) => LineRefusal::AttributeValue,
        _ => return Err(failed),
    })
}

/// Applies the import; without `confirm` it writes nothing (item 13).
pub(crate) fn apply(tx: &WriteTx<'_>, import: &SheetImport) -> Result<PatronOutput, Failed> {
    let connection = tx.connection();
    let mut report = SheetReport {
        lines: import
            .refused
            .iter()
            .map(|(number, why)| (*number, LineOutcome::Refused(why.clone())))
            .collect(),
        written: import.confirm,
        ..SheetReport::default()
    };
    let external_id = crate::koha_attributes::kept_external_id_type(connection)?;
    let sight = match tx.actor() {
        Some(actor) => crate::patron_sight::sight(connection, actor)?,
        None => Reach::Everywhere,
    };
    savepoint(connection, "SAVEPOINT sheet")?;
    for line in &import.lines {
        let line = &with_external_id(line, external_id.as_deref());
        savepoint(connection, "SAVEPOINT sheet_line")?;
        match one(tx, &sight, import, line, &mut report) {
            Ok(Ended::Done(outcome)) => {
                savepoint(connection, "RELEASE sheet_line")?;
                report.lines.push((line.number, outcome));
            }
            Ok(Ended::Refused(why)) => {
                savepoint(connection, "ROLLBACK TO sheet_line; RELEASE sheet_line")?;
                report
                    .guarantors_left
                    .retain(|(number, _)| *number != line.number);
                report.lines.push((line.number, LineOutcome::Refused(why)));
            }
            Err(failed) => return Err(failed),
        }
    }
    if !import.confirm {
        savepoint(connection, "ROLLBACK TO sheet")?;
    }
    savepoint(connection, "RELEASE sheet")?;
    report.lines.sort_by_key(|(number, _)| *number);
    Ok(PatronOutput::SheetImported(report))
}

/// The line with the external identifier in its own column when the file gives it, as Koha's
/// does, by the attribute type the switch read it from (item 2).
fn with_external_id<'a>(line: &'a SheetLine, code: Option<&str>) -> Cow<'a, SheetLine> {
    let given = |(name, _): &(String, String)| Some(name.as_str()) == code;
    let Some((_, value)) = line.attributes.iter().find(|pair| given(pair)) else {
        return Cow::Borrowed(line);
    };
    let mut own = line.clone();
    own.cells
        .entry(EXTERNAL_ID.to_owned())
        .or_insert_with(|| value.clone());
    own.attributes.retain(|pair| !given(pair));
    Cow::Owned(own)
}

fn savepoint(connection: &Connection, sql: &str) -> Result<(), StoreError> {
    Ok(connection.execute_batch(sql)?)
}

/// One row of an id, by `sql` with one parameter.
fn id_of(connection: &Connection, sql: &str, value: &str) -> Result<Option<i64>, StoreError> {
    Ok(connection
        .query_row(sql, [value], |row| row.get(0))
        .optional()?)
}

/// The branch of a code the switch kept, or else of a name.
fn branch(connection: &Connection, code: &str) -> Result<Option<i64>, StoreError> {
    match by_code(connection, Coded::Branch, code)? {
        Some(id) => Ok(Some(id)),
        None => id_of(connection, "SELECT id FROM branches WHERE name = ?1", code),
    }
}

/// The category of a code the switch kept, or else of a name.
fn category(connection: &Connection, code: &str) -> Result<Option<(i64, Enrolment)>, StoreError> {
    let id = match key(connection, Keyed::Category, code)? {
        Some(id) => Some(id),
        None => id_of(
            connection,
            "SELECT id FROM patron_categories WHERE name = ?1",
            code,
        )?,
    };
    let Some(id) = id else {
        return Ok(None);
    };
    let enrolment = connection.query_row(
        "SELECT enrolment_months, enrolment_until FROM patron_categories WHERE id = ?1",
        [id],
        |row| {
            let months: Option<u16> = row.get(0)?;
            let until: Option<String> = row.get(1)?;
            Ok(match (months, until.and_then(|day| day.parse().ok())) {
                (Some(months), _) => Enrolment::Months(months),
                (None, Some(day)) => Enrolment::Until(day),
                (None, None) => Enrolment::Months(12),
            })
        },
    )?;
    Ok(Some((id, enrolment)))
}

/// The additional field of a Koha code or a name: its id and kind.
fn field(connection: &Connection, code: &str) -> Result<Option<(i64, i64)>, StoreError> {
    let id = match key(connection, Keyed::AttributeType, code)? {
        Some(id) => Some(id),
        None => id_of(
            connection,
            "SELECT id FROM patron_fields WHERE name = ?1",
            code,
        )?,
    };
    let Some(id) = id else {
        return Ok(None);
    };
    Ok(Some((
        id,
        connection.query_row(
            "SELECT kind FROM patron_fields WHERE id = ?1",
            [id],
            |row| row.get(0),
        )?,
    )))
}

/// The value of an additional field (items 2 and 5).
fn extra(
    connection: &Connection,
    (code, value): &(String, String),
) -> Result<Result<PatronExtra, LineRefusal>, StoreError> {
    let Some((id, kind)) = field(connection, code)? else {
        return Ok(Err(LineRefusal::AttributeType));
    };
    let value = match kind {
        3 => {
            let joined = format!("{code}{SEPARATOR}{value}");
            let option = match key(connection, Keyed::AttributeOption, &joined)? {
                Some(option) => Some(option),
                None => connection
                    .query_row(
                        "SELECT id FROM patron_field_options WHERE field_id = ?1 AND label = ?2",
                        params![id, value],
                        |row| row.get(0),
                    )
                    .optional()?,
            };
            let Some(option) = option else {
                return Ok(Err(LineRefusal::AttributeValue));
            };
            ExtraValue::Option(PatronFieldOptionId(option))
        }
        2 => match value.get(..10).and_then(|day| day.parse::<Date>().ok()) {
            Some(day) => ExtraValue::Date(day),
            None => return Ok(Err(LineRefusal::AttributeValue)),
        },
        _ => ExtraValue::Text(value.clone()),
    };
    Ok(Ok(PatronExtra {
        field: PatronFieldId(id),
        value,
    }))
}

/// The line's additional fields, or the first refusal.
fn extras(
    connection: &Connection,
    line: &SheetLine,
) -> Result<Result<Vec<PatronExtra>, LineRefusal>, StoreError> {
    let mut found = Vec::new();
    for pair in &line.attributes {
        match extra(connection, pair)? {
            Ok(extra) => found.push(extra),
            Err(why) => return Ok(Err(why)),
        }
    }
    Ok(Ok(found))
}

/// The patron the line is (item 6).
fn matched(
    connection: &Connection,
    matchpoint: &Matchpoint,
    line: &SheetLine,
) -> Result<Option<i64>, StoreError> {
    match matchpoint {
        Matchpoint::Cardnumber => match line.get("cardnumber") {
            Some(card) => id_of(
                connection,
                "SELECT id FROM patrons WHERE cardnumber = ?1 AND anonymized_at IS NULL",
                card,
            ),
            None => Ok(None),
        },
        Matchpoint::Field(code)
            if code == EXTERNAL_ID
                || crate::koha_attributes::kept_external_id_type(connection)?.as_ref()
                    == Some(code) =>
        {
            match line.get(EXTERNAL_ID) {
                Some(number) => id_of(
                    connection,
                    "SELECT id FROM patrons WHERE external_id = ?1",
                    number,
                ),
                None => Ok(None),
            }
        }
        Matchpoint::Field(code) => {
            let Some((id, _)) = field(connection, code)? else {
                return Ok(None);
            };
            for pair in &line.attributes {
                let Ok(extra) = extra(connection, pair)? else {
                    continue;
                };
                if extra.field.0 != id {
                    continue;
                }
                let (option, text) = match extra.value {
                    ExtraValue::Option(option) => (Some(option.0), None),
                    ExtraValue::Date(day) => (None, Some(day.to_string())),
                    ExtraValue::Text(text) => (None, Some(text)),
                };
                let holders: Vec<i64> = connection
                    .prepare(
                        "SELECT DISTINCT v.patron_id FROM patron_field_values v
                         JOIN patrons p ON p.id = v.patron_id AND p.anonymized_at IS NULL
                         WHERE v.field_id = ?1 AND v.option_id IS ?2 AND v.text IS ?3
                           AND v.field_id NOT IN (SELECT id FROM patron_fields
                                                  WHERE purpose IS NOT NULL)",
                    )?
                    .query_map(params![id, option, text], |row| row.get(0))?
                    .collect::<rusqlite::Result<_>>()?;
                // Koha: only a value one patron holds matches.
                return Ok(match holders.as_slice() {
                    [one] => Some(*one),
                    _ => None,
                });
            }
            Ok(None)
        }
    }
}

/// One line (items 5 to 11).
fn one(
    tx: &WriteTx<'_>,
    sight: &Reach,
    import: &SheetImport,
    line: &SheetLine,
    report: &mut SheetReport,
) -> Result<Ended, Failed> {
    let connection = tx.connection();
    let refused = |why| Ok(Ended::Refused(why));
    let Some(branch) = branch(connection, line.get("branchcode").unwrap_or_default())? else {
        return refused(LineRefusal::Branch);
    };
    let Some((category, enrolment)) =
        category(connection, line.get("categorycode").unwrap_or_default())?
    else {
        return refused(LineRefusal::Category);
    };
    let patron = matched(connection, &import.options.matchpoint, line)?;
    let elsewhere = match patron {
        Some(id) => crate::patron_sight::out_of_sight(connection, sight, PatronId(id))?.is_some(),
        None => false,
    };
    if elsewhere || !sight.covers(BranchId(branch)) {
        return refused(LineRefusal::OtherBranch);
    }
    // Koha: `Koha::Policy::Patrons::Cardnumber::is_valid`, before `already_in_db`.
    if let Some(card) = line.get("cardnumber")
        && connection
            .query_row(
                "SELECT 1 FROM patrons WHERE cardnumber = ?1 AND id IS NOT ?2",
                params![card, patron],
                |_| Ok(()),
            )
            .optional()
            .map_err(StoreError::from)?
            .is_some()
    {
        return refused(LineRefusal::Cardnumber);
    }
    if patron.is_some() && !import.options.overwrite {
        return Ok(Ended::Done(LineOutcome::AlreadyThere));
    }
    let extras = match extras(connection, line)? {
        Ok(extras) => extras,
        Err(why) => return refused(why),
    };
    let today = import.at.date();
    let written = match patron {
        None => add(tx, line, (branch, category, enrolment), extras, today)?,
        Some(id) => overwrite(tx, import, line, id, (branch, category, enrolment), extras)?,
    };
    let (id, outcome) = match written {
        Ok(done) => done,
        Err(why) => return refused(why),
    };
    after((connection, sight), import, line, id, report)?;
    remember(tx, id)?;
    Ok(Ended::Done(outcome))
}

/// Puts the import in the History of a patron it wrote (item 14a): only the line knows whom.
fn remember(tx: &WriteTx<'_>, patron: i64) -> Result<(), StoreError> {
    tx.connection().execute_cached(
        "INSERT OR IGNORE INTO audit_entities (entity_kind, entity_id, audit_seq)
         VALUES (?1, ?2, ?3)",
        params![AuditEntity::Patron.number(), patron, tx.audit_seq()],
    )?;
    Ok(())
}

type Written = Result<(i64, LineOutcome), LineRefusal>;

/// A new patron (item 8).
fn add(
    tx: &WriteTx<'_>,
    line: &SheetLine,
    (branch, category, enrolment): (i64, i64, Enrolment),
    extra: Vec<PatronExtra>,
    today: Date,
) -> Result<Written, Failed> {
    let connection = tx.connection();
    if line.get("cardnumber").is_none() {
        return Ok(Err(LineRefusal::Cardnumber));
    }
    let mut fields = PatronFields {
        cardnumber: String::new(),
        surname: String::new(),
        first_name: None,
        preferred_name: None,
        second_email: None,
        external_id: None,
        cpf: None,
        date_of_birth: None,
        email: None,
        phone: None,
        mobile_number: None,
        address: None,
        branch: BranchId(branch),
        category: PatronCategoryId(category),
        enrolled: today,
        expires: None,
        staff_note: None,
        reading_history: ReadingHistory::NotKept,
        extra,
    };
    line.overlay(&mut fields, &[]);
    fields.expires = line.expiry(
        ExpiryUpdate::Kept,
        (enrolment, fields.enrolled, today),
        None,
    );
    match crate::patrons::check_form(connection, &fields, &FormField::ALL)
        .and_then(|()| crate::patrons::check_card(connection, &fields.cardnumber, None))
        .and_then(|()| crate::patrons::enrolled(tx, &fields))
    {
        Ok(id) => {
            set_password(connection, id.0, line)?;
            Ok(Ok((id.0, LineOutcome::Imported)))
        }
        Err(failed) => Ok(Err(line_refusal(failed)?)),
    }
}

/// A matched patron, with `--overwrite` (items 7 and 9).
fn overwrite(
    tx: &WriteTx<'_>,
    import: &SheetImport,
    line: &SheetLine,
    id: i64,
    (branch, category, enrolment): (i64, i64, Enrolment),
    extra: Vec<PatronExtra>,
) -> Result<Written, Failed> {
    let (connection, options) = (tx.connection(), &import.options);
    let mut patron = connection
        .query_row(
            crate::patron_desk::PATRON,
            [id],
            crate::patron_desk::patron_of,
        )
        .map_err(StoreError::from)?;
    let current = &mut patron.fields;
    let kept = |column: &str| options.preserve.iter().any(|name| name == column);
    let existing = current.expires;
    line.overlay(current, &options.preserve);
    if !kept("branchcode") {
        current.branch = BranchId(branch);
    }
    if !kept("categorycode") {
        current.category = PatronCategoryId(category);
    }
    if !kept("dateexpiry") {
        let today = import.at.date();
        // Koha counts from the line's enrolment, or today, and keeps the patron's own
        // enrolment: `dateenrolled` is set to today before the expiry, then restored.
        let enrolled = line
            .get("dateenrolled")
            .and_then(|day| day.parse().ok())
            .unwrap_or(today);
        current.expires = line.expiry(options.expiry, (enrolment, enrolled, today), existing);
    }
    current.extra = crate::patron_fields::values_of(connection, id).map_err(StoreError::from)?;
    if !extra.is_empty() {
        if options.preserve_fields {
            // Koha: `merge_and_replace_with`, the fields the file names replaced.
            current
                .extra
                .retain(|held| !extra.iter().any(|new| new.field == held.field));
            current.extra.extend(extra);
        } else {
            current.extra = extra;
        }
    }
    let update = PatronUpdate {
        sensitive: elzevir_app::patron_fields::SensitiveFields::default(),
        patron: PatronId(id),
        row_version: patron.row_version,
        category_notices: false,
        checked_on: None,
        erase: Vec::new(),
        fields: patron.fields,
    };
    let card = &update.fields.cardnumber;
    match crate::patrons::check_form(connection, &update.fields, &FormField::ALL)
        .and_then(|()| crate::patrons::check_card(connection, card, Some(update.patron)))
        .and_then(|()| crate::patrons::update_patron(tx, &update))
    {
        Ok(_) => {
            if options.overwrite_passwords {
                set_password(connection, id, line)?;
            }
            Ok(Ok((id, LineOutcome::Overwritten)))
        }
        Err(failed) => Ok(Err(line_refusal(failed)?)),
    }
}

fn set_password(connection: &Connection, id: i64, line: &SheetLine) -> Result<(), StoreError> {
    if let Some(hash) = &line.password_hash {
        connection.execute(
            "UPDATE patrons SET password_hash = ?2 WHERE id = ?1",
            params![id, hash],
        )?;
        crate::staff_set_passwords::mark(connection, PatronId(id), true)?;
    }
    Ok(())
}

/// What a line sets beyond the record: the automatic renewal, the guarantor's view, the
/// restriction and the guarantors (items 10 and 11).
fn after(
    (connection, sight): (&Connection, &Reach),
    import: &SheetImport,
    line: &SheetLine,
    id: i64,
    report: &mut SheetReport,
) -> Result<(), Failed> {
    for (column, sql) in [
        (
            "autorenew_checkouts",
            "UPDATE patrons SET auto_renew = ?2 WHERE id = ?1",
        ),
        (
            "privacy_guarantor_checkouts",
            "UPDATE patrons SET guarantor_sees_checkouts = ?2 WHERE id = ?1",
        ),
        (
            "privacy_guarantor_fines",
            "UPDATE patrons SET guarantor_sees_fines = ?2 WHERE id = ?1",
        ),
    ] {
        if line.get(column).is_some() {
            connection
                .execute(sql, params![id, i64::from(line.is_on(column))])
                .map_err(StoreError::from)?;
        }
    }
    if let Some(until) = line
        .get("debarred")
        .and_then(|day| day.parse::<Date>().ok())
        && until > import.at.date()
    {
        report.restrictions += restrict(connection, id, until, &import.at)?;
    }
    guarantors((connection, sight), line, PatronId(id), report)
}

/// A restriction until `until`, unless one lasts as long (item 10).
fn restrict(
    connection: &Connection,
    id: i64,
    until: Date,
    at: &jiff::Zoned,
) -> Result<usize, StoreError> {
    let origin = crate::restrictions::stored_origin(&RestrictionOrigin::Spreadsheet)?;
    let held: Option<Option<String>> = connection
        .query_row(
            "SELECT expires FROM patron_restrictions WHERE patron_id = ?1 AND kind = 'SUSPENSION'",
            [id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(match held {
        None => connection.execute(
            "INSERT INTO patron_restrictions (patron_id, kind, expires, created_at, origin)
             VALUES (?1, 'SUSPENSION', ?2, ?3, ?4)",
            params![id, until.to_string(), at.to_string(), origin],
        )?,
        // A restriction without an end, or with a later one, already covers it.
        Some(None) => 0,
        Some(Some(end)) if end.as_str() >= until.to_string().as_str() => 0,
        Some(Some(_)) => connection.execute(
            "UPDATE patron_restrictions SET expires = ?2, origin = ?3,
                    created_at = CASE WHEN expires > ?4 THEN created_at ELSE ?5 END
             WHERE patron_id = ?1 AND kind = 'SUSPENSION'",
            params![
                id,
                until.to_string(),
                origin,
                at.date().to_string(),
                at.to_string()
            ],
        )?,
    })
}

/// The patron's guarantors as `set` takes them.
fn held_guarantors(
    connection: &Connection,
    patron: PatronId,
) -> Result<Vec<Guarantor>, StoreError> {
    let rows = connection
        .prepare(
            "SELECT guarantor_id, name, relationship FROM patron_guarantors
             WHERE guarantee_id = ?1 ORDER BY id",
        )?
        .query_map([patron.0], |row| {
            let other: Option<i64> = row.get(0)?;
            let name: Option<String> = row.get(1)?;
            let relationship: String = row.get(2)?;
            Ok(match other {
                Some(other) => Guarantor::Patron {
                    patron: PatronId(other),
                    relationship,
                },
                None => Guarantor::Outside {
                    name: name.unwrap_or_default(),
                    relationship,
                },
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

/// The guarantor of `guarantor_id` and the one outside the library (item 11); a link the
/// rules refuse is counted and left out.
fn guarantors(
    (connection, sight): (&Connection, &Reach),
    line: &SheetLine,
    patron: PatronId,
    report: &mut SheetReport,
) -> Result<(), Failed> {
    let mut list = held_guarantors(connection, patron)?;
    let before = list.clone();
    let mut left = None;
    if let Some(number) = line.get("guarantor_id") {
        let other = match key(connection, Keyed::Patron, number)? {
            Some(id) => Some(id),
            None => id_of(
                connection,
                "SELECT id FROM patrons WHERE id = ?1 AND anonymized_at IS NULL",
                number,
            )?,
        };
        let relationship = line
            .get("guarantor_relationship")
            .unwrap_or_default()
            .to_owned();
        // One the account does not see joins nobody, unless the patron already has them.
        let known = |other: i64| {
            before
                .iter()
                .any(|held| matches!(held, Guarantor::Patron { patron, .. } if patron.0 == other))
        };
        let other = match other {
            Some(id) if !known(id) => {
                let home = crate::patron_sight::out_of_sight(connection, sight, PatronId(id))?;
                home.is_none().then_some(id)
            }
            other => other,
        };
        match other {
            None => left = Some(GuarantorLeft::Unknown),
            Some(other) => {
                let other = PatronId(other);
                list.retain(
                    |held| !matches!(held, Guarantor::Patron { patron, .. } if *patron == other),
                );
                list.push(Guarantor::Patron {
                    patron: other,
                    relationship,
                });
            }
        }
    }
    let name = [line.get("contactfirstname"), line.get("contactname")]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    if !name.is_empty() {
        list.retain(|held| !matches!(held, Guarantor::Outside { .. }));
        list.push(Guarantor::Outside {
            name,
            relationship: line.get("relationship").unwrap_or_default().to_owned(),
        });
    }
    if list != before {
        let never: bool = connection
            .query_row(
                "SELECT c.guarantee FROM patrons p JOIN patron_categories c ON c.id = p.category_id
                 WHERE p.id = ?1",
                [patron.0],
                |row| Ok(GuaranteeRule::from_number(row.get(0)?) == GuaranteeRule::Never),
            )
            .map_err(StoreError::from)?;
        let refused = never
            || list.len() > MAX_GUARANTORS
            || match crate::guarantors::set(connection, patron, &list) {
                Ok(_) => false,
                Err(CommandFailed::Rejected(_)) => true,
                Err(failed) => return Err(failed),
            };
        if refused {
            left = left.or(Some(GuarantorLeft::Refused));
        }
    }
    if let Some(why) = left {
        report.guarantors_left.push((line.number, why));
    }
    Ok(())
}
