// SPDX-License-Identifier: GPL-3.0-or-later
//! The pages of what enters without a purchase (docs/specs/acquisitions/gifts.md, items 27
//! to 31): the list, the page of an entry with its titles, and the page of a title.

use askama::Template;

use crate::{
    BasketFact, ContentChoice, DraftOutcome, I18n, Notice, OrderLineChoice, OrderLineDraft,
    OrderLineDuplicate, OrderLineItems, OrderLineSource, SuggestionInput, SuggestionInputKind,
};

/// One entry of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GiftEntryRow {
    /// Where its page is.
    pub href: String,
    /// Its number, in words.
    pub name: String,
    /// The day it came.
    pub received: String,
    /// Who gave it, or that nobody was named.
    pub donor: String,
    /// The branch.
    pub branch: String,
    /// How many copies wait, were accepted and were refused.
    pub copies: [u32; 3],
}

/// The list of entries.
#[derive(Template)]
#[template(path = "staff_gift_entries.html")]
pub struct StaffGiftEntries<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// Which donor's entries these are, with the donor's page.
    pub donor: Option<(String, String)>,
    /// Where a new entry is registered.
    pub new_url: String,
    /// The entries with a title waiting, and all of them: where each is, and which this is.
    pub views: Vec<GiftView>,
    /// The entries of this page.
    pub rows: Vec<GiftEntryRow>,
    /// Whether the library has no entry at all.
    pub none: bool,
    /// How many were found and which page this is, in words.
    pub count: String,
    /// Where the page before is.
    pub previous: Option<String>,
    /// Where the next page is.
    pub next: Option<String>,
}

/// A view of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GiftView {
    /// Its name.
    pub label: String,
    /// Where it is.
    pub url: String,
    /// Whether it is the one shown.
    pub current: bool,
}

/// The fields of an entry, as typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GiftEntryFields {
    /// Whether it is an exchange, and not a gift.
    pub exchange: bool,
    /// The donor, by number or name.
    pub donor: String,
    /// The branches.
    pub branches: Vec<ContentChoice>,
    /// The day it came, as the date field takes it.
    pub received_on: String,
    /// The note.
    pub note: String,
}

/// One of the donors a name typed may mean.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GiftDonorChoice {
    /// The donor's number.
    pub id: i64,
    /// The name, with the kind and the number.
    pub label: String,
}

/// A title of the entry's table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GiftTitleRow {
    /// The title's number, for its place on the page.
    pub id: i64,
    /// Where its page is.
    pub href: String,
    /// The title.
    pub title: String,
    /// The author, the year and the ISBN.
    pub detail: String,
    /// How many copies.
    pub copies: u16,
    /// What became of it, in words.
    pub decision: String,
    /// Whether it still waits.
    pub waiting: bool,
    /// Whether the page opens on it: the next to decide.
    pub focused: bool,
}

/// The fields of a title, as typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GiftTitleFields {
    /// The name of this sending of a new one's form, so that a form sent twice writes once;
    /// empty for none.
    pub send: String,
    /// The ISBN.
    pub isbn: String,
    /// The title.
    pub title: String,
    /// The author.
    pub author: String,
    /// The year.
    pub year: String,
    /// How many copies.
    pub copies: String,
    /// The field a refusal names, empty for none.
    pub refused: &'static str,
    /// Whether the ISBN takes the focus when no refusal names a field.
    pub lead: bool,
}

impl GiftTitleFields {
    /// Whether a refusal names `field`.
    fn bad(&self, field: &str) -> bool {
        self.refused == field
    }
}

/// The titles of an entry already registered.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GiftTitles {
    /// The titles, in the order they were written down.
    pub rows: Vec<GiftTitleRow>,
    /// How many copies wait, stay and do not stay, in words.
    pub summary: String,
    /// The form that writes one more down.
    pub fields: GiftTitleFields,
}

/// The page of one entry, new or registered.
#[derive(Template)]
#[template(path = "staff_gift_entry.html")]
pub struct StaffGiftEntry<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The token of the forms.
    pub csrf: &'a str,
    /// The page's heading.
    pub heading: String,
    /// What the last change did, or why it was refused.
    pub notices: Vec<Notice>,
    /// Where the form posts; the other actions are below it.
    pub action: String,
    /// The version read, for an entry that exists.
    pub row_version: Option<i64>,
    /// The sending of a new entry's form, so that the same one sent twice opens one entry; empty
    /// for an entry that exists.
    pub send: String,
    /// The donor's page, when the entry names one.
    pub donor_url: Option<String>,
    /// The fields.
    pub fields: GiftEntryFields,
    /// The donors the name typed may mean.
    pub choices: Vec<GiftDonorChoice>,
    /// The field a refusal names, empty for none.
    pub refused: &'static str,
    /// Whether the form holds something typed that is not saved.
    pub unsaved: bool,
    /// Its titles; none for a new entry.
    pub titles: Option<GiftTitles>,
    /// Its agreement and letter of thanks; none for a new entry.
    pub papers: Option<GiftPapers>,
}

/// The papers of an entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GiftPapers {
    /// Below this address.
    At(String),
    /// None, and why.
    None(String),
}

/// What can be done with a title.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GiftTitleState {
    /// It waits: it can be corrected, refused or taken out.
    Waiting,
    /// Refused: besides that, it can be put back to wait.
    Refused,
    /// Accepted, with none of its Items left: it can only be put back to wait.
    Emptied,
    /// Accepted: its Items say the rest.
    Accepted,
}

/// The record found for an accepted title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GiftRecord {
    /// Its number.
    pub id: i64,
    /// Its title.
    pub title: String,
    /// Its publisher and date.
    pub detail: String,
    /// Its page.
    pub url: String,
}

/// The search for the record of a title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GiftSearch {
    /// Where the search is sent.
    pub action: String,
    /// What was searched.
    pub words: String,
    /// The records of the catalog found.
    pub choices: Vec<OrderLineChoice>,
    /// The draft sources.
    pub sources: Vec<OrderLineSource>,
    /// Where a new record is typed.
    pub type_url: String,
}

/// The form that accepts a title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GiftAcceptForm {
    /// Where it is sent.
    pub action: String,
    /// Where another record is searched.
    pub other_url: String,
    /// The version of the title read.
    pub row_version: i64,
    /// The stored record.
    pub record: Option<GiftRecord>,
    /// What the library already has of it.
    pub facts: Vec<BasketFact>,
    /// The draft that describes a new record.
    pub draft: Option<OrderLineDraft>,
    /// The fields of a new record typed.
    pub inputs: Option<Vec<SuggestionInput>>,
    /// How many copies are accepted, as typed.
    pub accepted: String,
    /// How many came.
    pub came: u16,
    /// The place of the Items.
    pub items: OrderLineItems,
    /// The stored records the new one may repeat.
    pub duplicates: Vec<OrderLineDuplicate>,
    /// Whether the new record was confirmed over them.
    pub confirmed: bool,
    /// The field a refusal names, empty for none.
    pub refused_field: &'static str,
    /// Whether the form holds something typed that is not saved.
    pub unsaved: bool,
}

impl GiftAcceptForm {
    /// Whether the refusal names `field`.
    fn refused(&self, field: &str) -> bool {
        self.refused_field == field
    }
}

/// How a title still to decide is accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GiftAccept {
    /// Its record comes first.
    Search(GiftSearch),
    /// It has a record: the place of its Items.
    Form(Box<GiftAcceptForm>),
}

/// The page of one title of an entry.
#[derive(Template)]
#[template(path = "staff_gift_title.html")]
pub struct StaffGiftTitle<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The token of the forms.
    pub csrf: &'a str,
    /// The entry's page and its name.
    pub entry: (String, String),
    /// The title.
    pub heading: String,
    /// What the last change did, or why it was refused.
    pub notices: Vec<Notice>,
    /// Where the form posts; the other actions are below it.
    pub action: String,
    /// The version read.
    pub row_version: i64,
    /// What can be done.
    pub state: GiftTitleState,
    /// How it is accepted, while it was not.
    pub accept: Option<GiftAccept>,
    /// What became of it, in words.
    pub decision: String,
    /// The record it is a copy of.
    pub record: Option<String>,
    /// The fields.
    pub fields: GiftTitleFields,
    /// Where it may go when refused.
    pub destinations: Vec<ContentChoice>,
    /// Whether the title was refused without saying where it goes.
    pub no_destination: bool,
    /// Whether the form holds something typed that is not saved.
    pub unsaved: bool,
}

impl StaffGiftEntry<'_> {
    /// Whether `field` of the entry's form takes the focus: the one refused, or the donor
    /// of a new entry.
    fn focused(&self, field: &str) -> bool {
        if self.refused.is_empty() {
            self.titles.is_none() && self.notices.is_empty() && field == "donor"
        } else {
            self.refused == field
        }
    }
}
