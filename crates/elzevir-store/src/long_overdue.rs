// SPDX-License-Identifier: GPL-3.0-or-later
//! Items on loan long past their due date, declared lost (docs/specs/circulation/account.md,
//! items 20 to 26).

use elzevir_app::circulation_rules::{CirculationOutput, LongOverdueMarked, RuleKind};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::patrons::{PatronOutput, PatronRefusal};
use elzevir_app::tasks::Unread;
use elzevir_domain::account::{DebitType, OverdueStatus, rule_money};
use elzevir_domain::catalog::{BranchId, Money, PolicyId};
use elzevir_domain::circulation_rules::{CirculationRule, RuleScopeKey, effective_rule};
use elzevir_domain::long_overdue::{LongOverdueSettings, is_long_overdue, lost_charges};
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use elzevir_domain::policy::CirculationPolicy;
use elzevir_domain::rule_branch::{ItemPlaces, Places};
use jiff::Zoned;
use rusqlite::{Connection, Row, params};

use crate::accounts::{OverdueLoan, add_debit, close_overdue};
use crate::circulation_rules::read_rules;
use crate::left_unread::LeftUnread;
use crate::lost_credits::forgive_growing_fine;
use crate::renewals::zoned;
use crate::returns::{LoanEnd, close_loan};
use crate::{CommandFailed, StoreError};

/// A loan whose Item may be declared lost.
struct LoanOut {
    /// The loan, the patron, the Item, and the branch whose rules charge it, a job having
    /// no desk.
    about: OverdueLoan,
    /// The branch the Item is held at, where the loan ends.
    holding: BranchId,
    /// The Item's circulation policy.
    policy: PolicyId,
    /// The Item's replacement price.
    replacement_price: Option<Money>,
    /// When it was due.
    due: Zoned,
}

/// The loans whose Item does not have the lost status yet, nor one the library keeps out
/// of the run, and whose patron's category is not spared; oldest due date first. An open
/// claim that the Item was returned has a term of its own
/// (docs/specs/circulation/return-claims.md, item 12).
fn loans_out(
    connection: &Connection,
    settings: &LongOverdueSettings,
    policy: &CirculationPolicy,
    left: &mut LeftUnread,
) -> rusqlite::Result<Vec<LoanOut>> {
    let mut statement = connection.prepare(
        "SELECT l.id, l.patron_id, l.item_id, i.holding_branch, i.policy_id,
                i.replacement_price_cents, l.due, i.home_branch, p.branch_id
         FROM loans l JOIN items i ON i.id = l.item_id
              JOIN patrons p ON p.id = l.patron_id
              JOIN patron_categories c ON c.id = p.category_id
         WHERE i.lost <> ?1 AND i.lost NOT IN (SELECT value FROM json_each(?2))
           AND NOT c.long_overdue_spared
           AND NOT EXISTS (SELECT 1 FROM return_claims r
                           WHERE r.item_id = i.id AND r.outcome IS NULL)
         ORDER BY l.due, l.id",
    )?;
    let skipped = serde_json::json!(settings.skip_lost_statuses).to_string();
    let mut rows = statement.query(params![settings.lost_status, skipped])?;
    let mut loans = Vec::new();
    while let Some(row) = rows.next()? {
        loans.extend(left.skip(Unread::Loan(row.get(0)?), loan_out(row, policy))?);
    }
    Ok(loans)
}

/// One row of [`loans_out`].
fn loan_out(row: &Row<'_>, policy: &CirculationPolicy) -> rusqlite::Result<LoanOut> {
    let holding = BranchId(row.get(3)?);
    let places = Places {
        item: ItemPlaces {
            home: BranchId(row.get(7)?),
            holding,
        },
        patron: BranchId(row.get(8)?),
        desk: None,
    };
    Ok(LoanOut {
        about: OverdueLoan {
            loan: row.get(0)?,
            patron: PatronId(row.get(1)?),
            item: row.get(2)?,
            branch: policy.loss_branch(&places),
        },
        holding,
        policy: PolicyId(row.get(4)?),
        replacement_price: row.get::<_, Option<i64>>(5)?.map(Money),
        due: zoned(&row.get::<_, String>(6)?, 6)?,
    })
}

/// Charges the patron for the lost Item, once per loan, and returns what was charged.
///
/// Koha: `C4::Accounts::chargelostitem`; the branch of `about` is the one of
/// `LostChargesControl` ([`crate::loan_branch::of_loss`]).
pub(crate) fn charge_lost(
    connection: &Connection,
    rules: &[CirculationRule],
    about: &OverdueLoan,
    policy: PolicyId,
    replacement_price: Option<Money>,
    at: &str,
) -> rusqlite::Result<Vec<(DebitType, Money)>> {
    if charged_for_loss(connection, about.loan)? {
        return Ok(Vec::new());
    }
    let fee = processing_fee(rules, about.branch, policy);
    let price = crate::loss_charges::price(connection, policy, replacement_price)?;
    let charges = not_yet_charged(connection, about.loan, lost_charges(fee, price))?;
    post_charges(connection, about, policy, &charges, at)?;
    Ok(charges)
}

/// Whether the loan was already charged for the loss of its Item. A charge given back, as when
/// a claim is withdrawn, does not count: the Item may be lost for good later on.
pub(crate) fn charged_for_loss(connection: &Connection, loan: i64) -> rusqlite::Result<bool> {
    charged(connection, loan, DebitType::Lost)
}

fn charged(connection: &Connection, loan: i64, kind: DebitType) -> rusqlite::Result<bool> {
    connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM account_lines
                        WHERE loan_id = ?1 AND debit_type = ?2 AND coalesce(status, '') <> ?3)",
        params![loan, kind.code(), OverdueStatus::Found.code()],
        |row| row.get(0),
    )
}

/// The charges of a loss without the processing fee when the loan was charged for it already,
/// as an Item without a price is by a claim. Koha charges it again (DEV-0061).
pub(crate) fn not_yet_charged(
    connection: &Connection,
    loan: i64,
    mut charges: Vec<(DebitType, Money)>,
) -> rusqlite::Result<Vec<(DebitType, Money)>> {
    if charged(connection, loan, DebitType::Processing)? {
        charges.retain(|(kind, _)| *kind != DebitType::Processing);
    }
    Ok(charges)
}

/// The lost item processing fee of the branch and policy; without a branch, the one for
/// every branch.
pub(crate) fn processing_fee(
    rules: &[CirculationRule],
    branch: Option<BranchId>,
    policy: PolicyId,
) -> Option<Money> {
    let scope = RuleScopeKey {
        branch,
        category: None,
        policy: Some(policy),
    };
    effective_rule(rules, RuleKind::LostItemProcessingFee, &scope)
        .and_then(|rule| rule_money(&rule.value))
}

/// Posts the charges of a loss, the processing fee with the note its policy gives.
pub(crate) fn post_charges(
    connection: &Connection,
    about: &OverdueLoan,
    policy: PolicyId,
    charges: &[(DebitType, Money)],
    at: &str,
) -> rusqlite::Result<()> {
    let of_policy = crate::loss_charges::read(connection, policy)?;
    for (kind, amount) in charges {
        add_debit(connection, about, *kind, None, *amount, at)?;
        if *kind == DebitType::Processing
            && let Some(note) = &of_policy.fee_note
        {
            connection.execute(
                "UPDATE account_lines SET note = ?2 WHERE loan_id = ?1 AND debit_type = ?3",
                params![about.loan, note, kind.code()],
            )?;
        }
    }
    Ok(())
}

/// Applies `circ.mark_long_overdue`: every Item on loan long past its due date at `at`
/// gets the lost status; with `charge`, its fine stops as `LOST`, the patron is charged
/// for it and the loan ends, as the library's choices about lost Items say. A loan that cannot
/// be read is left as it is (docs/specs/operations/tasks.md, item 6a).
///
/// Koha: `misc/cronjobs/longoverdue.pl`, `C4::Circulation::LostItem`.
pub(crate) fn mark_long_overdue(
    connection: &Connection,
    at: &Zoned,
    settings: &LongOverdueSettings,
    policy: &CirculationPolicy,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let storage = |error: rusqlite::Error| CommandFailed::from(StoreError::from(error));
    let rules = read_rules(connection).map_err(storage)?;
    let mut marked = LongOverdueMarked::default();
    let mut left = LeftUnread::default();
    for loan in loans_out(connection, settings, policy, &mut left).map_err(storage)? {
        if !is_long_overdue(&loan.due, at, settings) {
            continue;
        }
        let done = left
            .alone(connection, Unread::Loan(loan.about.loan), || {
                declare_lost(connection, (&loan, &rules), at, (settings, policy))
            })
            .map_err(storage)?;
        let Some(charged) = done else { continue };
        marked.lost += 1;
        marked.charged += usize::from(charged);
    }
    marked.unread = left.into_vec();
    Ok(WriteOutput::Circulation(
        CirculationOutput::LongOverdueMarked(marked),
    ))
}

/// Declares the Item of one loan lost; whether the patron was charged for it.
fn declare_lost(
    connection: &Connection,
    (loan, rules): (&LoanOut, &[CirculationRule]),
    at: &Zoned,
    (settings, policy): (&LongOverdueSettings, &CirculationPolicy),
) -> rusqlite::Result<bool> {
    let when = at.to_string();
    connection.execute(
        "UPDATE items SET lost = ?2, lost_on = coalesce(lost_on, ?3),
                          row_version = row_version + 1
         WHERE id = ?1",
        params![loan.about.item, settings.lost_status, when],
    )?;
    let mut charged = false;
    if settings.charge {
        if policy.lost_items().forgives_fine {
            forgive_growing_fine(connection, &loan.about, None, &when)?;
        }
        close_overdue(connection, (&loan.about).into(), OverdueStatus::Lost, &when)?;
        if policy.lost_items().charges {
            let price = loan.replacement_price;
            charged =
                !charge_lost(connection, rules, &loan.about, loan.policy, price, &when)?.is_empty();
        }
    }
    if settings.ends_loan() {
        let end = LoanEnd {
            returned: at,
            now: at,
            branch: loan.holding,
            policy,
        };
        close_loan(connection, loan.about.loan, &end)?;
    }
    Ok(charged)
}

/// Applies [`elzevir_app::patrons::CategoryChange::SetLongOverdue`]: whether the run leaves
/// the category's patrons alone.
pub(crate) fn spare(
    connection: &Connection,
    category: PatronCategoryId,
    spared: bool,
) -> Result<PatronOutput, CommandFailed<WriteRefusal>> {
    let changed = connection
        .execute(
            "UPDATE patron_categories SET long_overdue_spared = ?2, row_version = row_version + 1
             WHERE id = ?1",
            params![category.0, spared],
        )
        .map_err(StoreError::from)?;
    if changed == 0 {
        return Err(crate::patrons::refused(PatronRefusal::UnknownCategory));
    }
    Ok(PatronOutput::CategoryChanged(Some(category)))
}
