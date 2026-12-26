// SPDX-License-Identifier: GPL-3.0-or-later
//! The shipments between branches (docs/specs/circulation/transfers.md, items 18 to 24).

use askama::Template;

use crate::{DeskOption, I18n, Notice};

/// The shipments of a branch.
#[derive(Template)]
#[template(path = "staff_branch_shipments.html")]
pub struct StaffBranchShipments<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's token.
    pub csrf: &'a str,
    /// What was just done, or refused.
    pub notices: Vec<Notice>,
    /// The branches, the one of the page selected.
    pub desks: Vec<DeskOption>,
    /// The branch of the page.
    pub branch: i64,
    /// How many Items are to leave.
    pub to_ship_total: String,
    /// What is to leave, by destination.
    pub to_ship: Vec<ShipmentsTo>,
    /// The shipments on their way to the branch.
    pub coming: Vec<ShipmentView>,
    /// Those on their way from it.
    pub leaving: Vec<ShipmentView>,
    /// The latest finished ones.
    pub finished: Vec<ShipmentView>,
}

/// One shipment with its list, on the screen and on paper.
#[derive(Template)]
#[template(path = "staff_branch_shipment.html")]
pub struct StaffBranchShipment<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's token.
    pub csrf: &'a str,
    /// What was just done, or refused.
    pub notices: Vec<Notice>,
    /// The shipments of the destination.
    pub back_url: String,
    /// The desk where its barcodes are read.
    pub checkin_url: &'static str,
    /// The shipment.
    pub shipment: ShipmentView,
    /// Whether it may still be undone.
    pub may_undo: bool,
    /// Whether the destination may close it.
    pub may_close: bool,
    /// Its list.
    pub lines: Vec<ShipmentLineView>,
    /// What came with it and is on no list.
    pub unlisted: Vec<ShipmentItemView>,
}

/// What is to leave for a branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShipmentsTo {
    /// The branch.
    pub to: i64,
    /// Its heading.
    pub heading: String,
    /// The transfers with their Items.
    pub items: Vec<(i64, ShipmentItemView)>,
}

/// A shipment in a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShipmentView {
    /// The shipment.
    pub id: i64,
    /// Its page.
    pub url: String,
    /// Its name, with its number.
    pub name: String,
    /// From where to where.
    pub way: String,
    /// When it left, and who formed it.
    pub sent: String,
    /// How many of its Items were read.
    pub progress: String,
    /// How many are missing, once it is closed.
    pub missing: Option<String>,
}

/// An Item of a shipment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShipmentItemView {
    /// Its barcode.
    pub barcode: String,
    /// Its title.
    pub title: String,
    /// Its call number.
    pub call_number: String,
    /// Why it travels.
    pub reason: String,
}

/// An Item on the list of a shipment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShipmentLineView {
    /// The Item.
    pub item: ShipmentItemView,
    /// Whether it was read at the destination.
    pub arrived: bool,
    /// Where it stands, in words.
    pub state: String,
}
