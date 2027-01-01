// SPDX-License-Identifier: GPL-3.0-or-later
//! `circ.renew`: renewing a loan (docs/specs/circulation/renewal.md).

use elzevir_app::accounts::PaidRenewal;
use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::loans::{
    MovementKind, RenewRefusal, RenewRequest, RenewalChannel, Renewed, checked_barcode,
};
use elzevir_app::patrons::{PatronOutput, PatronRefusal};
use elzevir_app::tasks::{Task, Unread};
use elzevir_domain::account::{CreditType, DebitType, OverdueStatus};
use elzevir_domain::auto_renewal::{AutoRenewal, AutoRenewalRefusal, RunResult, auto_renewal};
use elzevir_domain::calendar::Calendar;
use elzevir_domain::catalog::{BranchId, ItemId, Money, PolicyId};
use elzevir_domain::checkout::loan_rule;
use elzevir_domain::circulation::{RenewalBase, chosen_due, renewal_due};
use elzevir_domain::circulation_rules::{CirculationRule, RuleScopeKey};
use elzevir_domain::expired_patron::OwnAction;
use elzevir_domain::hold::HoldItem;
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use elzevir_domain::patron_activity::Activity;
use elzevir_domain::policy::CirculationPolicy;
use elzevir_domain::renewal::{
    RenewalFacts, RenewalRefusal, RenewalSettings, can_renew, can_renew_by_exception,
};
use elzevir_domain::rental_fee::RentalFees;
use elzevir_domain::repeated_reading::repeats;
use elzevir_domain::rule_branch::LoanPlaces;
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, params};

use crate::accounts::owed_for_loans;
use crate::accounts::{FineNow, LoanOfFine, close_overdue};
use crate::calendar::{read_calendar, read_hours};
use crate::circulation_rules::read_rules;
use crate::course_rules::current_policy;
use crate::desk_notices::{DeskItem, DeskNotice, queue_desk_notice};
use crate::hold_requests::other_set_aside;
use crate::holds::{hold_for_checkout, other_copies_fill_queue};
use crate::left_unread::LeftUnread;
use crate::loan_renewals::Counted;
use crate::loans::{USE_DAYS_MODE, find_patron};
use crate::notices::first_run_today;
use crate::overdue_fines::{FineMoment, LateLoan, update_overdue_fine};
use crate::rental_fees::LentBy;
use crate::restrictions::restricted;
use crate::{CommandFailed, StoreError};

type Applied = Result<WriteOutput, CommandFailed<WriteRefusal>>;

/// How the method of a payment made at a terminal begins (`AtTerminal::method`).
const TERMINAL_METHOD: &str = "SIP";

fn refused(refusal: RenewRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Renew(
        refusal,
    )))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// The moment kept as `text`, read from `column`.
pub(crate) fn zoned(text: &str, column: usize) -> rusqlite::Result<Zoned> {
    elzevir_domain::moment::stored(text).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Text, error.into())
    })
}

/// An open loan, as a renewal reads it.
pub(crate) struct Loan {
    pub(crate) id: i64,
    issued_at: Zoned,
    /// The Item's replacement price, in cents.
    replacement_price: Option<i64>,
    /// Whether it renews itself: marked for it, by a patron who has automatic renewal on.
    automatic: bool,
    pub(crate) patron: PatronId,
    pub(crate) due: Zoned,
    renewals: u32,
    pub(crate) on_site: bool,
    policy: PolicyId,
    pub(crate) item: ItemId,
    instance: i64,
    places: LoanPlaces,
}

impl Loan {
    /// The branch whose rules and calendar renew the loan at `desk`; `None` is a job of the
    /// server (docs/specs/circulation/branch-rules.md, item 3).
    pub(crate) const fn rules_branch(
        &self,
        desk: Option<BranchId>,
        policy: &CirculationPolicy,
    ) -> BranchId {
        policy.loan_branches().now(&self.places.at(desk))
    }

    /// The rules that renew the loan of a patron of `category` at `desk`.
    pub(crate) const fn rules_at(
        &self,
        category: PatronCategoryId,
        desk: Option<BranchId>,
        policy: &CirculationPolicy,
    ) -> RuleScopeKey {
        RuleScopeKey {
            branch: Some(self.rules_branch(desk, policy)),
            category: Some(category),
            policy: Some(self.policy),
        }
    }
}

/// The loan of the Item with `barcode`, or why there is none.
fn find_loan(
    connection: &Connection,
    barcode: &str,
    today: Date,
) -> rusqlite::Result<Result<Loan, RenewRefusal>> {
    let Some(item) = connection
        .query_row(
            "SELECT id FROM items WHERE barcode = ?1",
            [crate::policy::scanned_barcode(connection, barcode)?],
            |row| row.get::<_, i64>(0),
        )
        .optional()?
    else {
        return Ok(Err(RenewRefusal::UnknownBarcode));
    };
    Ok(loan_of_item(connection, item, today)?.ok_or(RenewRefusal::NotOnLoan))
}

/// The loan of the Item, if it is on loan, with the policy it is lent by on `today`.
pub(crate) fn loan_of_item(
    connection: &Connection,
    item: i64,
    today: Date,
) -> rusqlite::Result<Option<Loan>> {
    connection
        .query_row(
            "SELECT l.id, l.patron_id, l.due, l.renewals, l.on_site, i.policy_id, i.id,
                    i.instance_id, l.issued_at, l.auto_renew = 1 AND p.auto_renew = 1,
                    i.replacement_price_cents,
                    i.home_branch, i.holding_branch, p.branch_id, l.branch_id
             FROM loans l JOIN items i ON i.id = l.item_id
                          JOIN patrons p ON p.id = l.patron_id WHERE l.item_id = ?1",
            [item],
            |row| {
                Ok(Loan {
                    id: row.get(0)?,
                    patron: PatronId(row.get(1)?),
                    due: zoned(&row.get::<_, String>(2)?, 2)?,
                    renewals: row.get(3)?,
                    on_site: row.get(4)?,
                    policy: current_policy(connection, ItemId(item), PolicyId(row.get(5)?), today)?,
                    item: ItemId(row.get(6)?),
                    instance: row.get(7)?,
                    issued_at: zoned(&row.get::<_, String>(8)?, 8)?,
                    automatic: row.get(9)?,
                    replacement_price: row.get(10)?,
                    places: crate::loan_branch::places(row, 11)?,
                })
            },
        )
        .optional()
}

/// Whether another loan of the patron was due before `now`.
fn other_overdue(connection: &Connection, loan: &Loan, now: &Zoned) -> rusqlite::Result<bool> {
    let mut statement =
        connection.prepare_cached("SELECT due FROM loans WHERE patron_id = ?1 AND id <> ?2")?;
    let dues = statement.query_map(params![loan.patron.0, loan.id], |row| {
        zoned(&row.get::<_, String>(0)?, 0)
    })?;
    for due in dues {
        if &due? < now {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The patron's balance: debits less unused credits (`FineNoRenewalsIncludeCredits`).
pub(crate) fn balance(connection: &Connection, patron: PatronId) -> rusqlite::Result<Money> {
    connection
        .query_row(
            "SELECT coalesce(sum(outstanding), 0) FROM account_lines WHERE patron_id = ?1",
            [patron.0],
            |row| row.get(0),
        )
        .map(Money)
}

/// Whether the patron's enrolment ended before `today`.
pub(crate) fn expired(
    connection: &Connection,
    patron: PatronId,
    today: Date,
) -> rusqlite::Result<bool> {
    connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM patrons WHERE id = ?1 AND expires < ?2)",
        params![patron.0, today.to_string()],
        |row| row.get(0),
    )
}

/// Whether someone waits for the Item: a hold on this Item, or a hold it would fill.
///
/// A suspended hold does not count (Koha: `current_holds` asks for `suspend = 0`).
///
/// Koha: `Koha::Item::current_holds` and `C4::Reserves::CheckReserves` in
/// `CanBookBeRenewed`, with `AllowRenewalIfOtherItemsAvailable` and
/// `FutureHoldsBlockRenewals` as resolved.
fn on_hold(
    connection: &Connection,
    rules: &[CirculationRule],
    loan: &Loan,
    (now, policy): (&Zoned, &CirculationPolicy),
) -> rusqlite::Result<bool> {
    let on_item: bool = connection.query_row(
        concat!(
            "SELECT EXISTS (SELECT 1 FROM holds h
                 WHERE h.item_id = ?1 AND h.found IS NULL AND h.suspended = 0
                   AND (h.starts_on IS NULL OR h.starts_on <= ?2) AND NOT ",
            other_set_aside!(),
            ")"
        ),
        params![
            loan.item.0,
            policy.renewal_holds_until(now.date()).to_string()
        ],
        |row| row.get(0),
    )?;
    if on_item {
        return Ok(true);
    }
    let item = HoldItem {
        id: loan.item,
        home: loan.places.item.home,
        holding: loan.places.item.holding,
        policy: loan.policy,
    };
    if hold_for_checkout(
        connection,
        rules,
        &item,
        loan.instance,
        (now.date(), policy),
    )?
    .is_none()
    {
        return Ok(false);
    }
    Ok(!(policy.renew_when_copies_fill_holds().value
        && other_copies_fill_queue(connection, rules, (loan.item, loan.instance), (now, policy))?))
}

/// The patron's loans that a hold of someone else stops from being renewed at `now`, by the check
/// of the renewal itself. An on-site loan is never renewed, so no hold is read for it.
pub(crate) fn held_by_others(
    connection: &Connection,
    rules: &[CirculationRule],
    patron: PatronId,
    (now, policy): (&Zoned, &CirculationPolicy),
) -> rusqlite::Result<Vec<ItemId>> {
    let items = connection
        .prepare_cached("SELECT item_id FROM loans WHERE patron_id = ?1 AND on_site = 0")?
        .query_map([patron.0], |row| row.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut held = Vec::new();
    for item in items {
        if let Some(loan) = loan_of_item(connection, item, now.date())?
            && on_hold(connection, rules, &loan, (now, policy))?
        {
            held.push(ItemId(item));
        }
    }
    Ok(held)
}

/// What the renewal check reads of the loan at `now`, by the rules at `at`.
fn facts<'a>(
    connection: &Connection,
    rules: &'a [CirculationRule],
    loan: &Loan,
    at: RuleScopeKey,
    (now, policy): (&Zoned, &CirculationPolicy),
) -> rusqlite::Result<RenewalFacts<'a>> {
    Ok(RenewalFacts {
        rules,
        at,
        due: loan.due.clone(),
        renewals: loan.renewals,
        on_site: loan.on_site,
        restricted: restricted(connection, loan.patron, now.date())?.is_some(),
        other_overdue: other_overdue(connection, loan, now)?,
        expired: expired(connection, loan.patron, now.date())?,
        automatic: loan.automatic.then(|| loan.issued_at.clone()),
        balance: policy.renewal().debt(
            balance(connection, loan.patron)?,
            owed_for_loans(connection, loan.patron, policy.debts_not_counted().value)?,
        ),
        on_hold: on_hold(connection, rules, loan, (now, policy))?,
        recalled: crate::recalls::recalled(connection, loan.id)?,
        left_out: crate::no_renewal::stops(connection, loan.item, now.date())?,
        wanted_back: crate::interlibrary::wanted_back(connection, loan.item, now)?,
        now: now.clone(),
    })
}

/// Whether the loan may be renewed at `now`, by the rules at `at`.
fn check(
    connection: &Connection,
    rules: &[CirculationRule],
    loan: &Loan,
    at: RuleScopeKey,
    now: &Zoned,
    (override_limit, policy): (bool, &CirculationPolicy),
) -> rusqlite::Result<Result<(), RenewalRefusal>> {
    Ok(can_renew(
        &facts(connection, rules, loan, at, (now, policy))?,
        &policy.renewal(),
        override_limit,
    ))
}

/// The override and the exception are the desk exception permission's: the server refuses
/// them from an account without it, and checks the exception's reason
/// (desk-exceptions.md, item 17). The command line and the periodic run act without an
/// account and keep access.
fn check_exception(
    connection: &Connection,
    request: &RenewRequest,
    actor: Option<i64>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    if !request.override_limit && request.exception.is_none() {
        return Ok(());
    }
    if !crate::desk_exceptions::allowed(
        connection,
        (actor, request.desk),
        request.exception.as_ref(),
    )? {
        return Err(refused(RenewRefusal::ExceptionNotPermitted));
    }
    let Some(exception) = &request.exception else {
        return Ok(());
    };
    let offered = crate::desk_exceptions::all(connection).map_err(storage)?;
    exception
        .check(&offered)
        .map_err(|refusal| refused(RenewRefusal::ExceptionReason(refusal)))
}

/// Whether the loan of the Item may be renewed at `now`, as the staff desk asks it
/// `desk` (without overriding the limit), writing nothing; `None` when the Item is not on loan
/// or its patron is gone (koha-parity.md, item 7).
///
/// Koha: `C4::Circulation::CanBookBeRenewed`.
pub(crate) fn staff_renewal(
    connection: &Connection,
    rules: &[CirculationRule],
    (item, desk): (i64, Option<BranchId>),
    (now, policy): (&Zoned, &CirculationPolicy),
) -> rusqlite::Result<Option<Result<(), RenewalRefusal>>> {
    let Some(loan) = loan_of_item(connection, item, now.date())? else {
        return Ok(None);
    };
    let Some((category, _)) = find_patron(connection, loan.patron)? else {
        return Ok(None);
    };
    let at = loan.rules_at(category, desk, policy);
    check(connection, rules, &loan, at, now, (false, policy)).map(Some)
}

/// Whether renewing the loan of the Item at `desk` gives it more time, once nothing else stops
/// it, writing nothing; `None` as in [`staff_renewal`].
pub(crate) fn desk_renewal(
    connection: &Connection,
    rules: &[CirculationRule],
    (item, desk): (i64, Option<BranchId>),
    (now, policy): (&Zoned, &CirculationPolicy),
) -> rusqlite::Result<Option<Result<(), RenewRefusal>>> {
    match staff_renewal(connection, rules, (item, desk), (now, policy))? {
        Some(Ok(())) => {}
        Some(Err(refusal)) => return Ok(Some(Err(RenewRefusal::Refused(refusal)))),
        None => return Ok(None),
    }
    let Some(loan) = loan_of_item(connection, item, now.date())? else {
        return Ok(None);
    };
    let Some((category, expires)) = find_patron(connection, loan.patron)? else {
        return Ok(None);
    };
    let calendar = read_calendar(connection, loan.rules_branch(desk, policy).0)?;
    let at = loan.rules_at(category, desk, policy);
    let by = (rules, at, (&calendar, desk), expires);
    let until = Until::Period(policy.renewal_base().value);
    let due = renewed_due(connection, &loan, by, now, (until, policy))?.map(|(_, due)| due);
    Ok(Some(due.map(|_| ())))
}

/// Refuses a reading that repeats a renewal the staff made minutes ago, so that the loan takes
/// neither another period nor another fee (docs/specs/catalog/barcode-scan.md, item 30). One the
/// patron made, or the automatic run, is not the reading made twice.
fn not_again(
    connection: &Connection,
    loan: &Loan,
    now: &Zoned,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let last = connection
        .query_row(
            "SELECT r.renewed_at FROM loans l
             JOIN loan_renewals r ON r.loan_id = l.id AND r.renewed_at = l.renewed_at
             WHERE l.id = ?1 AND r.channel = ?2",
            params![loan.id, RenewalChannel::Staff.code()],
            |row| zoned(&row.get::<_, String>(0)?, 0),
        )
        .optional()
        .map_err(storage)?;
    match last.filter(|at| repeats(at, now)) {
        Some(at) => Err(refused(RenewRefusal::MomentsAgo {
            at: at.datetime(),
            due: Box::new(loan.due.clone()),
        })),
        None => Ok(()),
    }
}

/// Applies `circ.renew` inside the writer's transaction. The rules and the calendar are
/// those of the branch that supplies them, the patron's category and the Item's policy;
/// the new period starts at the due date or at the renewal, as the policy says
/// (`ManualRenewalPeriodBase`).
///
/// `settings` are those of the policy, save where a station looks past the debt.
///
/// Koha: `C4::Circulation::CanBookBeRenewed` and `C4::Circulation::AddRenewal`.
pub(crate) fn renew(
    connection: &Connection,
    (request, actor): (&RenewRequest, Option<i64>),
    (policy, settings): (&CirculationPolicy, &RenewalSettings),
) -> Applied {
    check_exception(connection, request, actor)?;
    let until = until(connection, (request, actor), policy)?;
    let barcode =
        checked_barcode(&request.barcode).ok_or_else(|| refused(RenewRefusal::UnknownBarcode))?;
    let loan = find_loan(connection, barcode, request.at.date())
        .map_err(storage)?
        .map_err(refused)?;
    if request.at_desk {
        not_again(connection, &loan, &request.at)?;
    }
    let shown = request.as_shown.as_ref();
    if shown.is_some_and(|shown| shown.loan != loan.id || shown.before != loan.due) {
        return Err(refused(RenewRefusal::Changed));
    }
    if let Some(patron) = request.by_patron {
        // Someone else's loan is answered as no loan, so the OPAC tells nothing about it.
        if loan.patron != patron {
            return Err(refused(RenewRefusal::NotOnLoan));
        }
        if restricted(connection, patron, request.at.date())
            .map_err(storage)?
            .is_some()
        {
            return Err(refused(RenewRefusal::Restricted));
        }
    }
    let (category, expires) = find_patron(connection, loan.patron)
        .map_err(storage)?
        .ok_or_else(|| refused(RenewRefusal::NotOnLoan))?;
    let own = policy.expired_patron_may_not().value;
    if request.by_patron.is_some() && own.contains(OwnAction::Renew) && expires < request.at.date()
    {
        return Err(refused(RenewRefusal::Expired { on: expires }));
    }
    let rules = read_rules(connection).map_err(storage)?;
    // In the OPAC the session of a patron is at the patron's own branch.
    let desk = match request.by_patron {
        Some(_) => Some(loan.places.patron),
        None => request.desk,
    };
    let at = loan.rules_at(category, desk, policy);
    let read = facts(connection, &rules, &loan, at, (&request.at, policy)).map_err(storage)?;
    // The exception passes the rows the library opened, and every other reason still refuses
    // (desk-exceptions.md, items 17 and 46).
    let decided = if request.exception.is_some() && !request.override_limit {
        can_renew_by_exception(&read, settings)
    } else {
        can_renew(&read, settings, request.override_limit)
    };
    decided.map_err(|refusal| refused(RenewRefusal::Refused(refusal)))?;
    let applied = apply(
        connection,
        &rules,
        &loan,
        (at, expires, desk),
        &request.at,
        (until, policy),
    )
    .map_err(storage)?
    .map_err(refused)?;
    // The writer takes a refused command back, this renewal with it.
    if shown
        .is_some_and(|shown| shown.after != applied.due.date() || shown.fine != applied.charged())
    {
        return Err(refused(RenewRefusal::Changed));
    }
    let from = request.desk.unwrap_or(loan.places.item.holding);
    let who = crate::loan_renewals::channel(request);
    let counted = match request.by_patron {
        Some(_) => {
            let places = &loan.places;
            crate::loan_renewals::by_patron(connection, places, request.through_api, policy)
                .map_err(storage)?
        }
        None => Counted::at(from),
    };
    note(connection, (&loan, counted), &request.at, who).map_err(storage)?;
    let (used, when) = (
        (MovementKind::Renewal, loan.item.0, from.0),
        request.at.to_string(),
    );
    crate::desk_exceptions::note(connection, request.exception.as_ref(), used, &when, actor)
        .map_err(storage)?;
    tell(connection, (&loan, from), &applied.due, &request.at, policy).map_err(storage)?;
    Ok(WriteOutput::Circulation(CirculationOutput::Renewed(
        applied.of(loan.patron),
    )))
}

/// Keeps the renewal as a row of its own (item 6c).
fn note(
    connection: &Connection,
    (loan, counted): (&Loan, Counted),
    at: &Zoned,
    channel: RenewalChannel,
) -> rusqlite::Result<()> {
    let made = (loan.id, loan.item.0, counted);
    crate::loan_renewals::note(connection, made, &at.to_string(), channel)
}

/// Queues the notice of a renewal, from the branch it was made at, when the library sends it
/// (docs/specs/circulation/renewal-and-hold-placed-notices.md, item 2).
///
/// Koha: `C4::Circulation::AddRenewal` with `RenewalSendNotice`.
fn tell(
    connection: &Connection,
    (loan, from): (&Loan, BranchId),
    due: &Zoned,
    at: &Zoned,
    policy: &CirculationPolicy,
) -> rusqlite::Result<()> {
    if !policy.renewal_notice().value {
        return Ok(());
    }
    let due = due.to_string();
    let renewed = DeskItem {
        item: loan.item.0,
        due: Some(&due),
    };
    queue_desk_notice(
        connection,
        DeskNotice::Renewal,
        loan.patron,
        from,
        &renewed,
        at,
    )
    .map(drop)
}

/// Renews the late loan whose growing fine the credit has just paid whole, when the library
/// wants it, as the desk would without going past any refusal; what happened, or `None` when
/// there is nothing to renew (docs/specs/circulation/renewal.md, item 6d). `paid` names the
/// credit and the debit.
///
/// Koha: `Koha::Account::Line::is_renewable` and `renew_item`, in `apply`.
pub(crate) fn renew_paid(
    connection: &Connection,
    paid: (i64, i64),
    (now, policy): (&Zoned, &CirculationPolicy),
) -> rusqlite::Result<Option<PaidRenewal>> {
    if !policy.renew_when_fine_is_paid().value {
        return Ok(None);
    }
    let item = connection
        .query_row(
            "SELECT i.id, i.barcode, n.title, c.branch_id, coalesce(c.payment_method, '')
             FROM account_lines a JOIN account_lines c ON c.id = ?1
                                  JOIN loans l ON l.item_id = a.item_id
                                              AND l.patron_id = a.patron_id
                                              AND (a.loan_id = l.id OR a.loan_id IS NULL
                                                   AND NOT EXISTS (
                                                       SELECT 1 FROM account_lines own
                                                       WHERE own.loan_id = l.id
                                                         AND own.debit_type = ?3
                                                         AND own.status = ?4))
                                  JOIN items i ON i.id = a.item_id
                                  JOIN instances n ON n.id = i.instance_id
             WHERE a.id = ?2 AND a.outstanding = 0 AND a.debit_type = ?3 AND a.status = ?4
                   AND c.credit_type <> ?5",
            params![
                paid.0,
                paid.1,
                DebitType::Overdue.code(),
                OverdueStatus::Unreturned.code(),
                CreditType::Forgiven.code()
            ],
            |row| {
                Ok((
                    ItemId(row.get(0)?),
                    row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    row.get(2)?,
                    row.get::<_, Option<i64>>(3)?.map(BranchId),
                    row.get::<_, String>(4)?,
                ))
            },
        )
        .optional()?;
    let Some((item, barcode, title, desk, method)) = item else {
        return Ok(None);
    };
    let Some(loan) = loan_of_item(connection, item.0, now.date())? else {
        return Ok(None);
    };
    let Some((category, expires)) = find_patron(connection, loan.patron)? else {
        return Ok(None);
    };
    let rules = read_rules(connection)?;
    let at = loan.rules_at(category, desk, policy);
    let checked = check(connection, &rules, &loan, at, now, (false, policy))?;
    let outcome = if let Err(refusal) = checked {
        Err(RenewRefusal::Refused(refusal))
    } else {
        let base = Until::Period(policy.renewal_base().value);
        let whose = (at, expires, desk);
        let renewed = apply(connection, &rules, &loan, whose, now, (base, policy))?;
        if let Ok(period) = &renewed {
            // Kept and told as any other renewal (items 6c and 6d).
            let from = desk.unwrap_or(loan.places.item.holding);
            let channel = if method.starts_with(TERMINAL_METHOD) {
                RenewalChannel::SelfCheck
            } else {
                RenewalChannel::Staff
            };
            note(connection, (&loan, Counted::at(from)), now, channel)?;
            tell(connection, (&loan, from), &period.due, now, policy)?;
        }
        renewed.map(|period| period.of(loan.patron))
    };
    Ok(Some(PaidRenewal {
        item,
        barcode,
        title,
        outcome,
    }))
}

/// What a renewal gave the loan.
struct NewPeriod {
    due: Zoned,
    renewals: u32,
    /// The fine of the period that ended, when it was late.
    fine: Option<FineNow>,
    /// The fees of the new period.
    rental: RentalFees,
}

impl NewPeriod {
    /// The fine of the period that ended, when it is worth something.
    fn charged(&self) -> Option<Money> {
        self.fine.map(|fine| fine.amount).filter(|fine| fine.0 > 0)
    }

    /// The renewal, as the command answers it for the loan of `patron`.
    fn of(self, patron: PatronId) -> Renewed {
        Renewed {
            patron,
            fine: self.charged(),
            fine_owed: self.fine.map_or(Money(0), |fine| fine.owed),
            due: self.due,
            renewals: self.renewals,
            overpaid: self.fine.and_then(|fine| fine.overpaid),
            rental: self.rental,
        }
    }
}

/// What renewing each loan of the patron would cost at `now`, for the ones that cost
/// something and still have a renewal by the rules: at the desk's branch, or the patron's
/// own in the portal (docs/specs/circulation/rental-fees.md, item 10).
pub(crate) fn fees(
    connection: &Connection,
    rules: &[CirculationRule],
    (patron, desk): (PatronId, Option<BranchId>),
    (now, policy): (&Zoned, &CirculationPolicy),
) -> rusqlite::Result<Vec<(ItemId, Money)>> {
    if !crate::rental_fees::any(rules) {
        return Ok(Vec::new());
    }
    let Some((category, expires)) = find_patron(connection, patron)? else {
        return Ok(Vec::new());
    };
    let desk = match desk {
        Some(desk) => desk,
        None => crate::loan_branch::of_patron(connection, patron)?,
    };
    let desk = Some(desk);
    let items = connection
        .prepare_cached("SELECT item_id FROM loans WHERE patron_id = ?1 AND on_site = 0")?
        .query_map([patron.0], |row| row.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut fees = Vec::new();
    for item in items {
        let Some(loan) = loan_of_item(connection, item, now.date())? else {
            continue;
        };
        let at = loan.rules_at(category, desk, policy);
        let calendar = read_calendar(connection, loan.rules_branch(desk, policy).0)?;
        let until = Until::Period(policy.renewal_base().value);
        let by = (rules, at, (&calendar, desk), expires);
        let Ok((from, due)) = renewed_due(connection, &loan, by, now, (until, policy))? else {
            continue;
        };
        let lent = LentBy {
            rules,
            at,
            desk,
            calendar: &calendar,
        };
        if let Some(fee) = lent.fees((&from, &due), policy).total() {
            fees.push((loan.item, fee));
        }
    }
    Ok(fees)
}

/// `due`, or the end of the day the partner library the Item is of wants it back, when that is
/// sooner (docs/specs/circulation/interlibrary-loan.md, item 36). Koha renews past it.
fn no_later(
    connection: &Connection,
    loan: &Loan,
    due: Zoned,
    now: &Zoned,
) -> rusqlite::Result<Zoned> {
    let wanted = crate::interlibrary::wanted_back(connection, loan.item, now)?;
    Ok(match wanted {
        Some(wanted) => due.min(wanted),
        None => due,
    })
}

/// From when the loan renewed at `now` runs and when it is due, or why the rules renew it until no day: they give
/// none, or none after the one it has, which would spend a renewal and charge the late days
/// again (docs/specs/circulation/renewal.md, item 5a). Counted from the due date, a loan late by
/// more than its period would be due in the past, late again for days already fined: it counts
/// from `now` instead (item 5b). A day the desk chose is taken as it is.
///
/// Koha: `C4::Circulation::AddRenewal`, which never compares the dates.
fn renewed_due(
    connection: &Connection,
    loan: &Loan,
    (rules, at, (calendar, desk), expires): (
        &[CirculationRule],
        RuleScopeKey,
        (&Calendar, Option<BranchId>),
        Date,
    ),
    now: &Zoned,
    (until, policy): (Until, &CirculationPolicy),
) -> rusqlite::Result<Result<(Zoned, Zoned), RenewRefusal>> {
    let mut from = &loan.due;
    let due = match until {
        Until::Day(day) => chosen_due(day, now),
        Until::Period(base) => {
            let rule = loan_rule(rules, &at, USE_DAYS_MODE);
            let hours = read_hours(connection, loan.rules_branch(desk, policy).0)?;
            let period = policy.due_date(&rule, (calendar, &hours), Some(expires));
            let due = renewal_due(&loan.due, now, base, &period);
            if due.as_ref().is_ok_and(|due| due < now) {
                from = now;
                renewal_due(&loan.due, now, RenewalBase::Now, &period)
            } else {
                due
            }
        }
    };
    let Ok(due) = due else {
        return Ok(Err(RenewRefusal::NoDueDate));
    };
    let due = no_later(connection, loan, due, now)?;
    // Before a day that is no later: a loan due in the booking keeps its reason.
    let whose = (loan.item, loan.patron);
    if let Some(from) = crate::bookings::stops_renewal(connection, whose, (now, &due))? {
        return Ok(Err(RenewRefusal::Refused(RenewalRefusal::Booked { from })));
    }
    if matches!(until, Until::Period(_)) && (due <= loan.due || due < *now) {
        let due = loan.due.clone();
        return Ok(Err(RenewRefusal::Refused(RenewalRefusal::NoMoreTime {
            due,
        })));
    }
    Ok(Ok((from.clone(), due)))
}

/// Until when a renewal goes.
#[derive(Debug, Clone, Copy)]
enum Until {
    /// The loan period, counted from what the library chose.
    Period(RenewalBase),
    /// The day the desk chose (desk-exceptions.md, item 46b).
    Day(Date),
}

/// The day the desk chose for the renewed loan to end, else its loan period.
///
/// Koha: `circ/renew.pl` (`renewonholdduedate`, given to `AddRenewal`)
fn until(
    connection: &Connection,
    (request, actor): (&RenewRequest, Option<i64>),
    policy: &CirculationPolicy,
) -> Result<Until, CommandFailed<WriteRefusal>> {
    let Some(day) = request.chosen_due else {
        return Ok(Until::Period(policy.renewal_base().value));
    };
    if request.exception.is_none() || !crate::loans::chooses_due_date(connection, actor)? {
        return Err(refused(RenewRefusal::DueDateNotPermitted));
    }
    Ok(Until::Day(day))
}

/// Renews the loan at `now`: the new due date as `until` says, by the rules and calendar at
/// `at` and the policy, the count plus one and the moment; the refusal, writing nothing, when
/// the rules give no later due date. The fine of a late loan is charged up to `now` and stops growing first, and
/// the fees of the new period are charged at the desk (Koha: `AddRenewal`).
fn apply(
    connection: &Connection,
    rules: &[CirculationRule],
    loan: &Loan,
    (at, expires, desk): (RuleScopeKey, Date, Option<BranchId>),
    now: &Zoned,
    (until, policy): (Until, &CirculationPolicy),
) -> rusqlite::Result<Result<NewPeriod, RenewRefusal>> {
    let calendar = read_calendar(connection, loan.rules_branch(desk, policy).0)?;
    let by = (rules, at, (&calendar, desk), expires);
    let (from, due) = match renewed_due(connection, loan, by, now, (until, policy))? {
        Ok(period) => period,
        Err(refusal) => return Ok(Err(refusal)),
    };
    let fine = settle_fine(connection, rules, loan, (now, policy))?;
    let renewals = loan.renewals.saturating_add(1);
    connection.execute(
        "UPDATE loans SET due = ?2, renewals = ?3, renewed_at = ?4 WHERE id = ?1",
        params![loan.id, due.to_string(), renewals, now.to_string()],
    )?;
    // The choice of when the restriction of an overdue notice ends (item 6b).
    if let Some(category) = at.category {
        let whose = (loan.patron.0, category.0);
        crate::notices::end_overdue_restriction(connection, whose, now, policy)?;
    }
    let active = (loan.patron, Activity::Renewal, now.date());
    crate::patron_activity::note(connection, policy, active)?;
    let lent = LentBy {
        rules,
        at,
        desk,
        calendar: &calendar,
    };
    let rental = lent.fees((&from, &due), policy);
    let whose = (loan.patron, loan.item.0, desk);
    crate::rental_fees::charge_renewal(connection, rental, whose, &now.to_string())?;
    Ok(Ok(NewPeriod {
        due,
        renewals,
        fine,
        rental,
    }))
}

/// Charges the loan's fine up to `now` and stops it growing, so that a loan late again grows
/// a fine of its own, and returns it when there is one (docs/specs/circulation/renewal.md,
/// item 6a).
///
/// Koha: `C4::Circulation::_CalculateAndUpdateFine` and `_FixOverduesOnReturn` with
/// `RENEWED`, in `AddRenewal`.
fn settle_fine(
    connection: &Connection,
    rules: &[CirculationRule],
    loan: &Loan,
    (now, policy): (&Zoned, &CirculationPolicy),
) -> rusqlite::Result<Option<FineNow>> {
    let mut fine = None;
    if policy.fine().on_return {
        let late = LateLoan {
            loan: loan.id,
            patron: loan.patron,
            item: loan.item.0,
            branch: policy.loan_branches().of_loan(&loan.places),
            policy: loan.policy,
            replacement_price: loan.replacement_price,
            due: loan.due.clone(),
        };
        fine = update_overdue_fine(connection, rules, &late, now, (FineMoment::Renewal, policy))?;
    }
    close_overdue(
        connection,
        LoanOfFine {
            loan: loan.id,
            patron: loan.patron,
            item: loan.item.0,
        },
        OverdueStatus::Renewed,
        &now.to_string(),
    )?;
    Ok(fine)
}

/// Applies `patrons.set_auto_renew`: the patron's loans are renewed automatically or not
/// (docs/specs/circulation/automatic-renewal.md, items 15 and 16).
pub(crate) fn set_auto_renew(
    connection: &Connection,
    patron: PatronId,
    on: bool,
) -> Result<PatronOutput, CommandFailed<WriteRefusal>> {
    let changed = connection
        .execute(
            "UPDATE patrons SET auto_renew = ?2 WHERE id = ?1 AND anonymized_at IS NULL",
            params![patron.0, on],
        )
        .map_err(storage)?;
    if changed == 0 {
        return Err(CommandFailed::Rejected(WriteRefusal::Patrons(
            PatronRefusal::UnknownPatron,
        )));
    }
    Ok(PatronOutput::AutoRenewSet(patron))
}

/// Applies `circ.auto_renew`, once a day: each loan marked for automatic renewal whose
/// patron has it on is renewed when it may be, and keeps the result; with `notices`, the
/// patrons who want it get the result notice
/// (docs/specs/circulation/automatic-renewal.md, items 3 to 12).
///
/// The days on which the server was off are run first, in order (item 3a). A loan that cannot
/// be read is left as it is (docs/specs/operations/tasks.md, item 6a).
///
/// Koha: `misc/cronjobs/automatic_renewals.pl -c` and `Koha::Checkout::attempt_auto_renew`.
pub(crate) fn auto_renew(
    connection: &Connection,
    now: &Zoned,
    policy: &CirculationPolicy,
) -> Applied {
    let (mut renewed, mut refused) = (0, 0);
    let mut unread = LeftUnread::default();
    let missed =
        crate::task_runs::days_off(connection, Task::AutoRenewals, now.date()).map_err(storage)?;
    if first_run_today(connection, Task::AutoRenewals.as_str(), now.date()).map_err(storage)? {
        for day in missed {
            // A moment the time zone does not have on that day moves as jiff moves it.
            let Ok(then) = now.with().date(day).build() else {
                continue;
            };
            let (done, left) = auto_renew_day(connection, &then, policy, &mut unread)?;
            (renewed, refused) = (renewed + done, refused + left);
        }
        let (done, left) = auto_renew_day(connection, now, policy, &mut unread)?;
        (renewed, refused) = (renewed + done, refused + left);
    }
    Ok(WriteOutput::Circulation(CirculationOutput::AutoRenewed {
        renewed,
        refused,
        unread: unread.into_vec(),
    }))
}

/// The run of one day; how many loans were renewed and how many were not.
fn auto_renew_day(
    connection: &Connection,
    now: &Zoned,
    policy: &CirculationPolicy,
    unread: &mut LeftUnread,
) -> Result<(usize, usize), CommandFailed<WriteRefusal>> {
    let (mut renewed, mut refused) = (0, 0);
    {
        let rules = read_rules(connection).map_err(storage)?;
        let loans: Vec<(i64, i64)> = connection
            .prepare(
                "SELECT l.id, l.item_id FROM loans l JOIN patrons p ON p.id = l.patron_id
                 WHERE l.auto_renew = 1 AND p.auto_renew = 1 ORDER BY l.patron_id, l.id",
            )
            .and_then(|mut statement| {
                statement
                    .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                    .collect::<rusqlite::Result<_>>()
            })
            .map_err(storage)?;
        let mut results = Vec::new();
        for (loan, item) in loans {
            let done = unread
                .alone(connection, Unread::Loan(loan), || {
                    auto_renew_loan(connection, &rules, item, now, policy)
                })
                .map_err(storage)?;
            if let Some(run) = done.flatten() {
                match run.result {
                    AutoRenewal::Renewed { .. } => renewed += 1,
                    AutoRenewal::Refused(_) => refused += 1,
                }
                results.push(run);
            }
        }
        if policy.automatic_renewal_notices().value {
            crate::due_notices::queue_renewal_notices(connection, &results, now)
                .map_err(storage)?;
        }
    }
    Ok((renewed, refused))
}

/// Decides and applies one loan; what the run did, or `None` when it could not be looked
/// at.
fn auto_renew_loan(
    connection: &Connection,
    rules: &[CirculationRule],
    item: i64,
    now: &Zoned,
    policy: &CirculationPolicy,
) -> rusqlite::Result<Option<RunResult>> {
    let Some(loan) = loan_of_item(connection, item, now.date())? else {
        return Ok(None);
    };
    let Some((category, expires)) = find_patron(connection, loan.patron)? else {
        return Ok(None);
    };
    let at = loan.rules_at(category, None, policy);
    let facts = facts(connection, rules, &loan, at, (now, policy))?;
    let mut decided = auto_renewal(&facts, &policy.renewal(), &loan.issued_at);
    if let AutoRenewal::Renewed { .. } = decided {
        let until = Until::Period(policy.automatic_renewal_base().value);
        let whose = (at, expires, None);
        match apply(connection, rules, &loan, whose, now, (until, policy))? {
            Ok(applied) => {
                let from = loan.places.item.holding;
                let counted = Counted::at(from);
                note(connection, (&loan, counted), now, RenewalChannel::Automatic)?;
                tell(connection, (&loan, from), &applied.due, now, policy)?;
            }
            Err(RenewRefusal::Refused(RenewalRefusal::NoMoreTime { .. })) => {
                decided = AutoRenewal::Refused(AutoRenewalRefusal::NoMoreTime);
            }
            Err(RenewRefusal::Refused(RenewalRefusal::Booked { .. })) => {
                decided = AutoRenewal::Refused(AutoRenewalRefusal::Booked);
            }
            // Rules that give no due date leave the loan as it is, as the desk refuses it.
            Err(_) => return Ok(None),
        }
    }
    let previous: Option<String> = connection.query_row(
        "SELECT auto_renew_result FROM loans WHERE id = ?1",
        [loan.id],
        |row| row.get(0),
    )?;
    connection.execute(
        "UPDATE loans SET auto_renew_result = ?2 WHERE id = ?1",
        params![loan.id, decided.stored()],
    )?;
    Ok(Some(RunResult {
        patron: loan.patron,
        item: loan.item,
        result: decided,
        changed: decided.changed(previous.as_deref()),
    }))
}
