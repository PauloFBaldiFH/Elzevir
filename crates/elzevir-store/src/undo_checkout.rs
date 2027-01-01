// SPDX-License-Identifier: GPL-3.0-or-later
//! `circ.undo_checkout`: a checkout made by mistake, taken back as if it had not been made
//! (docs/adr/0024-undoing-a-checkout.md; docs/specs/circulation/checkout.md, items 38 to
//! 43). Koha has no such operation (docs/known-deviations.md).

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::item_status::LostFound;
use elzevir_app::loans::LoanId;
use elzevir_app::staff::Permission;
use elzevir_app::undo_checkout::{
    BeforeCheckout, CheckoutUndone, EndedOnSite, FilledHold, FilledRecall, HappenedSince,
    OpenCharge, OpenLoss, UndoCheckout, UndoRefusal,
};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::hold::HoldId;
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use rusqlite::{Connection, OptionalExtension, params};

use crate::holds::fix_priority;
use crate::next_id::next_id;
use crate::{CommandFailed, StoreError};

fn refused(refusal: UndoRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::UndoCheckout(
        refusal,
    )))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// What the checkout about to be recorded finds: the Item and the patron as they are, with
/// no hold filled yet.
pub(crate) fn before(
    connection: &Connection,
    item: i64,
    patron: PatronId,
) -> rusqlite::Result<BeforeCheckout> {
    let stood = crate::shelf_rules::stood(connection, item)?;
    connection.query_row(
        "SELECT i.holding_branch, i.lost, i.lost_on, p.last_issued_on
         FROM items i, patrons p WHERE i.id = ?1 AND p.id = ?2",
        params![item, patron.0],
        |row| {
            Ok(BeforeCheckout {
                holding_branch: BranchId(row.get(0)?),
                lost: row.get(1)?,
                lost_on: row.get(2)?,
                settled: false,
                last_issued_on: row.get(3)?,
                hold: None,
                stood,
                put_back: None,
                transfer: None,
                loss: None,
                on_site: None,
            })
        },
    )
}

/// What the loss of the Item left open, before the checkout finds it.
pub(crate) fn open_loss(connection: &Connection, item: i64) -> rusqlite::Result<OpenLoss> {
    let charges = connection
        .prepare_cached(
            "SELECT id, status, updated_at FROM account_lines
             WHERE item_id = ?1 AND debit_type IN ('LOST', 'PROCESSING')
               AND coalesce(status, '') <> 'FOUND' ORDER BY id",
        )?
        .query_map([item], |row| {
            Ok(OpenCharge {
                line: row.get(0)?,
                status: row.get(1)?,
                updated_at: row.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(OpenLoss {
        charges,
        claim: crate::return_claims::met_by_finding(connection, item)?,
    })
}

/// The on-site loan of the Item that the checkout is about to end, and the Item as it is while
/// that loan goes on.
pub(crate) fn on_site(
    connection: &Connection,
    item: i64,
    patron: PatronId,
    at: &Zoned,
) -> rusqlite::Result<(EndedOnSite, BeforeCheckout)> {
    let (loan, auto_renew, due): (i64, bool, String) = connection.query_row(
        "SELECT id, auto_renew, due FROM loans WHERE item_id = ?1",
        [item],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let in_notice = connection
        .prepare_cached(
            "SELECT 1 FROM notices n JOIN notice_items i ON i.notice_id = n.id
             WHERE n.patron_id = ?1 AND n.kind = 'CHECKOUT' AND n.status <> 'sent'
               AND i.item_id = ?2 AND i.due = ?3",
        )?
        .exists(params![patron.0, item, due])?;
    let ended = EndedOnSite {
        loan: LoanId(loan),
        auto_renew,
        in_notice,
        late: crate::renewals::zoned(&due, 2)? < *at,
    };
    Ok((ended, before(connection, item, patron)?))
}

/// Whether finding the Item changed the account: given back, restored or charged.
pub(crate) fn settled(found: &LostFound) -> bool {
    *found != LostFound::default()
}

/// The hold about to be filled, whole; its ended row is known once written.
pub(crate) fn whole_hold(connection: &Connection, hold: HoldId) -> rusqlite::Result<FilledHold> {
    connection.query_row(
        "SELECT instance_id, item_id, pickup_id, priority, placed_on, created_at, item_level,
                found, waiting_since, expires_on, suspended, suspended_until,
                channel, starts_on, wanted_until, note, passed_on, branch_desk_id,
                recall_loan_id, recall_asked_at, recall_due_before, volume
         FROM holds WHERE id = ?1",
        [hold.0],
        |row| {
            Ok(FilledHold {
                id: hold,
                ended: 0,
                instance: row.get(0)?,
                item: row.get(1)?,
                pickup: BranchId(row.get(2)?),
                priority: row.get(3)?,
                placed_on: row.get(4)?,
                created_at: row.get(5)?,
                item_level: row.get(6)?,
                found: row.get(7)?,
                waiting_since: row.get(8)?,
                expires_on: row.get(9)?,
                suspended: row.get(10)?,
                suspended_until: row.get(11)?,
                channel: row.get(12)?,
                starts_on: row.get(13)?,
                wanted_until: row.get(14)?,
                note: row.get(15)?,
                passed_on: row.get(16)?,
                branch_desk: row.get(17)?,
                recall: match (row.get(18)?, row.get(19)?, row.get(20)?) {
                    (Some(loan), Some(asked_at), Some(due_before)) => Some(FilledRecall {
                        loan,
                        asked_at,
                        due_before,
                    }),
                    _ => None,
                },
                volume: row.get(21)?,
                request: None,
            })
        },
    )
}

/// The open loan to undo.
struct OpenLoan {
    item: i64,
    due: String,
    renewed: bool,
}

/// The loan, when it is still open, of this Item and to this patron.
fn open_loan(
    connection: &Connection,
    request: &UndoCheckout,
) -> rusqlite::Result<Option<OpenLoan>> {
    connection
        .query_row(
            "SELECT l.item_id, l.due,
                    l.renewals > 0 OR l.renewed_at IS NOT NULL OR l.auto_renew_result IS NOT NULL
             FROM loans l JOIN items i ON i.id = l.item_id
             WHERE l.id = ?1 AND l.patron_id = ?2 AND i.barcode = ?3",
            params![request.loan.0, request.patron.0, request.barcode],
            |row| {
                Ok(OpenLoan {
                    item: row.get(0)?,
                    due: row.get(1)?,
                    renewed: row.get(2)?,
                })
            },
        )
        .optional()
}

/// What happened to the loan or its Item since the checkout, and who lent. The History
/// links every command to the Item it touched, so the checkout is its latest entry while
/// nothing else happened; what the automatic runs do is read where they write it.
fn since(
    connection: &Connection,
    request: &UndoCheckout,
    loan: &OpenLoan,
) -> rusqlite::Result<Result<Option<i64>, HappenedSince>> {
    if loan.renewed {
        return Ok(Err(HappenedSince::Renewed));
    }
    let charged: bool = connection.query_row(
        // The fees of the checkout itself (of the loan, and of the hold that it answered) are
        // about the Item, not the loan.
        "SELECT EXISTS (
             SELECT 1 FROM account_lines a JOIN loans l ON l.id = ?2
             WHERE a.patron_id = ?1
               AND (a.loan_id = l.id
                    OR (a.debit_type IN ('RESERVE', 'RENT', 'RENT_DAILY')
                        AND a.item_id = l.item_id AND a.created_at = l.issued_at)))",
        params![request.patron.0, request.loan.0],
        |row| row.get(0),
    )?;
    if charged {
        return Ok(Err(HappenedSince::Charged));
    }
    let noticed: bool = connection.query_row(
        "SELECT EXISTS (
             SELECT 1 FROM notices n JOIN notice_items i ON i.notice_id = n.id
             WHERE n.patron_id = ?1 AND n.kind IN ('ADVANCE', 'DUE', 'OVERDUE', 'RENEWAL')
               AND i.item_id = ?2 AND i.due = ?3)",
        params![request.patron.0, loan.item, loan.due],
        |row| row.get(0),
    )?;
    if noticed {
        return Ok(Err(HappenedSince::Noticed));
    }
    let latest: Option<(String, Option<i64>)> = connection
        .query_row(
            "SELECT a.kind, a.actor FROM audit_entities e JOIN audit_log a ON a.seq = e.audit_seq
             WHERE e.entity_kind = ?1 AND e.entity_id = ?2
             ORDER BY e.audit_seq DESC LIMIT 1",
            params![AuditEntity::Item.number(), loan.item],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    Ok(match latest {
        Some((kind, lent_by)) if kind == "circ.checkout" => Ok(lent_by),
        _ => Err(HappenedSince::ItemChanged),
    })
}

/// Refuses an account that did not lend, unless it holds the desk exception permission. No
/// account is the code itself (tests, the command line), as for every command.
fn check_who(
    connection: &Connection,
    actor: Option<i64>,
    lent_by: Option<i64>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    if let Some(actor) = actor
        && lent_by != Some(actor)
        && let crate::staff_profiles::Standing::Active(granted) =
            crate::staff_profiles::standing(connection, actor)?
        && !granted.contains(&Permission::DeskException)
    {
        return Err(refused(UndoRefusal::NotPermitted));
    }
    Ok(())
}

/// Applies `circ.undo_checkout` inside the writer's transaction.
pub(crate) fn undo(
    connection: &Connection,
    (request, actor): (&UndoCheckout, Option<i64>),
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let loan = open_loan(connection, request)
        .map_err(storage)?
        .ok_or_else(|| refused(UndoRefusal::NotOnLoan))?;
    let lent_by = since(connection, request, &loan)
        .map_err(storage)?
        .map_err(|happened| refused(UndoRefusal::Happened(happened)))?;
    if request.before.settled {
        return Err(refused(UndoRefusal::LossSettled));
    }
    if request.before.on_site.is_some_and(|ended| ended.late) {
        return Err(refused(UndoRefusal::OnSiteLate));
    }
    check_who(connection, actor, lent_by)?;
    let offered = crate::desk_exceptions::all(connection).map_err(storage)?;
    request
        .reason
        .check(&offered)
        .map_err(|refusal| refused(UndoRefusal::Reason(refusal)))?;
    let undone = take_back(connection, request, &loan).map_err(storage)?;
    Ok(WriteOutput::Circulation(CirculationOutput::CheckoutUndone(
        undone,
    )))
}

/// Puts the loan with its exception, the Item with its transfer, the patron's last day, the
/// notice and the holds back.
fn take_back(
    connection: &Connection,
    request: &UndoCheckout,
    loan: &OpenLoan,
) -> rusqlite::Result<CheckoutUndone> {
    let before = &request.before;
    crate::desk_exceptions::take_back(connection, request.loan.0)?;
    connection.execute("DELETE FROM loans WHERE id = ?1", [request.loan.0])?;
    crate::bookings::uncollect(connection, request.loan.0)?;
    connection.execute(
        "UPDATE items SET holding_branch = ?2, lost = ?3, lost_on = ?4,
                          row_version = row_version + 1
         WHERE id = ?1",
        params![
            loan.item,
            before.holding_branch.0,
            before.lost,
            before.lost_on
        ],
    )?;
    crate::shelf_rules::stand_again(connection, loan.item, before.stood)?;
    // Another Item lent since then keeps the day of that checkout.
    connection.execute(
        "UPDATE patrons SET last_issued_on = ?2
         WHERE id = ?1 AND NOT EXISTS (
             SELECT 1 FROM loans WHERE patron_id = ?1
               AND substr(issued_at, 1, 10) = patrons.last_issued_on)
           AND NOT EXISTS (
             SELECT 1 FROM returned_loans WHERE patron_id = ?1
               AND substr(issued_at, 1, 10) = patrons.last_issued_on)",
        params![request.patron.0, before.last_issued_on],
    )?;
    if let Some(loss) = &before.loss {
        open_again(connection, loss)?;
    }
    let on_site_again = match before.on_site {
        Some(ended) => on_site_again(connection, request.patron, (ended, loan))?,
        None => false,
    };
    withdraw_notice(
        connection,
        request.patron,
        ("CHECKOUT", loan.item),
        Some(&loan.due),
    )?;
    if let Some(transfer) = before.transfer {
        connection.execute(
            "UPDATE transfers SET arrived_at = NULL
             WHERE id = ?1 AND item_id = ?2 AND NOT EXISTS (
                 SELECT 1 FROM transfers WHERE item_id = ?2 AND arrived_at IS NULL)",
            params![transfer, loan.item],
        )?;
    }
    let aside_again = match &before.put_back {
        Some(hold) => aside_again(connection, hold)?.then_some(hold.id),
        None => None,
    };
    let hold = before
        .hold
        .as_ref()
        .map(|hold| give_back(connection, request.patron, hold))
        .transpose()?;
    Ok(CheckoutUndone {
        hold,
        aside_again,
        on_site_again,
    })
}

/// The hold the Item was set aside for has it again, as before the checkout. One that ended
/// since then, or that another Item answered, stays as it is.
fn aside_again(connection: &Connection, hold: &FilledHold) -> rusqlite::Result<bool> {
    let back = connection.execute(
        "UPDATE holds SET priority = ?2, item_id = ?3, found = ?4, waiting_since = ?5,
                          expires_on = ?6
         WHERE id = ?1 AND instance_id = ?7 AND found IS NULL",
        params![
            hold.id.0,
            hold.priority,
            hold.item,
            hold.found,
            hold.waiting_since,
            hold.expires_on,
            hold.instance
        ],
    )?;
    fix_priority(connection, hold.instance)?;
    Ok(back > 0)
}

/// The charges and the claim of the loss are as open as they were, since the Item is lost again.
fn open_again(connection: &Connection, loss: &OpenLoss) -> rusqlite::Result<()> {
    for charge in &loss.charges {
        connection.execute(
            "UPDATE account_lines SET status = ?2, updated_at = ?3
             WHERE id = ?1 AND status = 'FOUND'",
            params![charge.line, charge.status, charge.updated_at],
        )?;
    }
    if let Some(claim) = loss.claim {
        crate::return_claims::not_found_after_all(connection, claim)?;
    }
    Ok(())
}

/// The on-site loan that became the one undone goes on as if it had not ended: it leaves the
/// returned ones, the last borrowers and the notices. Whether it was still there.
fn on_site_again(
    connection: &Connection,
    patron: PatronId,
    (ended, undone): (EndedOnSite, &OpenLoan),
) -> rusqlite::Result<bool> {
    let returned: Option<(i64, String, String)> = connection
        .query_row(
            "SELECT id, returned_at, due FROM returned_loans WHERE loan_id = ?1 AND item_id = ?2",
            params![ended.loan.0, undone.item],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((row, returned_at, due)) = returned else {
        return Ok(false);
    };
    connection.execute(
        "INSERT INTO loans (id, item_id, patron_id, branch_id, issued_at, due, on_site, renewals,
                            renewed_at, auto_renew)
         SELECT loan_id, item_id, ?2, branch_id, issued_at, due, on_site, renewals, renewed_at, ?3
         FROM returned_loans WHERE id = ?1",
        params![row, patron.0, ended.auto_renew],
    )?;
    connection.execute("DELETE FROM returned_loans WHERE id = ?1", [row])?;
    connection.execute(
        "DELETE FROM item_last_borrowers WHERE item_id = ?1 AND patron_id = ?2 AND returned_at = ?3",
        params![undone.item, patron.0, returned_at],
    )?;
    withdraw_notice(connection, patron, ("CHECKIN", undone.item), None)?;
    if ended.in_notice {
        // The notice told the new date in place of this one.
        connection.execute(
            "UPDATE notice_items SET due = ?4
             WHERE item_id = ?2 AND due = ?3 AND notice_id IN (
                 SELECT id FROM notices
                 WHERE patron_id = ?1 AND kind = 'CHECKOUT' AND status <> 'sent')",
            params![patron.0, undone.item, undone.due, due],
        )?;
    }
    Ok(true)
}

/// Takes the Item out of the patron's notice of this kind that has not gone out, and the notice
/// itself when nothing else is in it. A notice already sent stays sent.
fn withdraw_notice(
    connection: &Connection,
    patron: PatronId,
    (kind, item): (&str, i64),
    due: Option<&str>,
) -> rusqlite::Result<()> {
    let notices = {
        let mut statement = connection.prepare_cached(
            "SELECT n.id FROM notices n JOIN notice_items i ON i.notice_id = n.id
             WHERE n.patron_id = ?1 AND n.kind = ?2 AND n.status <> 'sent'
               AND i.item_id = ?3 AND i.due IS ?4",
        )?;
        statement
            .query_map(params![patron.0, kind, item, due], |row| {
                row.get::<_, i64>(0)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    for notice in notices {
        connection.execute(
            "DELETE FROM notice_items WHERE notice_id = ?1 AND item_id = ?2",
            params![notice, item],
        )?;
        connection.execute(
            "DELETE FROM notices WHERE id = ?1
               AND NOT EXISTS (SELECT 1 FROM notice_items WHERE notice_id = ?1)",
            [notice],
        )?;
    }
    Ok(())
}

/// The hold as it was: set aside again, or at its place in the queue, with those behind it
/// one place back. It keeps its number unless another hold has it, as one
/// placed before `next_id` may.
fn give_back(
    connection: &Connection,
    patron: PatronId,
    hold: &FilledHold,
) -> rusqlite::Result<HoldId> {
    connection.execute(
        "DELETE FROM ended_holds WHERE id = ?1 AND instance_id = ?2 AND outcome = 'FILLED'",
        params![hold.ended, hold.instance],
    )?;
    if hold.found.is_none() {
        connection.execute(
            "UPDATE holds SET priority = priority + 1
             WHERE instance_id = ?1 AND found IS NULL AND priority >= ?2",
            params![hold.instance, hold.priority],
        )?;
    }
    connection.execute(
        concat!(
            "INSERT INTO holds (id, patron_id, instance_id, item_id, pickup_id, priority, placed_on,
                                created_at, item_level, found, waiting_since, expires_on, suspended,
                                suspended_until, channel, starts_on, wanted_until, note, passed_on,
                                branch_desk_id, recall_loan_id, recall_asked_at,
                                 recall_due_before, volume)
             VALUES (CASE WHEN NOT EXISTS (SELECT 1 FROM holds WHERE id = ?1) THEN ?1 ELSE ",
            next_id!(holds),
            " END,
                 ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17,
                 ?18, ?19, (SELECT id FROM branch_desks WHERE id = ?20),
                 ?21, ?22, ?23, ?24)"
        ),
        params![
            hold.id.0,
            patron.0,
            hold.instance,
            hold.item,
            hold.pickup.0,
            hold.priority,
            hold.placed_on,
            hold.created_at,
            hold.item_level,
            hold.found,
            hold.waiting_since,
            hold.expires_on,
            hold.suspended,
            hold.suspended_until,
            hold.channel,
            hold.starts_on,
            hold.wanted_until,
            hold.note,
            hold.passed_on,
            hold.branch_desk,
            hold.recall.as_ref().map(|recall| recall.loan),
            hold.recall.as_ref().map(|recall| &recall.asked_at),
            hold.recall.as_ref().map(|recall| &recall.due_before),
            hold.volume,
        ],
    )?;
    let id = HoldId(connection.last_insert_rowid());
    fix_priority(connection, hold.instance)?;
    if let Some(request) = &hold.request {
        crate::hold_requests::give_back(connection, id, request, |other| {
            give_back(connection, patron, other)
        })?;
    }
    Ok(id)
}
