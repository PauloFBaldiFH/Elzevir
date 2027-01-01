// SPDX-License-Identifier: GPL-3.0-or-later
//! `holds` and `ended_holds`: the queues of holds (docs/specs/circulation/holds.md).

use std::collections::{BTreeMap, BTreeSet};

use elzevir_app::accounts::SendId;
use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::branch_desks::BranchDeskId;
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::desk_exceptions::DeskException;
use elzevir_app::holds::{
    CheckinHold, ComesFrom, HoldAside, HoldCancellation, HoldChannel, HoldExceptionRefusal, HoldId,
    HoldLevel, HoldPlaced, HoldRefused, HoldRequest, PassedOn, PatronHold, SetAside, Suspension,
};
use elzevir_app::holds_to_pull::PullBy;
use elzevir_app::loans::checked_barcode;
use elzevir_app::undo_checkout::FilledHold;
use elzevir_domain::branch_group::BranchNetwork;
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, Money, PolicyId};
use elzevir_domain::checkout::loan_rule;
use elzevir_domain::circulation_rules::{CirculationRule, RuleScopeKey};
use elzevir_domain::high_holds::RecordItem;
use elzevir_domain::hold::{
    CurrentHold, Found, HoldChoices, HoldItem, HoldMatch, HoldPatron, HoldRefusal,
    HoldRequestFacts, HoldShelf, HoldTarget, QueueState, QueuedHold, RequestId, ShelvedItem,
    TransferLimit, WaitingPatron, check_hold, expires_despite_closed_days, fixed_pickup,
    hold_for_item, holdable_ignoring_counts, kept_from_holds, last_pickup_day, others_fill_queue,
    passes_by_exception, pickup_days, recalled_pickup_days,
};
use elzevir_domain::hold_days::{check_days, state_in_queue};
use elzevir_domain::hold_end::{past_end, queue_end, waiting_end};
use elzevir_domain::hold_fee::{hold_fee, title_fees};
use elzevir_domain::hold_note::check_note;
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use elzevir_domain::patron_activity::Activity;
use elzevir_domain::policy::CirculationPolicy;
use elzevir_domain::policy::HoldPlacer;
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, params};

use crate::branch_desks::PICKUP;
use crate::branch_groups::{Joined, groups};
use crate::calendar::read_calendar;
use crate::circulation_rules::read_rules;
use crate::course_rules::current_policy;
use crate::hold_cancellation_requests::giving_up;
use crate::hold_requests::{close, other_set_aside, passed_over};
use crate::hold_volumes::{kept_from, may_keep, of_volume};
use crate::loans::USE_DAYS_MODE;
use crate::next_id::next_id;
use crate::notices::{WaitingHold, queue_hold_notice};
use crate::renewals::expired;
use crate::restrictions::restricted;
use crate::shelf_pickup;
use crate::{CommandFailed, StoreError};

type Applied = Result<WriteOutput, CommandFailed<WriteRefusal>>;

fn refused(refusal: HoldRefused) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Hold(refusal)))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    CommandFailed::from(StoreError::from(error))
}

pub(crate) fn date(text: &str, column: usize) -> rusqlite::Result<Date> {
    text.parse().map_err(|error: jiff::Error| {
        rusqlite::Error::FromSqlConversionFailure(column, Type::Text, error.into())
    })
}

/// The patron as the hold rules of `policy` see them, at `today`.
pub(crate) fn hold_patron(
    connection: &Connection,
    patron: PatronId,
    (today, policy): (Date, &CirculationPolicy),
) -> rusqlite::Result<Option<HoldPatron>> {
    let Some((branch, category)) = connection
        .query_row(
            "SELECT branch_id, category_id FROM patrons
             WHERE id = ?1 AND anonymized_at IS NULL",
            [patron.0],
            |row| Ok((BranchId(row.get(0)?), PatronCategoryId(row.get(1)?))),
        )
        .optional()?
    else {
        return Ok(None);
    };
    let suspended = restricted(connection, patron, today)?.is_some();
    // Koha: `Koha::Account::balance`, debits and credits together.
    let balance: i64 = connection.query_row(
        "SELECT coalesce(sum(outstanding), 0) FROM account_lines WHERE patron_id = ?1",
        [patron.0],
        |row| row.get(0),
    )?;
    Ok(Some(HoldPatron {
        branch,
        rules_of: policy.hold_rules_of().value,
        apart: crate::items_apart::holds(connection, policy)?,
        category,
        expired: expired(connection, patron, today)?,
        suspended,
        balance: Money(balance),
    }))
}

pub(crate) fn current_holds(
    connection: &Connection,
    patron: PatronId,
    today: Date,
) -> rusqlite::Result<Vec<CurrentHold>> {
    let mut statement = connection.prepare_cached(
        // A hold for a later day counts on that day, as Koha's `reservedate`; a request is of
        // the day it was asked, whenever an edition joined it.
        "SELECT h.instance_id, h.item_id, i.policy_id,
                coalesce(h.starts_on, r.placed_on, h.placed_on),
                i.home_branch, h.request_id
         FROM holds h LEFT JOIN items i ON i.id = h.item_id
              LEFT JOIN hold_requests r ON r.id = h.request_id
         WHERE h.patron_id = ?1",
    )?;
    statement
        .query_map([patron.0], |row| {
            let placed_on: String = row.get(3)?;
            let item = row.get::<_, Option<i64>>(1)?.map(ItemId);
            let own = row.get::<_, Option<i64>>(2)?.map(PolicyId);
            Ok(CurrentHold {
                instance: InstanceId(row.get(0)?),
                item,
                policy: item
                    .zip(own)
                    .map(|(item, own)| current_policy(connection, item, own, today))
                    .transpose()?,
                home: row.get::<_, Option<i64>>(4)?.map(BranchId),
                placed_on: date(&placed_on, 3)?,
                request: row.get::<_, Option<i64>>(5)?.map(RequestId),
            })
        })?
        .collect()
}

/// The Items of the Instance with where each stands for `onshelfholds`
/// (docs/specs/circulation/holds.md, item 6).
///
/// Koha: `IsAvailableForItemLevelRequest` (`itemlost`, `withdrawn`, `notforloan`, `onloan`,
/// holds found with the Item).
pub(crate) fn instance_items(
    connection: &Connection,
    instance: i64,
    (today, policy): (Date, &CirculationPolicy),
) -> rusqlite::Result<Vec<ShelvedItem>> {
    let mut items = shelved_items(connection, instance, policy)?;
    for ShelvedItem { item, .. } in &mut items {
        item.policy = current_policy(connection, item.id, item.policy, today)?;
    }
    Ok(items)
}

/// The same Items with their own policy, for who only asks where each stands.
pub(crate) fn shelved_items(
    connection: &Connection,
    instance: i64,
    policy: &CirculationPolicy,
) -> rusqlite::Result<Vec<ShelvedItem>> {
    let mut statement = connection.prepare_cached(
        "SELECT i.id, i.home_branch, i.holding_branch, i.policy_id,
                CASE
                    WHEN i.lost <> 0 OR i.withdrawn <> 0 OR i.not_for_loan > 0 THEN 2
                    WHEN EXISTS (SELECT 1 FROM kit_items k WHERE k.item_id = i.id)
                         THEN CASE WHEN ?3 THEN 1 ELSE 2 END
                    WHEN i.not_for_loan < 0
                         OR EXISTS (SELECT 1 FROM items_out l WHERE l.item_id = i.id)
                         OR EXISTS (SELECT 1 FROM holds h
                                    WHERE h.item_id = i.id AND h.found IS NOT NULL) THEN 1
                    ELSE 0
                END,
                i.damaged <> 0 AND NOT ?2
         FROM items i
         WHERE i.instance_id = ?1 ORDER BY i.id",
    )?;
    let on_damaged = policy.holds_on_damaged_items().value;
    let in_kit = policy.hold_item_in_kit().value;
    statement
        .query_map(params![instance, on_damaged, in_kit], |row| {
            let shelf = match row.get::<_, i64>(4)? {
                0 => HoldShelf::OnShelf,
                1 => HoldShelf::Out,
                _ => HoldShelf::OutOfCirculation,
            };
            Ok(ShelvedItem {
                item: HoldItem {
                    id: ItemId(row.get(0)?),
                    home: BranchId(row.get(1)?),
                    holding: BranchId(row.get(2)?),
                    policy: PolicyId(row.get(3)?),
                },
                shelf,
                kept_damaged: row.get(5)?,
            })
        })?
        .collect()
}

/// Whether the patron has an Item of the Instance on loan, in a library that then takes no
/// hold on it (docs/specs/circulation/holds.md, item 6a).
///
/// Koha: `C4::Circulation::CheckIfIssuedToPatron`, with `AllowHoldsOnPatronsPossessions`.
fn already_lent(
    connection: &Connection,
    patron: PatronId,
    instance: i64,
    policy: &CirculationPolicy,
) -> rusqlite::Result<bool> {
    if policy.holds_on_own_loans().value {
        return Ok(false);
    }
    connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM loans l JOIN items i ON i.id = l.item_id
                        WHERE l.patron_id = ?1 AND i.instance_id = ?2)",
        params![patron.0, instance],
        |row| row.get(0),
    )
}

/// Whether the Item is wanted for the booking of somebody else before the patron of `hold` would
/// have had it on the shelf for the time the library gives, so that it serves other holds only
/// (docs/specs/circulation/bookings.md, item 16).
pub(crate) fn kept_for_booking(
    connection: &Connection,
    hold: HoldId,
    (item, policy): (ItemId, PolicyId),
    (today, circulation): (Date, &CirculationPolicy),
) -> rusqlite::Result<bool> {
    let Some(aside) = find_aside(connection, hold)? else {
        return Ok(false);
    };
    let whose = Some(aside.patron);
    let Some(from) = crate::bookings::wanted_from(connection, item, whose, today)? else {
        return Ok(false);
    };
    Ok(from <= waits_until(connection, (&aside, policy), today, circulation)?)
}

/// The queue without the holds [`kept_from`] says the Item does not answer. One already set aside
/// stays.
fn answered_by(
    connection: &Connection,
    item: &HoldItem,
    mut queue: Vec<QueuedHold>,
    when: (Date, &CirculationPolicy),
) -> rusqlite::Result<Vec<QueuedHold>> {
    if may_keep(connection)? {
        let mut kept = BTreeSet::new();
        for hold in &queue {
            if !matches!(hold.state, QueueState::Found(_))
                && kept_from(connection, hold.id, (item.id, item.policy), when)?
            {
                kept.insert(hold.id);
            }
        }
        queue.retain(|hold| !kept.contains(&hold.id));
    }
    Ok(queue)
}

/// Whether the Item fills no hold at all, by its statuses, the library's choice, and the kit it
/// is kept in (docs/specs/circulation/kits.md, item 17).
fn kept_out(
    connection: &Connection,
    item: ItemId,
    policy: &CirculationPolicy,
) -> rusqlite::Result<bool> {
    let on_damaged = policy.holds_on_damaged_items().value;
    let left_out = crate::desk_statuses::without_holds(connection)?;
    connection.query_row(
        "SELECT not_for_loan, damaged <> 0,
                EXISTS (SELECT 1 FROM kit_items WHERE item_id = items.id)
         FROM items WHERE id = ?1",
        [item.0],
        |row| {
            let by_status = kept_from_holds(row.get(0)?, &left_out, row.get(1)?, on_damaged);
            Ok(by_status || row.get(2)?)
        },
    )
}

/// The transfer limits of the policies of `items` (docs/specs/circulation/transfers.md,
/// item 15).
pub(crate) fn limits_of<'a>(
    connection: &Connection,
    items: impl IntoIterator<Item = &'a HoldItem>,
) -> rusqlite::Result<Vec<TransferLimit>> {
    let mut policies: Vec<PolicyId> = items.into_iter().map(|item| item.policy).collect();
    policies.sort_unstable();
    policies.dedup();
    let mut limits = Vec::new();
    for policy in policies {
        let pairs = crate::transfers::limits(connection, policy)?;
        limits.extend(
            pairs
                .into_iter()
                .map(|(from, to)| TransferLimit { policy, from, to }),
        );
    }
    Ok(limits)
}

pub(crate) fn branches(connection: &Connection) -> rusqlite::Result<Vec<BranchId>> {
    let mut statement = connection.prepare_cached("SELECT id FROM branches ORDER BY id")?;
    statement
        .query_map([], |row| row.get(0).map(BranchId))?
        .collect()
}

/// The branches where holds are picked up (docs/specs/circulation/holds.md, item 5b).
///
/// Koha: `Koha::Libraries` with `pickup_location` on.
pub(crate) fn pickup_branches(connection: &Connection) -> rusqlite::Result<Vec<BranchId>> {
    let without = crate::registries::without_pickup(connection)?;
    let mut all = branches(connection)?;
    all.retain(|branch| !without.contains(branch));
    Ok(all)
}

/// Whether a hold may be picked up at `branch`: it exists, and the library takes holds there.
///
/// Koha: `C4::Reserves::CanItemBeReserved` (`libraryNotFound`, `libraryNotPickupLocation`).
pub(crate) fn check_pickup(
    connection: &Connection,
    branch: BranchId,
) -> Result<Vec<BranchId>, CommandFailed<WriteRefusal>> {
    let there = pickup_branches(connection).map_err(storage)?;
    if there.contains(&branch) {
        return Ok(there);
    }
    let known = branches(connection).map_err(storage)?.contains(&branch);
    Err(refused(if known {
        HoldRefused::NoPickupThere
    } else {
        HoldRefused::UnknownBranch
    }))
}

/// What the patron's hold form offers for `instance` on `today`: the next Item available
/// and the Items the patron may choose (docs/specs/circulation/holds.md, item 4.9).
/// `None` when the patron or the record is unknown.
///
/// Koha: `opac-reserve.pl`.
pub(crate) fn hold_choices(
    connection: &Connection,
    patron: PatronId,
    instance: InstanceId,
    when: (Date, &CirculationPolicy),
) -> rusqlite::Result<Option<HoldChoices>> {
    with_facts(
        connection,
        (patron, HoldPlacer::Patron),
        instance,
        when,
        elzevir_domain::hold::hold_choices,
    )
}

/// Reads what the rules of holds ask about `instance` and the patron, and gives it to
/// `answer`; `None` when the patron or the record is unknown.
pub(crate) fn with_facts<T>(
    connection: &Connection,
    (patron, placer): (PatronId, HoldPlacer),
    instance: InstanceId,
    (today, policy): (Date, &CirculationPolicy),
    answer: impl FnOnce(&HoldRequestFacts<'_>) -> T,
) -> rusqlite::Result<Option<T>> {
    let Some(mut holder) = hold_patron(connection, patron, (today, policy))? else {
        return Ok(None);
    };
    if placer == HoldPlacer::Patron {
        holder.apart = holder.apart.for_the_patron();
    }
    let items = instance_items(connection, instance.0, (today, policy))?;
    if items.is_empty() {
        return Ok(None);
    }
    let rules = read_rules(connection)?;
    let holds = current_holds(connection, patron, today)?;
    let branches = pickup_branches(connection)?;
    let joined = Joined::read(connection, items.iter().map(|shelved| &shelved.item))?;
    let closed = shelf_pickup::closed(connection, (placer, holder.category), instance.0, policy)?;
    Ok(Some(answer(&HoldRequestFacts {
        rules: &rules,
        patron: &holder,
        holds: &holds,
        instance,
        items: &items,
        branches: &branches,
        network: joined.network(),
        today,
        placer,
        already_lent: already_lent(connection, patron, instance.0, policy)?,
        younger_than: crate::loans::younger_than(
            connection,
            (patron, instance.0),
            (today, policy),
        )?,
        closed: &closed,
    })))
}

/// Numbers the Instance's queue 1, 2, 3... in its current order, closing any gap; holds set
/// aside stay out of it.
///
/// Koha: `C4::Reserves::FixPriority` (without lowest priority).
pub(crate) fn fix_priority(connection: &Connection, instance: i64) -> rusqlite::Result<()> {
    let ids = {
        let mut statement = connection.prepare_cached(
            "SELECT id FROM holds WHERE instance_id = ?1 AND found IS NULL
             ORDER BY priority, id",
        )?;
        statement
            .query_map([instance], |row| row.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    for (id, priority) in ids.into_iter().zip(1_i64..) {
        connection.execute(
            "UPDATE holds SET priority = ?2 WHERE id = ?1 AND priority <> ?2",
            params![id, priority],
        )?;
    }
    Ok(())
}

/// The later day a hold starts, when it does, and its note.
#[derive(Clone, Default)]
pub(crate) struct StartAndNote {
    starts: Option<Date>,
    note: Option<String>,
}

/// The day the hold enters the queue, when it is a later one, and its note (holds.md, items 3b
/// and 7a).
pub(crate) fn day_and_note(
    hold: &NewHold<'_>,
    policy: &CirculationPolicy,
) -> Result<StartAndNote, HoldRefused> {
    let starts = match hold.days {
        Some(days) => check_days(policy.hold_days(hold.placer), hold.at.date(), days)
            .map_err(HoldRefused::Days)?,
        None => None,
    };
    let may_write = hold.placer == HoldPlacer::Staff || policy.patron_hold_notes().value;
    let note = check_note(may_write, hold.note).map_err(HoldRefused::Note)?;
    Ok(StartAndNote { starts, note })
}

/// Refuses the hold the rules do not allow, unless the library lets the staff place it
/// through a desk exception and the request carries one with its reason
/// (docs/specs/circulation/desk-exceptions.md, item 37).
fn check_rules(
    connection: &Connection,
    hold: &NewHold<'_>,
    facts: &HoldRequestFacts<'_>,
    policy: &CirculationPolicy,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let settings = policy.hold(hold.placer);
    let Err(refusal) = check_hold(facts, hold.target, hold.pickup, &settings) else {
        return Ok(());
    };
    let Some((actor, given)) = hold.exception.filter(|_| {
        policy.allow_hold_policy_override().value && passes_by_exception(facts, hold.target)
    }) else {
        return Err(refused(HoldRefused::Rules(refusal)));
    };
    let exception = |refusal| refused(HoldRefused::Exception(refusal));
    if !crate::desk_exceptions::allowed(connection, (actor, None), given)? {
        return Err(exception(HoldExceptionRefusal::NotPermitted(refusal)));
    }
    let Some(given) = given else {
        return Err(exception(HoldExceptionRefusal::Needed(refusal)));
    };
    let offered = crate::desk_exceptions::all(connection).map_err(storage)?;
    given
        .check(&offered)
        .map_err(|refusal| exception(HoldExceptionRefusal::Reason(refusal)))
}

/// Refuses a hold that the same sending of a form already placed (holds.md, item 3c). When that
/// hold is gone since, or its number is of a later one, the form is done again.
pub(crate) fn sent_before(
    tx: &crate::WriteTx<'_>,
    command: &CirculationCommand,
    (patron, send): (PatronId, Option<&SendId>),
) -> Result<(), CommandFailed<WriteRefusal>> {
    let path = match command {
        CirculationCommand::HoldAnyEdition(_) => "$.Circulation.HoldAnyEdition.send",
        _ => "$.Circulation.PlaceHold.send",
    };
    let Some(seq) = crate::sent_once::earlier(tx, (command.kind(), path), send).map_err(storage)?
    else {
        return Ok(());
    };
    let there: bool = tx
        .connection()
        .query_row(
            "SELECT EXISTS (
                 SELECT 1 FROM audit_entities e JOIN holds h ON h.id = e.entity_id
                 WHERE e.audit_seq = ?1 AND e.entity_kind = ?2 AND h.patron_id = ?3
                   AND NOT EXISTS (
                       SELECT 1 FROM audit_entities later JOIN audit_log l ON l.seq = later.audit_seq
                       WHERE later.entity_kind = ?2 AND later.entity_id = h.id AND l.seq > ?1
                         AND l.kind IN ('circ.place_hold', 'circ.hold_any_edition')))",
            params![seq, AuditEntity::Hold.number(), patron.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if there {
        Err(refused(HoldRefused::AlreadySent))
    } else {
        Ok(())
    }
}

/// Applies `circ.place_hold`: checks the hold as Koha's REST API does and puts it at the end
/// of the Instance's queue.
///
/// Koha: `Koha::REST::V1::Holds::add`, `C4::Reserves::CalculatePriority`, `AddReserve`.
pub(crate) fn place_hold(
    connection: &Connection,
    (request, actor, placer): (&HoldRequest, Option<i64>, HoldPlacer),
    policy: &CirculationPolicy,
) -> Applied {
    let barcode =
        checked_barcode(&request.barcode).ok_or_else(|| refused(HoldRefused::UnknownBarcode))?;
    let barcode = crate::policy::scanned_barcode(connection, barcode).map_err(storage)?;
    let (item, instance): (i64, i64) = connection
        .query_row(
            "SELECT id, instance_id FROM items WHERE barcode = ?1",
            [&barcode],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(storage)?
        .ok_or_else(|| refused(HoldRefused::UnknownBarcode))?;
    let channel = match placer {
        HoldPlacer::Staff => HoldChannel::Staff,
        HoldPlacer::Patron | HoldPlacer::Terminal => HoldChannel::Patron,
    };
    let mut hold = NewHold {
        patron: request.patron,
        instance: InstanceId(instance),
        target: match request.level {
            HoldLevel::Item => HoldTarget::Item(ItemId(item)),
            HoldLevel::Record | HoldLevel::Volume => HoldTarget::Record,
        },
        volume: match request.level {
            HoldLevel::Volume => Some(asked_volume(connection, ItemId(item), policy)?),
            HoldLevel::Item | HoldLevel::Record => None,
        },
        pickup: request.pickup,
        placer,
        days: Some((request.from, request.until)),
        note: request.note.as_deref(),
        exception: Some((actor, request.exception.as_ref())),
        at: &request.at,
    };
    if placer != HoldPlacer::Staff && !policy.patrons_choose_pickup().value {
        hold.pickup = library_pickup(connection, &hold, policy)?;
    }
    place(connection, &hold, channel, policy)
        .map(|placed| WriteOutput::Circulation(CirculationOutput::HoldPlaced(placed)))
}

/// The volume of the Item whose barcode came with the hold (volume-holds.md, items 4 and 7).
fn asked_volume(
    connection: &Connection,
    item: ItemId,
    policy: &CirculationPolicy,
) -> Result<String, CommandFailed<WriteRefusal>> {
    if !policy.hold_by_volume().value {
        return Err(refused(HoldRefused::NoVolumes));
    }
    crate::hold_volumes::of_item(connection, item)
        .map_err(storage)?
        .ok_or_else(|| refused(HoldRefused::NoVolumes))
}

/// Where the patron's hold is picked up while the library does not let patrons choose
/// (docs/specs/circulation/holds.md, item 5a).
fn library_pickup(
    connection: &Connection,
    hold: &NewHold<'_>,
    policy: &CirculationPolicy,
) -> Result<BranchId, CommandFailed<WriteRefusal>> {
    let patron = hold_patron(connection, hold.patron, (hold.at.date(), policy))
        .map_err(storage)?
        .ok_or_else(|| refused(HoldRefused::UnknownPatron))?;
    let rules = read_rules(connection).map_err(storage)?;
    let items =
        instance_items(connection, hold.instance.0, (hold.at.date(), policy)).map_err(storage)?;
    let chosen = items
        .iter()
        .map(|shelved| &shelved.item)
        .find(|item| hold.target == HoldTarget::Item(item.id));
    Ok(fixed_pickup(&rules, &patron, chosen))
}

/// A hold to place: whose, on what, where it is picked up, who asks for it and when.
pub(crate) struct NewHold<'a> {
    pub(crate) patron: PatronId,
    pub(crate) instance: InstanceId,
    pub(crate) target: HoldTarget,
    /// The volume asked for, with the target of the whole record.
    pub(crate) volume: Option<String>,
    pub(crate) pickup: BranchId,
    pub(crate) placer: HoldPlacer,
    /// The first and the last day asked for. `None` when nobody was asked, and then the choices
    /// about these days do not apply.
    pub(crate) days: Option<(Option<Date>, Option<Date>)>,
    pub(crate) note: Option<&'a str>,
    /// Who places it and the exception they gave. `None` when nobody was there to give one.
    pub(crate) exception: Option<(Option<i64>, Option<&'a DeskException>)>,
    pub(crate) at: &'a jiff::Zoned,
}

/// What the library's rules answer to `hold`, with no exception, and what its fee is worked
/// out from. One that joins a request adds nothing to the patron's limits, where the request
/// counts already.
pub(crate) fn rules_answer(
    connection: &Connection,
    hold: &NewHold<'_>,
    policy: &CirculationPolicy,
    joins: Option<RequestId>,
) -> Result<(Result<(), HoldRefusal>, EditionFees), CommandFailed<WriteRefusal>> {
    with_hold_facts(connection, (hold, joins), policy, |facts| {
        let settings = policy.hold(hold.placer);
        let fees = EditionFees {
            fees: title_fees(facts),
            home: facts.patron.branch,
        };
        Ok((check_hold(facts, hold.target, hold.pickup, &settings), fees))
    })
    .map(|(_, answer)| answer)
}

/// The fees of the Items of one edition that may answer a hold, and the patron's own branch.
pub(crate) struct EditionFees {
    pub(crate) fees: Vec<Money>,
    pub(crate) home: BranchId,
}

/// Reads what the rules look at for `hold` and gives `answer` with it. Gives the later day the
/// hold starts and its note beside the answer. The holds of the request it `joins`, when it does,
/// are left out.
fn with_hold_facts<T>(
    connection: &Connection,
    (hold, joins): (&NewHold<'_>, Option<RequestId>),
    policy: &CirculationPolicy,
    answer: impl FnOnce(&HoldRequestFacts<'_>) -> Result<T, CommandFailed<WriteRefusal>>,
) -> Result<(StartAndNote, T), CommandFailed<WriteRefusal>> {
    let today = hold.at.date();
    let mut patron = hold_patron(connection, hold.patron, (today, policy))
        .map_err(storage)?
        .ok_or_else(|| refused(HoldRefused::UnknownPatron))?;
    patron.apart = match (hold.placer, hold.exception) {
        (HoldPlacer::Patron, _) => patron.apart.for_the_patron(),
        (HoldPlacer::Staff | HoldPlacer::Terminal, Some((Some(actor), _))) => {
            crate::items_apart::holds_by(connection, patron.apart, (actor, patron.branch))?
        }
        (HoldPlacer::Staff | HoldPlacer::Terminal, _) => patron.apart,
    };
    let branches = check_pickup(connection, hold.pickup)?;
    let rules = read_rules(connection).map_err(storage)?;
    let mut holds = current_holds(connection, hold.patron, today).map_err(storage)?;
    if joins.is_some() {
        holds.retain(|held| held.request != joins);
    }
    let mut items =
        instance_items(connection, hold.instance.0, (today, policy)).map_err(storage)?;
    if let Some(volume) = &hold.volume {
        crate::hold_volumes::only_of(connection, &mut items, volume).map_err(storage)?;
    }
    let joined =
        Joined::read(connection, items.iter().map(|shelved| &shelved.item)).map_err(storage)?;
    let start = day_and_note(hold, policy).map_err(refused)?;
    let closed = shelf_pickup::closed(
        connection,
        (hold.placer, patron.category),
        hold.instance.0,
        policy,
    )
    .map_err(storage)?;
    let facts = HoldRequestFacts {
        rules: &rules,
        patron: &patron,
        holds: &holds,
        instance: hold.instance,
        items: &items,
        branches: &branches,
        network: joined.network(),
        today,
        placer: hold.placer,
        already_lent: already_lent(connection, hold.patron, hold.instance.0, policy)
            .map_err(storage)?,
        younger_than: crate::loans::younger_than(
            connection,
            (hold.patron, hold.instance.0),
            (today, policy),
        )
        .map_err(storage)?,
        closed: &closed,
    };
    let answer = answer(&facts)?;
    Ok((start, answer))
}

/// Places `hold` at the end of its Instance's queue when the rules allow it, keeps the channel
/// it came through, and charges its fee when the library charges it then
/// (docs/specs/circulation/hold-fees.md).
pub(crate) fn place(
    connection: &Connection,
    hold: &NewHold<'_>,
    channel: HoldChannel,
    policy: &CirculationPolicy,
) -> Result<HoldPlaced, CommandFailed<WriteRefusal>> {
    if crate::interlibrary::of_partner(connection, hold.instance).map_err(storage)? {
        return Err(refused(HoldRefused::OfPartner));
    }
    let (start, (fee, home)) = with_hold_facts(connection, (hold, None), policy, |facts| {
        check_rules(connection, hold, facts, policy)?;
        let fee = hold_fee(facts, hold.target, policy.title_hold_fee().value);
        Ok((fee, facts.patron.branch))
    })?;
    let mut placed = insert(connection, hold, (channel, start, None), policy).map_err(storage)?;
    let active = (hold.patron, Activity::Hold, hold.at.date());
    crate::patron_activity::note(connection, policy, active).map_err(storage)?;
    crate::hold_placed_notices::queue(connection, placed.hold.0, hold.at, policy)
        .map_err(storage)?;
    if let Some(amount) = fee {
        placed.fee = crate::hold_fees::at_placement(connection, hold, (amount, home), policy)
            .map_err(storage)?;
    }
    Ok(placed)
}

/// Writes `hold`, already allowed, at the end of its Instance's queue, as part of `request`
/// when it is one of several. Charges nothing: whoever asks for it does.
pub(crate) fn insert(
    connection: &Connection,
    hold: &NewHold<'_>,
    (channel, start, request): (HoldChannel, StartAndNote, Option<RequestId>),
    policy: &CirculationPolicy,
) -> rusqlite::Result<HoldPlaced> {
    let StartAndNote { starts, note } = start;
    let today = hold.at.date();
    let until = hold.days.and_then(|(_, until)| until);
    let instance = hold.instance.0;
    let queued: i64 = connection.query_row(
        "SELECT count(*) FROM holds WHERE instance_id = ?1 AND found IS NULL",
        [instance],
        |row| row.get(0),
    )?;
    connection.execute(
        concat!(
            "INSERT INTO holds (id, patron_id, instance_id, item_id, pickup_id, priority,
                            placed_on, created_at, item_level, channel, wanted_until, expires_on,
                            starts_on, note, request_id, volume)
         VALUES (",
            next_id!(holds),
            ", ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?3 IS NOT NULL, ?8, ?9, ?10, ?11, ?12, ?13, ?14)"
        ),
        params![
            hold.patron.0,
            instance,
            match hold.target {
                HoldTarget::Item(item) => Some(item.0),
                HoldTarget::Record => None,
            },
            hold.pickup.0,
            queued + 1,
            today.to_string(),
            hold.at.to_string(),
            channel.code(),
            until.map(|day| day.to_string()),
            queue_end(starts.unwrap_or(today), until, policy.hold_end()).map(|day| day.to_string()),
            starts.map(|day| day.to_string()),
            note,
            request.map(|request| request.0),
            hold.volume
        ],
    )?;
    let placed = connection.last_insert_rowid();
    fix_priority(connection, instance)?;
    let priority: u32 = connection.query_row(
        "SELECT priority FROM holds WHERE id = ?1",
        [placed],
        |row| row.get(0),
    )?;
    Ok(HoldPlaced {
        hold: HoldId(placed),
        priority,
        pickup: hold.pickup,
        fee: None,
    })
}

/// Whether the rules would let `hold` be placed.
pub(crate) fn may_hold(
    connection: &Connection,
    hold: &NewHold<'_>,
    policy: &CirculationPolicy,
) -> Result<bool, CommandFailed<WriteRefusal>> {
    let answer = with_hold_facts(connection, (hold, None), policy, |facts| {
        check_rules(connection, hold, facts, policy)
    });
    match answer {
        Ok(_) => Ok(true),
        Err(CommandFailed::Rejected(_)) => Ok(false),
        Err(failed) => Err(failed),
    }
}

/// Applies `circ.cancel_hold`: the hold moves to the ended holds and the queue closes up.
///
/// Koha: `Koha::Hold::cancel`.
pub(crate) fn cancel_hold(connection: &Connection, request: &HoldCancellation) -> Applied {
    // A request is cancelled whole, so another edition set aside also stops the patron.
    let (instance, set_aside): (i64, bool) = connection
        .query_row(
            concat!(
                "SELECT h.instance_id, h.found IS NOT NULL OR ",
                other_set_aside!(),
                " FROM holds h WHERE h.id = ?1 AND h.patron_id = ?2"
            ),
            params![request.hold.0, request.patron.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(storage)?
        .ok_or_else(|| refused(HoldRefused::UnknownHold))?;
    if request.by_patron && set_aside {
        return Err(refused(HoldRefused::SetAside));
    }
    let reason = match request.reason {
        Some(reason) => Some(
            crate::hold_reasons::name(connection, reason)
                .map_err(storage)?
                .ok_or_else(|| refused(HoldRefused::UnknownReason))?,
        ),
        None => None,
    };
    crate::hold_cancellation_notice::cancel(
        connection,
        request.hold.0,
        reason.as_deref(),
        &request.at,
    )
    .map_err(storage)?;
    fix_priority(connection, instance).map_err(storage)?;
    Ok(WriteOutput::Circulation(CirculationOutput::HoldCancelled))
}

/// A hold's suspension, from its two columns; `column` is the one of the day.
pub(crate) fn suspension(
    suspended: bool,
    until: Option<String>,
    column: usize,
) -> rusqlite::Result<Option<Suspension>> {
    Ok(match (suspended, until) {
        (false, _) => None,
        (true, None) => Some(Suspension::Indefinite),
        (true, Some(day)) => Some(Suspension::Until(date(&day, column)?)),
    })
}

/// Where the copy comes from, from the last two columns of [`patron_holds`]: the branch it left
/// and the day, while it travels, or the branch asked to pull it.
fn comes_from(
    row: &rusqlite::Row<'_>,
    found: Option<Found>,
    suspended: bool,
    one_pulls: bool,
) -> rusqlite::Result<Option<ComesFrom>> {
    if found == Some(Found::InTransit) {
        let left: Option<String> = row.get(21)?;
        return left
            .as_deref()
            .and_then(|left| left.rsplit_once('|'))
            .map(|(branch, day)| Ok(ComesFrom::Left(branch.to_owned(), date(day, 21)?)))
            .transpose();
    }
    if found.is_some() || suspended || !one_pulls {
        return Ok(None);
    }
    Ok(row.get::<_, Option<String>>(22)?.map(ComesFrom::Asked))
}

/// The patron's holds, oldest first.
pub(crate) fn patron_holds(
    connection: &Connection,
    patron: PatronId,
    (today, policy): (Date, &CirculationPolicy),
) -> rusqlite::Result<Vec<PatronHold>> {
    let movable = policy.patron_changes_pickup().value;
    let one_pulls = policy.pull_by().value == PullBy::OneBranch;
    let rules = read_rules(connection)?;
    let rules = (&rules[..], policy.hold_rules_of().value);
    let mut statement = connection.prepare_cached(&format!(
        "SELECT h.id, n.title, i.barcode, {PICKUP}, h.placed_on, h.priority,
                h.expires_on, h.suspended, h.suspended_until,
                h.found, r.hold_id IS NOT NULL, p.branch_id, p.category_id, i.policy_id,
                i.home_branch, h.item_id, h.instance_id, h.starts_on, h.note, n.date,
                h.request_id,
                (SELECT f.name || '|' || substr(t.sent_at, 1, 10)
                 FROM transfers t JOIN branches f ON f.id = t.from_branch
                 WHERE t.item_id = h.item_id AND t.arrived_at IS NULL),
                (SELECT f.name FROM hold_designations d JOIN branches f ON f.id = d.branch_id
                 WHERE d.hold_id = h.id), h.volume
         FROM holds h
         JOIN patrons p ON p.id = h.patron_id
         JOIN instances n ON n.id = h.instance_id
         JOIN branches b ON b.id = h.pickup_id
         LEFT JOIN items i ON i.id = h.item_id
         LEFT JOIN hold_cancellation_requests r ON r.hold_id = h.id
         WHERE h.patron_id = ?1
         ORDER BY h.created_at, h.id",
    ))?;
    statement
        .query_map([patron.0], |row| {
            let placed_on: String = row.get(4)?;
            let found: Option<String> = row.get(9)?;
            let expires_on: Option<String> = row.get(6)?;
            let until: Option<String> = row.get(8)?;
            let starts_on: Option<String> = row.get(17)?;
            let suspended = suspension(row.get(7)?, until, 8)?;
            let found = found.as_deref().and_then(Found::from_code);
            Ok(PatronHold {
                id: HoldId(row.get(0)?),
                instance: InstanceId(row.get(16)?),
                title: row.get(1)?,
                barcode: row.get(2)?,
                pickup: row.get(3)?,
                placed_on: date(&placed_on, 4)?,
                starts_on: starts_on.map(|day| date(&day, 17)).transpose()?,
                priority: row.get(5)?,
                found,
                expires_on: expires_on.map(|day| date(&day, 6)).transpose()?,
                suspended,
                note: row.get(18)?,
                giving_up: giving_up((connection, row), rules, 9, today)?,
                asked_to_cancel: row.get(10)?,
                pickup_may_change: movable.lets(found, suspended.is_some()),
                date: row.get(19)?,
                request: row.get::<_, Option<i64>>(20)?.map(RequestId),
                comes_from: comes_from(row, found, suspended.is_some(), one_pulls)?,
                volume: row.get(23)?,
            })
        })?
        .collect()
}

/// The Instance's holds, as `hold_for_item` reads them, those that start after `until` still
/// not counting (holds.md, item 3b).
pub(crate) fn instance_queue(
    connection: &Connection,
    instance: i64,
    (until, policy): (Date, &CirculationPolicy),
) -> rusqlite::Result<Vec<QueuedHold>> {
    let mut statement = connection.prepare_cached(concat!(
        "SELECT h.id, p.branch_id, h.pickup_id, h.priority, h.found, h.item_id, h.suspended,
                h.starts_on, ",
        other_set_aside!(),
        " FROM holds h JOIN patrons p ON p.id = h.patron_id
         WHERE h.instance_id = ?1",
    ))?;
    statement
        .query_map([instance], |row| {
            let found: Option<String> = row.get(4)?;
            let found = found.as_deref().and_then(Found::from_code);
            let starts: Option<String> = row.get(7)?;
            let starts = starts.map(|day| date(&day, 7)).transpose()?;
            let in_queue = state_in_queue(row.get(6)?, starts, until);
            let state = QueueState::of(found, in_queue, row.get(8)?);
            Ok(QueuedHold {
                id: HoldId(row.get(0)?),
                patron_branch: BranchId(row.get(1)?),
                rules_of: policy.hold_rules_of().value,
                pickup: BranchId(row.get(2)?),
                priority: row.get(3)?,
                state,
                item: row.get::<_, Option<i64>>(5)?.map(ItemId),
            })
        })?
        .collect()
}

/// An Item at a checkin, as the holds see it.
pub(crate) struct CheckinItem {
    /// The Item, already at the desk's branch.
    pub(crate) item: HoldItem,
    /// Its Instance.
    pub(crate) instance: i64,
}

/// The hold a checked-in Item answers, read before anything changes.
///
/// Koha: `C4::Circulation::AddReturn` calls `C4::Reserves::CheckReserves` unless the Item is
/// withdrawn, looking `ConfirmFutureHolds` days ahead. After today comes the last first day that
/// counts (`CirculationPolicy::holds_counted_until`).
pub(crate) fn hold_at_checkin(
    connection: &Connection,
    rules: &[CirculationRule],
    item: &CheckinItem,
    ((today, until), policy): ((Date, Date), &CirculationPolicy),
) -> rusqlite::Result<Option<CheckinHold>> {
    let kept_out = kept_out(connection, item.item.id, policy)?;
    let queue = instance_queue(connection, item.instance, (until, policy))?;
    let queue = answered_by(connection, &item.item, queue, (today, policy))?;
    let joined = Joined::read(connection, [&item.item])?;
    let Some(found) = hold_for_item(rules, &joined.network(), &queue, &item.item, kept_out) else {
        return Ok(None);
    };
    let pickup = queue
        .iter()
        .find(|hold| hold.id == found.hold())
        .map_or(item.item.holding, |hold| hold.pickup);
    let note = connection.query_row(
        "SELECT note FROM holds WHERE id = ?1",
        [found.hold().0],
        |row| row.get(0),
    )?;
    Ok(Some(CheckinHold {
        found,
        pickup,
        note,
    }))
}

/// The last day of a hold that goes back to the queue: the one asked for, or the library's
/// time from its first day (holds.md, item 9a).
fn end_in_queue(
    connection: &Connection,
    hold: HoldId,
    policy: &CirculationPolicy,
) -> rusqlite::Result<Option<Date>> {
    let (placed, asked) = connection.query_row(
        "SELECT coalesce(starts_on, placed_on), wanted_until FROM holds WHERE id = ?1",
        [hold.0],
        |row| {
            let asked = row.get::<_, Option<String>>(1)?;
            Ok((
                date(&row.get::<_, String>(0)?, 0)?,
                asked.map(|day| date(&day, 1)).transpose()?,
            ))
        },
    )?;
    Ok(queue_end(placed, asked, policy.hold_end()))
}

/// A hold waiting at another branch than the desk's goes back to the head of the queue, so
/// the Item can be sent where it is picked up.
///
/// Koha: `C4::Circulation::AddReturn` and `Koha::Hold::revert_found`.
pub(crate) fn revert_waiting(
    connection: &Connection,
    found: CheckinHold,
    desk: BranchId,
    instance: i64,
    policy: &CirculationPolicy,
) -> rusqlite::Result<CheckinHold> {
    let HoldMatch::Waiting(hold) = found.found else {
        return Ok(found);
    };
    if found.pickup == desk {
        return Ok(found);
    }
    back_to_queue(connection, (hold, instance), policy)?;
    Ok(CheckinHold {
        found: HoldMatch::Reserved(hold),
        ..found
    })
}

/// A hold that had the Item goes back to the head of the queue.
///
/// Koha: `Koha::Hold::revert_found`.
pub(crate) fn back_to_queue(
    connection: &Connection,
    (hold, instance): (HoldId, i64),
    policy: &CirculationPolicy,
) -> rusqlite::Result<()> {
    connection.execute(
        "UPDATE holds SET priority = priority + 1 WHERE instance_id = ?1 AND priority > 0",
        [instance],
    )?;
    let end = end_in_queue(connection, hold, policy)?;
    connection.execute(
        "UPDATE holds SET priority = 1, found = NULL, waiting_since = NULL, expires_on = ?2,
                          branch_desk_id = NULL,
                          item_id = CASE WHEN item_level = 1 THEN item_id END
         WHERE id = ?1",
        params![hold.0, end.map(|day| day.to_string())],
    )?;
    fix_priority(connection, instance)?;
    Ok(())
}

/// The Item leaves with whoever the desk lent it to: the hold of someone else that had it
/// goes back to the head of the queue, and is returned as it was, for the checkout to be
/// undone (docs/specs/circulation/holds.md, item 16a). No borrower is a partner library.
///
/// Koha: `C4::Reserves::MoveReserve` with `cancelreserve` `revert`, as the form of
/// `circ/circulation.pl` sends it.
pub(crate) fn put_back(
    connection: &Connection,
    item: i64,
    borrower: Option<PatronId>,
    policy: &CirculationPolicy,
) -> rusqlite::Result<Option<Box<FilledHold>>> {
    let hold = connection
        .query_row(
            "SELECT id FROM holds
             WHERE item_id = ?1 AND found IS NOT NULL AND (?2 IS NULL OR patron_id <> ?2)",
            params![item, borrower.map(|patron| patron.0)],
            |row| row.get(0).map(HoldId),
        )
        .optional()?;
    let Some(hold) = hold else {
        return Ok(None);
    };
    let was = crate::undo_checkout::whole_hold(connection, hold)?;
    back_to_queue(connection, (hold, was.instance), policy)?;
    Ok(Some(Box::new(was)))
}

/// The hold set aside with an Item whose statuses were just written goes back to the head of the
/// queue when the Item is withdrawn or not for loan, so that it fills no hold; whether one did
/// (docs/specs/circulation/holds.md, item 16b). A damaged Item keeps its hold, and a
/// transfer on its way goes on.
pub(crate) fn put_back_out_of_use(
    connection: &Connection,
    item: ItemId,
    policy: &CirculationPolicy,
) -> rusqlite::Result<bool> {
    let out_of_use: bool = connection.query_row(
        "SELECT withdrawn <> 0 OR not_for_loan > 0 FROM items WHERE id = ?1",
        [item.0],
        |row| row.get(0),
    )?;
    Ok(out_of_use && put_back(connection, item.0, None, policy)?.is_some())
}

/// The hold to set aside, with what deciding needs.
struct Aside {
    instance: i64,
    item: Option<i64>,
    pickup: BranchId,
    category: i64,
    waiting_since: Option<String>,
    wanted_until: Option<String>,
    patron: PatronId,
    waiting: bool,
    /// It asked for a loan to be returned sooner (recall.md, item 18b).
    recalled: bool,
}

fn find_aside(connection: &Connection, hold: HoldId) -> rusqlite::Result<Option<Aside>> {
    connection
        .query_row(
            "SELECT h.instance_id, h.item_id, h.pickup_id, p.category_id, h.waiting_since,
                    h.patron_id, h.found = 'W', h.wanted_until,
                    h.recall_loan_id IS NOT NULL
             FROM holds h JOIN patrons p ON p.id = h.patron_id WHERE h.id = ?1",
            [hold.0],
            |row| {
                Ok(Aside {
                    instance: row.get(0)?,
                    item: row.get(1)?,
                    pickup: BranchId(row.get(2)?),
                    category: row.get(3)?,
                    waiting_since: row.get(4)?,
                    patron: PatronId(row.get(5)?),
                    waiting: row.get::<_, Option<bool>>(6)?.unwrap_or(false),
                    wanted_until: row.get(7)?,
                    recalled: row.get(8)?,
                })
            },
        )
        .optional()
}

/// Applies `circ.set_hold_aside`: the Item waits for the hold at the desk's branch, or goes
/// in transit to its pickup branch.
///
/// Koha: `C4::Reserves::ModReserveAffect`, `Koha::Hold::set_waiting`, `set_transfer`, and
/// `ModItemTransfer` with reason `Reserve` (`circ/returns.pl`).
pub(crate) fn set_hold_aside(
    connection: &Connection,
    request: &HoldAside,
    policy: &CirculationPolicy,
) -> Applied {
    set_aside(connection, request, policy)
        .map(|done| WriteOutput::Circulation(CirculationOutput::HoldSetAside(done)))
}

/// Sets the Item aside for the hold, on the desk's confirmation or with the check-in itself.
pub(crate) fn set_aside(
    connection: &Connection,
    request: &HoldAside,
    circulation: &CirculationPolicy,
) -> Result<SetAside, CommandFailed<WriteRefusal>> {
    let barcode =
        checked_barcode(&request.barcode).ok_or_else(|| refused(HoldRefused::UnknownBarcode))?;
    let barcode = crate::policy::scanned_barcode(connection, barcode).map_err(storage)?;
    let item = connection
        .query_row(
            "SELECT id FROM items WHERE barcode = ?1",
            [&barcode],
            |row| row.get(0).map(ItemId),
        )
        .optional()
        .map_err(storage)?
        .ok_or_else(|| refused(HoldRefused::UnknownBarcode))?;
    let place = (request.desk, &request.at);
    let done = set_item_aside(connection, (request.hold, item), place, circulation)?;
    if done.found == Found::Waiting {
        let (hold, desk) = (request.hold, request.branch_desk);
        crate::branch_desks::wait_at(connection, hold, desk, request.desk).map_err(storage)?;
    }
    Ok(done)
}

/// Sets the Item aside for the hold, from the branch where the Item is.
pub(crate) fn set_item_aside(
    connection: &Connection,
    (id, ItemId(item)): (HoldId, ItemId),
    (desk, now): (BranchId, &jiff::Zoned),
    circulation: &CirculationPolicy,
) -> Result<SetAside, CommandFailed<WriteRefusal>> {
    let (instance, own): (i64, i64) = connection
        .query_row(
            "SELECT instance_id, policy_id FROM items WHERE id = ?1",
            [item],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(storage)?;
    let policy =
        current_policy(connection, ItemId(item), PolicyId(own), now.date()).map_err(storage)?;
    let hold = find_aside(connection, id)
        .map_err(storage)?
        .ok_or_else(|| refused(HoldRefused::UnknownHold))?;
    if hold.instance != instance || hold.item.is_some_and(|asked| asked != item) {
        return Err(refused(HoldRefused::WrongItem));
    }
    if !crate::hold_volumes::answers(connection, id, ItemId(item)).map_err(storage)? {
        return Err(refused(HoldRefused::WrongItem));
    }
    if !hold.waiting
        && let Some(refusal) =
            no_longer_serves(connection, (id, ItemId(item)), circulation).map_err(storage)?
    {
        return Err(refused(refusal));
    }
    // Another desk may have set aside an Item of another edition for the same request: the
    // first one written is the request's (any-edition.md, item 8).
    if passed_over(connection, id).map_err(storage)? {
        return Err(refused(HoldRefused::OtherEdition));
    }
    let at = now.to_string();
    let open: Option<i64> = connection
        .query_row(
            "SELECT id FROM transfers WHERE item_id = ?1 AND arrived_at IS NULL",
            [item],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?;
    let set_aside = if hold.pickup == desk {
        let since = match &hold.waiting_since {
            Some(day) => date(day, 0).map_err(storage)?,
            None => now.date(),
        };
        let expires =
            waits_until(connection, (&hold, policy), since, circulation).map_err(storage)?;
        connection
            .execute(
                "UPDATE holds SET found = 'W', priority = 0, item_id = ?2, waiting_since = ?3,
                                  expires_on = ?4, suspended = 0, suspended_until = NULL
                 WHERE id = ?1",
                params![id.0, item, since.to_string(), expires.to_string()],
            )
            .map_err(storage)?;
        if let Some(open) = open {
            connection
                .execute(
                    "UPDATE transfers SET arrived_at = ?2 WHERE id = ?1",
                    params![open, at],
                )
                .map_err(storage)?;
        }
        let mut told = None;
        if !hold.waiting {
            let waiting = WaitingHold {
                patron: hold.patron,
                pickup: hold.pickup,
                item,
                until: expires,
            };
            // The patron may take no notice; setting aside goes on either way.
            told = Some(queue_hold_notice(connection, &waiting, now).map_err(storage)?);
        }
        SetAside {
            found: Found::Waiting,
            pickup: hold.pickup,
            expires_on: Some(expires),
            told,
        }
    } else {
        send_in_transit(connection, (id, &hold), item, (desk, now)).map_err(storage)?
    };
    fix_priority(connection, instance).map_err(storage)?;
    Ok(set_aside)
}

/// Why the Item may no longer be set aside for a hold that does not wait yet: another desk lent
/// it, set it aside for someone else or took it out of use between the check-in and this
/// confirmation (holds.md, item 15). The hold then keeps its place in the queue.
///
/// Koha: `C4::Reserves::ModReserveAffect` (`return 0 if $item->checkout && !$already_on_shelf`),
/// which looks at the loan alone.
fn no_longer_serves(
    connection: &Connection,
    (hold, item): (HoldId, ItemId),
    policy: &CirculationPolicy,
) -> rusqlite::Result<Option<HoldRefused>> {
    let (on_loan, for_another, withdrawn, lost): (bool, bool, bool, bool) = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM items_out WHERE item_id = i.id),
                EXISTS (SELECT 1 FROM holds
                        WHERE item_id = i.id AND found IS NOT NULL AND id <> ?2),
                i.withdrawn <> 0, i.lost <> 0
         FROM items i WHERE i.id = ?1",
        params![item.0, hold.0],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;
    Ok(if on_loan {
        Some(HoldRefused::ItemOnLoan)
    } else if for_another {
        Some(HoldRefused::ItemForAnother)
    } else if withdrawn {
        Some(HoldRefused::ItemWithdrawn)
    } else if lost && !policy.checkin().block_lost {
        // A library whose return keeps an Item lost reads it in, and holds it, as it is.
        Some(HoldRefused::ItemLost)
    } else if kept_out(connection, item, policy)? {
        Some(HoldRefused::ItemOutOfUse)
    } else {
        None
    })
}

/// The last day the Item waits for its patron, from the day it began to wait.
fn waits_until(
    connection: &Connection,
    (hold, policy): (&Aside, PolicyId),
    since: Date,
    circulation: &CirculationPolicy,
) -> rusqlite::Result<Date> {
    let scope = RuleScopeKey {
        branch: Some(hold.pickup),
        category: Some(PatronCategoryId(hold.category)),
        policy: Some(policy),
    };
    let rules = read_rules(connection)?;
    let calendar = circulation
        .pickup_skips_closed_days()
        .value
        .then(|| read_calendar(connection, hold.pickup.0))
        .transpose()?;
    let mode = loan_rule(&rules, &scope, USE_DAYS_MODE).days_mode;
    let wanted_until = hold.wanted_until.as_deref();
    let wanted_until = wanted_until.map(|day| date(day, 0)).transpose()?;
    let days = if hold.recalled {
        recalled_pickup_days(&rules, &scope)
    } else {
        pickup_days(&rules, &scope)
    };
    Ok(waiting_end(
        last_pickup_day(
            since,
            days,
            calendar.as_ref().map(|calendar| (mode, calendar)),
        ),
        wanted_until,
    ))
}

/// Sends the Item in transit to the hold's pickup branch: the hold is set aside in transit,
/// and the Item's open transfer is replaced by one for the hold.
fn send_in_transit(
    connection: &Connection,
    (id, hold): (HoldId, &Aside),
    item: i64,
    (desk, now): (BranchId, &jiff::Zoned),
) -> rusqlite::Result<SetAside> {
    let at = now.to_string();
    connection.execute(
        "UPDATE holds SET found = 'T', priority = 0, item_id = ?2, suspended = 0,
                          branch_desk_id = NULL,
                          suspended_until = NULL
         WHERE id = ?1",
        params![id.0, item],
    )?;
    // Koha: `ModItemTransfer` replaces the open transfer with this one; Elzevir keeps no
    // cancelled transfers.
    connection.execute(
        "DELETE FROM transfers WHERE item_id = ?1 AND arrived_at IS NULL",
        [item],
    )?;
    connection.execute(
        "INSERT INTO transfers (item_id, from_branch, to_branch, reason, sent_at)
             VALUES (?1, ?2, ?3, 'Reserve', ?4)",
        params![item, desk.0, hold.pickup.0, at],
    )?;
    Ok(SetAside {
        found: Found::InTransit,
        pickup: hold.pickup,
        expires_on: None,
        told: None,
    })
}

/// Another patron's hold, or the patron's own, that an Item answers at checkout.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ItemHold {
    /// The hold, and whether it is set aside.
    pub(crate) found: HoldMatch,
    /// Whose hold it is.
    pub(crate) patron: PatronId,
}

/// The hold the Item answers where it is now, before a checkout.
///
/// Koha: `C4::Circulation::CanBookBeIssued` calls `C4::Reserves::CheckReserves`, which looks
/// no day ahead there.
pub(crate) fn hold_for_checkout(
    connection: &Connection,
    rules: &[CirculationRule],
    item: &HoldItem,
    instance: i64,
    (today, policy): (Date, &CirculationPolicy),
) -> rusqlite::Result<Option<ItemHold>> {
    let kept_out = kept_out(connection, item.id, policy)?;
    let queue = instance_queue(connection, instance, (today, policy))?;
    let queue = answered_by(connection, item, queue, (today, policy))?;
    let joined = Joined::read(connection, [item])?;
    let Some(found) = hold_for_item(rules, &joined.network(), &queue, item, kept_out) else {
        return Ok(None);
    };
    let patron = connection.query_row(
        "SELECT patron_id FROM holds WHERE id = ?1",
        [found.hold().0],
        |row| row.get(0).map(PatronId),
    )?;
    Ok(Some(ItemHold { found, patron }))
}

/// Whether the other Items of the record can fill every hold waiting for it, so the loan of
/// `item` may be renewed (docs/specs/circulation/renewal.md, item 2a). The holds on one
/// chosen Item stay out, as they wait for that one alone, and so do those on another volume,
/// which `item` does not answer. When one of those left asks for the volume of `item`, only its
/// copies are counted (volume-holds.md, item 10).
///
/// Koha: `C4::Circulation::CanBookBeRenewed` with `AllowRenewalIfOtherItemsAvailable`.
pub(crate) fn other_copies_fill_queue(
    connection: &Connection,
    rules: &[CirculationRule],
    (item, instance): (ItemId, i64),
    (now, policy): (&jiff::Zoned, &CirculationPolicy),
) -> rusqlite::Result<bool> {
    let mut others = instance_items(connection, instance, (now.date(), policy))?;
    others.retain(|other| other.item.id != item);
    let waiting: Vec<(PatronId, Option<String>)> = connection
        .prepare_cached(concat!(
            "SELECT h.patron_id, h.volume FROM holds h JOIN items i ON i.id = ?3
             WHERE h.instance_id = ?1 AND h.item_id IS NULL AND h.found IS NULL
               AND h.suspended = 0 AND (h.starts_on IS NULL OR h.starts_on <= ?2) AND NOT ",
            other_set_aside!(),
            " AND ",
            of_volume!(),
            " ORDER BY h.priority, h.id"
        ))?
        .query_map(params![instance, now.date().to_string(), item.0], |row| {
            Ok((PatronId(row.get(0)?), row.get(1)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut queue = Vec::with_capacity(waiting.len());
    for (patron, volume) in waiting {
        if let Some(volume) = volume
            && crate::hold_volumes::of_item(connection, item)?.is_some()
        {
            crate::hold_volumes::only_of(connection, &mut others, &volume)?;
        }
        let already_lent = already_lent(connection, patron, instance, policy)?;
        if let Some(patron) = hold_patron(connection, patron, (now.date(), policy))? {
            queue.push(WaitingPatron {
                patron,
                already_lent,
            });
        }
    }
    let groups = groups(connection)?;
    let network = BranchNetwork {
        limits: &[],
        groups: &groups,
    };
    Ok(others_fill_queue(rules, &network, &others, &queue))
}

/// What decides whether a checkout to `patron` of an Item of `instance` is shortened: the
/// holds of other patrons on the record, set aside or not, and the record's Items as the
/// dynamic count sees them (docs/specs/circulation/high-holds.md, items 2 and 3).
///
/// Koha: `C4::Circulation::checkHighHolds` (`Koha::Holds->search` on the record without
/// the borrower; `CanItemBeReserved` with `ignore_hold_counts`).
pub(crate) fn high_holds_record(
    connection: &Connection,
    (rules, policy): (&[CirculationRule], &CirculationPolicy),
    (patron, instance): (PatronId, i64),
    today: Date,
) -> rusqlite::Result<(usize, Vec<RecordItem>)> {
    let others: i64 = connection.query_row(
        "SELECT count(*) FROM holds WHERE instance_id = ?1 AND patron_id <> ?2",
        params![instance, patron.0],
        |row| row.get(0),
    )?;
    let others = usize::try_from(others).unwrap_or(0);
    // With no other hold nothing is shortened, and Koha reads no Item.
    let Some(holder) = hold_patron(connection, patron, (today, policy))?.filter(|_| others > 0)
    else {
        return Ok((others, Vec::new()));
    };
    let lent = already_lent(connection, patron, instance, policy)?;
    let on_damaged = policy.holds_on_damaged_items().value;
    let groups = groups(connection)?;
    let network = BranchNetwork {
        limits: &[],
        groups: &groups,
    };
    let mut statement = connection.prepare_cached(
        "SELECT id, home_branch, holding_branch, policy_id, damaged, lost, withdrawn,
                CASE WHEN EXISTS (SELECT 1 FROM kit_items k WHERE k.item_id = items.id)
                     THEN 1 ELSE not_for_loan END
         FROM items WHERE instance_id = ?1 ORDER BY id",
    )?;
    let items = statement
        .query_map([instance], |row| {
            let item = HoldItem {
                id: ItemId(row.get(0)?),
                home: BranchId(row.get(1)?),
                holding: BranchId(row.get(2)?),
                policy: current_policy(
                    connection,
                    ItemId(row.get(0)?),
                    PolicyId(row.get(3)?),
                    today,
                )?,
            };
            let damaged = row.get(4)?;
            let kept = lent || (damaged != 0 && !on_damaged);
            Ok(RecordItem {
                damaged,
                lost: row.get(5)?,
                withdrawn: row.get(6)?,
                not_for_loan: row.get(7)?,
                holdable: !kept && holdable_ignoring_counts(rules, &network, &holder, &item),
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok((others, items))
}

/// After a checkout, fills the patron's own hold the Item answers, or else the patron's
/// first hold on the Instance (of the record, or of this Item) when the rule
/// `fill_other_biblio_holds_policy` (default on) lets it. The hold ends as `FILLED`, and is
/// returned as it was, for the checkout to be undone. One that
/// starts after `until` stays, as the patron asked for that day.
///
/// Koha: `C4::Reserves::MoveReserve` (without `cancelreserve`) and `Koha::Hold::fill`.
pub(crate) fn fill_at_checkout(
    connection: &Connection,
    (rules, policy): (&[CirculationRule], &CirculationPolicy),
    (item, instance): (&HoldItem, i64),
    patron: PatronId,
    answered: Option<ItemHold>,
    (at, until): (&str, Date),
) -> rusqlite::Result<Option<Box<FilledHold>>> {
    let own = match answered {
        Some(found) if found.patron == patron => Some(found.found.hold()),
        _ => connection
            .query_row(
                "SELECT id FROM holds
                 WHERE patron_id = ?1 AND instance_id = ?2 AND (item_level = 0 OR item_id = ?3)
                   AND (found IS NOT NULL OR starts_on IS NULL OR starts_on <= ?4)
                 ORDER BY priority, id LIMIT 1",
                params![patron.0, instance, item.id.0, until.to_string()],
                |row| row.get(0).map(HoldId),
            )
            .optional()?,
    };
    let Some(hold) = own else {
        return Ok(None);
    };
    let asked: Option<i64> =
        connection.query_row("SELECT item_id FROM holds WHERE id = ?1", [hold.0], |row| {
            row.get(0)
        })?;
    if asked != Some(item.id.0) {
        let patron_branch = connection.query_row(
            "SELECT branch_id FROM patrons WHERE id = ?1",
            [patron.0],
            |row| row.get(0).map(BranchId),
        )?;
        let scope = RuleScopeKey {
            branch: Some(
                policy
                    .hold_rules_of()
                    .value
                    .branch(item.home, patron_branch),
            ),
            category: None,
            policy: Some(item.policy),
        };
        let fill = elzevir_domain::circulation_rules::effective_rule(
            rules,
            elzevir_app::circulation_rules::RuleKind::FillOtherBiblioHoldsPolicy,
            &scope,
        )
        .is_none_or(|rule| rule.value != "0" && !rule.value.is_empty());
        if !fill {
            return Ok(None);
        }
    }
    let mut filled = crate::undo_checkout::whole_hold(connection, hold)?;
    connection.execute(
        "INSERT INTO ended_holds (patron_id, instance_id, item_id, pickup_id, placed_on,
                                  ended_at, outcome, channel, volume)
         SELECT CASE WHEN p.reading_history = 1 THEN h.patron_id END,
                h.instance_id, ?2, h.pickup_id, h.placed_on, ?3, 'FILLED', h.channel, h.volume
         FROM holds h JOIN patrons p ON p.id = h.patron_id
         WHERE h.id = ?1",
        params![hold.0, item.id.0, at],
    )?;
    filled.ended = connection.last_insert_rowid();
    filled.request = close(connection, hold)?;
    fix_priority(connection, instance)?;
    Ok(Some(Box::new(filled)))
}

/// The holds past their end, in the queue or set aside: the hold, its Instance, its pickup
/// branch and that day. Those waiting to be picked up count only where the library chose so.
fn past_last_day(
    connection: &Connection,
    today: Date,
    waiting_expires: bool,
) -> rusqlite::Result<Vec<(i64, i64, i64, Date)>> {
    let day = |row: &rusqlite::Row<'_>, column| -> rusqlite::Result<Option<Date>> {
        row.get::<_, Option<String>>(column)?
            .map(|text| date(&text, column))
            .transpose()
    };
    connection
        .prepare_cached(
            // Of a request, only the hold set aside ends it, or else the first in the queues
            // (any-edition.md, item 14).
            "SELECT id, instance_id, pickup_id, expires_on, wanted_until, found IS 'W'
             FROM holds h
             WHERE (expires_on < ?1 OR wanted_until < ?1)
               AND (h.request_id IS NULL
                    OR h.id = (SELECT f.id FROM holds f WHERE f.request_id = h.request_id
                               ORDER BY f.found IS NULL, f.id LIMIT 1))
             ORDER BY id",
        )?
        .query_map([today.to_string()], |row| {
            let days = (day(row, 3)?, day(row, 4)?);
            let Some(last) = past_end(row.get(5)?, days, today, waiting_expires) else {
                return Ok(None);
            };
            Ok(Some((row.get(0)?, row.get(1)?, row.get(2)?, last)))
        })?
        .filter_map(Result::transpose)
        .collect()
}

/// Applies `circ.expire_holds`: every hold past its last day in the queue, and where the
/// library chose so every hold waiting past its last day to pick up, is cancelled, and its
/// queue closes up. The Item stays where it is, for the checkin to find the next hold, unless
/// the library chose to pass it on at once ([`pass_on`]).
///
/// The patron of a hold that waited pays the fee of the rule `expire_reserves_charge`, when
/// there is one.
///
/// Koha: `C4::Reserves::CancelExpiredReserves`;
/// `misc/cronjobs/holds/cancel_expired_holds.pl`.
pub(crate) fn expire_holds(
    connection: &Connection,
    at: &jiff::Zoned,
    policy: &CirculationPolicy,
) -> Applied {
    let waiting_expires = policy.expire_waiting_holds().value;
    let mut expired = past_last_day(connection, at.date(), waiting_expires).map_err(storage)?;
    if !policy.expire_holds_on_closed_days().value {
        let mut calendars = BTreeMap::new();
        for (_, _, pickup, _) in &expired {
            if !calendars.contains_key(pickup) {
                calendars.insert(
                    *pickup,
                    read_calendar(connection, *pickup).map_err(storage)?,
                );
            }
        }
        expired.retain(|(_, _, pickup, last)| {
            calendars
                .get(pickup)
                .is_none_or(|calendar| expires_despite_closed_days(*last, at.date(), calendar))
        });
    }
    let ended_at = at.to_string();
    let rules = read_rules(connection).map_err(storage)?;
    let (mut freed, mut left) = (Vec::new(), Vec::new());
    for (hold, instance, pickup, _) in &expired {
        crate::hold_fees::of_expired(connection, (&rules, policy), *hold, (at.date(), &ended_at))
            .map_err(storage)?;
        if let Some(item) = waiting_item(connection, *hold).map_err(storage)? {
            let desk = crate::branch_desks::of_hold(connection, HoldId(*hold)).map_err(storage)?;
            freed.push((item, BranchId(*pickup), desk));
        }
        end_hold(connection, *hold, &ended_at, ("CANCELLED", None)).map_err(storage)?;
        fix_priority(connection, *instance).map_err(storage)?;
    }
    // Every hold past its day ended first, so none of them takes an Item (DEV-0035).
    let mut passed_on = Vec::new();
    for (item, at_branch, desk) in freed {
        let next = if policy.pass_expired_hold_on().value {
            pass_on(connection, (item, desk), (at_branch, at), policy)?
        } else {
            None
        };
        match next {
            Some(next) => passed_on.push(next),
            None => left.push(item),
        }
    }
    Ok(WriteOutput::Circulation(CirculationOutput::HoldsExpired {
        cancelled: expired.len(),
        passed_on,
        left,
    }))
}

/// The Item of a hold waiting to be picked up.
fn waiting_item(connection: &Connection, hold: i64) -> rusqlite::Result<Option<ItemId>> {
    connection
        .query_row(
            "SELECT item_id FROM holds WHERE id = ?1 AND found = 'W'",
            [hold],
            |row| row.get::<_, Option<i64>>(0),
        )
        .optional()
        .map(|item| item.flatten().map(ItemId))
}

/// Gives the Item left at `branch` by an expired hold to the next hold it answers there: it
/// waits, and its patron is told, or goes in transit to its pickup branch. The day is kept
/// with the hold until someone reads the Item, for the desk to see it (holds.md, item 18b).
/// A lent, lost or withdrawn Item stays as it is.
///
/// Koha: `Koha::Hold::cancel` with `autofill` (`ExpireReservesAutoFill`).
fn pass_on(
    connection: &Connection,
    (item, desk): (ItemId, Option<BranchDeskId>),
    (branch, at): (BranchId, &jiff::Zoned),
    policy: &CirculationPolicy,
) -> Result<Option<PassedOn>, CommandFailed<WriteRefusal>> {
    let rules = read_rules(connection).map_err(storage)?;
    let there = (branch, (at.date(), at.date()), policy);
    let next = crate::returns::hold_answered_unread(connection, &rules, item, there);
    // An Item another hold already has goes to nobody else.
    let Some(HoldMatch::Reserved(hold)) = next.map_err(storage)?.map(|next| next.found) else {
        return Ok(None);
    };
    let done = set_item_aside(connection, (hold, item), (branch, at), policy)?;
    if done.found == Found::Waiting {
        // The Item stays on the shelf where it was (branch-desks.md, item 12).
        crate::branch_desks::wait_at(connection, hold, desk, branch).map_err(storage)?;
    }
    let patron = connection
        .query_row(
            "UPDATE holds SET passed_on = ?2 WHERE id = ?1 RETURNING patron_id",
            params![hold.0, at.date().to_string()],
            |row| row.get(0).map(PatronId),
        )
        .map_err(storage)?;
    Ok(Some(PassedOn { hold, patron, item }))
}

/// Moves a hold to the ended holds with `outcome` and the name of its cancellation reason,
/// without its patron unless the patron keeps a reading history. The other holds of its
/// request end with it, with no line of their own (any-edition.md, items 14 and 15).
pub(crate) fn end_hold(
    connection: &Connection,
    hold: i64,
    at: &str,
    (outcome, reason): (&str, Option<&str>),
) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO ended_holds (patron_id, instance_id, item_id, pickup_id, placed_on,
                                  ended_at, outcome, cancellation_reason, channel, volume)
         SELECT CASE WHEN p.reading_history = 1 THEN h.patron_id END,
                h.instance_id, h.item_id, h.pickup_id, h.placed_on, ?2, ?3, ?4,
                h.channel, h.volume
         FROM holds h JOIN patrons p ON p.id = h.patron_id
         WHERE h.id = ?1",
        params![hold, at, outcome, reason],
    )?;
    close(connection, HoldId(hold)).map(drop)
}
