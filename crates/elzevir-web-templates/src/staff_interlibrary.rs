// SPDX-License-Identifier: GPL-3.0-or-later
//! The requests between libraries (docs/specs/circulation/interlibrary-loan.md, section 3).

use askama::Template;

use crate::{I18n, Notice};

/// A tab of the queue: what the staff has to do next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IllTab {
    /// Its address.
    pub url: String,
    /// What it is.
    pub label: String,
    /// How many wait there.
    pub count: u64,
    /// Whether it is the one shown.
    pub current: bool,
}

/// Something to choose from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IllChoice {
    /// Its number.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// Whether it is chosen.
    pub selected: bool,
}

/// A request in the queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IllRow {
    /// Its page.
    pub href: String,
    /// Its number.
    pub number: i64,
    /// The title asked for.
    pub title: String,
    /// The author.
    pub author: String,
    /// Loan or copy, in words.
    pub kind: String,
    /// Who asked.
    pub asker: String,
    /// The partner that was asked.
    pub partner: String,
    /// The branch.
    pub branch: String,
    /// The day it was asked.
    pub asked_on: String,
    /// Until which day it is of use.
    pub needed_by: String,
    /// Whether that day has passed.
    pub late: bool,
    /// Where it is, in words.
    pub state: String,
    /// What the staff should know of one made on the OPAC.
    pub marks: Vec<String>,
}

/// The queue.
#[derive(Template)]
#[template(path = "staff_ill_queue.html")]
pub struct IllQueuePage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What was just done.
    pub notice: Option<Notice>,
    /// Whether the person may write a request.
    pub handles: bool,
    /// The tabs.
    pub tabs: Vec<IllTab>,
    /// The tab shown, as the address says it.
    pub step: String,
    /// The page and the name of the batch whose requests are shown alone.
    pub of_batch: Option<(String, String)>,
    /// Its number, as the address says it; empty for none.
    pub batch: String,
    /// Whether there are batches.
    pub batches: bool,
    /// The words asked for.
    pub asked: String,
    /// The branches, to show one alone.
    pub branches: Vec<IllChoice>,
    /// How many there are.
    pub total: String,
    /// Those of the page.
    pub rows: Vec<IllRow>,
    /// Whether words or a branch were asked for.
    pub filtered: bool,
    /// Whether only those with news of a partner show; `None` when no partner has a system.
    pub news: Option<bool>,
    /// The page before.
    pub previous: Option<String>,
    /// The page after.
    pub next: Option<String>,
}

/// What is typed of a request.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IllTyped {
    /// Whether it is a copy.
    pub copy: bool,
    /// The card number of the patron.
    pub card: String,
    /// The title.
    pub title: String,
    /// The author.
    pub author: String,
    /// The publisher.
    pub publisher: String,
    /// The year.
    pub year: String,
    /// The edition.
    pub edition: String,
    /// The ISBN or ISSN.
    pub number: String,
    /// The journal or book it is in.
    pub container: String,
    /// The volume.
    pub volume: String,
    /// The number of the issue.
    pub issue: String,
    /// The pages.
    pub pages: String,
    /// Until which day it is of use.
    pub needed_by: String,
    /// The note for the staff.
    pub note: String,
}

/// The form of a request, new or not.
#[derive(Template)]
#[template(path = "staff_ill_form.html")]
pub struct IllFormPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The address of the form.
    pub url: String,
    /// The page to go back to.
    pub back: String,
    /// Why it was not saved.
    pub notice: Option<Notice>,
    /// The heading.
    pub heading: String,
    /// Whether it is a new one, which says who asks and what kind it is.
    pub is_new: bool,
    /// Whether a partner asks.
    pub theirs: bool,
    /// The version read.
    pub row_version: i64,
    /// The form.
    pub typed: IllTyped,
    /// The partners that may ask.
    pub partners: Vec<IllChoice>,
    /// The branches.
    pub branches: Vec<IllChoice>,
    /// The button that saves one more over a limit, when saving it now confirms that.
    pub confirms: Option<String>,
    /// The terms the patron accepts.
    pub terms: Option<IllTerms>,
    /// Whether the form holds what was typed and not saved.
    pub warns: bool,
}

/// Something the page says of a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IllFact {
    /// What it is.
    pub label: String,
    /// What it says.
    pub value: String,
    /// Where it leads.
    pub href: Option<String>,
}

/// What a step asks the person for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IllAsks {
    /// Nothing.
    Nothing,
    /// The partner, and the number it gave the request.
    Partner,
    /// The number the partner gave it.
    Reference,
    /// Why.
    Reason,
    /// What the desk says of the book that arrived.
    Arrival,
    /// Our book, and until when.
    Sending,
}

/// The form of the book of a partner that arrives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IllArrival {
    /// The barcode.
    pub barcode: String,
    /// The circulation policies.
    pub policies: Vec<IllChoice>,
    /// The day the partner wants it back, as a form writes it.
    pub wanted_back: String,
    /// The number the partner gave the request.
    pub reference: String,
}

/// The form of our book that goes to a partner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IllSending {
    /// The barcode.
    pub barcode: String,
    /// The day we want it back, as a form writes it.
    pub until: String,
    /// Whether the reasons above are to be confirmed.
    pub confirms: bool,
    /// The fields of an exception, when one is needed.
    pub exception: Option<crate::ExceptionFields>,
}

/// The day a book goes back to whose it is, to be changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IllDay {
    /// What the day is.
    pub label: String,
    /// The day, as a form writes it.
    pub day: String,
    /// What changing it does not do.
    pub note: Option<String>,
    /// Whether there is always one.
    pub required: bool,
}

/// A step that fits a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IllStep {
    /// What the form sends.
    pub act: &'static str,
    /// The text of the button.
    pub label: String,
    /// What it asks for.
    pub asks: IllAsks,
    /// Whether it leads the request to what was asked for.
    pub forward: bool,
    /// What to know before typing.
    pub hint: Option<String>,
    /// For a step the patron is told of, whether the box starts ticked.
    pub tells: Option<bool>,
    /// What the box that tells the partners by their systems says, when it has one.
    pub partners: Option<String>,
    /// The partners one of which it is an answer of, when there are several.
    pub answers: Vec<IllChoice>,
}

/// A time a partner was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IllAsk {
    /// The partner.
    pub partner: String,
    /// The day, and the address it was asked at by e-mail.
    pub asked_on: String,
    /// The number it gave the request.
    pub reference: String,
    /// What it answered, and when.
    pub answer: String,
}

/// What was said by the systems of the partners, from them and to them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IllMessages {
    /// The last one, for the button that says they were seen; `None` with none to see.
    pub last: Option<i64>,
    /// Each of them, the last one first.
    pub rows: Vec<IllMessage>,
}

/// What a partner said by its system, or was told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IllMessage {
    /// The day, and the partner.
    pub when: String,
    /// What it said.
    pub says: String,
    /// Why, when it cannot.
    pub why: Option<String>,
    /// The days and the label it gave.
    pub facts: Vec<String>,
    /// Its note.
    pub note: String,
    /// Whether nobody saw it.
    pub unseen: bool,
}

/// What the partners can be told by their systems.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IllTells {
    /// Each of them.
    pub rows: Vec<IllTell>,
    /// Why others cannot.
    pub no_code: Vec<String>,
}

/// Something a partner can be told by its system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IllTell {
    /// Which of the times a partner was asked it is about.
    pub position: i64,
    /// What the form sends.
    pub what: &'static str,
    /// What the button says.
    pub label: String,
}

/// A partner that can be asked by e-mail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IllMailed {
    /// What the form sends.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// Its address.
    pub email: String,
    /// Whether it was chosen.
    pub ticked: bool,
}

/// The page that asks partner libraries by e-mail.
#[derive(Template)]
#[template(path = "staff_ill_mail.html")]
pub struct IllMailPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The address of the page.
    pub url: String,
    /// The page of the request.
    pub back: String,
    /// Why nothing went.
    pub notices: Vec<Notice>,
    /// The title asked for.
    pub title: String,
    /// Its number and kind.
    pub about: String,
    /// The version read.
    pub row_version: i64,
    /// The partners that can be asked.
    pub partners: Vec<IllMailed>,
    /// Those that cannot, each with why.
    pub left_out: Vec<String>,
    /// The subject.
    pub subject: String,
    /// What the message says.
    pub body: String,
    /// Whether the form holds what was typed and not sent.
    pub warns: bool,
}

/// A comment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IllComment {
    /// When, and by whom.
    pub when: String,
    /// What it says.
    pub text: String,
    /// Whether it was sent to the patron.
    pub told: bool,
}

/// The page of a request.
#[derive(Template)]
#[template(path = "staff_ill_request.html")]
pub struct IllRequestPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The address of the page.
    pub url: String,
    /// What was just done, or why not.
    pub notices: Vec<Notice>,
    /// The title asked for.
    pub title: String,
    /// Its number and kind.
    pub about: String,
    /// Where it is, in words.
    pub state: String,
    /// What to do when its day has passed.
    pub late: Option<String>,
    /// Whether the patron who asked is no longer there.
    pub forgotten: bool,
    /// The version read.
    pub row_version: i64,
    /// What it says.
    pub facts: Vec<IllFact>,
    /// The note for the staff.
    pub note: String,
    /// What the staff should know of one made on the OPAC.
    pub marks: Vec<String>,
    /// What the patron told the library there.
    pub patron_note: String,
    /// When the terms were accepted and with which answer, and what they said.
    pub terms: Option<(String, String)>,
    /// The steps that fit; none for who only sees.
    pub steps: Vec<IllStep>,
    /// The partners that can be asked.
    pub partners: Vec<IllChoice>,
    /// The library's own names for where it is, and which one it has; none when the library
    /// wrote none, or for who does not handle requests.
    pub names: Vec<(String, bool)>,
    /// The batches it may be put in; none for who does not handle requests.
    pub batches: Vec<IllChoice>,
    /// Whether the person handles requests.
    pub handles: bool,
    /// Where what was described is changed, while it may be.
    pub change: Option<String>,
    /// What was typed in a step that was refused.
    pub typed: String,
    /// The form of the book that arrives.
    pub arrival: Option<IllArrival>,
    /// The form of our book that goes.
    pub sending: Option<IllSending>,
    /// The day the book goes back to whose it is.
    pub day: Option<IllDay>,
    /// What it costs, and what the patron was charged.
    pub cost: Option<IllCost>,
    /// The page where our book is read when it is back.
    pub way_back: Option<String>,
    /// The page that asks partners by e-mail, while they can be.
    pub by_mail: Option<String>,
    /// The page that asks partners by their own system; `None` when none of them has one.
    pub by_system: Option<String>,
    /// Who still has to be told that the request is no longer theirs to answer.
    pub still_waits: Option<String>,
    /// The partners that were asked.
    pub asks: Vec<IllAsk>,
    /// What they said by their systems.
    pub messages: Option<IllMessages>,
    /// What they can be told by them, for who may.
    pub tells: Option<IllTells>,
    /// Whether the patron is told of what is done, and can be written to.
    pub reached: bool,
    /// Why the patron is not told, when they are not.
    pub unreached: Option<String>,
    /// What was typed in a comment that was refused.
    pub typed_comment: String,
    /// The comments.
    pub comments: Vec<IllComment>,
}

/// The terms of a request in its form (docs/specs/circulation/interlibrary-loan.md, item 77).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IllTerms {
    /// What they say.
    pub text: String,
    /// The answers one of which is chosen.
    pub answers: Vec<String>,
    /// What the box says when there is none to choose.
    pub accept: String,
    /// What was answered already, when the form comes back for another reason.
    pub given: Option<String>,
}

/// What a request costs, on its page (the same, items 80 and 81).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IllCost {
    /// Who charges whom.
    pub cost_label: String,
    /// How much, as a form writes it.
    pub cost: String,
    /// Who paid whom.
    pub paid_label: String,
    /// How much, as a form writes it.
    pub paid: String,
    /// What the patron was charged, a line each.
    pub charges: Vec<String>,
    /// The form that charges the patron, for who may.
    pub charge: Option<String>,
}

/// A batch in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IllBatchRow {
    /// Its page.
    pub href: String,
    /// Its name.
    pub name: String,
    /// Its branch.
    pub branch: String,
    /// How many of its requests are open.
    pub open: u64,
    /// How many ended.
    pub ended: u64,
}

/// The batches of requests.
#[derive(Template)]
#[template(path = "staff_ill_batches.html")]
pub struct IllBatchesPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What was just done.
    pub notice: Option<Notice>,
    /// Whether the person may make one.
    pub handles: bool,
    /// The words asked for.
    pub asked: String,
    /// How many there are.
    pub total: String,
    /// Those of the page.
    pub rows: Vec<IllBatchRow>,
    /// The page before.
    pub previous: Option<String>,
    /// The page after.
    pub next: Option<String>,
}

/// A batch of requests, or the form of a new one.
#[derive(Template)]
#[template(path = "staff_ill_batch.html")]
pub struct IllBatchPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The address of the page.
    pub url: String,
    /// What was just done, or why not.
    pub notices: Vec<Notice>,
    /// Its name; `None` for a new one.
    pub title: Option<String>,
    /// The name of its branch.
    pub branch: String,
    /// The note it has.
    pub kept_note: String,
    /// The version read.
    pub row_version: i64,
    /// How many of its requests wait for each thing, with the way to them.
    pub tabs: Vec<IllTab>,
    /// Whether the person handles requests.
    pub handles: bool,
    /// The branches of the form.
    pub branches: Vec<IllChoice>,
    /// The name in the form.
    pub name: String,
    /// The note in the form.
    pub note: String,
    /// The most characters of the name.
    pub most_name: usize,
    /// The most characters of the note.
    pub most_note: usize,
    /// Whether the form holds what was typed and not saved.
    pub warns: bool,
}

/// The form of several requests of a batch.
#[derive(Template)]
#[template(path = "staff_ill_fill.html")]
pub struct IllFillPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The address of the page.
    pub url: String,
    /// The page of the batch.
    pub back: String,
    /// The name of the batch.
    pub name: String,
    /// Why it was refused.
    pub notice: Option<Notice>,
    /// Whether a partner asks.
    pub theirs: bool,
    /// The text of the button, when sending it again confirms something.
    pub confirms: Option<String>,
    /// The terms to accept.
    pub terms: Option<IllTerms>,
    /// The works, one on each line.
    pub works: String,
    /// The rest of what was typed.
    pub typed: IllTyped,
    /// The partners that may ask.
    pub partners: Vec<IllChoice>,
    /// The most works at once.
    pub most: usize,
    /// Whether the form holds what was typed and not saved.
    pub warns: bool,
}
