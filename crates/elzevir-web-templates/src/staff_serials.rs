// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages of the serial frequencies and numbering patterns
//! (docs/specs/serials/frequencies-and-patterns.md, items 16 to 19).

use askama::Template;

use crate::{ChoiceGroup, ContentChoice, I18n};

/// One frequency or pattern of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SerialRowLine {
    /// The row's id.
    pub id: i64,
    /// Where its form opens.
    pub url: String,
    /// Its name, the library's or the factory one in the reader's language.
    pub name: String,
    /// A frequency's rule in words, or a pattern's formula.
    pub rule: String,
    /// A pattern's sample number (item 18); empty for a frequency.
    pub sample: String,
    /// How many subscriptions use it, in words (subscriptions.md, item 18).
    pub uses: String,
    /// Whether it is retired (item 13).
    pub retired: bool,
    /// Whether it is first of the list, so it cannot move up.
    pub first: bool,
    /// Whether it is last of the list, so it cannot move down.
    pub last: bool,
}

/// The message keys of one of the two lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SerialListKeys {
    /// The heading.
    pub title: &'static str,
    /// The text under the heading.
    pub intro: &'static str,
    /// What an empty list says.
    pub none: &'static str,
    /// The button that opens an empty form.
    pub new: &'static str,
    /// The heading of the rule column, when the list has one.
    pub rule: Option<&'static str>,
}

/// `GET /equipe/periodicos/frequencias` or `/padroes`: the rows in the library's order.
#[derive(Template)]
#[template(path = "staff_serial_rows.html")]
pub struct StaffSerialRows<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The list's address; each row's lies under it.
    pub base: &'static str,
    /// The list's texts.
    pub keys: SerialListKeys,
    /// Whether the list has a sample column (patterns).
    pub has_sample: bool,
    /// The rows, in order.
    pub rows: Vec<SerialRowLine>,
    /// What the last change did, as shown.
    pub notice: Option<String>,
    /// Why the last change was refused, as shown.
    pub refused: Option<String>,
}

/// The form of a new or a stored frequency (item 17).
#[derive(Template)]
#[template(path = "staff_serial_frequency_form.html")]
pub struct StaffSerialFrequencyForm<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// Message key of the heading.
    pub heading_key: &'static str,
    /// Where the form posts.
    pub action: String,
    /// Where the delete button posts, for a stored row.
    pub delete: Option<String>,
    /// The version the form edits, 0 for a new row.
    pub row_version: i64,
    /// The name as typed or stored.
    pub name: String,
    /// Hint under the name: the factory name a factory row keeps when the field is cleared.
    pub name_hint: Option<String>,
    /// The chosen kind of rule: `irregular`, `per-unit` or `every`.
    pub rule: &'static str,
    /// Issues per unit, as typed.
    pub per_unit: String,
    /// Units between issues, as typed.
    pub every: String,
    /// The units of time, with the chosen one selected.
    pub units: Vec<ContentChoice>,
    /// Why the last change was refused, as shown.
    pub refused: Option<String>,
}

/// One counter of the pattern form, as typed or stored (item 8).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CounterFields {
    /// `x`, `y` or `z`, for the field names.
    pub slot: &'static str,
    /// The label as typed.
    pub label: String,
    /// The factory label a factory row keeps when the field is empty.
    pub label_hint: Option<String>,
    /// The increment as typed.
    pub add: String,
    /// The step as typed.
    pub every: String,
    /// The ceiling as typed, empty for "never".
    pub ceiling: String,
    /// The reset value as typed.
    pub reset_to: String,
    /// The displays, with the chosen one selected.
    pub displays: Vec<ContentChoice>,
    /// Why this counter was refused, as shown next to it.
    pub refused: Option<String>,
}

/// What a part of the issue's number is (item 18).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PartBody {
    /// A text printed as typed.
    Text(String),
    /// A number that moves from issue to issue.
    Counter(CounterFields),
    /// The same number as an earlier part, by its name.
    Repeat(String),
    /// A part of the publication date, with the chosen one selected.
    Date(Vec<ContentChoice>),
}

/// One part of the issue's number on the pattern form (item 18).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatternPart {
    /// The part's place, from 0, for its buttons.
    pub index: usize,
    /// 1 and up, as read aloud.
    pub number: String,
    /// `text`, `counter` or `date`, as posted.
    pub kind: &'static str,
    /// `x`, `y` or `z` for a number, empty otherwise.
    pub slot: &'static str,
    /// What the part holds.
    pub body: PartBody,
    /// Whether it is the first part, which cannot move up.
    pub first: bool,
    /// Whether it is the last part, which cannot move down.
    pub last: bool,
    /// Whether it was just added, to take the focus.
    pub fresh: bool,
}

/// The form of a new or a stored numbering pattern (item 18).
#[derive(Template)]
#[template(path = "staff_serial_pattern_form.html")]
pub struct StaffSerialPatternForm<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// Message key of the heading.
    pub heading_key: &'static str,
    /// Where the form posts.
    pub action: String,
    /// Where the delete button posts, for a stored row.
    pub delete: Option<String>,
    /// The version the form edits, 0 for a new row.
    pub row_version: i64,
    /// The name as typed or stored.
    pub name: String,
    /// The factory name a factory row keeps when the name is empty.
    pub name_hint: Option<String>,
    /// The description as typed or stored.
    pub description: String,
    /// The parts of the issue's number, in order.
    pub parts: Vec<PatternPart>,
    /// Counters no part prints, kept as they are.
    pub kept: Vec<CounterFields>,
    /// The first issues' numbers, empty while the parts are incomplete.
    pub issues: Vec<String>,
    /// Why the last change was refused, as shown next to [`Self::refused_at`].
    pub refused: Option<String>,
    /// Where the refusal shows: `name`, `description`, `parts` or `form`; a number's
    /// refusal is on its part instead.
    pub refused_at: &'static str,
}

/// One subscription of the list (docs/specs/serials/subscriptions.md, item 22).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionRow {
    /// Its page.
    pub url: String,
    /// Its Instance's title.
    pub title: String,
    /// Its Instance's ISSNs, joined.
    pub issn: String,
    /// The branch of new Items.
    pub branch: String,
    /// The call number of new Items, if any.
    pub call_number: Option<String>,
    /// The frequency's name.
    pub frequency: String,
    /// The expected issue's number and date, if any.
    pub expected: Option<(String, String)>,
    /// The end date, if any.
    pub end_date: Option<String>,
    /// The state's label.
    pub state: String,
    /// The state's chip class.
    pub state_class: &'static str,
}

/// A link of the list: a state tab or a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionLink {
    /// Its text.
    pub label: String,
    /// Where it goes.
    pub url: String,
    /// Whether it is the one shown.
    pub current: bool,
}

/// `GET /equipe/periodicos/assinaturas`: the subscriptions (item 22).
#[derive(Template)]
#[template(path = "staff_subscriptions.html")]
pub struct StaffSubscriptions<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What the last change did, when it is told (item 24).
    pub notice: Option<String>,
    /// The address of a new subscription, for staff who may create one.
    pub new_url: Option<String>,
    /// The address that changes the subscriptions found, for staff who may change many
    /// (subscription-batches.md, item 1).
    pub change_url: Option<String>,
    /// The batches made, for the same staff.
    pub batches_url: Option<&'static str>,
    /// The state tabs.
    pub tabs: Vec<SubscriptionLink>,
    /// The state of the tab shown, sent back with the search; empty for every state.
    pub state: &'static str,
    /// The search box's text.
    pub search: String,
    /// The branches of the filter, the chosen one selected.
    pub branches: Vec<ContentChoice>,
    /// The vendors of the filter, the chosen one selected; empty hides the filter.
    pub vendors: Vec<ContentChoice>,
    /// The address without the search.
    pub clear_url: String,
    /// The rows of the page.
    pub rows: Vec<SubscriptionRow>,
    /// How many subscriptions match, in words.
    pub total: String,
    /// The page before, if any.
    pub previous: Option<String>,
    /// The page after, if any.
    pub next: Option<String>,
}

/// A labelled fact of a subscription's page (item 24.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionFact {
    /// Its label.
    pub label: String,
    /// Its value, as shown.
    pub value: String,
    /// Where the value leads, when it names a page the staff member may open.
    pub href: Option<String>,
}

/// An issue of a subscription's preview (item 24.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionIssue {
    /// Its position, 1 for the first issue.
    pub position: i64,
    /// Its number.
    pub number: String,
    /// Its date, or the words for none.
    pub date: String,
    /// Whether it will not come out (item 9).
    pub irregular: bool,
}

/// The title that continued the one of a closed subscription.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuccessorView {
    /// The title.
    pub title: String,
    /// Its family, when it is in the catalog.
    pub href: Option<String>,
    /// The page and the name of its open subscription, when it has one.
    pub subscription: Option<(String, String)>,
}

/// A subscription's page (docs/specs/serials/subscriptions.md, item 24).
#[derive(Template)]
#[template(path = "staff_subscription.html")]
pub struct StaffSubscription<'a> {
    /// Interface text.
    pub t: &'a I18n,
    /// The form token of the delete button.
    pub csrf: &'a str,
    /// The edit form's address, for staff who may edit.
    pub edit_url: Option<String>,
    /// The address of the copy, for staff who create subscriptions.
    pub copy_url: Option<String>,
    /// The subscription's History of changes (docs/specs/catalog/history.md, section 8),
    /// told apart from its serial history above.
    pub trail: String,
    /// The delete button's address and the version read, for staff who may delete.
    pub delete: Option<(String, i64)>,
    /// Why deleting was refused.
    pub refused: Option<String>,
    /// Its Instance's title.
    pub title: String,
    /// Its Instance's ISSNs, joined.
    pub issn: String,
    /// For a closed subscription, the title that continued its own
    /// (docs/specs/catalog/linking-entries.md, item 21).
    pub successor: Option<SuccessorView>,
    /// The drawn history of its title; empty for a title that never changed.
    pub title_history: String,
    /// The state's label.
    pub state: String,
    /// The state's chip class.
    pub state_class: &'static str,
    /// Its situation and what it says at a glance (item 24.5).
    pub panel: SubscriptionPanel,
    /// Where issues go.
    pub delivery: Vec<SubscriptionFact>,
    /// How issues are predicted.
    pub prediction: Vec<SubscriptionFact>,
    /// The notes written, each with its label.
    pub notes: Vec<SubscriptionFact>,
    /// The first issues of the preview.
    pub issues: Vec<SubscriptionIssue>,
    /// How many more issues the preview has, in words, if any.
    pub more: Option<String>,
    /// The latest issues (receiving.md, item 27).
    pub latest: Vec<IssueRow>,
    /// The list of issues' address.
    pub issues_url: String,
    /// The relation map, already drawn (docs/specs/interface/relation-map.md, item 9).
    pub relations: String,
    /// The link to the list of issues, with how many there are.
    pub all_issues: String,
    /// The history: its period, both lists, both notes and how its lists are kept
    /// (history-and-alerts.md, item 8).
    pub history: Vec<SubscriptionFact>,
    /// The history form's address, for staff who may edit.
    pub history_url: Option<String>,
    /// Who asked for alerts of new issues, when it offers them or has requests
    /// (history-and-alerts.md, item 22).
    pub alerts: Option<crate::SubscriptionAlerts>,
    /// The receiving form's address, for staff who may receive while it is open.
    pub receive_url: Option<String>,
    /// What the last change did: renewed, closed or reopened (renewal-and-expiry.md,
    /// item 15).
    pub done: Option<String>,
    /// The renewal form, for staff who may renew while it is open.
    pub renew_url: Option<String>,
    /// Closing or reopening, for staff who may edit.
    pub close: Option<CloseButton>,
    /// The routing list page's address and "Routing list (N)" or "Create routing list",
    /// while routing lists are on and for staff who may keep them (routing-lists.md,
    /// item 8).
    pub routing: Option<(String, String)>,
    /// What it costs (item 24.8); `None` without the Acquisitions module.
    pub cost: Option<SubscriptionCost>,
}

/// The first zone of a subscription's page (docs/specs/serials/subscriptions.md, item
/// 24.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionPanel {
    /// What asks for attention; empty when it is up to date.
    pub situation: Vec<SubscriptionSituation>,
    /// What came, what did not, what is expected and the end date.
    pub figures: Vec<SubscriptionFigure>,
    /// Its vendor on the claims page, for staff who claim while an issue can be claimed.
    pub claim_url: Option<String>,
}

/// One line of a subscription's situation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionSituation {
    /// How the line stands out, as a class.
    pub tone: &'static str,
    /// What the matter is.
    pub text: String,
    /// The rest of it: the vendor, the days, the issues.
    pub more: Option<String>,
    /// The address and name of what settles it, for staff who may.
    pub action: Option<(String, String)>,
}

/// One fact a subscription's page says at a glance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionFigure {
    /// What the fact is.
    pub label: String,
    /// Its value.
    pub value: String,
    /// What completes it, such as a date.
    pub note: Option<String>,
    /// The rows it is made of, for staff who read them all in reports.
    pub rows: Option<FigureRows>,
}

/// What a subscription costs (docs/specs/serials/subscriptions.md, item 24.8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionCost {
    /// The order lines that pay for it, newest first; `None` when they cannot be read.
    pub lines: Option<Vec<SubscriptionOrderRow>>,
    /// Each year with what its lines cost, newest first.
    pub years: Vec<SubscriptionYear>,
}

/// What the order lines of a subscription cost in a year.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionYear {
    /// The year.
    pub year: String,
    /// What the year is of, in words, for its report and for who hears the page.
    pub label: String,
    /// The sum, with tax.
    pub cost: String,
    /// The lines it adds, for staff who read them in reports.
    pub rows: Option<FigureRows>,
}

/// The rows a number of a page is made of, as a report that is not saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FigureRows {
    /// The name of the report.
    pub name: String,
    /// What the rows are of.
    pub about: String,
    /// The report, in version 2 of the format.
    pub definition: String,
}

/// An order line that pays for a subscription, on its page (orders.md, item 25; Koha:
/// the acquisition details of `subscription-detail.pl`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionOrderRow {
    /// The line's page, for staff who may open it.
    pub href: Option<String>,
    /// The line's number.
    pub number: i64,
    /// Its basket's name.
    pub basket: String,
    /// Its basket's page, for staff who may open it.
    pub basket_href: Option<String>,
    /// The day it was created.
    pub created: String,
    /// Where it stands.
    pub status: String,
    /// The fund's code.
    pub fund: String,
    /// The number of the invoice it came on, with its page for staff who may open it.
    pub invoice: Option<(String, Option<String>)>,
    /// Copies ordered and received, as "received / ordered".
    pub copies: String,
    /// The line's cost without tax.
    pub cost_excluded: String,
    /// The line's cost with tax.
    pub cost_included: String,
}

/// A warning that an open subscription is about to expire or has expired, on its page,
/// its list of issues and its receiving screen (renewal-and-expiry.md, item 17).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpiryWarning {
    /// What the warning says, with the end date.
    pub text: String,
    /// Whether the subscription has expired, which colours the warning as a refusal.
    pub expired: bool,
    /// The renewal form, for staff who may renew.
    pub renew_url: Option<String>,
}

/// Closing or reopening, as the subscription page offers it (renewal-and-expiry.md,
/// item 15).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloseButton {
    /// Where the button posts.
    pub url: String,
    /// The version read.
    pub row_version: i64,
    /// Whether it reopens a closed subscription instead of closing an open one.
    pub reopen: bool,
}

/// An issue of a subscription (receiving.md, item 28).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueRow {
    /// Which issue.
    pub id: i64,
    /// Its number, as typed or as the pattern reads it.
    pub number: String,
    /// Its planned date, or the words for none.
    pub planned: String,
    /// Its published date, or the words for none.
    pub published: String,
    /// Its "published on" text, empty for none.
    pub published_on: String,
    /// Its state, in words.
    pub state: String,
    /// The state's chip class.
    pub state_class: &'static str,
    /// Its note, empty for none.
    pub note: String,
    /// Its tick box's value, the id and the version read, where staff may tick it.
    pub tick: Option<String>,
    /// Whether its box is ticked.
    pub ticked: bool,
}

/// The question before ticked issues are deleted (receiving.md, item 28).
#[derive(Debug, Clone)]
pub struct DeleteConfirm {
    /// The question, naming the issues.
    pub text: String,
    /// The tick values of the issues, sent again with the answer.
    pub ticks: Vec<String>,
    /// The label of the tick box that deletes the issues' Items too, when they have
    /// some and staff may delete Items (receiving.md, item 14).
    pub items_box: Option<String>,
    /// What happens to the issues' Items when staff may not delete them.
    pub items_note: Option<String>,
}

/// The fields of "generate next" (receiving.md, items 15 and 28).
#[derive(Debug, Clone, Default)]
pub struct GenerateFields {
    /// Whether the expected issue is marked late rather than arrived.
    pub late: bool,
    /// How many expected issues are marked arrived.
    pub count: String,
    /// The skip issues field.
    pub skipped: String,
    /// Whether the planned dates are today.
    pub today: bool,
}

/// A subscription's list of issues (receiving.md, item 28).
#[derive(Template)]
#[template(path = "staff_subscription_issues.html")]
pub struct StaffSubscriptionIssues<'a> {
    /// Interface text.
    pub t: &'a I18n,
    /// The form token.
    pub csrf: &'a str,
    /// The list's own address.
    pub list_url: String,
    /// Where the tick boxes and "generate next" post, for staff who may receive while
    /// the subscription is open.
    pub actions_url: Option<String>,
    /// Why an action was refused.
    pub refused: Vec<String>,
    /// The question before deleting ticked issues.
    pub confirm: Option<DeleteConfirm>,
    /// The fields of "generate next".
    pub generate: GenerateFields,
    /// Its Instance's title.
    pub title: String,
    /// The subscription's page.
    pub subscription_url: String,
    /// How many issues there are, in words.
    pub count: String,
    /// Whether the subscription is closed (item 17).
    pub closed: bool,
    /// The warning that it is about to expire or has expired (renewal-and-expiry.md,
    /// item 17).
    pub expiry: Option<ExpiryWarning>,
    /// The received list, or the words for none.
    pub received: String,
    /// The missing list, or the words for none.
    pub missing: String,
    /// Every issue, newest first.
    pub rows: Vec<IssueRow>,
    /// The receiving form's address, for staff who may receive while it is open.
    pub receive_url: Option<String>,
    /// What the last change did (item 30), if the list follows one.
    pub done: Option<String>,
}

/// One issue of the receiving form (receiving.md, item 29), or its line for an issue the
/// subscription did not expect.
#[derive(Debug, Clone)]
pub struct ReceiveBlock {
    /// What its field names end with: the issue's id, or `new`.
    pub key: String,
    /// The version read, sent back; 0 for the new line.
    pub version: i64,
    /// The number as stored or read, its heading; empty for the new line.
    pub heading: String,
    /// The state it is in now, in words, and its chip class; none for the new line.
    pub current: Option<(String, &'static str)>,
    /// The number field.
    pub number: String,
    /// The planned date field, `YYYY-MM-DD` or empty.
    pub planned: String,
    /// The planned date read, which the script puts back when the state is not a receipt.
    pub planned_was: String,
    /// The published date field.
    pub published: String,
    /// The "published on" text field.
    pub published_on: String,
    /// The note field.
    pub note: String,
    /// The states offered (item 3), the one sent or stored chosen.
    pub states: Vec<ContentChoice>,
    /// Why the change was refused at this issue.
    pub errors: Vec<String>,
    /// How many Items the issue has, in words, and the record's Items; none when it has
    /// none (receiving.md, item 22.1).
    pub items_made: Option<(String, String)>,
    /// The Item block, when the subscription adds Items and the issue has none yet.
    pub items: Option<ReceiveItemFields>,
}

/// The Item block of one issue in the receiving form (receiving.md, items 22.1 to 22.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceiveItemFields {
    /// Whether it shows before the script runs: the issue's state is arrived.
    pub shown: bool,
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
    /// The enumeration field.
    pub enumeration: String,
    /// The first copy's barcode field.
    pub barcode: String,
    /// What an empty barcode does: numbered automatically, or no barcode.
    pub barcode_hint: String,
    /// The copy number field.
    pub copy_number: String,
    /// The number of copies field.
    pub copies: String,
    /// Why the block was refused.
    pub errors: Vec<String>,
}

/// The receiving form of a subscription (receiving.md, item 29).
#[derive(Template)]
#[template(path = "staff_issue_receiving.html")]
pub struct StaffIssueReceiving<'a> {
    /// Interface text.
    pub t: &'a I18n,
    /// The form token.
    pub csrf: &'a str,
    /// Its Instance's title.
    pub title: String,
    /// The subscription's page.
    pub subscription_url: String,
    /// Where the form posts.
    pub action: String,
    /// Today, `YYYY-MM-DD`, which the script puts in the planned date of a receipt.
    pub today: String,
    /// Whether the subscription is closed (item 17): no form then.
    pub closed: bool,
    /// The warning that it is about to expire or has expired (renewal-and-expiry.md,
    /// item 17).
    pub expiry: Option<ExpiryWarning>,
    /// Why the change was refused as a whole.
    pub refused: Vec<String>,
    /// The issues, in the order of the list.
    pub blocks: Vec<ReceiveBlock>,
    /// The line for an issue the subscription did not expect.
    pub added: ReceiveBlock,
    /// The skip issues field.
    pub skipped: String,
    /// Why the skip issues field was refused.
    pub skipped_error: Option<String>,
}

/// A vendor with issues to claim, as the claims page offers it
/// (docs/specs/serials/late-issues.md, item 11).
#[derive(Debug, Clone)]
pub struct ClaimVendorLink {
    /// Its name.
    pub name: String,
    /// How many issues, in words.
    pub count: String,
    /// The page with its issues.
    pub url: String,
    /// Whether it is the vendor shown.
    pub current: bool,
}

/// One issue of the claims page (late-issues.md, item 17).
#[derive(Debug, Clone)]
pub struct ClaimRow {
    /// Which issue, the tick box's value.
    pub id: i64,
    /// Whether its box is ticked.
    pub ticked: bool,
    /// What the tick box says to a screen reader.
    pub tick_label: String,
    /// The title of the subscription's Instance.
    pub title: String,
    /// Its ISSNs, empty for none.
    pub issn: String,
    /// The subscription's library.
    pub branch: String,
    /// The issue's number.
    pub number: String,
    /// Its state, in words.
    pub state: String,
    /// The state's chip class.
    pub state_class: &'static str,
    /// Its planned date, or the words for none.
    pub since: String,
    /// Its published date, or the words for none.
    pub published: String,
    /// How many times it was claimed.
    pub claims: String,
    /// Its last claim's date, or the words for none.
    pub claimed_on: String,
    /// Its note, empty for none.
    pub note: String,
}

/// The vendor shown on the claims page, with its issues (late-issues.md, items 12 and 17).
#[derive(Debug, Clone)]
pub struct ClaimVendorShown {
    /// Which vendor, sent back with the form.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// Its page, for staff who keep the vendors.
    pub url: Option<String>,
    /// Who the claim goes to, in words; none when no contact receives claims.
    pub recipients: Option<String>,
    /// Its claimable issues.
    pub rows: Vec<ClaimRow>,
}

/// The e-mail a claim would send, before it goes (late-issues.md, item 19a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimPreview {
    /// Its heading, with how many issues it names.
    pub title: String,
    /// The subject.
    pub subject: String,
    /// The text.
    pub body: String,
    /// The issues it names, sent again by its button.
    pub issues: Vec<i64>,
}

/// The claims page (late-issues.md, items 17 to 20).
#[derive(Template)]
#[template(path = "staff_serial_claims.html")]
pub struct StaffSerialClaims<'a> {
    /// Interface text.
    pub t: &'a I18n,
    /// The form token.
    pub csrf: &'a str,
    /// Where the form posts.
    pub action: &'static str,
    /// Whether the library has a mail server, without which claims cannot go.
    pub can_send: bool,
    /// The vendors with issues to claim.
    pub vendors: Vec<ClaimVendorLink>,
    /// The vendor chosen.
    pub vendor: Option<ClaimVendorShown>,
    /// The e-mail of the ticked issues, when it was asked for.
    pub preview: Option<ClaimPreview>,
    /// What the last claim did.
    pub done: Vec<String>,
    /// Why the claim was refused.
    pub refused: Option<String>,
}
