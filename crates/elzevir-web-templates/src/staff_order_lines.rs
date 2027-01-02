// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages of order lines (docs/specs/acquisitions/orders.md, items 10, 11, 13,
//! 16 and 24): the record search that starts a line, and one line with its form.

use askama::Template;

use crate::purchase_suggestions::SuggestionInputKind;
use crate::{
    BasketFact, DraftOutcome, FundGroup, I18n, Notice, OrderLineFund, SuggestionChoice,
    SuggestionInput,
};
use crate::{ChoiceGroup, ContentChoice};

/// A line of a basket as its page lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderLineRow {
    /// The line's page.
    pub href: String,
    /// The record's title.
    pub title: String,
    /// How many copies.
    pub quantity: u16,
    /// The fund's code.
    pub fund: String,
    /// The estimated cost of one copy, with tax, in the library's currency.
    pub estimated: String,
    /// The line's total: its copies at the unit price, with tax.
    pub total: String,
    /// Where it stands.
    pub status: String,
    /// What the vendor last said of it by EDIFACT.
    pub vendor_said: Option<String>,
}

/// The sums of a group of a basket's lines.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BasketSumsRow {
    /// The group: a tax rate, or the whole basket.
    pub label: String,
    /// How many copies.
    pub quantity: u32,
    /// The total without tax.
    pub tax_excluded: String,
    /// The tax.
    pub tax_value: String,
    /// The total with tax.
    pub tax_included: String,
}

/// A basket's totals (item 24): each tax rate's, then the whole basket's.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BasketTotalsView {
    /// The currency the amounts are in, when the library has currencies.
    pub currency: Option<String>,
    /// One row per tax rate.
    pub by_rate: Vec<BasketSumsRow>,
    /// The whole basket.
    pub all: BasketSumsRow,
}

/// A record the search found, leading to a new line for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderLineChoice {
    /// The new line's form for the record.
    pub url: String,
    /// Its title.
    pub title: String,
    /// Its main contributor and date.
    pub detail: String,
}

/// A serial subscription the search found (item 25; Koha: `newordersubscription.pl`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderLineSubscriptionChoice {
    /// The new line's form for it; `None` when it cannot be ordered.
    pub url: Option<String>,
    /// Its record's title.
    pub title: String,
    /// Its ISSNs, number and end date.
    pub detail: String,
    /// Why it cannot be ordered; empty when it can.
    pub blocked: String,
}

/// `GET /equipe/aquisicao/cestas/{id}/linhas/nova` without a record: the search for one
/// (item 13).
#[derive(Template)]
#[template(path = "staff_order_line_pick.html")]
pub struct StaffOrderLinePick<'a> {
    /// The language.
    pub t: &'a I18n,
    /// The basket's name.
    pub basket: String,
    /// The basket's page.
    pub basket_page: String,
    /// The page itself, where the search is sent.
    pub action: String,
    /// The words searched.
    pub search: String,
    /// What the search found.
    pub choices: Vec<OrderLineChoice>,
    /// The library's draft sources for the words searched (item 12a).
    pub sources: Vec<OrderLineSource>,
    /// The accepted suggestion whose record is being looked for.
    pub for_suggestion: Option<i64>,
    /// The accepted suggestions, each leading to its line's form (item 14).
    pub suggestions: Vec<OrderLineChoice>,
    /// The serial subscriptions the search found (item 25).
    pub subscriptions: Vec<OrderLineSubscriptionChoice>,
}

/// One draft source on the record search (item 12a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderLineSource {
    /// Its place in the configured order, from 0.
    pub server: i64,
    /// Its name.
    pub name: String,
    /// The search with its answer.
    pub url: String,
    /// The search with its answer from the server itself, not the one kept.
    pub again_url: String,
    /// The search with the next page of its answer.
    pub next_url: String,
    /// Where a draft becomes a line's form, before the draft's key.
    pub use_url: String,
    /// Whether the page asks it by itself, once drawn.
    pub at_once: bool,
    /// What it answered, when it was asked.
    pub answer: Option<DraftOutcome>,
}

/// The description of a new record, as a source sent it (item 12a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderLineDraft {
    /// The draft's key.
    pub key: String,
    /// The source's name.
    pub source: String,
    /// The title.
    pub title: String,
    /// Author, edition and publication, joined.
    pub details: String,
    /// ISBNs, joined.
    pub isbns: String,
}

/// A line's form.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OrderLineForm {
    /// Where it is sent.
    pub action: String,
    /// The version read, for a stored line.
    pub row_version: Option<i64>,
    /// The name of this sending of a new one's form, so that a form sent twice writes once;
    /// empty for none.
    pub send: String,
    /// The record a new line buys.
    pub record: Option<i64>,
    /// The accepted suggestion a new line is ordered for (item 14).
    pub suggestion: Option<i64>,
    /// The serial subscription a new line pays for (item 25).
    pub subscription: Option<i64>,
    /// The funds offered, by budget.
    pub funds: Vec<FundGroup>,
    /// The currencies offered; empty in a library without currencies.
    pub currencies: Vec<SuggestionChoice>,
    /// How many copies.
    pub quantity: String,
    /// The list price.
    pub list_price: String,
    /// The discount, as a percentage.
    pub discount: String,
    /// The tax rate, as a percentage.
    pub tax_rate: String,
    /// The replacement price, empty for the retail price.
    pub replacement: String,
    /// The unit price, empty for the estimated cost.
    pub unit: String,
    /// Whether the price is uncertain.
    pub uncertain: bool,
    /// The note for staff.
    pub note: String,
    /// The note for the vendor.
    pub vendor_note: String,
    /// The day the copies are expected, `YYYY-MM-DD`.
    pub delivery_on: String,
    /// The field a refusal names, or empty.
    pub refused_field: String,
    /// The fields of the record typed for the line, for a line with a new record
    /// (item 12).
    pub record_inputs: Option<Vec<SuggestionInput>>,
    /// The description a source sent, for a line whose new record comes from it (item 12a).
    pub record_draft: Option<OrderLineDraft>,
    /// Where a suggestion's record is looked for in the sources (item 12a).
    pub source_search: Option<String>,
    /// The stored records the typed one may repeat, with "Create anyway" (item 12).
    pub duplicates: Vec<OrderLineDuplicate>,
    /// Whether "Create anyway" was chosen, kept when the form comes back.
    pub confirmed: bool,
    /// The fund's warnings, with "Save anyway" (item 17).
    pub fund_warnings: Vec<String>,
    /// Where the fund's money is asked for while the form is filled.
    pub fund_url: Option<String>,
    /// The chosen fund's money, before and after the line.
    pub fund_in_view: Option<OrderLineFund>,
    /// The Items' fields, when the basket makes them on ordering (item 18).
    pub items: Option<OrderLineItems>,
    /// The branches the copies go to, in a library with several (item 18a).
    pub shares: Option<OrderLineShares>,
}

/// How many copies of a line go to each branch (item 18a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderLineShares {
    /// What the numbers do.
    pub hint: String,
    /// Whether it shows unfolded: some branch has copies.
    pub open: bool,
    /// How many copies have a branch, once some have.
    pub summary: Option<String>,
    /// The branches.
    pub branches: Vec<OrderLineShare>,
}

/// One branch's field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderLineShare {
    /// The field's name.
    pub name: String,
    /// The branch's name.
    pub label: String,
    /// The number typed.
    pub copies: String,
}

/// The fields every copy a line makes takes (item 18), and the Items it already made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderLineItems {
    /// The group's name.
    pub title: String,
    /// When the Items are made.
    pub hint: String,
    /// The field that takes the focus, empty for none.
    pub lead: &'static str,
    /// The branches, home and holding branch of each copy.
    pub branches: Vec<ContentChoice>,
    /// The shelving places, under their branches.
    pub locations: Vec<ChoiceGroup>,
    /// The collections, under their branches.
    pub collections: Vec<ChoiceGroup>,
    /// The circulation policies.
    pub policies: Vec<ContentChoice>,
    /// The call number field.
    pub call_number: String,
    /// The first copy's barcode field.
    pub barcode: String,
    /// What an empty barcode does.
    pub barcode_hint: String,
    /// The copy number field.
    pub copy_number: String,
    /// How many Items the line made and where they are listed, once it made some.
    pub made: Option<(String, String)>,
}

/// A stored record that a record typed for a line may repeat (item 12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderLineDuplicate {
    /// Its title.
    pub title: String,
    /// Its main contributor and date.
    pub detail: String,
    /// Why it was found.
    pub why: String,
    /// The line's form for it, in place of the typed one; none for a Work with no Instance,
    /// which an order line cannot name.
    pub use_url: Option<String>,
    /// Its family's page.
    pub open_url: String,
}

impl OrderLineForm {
    /// Whether the refusal names `field`.
    #[must_use]
    pub fn refused(&self, field: &str) -> bool {
        self.refused_field == field
    }
}

/// `/equipe/aquisicao/cestas/{id}/linhas/nova` with a record, and
/// `/equipe/aquisicao/linhas/{id}`: a line's facts and prices, its form for staff who may
/// change it, and the button that removes it.
#[derive(Template)]
#[template(path = "staff_order_line.html")]
pub struct StaffOrderLine<'a> {
    /// The language.
    pub t: &'a I18n,
    /// The form token.
    pub csrf: &'a str,
    /// The record's title.
    pub heading: String,
    /// The basket's name.
    pub basket: String,
    /// The basket's page.
    pub basket_page: String,
    /// Saved, refused.
    pub notices: Vec<Notice>,
    /// The line's facts and prices, for a stored line.
    pub facts: Vec<BasketFact>,
    /// A stored line's relation map, already drawn
    /// (docs/specs/interface/relation-map.md, item 15).
    pub relations: String,
    /// The form, for staff who may change the line.
    pub form: Option<OrderLineForm>,
    /// The button that removes a stored line that may be.
    pub remove: Option<OrderLineRemoval>,
    /// The form that cancels a stored line that may be (item 19).
    pub cancel: Option<OrderLineCancelling>,
    /// The page that moves a stored line that may move (item 20).
    pub transfer: Option<String>,
    /// Where the line came from and went to by a move (item 20).
    pub moves: Vec<OrderLineMove>,
    /// The line's History, once it exists (docs/specs/catalog/history.md, section 8).
    pub history: Option<String>,
}

/// The form that cancels a line (docs/specs/acquisitions/orders.md, item 19).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderLineCancelling {
    /// Where it is sent.
    pub action: String,
    /// The version read.
    pub row_version: i64,
    /// The library's reasons, by id and name.
    pub reasons: Vec<(i64, String)>,
    /// Whether the line still has a record that may be deleted with it.
    pub record: bool,
}

/// The removal of a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderLineRemoval {
    /// Where it is sent.
    pub action: String,
    /// The version read.
    pub row_version: i64,
}

/// One end of a line's move to another basket, linking the other line
/// (docs/specs/acquisitions/orders.md, item 20).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderLineMove {
    /// "Moved from" or "Moved to".
    pub label: String,
    /// The vendor, the basket and the day.
    pub text: String,
    /// The other line's page.
    pub href: String,
}

/// A vendor offered on the move page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferVendor {
    /// The vendor's number.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// Whether it is the one chosen.
    pub selected: bool,
}

/// An open basket offered on the move page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferBasket {
    /// The basket's number.
    pub id: i64,
    /// Its name.
    pub name: String,
}

/// `/equipe/aquisicao/linhas/{id}/transferir`: moving a line to another vendor's open
/// basket, the vendor chosen first (docs/specs/acquisitions/orders.md, item 20).
#[derive(Template)]
#[template(path = "staff_order_line_transfer.html")]
pub struct StaffOrderLineTransfer<'a> {
    /// The language.
    pub t: &'a I18n,
    /// The form token.
    pub csrf: &'a str,
    /// The record's title.
    pub heading: String,
    /// The line's page.
    pub line_page: String,
    /// The page itself, where both forms are sent.
    pub action: String,
    /// The line's version read.
    pub row_version: i64,
    /// Refused.
    pub notices: Vec<Notice>,
    /// The vendors with an open basket.
    pub vendors: Vec<TransferVendor>,
    /// The vendor chosen.
    pub chosen: Option<i64>,
    /// The chosen vendor's open baskets, once one is chosen.
    pub baskets: Option<Vec<TransferBasket>>,
}
