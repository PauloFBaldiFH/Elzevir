// SPDX-License-Identifier: GPL-3.0-or-later
//! `circ.change_calendar` and each branch's calendar (docs/specs/circulation/calendar.md).

use elzevir_app::calendar::{
    CalendarAction, CalendarBook, CalendarChange, DayHours, DuesOnClosedDays, Holiday, HolidayText,
    HolidayWhen, PostponeDues, checked_annual, checked_hours, checked_text, checked_weekday, dates,
};
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationOutput, CirculationRefusal,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::staff::StaffId;
use elzevir_domain::calendar::{AnnualHoliday, Calendar, DatedEntry};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::due_date::{LibraryHours, OpeningHours};
use jiff::Zoned;
use jiff::civil::{Date, Time, Weekday};
use rusqlite::{Connection, params};

use crate::catalog::exists;
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError};

type Applied = Result<WriteOutput, CommandFailed<WriteRefusal>>;

const fn refused(refusal: CirculationRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Circulation(refusal))
}

fn written(result: rusqlite::Result<usize>) -> Result<usize, CommandFailed<WriteRefusal>> {
    result.map_err(|error| StoreError::from(error).into())
}

/// Applies `circ.change_calendar` inside the writer's transaction. Setting an entry that
/// exists replaces it with the new title.
pub(crate) fn change(connection: &Connection, change: &CalendarChange) -> Applied {
    let branch = change.branch.0;
    if !exists(connection, "SELECT 1 FROM branches WHERE id = ?1", branch)? {
        return Err(refused(CirculationRefusal::UnknownBranch));
    }
    let entries = match &change.action {
        CalendarAction::CloseWeekday { weekday, text } => {
            let weekday = checked_weekday(*weekday).map_err(refused)?;
            let text = checked_text(text).map_err(refused)?;
            written(connection.execute(
                "INSERT OR REPLACE INTO calendar_weekly (branch_id, weekday, title, description)
                 VALUES (?1, ?2, ?3, ?4)",
                params![branch, weekday, text.title, text.description],
            ))?
        }
        CalendarAction::CloseAnnually { holiday, text } => {
            let holiday = checked_annual(*holiday).map_err(refused)?;
            let text = checked_text(text).map_err(refused)?;
            written(connection.execute(
                "INSERT OR REPLACE INTO calendar_annual (branch_id, month, day, title, description)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    branch,
                    holiday.month,
                    holiday.day,
                    text.title,
                    text.description
                ],
            ))?
        }
        CalendarAction::SetDates {
            first,
            last,
            entry,
            text,
        } => {
            let days = dates(*first, *last).map_err(refused)?;
            let text = checked_text(text).map_err(refused)?;
            let open = matches!(entry, DatedEntry::Open);
            let mut statement = connection
                .prepare_cached(
                    "INSERT OR REPLACE INTO calendar_dates (branch_id, day, open, title, description)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                )
                .map_err(StoreError::from)?;
            let mut count = 0;
            for day in days {
                count += written(statement.execute(params![
                    branch,
                    day.to_string(),
                    open,
                    text.title,
                    text.description
                ]))?;
            }
            count
        }
        CalendarAction::ReopenWeekday(weekday) => {
            let weekday = checked_weekday(*weekday).map_err(refused)?;
            written(connection.execute(
                "DELETE FROM calendar_weekly WHERE branch_id = ?1 AND weekday = ?2",
                params![branch, weekday],
            ))?
        }
        CalendarAction::RemoveAnnual(holiday) => written(connection.execute(
            "DELETE FROM calendar_annual WHERE branch_id = ?1 AND month = ?2 AND day = ?3",
            params![branch, holiday.month, holiday.day],
        ))?,
        CalendarAction::RemoveDates { first, last } => {
            // Checked like a new range, so that a mistyped range removes nothing.
            dates(*first, *last).map_err(refused)?;
            written(connection.execute(
                "DELETE FROM calendar_dates WHERE branch_id = ?1 AND day BETWEEN ?2 AND ?3",
                params![branch, first.to_string(), last.to_string()],
            ))?
        }
        CalendarAction::SetHours(week) => {
            set_hours(connection, branch, checked_hours(week).map_err(refused)?)?
        }
        CalendarAction::CopyTo { to, after } => copy(connection, branch, to.0, *after)?,
    };
    Ok(WriteOutput::Circulation(
        CirculationOutput::CalendarChanged { entries },
    ))
}

/// Saves the hours of the week, counting the weekdays that change.
fn set_hours(
    connection: &Connection,
    branch: i64,
    week: &[Option<DayHours>; 7],
) -> Result<usize, CommandFailed<WriteRefusal>> {
    let mut count = 0;
    for (weekday, day) in (0_u8..).zip(week) {
        count += set_day(connection, branch, weekday, *day)?;
    }
    Ok(count)
}

/// Saves the hours of one weekday, already checked: how many rows changed, one or none.
pub(crate) fn set_day(
    connection: &Connection,
    branch: i64,
    weekday: u8,
    day: Option<DayHours>,
) -> Result<usize, CommandFailed<WriteRefusal>> {
    let day = day.filter(|day| day.opens.is_some() || day.closes.is_some());
    written(if let Some(day) = day {
        connection.execute(
            "INSERT INTO opening_hours (branch_id, weekday, opens, closes)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (branch_id, weekday)
             DO UPDATE SET opens = excluded.opens, closes = excluded.closes
             WHERE opens IS NOT excluded.opens OR closes IS NOT excluded.closes",
            params![
                branch,
                weekday,
                day.opens.map(minutes),
                day.closes.map(minutes)
            ],
        )
    } else {
        connection.execute(
            "DELETE FROM opening_hours WHERE branch_id = ?1 AND weekday = ?2",
            params![branch, weekday],
        )
    })
}

/// A time as stored, `HH:MM`.
fn minutes(time: Time) -> String {
    time.strftime("%H:%M").to_string()
}

/// Copies what `to` does not have yet: `OR IGNORE` keeps the receiving branch's entries.
fn copy(
    connection: &Connection,
    from: i64,
    to: i64,
    after: Date,
) -> Result<usize, CommandFailed<WriteRefusal>> {
    if !exists(connection, "SELECT 1 FROM branches WHERE id = ?1", to)? {
        return Err(refused(CirculationRefusal::UnknownBranch));
    }
    let weekly = written(connection.execute(
        "INSERT OR IGNORE INTO calendar_weekly (branch_id, weekday, title, description)
         SELECT ?2, weekday, title, description FROM calendar_weekly WHERE branch_id = ?1",
        params![from, to],
    ))?;
    let annual = written(connection.execute(
        "INSERT OR IGNORE INTO calendar_annual (branch_id, month, day, title, description)
         SELECT ?2, month, day, title, description FROM calendar_annual WHERE branch_id = ?1",
        params![from, to],
    ))?;
    let dated = written(connection.execute(
        "INSERT OR IGNORE INTO calendar_dates (branch_id, day, open, title, description)
         SELECT ?2, day, open, title, description FROM calendar_dates
         WHERE branch_id = ?1 AND day > ?3",
        params![from, to, after.to_string()],
    ))?;
    let hours = written(connection.execute(
        "INSERT OR IGNORE INTO opening_hours (branch_id, weekday, opens, closes)
         SELECT ?2, weekday, opens, closes FROM opening_hours WHERE branch_id = ?1",
        params![from, to],
    ))?;
    Ok(weekly + annual + dated + hours)
}

/// A stored date; a malformed one is a storage failure, never a guess.
fn day(text: &str) -> rusqlite::Result<Date> {
    text.parse().map_err(|error: jiff::Error| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, error.into())
    })
}

fn unavailable(error: impl std::fmt::Display) -> CirculationDeskError {
    CirculationDeskError::Unavailable(error.to_string())
}

/// Every entry of `branch`, in the order [`CalendarBook::holidays`] promises.
pub(crate) fn read_holidays(
    connection: &Connection,
    branch: i64,
) -> rusqlite::Result<Vec<Holiday>> {
    let text = |row: &rusqlite::Row<'_>, at: usize| -> rusqlite::Result<HolidayText> {
        Ok(HolidayText {
            title: row.get(at)?,
            description: row.get(at + 1)?,
        })
    };
    let mut holidays = Vec::new();
    let mut weekly = connection.prepare_cached(
        "SELECT weekday, title, description FROM calendar_weekly
         WHERE branch_id = ?1 ORDER BY weekday",
    )?;
    for holiday in weekly.query_map([branch], |row| {
        Ok(Holiday {
            when: HolidayWhen::Weekly(row.get(0)?),
            text: text(row, 1)?,
        })
    })? {
        holidays.push(holiday?);
    }
    let mut annual = connection.prepare_cached(
        "SELECT month, day, title, description FROM calendar_annual
         WHERE branch_id = ?1 ORDER BY month, day",
    )?;
    for holiday in annual.query_map([branch], |row| {
        Ok(Holiday {
            when: HolidayWhen::Annual(AnnualHoliday {
                month: row.get(0)?,
                day: row.get(1)?,
            }),
            text: text(row, 2)?,
        })
    })? {
        holidays.push(holiday?);
    }
    let mut dated = connection.prepare_cached(
        "SELECT day, open, title, description FROM calendar_dates
         WHERE branch_id = ?1 ORDER BY day",
    )?;
    for holiday in dated.query_map([branch], |row| {
        let entry = if row.get::<_, bool>(1)? {
            DatedEntry::Open
        } else {
            DatedEntry::Closed
        };
        Ok(Holiday {
            when: HolidayWhen::Dated(day(&row.get::<_, String>(0)?)?, entry),
            text: text(row, 2)?,
        })
    })? {
        holidays.push(holiday?);
    }
    Ok(holidays)
}

/// The calendar of `branch`, for the calendar book and for the writer's own decisions.
pub(crate) fn read_calendar(connection: &Connection, branch: i64) -> rusqlite::Result<Calendar> {
    let mut calendar = Calendar::always_open();
    for holiday in read_holidays(connection, branch)? {
        calendar = match holiday.when {
            HolidayWhen::Weekly(offset) => {
                let weekday = i8::try_from(offset)
                    .ok()
                    .and_then(|offset| Weekday::from_sunday_zero_offset(offset).ok())
                    .ok_or_else(|| {
                        rusqlite::Error::FromSqlConversionFailure(
                            0,
                            rusqlite::types::Type::Integer,
                            format!("stored weekday {offset}").into(),
                        )
                    })?;
                calendar.closed_every(weekday)
            }
            HolidayWhen::Annual(holiday) => calendar.closed_annually(holiday),
            HolidayWhen::Dated(date, entry) => calendar.on(date, entry),
        };
    }
    Ok(calendar)
}

/// The opening hours of `branch`; a weekday without a row is `None`.
pub(crate) fn read_hours(connection: &Connection, branch: i64) -> rusqlite::Result<LibraryHours> {
    let mut week = LibraryHours::default();
    let mut rows = connection
        .prepare_cached("SELECT weekday, opens, closes FROM opening_hours WHERE branch_id = ?1")?;
    let mut rows = rows.query([branch])?;
    while let Some(row) = rows.next()? {
        let time = |at: usize| -> rusqlite::Result<Option<Time>> {
            row.get::<_, Option<String>>(at)?
                .map(|text| Time::strptime("%H:%M", text))
                .transpose()
                .map_err(|error| {
                    rusqlite::Error::FromSqlConversionFailure(
                        at,
                        rusqlite::types::Type::Text,
                        error.into(),
                    )
                })
        };
        if let Some(day) = week.0.get_mut(usize::from(row.get::<_, u8>(0)?)) {
            *day = Some(OpeningHours {
                open: time(1)?,
                close: time(2)?,
            });
        }
    }
    Ok(week)
}

impl CalendarBook for ElzevirStore {
    fn calendar(&self, branch: BranchId) -> Result<Calendar, CirculationDeskError> {
        self.readers()
            .read(|c| read_calendar(c, branch.0))
            .map_err(unavailable)
    }

    fn holidays(&self, branch: BranchId) -> Result<Vec<Holiday>, CirculationDeskError> {
        self.readers()
            .read(|c| read_holidays(c, branch.0))
            .map_err(unavailable)
    }

    fn hours(&self, branch: BranchId) -> Result<LibraryHours, CirculationDeskError> {
        self.readers()
            .read(|c| read_hours(c, branch.0))
            .map_err(unavailable)
    }

    fn change(
        &self,
        actor: StaffId,
        change: CalendarChange,
    ) -> Result<CirculationOutput, CirculationDeskError> {
        self.write_calendar(actor, CirculationCommand::ChangeCalendar(change))
    }

    fn dues_on_closed_days(
        &self,
        branch: BranchId,
        at: &Zoned,
    ) -> Result<Option<DuesOnClosedDays>, CirculationDeskError> {
        self.readers()
            .read(|c| {
                let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                crate::postponed_dues::count(c, branch, (at, &policy))
            })
            .map_err(unavailable)
    }

    fn postpone_dues(
        &self,
        actor: StaffId,
        asked: PostponeDues,
    ) -> Result<CirculationOutput, CirculationDeskError> {
        self.write_calendar(actor, CirculationCommand::PostponeDues(asked))
    }
}

impl ElzevirStore {
    /// Runs a command of the calendar page and waits for it.
    fn write_calendar(
        &self,
        actor: StaffId,
        command: CirculationCommand,
    ) -> Result<CirculationOutput, CirculationDeskError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::Circulation(command))
            .map_err(|error| match error {
                SubmitError::Busy => CirculationDeskError::Busy,
                SubmitError::Closed => unavailable(error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::Circulation(output)) => Ok(output),
            Ok(_) => Err(unavailable("the writer answered with another result")),
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(refusal))) => {
                Err(CirculationDeskError::Refused(refusal))
            }
            Err(failure) => Err(unavailable(failure)),
        }
    }
}
