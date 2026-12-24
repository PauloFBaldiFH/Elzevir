// SPDX-License-Identifier: GPL-3.0-or-later
//! The panel of the assistant (docs/specs/interface/assistant.md, section 3).

use askama::Template;

use crate::{I18n, ImpactNote, Notice, SituationRow};

/// A record under an answer.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AssistantRecord {
    /// Its place in the staff catalog.
    pub href: String,
    /// Its title.
    pub title: String,
    /// Its first contributor.
    pub contributor: Option<String>,
    /// Its date of publication.
    pub date: Option<String>,
    /// How many Items it has and how many can be lent.
    pub items: String,
    /// What reading the record in full adds.
    pub read: Option<AssistantRead>,
}

/// A place of the system under an answer.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AssistantPlace {
    /// Its address.
    pub href: String,
    /// Its name.
    pub name: String,
    /// The area it belongs to.
    pub area: String,
}

/// A report the person may open.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AssistantReport {
    /// Its name.
    pub name: String,
    /// Whose it is.
    pub whose: String,
    /// Where it opens, when nothing is filled in.
    pub href: String,
    /// Where the answers go, when there are some.
    pub action: Option<String>,
    /// The answers as the page of the report takes them.
    pub fields: Vec<(String, String)>,
    /// What it asks, with each answer in words.
    pub asks: Vec<(String, Option<String>)>,
}

/// A new report, for the person to check in the editor.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AssistantNewReport {
    /// The name it was given.
    pub name: String,
    /// What it lists or adds up, in words.
    pub rows: String,
    /// The names of the fields it shows.
    pub shows: Vec<String>,
    /// What it asks each time it runs.
    pub asks: Vec<String>,
    /// The definition, as the editor takes it.
    pub definition: String,
    /// Where the editor is.
    pub action: &'static str,
}

/// A record that was read in full.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AssistantRead {
    /// Its publisher.
    pub publisher: Option<String>,
    /// Where its Items are.
    pub holdings: Vec<AssistantHolding>,
    /// How many more groups of Items there are.
    pub more: usize,
}

/// Items that share a place, a call number and a state.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AssistantHolding {
    /// Branch and location.
    pub place: String,
    /// Call number.
    pub call_number: Option<String>,
    /// How many, and their state.
    pub state: String,
    /// The next day one is due.
    pub due: Option<String>,
}

/// An answer still being made.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AssistantLive {
    /// Which piece this is, so the page can ask for a newer one.
    pub seen: u64,
    /// What it waits for, while there is no text.
    pub doing: String,
    /// The text so far.
    pub paragraphs: Vec<String>,
}

/// A search a turn made.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AssistantSearch {
    /// Each condition and filter: what it is, and its value.
    pub understood: Vec<(String, String)>,
    /// How many records it found.
    pub total: usize,
    /// Whether only the approximate mode found them.
    pub approximate: bool,
    /// The same search on the catalog screen.
    pub href: String,
}

/// A question and what came of it.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AssistantTurn {
    /// Its number in the conversation.
    pub number: u64,
    /// The question, as asked.
    pub question: String,
    /// The title of the record, or the name of the screen, that was open and went with it.
    pub about: Option<String>,
    /// Whether it was about a patron the person chose. Who, only the card says.
    pub patron: bool,
    /// How far its answer is, until there is one.
    pub live: Option<AssistantLive>,
    /// The answer.
    pub paragraphs: Vec<String>,
    /// Why there is no answer, or no whole one.
    pub problem: Option<String>,
    /// Whether the person stopped it.
    pub stopped: bool,
    /// The records it names.
    pub records: Vec<AssistantRecord>,
    /// The places it names.
    pub places: Vec<AssistantPlace>,
    /// The reports it leaves to open.
    pub reports: Vec<AssistantReport>,
    /// The new report it prepared.
    pub new_report: Option<AssistantNewReport>,
    /// The searches it made.
    pub searches: Vec<AssistantSearch>,
    /// The numbers of the cards of the patrons it read. The page asks for each card by its
    /// own route (section 5.6, item 7).
    pub patrons: Vec<u64>,
    /// The numbers of the cards of what it prepared, by a route of their own too.
    pub proposals: Vec<u64>,
}

/// A patron the search of the panel found.
#[derive(Clone, Eq, PartialEq)]
pub struct AssistantPatronRow {
    /// The patron, for the question that goes to this server.
    pub id: i64,
    /// Name.
    pub name: String,
    /// Library card number.
    pub cardnumber: String,
    /// Name of the category.
    pub category: String,
}

/// What the search of patrons in the panel found.
#[derive(Template)]
#[template(path = "staff_assistant_patrons.html")]
pub struct AssistantPatronList<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The first ones.
    pub rows: Vec<AssistantPatronRow>,
    /// Whether a number named exactly this one, which is then chosen at once.
    pub only: bool,
    /// How many more there are.
    pub more: usize,
}

impl AssistantPatronList<'_> {
    fn rest(&self) -> String {
        let more = u64::try_from(self.more).unwrap_or(u64::MAX);
        self.t
            .get_numbers("assistant-patrons-more", &[("count", more)])
    }
}

/// How a patron stood when the assistant read it.
#[derive(Template)]
#[template(path = "staff_assistant_patron.html")]
pub struct AssistantPatronCard<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The patron's record.
    pub href: String,
    /// Name.
    pub name: String,
    /// Library card number.
    pub cardnumber: String,
    /// Name of the category.
    pub category: String,
    /// Loans, holds, what is owed and the enrolment, in words.
    pub numbers: Vec<String>,
    /// What stops or conditions serving the patron, as on the record.
    pub situation: Vec<SituationRow>,
    /// The hour of the reading.
    pub read_at: String,
}

/// A loan that would be renewed.
#[derive(Clone, Eq, PartialEq)]
pub struct AssistantRenewalRow {
    /// The title.
    pub title: String,
    /// The Item's barcode.
    pub barcode: String,
    /// When it is due.
    pub before: String,
    /// The new due day.
    pub after: String,
    /// The fine of the period that ends.
    pub fine: Option<String>,
    /// Whether the new due day is past too.
    pub still_overdue: bool,
}

/// The renewal of a patron's loans, as it was prepared.
#[derive(Clone, Eq, PartialEq)]
pub struct AssistantRenewalCard {
    /// The patron's record.
    pub href: String,
    /// Name.
    pub name: String,
    /// Library card number.
    pub cardnumber: String,
    /// The loans that would be renewed.
    pub rows: Vec<AssistantRenewalRow>,
    /// Why the others would not, each reason with its loans.
    pub not_renewed: Vec<(String, String)>,
    /// The hour until which it may be confirmed.
    pub until: String,
}

/// A prepared renewal where it is now.
#[derive(Template)]
#[template(path = "staff_assistant_renewal.html")]
pub struct AssistantRenewal<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Its number in the conversation.
    pub number: u64,
    /// The card.
    pub card: &'a AssistantRenewalCard,
    /// Why it can no longer be confirmed, unless it can.
    pub standing: Option<String>,
    /// What it did.
    pub outcome: &'a [Notice],
}

impl AssistantRenewal<'_> {
    /// `key` with the number of loans that would be renewed.
    fn count(&self, key: &str) -> String {
        let count = u64::try_from(self.card.rows.len()).unwrap_or(u64::MAX);
        self.t.get_numbers(key, &[("count", count)])
    }

    fn days(&self, row: &AssistantRenewalRow) -> String {
        let days = [("before", row.before.as_str()), ("after", &row.after)];
        self.t.get_texts("assistant-renewal-days", &days)
    }

    fn not_renewed(&self, loans: &str, why: &str) -> String {
        let texts = [("loans", loans), ("why", why)];
        self.t.get_texts("assistant-renewal-not", &texts)
    }
}

/// A field that would change.
#[derive(Clone, Eq, PartialEq)]
pub struct AssistantEditRow {
    /// Its name in the form.
    pub label: String,
    /// Its value now.
    pub before: Option<String>,
    /// Its value after.
    pub after: Option<String>,
}

/// A subject that would be added.
#[derive(Clone, Eq, PartialEq)]
pub struct AssistantSubject {
    /// Its heading.
    pub heading: String,
    /// What it names and its thesaurus.
    pub detail: String,
}

/// What an edit of a record would change.
#[derive(Clone, Eq, PartialEq)]
pub enum AssistantEdits {
    /// Fields of one text.
    Fields(Vec<AssistantEditRow>),
    /// More subjects.
    Subjects {
        /// The ones that would be added.
        added: Vec<AssistantSubject>,
        /// The headings the work has now.
        existing: Vec<String>,
    },
}

/// The edit of a record, as it was prepared.
#[derive(Clone, Eq, PartialEq)]
pub struct AssistantEditCard {
    /// The record in the catalog.
    pub href: String,
    /// Its title.
    pub title: String,
    /// What changes.
    pub edits: AssistantEdits,
    /// How many editions show it, when it is of the work.
    pub editions: Option<usize>,
    /// The hour until which it may be confirmed.
    pub until: String,
}

/// A prepared edit where it is now.
#[derive(Template)]
#[template(path = "staff_assistant_edit.html")]
pub struct AssistantEdit<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Its number in the conversation.
    pub number: u64,
    /// The card.
    pub card: &'a AssistantEditCard,
    /// Why it can no longer be confirmed, unless it can.
    pub standing: Option<String>,
    /// What it did.
    pub outcome: &'a [Notice],
    /// The page that undoes it.
    pub undo: Option<&'a str>,
}

impl AssistantEdit<'_> {
    fn count(&self, key: &str, count: usize) -> String {
        let count = u64::try_from(count).unwrap_or(u64::MAX);
        self.t.get_numbers(key, &[("count", count)])
    }

    fn editions(&self) -> Option<String> {
        let editions = self.card.editions?;
        Some(self.count("assistant-edit-editions", editions))
    }

    /// A value in the message `key`, or that there is none.
    fn value(&self, key: &str, value: Option<&str>) -> String {
        let empty = self.t.get("assistant-edit-empty");
        self.t.get_with(key, "value", value.unwrap_or(&empty))
    }
}

/// The correction of an authority's name, as it was prepared.
#[derive(Clone, Eq, PartialEq)]
pub struct AssistantNameCard {
    /// The records with this name, in the catalog.
    pub href: String,
    /// What it names, and its thesaurus.
    pub detail: String,
    /// The name now.
    pub before: String,
    /// The name after.
    pub after: String,
    /// How many Works change.
    pub works: usize,
    /// How many Instances those Works have.
    pub instances: usize,
    /// The roles, what else shows the name, and some of the Works.
    pub impact: ImpactNote,
    /// The hour until which it may be confirmed.
    pub until: String,
}

/// A prepared correction where it is now.
#[derive(Template)]
#[template(path = "staff_assistant_name.html")]
pub struct AssistantName<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Its number in the conversation.
    pub number: u64,
    /// The card.
    pub card: &'a AssistantNameCard,
    /// Why it can no longer be confirmed, unless it can.
    pub standing: Option<String>,
    /// What it did.
    pub outcome: &'a [Notice],
    /// The page that undoes it.
    pub undo: Option<&'a str>,
}

impl AssistantName<'_> {
    fn reach(&self) -> String {
        let count = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
        let numbers = [
            ("works", count(self.card.works)),
            ("instances", count(self.card.instances)),
        ];
        self.t.get_numbers("assistant-name-reach", &numbers)
    }

    fn confirm(&self) -> String {
        let works = u64::try_from(self.card.works).unwrap_or(u64::MAX);
        self.t
            .get_numbers("assistant-name-confirm", &[("works", works)])
    }
}

/// A file of a deposit that would be published.
#[derive(Clone, Eq, PartialEq)]
pub struct AssistantDepositFile {
    /// Its label.
    pub label: String,
    /// What it is in the deposit.
    pub role: String,
    /// Who may open it then.
    pub access: String,
}

/// The next step of a deposit.
#[derive(Clone, Eq, PartialEq)]
pub enum AssistantDepositStep {
    /// To start it, as a draft.
    Start,
    /// To make it public.
    Publish {
        /// Whether it was public before.
        again: bool,
        /// Its files.
        files: Vec<AssistantDepositFile>,
    },
}

/// The next step of a deposit, as it was prepared.
#[derive(Clone, Eq, PartialEq)]
pub struct AssistantDepositCard {
    /// The screen of the deposit.
    pub href: String,
    /// The title of its record.
    pub title: String,
    /// The step.
    pub step: AssistantDepositStep,
    /// The hour until which it may be confirmed.
    pub until: String,
}

/// A prepared step of a deposit where it is now.
#[derive(Template)]
#[template(path = "staff_assistant_deposit.html")]
pub struct AssistantDeposit<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Its number in the conversation.
    pub number: u64,
    /// The card.
    pub card: &'a AssistantDepositCard,
    /// Why it can no longer be confirmed, unless it can.
    pub standing: Option<String>,
    /// What it did.
    pub outcome: &'a [Notice],
}

/// The turns of a conversation.
#[derive(Template)]
#[template(path = "staff_assistant_log.html")]
pub struct AssistantLog<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Whether another conversation ended before this one.
    pub ended: bool,
    /// The turns, oldest first.
    pub turns: Vec<AssistantTurn>,
    /// The token of the session, for the forms that open a report.
    pub csrf: &'a str,
}

impl AssistantLog<'_> {
    fn waits(&self) -> bool {
        self.turns.last().is_some_and(|turn| turn.live.is_some())
    }

    fn count(&self, key: &str, count: usize) -> String {
        let count = u64::try_from(count).unwrap_or(u64::MAX);
        self.t.get_numbers(key, &[("count", count)])
    }
}

/// The place of an answer still being made.
#[derive(Template)]
#[template(path = "staff_assistant_live.html")]
pub struct AssistantPiece {
    /// How far it is.
    pub live: AssistantLive,
}

/// The panel of a person whom no key answers, when they may register one.
#[derive(Template)]
#[template(path = "staff_assistant_no_key.html")]
pub struct AssistantNoKey<'a> {
    /// Interface texts.
    pub t: &'a I18n,
}

/// The whole panel.
#[derive(Template)]
#[template(path = "staff_assistant.html")]
pub struct AssistantPanel<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Where the conversation goes.
    pub provider: &'a str,
    /// The model there.
    pub model: &'a str,
    /// Whether the key is the person's own, and not the library's.
    pub own_key: bool,
    /// Whether people may use keys of their own.
    pub own_offered: bool,
    /// Whether this person may ask about a patron here.
    pub patrons: bool,
    /// The three above as the question sends them back.
    pub destination: String,
    /// The conversation.
    pub log: AssistantLog<'a>,
}

impl AssistantPanel<'_> {
    /// What the notice under the question says of what leaves the library.
    const fn privacy(&self) -> &'static str {
        if self.patrons {
            "assistant-privacy-patrons"
        } else {
            "assistant-privacy"
        }
    }
}
