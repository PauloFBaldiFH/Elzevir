// SPDX-License-Identifier: GPL-3.0-or-later
//! The runs of the reports on a schedule (docs/specs/operations/reports.md, "Reports on a
//! schedule", items 4 to 7), which the server asks for every minute.
//!
//! Koha: `misc/cronjobs/runreport.pl`.

use std::sync::Arc;

use elzevir_app::reports::compiler::Filled;
use elzevir_app::reports::definition::{self, Answer, Asked, Checked, Question};
use elzevir_app::reports::kept::{Keep, Origin, Whole};
use elzevir_app::reports::schedule::{
    NoteSchedule, Place, Schedule, ScheduleRun, Stopped, names_somebody,
};
use elzevir_app::reports::{ReportError, ReportReader};
use elzevir_app::staff::{Permission, StaffAccount};
use elzevir_web_templates::I18n;
use jiff::civil::Date;
use jiff::{Timestamp, Zoned};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use super::{Questions, Saved, Typed, field_of, kept, values, word};
use crate::AppState;

/// What the reports on a schedule did in one round.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScheduledRound {
    /// Those that gave a result.
    pub kept: u64,
    /// Those that gave none, each with its reason on its page.
    pub stopped: u64,
    /// The results that reached somebody.
    pub delivered: u64,
    /// Those that somebody may not have, or that did not go, each with its reason.
    pub refused: u64,
}

/// Whether a result waits for its delivery and its turn came, or the day and time of a report
/// came and there is room to run it: the last place is for a person.
///
/// # Errors
/// When the schedules could not be read.
pub async fn scheduled_reports_due(state: &AppState) -> Result<bool, ReportError> {
    let Some(reader) = state.reports.clone() else {
        return Ok(false);
    };
    let now = Timestamp::now().to_zoned(state.inner.config.time_zone.clone());
    let from = Arc::clone(&reader);
    let pending = away(move || from.pending_deliveries()).await?;
    if pending.iter().any(|one| one.due(now.timestamp())) {
        return Ok(true);
    }
    if !has_room(&state.inner.report_slots) {
        return Ok(false);
    }
    let schedules = away(move || reader.running_schedules()).await?;
    Ok(schedules
        .iter()
        .any(|schedule| schedule.due(&now).is_some()))
}

/// Runs the reports whose day and time came, one after the other, while people leave room for
/// them, and delivers their results. What finds no room waits for the next round.
///
/// # Errors
/// When the schedules could not be read, or the end of a run could not be written.
pub async fn run_scheduled_reports(state: &AppState) -> Result<ScheduledRound, ReportError> {
    let mut round = ScheduledRound::default();
    let Some(reader) = state.reports.clone() else {
        return Ok(round);
    };
    let from = Arc::clone(&reader);
    let schedules = away(move || from.running_schedules()).await?;
    for schedule in schedules {
        // An earlier one may have taken minutes.
        let now = Timestamp::now().to_zoned(state.inner.config.time_zone.clone());
        let Some(day) = schedule.due(&now) else {
            continue;
        };
        let Some(slot) = place(&state.inner.report_slots) else {
            break;
        };
        let (state, reader) = (state.clone(), Arc::clone(&reader));
        let ended = away(move || {
            let _slot = slot;
            run(&state, reader.as_ref(), &schedule, (day, &now))
        });
        match ended.await? {
            Some(true) => round.kept += 1,
            Some(false) => round.stopped += 1,
            None => {}
        }
    }
    super::deliver::deliver(state, &reader, &mut round).await?;
    Ok(round)
}

/// Whether a schedule may take a place to run a report: the last one is for a person.
fn has_room(slots: &Semaphore) -> bool {
    slots.available_permits() >= 2
}

/// The place of a schedule, when it leaves another for a person.
fn place(slots: &Arc<Semaphore>) -> Option<OwnedSemaphorePermit> {
    has_room(slots)
        .then(|| Arc::clone(slots).try_acquire_owned().ok())
        .flatten()
}

pub(super) async fn away<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, ReportError> + Send + 'static,
) -> Result<T, ReportError> {
    (tokio::task::spawn_blocking(work).await)
        .unwrap_or_else(|error| Err(ReportError(error.to_string())))
}

/// Runs the report of a schedule for a day, and says whether it gave a result. `None` when the
/// day was already taken.
fn run(
    state: &AppState,
    reader: &dyn ReportReader,
    schedule: &Schedule,
    (day, now): (Date, &Zoned),
) -> Result<Option<bool>, ReportError> {
    let note = |at, run| {
        reader.note_schedule(NoteSchedule {
            schedule: schedule.id,
            day,
            at,
            run,
        })
    };
    if !note(now.timestamp(), ScheduleRun::Claim)? {
        return Ok(None);
    }
    match result(state, reader, schedule, now.date()) {
        Ok(()) => Ok(Some(true)),
        Err(why) => {
            note(Timestamp::now(), ScheduleRun::Stopped(why))?;
            Ok(Some(false))
        }
    }
}

/// Reads the whole report as the account of the schedule may now, and keeps it.
fn result(
    state: &AppState,
    reader: &dyn ReportReader,
    schedule: &Schedule,
    today: Date,
) -> Result<(), Stopped> {
    let t = &state.inner.i18n;
    let account = account_of(state, schedule)?;
    let writes = account.permissions.contains(&Permission::ReportStudio);
    let sql = account.permissions.contains(&Permission::ReportSql);
    let draft = (Saved::Own(schedule.report_id).load(reader, account.id, writes, sql))
        .map_err(|_| Stopped::Failed)?
        .ok_or(Stopped::Account)?;
    let report = definition::open_in(&draft.body, &|named| Some(t.get(word(named))))
        .map_err(|_| Stopped::Questions)?;
    let may = &account.permissions;
    if !(report.questions()).all(|(_, asked)| asked.field.exposure.open_to(may)) {
        return Err(Stopped::Permission);
    }
    let questions = Questions::of(t, reader, &report, may).map_err(|_| Stopped::Failed)?;
    let typed = on(&report, &schedule.plan.typed, today).ok_or(Stopped::Questions)?;
    let answers = (questions.read(t, &typed)).map_err(|_| Stopped::Questions)?;
    let filled = Filled {
        report: &report,
        answers: &answers,
        today,
        funds: state.technical().fund_values(),
    };
    let whole = (reader.read_whole(account.id, filled)).map_err(|error| Stopped::from(&error))?;
    let keep = Keep {
        report_id: draft.id,
        revision: draft.revision,
        name: draft.name,
        body: draft.body,
        ran_on: today,
        answered: kept::answered(&questions, &typed),
        whole: Whole::default(),
        origin: Origin::Schedule(schedule.id),
    };
    // A patron in it may have left, or the schedule been deleted, while it ran.
    (reader.keep_result(account.id, Keep { whole, ..keep }))
        .map(|_| ())
        .map_err(|_| Stopped::Failed)
}

/// The account, while it still enters and runs reports.
fn account_of(state: &AppState, schedule: &Schedule) -> Result<StaffAccount, Stopped> {
    (state.inner.staff.by_login(&schedule.login))
        .map_err(|_| Stopped::Failed)?
        .filter(|account| {
            account.id == schedule.account
                && account.permissions.contains(&Permission::StaffInterface)
                && elzevir_app::reports::institution::may_run(&account.permissions)
        })
        .ok_or(Stopped::Account)
}

/// Whether a question takes a day told by its place.
pub(super) const fn takes_a_place(asked: &Asked) -> bool {
    matches!(asked.answer, Answer::Day) && !asked.several && asked.choice.is_none()
}

/// The question that keeps a report from having a schedule, when one does: its answer would
/// say who a patron is.
pub(super) fn naming(report: &Checked) -> Option<(&Question, Asked)> {
    (report.questions()).find(|(_, asked)| names_somebody(asked))
}

/// The answers of a schedule as they are on a day. `None` when the report no longer asks what
/// they answer.
pub(super) fn on(report: &Checked, typed: &Typed, today: Date) -> Option<Typed> {
    if naming(report).is_some() {
        return None;
    }
    let asked: Vec<_> = (report.questions())
        .map(|(question, asked)| (field_of(question), asked))
        .collect();
    if typed
        .iter()
        .any(|(name, _)| !asked.iter().any(|(known, _)| known == name))
    {
        return None;
    }
    let answers = asked.iter().flat_map(|(name, asked)| {
        values(typed, name).map(|value| {
            let place = takes_a_place(asked).then(|| Place::of(value)).flatten();
            let value =
                place.map_or_else(|| value.to_owned(), |place| place.day(today).to_string());
            (name.clone(), value)
        })
    });
    Some(answers.collect())
}

/// The words of a day told by its place.
pub(super) fn place_words(t: &I18n, place: Place) -> String {
    t.get(&format!(
        "report-schedule-place-{}",
        place.word().replace('_', "-")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_schedule_leaves_the_last_place_for_a_person() {
        let slots = Arc::new(Semaphore::new(crate::REPORT_PLACES));
        let person = || Arc::clone(&slots).try_acquire_owned();

        // While a schedule runs there is a place for a person, and none for another schedule.
        let schedule = place(&slots).unwrap();
        assert!(!has_room(&slots) && place(&slots).is_none());
        let first = person().unwrap();
        assert!(person().is_err());
        drop(schedule);

        // Beside a person a schedule waits, so that a second person finds the place.
        assert!(!has_room(&slots) && place(&slots).is_none());
        let second = person().unwrap();
        drop((first, second));
        assert!(has_room(&slots) && place(&slots).is_some());
    }
}
