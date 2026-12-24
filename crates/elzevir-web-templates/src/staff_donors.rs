// SPDX-License-Identifier: GPL-3.0-or-later
//! The donor pages (docs/specs/acquisitions/gifts.md, items 15 and 16): the list, and the
//! page that registers, shows and changes one.

use askama::Template;

use crate::{I18n, Notice};

/// One donor of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DonorRow {
    /// Where the donor's page is.
    pub href: String,
    /// The name, or what stands for one that is erased or not shown.
    pub name: String,
    /// Whether `name` is a name, and not what stands for one.
    pub named: bool,
    /// Person or institution, in words.
    pub kind: String,
}

/// The list of donors.
#[derive(Template)]
#[template(path = "staff_donors.html")]
pub struct StaffDonors<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What the last change did, such as deleting a donor.
    pub notices: Vec<Notice>,
    /// The donors of this page.
    pub rows: Vec<DonorRow>,
    /// What the box holds.
    pub filter: String,
    /// Whether the library has no donor at all.
    pub none: bool,
    /// How many were found and which page this is, in words.
    pub count: String,
    /// Where the page before is.
    pub previous: Option<String>,
    /// Where the next page is.
    pub next: Option<String>,
}

/// The fields of a donor's form, as typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DonorFields {
    /// Whether the donor is an institution, and not a person.
    pub institution: bool,
    /// The card number, when the donor is a patron.
    pub cardnumber: String,
    /// The name.
    pub name: String,
    /// The postal address.
    pub address: String,
    /// The e-mail address.
    pub email: String,
    /// The phone.
    pub phone: String,
    /// The notes.
    pub notes: String,
}

/// The patron a donor is, for staff who may see patrons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DonorPatron {
    /// The patron's name.
    pub name: String,
    /// The patron's record.
    pub url: String,
}

/// What a donor's page can do besides saving the form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DonorState {
    /// Being registered: there is nothing to erase or delete yet.
    New,
    /// Registered: everything can be done.
    Kept,
    /// A patron whom this member of the staff may not see: only the notes are shown.
    Withheld,
    /// Its data was erased: there is no form, and only deleting is left.
    Erased,
}

/// The page of one donor, new or registered.
#[derive(Template)]
#[template(path = "staff_donor.html")]
pub struct StaffDonor<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The token of the forms.
    pub csrf: &'a str,
    /// The page's heading.
    pub heading: String,
    /// What the last change did, or why it was refused.
    pub notices: Vec<Notice>,
    /// Another donor the refusal names, to open and compare.
    pub other: Option<String>,
    /// Whether saving again may register a second donor with the name.
    pub same_name: bool,
    /// Where the form posts; the other actions are below it.
    pub action: String,
    /// The version read, for a donor that exists.
    pub row_version: Option<i64>,
    /// Which donor it is.
    pub state: DonorState,
    /// The patron the donor is.
    pub patron: Option<DonorPatron>,
    /// Where what came from the donor is, and where more is registered.
    pub gifts: Option<(String, String)>,
    /// The day it was registered, in words.
    pub registered: Option<String>,
    /// The fields.
    pub fields: DonorFields,
    /// The field a refusal names, empty for none.
    pub refused: &'static str,
    /// Whether the form holds something typed that is not saved.
    pub unsaved: bool,
}

impl StaffDonor<'_> {
    /// Whether `field` takes the focus when the page opens: the one refused, or the name of
    /// a new donor.
    fn focused(&self, field: &str) -> bool {
        if self.refused.is_empty() {
            self.state == DonorState::New && self.notices.is_empty() && field == "name"
        } else {
            self.refused == field
        }
    }
}
