// SPDX-License-Identifier: GPL-3.0-or-later
//! Patron pages: the search, the record behind the wall and the categories
//! (docs/specs/circulation/patrons.md, items 10 to 14).

use askama::Template;

use crate::{CashChoice, DeskField, DeskSection, I18n, PatronBookingRow, PatronSection};

/// The patron search.
#[derive(Template)]
#[template(path = "staff_patrons.html")]
pub struct StaffPatrons<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What was typed.
    pub query: &'a str,
    /// Where the field asks for suggestions, when the library wants them.
    pub suggests: Option<&'static str>,
    /// Whether a search ran, so "nothing found" can show.
    pub searched: bool,
    /// Whose patrons the account sees, when not every branch's (docs/specs/operations/
    /// staff-profiles.md, item 42b).
    pub sees_only: Option<String>,
    /// The patrons of the page shown.
    pub rows: Vec<PatronLine>,
    /// How many patrons the search found in all (docs/specs/circulation/patrons.md,
    /// item 10).
    pub total: u64,
    /// The position of the page's first patron among all found, from 1.
    pub first: u64,
    /// The previous page, when there is one.
    pub previous_url: Option<String>,
    /// The next page, when there is one.
    pub next_url: Option<String>,
    /// The zoom the list opens in, `compact` or `full` (interface §24.6).
    pub zoom: &'static str,
    /// Whether the person may manage categories.
    pub can_manage: bool,
    /// The Fluent key of what became of the service in progress, when the page follows its
    /// end (interface §24.4, item 5).
    pub service_key: Option<&'static str>,
    /// Message key of what was just done with a record, which has no page any more.
    pub done: Option<&'static str>,
    /// How many patrons asked to change their details (docs/specs/opac/patron-account.md,
    /// item 51).
    pub detail_requests: u64,
    /// Registrations made on the OPAC that wait, for those who accept them.
    pub registrations: u64,
    /// Requests to erase data that wait, for those who answer them (item 82 there).
    pub erasure_requests: u64,
    /// The way into a card batch with every patron found, for staff who keep card
    /// batches (docs/specs/circulation/patron-cards.md, item 35).
    pub card_batch_url: Option<String>,
    /// The print form of every patron found's card, for staff who keep card batches
    /// (docs/specs/circulation/patron-cards.md, item 40).
    pub card_print_url: Option<String>,
}

/// One patron found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatronLine {
    /// Patron id, for the link.
    pub id: i64,
    /// Library card number.
    pub cardnumber: String,
    /// "Surname, First name", with the preferred name when there is one.
    pub name: String,
    /// "Registered as ...", when the library shows the first name of who uses another.
    pub registered_name: Option<String>,
    /// Category name.
    pub category: String,
    /// Expiry date as shown.
    pub expires: String,
    /// Up to two initials.
    pub initials: String,
    /// Name of the home branch.
    pub branch: String,
    /// How the patron stands, as on the record.
    pub status: Vec<StatusChip>,
    /// Open loans.
    pub loans: usize,
    /// "N loans", for the full view.
    pub loans_text: String,
    /// When the first open loan is due, as shown.
    pub next_due: Option<String>,
    /// Open holds.
    pub holds: u32,
    /// "N holds", for the full view.
    pub holds_text: String,
    /// "N waiting for pickup", when some are set aside.
    pub waiting: Option<String>,
    /// What the patron owes, as shown.
    pub owed: String,
    /// Day of the enrolment, as shown.
    pub enrolled: String,
    /// Message key of the reading history choice.
    pub history_key: &'static str,
}

/// The patron's record, behind the wall.
#[derive(Template)]
#[template(path = "staff_patron.html")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is an independent switch the template reads: two permissions, two confirmation states and the reading history"
)]
pub struct StaffPatron<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// "Surname, First name".
    pub name: String,
    /// What the card shows of the patron (interface §24.2).
    pub header: PatronHeader,
    /// `full` or `compact`: the zoom the page opens in (interface §24.1).
    pub zoom: &'static str,
    /// The edit form, for who manages patrons.
    pub edit_url: Option<String>,
    /// The staff form of a purchase suggestion for this patron, for those who may make one
    /// (docs/specs/acquisitions/suggestions.md, item 12).
    pub suggest_url: Option<String>,
    /// The way into a card batch with this patron, for staff who keep card batches
    /// (docs/specs/circulation/patron-cards.md, item 35).
    pub card_batch_url: Option<String>,
    /// The print form of this patron's card, for staff who keep card batches
    /// (docs/specs/circulation/patron-cards.md, item 40).
    pub card_print_url: Option<String>,
    /// The patron's id, for the circulation form.
    pub id: i64,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The patron's situation: what stops or conditions a checkout, a renewal or a hold,
    /// each line with its reason and its action (docs/specs/circulation/patrons.md, items
    /// 37 to 46); empty when the patron is in good standing.
    pub situation: Vec<SituationRow>,
    /// What the record warns of without stopping anything.
    pub warnings: PatronWarnings,
    /// The length of the library's card numbers, said beside the new card's field.
    pub card_length: Option<String>,
    /// The messages about and to the patron (docs/specs/circulation/patron-messages.md);
    /// `None` without a store for them.
    pub messages: Option<crate::MessagesPanel>,
    /// The sections of the third zone, in order (interface §24.2, item 8).
    pub sections: Vec<PatronSection>,
    /// The section that is open.
    pub section: PatronSection,
    /// Whether the patron agreed to keep a reading history.
    pub keeps_history: bool,
    /// The address of the reading history, where the library shows it to this account.
    pub reading_history: Option<String>,
    /// What the patron owes, when they owe something.
    pub owed: Option<String>,
    /// The lines of the account, newest first.
    pub account: Vec<AccountRow>,
    /// The methods a payment may be received in, by id and name (account.md, item 51); none
    /// when the library keeps no register or nothing is owed.
    pub payment_methods: Vec<(i64, String)>,
    /// The cash registers of the desk, where the money of a payment goes and the money of a
    /// void comes from (docs/specs/circulation/cash-register.md, item 35).
    pub cash: CashChoice,
    /// Whether credits wait while the patron owes (account.md, item 40).
    pub credits_wait: bool,
    /// Whether the staff member may discount a charge (account.md, item 45).
    pub may_discount: bool,
    /// Whether the staff member may refund a charge (account.md, item 46).
    pub may_refund: bool,
    /// Whether the staff member may post manual charges and credits (account.md, item 38).
    pub may_charge: bool,
    /// The patron's holds, oldest first.
    pub holds: Vec<HoldRow>,
    /// The Items kept for them between two days, by the first day
    /// (docs/specs/circulation/bookings.md, item 20).
    pub bookings: Vec<PatronBookingRow>,
    /// How many they count as: the holds of a request for any edition are one.
    pub held: u64,
    /// Whether the library takes holds on any edition of a Work.
    pub takes_any_edition: bool,
    /// Whether a hold may ask for any Item of one volume.
    pub takes_volumes: bool,
    /// The reasons a cancellation may give, by id and name (holds.md, item 21).
    pub cancel_reasons: Vec<(i64, String)>,
    /// Whether the staff member may place and cancel holds (the holds permission).
    pub may_hold: bool,
    /// The note typed for a hold that was refused, kept in the form.
    pub hold_note: String,
    /// The hold the rules refuse and a desk exception would place.
    pub hold_exception: Option<HoldExceptionForm>,
    /// Whether a hold may enter the queue on a later day (holds.md, item 3b).
    pub hold_later: bool,
    /// The entry of the pickup list the library's choice starts with, by value and name,
    /// when the branch comes from the Item (holds.md, item 3a).
    pub pickup_of_item: Option<(&'static str, String)>,
    /// Whether the staff member may receive payments and settle debts by replacement or
    /// compensation (docs/specs/operations/staff-profiles.md, item 41).
    pub may_pay: bool,
    /// Whether the staff member may write off debts and void credits (item 41).
    pub may_write_off: bool,
    /// Whether the merge box shows: only to whom may merge patrons
    /// (docs/specs/operations/staff-profiles.md, item 43b).
    pub may_merge: bool,
    /// Whether the operator restricts patrons (docs/specs/circulation/suspension.md, item 23).
    pub may_restrict: bool,
    /// Whether the record leads to the statements that the patron owes nothing
    /// (docs/specs/circulation/discharge.md, items 10 and 11).
    pub may_discharge: bool,
    /// Whether the record leads to the books taken to the patron at home
    /// (docs/specs/circulation/home-delivery.md, item 2). It says nothing of whether they are.
    pub at_home: bool,
    /// The patron's alert requests, for staff with the patrons permission
    /// (docs/specs/serials/history-and-alerts.md, item 22).
    pub serial_alerts: Vec<crate::PatronAlertRow>,
    /// The latest notices to the patron (docs/specs/circulation/notices.md, item 49).
    pub sent_notices: Vec<crate::NoticeRow>,
    /// The routing lists that name the patron, for staff with the patrons permission
    /// (docs/specs/serials/routing-lists.md, item 18).
    pub routing_lists: Vec<crate::PatronRoutingRow>,
    /// The holds ready for pickup, one line for each pickup branch
    /// (docs/specs/circulation/patrons.md, item 47).
    pub ready: Vec<String>,
    /// The patron's loans, the first due first.
    pub loans: Vec<LoanLine>,
    /// What the patron says they already returned
    /// (docs/specs/circulation/return-claims.md, items 15 and 25).
    pub claims: PatronClaims,
    /// The branches the desk may be at, and the one it is at.
    pub desks: Vec<DeskOption>,
    /// The branches where a hold may be picked up.
    pub pickups: Vec<DeskOption>,
    /// The due date of the policy lent most lately, before any reading (checkout.md,
    /// item 30).
    pub due_preview: Option<String>,
    /// The due date of the Item that waits for confirmation (checkout.md, item 31).
    pub due_awaiting: Option<String>,
    /// The "Return by" field, for who may choose the due date (checkout.md, item 33).
    pub chosen_due: Option<ChosenDueField>,
    /// What was lent in the service in progress, the latest first (checkout.md, item 44).
    pub lent_now: Vec<LentNowRow>,
    /// The barcode to keep in the box, when a checkout asks for confirmation.
    pub barcode: String,
    /// What the last circulation action did.
    pub notices: Vec<Notice>,
    /// The credit the last payment made, or had made already, whose receipt is offered
    /// beside the notice (docs/specs/circulation/account.md, item 37).
    pub receipt: Option<i64>,
    /// Whether the script sends that receipt to the printer by itself (receipts.md, item 13).
    pub print_receipt: bool,
    /// The name of this page's account form, sent back with a payment (item 37).
    pub send: String,
    /// The list of codes to lend, and what each code of the last one did.
    pub codes: CodeList,
    /// Whether the last checkout waits for the staff's confirmation.
    pub confirm: bool,
    /// Whether that confirmation may keep the loan period although many patrons wait
    /// (docs/specs/circulation/high-holds.md, item 13).
    pub keep_offer: bool,
    /// Whether that was chosen already.
    pub keeps_period: bool,
    /// The marks of what the page asks to confirm, sent back with the answer (checkout.md,
    /// item 24a).
    pub asked: Option<String>,
    /// The fields of the desk exception form, when the last checkout or renewal needs an
    /// exception (docs/specs/circulation/desk-exceptions.md, items 10 and 39).
    pub exception: Option<ExceptionFields>,
    /// The operation the exception form posts: `except` lends, `renew-except` renews and
    /// `undo` undoes a checkout.
    pub exception_op: &'static str,
    /// The minimal record offered when nothing has the code read
    /// (docs/specs/circulation/desk-record.md, item 18).
    pub desk_record: Option<crate::DeskRecordOffer>,
    /// Whether the focus goes to the exception's reason; the barcode field keeps it when
    /// the refusal stops one reading of a sequence.
    pub exception_focus: bool,
    /// The on-site box and whether it is ticked; `None` when the library does not lend on
    /// site (docs/specs/circulation/checkout.md, item 19).
    pub on_site: Option<bool>,
    /// The box that marks the loan to renew itself.
    pub automatic_renewal: AutomaticRenewalBox,
    /// Whether the box takes words too, because the library looks in the catalog for a code
    /// no Item has (docs/specs/circulation/desk-search.md, item 7).
    pub takes_words: bool,
    /// What the catalog has for the code of the last checkout, which no Item has.
    pub found: Option<DeskFound>,
}

/// What the catalog has for a text typed in the barcode box
/// (docs/specs/circulation/desk-search.md).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeskFound {
    /// What was found, or that nothing was.
    pub title: String,
    /// How much of what matches the list shows, when it is not all.
    pub cut: Option<String>,
    /// The catalog with the same words, when it has more than the list.
    pub catalog: Option<String>,
    /// The Items to lend.
    pub items: Vec<DeskFoundItem>,
}

/// An Item of that list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeskFoundItem {
    /// The record's title.
    pub title: String,
    /// The record's first contributor.
    pub author: Option<String>,
    /// Its barcode.
    pub barcode: String,
    /// Call number, inventory number and branch, as one line.
    pub facts: String,
    /// What keeps it from being on the shelf.
    pub state: Option<String>,
    /// The button's whole name, for who does not see the line.
    pub lend: String,
}

/// A checkout of the service in progress.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LentNowRow {
    /// The title of the Item's Instance.
    pub title: String,
    /// Its barcode.
    pub barcode: String,
    /// When it is due.
    pub due: String,
    /// Whether the checkout may still be undone.
    pub undo: bool,
}

/// The box that marks a loan to renew itself, on the checkout form
/// (docs/specs/circulation/automatic-renewal.md, item 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutomaticRenewalBox {
    /// The library does not let the desk choose.
    Hidden,
    /// The patron turned automatic renewal off, so the mark would do nothing.
    TurnedOff,
    /// The desk may tick it; whether it is ticked.
    Offered(bool),
}

/// Loans shown as cards with a cord; the Loans section lists the rest (interface §24.3,
/// item 6).
const LOAN_CARDS: usize = 12;

/// The loans shown as cards: the most urgent, and the one just lent wherever it falls,
/// since its cord is drawn.
fn loan_cards(loans: &[LoanLine]) -> Vec<&LoanLine> {
    loans
        .iter()
        .enumerate()
        .filter(|(at, loan)| *at < LOAN_CARDS || loan.new)
        .map(|(_, loan)| loan)
        .collect()
}

impl StaffPatron<'_> {
    fn cards(&self) -> Vec<&LoanLine> {
        loan_cards(&self.loans)
    }

    /// Whether the focus starts in the barcode box: not when another field waits for a
    /// correction or a reason.
    fn starts_at_barcode(&self) -> bool {
        (self.exception.is_none() || !self.exception_focus)
            && self.hold_exception.is_none()
            && !self.message_refused()
            && !self.desk_record.as_ref().is_some_and(|offer| offer.open)
    }

    /// Whether a message was refused, so the focus goes to its text and not to the barcode.
    fn message_refused(&self) -> bool {
        self.messages
            .as_ref()
            .is_some_and(|messages| messages.draft.open)
    }
}

/// The form that places a hold against the rules through a desk exception
/// (docs/specs/circulation/desk-exceptions.md, item 37).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HoldExceptionForm {
    /// What was asked of the hold, field by field, to ask it again.
    pub kept: Vec<(String, String)>,
    /// The fields of the exception.
    pub fields: ExceptionFields,
}

/// The fields of a desk exception, with what was typed before a refusal
/// (docs/specs/circulation/desk-exceptions.md, items 10, 12 and 39).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExceptionFields {
    /// The reasons the library offers, by id and name.
    pub reasons: Vec<(i64, String)>,
    /// The id of the reason picked; zero when none was.
    pub chosen: i64,
    /// The note.
    pub note: String,
    /// The login of who authorizes it, asked with their password when the account that
    /// operates may not open an exception.
    pub authorizer: Option<String>,
    /// The institution's sign-ins where that person proves who they are instead: the name, and
    /// where each begins (docs/specs/operations/institutional-login.md, item 38).
    pub authorizer_ways: Vec<(String, String)>,
    /// The login of who already did, for the next exception.
    pub authorized: Option<String>,
}

/// The list of codes of the patron's record (docs/specs/catalog/barcode-scan.md, items 21
/// to 26).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CodeList {
    /// What each code did, in the list's order.
    pub listed: Vec<ListedCode>,
    /// The list as kept in its field.
    pub text: String,
    /// The most codes a list may have.
    pub limit: usize,
}

impl CodeList {
    /// A list that was not lent, kept in its field.
    #[must_use]
    pub fn kept(text: String) -> Self {
        Self {
            text,
            ..Self::default()
        }
    }

    /// The limit as the texts take it.
    fn limit(&self) -> u64 {
        u64::try_from(self.limit).unwrap_or(u64::MAX)
    }
}

/// One code of a list, with what happened to it and the action its refusal waits for
/// (docs/specs/catalog/barcode-scan.md, item 24).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedCode {
    /// What the reading did.
    pub line: crate::ReadingLine,
    /// The Fluent key of the button that lends this code alone.
    pub action: Option<&'static str>,
}

/// The top of the patron's card: who they are and how they stand (interface §24.2).
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is one independent thing the card says or offers"
)]
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PatronHeader {
    /// Up to two initials, for the round badge.
    pub initials: String,
    /// The name, first name first.
    pub display_name: String,
    /// Library card number.
    pub cardnumber: String,
    /// Name of the category.
    pub category: String,
    /// Name of the home branch.
    pub branch: String,
    /// Last day of the enrolment, as shown.
    pub expires: Option<String>,
    /// How the patron stands, each with its tone and icon.
    pub status: Vec<StatusChip>,
    /// Contact rows: Fluent key of the label and the value as shown.
    pub contact: Vec<(&'static str, String)>,
    /// Library use rows.
    pub usage: Vec<(&'static str, String)>,
    /// Identification rows; the CPF masked unless the staff asked for it.
    pub identity: Vec<(&'static str, String)>,
    /// The library hides the contacts, so "Show contacts" is offered (patrons.md, item 8a).
    pub contacts_hidden: bool,
    /// The CPF is masked, so "Show CPF" is offered (interface §18.4).
    pub cpf_hidden: bool,
    /// The values of the additional fields, a list value by its label
    /// (docs/specs/circulation/patron-attributes.md, item 12).
    pub extra: Vec<ExtraValueLine>,
    /// How many of the fields with a value are for another category.
    pub extra_of_other_category: u64,
    /// Who answers for the patron (docs/specs/circulation/guarantors.md, item 6).
    pub guarantors: Vec<GuarantorRow>,
    /// Whom the patron answers for.
    pub guarantees: Vec<GuarantorRow>,
    /// Whether the category requires a guarantor and there is none (item 5).
    pub guarantor_missing: bool,
    /// Whether a new patron may be registered with this one as guarantor.
    pub may_have_dependents: bool,
}

/// One guarantor or guarantee on the patron's page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuarantorRow {
    /// Their page, for a patron.
    pub link: Option<String>,
    /// Their name.
    pub name: String,
    /// The relationship; may be empty.
    pub relationship: String,
}

/// One mark of how the patron stands, never colour alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusChip {
    /// `late`, `soon` or `ok`.
    pub tone: &'static str,
    /// Icon in the sprite.
    pub icon: &'static str,
    /// What it says.
    pub text: String,
}

/// What the record says of the books the patron says they already returned.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PatronClaims {
    /// How many claims, when any.
    pub total: Option<String>,
    /// The warning of a patron with more claims than the library's number.
    pub warning: Option<String>,
}

/// One loan on the patron's side of the wall.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a mark of its own on the loan's card, read by the template"
)]
pub struct LoanLine {
    /// The Item's barcode.
    pub barcode: String,
    /// The Instance's title.
    pub title: String,
    /// The Item, for the crossing to the catalogue (interface §24.4).
    pub item: i64,
    /// The catalogue's page of the Item: its barcode in the search, nothing of the patron.
    pub catalog_url: String,
    /// The due date as shown, with its urgency (interface §24.3).
    pub due: String,
    /// `late`, `soon` or `ok`: the colour of the card and its cord.
    pub urgency: &'static str,
    /// The Item's call number and the branch holding it, as shown.
    pub place: String,
    /// The renewals done, as shown, when there were some.
    pub renewals: Option<String>,
    /// How many renewals are left, as shown.
    pub renewals_left: String,
    /// That somebody asked for it to be returned sooner, with the due date it had, as shown.
    pub recalled: Option<String>,
    /// The automatic renewal, as shown, while it is on.
    pub auto_renewal: Option<String>,
    /// How many days it is overdue, as shown, from the first whole day.
    pub late_days: Option<String>,
    /// Whether another patron's hold stops its renewal, so its cord is dashed.
    pub held: bool,
    /// Whether it is an on-site loan, so its cord is dotted.
    pub on_site: bool,
    /// Whether it was just lent, so its cord is drawn.
    pub new: bool,
    /// Whether the patron says it was already returned, and the claim is open
    /// (docs/specs/circulation/return-claims.md, item 25).
    pub claimed: bool,
    /// "Made without the server, sent on …", when it was
    /// (docs/specs/circulation/offline.md, item 34).
    pub offline: Option<String>,
}

/// A line of the patron's account as shown.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is an action the line takes or not, read by the template on its own"
)]
pub struct AccountRow {
    /// The line's id, for the payment form.
    pub id: i64,
    /// The day it was made.
    pub day: String,
    /// What it is, with the Item's barcode.
    pub description: String,
    /// Why the staff posted it by hand, when they did (account.md, item 39).
    pub reason: Option<String>,
    /// The amount, negative for a credit.
    pub amount: String,
    /// What is left of it.
    pub outstanding: String,
    /// Whether it still owes, so it can be chosen for a payment.
    pub payable: bool,
    /// Whether it is a charge that may be discounted (account.md, item 45).
    pub discountable: bool,
    /// Whether it is a charge with something to give back (account.md, item 47).
    pub refundable: bool,
    /// Whether it is a credit that may be voided (account.md, item 32).
    pub voidable: bool,
    /// Whether voiding it asks first if the patron got the money (account.md, item 48a).
    pub asks_if_handed: bool,
    /// What was given back already of the charges this credit paid, which voiding it asks
    /// about first (account.md, item 32a).
    pub given_back: Option<String>,
    /// Whether it is a credit, which has a receipt (receipts.md, item 6).
    pub receipt: bool,
    /// The number its receipt was given, when it has one of its own (receipts.md, item 7).
    pub receipt_number: Option<String>,
}

/// One line of the patron's situation as shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SituationRow {
    /// Which operation the line stops or conditions, and how.
    pub operation: String,
    /// `refused` for a line that stops the operation, `warn` for the others.
    pub tone: &'static str,
    /// What holds, with its value.
    pub fact: String,
    /// Where the value comes from, shown under "Why?".
    pub source: String,
    /// What resolves it, shown under "Why?".
    pub next: String,
    /// The action the record offers for it.
    pub action: SituationAction,
}

/// The warnings of a record that stop nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PatronWarnings {
    /// The text of the button that renews the enrolment, with its fee
    /// (docs/specs/circulation/enrolment-fee.md, item 11).
    pub renew: String,
    /// The enrolment is about to end (docs/specs/circulation/expiry-notices.md, item 12).
    pub ending: Option<EnrolmentEnding>,
    /// The age is not one of the category's (docs/specs/circulation/category-ages.md, item 9).
    pub ages: Option<crate::OutsideAgesLine>,
}

/// The warning that the enrolment is about to end
/// (docs/specs/circulation/expiry-notices.md, item 12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnrolmentEnding {
    /// The last day, and what it does to new loans.
    pub text: String,
    /// Whether the operator may renew the enrolment.
    pub renew: bool,
}

/// The action a line of the situation offers on the record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SituationAction {
    /// None: the next step says what to do.
    None,
    /// Lift each restriction that holds today.
    Lift(Vec<RestrictionRow>),
    /// Renew the enrolment, for who manages patrons.
    RenewEnrolment,
    /// Go to the account to receive a payment, for who takes payments.
    Pay,
}

/// The due date chosen at the desk, in its field.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChosenDueField {
    /// The date in force, as the field posts it; empty for the loan period.
    pub day: String,
    /// Whether it stays for the next readings of the service.
    pub keep: bool,
}

/// One restriction of the patron, with the way to lift it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestrictionRow {
    /// How it is lifted.
    pub lift: RestrictionLift,
    /// Until when it holds.
    pub text: String,
    /// The type, the reason, who placed it and when, of one the staff placed; since when,
    /// why and by which rule, of one a rule made.
    pub detail: Option<String>,
}

/// How a restriction is lifted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestrictionLift {
    /// One a rule made: at once, by its kind (docs/specs/circulation/suspension.md, item 12).
    Kind(&'static str),
    /// One the staff placed: with a reason, on the page of the restrictions (item 22).
    Placed(i64),
    /// The one of a closing: by reversing it, on the page of the statements
    /// (docs/specs/circulation/discharge.md, item 14).
    Reversal(i64),
}

/// The restrictions of a patron: the ones that hold, and the form that places one
/// (docs/specs/circulation/suspension.md, item 22).
#[derive(Template)]
#[template(path = "staff_patron_restrictions.html")]
pub struct StaffPatronRestrictions<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The patron's id.
    pub id: i64,
    /// The patron's name.
    pub name: String,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// The restrictions that hold today.
    pub restrictions: Vec<RestrictionRow>,
    /// The restriction whose lifting was refused, with the reason typed for it.
    pub lifting: Option<(i64, String)>,
    /// The library's types: id and name.
    pub types: Vec<(i64, String)>,
    /// Whether the operator keeps the register of types.
    pub keeps_types: bool,
    /// What was typed in a form that was refused.
    pub typed: RestrictionTyped,
    /// The first day a restriction may end: tomorrow.
    pub first_end: String,
}

/// The form of a new restriction, as typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RestrictionTyped {
    /// The chosen type.
    pub kind: Option<i64>,
    /// The reason, for the staff.
    pub reason: String,
    /// The day it ends, as the browser sends it.
    pub until: String,
    /// The text for the patron.
    pub patron_text: String,
    /// The form's sending, so that the same one sent twice restricts once.
    pub send: String,
}

/// The request to another library a charge is about
/// (docs/specs/circulation/interlibrary-loan.md, item 81).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryAbout {
    /// Its number.
    pub request: i64,
    /// What the form says of it.
    pub text: String,
    /// Its page.
    pub url: String,
    /// That it was charged already.
    pub already: Option<String>,
}

/// The form of a manual charge or a manual credit (docs/specs/circulation/account.md, items
/// 38 to 42).
#[derive(Template)]
#[template(path = "staff_manual_entry.html")]
pub struct StaffManualEntry<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The name of this sending of the form (account.md, item 37).
    pub send: String,
    /// The patron's id.
    pub id: i64,
    /// The patron's name.
    pub name: String,
    /// Whether it is a credit; otherwise a charge.
    pub credit: bool,
    /// The request to another library it is about.
    pub about: Option<EntryAbout>,
    /// Why the last sending was refused.
    pub notices: Vec<Notice>,
    /// The branches; the selected one is where the entry is posted.
    pub desks: Vec<DeskOption>,
    /// What was typed in a form that was refused.
    pub typed: EntryTyped,
}

/// The form of a discount on a charge or of a refund of it (docs/specs/circulation/account.md,
/// items 45 to 49).
#[derive(Template)]
#[template(path = "staff_charge_reduction.html")]
pub struct StaffChargeReduction<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The name of this sending of the form (account.md, item 37).
    pub send: String,
    /// The patron's id.
    pub id: i64,
    /// The charge.
    pub line: i64,
    /// The patron's name.
    pub name: String,
    /// Whether it is a refund; otherwise a discount.
    pub refund: bool,
    /// The charge as the account shows it: one row.
    pub charge: Vec<AccountRow>,
    /// The most it may be; `None` when there is nothing to discount or give back.
    pub most: Option<String>,
    /// Why the last sending was refused.
    pub notices: Vec<Notice>,
    /// The branches; the selected one is where it is posted.
    pub desks: Vec<DeskOption>,
    /// What the fields start with.
    pub typed: ReductionTyped,
    /// The methods a refund may be handed back in, by id and name.
    pub payment_methods: Vec<(i64, String)>,
    /// The cash registers it may come out of.
    pub cash: CashChoice,
    /// Whether the form came back refused, so leaving it asks first.
    pub warns: bool,
}

/// The form of a discount or a refund, as typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReductionTyped {
    /// The amount.
    pub amount: String,
    /// The reason.
    pub reason: String,
    /// Whether a refund stays as credit; otherwise the patron takes it away.
    pub credit: bool,
    /// The method it is handed back in.
    pub method: Option<i64>,
}

/// The form of a manual charge or credit, as typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EntryTyped {
    /// The amount.
    pub amount: String,
    /// The reason.
    pub reason: String,
    /// The barcode of the Item it is about.
    pub barcode: String,
}

/// The register of restriction types (docs/specs/circulation/suspension.md, item 24).
#[derive(Template)]
#[template(path = "staff_restriction_types.html")]
pub struct StaffRestrictionTypes<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// How many types there are, in words.
    pub total: String,
    /// The types: id and name.
    pub types: Vec<(i64, String)>,
}

/// The register of the methods payments are received in (docs/specs/circulation/account.md,
/// item 50).
#[derive(Template)]
#[template(path = "staff_patron_payment_methods.html")]
pub struct StaffPatronPaymentMethods<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// How many methods there are, in words.
    pub total: String,
    /// The methods.
    pub methods: Vec<PaymentMethodRow>,
    /// Whether the library has cash registers, so each method says whether it goes into the
    /// drawer (docs/specs/circulation/cash-register.md, item 16).
    pub cash: bool,
}

/// A method payments are received in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaymentMethodRow {
    /// Its id.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// Whether it goes into the drawer.
    pub is_cash: bool,
}

/// One of the patron's holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldRow {
    /// The hold's id, for cancelling it.
    pub id: i64,
    /// The Instance's title.
    pub title: String,
    /// The Item's barcode, for an Item hold.
    pub barcode: Option<String>,
    /// The pickup branch's name.
    pub pickup: String,
    /// The day it was placed, as shown.
    pub day: String,
    /// Its place in the queue, or that it waits or is in transit.
    pub status: String,
    /// The slip to print, for a hold with an Item set aside (docs/specs/circulation/
    /// holds.md, item 50).
    pub slip: Option<String>,
    /// Its note, when it has one (docs/specs/circulation/holds.md, item 7a).
    pub note: Option<String>,
    /// The queue of the title, for a hold in it (docs/specs/circulation/holds.md, item 60).
    pub queue: Option<String>,
    /// From when it counts and until when it stays in the queue, when it has such days.
    pub days: Option<String>,
    /// The request for any edition it is part of, as shown, while the desk may take this
    /// edition out (docs/specs/circulation/any-edition.md, item 22).
    pub request: Option<String>,
    /// What the desk may do with its suspension.
    pub suspension: HoldSuspensionAction,
}

/// The suspension button a hold shows (docs/specs/circulation/holds.md, item 19).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldSuspensionAction {
    /// Set aside: it cannot be suspended.
    None,
    /// Queued: it may be suspended, until a day or not.
    Suspend,
    /// Suspended: it may be resumed.
    Resume,
}

/// The button that sets a checked-in Item aside for the hold it answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AsideForm {
    /// The hold.
    pub hold: i64,
    /// The Item's barcode.
    pub barcode: String,
    /// The desk's branch.
    pub desk: i64,
    /// The return date the desk works with, as form fields: the desk goes on with it.
    pub carried: Vec<(&'static str, String)>,
}

/// The button that returns an Item once the desk looked at its parts
/// (docs/specs/circulation/check-in.md, item 34).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartsForm {
    /// The Item's barcode.
    pub barcode: String,
    /// The desk's branch.
    pub desk: i64,
    /// The return date the desk works with, as form fields.
    pub carried: Vec<(&'static str, String)>,
}

/// The button that sends a returned Item to its branch, where the library has the desk say
/// when (docs/specs/circulation/check-in.md, item 8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendForm {
    /// The Item's barcode.
    pub barcode: String,
    /// The desk's branch.
    pub desk: i64,
    /// Where the Item goes.
    pub to: i64,
}

/// A branch the desk may be at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeskOption {
    /// Branch id.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// Whether the desk is there.
    pub selected: bool,
}

/// A message about a circulation action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// Whether the action was refused or needs attention.
    pub refused: bool,
    /// The text, already formatted.
    pub text: String,
}

/// The checkin desk: return by scanning (interface §18.3).
#[derive(Template)]
#[template(path = "staff_checkin.html")]
pub struct StaffCheckin<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The branches the desk may be at, and the one it is at.
    pub desks: Vec<DeskOption>,
    /// What the last reading did.
    pub line: Option<crate::ReadingLine>,
    /// Barcode to prefill, when the staff header sent one (interface §22 item 2).
    pub barcode: &'a str,
    /// Whether the links to the Item status and transfer pages show: they are the back
    /// office of circulation (docs/specs/operations/staff-profiles.md, item 41).
    pub back_office: bool,
    /// The return date the desk works with; absent without a branch to return at.
    pub returns: Option<crate::ReturnWhen>,
}

/// The renewal desk: renew by scanning (docs/specs/circulation/renewal.md, items 10 to 14).
#[derive(Template)]
#[template(path = "staff_renewal.html")]
pub struct StaffRenewal<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// What the last reading did.
    pub notices: Vec<Notice>,
    /// The status page of an Item that is not on loan, which the desk links to.
    pub look_up: Option<String>,
    /// Barcode to prefill, when the staff header sent one (interface §22 item 2).
    pub barcode: &'a str,
}

/// The patron categories.
#[derive(Template)]
#[template(path = "staff_patron_categories.html")]
pub struct StaffPatronCategories<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// Every category, by name.
    pub categories: Vec<CategoryLine>,
    /// The library's relationships, one per line (docs/specs/circulation/guarantors.md).
    pub relationships: String,
    /// The mark of the relationships as the page shows them, so that a later change of someone
    /// else is not undone.
    pub relationships_read: String,
    /// Whether the last change was stored.
    pub saved: bool,
    /// Message key of why the last change was refused.
    pub refused: Option<&'static str>,
}

/// One category as its form shows it.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is one box of the category that staff tick on its own"
)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CategoryLine {
    /// Category id.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// Whether `elzevir.toml` names it, so the file changes with the name.
    pub in_the_file: bool,
    /// Months of enrolment, empty for a fixed date.
    pub months: String,
    /// Fixed expiry date (`YYYY-MM-DD`), empty for months.
    pub until: String,
    /// How many patrons it has, as a sentence.
    pub patrons: String,
    /// `never`, `allowed` or `required`: whether its patrons have guarantors.
    pub guarantee: &'static str,
    /// Whether its patrons may be guarantors.
    pub may_guarantee: bool,
    /// Whether every patron is told that the enrolment is about to end.
    pub expiry_notice: bool,
    /// Whether the long overdue run leaves its patrons alone.
    pub long_overdue_spared: bool,
    /// Whether its patrons may pick a hold up where the title is on the shelf.
    pub shelf_pickup_allowed: bool,
    /// Whether new patrons who enrol themselves on the OPAC wait here.
    pub registration_waits: bool,
    /// Whether its patrons suggest purchases on the OPAC.
    pub may_suggest: bool,
    /// Whether its patrons send works to the repository; `None` while the library takes none.
    pub sends_works: Option<bool>,
    /// What its patrons' guarantees may owe (`12,50`), empty for no limit.
    pub guarantees_limit: String,
    /// What its patrons' families may owe (`12,50`), empty for no limit.
    pub family_limit: String,
    /// The enrolment fee, when it has one (docs/specs/circulation/enrolment-fee.md, item 14).
    pub fee: Option<String>,
    /// The address of its circulation rules, for who may change them.
    pub rules: Option<String>,
    /// The mark of the category as read, which the form sends back.
    pub read: String,
}

/// The formats of a text that an additional field may ask for, by the name posted
/// (docs/specs/circulation/patron-attributes.md, item 21).
const TEXT_FORMATS: [&str; 7] = [
    "text",
    "digits",
    "letters-digits",
    "email",
    "cpf",
    "postal-code",
    "phone",
];

/// What the values of a field have to be, as its form shows it; each empty for no limit.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FieldFormatForm {
    /// The format of a text, by the name posted.
    pub name: &'static str,
    /// The fewest characters.
    pub shortest: String,
    /// The most characters.
    pub longest: String,
    /// The first day of a date.
    pub earliest: String,
    /// The last day of a date.
    pub latest: String,
}

impl StaffPatronFields<'_> {
    fn format_name(&self, name: &str) -> String {
        self.t.get(&format!("patron-field-format-name-{name}"))
    }
}

/// The additional patron fields (docs/specs/circulation/patron-attributes.md, item 3).
#[derive(Template)]
#[template(path = "staff_patron_fields.html")]
pub struct StaffPatronFields<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// Every field, by name.
    pub fields: Vec<PatronFieldForm>,
    /// Every category, id and name, by name.
    pub categories: Vec<(i64, String)>,
    /// Whether who is at the page may see sensitive data, and so take the mark away.
    pub may_uncover: bool,
    /// Whether the last change was stored.
    pub saved: bool,
    /// Why the last change was refused, as shown.
    pub refused: Option<String>,
}

/// One field as its form shows it.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a separate setting of the field (Koha keeps them as separate columns too)"
)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatronFieldForm {
    /// Field id.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// `text`, `date` or `list`.
    pub kind: &'static str,
    /// What its values have to be.
    pub format: FieldFormatForm,
    /// What the library needs it for, when it is sensitive data.
    pub purpose: Option<String>,
    /// How many patrons hold a value outside it, as shown; none when none does.
    pub outside: Option<String>,
    /// Its options, id and label, in order.
    pub options: Vec<(i64, String)>,
    /// Whether a patron can hold more than one value.
    pub repeatable: bool,
    /// Whether two patrons can share a value.
    pub unique: bool,
    /// Whether the staff form asks for a value.
    pub required: bool,
    /// The categories it applies to; none for every patron.
    pub categories: Vec<i64>,
    /// Whether the patron sees it on the OPAC.
    pub opac_shown: bool,
    /// Whether the patron search finds patrons by it.
    pub searchable: bool,
    /// Whether card designs may print it.
    pub printed_on_cards: bool,
    /// How many patrons hold a value, as a sentence.
    pub patrons: String,
}

/// The form that enrols or edits a patron.
#[derive(Template)]
#[template(path = "staff_patron_form.html")]
pub struct StaffPatronForm<'a> {
    /// The fields in the sections of the library's template, without the folded ones
    /// (docs/specs/circulation/patron-form.md, items 15 to 18).
    pub sections: Vec<DeskSection>,
    /// The folded fields, in the template's order.
    pub folded_fields: Vec<DeskField>,
    /// How many of them hold something, for the heading of "More fields" (item 12).
    pub folded_filled: u64,
    /// Whether the form starts with the category, which says what it asks (item 27).
    pub category_first: bool,
    /// What was typed in fields this form does not show: name and value (item 28).
    pub carried: Vec<(String, String)>,
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// Where the form posts.
    pub action: String,
    /// Fluent key of the title.
    pub title: &'static str,
    /// Version of the patron read, 0 for a new one.
    pub row_version: i64,
    /// The values in the fields.
    pub values: PatronFormValues,
    /// Branches to choose from: id and name.
    pub branches: Vec<(i64, String)>,
    /// Categories to choose from: id and name.
    pub categories: Vec<(i64, String)>,
    /// Whether the last change was stored.
    pub saved: bool,
    /// Message key of why the last change was refused.
    pub refused: Option<&'static str>,
    /// The OPAC password part, when editing a patron.
    pub password: Option<PasswordSection>,
    /// The anonymization part, on the edit form.
    pub anonymize: Option<AnonymizeSection>,
    /// The notices before and on the due date, on the edit form.
    pub due_notices: Option<crate::DueNoticesSection>,
    /// Message key of what the last action did, besides saving (a category created).
    pub notice: Option<&'static str>,
    /// The first category, created in place, when a new patron's form finds none
    /// (docs/specs/circulation/patrons.md, item 18b).
    pub first_category: Option<FirstCategoryView>,
    /// The patrons on file who may be the person typed (patrons.md, item 18c).
    pub duplicates: Option<DuplicatesView>,
    /// The guarantor the new patron comes with (guarantors.md, items 16 to 18).
    pub dependent: Option<DependentView>,
    /// What a change of category asks before saving (patrons.md, item 59).
    pub category_move: Option<CategoryMoveView>,
}

/// The questions a change of category leaves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CategoryMoveView {
    /// The new category, which the answer names.
    pub category: i64,
    /// Its name.
    pub name: String,
    /// Whether the box of the end of the enrolment is ticked, and its text with the date.
    pub expiry: Option<(bool, String)>,
    /// Whether the box of the notices is ticked.
    pub notices: Option<bool>,
    /// The fields that hold something and that the form of the category leaves out, and
    /// whether "Erase" is marked (docs/specs/circulation/patron-form.md, item 29).
    pub left: Option<(String, bool)>,
}

/// Who answers for the new patron of the form.
pub struct DependentView {
    /// The guarantor.
    pub guarantor: i64,
    /// First name and surname.
    pub name: String,
    /// Where their name leads.
    pub url: String,
    /// The library's relationships; none hides the choice.
    pub relationships: Vec<String>,
    /// The one chosen.
    pub relationship: String,
}

/// How the library's patron form takes a field (docs/specs/circulation/patron-form.md).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FieldRule {
    /// Shown, and may stay empty.
    #[default]
    Optional,
    /// Shown, and must be filled in.
    Required,
    /// Shown under "More fields", and may stay empty.
    Folded,
    /// Left out.
    Hidden,
}

impl FieldRule {
    /// Whether the form shows the field.
    #[must_use]
    pub const fn shown(&self) -> bool {
        !matches!(self, Self::Hidden)
    }

    /// Whether the field must be filled in.
    #[must_use]
    pub const fn required(&self) -> bool {
        matches!(self, Self::Required)
    }

    /// Whether the desk form keeps the field under "More fields".
    #[must_use]
    pub const fn folded(&self) -> bool {
        matches!(self, Self::Folded)
    }
}

/// How the library's patron form takes each field it may require or leave out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PatronFormRules {
    /// First name.
    pub first_name: FieldRule,
    /// The name the person uses in place of the first name.
    pub preferred_name: FieldRule,
    /// The ID number (CPF).
    pub cpf: FieldRule,
    /// The number another institution gave the person.
    pub external_id: FieldRule,
    /// Date of birth.
    pub date_of_birth: FieldRule,
    /// E-mail address.
    pub email: FieldRule,
    /// The second e-mail address.
    pub second_email: FieldRule,
    /// Phone number.
    pub phone: FieldRule,
    /// Postal address.
    pub address: FieldRule,
    /// Note only the staff sees.
    pub staff_note: FieldRule,
}

/// The first patron category as typed on the new patron's form (patrons.md, item 18b).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FirstCategoryView {
    /// Its name.
    pub name: String,
    /// Its enrolment months.
    pub months: String,
}

/// The possible duplicates of the person typed (patrons.md, item 18c).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicatesView {
    /// How many there are, and how many are listed, in one sentence.
    pub summary: String,
    /// The patrons listed.
    pub rows: Vec<DuplicateRow>,
}

/// A patron on file who may be the person typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateRow {
    /// Surname, then given name.
    pub name: String,
    /// Card number.
    pub cardnumber: String,
    /// Date of birth as shown, or an empty text.
    pub born: String,
    /// Where the existing patron opens.
    pub url: String,
}

/// The OPAC password part of the patron form (docs/specs/opac/patron-account.md, item 2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasswordSection {
    /// The patron.
    pub patron: i64,
    /// The institution's sign-ins they enter by, besides
    /// (docs/specs/operations/institutional-login.md, item 30).
    pub ways: Vec<crate::PatronWay>,
    /// Where its form posts.
    pub action: String,
    /// Whether the patron has a password.
    pub has_password: bool,
    /// Whether the patron has to choose another one at the first sign-in (item 90); the form
    /// fills it from the choice in force.
    pub first_only: bool,
    /// Message key of what the last change did.
    pub notice: Option<&'static str>,
    /// Message key of why the last password was refused.
    pub error: Option<&'static str>,
}

/// The privacy part of the patron form: the copy of the patron's data and the
/// anonymization (docs/specs/circulation/lgpd.md, items 6 and 11).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnonymizeSection {
    /// Where the export form posts; none without the privacy permission
    /// (docs/specs/operations/staff-profiles.md, item 43b).
    pub export: Option<String>,
    /// Where the anonymization form posts; none without the permission to anonymize.
    pub action: Option<String>,
    /// Message key of why the last anonymization was refused.
    pub refused: Option<&'static str>,
    /// Whom the patron answers for, which anonymizing undoes; read with the page.
    pub guarantees: Option<String>,
    /// The deletion of a record made by mistake; none without the permission to anonymize.
    pub delete: Option<DeleteSection>,
}

/// Deleting a record made by mistake (docs/specs/circulation/lgpd.md, item 46).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteSection {
    /// The patron's number.
    pub patron: i64,
    /// Message keys of each kind of movement the record has; with one there is no button.
    pub movement: Vec<&'static str>,
    /// Message key of why the last deletion was refused.
    pub refused: Option<&'static str>,
}

/// The texts of the patron form, as typed or as stored.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PatronFormValues {
    /// Library card number.
    pub cardnumber: String,
    /// Surname.
    pub surname: String,
    /// First name.
    pub first_name: String,
    /// The name the person uses in place of the first name.
    pub preferred_name: String,
    /// CPF, whole: only this form shows it.
    pub cpf: String,
    /// The number another institution gave the person.
    pub external_id: String,
    /// Date of birth, `YYYY-MM-DD`.
    pub date_of_birth: String,
    /// E-mail address.
    pub email: String,
    /// The second e-mail address.
    pub second_email: String,
    /// Phone number.
    pub phone: String,
    /// Mobile number, as typed or stored with `+`.
    pub mobile_number: String,
    /// Postal address.
    pub address: String,
    /// Chosen branch id.
    pub branch: i64,
    /// Chosen category id.
    pub category: i64,
    /// Expiry date, `YYYY-MM-DD`; empty takes it from the category.
    pub expires: String,
    /// Internal note.
    pub staff_note: String,
    /// Whether the reading history is kept.
    pub history_kept: bool,
    /// The additional values: field id and value, as typed or stored (an option id for a
    /// list).
    pub extra: Vec<(i64, String)>,
    /// The fields of another category marked to lose their value, by id
    /// (docs/specs/circulation/patron-attributes.md, item 11a).
    pub erase: Vec<i64>,
    /// The additional field a refusal names, `0` for none.
    pub refused_field: i64,
}

/// Whether the form offers to erase the value of an additional field: only when the patron
/// holds it though the field is for another category, since it is kept otherwise
/// (docs/specs/circulation/patron-attributes.md, item 11a).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Erasing {
    /// The field applies to the patron, or they hold no value.
    NotOffered,
    /// It is kept unless the box is ticked.
    Offered,
    /// The box came ticked.
    Marked,
}

/// Whether the form shows what a patron has in a sensitive field
/// (docs/specs/circulation/patron-attributes.md, item 28).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cover {
    /// Nothing to cover.
    Open,
    /// There is a value, which the form does not show.
    Covered {
        /// Whether who is at the form may ask to see it.
        may_show: bool,
    },
    /// Somebody asked to see the value, which is in the form.
    Shown {
        /// Whether it was just now: the page opens in the field.
        now: bool,
    },
}

/// One additional field on the patron form (docs/specs/circulation/patron-attributes.md,
/// item 8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtraInput {
    /// Field id.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// `text`, `date` or `list`.
    pub kind: &'static str,
    /// What it takes, in words; none for a field that takes anything.
    pub format: Option<String>,
    /// Whether it asks for a value.
    pub required: bool,
    /// The names of the only categories it applies to, if it is limited.
    pub only_for: Option<String>,
    /// Options of a list: id, label and whether it is chosen.
    pub options: Vec<(i64, String, bool)>,
    /// Whether a list takes several options (shown as boxes to tick).
    pub several: bool,
    /// Boxes of a text or date field, filled with the values; one more, empty, when it
    /// repeats or has none.
    pub boxes: Vec<String>,
    /// Whether the form offers to erase it (item 11a).
    pub erasing: Erasing,
    /// What the library needs it for, when it is sensitive data (item 27).
    pub purpose: Option<String>,
    /// Whether what the patron has in it is covered (item 28).
    pub cover: Cover,
    /// Whether the last refusal names it.
    pub invalid: bool,
}

impl StaffPatronForm<'_> {
    /// Whether the form has a button that shows a covered value. Enter in a field presses the
    /// first button, which then must be the one that saves.
    fn shows_covered(&self) -> bool {
        let fields = self.sections.iter().flat_map(|section| &section.fields);
        fields
            .filter_map(|field| field.extra.as_ref())
            .any(|field| field.cover == Cover::Covered { may_show: true })
    }

    /// How many of the fields hold a value though they are for another category.
    fn kept(&self) -> u64 {
        let fields = self.sections.iter().flat_map(|section| &section.fields);
        fields
            .filter_map(|field| field.extra.as_ref())
            .map(|field| u64::from(field.erasing != Erasing::NotOffered))
            .sum()
    }
}

/// One value of an additional field on the patron's record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtraValueLine {
    /// The field's name.
    pub name: String,
    /// The value, as shown.
    pub value: String,
    /// The category the field is only for, when it is not the patron's.
    pub other_category: Option<String>,
}

/// A patron's ended holds (docs/specs/circulation/holds.md, item 25).
#[derive(Template)]
#[template(path = "staff_hold_history.html")]
pub struct StaffHoldHistory<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The patron's name.
    pub name: String,
    /// The patron's card number.
    pub cardnumber: String,
    /// The patron's record, to go back.
    pub record: String,
    /// The ended holds shown, the latest first.
    pub rows: Vec<HoldHistoryRow>,
    /// How many ended holds the patron has, when more than the rows shown.
    pub more_of: Option<u64>,
}

/// The reading history of a patron, for the staff (docs/specs/circulation/lgpd.md, item 55).
#[derive(Template)]
#[template(path = "staff_reading_history.html")]
pub struct StaffReadingHistory<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The patron's name.
    pub name: String,
    /// The patron's card number.
    pub cardnumber: String,
    /// The patron's record, to go back.
    pub record: String,
    /// The address of the page, where the search goes.
    pub address: String,
    /// How long each loan is kept, when the library set a period.
    pub retention: Option<String>,
    /// The search typed, shown again in its field.
    pub search: Option<String>,
    /// What there is to show.
    pub readings: StaffReadings,
}

/// What the staff read in place of a reading history, or the history.
pub enum StaffReadings {
    /// The library does not show reading histories to the staff.
    Closed,
    /// The patron keeps no reading history.
    NotKept,
    /// A page of the history the patron keeps.
    Kept(Box<StaffReadingsPage>),
}

/// A page of the reading history of a patron.
pub struct StaffReadingsPage {
    /// "N returned loans", or "N returned loans found" with a search.
    pub count: String,
    /// "Page 2 of 5".
    pub page_text: String,
    /// The orders offered, the current one marked.
    pub orders: Vec<crate::HistoryOrderLink>,
    /// The loans of the page.
    pub loans: Vec<StaffReadLoan>,
    /// The page before, if any.
    pub previous: Option<String>,
    /// The page after, if any.
    pub next: Option<String>,
}

/// One returned loan of the reading history.
pub struct StaffReadLoan {
    /// The title, or that it is no longer in the catalog.
    pub title: String,
    /// The main author, when the record names one.
    pub author: Option<String>,
    /// The day it was lent, as shown.
    pub issued: String,
    /// The day it came back, as shown.
    pub returned: String,
}

/// One ended hold, as shown.
pub struct HoldHistoryRow {
    /// The title.
    pub title: String,
    /// The Item's barcode, when the hold had one.
    pub barcode: Option<String>,
    /// The pickup branch.
    pub pickup: String,
    /// The day it was placed, as shown.
    pub placed: String,
    /// When it ended, as shown.
    pub ended: String,
    /// Message key of how it ended.
    pub ending_key: &'static str,
    /// The cancellation reason, as it was.
    pub reason: Option<String>,
}

/// The day's loan counts of a patron (docs/specs/circulation/loan-counts.md).
#[derive(Template)]
#[template(path = "staff_loan_counts.html")]
pub struct StaffLoanCounts<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The patron's name.
    pub name: String,
    /// The patron's card number.
    pub cardnumber: String,
    /// The History section of the patron's record, to go back.
    pub record: String,
    /// Whether the patron keeps a reading history, without which the loans already returned
    /// today are in no count.
    pub keeps_history: bool,
    /// The names of the fields that split the counts.
    pub columns: Vec<String>,
    /// One line for each combination of them.
    pub lines: Vec<LoanCountLine>,
    /// All of them together: before today, lent, returned and on loan now.
    pub total: [u64; 4],
}

impl StaffLoanCounts<'_> {
    /// Whether no loan was counted.
    fn is_empty(&self) -> bool {
        self.total.iter().all(|count| *count == 0)
    }
}

/// A line of the loan counts, as shown.
pub struct LoanCountLine {
    /// What the Items are, one name for each column.
    pub names: Vec<String>,
    /// How many loans: before today, lent, returned and on loan now.
    pub day: [u64; 4],
}

/// The checkout slip of a patron, to print (docs/specs/circulation/notices.md, items 38 to
/// 40).
#[derive(Template)]
#[template(path = "staff_checkout_slip.html")]
pub struct StaffCheckoutSlip<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Message key of the title: the slip or the quick slip.
    pub title_key: &'static str,
    /// The patron's name.
    pub name: String,
    /// The patron's card number.
    pub cardnumber: String,
    /// When it was printed, as shown.
    pub printed: String,
    /// The patron's record, to go back.
    pub record: String,
    /// Its parts.
    pub sections: Vec<SlipSection>,
}

/// One part of a slip, such as the overdue loans.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlipSection {
    /// Message key of its heading.
    pub heading_key: &'static str,
    /// Its loans.
    pub lines: Vec<SlipLine>,
}

/// One loan on a slip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlipLine {
    /// The title.
    pub title: String,
    /// The barcode.
    pub barcode: String,
    /// When it is due, as shown.
    pub due: String,
}

/// The form of a patron's guarantors (docs/specs/circulation/guarantors.md, items 3, 4
/// and 6).
#[derive(Template)]
#[template(path = "staff_patron_guarantors.html")]
pub struct StaffPatronGuarantors<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The patron's id.
    pub id: i64,
    /// The patron's name.
    pub name: String,
    /// One row per possible guarantor of the library: its index, card number and
    /// relationship, as stored or typed.
    pub rows: Vec<(usize, String, String)>,
    /// The guarantor outside the library: name and relationship.
    pub outside: (String, String),
    /// The library's relationships, with any a stored link keeps that left the list;
    /// empty when the library keeps none.
    pub relationships: Vec<String>,
    /// Whether the last change was stored.
    pub saved: bool,
    /// Message key of why the last change was refused.
    pub refused: Option<&'static str>,
    /// What the patron lets their guarantors see on the OPAC (item 13).
    pub view: crate::OpacGuarantorView,
    /// The mark of the guarantors as read, which their form sends back.
    pub read: String,
    /// The mark of `view` as read, which its form sends back.
    pub view_read: String,
}

/// The import of patrons from a Koha spreadsheet
/// (docs/specs/circulation/patron-sheet.md, item 15).
#[derive(Template)]
#[template(path = "staff_patron_sheet.html")]
pub struct StaffPatronSheet<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The choices of the form, as sent last.
    pub choices: &'a SheetChoices,
    /// What the last preview or import did.
    pub result: Option<SheetResult>,
    /// Message key of why the file could not be read.
    pub refused: Option<&'static str>,
}

/// The choices of the import form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetChoices {
    /// `cardnumber`, or the Koha code or name of a unique additional field.
    pub matchpoint: String,
    /// `COLUMN=VALUE` lines.
    pub defaults: String,
    /// Koha columns a matched patron keeps, separated by commas.
    pub preserve: String,
    /// `kept`, `enrolment`, `today` or `existing`.
    pub expiry: &'static str,
    /// Whether a matched patron is overwritten.
    pub overwrite: bool,
    /// Whether a matched patron's password is overwritten.
    pub overwrite_passwords: bool,
    /// Whether the file's additional fields replace only those it names.
    pub preserve_fields: bool,
}

impl Default for SheetChoices {
    fn default() -> Self {
        Self {
            matchpoint: "cardnumber".to_owned(),
            defaults: String::new(),
            preserve: String::new(),
            expiry: "kept",
            overwrite: false,
            overwrite_passwords: false,
            preserve_fields: false,
        }
    }
}

/// What a preview or an import did: totals and lines by number, never a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetResult {
    /// Whether it was written.
    pub written: bool,
    /// New patrons.
    pub imported: usize,
    /// Patrons overwritten.
    pub overwritten: usize,
    /// Lines that matched a patron left as it was.
    pub already: usize,
    /// Lines refused.
    pub invalid: usize,
    /// Restrictions added.
    pub restrictions: usize,
    /// Refused lines and guarantors left out, by number.
    pub lines: Vec<SheetLineView>,
    /// Columns not kept, with how many lines had them filled.
    pub not_kept: Vec<(String, usize)>,
}

/// One line of the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetLineView {
    /// Its number in the file.
    pub number: u64,
    /// Koha's key of what happened.
    pub key: &'static str,
    /// The column it names.
    pub column: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loan(item: i64, new: bool) -> LoanLine {
        LoanLine {
            offline: None,
            barcode: item.to_string(),
            title: String::new(),
            item,
            catalog_url: String::new(),
            due: String::new(),
            urgency: "ok",
            place: String::new(),
            renewals: None,
            renewals_left: String::new(),
            recalled: None,
            auto_renewal: None,
            late_days: None,
            held: false,
            on_site: false,
            new,
            claimed: false,
        }
    }

    #[test]
    fn twelve_loans_have_cards_and_so_does_the_one_just_lent() {
        let items = |loans: &[LoanLine]| -> Vec<i64> {
            loan_cards(loans).iter().map(|loan| loan.item).collect()
        };
        let few: Vec<LoanLine> = (1..=12).map(|item| loan(item, false)).collect();
        assert_eq!(items(&few).len(), 12);
        let many: Vec<LoanLine> = (1..=300).map(|item| loan(item, item == 200)).collect();
        let shown: Vec<i64> = (1..=12).chain([200]).collect();
        assert_eq!(items(&many), shown);
        let known: Vec<LoanLine> = (1..=13).map(|item| loan(item, item == 3)).collect();
        assert_eq!(items(&known), (1..=12).collect::<Vec<i64>>());
    }
}
