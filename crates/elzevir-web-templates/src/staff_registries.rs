// SPDX-License-Identifier: GPL-3.0-or-later
//! The registries of branches, shelving places, collections and circulation policies
//! (docs/specs/catalog/complete-bibframe.md, item 23d).

use askama::Template;

use crate::I18n;

/// The page of the registries.
#[derive(Template)]
#[template(path = "staff_registries.html")]
pub struct StaffRegistries<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session, for every form.
    pub csrf: &'a str,
    /// Branches, in name order.
    pub branches: Vec<BranchPart>,
    /// Circulation policies, in name order.
    pub policies: Vec<RegistryRow>,
    /// Whether the library asks other libraries for books.
    pub asks_elsewhere: bool,
    /// Whether the last change was stored.
    pub saved: bool,
    /// Message key of why the last change was refused.
    pub refused: Option<&'static str>,
}

/// One branch with its contact data and its lists.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is one independent mark of the branch, and any mix of them is valid"
)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchPart {
    /// The branch.
    pub row: RegistryRow,
    /// Whether `elzevir.toml` names it, so the file changes with the name.
    pub in_the_file: bool,
    /// Postal address.
    pub address: String,
    /// Phone.
    pub phone: String,
    /// E-mail.
    pub email: String,
    /// Web page.
    pub url: String,
    /// The mark of these four as read, which their form sends back.
    pub contact_read: String,
    /// Barcode prefix, for the branch, year and month format of automatic barcodes;
    /// empty when it has none.
    pub barcode_prefix: String,
    /// The addresses of its computers; empty when it has no network.
    pub network: String,
    /// Where it reads the messages about requests to other libraries; empty for its e-mail.
    pub requests_email: String,
    /// Whether who enrols on the OPAC may choose it.
    pub registration: bool,
    /// The shelving place where its new Items start; 0 when it chose none.
    pub new_item_place: i64,
    /// Whether the public sees it in the OPAC.
    pub in_the_opac: bool,
    /// Whether holds are picked up there.
    pub hold_pickup: bool,
    /// Its shelving places, in name order.
    pub sublocations: Vec<RegistryRow>,
    /// Its collections, in name order.
    pub collections: Vec<RegistryRow>,
}

/// One row: its id and name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistryRow {
    /// The id.
    pub id: i64,
    /// The name.
    pub name: String,
}
