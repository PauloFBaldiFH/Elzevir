// SPDX-License-Identifier: GPL-3.0-or-later
//! The columns the migrations of a network of branches add, out of `schema.rs` for its size.

use rusqlite::Connection;

use super::{
    BRANCH_PAGE_VERSION, DESIGNATIONS_VERSION, GROUP_STAFF_VERSION, HOLD_BRANCH_VERSION,
    HOLDS_PER_ITEM_VERSION, ITEM_PLACE_VERSION, KEPT_ITEMS_VERSION, LATE_TRANSFER_VERSION,
    LOAN_BRANCH_VERSION, LOSS_BRANCH_VERSION, NOTICE_BRANCH_VERSION, OFFLINE_CHOICES_VERSION,
    OPENING_BRANCH_VERSION, OTHER_BRANCH_HOLDS_VERSION, OWN_BRANCH_VERSION,
    PATRON_SUGGESTIONS_VERSION, PULL_ORDER_VERSION, RENEWAL_BRANCH_VERSION,
    RESULTS_AND_SENDING_VERSION, RETURN_BRANCH_VERSION, SEARCH_PLACE_VERSION,
    SESSION_BRANCH_VERSION, add_portal_columns,
};
use crate::StoreError;

/// The columns of what a library of several branches chooses for its staff (staff-profiles.md,
/// items 57 to 61), and of the suggestions of patrons (bar-suggestions.md, item 16)
/// and of when a hold queue is long (policy-choices.md, item 74), and of the desks without the
/// server (items 75 and 76 there), one arm for each migration, in order.
pub(super) fn add_choice_columns(connection: &Connection, version: i64) -> Result<(), StoreError> {
    match version {
        SESSION_BRANCH_VERSION => {
            crate::circulation_columns::add_session_branch_columns(connection)?;
        }
        OPENING_BRANCH_VERSION => {
            crate::circulation_columns::add_opening_branch_columns(connection)?;
        }
        PATRON_SUGGESTIONS_VERSION => {
            crate::circulation_columns::add_patron_suggestions_column(connection)?;
        }
        HOLDS_PER_ITEM_VERSION => {
            crate::circulation_columns::add_holds_per_item_column(connection)?;
        }
        OFFLINE_CHOICES_VERSION => crate::circulation_columns::add_offline_columns(connection)?,
        OWN_BRANCH_VERSION => crate::circulation_columns::add_own_branch_columns(connection)?,
        KEPT_ITEMS_VERSION => crate::circulation_columns::add_kept_items_column(connection)?,
        LOAN_BRANCH_VERSION => {
            crate::circulation_columns::add_loan_branch_columns(connection)?;
        }
        HOLD_BRANCH_VERSION => crate::circulation_columns::add_hold_branch_column(connection)?,
        RETURN_BRANCH_VERSION => {
            crate::circulation_columns::add_return_branch_columns(connection)?;
        }
        LOSS_BRANCH_VERSION => crate::circulation_columns::add_loss_branch_columns(connection)?,
        RENEWAL_BRANCH_VERSION => crate::loan_renewals::add_counted_branch(connection)?,
        DESIGNATIONS_VERSION => crate::circulation_columns::add_pull_by_column(connection)?,
        PULL_ORDER_VERSION => crate::circulation_columns::add_pull_order_columns(connection)?,
        GROUP_STAFF_VERSION => {
            crate::circulation_columns::add_group_staff_columns(connection)?;
        }
        BRANCH_PAGE_VERSION => {
            crate::circulation_columns::add_branch_page_columns(connection)?;
        }
        SEARCH_PLACE_VERSION => {
            crate::circulation_columns::add_search_place_columns(connection)?;
        }
        RESULTS_AND_SENDING_VERSION => {
            crate::circulation_columns::add_results_and_sending_columns(connection)?;
        }
        ITEM_PLACE_VERSION => {
            crate::circulation_columns::add_item_place_columns(connection)?;
        }
        NOTICE_BRANCH_VERSION => {
            crate::circulation_columns::add_notice_branch_columns(connection)?;
        }
        LATE_TRANSFER_VERSION => {
            crate::circulation_columns::add_late_transfer_column(connection)?;
        }
        OTHER_BRANCH_HOLDS_VERSION => {
            crate::circulation_columns::add_other_branch_holds_column(connection)?;
        }
        _ => {}
    }
    add_portal_columns(connection, version)
}
