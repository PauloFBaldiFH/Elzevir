// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's opening hours (`library_hours`) for the switch
//! (docs/specs/migration/koha-cutover.md, item 7b.1). Each row becomes the hours of the
//! same weekday in the same branch's calendar.

use std::collections::BTreeMap;

use jiff::civil::Time;
use serde::{Deserialize, Serialize};

use super::dump::{Row, Table};
use super::{KohaPlan, text};
use crate::calendar::{DayHours, checked_hours};

/// The hours of a branch on one weekday, ready for the writer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaHours {
    /// `library_id`.
    pub branch: String,
    /// `day`, `0` for Sunday.
    pub weekday: u8,
    /// `open_time` and `close_time`, to the minute.
    pub hours: DayHours,
}

/// Why the hours of a weekday do not come.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum HoursLeftover {
    /// No `library_id`, or no weekday from 0 to 6.
    Incomplete,
    /// A time that a day does not have.
    BadTime,
    /// The closing is not after the opening.
    ClosesFirst,
    /// A `library_id` the Elzevir does not have.
    UnknownBranch,
}

/// How the hours of a weekday are named in the reports: `CTR weekday 1`.
#[must_use]
pub fn hours_name(branch: &str, weekday: u8) -> String {
    format!("{branch} weekday {weekday}")
}

/// A time of the row to the minute, `None` when `NULL`.
fn time(row: &Row, column: &str) -> Result<Option<Time>, HoursLeftover> {
    text(row, column)
        .map(|time| {
            Time::strptime("%H:%M:%S", time.as_str())
                .and_then(|time| Time::new(time.hour(), time.minute(), 0, 0))
        })
        .transpose()
        .map_err(|_| HoursLeftover::BadTime)
}

/// The hours of a row, or `None` when both times are `NULL`, as Koha saves the weekdays
/// left empty in its form.
fn hours(row: &Row, weekday: Option<u8>) -> Result<Option<(u8, DayHours)>, HoursLeftover> {
    let weekday = weekday.ok_or(HoursLeftover::Incomplete)?;
    let hours = DayHours {
        opens: time(row, "open_time")?,
        closes: time(row, "close_time")?,
    };
    if hours.opens.is_none() && hours.closes.is_none() {
        return Ok(None);
    }
    let mut week = [None; 7];
    if let Some(day) = week.get_mut(usize::from(weekday)) {
        *day = Some(hours);
    }
    checked_hours(&week).map_err(|_| HoursLeftover::ClosesFirst)?;
    Ok(Some((weekday, hours)))
}

/// Reads the table into the plan, by branch and weekday.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    for row in tables.get(&Table::LibraryHours).into_iter().flatten() {
        let branch = text(row, "library_id");
        let weekday = text(row, "day")
            .and_then(|day| day.parse().ok())
            .filter(|day| *day <= 6);
        let name = || {
            let day = weekday.map_or_else(|| "?".to_owned(), |day: u8| day.to_string());
            format!("{} weekday {day}", branch.as_deref().unwrap_or("?"))
        };
        match (hours(row, weekday), &branch) {
            (Ok(None), _) => {}
            (Ok(Some((weekday, hours))), Some(branch)) => plan.hours.push(KohaHours {
                branch: branch.clone(),
                weekday,
                hours,
            }),
            (Ok(Some(_)), None) => plan.hours_left.push((name(), HoursLeftover::Incomplete)),
            (Err(why), _) => plan.hours_left.push((name(), why)),
        }
    }
    plan.hours
        .sort_by(|a, b| (&a.branch, a.weekday).cmp(&(&b.branch, b.weekday)));
    plan.hours_left.sort();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn koha_opening_hours_become_the_hours_of_their_branch() {
        let dump = format!(
            "{}\nCREATE TABLE `library_hours` (`library_id` varchar(10) NOT NULL, \
             `day` enum('0','1','2','3','4','5','6') NOT NULL DEFAULT '0', \
             `open_time` time DEFAULT NULL, `close_time` time DEFAULT NULL);\n\
             INSERT INTO `library_hours` VALUES ('CTR','1','08:00:00','18:30:00'),\
             ('CTR','0',NULL,NULL),('CTR','4','08:00:00',NULL),('BIB','6','09:00:00','12:00:59'),\
             ('CTR','2','18:00:00','08:00:00'),('CTR','3','08:00:00','24:00:00'),\
             ('CTR','','08:00:00','18:00:00');\n",
            include_str!("../../tests/data/koha-patrons.sql")
        );
        let zone = jiff::tz::TimeZone::UTC;
        let plan =
            super::super::plan(dump.as_bytes(), jiff::civil::date(2026, 12, 22), &zone).unwrap();
        let read: Vec<(String, Option<i8>, Option<i8>)> = plan
            .hours
            .iter()
            .map(|day| {
                let minutes = |time: Option<Time>| time.map(Time::minute);
                (
                    hours_name(&day.branch, day.weekday),
                    minutes(day.hours.opens),
                    minutes(day.hours.closes),
                )
            })
            .collect();
        assert_eq!(
            read,
            [
                ("BIB weekday 6".to_owned(), Some(0), Some(0)),
                ("CTR weekday 1".to_owned(), Some(0), Some(30)),
                ("CTR weekday 4".to_owned(), Some(0), None),
            ]
        );
        assert_eq!(
            plan.hours_left,
            [
                ("CTR weekday 2".to_owned(), HoursLeftover::ClosesFirst),
                ("CTR weekday 3".to_owned(), HoursLeftover::BadTime),
                ("CTR weekday ?".to_owned(), HoursLeftover::Incomplete),
            ]
        );
        // The hours go to the writer even in a library without closed days.
        let batches = plan.calendar_batches();
        assert_eq!((batches.len(), batches[0].hours.len()), (1, 3));
    }
}
