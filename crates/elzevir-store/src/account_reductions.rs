// SPDX-License-Identifier: GPL-3.0-or-later
//! Discounts on a charge, and refunds of what was paid of it
//! (docs/specs/circulation/account.md, items 45 to 49).

use elzevir_app::accounts::{
    AccountLine, AccountLineId, LineKind, PaidRenewal, ReduceCharge, ReduceRefusal, Reduced, SendId,
};
use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_domain::account::{CreditType, DebitType, Reducible, Reduction, RefundTo};
use elzevir_domain::catalog::{BranchId, ItemId, Money};
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::CirculationPolicy;
use jiff::Zoned;
use rusqlite::{Connection, OptionalExtension, params};

use crate::accounts::{owed, placed, recorded, settle};
use crate::cash::lines as session_lines;
use crate::cash::lines::{Demand, Place};
use crate::catalog::exists;
use crate::{CommandFailed, StoreError};

/// The charge `line` of `patron`, with what was given, refunded and discounted of it; `None`
/// when it is not a charge that takes a reduction (item 48). A charge of a sale may have no
/// patron (docs/specs/circulation/sales.md, item 9).
pub(crate) fn reducible(
    connection: &Connection,
    patron: impl Into<Option<PatronId>>,
    line: AccountLineId,
) -> rusqlite::Result<Option<Reducible>> {
    let patron = patron.into();
    let charge: Option<(Option<String>, Money, Money, Option<i64>)> = connection
        .prepare_cached(
            "SELECT debit_type, amount, outstanding, loan_id FROM account_lines
             WHERE id = ?1 AND patron_id IS ?2",
        )?
        .query_row(params![line.0, patron.map(|patron| patron.0)], |row| {
            Ok((
                row.get(0)?,
                Money(row.get(1)?),
                Money(row.get(2)?),
                row.get(3)?,
            ))
        })
        .optional()?;
    let Some((Some(kind), amount, outstanding, loan)) = charge else {
        return Ok(None);
    };
    let kind = match DebitType::from_code(&kind) {
        None | Some(DebitType::Payout | DebitType::Void) => return Ok(None),
        Some(kind) => kind,
    };
    let mut charge = Reducible {
        amount,
        outstanding,
        given: Money(0),
        refunded: found_again(connection, (patron, line), kind, loan)?,
        reapplied: Money(0),
        in_kind: Money(0),
        discounted: Money(0),
    };
    // Each credit once, with what it paid of the charge and whether its first movement was
    // on it; a void one paid nothing.
    let mut statement = connection.prepare_cached(
        "SELECT c.credit_type, -c.amount, -sum(o.amount),
                min(o.id) = (SELECT min(f.id) FROM account_offsets f
                             WHERE f.credit_id = c.id AND f.kind = 'APPLY')
         FROM account_offsets o
         JOIN account_lines c ON c.id = o.credit_id
         WHERE o.debit_id = ?1 AND o.kind = 'APPLY' AND coalesce(c.status, '') <> 'VOID'
         GROUP BY c.id",
    )?;
    let mut rows = statement.query([line.0])?;
    while let Some(row) = rows.next()? {
        let (whole, applied): (i64, i64) = (row.get(1)?, row.get(2)?);
        let credit = CreditType::from_code(&row.get::<_, String>(0)?);
        // What came back of one charge and then paid another is the patron's money there.
        let about = row.get(3)?
            && match credit {
                Some(CreditType::LostFound) => kind == DebitType::Lost,
                Some(CreditType::ProcessingFound) => kind == DebitType::Processing,
                _ => true,
            };
        match credit {
            Some(
                CreditType::Refund
                | CreditType::Overpayment
                | CreditType::LostFound
                | CreditType::ProcessingFound,
            ) if !about => charge.given.0 += applied,
            Some(CreditType::Refund) => {
                charge.refunded.0 += whole;
                charge.reapplied.0 += applied;
            }
            // What came back when the fine went down (item 5a), and paid it when it grew again.
            Some(CreditType::Overpayment) => charge.given.0 += applied - whole,
            Some(CreditType::Discount) => charge.discounted.0 += whole,
            Some(CreditType::Replacement | CreditType::Compensation) => {
                charge.given.0 += applied;
                charge.in_kind.0 += applied;
            }
            Some(kind) if kind.lets_go() => {}
            _ => charge.given.0 += applied,
        }
    }
    Ok(Some(charge))
}

/// What finding the lost Item again gave back of the charge `line` for losing it. That credit
/// names the loan and is tied first to its charge; one that came from Koha is tied only when
/// the charge still owed, so any credit of the loan counts that is not of another charge for
/// losing it (docs/specs/circulation/lost-items.md, item 15).
fn found_again(
    connection: &Connection,
    (patron, line): (Option<PatronId>, AccountLineId),
    kind: DebitType,
    loan: Option<i64>,
) -> rusqlite::Result<Money> {
    let refund = match kind {
        DebitType::Lost => CreditType::LostFound,
        DebitType::Processing => CreditType::ProcessingFound,
        _ => return Ok(Money(0)),
    };
    connection
        .prepare_cached(
            "SELECT coalesce(-sum(c.amount), 0) FROM account_lines c
             WHERE c.patron_id IS ?1 AND c.credit_type = ?2 AND c.loan_id = ?3
               AND coalesce(c.status, '') <> 'VOID'
               AND ?4 = coalesce((SELECT d.id FROM account_offsets o
                                  JOIN account_lines d ON d.id = o.debit_id
                                  WHERE o.credit_id = c.id AND o.kind = 'APPLY'
                                    AND d.debit_type = ?5 AND d.loan_id = c.loan_id
                                  ORDER BY o.id LIMIT 1), ?4)",
        )?
        .query_row(
            params![
                patron.map(|patron| patron.0),
                refund.code(),
                loan,
                line.0,
                kind.code()
            ],
            |row| row.get(0).map(Money),
        )
}

/// Writes in each charge of the account how much of it may be given back (item 47).
pub(crate) fn mark_refundable(
    connection: &Connection,
    patron: PatronId,
    lines: &mut [AccountLine],
) -> rusqlite::Result<()> {
    for line in lines {
        // Nothing was given for a charge that still owes its whole amount.
        if matches!(line.kind, LineKind::Debit(_)) && line.outstanding < line.amount {
            line.refundable = reducible(connection, patron, line.id)?.map_or(Money(0), |charge| {
                charge.most(Reduction::Refund(RefundTo::Credit))
            });
        }
    }
    Ok(())
}

/// Writes in each credit that is not void how much was given back already of the charges it
/// paid (account.md, item 32a): with the credit void, that amount stays with the patron too.
/// What was given back of a charge that owes again is not discounted once more (item 45).
pub(crate) fn mark_given_back(
    connection: &Connection,
    patron: PatronId,
    lines: &mut [AccountLine],
) -> rusqlite::Result<()> {
    let gives_back = |kind: LineKind| {
        matches!(
            kind,
            LineKind::Credit(
                CreditType::Refund | CreditType::LostFound | CreditType::ProcessingFound
            )
        )
    };
    // Most accounts have none, and their charges need not be read one by one.
    if !lines.iter().any(|line| gives_back(line.kind) && !line.void) {
        return Ok(());
    }
    let mut paid = connection.prepare_cached(
        "SELECT DISTINCT debit_id FROM account_offsets
         WHERE credit_id = ?1 AND kind = 'APPLY' AND amount <> 0",
    )?;
    for line in lines {
        if line.discountable.0 > 0 {
            line.discountable = reducible(connection, patron, line.id)?
                .map_or(Money(0), |charge| charge.most(Reduction::Discount));
        }
        if line.void || !matches!(line.kind, LineKind::Credit(_)) || gives_back(line.kind) {
            continue;
        }
        let charges: Vec<i64> = paid
            .query_map([line.id.0], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let mut back = 0;
        for charge in charges {
            if let Some(charge) = reducible(connection, patron, AccountLineId(charge))? {
                back += charge.refunded.0 - charge.reapplied.0;
            }
        }
        line.given_back = Money(back.clamp(0, line.amount.0.abs()));
    }
    Ok(())
}

/// The charge `request` reduces, or why it may not (items 42, 47 and 48).
fn checked(
    connection: &Connection,
    request: &ReduceCharge,
) -> Result<Reducible, CommandFailed<WriteRefusal>> {
    let storage = |error: rusqlite::Error| CommandFailed::from(StoreError::from(error));
    if !exists(
        connection,
        "SELECT 1 FROM patrons WHERE id = ?1",
        request.patron.0,
    )? {
        return Err(refused(ReduceRefusal::UnknownPatron));
    }
    let kind = request.reduction.credit().code();
    if let Some(recorded) = recorded(
        connection,
        &request.send,
        (request.patron, kind, request.amount),
    )
    .map_err(storage)?
    {
        return Err(refused(ReduceRefusal::AlreadyRecorded(Box::new(recorded))));
    }
    let charge = reducible(connection, request.patron, request.line)
        .map_err(storage)?
        .ok_or_else(|| refused(ReduceRefusal::UnknownCharge))?;
    let most = charge.most(request.reduction);
    if request.amount > most {
        return Err(refused(match request.reduction {
            Reduction::Discount => ReduceRefusal::MoreThanOwed { most },
            Reduction::Refund(_) => ReduceRefusal::MoreThanGiven { most },
        }));
    }
    Ok(charge)
}

fn refused(refusal: ReduceRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Reduce(
        refusal,
    )))
}

/// Applies `circ.discount` and `circ.refund`: a credit for the amount, tied to the charge,
/// and the payout it pays when the money is handed to the patron.
///
/// Koha: `Koha::Account::Line::reduce`, `Koha::Account::Line::payout`.
pub(crate) fn reduce(
    connection: &Connection,
    request: &ReduceCharge,
    policy: &CirculationPolicy,
    demand: Demand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let request = request.checked().map_err(refused)?;
    let charge = checked(connection, &request)?;
    let handed = handed(connection, &request, demand)?;
    let giving = Giving {
        line: request.line,
        reduction: request.reduction,
        amount: request.amount,
        reason: &request.reason,
        desk: request.desk,
        at: &request.at,
        send: &request.send,
    };
    let posted = || {
        let given = post(connection, &giving, (charge, handed), policy)?;
        Ok(Reduced {
            credit: given.credit,
            payout: given.payout,
            owed: owed(connection, request.patron)?,
            items: given.items,
            renewals: given.renewals,
        })
    };
    posted()
        .map(|reduced| WriteOutput::Circulation(CirculationOutput::Reduced(reduced)))
        .map_err(|error: rusqlite::Error| CommandFailed::from(StoreError::from(error)))
}

/// How the money of a refund leaves: by which method, and out of which session of a cash
/// register (docs/specs/circulation/cash-register.md, items 14 and 38).
#[derive(Default)]
pub(crate) struct Handed {
    pub(crate) method: Option<String>,
    pub(crate) place: Option<Place>,
}

/// A reduction of a charge, whoever it is of.
pub(crate) struct Giving<'a> {
    pub(crate) line: AccountLineId,
    pub(crate) reduction: Reduction,
    pub(crate) amount: Money,
    pub(crate) reason: &'a str,
    pub(crate) desk: BranchId,
    pub(crate) at: &'a Zoned,
    pub(crate) send: &'a SendId,
}

/// What a reduction wrote.
pub(crate) struct Given {
    credit: AccountLineId,
    payout: Option<AccountLineId>,
    items: Vec<ItemId>,
    renewals: Vec<PaidRenewal>,
}

/// Nothing leaves but by a refund handed to the patron.
fn handed(
    connection: &Connection,
    request: &ReduceCharge,
    demand: Demand,
) -> Result<Handed, CommandFailed<WriteRefusal>> {
    if request.reduction != Reduction::Refund(RefundTo::Patron) {
        return Ok(Handed::default());
    }
    let method = request
        .method
        .map(|method| {
            crate::patron_payment_methods::stated(connection, method)
                .map_err(StoreError::from)?
                .ok_or_else(|| refused(ReduceRefusal::UnknownMethod))
        })
        .transpose()?;
    let is_cash = method.as_ref().map(|(_, is_cash)| *is_cash);
    let place = placed(
        session_lines::place(
            connection,
            (request.register, request.desk),
            is_cash,
            demand,
        ),
        |refusal| refused(refusal.into()),
    )?;
    Ok(Handed {
        method: method.map(|(name, _)| name),
        place,
    })
}

/// Writes the lines and movements of a reduction that may be made.
pub(crate) fn post(
    connection: &Connection,
    request: &Giving<'_>,
    (charge, leaving): (Reducible, Handed),
    policy: &CirculationPolicy,
) -> rusqlite::Result<Given> {
    let (at, amount) = (request.at.to_string(), request.amount);
    let terms = (request.at, policy);
    connection.execute(
        "INSERT INTO account_lines (patron_id, credit_type, amount, outstanding, item_id,
                                    branch_id, note, created_at, updated_at, send_id,
                                    sale_id)
         SELECT patron_id, ?2, ?3, ?3, item_id, ?4, ?5, ?6, ?6, ?7, sale_id
         FROM account_lines WHERE id = ?1",
        params![
            request.line.0,
            request.reduction.credit().code(),
            -amount.0,
            request.desk.0,
            request.reason,
            at,
            request.send.as_str()
        ],
    )?;
    let credit = connection.last_insert_rowid();
    crate::receipt_numbers::give(connection, credit)?;
    let offset = |credit: Option<i64>, debit: Option<i64>, kind: &str, amount: i64| {
        connection.execute(
            "INSERT INTO account_offsets (credit_id, debit_id, kind, amount, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![credit, debit, kind, amount, at],
        )
    };
    offset(Some(credit), None, "CREATE", -amount.0)?;
    let handed = request.reduction == Reduction::Refund(RefundTo::Patron);
    let mut items = Vec::new();
    let credited = (credit, amount);
    let mut renewals = Vec::new();
    if !handed && charge.outstanding >= amount {
        let owing = [(request.line.0, charge.outstanding)];
        let settled = settle(connection, credited, &owing, terms)?;
        items = settled.items;
        renewals = settled.renewals;
    } else {
        // A movement of zero ties the credit to the charge it is about, as Koha's does.
        offset(Some(credit), Some(request.line.0), "APPLY", 0)?;
    }
    let mut payout = None;
    if handed {
        connection.execute(
            "INSERT INTO account_lines (patron_id, debit_type, amount, outstanding, item_id,
                                        branch_id, note, created_at, updated_at,
                                        payment_method, sale_id)
             SELECT patron_id, ?2, ?3, ?3, item_id, ?4, ?5, ?6, ?6, ?7, sale_id
             FROM account_lines WHERE id = ?1",
            params![
                request.line.0,
                DebitType::Payout.code(),
                amount.0,
                request.desk.0,
                request.reason,
                at,
                leaving.method
            ],
        )?;
        let line = connection.last_insert_rowid();
        session_lines::keep(connection, line, leaving.place)?;
        offset(None, Some(line), "CREATE", amount.0)?;
        settle(connection, credited, &[(line, amount)], terms)?;
        payout = Some(AccountLineId(line));
    }
    Ok(Given {
        credit: AccountLineId(credit),
        payout,
        items,
        renewals,
    })
}

/// Cancels a charge nobody paid any of: a `CANCELLATION` credit of its amount, of its patron
/// and branch, spent on it.
///
/// Koha: `Koha::Account::Line::cancel`.
pub(crate) fn cancel_whole(
    connection: &Connection,
    line: i64,
    terms: (&Zoned, &CirculationPolicy),
) -> rusqlite::Result<()> {
    let at = terms.0.to_string();
    let amount: i64 = connection.query_row(
        "INSERT INTO account_lines (patron_id, credit_type, amount, outstanding, branch_id,
                                    created_at, updated_at)
         SELECT patron_id, ?2, -amount, -amount, branch_id, ?3, ?3
         FROM account_lines WHERE id = ?1
         RETURNING -amount",
        params![line, CreditType::Cancellation.code(), at],
        |row| row.get(0),
    )?;
    let credit = connection.last_insert_rowid();
    crate::receipt_numbers::give(connection, credit)?;
    connection.execute(
        "INSERT INTO account_offsets (credit_id, kind, amount, created_at)
         VALUES (?1, 'CREATE', ?2, ?3)",
        params![credit, -amount, at],
    )?;
    let charge = (line, Money(amount));
    settle(connection, (credit, charge.1), &[charge], terms).map(drop)
}
