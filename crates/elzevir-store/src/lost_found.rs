// SPDX-License-Identifier: GPL-3.0-or-later
//! What finding a lost Item does to the charges of its loss, by the rules `lostreturn` and
//! `processingreturn` (docs/specs/circulation/lost-items.md, items 9 to 16).

use elzevir_app::accounts::AccountLineId;
use elzevir_app::circulation_rules::RuleKind;
use elzevir_app::item_status::{LostFound, NoRefund};
use elzevir_domain::account::{CreditType, DebitType, OverdueStatus, Reducible};
use elzevir_domain::catalog::{BranchId, ItemId, Money, PolicyId};
use elzevir_domain::circulation_rules::{CirculationRule, RuleScopeKey, effective_rule};
use elzevir_domain::lost_item::{LostReturn, LostSettings, refund};
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::CirculationPolicy;
use elzevir_domain::rule_branch::{ItemPlaces, LoanPlaces};
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, params};

use crate::account_reductions::reducible;
use crate::accounts::{LoanOfFine, close_overdue, reconcile};
use crate::course_rules::current_policy;
use crate::lost_credits::{CreditOn, credit_debit, take_back_forgiven, tie};
use crate::overdue_fines::{FineMoment, LateLoan, update_overdue_fine};

/// Where the Item was found: the desk's branch, whether at a checkin, where the `charge`
/// policy charges the fine of the last loan (item 13), and the day it was lost, read before
/// the finding clears it (item 16).
#[derive(Debug, Clone, Copy)]
pub(crate) struct FoundAt {
    /// The branch of the desk, when there is one.
    pub(crate) desk: Option<BranchId>,
    /// Found by a checkin.
    pub(crate) checkin: bool,
    /// The day the Item was lost, when it is known.
    pub(crate) lost_on: Option<Date>,
}

impl FoundAt {
    /// Found with nobody bringing it: at the inventory, on the status page or by a change of
    /// many Items, by somebody whose branch is `desk`.
    pub(crate) const fn away(desk: Option<BranchId>, lost_on: Option<Date>) -> Self {
        Self {
            desk,
            checkin: false,
            lost_on,
        }
    }

    /// At `desk`, but not by a checkin.
    pub(crate) const fn desk(desk: BranchId, lost_on: Option<Date>) -> Self {
        Self {
            desk: Some(desk),
            checkin: false,
            lost_on,
        }
    }
}

/// The day the Item was lost, in the time zone of `at`; `None` when it is not lost or the
/// day is not known.
pub(crate) fn lost_on(
    connection: &Connection,
    item: i64,
    at: &Zoned,
) -> rusqlite::Result<Option<Date>> {
    let since: Option<String> = connection
        .query_row("SELECT lost_on FROM items WHERE id = ?1", [item], |row| {
            row.get(0)
        })
        .optional()?
        .flatten();
    since.map(|text| day_of(&text, at)).transpose()
}

/// The day of the moment `text`, in the time zone of `at`.
fn day_of(text: &str, at: &Zoned) -> rusqlite::Result<Date> {
    elzevir_domain::moment::stored(text)
        .map(|moment| moment.with_time_zone(at.time_zone().clone()).date())
        .map_err(|error| rusqlite::Error::FromSqlConversionFailure(0, Type::Text, error.into()))
}

/// How many days there are from `day` to the day of `at`, as Koha counts them: whole days
/// of the calendar, and none when `at` comes before `day`, as a return kept by a desk without a
/// server may.
fn days_since(day: Date, at: &Zoned) -> u32 {
    let days = day.duration_until(at.date()).as_hours().max(0) / 24;
    u32::try_from(days).unwrap_or(u32::MAX)
}

/// A charge of the loss, as the refund needs it.
struct Charge {
    id: i64,
    patron: PatronId,
    amount: i64,
    outstanding: i64,
    loan: Option<i64>,
}

/// The newest charge of `kind` for the Item not yet settled by a finding; of `loan` only,
/// when there is one.
fn newest_charge(
    connection: &Connection,
    (item, loan): (i64, Option<i64>),
    kind: DebitType,
) -> rusqlite::Result<Option<Charge>> {
    connection
        .query_row(
            "SELECT id, patron_id, amount, outstanding, loan_id FROM account_lines
             WHERE item_id = ?1 AND debit_type = ?2
               AND (status IS NULL OR status <> ?3)
               AND (?4 IS NULL OR loan_id = ?4)
             ORDER BY created_at DESC, id DESC LIMIT 1",
            params![item, kind.code(), OverdueStatus::Found.code(), loan],
            |row| {
                Ok(Charge {
                    id: row.get(0)?,
                    patron: PatronId(row.get(1)?),
                    amount: row.get(2)?,
                    outstanding: row.get(3)?,
                    loan: row.get(4)?,
                })
            },
        )
        .optional()
}

/// What a finding did to one charge.
#[derive(Default)]
struct Settled {
    /// The credit, when there was one.
    given: Option<Money>,
    /// What the patron had settled of it without money, left for the staff to decide.
    in_kind: i64,
}

/// Gives back what the policy says of the charge with a credit applied to it, and marks
/// the charge found. Of what was paid, only the money that did not come back before is
/// given: a void payment paid nothing, and a discount or a refund is not paid twice.
///
/// Koha: `Koha::Item::_set_found_trigger`, `Koha::Account::add_credit`,
/// `Koha::Account::Line::apply`.
fn settle(
    connection: &Connection,
    (item, desk): (i64, Option<BranchId>),
    charge: &Charge,
    (policy, credit_type): (LostReturn, CreditType),
    at: &str,
) -> rusqlite::Result<Settled> {
    let of = reducible(connection, charge.patron, AccountLineId(charge.id))?;
    let credit = refund(
        policy,
        Money(charge.amount),
        Money(charge.outstanding),
        of.map_or(Money(0), Reducible::money_kept),
    );
    let mut settled = Settled {
        given: None,
        in_kind: of
            .filter(|_| policy != LostReturn::RefundUnpaid)
            .map_or(0, |of| of.in_kind.0.min(of.kept().0).max(0)),
    };
    if credit.0 > 0 {
        let about = CreditOn {
            debit: charge.id,
            patron: charge.patron.0,
            item,
            loan: charge.loan,
            branch: desk,
        };
        let cancelled = credit.0.min(charge.outstanding.max(0));
        let line = credit_debit(connection, &about, credit_type, (credit, cancelled), at)?;
        if cancelled == 0 {
            tie(connection, (line, charge.id), at)?;
        }
        settled.given = Some(credit);
    }
    connection.execute(
        "UPDATE account_lines SET status = ?2, updated_at = ?3 WHERE id = ?1",
        params![charge.id, OverdueStatus::Found.code(), at],
    )?;
    Ok(settled)
}

/// Marks as found the charges of the loss that the finding does not give back, by the
/// library's terms or rules, with their amounts as they are. They are of a loss that is over,
/// so a later one does not give them back (item 16).
fn close_charges(connection: &Connection, item: i64, at: &str) -> rusqlite::Result<()> {
    connection.execute(
        "UPDATE account_lines SET status = ?2, updated_at = ?3
         WHERE item_id = ?1 AND debit_type IN (?4, ?5) AND coalesce(status, '') <> ?2",
        params![
            item,
            OverdueStatus::Found.code(),
            at,
            DebitType::Lost.code(),
            DebitType::Processing.code()
        ],
    )?;
    Ok(())
}

/// Why the library's terms give nothing back for the found Item, if they do not: it came
/// back too late, or its charge was paid too long ago (item 16). Nothing is said when
/// there was nothing to give back.
///
/// Koha: `Koha::Item::_set_found_trigger` with `NoRefundOnLostReturnedItemsAge` and
/// `NoRefundOnLostFinesPaidAge`; the second looks only at a replacement charge paid whole,
/// and counts from its last movement.
fn out_of_term(
    connection: &Connection,
    (item, lost_day): (i64, Option<Date>),
    (lost, processing): (LostReturn, LostReturn),
    (at, terms): (&Zoned, LostSettings),
) -> rusqlite::Result<Option<OutOfTerm>> {
    let of = (item, None);
    let replacement = if lost.refunds() {
        newest_charge(connection, of, DebitType::Lost)?
    } else {
        None
    };
    let days = lost_day.map_or(0, |day| days_since(day, at));
    if terms.came_back_late(days) {
        let charged = replacement.is_some()
            || (processing.refunds()
                && newest_charge(connection, of, DebitType::Processing)?.is_some());
        return Ok(Some(OutOfTerm {
            told: charged.then_some(NoRefund::CameBackLate {
                days,
                limit: terms.refund_days,
            }),
        }));
    }
    let Some(charge) = replacement.filter(|charge| {
        charge.outstanding == 0 && charge.amount > 0 && lost != LostReturn::RefundUnpaid
    }) else {
        return Ok(None);
    };
    let paid_at: Option<String> = connection
        .query_row(
            "SELECT created_at FROM account_offsets
             WHERE debit_id = ?1 AND kind = 'APPLY' ORDER BY id DESC LIMIT 1",
            [charge.id],
            |row| row.get(0),
        )
        .optional()?;
    let Some(paid_at) = paid_at else {
        return Ok(None);
    };
    let days = days_since(day_of(&paid_at, at)?, at);
    Ok(terms.paid_long_ago(days).then_some(OutOfTerm {
        told: Some(NoRefund::PaidLongAgo {
            days,
            limit: terms.paid_refund_days,
        }),
    }))
}

/// The finding gives nothing back, and what the staff are told about it.
struct OutOfTerm {
    told: Option<NoRefund>,
}

/// What the rules of the branch give back.
///
/// Koha: `Koha::CirculationRules::get_lostreturn_policy`.
fn policies(rules: &[CirculationRule], branch: BranchId) -> (LostReturn, LostReturn) {
    let scope = RuleScopeKey {
        branch: Some(branch),
        category: None,
        policy: None,
    };
    let policy = |kind| {
        LostReturn::from_rule(effective_rule(rules, kind, &scope).map(|rule| rule.value.as_str()))
    };
    (
        policy(RuleKind::Lostreturn),
        policy(RuleKind::Processingreturn),
    )
}

/// The Item as the finding needs it.
struct FoundItem {
    places: ItemPlaces,
    policy: PolicyId,
    replacement_price: Option<i64>,
}

/// [`found`], with the circulation rules read first.
pub(crate) fn found_by_rules(
    connection: &Connection,
    item: i64,
    place: FoundAt,
    (at, policy): (&Zoned, &CirculationPolicy),
) -> rusqlite::Result<LostFound> {
    let rules = crate::circulation_rules::read_rules(connection)?;
    found(connection, &rules, item, place, (at, policy))
}

/// Runs the steps of a finding for the Item, which was lost and is not any more: what its
/// loss charged is given back, and an open claim that it was returned is settled
/// (docs/specs/circulation/return-claims.md, items 8 and 9).
pub(crate) fn found(
    connection: &Connection,
    rules: &[CirculationRule],
    item: i64,
    place: FoundAt,
    (at, policy): (&Zoned, &CirculationPolicy),
) -> rusqlite::Result<LostFound> {
    // Before the charges: the `charge` policy looks for the last loan among those ended.
    crate::return_claims::item_found(connection, item, place, (at, policy))?;
    give_back(connection, rules, item, place, (at, policy))
}

/// What the rules of a finding read of the Item, on `day`.
fn found_item(connection: &Connection, item: i64, day: Date) -> rusqlite::Result<FoundItem> {
    connection.query_row(
        "SELECT home_branch, holding_branch, policy_id, replacement_price_cents
         FROM items WHERE id = ?1",
        [item],
        |row| {
            Ok(FoundItem {
                places: ItemPlaces {
                    home: BranchId(row.get(0)?),
                    holding: BranchId(row.get(1)?),
                },
                policy: current_policy(connection, ItemId(item), PolicyId(row.get(2)?), day)?,
                replacement_price: row.get(3)?,
            })
        },
    )
}

/// The newest fine that a loss of the Item stopped: its line, its patron and its loan.
fn stopped_fine(
    connection: &Connection,
    item: i64,
) -> rusqlite::Result<Option<(i64, PatronId, Option<i64>)>> {
    connection
        .query_row(
            "SELECT id, patron_id, loan_id FROM account_lines
             WHERE item_id = ?1 AND debit_type = ?2 AND status = ?3
             ORDER BY created_at DESC, id DESC LIMIT 1",
            params![item, DebitType::Overdue.code(), OverdueStatus::Lost.code()],
            |row| Ok((row.get(0)?, PatronId(row.get(1)?), row.get(2)?)),
        )
        .optional()
}

/// What a finding does to the charges of the loss (docs/specs/circulation/lost-items.md,
/// items 10 to 14).
pub(crate) fn give_back(
    connection: &Connection,
    rules: &[CirculationRule],
    item: i64,
    place: FoundAt,
    (at, policy): (&Zoned, &CirculationPolicy),
) -> rusqlite::Result<LostFound> {
    let found_item = found_item(connection, item, at.date())?;
    let rules_of = policy.refund_rules_of().value;
    let (lost_policy, processing_policy) =
        policies(rules, rules_of.branch(found_item.places, place.desk));
    let when = at.to_string();
    let mut done = LostFound::default();
    let item_lost = (item, place.lost_on);
    let terms = (at, policy.lost_items());
    if let Some(late) = out_of_term(
        connection,
        item_lost,
        (lost_policy, processing_policy),
        terms,
    )? {
        done.no_refund = late.told;
        close_charges(connection, item, &when)?;
        return Ok(done);
    }
    let mut in_kind = 0;
    let lost_charge = if lost_policy.refunds() {
        let charge = newest_charge(connection, (item, None), DebitType::Lost)?;
        if let Some(charge) = &charge {
            let settled = settle(
                connection,
                (item, place.desk),
                charge,
                (lost_policy, CreditType::LostFound),
                &when,
            )?;
            done.lost_refunded = settled.given;
            in_kind += settled.in_kind;
            use_credits(connection, &mut done, charge.patron, (at, policy))?;
        }
        charge
    } else {
        None
    };
    let stopped = stopped_fine(connection, item)?;
    match (lost_policy, &stopped) {
        (LostReturn::Restore, Some((fine, patron, _))) => {
            connection.execute(
                "UPDATE account_lines SET status = ?2, updated_at = ?3 WHERE id = ?1",
                params![fine, OverdueStatus::Found.code(), when],
            )?;
            take_back_forgiven(connection, (*fine, item), place.desk, &when)?;
            done.restored = true;
            use_credits(connection, &mut done, *patron, (at, policy))?;
        }
        (LostReturn::Charge, _) if place.checkin => {
            let from = stopped.map(|(_, patron, loan)| (patron, loan)).or_else(|| {
                lost_charge
                    .as_ref()
                    .map(|charge| (charge.patron, charge.loan))
            });
            if let Some((patron, Some(loan))) = from {
                done.charged = charge_last_loan(
                    connection,
                    rules,
                    item,
                    (&found_item, place.desk),
                    (patron, loan),
                    (at, policy),
                )?;
            }
        }
        _ => {}
    }
    if processing_policy.refunds()
        && let Some(charge) = newest_charge(connection, (item, None), DebitType::Processing)?
    {
        let settled = settle(
            connection,
            (item, place.desk),
            &charge,
            (processing_policy, CreditType::ProcessingFound),
            &when,
        )?;
        done.processing_refunded = settled.given;
        in_kind += settled.in_kind;
        use_credits(connection, &mut done, charge.patron, (at, policy))?;
    }
    done.in_kind = Some(Money(in_kind)).filter(|settled| settled.0 > 0);
    close_charges(connection, item, &when)?;
    Ok(done)
}

/// Takes back whole, whatever the rules say, what a claim about `loan` charged by mistake
/// (docs/specs/circulation/return-claims.md, item 14). Charges of the Item's other loans stay.
pub(crate) fn undo_charges(
    connection: &Connection,
    (item, loan): (i64, i64),
    desk: BranchId,
    at: &str,
) -> rusqlite::Result<LostFound> {
    let undo = |kind, credit| {
        newest_charge(connection, (item, Some(loan)), kind)?
            .map(|charge| {
                let whole = (LostReturn::Refund, credit);
                settle(connection, (item, Some(desk)), &charge, whole, at)
            })
            .transpose()
            .map(Option::unwrap_or_default)
    };
    let lost = undo(DebitType::Lost, CreditType::LostFound)?;
    let processing = undo(DebitType::Processing, CreditType::ProcessingFound)?;
    Ok(LostFound {
        lost_refunded: lost.given,
        processing_refunded: processing.given,
        in_kind: Some(Money(lost.in_kind + processing.in_kind)).filter(|kept| kept.0 > 0),
        ..LostFound::default()
    })
}

/// Pays what the patron owes with the credits waiting, when the library uses them by itself
/// (account.md, item 40).
///
/// Koha: `Koha::Item::_set_found_trigger`, which reconciles after each refund and after the
/// fine is restored.
fn use_credits(
    connection: &Connection,
    done: &mut LostFound,
    patron: PatronId,
    (at, policy): (&Zoned, &CirculationPolicy),
) -> rusqlite::Result<()> {
    if policy.auto_use_credits().value
        && let Some(paid) = reconcile(connection, patron, (at, policy))?
    {
        let before = done.credits_used.map_or(0, |money| money.0);
        done.credits_used = Some(Money(before + paid.used.0));
        let renewed = paid.renewals.iter().filter(|loan| loan.outcome.is_ok());
        done.renewed += u32::try_from(renewed.count()).unwrap_or(u32::MAX);
    }
    Ok(())
}

/// Charges the fine of the Item's last loan up to `at`, when the loss came from that loan,
/// and stops it as returned (item 13). The fine that the loss stopped goes on from where it
/// was, so that no day is charged twice; Koha makes another fine from the due date
/// (DEV-0062).
///
/// Koha: `C4::Circulation::AddReturn` on the message `lost_charge`, with
/// `_CalculateAndUpdateFine` and `_FixOverduesOnReturn`.
fn charge_last_loan(
    connection: &Connection,
    rules: &[CirculationRule],
    item: i64,
    (found_item, desk): (&FoundItem, Option<BranchId>),
    (patron, loan): (PatronId, i64),
    (at, policy): (&Zoned, &CirculationPolicy),
) -> rusqlite::Result<Option<Money>> {
    let last: Option<(Option<i64>, String, BranchId)> = connection
        .query_row(
            "SELECT loan_id, due, branch_id FROM returned_loans WHERE item_id = ?1
             ORDER BY returned_at DESC, id DESC LIMIT 1",
            [item],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2).map(BranchId)?)),
        )
        .optional()?;
    let Some((Some(last_loan), due, lent_at)) = last else {
        return Ok(None);
    };
    if last_loan != loan {
        return Ok(None);
    }
    let due: Zoned = elzevir_domain::moment::stored(&due).map_err(|error: jiff::Error| {
        rusqlite::Error::FromSqlConversionFailure(1, Type::Text, error.into())
    })?;
    let places = LoanPlaces {
        item: found_item.places,
        patron: crate::loan_branch::of_patron(connection, patron)?,
        lent_at,
    };
    let late = LateLoan {
        loan,
        patron,
        item,
        branch: policy.loan_branches().of_loan(&places),
        policy: found_item.policy,
        replacement_price: found_item.replacement_price,
        due,
    };
    reopen_fine(connection, (item, loan), desk, &at.to_string())?;
    let fine = update_overdue_fine(connection, rules, &late, at, (FineMoment::Return, policy))?;
    close_overdue(
        connection,
        LoanOfFine { loan, patron, item },
        OverdueStatus::Returned,
        &at.to_string(),
    )?;
    Ok(fine.map(|fine| fine.amount).filter(|fine| fine.0 > 0))
}

/// Lets the fine that the loss stopped grow again, owed also where the loss forgave it.
fn reopen_fine(
    connection: &Connection,
    (item, loan): (i64, i64),
    desk: Option<BranchId>,
    at: &str,
) -> rusqlite::Result<()> {
    let fine: Option<i64> = connection
        .query_row(
            "SELECT id FROM account_lines
             WHERE loan_id = ?1 AND debit_type = ?2 AND status = ?3
             ORDER BY created_at DESC, id DESC LIMIT 1",
            params![loan, DebitType::Overdue.code(), OverdueStatus::Lost.code()],
            |row| row.get(0),
        )
        .optional()?;
    let Some(fine) = fine else {
        return Ok(());
    };
    connection.execute(
        "UPDATE account_lines SET status = ?2, updated_at = ?3 WHERE id = ?1",
        params![fine, OverdueStatus::Unreturned.code(), at],
    )?;
    take_back_forgiven(connection, (fine, item), desk, at)
}
