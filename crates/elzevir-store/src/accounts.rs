// SPDX-License-Identifier: GPL-3.0-or-later
//! `account_lines` and `account_offsets`: what a patron owes (docs/specs/circulation/account.md).

use elzevir_app::accounts::{
    AccountLine, AccountLineId, AlreadyRecorded, CreditsUsed, LineKind, MAX_LINES_PER_PAYMENT,
    MAX_VOID_NOTE_CHARS, ManualEntry, ManualEntryRefusal, ManualPosted, Paid, PaidRenewal,
    PayRefusal, PaymentRequest, RequestCharge, SendId, UseCredits, UseCreditsRefusal, VoidRefusal,
    VoidRequest, Voided,
};
use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::cash::NoCashSession;
use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_domain::account::{
    CreditType, DebitType, FineUpdate, ManualKind, OverdueStatus, PaymentKind, adjust_fine,
    apply_credit, check_payment, update_fine,
};
use elzevir_domain::catalog::{BranchId, ItemId, Money};
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::{CirculationPolicy, Resolved};
use elzevir_domain::uncounted_debts::UncountedDebts;
use jiff::Zoned;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, params};

use crate::account_reductions::reducible;
use crate::cash::lines as session_lines;
use crate::cash::lines::{Demand, NoPlace, Place};
use crate::catalog::exists;
use crate::loss_settled::loss_settled;
use crate::lost_credits::{CreditOn, credit_debit};
use crate::{CommandFailed, StoreError};

type Applied = Result<WriteOutput, CommandFailed<WriteRefusal>>;

/// What the patron owes: the outstanding debits. Credits not yet applied do not count.
///
/// Koha: `Koha::Account::outstanding_debits`
pub(crate) fn owed(connection: &Connection, patron: PatronId) -> rusqlite::Result<Money> {
    connection
        .query_row(
            "SELECT coalesce(sum(outstanding), 0) FROM account_lines
             WHERE patron_id = ?1 AND debit_type IS NOT NULL",
            [patron.0],
            |row| row.get(0),
        )
        .map(Money)
}

/// Whether a line of `account_lines` counts to the limit of loans, given the kinds that do
/// not, [`UncountedDebts::between_commas`], as `?2`. A line that came from Koha with a type the
/// library made there says it itself (docs/specs/circulation/account.md, item 8a).
macro_rules! counts_to_loans {
    () => {
        "debit_type IS NOT NULL
         AND coalesce(counts_to_loans, instr(?2, ',' || debit_type || ',') = 0)"
    };
}
pub(crate) use counts_to_loans;

/// What the patron owes that counts to the limit of loans and renewals: the outstanding debits
/// but those of the kinds `spared`.
///
/// Koha: `Koha::Account::non_issues_charges`
pub(crate) fn owed_for_loans(
    connection: &Connection,
    patron: PatronId,
    spared: UncountedDebts,
) -> rusqlite::Result<Money> {
    connection
        .prepare_cached(concat!(
            "SELECT coalesce(sum(outstanding), 0) FROM account_lines WHERE patron_id = ?1 AND ",
            counts_to_loans!()
        ))?
        .query_row(params![patron.0, spared.between_commas()], |row| row.get(0))
        .map(Money)
}

/// A loan's overdue fine, while the Item is out.
struct Growing {
    id: i64,
    amount: Money,
    outstanding: Money,
}

fn growing(connection: &Connection, loan: i64) -> rusqlite::Result<Option<Growing>> {
    connection
        .query_row(
            "SELECT id, amount, outstanding FROM account_lines
             WHERE loan_id = ?1 AND debit_type = ?2 AND status = ?3",
            params![
                loan,
                DebitType::Overdue.code(),
                OverdueStatus::Unreturned.code()
            ],
            |row| {
                Ok(Growing {
                    id: row.get(0)?,
                    amount: Money(row.get(1)?),
                    outstanding: Money(row.get(2)?),
                })
            },
        )
        .optional()
}

fn offset(
    connection: &Connection,
    debit: i64,
    kind: &str,
    amount: i64,
    at: &str,
) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO account_offsets (debit_id, kind, amount, created_at)
         VALUES (?1, ?2, ?3, ?4)",
        params![debit, kind, amount, at],
    )?;
    Ok(())
}

/// Adds a debit about the loan, with its `CREATE` movement.
///
/// Koha: `Koha::Account::add_debit`.
pub(crate) fn add_debit(
    connection: &Connection,
    loan: &OverdueLoan,
    kind: DebitType,
    status: Option<OverdueStatus>,
    amount: Money,
    at: &str,
) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO account_lines (patron_id, debit_type, status, amount, outstanding,
                                    item_id, loan_id, branch_id, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?6, ?7, ?8, ?8)",
        params![
            loan.patron.0,
            kind.code(),
            status.map(OverdueStatus::code),
            amount.0,
            loan.item,
            loan.loan,
            loan.branch.map(|branch| branch.0),
            at
        ],
    )?;
    offset(
        connection,
        connection.last_insert_rowid(),
        "CREATE",
        amount.0,
        at,
    )
}

/// A fee about no loan.
pub(crate) struct Fee {
    /// Who pays.
    pub(crate) patron: PatronId,
    /// Its type.
    pub(crate) kind: DebitType,
    /// How much.
    pub(crate) amount: Money,
    /// The Item, when it is about one.
    pub(crate) item: Option<i64>,
    /// The branch it belongs to.
    pub(crate) branch: Option<BranchId>,
    /// What it is for, when it is about no Item.
    pub(crate) note: Option<String>,
}

/// Adds the fee, with its `CREATE` movement, and gives its `account_lines.id`.
///
/// Koha: `Koha::Account::add_debit`.
pub(crate) fn add_fee(connection: &Connection, fee: &Fee, at: &str) -> rusqlite::Result<i64> {
    connection.execute(
        "INSERT INTO account_lines (patron_id, debit_type, amount, outstanding, item_id,
                                    branch_id, note, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6, ?7, ?7)",
        params![
            fee.patron.0,
            fee.kind.code(),
            fee.amount.0,
            fee.item,
            fee.branch.map(|branch| branch.0),
            fee.note,
            at
        ],
    )?;
    let line = connection.last_insert_rowid();
    offset(connection, line, "CREATE", fee.amount.0, at)?;
    Ok(line)
}

/// The loan a debit is about.
pub(crate) struct OverdueLoan {
    /// `loans.id`.
    pub(crate) loan: i64,
    /// Who borrowed.
    pub(crate) patron: PatronId,
    /// The Item.
    pub(crate) item: i64,
    /// The branch the charge belongs to, when it is of one.
    pub(crate) branch: Option<BranchId>,
}

/// The loan's overdue fine after it was charged or brought to what it is worth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FineNow {
    /// Its amount.
    pub(crate) amount: Money,
    /// What is left of it to pay (account.md, item 9).
    pub(crate) owed: Money,
    /// What had been paid over that amount, now a credit of the patron (account.md, item 5a).
    pub(crate) overpaid: Option<Money>,
}

/// Charges the loan's overdue fine at `amount`, or brings its growing fine to it, and
/// returns what the fine is now.
///
/// Koha: `C4::Overdues::UpdateFine`, `Koha::Account::add_debit`,
/// `Koha::Account::Line::adjust`.
pub(crate) fn charge_overdue(
    connection: &Connection,
    loan: &OverdueLoan,
    amount: Money,
    max_fine: Option<Money>,
    at: &str,
) -> rusqlite::Result<Option<FineNow>> {
    let stands = |amount, owed| FineNow {
        amount,
        owed,
        overpaid: None,
    };
    let current = growing(connection, loan.loan)?;
    let owed_in_fines: i64 = connection.query_row(
        "SELECT coalesce(sum(outstanding), 0) FROM account_lines
         WHERE patron_id = ?1 AND debit_type = ?2",
        params![loan.patron.0, DebitType::Overdue.code()],
        |row| row.get(0),
    )?;
    let update = update_fine(
        amount,
        current.as_ref().map(|line| line.amount),
        Money(owed_in_fines),
        max_fine,
    );
    match (update, current) {
        (FineUpdate::Charge(amount), _) => {
            add_debit(
                connection,
                loan,
                DebitType::Overdue,
                Some(OverdueStatus::Unreturned),
                amount,
                at,
            )?;
            Ok(Some(stands(amount, amount)))
        }
        (FineUpdate::Adjust(after), Some(line)) => {
            let adjusted = adjust_fine(line.amount, line.outstanding, after);
            let overpaid =
                give_back_overpaid(connection, loan, (line.id, after, adjusted.over), at)?;
            connection.execute(
                "UPDATE account_lines SET amount = ?2, outstanding = ?3, updated_at = ?4
                 WHERE id = ?1",
                params![line.id, after.0, adjusted.outstanding.0, at],
            )?;
            let difference = after.0 - line.amount.0;
            let kind = if difference > 0 {
                "OVERDUE_INCREASE"
            } else {
                "OVERDUE_DECREASE"
            };
            offset(connection, line.id, kind, difference, at)?;
            Ok(Some(FineNow {
                amount: after,
                owed: adjusted.outstanding,
                overpaid,
            }))
        }
        (_, current) => Ok(current.map(|line| stands(line.amount, line.outstanding))),
    }
}

/// Posts what was paid of the fine `line` over its new amount, `after`, as a credit of the
/// patron, and returns it; `None` when nothing goes back (account.md, item 5a). Called while
/// the line has its old amount. A movement of zero ties the credit to the fine, as a refund's
/// does, so that a fine that goes down again does not give the same money back twice.
///
/// Koha: `Koha::Account::Line::adjust` (`OVERPAYMENT`).
fn give_back_overpaid(
    connection: &Connection,
    loan: &OverdueLoan,
    (line, after, over): (i64, Money, Money),
    at: &str,
) -> rusqlite::Result<Option<Money>> {
    if over.0 == 0 {
        return Ok(None);
    }
    let paid = reducible(connection, loan.patron, AccountLineId(line))?;
    let Some(back) = paid
        .map(|fine| fine.overpaid(after, over))
        .filter(|back| back.0 > 0)
    else {
        return Ok(None);
    };
    let about = CreditOn {
        debit: line,
        patron: loan.patron.0,
        item: loan.item,
        loan: Some(loan.loan),
        branch: loan.branch,
    };
    let credit = credit_debit(connection, &about, CreditType::Overpayment, (back, 0), at)?;
    crate::lost_credits::tie(connection, (credit, line), at)?;
    Ok(Some(back))
}

/// The loan that stops being late: its `loans.id`, who has it and the Item.
#[derive(Clone, Copy)]
pub(crate) struct LoanOfFine {
    /// `loans.id`.
    pub(crate) loan: i64,
    /// Who borrowed.
    pub(crate) patron: PatronId,
    /// The Item.
    pub(crate) item: i64,
}

impl From<&OverdueLoan> for LoanOfFine {
    fn from(about: &OverdueLoan) -> Self {
        Self {
            loan: about.loan,
            patron: about.patron,
            item: about.item,
        }
    }
}

/// The growing fine of the loan, if there is one, and any other still growing for the same patron
/// and Item. One of no loan, as the switch from Koha brings, is of this one when it has none of
/// its own.
pub(crate) fn growing_fines(
    connection: &Connection,
    of: LoanOfFine,
) -> rusqlite::Result<(Option<i64>, Vec<i64>)> {
    let lines = connection
        .prepare_cached(
            "SELECT id, loan_id IS NULL OR loan_id = ?5 FROM account_lines
             WHERE patron_id = ?1 AND item_id = ?2 AND debit_type = ?3 AND status = ?4
             ORDER BY CASE WHEN loan_id = ?5 THEN 0 WHEN loan_id IS NULL THEN 1 ELSE 2 END, id",
        )?
        .query_map(
            params![
                of.patron.0,
                of.item,
                DebitType::Overdue.code(),
                OverdueStatus::Unreturned.code(),
                of.loan
            ],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?
        .collect::<rusqlite::Result<Vec<(i64, bool)>>>()?;
    let own = lines.first().filter(|(_, own)| *own).map(|(line, _)| *line);
    let others = lines.iter().map(|(line, _)| *line);
    Ok((own, others.filter(|line| Some(*line) != own).collect()))
}

/// Stops the growing fine of the loan: it gets `status` (`RETURNED`, `RENEWED` or `LOST`), or is
/// gone when it was zero and nothing was paid on it. Any other still growing for the same patron
/// and Item is of a loan that ended before, and becomes `RETURNED`.
///
/// Koha: `C4::Circulation::_FixOverduesOnReturn` (without forgiving the fine), which takes the
/// line with the lowest number, whatever loan it is of (docs/known-deviations.md).
pub(crate) fn close_overdue(
    connection: &Connection,
    of: LoanOfFine,
    status: OverdueStatus,
    at: &str,
) -> rusqlite::Result<()> {
    let (own, others) = growing_fines(connection, of)?;
    if let Some(line) = own {
        stop_growing(connection, line, status, at)?;
    }
    for line in others {
        stop_growing(connection, line, OverdueStatus::Returned, at)?;
    }
    Ok(())
}

fn stop_growing(
    connection: &Connection,
    line: i64,
    status: OverdueStatus,
    at: &str,
) -> rusqlite::Result<()> {
    let worthless: bool = connection.query_row(
        "SELECT amount = 0 AND NOT EXISTS (SELECT 1 FROM account_offsets
                                           WHERE debit_id = ?1 AND credit_id IS NOT NULL)
         FROM account_lines WHERE id = ?1",
        [line],
        |row| row.get(0),
    )?;
    if worthless {
        connection.execute("DELETE FROM account_offsets WHERE debit_id = ?1", [line])?;
        connection.execute("DELETE FROM account_lines WHERE id = ?1", [line])?;
    } else {
        connection.execute(
            "UPDATE account_lines SET status = ?2, updated_at = ?3 WHERE id = ?1",
            params![line, status.code(), at],
        )?;
    }
    Ok(())
}

/// The patron's debits that still owe, oldest first: the given ids, or all of them.
/// `None` when an id is not one of them.
pub(crate) fn owing(
    connection: &Connection,
    patron: PatronId,
    only: &[AccountLineId],
) -> rusqlite::Result<Option<Vec<(i64, Money)>>> {
    let mut statement = connection.prepare_cached(
        "SELECT id, outstanding FROM account_lines
         WHERE patron_id = ?1 AND debit_type IS NOT NULL AND amount > 0 AND outstanding > 0
         ORDER BY created_at, id",
    )?;
    let all = statement
        .query_map([patron.0], |row| Ok((row.get(0)?, Money(row.get(1)?))))?
        .collect::<rusqlite::Result<Vec<(i64, Money)>>>()?;
    if only.is_empty() {
        return Ok(Some(all));
    }
    let chosen: Vec<(i64, Money)> = all
        .into_iter()
        .filter(|(id, _)| only.contains(&AccountLineId(*id)))
        .collect();
    let mut distinct = only.to_vec();
    distinct.sort_unstable();
    distinct.dedup();
    Ok((chosen.len() == distinct.len()).then_some(chosen))
}

/// Migration 249: the name of the form a credit came from, kept once (account.md, item 37).
/// Running it again changes nothing.
pub(crate) fn add_send_id(connection: &Connection) -> rusqlite::Result<()> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('account_lines') WHERE name = 'send_id')",
        [],
        |row| row.get(0),
    )?;
    if !present {
        connection.execute_batch("ALTER TABLE account_lines ADD COLUMN send_id TEXT")?;
    }
    connection.execute_batch(
        "CREATE UNIQUE INDEX IF NOT EXISTS account_lines_by_send
             ON account_lines (send_id) WHERE send_id IS NOT NULL",
    )
}

/// The refunds `a` handed to the patron, each with the payout `d` it paid whole
/// (account.md, item 46).
const PAYOUT_OF_REFUND: &str = "account_lines a
     JOIN account_offsets o ON o.credit_id = a.id AND o.kind = 'APPLY' AND o.amount = a.amount
     JOIN account_lines d ON d.id = o.debit_id AND d.debit_type = 'PAYOUT'
         AND d.amount = -a.amount AND a.credit_type = 'REFUND'";

/// What an earlier sending of the same form left on the account, if anything (account.md,
/// item 37): `kind` is the code of the line the form asks for now.
pub(crate) fn recorded(
    connection: &Connection,
    send: &SendId,
    (patron, kind, amount): (PatronId, &str, Money),
) -> rusqlite::Result<Option<AlreadyRecorded>> {
    connection
        .query_row(
            "SELECT id, patron_id, coalesce(credit_type, debit_type), abs(amount), created_at
             FROM account_lines WHERE send_id = ?1",
            [send.as_str()],
            |row| {
                let (whose, what): (i64, String) = (row.get(1)?, row.get(2)?);
                let kept = Money(row.get(3)?);
                let at: String = row.get(4)?;
                Ok(AlreadyRecorded {
                    line: AccountLineId(row.get(0)?),
                    amount: kept,
                    at: elzevir_domain::moment::stored(&at).map_err(|error| {
                        rusqlite::Error::FromSqlConversionFailure(4, Type::Text, Box::new(error))
                    })?,
                    same: whose == patron.0 && what == kind && kept == amount,
                })
            },
        )
        .optional()
}

/// What a credit did to the debits it was applied to.
pub(crate) struct Settled {
    /// What each debit took.
    pub(crate) applied: Vec<(i64, Money)>,
    /// What is left of the credit.
    pub(crate) left: Money,
    /// The Items whose loss it settled whole.
    pub(crate) items: Vec<ItemId>,
    /// The late loans it tried to renew.
    pub(crate) renewals: Vec<PaidRenewal>,
}

/// Applies `credit` to `debits`, in their order, with one `APPLY` movement each. The credit
/// and each debit are up to date before the loan of a fine paid whole is renewed, because
/// what the patron owes at that moment counts (renewal.md, item 6d).
///
/// Koha: `Koha::Account::Line::apply`.
pub(crate) fn settle(
    connection: &Connection,
    (credit, amount): (i64, Money),
    debits: &[(i64, Money)],
    (now, policy): (&Zoned, &CirculationPolicy),
) -> rusqlite::Result<Settled> {
    let at = now.to_string();
    let (applied, left) = apply_credit(amount, debits);
    let mut items = Vec::new();
    let mut renewals = Vec::new();
    for (debit, Money(cancelled)) in &applied {
        connection.execute(
            "UPDATE account_lines SET updated_at = ?4,
                    outstanding = outstanding + CASE id WHEN ?1 THEN -?3 ELSE ?3 END
             WHERE id IN (?1, ?2)",
            params![debit, credit, cancelled, at],
        )?;
        connection.execute(
            "INSERT INTO account_offsets (credit_id, debit_id, kind, amount, created_at)
             VALUES (?1, ?2, 'APPLY', ?3, ?4)",
            params![credit, debit, -cancelled, at],
        )?;
        items.extend(loss_settled(connection, (credit, *debit), (now, policy))?);
        renewals.extend(crate::renewals::renew_paid(
            connection,
            (credit, *debit),
            (now, policy),
        )?);
    }
    Ok(Settled {
        applied,
        left,
        items,
        renewals,
    })
}

/// A payment refused.
const fn refused_payment(refusal: PayRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Pay(refusal)))
}

/// The place of a line in a session of a cash register, or the refusal as this command says
/// it (docs/specs/circulation/cash-register.md, item 24).
pub(crate) fn placed(
    found: Result<Option<Place>, NoPlace>,
    refused: impl FnOnce(NoCashSession) -> CommandFailed<WriteRefusal>,
) -> Result<Option<Place>, CommandFailed<WriteRefusal>> {
    found.map_err(|error| match error {
        NoPlace::Refused(refusal) => refused(refusal),
        NoPlace::Storage(error) => error.into(),
    })
}

/// The name of the method the money was received in and whether it is cash; a method may be
/// `required` (account.md, item 54).
fn method_stated(
    connection: &Connection,
    request: &PaymentRequest,
    required: Resolved<bool>,
) -> Result<Option<(String, bool)>, CommandFailed<WriteRefusal>> {
    let refused = refused_payment;
    let storage = |error: rusqlite::Error| CommandFailed::from(StoreError::from(error));
    if let Some(terminal) = &request.terminal
        && request.kind == PaymentKind::Payment
    {
        let method = terminal.method();
        let is_cash =
            crate::patron_payment_methods::cash_of(connection, &method).map_err(storage)?;
        if required.value && is_cash.is_none() {
            return Err(refused(PayRefusal::UnknownMethod));
        }
        return Ok(Some((method, is_cash.unwrap_or(terminal.is_cash()))));
    }
    Ok(match request.method {
        None if required.value && request.kind == PaymentKind::Payment => {
            return Err(refused(PayRefusal::MethodRequired {
                origin: required.source,
                none_to_state: !crate::patron_payment_methods::any(connection).map_err(storage)?,
            }));
        }
        None => None,
        Some(_) if request.kind != PaymentKind::Payment => {
            return Err(refused(PayRefusal::NothingReceived));
        }
        Some(method) => Some(
            crate::patron_payment_methods::stated(connection, method)
                .map_err(storage)?
                .ok_or_else(|| refused(PayRefusal::UnknownMethod))?,
        ),
    })
}

/// The debits a payment pays first, once its amount is checked: at the desk no more than they
/// owe, and at a terminal any amount, or no more than the patron's balance (account.md,
/// items 11 and 56).
///
/// Koha: `members/paycollect.pl`; `C4::SIP::ILS::Transaction::FeePayment::pay`.
fn chosen_debits(
    connection: &Connection,
    request: &PaymentRequest,
) -> Result<Vec<(i64, Money)>, CommandFailed<WriteRefusal>> {
    let refused = refused_payment;
    let storage = |error: rusqlite::Error| CommandFailed::from(StoreError::from(error));
    let unknown = || refused(PayRefusal::UnknownLine);
    let Some(terminal) = &request.terminal else {
        let chosen = owing(connection, request.patron, &request.lines)
            .map_err(storage)?
            .ok_or_else(unknown)?;
        let due = Money(chosen.iter().map(|(_, owed)| owed.0).sum());
        check_payment(request.amount, due).map_err(|error| refused(error.into()))?;
        return Ok(chosen);
    };
    let due = if terminal.keeps_excess {
        request.amount
    } else {
        balance(connection, request.patron).map_err(storage)?
    };
    check_payment(request.amount, due).map_err(|error| refused(error.into()))?;
    let mut chosen = owing(connection, request.patron, &[])
        .map_err(storage)?
        .unwrap_or_default();
    if request.lines.is_empty() {
        return Ok(chosen);
    }
    // A charge paid meanwhile takes nothing, and the money goes on to the others.
    for line in &request.lines {
        let theirs = connection
            .query_row(
                "SELECT 1 FROM account_lines
                 WHERE id = ?1 AND patron_id = ?2 AND debit_type IS NOT NULL",
                params![line.0, request.patron.0],
                |_| Ok(()),
            )
            .optional()
            .map_err(storage)?;
        theirs.ok_or_else(unknown)?;
    }
    chosen.retain(|(id, _)| request.lines.contains(&AccountLineId(*id)));
    Ok(chosen)
}

/// What the patron owes less the credits waiting, negative when they have credit.
fn balance(connection: &Connection, patron: PatronId) -> rusqlite::Result<Money> {
    connection.query_row(
        "SELECT coalesce(sum(outstanding), 0) FROM account_lines WHERE patron_id = ?1",
        [patron.0],
        |row| Ok(Money(row.get(0)?)),
    )
}

/// Applies `circ.pay`: a credit for the amount, applied to the debits chosen and then to
/// any other debit, oldest first, while it lasts.
///
/// Koha: `Koha::Account::pay`, `Koha::Account::add_credit`, `Koha::Account::Line::apply`.
pub(crate) fn pay(
    connection: &Connection,
    request: &PaymentRequest,
    policy: &CirculationPolicy,
    demand: Demand,
) -> Applied {
    let asks = (policy.require_payment_method(), demand);
    receive_payment(connection, request, policy, asks)
}

/// [`pay`], with whether the payment must state its method and what it needs of a cash
/// register: one received at a desk without a server states none and needs nothing
/// (docs/specs/circulation/offline.md, item 20; cash-register.md, item 27).
pub(crate) fn receive_payment(
    connection: &Connection,
    request: &PaymentRequest,
    policy: &CirculationPolicy,
    (method_required, demand): (Resolved<bool>, Demand),
) -> Applied {
    let refused = refused_payment;
    let storage = |error: rusqlite::Error| CommandFailed::from(StoreError::from(error));
    if !exists(
        connection,
        "SELECT 1 FROM patrons WHERE id = ?1",
        request.patron.0,
    )? {
        return Err(refused(PayRefusal::UnknownPatron));
    }
    if let Some(send) = &request.send
        && let Some(recorded) = recorded(
            connection,
            send,
            (request.patron, request.kind.credit().code(), request.amount),
        )
        .map_err(storage)?
    {
        return Err(refused(PayRefusal::AlreadyRecorded(Box::new(recorded))));
    }
    if request.lines.len() > MAX_LINES_PER_PAYMENT {
        return Err(refused(PayRefusal::TooManyLines));
    }
    let method = method_stated(connection, request, method_required)?;
    let place = if request.kind == PaymentKind::Payment {
        let is_cash = method.as_ref().map(|(_, is_cash)| *is_cash);
        placed(
            session_lines::place(
                connection,
                (request.register, request.desk),
                is_cash,
                demand,
            ),
            |refusal| refused(refusal.into()),
        )?
    } else {
        None
    };
    let chosen = chosen_debits(connection, request)?;
    let at = request.at.to_string();
    connection
        .execute(
            "INSERT INTO account_lines (patron_id, credit_type, amount, outstanding, branch_id,
                                        created_at, updated_at, send_id, payment_method)
             VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?5, ?6, ?7)",
            params![
                request.patron.0,
                request.kind.credit().code(),
                -request.amount.0,
                request.desk.0,
                at,
                request.send.as_ref().map(SendId::as_str),
                method.map(|(name, _)| name)
            ],
        )
        .map_err(storage)?;
    let credit = connection.last_insert_rowid();
    connection
        .execute(
            "INSERT INTO account_offsets (credit_id, kind, amount, created_at)
             VALUES (?1, 'CREATE', ?2, ?3)",
            params![credit, -request.amount.0, at],
        )
        .map_err(storage)?;
    session_lines::keep(connection, credit, place).map_err(storage)?;
    crate::receipt_numbers::give(connection, credit).map_err(storage)?;
    let terms = (&request.at, policy);
    let mut settled =
        settle(connection, (credit, request.amount), &chosen, terms).map_err(storage)?;
    // Koha's `pay` goes on to every other debit with what is left.
    if settled.left.0 > 0 {
        let others = owing(connection, request.patron, &[])
            .map_err(storage)?
            .unwrap_or_default();
        let rest = settle(connection, (credit, settled.left), &others, terms).map_err(storage)?;
        settled.applied.extend(rest.applied);
        settled.items.extend(rest.items);
        settled.renewals.extend(rest.renewals);
    }
    crate::account_messages::queue_receipt(connection, request, &settled.applied, policy)
        .map_err(storage)?;
    Ok(WriteOutput::Circulation(CirculationOutput::Paid(Paid {
        credit: AccountLineId(credit),
        owed: owed(connection, request.patron).map_err(storage)?,
        items: settled.items,
        renewals: settled.renewals,
    })))
}

/// Applies `circ.manual_charge` and `circ.manual_credit`: one entry the staff post by hand,
/// whole and with its `CREATE` movement (account.md, items 38 and 40). When the library
/// chose so, the credits waiting pay what the patron owes right after.
///
/// Koha: `Koha::Account::add_debit` with `MANUAL`, `Koha::Account::add_credit` with `CREDIT`.
pub(crate) fn post_manual(
    connection: &Connection,
    entry: &ManualEntry,
    policy: &CirculationPolicy,
) -> Applied {
    let refused = |refusal: ManualEntryRefusal| {
        CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Manual(
            refusal,
        )))
    };
    let storage = |error: rusqlite::Error| CommandFailed::from(StoreError::from(error));
    let entry = entry.checked().map_err(refused)?;
    if !crate::patrons::on_file(connection, entry.patron).map_err(storage)? {
        return Err(refused(ManualEntryRefusal::UnknownPatron));
    }
    let (debit, credit, amount) = match entry.kind {
        ManualKind::Charge => (Some(DebitType::Manual.code()), None, entry.amount.0),
        ManualKind::Credit => (None, Some(CreditType::Credit.code()), -entry.amount.0),
    };
    let kind = debit.or(credit).unwrap_or_default();
    if let Some(recorded) =
        recorded(connection, &entry.send, (entry.patron, kind, entry.amount)).map_err(storage)?
    {
        return Err(refused(ManualEntryRefusal::AlreadyRecorded(Box::new(
            recorded,
        ))));
    }
    let item: Option<i64> = match &entry.barcode {
        None => None,
        Some(barcode) => Some(
            connection
                .query_row(
                    "SELECT id FROM items WHERE barcode = ?1",
                    [crate::policy::scanned_barcode(connection, barcode).map_err(storage)?],
                    |row| row.get(0),
                )
                .optional()
                .map_err(storage)?
                .ok_or_else(|| refused(ManualEntryRefusal::UnknownItem))?,
        ),
    };
    let at = entry.at.to_string();
    connection
        .execute(
            "INSERT INTO account_lines (patron_id, debit_type, credit_type, amount, outstanding,
                                        item_id, branch_id, note, created_at, updated_at,
                                        send_id)
             VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?6, ?7, ?8, ?8, ?9)",
            params![
                entry.patron.0,
                debit,
                credit,
                amount,
                item,
                entry.desk.0,
                entry.reason,
                at,
                entry.send.as_str()
            ],
        )
        .map_err(storage)?;
    let line = connection.last_insert_rowid();
    connection
        .execute(
            "INSERT INTO account_offsets (debit_id, credit_id, kind, amount, created_at)
             VALUES (?1, ?2, 'CREATE', ?3, ?4)",
            params![debit.map(|_| line), credit.map(|_| line), amount, at],
        )
        .map_err(storage)?;
    // Koha: `mancredit.pl` and `maninvoice.pl` with `AccountAutoReconcile`.
    let credits = if policy.auto_use_credits().value {
        reconcile(connection, entry.patron, (&entry.at, policy)).map_err(storage)?
    } else {
        None
    };
    Ok(WriteOutput::Circulation(CirculationOutput::ManualPosted(
        ManualPosted {
            line: AccountLineId(line),
            owed: owed(connection, entry.patron).map_err(storage)?,
            credits,
        },
    )))
}

/// Applies `circ.charge_request`: a manual charge, tied to the request of the patron it is
/// about (interlibrary-loan.md, items 81 and 82).
pub(crate) fn charge_request(
    connection: &Connection,
    charge: &RequestCharge,
    policy: &CirculationPolicy,
) -> Applied {
    let storage = |error: rusqlite::Error| CommandFailed::from(StoreError::from(error));
    let request = charge.request.map(|request| request.0);
    let theirs = connection
        .prepare_cached("SELECT 1 FROM interlibrary_requests WHERE id = ?1 AND patron_id = ?2")
        .and_then(|mut found| found.exists(params![request, charge.entry.patron.0]))
        .map_err(storage)?;
    if !theirs || charge.entry.kind != ManualKind::Charge {
        return Err(CommandFailed::Rejected(WriteRefusal::Circulation(
            CirculationRefusal::Manual(ManualEntryRefusal::NotTheirRequest),
        )));
    }
    let output = post_manual(connection, &charge.entry, policy)?;
    if let WriteOutput::Circulation(CirculationOutput::ManualPosted(posted)) = &output {
        connection
            .execute(
                "INSERT INTO interlibrary_charges (line_id, request_id) VALUES (?1, ?2)",
                params![posted.line.0, request],
            )
            .map_err(storage)?;
    }
    Ok(output)
}

/// Applies `circ.use_credits`: the credits waiting pay the debts, both oldest first
/// (account.md, item 40).
///
/// Koha: `Koha::Account::reconcile_balance`.
pub(crate) fn use_credits(
    connection: &Connection,
    request: &UseCredits,
    policy: &CirculationPolicy,
) -> Applied {
    let refused = |refusal: UseCreditsRefusal| {
        CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::UseCredits(
            refusal,
        )))
    };
    let storage = |error: rusqlite::Error| CommandFailed::from(StoreError::from(error));
    if !exists(
        connection,
        "SELECT 1 FROM patrons WHERE id = ?1",
        request.patron.0,
    )? {
        return Err(refused(UseCreditsRefusal::UnknownPatron));
    }
    let used = reconcile(connection, request.patron, (&request.at, policy))
        .map_err(storage)?
        .ok_or_else(|| refused(UseCreditsRefusal::NothingToUse))?;
    Ok(WriteOutput::Circulation(CirculationOutput::CreditsUsed(
        used,
    )))
}

/// Pays the patron's debts with the credits waiting, both oldest first; `None` when there is
/// no credit or no debt.
///
/// Koha: `Koha::Account::reconcile_balance`.
pub(crate) fn reconcile(
    connection: &Connection,
    patron: PatronId,
    terms: (&Zoned, &CirculationPolicy),
) -> rusqlite::Result<Option<CreditsUsed>> {
    let credits: Vec<(i64, Money)> = connection
        .prepare_cached(
            "SELECT id, -outstanding FROM account_lines
             WHERE patron_id = ?1 AND credit_type IS NOT NULL AND outstanding < 0
             ORDER BY created_at, id",
        )?
        .query_map([patron.0], |row| Ok((row.get(0)?, Money(row.get(1)?))))?
        .collect::<rusqlite::Result<_>>()?;
    let mut used = 0;
    let (mut lines, mut items) = (Vec::new(), Vec::new());
    let mut renewals = Vec::new();
    for (credit, waiting) in credits {
        let debts = owing(connection, patron, &[])?.unwrap_or_default();
        if debts.is_empty() {
            break;
        }
        let settled = settle(connection, (credit, waiting), &debts, terms)?;
        used += waiting.0 - settled.left.0;
        lines.push(AccountLineId(credit));
        lines.extend(
            settled
                .applied
                .iter()
                .map(|(debit, _)| AccountLineId(*debit)),
        );
        items.extend(settled.items);
        renewals.extend(settled.renewals);
    }
    if used == 0 {
        return Ok(None);
    }
    lines.sort_unstable();
    lines.dedup();
    Ok(Some(CreditsUsed {
        used: Money(used),
        lines,
        owed: owed(connection, patron)?,
        items,
        renewals,
    }))
}

/// The amount of the credit `request` may void, or why it may not (items 28 and 31).
fn voidable(
    connection: &Connection,
    request: &VoidRequest,
) -> Result<i64, CommandFailed<WriteRefusal>> {
    let refused = |refusal: VoidRefusal| {
        CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Void(refusal)))
    };
    let storage = |error: rusqlite::Error| CommandFailed::from(StoreError::from(error));
    if !exists(
        connection,
        "SELECT 1 FROM patrons WHERE id = ?1",
        request.patron.0,
    )? {
        return Err(refused(VoidRefusal::UnknownPatron));
    }
    if request
        .note
        .as_deref()
        .is_some_and(|note| note.chars().count() > MAX_VOID_NOTE_CHARS)
    {
        return Err(refused(VoidRefusal::NoteTooLong));
    }
    let line: Option<(Option<String>, Option<String>, i64)> = connection
        .query_row(
            "SELECT credit_type, status, amount FROM account_lines
             WHERE id = ?1 AND patron_id = ?2",
            params![request.line.0, request.patron.0],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(storage)?;
    match line {
        None => Err(refused(VoidRefusal::UnknownLine)),
        Some((None, _, _)) => Err(refused(VoidRefusal::NotACredit)),
        // A sale is given back, not voided (docs/specs/circulation/sales.md, item 19).
        Some((Some(credit), _, _)) if credit == CreditType::Purchase.code() => {
            Err(refused(VoidRefusal::NotACredit))
        }
        Some((Some(_), Some(status), _)) if status == "VOID" => {
            Err(refused(VoidRefusal::AlreadyVoid))
        }
        Some((Some(_), _, amount)) => Ok(amount),
    }
}

/// Applies `circ.void`: a `VOID` debit for the credit's amount, which the credit, now
/// `VOID`, pays whole; every debit the credit had paid owes that again
/// (docs/specs/circulation/account.md, items 28 to 33).
///
/// Koha: `Koha::Account::Line::void`.
pub(crate) fn void(connection: &Connection, request: &VoidRequest, demand: Demand) -> Applied {
    let storage = |error: rusqlite::Error| CommandFailed::from(StoreError::from(error));
    let credit_amount = voidable(connection, request)?;
    if request.no_money_left {
        return void_unpaid_refund(connection, request, credit_amount);
    }
    let place = placed(
        session_lines::place_of_void(
            connection,
            request.line.0,
            (request.register, request.desk),
            demand,
        ),
        |refusal| {
            CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Void(
                refusal.into(),
            )))
        },
    )?;
    let void = void_credit(
        connection,
        (request.line.0, request.patron.0, credit_amount),
        (Some(request.desk), request.note.as_deref()),
        &request.at.to_string(),
    )
    .map_err(storage)?;
    session_lines::keep(connection, void, place).map_err(storage)?;
    Ok(WriteOutput::Circulation(CirculationOutput::Voided(
        Voided {
            void: AccountLineId(void),
            amount: Money(-credit_amount),
            owed: owed(connection, request.patron).map_err(storage)?,
        },
    )))
}

/// Voids a refund that was to be handed to the patron and its payout, one against the other,
/// because no money left: the patron owes nothing of it, and the payout leaves the session of
/// the cash register (docs/specs/circulation/account.md, item 48a).
fn void_unpaid_refund(
    connection: &Connection,
    request: &VoidRequest,
    credit_amount: i64,
) -> Applied {
    let storage = |error: rusqlite::Error| CommandFailed::from(StoreError::from(error));
    let credit = request.line.0;
    let payout: Option<i64> = connection
        .query_row(
            &format!("SELECT d.id FROM {PAYOUT_OF_REFUND} WHERE a.id = ?1"),
            [credit],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?;
    let Some(payout) = payout else {
        return Err(CommandFailed::Rejected(WriteRefusal::Circulation(
            CirculationRefusal::Void(VoidRefusal::NotHanded),
        )));
    };
    let at = request.at.to_string();
    // The refund paid the payout whole, so neither has anything outstanding.
    connection
        .execute(
            "UPDATE account_lines SET status = 'VOID', updated_at = ?3 WHERE id IN (?1, ?2)",
            params![credit, payout, at],
        )
        .and_then(|_| {
            connection.execute(
                "INSERT INTO account_offsets (credit_id, debit_id, kind, amount, created_at)
                 VALUES (?1, ?2, 'VOID', 0, ?3)",
                params![credit, payout, at],
            )
        })
        .and_then(|_| session_lines::withdraw(connection, payout))
        .map_err(storage)?;
    Ok(WriteOutput::Circulation(CirculationOutput::Voided(
        Voided {
            void: AccountLineId(payout),
            amount: Money(-credit_amount),
            owed: owed(connection, request.patron).map_err(storage)?,
        },
    )))
}

/// Voids the credit `credit` of `patron`, whose line holds `credit_amount` (below zero), and
/// returns the `VOID` debit.
///
/// Koha: `Koha::Account::Line::void`.
pub(crate) fn void_credit(
    connection: &Connection,
    (credit, patron, credit_amount): (i64, i64, i64),
    (desk, note): (Option<BranchId>, Option<&str>),
    at: &str,
) -> rusqlite::Result<i64> {
    // What the credit paid, read before the void adds its own movements.
    let paid: Vec<(i64, i64)> = connection
        .prepare(
            "SELECT o.debit_id, o.amount FROM account_offsets o
             JOIN account_lines d ON d.id = o.debit_id
             WHERE o.credit_id = ?1 AND o.amount < 0 ORDER BY o.id",
        )?
        .query_map([credit], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let amount = -credit_amount;
    connection.execute(
        "INSERT INTO account_lines (patron_id, debit_type, amount, outstanding, branch_id,
                                    note, created_at, updated_at)
         VALUES (?1, ?2, ?3, 0, ?4, ?5, ?6, ?6)",
        params![
            patron,
            DebitType::Void.code(),
            amount,
            desk.map(|branch| branch.0),
            note,
            at
        ],
    )?;
    let void = connection.last_insert_rowid();
    offset(connection, void, "CREATE", amount, at)?;
    connection.execute(
        "UPDATE account_lines SET status = 'VOID', outstanding = 0, updated_at = ?2
         WHERE id = ?1",
        params![credit, at],
    )?;
    connection.execute(
        "INSERT INTO account_offsets (credit_id, debit_id, kind, amount, created_at)
         VALUES (?1, ?2, 'APPLY', ?3, ?4)",
        params![credit, void, -amount, at],
    )?;
    for (debit, applied) in paid {
        connection.execute(
            "UPDATE account_lines SET outstanding = outstanding + ?2, updated_at = ?3
             WHERE id = ?1",
            params![debit, -applied, at],
        )?;
        connection.execute(
            "INSERT INTO account_offsets (credit_id, debit_id, kind, amount, created_at)
             VALUES (?1, ?2, 'VOID', ?3, ?4)",
            params![credit, debit, -applied, at],
        )?;
    }
    Ok(void)
}

/// Anonymizing the patron takes the reasons of manual entries and the notes of voids out of
/// the audit log: these commands name the patron by id and carry no card number
/// (account.md, item 44).
pub(crate) fn scrub_history(connection: &Connection, patron: PatronId) -> rusqlite::Result<()> {
    connection.execute(
        "UPDATE audit_log SET command = CASE kind
             WHEN 'circ.void' THEN json_remove(command, '$.Circulation.VoidCredit.note')
             WHEN 'circ.discount' THEN json_set(command, '$.Circulation.ReduceCharge.reason', '')
             WHEN 'circ.refund' THEN json_set(command, '$.Circulation.ReduceCharge.reason', '')
             WHEN 'circ.charge_request'
                 THEN json_set(command, '$.Circulation.ChargeRequest.entry.reason', '')
             ELSE json_set(command, '$.Circulation.PostManual.reason', '')
             END
         WHERE kind IN ('circ.void', 'circ.manual_charge', 'circ.manual_credit', 'circ.discount',
                        'circ.refund', 'circ.charge_request')
           AND seq IN (SELECT audit_seq FROM audit_entities
                       WHERE entity_kind = ?2 AND entity_id = ?1)",
        params![patron.0, AuditEntity::Patron.number()],
    )?;
    Ok(())
}

/// The patron's account, newest first.
pub(crate) fn lines(
    connection: &Connection,
    patron: PatronId,
) -> rusqlite::Result<Vec<AccountLine>> {
    let mut statement = connection.prepare_cached(
        "SELECT a.id, a.debit_type, a.credit_type, a.created_at, a.amount, a.outstanding,
                coalesce(i.barcode, gone.barcode), a.status = 'VOID',
                CASE WHEN a.debit_type IN ('MANUAL', 'PAYOUT', 'PROCESSING')
                       OR a.credit_type IN ('CREDIT', 'DISCOUNT', 'REFUND') THEN a.note
                     WHEN a.debit_type = 'SALE' THEN
                         (SELECT s.quantity || ' × ' || s.name FROM sale_lines s
                          WHERE s.line_id = a.id) END,
                a.payment_method, a.receipt_number
         FROM account_lines a LEFT JOIN items i ON i.id = a.item_id
         LEFT JOIN deleted_items gone ON gone.id = a.item_id
         WHERE a.patron_id = ?1
         ORDER BY a.created_at DESC, a.id DESC",
    )?;
    let rows = statement.query_map([patron.0], |row| {
        let debit: Option<String> = row.get(1)?;
        let credit: Option<String> = row.get(2)?;
        let created: String = row.get(3)?;
        Ok((
            row.get::<_, i64>(0)?,
            debit,
            credit,
            created,
            (row.get::<_, i64>(4)?, row.get::<_, i64>(5)?),
            (row.get::<_, Option<String>>(6)?, row.get(8)?, row.get(9)?),
            row.get::<_, Option<String>>(10)?,
            row.get::<_, Option<bool>>(7)?.unwrap_or(false),
        ))
    })?;
    let mut lines = Vec::new();
    for row in rows {
        let (
            id,
            debit,
            credit,
            created,
            (amount, outstanding),
            (barcode, reason, method),
            receipt_number,
            void,
        ) = row?;
        let kind = match (debit.as_deref(), credit.as_deref()) {
            (Some(code), _) => DebitType::from_code(code).map(LineKind::Debit),
            (None, Some(code)) => CreditType::from_code(code).map(LineKind::Credit),
            (None, None) => None,
        };
        // A line of a type this version does not know is left out rather than misnamed.
        let Some(kind) = kind else { continue };
        let day = elzevir_domain::moment::stored(&created)
            .map_err(|error| {
                rusqlite::Error::FromSqlConversionFailure(3, Type::Text, error.into())
            })?
            .date();
        lines.push(AccountLine {
            id: AccountLineId(id),
            kind,
            day,
            amount: Money(amount),
            outstanding: Money(outstanding),
            barcode,
            reason,
            method,
            receipt_number,
            refundable: Money(0),
            given_back: Money(0),
            discountable: match kind {
                LineKind::Credit(_) | LineKind::Debit(DebitType::Payout | DebitType::Void) => {
                    Money(0)
                }
                LineKind::Debit(_) => Money(outstanding),
            },
            void,
            handed: false,
        });
    }
    crate::account_reductions::mark_refundable(connection, patron, &mut lines)?;
    crate::account_reductions::mark_given_back(connection, patron, &mut lines)?;
    mark_handed(connection, patron, &mut lines)?;
    Ok(lines)
}

/// Writes in each refund of the account whether it was handed to the patron (item 48a).
fn mark_handed(
    connection: &Connection,
    patron: PatronId,
    lines: &mut [AccountLine],
) -> rusqlite::Result<()> {
    let is_refund = |line: &AccountLine| line.kind == LineKind::Credit(CreditType::Refund);
    if !lines.iter().any(is_refund) {
        return Ok(());
    }
    let handed: Vec<i64> = connection
        .prepare_cached(&format!(
            "SELECT a.id FROM {PAYOUT_OF_REFUND} WHERE a.patron_id = ?1"
        ))?
        .query_map([patron.0], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for line in lines {
        line.handed = handed.contains(&line.id.0);
    }
    Ok(())
}
