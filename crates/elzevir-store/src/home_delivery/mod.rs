// SPDX-License-Identifier: GPL-3.0-or-later
//! Books taken to patrons at home, on SQLite: who is in the service, who helps, and the visits
//! (docs/specs/circulation/home-delivery.md).

mod privacy;
mod read;

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::home_delivery::{
    Helper, HomeDelivery, HomeDeliveryCommand, HomeDeliveryError, HomeDeliveryOutput,
    HomeDeliveryRefusal, MAX_VISITS, Period, Plan, Rounds, Service, VisitDetails, VisitId,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::home_delivery::kept_until;
use elzevir_domain::patron::PatronId;
use jiff::ToSpan as _;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::cached::CachedStatements as _;
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

pub(crate) use privacy::{forget_patron, merge, retain};
pub(crate) use read::in_service;

type Failed = CommandFailed<WriteRefusal>;

const fn refused(refusal: HomeDeliveryRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::HomeDelivery(refusal))
}

fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

/// Applies one command inside the writer's transaction.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    command: &HomeDeliveryCommand,
) -> Result<WriteOutput, Failed> {
    let db = tx.connection();
    let today = tx.at()?.date();
    let output = match command.checked().map_err(refused)? {
        HomeDeliveryCommand::Join { patron, plan, .. } => {
            join(tx, patron, &plan, today)?;
            HomeDeliveryOutput::Service(patron)
        }
        HomeDeliveryCommand::Change {
            patron,
            row_version,
            plan,
        } => {
            in_it(db, patron, Some(row_version))?;
            save(db, patron, &plan).map_err(storage)?;
            HomeDeliveryOutput::Service(patron)
        }
        HomeDeliveryCommand::Agree {
            patron,
            row_version,
        } => {
            in_it(db, patron, Some(row_version))?;
            let until = end_of_agreement(tx, today)?;
            db.execute_cached(
                "UPDATE home_delivery_profiles
                 SET agreed_on = ?2, until = ?3, row_version = row_version + 1
                 WHERE patron_id = ?1",
                params![patron.0, today.to_string(), until.to_string()],
            )
            .map_err(storage)?;
            HomeDeliveryOutput::Service(patron)
        }
        HomeDeliveryCommand::End {
            patron,
            row_version,
        } => {
            in_it(db, patron, Some(row_version))?;
            let visits = ahead(db, "v.patron_id = ?1", patron, today).map_err(storage)?;
            privacy::end(db, patron).map_err(storage)?;
            HomeDeliveryOutput::Ended { patron, visits }
        }
        HomeDeliveryCommand::Help {
            patron,
            chooses,
            delivers,
        } => help(db, patron, (chooses, delivers), today)?,
        HomeDeliveryCommand::StopHelping { patron } => {
            let visits = ahead(db, HELPED, patron, today).map_err(storage)?;
            if !privacy::stop_helping(db, patron).map_err(storage)? {
                return Err(refused(HomeDeliveryRefusal::NotAHelper));
            }
            HomeDeliveryOutput::HelpsNoMore { patron, visits }
        }
        HomeDeliveryCommand::AddVisit { patron, visit } => {
            visit_fits(tx, patron, &visit, (None, today))?;
            add_visit(db, patron, &visit, today)?;
            HomeDeliveryOutput::Service(patron)
        }
        HomeDeliveryCommand::ChangeVisit {
            patron,
            id,
            row_version,
            visit,
        } => {
            visit_version(db, patron, (id, row_version))?;
            visit_fits(tx, patron, &visit, (Some(id), today))?;
            db.execute_cached(
                "UPDATE home_delivery_visits
                 SET day = ?2, part = ?3, row_version = row_version + 1 WHERE id = ?1",
                params![id.0, visit.day.to_string(), visit.part],
            )
            .map_err(storage)?;
            name_helpers(db, id, &visit).map_err(storage)?;
            HomeDeliveryOutput::Service(patron)
        }
        HomeDeliveryCommand::RemoveVisit {
            patron,
            id,
            row_version,
        } => {
            visit_version(db, patron, (id, row_version))?;
            db.execute_cached("DELETE FROM home_delivery_visits WHERE id = ?1", [id.0])
                .map_err(storage)?;
            HomeDeliveryOutput::Service(patron)
        }
    };
    Ok(WriteOutput::HomeDelivery(output))
}

/// The patron is on file.
fn on_file(db: &Connection, patron: PatronId) -> Result<(), Failed> {
    let known = db
        .prepare_cached("SELECT 1 FROM patrons WHERE id = ?1 AND anonymized_at IS NULL")
        .and_then(|mut query| query.exists([patron.0]))
        .map_err(storage)?;
    if known {
        Ok(())
    } else {
        Err(refused(HomeDeliveryRefusal::UnknownPatron))
    }
}

/// The patron is in the service, and, when `read` is given, nobody changed it since then. Its
/// agreement: the last day, and whether it was given.
fn in_it(db: &Connection, patron: PatronId, read: Option<i64>) -> Result<(Date, bool), Failed> {
    let kept: Option<(i64, Date, bool)> = db
        .prepare_cached(
            "SELECT row_version, until, agreed_on IS NOT NULL
             FROM home_delivery_profiles WHERE patron_id = ?1",
        )
        .and_then(|mut query| {
            query
                .query_row([patron.0], |row| {
                    Ok((row.get(0)?, read::day(row, 1)?, row.get(2)?))
                })
                .optional()
        })
        .map_err(storage)?;
    match kept {
        None => Err(refused(HomeDeliveryRefusal::NotIn)),
        Some((version, ..)) if read.is_some_and(|read| read != version) => {
            Err(refused(HomeDeliveryRefusal::Stale))
        }
        Some((_, until, agreed)) => Ok((until, agreed)),
    }
}

/// Item 5: the last day of an agreement given today.
fn end_of_agreement(tx: &WriteTx<'_>, today: Date) -> Result<Date, Failed> {
    let months = tx.circulation_policy()?.consent_months().value.max(1);
    Ok(kept_until(today, u16::try_from(months).unwrap_or(u16::MAX)))
}

/// Items 3 and 4.
fn join(tx: &WriteTx<'_>, patron: PatronId, plan: &Plan, today: Date) -> Result<(), Failed> {
    let db = tx.connection();
    on_file(db, patron)?;
    let until = end_of_agreement(tx, today)?;
    let new = db
        .execute_cached(
            "INSERT OR IGNORE INTO home_delivery_profiles
                 (patron_id, weeks, materials, subjects, authors, note, agreed_on, until)
             VALUES (?1, 0, '', '', '', '', ?2, ?3)",
            params![patron.0, today.to_string(), until.to_string()],
        )
        .map_err(storage)?;
    if new == 0 {
        return Err(refused(HomeDeliveryRefusal::AlreadyIn));
    }
    save(db, patron, plan).map_err(storage)
}

fn save(db: &Connection, patron: PatronId, plan: &Plan) -> rusqlite::Result<()> {
    db.execute_cached(
        "UPDATE home_delivery_profiles
         SET weekday = ?2, weeks = ?3, materials = ?4, subjects = ?5, authors = ?6, note = ?7,
             row_version = row_version + 1
         WHERE patron_id = ?1",
        params![
            patron.0,
            plan.weekday,
            plan.weeks,
            plan.materials,
            plan.subjects,
            plan.authors,
            plan.note,
        ],
    )?;
    Ok(())
}

/// The visits somebody helps in.
const HELPED: &str = "v.id IN (SELECT visit_id FROM home_delivery_visit_helpers
                               WHERE patron_id = ?1)";

/// How many visits from today on `whose`, a fixed text, chooses.
fn ahead(
    db: &Connection,
    whose: &'static str,
    patron: PatronId,
    today: Date,
) -> rusqlite::Result<u64> {
    db.query_row_cached(
        &format!("SELECT count(*) FROM home_delivery_visits v WHERE {whose} AND v.day >= ?2"),
        params![patron.0, today.to_string()],
        |row| row.get(0).map(i64::unsigned_abs),
    )
}

/// Item 8. Who no longer does one of the two things leaves the visits of it.
fn help(
    db: &Connection,
    patron: PatronId,
    (chooses, delivers): (bool, bool),
    today: Date,
) -> Result<HomeDeliveryOutput, Failed> {
    on_file(db, patron)?;
    db.execute_cached(
        "INSERT INTO home_delivery_helpers (patron_id, chooses, delivers) VALUES (?1, ?2, ?3)
         ON CONFLICT (patron_id) DO UPDATE SET chooses = ?2, delivers = ?3",
        params![patron.0, chooses, delivers],
    )
    .map_err(storage)?;
    db.execute_cached(
        "DELETE FROM home_delivery_visit_helpers
         WHERE patron_id = ?1
           AND ((task = 'choose' AND NOT ?2) OR (task = 'deliver' AND NOT ?3))
           AND visit_id IN (SELECT id FROM home_delivery_visits WHERE day >= ?4)",
        params![patron.0, chooses, delivers, today.to_string()],
    )
    .map_err(storage)?;
    Ok(HomeDeliveryOutput::Helps(patron))
}

/// The visit is of the patron, and nobody changed it since it was read.
fn visit_version(
    db: &Connection,
    patron: PatronId,
    (id, read): (VisitId, i64),
) -> Result<(), Failed> {
    let kept: Option<i64> = db
        .prepare_cached(
            "SELECT row_version FROM home_delivery_visits WHERE id = ?1 AND patron_id = ?2",
        )
        .and_then(|mut query| {
            query
                .query_row([id.0, patron.0], |row| row.get(0))
                .optional()
        })
        .map_err(storage)?;
    match kept {
        None => Err(refused(HomeDeliveryRefusal::UnknownVisit)),
        Some(kept) if kept != read => Err(refused(HomeDeliveryRefusal::Stale)),
        Some(_) => Ok(()),
    }
}

/// Items 5, 9, 11 and 19: what keeps a visit from being saved.
fn visit_fits(
    tx: &WriteTx<'_>,
    patron: PatronId,
    visit: &VisitDetails,
    (but, today): (Option<VisitId>, Date),
) -> Result<(), Failed> {
    let db = tx.connection();
    let (until, agreed) = in_it(db, patron, None)?;
    if !agreed {
        return Err(refused(HomeDeliveryRefusal::AskFirst));
    }
    if visit.day > until {
        return Err(refused(HomeDeliveryRefusal::AfterTheEnd { until }));
    }
    let days = tx.circulation_policy()?.past_visit_days().value;
    if visit.day < today.saturating_sub(i64::from(days).days()) {
        return Err(refused(HomeDeliveryRefusal::TooOld { days }));
    }
    let taken = db
        .prepare_cached(
            "SELECT 1 FROM home_delivery_visits
             WHERE patron_id = ?1 AND day = ?2 AND part = ?3 AND id IS NOT ?4",
        )
        .and_then(|mut query| {
            let other = but.map(|visit| visit.0);
            query.exists(params![patron.0, visit.day.to_string(), visit.part, other])
        })
        .map_err(storage)?;
    if taken {
        return Err(refused(HomeDeliveryRefusal::Taken));
    }
    for (task, helper) in helpers_of(visit) {
        let helps = db
            .prepare_cached(
                "SELECT 1 FROM home_delivery_helpers
                 WHERE patron_id = ?1 AND CASE ?2 WHEN 'choose' THEN chooses ELSE delivers END",
            )
            .and_then(|mut query| query.exists(params![helper.0, task]))
            .map_err(storage)?;
        if !helps {
            return Err(refused(HomeDeliveryRefusal::NotAHelper));
        }
    }
    Ok(())
}

/// Who helps in the visit, each with the name of what they do in the database.
fn helpers_of(visit: &VisitDetails) -> impl Iterator<Item = (&'static str, PatronId)> {
    [("choose", visit.chooser), ("deliver", visit.deliverer)]
        .into_iter()
        .filter_map(|(task, helper)| helper.map(|helper| (task, helper)))
}

fn add_visit(
    db: &Connection,
    patron: PatronId,
    visit: &VisitDetails,
    today: Date,
) -> Result<(), Failed> {
    let many = ahead(db, "v.patron_id = ?1", patron, today).map_err(storage)?;
    if usize::try_from(many).is_ok_and(|many| many >= MAX_VISITS) {
        return Err(refused(HomeDeliveryRefusal::TooManyVisits));
    }
    db.execute_cached(
        "INSERT INTO home_delivery_visits (patron_id, day, part) VALUES (?1, ?2, ?3)",
        params![patron.0, visit.day.to_string(), visit.part],
    )
    .and_then(|_| name_helpers(db, VisitId(db.last_insert_rowid()), visit))
    .map_err(storage)
}

fn name_helpers(db: &Connection, id: VisitId, visit: &VisitDetails) -> rusqlite::Result<()> {
    db.execute_cached(
        "DELETE FROM home_delivery_visit_helpers WHERE visit_id = ?1",
        [id.0],
    )?;
    for (task, helper) in helpers_of(visit) {
        db.execute_cached(
            "INSERT INTO home_delivery_visit_helpers (visit_id, task, patron_id)
             VALUES (?1, ?2, ?3)",
            params![id.0, task, helper.0],
        )?;
    }
    Ok(())
}

fn unavailable(error: impl std::fmt::Display) -> HomeDeliveryError {
    HomeDeliveryError::Unavailable(error.to_string())
}

impl HomeDelivery for ElzevirStore {
    fn service(&self, patron: PatronId, today: Date) -> Result<Option<Service>, HomeDeliveryError> {
        self.readers()
            .read(|connection| read::service(connection, patron, today))
            .map_err(unavailable)
    }

    fn helpers(&self, actor: StaffId, today: Date) -> Result<Vec<Helper>, HomeDeliveryError> {
        self.readers()
            .read(|connection| {
                let seen = crate::patron_sight::seen_by(connection, actor)?;
                Ok::<_, StoreError>(read::helpers(connection, seen.as_deref(), today)?)
            })
            .map_err(unavailable)
    }

    fn rounds(
        &self,
        actor: StaffId,
        period: Period,
        today: Date,
    ) -> Result<Rounds, HomeDeliveryError> {
        self.readers()
            .read(|connection| {
                let seen = crate::patron_sight::seen_by(connection, actor)?;
                let seen = seen.as_deref();
                Ok::<_, StoreError>(Rounds {
                    visits: read::visits(connection, seen, period)?,
                    waiting: read::waiting(connection, seen, today)?,
                })
            })
            .map_err(unavailable)
    }

    fn holder(&self, actor: StaffId, card: &str) -> Result<Option<PatronId>, HomeDeliveryError> {
        self.readers()
            .read(|connection| {
                let cards = [card.trim().to_owned()];
                let found = crate::card_batch_reads::read_by_card(connection, &cards)?;
                crate::patron_sight::only_seen(connection, actor, found)
            })
            .map(|found| found.into_iter().flatten().next())
            .map_err(unavailable)
    }

    fn change_home_delivery(
        &self,
        actor: StaffId,
        command: HomeDeliveryCommand,
    ) -> Result<HomeDeliveryOutput, HomeDeliveryError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::HomeDelivery(command))
            .map_err(|error| match error {
                SubmitError::Busy => HomeDeliveryError::Busy,
                SubmitError::Closed => unavailable(error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::HomeDelivery(output)) => Ok(output),
            Ok(_) => Err(unavailable("another command's answer")),
            Err(CommandFailed::Rejected(WriteRefusal::HomeDelivery(refusal))) => {
                Err(refusal.into())
            }
            Err(CommandFailed::Rejected(WriteRefusal::PatronOutOfSight(branch))) => {
                Err(HomeDeliveryError::OutOfSight(branch))
            }
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_))) => {
                Err(HomeDeliveryError::Denied)
            }
            Err(failure) => Err(unavailable(failure)),
        }
    }
}
