// SPDX-License-Identifier: GPL-3.0-or-later
//! The status of an Item at the desk and the names of the status numbers
//! (docs/specs/circulation/lost-items.md, items 2 and 3), and the reasons for cancelling a
//! hold (docs/specs/circulation/holds.md, item 20).

use askama::Template;

use crate::{Choice, ChoiceGroup, ContentChoice, I18n, Notice};

/// The page of an Item's statuses.
#[derive(Template)]
#[template(path = "staff_item_status.html")]
pub struct StaffItemStatus<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The barcode asked for, as typed.
    pub barcode: &'a str,
    /// What the last change did, or why the barcode was not found.
    pub notices: Vec<Notice>,
    /// The Item, when the barcode found one.
    pub item: Option<ItemStatusView>,
    /// Who returned it last, for who may see patrons (docs/specs/circulation/lgpd.md, item
    /// 57).
    pub last_borrowers: Vec<LastBorrowerLine>,
}

/// One of the patrons who returned the Item last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastBorrowerLine {
    /// Their record.
    pub record: String,
    /// Their name and card number.
    pub name: String,
    /// "Returned on D".
    pub returned: String,
}

/// The Item as the page shows it, without its patron.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemStatusView {
    /// Its History (docs/specs/catalog/history.md, section 6).
    pub history: String,
    /// The page of its pieces (docs/specs/circulation/kits.md).
    pub pieces: String,
    /// Its barcode.
    pub barcode: String,
    /// The title.
    pub title: String,
    /// The call number, or empty.
    pub call_number: String,
    /// Where it is.
    pub holding: String,
    /// "On loan until D", or empty.
    pub loan: String,
    /// What to ask when it is lost, when it is on loan and nothing says what it is worth.
    pub worth: Option<LossWorth>,
    /// Lost, damaged and withdrawn.
    pub statuses: Vec<StatusForm>,
}

/// The amount a loss would charge, for a person to confirm
/// (docs/specs/circulation/lost-items.md, item 4b).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LossWorth {
    /// What the Item cost, or empty.
    pub suggested: String,
    /// Why it is asked.
    pub hint: String,
}

/// One status and the selection that changes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusForm {
    /// The kind's stored code, sent back with the form.
    pub kind: &'static str,
    /// The kind's name.
    pub name: String,
    /// The current number.
    pub current: i64,
    /// The current status as read: its name, and since when.
    pub shown: String,
    /// The numbers to choose from, with their names; 0 first.
    pub options: Vec<(i64, String)>,
}

/// The names of the status numbers.
#[derive(Template)]
#[template(path = "staff_status_names.html")]
pub struct StaffStatusNames<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// Each kind, with its names.
    pub kinds: Vec<StatusKindNames>,
    /// The status an Item gets when it passes the desk.
    pub desk: DeskStatusPart,
    /// Where an Item is kept once it passes the desk.
    pub shelves: ShelfRulePart,
    /// The Items whose loans are not renewed.
    pub renewals: NoRenewalPart,
}

/// The Items whose loans are not renewed (docs/specs/circulation/renewal.md, item 9b).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoRenewalPart {
    /// What the Items have, as the form sends it, and in words.
    pub lines: Vec<(String, String)>,
    /// What may be chosen, by kind.
    pub options: Vec<ChoiceGroup>,
    /// Whether what was chosen was refused, so the field takes the focus.
    pub refused: bool,
    /// Why the account cannot change the list.
    pub locked: Option<String>,
}

/// The rules of where an Item is kept once it passes the desk
/// (docs/specs/circulation/lost-items.md, item 2b).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShelfRulePart {
    /// The rules, by branch.
    pub lines: Vec<ShelfRuleLine>,
    /// Whether the form starts with the checkout, and not the check-in.
    pub lending: bool,
    /// The Items, by branch.
    pub from: Vec<ChoiceGroup>,
    /// The locations, by branch.
    pub to: Vec<ChoiceGroup>,
    /// The places every branch has: the Item's own location, and none.
    pub anywhere: Vec<ContentChoice>,
    /// Whether the form starts with the Items only passing through.
    pub passing: bool,
    /// Whether what was typed was refused, so the first field takes the focus.
    pub refused: bool,
    /// Why the account cannot change them.
    pub locked: Option<String>,
}

/// One rule of where an Item is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShelfRuleLine {
    /// The moment, as the form sends it.
    pub moment: &'static str,
    /// The moment, by name.
    pub moment_name: String,
    /// The branch, by name.
    pub branch_name: String,
    /// The Items, as the form sends them.
    pub items: String,
    /// The location they are in, by name.
    pub items_name: String,
    /// Where they go, by name.
    pub to_name: String,
}

/// The rules of the status an Item gets when it passes the desk
/// (docs/specs/circulation/lost-items.md, item 2a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeskStatusPart {
    /// The rules.
    pub lines: Vec<DeskStatusLine>,
    /// Whether the form starts with the checkout, and not the check-in.
    pub lending: bool,
    /// The policies, "any" first.
    pub policies: Vec<Choice>,
    /// The status the Item has.
    pub from: Vec<Choice>,
    /// The status it gets.
    pub to: Vec<Choice>,
    /// The statuses whose Items fill no hold, by number and name.
    pub without_holds: Vec<(i64, String)>,
    /// The number of status refused for them, as typed.
    pub typed_status: String,
    /// The statuses whose Items are read at the library, by number and name
    /// (docs/specs/opac/search-and-record.md, item 4a).
    pub read_here: Vec<(i64, String)>,
    /// The number of status refused for them, as typed.
    pub typed_reading: String,
    /// Whether the form starts with only telling the staff.
    pub only_tell: bool,
    /// Whether what was typed was refused, so the first field takes the focus.
    pub refused: bool,
    /// Why the account cannot change them.
    pub locked: Option<String>,
}

/// One rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeskStatusLine {
    /// The moment, as the form sends it.
    pub moment: &'static str,
    /// The moment, by name.
    pub moment_name: String,
    /// The policy, `0` for all.
    pub policy: i64,
    /// The policy, by name.
    pub policy_name: String,
    /// The number of the status the Item has.
    pub from: i64,
    /// Its name.
    pub from_name: String,
    /// The name of the status it gets, or that the staff are only told.
    pub to_name: String,
}

/// The names of one kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusKindNames {
    /// The kind's stored code.
    pub kind: &'static str,
    /// The kind's generic name.
    pub name: String,
    /// Each named number.
    pub names: Vec<(i64, String)>,
}

/// The reasons a cancellation of a hold may give.
#[derive(Template)]
#[template(path = "staff_hold_reasons.html")]
pub struct StaffHoldReasons<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// Each reason, by id and name.
    pub reasons: Vec<(i64, String)>,
}
