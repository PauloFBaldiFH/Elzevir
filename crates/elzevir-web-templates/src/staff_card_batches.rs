// SPDX-License-Identifier: GPL-3.0-or-later
//! The Card batches tab of labels and cards and the screen of one card batch
//! (docs/specs/circulation/patron-cards.md, items 36, 37 and 45).

use askama::Template;

use crate::{
    BatchAdded, BatchPageLink, BatchRow, I18n, Notice, PrintChoice, PrintDefaultsBox, PrintTab,
};

/// One entry of a card batch: the patron at one place (item 36).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardBatchEntryRow {
    /// The entry's number, sent when it is checked.
    pub entry: i64,
    /// Whether its box is checked.
    pub checked: bool,
    /// Its place in the batch, from 1.
    pub position: usize,
    /// The patron's record; none for a patron the account does not see.
    pub url: Option<String>,
    /// The patron's name, or the words that stand for who is of another branch.
    pub name: String,
    /// The card number.
    pub card_number: String,
    /// The category's name.
    pub category: String,
    /// The home branch's name.
    pub branch: String,
    /// The expiry date, as the language writes it.
    pub expires: String,
}

/// The Card batches tab (item 37), with the card printing defaults (item 45).
#[derive(Template)]
#[template(path = "staff_card_batches.html")]
pub struct StaffCardBatches<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The tabs of the labels and cards pages the operator may open.
    pub tabs: Vec<PrintTab>,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// The filter typed.
    pub filter: String,
    /// Whether the library has any card batch, filtered out or not.
    pub any: bool,
    /// The batches the filter keeps, newest first.
    pub rows: Vec<BatchRow>,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The card printing defaults, when they could be read.
    pub defaults: Option<PrintDefaultsBox>,
}

/// The form of a new card batch (item 37).
#[derive(Template)]
#[template(path = "staff_card_batch_new.html")]
pub struct StaffCardBatchNew<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The tabs of the labels and cards pages the operator may open.
    pub tabs: Vec<PrintTab>,
    /// Why the last try was refused.
    pub notices: Vec<Notice>,
    /// The description typed.
    pub description: String,
    /// The longest description, in characters.
    pub limit: usize,
}

/// The short list of card batches a way in offers: the patron search results and the
/// patron record (item 35).
#[derive(Template)]
#[template(path = "staff_card_batch_choose.html")]
pub struct StaffCardBatchChoose<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The tabs of the labels and cards pages the operator may open.
    pub tabs: Vec<PrintTab>,
    /// Why the patrons cannot be added, or why the last try was refused.
    pub notices: Vec<Notice>,
    /// How many patrons are offered, as a phrase.
    pub count: String,
    /// The patrons, by number, in order.
    pub patrons: Vec<i64>,
    /// The batches, then a new one.
    pub choices: Vec<PrintChoice>,
    /// The description of a new batch.
    pub description: String,
    /// The longest description, in characters.
    pub limit: usize,
}

/// The screen of one card batch (item 36).
#[derive(Template)]
#[template(path = "staff_card_batch.html")]
pub struct StaffCardBatch<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The tabs of the labels and cards pages the operator may open.
    pub tabs: Vec<PrintTab>,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// "Card batch 12".
    pub title: String,
    /// The batch's address, where its forms post.
    pub url: String,
    /// The description, as stored or as typed before a refusal.
    pub description: String,
    /// The longest description, in characters.
    pub limit: usize,
    /// Who created it and when, as a phrase.
    pub created: String,
    /// Who changed it last and when, as a phrase.
    pub changed: String,
    /// How many entries it holds, as a phrase.
    pub count: String,
    /// The entries of the page shown.
    pub entries: Vec<CardBatchEntryRow>,
    /// Links to every page, none when the batch fits on one.
    pub pages: Vec<BatchPageLink>,
    /// The page shown, from 1.
    pub page: usize,
    /// Whether the second click of a delete is asked for.
    pub confirm_delete: bool,
    /// The paste box: the card numbers no patron answered, for correction (item 34).
    pub list: String,
    /// What the last addition by list did.
    pub added: Option<BatchAdded>,
}
