// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages of the vendor registry (docs/specs/acquisitions/vendors.md, items 9 and
//! 10).

use askama::Template;

use crate::{I18n, Notice};

/// One vendor in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VendorRow {
    /// Where the vendor's page is.
    pub href: String,
    /// The vendor's name.
    pub name: String,
    /// Whether it is active.
    pub active: bool,
    /// How many contacts it has, in words.
    pub contacts: String,
}

/// The vendor list (item 9).
#[derive(Template)]
#[template(path = "staff_vendors.html")]
pub struct StaffVendors<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// The vendors shown, by name.
    pub rows: Vec<VendorRow>,
    /// The filter as typed.
    pub filter: String,
    /// Whether inactive vendors are shown.
    pub inactive: bool,
    /// Whether the library has no vendor at all.
    pub none: bool,
    /// How many vendors are shown out of how many, in words.
    pub count: String,
}

/// One contact card of the form (item 10). Field names carry its number.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContactCard {
    /// Its position, counted from 1.
    pub number: usize,
    /// The name as typed.
    pub name: String,
    /// The position as typed.
    pub position: String,
    /// The phone as typed.
    pub phone: String,
    /// The other phone as typed.
    pub other_phone: String,
    /// The e-mail address as typed.
    pub email: String,
    /// The notes as typed.
    pub notes: String,
    /// "Receives serial claims" ticked.
    pub serial_claims: bool,
    /// "Primary for serials" ticked.
    pub serials_primary: bool,
    /// Why a save was refused because of this card.
    pub error: Option<String>,
}

impl ContactCard {
    /// The number in its field names; `__N__` for the empty card the page copies.
    #[must_use]
    pub fn key(&self) -> String {
        if self.number == 0 {
            "__N__".to_owned()
        } else {
            self.number.to_string()
        }
    }

    /// The number shown in its legend; empty for the card the page copies.
    #[must_use]
    pub fn shown_number(&self) -> String {
        if self.number == 0 {
            String::new()
        } else {
            self.number.to_string()
        }
    }
}

/// The form of a vendor (item 10).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VendorForm {
    /// Where the form posts.
    pub action: String,
    /// The name as typed.
    pub name: String,
    /// "Active" ticked.
    pub active: bool,
    /// The notes as typed.
    pub notes: String,
    /// The contact cards, in order.
    pub contacts: Vec<ContactCard>,
    /// The version read, for a vendor that exists.
    pub row_version: Option<i64>,
}

/// How many subscriptions name a vendor, and where they are listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VendorSubscriptions {
    /// The count in words.
    pub text: String,
    /// The subscriptions list filtered by the vendor; none when no subscription names it.
    pub url: Option<String>,
}

/// The page that adds or changes a vendor (item 10).
#[derive(Template)]
#[template(path = "staff_vendor.html")]
pub struct StaffVendor<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The page's heading: the vendor's name, or "New vendor".
    pub heading: String,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// The form.
    pub form: VendorForm,
    /// Where "Delete this vendor" posts, for a vendor that exists.
    pub delete: Option<String>,
    /// How many subscriptions name the vendor, for staff who see subscriptions
    /// (docs/specs/acquisitions/vendors.md, item 12).
    pub subscriptions: Option<VendorSubscriptions>,
    /// The empty card the "Add contact" button copies; its number is 0, written `__N__`.
    pub blank: ContactCard,
}

/// The library's list of payment methods (docs/specs/acquisitions/vendors.md, item 18).
#[derive(Template)]
#[template(path = "staff_payment_methods.html")]
pub struct StaffPaymentMethods<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// Each method, by id and name, by name.
    pub methods: Vec<(i64, String)>,
}
