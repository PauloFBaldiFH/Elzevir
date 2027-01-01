// SPDX-License-Identifier: GPL-3.0-or-later
//! `hold_requests`: one request with a hold in the queue of each edition of a Work
//! (docs/specs/circulation/any-edition.md).

use std::collections::HashMap;

use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::hold_requests::{
    AnyEditionHeld, AnyEditionHold, AnyEditionOffer, AnyEditionRefusal, EditionHeld,
    EditionOffered, EditionRemoval,
};
use elzevir_app::holds::{HoldChannel, HoldId, HoldRefused};
use elzevir_app::undo_checkout::{FilledHold, FilledRequest};
use elzevir_domain::any_edition::{Edition, Editions, editions_that_serve};
use elzevir_domain::catalog::{BranchId, InstanceId, Money, WorkId};
use elzevir_domain::hold::{HoldTarget, RequestId};
use elzevir_domain::hold_fee::{HoldFeeDue, HoldFeeMoment, fee_of_each_edition, request_fee};
use elzevir_domain::patron::PatronId;
use elzevir_domain::patron_activity::Activity;
use elzevir_domain::policy::{CirculationPolicy, HoldPlacer};
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::hold_fees::{charge, title_queue};
use crate::holds::{
    EditionFees, NewHold, day_and_note, fix_priority, hold_patron, insert, pickup_branches,
    rules_answer,
};
use crate::{CommandFailed, StoreError};

type Applied = Result<WriteOutput, CommandFailed<WriteRefusal>>;

fn refused(refusal: HoldRefused) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Hold(refusal)))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// Whether another hold of the request of `h` is set aside, so no Item answers this one
/// (item 7).
///
/// Koha: `Koha::Holds->filter_by_found` with `skip_non_target_holds_query`.
macro_rules! other_set_aside {
    () => {
        "EXISTS (SELECT 1 FROM holds other WHERE other.request_id = h.request_id
                 AND other.id <> h.id AND other.found IS NOT NULL)"
    };
}
pub(crate) use other_set_aside;

/// Adds the request a hold belongs to; a hold placed before belongs to none.
pub(crate) fn add_column(connection: &Connection) -> rusqlite::Result<()> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('holds') WHERE name = 'request_id')",
        [],
        |row| row.get(0),
    )?;
    if !present {
        connection.execute_batch(
            "ALTER TABLE holds ADD COLUMN request_id INTEGER REFERENCES hold_requests (id);",
        )?;
    }
    connection.execute_batch(
        "CREATE INDEX IF NOT EXISTS holds_by_request ON holds (request_id)
             WHERE request_id IS NOT NULL;",
    )
}

/// The editions of `work`, the most recent last, with whether each is a serial or comes in
/// parts (item 2). Whether the patron may hold each is asked apart.
pub(crate) fn editions(connection: &Connection, work: WorkId) -> rusqlite::Result<Vec<Edition>> {
    connection
        .prepare_cached(
            "SELECT n.id, n.opac_hidden = 0,
                    EXISTS (SELECT 1 FROM subscriptions s WHERE s.instance_id = n.id)
                    OR EXISTS (SELECT 1 FROM statements s
                               JOIN ontology_names p ON p.id = s.property
                               JOIN lc_concepts c ON c.id = s.concept
                               WHERE s.subject_kind = 3 AND s.subject_id = n.id
                                 AND s.parent IS NULL AND p.name = 'issuance'
                                 AND c.code = 'serl'),
                    EXISTS (SELECT 1 FROM items i JOIN item_issues u ON u.item_id = i.id
                            WHERE i.instance_id = n.id AND trim(coalesce(u.enumeration, '')) <> '')
                    OR EXISTS (SELECT 1 FROM statements s
                               JOIN ontology_names p ON p.id = s.property
                               JOIN lc_concepts c ON c.id = s.concept
                               WHERE s.subject_kind = 3 AND s.subject_id = n.id
                                 AND s.parent IS NULL AND p.name = 'issuance'
                                 AND c.code = 'mulm')
                    OR EXISTS (SELECT 1 FROM statements t
                               JOIN ontology_names tp ON tp.id = t.property
                               JOIN statements s ON s.parent = t.id
                               JOIN ontology_names p ON p.id = s.property
                               WHERE t.subject_kind = 3 AND t.subject_id = n.id
                                 AND t.parent IS NULL AND tp.name = 'title'
                                 AND p.name IN ('partNumber', 'partName'))
             FROM instances n WHERE n.work_id = ?1 ORDER BY n.id",
        )?
        .query_map([work.0], |row| {
            Ok(Edition {
                instance: InstanceId(row.get(0)?),
                seen: row.get(1)?,
                serial: row.get(2)?,
                in_parts: row.get(3)?,
                holdable: Ok(()),
            })
        })?
        .collect()
}

/// What the page of the request offers `patron` for the Work of `instance` (item 2): the
/// branches where the most editions may be picked up, and which editions those are.
pub(crate) fn offer(
    connection: &Connection,
    (patron, instance): (PatronId, InstanceId),
    at: &jiff::Zoned,
    policy: &CirculationPolicy,
) -> Result<Result<AnyEditionOffer, AnyEditionRefusal>, CommandFailed<WriteRefusal>> {
    if !policy.any_edition().value {
        return Ok(Err(AnyEditionRefusal::Off));
    }
    let work = WorkId(
        connection
            .prepare_cached("SELECT work_id FROM instances WHERE id = ?1")
            .and_then(|mut work| work.query_row([instance.0], |row| row.get(0)))
            .map_err(storage)?,
    );
    let mut looked = editions(connection, work).map_err(storage)?;
    // Most Works have one edition, or come in volumes: no rule is read for them.
    if let Err(refusal) = editions_that_serve(&looked) {
        return Ok(Err(refusal));
    }
    let mut fees = HashMap::new();
    let mut best: Option<Editions> = None;
    let mut pickups = Vec::new();
    let mut refusal = AnyEditionRefusal::Off;
    for pickup in pickup_branches(connection).map_err(storage)? {
        for edition in looked.iter_mut().filter(|edition| edition.seen) {
            let hold = NewHold {
                patron,
                instance: edition.instance,
                target: HoldTarget::Record,
                volume: None,
                pickup,
                placer: HoldPlacer::Patron,
                // The offer comes before the patron writes any.
                days: None,
                note: None,
                exception: None,
                at,
            };
            let (answer, of_items) = rules_answer(connection, &hold, policy, None)?;
            edition.holdable = answer;
            fees.insert(edition.instance.0, of_items);
        }
        match editions_that_serve(&looked) {
            Err(found) => refusal = found,
            Ok(found) => {
                let most = best.as_ref().map_or(0, |best| best.serving.len());
                if found.serving.len() > most {
                    pickups.clear();
                }
                if found.serving.len() >= most {
                    pickups.push((pickup, found.serving.clone()));
                }
                if found.serving.len() > most {
                    best = Some(found);
                }
            }
        }
    }
    let Some(best) = best else {
        return Ok(Err(refusal));
    };
    let shown = |instance| edition_offered(connection, work, instance);
    Ok(Ok(AnyEditionOffer {
        work,
        fee: fees_of(connection, patron, (&best.serving, &fees, &[]), policy)
            .map_err(storage)?
            .told,
        pickups: pickups
            .into_iter()
            .filter(|(_, serving)| *serving == best.serving)
            .map(|(pickup, _)| pickup)
            .collect::<Vec<BranchId>>(),
        serving: best
            .serving
            .iter()
            .map(|serving| shown(*serving))
            .collect::<Result<_, _>>()?,
        left_out: best
            .left_out
            .iter()
            .map(|(left, why)| Ok((shown(*left)?, *why)))
            .collect::<Result<_, CommandFailed<WriteRefusal>>>()?,
    }))
}

fn edition_offered(
    connection: &Connection,
    work: WorkId,
    instance: InstanceId,
) -> Result<EditionOffered, CommandFailed<WriteRefusal>> {
    let material = crate::catalog::material(connection, work.0, instance.0)?;
    connection
        .prepare_cached(
            "SELECT n.title, n.date,
                    (SELECT count(*) FROM holds h WHERE h.instance_id = n.id AND h.found IS NULL)
             FROM instances n WHERE n.id = ?1",
        )
        .and_then(|mut edition| {
            edition.query_row([instance.0], |row| {
                Ok(EditionOffered {
                    instance,
                    title: row.get(0)?,
                    date: row.get(1)?,
                    material,
                    waiting: row.get(2)?,
                })
            })
        })
        .map_err(storage)
}

/// Applies `circ.hold_any_edition`: every edition is checked before anything is written, and
/// each hold goes to the end of its queue (items 2 to 5).
///
/// Koha: `Koha::Patron::create_hold_group`, which ties holds already placed.
pub(crate) fn hold_any_edition(
    connection: &Connection,
    asked: &AnyEditionHold,
    policy: &CirculationPolicy,
) -> Applied {
    if !policy.any_edition().value {
        return Err(refused(HoldRefused::AnyEdition(AnyEditionRefusal::Off)));
    }
    let (placer, channel) = if asked.by_patron {
        (HoldPlacer::Patron, HoldChannel::Patron)
    } else {
        (HoldPlacer::Staff, HoldChannel::Staff)
    };
    let pickup = if asked.by_patron && !policy.patrons_choose_pickup().value {
        // The library chooses, and no Item was asked for: the patron's own branch.
        hold_patron(connection, asked.patron, (asked.at.date(), policy))
            .map_err(storage)?
            .ok_or_else(|| refused(HoldRefused::UnknownPatron))?
            .branch
    } else {
        asked.pickup
    };
    let on = |instance| NewHold {
        patron: asked.patron,
        instance,
        target: HoldTarget::Record,
        volume: None,
        pickup,
        placer,
        days: Some((asked.from, asked.until)),
        note: asked.note.as_deref(),
        exception: None,
        at: &asked.at,
    };
    let mut editions = editions(connection, asked.work).map_err(storage)?;
    let mut fees = HashMap::new();
    for edition in editions.iter_mut().filter(|edition| edition.seen) {
        let (answer, of_items) = rules_answer(connection, &on(edition.instance), policy, None)?;
        edition.holdable = answer;
        fees.insert(edition.instance.0, of_items);
    }
    // One fee is the one the page of the request said, for every edition that serves: taking
    // one out does not change it.
    let all = editions_that_serve(&editions).map_or_else(|_| Vec::new(), |all| all.serving);
    editions.retain(|edition| !asked.without.contains(&edition.instance));
    // The days and the note are the request's: they are read once, for every edition.
    let start = day_and_note(&on(InstanceId(0)), policy).map_err(refused)?;
    let editions = editions_that_serve(&editions)
        .map_err(|refusal| refused(HoldRefused::AnyEdition(refusal)))?;
    connection
        .execute(
            "INSERT INTO hold_requests (work_id, placed_on) VALUES (?1, ?2)",
            params![asked.work.0, asked.at.date().to_string()],
        )
        .map_err(storage)?;
    let request = RequestId(connection.last_insert_rowid());
    // An edition that joins later costs nothing.
    let cost = fees_of(
        connection,
        asked.patron,
        (&all, &fees, &asked.without),
        policy,
    )
    .map_err(storage)?;
    for (instance, fee, home) in cost.charged {
        charge(connection, &on(instance), (fee, home)).map_err(storage)?;
    }
    for unwanted in &asked.without {
        connection
            .prepare_cached(
                "INSERT OR IGNORE INTO hold_request_exclusions (request_id, instance_id)
                 SELECT ?1, id FROM instances WHERE id = ?2 AND work_id = ?3",
            )
            .and_then(|mut keep| keep.execute([request.0, unwanted.0, asked.work.0]))
            .map_err(storage)?;
    }
    let mut holds = Vec::with_capacity(editions.serving.len());
    for instance in editions.serving {
        let queued = insert(
            connection,
            &on(instance),
            (channel, start.clone(), Some(request)),
            policy,
        )
        .map_err(storage)?;
        holds.push(EditionHeld {
            instance,
            hold: queued.hold,
            priority: queued.priority,
        });
    }
    // One message for one request, by the title of its first edition.
    if let Some(first) = holds.first() {
        crate::hold_placed_notices::queue(connection, first.hold.0, &asked.at, policy)
            .map_err(storage)?;
    }
    let active = (asked.patron, Activity::Hold, asked.at.date());
    crate::patron_activity::note(connection, policy, active).map_err(storage)?;
    Ok(WriteOutput::Circulation(CirculationOutput::AnyEditionHeld(
        AnyEditionHeld {
            request,
            holds,
            left_out: editions.left_out,
            fee: cost.told,
        },
    )))
}

/// What a request costs: what the patron is told, and the lines it writes in the account.
struct RequestFees {
    /// How much, and when it is paid.
    told: Option<(HoldFeeDue, Money)>,
    /// What is charged as it is placed: the edition it names, how much, and the patron's own
    /// branch.
    charged: Vec<(InstanceId, Money, BranchId)>,
}

/// What a request of `patron` costs when the editions `serving` serve and `without` are left
/// out of it: one fee, or that of each edition where the library says so (items 5a and 5b).
fn fees_of(
    connection: &Connection,
    patron: PatronId,
    (serving, fees, without): (&[InstanceId], &HashMap<i64, EditionFees>, &[InstanceId]),
    policy: &CirculationPolicy,
) -> rusqlite::Result<RequestFees> {
    let mut named = Vec::with_capacity(serving.len());
    let mut editions = Vec::with_capacity(serving.len());
    for instance in serving {
        let Some(edition) = fees.get(&instance.0) else {
            continue;
        };
        named.push((*instance, edition.home));
        let queue = title_queue(connection, patron, instance.0)?;
        editions.push((queue, edition.fees.clone()));
    }
    let ways = (policy.hold_fee_mode().value, policy.title_hold_fee().value);
    // Paid with the loan, only the edition lent is charged, whatever the library says here.
    if policy.any_edition_fee_each().value && ways.0 != HoldFeeMoment::Collected {
        let charged: Vec<_> = named
            .into_iter()
            .zip(fee_of_each_edition(ways, &editions))
            .filter(|((instance, _), fee)| fee.0 > 0 && !without.contains(instance))
            .map(|((instance, home), fee)| (instance, fee, home))
            .collect();
        let sum = charged.iter().map(|(_, fee, _)| fee.0).sum();
        return Ok(RequestFees {
            told: (sum > 0).then_some((HoldFeeDue::Now, Money(sum))),
            charged,
        });
    }
    // One fee goes to the account by the title of the first edition.
    let told = request_fee(ways, &editions);
    let first = named
        .iter()
        .find(|(instance, _)| !without.contains(instance));
    let charged = match (told, first) {
        (Some((HoldFeeDue::Now, fee)), Some((instance, home))) => vec![(*instance, fee, *home)],
        _ => Vec::new(),
    };
    Ok(RequestFees { told, charged })
}

/// The request of `hold`, when it belongs to one.
fn request_of(connection: &Connection, hold: i64) -> rusqlite::Result<Option<RequestId>> {
    connection
        .prepare_cached("SELECT request_id FROM holds WHERE id = ?1")?
        .query_row([hold], |row| row.get::<_, Option<i64>>(0))
        .optional()
        .map(|found| found.flatten().map(RequestId))
}

/// The holds of `request` but `hold`, each with its edition.
fn others(
    connection: &Connection,
    request: RequestId,
    hold: i64,
) -> rusqlite::Result<Vec<(HoldId, InstanceId)>> {
    connection
        .prepare_cached(
            "SELECT id, instance_id FROM holds WHERE request_id = ?1 AND id <> ?2 ORDER BY id",
        )?
        .query_map([request.0, hold], |row| {
            Ok((HoldId(row.get(0)?), InstanceId(row.get(1)?)))
        })?
        .collect()
}

/// Every hold of the request of `hold`, with its edition and the Item it is on; `hold` alone
/// when it belongs to none.
pub(crate) fn whole_request(
    connection: &Connection,
    hold: HoldId,
) -> rusqlite::Result<Vec<(InstanceId, Option<i64>)>> {
    connection
        .prepare_cached(
            "SELECT instance_id, item_id FROM holds
             WHERE id = ?1 OR request_id = (SELECT request_id FROM holds WHERE id = ?1)
             ORDER BY id",
        )?
        .query_map([hold.0], |row| Ok((InstanceId(row.get(0)?), row.get(1)?)))?
        .collect()
}

/// Whether another hold of the same request is set aside.
pub(crate) fn passed_over(connection: &Connection, hold: HoldId) -> rusqlite::Result<bool> {
    connection
        .prepare_cached(concat!(
            "SELECT EXISTS (SELECT 1 FROM holds h WHERE h.id = ?1 AND ",
            other_set_aside!(),
            ")"
        ))?
        .query_row([hold.0], |row| row.get(0))
}

fn delete_hold(connection: &Connection, hold: i64) -> rusqlite::Result<()> {
    connection
        .prepare_cached("DELETE FROM holds WHERE id = ?1")?
        .execute([hold])
        .map(drop)
}

/// Deletes `hold`, whose end is already written, and the rest of its request with it: they
/// leave no line of their own (items 13 to 15). What they were is given back, for a checkout
/// to be undone.
pub(crate) fn close(
    connection: &Connection,
    hold: HoldId,
) -> rusqlite::Result<Option<FilledRequest>> {
    let request = request_of(connection, hold.0)?;
    delete_hold(connection, hold.0)?;
    let Some(request) = request else {
        return Ok(None);
    };
    let (work, placed_on) = connection
        .prepare_cached("SELECT work_id, placed_on FROM hold_requests WHERE id = ?1")?
        .query_row([request.0], |row| {
            Ok((row.get::<_, Option<i64>>(0)?.map(WorkId), row.get(1)?))
        })?;
    let taken_out = connection
        .prepare_cached(
            "SELECT instance_id FROM hold_request_exclusions WHERE request_id = ?1
             ORDER BY instance_id",
        )?
        .query_map([request.0], |row| row.get(0).map(InstanceId))?
        .collect::<rusqlite::Result<_>>()?;
    let mut ended = Vec::new();
    for (other, instance) in others(connection, request, hold.0)? {
        ended.push(crate::undo_checkout::whole_hold(connection, other)?);
        delete_hold(connection, other.0)?;
        fix_priority(connection, instance.0)?;
    }
    connection
        .prepare_cached("DELETE FROM hold_requests WHERE id = ?1")?
        .execute([request.0])?;
    Ok(Some(FilledRequest {
        work,
        placed_on,
        others: ended,
        taken_out,
    }))
}

/// Takes `hold` out of its request with no line among the ended holds, and lets the request
/// of one edition become an ordinary hold (item 14); `false` when it belongs to none.
pub(crate) fn take_out(connection: &Connection, hold: HoldId) -> rusqlite::Result<bool> {
    let Some(request) = request_of(connection, hold.0)? else {
        return Ok(false);
    };
    let instance: i64 = connection
        .prepare_cached("SELECT instance_id FROM holds WHERE id = ?1")?
        .query_row([hold.0], |row| row.get(0))?;
    drop_hold(connection, hold, InstanceId(instance))?;
    dissolve_small(connection, request)?;
    Ok(true)
}

/// Deletes a hold of `instance` with no line among the ended holds; its queue closes up.
pub(crate) fn drop_hold(
    connection: &Connection,
    hold: HoldId,
    instance: InstanceId,
) -> rusqlite::Result<()> {
    delete_hold(connection, hold.0)?;
    fix_priority(connection, instance.0)
}

/// Lets go the hold of a `request` with fewer than two: it is an ordinary hold from now on.
pub(crate) fn dissolve_small(connection: &Connection, request: RequestId) -> rusqlite::Result<()> {
    let editions: i64 = connection
        .prepare_cached("SELECT count(*) FROM holds WHERE request_id = ?1")?
        .query_row([request.0], |row| row.get(0))?;
    if editions > 1 {
        return Ok(());
    }
    connection
        .prepare_cached("UPDATE holds SET request_id = NULL WHERE request_id = ?1")?
        .execute([request.0])?;
    connection
        .prepare_cached("DELETE FROM hold_requests WHERE id = ?1")?
        .execute([request.0])
        .map(drop)
}

/// Keeps `instance` out of `request` from now on.
fn exclude(
    connection: &Connection,
    request: RequestId,
    instance: InstanceId,
) -> rusqlite::Result<()> {
    connection
        .prepare_cached(
            "INSERT OR IGNORE INTO hold_request_exclusions (request_id, instance_id)
             SELECT ?1, id FROM instances WHERE id = ?2",
        )?
        .execute([request.0, instance.0])
        .map(drop)
}

/// Applies `circ.take_edition_out` (item 14). The edition set aside is not taken out: it is
/// the one the request goes on with, so it is cancelled or picked up.
pub(crate) fn take_edition_out(connection: &Connection, removal: &EditionRemoval) -> Applied {
    let (set_aside, instance, request): (bool, i64, Option<i64>) = connection
        .query_row(
            "SELECT found IS NOT NULL, instance_id, request_id FROM holds
             WHERE id = ?1 AND patron_id = ?2",
            params![removal.hold.0, removal.patron.0],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(storage)?
        .ok_or_else(|| refused(HoldRefused::UnknownHold))?;
    let Some(request) = request.map(RequestId) else {
        return Err(refused(HoldRefused::NotInRequest));
    };
    if set_aside {
        return Err(refused(HoldRefused::SetAside));
    }
    exclude(connection, request, InstanceId(instance)).map_err(storage)?;
    take_out(connection, removal.hold).map_err(storage)?;
    Ok(WriteOutput::Circulation(CirculationOutput::EditionTakenOut))
}

/// Puts a request back around `hold`, given back when a checkout was undone: each edition at
/// its place, but those whose record is gone or that the patron holds again since then.
pub(crate) fn give_back(
    connection: &Connection,
    hold: HoldId,
    request: &FilledRequest,
    put: impl Fn(&FilledHold) -> rusqlite::Result<HoldId>,
) -> rusqlite::Result<()> {
    let mut holds = vec![hold];
    for other in &request.others {
        let fits: bool = connection
            .prepare_cached(
                "SELECT EXISTS (SELECT 1 FROM instances WHERE id = ?1)
                    AND NOT EXISTS (SELECT 1 FROM holds WHERE instance_id = ?1 AND patron_id =
                                        (SELECT patron_id FROM holds WHERE id = ?2))",
            )?
            .query_row([other.instance, hold.0], |row| row.get(0))?;
        if fits {
            holds.push(put(other)?);
        }
    }
    if holds.len() < 2 {
        return Ok(());
    }
    connection.execute(
        "INSERT INTO hold_requests (work_id, placed_on)
         VALUES ((SELECT id FROM works WHERE id = ?1), ?2)",
        params![request.work.map(|work| work.0), request.placed_on],
    )?;
    let request_id = connection.last_insert_rowid();
    for instance in &request.taken_out {
        exclude(connection, RequestId(request_id), *instance)?;
    }
    for hold in holds {
        connection
            .prepare_cached("UPDATE holds SET request_id = ?2 WHERE id = ?1")?
            .execute([hold.0, request_id])?;
    }
    Ok(())
}
