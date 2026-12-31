// SPDX-License-Identifier: GPL-3.0-or-later
//! What the library subscribes to and does not keep: its home, its lists, and its forms
//! (docs/specs/acquisitions/electronic-resources.md, sections 2 to 5).

use askama::Template;

use crate::{I18n, Notice};

/// One value a field may take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnlineOption {
    /// What is sent.
    pub value: String,
    /// What is read.
    pub label: String,
}

/// How a field is filled in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OnlineInput {
    /// One line of text, of at most so many characters.
    Line(usize),
    /// Some lines of text, of at most so many characters.
    Text(usize),
    /// An address on the web, of at most so many characters.
    Address(usize),
    /// A day.
    Day,
    /// A whole number, up to this one.
    Number(u32),
    /// One of these.
    Choice(Vec<OnlineOption>),
    /// Yes or no.
    Tick,
}

/// A field of a form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnlineField {
    /// The name it is sent by, which is also its id.
    pub name: String,
    /// Its label.
    pub label: String,
    /// What it holds; for a tick, empty when it is not ticked.
    pub value: String,
    /// How it is filled in.
    pub input: OnlineInput,
    /// What helps to fill it in.
    pub hint: Option<String>,
    /// Whether it must be filled in.
    pub is_required: bool,
    /// Whether the focus starts on it.
    pub has_focus: bool,
}

impl OnlineField {
    /// What it holds, in words, for who only reads.
    fn said(&self) -> &str {
        match &self.input {
            OnlineInput::Choice(options) => options
                .iter()
                .find(|option| option.value == self.value)
                .map_or("", |option| option.label.as_str()),
            _ => &self.value,
        }
    }
}

/// A button that asks for the form again with one more line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnlineMore {
    /// What is sent.
    pub value: String,
    /// Its label.
    pub label: String,
}

/// A part of a form.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OnlineSection {
    /// Its title.
    pub title: String,
    /// What helps to fill it in.
    pub hint: Option<String>,
    /// Fields of the part itself.
    pub fields: Vec<OnlineField>,
    /// Its lines, each with its name and its fields.
    pub lines: Vec<(String, Vec<OnlineField>)>,
    /// Asks for one more line.
    pub more: Option<OnlineMore>,
}

/// Something a page says and does not change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnlineSaid {
    /// Its page.
    pub href: Option<String>,
    /// What it is.
    pub text: String,
}

/// An agreement, a platform, or a package; or the form of a new one.
#[derive(Template)]
#[template(path = "staff_online_form.html")]
pub struct OnlineFormPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The address of the page.
    pub url: String,
    /// The way back.
    pub back: OnlineSaid,
    /// What was just done, or why not.
    pub notice: Option<Notice>,
    /// The title.
    pub title: String,
    /// Whether it is kept already.
    pub is_kept: bool,
    /// The version read.
    pub row_version: i64,
    /// What it warns of.
    pub warnings: Vec<String>,
    /// The ways to what hangs from it.
    pub ways: Vec<OnlineSaid>,
    /// The parts of the form.
    pub sections: Vec<OnlineSection>,
    /// The title of what the page says after the form, and what it says.
    pub said: Vec<(String, Vec<OnlineSaid>)>,
    /// What helps to delete; `None` for who may not change it.
    pub delete_hint: Option<String>,
    /// Whether the form holds what was typed and not saved.
    pub warns: bool,
}

/// A line of a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnlineRow {
    /// Its page.
    pub href: String,
    /// Its name.
    pub name: String,
    /// The other columns.
    pub cells: Vec<String>,
}

/// A list of agreements, platforms, or packages.
#[derive(Template)]
#[template(path = "staff_online_list.html")]
pub struct OnlineListPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The way back.
    pub back: OnlineSaid,
    /// Something that waits, with the page to end it.
    pub warning: Option<OnlineSaid>,
    /// What the page does to the whole list.
    pub act: Option<OnlineAct>,
    /// The address of the list.
    pub url: String,
    /// What was just done.
    pub notice: Option<Notice>,
    /// The title.
    pub title: String,
    /// What the list is.
    pub hint: String,
    /// The words asked for.
    pub asked: String,
    /// The filters.
    pub filters: Vec<OnlineField>,
    /// The way to a new one, for who may make it.
    pub new: Option<OnlineSaid>,
    /// How many there are.
    pub total: String,
    /// The order they are in.
    pub order: String,
    /// The headings of the columns.
    pub columns: Vec<String>,
    /// Those of the page.
    pub rows: Vec<OnlineRow>,
    /// What to say when there is none.
    pub none: String,
    /// The page before.
    pub previous: Option<String>,
    /// The page after.
    pub next: Option<String>,
}

/// The home of the online collection.
#[derive(Template)]
#[template(path = "staff_online_home.html")]
pub struct OnlineHomePage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What the agreements warn of; `None` for who may not see them.
    pub warned: Option<Vec<OnlineRow>>,
    /// The ways to the lists, with how many there are.
    pub ways: Vec<OnlineSaid>,
}

/// A button of a list that does something to all of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnlineAct {
    /// Anti-forgery token of the session.
    pub csrf: String,
    /// Where it is sent.
    pub url: String,
    /// Its label.
    pub label: String,
    /// What it does.
    pub hint: String,
}

/// The titles of one kind in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnlineGroup {
    /// Which, and how many.
    pub title: String,
    /// The first of them, with what is said of each.
    pub rows: Vec<(String, String)>,
    /// How many are not shown.
    pub more: Option<String>,
}

/// The last file of a package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnlineFile {
    /// Its number.
    pub id: i64,
    /// Its name, its day, and where it is.
    pub text: String,
    /// How many titles it has.
    pub said: Vec<String>,
    /// What it changes.
    pub groups: Vec<OnlineGroup>,
    /// What was not read: how much.
    pub problems_said: Option<String>,
    /// The first of what was not read.
    pub problems: Vec<String>,
    /// The button that uses it, or goes on; `None` when there is nothing to do with it.
    pub use_label: Option<String>,
    /// What has to be ticked before, when many titles leave.
    pub confirm: Option<String>,
    /// Whether it can be forgotten.
    pub discards: bool,
}

/// The page of the file a list of titles comes from.
#[derive(Template)]
#[template(path = "staff_online_file.html")]
pub struct OnlineFilePage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The address of the page.
    pub url: String,
    /// The way back.
    pub back: OnlineSaid,
    /// The title.
    pub title: String,
    /// What was just done, or why not.
    pub notice: Option<Notice>,
    /// Whether a new file can be sent now.
    pub sends: bool,
    /// The heading of the form of a new file.
    pub send: String,
    /// What the file is.
    pub hint: String,
    /// The kinds of file it offers.
    pub accepts: &'static str,
    /// The last file.
    pub file: Option<OnlineFile>,
}

impl OnlineFilePage<'_> {
    /// Whether the focus starts on the field of the file: unless the page says that
    /// something was done.
    fn has_focus(&self) -> bool {
        self.notice.as_ref().is_none_or(|notice| notice.refused)
    }
}

/// How much a title was used in the year of a report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnlineUsageTable {
    /// The report and the year.
    pub title: String,
    /// The months there are.
    pub months: Vec<String>,
    /// Each kind of use, with how much in each month and in all.
    pub rows: Vec<(String, Vec<String>, String)>,
}

/// The page of a title of the usage.
#[derive(Template)]
#[template(path = "staff_online_usage.html")]
pub struct OnlineUsedTitlePage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The way back.
    pub back: OnlineSaid,
    /// The name of the title.
    pub title: String,
    /// Its numbers.
    pub facts: Vec<(String, String)>,
    /// How much it was used, the last year first.
    pub tables: Vec<OnlineUsageTable>,
}

/// An invoice, or a part of it, that pays for a package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnlinePayment {
    /// Its number.
    pub id: i64,
    /// The page of the invoice.
    pub href: String,
    /// The number of the invoice.
    pub number: String,
    /// The months it pays for.
    pub months: String,
    /// How much of the invoice.
    pub amount: String,
    /// Whether it can be taken out.
    pub removes: bool,
}

/// What each use of a package cost in a year, by one report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnlineCostYear {
    /// The year.
    pub year: String,
    /// How many of its months the report has.
    pub months: String,
    /// The report.
    pub report: String,
    /// What is counted.
    pub kind: String,
    /// What was paid for those months.
    pub paid: String,
    /// How much it was used in them.
    pub uses: String,
    /// What each use cost.
    pub each: String,
}

/// The page of the cost of a package.
#[derive(Template)]
#[template(path = "staff_online_cost.html")]
pub struct OnlineCostPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The address of the page.
    pub url: String,
    /// The way back.
    pub back: OnlineSaid,
    /// The title.
    pub title: String,
    /// What was just done, or why not.
    pub notice: Option<Notice>,
    /// What each use cost, the last year first.
    pub years: Vec<OnlineCostYear>,
    /// Why there is no year.
    pub no_years: String,
    /// That all of the platform is counted.
    pub whole: Option<String>,
    /// What pays for the package.
    pub payments: Vec<OnlinePayment>,
    /// The form of a new payment, for who may add one.
    pub form: Option<OnlineSection>,
    /// Why there is no such form.
    pub nothing: Option<String>,
    /// Whether the form holds what was typed and not saved.
    pub warns: bool,
}

impl OnlineCostPage<'_> {
    /// Whether the focus starts on the form.
    fn focuses_form(&self) -> bool {
        let fields = self.form.iter().flat_map(|form| &form.fields);
        fields.into_iter().any(|field| field.has_focus)
    }

    /// Whether any payment can be taken out.
    fn removes(&self) -> bool {
        self.payments.iter().any(|one| one.removes)
    }
}

/// The page of a title of a package.
#[derive(Template)]
#[template(path = "staff_online_title.html")]
pub struct OnlineTitlePage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The address of the page.
    pub url: String,
    /// The way back.
    pub back: OnlineSaid,
    /// The name of the title.
    pub title: String,
    /// What was just done, or why not.
    pub notice: Option<Notice>,
    /// That it left, and when.
    pub left: Option<String>,
    /// What the vendor says of it.
    pub facts: Vec<(String, String)>,
    /// Where it is read.
    pub address: String,
    /// How it is tied to the catalog.
    pub tie: String,
    /// The Instance it is tied to.
    pub instance: Option<OnlineSaid>,
    /// Whether it can be read today, and by whom, or why not; for one tied to a record.
    pub today: Option<String>,
    /// Those with the same number, to choose from, each with the words of its button.
    pub candidates: Vec<(i64, String)>,
    /// Whether somebody said that it has none.
    pub has_no_record: bool,
    /// Whether the account may change it.
    pub changes: bool,
    /// The number typed and refused.
    pub typed: String,
}
