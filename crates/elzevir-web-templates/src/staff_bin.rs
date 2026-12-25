// SPDX-License-Identifier: GPL-3.0-or-later
//! The "Bin" screen: the deletions, one of them, and what a restoration brought back
//! (docs/specs/catalog/record-bin.md, items 35 to 40).

use askama::Template;

use crate::I18n;

/// The list of deletions (item 35).
#[derive(Template)]
#[template(path = "staff_bin.html")]
pub struct BinListPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The text looked for.
    pub query: &'a str,
    /// The first day asked for, `YYYY-MM-DD`, or empty.
    pub from: String,
    /// The last day asked for.
    pub to: String,
    /// "3 deletions".
    pub total: String,
    /// The rows of this page.
    pub rows: Vec<BinRowView>,
    /// The address of the page before, if any.
    pub previous: Option<String>,
    /// The address of the page after, if any.
    pub next: Option<String>,
    /// How long the bin keeps all this; `None` when it cannot be read.
    pub period: Option<BinPeriodView>,
}

/// The period of the bin, above its list (item 50).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BinPeriodView {
    /// "Kept in the bin before review: 90 days".
    pub kept: String,
    /// The list of what is past it and "3 deletions are past it", when there is any.
    pub past: Option<(String, String)>,
    /// "2 batches of changes are past it", when there is any.
    pub batches: Option<String>,
    /// The list of the batches, for whoever may open it.
    pub batch_list: Option<&'static str>,
    /// Where whoever may delete for good does it with all of what is past.
    pub purge: Option<&'static str>,
    /// Where whoever administers the library changes it.
    pub change: Option<&'static str>,
}

/// One deletion of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BinRowView {
    /// Its page.
    pub href: String,
    /// Whether it only has a description (item 10).
    pub described: bool,
    /// The title of its first block.
    pub title: String,
    /// "and 3 more", when it took others of the same kind.
    pub others: Option<String>,
    /// "1 Work, 2 Instances".
    pub counts: String,
    /// When.
    pub when: String,
    /// Who.
    pub who: String,
}

/// One deletion (item 38).
#[derive(Template)]
#[template(path = "staff_bin_deletion.html")]
pub struct BinDeletionPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// Where its forms go.
    pub endpoint: String,
    /// "Deleted on 2026-12-21 14:05 UTC by ana".
    pub about: String,
    /// What is still in the bin.
    pub counts: String,
    /// Why the last restoration was refused.
    pub refused: Option<String>,
    /// The page that deletes it for good, for whoever may (item 45).
    pub purge: Option<String>,
    /// The permission that is missing to restore the whole, in a sentence.
    pub withheld: Option<String>,
    /// Its blocks, as the family they were.
    pub blocks: Vec<BinBlockView>,
}

/// A block of a deletion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BinBlockView {
    /// How far down it is, from 0.
    pub depth: usize,
    /// "Instance 12".
    pub number: String,
    /// Its title, or how its Item is known.
    pub title: String,
    /// More about it: the call number and the branch of an Item.
    pub detail: String,
    /// What the form names it, when it can be restored alone: `instance.12`.
    pub key: Option<String>,
    /// The form of its Instance that takes it along, for an Item that comes with one, and
    /// its number.
    pub with: Option<(String, i64)>,
    /// The label of its button.
    pub label: String,
}

/// What a restoration brought back (item 40).
#[derive(Template)]
#[template(path = "staff_bin_restored.html")]
pub struct BinRestoredPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The heading.
    pub title: String,
    /// The page of the deletion, when something of it is still in the bin.
    pub rest: Option<String>,
    /// What came back, each with its page in the catalog.
    pub back: Vec<BinBack>,
    /// How many Items came back.
    pub items: Option<String>,
    /// What no longer fits (item 13).
    pub unfit: Vec<String>,
}

/// A block that came back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BinBack {
    /// "Instance 12".
    pub number: String,
    /// Its title.
    pub title: String,
    /// Its page in the catalog.
    pub href: Option<String>,
}

/// Asks whether a deletion goes for good (item 45).
#[derive(Template)]
#[template(path = "staff_bin_purge.html")]
pub struct BinPurgePage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// Where the form goes.
    pub endpoint: String,
    /// The page of the deletion.
    pub back: String,
    /// The title of its first block.
    pub title: String,
    /// What would go: "1 Work, 2 Instances".
    pub counts: String,
    /// "3 blocks in the bin need it".
    pub needed_total: String,
    /// What other deletions need of it; while there is any, nothing is offered (item 43).
    pub needed: Vec<BinNeededView>,
    /// "and 5 more".
    pub more: Option<String>,
}

/// Something of another deletion that needs a block of this one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BinNeededView {
    /// What it is and what it needs, in a sentence.
    pub text: String,
    /// The page of its deletion, or its own.
    pub href: String,
}

/// What went for good (item 45).
#[derive(Template)]
#[template(path = "staff_bin_purged.html")]
pub struct BinPurgedPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// "1 Work, 2 Instances".
    pub counts: String,
}

/// `GET /equipe/acervo/lixeira/fora-do-prazo`: deleting for good what is past the period
/// (items 52 to 54), and what the last request did.
#[derive(Template)]
#[template(path = "staff_bin_past.html")]
pub struct BinPastPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// Where the confirmation posts.
    pub endpoint: &'static str,
    /// The last day of what the page confirms, as `2026-12-22`.
    pub until: String,
    /// The bin with only what is past.
    pub list: String,
    /// The period in force.
    pub period: String,
    /// What the last request deleted for good.
    pub gone: Option<String>,
    /// How many deletions it kept because another needs them.
    pub needed: Option<String>,
    /// Whether it stopped before the end.
    pub stopped: bool,
    /// Whether there is something to delete for good.
    pub offers: bool,
    /// How many deletions can go.
    pub total: String,
    /// How many go in each request, when that is not all.
    pub most: Option<String>,
    /// How many lines past the period only have a description, and stay.
    pub described: Option<String>,
    /// How many batches of changes can no longer be undone afterwards.
    pub batches: Option<String>,
    /// The list of the batches, for whoever may open it.
    pub batch_list: Option<&'static str>,
    /// The list of the imports, for whoever may open it.
    pub import_list: Option<&'static str>,
    /// How many batches the last request emptied.
    pub emptied: Option<String>,
}

/// A block deleted before the bin kept images (item 65).
#[derive(Template)]
#[template(path = "staff_bin_described.html")]
pub struct BinDescribedPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// Where its form goes.
    pub endpoint: String,
    /// What the form names it: `instance.12`.
    pub key: String,
    /// Its title, or how its Item is known.
    pub title: String,
    /// "Instance 12".
    pub number: String,
    /// The call number and the branch of an Item.
    pub detail: String,
    /// "Deleted on 2026-12-01 14:05 UTC by ana".
    pub about: String,
    /// What was not kept of it.
    pub lost: String,
    /// Whether it can be restored now by this person.
    pub offers: bool,
    /// The permission that is missing, in a sentence.
    pub withheld: Option<String>,
    /// The record its Item waits for, and where that is.
    pub waits: Option<(String, Option<String>)>,
    /// Why the last restoration was refused.
    pub refused: Option<String>,
    /// The Items of its record that are in the bin.
    pub items: Vec<BinDescribedItem>,
}

/// An Item that may come back with its record (item 64).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BinDescribedItem {
    /// Its number.
    pub id: i64,
    /// How it is known.
    pub title: String,
    /// Its call number and branch.
    pub detail: String,
    /// When it was deleted.
    pub when: String,
    /// Whether it went with the record, and so comes chosen.
    pub chosen: bool,
}
