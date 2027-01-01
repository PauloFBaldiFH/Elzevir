// SPDX-License-Identifier: GPL-3.0-or-later
//! The branch that pulls for each hold, kept beside the hold
//! (docs/adr/0033-which-branch-pulls-a-hold.md; docs/specs/circulation/holds-to-pull.md, items
//! 16 to 20).
//!
//! The triggers of `hold_designations.sql` note the Instances whose holds or Items changed,
//! [`announce`] turns the notes into effects of the command, and the server answers them
//! with `circ.designate_holds`, which writes only what moved.

use std::collections::BTreeSet;

use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::holds_to_pull::{PullOrderChange, PullOrderRefusal};
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, PolicyId};
use elzevir_domain::circulation_rules::CirculationRule;
use elzevir_domain::hold::{HoldId, HoldItem, QueueState, QueuedHold, serves_from_shelf};
use elzevir_domain::hold_designation::{
    Branches, Reason, WaitingHold, designate, reason_from_name, shuffled_for,
};
use elzevir_domain::holds_to_pull::{Designated, PullBy, policy_fills_holds};
use elzevir_domain::policy::CirculationPolicy;
use elzevir_domain::rule_branch::ItemPlaces;
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, params};

use crate::cached::CachedStatements;
use crate::circulation_rules::read_rules;
use crate::course_rules::current_policy;
use crate::writer::WriteTx;
use crate::{CommandFailed, ElzevirStore, StoreError};

/// The effect that asks for the branches of the holds of an Instance.
pub(crate) const DESIGNATE_HOLDS: &str = "circ.designate_holds";

/// Turns the Instances noted during this command into effects of the command, those with a
/// hold in the queue, in a library where one branch pulls; and forgets them.
///
/// # Errors
/// The effects could not be written.
pub(crate) fn announce(tx: &WriteTx<'_>) -> Result<(), StoreError> {
    let connection = tx.connection();
    let waiting: bool = connection
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM designation_changes c
                            JOIN holds h ON h.instance_id = c.instance_id
                            WHERE h.found IS NULL)",
        )?
        .query_row([], |row| row.get(0))?;
    if waiting && tx.circulation_policy()?.pull_by().value == PullBy::OneBranch {
        connection.execute_cached(
            "INSERT INTO effect_outbox (audit_seq, kind, payload)
             SELECT ?1, ?2, json_object('instance', instance_id)
             FROM designation_changes c
             WHERE EXISTS (SELECT 1 FROM holds h
                           WHERE h.instance_id = c.instance_id AND h.found IS NULL)
             ORDER BY instance_id",
            params![tx.audit_seq(), DESIGNATE_HOLDS],
        )?;
    }
    connection.execute_cached("DELETE FROM designation_changes", [])?;
    Ok(())
}

/// What a hold has: the branch, or none, and the name of what chose it.
type Kept = (Option<BranchId>, &'static str);

/// What to write for a hold of the queue.
struct Answer {
    hold: HoldId,
    now: Kept,
    /// Whether that is not what the hold has.
    moved: bool,
}

/// Every branch, in the order in which they are asked: the ones without a place come last, as
/// they were registered.
pub(crate) fn order(connection: &Connection) -> rusqlite::Result<Vec<BranchId>> {
    connection
        .prepare_cached(
            "SELECT b.id FROM branches b LEFT JOIN hold_pull_order o ON o.branch_id = b.id
             ORDER BY o.place IS NULL, o.place, b.id",
        )?
        .query_map([], |row| row.get(0).map(BranchId))?
        .collect()
}

/// Whether the network has an order of its own.
pub(crate) fn has_order(connection: &Connection) -> rusqlite::Result<bool> {
    connection.query_row("SELECT EXISTS (SELECT 1 FROM hold_pull_order)", [], |row| {
        row.get(0)
    })
}

/// Writes the order, and answers the names of the branches it leaves out, which are asked last.
pub(crate) fn store_order(
    connection: &Connection,
    order: &[BranchId],
) -> rusqlite::Result<Vec<String>> {
    connection.execute("DELETE FROM hold_pull_order", [])?;
    let mut insert = connection
        .prepare_cached("INSERT INTO hold_pull_order (place, branch_id) VALUES (?1, ?2)")?;
    for (place, branch) in (1_i64..).zip(order) {
        insert.execute([place, branch.0])?;
    }
    connection
        .prepare_cached(
            "SELECT name FROM branches WHERE id NOT IN (SELECT branch_id FROM hold_pull_order)
             ORDER BY name COLLATE NAMES, id",
        )?
        .query_map([], |row| row.get(0))?
        .collect()
}

/// Applies `circ.set_pull_order`.
pub(crate) fn set_order(
    connection: &Connection,
    change: &PullOrderChange,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let known: BTreeSet<BranchId> = crate::holds::branches(connection)
        .map_err(StoreError::from)?
        .into_iter()
        .collect();
    let asked: BTreeSet<BranchId> = change.order.iter().copied().collect();
    if asked.len() != change.order.len() || !asked.is_subset(&known) {
        return Err(CommandFailed::Rejected(WriteRefusal::Circulation(
            CirculationRefusal::PullOrder(PullOrderRefusal::UnknownBranch),
        )));
    }
    store_order(connection, &change.order).map_err(StoreError::from)?;
    Ok(WriteOutput::Circulation(CirculationOutput::PullOrderSet))
}

/// What every title is answered with, read once.
struct Network {
    rules: Vec<CirculationRule>,
    order: Vec<BranchId>,
    /// The branches left out for being closed today.
    closed: BTreeSet<BranchId>,
}

impl Network {
    fn read(
        connection: &Connection,
        (today, policy): (Date, &CirculationPolicy),
    ) -> rusqlite::Result<Self> {
        let order = order(connection)?;
        let mut closed = BTreeSet::new();
        if policy.pull_skips_closed().value {
            for branch in &order {
                if crate::calendar::read_calendar(connection, branch.0)?.is_closed(today) {
                    closed.insert(*branch);
                }
            }
        }
        Ok(Self {
            rules: read_rules(connection)?,
            order,
            closed,
        })
    }
}

/// The Items of `instance` on the shelf that fill holds (holds-to-pull.md, item 2).
fn on_shelf(
    connection: &Connection,
    instance: InstanceId,
    rules: &[CirculationRule],
    (today, policy): (Date, &CirculationPolicy),
) -> rusqlite::Result<Vec<HoldItem>> {
    let mut statement = connection.prepare_cached(
        "SELECT i.id, i.home_branch, i.holding_branch, i.policy_id
         FROM items i
         WHERE i.instance_id = ?1 AND i.lost = 0 AND i.withdrawn = 0 AND i.not_for_loan = 0
           AND (i.damaged = 0 OR ?2)
           AND NOT EXISTS (SELECT 1 FROM items_not_found m WHERE m.item_id = i.id)
           AND NOT EXISTS (SELECT 1 FROM items_out l WHERE l.item_id = i.id)
           AND NOT EXISTS (SELECT 1 FROM transfers t
                           WHERE t.item_id = i.id AND t.arrived_at IS NULL)
           AND NOT EXISTS (SELECT 1 FROM holds w WHERE w.item_id = i.id AND w.found = 'W')
         ORDER BY i.id",
    )?;
    let mut items: Vec<HoldItem> = statement
        .query_map(
            params![instance.0, policy.holds_on_damaged_items().value],
            |row| {
                let id = ItemId(row.get(0)?);
                Ok(HoldItem {
                    id,
                    home: BranchId(row.get(1)?),
                    holding: BranchId(row.get(2)?),
                    policy: current_policy(connection, id, PolicyId(row.get(3)?), today)?,
                })
            },
        )?
        .collect::<rusqlite::Result<_>>()?;
    items.retain(|item| policy_fills_holds(rules, item.policy));
    Ok(items)
}

/// What `hold` has now.
fn kept(connection: &Connection, hold: HoldId) -> rusqlite::Result<Option<Kept>> {
    connection
        .prepare_cached("SELECT branch_id, reason FROM hold_designations WHERE hold_id = ?1")?
        .query_row([hold.0], |row| {
            let reason: String = row.get(1)?;
            let reason = reason_from_name(&reason).ok_or_else(|| {
                rusqlite::Error::FromSqlConversionFailure(
                    1,
                    rusqlite::types::Type::Text,
                    format!("unknown reason `{reason}`").into(),
                )
            })?;
            Ok((row.get::<_, Option<i64>>(0)?.map(BranchId), reason))
        })
        .optional()
}

/// The answer for the queue of `instance`, in its order.
fn answers(
    connection: &Connection,
    instance: InstanceId,
    network: &Network,
    (today, policy): (Date, &CirculationPolicy),
) -> rusqlite::Result<Vec<Answer>> {
    let until = policy.holds_counted_until(today);
    let mut queue = crate::holds::instance_queue(connection, instance.0, (until, policy))?;
    queue.retain(|hold| hold.state == QueueState::Queued && hold.priority > 0);
    queue.sort_by_key(|hold| (hold.priority, hold.id));
    let items = on_shelf(connection, instance, &network.rules, (today, policy))?;
    let joined = crate::branch_groups::Joined::read(connection, &items)?;
    let branches = joined.network();
    let mut before = Vec::with_capacity(queue.len());
    for hold in &queue {
        before.push(kept(connection, hold.id)?);
    }
    let mut booked = BTreeSet::new();
    if crate::hold_volumes::may_keep(connection)? {
        for (hold, item) in queue
            .iter()
            .flat_map(|hold| items.iter().map(move |i| (hold, i)))
        {
            let copy = (item.id, item.policy);
            if crate::hold_volumes::kept_from(connection, hold.id, copy, (today, policy))? {
                booked.insert((hold.id, item.id));
            }
        }
    }
    let serve = |hold: usize, item: usize| {
        queue.get(hold).zip(items.get(item)).is_some_and(
            |(hold, item): (&QueuedHold, &HoldItem)| {
                !booked.contains(&(hold.id, item.id))
                    && serves_from_shelf(&network.rules, &branches, hold, item)
            },
        )
    };
    let waiting: Vec<WaitingHold> = queue
        .iter()
        .zip(&before)
        .map(|(hold, before)| WaitingHold {
            patron: hold.patron_branch,
            pickup: hold.pickup,
            // An Item that is not on the shelf is none of these, and no other serves.
            item: hold.item.map(|asked| {
                let found = items.iter().position(|item| item.id == asked);
                found.unwrap_or(items.len())
            }),
            designated: before.and_then(|(branch, _)| branch),
        })
        .collect();
    let places: Vec<ItemPlaces> = items
        .iter()
        .map(|item| ItemPlaces {
            home: item.home,
            holding: item.holding,
        })
        .collect();
    let order = if policy.pull_shuffled().value {
        shuffled_for(&network.order, instance)
    } else {
        network.order.clone()
    };
    let branches = Branches {
        order: &order,
        left_out: &network.closed,
    };
    let chosen = designate(&waiting, &places, serve, branches);
    Ok(queue
        .iter()
        .zip(before)
        .zip(chosen)
        .map(|((hold, before), chosen)| {
            let now = match (chosen, before) {
                // What chose it stays what it was when it was chosen.
                (Ok(chosen), Some((Some(branch), reason))) if branch == chosen.branch => {
                    (Some(branch), reason)
                }
                (Ok(chosen), _) => (Some(chosen.branch), chosen.reason.name()),
                (Err(none), _) => (None, none.name()),
            };
            Answer {
                hold: hold.id,
                now,
                moved: before != Some(now),
            }
        })
        .collect())
}

/// Applies `circ.designate_holds`: the branches of the holds of `instances` are chosen
/// again, and what moved is written. In a library where every branch pulls, nothing is.
pub(crate) fn apply(
    connection: &Connection,
    instances: &[InstanceId],
    at: &Zoned,
    policy: &CirculationPolicy,
) -> Result<WriteOutput, StoreError> {
    let mut moved = Vec::new();
    if policy.pull_by().value == PullBy::OneBranch {
        let network = Network::read(connection, (at.date(), policy))?;
        for instance in instances {
            for answer in answers(connection, *instance, &network, (at.date(), policy))? {
                if !answer.moved {
                    continue;
                }
                let (branch, reason) = answer.now;
                connection.execute_cached(
                    "INSERT INTO hold_designations (hold_id, branch_id, reason, chosen_at)
                     VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT (hold_id) DO UPDATE SET branch_id = excluded.branch_id,
                         reason = excluded.reason, chosen_at = excluded.chosen_at",
                    params![
                        answer.hold.0,
                        branch.map(|branch| branch.0),
                        reason,
                        at.timestamp().to_string()
                    ],
                )?;
                moved.push(answer.hold);
            }
        }
    }
    Ok(WriteOutput::Circulation(
        CirculationOutput::HoldsDesignated { moved },
    ))
}

/// The branch designated for each hold in the queue.
pub(crate) fn designated(connection: &Connection) -> rusqlite::Result<Designated> {
    connection
        .prepare_cached("SELECT hold_id, branch_id FROM hold_designations")?
        .query_map([], |row| {
            Ok((
                HoldId(row.get(0)?),
                row.get::<_, Option<i64>>(1)?.map(BranchId),
            ))
        })?
        .collect()
}

/// The name of the branch designated for `hold`, and what chose it.
pub(crate) fn pulled_by(
    connection: &Connection,
    hold: HoldId,
) -> rusqlite::Result<Option<(String, Reason)>> {
    let found: Option<(String, String)> = connection
        .prepare_cached(
            "SELECT b.name, d.reason FROM hold_designations d JOIN branches b ON b.id = d.branch_id
             WHERE d.hold_id = ?1",
        )?
        .query_row([hold.0], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()?;
    Ok(found.and_then(|(branch, reason)| Some((branch, Reason::from_name(&reason)?))))
}

/// The library's choices, as they are now.
fn policy_of(store: &ElzevirStore) -> Result<CirculationPolicy, StoreError> {
    Ok(store
        .readers()
        .read(|connection| crate::policy::circulation_policy(connection, &store.circulation))?)
}

/// The titles an effect named, and the last effect read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NamedTitles {
    /// The last effect read; the next reading begins after it.
    pub through: i64,
    /// The titles, each once.
    pub titles: Vec<InstanceId>,
}

impl ElzevirStore {
    /// Whether the library has one branch pull for each hold.
    ///
    /// # Errors
    /// The database could not be read.
    pub fn one_branch_pulls(&self) -> Result<bool, StoreError> {
        let policy = policy_of(self)?;
        Ok(policy.pull_by().value == PullBy::OneBranch)
    }

    /// The last effect written; 0 when there is none.
    ///
    /// # Errors
    /// The database could not be read.
    pub fn last_effect(&self) -> Result<i64, StoreError> {
        self.readers().read(|connection| {
            Ok(connection.query_row(
                "SELECT coalesce(max(id), 0) FROM effect_outbox",
                [],
                |row| row.get(0),
            )?)
        })
    }

    /// The titles whose holds or Items changed in the effects after `after`.
    ///
    /// # Errors
    /// The database could not be read.
    pub fn titles_named_after(&self, after: i64) -> Result<NamedTitles, StoreError> {
        let through = self.last_effect()?.max(after);
        self.readers().read(|connection| {
            let titles = connection
                .prepare_cached(
                    "SELECT DISTINCT json_extract(payload, '$.instance') FROM effect_outbox
                     WHERE id > ?1 AND id <= ?2 AND kind = ?3 ORDER BY 1",
                )?
                .query_map(params![after, through, DESIGNATE_HOLDS], |row| {
                    row.get(0).map(InstanceId)
                })?
                .collect::<rusqlite::Result<_>>()?;
            Ok(NamedTitles { through, titles })
        })
    }

    /// Every title with a hold in the queue.
    ///
    /// # Errors
    /// The database could not be read.
    pub fn titles_with_holds(&self) -> Result<Vec<InstanceId>, StoreError> {
        self.readers().read(|connection| {
            Ok(connection
                .prepare_cached(
                    "SELECT DISTINCT instance_id FROM holds WHERE found IS NULL ORDER BY 1",
                )?
                .query_map([], |row| row.get(0).map(InstanceId))?
                .collect::<rusqlite::Result<_>>()?)
        })
    }

    /// Those of `titles` where some hold has not the branch it should on `today`: a reading,
    /// so that a title that stays as it is costs no command.
    ///
    /// # Errors
    /// The database could not be read.
    pub fn titles_to_designate(
        &self,
        titles: &[InstanceId],
        today: Date,
    ) -> Result<Vec<InstanceId>, StoreError> {
        let policy = policy_of(self)?;
        self.readers().read(|connection| {
            let network = Network::read(connection, (today, &policy))?;
            let mut stale = Vec::new();
            for title in titles {
                let answers = answers(connection, *title, &network, (today, &policy))?;
                if answers.iter().any(|answer| answer.moved) {
                    stale.push(*title);
                }
            }
            Ok(stale)
        })
    }
}
