// SPDX-License-Identifier: GPL-3.0-or-later
//! The enrolment fee on SQLite: read from the circulation rules and posted on the account in
//! the transaction of what it is for (docs/specs/circulation/enrolment-fee.md).

use elzevir_data::RuleKind;
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::circulation_rules::{CirculationRule, RuleScopeKey};
use elzevir_domain::enrolment_fee::{EnrolmentCharge, enrolment_fee};
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use rusqlite::{Connection, params};

use crate::accounts::Fee;
use crate::{StoreError, WriteTx};

/// A fee posted.
pub(crate) struct Posted {
    /// How much.
    pub(crate) amount: Money,
    /// `account_lines.id`.
    pub(crate) line: i64,
}

/// The rules of the fee, for [`enrolment_fee`].
pub(crate) fn rules(connection: &Connection) -> rusqlite::Result<Vec<CirculationRule>> {
    let kind = RuleKind::EnrolmentFee;
    connection
        .prepare_cached("SELECT category_id, value FROM circulation_rules WHERE kind = ?1")?
        .query_map([kind.koha_name()], |row| {
            Ok(CirculationRule {
                kind,
                scope: RuleScopeKey {
                    category: row.get::<_, Option<i64>>(0)?.map(PatronCategoryId),
                    ..RuleScopeKey::default()
                },
                value: row.get(1)?,
            })
        })?
        .collect()
}

/// Posts the fee of `category` for what `patron`, of `branch`, did, when the library has one
/// and charges it (items 4 to 7).
///
/// Koha: `Koha::Patron::add_enrolment_fee_if_needed`.
pub(crate) fn charge(
    tx: &WriteTx<'_>,
    patron: PatronId,
    (category, branch): (PatronCategoryId, BranchId),
    charge: EnrolmentCharge,
) -> Result<Option<Posted>, StoreError> {
    let connection = tx.connection();
    let Some(amount) = enrolment_fee(&rules(connection)?, category) else {
        return Ok(None);
    };
    if !charge.charged(tx.circulation_policy()?.fee_on_category_change().value) {
        return Ok(None);
    }
    let fee = Fee {
        patron,
        kind: charge.debit(),
        amount,
        branch: Some(branch),
        item: None,
        note: None,
    };
    let line = crate::accounts::add_fee(connection, &fee, &tx.at()?.to_string())?;
    Ok(Some(Posted { amount, line }))
}

/// Takes back the fee `line` with a credit of the same amount, unless the patron paid any of
/// it or had it reduced (item 9); whether it did.
///
/// Koha: `Koha::Account::Line::cancel`.
pub(crate) fn cancel(tx: &WriteTx<'_>, line: i64) -> Result<bool, StoreError> {
    let connection = tx.connection();
    let whole = connection
        .prepare_cached("SELECT 1 FROM account_lines WHERE id = ?1 AND outstanding = amount")?
        .exists(params![line])?;
    if whole {
        let terms = (&tx.at()?, &tx.circulation_policy()?);
        crate::account_reductions::cancel_whole(connection, line, terms)?;
    }
    Ok(whole)
}
