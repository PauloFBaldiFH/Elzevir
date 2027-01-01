// SPDX-License-Identifier: GPL-3.0-or-later
//! The page that asks the questions of a saved report and shows its lines
//! (docs/specs/operations/reports.md, "Report questions").

use askama::Template;

use crate::{CsvOptions, I18n, KeptList};

/// A saved report, ready to run or just run.
#[derive(Template)]
#[template(path = "report_run.html", blocks = ["asked"])]
pub struct ReportRun<'a> {
    /// Interface language.
    pub t: &'a I18n,
    /// Session token of the form.
    pub csrf: &'a str,
    /// Title of the report.
    pub name: &'a str,
    /// Where the form goes: the address of the page itself.
    pub action: &'a str,
    /// Whether the account writes reports, and does not only run them.
    pub writes: bool,
    /// Whether only the questions and the lines are wanted, to go beside the blocks.
    pub part: bool,
    /// The report with a history and an editor, for who changes it, and whether it is written in
    /// SQL and not in blocks.
    pub changes: Option<(i64, bool)>,
    /// Whether a colleague shared it, so that changing it starts a report of one's own.
    pub received: bool,
    /// For the rows behind a number of a report, which number: a page of its own, not saved.
    pub about: Option<&'a str>,
    /// The fields that carry the report itself, when it is not one of the library.
    pub carried: Vec<(String, String)>,
    /// What is asked, in order.
    pub questions: Vec<ReportQuestion>,
    /// Why the report did not run, when no one question is to blame.
    pub refusal: Option<String>,
    /// A page of its lines, once it ran.
    pub result: Option<ReportRunLines>,
    /// Where its schedules are, for a report that has them.
    pub schedules: Option<String>,
    /// What is kept of it, for a report that keeps its results.
    pub kept: Option<KeptList>,
}

/// The manager's page: what the reports the library follows come to.
#[derive(Template)]
#[template(path = "report_panel.html")]
pub struct ReportPanel<'a> {
    /// Interface language.
    pub t: &'a I18n,
    /// Session token of the forms.
    pub csrf: &'a str,
    /// Where a report opens.
    pub opens: &'a str,
    /// Where the page itself is.
    pub address: &'a str,
    /// Where every number is counted again, when some were counted minutes ago.
    pub again: Option<String>,
    /// Its reports, those of the product first.
    pub cards: Vec<PanelCard>,
    /// The reports the account may not read, and why.
    pub unseen: Vec<(String, String)>,
    /// Which branches the numbers are of, when some are of branches.
    pub branches: Option<String>,
    /// Whether the operator opens any report, and not only those of the institution.
    pub writes: bool,
    /// What an account that does not is told.
    pub only_runs: String,
    /// Whether the operator chooses what is pinned.
    pub chooses: bool,
    /// What pinning does and how many reports can be.
    pub most: String,
    /// Whether no other can be pinned.
    pub full: bool,
    /// What the operator can pin: the report with its revision, and its title.
    pub offered: Vec<(String, String)>,
    /// What is pinned: the report and its title.
    pub pinned: Vec<(i64, String)>,
    /// What was just done.
    pub said: Option<String>,
    /// Why what was asked was not done.
    pub refused: Option<String>,
}

/// One report of the manager's page.
pub struct PanelCard {
    /// Its title.
    pub name: String,
    /// The report itself, for the button that opens it. Nothing when it cannot be opened here.
    pub definition: Option<String>,
    /// Where the report runs, for an account that only runs reports.
    pub runs_at: Option<String>,
    /// What it comes to: each number, after what it is of.
    pub figures: Vec<(String, String)>,
    /// Why there is no number.
    pub note: Option<String>,
    /// When it was counted, if some minutes ago.
    pub counted: Option<String>,
}

/// One question with what was answered so far.
pub struct ReportQuestion {
    /// Name in the definition: lower-case letters, digits, and `_`.
    pub name: String,
    /// What the person reads.
    pub label: String,
    /// How it is answered.
    pub input: ReportAnswer,
    /// Why the answer was refused.
    pub mistake: Option<String>,
    /// Whether the page opens on it.
    pub focus: bool,
}

/// How a question is answered.
pub enum ReportAnswer {
    /// A line of text, with the keyboard it asks a phone for.
    Line {
        /// As typed.
        value: String,
        /// `inputmode`.
        keyboard: &'static str,
    },
    /// A calendar day, as typed.
    Day(String),
    /// A calendar day told by its place, which a schedule reads again on every run.
    Place {
        /// Each place: its word, its name, and whether it is picked.
        places: Vec<(&'static str, String, bool)>,
        /// Whether it is the day itself that is picked.
        by_day: bool,
        /// The day written beside.
        day: String,
    },
    /// A value on each line.
    List {
        /// As typed.
        value: String,
        /// How to write it.
        hint: String,
    },
    /// One value picked by name: number, name, and whether it is picked.
    One(Vec<(i64, String, bool)>),
    /// Any of the values, picked the same way.
    Any(Vec<(i64, String, bool)>),
}

/// A cell of a report.
pub struct ReportCell {
    /// What it says.
    pub text: String,
    /// What its button sends to open the rows it is made of, when it has some.
    pub opens: Option<String>,
}

/// A page of a report that ran.
pub struct ReportRunLines {
    /// How many lines there are, and which page this is.
    pub count: String,
    /// Which branches they are of, for a report of what belongs to a branch.
    pub branches: Option<String>,
    /// What is drawn of its first lines, when its author asked for a chart.
    pub chart: Option<ReportRunChart>,
    /// The heading of each column.
    pub headings: Vec<ReportHeading>,
    /// The cells of each line.
    pub lines: Vec<Vec<ReportCell>>,
    /// What each column comes to over the whole report. Empty when it has no totals.
    pub totals: Vec<ReportCell>,
    /// The fields of the answers it ran with, to ask for another page of the same.
    pub answers: Vec<(String, String)>,
    /// Other fields the form carries: the report itself, when it is not one of the library or
    /// its numbers open their rows.
    pub carried: Vec<(String, String)>,
    /// What pressing a number does, when some can be.
    pub opens: Option<String>,
    /// Why the totals open nothing, when only they do not.
    pub apart: Option<String>,
    /// How it is sorted, as the form sends it when no heading is pressed. Empty for the
    /// order of the author.
    pub sort: String,
    /// The page shown, from 1.
    pub page: u64,
    /// Pages in all, 1 when there is no line.
    pub pages: u64,
    /// Lines of a page, and whether they are the ones chosen.
    pub sizes: Vec<(u64, bool)>,
    /// The tools the whole of it can be sent to.
    pub sends: Vec<ReportSend>,
    /// What sending does, or that no tool takes many of what it lists.
    pub sends_note: Option<String>,
    /// How a CSV file starts out, for an account that may download the report.
    pub file: Option<CsvOptions>,
    /// Where the form goes to keep the whole result, where it can be kept.
    pub keep: Option<String>,
}

/// The chart of a report. Places and lengths are percentages, ready for the attributes of SVG.
pub struct ReportRunChart {
    /// What it draws and by which groups.
    pub name: String,
    /// What of the report it leaves to the table.
    pub notes: Vec<String>,
    /// What is drawn.
    pub shape: ChartShape,
}

/// What a chart is made of.
pub enum ChartShape {
    /// A bar for each line, from zero.
    Bars(Vec<ChartStrip>),
    /// A part of the whole for each line.
    Shares(Vec<ChartStrip>),
    /// A point for each line of each series.
    Lines {
        /// Its series, one when the chart has a single one.
        series: Vec<ChartLine>,
        /// The names written under them.
        names: Vec<ChartName>,
        /// The values written beside them, each after its place down. Zero comes first.
        scale: Vec<(String, String)>,
    },
    /// Why there is nothing to draw.
    Nothing(String),
}

/// A bar, or a part of the whole.
pub struct ChartStrip {
    /// The groups of the line, over its first strip, when `name` is that of a series.
    pub heading: Option<String>,
    /// The groups of the line, or the name of the series.
    pub name: String,
    /// The number of the series, from 1, for its color. Zero when it has none.
    pub mark: usize,
    /// Its value, as the table writes it.
    pub value: String,
    /// Where it starts.
    pub start: String,
    /// How long it is.
    pub length: String,
}

/// The points of one series.
pub struct ChartLine {
    /// Its name, empty for a single one.
    pub name: String,
    /// Its number, from 1, for the shape of its points. Zero for a single one.
    pub mark: usize,
    /// Those with a value.
    pub points: Vec<ChartPoint>,
    /// What joins one to the next.
    pub joints: Vec<ChartJoint>,
}

/// A point of a chart.
pub struct ChartPoint {
    /// The groups of the line, and the series if it has one.
    pub name: String,
    /// Its value, as the table writes it.
    pub value: String,
    /// Its place across.
    pub x: String,
    /// Its place down.
    pub y: String,
}

/// A name under a point of a chart.
pub struct ChartName {
    /// Its place across.
    pub x: String,
    /// Which part of the text is there, as SVG says it.
    pub anchor: &'static str,
    /// The name, cut when it is long.
    pub text: String,
}

/// What joins two points, each by its places across and down.
pub struct ChartJoint {
    /// The first.
    pub from: (String, String),
    /// The next.
    pub to: (String, String),
}

/// The heading of a column.
pub struct ReportHeading {
    /// Its words.
    pub text: String,
    /// What its button sends to sort by it, or the other way round when it is sorted so
    /// already. Absent when the report does not sort.
    pub sorts: Option<String>,
    /// `ascending` or `descending`, when the lines follow it.
    pub sorted: Option<&'static str>,
}

/// A tool that takes the records of a report.
pub struct ReportSend {
    /// How the form names it.
    pub name: &'static str,
    /// What its button says.
    pub label: String,
}

/// The records of a report on their way to a tool.
#[derive(Template)]
#[template(path = "report_sent.html")]
pub struct ReportSent<'a> {
    /// Interface language.
    pub t: &'a I18n,
    /// Session token of the forms.
    pub csrf: &'a str,
    /// Title of the report.
    pub name: &'a str,
    /// The name of the tool.
    pub tool: String,
    /// How many records go.
    pub count: String,
    /// How many do not, when some do not fit.
    pub left: Option<String>,
    /// How they are divided, when in several parts.
    pub in_parts: Option<String>,
    /// Where the tool takes them.
    pub action: &'a str,
    /// How it takes a form that is posted; nothing when it takes them in its address.
    pub posts: Option<&'static str>,
    /// Each part.
    pub parts: Vec<ReportSendPart>,
}

/// As many records as the tool takes at a time.
pub struct ReportSendPart {
    /// Which they are.
    pub label: String,
    /// The fields of the form of the tool.
    pub fields: Vec<(&'static str, String)>,
}
