// SPDX-License-Identifier: GPL-3.0-or-later
//! Lists in the OPAC: the library's published lists and a patron's own lists
//! (docs/specs/opac/lists.md, items 3, 5, 6, 12, 15, 17 and 18).

use askama::Template;

use crate::{I18n, ListSortChoice, Notice, ResultLine};

/// What a page of titles does with the ones a reader selects.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PickedTitles {
    /// They go to one of the patron's lists (docs/specs/opac/lists.md, item 19).
    pub saving: bool,
    /// Holds are placed on them (docs/specs/opac/patron-account.md, item 23b).
    pub holding: bool,
}

impl PickedTitles {
    /// Whether there is anything to do with a selection, so the rows have checkboxes.
    #[must_use]
    pub const fn any(self) -> bool {
        self.saving || self.holding
    }
}

/// One published list on the OPAC's page of lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpacListLink {
    /// Where its page is.
    pub href: String,
    /// Its name.
    pub name: String,
    /// How many titles the OPAC shows, in words.
    pub titles: String,
}

/// `GET /listas`: the published lists, by name (item 12).
#[derive(Template)]
#[template(path = "opac_lists.html")]
pub struct OpacLists<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The published lists.
    pub lists: Vec<OpacListLink>,
}

/// `GET /listas/{id}`: one page of a published list (items 3, 6 and 12).
#[derive(Template)]
#[template(path = "opac_list.html")]
pub struct OpacList<'a> {
    /// What the page does with the rows selected.
    pub picked: PickedTitles,
    /// Interface texts.
    pub t: &'a I18n,
    /// The list's name.
    pub name: String,
    /// The list's address, without a sort or a page.
    pub href: String,
    /// How many titles it shows, in words.
    pub count: String,
    /// The sorts, the one shown chosen.
    pub sorts: Vec<ListSortChoice>,
    /// The rows of this page, as on the results page.
    pub rows: Vec<ResultLine>,
    /// The previous page, if any.
    pub previous: Option<String>,
    /// The next page, if any.
    pub next: Option<String>,
}

/// One line of a patron's "My lists" (item 15).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnListRow {
    /// Where its page is.
    pub href: String,
    /// Its name.
    pub name: String,
    /// How many titles the OPAC shows, in words.
    pub titles: String,
    /// For a list shared with the patron, who shares it, in words.
    pub owner: Option<String>,
}

/// `GET /conta/listas`: the patron's lists, those shared with them, and "New list"
/// (item 15).
#[derive(Template)]
#[template(path = "opac_own_lists.html")]
pub struct OpacOwnLists<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The account's form token.
    pub csrf: &'a str,
    /// What the last action did, or why it was refused.
    pub notice: Option<Notice>,
    /// The lists the patron owns, by name.
    pub own: Vec<OwnListRow>,
    /// The lists shared with the patron, by name.
    pub shared: Vec<OwnListRow>,
    /// The new list's name, as typed.
    pub name: String,
    /// The new list's sorts, one chosen.
    pub sorts: Vec<ListSortChoice>,
}

/// What the owner of a list may change on its page (item 18).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnListForms {
    /// The name, as stored or as typed.
    pub name: String,
    /// The list's own sorts, one chosen.
    pub sorts: Vec<ListSortChoice>,
    /// Whether the people it is shared with may add and remove titles.
    pub sharees_change: bool,
}

/// A title the patron may take out of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemovableTitle {
    /// The Instance.
    pub instance: i64,
    /// Its title.
    pub title: String,
}

/// `GET /conta/listas/{id}`: one page of a patron's list (items 17 and 18).
#[derive(Template)]
#[template(path = "opac_own_list.html")]
pub struct OpacOwnList<'a> {
    /// What the page does with the rows selected.
    pub picked: PickedTitles,
    /// Interface texts.
    pub t: &'a I18n,
    /// The account's form token.
    pub csrf: &'a str,
    /// What the last action did, or why it was refused.
    pub notice: Option<Notice>,
    /// The list's name.
    pub name: String,
    /// The list's address, without a sort or a page.
    pub href: String,
    /// For a list shared with the patron, who shares it, in words.
    pub owner: Option<String>,
    /// How many titles it shows, in words.
    pub count: String,
    /// The sorts to view it in, the one shown chosen.
    pub sorts: Vec<ListSortChoice>,
    /// The rows of this page, as on the results page.
    pub rows: Vec<ResultLine>,
    /// The previous page, if any.
    pub previous: Option<String>,
    /// The next page, if any.
    pub next: Option<String>,
    /// The owner's forms; `None` for a sharee.
    pub forms: Option<OwnListForms>,
    /// The titles of this page the patron may take out; empty when they may not.
    pub removable: Vec<RemovableTitle>,
    /// "Share", for the owner while the library lets patrons share lists (items 22, 24
    /// and 25).
    pub sharing: Option<OwnListSharing>,
    /// "Leave this list", for a sharee while the library lets patrons share lists
    /// (item 24).
    pub leave: bool,
}

/// The owner's "Share" on a list's page (items 22, 24 and 25).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnListSharing {
    /// The link just made, shown once: the server keeps only its key's hash.
    pub link: Option<String>,
    /// How many links wait, in words; `None` when none does.
    pub waiting: Option<String>,
    /// The people the list is shared with.
    pub sharees: Vec<SharedWith>,
}

/// A person a list is shared with, as its owner sees them (item 24).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedWith {
    /// The patron's number, sent back by the forms.
    pub patron: i64,
    /// Their given name, or a word for a patron without one.
    pub name: String,
    /// "Since …", the day they accepted, in words.
    pub since: String,
    /// What passing the list to them does, in words.
    pub passing: String,
}

/// A list "Save to a list" may add to (item 19).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddingChoice {
    /// The value of its radio button: the list's number.
    pub value: String,
    /// Its name.
    pub name: String,
    /// For a list shared with the patron, who shares it, in words.
    pub owner: Option<String>,
}

/// `GET` and `POST /conta/listas/adicionar`: saving records to one of the patron's lists
/// or to a new one (item 19).
#[derive(Template)]
#[template(path = "opac_list_adding.html")]
pub struct OpacListAdding<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The account's form token.
    pub csrf: &'a str,
    /// Why nothing can be saved yet, or why saving was refused.
    pub notice: Option<Notice>,
    /// The records to save, each with its title; empty when none could be taken.
    pub records: Vec<RemovableTitle>,
    /// The lists the patron may add to.
    pub lists: Vec<AddingChoice>,
    /// The radio button chosen: a list's number, or `nova` for a new list.
    pub chosen: String,
    /// The new list's name, as typed.
    pub name: String,
}

/// A list as an invitation link shows it (item 23).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvitedList {
    /// What the page says about it: who shares it, or only its name.
    pub text: String,
    /// The link's key, which "Accept" sends.
    pub key: String,
}

/// `GET` and `POST /conta/listas/convite`: accepting an invitation link (item 23).
#[derive(Template)]
#[template(path = "opac_list_invitation.html")]
pub struct OpacListInvitation<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The account's form token.
    pub csrf: &'a str,
    /// Why the link cannot be accepted.
    pub notice: Option<Notice>,
    /// The list, while the link can be accepted.
    pub invited: Option<InvitedList>,
    /// The list's page, when the patron owns or shares it already.
    pub href: Option<String>,
}
