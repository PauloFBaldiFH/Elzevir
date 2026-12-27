// SPDX-License-Identifier: GPL-3.0-or-later
//! Which patrons a staff account sees (docs/specs/operations/staff-profiles.md, item 42b):
//! the one rule of [`Reach::over_patrons`], read from the database at each question, so that a
//! changed reach or permission holds at once.

use std::collections::BTreeSet;

use elzevir_app::commands::{WriteCommand, WriteRefusal};
use elzevir_app::notices::NoticeId;
use elzevir_app::patron_batches::BatchId;
use elzevir_app::patron_details::DetailsCommand;
use elzevir_app::patron_sight::{Named, named};
use elzevir_app::patrons::{PatronCommand, PatronRefusal};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::staff_profiles::Reach;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronId;
use elzevir_domain::staff_policy::StaffPolicy;
use rusqlite::{Connection, OptionalExtension, params};

use crate::cached::CachedStatements;
use crate::staff_profiles::{Failed, Standing, read_reach, standing};
use crate::{CommandFailed, StoreError, WriteTx};

/// The home branches whose patrons `actor` sees. An actor that is not a staff account comes
/// from the code itself, as in [`crate::staff_profiles::check_actor`], and sees them all.
pub(crate) fn sight(connection: &Connection, actor: i64) -> Result<Reach, StoreError> {
    match standing(connection, actor)? {
        Standing::NoAccount => Ok(Reach::Everywhere),
        // A disabled account sees nobody, whatever it holds (item 14).
        Standing::Disabled => Ok(Reach::Only(BTreeSet::new())),
        Standing::Active(granted) => active_sight(connection, actor, &granted),
    }
}

/// The same for an account that is active and holds `granted`: where it works, and the
/// branches of the groups that see each other's patrons (branch-groups.md, item 11b).
fn active_sight(
    connection: &Connection,
    actor: i64,
    granted: &BTreeSet<Permission>,
) -> Result<Reach, StoreError> {
    let sight = read_reach(connection, actor)?.over_patrons(granted);
    if sight == Reach::Everywhere {
        return Ok(sight);
    }
    let groups = crate::branch_groups::seeing_patrons(connection)?;
    Ok(sight.with_groups(groups.iter().map(Vec::as_slice)))
}

/// The branches of `sight` as the JSON list the searches bind; `None` for every branch.
pub(crate) fn branches(sight: &Reach) -> Option<String> {
    match sight {
        Reach::Everywhere => None,
        Reach::Only(branches) => {
            let ids: Vec<String> = branches.iter().map(|branch| branch.0.to_string()).collect();
            Some(format!("[{}]", ids.join(",")))
        }
    }
}

/// The branches whose patrons `actor` sees, as [`branches`] writes them.
pub(crate) fn seen_by(
    connection: &Connection,
    actor: StaffId,
) -> Result<Option<String>, StoreError> {
    Ok(branches(&sight(connection, actor.0)?))
}

/// The branches whose changes of details `actor` finds and decides: those whose patrons it
/// sees or, when the library chose so, only those where it works (item 42d).
///
/// Koha: `members/members-update.pl`, limited to the library of the session by
/// `IndependentBranchesPatronModifications`.
pub(crate) fn detail_requests(connection: &Connection, actor: i64) -> Result<Reach, StoreError> {
    let sight = sight(connection, actor)?;
    let row = crate::policy::staff_row(connection)?;
    if sight == Reach::Everywhere
        && StaffPolicy::resolve(&row).requests_of_own_branches().value
        && matches!(standing(connection, actor)?, Standing::Active(_))
    {
        return read_reach(connection, actor);
    }
    Ok(sight)
}

/// The home branch of `patron` when it is outside `sight`; `None` for a patron in sight and
/// for one that does not exist, which each command refuses in its own words.
pub(crate) fn out_of_sight(
    connection: &Connection,
    sight: &Reach,
    patron: PatronId,
) -> Result<Option<BranchId>, StoreError> {
    if *sight == Reach::Everywhere {
        return Ok(None);
    }
    let home = connection
        .query_row_cached(
            "SELECT branch_id FROM patrons WHERE id = ?1",
            params![patron.0],
            |row| row.get(0).map(BranchId),
        )
        .optional()?;
    Ok(home.filter(|branch| !sight.covers(*branch)))
}

/// Whether `actor` does not see `patron`; the read that asks answers as if nobody were there.
pub(crate) fn hides(
    connection: &Connection,
    actor: Option<i64>,
    patron: PatronId,
) -> Result<bool, StoreError> {
    let Some(actor) = actor else {
        return Ok(false);
    };
    Ok(out_of_sight(connection, &sight(connection, actor)?, patron)?.is_some())
}

/// The patrons card numbers `found`, without those `actor` does not see: a search never says
/// that somebody is elsewhere.
pub(crate) fn only_seen(
    connection: &Connection,
    actor: StaffId,
    mut found: Vec<Option<PatronId>>,
) -> Result<Vec<Option<PatronId>>, StoreError> {
    let sight = sight(connection, actor.0)?;
    for answer in &mut found {
        if let Some(patron) = *answer
            && out_of_sight(connection, &sight, patron)?.is_some()
        {
            *answer = None;
        }
    }
    Ok(found)
}

/// The home branch of a patron of `batch`, or of the class it is, that `sight` does not
/// cover; the undoing of a batch gives back to all of them or to nobody.
fn batch_out_of_sight(
    connection: &Connection,
    sight: &Reach,
    batch: BatchId,
) -> Result<Option<BranchId>, StoreError> {
    let homes: Vec<i64> = connection
        .prepare_cached(
            "SELECT DISTINCT p.branch_id FROM patrons p WHERE p.id IN (
                 SELECT patron_id FROM patron_batch_rows WHERE batch_id = ?1
                 UNION ALL SELECT patron_id FROM patron_discharges WHERE batch_id = ?1)
             ORDER BY p.branch_id",
        )?
        .query_map([batch.0], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(homes
        .into_iter()
        .map(BranchId)
        .find(|home| !sight.covers(*home)))
}

/// The patron of `notice`.
fn addressee(connection: &Connection, notice: NoticeId) -> Result<Option<PatronId>, StoreError> {
    Ok(connection
        .query_row_cached(
            "SELECT patron_id FROM notices WHERE id = ?1",
            params![notice.0],
            |row| row.get(0).map(PatronId),
        )
        .optional()?)
}

/// Refuses a command that names a patron `actor`, who holds `granted`, does not see.
pub(crate) fn check(
    tx: &WriteTx<'_>,
    actor: i64,
    granted: &BTreeSet<Permission>,
    command: &WriteCommand,
) -> Result<(), Failed> {
    let connection = tx.connection();
    let named = named(command);
    if named == Named::default() {
        return Ok(());
    }
    let sight = match command {
        WriteCommand::Patrons(PatronCommand::Details(
            DetailsCommand::Approve(_) | DetailsCommand::Deny(_),
        )) => detail_requests(connection, actor)?,
        _ => active_sight(connection, actor, granted)?,
    };
    if sight == Reach::Everywhere {
        return Ok(());
    }
    let refused = |branch| CommandFailed::Rejected(WriteRefusal::PatronOutOfSight(branch));
    for patron in &named.patrons {
        if let Some(branch) = out_of_sight(connection, &sight, *patron)? {
            return Err(refused(branch));
        }
    }
    for guarantor in &named.linked {
        if let Some(branch) = out_of_sight(connection, &sight, *guarantor)?
            && !already_linked(connection, &named.patrons, *guarantor)?
        {
            return Err(refused(branch));
        }
    }
    if let Some(patron) = (named.notice)
        .map(|notice| addressee(connection, notice))
        .transpose()?
        .flatten()
        && let Some(branch) = out_of_sight(connection, &sight, patron)?
    {
        return Err(refused(branch));
    }
    if let Some(batch) = named.batch
        && let Some(branch) = batch_out_of_sight(connection, &sight, batch)?
    {
        return Err(refused(branch));
    }
    if let Some(card) = named.card {
        let found = crate::card_batch_reads::read_by_card(connection, &[card.trim().to_owned()])
            .map_err(StoreError::from)?;
        for patron in found.into_iter().flatten() {
            if out_of_sight(connection, &sight, patron)?.is_some() {
                // The answer to a number nobody has: a search does not tell.
                return Err(CommandFailed::Rejected(WriteRefusal::Patrons(
                    PatronRefusal::NoCardholder,
                )));
            }
        }
    }
    match named.placed_at {
        Some(branch) if !sight.covers(branch) => Err(refused(branch)),
        _ => Ok(()),
    }
}

/// Whether `guarantor` already answers for one of `patrons`.
fn already_linked(
    connection: &Connection,
    patrons: &[PatronId],
    guarantor: PatronId,
) -> Result<bool, StoreError> {
    for patron in patrons {
        let linked: bool = connection.query_row_cached(
            "SELECT EXISTS(SELECT 1 FROM patron_guarantors
                           WHERE guarantee_id = ?1 AND guarantor_id = ?2)",
            params![patron.0, guarantor.0],
            |row| row.get(0),
        )?;
        if linked {
            return Ok(true);
        }
    }
    Ok(false)
}
