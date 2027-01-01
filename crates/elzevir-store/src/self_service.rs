// SPDX-License-Identifier: GPL-3.0-or-later
//! The stations where patrons serve themselves, on SQLite
//! (docs/specs/circulation/self-service.md).

use elzevir_app::circulation_rules::{CirculationCommand, CirculationDeskError, CirculationOutput};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::loans::CheckoutRequest;
use elzevir_app::self_service::{
    AtStationError, CODE_MINUTES, MAX_STATIONS, Place, SelfService, Station, StationAct,
    StationCommand, StationEntry, StationError, StationId, StationOutput, StationRefusal,
    StationSecret,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::catalog::{BranchId, ItemId};
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use elzevir_domain::self_service::OwnDeviceLoans;
use jiff::{SignedDuration, Timestamp};
use rusqlite::{Connection, OptionalExtension, Row, params, types::Type};

use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;

/// What [`station`] reads.
const SELECT: &str = "SELECT t.id, t.row_version, t.name, t.branch_id, t.lends, t.takes_back,
        t.card_alone, t.shows_loans, t.shows_holds, t.renews_owing, t.idle_seconds, t.active,
        b.name, t.authorized_at, t.code_until,
        (SELECT a.at FROM self_service_acts x JOIN audit_log a ON a.seq = x.audit_seq
         WHERE x.station_id = t.id ORDER BY x.audit_seq DESC LIMIT 1),
        (SELECT json_group_array(category_id) FROM
             (SELECT s.category_id FROM self_service_several s
              WHERE s.station_id = t.id ORDER BY s.category_id))
     FROM self_service_stations t JOIN branches b ON b.id = t.branch_id
     WHERE t.removed = 0";

fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

const fn refused(refusal: StationRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::SelfService(refusal))
}

/// A row that must be there, or the station is gone.
fn one(changed: usize) -> Result<(), Failed> {
    if changed == 0 {
        return Err(refused(StationRefusal::Gone));
    }
    Ok(())
}

/// Applies a change of the stations. Only a browser gives a code, with no staff account, and
/// only a staff account does the rest.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &StationCommand) -> Result<WriteOutput, Failed> {
    let db = tx.connection();
    if matches!(command, StationCommand::Authorize { .. }) == tx.actor().is_some() {
        return Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(
            Permission::SelfCheckTerminals,
        )));
    }
    let output = match command {
        StationCommand::Add(entry) => StationOutput::Saved {
            id: add(db, entry)?,
            row_version: 1,
        },
        StationCommand::Change {
            id,
            row_version,
            entry,
        } => {
            at_version(db, *id, *row_version)?;
            change(db, *id, entry)?
        }
        StationCommand::Remove {
            id, row_version, ..
        } => {
            at_version(db, *id, *row_version)?;
            remove(db, *id)?;
            StationOutput::Done
        }
        StationCommand::GiveCode { id, code, .. } => {
            let code = code
                .as_ref()
                .ok_or_else(|| refused(StationRefusal::WrongCode))?;
            let until = tx.at()?.timestamp() + SignedDuration::from_mins(CODE_MINUTES);
            one(db
                .execute(
                    "UPDATE self_service_stations
                     SET code_hash = ?2, code_until = ?3, key_hash = NULL, authorized_at = NULL
                     WHERE id = ?1 AND removed = 0",
                    params![id.0, code.bytes(), until.to_string()],
                )
                .map_err(storage)?)?;
            StationOutput::Done
        }
        StationCommand::Revoke { id, .. } => {
            one(db
                .execute(
                    "UPDATE self_service_stations
                     SET code_hash = NULL, code_until = NULL, key_hash = NULL, authorized_at = NULL
                     WHERE id = ?1 AND removed = 0",
                    [id.0],
                )
                .map_err(storage)?)?;
            StationOutput::Done
        }
        StationCommand::Authorize { code, key } => {
            let (Some(code), Some(key)) = (code, key) else {
                return Err(refused(StationRefusal::WrongCode));
            };
            authorize(db, (code, key), tx.at()?.timestamp())?
        }
    };
    Ok(WriteOutput::SelfService(output))
}

/// The station that waits for `code` is from now on the browser that keeps `key`; the code is
/// spent (item 3).
fn authorize(
    db: &Connection,
    (code, key): (&StationSecret, &StationSecret),
    now: Timestamp,
) -> Result<StationOutput, Failed> {
    let waiting: Option<(i64, String)> = db
        .query_row(
            "SELECT id, code_until FROM self_service_stations
             WHERE code_hash = ?1 AND removed = 0",
            [code.bytes()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(storage)?;
    let Some((id, until)) = waiting else {
        return Err(refused(StationRefusal::WrongCode));
    };
    if until.parse::<Timestamp>().is_ok_and(|until| until < now) {
        return Err(refused(StationRefusal::WrongCode));
    }
    db.execute(
        "UPDATE self_service_stations
         SET code_hash = NULL, code_until = NULL, key_hash = ?2, authorized_at = ?3
         WHERE id = ?1",
        params![id, key.bytes(), now.to_string()],
    )
    .map_err(storage)?;
    Ok(StationOutput::Authorized(StationId(id)))
}

/// Runs what a patron asked for by themselves, once the library still lets it be done there,
/// and keeps the station beside the line of the log (items 5, 15, 18 and 21).
pub(crate) fn act(tx: &WriteTx<'_>, act: &StationAct) -> Result<WriteOutput, Failed> {
    let db = tx.connection();
    if tx.actor().is_some() {
        return Err(refused(StationRefusal::NotHere));
    }
    let (station, output) = match act.place {
        Place::Station(id) => (Some(id.0), at_a_station(tx, (act, id))?),
        Place::OwnDevice => (None, on_own_device(tx, act)?),
    };
    db.execute(
        "INSERT INTO self_service_acts (audit_seq, station_id) VALUES (?1, ?2)",
        params![tx.audit_seq(), station],
    )
    .map_err(storage)?;
    Ok(output)
}

fn at_a_station(
    tx: &WriteTx<'_>,
    (act, id): (&StationAct, StationId),
) -> Result<WriteOutput, Failed> {
    let db = tx.connection();
    let found = db
        .query_row(
            &format!("{SELECT} AND t.id = ?1 AND t.key_hash IS NOT NULL"),
            [id.0],
            station,
        )
        .optional()
        .map_err(storage)?
        .ok_or_else(|| refused(StationRefusal::NotHere))?;
    let command = act
        .allowed(&found.entry)
        .ok_or_else(|| refused(StationRefusal::NotHere))?;
    let CirculationCommand::Renew(request) = command else {
        return crate::circulation_rules::apply(tx, command);
    };
    let barcode = crate::policy::scanned_barcode(db, request.barcode.trim()).map_err(storage)?;
    let theirs: bool = db
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM loans l JOIN items i ON i.id = l.item_id
                            WHERE i.barcode = ?1 AND l.patron_id = ?2)",
            params![barcode, act.patron.map(|patron| patron.0)],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if !theirs {
        return Err(refused(StationRefusal::NotHere));
    }
    if found.entry.renews_owing {
        crate::circulation_rules::renew_whatever_is_owed(tx, request)
    } else {
        crate::circulation_rules::apply(tx, command)
    }
}

/// A checkout by the patron on their own device, where the library lets it now.
fn on_own_device(tx: &WriteTx<'_>, act: &StationAct) -> Result<WriteOutput, Failed> {
    let db = tx.connection();
    let choice = tx.circulation_policy()?.own_device_loans().value;
    let lent = match (act.patron, &*act.command) {
        (
            Some(patron),
            WriteCommand::Circulation(CirculationCommand::CheckoutAtTerminal(request)),
        ) => {
            let barcode =
                crate::policy::scanned_barcode(db, request.barcode.trim()).map_err(storage)?;
            own_branch(db, choice, patron, ("i.barcode = ?2", &barcode))
                .map_err(storage)?
                .and_then(|branch| act.allowed_on_own_device(branch))
                .map(|command| (command, request))
        }
        _ => None,
    };
    let (command, request) = lent.ok_or_else(|| refused(StationRefusal::NotHere))?;
    crate::circulation_rules::lend_on_own_device(tx, command, request)
}

/// The branch where the library has the Item lent to a patron on their own device; the Item is
/// the one of the condition.
fn own_branch(
    db: &Connection,
    choice: OwnDeviceLoans,
    patron: PatronId,
    (wanted, value): (&'static str, &dyn rusqlite::ToSql),
) -> rusqlite::Result<Option<BranchId>> {
    let column = match choice {
        OwnDeviceLoans::Off => return Ok(None),
        OwnDeviceLoans::ItemBranch => "i.holding_branch",
        OwnDeviceLoans::PatronBranch => "p.branch_id",
    };
    db.prepare_cached(&format!(
        "SELECT {column} FROM patrons p JOIN items i ON {wanted} WHERE p.id = ?1"
    ))?
    .query_row(params![patron.0, value], |row| row.get(0).map(BranchId))
    .optional()
}

fn at_version(db: &Connection, id: StationId, expected: i64) -> Result<(), Failed> {
    let current: Option<i64> = db
        .query_row(
            "SELECT row_version FROM self_service_stations WHERE id = ?1 AND removed = 0",
            [id.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?;
    match current {
        None => Err(refused(StationRefusal::Gone)),
        Some(current) if current != expected => Err(refused(StationRefusal::Stale)),
        Some(_) => Ok(()),
    }
}

/// `entry` as it is kept, when its branch and its name may be of `id`, or of a new station.
fn checked(
    db: &Connection,
    entry: &StationEntry,
    id: Option<StationId>,
) -> Result<StationEntry, Failed> {
    let entry = entry.checked().map_err(refused)?;
    let known: bool = db
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM branches WHERE id = ?1)",
            [entry.branch.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if !known {
        return Err(refused(StationRefusal::UnknownBranch));
    }
    let register = "SELECT id, name FROM self_service_stations WHERE removed = 0";
    let own = id.map(|id| id.0);
    let named = crate::names::taken(db, register, [], &entry.name, own).map_err(storage)?;
    if named {
        return Err(refused(StationRefusal::NameTaken(entry.name)));
    }
    for category in &entry.several {
        let known: bool = db
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM patron_categories WHERE id = ?1)",
                [category.0],
                |row| row.get(0),
            )
            .map_err(storage)?;
        if !known {
            return Err(refused(StationRefusal::UnknownCategory));
        }
    }
    Ok(entry)
}

/// Keeps the categories whose patrons read several books in one go at the station.
fn keep_several(
    db: &Connection,
    id: StationId,
    categories: &[PatronCategoryId],
) -> Result<(), Failed> {
    db.execute(
        "DELETE FROM self_service_several WHERE station_id = ?1",
        [id.0],
    )
    .map_err(storage)?;
    for category in categories {
        db.execute(
            "INSERT INTO self_service_several (station_id, category_id) VALUES (?1, ?2)",
            [id.0, category.0],
        )
        .map_err(storage)?;
    }
    Ok(())
}

fn add(db: &Connection, entry: &StationEntry) -> Result<StationId, Failed> {
    let entry = checked(db, entry, None)?;
    let kept: i64 = db
        .query_row(
            "SELECT count(*) FROM self_service_stations WHERE removed = 0",
            [],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if usize::try_from(kept).is_ok_and(|kept| kept >= MAX_STATIONS) {
        return Err(refused(StationRefusal::TooMany));
    }
    let id = db
        .query_row(
            "INSERT INTO self_service_stations (name, branch_id, lends, takes_back, card_alone,
             shows_loans, shows_holds, renews_owing, idle_seconds, active)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10) RETURNING id",
            params![
                entry.name,
                entry.branch.0,
                entry.lends,
                entry.takes_back,
                entry.card_alone,
                entry.shows_loans,
                entry.shows_holds,
                entry.renews_owing,
                entry.idle_seconds,
                entry.active
            ],
            |row| row.get(0).map(StationId),
        )
        .map_err(storage)?;
    keep_several(db, id, &entry.several)?;
    Ok(id)
}

fn change(db: &Connection, id: StationId, entry: &StationEntry) -> Result<StationOutput, Failed> {
    let entry = checked(db, entry, Some(id))?;
    let row_version = db
        .query_row(
            "UPDATE self_service_stations SET row_version = row_version + 1, name = ?2,
                 branch_id = ?3, lends = ?4, takes_back = ?5, card_alone = ?6, shows_loans = ?7,
                 shows_holds = ?8, renews_owing = ?9, idle_seconds = ?10, active = ?11
             WHERE id = ?1 RETURNING row_version",
            params![
                id.0,
                entry.name,
                entry.branch.0,
                entry.lends,
                entry.takes_back,
                entry.card_alone,
                entry.shows_loans,
                entry.shows_holds,
                entry.renews_owing,
                entry.idle_seconds,
                entry.active
            ],
            |row| row.get(0),
        )
        .map_err(storage)?;
    keep_several(db, id, &entry.several)?;
    Ok(StationOutput::Saved { id, row_version })
}

/// Takes a station away. Its line stays, with no browser and no code, while the log has
/// something done at it, for the History to say its name.
fn remove(db: &Connection, id: StationId) -> Result<(), Failed> {
    let gone = db
        .execute(
            "DELETE FROM self_service_stations
             WHERE id = ?1 AND NOT EXISTS (SELECT 1 FROM self_service_acts WHERE station_id = ?1)",
            [id.0],
        )
        .map_err(storage)?;
    if gone == 0 {
        db.execute(
            "UPDATE self_service_stations
             SET removed = 1, code_hash = NULL, code_until = NULL, key_hash = NULL,
                 authorized_at = NULL
             WHERE id = ?1",
            [id.0],
        )
        .map_err(storage)?;
    }
    Ok(())
}

/// How many stations are on with a browser authorized, which turning the module off stops.
pub(crate) fn in_use(connection: &Connection) -> rusqlite::Result<u64> {
    let count: i64 = connection.query_row(
        "SELECT count(*) FROM self_service_stations
         WHERE removed = 0 AND active = 1 AND key_hash IS NOT NULL",
        [],
        |row| row.get(0),
    )?;
    Ok(u64::try_from(count).unwrap_or(0))
}

/// The categories of a list as the database writes it.
fn categories(list: &str) -> rusqlite::Result<Vec<PatronCategoryId>> {
    serde_json::from_str(list)
        .map_err(|error| rusqlite::Error::FromSqlConversionFailure(16, Type::Text, error.into()))
}

fn station(row: &Row<'_>) -> rusqlite::Result<Station> {
    let moment = |column: usize| -> rusqlite::Result<Option<Timestamp>> {
        row.get::<_, Option<String>>(column)?
            .map(|at| {
                at.parse().map_err(|error: jiff::Error| {
                    rusqlite::Error::FromSqlConversionFailure(column, Type::Text, error.into())
                })
            })
            .transpose()
    };
    Ok(Station {
        id: StationId(row.get(0)?),
        row_version: row.get(1)?,
        entry: StationEntry {
            name: row.get(2)?,
            branch: BranchId(row.get(3)?),
            lends: row.get(4)?,
            takes_back: row.get(5)?,
            card_alone: row.get(6)?,
            shows_loans: row.get(7)?,
            shows_holds: row.get(8)?,
            renews_owing: row.get(9)?,
            several: categories(&row.get::<_, String>(16)?)?,
            idle_seconds: row.get(10)?,
            active: row.get(11)?,
        },
        branch_name: row.get(12)?,
        authorized: moment(13)?,
        code_until: moment(14)?,
        last_used: moment(15)?,
    })
}

fn unavailable(error: impl std::fmt::Display) -> StationError {
    StationError::Unavailable(error.to_string())
}

impl SelfService for ElzevirStore {
    fn stations(&self) -> Result<Vec<Station>, StationError> {
        self.readers()
            .read(|c| {
                c.prepare_cached(&format!("{SELECT} ORDER BY t.name COLLATE NAMES, t.id"))?
                    .query_map([], station)?
                    .collect::<rusqlite::Result<_>>()
            })
            .map_err(unavailable)
    }

    fn station_with(&self, key: &StationSecret) -> Result<Option<Station>, StationError> {
        self.readers()
            .read(|c| {
                c.prepare_cached(&format!("{SELECT} AND t.key_hash = ?1"))?
                    .query_row([key.bytes()], station)
                    .optional()
            })
            .map_err(|error: rusqlite::Error| unavailable(error))
    }

    fn reads_several(&self, station: StationId, patron: PatronId) -> Result<bool, StationError> {
        self.readers()
            .read(|c| {
                c.prepare_cached(
                    "SELECT EXISTS (SELECT 1 FROM self_service_several s
                                    JOIN patrons p ON p.category_id = s.category_id
                                    WHERE s.station_id = ?1 AND p.id = ?2)",
                )?
                .query_row([station.0, patron.0], |row| row.get(0))
            })
            .map_err(|error: rusqlite::Error| unavailable(error))
    }

    fn own_device_branch(
        &self,
        patron: PatronId,
        item: ItemId,
    ) -> Result<Option<BranchId>, StationError> {
        self.readers()
            .read(|c| {
                let choice = crate::policy::circulation_policy(c, &self.circulation)?
                    .own_device_loans()
                    .value;
                own_branch(c, choice, patron, ("i.id = ?2", &item.0))
            })
            .map_err(|error: rusqlite::Error| unavailable(error))
    }

    fn change_stations(
        &self,
        actor: Option<StaffId>,
        command: StationCommand,
    ) -> Result<StationOutput, StationError> {
        let command = WriteCommand::SelfService(command);
        let pending = match actor {
            Some(actor) => self.submit_as(actor.0, command),
            None => self.submit(command),
        }
        .map_err(|error| match error {
            SubmitError::Busy => StationError::Busy,
            SubmitError::Closed => unavailable(error),
        })?;
        match pending.wait() {
            Ok(WriteOutput::SelfService(output)) => Ok(output),
            Ok(_) => Err(unavailable("another command answered")),
            Err(CommandFailed::Rejected(WriteRefusal::SelfService(refusal))) => Err(refusal.into()),
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_))) => {
                Err(StationError::Denied)
            }
            Err(failure) => Err(unavailable(failure)),
        }
    }

    fn would_lend(&self, request: &CheckoutRequest) -> Result<(), CirculationDeskError> {
        self.checkout_at_terminal(request, None)
    }

    fn at_station(&self, act: StationAct) -> Result<CirculationOutput, AtStationError> {
        let desk = |error: &dyn std::fmt::Display| {
            AtStationError::Desk(CirculationDeskError::Unavailable(error.to_string()))
        };
        let pending = self
            .submit(WriteCommand::AtStation(act))
            .map_err(|error| match error {
                SubmitError::Busy => AtStationError::Desk(CirculationDeskError::Busy),
                SubmitError::Closed => desk(&error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::Circulation(output)) => Ok(output),
            Ok(_) => Err(desk(&"another command answered")),
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(refusal))) => {
                Err(CirculationDeskError::Refused(refusal).into())
            }
            Err(CommandFailed::Rejected(
                WriteRefusal::SelfService(_) | WriteRefusal::ModuleOff(_),
            )) => Err(AtStationError::NotHere),
            Err(failure) => Err(desk(&failure)),
        }
    }
}
