// SPDX-License-Identifier: GPL-3.0-or-later
//! The notice center and the "Notices sent" section of the patron record
//! (docs/specs/circulation/notices.md, items 41 to 50).

use askama::Template;

use crate::{I18n, Notice};

/// The page of the patrons' notices.
#[derive(Template)]
#[template(path = "staff_notice_center.html")]
pub struct StaffNoticeCenter<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's form token.
    pub csrf: &'a str,
    /// What the last action did.
    pub notices: Vec<Notice>,
    /// The record of the only patron listed, with the name when the list has it.
    pub patron: Option<(i64, String)>,
    /// The daily runs.
    pub runs: Vec<RunRow>,
    /// How many of them have not gone through today.
    pub late_runs: u64,
    /// Why e-mail notices wait, when the server cannot send them.
    pub no_mail: Option<String>,
    /// The button that sends again those that may go now, when there is any.
    pub again_all: Option<String>,
    /// The states, "every state" first.
    pub tabs: Vec<NoticeTab>,
    /// The state chosen, as its address has it; empty for every state.
    pub state: &'static str,
    /// The channels: value, name, and whether it is the one chosen.
    pub channels: Vec<(&'static str, String, bool)>,
    /// The page shown, sent back with an action.
    pub page: usize,
    /// "Notices 1 to 50 of 120, the newest first", when there is any.
    pub range: Option<String>,
    /// The notices of the page.
    pub rows: Vec<NoticeRow>,
    /// The previous page, when there is one.
    pub previous_url: Option<String>,
    /// The next page, when there is one.
    pub next_url: Option<String>,
}

/// One state to filter by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticeTab {
    /// Its address.
    pub url: String,
    /// Its name.
    pub label: String,
    /// How many notices it has.
    pub count: usize,
    /// Whether it is the one shown.
    pub current: bool,
}

/// One daily run, in words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunRow {
    /// The run.
    pub name: String,
    /// When it last went through, and what it queued.
    pub said: String,
    /// It has not gone through today, and what to do.
    pub late: Option<String>,
}

/// One notice, in words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticeRow {
    /// The notice, sent back to send it again.
    pub id: i64,
    /// The day it was queued.
    pub day: String,
    /// The patron, surname first.
    pub patron: String,
    /// The patron's record.
    pub patron_url: String,
    /// Which notice.
    pub what: String,
    /// The branch it comes from.
    pub branch: String,
    /// How it goes.
    pub channel: String,
    /// Where it is, with the day it got there.
    pub state: String,
    /// Why a failed one failed, and the next step.
    pub because: Option<String>,
    /// The button that sends it again; none while it waits.
    pub again: Option<String>,
}
