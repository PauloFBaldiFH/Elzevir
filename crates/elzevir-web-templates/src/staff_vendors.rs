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
    /// Its other names, in words; empty without any.
    pub other_names: String,
    /// How many invoices it has, in words, for staff who see invoices
    /// (docs/specs/acquisitions/receiving.md, item 9).
    pub invoices: Option<String>,
}

/// The vendor list (item 9).
#[derive(Template)]
#[template(path = "staff_vendors.html")]
pub struct StaffVendors<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// The vendors of this page, by name.
    pub rows: Vec<VendorRow>,
    /// Which vendors this page shows, in words; `None` when it shows them all.
    pub range: Option<String>,
    /// The page before.
    pub previous_url: Option<String>,
    /// The page after.
    pub next_url: Option<String>,
    /// The filter as typed.
    pub filter: String,
    /// Whether inactive vendors are shown.
    pub inactive: bool,
    /// Whether the library has no vendor at all.
    pub none: bool,
    /// How many vendors the box found out of how many, in words.
    pub count: String,
    /// Whether the list counts invoices, for staff who see them.
    pub invoices: bool,
}

/// One contact card of the form (item 10). Field names carry its number.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a checkbox of the card, ticked on its own"
)]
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
    /// The fax as typed (docs/specs/acquisitions/vendors.md, item 20).
    pub fax: String,
    /// "Receives orders" ticked (item 20).
    pub orders: bool,
    /// "Receives acquisitions claims" ticked (item 20).
    pub acquisitions_claims: bool,
    /// "Primary for acquisitions" ticked (item 20).
    pub acquisitions_primary: bool,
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
    /// The acquisitions fields (items 14 to 19).
    pub purchasing: PurchasingFields,
    /// The version read, for a vendor that exists.
    pub row_version: Option<i64>,
}

/// A currency the vendor's selects offer (docs/specs/acquisitions/vendors.md, item 15).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VendorCurrency {
    /// Its code, which is also its name.
    pub code: String,
    /// Whether it is the library's own currency.
    pub active: bool,
    /// Whether it is archived, offered only because the vendor names it.
    pub archived: bool,
}

/// A payment method the vendor's form offers as a checkbox (item 18).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MethodChoice {
    /// Its name, as the vendor keeps it when it names it.
    pub name: String,
    /// Whether the vendor names it.
    pub ticked: bool,
}

/// One row of the vendor's other names (item 19). Field names carry its number.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OtherNameRow {
    /// Its position, counted from 1; 0 for the empty row the page copies.
    pub number: usize,
    /// The name as typed.
    pub name: String,
    /// Why a save was refused because of this row.
    pub error: Option<String>,
}

impl OtherNameRow {
    /// The number in its field name; `__N__` for the empty row the page copies.
    #[must_use]
    pub fn key(&self) -> String {
        if self.number == 0 {
            "__N__".to_owned()
        } else {
            self.number.to_string()
        }
    }
}

/// The acquisitions fields of the vendor's form, as typed (items 14 to 19).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PurchasingFields {
    /// The postal address.
    pub postal_address: String,
    /// The physical address.
    pub physical_address: String,
    /// The vendor's phone.
    pub phone: String,
    /// The vendor's fax.
    pub fax: String,
    /// The website as typed.
    pub website: String,
    /// The saved website, when the page links it (it begins with `http://` or `https://`).
    pub website_link: Option<String>,
    /// The library's account number at the vendor.
    pub account_number: String,
    /// The vendor's type.
    pub kind: String,
    /// The currencies the selects offer.
    pub currencies: Vec<VendorCurrency>,
    /// The code of the list prices' currency; empty for the library's.
    pub list_currency: String,
    /// The code of the invoices' currency; empty for the library's.
    pub invoice_currency: String,
    /// "List prices include tax" ticked.
    pub list_includes_tax: bool,
    /// "Invoice prices include tax" ticked.
    pub invoice_includes_tax: bool,
    /// The tax rate as typed, a percentage.
    pub tax_rate: String,
    /// The discount as typed, a percentage.
    pub discount: String,
    /// The delivery time as typed, in days.
    pub delivery_days: String,
    /// The payment methods offered.
    pub methods: Vec<MethodChoice>,
    /// The other names, ending with an empty row.
    pub other_names: Vec<OtherNameRow>,
    /// The field a refusal names, marked on the form; empty for none.
    pub refused_field: String,
}

impl PurchasingFields {
    /// Whether a refusal names `field`.
    #[must_use]
    pub fn refused(&self, field: &str) -> bool {
        self.refused_field == field
    }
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
    /// The empty row the "Add other name" button copies; its number is 0, written `__N__`.
    pub blank_other_name: OtherNameRow,
    /// The vendor's contracts, for a vendor that exists (item 23).
    pub contracts: Option<VendorContracts>,
    /// Where the vendor's baskets are, for staff who work with baskets
    /// (docs/specs/acquisitions/orders.md, item 24).
    pub baskets: Option<String>,
    /// How many invoices the vendor has, with the invoice list filtered by it, for staff
    /// who see invoices (docs/specs/acquisitions/receiving.md, item 9).
    pub invoices: Option<VendorSubscriptions>,
    /// Where the vendor's shipments are received, for staff with `receive`
    /// (docs/specs/acquisitions/receiving.md, item 19).
    pub shipments: Option<String>,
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

/// One contract in a vendor's list (docs/specs/acquisitions/vendors.md, item 23).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContractRow {
    /// Its name.
    pub name: String,
    /// Its first day, as the language writes it.
    pub start: String,
    /// Its last day, as the language writes it.
    pub end: String,
    /// Whether its end day has passed.
    pub ended: bool,
    /// Where it is changed, for staff with the contracts permission.
    pub edit: Option<String>,
}

/// The contracts on the vendor's page (item 23).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VendorContracts {
    /// The contracts, by start day.
    pub rows: Vec<ContractRow>,
    /// Where the contracts are changed, for staff with the contracts permission.
    pub manage: Option<String>,
}

/// The contract form, as typed (item 23).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContractForm {
    /// The contract changed; none for a new one.
    pub id: Option<i64>,
    /// The name as typed.
    pub name: String,
    /// The description as typed.
    pub description: String,
    /// The first day as typed, `YYYY-MM-DD`.
    pub start: String,
    /// The last day as typed, `YYYY-MM-DD`.
    pub end: String,
    /// The field a refusal names; empty for none.
    pub refused_field: String,
}

impl ContractForm {
    /// Whether a refusal names `field`.
    #[must_use]
    pub fn refused(&self, field: &str) -> bool {
        self.refused_field == field
    }
}

/// A vendor's contracts and, with the contracts permission, their form (item 23).
#[derive(Template)]
#[template(path = "staff_vendor_contracts.html")]
pub struct StaffVendorContracts<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The page's heading, naming the vendor.
    pub heading: String,
    /// Where the vendor's page is, for staff with the vendors permission.
    pub vendor_page: Option<String>,
    /// Where the form posts.
    pub action: String,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// The contracts.
    pub contracts: VendorContracts,
    /// The form, for staff with the contracts permission.
    pub form: Option<ContractForm>,
}
