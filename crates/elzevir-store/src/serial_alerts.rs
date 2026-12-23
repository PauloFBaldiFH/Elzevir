// SPDX-License-Identifier: GPL-3.0-or-later
//! New-issue alert requests on SQLite (docs/specs/serials/history-and-alerts.md, items 19
//! to 25): the command, the reads, and what anonymizing, the data export and merging
//! patrons do with them.

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::serial_alerts::{
    AlertPatron, AlertRequest, MAX_REQUESTS, SerialAlertChange, SerialAlertCommand,
    SerialAlertOutput, SerialAlertRefusal, SerialAlerts, SerialAlertsError,
};
use elzevir_app::staff::StaffId;
use elzevir_app::subscriptions::SubscriptionId;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::patron::PatronId;
use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;

fn refused(refusal: SerialAlertRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::SerialAlerts(refusal))
}

fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

/// Applies `serial_alerts.change` (item 23).
pub(crate) fn apply(tx: &WriteTx<'_>, command: &SerialAlertCommand) -> Result<WriteOutput, Failed> {
    let connection = tx.connection();
    let patron = command.patron;
    let known: bool = connection
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM patrons WHERE id = ?1)",
            [patron.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if !known {
        return Err(refused(SerialAlertRefusal::UnknownPatron(patron)));
    }
    let output = match command.change {
        SerialAlertChange::Ask(subscription) => ask(connection, patron, subscription, command.at)?,
        SerialAlertChange::Stop(subscription) => SerialAlertOutput::Stopped(
            connection
                .execute(
                    "DELETE FROM serial_alerts WHERE patron_id = ?1 AND subscription_id = ?2",
                    params![patron.0, subscription.0],
                )
                .map_err(storage)?,
        ),
        SerialAlertChange::StopAll => SerialAlertOutput::Stopped(
            connection
                .execute(ANONYMIZED, [patron.0])
                .map_err(storage)?,
        ),
    };
    Ok(WriteOutput::SerialAlerts(output))
}

/// A request of `patron` for `subscription`, which must offer alerts; a repeated one is no
/// change, and a patron may have at most [`MAX_REQUESTS`] (items 19, 23 and 25). Koha
/// checks neither the patron's standing nor whether the letter is set when a request is
/// made: Elzevir refuses a subscription without the box, as the OPAC offers none.
fn ask(
    connection: &Connection,
    patron: PatronId,
    subscription: SubscriptionId,
    at: Timestamp,
) -> Result<SerialAlertOutput, Failed> {
    let offers: Option<bool> = connection
        .query_row(
            "SELECT offers_alerts FROM subscriptions WHERE id = ?1",
            [subscription.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?;
    match offers {
        None => {
            return Err(refused(SerialAlertRefusal::UnknownSubscription(
                subscription,
            )));
        }
        Some(false) => return Err(refused(SerialAlertRefusal::NotOffered(subscription))),
        Some(true) => {}
    }
    let (had, count): (bool, i64) = connection
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM serial_alerts
                            WHERE patron_id = ?1 AND subscription_id = ?2),
                    (SELECT count(*) FROM serial_alerts WHERE patron_id = ?1)",
            params![patron.0, subscription.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(storage)?;
    if had {
        return Ok(SerialAlertOutput::Asked { again: true });
    }
    if usize::try_from(count).unwrap_or(usize::MAX) >= MAX_REQUESTS {
        return Err(refused(SerialAlertRefusal::TooMany));
    }
    connection
        .execute(
            "INSERT INTO serial_alerts (patron_id, subscription_id, asked_at)
             VALUES (?1, ?2, ?3)",
            params![patron.0, subscription.0, at.as_second()],
        )
        .map_err(storage)?;
    Ok(SerialAlertOutput::Asked { again: false })
}

/// Item 24: every request of a patron, which stopping them all and merging the patron delete;
/// anonymizing deletes them too, by the declaration of personal data (Koha keeps its `alert`
/// rows, a deviation).
pub(crate) const ANONYMIZED: &str = "DELETE FROM serial_alerts WHERE patron_id = ?1";

/// Item 24: the export carries each request's title, branch and date.
pub(crate) const EXPORTED: &str =
    "SELECT n.title, b.name AS branch, a.asked_at FROM serial_alerts a
     JOIN subscriptions s ON s.id = a.subscription_id
     JOIN instances n ON n.id = s.instance_id
     JOIN branches b ON b.id = s.branch_id
     WHERE a.patron_id = ?1 ORDER BY a.asked_at, a.subscription_id";

/// Item 24: merging moves the requests of `merged` to `keeper`, without duplicates; the
/// earlier of two requests for the same subscription stays.
///
/// Koha: `Koha::Patron::merge_with`, which moves `alert.borrowernumber`.
pub(crate) fn merge(
    connection: &Connection,
    keeper: PatronId,
    merged: PatronId,
) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO serial_alerts (patron_id, subscription_id, asked_at)
         SELECT ?1, subscription_id, asked_at FROM serial_alerts WHERE patron_id = ?2
         ON CONFLICT (patron_id, subscription_id)
         DO UPDATE SET asked_at = min(asked_at, excluded.asked_at)",
        params![keeper.0, merged.0],
    )?;
    connection.execute(ANONYMIZED, [merged.0])?;
    Ok(())
}

fn request(row: &Row<'_>) -> rusqlite::Result<AlertRequest> {
    Ok(AlertRequest {
        subscription: SubscriptionId(row.get(0)?),
        instance: InstanceId(row.get(1)?),
        title: row.get(2)?,
        branch: row.get(3)?,
        asked_at: moment(row.get(4)?),
    })
}

fn alert_patron(row: &Row<'_>) -> rusqlite::Result<AlertPatron> {
    let surname: String = row.get(1)?;
    let given: Option<String> = row.get(2)?;
    Ok(AlertPatron {
        patron: PatronId(row.get(0)?),
        name: given.map_or_else(|| surname.clone(), |given| format!("{surname}, {given}")),
        card: row.get(3)?,
        asked_at: moment(row.get(4)?),
    })
}

/// A stored second as a moment; one out of range reads as the epoch, as the column is
/// only ever written from a [`Timestamp`].
fn moment(second: i64) -> Timestamp {
    Timestamp::from_second(second).unwrap_or(Timestamp::UNIX_EPOCH)
}

fn unavailable(error: &impl std::fmt::Display) -> SerialAlertsError {
    SerialAlertsError::Unavailable(error.to_string())
}

impl SerialAlerts for ElzevirStore {
    fn patron_alerts(&self, patron: PatronId) -> Result<Vec<AlertRequest>, SerialAlertsError> {
        self.readers()
            .read(|connection| {
                connection
                    .prepare_cached(
                        "SELECT s.id, s.instance_id, n.title, b.name, a.asked_at
                         FROM serial_alerts a
                         JOIN subscriptions s ON s.id = a.subscription_id
                         JOIN instances n ON n.id = s.instance_id
                         JOIN branches b ON b.id = s.branch_id
                         WHERE a.patron_id = ?1
                         ORDER BY a.asked_at DESC, s.id DESC",
                    )?
                    .query_map([patron.0], request)?
                    .collect()
            })
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn subscription_alerts(
        &self,
        subscription: SubscriptionId,
    ) -> Result<Vec<AlertPatron>, SerialAlertsError> {
        self.readers()
            .read(|connection| {
                connection
                    .prepare_cached(
                        "SELECT p.id, p.surname, coalesce(p.preferred_name, p.first_name), p.cardnumber, a.asked_at
                         FROM serial_alerts a JOIN patrons p ON p.id = a.patron_id
                         WHERE a.subscription_id = ?1
                         ORDER BY p.surname COLLATE NOCASE, coalesce(p.preferred_name, p.first_name) COLLATE NOCASE, p.id",
                    )?
                    .query_map([subscription.0], alert_patron)?
                    .collect()
            })
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn change_alerts(
        &self,
        command: SerialAlertCommand,
        staff: Option<StaffId>,
    ) -> Result<SerialAlertOutput, SerialAlertsError> {
        let command = WriteCommand::SerialAlerts(command);
        let pending = match staff {
            Some(staff) => self.submit_as(staff.0, command),
            None => self.submit(command),
        }
        .map_err(|error| match error {
            SubmitError::Busy => SerialAlertsError::Busy,
            SubmitError::Closed => unavailable(&error),
        })?;
        match pending.wait() {
            Ok(WriteOutput::SerialAlerts(output)) => Ok(output),
            Ok(_) => Err(SerialAlertsError::Unavailable(
                "the writer answered with another result".to_owned(),
            )),
            Err(CommandFailed::Rejected(WriteRefusal::SerialAlerts(refusal))) => {
                Err(SerialAlertsError::Refused(refusal))
            }
            Err(failure) => Err(unavailable(&failure)),
        }
    }
}
