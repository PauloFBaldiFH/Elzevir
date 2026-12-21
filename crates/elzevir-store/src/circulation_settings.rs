// SPDX-License-Identifier: GPL-3.0-or-later
//! The circulation choices on SQLite (ADR 0021, item 4;
//! docs/specs/operations/policy-choices.md, items 12 to 16): one row of
//! `circulation_settings`, written through the writer. Each choice has its own statement,
//! chosen by an exhaustive match, so a choice added to the registry does not compile until
//! it says which column it writes.

use elzevir_app::audit_entities::{AuditEntity, CIRCULATION_SETTINGS};
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsError,
    CirculationSettingsRefusal, CirculationSettingsStore, Impact, LoggedChange,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::staff::StaffId;
use elzevir_domain::account::DebitType;
use elzevir_domain::catalog::Money;
use elzevir_domain::policy::{CirculationPolicy, CirculationRow, MoneyLimit};
use rusqlite::{Connection, params};

use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

/// The ceilings of the group "Debt and fines" (migration 224; policy-choices.md, item 23),
/// one column each, in cents: empty means `elzevir.toml` or Koha's default still gives the
/// value, `-1` is the library's "No limit", and any other value is the amount, zero
/// included (a limit of zero stops at any debt, as Koha's `0.00` does).
const DEBT_COLUMNS: [(&str, &str); 4] = [
    (
        "checkout_debt_limit",
        "ALTER TABLE circulation_settings ADD COLUMN checkout_debt_limit INTEGER
             CHECK (checkout_debt_limit IS NULL OR checkout_debt_limit >= -1)",
    ),
    (
        "renewal_debt_limit",
        "ALTER TABLE circulation_settings ADD COLUMN renewal_debt_limit INTEGER
             CHECK (renewal_debt_limit IS NULL OR renewal_debt_limit >= -1)",
    ),
    (
        "hold_debt_limit",
        "ALTER TABLE circulation_settings ADD COLUMN hold_debt_limit INTEGER
             CHECK (hold_debt_limit IS NULL OR hold_debt_limit >= -1)",
    ),
    (
        "overdue_fine_cap",
        "ALTER TABLE circulation_settings ADD COLUMN overdue_fine_cap INTEGER
             CHECK (overdue_fine_cap IS NULL OR overdue_fine_cap >= -1)",
    ),
];

/// The debt rows of the block matrix (migration 226; docs/specs/circulation/
/// desk-exceptions.md), one column each: empty means Koha's default still gives the value.
const BLOCK_COLUMNS: [(&str, &str); 2] = [
    (
        "allow_fine_override",
        "ALTER TABLE circulation_settings ADD COLUMN allow_fine_override INTEGER
             CHECK (allow_fine_override IN (0, 1))",
    ),
    (
        "all_fines_need_override",
        "ALTER TABLE circulation_settings ADD COLUMN all_fines_need_override INTEGER
             CHECK (all_fines_need_override IN (0, 1))",
    ),
];

/// Migration 224: adds each ceiling's column that the row lacks, so that a step run again
/// on a schema that already has them changes nothing.
pub(crate) fn add_debt_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &DEBT_COLUMNS)
}

/// Migration 226: adds each debt row's column of the block matrix that the row lacks.
pub(crate) fn add_block_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &BLOCK_COLUMNS)
}

/// Adds each of `columns` that `circulation_settings` lacks.
fn add_missing(connection: &Connection, columns: &[(&str, &str)]) -> rusqlite::Result<()> {
    for (column, sql) in columns.iter().copied() {
        let present: bool = connection.query_row(
            "SELECT EXISTS (SELECT 1 FROM pragma_table_info('circulation_settings')
                             WHERE name = ?1)",
            [column],
            |row| row.get(0),
        )?;
        if !present {
            connection.execute_batch(sql)?;
        }
    }
    Ok(())
}

/// The value a column holds: `NULL` empties it.
fn stored(value: Option<ChoiceValue>) -> Option<i64> {
    value.map(|value| match value {
        ChoiceValue::Boolean(on) => i64::from(on),
        ChoiceValue::MoneyLimit(limit) => crate::policy::money_column(limit),
    })
}

/// Writes `value` into the choice's column; with `row_version`, only if the row is still
/// at that version. Says whether the row changed.
fn write(
    connection: &Connection,
    choice: Choice,
    value: Option<ChoiceValue>,
    row_version: Option<i64>,
) -> Result<bool, StoreError> {
    let sql = match choice.0 {
        ChoiceKey::ReturnBeforeExpiry => {
            "UPDATE circulation_settings
                SET return_before_expiry = ?1, row_version = row_version + 1
              WHERE id = 1 AND (?2 IS NULL OR row_version = ?2)"
        }
        ChoiceKey::CheckoutDebtLimit => {
            "UPDATE circulation_settings
                SET checkout_debt_limit = ?1, row_version = row_version + 1
              WHERE id = 1 AND (?2 IS NULL OR row_version = ?2)"
        }
        ChoiceKey::RenewalDebtLimit => {
            "UPDATE circulation_settings
                SET renewal_debt_limit = ?1, row_version = row_version + 1
              WHERE id = 1 AND (?2 IS NULL OR row_version = ?2)"
        }
        ChoiceKey::HoldDebtLimit => {
            "UPDATE circulation_settings
                SET hold_debt_limit = ?1, row_version = row_version + 1
              WHERE id = 1 AND (?2 IS NULL OR row_version = ?2)"
        }
        ChoiceKey::OverdueFineCap => {
            "UPDATE circulation_settings
                SET overdue_fine_cap = ?1, row_version = row_version + 1
              WHERE id = 1 AND (?2 IS NULL OR row_version = ?2)"
        }
        ChoiceKey::AllowFineOverride => {
            "UPDATE circulation_settings
                SET allow_fine_override = ?1, row_version = row_version + 1
              WHERE id = 1 AND (?2 IS NULL OR row_version = ?2)"
        }
        ChoiceKey::AllFinesNeedOverride => {
            "UPDATE circulation_settings
                SET all_fines_need_override = ?1, row_version = row_version + 1
              WHERE id = 1 AND (?2 IS NULL OR row_version = ?2)"
        }
    };
    Ok(connection.execute(sql, params![stored(value), row_version])? == 1)
}

/// Applies a circulation choices command.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    command: &CirculationSettingsCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    command.check().map_err(refused)?;
    let connection = tx.connection();
    match command {
        CirculationSettingsCommand::Save {
            choice,
            value,
            row_version,
            ..
        } => {
            if !write(connection, *choice, Some(*value), Some(*row_version))? {
                return Err(refused(CirculationSettingsRefusal::Stale));
            }
        }
        CirculationSettingsCommand::Reset {
            choice,
            row_version,
            ..
        } => {
            if !write(connection, *choice, None, Some(*row_version))? {
                return Err(refused(CirculationSettingsRefusal::Stale));
            }
        }
        CirculationSettingsCommand::MigrateKoha { values } => {
            for (choice, value) in values {
                write(connection, *choice, Some(*value), None)?;
            }
        }
        CirculationSettingsCommand::ExceptionReason(change) => {
            crate::desk_exceptions::change(connection, change)?
                .map_err(CirculationSettingsRefusal::ExceptionReason)
                .map_err(refused)?;
        }
    }
    Ok(WriteOutput::CirculationSettings)
}

fn refused(refusal: CirculationSettingsRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::CirculationSettings(refusal))
}

fn unavailable(error: &impl std::fmt::Display) -> CirculationSettingsError {
    CirculationSettingsError::Unavailable(error.to_string())
}

/// The open loans and their patrons, counted by how the due date stands to the patron's
/// enrolment end: `>` for those due after it, `=` for those due on it. Read-only.
fn loans_against_enrolment(connection: &Connection, after: bool) -> rusqlite::Result<(u64, u64)> {
    let sql = if after {
        "SELECT count(*), count(DISTINCT l.patron_id) FROM loans l
           JOIN patrons p ON p.id = l.patron_id
          WHERE substr(l.due, 1, 10) > p.expires"
    } else {
        "SELECT count(*), count(DISTINCT l.patron_id) FROM loans l
           JOIN patrons p ON p.id = l.patron_id
          WHERE substr(l.due, 1, 10) = p.expires"
    };
    connection.query_row(sql, [], |row| {
        let count = |index| {
            row.get::<_, i64>(index)
                .map(|n| u64::try_from(n).unwrap_or(0))
        };
        Ok((count(0)?, count(1)?))
    })
}

/// How a debt limit measures what a patron owes.
#[derive(Clone, Copy)]
enum Owing {
    /// The balance: debits less unused credits (Koha: `Koha::Account::balance`, for
    /// `maxoutstanding`, and for `FineNoRenewals` with `FineNoRenewalsIncludeCredits` on).
    Balance,
    /// The debits alone (Koha: `Koha::Account::non_issues_charges`, for `noissuescharge`).
    Debits,
}

/// How many patrons owe, as `owing` measures it, more than `limit` (none when there is
/// no limit). Read-only.
fn patrons_over(connection: &Connection, owing: Owing, limit: MoneyLimit) -> rusqlite::Result<u64> {
    let Some(Money(limit)) = limit.amount() else {
        return Ok(0);
    };
    let sql = match owing {
        Owing::Balance => {
            "SELECT count(*) FROM (SELECT patron_id FROM account_lines
                                    GROUP BY patron_id HAVING sum(outstanding) > ?1)"
        }
        Owing::Debits => {
            "SELECT count(*) FROM (SELECT patron_id FROM account_lines
                                    WHERE debit_type IS NOT NULL
                                    GROUP BY patron_id HAVING sum(outstanding) > ?1)"
        }
    };
    connection
        .query_row(sql, [limit], |row| row.get::<_, i64>(0))
        .map(|n| u64::try_from(n).unwrap_or(0))
}

/// How many patrons already owe `cap` or more in overdue fines, so that their fines no
/// longer grow (Koha: `C4::Overdues::UpdateFine`). Read-only.
fn patrons_at_fine_cap(connection: &Connection, cap: MoneyLimit) -> rusqlite::Result<u64> {
    let Some(Money(cap)) = cap.amount() else {
        return Ok(0);
    };
    connection
        .query_row(
            "SELECT count(*) FROM (SELECT patron_id FROM account_lines WHERE debit_type = ?1
                                    GROUP BY patron_id HAVING sum(outstanding) >= ?2)",
            params![DebitType::Overdue.code(), cap],
            |row| row.get::<_, i64>(0),
        )
        .map(|n| u64::try_from(n).unwrap_or(0))
}

impl CirculationSettingsStore for ElzevirStore {
    fn circulation_row(&self) -> Result<CirculationRow, CirculationSettingsError> {
        self.readers()
            .read(crate::policy::circulation_row)
            .map_err(|e| unavailable(&e))
    }

    fn policy_in_force(&self) -> Result<CirculationPolicy, CirculationSettingsError> {
        self.readers()
            .read(|connection| crate::policy::circulation_policy(connection, &self.circulation))
            .map_err(|e| unavailable(&e))
    }

    fn impact(
        &self,
        choice: ChoiceKey,
        value: ChoiceValue,
    ) -> Result<Option<Impact>, CirculationSettingsError> {
        // Each choice says what it previews, so a new one does not compile without it.
        match (choice, value) {
            (ChoiceKey::ReturnBeforeExpiry, ChoiceValue::Boolean(on)) => self
                .readers()
                .read(|connection| loans_against_enrolment(connection, on))
                .map(|(loans, patrons)| {
                    Some(if on {
                        Impact::LoansPastEnrolment { loans, patrons }
                    } else {
                        Impact::LoansAtEnrolmentEnd { loans, patrons }
                    })
                })
                .map_err(|e| unavailable(&e)),
            (ChoiceKey::CheckoutDebtLimit, ChoiceValue::MoneyLimit(after)) => self
                .readers()
                .read(|connection| -> rusqlite::Result<Impact> {
                    let now = crate::policy::circulation_policy(connection, &self.circulation)?
                        .checkout_debt_limit()
                        .value;
                    Ok(Impact::PatronsOverLimit {
                        now: patrons_over(connection, Owing::Debits, now)?,
                        after: patrons_over(connection, Owing::Debits, after)?,
                    })
                })
                .map(Some)
                .map_err(|e| unavailable(&e)),
            (ChoiceKey::RenewalDebtLimit, ChoiceValue::MoneyLimit(after)) => self
                .readers()
                .read(|connection| -> rusqlite::Result<Impact> {
                    let now = crate::policy::circulation_policy(connection, &self.circulation)?
                        .renewal_debt_limit()
                        .value;
                    Ok(Impact::PatronsOverLimit {
                        now: patrons_over(connection, Owing::Balance, now)?,
                        after: patrons_over(connection, Owing::Balance, after)?,
                    })
                })
                .map(Some)
                .map_err(|e| unavailable(&e)),
            (ChoiceKey::HoldDebtLimit, ChoiceValue::MoneyLimit(after)) => self
                .readers()
                .read(|connection| -> rusqlite::Result<Impact> {
                    let now = crate::policy::circulation_policy(connection, &self.circulation)?
                        .hold_debt_limit()
                        .value;
                    Ok(Impact::PatronsOverLimit {
                        now: patrons_over(connection, Owing::Balance, now)?,
                        after: patrons_over(connection, Owing::Balance, after)?,
                    })
                })
                .map(Some)
                .map_err(|e| unavailable(&e)),
            (ChoiceKey::OverdueFineCap, ChoiceValue::MoneyLimit(after)) => self
                .readers()
                .read(|connection| -> rusqlite::Result<Impact> {
                    let now = crate::policy::circulation_policy(connection, &self.circulation)?
                        .overdue_fine_cap()
                        .value;
                    Ok(Impact::PatronsAtFineCap {
                        now: patrons_at_fine_cap(connection, now)?,
                        after: patrons_at_fine_cap(connection, after)?,
                    })
                })
                .map(Some)
                .map_err(|e| unavailable(&e)),
            // A value of another type: `check` refuses it before any write.
            (_, _) => Ok(None),
        }
    }

    fn exception_reasons(
        &self,
    ) -> Result<Vec<elzevir_app::desk_exceptions::ExceptionReason>, CirculationSettingsError> {
        self.readers()
            .read(crate::desk_exceptions::all)
            .map_err(|e| unavailable(&e))
    }

    fn changes(&self) -> Result<Vec<LoggedChange>, CirculationSettingsError> {
        let rows: Vec<(i64, Option<String>, Option<String>, String)> = self
            .readers()
            .read(|connection| {
                let mut statement = connection.prepare(
                    "SELECT a.seq, a.at, s.login, a.command
                       FROM audit_entities e
                       JOIN audit_log a ON a.seq = e.audit_seq
                       LEFT JOIN staff_accounts s ON s.id = a.actor
                      WHERE e.entity_kind = ?1 AND e.entity_id = ?2
                      ORDER BY a.seq",
                )?;
                statement
                    .query_map(
                        params![AuditEntity::Settings.number(), CIRCULATION_SETTINGS],
                        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                    )?
                    .collect()
            })
            .map_err(|e| unavailable(&e))?;
        Ok(rows
            .into_iter()
            .filter_map(|(seq, at, actor, command)| {
                // Only this row's own commands; any other kind on the entity is skipped.
                match serde_json::from_str::<WriteCommand>(&command) {
                    Ok(WriteCommand::CirculationSettings(command)) => Some(LoggedChange {
                        seq,
                        at,
                        actor,
                        command,
                    }),
                    _ => None,
                }
            })
            .collect())
    }

    fn change(
        &self,
        actor: StaffId,
        command: CirculationSettingsCommand,
    ) -> Result<(), CirculationSettingsError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::CirculationSettings(command))
            .map_err(|error| match error {
                SubmitError::Busy => CirculationSettingsError::Busy,
                SubmitError::Closed => unavailable(&error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::CirculationSettings) => Ok(()),
            Ok(_) => Err(CirculationSettingsError::Unavailable(
                "the writer answered with another result".to_owned(),
            )),
            Err(CommandFailed::Rejected(WriteRefusal::CirculationSettings(refusal))) => {
                Err(CirculationSettingsError::Refused(refusal))
            }
            Err(failure) => Err(unavailable(&failure)),
        }
    }
}
