// SPDX-License-Identifier: GPL-3.0-or-later
//! The transfers page: sending an Item by hand and the transfers to receive
//! (docs/specs/circulation/transfers.md).

use askama::Template;

use crate::Notice;
use crate::{DeskOption, I18n};

/// What waits at a branch, in numbers.
pub struct NetworkRow {
    /// The branch.
    pub branch: i64,
    /// Its name.
    pub name: String,
    /// The holds it is to pull the copy of.
    pub to_pull: u32,
    /// The Items it is to send on a rotation; none with the module off.
    pub rotating: Option<usize>,
    /// The Items sent from it on no shipment.
    pub unlisted: u32,
    /// The Items on their way to it.
    pub coming: usize,
    /// Those of them that are late.
    pub late: usize,
}

/// The transfers page.
#[derive(Template)]
#[template(path = "staff_transfers.html")]
pub struct StaffTransfers<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The branches the desk may be at, and the one it is at.
    pub desks: Vec<DeskOption>,
    /// The branches an Item may go to, the last chosen selected.
    pub destinations: Vec<DeskOption>,
    /// What the last action did.
    pub notices: Vec<Notice>,
    /// The barcode just read, when it was refused: the field is already empty.
    pub refused: Option<String>,
    /// The barcode to send anyway, when a hold held it back.
    pub anyway: Option<String>,
    /// The transfers on their way to the desk's branch.
    pub incoming: Vec<IncomingRow>,
    /// What waits at each branch; empty with a single one.
    pub network: Vec<NetworkRow>,
    /// Whether one branch pulls for each hold, so that each has a number to pull.
    pub one_pulls: bool,
    /// Whether the account sends Items on a rotation.
    pub sends_on_rotation: bool,
}

/// One transfer to receive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncomingRow {
    /// The transfer's number, for cancelling it.
    pub id: i64,
    /// The Item's barcode, or a dash.
    pub barcode: String,
    /// The title.
    pub title: String,
    /// The call number, or a dash.
    pub call_number: String,
    /// Where it comes from.
    pub from: String,
    /// When it was sent, as shown.
    pub sent: String,
    /// Why it travels, as shown.
    pub reason: String,
    /// Whether it is late.
    pub late: bool,
}

/// The groups of branches (docs/specs/operations/branch-groups.md).
#[derive(Template)]
#[template(path = "staff_branch_groups.html")]
pub struct StaffBranchGroups<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// A form for each group, by name, then the form of a new one.
    pub groups: Vec<BranchGroupForm>,
    /// What the last change did.
    pub notices: Vec<Notice>,
}

/// The form of a group.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is one purpose of the group, chosen apart from the others"
)]
pub struct BranchGroupForm {
    /// The group, or none for a new one.
    pub id: Option<i64>,
    /// Its name.
    pub name: String,
    /// The branches in it, as the page says them.
    pub members: String,
    /// Whether they share holds.
    pub holds: bool,
    /// Whether they share returns.
    pub returns: bool,
    /// Whether the public may search only in them.
    pub public_search: bool,
    /// Whether the staff may.
    pub staff_search: bool,
    /// Whether their staff see each other's patrons.
    pub patrons_seen: bool,
    /// Whether their staff change only their Items.
    pub items_changed: bool,
    /// Every branch.
    pub branches: Vec<BranchChoice>,
    /// Whether the form is open, as after a refusal.
    pub open: bool,
}

impl BranchGroupForm {
    /// What its branches do together, as the page says it.
    #[must_use]
    pub fn does(&self, t: &I18n) -> String {
        let said: Vec<String> = [
            (self.holds, "branch-groups-shares-holds"),
            (self.returns, "branch-groups-shares-returns"),
            (
                self.public_search || self.staff_search,
                "branch-groups-searched",
            ),
            (self.patrons_seen, "branch-groups-patrons"),
            (self.items_changed, "branch-groups-items"),
        ]
        .into_iter()
        .filter(|(does, _)| *does)
        .map(|(_, key)| t.get(key))
        .collect();
        if said.is_empty() {
            return t.get("branch-groups-shares-nothing");
        }
        said.join(", ")
    }
}

/// A branch in the form of a group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchChoice {
    /// The branch.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// Whether it is in the group.
    pub chosen: bool,
}

/// The order in which the branches are asked for the copy of a hold
/// (docs/specs/circulation/holds-to-pull.md, item 21).
#[derive(Template)]
#[template(path = "staff_pull_order.html")]
pub struct StaffPullOrder<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// Why the order decides nothing today, when it does not.
    pub unused: Option<String>,
    /// The branches, in their order.
    pub rows: Vec<PullOrderRow>,
    /// What the last change did.
    pub notices: Vec<Notice>,
}

/// A branch and its place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullOrderRow {
    /// The branch.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// Its place, from 1.
    pub place: usize,
    /// What the field is called.
    pub label: String,
}

/// The branch transfer limits of one policy (docs/specs/circulation/transfers.md,
/// item 10).
#[derive(Template)]
#[template(path = "staff_transfer_limits.html")]
pub struct StaffTransferLimits<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The policies, the one shown selected.
    pub policies: Vec<DeskOption>,
    /// The policy shown.
    pub policy: i64,
    /// The branches, as the columns: where an Item goes.
    pub destinations: Vec<String>,
    /// How many Items of the policy each branch is for.
    pub item_limits: Vec<ItemLimitField>,
    /// The mark of the limits of Items by branch.
    pub items_read: String,
    /// Whether the library follows those limits.
    pub follows_item_limits: bool,
    /// One row per branch an Item leaves from.
    pub rows: Vec<LimitRow>,
    /// The mark of the limits as read, which the form sends back.
    pub read: String,
    /// What the last change did.
    pub notices: Vec<Notice>,
}

/// How many Items of a policy a branch is for (docs/specs/circulation/rotation.md, item 20).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemLimitField {
    /// The branch.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// The limit, as typed; empty for none.
    pub most: String,
}

/// The branch an Item leaves from, and whether it may go to each branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LimitRow {
    /// The branch's name.
    pub from: String,
    /// One cell per destination, in the order of the columns.
    pub cells: Vec<LimitCell>,
}

/// One pair of branches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LimitCell {
    /// The branch itself: an Item may always stay.
    Same,
    /// Another branch, as the form names it (`FROM-TO`), and whether Items may go.
    Pair {
        /// The checkbox value.
        key: String,
        /// Not limited.
        allowed: bool,
        /// The pair, as read aloud: from and to.
        label: String,
    },
}
