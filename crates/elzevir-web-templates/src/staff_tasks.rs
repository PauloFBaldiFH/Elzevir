// SPDX-License-Identifier: GPL-3.0-or-later
//! The pages of what the server does by itself (docs/specs/operations/tasks.md, items 14 to
//! 22).

use askama::Template;

use crate::{I18n, Notice, NoticeTab, ScheduleRow};

/// The list of the tasks.
#[derive(Template)]
#[template(path = "staff_tasks.html")]
pub struct StaffTasks<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's form token.
    pub csrf: &'a str,
    /// What the run just asked for did.
    pub notice: Option<Notice>,
    /// How many tasks there are.
    pub total: u64,
    /// How many of them need attention.
    pub behind: u64,
    /// The tasks.
    pub rows: Vec<TaskRow>,
    /// The reports on a schedule, each with the name of a report the account opens.
    pub schedules: Vec<(Option<String>, ScheduleRow)>,
    /// The search index, which follows each change and has no runs.
    pub index: TaskIndex,
    /// The loans whose due date cannot be read, when there is any.
    pub loans: Option<UnreadLoanList>,
}

/// The loans whose due date cannot be read (docs/specs/operations/tasks.md, item 19a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadLoanList {
    /// "2 loans have…", and what it stops.
    pub about: String,
    /// "The first 100 are shown", when there are more.
    pub cut: Option<String>,
    /// Who gives them a date, for an account that may not.
    pub closed: Option<String>,
    /// Where the form goes.
    pub action: &'static str,
    /// The loans.
    pub rows: Vec<UnreadLoanRow>,
}

/// One of those loans, in words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadLoanRow {
    /// The Item's number.
    pub item: i64,
    /// The title.
    pub title: String,
    /// The barcode, when it has one.
    pub barcode: Option<String>,
    /// The day it was lent, when that can be read.
    pub lent: Option<String>,
    /// The day typed and in doubt, which the button confirms.
    pub doubted: Option<String>,
}

/// How the search index follows the database, in words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskIndex {
    /// Whether every change is in it.
    pub last: String,
    /// Why it needs attention, and what to do.
    pub behind: Option<String>,
}

/// One task, in words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskRow {
    /// Its number, sent back to run it.
    pub number: i64,
    /// The page of its runs.
    pub url: String,
    /// Its name.
    pub name: String,
    /// What it does.
    pub about: String,
    /// When it last ran, and with what result.
    pub last: String,
    /// Why it needs attention, and what to do.
    pub behind: Option<String>,
    /// When it runs next, or why it is off.
    pub next: String,
    /// How often it runs; none when it is off.
    pub cadence: Option<String>,
    /// It is a daily task already done today.
    pub done_today: bool,
    /// Whether running it now would do anything.
    pub can_run: bool,
}

/// The runs of one task.
#[derive(Template)]
#[template(path = "staff_task_runs.html")]
pub struct StaffTaskRuns<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The task.
    pub task: TaskRow,
    /// The page of what people asked of it.
    pub history: String,
    /// Every run, or only those that did something.
    pub tabs: Vec<NoticeTab>,
    /// "Runs 1 to 50 of 120, the newest first", when there is any.
    pub range: Option<String>,
    /// The runs of the page.
    pub lines: Vec<RunLine>,
    /// The previous page, when there is one.
    pub previous_url: Option<String>,
    /// The next page, when there is one.
    pub next_url: Option<String>,
}

/// One run, in words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunLine {
    /// When it started.
    pub started: String,
    /// When it ended; empty while it runs.
    pub ended: String,
    /// How it ended.
    pub outcome: String,
    /// What it did; empty when it did not go to its end.
    pub did: String,
    /// Who asked for it.
    pub asked_by: String,
    /// Whether it did not go to its end.
    pub attention: bool,
}
