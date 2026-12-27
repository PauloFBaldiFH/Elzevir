// SPDX-License-Identifier: GPL-3.0-or-later
//! The purchase suggestions and subscriptions a library keeps to who works at their branch
//! (docs/specs/operations/staff-profiles.md, item 42e). The Items are in
//! [`crate::items_apart`].

use elzevir_app::commands::WriteCommand;
use elzevir_app::purchase_suggestions::{SuggestionCommand, SuggestionId, SuggestionRefusal};
use elzevir_app::routing_lists::RoutingListRefusal;
use elzevir_app::serial_issues::{IssueCommand, IssueRefusal};
use elzevir_app::staff_profiles::Reach;
use elzevir_app::subscriptions::{SubscriptionCommand, SubscriptionId, SubscriptionRefusal};
use elzevir_domain::catalog::BranchId;
use rusqlite::{Connection, OptionalExtension};

use crate::items_apart::kept_to;
use crate::staff_profiles::Failed;
use crate::{StoreError, WriteTx};

/// Refuses a change to a suggestion or to a subscription of a branch where the sender does
/// not work, when the library keeps its branches apart. What is of no branch is of the
/// whole network, and one that is not there is refused by its own command.
///
/// Koha: `Koha::Suggestions->search_limited` and `C4::Serials::can_edit_subscription`,
/// both by `IndependentBranches`.
pub(crate) fn check(tx: &WriteTx<'_>, command: &WriteCommand) -> Result<(), Failed> {
    let connection = tx.connection();
    match command {
        WriteCommand::PurchaseSuggestions(command) => {
            let suggestions = suggestions_of(command);
            if !suggestions.is_empty() {
                let reach = kept_to(tx)?;
                for id in suggestions {
                    if outside(connection, &reach, SUGGESTION, id.0)? {
                        let refusal = SuggestionRefusal::OtherBranch;
                        return Err(crate::purchase_suggestions::refused(refusal));
                    }
                }
            }
        }
        WriteCommand::Subscriptions(command) => {
            let (subscriptions, branch) = subscriptions_of(command);
            if !subscriptions.is_empty() || branch.is_some() {
                let reach = kept_to(tx)?;
                let mut away = branch.is_some_and(|branch| !reach.covers(branch));
                for id in subscriptions {
                    away = away || outside(connection, &reach, SUBSCRIPTION, id.0)?;
                }
                if away {
                    let refusal = SubscriptionRefusal::OtherBranch;
                    return Err(crate::subscriptions::refused(refusal));
                }
            }
        }
        WriteCommand::Issues(
            IssueCommand::Change { subscription, .. }
            | IssueCommand::Add { subscription, .. }
            | IssueCommand::Delete { subscription, .. }
            | IssueCommand::Generate { subscription, .. },
        ) => {
            if outside(connection, &kept_to(tx)?, SUBSCRIPTION, subscription.0)? {
                return Err(crate::serial_issues::refused(IssueRefusal::OtherBranch));
            }
        }
        WriteCommand::RoutingLists(command) => {
            let id = command.subscription.0;
            if outside(connection, &kept_to(tx)?, SUBSCRIPTION, id)? {
                let refusal = RoutingListRefusal::OtherBranch;
                return Err(crate::routing_lists::refused(refusal));
            }
        }
        _ => {}
    }
    Ok(())
}

const SUGGESTION: &str = "SELECT branch_id FROM suggestions WHERE id = ?1";
const SUBSCRIPTION: &str = "SELECT branch_id FROM subscriptions WHERE id = ?1";

/// Whether what `sql` finds by `id` is of a branch out of `reach`.
fn outside(
    connection: &Connection,
    reach: &Reach,
    sql: &'static str,
    id: i64,
) -> Result<bool, StoreError> {
    if *reach == Reach::Everywhere {
        return Ok(false);
    }
    let branch: Option<i64> = connection
        .prepare_cached(sql)?
        .query_row([id], |row| row.get(0))
        .optional()?
        .flatten();
    Ok(branch.is_some_and(|branch| !reach.covers(BranchId(branch))))
}

/// The suggestions a staff command changes; a new one is of whoever suggests it.
fn suggestions_of(command: &SuggestionCommand) -> &[SuggestionId] {
    match command {
        SuggestionCommand::Delete { id, .. } => std::slice::from_ref(id),
        SuggestionCommand::Batch(batch) => &batch.ids,
        SuggestionCommand::Update(update) => std::slice::from_ref(&update.id),
        SuggestionCommand::Create(_)
        | SuggestionCommand::ChangeReason(_)
        | SuggestionCommand::MigrateKoha(_)
        | SuggestionCommand::Told(_) => &[],
    }
}

/// The subscriptions a command changes, and the branch it leaves one at. Undoing or calling
/// off a batch only puts back what its own sender could change.
fn subscriptions_of(command: &SubscriptionCommand) -> (Vec<SubscriptionId>, Option<BranchId>) {
    match command {
        SubscriptionCommand::Create { draft } => (Vec::new(), Some(draft.branch)),
        SubscriptionCommand::Edit { id, draft, .. } => (vec![*id], Some(draft.branch)),
        SubscriptionCommand::Delete { id, .. }
        | SubscriptionCommand::EditHistory { id, .. }
        | SubscriptionCommand::Renew { id, .. }
        | SubscriptionCommand::Close { id, .. }
        | SubscriptionCommand::Reopen { id, .. } => (vec![*id], None),
        SubscriptionCommand::ChangeSeveral(batch)
        | SubscriptionCommand::PlanSeveral { batch, .. } => {
            (batch.picked.iter().map(|picked| picked.id).collect(), None)
        }
        _ => (Vec::new(), None),
    }
}

/// The branches whose suggestions `actor` finds, as a JSON array; `None` for every one.
pub(crate) fn suggestions_seen_by(
    connection: &Connection,
    actor: i64,
) -> Result<Option<String>, StoreError> {
    let reach = crate::items_apart::kept_to_actor(connection, actor)?;
    Ok(crate::patron_sight::branches(&reach))
}
