// SPDX-License-Identifier: GPL-3.0-or-later
//! The hold of the reader who suggested a purchase, once it is ordered and once it arrives
//! (docs/specs/acquisitions/suggestions.md, item 24a): placed by the library's choice, or
//! offered in the notice. The rules are the ones of every other hold
//! (docs/specs/circulation/holds.md); no rule lives here.

use elzevir_app::commands::WriteRefusal;
use elzevir_app::holds::{HoldChannel, HoldId};
use elzevir_app::notices::SuggestionHold;
use elzevir_app::purchase_suggestions::SuggestionId;
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::hold::HoldTarget;
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::HoldPlacer;
use elzevir_domain::suggestion::SuggestionDecision;
use jiff::Zoned;
use rusqlite::{OptionalExtension, params};

use crate::holds::{NewHold, may_hold, place};
use crate::{CommandFailed, StoreError, WriteTx};

/// What the notice of a decision says about the reader's hold, and the hold this change
/// placed.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct Settled {
    pub(crate) told: Option<SuggestionHold>,
    pub(crate) placed: Option<HoldId>,
}

/// Settles the hold of the reader who made suggestion `id`, which `decision` just reached.
///
/// Ordered or available, a reader who already waits for the record hears so, and with the
/// library's choice `hold_for_suggester` a reader who does not gets a hold at the
/// suggestion's branch, or else their own, if the rules let staff place it. Available, a
/// reader left without a hold is offered one only when the portal would accept it.
///
/// Koha: `Koha::Suggestion::place_hold`, called by `addorder.pl` and
/// `newordersuggestion.pl` with `PlaceHoldsOnOrdersFromSuggestions`; it calls `AddReserve`
/// without checking any rule, and only on ordering (deviation, item 24a).
pub(crate) fn settle(
    tx: &WriteTx<'_>,
    id: SuggestionId,
    decision: SuggestionDecision,
    at: &Zoned,
) -> Result<Settled, CommandFailed<WriteRefusal>> {
    let arrived = match decision {
        SuggestionDecision::Ordered => false,
        SuggestionDecision::Available => true,
        SuggestionDecision::Accepted | SuggestionDecision::Rejected => {
            return Ok(Settled::default());
        }
    };
    let connection = tx.connection();
    let storage = |error: rusqlite::Error| CommandFailed::from(StoreError::from(error));
    let wanted: Option<(i64, i64, i64, i64, bool)> = connection
        .query_row(
            "SELECT p.id, i.id, coalesce(s.branch_id, p.branch_id), p.branch_id,
                    EXISTS (SELECT 1 FROM opac_hidden_instances h WHERE h.id = i.id)
             FROM suggestions s
             JOIN patrons p ON p.id = s.patron_id
             JOIN instances i ON i.id = s.instance_id
             WHERE s.id = ?1",
            [id.0],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .optional()
        .map_err(storage)?;
    let Some((patron, instance, branch, home, hidden)) = wanted else {
        return Ok(Settled::default());
    };
    let waits: bool = connection
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM holds WHERE patron_id = ?1 AND instance_id = ?2)",
            params![patron, instance],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if waits {
        return Ok(Settled {
            told: Some(SuggestionHold::Placed),
            placed: None,
        });
    }
    let hold = |pickup, placer| NewHold {
        patron: PatronId(patron),
        instance: InstanceId(instance),
        target: HoldTarget::Record,
        volume: None,
        pickup: BranchId(pickup),
        placer,
        days: None,
        note: None,
        exception: None,
        at,
    };
    let policy = tx.circulation_policy()?;
    if policy.hold_for_suggester().value {
        let wanted = hold(branch, HoldPlacer::Staff);
        match place(connection, &wanted, HoldChannel::Suggestion, &policy) {
            Ok(placed) => {
                return Ok(Settled {
                    told: Some(SuggestionHold::Placed),
                    placed: Some(placed.hold),
                });
            }
            // The rules do not allow it: the order or the receipt goes on, and the notice
            // says nothing of a hold there is not.
            Err(CommandFailed::Rejected(_)) => {}
            Err(failed) => return Err(failed),
        }
    }
    let offered =
        arrived && !hidden && may_hold(connection, &hold(home, HoldPlacer::Patron), &policy)?;
    Ok(Settled {
        told: offered.then_some(SuggestionHold::Offered),
        placed: None,
    })
}
