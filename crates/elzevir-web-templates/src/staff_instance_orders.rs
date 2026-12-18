// SPDX-License-Identifier: GPL-3.0-or-later
//! The order lines dialog of an Instance block (docs/specs/acquisitions/orders.md,
//! item 24).

use askama::Template;

use crate::{FoundLineRow, I18n};

/// The body of the order lines dialog: every line that buys the Instance, cancelled ones
/// too, by vendor (Koha: the acquisition details of `catalogue/detail.pl`).
#[derive(Template)]
#[template(path = "staff_instance_orders.html")]
pub struct InstanceOrdersDialog<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The Instance's title.
    pub title: String,
    /// Its lines.
    pub rows: Vec<FoundLineRow>,
}

impl InstanceOrdersDialog<'_> {
    /// "2 order lines".
    #[must_use]
    pub fn total_text(&self) -> String {
        self.t.get_numbers(
            "instance-orders-total",
            &[("count", u64::try_from(self.rows.len()).unwrap_or(u64::MAX))],
        )
    }
}
