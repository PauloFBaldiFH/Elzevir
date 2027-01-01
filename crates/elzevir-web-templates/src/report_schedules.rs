// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of the schedules of a report (docs/specs/operations/reports.md, "Reports on a
//! schedule").

use askama::Template;

use crate::{I18n, Notice, ReportAnswer, ReportQuestion, ScheduleSends};

/// The schedules of a report, with the form of a new one, or one of them to change.
#[derive(Template)]
#[template(path = "report_schedules.html")]
pub struct ReportSchedules<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Session token of the forms.
    pub csrf: &'a str,
    /// Title of the report.
    pub name: &'a str,
    /// The page with all of them.
    pub list: &'a str,
    /// The page that runs the report.
    pub run: &'a str,
    /// Each schedule. None when one is changed.
    pub rows: Vec<ScheduleRow>,
    /// What a schedule does and what it keeps.
    pub limits: String,
    /// Why the report takes no new one.
    pub closed: Option<String>,
    /// The form, when there is one.
    pub form: Option<ScheduleForm>,
    /// What was done, or why it was not.
    pub notice: Option<&'a Notice>,
}

/// A schedule in the list.
pub struct ScheduleRow {
    /// Its page.
    pub address: String,
    /// Its name.
    pub name: String,
    /// The days and the time, in words.
    pub when: String,
    /// The account it runs as.
    pub login: String,
    /// Its last run: when, how it ended, and the page of its result.
    pub last: Option<(String, String, Option<String>)>,
    /// To whom its last result went, and what became of it.
    pub deliveries: Vec<String>,
    /// When it runs next.
    pub next: Option<String>,
    /// Whether it does not run for now.
    pub paused: bool,
    /// Whether it is of the account that looks, which alone changes and resumes it.
    pub mine: bool,
}

/// The fields of a schedule.
pub struct ScheduleForm {
    /// Where it goes.
    pub action: String,
    /// Whether it changes one that exists.
    pub changes: bool,
    /// Its name.
    pub name: String,
    /// Whether it runs on a day of the month, and not of the week.
    pub monthly: bool,
    /// The days of the week: number, name, and whether it is picked.
    pub weekdays: Vec<(String, String, bool)>,
    /// The days of the month, and whether it is picked.
    pub month_days: Vec<(i8, bool)>,
    /// The time.
    pub at: String,
    /// What the report asks.
    pub questions: Vec<ReportQuestion>,
    /// Who gets the result.
    pub sends: ScheduleSends,
    /// Whether what the fields hold was typed and refused.
    pub unsaved: bool,
    /// The mark of the schedule as the form showed it; empty for a new one.
    pub read: String,
}
