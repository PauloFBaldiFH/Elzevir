// SPDX-License-Identifier: GPL-3.0-or-later
//! The reports of the institution (docs/specs/operations/reports.md, "Reports of the
//! institution").

use askama::Template;

use crate::{I18n, Notice};

/// The list of the reports of the institution.
#[derive(Template)]
#[template(path = "report_institution.html")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is an independent state of the list"
)]
pub struct ReportsOfAll<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Session token of the forms.
    pub csrf: &'a str,
    /// Whether the institution has a report this account may open.
    pub any: bool,
    /// Whether the account writes reports, and does not only run them.
    pub writes: bool,
    /// The reports on this page.
    pub rows: Vec<InstitutionReportRow>,
    /// How many there are, and which page this is.
    pub count: String,
    /// Each group with a report: its number, its name, and whether it is the one asked for.
    pub groups: Vec<(i64, String, bool)>,
    /// The words looked for.
    pub search: &'a str,
    /// Whether only the marked ones are shown.
    pub favorites: bool,
    /// How the list is sorted, as the address says it.
    pub order: &'static str,
    /// Whether anything narrows the list.
    pub narrowed: bool,
    /// This very list, to come back to.
    pub back: String,
    /// The page before.
    pub previous: Option<String>,
    /// The page after.
    pub next: Option<String>,
}

/// A report in the list.
pub struct InstitutionReportRow {
    /// Its number.
    pub id: i64,
    /// Its title.
    pub name: String,
    /// Its group and subgroup, in words.
    pub shelf: Option<String>,
    /// Whether it is written in SQL.
    pub sql: bool,
    /// Its last revision.
    pub revision: i64,
    /// When that was saved, in UTC.
    pub saved_at: String,
    /// Whether this account marked it.
    pub favorite: bool,
    /// Whether it opens on the page that runs it.
    pub runs: bool,
}

/// The fields that say where a report stands, with the names there are.
pub struct ReportShelf {
    /// The group.
    pub group: String,
    /// The subgroup.
    pub subgroup: String,
    /// The groups there are.
    pub groups: Vec<String>,
    /// The subgroups there are, of any group.
    pub subgroups: Vec<String>,
    /// Whether what the fields hold was typed and refused.
    pub unsaved: bool,
}

impl ReportShelf {
    /// The fields with these values, offering `names`, each with whether it is a subgroup.
    #[must_use]
    pub fn new(group: String, subgroup: String, names: &[(&str, bool)], unsaved: bool) -> Self {
        let those = |inside: bool| {
            let mut names: Vec<_> = (names.iter())
                .filter(|(_, is_subgroup)| *is_subgroup == inside)
                .map(|(name, _)| (*name).to_owned())
                .collect();
            names.sort();
            names.dedup();
            names
        };
        Self {
            group,
            subgroup,
            groups: those(false),
            subgroups: those(true),
            unsaved,
        }
    }
}

/// One report of the institution: where it stands, and its end.
#[derive(Template)]
#[template(path = "report_of_all.html")]
pub struct ReportOfAll<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Session token of the forms.
    pub csrf: &'a str,
    /// Its number.
    pub id: i64,
    /// Its title.
    pub name: &'a str,
    /// Its last revision.
    pub revision: i64,
    /// Who saved that, and when, in words.
    pub saved: String,
    /// Whether it opens on the page that runs it.
    pub runs: bool,
    /// How many kept results and schedules go with it, in words, when there are any.
    pub goes: Vec<String>,
    /// Where it stands.
    pub shelf: ReportShelf,
    /// What it says of its address, unless it is written in SQL.
    pub address: Option<ReportAddress>,
    /// Why a change was refused.
    pub notice: Option<&'a Notice>,
}

/// How a report answers at an address of the API.
pub struct ReportAddress {
    /// For how long an answer can be given again: minutes, words, and whether it is chosen.
    pub validities: Vec<(i64, String, bool)>,
    /// The name of each question in the address, and what it asks.
    pub parameters: Vec<(String, String)>,
    /// Whether it answers.
    pub marked: bool,
    /// The login of who made it public, when it is.
    pub public_by: Option<String>,
    /// Why it cannot be public, when it cannot.
    pub closed: Option<String>,
    /// Whether this account may make it public.
    pub administers: bool,
}

/// The keys of an account, that open reports by address.
#[derive(Template)]
#[template(path = "report_keys.html")]
pub struct ReportKeys<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Session token of the forms.
    pub csrf: &'a str,
    /// Each key: number, name, the day it was made, the last day it works, and the day it was
    /// last used, in words.
    pub rows: Vec<(i64, String, String, String, String)>,
    /// The key just made, which is shown this once.
    pub made: Option<&'a str>,
    /// The name as it was typed.
    pub name: &'a str,
    /// The days a key can last: how many, words, and whether it is chosen.
    pub days: Vec<(i64, String, bool)>,
    /// Whether what the fields hold was typed and refused.
    pub unsaved: bool,
    /// What was done, or why it was not.
    pub notice: Option<&'a Notice>,
}

/// The form that gives one's own report to the institution.
#[derive(Template)]
#[template(path = "report_give.html")]
pub struct ReportGive<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Session token of the form.
    pub csrf: &'a str,
    /// The number of the report.
    pub id: i64,
    /// Its title among one's own.
    pub own_name: &'a str,
    /// The revision that is given.
    pub revision: i64,
    /// The title it takes.
    pub name: &'a str,
    /// Where it will stand.
    pub shelf: ReportShelf,
    /// Why it was refused.
    pub notice: Option<&'a Notice>,
}

/// The groups of the reports of the institution.
#[derive(Template)]
#[template(path = "report_groups.html")]
pub struct ReportGroups<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Session token of the forms.
    pub csrf: &'a str,
    /// Each group, followed by its subgroups.
    pub rows: Vec<ReportGroupRow>,
    /// Why a change was refused.
    pub notice: Option<&'a Notice>,
}

/// A group or a subgroup.
pub struct ReportGroupRow {
    /// Its number.
    pub id: i64,
    /// Whether it is a subgroup of the group above.
    pub inside: bool,
    /// Its name.
    pub name: String,
    /// The name in the field: its own, or the one that was refused.
    pub typed: String,
    /// Whether the name in the field was refused.
    pub refused: bool,
    /// How many reports it has, in words.
    pub reports: String,
}
