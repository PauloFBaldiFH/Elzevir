// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron's request to change their own details, on SQLite
//! (docs/specs/opac/patron-account.md, items 47 to 53).

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::patron_account::PatronAccountError;
use elzevir_app::patron_details::{
    DetailChanges, DetailRequest, DetailRequests, DetailsCommand, DetailsOutput, OPAC_FIELDS,
    OwnDetails, applied, check_required, field_name, shown,
};
use elzevir_app::patrons::{
    PatronCommand, PatronFields, PatronOutput, PatronRefusal, PatronUpdate, checked_patron,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::patron::PatronId;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use rusqlite::{Connection, OptionalExtension, params};

use crate::patron_desk::{PATRON, patron_of};
use crate::patrons::refused;
use crate::{CommandFailed, ElzevirStore, StoreError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;

/// Runs the command inside the writer's transaction.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &DetailsCommand) -> Result<PatronOutput, Failed> {
    let connection = tx.connection();
    let output = match command {
        DetailsCommand::Ask {
            patron,
            changes,
            at,
            approve,
        } => ask(tx, *patron, changes, *at, *approve)?,
        DetailsCommand::Approve(patron) => {
            let Some(changes) = waiting(connection, *patron)? else {
                return Err(refused(PatronRefusal::NoDetailRequest));
            };
            apply_changes(tx, *patron, &changes)?;
            DetailsOutput::Applied(*patron)
        }
        DetailsCommand::Deny(patron) => {
            if forget(connection, *patron)? == 0 {
                return Err(refused(PatronRefusal::NoDetailRequest));
            }
            DetailsOutput::Denied(*patron)
        }
    };
    Ok(PatronOutput::Details(output))
}

/// Item 49: checked as the record would be with the changes, then kept, replacing a request
/// that waits; with `approve`, applied at once (item 50).
///
/// Koha: `Koha::Patron::request_modification`.
fn ask(
    tx: &WriteTx<'_>,
    patron: PatronId,
    changes: &DetailChanges,
    at: Timestamp,
    approve: bool,
) -> Result<DetailsOutput, Failed> {
    let connection = tx.connection();
    let (_, fields) = record(connection, patron)?;
    let (before, category) = (fields.date_of_birth, fields.category);
    let asked = checked_patron(applied(fields, changes).map_err(refused)?).map_err(refused)?;
    let (_, limit) = crate::policy::age_limits(connection)?;
    if asked.date_of_birth != before
        && asked
            .date_of_birth
            .is_some_and(|born| limit.refuses(born, asked.enrolled))
    {
        return Err(refused(PatronRefusal::AbovePortalAgeLimit));
    }
    // The day in UTC: the command has no time zone, and the staff see the request too.
    let today = at.to_zoned(TimeZone::UTC).date();
    crate::category_ages::check_change(connection, patron, &asked, today)
        .map_err(crate::category_ages::on_portal)?;
    check_required(
        changes,
        crate::patron_template::form_of(connection, category)?,
    )
    .map_err(refused)?;
    forget(connection, patron)?;
    if approve {
        apply_changes(tx, patron, changes)?;
        return Ok(DetailsOutput::Applied(patron));
    }
    let typed = serde_json::to_string(changes).map_err(StoreError::from)?;
    connection
        .execute(
            "INSERT INTO patron_detail_requests (patron_id, changes, asked_at)
             VALUES (?1, ?2, ?3)",
            params![patron.0, typed, at.as_second()],
        )
        .map_err(StoreError::from)?;
    Ok(DetailsOutput::Asked(patron))
}

/// Item 51: the fields asked go onto the record as it is now, through the rules of the
/// patron form; the request goes.
///
/// Koha: `Koha::Patron::Modification::approve`.
fn apply_changes(
    tx: &WriteTx<'_>,
    patron: PatronId,
    changes: &DetailChanges,
) -> Result<(), Failed> {
    let connection = tx.connection();
    let (row_version, fields) = record(connection, patron)?;
    let form = crate::patron_template::form_of(connection, fields.category)?;
    check_required(changes, form).map_err(refused)?;
    let update = PatronUpdate {
        sensitive: elzevir_app::patron_fields::SensitiveFields::default(),
        patron,
        row_version,
        category_notices: false,
        checked_on: None,
        erase: Vec::new(),
        fields: applied(fields, changes).map_err(refused)?,
    };
    crate::patrons::update_patron(tx, &update)?;
    forget(connection, patron)?;
    Ok(())
}

/// The patron's record, with its version, or the refusal for one not on file.
pub(crate) fn record(
    connection: &Connection,
    patron: PatronId,
) -> Result<(i64, PatronFields), Failed> {
    let found = connection
        .query_row(PATRON, [patron.0], patron_of)
        .optional()
        .map_err(StoreError::from)?;
    let Some(mut found) = found else {
        return Err(refused(PatronRefusal::UnknownPatron));
    };
    found.fields.extra =
        crate::patron_fields::values_of(connection, patron.0).map_err(StoreError::from)?;
    Ok((found.row_version, found.fields))
}

/// The changes the patron asked, if a request waits.
fn waiting(connection: &Connection, patron: PatronId) -> Result<Option<DetailChanges>, Failed> {
    let typed: Option<String> = connection
        .query_row(
            "SELECT changes FROM patron_detail_requests WHERE patron_id = ?1",
            [patron.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(StoreError::from)?;
    Ok(typed
        .map(|typed| serde_json::from_str(&typed))
        .transpose()
        .map_err(StoreError::from)?)
}

/// Deletes the patron's request; how many there were.
fn forget(connection: &Connection, patron: PatronId) -> Result<usize, StoreError> {
    Ok(connection.execute(
        "DELETE FROM patron_detail_requests WHERE patron_id = ?1",
        [patron.0],
    )?)
}

/// The requests that wait, for one patron or for all of the branches in `sight`
/// (`patron_sight::branches`), oldest first.
pub(crate) fn requests(
    connection: &Connection,
    patron: Option<PatronId>,
    sight: Option<&str>,
) -> rusqlite::Result<Vec<DetailRequest>> {
    let mut statement = connection.prepare_cached(
        // From the requests, which are few: with none, SQLite has no statistics of them and
        // would read every patron first.
        "SELECT r.patron_id, r.changes, r.asked_at FROM patron_detail_requests r
         CROSS JOIN patrons p ON p.id = r.patron_id
         WHERE p.anonymized_at IS NULL AND (?1 IS NULL OR r.patron_id = ?1)
           AND (?2 IS NULL OR p.branch_id IN (SELECT value FROM json_each(?2)))
         ORDER BY r.asked_at, r.patron_id",
    )?;
    let rows = statement
        .query_map(params![patron.map(|patron| patron.0), sight], |row| {
            Ok((
                PatronId(row.get(0)?),
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut found = Vec::with_capacity(rows.len());
    for (patron, typed, asked_at) in rows {
        let Some(record) = connection
            .query_row(PATRON, [patron.0], patron_of)
            .optional()?
        else {
            continue;
        };
        let changes: DetailChanges = serde_json::from_str(&typed).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, error.into())
        })?;
        let fields = &record.fields;
        found.push(DetailRequest {
            patron,
            name: [fields.called(), Some(fields.surname.as_str())]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" "),
            cardnumber: fields.cardnumber.clone(),
            asked_at: Timestamp::from_second(asked_at).unwrap_or(Timestamp::UNIX_EPOCH),
            lines: OPAC_FIELDS
                .into_iter()
                .filter_map(|field| {
                    let asked = changes.get(field_name(field)?)?;
                    Some((
                        field,
                        shown(fields, field),
                        asked.clone().unwrap_or_default(),
                    ))
                })
                .collect(),
        });
    }
    Ok(found)
}

impl DetailRequests for ElzevirStore {
    fn own(&self, patron: PatronId) -> Result<Option<OwnDetails>, PatronAccountError> {
        self.readers()
            .read(|c| {
                let Some(record) = c.query_row(PATRON, [patron.0], patron_of).optional()? else {
                    return Ok(None);
                };
                Ok(Some(OwnDetails {
                    fields: record.fields,
                    waiting: requests(c, Some(patron), None)?.into_iter().next(),
                }))
            })
            .map_err(|error: rusqlite::Error| PatronAccountError(error.to_string()))
    }

    fn ask(
        &self,
        patron: PatronId,
        changes: DetailChanges,
        at: Timestamp,
        approve: bool,
    ) -> Result<Result<DetailsOutput, PatronRefusal>, PatronAccountError> {
        let unavailable = |error: &dyn std::fmt::Display| PatronAccountError(error.to_string());
        // The patron acts, not a staff member (item 49).
        let pending = self
            .submit(WriteCommand::Patrons(PatronCommand::Details(
                DetailsCommand::Ask {
                    patron,
                    changes,
                    at,
                    approve,
                },
            )))
            .map_err(|error| unavailable(&error))?;
        match pending.wait() {
            Ok(WriteOutput::Patrons(PatronOutput::Details(output))) => Ok(Ok(output)),
            Ok(_) => Err(unavailable(&"unexpected answer")),
            Err(CommandFailed::Rejected(WriteRefusal::Patrons(refusal))) => Ok(Err(refusal)),
            Err(failure) => Err(unavailable(&failure)),
        }
    }

    fn waiting(&self, actor: StaffId) -> Result<Vec<DetailRequest>, PatronAccountError> {
        self.readers()
            .read(|c| {
                let sight = crate::patron_sight::detail_requests(c, actor.0)?;
                let sight = crate::patron_sight::branches(&sight);
                Ok(requests(c, None, sight.as_deref())?)
            })
            .map_err(|error: StoreError| PatronAccountError(error.to_string()))
    }
}
