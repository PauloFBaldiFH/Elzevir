// SPDX-License-Identifier: GPL-3.0-or-later
//! `patrons.migrate_koha_circulation`: one write of Koha's current loans and holds
//! (docs/specs/migration/koha-circulation.md). Patrons, records and Items are found by
//! Koha's numbers in the edge tables the earlier migrations and the import filled.

use elzevir_app::commands::WriteRefusal;
use elzevir_app::holds::{HoldChannel, Suspension};
use elzevir_app::koha_migration::{
    CirculationLeftover, KohaCirculationBatch, KohaCirculationMigrated, KohaHold, KohaHoldGroup,
    KohaHoldState, KohaItem, KohaLoan,
};
use elzevir_app::loans::RenewalChannel;
use elzevir_app::patrons::PatronOutput;
use elzevir_domain::catalog::{BranchId, MatchRule};
use rusqlite::{Connection, OptionalExtension, params};

use crate::koha_migration::{Keyed, key, set_key};
use crate::next_id::next_id;
use crate::places::{Coded, by_code};
use crate::{CommandFailed, StoreError};

pub(crate) type Found<T> = Result<T, CirculationLeftover>;

/// Applies one write: the loans, then the holds, the open transfers and the return claims.
pub(crate) fn apply(
    connection: &Connection,
    batch: &KohaCirculationBatch,
) -> Result<PatronOutput, CommandFailed<WriteRefusal>> {
    let mut done = KohaCirculationMigrated::default();
    for loan in &batch.loans {
        match add_loan(connection, loan)? {
            Ok(true) => done.loans += 1,
            Ok(false) => done.already_migrated += 1,
            Err(why) => done.loans_left.push((loan.issue_id, why)),
        }
    }
    crate::koha_volumes::add_volumes(connection, &batch.volumes, &mut done)?;
    for hold in &batch.holds {
        match add_hold(connection, hold, &hold.reserve_id.to_string())? {
            Ok(Some(id)) => {
                done.holds += 1;
                if let Some(volume) = &hold.volume {
                    if crate::koha_volumes::ask_for(connection, id, volume)
                        .map_err(StoreError::from)?
                    {
                        done.volumes.holds += 1;
                    } else {
                        done.volumes.holds_on_none += 1;
                    }
                }
            }
            Ok(None) => done.already_migrated += 1,
            Err(why) => done.holds_left.push((hold.reserve_id, why)),
        }
    }
    crate::koha_transfers::add_transfers(connection, &batch.transfers, &mut done)?;
    crate::koha_return_claims::add_claims(connection, &batch.claims, &mut done)?;
    for group in &batch.groups {
        add_group(connection, group, &mut done)?;
    }
    crate::koha_recalls::add_recalls(connection, &batch.recalls, &mut done)?;
    crate::koha_bookings::add_bookable(connection, batch, &mut done)?;
    crate::koha_bookings::add_bookings(connection, &batch.bookings, &mut done)?;
    crate::koha_kits::add_kits(connection, &batch.kits, &mut done)?;
    Ok(PatronOutput::KohaCirculationMigrated(done))
}

/// Only the numbered members of this group can join. A rerun can finish a partial request
/// (any-edition.md, item 16).
fn add_group(
    connection: &Connection,
    group: &KohaHoldGroup,
    done: &mut KohaCirculationMigrated,
) -> Result<(), StoreError> {
    let Ok(patron) = patron(connection, group.borrowernumber)? else {
        done.unformed_groups.push(group.hold_group_id);
        return Ok(());
    };
    let mut member = connection.prepare_cached(
        "SELECT h.id, h.placed_on, h.request_id FROM koha_keys k JOIN holds h ON h.id = k.local_id
         WHERE k.kind = ?1 AND k.koha_key = ?2 AND h.patron_id = ?3",
    )?;
    let mut holds = Vec::new();
    let mut existing = None;
    for reserve in &group.reserve_ids {
        let found = member
            .query_row(
                params![Keyed::ActiveHold as i64, reserve.to_string(), patron],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<i64>>(2)?,
                    ))
                },
            )
            .optional()?;
        if let Some((id, day, request)) = found {
            existing = existing.or(request);
            holds.push((id, day, request));
        }
    }
    if holds.len() < 2 {
        done.unformed_groups.push(group.hold_group_id);
        return Ok(());
    }
    let Some(placed_on) = holds.iter().map(|(_, day, _)| day).min() else {
        return Ok(());
    };
    let request = if let Some(request) = existing {
        // Never extend a different request that happens to share a hold.
        let members: i64 = connection.query_row(
            "SELECT count(*) FROM holds h JOIN hold_requests r ON r.id = h.request_id
             WHERE r.id = ?1 AND r.work_id IS NULL",
            [request],
            |row| row.get(0),
        )?;
        let linked = holds.iter().filter(|(_, _, r)| *r == existing).count();
        if usize::try_from(members).ok() != Some(linked)
            || holds.iter().any(|(_, _, r)| r.is_some() && *r != existing)
        {
            done.unformed_groups.push(group.hold_group_id);
            return Ok(());
        }
        connection.execute(
            "UPDATE hold_requests SET placed_on = ?2 WHERE id = ?1 AND placed_on > ?2",
            params![request, placed_on],
        )?;
        request
    } else {
        connection.execute(
            "INSERT INTO hold_requests (work_id, placed_on) VALUES (NULL, ?1)",
            [placed_on],
        )?;
        done.groups += 1;
        connection.last_insert_rowid()
    };
    if holds.len() < group.reserve_ids.len() {
        done.partial_groups.push(group.hold_group_id);
    }
    for (hold, _, previous) in holds {
        if previous.is_none() {
            connection.execute(
                "UPDATE holds SET request_id = ?2 WHERE id = ?1",
                [hold, request],
            )?;
        }
    }
    Ok(())
}

/// The one id `sql` finds for `key`; none or more than one is `why`.
fn only(
    connection: &Connection,
    sql: &str,
    key: &dyn rusqlite::ToSql,
    why: CirculationLeftover,
) -> Result<Found<i64>, StoreError> {
    let mut statement = connection.prepare_cached(sql)?;
    let ids = statement
        .query_map([key], |row| row.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(match ids.as_slice() {
        [id] => Ok(*id),
        _ => Err(why),
    })
}

pub(crate) fn patron(
    connection: &Connection,
    borrowernumber: u64,
) -> Result<Found<i64>, StoreError> {
    only(
        connection,
        "SELECT k.local_id FROM koha_keys k JOIN patrons p ON p.id = k.local_id
         WHERE k.kind = 2 AND k.koha_key = ?1 AND p.anonymized_at IS NULL",
        &borrowernumber.to_string(),
        CirculationLeftover::Patron,
    )
}

/// The Item imported with Koha's `itemnumber`, or else the one with its barcode.
pub(crate) fn item(connection: &Connection, item: &KohaItem) -> Result<Found<i64>, StoreError> {
    let by_number = only(
        connection,
        "SELECT DISTINCT item_id FROM item_origins
         WHERE system = 'koha.itemnumber' AND external_id = ?1",
        &item.itemnumber.to_string(),
        CirculationLeftover::Item,
    )?;
    match (&by_number, &item.barcode) {
        (Err(_), Some(barcode)) => only(
            connection,
            "SELECT id FROM items WHERE barcode = ?1",
            barcode,
            CirculationLeftover::Item,
        ),
        _ => Ok(by_number),
    }
}

/// The Instance imported with Koha's `biblionumber`.
pub(crate) fn instance(
    connection: &Connection,
    biblionumber: u64,
) -> Result<Found<i64>, StoreError> {
    let key = biblionumber.to_string();
    let mut statement = connection.prepare_cached(
        "SELECT instance_id FROM match_keys WHERE rule = ?1 AND key = ?2
         UNION SELECT instance_id FROM import_identities
         WHERE entity = 'instance' AND system = 'koha.biblionumber' AND external_id = ?2",
    )?;
    let ids = statement
        .query_map(params![MatchRule::KohaBiblionumber.code(), key], |row| {
            row.get::<_, i64>(0)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(match ids.as_slice() {
        [id] => Ok(*id),
        _ => Err(CirculationLeftover::Record),
    })
}

pub(crate) fn branch(connection: &Connection, code: &str) -> Result<Found<i64>, StoreError> {
    Ok(by_code(connection, Coded::Branch, code)?.ok_or(CirculationLeftover::Branch))
}

/// Item 3: the loan, unless the Item is already lent (`Ok(false)` when to the same patron).
fn add_loan(connection: &Connection, loan: &KohaLoan) -> Result<Found<bool>, StoreError> {
    let patron = match patron(connection, loan.borrowernumber)? {
        Ok(id) => id,
        Err(why) => return Ok(Err(why)),
    };
    let item = match item(connection, &loan.item)? {
        Ok(id) => id,
        Err(why) => return Ok(Err(why)),
    };
    let branch = match branch(connection, &loan.branch)? {
        Ok(id) => id,
        Err(why) => return Ok(Err(why)),
    };
    let lent_to: Option<i64> = connection
        .query_row(
            "SELECT patron_id FROM loans WHERE item_id = ?1",
            [item],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(lent_to) = lent_to {
        return Ok(if lent_to == patron {
            Ok(false)
        } else {
            Err(CirculationLeftover::ItemOnLoan)
        });
    }
    connection.execute(
        "INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site, renewals,
                            renewed_at, auto_renew, auto_renew_result)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            item,
            patron,
            branch,
            loan.issued_at,
            loan.due,
            loan.on_site,
            loan.renewals,
            loan.renewed_at,
            loan.auto_renew,
            loan.auto_renew_result
        ],
    )?;
    if let Some(renewed_at) = &loan.renewed_at {
        let counted = crate::loan_renewals::Counted::at(BranchId(branch));
        let made = (connection.last_insert_rowid(), item, counted);
        crate::loan_renewals::note(connection, made, renewed_at, RenewalChannel::Imported)?;
    }
    crate::returns::note_checkout(connection, patron, &loan.issued_at)?;
    // The OPAC keeps pages by version: the Item now shows as lent.
    connection.execute(
        "UPDATE items SET row_version = row_version + 1 WHERE id = ?1",
        [item],
    )?;
    Ok(Ok(true))
}

/// Before migration 486, imported holds had no source number. Never guess a match.
fn unnumbered_hold(
    connection: &Connection,
    patron: i64,
    instance: i64,
) -> Result<bool, StoreError> {
    let mut older = connection.prepare_cached(
        "SELECT 1 FROM holds h WHERE h.patron_id = ?1 AND h.instance_id = ?2 AND h.channel = ?3
         AND NOT EXISTS (SELECT 1 FROM koha_keys k WHERE k.kind = ?4 AND k.local_id = h.id)",
    )?;
    Ok(older.exists(params![
        patron,
        instance,
        HoldChannel::Imported.code(),
        Keyed::ActiveHold as i64
    ])?)
}

/// Item 5: the id of the hold added under `number`. Only the same number counts as already
/// migrated (`Ok(None)`).
pub(crate) fn add_hold(
    connection: &Connection,
    hold: &KohaHold,
    number: &str,
) -> Result<Found<Option<i64>>, StoreError> {
    if key(connection, Keyed::ActiveHold, number)?.is_some() {
        return Ok(Ok(None));
    }
    let patron = match patron(connection, hold.borrowernumber)? {
        Ok(id) => id,
        Err(why) => return Ok(Err(why)),
    };
    let instance = match instance(connection, hold.biblionumber)? {
        Ok(id) => id,
        Err(why) => return Ok(Err(why)),
    };
    let pickup = match branch(connection, &hold.pickup)? {
        Ok(id) => id,
        Err(why) => return Ok(Err(why)),
    };
    let item = match (
        &hold.item,
        hold.item_level || !matches!(hold.state, KohaHoldState::Queued(_)),
    ) {
        (Some(koha), true) => match item(connection, koha)? {
            Ok(id) => Some(id),
            Err(why) => return Ok(Err(why)),
        },
        _ => None,
    };
    if unnumbered_hold(connection, patron, instance)? {
        return Ok(Err(CirculationLeftover::UnnumberedHold));
    }
    let ends_on = hold.ends_on.map(|day| day.to_string());
    let (found, priority, since, until) = match hold.state {
        KohaHoldState::Queued(_) => {
            let queued: i64 = connection.query_row(
                "SELECT count(*) FROM holds WHERE instance_id = ?1 AND found IS NULL",
                [instance],
                |row| row.get(0),
            )?;
            (None, queued + 1, None, ends_on)
        }
        KohaHoldState::Waiting { since, until } => (
            Some("W"),
            0,
            Some(since.to_string()),
            until.map(|day| day.to_string()),
        ),
        KohaHoldState::InTransit => (Some("T"), 0, None, ends_on),
    };
    connection.execute(
        concat!(
            "INSERT INTO holds (id, patron_id, instance_id, item_id, pickup_id, priority,
                            placed_on, created_at, item_level, found, waiting_since, expires_on,
                            suspended, suspended_until, channel, wanted_until, starts_on, note)
         VALUES (",
            next_id!(holds),
            ", ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15,
                 ?16, ?17)"
        ),
        params![
            patron,
            instance,
            item,
            pickup,
            priority,
            hold.placed_on.to_string(),
            hold.created_at,
            hold.item_level,
            found,
            since,
            until,
            hold.suspended.is_some(),
            match hold.suspended {
                Some(Suspension::Until(day)) => Some(day.to_string()),
                Some(Suspension::Indefinite) | None => None,
            },
            HoldChannel::Imported.code(),
            hold.wanted_until.map(|day| day.to_string()),
            hold.starts_on.map(|day| day.to_string()),
            hold.note
        ],
    )?;
    let id = connection.last_insert_rowid();
    set_key(connection, Keyed::ActiveHold, number, id)?;
    if let Some(desk) = &hold.desk {
        crate::branch_desks::wait_at_named(connection, id, (desk, BranchId(pickup)))?;
    }
    if let Some(at) = &hold.cancellation_requested_at {
        connection.execute(
            "INSERT INTO hold_cancellation_requests (hold_id, requested_at) VALUES (?1, ?2)",
            params![id, at],
        )?;
    }
    if let (KohaHoldState::InTransit, Some(item)) = (hold.state, item) {
        // As `send_in_transit`: the Item travels from where it is to the pickup branch,
        // unless Koha's own open transfer of it came already (transfers.md, item 17).
        connection.execute(
            "INSERT INTO transfers (item_id, from_branch, to_branch, reason, sent_at)
             SELECT id, holding_branch, ?2, 'Reserve', ?3 FROM items WHERE id = ?1
             AND NOT EXISTS (SELECT 1 FROM transfers WHERE item_id = ?1 AND arrived_at IS NULL)",
            params![item, pickup, hold.created_at],
        )?;
    }
    crate::holds::fix_priority(connection, instance)?;
    Ok(Ok(Some(id)))
}
