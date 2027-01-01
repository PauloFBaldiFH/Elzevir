// SPDX-License-Identifier: GPL-3.0-or-later
//! The pages of purchase suggestions (docs/specs/acquisitions/suggestions.md).

use askama::Template;

use crate::{FigureRows, I18n, Notice};

/// One of the two reason lists, as the page draws it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReasonListView {
    /// The list's stored name, sent back with the forms (`reader` or `staff`).
    pub list: &'static str,
    /// Its heading.
    pub title: String,
    /// What the library uses it for.
    pub hint: String,
    /// Each reason, by id and name.
    pub reasons: Vec<(i64, String)>,
}

/// The reasons readers and staff give for a suggestion (item 13).
#[derive(Template)]
#[template(path = "staff_suggestion_reasons.html")]
pub struct StaffSuggestionReasons<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// The reader list, then the staff list.
    pub lists: Vec<ReasonListView>,
}

/// A choice of a select of the reader's form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuggestionChoice {
    /// The value sent.
    pub value: String,
    /// The label shown.
    pub label: String,
    /// The symbol of `elzevir-icons.svg` beside the select when chosen, for the formats.
    pub icon: Option<&'static str>,
    /// Whether it is the chosen one.
    pub selected: bool,
}

/// The funds of one budget in the fund select of a suggestion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FundGroup {
    /// The budget's description, with a mark when it is not active.
    pub budget: String,
    /// Its funds, `CODE – Name`, the chosen one selected.
    pub choices: Vec<SuggestionChoice>,
}

/// The fund, price and currency of a suggestion on the staff forms
/// (docs/specs/acquisitions/budgets.md, item 21).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuggestionCostFields {
    /// The funds offered, by budget; the select starts with "None".
    pub funds: Vec<FundGroup>,
    /// The price as stored or typed, with the reader's decimal mark.
    pub price: String,
    /// The currencies offered, the chosen one selected; empty hides the select.
    pub currencies: Vec<SuggestionChoice>,
    /// The stored total in the library's currency, written to the cent.
    pub total: Option<String>,
}

/// How a field of the reader's form is typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SuggestionInputKind {
    /// One line of at most this many characters.
    Text(usize),
    /// A whole number from the first to the second.
    Number(u16, u16),
    /// One of these choices, or none.
    Select(Vec<SuggestionChoice>),
    /// Several lines of at most this many characters.
    Note(usize),
}

/// A field of the reader's form (docs/specs/acquisitions/suggestions.md, item 7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuggestionInput {
    /// The form field's name.
    pub name: &'static str,
    /// Its label.
    pub label: String,
    /// Whether the library requires it.
    pub required: bool,
    /// What was typed or read from the record.
    pub value: String,
    /// How it is typed.
    pub kind: SuggestionInputKind,
}

impl SuggestionInput {
    /// The icon of the chosen choice, for the select's side.
    #[must_use]
    pub fn chosen_icon(&self) -> Option<&'static str> {
        match &self.kind {
            SuggestionInputKind::Select(choices) => choices
                .iter()
                .find(|choice| choice.selected)
                .and_then(|choice| choice.icon),
            _ => None,
        }
    }

    /// Whether any choice has an icon.
    #[must_use]
    pub fn has_icons(&self) -> bool {
        matches!(&self.kind, SuggestionInputKind::Select(choices)
            if choices.iter().any(|choice| choice.icon.is_some()))
    }
}

/// The record the catalog already has for a suggestion (item 9, check 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuggestionDuplicate {
    /// Its title.
    pub title: String,
    /// Its OPAC page.
    pub url: String,
}

/// `GET /conta/sugestoes/nova`: the reader's form (items 7 to 10).
#[derive(Template)]
#[template(path = "opac_suggestion_form.html")]
pub struct OpacSuggestionForm<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// Whether it is the form of who has no account (item 5a).
    pub visitor: bool,
    /// Why the last send was refused, or that it was received.
    pub notice: Option<Notice>,
    /// The fields the library shows.
    pub inputs: Vec<SuggestionInput>,
    /// The Instance the suggestion comes from, sent back with the form.
    pub record: Option<i64>,
    /// The record found in the catalog, offered before sending anyway.
    pub duplicate: Option<SuggestionDuplicate>,
}

/// What the reader's list offers about the hold of a title that arrived (item 6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SuggestionHoldRow {
    /// Nothing.
    None,
    /// The reader already waits for it.
    Waiting,
    /// A button that places the hold.
    Offered {
        /// The branch where the reader picks it up: their own.
        pickup: i64,
        /// Its name.
        branch: String,
        /// Names this sending of the button, so that a second click places no second hold.
        send: String,
    },
}

/// A suggestion on the reader's list (item 6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnSuggestionRow {
    /// Its number, for deleting.
    pub id: i64,
    /// The title.
    pub title: String,
    /// The author, when typed.
    pub author: Option<String>,
    /// The day suggested, as shown.
    pub suggested_on: String,
    /// The status in the reader's words.
    pub status: String,
    /// The status pill's class.
    pub status_class: &'static str,
    /// The staff reason, when there is one.
    pub reason: Option<String>,
    /// Whether the reader may delete it: still pending.
    pub deletable: bool,
    /// The record of a title that arrived, when the OPAC shows it.
    pub record: Option<i64>,
    /// What the list offers about its hold.
    pub hold: SuggestionHoldRow,
}

/// `GET /conta/sugestoes`: the reader's own suggestions (items 6 and 11).
#[derive(Template)]
#[template(path = "opac_suggestions.html")]
pub struct OpacSuggestions<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// What the last action did.
    pub notice: Option<Notice>,
    /// The suggestions, newest first.
    pub rows: Vec<OwnSuggestionRow>,
}

/// `GET /equipe/aquisicao/sugestoes/nova`: a suggestion for a patron or for the library
/// itself (item 12).
#[derive(Template)]
#[template(path = "staff_suggestion_form.html")]
pub struct StaffSuggestionForm<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// What the last send did.
    pub notice: Option<Notice>,
    /// The Instance whose hold queue it comes from (item 12a).
    pub record: Option<i64>,
    /// The card number as typed or filled in from the patron's record.
    pub card: String,
    /// The patron the card names, with a link to their record.
    pub holder: Option<SuggestionHolder>,
    /// Every field.
    pub inputs: Vec<SuggestionInput>,
    /// The record found in the catalog, offered before sending anyway.
    pub duplicate: Option<SuggestionDuplicate>,
    /// The fund, price and currency (budgets.md, item 21).
    pub cost: SuggestionCostFields,
}

/// The patron a staff suggestion is for (item 12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuggestionHolder {
    /// The name, as the staff pages show it.
    pub name: String,
    /// The patron's record.
    pub url: String,
}

/// One status tab of the staff worklist, with its count (item 16).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorklistTab {
    /// The label.
    pub label: String,
    /// How many suggestions it holds under the filters.
    pub count: u32,
    /// The tab's address, with the filters.
    pub url: String,
    /// Whether it is the tab shown.
    pub current: bool,
}

/// The patron of a worklist row, for the staff only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorklistReader {
    /// The name, as the staff pages show it.
    pub name: String,
    /// The card number.
    pub card: String,
    /// The patron's record.
    pub url: String,
}

/// Who made a suggestion, as a staff page may show it (docs/specs/acquisitions/suggestions.md,
/// item 16; doc 05, section 6, rule 3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SuggestedBy {
    /// The library itself.
    Library,
    /// A patron, named for staff who may see patrons.
    Patron(WorklistReader),
    /// A patron, not named: the staff member may not see patrons.
    Withheld,
    /// A patron of a branch whose patrons the account does not see, in words.
    Elsewhere(String),
}

/// One row of the staff worklist (item 16).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorklistLine {
    /// Which suggestion.
    pub id: i64,
    /// The title.
    pub title: String,
    /// The author, if typed.
    pub author: Option<String>,
    /// The ISBN, if typed.
    pub isbn: Option<String>,
    /// The format's icon and label.
    pub format: Option<(&'static str, String)>,
    /// Who made it.
    pub reader: SuggestedBy,
    /// The branch's name.
    pub branch: Option<String>,
    /// The day it was made, as shown.
    pub suggested_on: String,
    /// The manager's login.
    pub manager: Option<String>,
    /// The staff reason.
    pub reason: Option<String>,
    /// Whether staff archived it.
    pub archived: bool,
    /// The fund, as "code – name" (budgets.md, item 21).
    pub fund: Option<String>,
    /// The total with the library's currency code.
    pub total: Option<String>,
}

/// `GET /equipe/aquisicao/sugestoes`: the staff worklist (items 15 to 17, 19 and 20).
#[derive(Template)]
#[template(path = "staff_suggestions.html")]
pub struct StaffSuggestions<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// What the last change did.
    pub notice: Option<Notice>,
    /// The status tabs.
    pub tabs: Vec<WorklistTab>,
    /// The name of the tab shown, sent back with a change.
    pub status: &'static str,
    /// The branches of the filter, the chosen one selected.
    pub branches: Vec<SuggestionChoice>,
    /// Whether archived suggestions show.
    pub archived: bool,
    /// The search box's text; empty without a search (item 25).
    pub search: String,
    /// The tab's address without the search.
    pub clear_url: String,
    /// The funds suggestions name, by budget, for the fund filter (budgets.md, item 21).
    pub funds: Vec<FundGroup>,
    /// The fund filter's value: empty for every fund, `nenhum` or a fund's id.
    pub fund: String,
    /// The rows as a report, for staff with the reports; `None` when they are none or searched.
    pub report: Option<FigureRows>,
    /// The rows of the tab.
    pub rows: Vec<WorklistLine>,
    /// The statuses staff may set.
    pub statuses: Vec<SuggestionChoice>,
    /// The staff reasons.
    pub reasons: Vec<String>,
    /// The staff accounts that may manage suggestions (item 19).
    pub managers: Vec<SuggestionChoice>,
}

/// `GET /equipe/aquisicao/sugestoes/{id}`: one suggestion as the staff open and edit it
/// (item 18).
#[derive(Template)]
#[template(path = "staff_suggestion_edit.html")]
pub struct StaffSuggestionEdit<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// What the last save did.
    pub notice: Option<Notice>,
    /// Which suggestion.
    pub id: i64,
    /// The mark of the suggestion as read, which the form sends back.
    pub read: String,
    /// The title as stored, for the heading.
    pub heading: String,
    /// The status's label and CSS class.
    pub status: (String, &'static str),
    /// Whether staff archived it.
    pub archived: bool,
    /// The staff reason, as it was when chosen.
    pub reason: Option<String>,
    /// Who made it.
    pub reader: SuggestedBy,
    /// What happened to it, one line each, oldest first.
    pub history: Vec<String>,
    /// Every field.
    pub inputs: Vec<SuggestionInput>,
    /// The staff note as stored or typed.
    pub staff_note: String,
    /// The most characters of the staff note.
    pub note_max: usize,
    /// The staff accounts that may manage it, the current one selected.
    pub managers: Vec<SuggestionChoice>,
    /// The fund, price and currency.
    pub cost: SuggestionCostFields,
    /// The worklist's tab of its status.
    pub back_url: String,
}

/// One title somebody asked the library to buy (item 6a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitleAsked {
    /// The title.
    pub title: String,
    /// The author, the publisher and the year, as far as they are known.
    pub by: String,
    /// The day it was asked for.
    pub suggested_on: String,
    /// Where it stands.
    pub status: String,
    /// The class of the status's chip.
    pub status_class: &'static str,
    /// The record that arrived, when the OPAC shows it to anyone.
    pub record: Option<i64>,
}

/// `GET /sugestoes`: the titles people asked the library to buy, never by whom (item 6a).
#[derive(Template)]
#[template(path = "opac_titles_asked.html")]
pub struct OpacTitlesAsked<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// How many there are.
    pub total: String,
    /// Those of the page, newest first.
    pub rows: Vec<TitleAsked>,
    /// The form, for who may suggest.
    pub suggest_url: Option<&'static str>,
    /// The newer page.
    pub previous: Option<String>,
    /// The older page.
    pub next: Option<String>,
}
