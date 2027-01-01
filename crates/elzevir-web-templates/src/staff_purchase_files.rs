// SPDX-License-Identifier: GPL-3.0-or-later
//! The documents of a basket, an invoice, or an agreement about electronic resources
//! (docs/specs/acquisitions/purchase-documents.md).

use askama::Template;

use crate::{I18n, Notice};

/// The link to the documents, on the page of the basket or invoice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PurchaseFilesLink {
    /// The page of the documents.
    pub href: String,
    /// Its words, with how many there are.
    pub text: String,
}

/// One document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PurchaseFileRow {
    /// Where it is saved from; `/apagar` after it takes it out.
    pub href: String,
    /// The file's name.
    pub name: String,
    /// What it is, in the library's words.
    pub description: String,
    /// Its size, written.
    pub size: String,
    /// When it was attached, written.
    pub added: String,
    /// The login of who attached it; empty when the account is gone.
    pub added_by: String,
}

/// The page of the documents of one basket or invoice.
#[derive(Template)]
#[template(path = "staff_purchase_files.html")]
pub struct StaffPurchaseFiles<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The page's name.
    pub title: String,
    /// The words of the way back, with the basket's name or the invoice's number.
    pub back: String,
    /// The page of the basket or invoice.
    pub page: String,
    /// The page itself.
    pub action: String,
    /// What the last change did, or why it did not.
    pub notice: Option<Notice>,
    /// The documents, in the order they were attached.
    pub rows: Vec<PurchaseFileRow>,
    /// Whether the person may attach and take out.
    pub changes: bool,
    /// Whether there is no room for another.
    pub full: bool,
    /// The ends of the file names taken, for the file field.
    pub types: String,
    /// The description typed, after a refusal.
    pub description: String,
}
