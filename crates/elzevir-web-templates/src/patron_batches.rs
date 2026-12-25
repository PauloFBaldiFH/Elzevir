// SPDX-License-Identifier: GPL-3.0-or-later
//! Changing many patrons at once: the list of batches, the form with its preview, and one
//! batch (docs/specs/circulation/patron-batches.md).

use askama::Template;

use crate::I18n;

/// `GET /equipe/leitores/lotes`: the batches, the latest first.
#[derive(Template)]
#[template(path = "staff_patron_batches.html")]
pub struct StaffPatronBatches<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// How many there are, in words.
    pub summary: String,
    /// The batches of the page.
    pub rows: Vec<PatronBatchLine>,
    /// Address of the page before.
    pub previous_url: Option<String>,
    /// Address of the next page.
    pub next_url: Option<String>,
}

/// One batch of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatronBatchLine {
    /// Its number.
    pub id: i64,
    /// What it changed: the field and the value.
    pub change: String,
    /// When and by whom.
    pub about: String,
    /// "400 of 400 patrons changed".
    pub state: String,
}

/// What the form of a new batch holds, as typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PatronBatchForm {
    /// The patrons are chosen by a filter, not by a list.
    pub by_filter: bool,
    /// The patrons another page sent.
    pub sent: Option<PatronBatchSent>,
    /// The card numbers typed.
    pub cards: String,
    /// The category of the filter.
    pub category: Option<i64>,
    /// The branch of the filter.
    pub branch: Option<i64>,
    /// The enrolment ends on this day or later.
    pub from: String,
    /// The enrolment ends on this day or earlier.
    pub to: String,
    /// The sides of the ages of the category: what the form sends, the key of its text, and
    /// whether it is the one chosen.
    pub ages: Vec<(&'static str, &'static str, bool)>,
    /// The option marked: `expires`, `category`, `branch`, or `field-` and a number.
    pub what: String,
    /// The new end of the enrolment.
    pub expires: String,
    /// The new category.
    pub new_category: Option<i64>,
    /// The new branch.
    pub new_branch: Option<i64>,
    /// The additional fields a batch may change.
    pub fields: Vec<PatronBatchField>,
    /// What the new category asks, once for every patron.
    pub questions: Option<crate::CategoryMoveView>,
    /// What the button of the preview sends again: name and value.
    pub again: Vec<(String, String)>,
}

/// The patrons another page sent to a batch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PatronBatchSent {
    /// How many they are.
    pub label: String,
    /// The numbers of their records.
    pub patrons: String,
    /// Whether they are the ones chosen.
    pub chosen: bool,
}

/// One additional field a batch may change.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PatronBatchField {
    /// Its number.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// "Only for the category Teacher", when it is not for every patron.
    pub only: Option<String>,
    /// Whether it holds a date.
    pub date: bool,
    /// The options of a list, by number and label.
    pub options: Option<Vec<(i64, String)>>,
    /// The value typed or chosen.
    pub value: String,
    /// Whether it may be left empty.
    pub may_clear: bool,
    /// Whether it was marked to be left empty.
    pub cleared: bool,
}

impl PatronBatchForm {
    /// Whether the patrons another page sent are the ones chosen.
    #[must_use]
    pub fn by_sent(&self) -> bool {
        self.sent.as_ref().is_some_and(|sent| sent.chosen)
    }

    /// Whether `what` is the option marked.
    #[must_use]
    pub fn marks(&self, what: &str) -> bool {
        self.what == what
    }

    /// Whether the additional field is the option marked.
    #[must_use]
    pub fn marks_field(&self, field: &PatronBatchField) -> bool {
        self.what == format!("field-{}", field.id)
    }
}

impl PatronBatchField {
    /// Whether `option` is the one chosen.
    #[must_use]
    pub fn chose(&self, option: &i64) -> bool {
        self.value == option.to_string()
    }
}

/// `GET` and `POST /equipe/leitores/lotes/novo`: the form and its preview.
#[derive(Template)]
#[template(path = "staff_patron_batch_new.html")]
pub struct StaffPatronBatchNew<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's form token.
    pub csrf: &'a str,
    /// What the form holds.
    pub form: PatronBatchForm,
    /// The categories, by number and name.
    pub categories: Vec<(i64, String)>,
    /// The categories a batch may give, by number and name.
    pub offered: Vec<(i64, String)>,
    /// The branches, by number and name.
    pub branches: Vec<(i64, String)>,
    /// The day 12 months from today, in words.
    pub year_from_now: String,
    /// Why nothing was previewed or changed: the fact, then what to do.
    pub refused: Vec<String>,
    /// What the change would do.
    pub preview: Option<PatronBatchPreview>,
}

/// What a change would do, with nothing written.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PatronBatchPreview {
    /// How many patrons would change; the button carries it.
    pub changing: usize,
    /// "400 patrons change", "100 already have this value".
    pub counts: Vec<String>,
    /// The card numbers that are nobody's.
    pub not_found: Vec<String>,
    /// The first patrons that would change.
    pub rows: Vec<PatronBatchRow>,
    /// "The first 50 of 400", when not all are shown.
    pub shown: Option<String>,
}

/// One patron of a preview or of a batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatronBatchRow {
    /// Address of the record; none for a patron the account does not see.
    pub url: Option<String>,
    /// "Surname, First name", or the words that stand for who is of another branch.
    pub name: String,
    /// Card number.
    pub cardnumber: String,
    /// The value before.
    pub before: String,
    /// The value after.
    pub after: String,
    /// The value the patron has now, when the undoing leaves it.
    pub since: Option<String>,
}

/// `GET /equipe/leitores/lotes/{n}`: one batch, its patrons and its undoing.
#[derive(Template)]
#[template(path = "staff_patron_batch.html")]
pub struct StaffPatronBatch<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's form token.
    pub csrf: &'a str,
    /// The batch.
    pub batch: PatronBatchLine,
    /// What was just done, or why it was not.
    pub notice: Option<crate::Notice>,
    /// When and by whom it was undone.
    pub undone: Option<String>,
    /// How many patrons the undoing gives their value back to; zero shows no button.
    pub to_undo: usize,
    /// How many patrons changed since, in words.
    pub changed_since: Option<String>,
    /// The patrons of the page.
    pub rows: Vec<PatronBatchRow>,
    /// Address of the page before.
    pub previous_url: Option<String>,
    /// Address of the next page.
    pub next_url: Option<String>,
}
