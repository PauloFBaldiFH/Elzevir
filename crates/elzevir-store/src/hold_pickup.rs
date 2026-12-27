// SPDX-License-Identifier: GPL-3.0-or-later
//! `circ.change_hold_pickup`: a patron moves their own hold to another pickup branch, when
//! the library lets them (docs/specs/opac/patron-account.md, item 25b).

use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal};
use elzevir_app::circulation_settings::{Impact, OptionSet};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::holds::{
    HoldChannel, HoldId, HoldPickupChange, HoldRefused, PickupChangeRefusal, PickupChoices,
};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::hold::{Found, HoldItem, HoldRefusal};
use elzevir_domain::hold_pickup::{MovableStatus, MovableStatuses, serving_branches};
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::CirculationPolicy;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, params};

use crate::branch_groups::Joined;
use crate::circulation_rules::read_rules;
use crate::hold_requests::whole_request;
use crate::holds::{branches, hold_patron, instance_items};
use crate::{CommandFailed, StoreError};

fn refused(refusal: HoldRefused) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Hold(refusal)))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// A hold of the patron's own, as moving it needs it.
struct Movable {
    id: HoldId,
    pickup: BranchId,
    pickup_name: String,
    title: String,
    found: Option<Found>,
    suspended: bool,
}

fn own_hold(
    connection: &Connection,
    patron: PatronId,
    hold: HoldId,
) -> rusqlite::Result<Option<Movable>> {
    connection
        .query_row(
            "SELECT h.pickup_id, n.title, h.found, h.suspended, b.name
             FROM holds h
             JOIN instances n ON n.id = h.instance_id
             JOIN branches b ON b.id = h.pickup_id
             WHERE h.id = ?1 AND h.patron_id = ?2",
            params![hold.0, patron.0],
            |row| {
                Ok(Movable {
                    id: hold,
                    pickup: BranchId(row.get(0)?),
                    title: row.get(1)?,
                    found: row
                        .get::<_, Option<String>>(2)?
                        .as_deref()
                        .and_then(Found::from_code),
                    suspended: row.get(3)?,
                    pickup_name: row.get(4)?,
                })
            },
        )
        .optional()
}

/// Whether the patron may move the hold as it stands.
fn may_move(hold: &Movable, allowed: MovableStatuses) -> Result<(), PickupChangeRefusal> {
    if hold.found == Some(Found::Waiting) {
        return Err(PickupChangeRefusal::Waiting);
    }
    if allowed.lets(hold.found, hold.suspended) {
        Ok(())
    } else {
        Err(PickupChangeRefusal::NotAllowed)
    }
}

/// The branches that serve the hold on `today`: read from its Item when it has one, and
/// from every Item of the record when it takes the next one. Every edition of a request has
/// to be picked up there (docs/specs/circulation/any-edition.md, item 12).
fn serving(
    connection: &Connection,
    patron: PatronId,
    hold: &Movable,
    (today, policy): (Date, &CirculationPolicy),
) -> rusqlite::Result<Vec<BranchId>> {
    let Some(mut holder) = hold_patron(connection, patron, (today, policy))? else {
        return Ok(Vec::new());
    };
    holder.apart = holder.apart.for_the_patron();
    let rules = read_rules(connection)?;
    let mut serving = branches(connection)?;
    for (instance, asked) in whole_request(connection, hold.id)? {
        let items: Vec<HoldItem> = instance_items(connection, instance.0, (today, policy))?
            .into_iter()
            .map(|shelved| shelved.item)
            .filter(|item| asked.is_none_or(|asked| asked == item.id.0))
            .collect();
        let joined = Joined::read(connection, &items)?;
        serving = serving_branches(&rules, &joined.network(), &holder, &items, &serving);
    }
    Ok(serving)
}

/// What the page of the pickup change shows; `None` when the hold is not the patron's.
pub(crate) fn choices(
    connection: &Connection,
    (patron, id): (PatronId, HoldId),
    today: Date,
    policy: &CirculationPolicy,
) -> rusqlite::Result<Option<Result<PickupChoices, PickupChangeRefusal>>> {
    let Some(hold) = own_hold(connection, patron, id)? else {
        return Ok(None);
    };
    if let Err(refusal) = may_move(&hold, policy.patron_changes_pickup().value) {
        return Ok(Some(Err(refusal)));
    }
    let serving = serving(connection, patron, &hold, (today, policy))?;
    let mut statement = connection.prepare_cached("SELECT id, name FROM branches ORDER BY name")?;
    let branches = statement
        .query_map([], |row| Ok((BranchId(row.get(0)?), row.get(1)?)))?
        .filter(|row| {
            row.as_ref()
                .map_or(true, |(branch, _): &(BranchId, String)| {
                    serving.contains(branch)
                })
        })
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some(Ok(PickupChoices {
        title: hold.title,
        pickup: hold.pickup,
        now: hold.pickup_name,
        branches,
    })))
}

/// Applies `circ.change_hold_pickup`. Only the pickup branch changes: the hold keeps its
/// place in the queue and its suspension. An Item already on the way keeps its transfer, and
/// the check-in where it arrives sends it on, as in Koha.
///
/// Koha: `Koha::Hold::set_pickup_location`, after `can_update_pickup_location_opac`
/// (`opac/opac-modrequest.pl`)
pub(crate) fn change(
    connection: &Connection,
    request: &HoldPickupChange,
    policy: &CirculationPolicy,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let hold = own_hold(connection, request.patron, request.hold)
        .map_err(storage)?
        .ok_or_else(|| refused(HoldRefused::UnknownHold))?;
    may_move(&hold, policy.patron_changes_pickup().value)
        .map_err(|refusal| refused(HoldRefused::PickupChange(refusal)))?;
    if !branches(connection)
        .map_err(storage)?
        .contains(&request.pickup)
    {
        return Err(refused(HoldRefused::UnknownBranch));
    }
    let serves = serving(
        connection,
        request.patron,
        &hold,
        (request.at.date(), policy),
    )
    .map_err(storage)?
    .contains(&request.pickup);
    if !serves {
        return Err(refused(HoldRefused::Rules(HoldRefusal::PickupNotValid)));
    }
    connection
        .execute(
            "UPDATE holds SET pickup_id = ?2
             WHERE id = ?1 OR request_id = (SELECT request_id FROM holds WHERE id = ?1)",
            params![request.hold.0, request.pickup.0],
        )
        .map_err(storage)?;
    Ok(WriteOutput::Circulation(
        CirculationOutput::HoldPickupChanged,
    ))
}

/// How many holds the patrons placed themselves, and how many of them are for a branch other
/// than their own: what the library choosing the branch would no longer let them do.
pub(crate) fn elsewhere(connection: &Connection) -> rusqlite::Result<Impact> {
    let count = |n: i64| u64::try_from(n).unwrap_or(0);
    connection.query_row(
        "SELECT count(*), count(*) FILTER (WHERE h.pickup_id <> p.branch_id)
         FROM holds h JOIN patrons p ON p.id = h.patron_id
         WHERE h.channel = ?1",
        [HoldChannel::Patron.code()],
        |row| {
            Ok(Impact::HoldsPickedUpElsewhere {
                holds: count(row.get(0)?),
                elsewhere: count(row.get(1)?),
            })
        },
    )
}

/// How many holds their patrons may move with the choice in force and with `value`.
pub(crate) fn impact(
    connection: &Connection,
    in_force: MovableStatuses,
    value: OptionSet,
) -> rusqlite::Result<Impact> {
    let after = value
        .names()
        .into_iter()
        .filter_map(MovableStatus::from_koha)
        .fold(MovableStatuses::NONE, MovableStatuses::with);
    let mut statement =
        connection.prepare_cached("SELECT found, suspended, count(*) FROM holds GROUP BY 1, 2")?;
    let groups = statement
        .query_map([], |row| {
            let found: Option<String> = row.get(0)?;
            Ok((
                found.as_deref().and_then(Found::from_code),
                row.get::<_, bool>(1)?,
                u64::try_from(row.get::<_, i64>(2)?).unwrap_or(0),
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let count = |allowed: Option<MovableStatuses>| {
        groups
            .iter()
            .filter(|(found, suspended, _)| allowed.is_none_or(|set| set.lets(*found, *suspended)))
            .map(|(_, _, holds)| holds)
            .sum()
    };
    Ok(Impact::HoldsThatMayMove {
        now: count(Some(in_force)),
        after: count(Some(after)),
        holds: count(None),
    })
}
