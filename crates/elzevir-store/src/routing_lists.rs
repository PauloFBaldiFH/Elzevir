// SPDX-License-Identifier: GPL-3.0-or-later
//! Routing lists on SQLite (docs/specs/serials/routing-lists.md, items 1 to 7 and 10): the
//! command and the read. The order is decided by the domain; the writer stores the
//! resulting list whole, so positions stay 1 to N with no gaps.

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::routing_lists::{
    PatronRoutingList, RoutingChange, RoutingHoldsOutput, RoutingList, RoutingListCommand,
    RoutingListOutput, RoutingListRefusal, RoutingLists, RoutingListsError, RoutingPatron,
};
use elzevir_app::staff::StaffId;
use elzevir_app::subscriptions::SubscriptionId;
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::patron::PatronId;
use elzevir_domain::serial::routing::{RoutingRefusal, kept_note, moved, removed, with_added};
use rusqlite::{Connection, OptionalExtension, params};

use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;

fn refused(refusal: RoutingListRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::RoutingLists(refusal))
}

fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

/// Applies `routing_lists.change` (items 2 to 5 and 10) and
/// `routing_lists.place_holds` (items 14 to 16).
pub(crate) fn apply(tx: &WriteTx<'_>, command: &RoutingListCommand) -> Result<WriteOutput, Failed> {
    let connection = tx.connection();
    let subscription = command.subscription;
    let known: bool = connection
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM subscriptions WHERE id = ?1)",
            [subscription.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if !known {
        return Err(refused(RoutingListRefusal::UnknownSubscription(
            subscription,
        )));
    }
    let head = head(connection, subscription).map_err(storage)?;
    let version = head.as_ref().map_or(0, |(_, version)| *version);
    if version != command.row_version {
        return Err(refused(RoutingListRefusal::Changed));
    }
    let list = patrons(connection, subscription).map_err(storage)?;
    let note = head.and_then(|(note, _)| note);
    let mut output = RoutingListOutput {
        row_version: version + 1,
        joined: 0,
        already: 0,
        holds: RoutingHoldsOutput::default(),
    };
    let (list, note) = match &command.change {
        RoutingChange::Add(added) => {
            for patron in added {
                check_patron(connection, *patron)?;
            }
            let added = with_added(&list, added)
                .map_err(|RoutingRefusal::TooMany| refused(RoutingListRefusal::TooMany))?;
            output.joined = added.joined;
            output.already = added.already;
            (added.list, note)
        }
        RoutingChange::Move { patron, position } => (moved_to(&list, *patron, *position)?, note),
        RoutingChange::Remove(patron) => {
            on_list(&list, *patron)?;
            (removed(&list, *patron), note)
        }
        RoutingChange::Note(text) => {
            let note =
                kept_note(text).map_err(|chars| refused(RoutingListRefusal::NoteTooLong(chars)))?;
            (list, note)
        }
        RoutingChange::Save { moves, note } => {
            let mut list = list;
            for step in moves {
                list = moved_to(&list, step.patron, step.position)?;
            }
            let note =
                kept_note(note).map_err(|chars| refused(RoutingListRefusal::NoteTooLong(chars)))?;
            (list, note)
        }
        RoutingChange::PlaceHolds { at } => {
            // Printing changes the holds, not the list, so its version stays.
            output.row_version = version;
            let policy = tx.circulation_policy()?;
            output.holds =
                crate::routing_holds::place(connection, subscription, &list, (at, &policy))?;
            return Ok(WriteOutput::RoutingLists(output));
        }
        RoutingChange::Delete => {
            connection
                .execute(
                    "DELETE FROM routing_lists WHERE subscription_id = ?1",
                    [subscription.0],
                )
                .map_err(storage)?;
            output.row_version = 0;
            return Ok(WriteOutput::RoutingLists(output));
        }
    };
    write(
        connection,
        subscription,
        &list,
        note.as_deref(),
        output.row_version,
    )
    .map_err(storage)?;
    Ok(WriteOutput::RoutingLists(output))
}

/// A patron a list may name: one that exists and is not anonymized (item 2).
fn check_patron(connection: &Connection, patron: PatronId) -> Result<(), Failed> {
    let usable: bool = connection
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM patrons WHERE id = ?1 AND anonymized_at IS NULL)",
            [patron.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if usable {
        Ok(())
    } else {
        Err(refused(RoutingListRefusal::UnknownPatron(patron)))
    }
}

/// `list` with `patron`, who must be on it, moved to `position` (item 3).
fn moved_to(list: &[PatronId], patron: PatronId, position: u32) -> Result<Vec<PatronId>, Failed> {
    on_list(list, patron)?;
    let position = usize::try_from(position).unwrap_or(usize::MAX);
    Ok(moved(list, patron, position))
}

fn on_list(list: &[PatronId], patron: PatronId) -> Result<(), Failed> {
    if list.contains(&patron) {
        Ok(())
    } else {
        Err(refused(RoutingListRefusal::NotOnList(patron)))
    }
}

/// The list's note and version, when the subscription has a list.
pub(crate) fn head(
    connection: &Connection,
    subscription: SubscriptionId,
) -> rusqlite::Result<Option<(Option<String>, i64)>> {
    connection
        .query_row(
            "SELECT note, row_version FROM routing_lists WHERE subscription_id = ?1",
            [subscription.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
}

/// The list's patrons, in order.
pub(crate) fn patrons(
    connection: &Connection,
    subscription: SubscriptionId,
) -> rusqlite::Result<Vec<PatronId>> {
    connection
        .prepare_cached(
            "SELECT patron_id FROM routing_list_patrons
             WHERE subscription_id = ?1 ORDER BY position",
        )?
        .query_map([subscription.0], |row| Ok(PatronId(row.get(0)?)))?
        .collect()
}

/// Stores `list` whole, numbered 1 to N, with `note` and `version`.
pub(crate) fn write(
    connection: &Connection,
    subscription: SubscriptionId,
    list: &[PatronId],
    note: Option<&str>,
    version: i64,
) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO routing_lists (subscription_id, note, row_version) VALUES (?1, ?2, ?3)
         ON CONFLICT (subscription_id)
         DO UPDATE SET note = excluded.note, row_version = excluded.row_version",
        params![subscription.0, note, version],
    )?;
    connection.execute(
        "DELETE FROM routing_list_patrons WHERE subscription_id = ?1",
        [subscription.0],
    )?;
    let mut insert = connection.prepare_cached(
        "INSERT INTO routing_list_patrons (subscription_id, patron_id, position)
         VALUES (?1, ?2, ?3)",
    )?;
    for (position, patron) in (1_i64..).zip(list) {
        insert.execute(params![subscription.0, patron.0, position])?;
    }
    Ok(())
}

/// The branch a routing slip of `subscription` names (item 12); `None` when there is no
/// such subscription.
pub(crate) fn slip_branch(
    connection: &Connection,
    subscription: SubscriptionId,
) -> rusqlite::Result<Option<BranchId>> {
    connection
        .query_row(
            // A record with a subscription is a serial to Koha, whose `search_ordered`
            // sorts its Items by their issue's published date; an Item of no issue, or of
            // an undated one, comes first (MySQL sorts NULL first), and the Item's number
            // breaks ties.
            "SELECT coalesce(
                 (SELECT i.holding_branch FROM items i
                  LEFT JOIN serial_items si ON si.item_id = i.id
                  LEFT JOIN serial_issues si2 ON si2.id = si.issue_id
                  WHERE i.instance_id = s.instance_id
                  ORDER BY si2.published IS NOT NULL, si2.published, i.id
                  LIMIT 1),
                 s.branch_id)
             FROM subscriptions s WHERE s.id = ?1",
            [subscription.0],
            |row| row.get(0).map(BranchId),
        )
        .optional()
}

fn read_list(
    connection: &Connection,
    subscription: SubscriptionId,
) -> rusqlite::Result<RoutingList> {
    let Some((note, row_version)) = head(connection, subscription)? else {
        return Ok(RoutingList::default());
    };
    let patrons = connection
        .prepare_cached(
            "SELECT p.id, coalesce(p.preferred_name, p.first_name, ''), p.surname, p.cardnumber, b.name
             FROM routing_list_patrons r
             JOIN patrons p ON p.id = r.patron_id
             JOIN branches b ON b.id = p.branch_id
             WHERE r.subscription_id = ?1 ORDER BY r.position",
        )?
        .query_map([subscription.0], |row| {
            Ok(RoutingPatron {
                patron: PatronId(row.get(0)?),
                given_names: row.get(1)?,
                surname: row.get(2)?,
                card: row.get(3)?,
                home_branch: row.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(RoutingList {
        row_version,
        note,
        patrons,
    })
}

fn unavailable(error: &impl std::fmt::Display) -> RoutingListsError {
    RoutingListsError::Unavailable(error.to_string())
}

impl RoutingLists for ElzevirStore {
    fn routing_list(&self, subscription: SubscriptionId) -> Result<RoutingList, RoutingListsError> {
        self.readers()
            .read(|connection| read_list(connection, subscription))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn patron_routing_lists(
        &self,
        patron: PatronId,
    ) -> Result<Vec<PatronRoutingList>, RoutingListsError> {
        self.readers()
            .read(|connection| {
                connection
                    .prepare_cached(
                        "SELECT s.id, n.id, n.title, b.name, p.position,
                                EXISTS (SELECT 1 FROM opac_hidden_instances h WHERE h.id = n.id)
                         FROM routing_list_patrons p
                         JOIN subscriptions s ON s.id = p.subscription_id
                         JOIN instances n ON n.id = s.instance_id
                         JOIN works w ON w.id = n.work_id
                         JOIN branches b ON b.id = s.branch_id
                         WHERE p.patron_id = ?1 ORDER BY w.sort_key, n.title, s.id",
                    )?
                    .query_map([patron.0], |row| {
                        Ok(PatronRoutingList {
                            subscription: SubscriptionId(row.get(0)?),
                            instance: InstanceId(row.get(1)?),
                            title: row.get(2)?,
                            branch: row.get(3)?,
                            position: row.get(4)?,
                            opac_hidden: row.get(5)?,
                        })
                    })?
                    .collect()
            })
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn slip_branch(
        &self,
        subscription: SubscriptionId,
    ) -> Result<Option<BranchId>, RoutingListsError> {
        self.readers()
            .read(|connection| slip_branch(connection, subscription))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn change_routing_list(
        &self,
        staff: StaffId,
        command: RoutingListCommand,
    ) -> Result<RoutingListOutput, RoutingListsError> {
        let pending = self
            .submit_as(staff.0, WriteCommand::RoutingLists(command))
            .map_err(|error| match error {
                SubmitError::Busy => RoutingListsError::Busy,
                SubmitError::Closed => unavailable(&error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::RoutingLists(output)) => Ok(output),
            Ok(_) => Err(RoutingListsError::Unavailable(
                "the writer answered with another result".to_owned(),
            )),
            Err(CommandFailed::Rejected(WriteRefusal::RoutingLists(refusal))) => {
                Err(RoutingListsError::Refused(refusal))
            }
            Err(failure) => Err(unavailable(&failure)),
        }
    }
}
