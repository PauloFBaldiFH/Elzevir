// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's currencies on SQLite (docs/specs/acquisitions/budgets.md, items 1 to 6).
//!
//! The rules of one currency are checked by [`Currency::checked`]; the rules between them
//! (one code once, exactly one active once any exists, the active one never deleted) are
//! checked here, in the command's transaction, so two staff members cannot both win.

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::currencies::{
    Currencies, CurrenciesError, CurrencyChangeRefusal, CurrencyCommand, CurrencyOutput,
};
use elzevir_app::koha_migration::{KohaCurrenciesBatch, KohaCurrenciesMigrated};
use elzevir_app::staff::StaffId;
use elzevir_domain::acquisitions::currency::{Currency, CurrencyCode, CurrencyState, ExchangeRate};
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

type Applied = Result<WriteOutput, CommandFailed<WriteRefusal>>;

fn refused(refusal: CurrencyChangeRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Currencies(refusal))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// Applies a currency command.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &CurrencyCommand) -> Applied {
    let connection = tx.connection();
    let output = match command {
        CurrencyCommand::Add(currency) => add(connection, currency)?,
        CurrencyCommand::Edit(currency) => edit(connection, currency)?,
        CurrencyCommand::Delete(code) => delete(connection, *code)?,
        CurrencyCommand::MigrateKoha(batch) => migrate(connection, batch)?,
    };
    Ok(WriteOutput::Currencies(output))
}

fn add(
    connection: &Connection,
    currency: &Currency,
) -> Result<CurrencyOutput, CommandFailed<WriteRefusal>> {
    let currency = currency
        .clone()
        .checked()
        .map_err(|refusal| refused(refusal.into()))?;
    if state_of(connection, currency.code)?.is_some() {
        return Err(refused(CurrencyChangeRefusal::Taken(currency.code)));
    }
    let active = active(connection)?;
    if active.is_none() && currency.state != CurrencyState::Active {
        return Err(refused(CurrencyChangeRefusal::NoActive));
    }
    let former_active = take_active(connection, &currency, active)?;
    connection
        .execute(
            "INSERT INTO currencies (code, symbol, symbol_first, symbol_space, rate, state)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                currency.code.as_str(),
                currency.symbol,
                currency.symbol_first,
                currency.symbol_space,
                currency.rate.scaled(),
                currency.state.as_str(),
            ],
        )
        .map_err(storage)?;
    Ok(CurrencyOutput::Saved {
        code: currency.code,
        former_active,
    })
}

fn edit(
    connection: &Connection,
    currency: &Currency,
) -> Result<CurrencyOutput, CommandFailed<WriteRefusal>> {
    let currency = currency
        .clone()
        .checked()
        .map_err(|refusal| refused(refusal.into()))?;
    let Some(state) = state_of(connection, currency.code)? else {
        return Err(refused(CurrencyChangeRefusal::Unknown(currency.code)));
    };
    // The active currency stays so until another takes its place (item 3).
    if state == CurrencyState::Active && currency.state != CurrencyState::Active {
        return Err(refused(CurrencyChangeRefusal::NoActive));
    }
    let former_active = take_active(connection, &currency, active(connection)?)?;
    connection
        .execute(
            "UPDATE currencies
             SET symbol = ?2, symbol_first = ?3, symbol_space = ?4, rate = ?5, state = ?6
             WHERE code = ?1",
            params![
                currency.code.as_str(),
                currency.symbol,
                currency.symbol_first,
                currency.symbol_space,
                currency.rate.scaled(),
                currency.state.as_str(),
            ],
        )
        .map_err(storage)?;
    Ok(CurrencyOutput::Saved {
        code: currency.code,
        former_active,
    })
}

/// When `currency` becomes active in place of another, the other becomes offered and
/// keeps its rate (item 3; Koha: `Koha::Acquisition::Currency::store`). Amounts already
/// stored are not converted.
fn take_active(
    connection: &Connection,
    currency: &Currency,
    active: Option<CurrencyCode>,
) -> Result<Option<CurrencyCode>, CommandFailed<WriteRefusal>> {
    match active {
        Some(former) if currency.state == CurrencyState::Active && former != currency.code => {
            connection
                .execute(
                    "UPDATE currencies SET state = 'offered' WHERE code = ?1",
                    [former.as_str()],
                )
                .map_err(storage)?;
            Ok(Some(former))
        }
        _ => Ok(None),
    }
}

/// Brings Koha's currencies (item 7): a code the Elzevir already has stays as it is, a
/// new one is added, the active one first so the library has its own currency, and each
/// Koha name is kept beside its code. Running the switch again adds nothing.
fn migrate(
    connection: &Connection,
    batch: &KohaCurrenciesBatch,
) -> Result<CurrencyOutput, CommandFailed<WriteRefusal>> {
    let mut done = KohaCurrenciesMigrated::default();
    for koha in &batch.currencies {
        let code = koha.currency.code;
        if state_of(connection, code)?.is_some() {
            done.kept += 1;
        } else {
            if let CurrencyOutput::Saved {
                former_active: Some(_),
                ..
            } = add(connection, &koha.currency)?
            {
                done.replaced_active = true;
            }
            done.added += 1;
        }
        connection
            .execute(
                "INSERT OR REPLACE INTO koha_currencies (koha_name, code) VALUES (?1, ?2)",
                params![koha.koha_name, code.as_str()],
            )
            .map_err(storage)?;
    }
    Ok(CurrencyOutput::KohaMigrated(done))
}

fn delete(
    connection: &Connection,
    code: CurrencyCode,
) -> Result<CurrencyOutput, CommandFailed<WriteRefusal>> {
    match state_of(connection, code)? {
        None => Err(refused(CurrencyChangeRefusal::Unknown(code))),
        Some(CurrencyState::Active) => Err(refused(CurrencyChangeRefusal::ActiveDeleted)),
        Some(_) => {
            let in_use = connection
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM suggestion_costs WHERE currency = ?1)
                         OR EXISTS(SELECT 1 FROM vendor_purchasing
                             WHERE list_currency = ?1 OR invoice_currency = ?1)
                         OR EXISTS(SELECT 1 FROM order_lines WHERE currency = ?1)
                         OR EXISTS(SELECT 1 FROM order_line_receipts
                             WHERE invoice_currency = ?1)",
                    [code.as_str()],
                    |row| row.get::<_, bool>(0),
                )
                .map_err(storage)?;
            if in_use {
                return Err(refused(CurrencyChangeRefusal::InUse(code)));
            }
            connection
                .execute("DELETE FROM currencies WHERE code = ?1", [code.as_str()])
                .map_err(storage)?;
            Ok(CurrencyOutput::Deleted(code))
        }
    }
}

fn state_of(
    connection: &Connection,
    code: CurrencyCode,
) -> Result<Option<CurrencyState>, CommandFailed<WriteRefusal>> {
    let name: Option<String> = connection
        .query_row(
            "SELECT state FROM currencies WHERE code = ?1",
            [code.as_str()],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?;
    Ok(name.as_deref().and_then(CurrencyState::from_name))
}

fn active(connection: &Connection) -> Result<Option<CurrencyCode>, CommandFailed<WriteRefusal>> {
    let code: Option<String> = connection
        .query_row(
            "SELECT code FROM currencies WHERE state = 'active'",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?;
    // The table's CHECK admits only three capital letters, and the writer only stores
    // listed codes; an unlisted one would come from outside the writer.
    Ok(code.and_then(|code| CurrencyCode::parse(&code).ok()))
}

/// Every currency: the active one first, then the others by code.
pub(crate) fn read_currencies(connection: &Connection) -> Result<Vec<Currency>, rusqlite::Error> {
    let mut statement = connection.prepare(
        "SELECT code, symbol, symbol_first, symbol_space, rate, state FROM currencies
         ORDER BY state <> 'active', code",
    )?;
    statement
        .query_map([], currency_row)?
        .collect::<Result<_, _>>()
}

/// The currencies the switch brought, by Koha's name (item 7), for `verify-koha`.
pub(crate) fn koha_currencies(
    connection: &Connection,
) -> Result<std::collections::BTreeMap<String, Currency>, rusqlite::Error> {
    let mut statement = connection.prepare(
        "SELECT c.code, c.symbol, c.symbol_first, c.symbol_space, c.rate, c.state, k.koha_name
         FROM koha_currencies k JOIN currencies c ON c.code = k.code",
    )?;
    statement
        .query_map([], |row| Ok((row.get(6)?, currency_row(row)?)))?
        .collect()
}

fn currency_row(row: &Row<'_>) -> Result<Currency, rusqlite::Error> {
    let bad = |column: usize, error: String| {
        rusqlite::Error::FromSqlConversionFailure(column, Type::Text, error.into())
    };
    let code: String = row.get(0)?;
    let state: String = row.get(5)?;
    Ok(Currency {
        code: CurrencyCode::parse(&code).map_err(|error| bad(0, error.to_string()))?,
        symbol: row.get(1)?,
        symbol_first: row.get(2)?,
        symbol_space: row.get(3)?,
        rate: ExchangeRate::from_scaled(row.get(4)?).map_err(|error| bad(4, error.to_string()))?,
        state: CurrencyState::from_name(&state).ok_or_else(|| bad(5, state.clone()))?,
    })
}

fn unavailable(error: &impl std::fmt::Display) -> CurrenciesError {
    CurrenciesError::Unavailable(error.to_string())
}

impl Currencies for ElzevirStore {
    fn currencies(&self) -> Result<Vec<Currency>, CurrenciesError> {
        self.readers()
            .read(read_currencies)
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn change(
        &self,
        actor: StaffId,
        command: CurrencyCommand,
    ) -> Result<CurrencyOutput, CurrenciesError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::Currencies(command))
            .map_err(|error| match error {
                SubmitError::Busy => CurrenciesError::Busy,
                SubmitError::Closed => unavailable(&error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::Currencies(output)) => Ok(output),
            Ok(_) => Err(CurrenciesError::Unavailable(
                "the writer answered with another result".to_owned(),
            )),
            Err(CommandFailed::Rejected(WriteRefusal::Currencies(refusal))) => {
                Err(CurrenciesError::Refused(refusal))
            }
            Err(failure) => Err(unavailable(&failure)),
        }
    }
}
