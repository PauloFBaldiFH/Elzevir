// SPDX-License-Identifier: GPL-3.0-or-later
//! The pages of basket groups (docs/specs/acquisitions/orders.md, item 9): a vendor's groups,
//! and one group's form or, once closed, its facts.

use askama::Template;

use crate::{BasketChoice, BasketFact, EdiGroupOrders, I18n, Notice, OrderSheetChoice};

/// One group on a vendor's groups page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BasketGroupRow {
    /// Where its page is.
    pub href: String,
    /// Its name.
    pub name: String,
    /// How many baskets it holds, in words.
    pub baskets: String,
    /// Where its Items are delivered, in words.
    pub delivery: String,
    /// Open or closed, in words.
    pub state: String,
    /// Whether it is closed.
    pub closed: bool,
}

/// A vendor's basket groups, open ones first.
#[derive(Template)]
#[template(path = "staff_basket_groups.html")]
pub struct StaffBasketGroups<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The page's heading, naming the vendor.
    pub heading: String,
    /// Where the vendor's baskets are.
    pub baskets_page: String,
    /// Where a new group starts.
    pub new_group: String,
    /// What the last change did, such as deleting a group.
    pub notices: Vec<Notice>,
    /// The groups.
    pub rows: Vec<BasketGroupRow>,
}

/// A group's form, as typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BasketGroupForm {
    /// Where it posts.
    pub action: String,
    /// The version read, for a group that exists.
    pub row_version: Option<i64>,
    /// The name as typed.
    pub name: String,
    /// The branch billed.
    pub billing_branches: Vec<BasketChoice>,
    /// The branch the Items go to.
    pub delivery_branches: Vec<BasketChoice>,
    /// The place typed out, in place of a branch.
    pub delivery_place: String,
    /// The comment on the delivery.
    pub delivery_comment: String,
    /// The closed baskets offered: the group's own and those in no group.
    pub baskets: Vec<BasketChoice>,
    /// Whether the group is closed once saved.
    pub close: bool,
    /// The field a refusal names, to mark it.
    pub refused_field: Option<&'static str>,
}

impl BasketGroupForm {
    /// Whether the refusal names `field`.
    #[must_use]
    pub fn refused(&self, field: &str) -> bool {
        self.refused_field == Some(field)
    }
}

/// A basket of a closed group, linked to its page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupBasketLink {
    /// Where its page is.
    pub href: String,
    /// Its name.
    pub name: String,
}

/// The buttons of a stored group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupActions {
    /// The version read.
    pub row_version: i64,
    /// Where the order's PDF is, for a closed group when a printer is connected.
    pub print: Option<String>,
    /// Where closing posts, for an open group.
    pub close: Option<String>,
    /// Where reopening posts, for a closed group.
    pub reopen: Option<String>,
    /// Where deleting posts.
    pub delete: String,
}

/// A new group's form, or a stored group: its form while open, its facts once closed.
#[derive(Template)]
#[template(path = "staff_basket_group.html")]
pub struct StaffBasketGroup<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's form token.
    pub csrf: String,
    /// The page's heading.
    pub heading: String,
    /// Where the vendor's groups are.
    pub groups_page: String,
    /// The vendor's name.
    pub vendor: String,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// The form, for a new or open group.
    pub form: Option<BasketGroupForm>,
    /// The facts of a closed group.
    pub facts: Vec<BasketFact>,
    /// The baskets of a closed group.
    pub baskets: Vec<GroupBasketLink>,
    /// The buttons of a stored group.
    pub actions: Option<GroupActions>,
    /// The form that writes a closed group's lines to a spreadsheet (order-sheets.md,
    /// item 9).
    pub sheet: Option<OrderSheetChoice>,
    /// The orders of a closed group by EDIFACT (edifact.md, item 99).
    pub edi: Option<EdiGroupOrders>,
    /// Whether closing may go on to the order's PDF, a printer being connected.
    pub print_on_close: bool,
}
