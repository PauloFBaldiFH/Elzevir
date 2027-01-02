// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron's side of the OPAC: the sign-in panel and the account page
//! (docs/specs/opac/patron-account.md).

use askama::Template;

use crate::{AccountRow, Badge, HoldSuspensionAction, I18n, OwnRenewalOffer};

/// What the "Patron account" panel shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatronPanel {
    /// The OPAC has no accounts (docs/specs/opac/closed-catalog.md, item 9): no panel.
    Absent,
    /// Patron accounts are not connected: the disabled placeholder.
    Soon,
    /// The sign-in form.
    SignIn {
        /// Anti-forgery token of the form.
        csrf: String,
        /// The card number typed, after a refusal.
        card: String,
        /// Fluent key of the refusal shown.
        error: Option<&'static str>,
        /// The institution's sign-ins offered: the name of each, and where it begins
        /// (docs/specs/operations/institutional-login.md, item 28).
        ways: Vec<(String, String)>,
        /// The page of the account the sign-in leads back to
        /// (docs/specs/opac/lists.md, item 19).
        back: Option<String>,
        /// Whether "Forgot your password?" leads somewhere
        /// (docs/specs/opac/patron-account.md, item 29).
        recovery: bool,
        /// Whether "Create an account" leads somewhere (item 36).
        registration: bool,
    },
    /// A patron is signed in.
    SignedIn {
        /// The name they are greeted with.
        greeting: String,
        /// Anti-forgery token of their session, for signing out.
        csrf: String,
        /// What their loans would have cost, where the library tells it on the home
        /// (docs/specs/opac/patron-account.md, item 72a).
        savings: Option<String>,
    },
}

/// `GET` and `POST /conta/senha`: asking for a link to choose a new password
/// (docs/specs/opac/patron-account.md, items 29 and 30).
#[derive(Template)]
#[template(path = "opac_password_ask.html")]
pub struct OpacPasswordAsk<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the form.
    pub csrf: String,
    /// Whether the request was taken: the same answer whatever it matched.
    pub sent: bool,
}

/// What `/conta/senha/nova` shows (items 32 and 33).
pub enum NewPasswordStep {
    /// The form, for a key that works.
    Form {
        /// Anti-forgery token of the form.
        csrf: String,
        /// The key of the link.
        key: String,
        /// Fluent key of the refusal shown.
        error: Option<&'static str>,
    },
    /// The key does not work.
    Gone,
    /// The password changed.
    Done,
}

/// `GET` and `POST /conta/senha/nova`.
#[derive(Template)]
#[template(path = "opac_password_new.html")]
pub struct OpacPasswordNew<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What the page shows.
    pub step: NewPasswordStep,
}

/// What the page of a signed-in patron changing their password shows (items 60 to 62).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OwnPasswordStep {
    /// The form, with the reason of the last refusal.
    Form {
        /// Message key of the refusal, if any.
        error: Option<&'static str>,
        /// Whether the staff set the password and the account waits for another one (item 86).
        must_change: bool,
    },
    /// The password changed.
    Done,
}

/// `GET` and `POST /conta/senha/trocar`.
#[derive(Template)]
#[template(path = "opac_password_change.html")]
pub struct OpacPasswordChange<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the patron session.
    pub csrf: &'a str,
    /// What the page shows.
    pub step: OwnPasswordStep,
}

/// One month of the Privacy page's openings (docs/specs/opac/patron-account.md, item 67).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrivacyMonth {
    /// The month and year, in the interface language.
    pub month: String,
    /// Openings of the record.
    pub opened: usize,
    /// Times the full ID number was shown.
    pub id_number_shown: usize,
    /// Times a field of sensitive data was shown.
    pub sensitive_shown: usize,
    /// Copies of the data staff took.
    pub copied: usize,
}

/// The "Erase my data" part of the Privacy page (docs/specs/opac/patron-account.md, items
/// 79 to 82).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrivacyErasure {
    /// The day a request that waits was made.
    pub waiting: Option<String>,
    /// The day the last request was declined and why, when no other waits.
    pub declined: Option<(String, String)>,
    /// Open loans now; none may be left.
    pub loans: u64,
    /// Active holds now; none may be left.
    pub holds: u64,
    /// The balance that stays on the account, when the patron owes.
    pub owed: Option<String>,
    /// When the account is closed for the request, while the library closes accounts
    /// (docs/specs/opac/privacy-policy-consent.md, item 17).
    pub closing: Option<String>,
    /// Why the last form was refused, by message key.
    pub error: Option<&'static str>,
    /// What the last form did, by message key.
    pub done: Option<&'static str>,
}

/// `GET /conta/privacidade` (docs/specs/opac/patron-account.md, items 64 to 82).
#[derive(Template)]
#[template(path = "opac_privacy.html")]
pub struct OpacPrivacy<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the patron session.
    pub csrf: &'a str,
    /// What the library keeps: each section's name and its rows (item 65).
    pub kept: Vec<(String, usize)>,
    /// The fields with sensitive data of the patron, and what the library needs each one for
    /// (docs/specs/circulation/patron-attributes.md, item 27).
    pub purposes: Vec<(String, String)>,
    /// For how long, as sentences generated from the retention in force (item 66).
    pub periods: Vec<String>,
    /// Where the library's own policy is answered, while patrons are asked
    /// (docs/specs/opac/privacy-policy-consent.md, item 4).
    pub policy: Option<&'static str>,
    /// Who opened the record, per month, the latest first (item 67).
    pub openings: Vec<PrivacyMonth>,
    /// Whether the patron may ask to correct their details on the OPAC (item 78).
    pub corrects: bool,
    /// The request to erase the data; `None` while the library takes none.
    pub erasure: Option<PrivacyErasure>,
    /// The refusal of the download's password, by message key (item 68).
    pub error: Option<&'static str>,
    /// The refusal of the forget form, by message key (item 73).
    pub forget_error: Option<&'static str>,
    /// What forgetting the history did, after it was sent (item 73).
    pub forgotten: Option<String>,
    /// How the patron proves who they are for the download.
    pub prove_download: PrivacyProof,
    /// The same, for the request to erase the data.
    pub prove_erasure: PrivacyProof,
}

/// How a patron proves again who they are, for one act (docs/specs/opac/patron-account.md, item
/// 68; docs/specs/operations/institutional-login.md, item 36).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PrivacyProof {
    /// The field of the password kept here.
    pub password: bool,
    /// The institution's sign-ins that do it: the name, and where each begins.
    pub ways: Vec<(String, String)>,
    /// It was proved there, and the act is waited for.
    pub proved: bool,
}

/// What a person typed on the self-registration form, shown again with a refusal; the
/// passwords are never shown again (docs/specs/opac/patron-account.md, item 37).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RegistrationValues {
    /// Surname.
    pub surname: String,
    /// Given name.
    pub first_name: String,
    /// The name the person uses in place of the given name.
    pub preferred_name: String,
    /// Date of birth, as typed (`YYYY-MM-DD`).
    pub date_of_birth: String,
    /// E-mail address.
    pub email: String,
    /// Phone number.
    pub phone: String,
    /// Postal address.
    pub address: String,
    /// The branch chosen.
    pub branch: i64,
    /// Whether the box of the privacy policy was ticked.
    pub accepts_policy: bool,
}

/// What `/conta/cadastro` shows (items 36 to 39).
pub enum RegistrationStep {
    /// The form.
    Form {
        /// Anti-forgery token of the form.
        csrf: String,
        /// What was typed.
        values: Box<RegistrationValues>,
        /// The fields the library requires and leaves out.
        rules: crate::PatronFormRules,
        /// The greatest age the library registers here, said beside the date of birth when
        /// it chose one.
        age_limit: Option<String>,
        /// What the enrolment adds to the account (docs/specs/circulation/enrolment-fee.md,
        /// item 12).
        fee: Option<String>,
        /// The branches offered, by id and name.
        branches: Vec<(i64, String)>,
        /// The address of the privacy policy to accept, while the library asks
        /// (docs/specs/opac/privacy-policy-consent.md, item 8).
        policy: Option<String>,
        /// Fluent key of the refusal shown.
        error: Option<&'static str>,
    },
    /// The new patron's card number, which they sign in with.
    Done {
        /// The card number.
        cardnumber: String,
    },
    /// A link went to the address typed (item 42).
    Sent {
        /// The address.
        email: String,
    },
    /// The button that creates the account from a working link (item 43).
    Confirm {
        /// Anti-forgery token of the form.
        csrf: String,
        /// The key of the link.
        key: String,
    },
    /// The link does not work, or a patron on file may be the person.
    Gone {
        /// Fluent key of the reason.
        error: &'static str,
    },
}

/// `GET /conta/politica` (docs/specs/opac/privacy-policy-consent.md, item 4).
#[derive(Template)]
#[template(path = "opac_policy.html")]
pub struct OpacPolicy<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the patron session.
    pub csrf: &'a str,
    /// The address of the policy.
    pub url: &'a str,
    /// Whether the account opens only for who accepts.
    pub required: bool,
    /// Whether it is closed to this patron now.
    pub closed: bool,
    /// The last answer.
    pub accepted: Option<bool>,
    /// The last answer with its day, as shown.
    pub last: Option<String>,
    /// When the account is closed for a refusal, while the library closes accounts (item 17).
    pub closing: Option<String>,
    /// Fluent key of the refusal shown.
    pub error: Option<&'static str>,
}

/// `GET` and `POST /conta/cadastro`: a person creating their own account.
#[derive(Template)]
#[template(path = "opac_registration.html")]
pub struct OpacRegistration<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What the page shows.
    pub step: RegistrationStep,
    /// What the library calls the fields and says under them
    /// (docs/specs/circulation/patron-form.md, item 20).
    pub texts: crate::PatronFieldTexts,
}

/// `GET /conta/entrar`: the panel on a page of its own.
#[derive(Template)]
#[template(path = "opac_login.html")]
pub struct OpacLogin<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The panel.
    pub panel: PatronPanel,
}

/// `GET /conta`: the patron's own account.
#[derive(Template)]
#[template(path = "opac_account.html")]
pub struct OpacAccount<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session, for signing out.
    pub csrf: &'a str,
    /// Full name.
    pub name: String,
    /// Card number.
    pub cardnumber: String,
    /// Home branch.
    pub branch_name: String,
    /// Category.
    pub category_name: String,
    /// Last day of the enrolment, as shown.
    pub expires: String,
    /// The additional fields shown on the OPAC: name and value
    /// (docs/specs/circulation/patron-attributes.md, item 13).
    pub extra: Vec<(String, String)>,
    /// The warning that the enrolment ended or is about to end
    /// (docs/specs/circulation/expiry-notices.md, item 13).
    pub enrolment: Option<String>,
    /// The renewal of the enrolment by the patron, or what stops it
    /// (docs/specs/circulation/self-renewal.md, item 6).
    pub own_renewal: Option<OwnRenewalOffer>,
    /// The library's messages to the patron that they have not read, the latest first
    /// (docs/specs/circulation/patron-messages.md, item 4).
    pub messages: Vec<crate::OpacMessageRow>,
    /// The restrictions that hold today, as told to the patron.
    pub restrictions: Vec<String>,
    /// What the patron owes, when something.
    pub owed: Option<String>,
    /// What happened to a renewal just asked for.
    pub notice: Option<OpacNotice>,
    /// Whether the patron may renew here: no restriction holds, and the enrolment has not
    /// ended where the library leaves such patrons to the desk.
    pub can_renew: bool,
    /// The loans, the first due first.
    pub loans: Vec<OpacLoan>,
    /// The account's lines, newest first.
    pub account: Vec<AccountRow>,
    /// The patron's holds, oldest first.
    pub holds: Vec<OpacHoldRow>,
    /// Whether the patron agreed to keep the reading history.
    pub keeps_history: bool,
    /// The notices before and on the due date the patron wants.
    pub due: crate::DueNoticesForm,
    /// Whether the library has the patron's e-mail address.
    pub has_email: bool,
    /// Whether the patron's loans are renewed automatically, when the patron may change it.
    pub auto_renew: Option<bool>,
    /// What the patron lets their guarantors see, offered when a guarantor is a patron
    /// (docs/specs/circulation/guarantors.md, item 13).
    pub guarantor_view: Option<OpacGuarantorView>,
    /// The guarantees who let the patron see their loans or fines (item 14).
    pub relatives: Vec<OpacRelative>,
    /// The institution's sign-ins the patron enters by
    /// (docs/specs/operations/institutional-login.md, item 30).
    pub ways: Vec<crate::PatronWay>,
    /// The page where the patron asks to change their details, when they may
    /// (docs/specs/opac/patron-account.md, item 48).
    pub details: Option<&'static str>,
    /// The page where the patron changes their password, when they may (item 60).
    pub password: Option<&'static str>,
    /// The page with the patron's card, where the library shows it
    /// (docs/specs/opac/virtual-card.md).
    pub card: Option<&'static str>,
    /// What the patron's loans would have cost, where the library tells it (item 72a).
    pub savings: Option<String>,
    /// The statement that the patron owes nothing, while the library issues it or they have
    /// one (docs/specs/circulation/discharge.md, item 21b).
    pub discharges: Option<&'static str>,
    /// The reader's purchase suggestions, when the library takes them from this patron
    /// (docs/specs/acquisitions/suggestions.md, item 6).
    pub suggestions: Option<&'static str>,
    /// The page of what they asked of other libraries.
    pub interlibrary: Option<&'static str>,
    /// The copies of articles they asked for, when there is any
    /// (docs/specs/circulation/article-copies.md, item 21).
    pub copies: Option<&'static str>,
    /// The page of their bookings, while the library takes them
    /// (docs/specs/circulation/bookings.md, item 28).
    pub bookings: Option<&'static str>,
    /// Where the patron borrows on a device of their own
    /// (docs/specs/circulation/self-service.md, item 18).
    pub own_device: Option<&'static str>,
    /// The page of the works they send to the repository.
    pub works: Option<&'static str>,
    /// Where the patron's lists are, while the library keeps lists (lists.md, item 15).
    pub lists: Option<&'static str>,
    /// Where the patron's new-issue alerts are, while the library keeps subscriptions
    /// (docs/specs/serials/history-and-alerts.md, item 21).
    pub serial_alerts: Option<&'static str>,
    /// Where the routing lists that name the patron are, while the patron is on one
    /// (docs/specs/serials/routing-lists.md, item 17).
    pub routing_lists: Option<&'static str>,
    /// Where the library's privacy policy is answered, while patrons are asked
    /// (docs/specs/opac/privacy-policy-consent.md, item 4).
    pub policy: Option<&'static str>,
    /// The same address, when the patron is asked and has not accepted (item 5).
    pub policy_reminder: Option<&'static str>,
}

/// A booking on the patron's page of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpacBookingRow {
    /// The booking.
    pub booking: i64,
    /// The title.
    pub title: String,
    /// The first and the last day.
    pub days: String,
    /// Where it is picked up.
    pub pickup: String,
}

/// `GET /conta/agendamentos` (docs/specs/circulation/bookings.md, item 28).
#[derive(Template)]
#[template(path = "opac_bookings.html")]
pub struct OpacBookings<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the patron session.
    pub csrf: &'a str,
    /// The open bookings, by the day they begin.
    pub bookings: Vec<OpacBookingRow>,
    /// What came of the cancellation, by message key, and whether it was refused.
    pub notice: Option<(bool, &'static str)>,
}

/// A loan on the patron's account page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpacLoan {
    /// The address of its record.
    pub record: String,
    /// The Item's barcode, posted by the renewal button.
    pub barcode: String,
    /// The Instance's title.
    pub title: String,
    /// The due date as shown.
    pub due: String,
    /// Whether it is overdue now.
    pub overdue: bool,
    /// The renewals left, as shown.
    pub renewals_left: String,
    /// Whether the renewal button is offered.
    pub renewable: bool,
    /// Whether somebody waits for it and it was asked back
    /// (docs/specs/circulation/recall.md, item 34).
    pub asked_back: bool,
    /// The automatic renewal, as shown, while it is on.
    pub auto_renewal: Option<String>,
    /// The patron's note, while the library takes notes about this loan
    /// (docs/specs/circulation/loan-notes.md, item 2).
    pub note: Option<OpacNote>,
}

/// The note of a loan on the patron's account page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpacNote {
    /// Where it is written.
    pub url: String,
    /// What the patron wrote, when they did.
    pub text: Option<String>,
}

/// What a guarantee lets their guarantors see.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpacGuarantorView {
    /// Their current loans.
    pub checkouts: bool,
    /// Their fines and charges.
    pub fines: bool,
}

/// A guarantee's loans and fines, as their guarantor sees them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpacRelative {
    /// First name and surname.
    pub name: String,
    /// Their loans, when they let the guarantor see them.
    pub loans: Option<Vec<OpacLoan>>,
    /// What they owe, as a sentence, when they let the guarantor see it.
    pub owed: Option<String>,
    /// Their account lines, when they let the guarantor see them.
    pub account: Vec<AccountRow>,
}

/// What the account page says after a renewal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpacNotice {
    /// Whether it was refused.
    pub refused: bool,
    /// What it says.
    pub text: String,
}

/// A hold on the patron's account page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpacHoldRow {
    /// The hold's id, posted by the cancel button.
    pub id: i64,
    /// The Instance's title.
    pub title: String,
    /// The pickup branch's name.
    pub pickup: String,
    /// Its place in the queue, or that it waits, as shown.
    pub status: String,
    /// From when it counts and until when it stays in the queue, when it has such days.
    pub days: Option<String>,
    /// Its note, where the library lets patrons write one.
    pub note: Option<String>,
    /// What the patron may do here to give it up.
    pub giving_up: HoldGivingUp,
    /// What the patron may do with its suspension; nothing when the library turned it off.
    pub suspension: HoldSuspensionAction,
    /// Whether they may move it to another pickup branch.
    pub pickup_may_change: bool,
    /// What it says of asking for the book back, while the library lets holds do so.
    pub recall: Option<OpacRecallLink>,
    /// The editions of a request for any of them that still waits; empty for a hold on one
    /// record.
    pub editions: Vec<OpacRequestEdition>,
}

/// An edition of a request that waits in the queue of each of them
/// (docs/specs/circulation/any-edition.md).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpacRequestEdition {
    /// Its hold, posted by the button that takes the edition out.
    pub hold: i64,
    /// Its title and date, as shown.
    pub label: String,
    /// Its place in the queue, as shown.
    pub position: String,
}

/// What a patron may do on their account to give a hold up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldGivingUp {
    /// Cancel it.
    Cancel,
    /// Ask the library to cancel it: it waits for pickup.
    Ask,
    /// Nothing more: they asked already.
    Asked,
    /// Nothing here: only the desk cancels it.
    Desk,
}

/// A pickup branch to choose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickupChoice {
    /// The branch's id.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// Whether it is chosen.
    pub selected: bool,
    /// Whether it cannot be chosen, because the title is on the shelf there.
    pub closed: bool,
}

/// An Item the patron may choose on the hold form (`opacitemholds`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldItemChoice {
    /// The Item's id.
    pub id: i64,
    /// How the patron tells it apart: policy, branch, call number, barcode, due date.
    pub label: String,
    /// Whether it is already chosen.
    pub chosen: bool,
    /// Why no hold was placed on it, as shown.
    pub why: Option<String>,
}

/// A volume the hold may ask for, any of them, or the Items listed below
/// (docs/specs/circulation/volume-holds.md, item 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldVolumeChoice {
    /// The value the form sends.
    pub value: String,
    /// What it says.
    pub label: String,
    /// Whether it is already chosen.
    pub chosen: bool,
}

/// What the account says of asking for the book of a hold back
/// (docs/specs/circulation/recall.md, item 32).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpacRecallLink {
    /// The hold the link is of.
    pub hold: i64,
    /// That it was asked back, and when it is due, as shown; `None` while it may be asked.
    pub asked: Option<String>,
}

/// What the page of the request shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpacRecallView {
    /// The book may be asked back.
    Possible {
        /// When the loan is due, as shown.
        due: String,
        /// When it would be due, as shown; `None` when it is already due by then.
        sooner: Option<String>,
        /// The loan, posted back.
        loan: i64,
        /// Its due date, posted back.
        due_shown: String,
    },
    /// It was asked back.
    Open {
        /// When it is due, as shown.
        due: String,
    },
}

/// `GET /conta/reservas/{hold}/devolucao`: asking for the book of a hold to be returned sooner.
#[derive(Template)]
#[template(path = "opac_recall.html")]
pub struct OpacRecall<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the patron's session.
    pub csrf: &'a str,
    /// Where the form posts.
    pub action: String,
    /// The Instance's title.
    pub title: String,
    /// What it shows.
    pub view: OpacRecallView,
}

/// `GET /conta/reservas/{hold}/retirada`: moving a hold to another pickup branch.
#[derive(Template)]
#[template(path = "opac_hold_pickup.html")]
pub struct OpacHoldPickup<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the patron's session.
    pub csrf: &'a str,
    /// Where the form posts.
    pub action: String,
    /// The Instance's title.
    pub title: String,
    /// The name of the branch it is picked up at now.
    pub now: String,
    /// The branches that serve; empty when no other one does.
    pub pickups: Vec<PickupChoice>,
    /// Why the change was refused, as shown.
    pub error: Option<String>,
}

/// `GET /conta/reservar/{id}`: placing a hold on a record.
#[derive(Template)]
#[template(path = "opac_hold.html")]
pub struct OpacHoldForm<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the patron's session.
    pub csrf: &'a str,
    /// Names this sending of the form, so that one sent twice is done once.
    pub send: String,
    /// Where the form posts.
    pub action: String,
    /// The record's page, to go back.
    pub record_url: String,
    /// The Instance's title.
    pub title: String,
    /// The patron's own branch, where the library chooses the pickup branch
    /// (docs/specs/circulation/holds.md, item 5a).
    pub library_pickup: Option<String>,
    /// The pickup branches.
    pub pickups: Vec<PickupChoice>,
    /// Whether "the next item available" is offered; when not, the patron must choose an
    /// Item.
    pub any_item: bool,
    /// The volumes the patron may ask for; empty for a title without any.
    pub volumes: Vec<HoldVolumeChoice>,
    /// The Items the patron may choose; empty when the hold is a record hold only.
    pub items: Vec<HoldItemChoice>,
    /// Whether they may choose several, each held by itself
    /// (docs/specs/opac/patron-account.md, item 23c).
    pub several_items: bool,
    /// What a hold on the title costs, as shown, when it does
    /// (docs/specs/circulation/hold-fees.md, item 9).
    pub fee: Option<String>,
    /// The page that holds any edition of the Work, when the library and the Work take it.
    pub any_edition: Option<OpacAnyEditionLink>,
    /// Why the hold was refused, as shown.
    pub error: Option<String>,
    /// The earliest day the form takes.
    pub today: String,
    /// The day the hold enters the queue, where the patron may choose it.
    pub first_day: Option<HoldDayField>,
    /// The last day the hold is still wanted.
    pub last_day: HoldDayField,
    /// The note typed, where the library lets patrons write one.
    pub note: Option<String>,
}

/// One of the titles of the page of holds on several titles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldTitle {
    /// The Instance.
    pub instance: i64,
    /// Its title.
    pub title: String,
    /// What a hold on it costs, as shown, when it does.
    pub fee: Option<String>,
    /// Why no hold was placed on it, as shown.
    pub why: Option<String>,
}

/// `GET /conta/reservar?registro=...`: placing holds on several titles in one step
/// (docs/specs/opac/patron-account.md, item 23b).
#[derive(Template)]
#[template(path = "opac_several_holds.html")]
pub struct OpacSeveralHolds<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the patron's session.
    pub csrf: &'a str,
    /// Names this sending of the form, so that one sent twice is done once.
    pub send: String,
    /// The titles still to hold; empty when the reader selected none.
    pub titles: Vec<HoldTitle>,
    /// How many holds were placed just now, as shown.
    pub placed: Option<String>,
    /// Why nothing could be asked, as shown.
    pub error: Option<String>,
    /// The patron's own branch, where the library chooses the pickup branch
    /// (docs/specs/circulation/holds.md, item 5a).
    pub library_pickup: Option<String>,
    /// The pickup branches.
    pub pickups: Vec<PickupChoice>,
    /// The earliest day the form takes.
    pub today: String,
    /// The day the holds enter the queue, where the patron may choose it.
    pub first_day: Option<HoldDayField>,
    /// The last day the holds are still wanted.
    pub last_day: HoldDayField,
    /// The note typed, where the library lets patrons write one.
    pub note: Option<String>,
}

/// One of the two days of the hold form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldDayField {
    /// Whether the patron must give it.
    pub required: bool,
    /// The day typed, kept when the hold was refused.
    pub typed: String,
}

/// The code of a virtual card as an image: a path over a white ground, in modules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardImage {
    /// Width of the ground, in modules.
    pub width: u32,
    /// Its height.
    pub height: u32,
    /// The path of what is dark.
    pub path: String,
    /// Whether it is square, as a QR code.
    pub square: bool,
}

/// `GET /conta/cartao`: the patron's card, to show on a telephone
/// (docs/specs/opac/virtual-card.md).
#[derive(Template)]
#[template(path = "opac_virtual_card.html")]
pub struct OpacVirtualCard<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Full name.
    pub name: String,
    /// Card number.
    pub cardnumber: String,
    /// Home branch.
    pub branch_name: String,
    /// Last day of the enrolment, as shown.
    pub expires: String,
    /// Whether the enrolment ended.
    pub ended: bool,
    /// The code; `None` when the kind the library chose cannot carry the number.
    pub code: Option<CardImage>,
}

/// The way from the hold form of a record to the request for any edition of its Work.
#[derive(Debug, Clone)]
pub struct OpacAnyEditionLink {
    /// Its address.
    pub url: String,
    /// How many editions serve.
    pub editions: u64,
}

/// An edition that serves, on the page of the request.
#[derive(Debug, Clone)]
pub struct OpacEditionChoice {
    /// The Instance.
    pub id: i64,
    /// Its title and date, and how many wait for it, as shown.
    pub label: String,
    /// Its content and carrier.
    pub material: Vec<Badge>,
    /// Whether the patron wants it.
    pub wanted: bool,
}

/// `GET /conta/reservar/{id}/qualquer-edicao`: one request for any edition of a Work.
#[derive(Template)]
#[template(path = "opac_any_edition.html")]
pub struct OpacAnyEditionForm<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the patron's session.
    pub csrf: &'a str,
    /// Names this sending of the form, so that one sent twice is done once.
    pub send: String,
    /// Where the form posts.
    pub action: String,
    /// The hold form of the record it was opened from, to go back.
    pub back: String,
    /// The title of the record it was opened from.
    pub title: String,
    /// The editions that serve.
    pub serving: Vec<OpacEditionChoice>,
    /// Those left out, each with why, as shown.
    pub left_out: Vec<String>,
    /// What the request costs, as shown, when it has a fee.
    pub fee: Option<String>,
    /// The patron's own branch, where the library chooses the pickup branch
    /// (docs/specs/circulation/holds.md, item 5a).
    pub library_pickup: Option<String>,
    /// The pickup branches that serve; none when the request is not offered.
    pub pickups: Vec<PickupChoice>,
    /// Why it is not offered, or was refused, as shown.
    pub error: Option<String>,
    /// The earliest day the form takes.
    pub today: String,
    /// The day the request enters the queues, where the patron may choose it.
    pub first_day: Option<HoldDayField>,
    /// The last day it is still wanted.
    pub last_day: HoldDayField,
    /// The note typed, where the library lets patrons write one.
    pub note: Option<String>,
}

impl OpacPrivacy<'_> {
    /// Whether staff saw sensitive data of the patron in any of the months.
    fn showed_sensitive(&self) -> bool {
        self.openings.iter().any(|month| month.sensitive_shown > 0)
    }
}
