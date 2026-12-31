// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron renewing their own enrolment, on SQLite: the rule of the category, the facts
//! the check reads, and the write (docs/specs/circulation/self-renewal.md).

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::patron_account::PatronAccountError;
use elzevir_app::patron_enrolment::{EnrolmentCommand, EnrolmentOutput};
use elzevir_app::patrons::{PatronCommand, PatronOutput, PatronRefusal};
use elzevir_app::self_renewal::{OwnEnrolments, OwnRenewal};
use elzevir_domain::catalog::Money;
use elzevir_domain::checkout::LimitedDebt;
use elzevir_domain::enrolment_fee::enrolment_fee;
use elzevir_domain::patron::{EnrolmentRenewalBase, PatronCategoryId, PatronId, renewed_expiry};
use elzevir_domain::policy::CirculationPolicy;
use elzevir_domain::self_renewal::{SelfRenewal, SelfRenewalFacts, check_self_renewal};
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::baskets::day;
use crate::patrons::refused;
use crate::{CommandFailed, ElzevirStore, StoreError};

/// Migration 295: the rule of each category; each column is added when it is missing, so
/// the migration may run twice.
const COLUMNS: [(&str, &str); 6] = [
    (
        "self_renewal",
        "ALTER TABLE patron_categories ADD COLUMN self_renewal INTEGER NOT NULL DEFAULT 0
             CHECK (self_renewal IN (0, 1))",
    ),
    (
        "self_renewal_before",
        "ALTER TABLE patron_categories ADD COLUMN self_renewal_before INTEGER
             CHECK (self_renewal_before BETWEEN 0 AND 32767)",
    ),
    (
        "self_renewal_after",
        "ALTER TABLE patron_categories ADD COLUMN self_renewal_after INTEGER NOT NULL DEFAULT 0
             CHECK (self_renewal_after BETWEEN 0 AND 32767)",
    ),
    (
        "self_renewal_debt",
        "ALTER TABLE patron_categories ADD COLUMN self_renewal_debt INTEGER
             CHECK (self_renewal_debt > 0)",
    ),
    (
        "self_renewal_questions",
        "ALTER TABLE patron_categories ADD COLUMN self_renewal_questions TEXT NOT NULL DEFAULT ''",
    ),
    (
        "self_renewal_refusal",
        "ALTER TABLE patron_categories ADD COLUMN self_renewal_refusal TEXT NOT NULL DEFAULT ''",
    ),
];

/// Adds the columns of [`COLUMNS`] the table lacks.
pub(crate) fn add_columns(connection: &Connection) -> rusqlite::Result<()> {
    for (column, statement) in COLUMNS {
        let present: bool = connection.query_row(
            "SELECT EXISTS (SELECT 1 FROM pragma_table_info('patron_categories')
                             WHERE name = ?1)",
            [column],
            |row| row.get(0),
        )?;
        if !present {
            connection.execute_batch(statement)?;
        }
    }
    Ok(())
}

/// The rule in the six columns of `row` from `first` on, in the order of [`COLUMNS`]; the
/// questions are one to a line.
pub(crate) fn rule(row: &Row<'_>, first: usize) -> rusqlite::Result<SelfRenewal> {
    let questions: String = row.get(first + 4)?;
    Ok(SelfRenewal {
        offered: row.get(first)?,
        days_before: row.get(first + 1)?,
        days_after: row.get(first + 2)?,
        debt: row.get::<_, Option<i64>>(first + 3)?.map(Money),
        questions: questions.lines().map(str::to_owned).collect(),
        refusal: row.get(first + 5)?,
    })
}

/// Applies `patrons.set_category_self_renewal`: the rule, already checked (item 2).
///
/// Koha: `admin/categories.pl`.
pub(crate) fn set_category(
    connection: &Connection,
    category: PatronCategoryId,
    rule: &SelfRenewal,
) -> Result<PatronOutput, CommandFailed<WriteRefusal>> {
    let changed = connection
        .execute(
            "UPDATE patron_categories
             SET self_renewal = ?2, self_renewal_before = ?3, self_renewal_after = ?4,
                 self_renewal_debt = ?5, self_renewal_questions = ?6, self_renewal_refusal = ?7,
                 row_version = row_version + 1
             WHERE id = ?1",
            params![
                category.0,
                rule.offered,
                rule.days_before,
                rule.days_after,
                rule.debt.map(|debt| debt.0),
                rule.questions.join("\n"),
                rule.refusal,
            ],
        )
        .map_err(StoreError::from)?;
    if changed == 0 {
        return Err(refused(PatronRefusal::UnknownCategory));
    }
    Ok(PatronOutput::CategoryChanged(Some(category)))
}

/// What the record says of the patron, and the rule of their category.
struct Found {
    category: PatronCategoryId,
    expires: Date,
    email: Option<String>,
    phone: Option<String>,
    address: Option<String>,
    rule: SelfRenewal,
}

fn found(connection: &Connection, patron: PatronId) -> rusqlite::Result<Option<Found>> {
    connection
        .prepare_cached(
            "SELECT p.category_id, p.expires, p.email, p.phone, p.address,
                    c.self_renewal, c.self_renewal_before, c.self_renewal_after,
                    c.self_renewal_debt, c.self_renewal_questions, c.self_renewal_refusal
             FROM patrons p JOIN patron_categories c ON c.id = p.category_id
             WHERE p.id = ?1 AND p.anonymized_at IS NULL",
        )?
        .query_row([patron.0], |row| {
            Ok(Found {
                category: PatronCategoryId(row.get(0)?),
                expires: day(row, 1)?,
                email: row.get(2)?,
                phone: row.get(3)?,
                address: row.get(4)?,
                rule: rule(row, 5)?,
            })
        })
        .optional()
}

/// The day, the base of the new period and the library's policy.
type Now<'a> = (Date, EnrolmentRenewalBase, &'a CirculationPolicy);

/// The facts of the check, from the readers a checkout uses for the same debts and
/// restrictions (item 4).
fn facts(
    connection: &Connection,
    patron: PatronId,
    found: &Found,
    (today, base, policy): Now<'_>,
) -> rusqlite::Result<SelfRenewalFacts> {
    let period = crate::patrons::enrolment_of(connection, found.category)
        .map_err(|_| rusqlite::Error::InvalidQuery)?;
    let spared = policy.debts_not_counted().value;
    let family = crate::guarantors::family_debt(connection, patron, spared)?;
    // The patron renews in the portal, which is at the patron's own branch.
    let policy = &crate::policy_exceptions::for_patron(connection, policy, patron, None)?;
    let own = policy.debt().limit.value.map(|limit| {
        crate::accounts::owed_for_loans(connection, patron, spared)
            .map(|owed| LimitedDebt { owed, limit })
    });
    Ok(SelfRenewalFacts {
        expiry: found.expires,
        today,
        renewed: period.and_then(|period| renewed_expiry(base, period, found.expires, today)),
        warned: policy.notify_borrower_departure().value,
        restricted: crate::restrictions::restricted(connection, patron, today)?.is_some(),
        debts: own
            .transpose()?
            .into_iter()
            .chain(
                [family.guarantees, family.family]
                    .into_iter()
                    .flatten()
                    .filter(|debt| debt.limit_in_force().is_some()),
            )
            .collect(),
    })
}

/// Refuses the renewal the patron may not make now (item 5).
pub(crate) fn check(
    connection: &Connection,
    patron: PatronId,
    now: Now<'_>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let Some(found) = found(connection, patron).map_err(StoreError::from)? else {
        return Err(refused(PatronRefusal::UnknownPatron));
    };
    let facts = facts(connection, patron, &found, now).map_err(StoreError::from)?;
    check_self_renewal(&found.rule, &facts)
        .map_err(|block| refused(PatronRefusal::OwnRenewal(block)))
}

impl OwnEnrolments for ElzevirStore {
    fn own_renewal(
        &self,
        patron: PatronId,
        today: Date,
        base: EnrolmentRenewalBase,
    ) -> Result<Option<OwnRenewal>, PatronAccountError> {
        self.readers()
            .read(|c| {
                let Some(found) = found(c, patron)? else {
                    return Ok(None);
                };
                let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                let facts = facts(c, patron, &found, (today, base, &policy))?;
                Ok(Some(OwnRenewal {
                    expires: found.expires,
                    renewed: facts.renewed,
                    window: found.rule.window(found.expires, facts.warned),
                    block: check_self_renewal(&found.rule, &facts).err(),
                    rule: found.rule,
                    fee: enrolment_fee(&crate::enrolment_fees::rules(c)?, found.category),
                    email: found.email,
                    phone: found.phone,
                    address: found.address,
                }))
            })
            .map_err(|error: rusqlite::Error| PatronAccountError(error.to_string()))
    }

    fn renew_own(
        &self,
        patron: PatronId,
        (at, phone): (&Zoned, bool),
        base: EnrolmentRenewalBase,
    ) -> Result<Result<Date, PatronRefusal>, PatronAccountError> {
        let unavailable = |error: &dyn std::fmt::Display| PatronAccountError(error.to_string());
        // The patron acts, not a staff member (item 10).
        let pending = self
            .submit(WriteCommand::Patrons(PatronCommand::Enrolment(
                EnrolmentCommand::RenewOwn {
                    patron,
                    at: at.clone(),
                    base,
                    phone,
                },
            )))
            .map_err(|error| unavailable(&error))?;
        match pending.wait() {
            Ok(WriteOutput::Patrons(PatronOutput::Enrolment(EnrolmentOutput::Renewed {
                expires,
                ..
            }))) => Ok(Ok(expires)),
            Ok(_) => Err(unavailable(&"unexpected answer")),
            Err(CommandFailed::Rejected(WriteRefusal::Patrons(refusal))) => Ok(Err(refusal)),
            Err(failure) => Err(unavailable(&failure)),
        }
    }
}
