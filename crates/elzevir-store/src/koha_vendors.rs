// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's vendors written by the switch (docs/specs/acquisitions/vendors.md, items 13 and
//! 25). Koha's `aqbooksellers.id` stays in `koha_keys`, kind 15, never in the rows.
//!
//! The plan already fitted each vendor to the registry's rules; the writer still checks
//! them, so a vendor the switch brings is one staff could have saved. The writer adds what
//! only storage knows: the currencies the currency switch kept, and the payment methods
//! missing from the library's list.

use elzevir_app::commands::WriteRefusal;
use elzevir_app::koha_migration::KohaVendor;
use elzevir_app::koha_verify::FoundContract;
use elzevir_app::vendors::{VendorId, VendorOutput, VendorSwitched};
use elzevir_domain::acquisitions::contract::Contract;
use elzevir_domain::acquisitions::currency::CurrencyCode;
use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::acquisitions::vendor::Vendor;
use rusqlite::{Connection, OptionalExtension, params};

use crate::{CommandFailed, StoreError};

/// `koha_keys.kind` of a vendor.
pub(crate) const VENDOR_KEY: i64 = 15;

/// `koha_keys.kind` of a vendor's contract, by `aqcontract.contractnumber` (item 25.6).
pub(crate) const CONTRACT_KEY: i64 = 25;

type Written<T> = Result<T, CommandFailed<WriteRefusal>>;

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// The vendor an earlier switch brought, if it is still there.
fn earlier(connection: &Connection, koha_id: u64) -> Written<Option<i64>> {
    connection
        .query_row(
            "SELECT v.id FROM koha_keys k JOIN vendors v ON v.id = k.local_id
             WHERE k.kind = ?1 AND k.koha_key = ?2",
            params![VENDOR_KEY, koha_id.to_string()],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)
}

/// The currency a Koha name became in the currency switch, unless it is archived
/// (item 25.2): a new vendor cannot name an archived currency.
fn currency(
    connection: &Connection,
    koha_name: Option<&str>,
    fitted: &mut VendorSwitched,
) -> Written<Option<CurrencyCode>> {
    let Some(koha_name) = koha_name else {
        return Ok(None);
    };
    let code: Option<String> = connection
        .query_row(
            "SELECT c.code FROM koha_currencies k JOIN currencies c ON c.code = k.code
             WHERE k.koha_name = ?1 AND c.state <> 'archived'",
            [koha_name],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?;
    let code = code.and_then(|code| CurrencyCode::parse(&code).ok());
    fitted.currencies_left += usize::from(code.is_none());
    Ok(code)
}

/// Adds to the library's list each payment method it does not have, ignoring case
/// (item 25.3). Compared in Rust, as the list's own commands do: SQLite's `NOCASE` folds
/// only ASCII letters.
fn add_payment_methods(
    connection: &Connection,
    purchasing: &Purchasing,
    fitted: &mut VendorSwitched,
) -> Written<()> {
    if purchasing.payment_methods.is_empty() {
        return Ok(());
    }
    let mut known: Vec<String> = {
        let mut statement = connection
            .prepare("SELECT name FROM payment_methods")
            .map_err(storage)?;
        statement
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(storage)?
            .map(|name| name.map(|name| name.to_lowercase()))
            .collect::<Result<_, _>>()
            .map_err(storage)?
    };
    for name in &purchasing.payment_methods {
        let key = name.to_lowercase();
        if !known.contains(&key) {
            connection
                .execute("INSERT INTO payment_methods (name) VALUES (?1)", [name])
                .map_err(storage)?;
            fitted.methods_added += 1;
            known.push(key);
        }
    }
    Ok(())
}

/// Writes one Koha vendor with its contacts; a vendor an earlier switch brought gets only
/// its empty acquisitions fields filled (item 25).
pub(crate) fn migrate(connection: &Connection, koha: &KohaVendor) -> Written<VendorOutput> {
    let mut fitted = VendorSwitched::default();
    let mut purchasing = koha.vendor.purchasing.clone();
    purchasing.list_currency = currency(connection, koha.list_currency.as_deref(), &mut fitted)?;
    purchasing.invoice_currency =
        currency(connection, koha.invoice_currency.as_deref(), &mut fitted)?;
    if let Some(id) = earlier(connection, koha.koha_id)? {
        let id = VendorId(id);
        fitted.contacts_kept = koha.contacts_with_acquisitions();
        if let Some(filled) = fill(connection, id, &purchasing)? {
            add_payment_methods(connection, &filled, &mut fitted)?;
            crate::vendors::replace_purchasing(connection, id, &filled)?;
            fitted.filled = true;
        }
        add_contracts(connection, id, koha, &mut fitted)?;
        return Ok(VendorOutput::Switched {
            id,
            again: true,
            fitted,
        });
    }
    add_payment_methods(connection, &purchasing, &mut fitted)?;
    let mut vendor = koha.vendor.clone();
    vendor.purchasing = purchasing;
    let id = crate::vendors::insert(connection, &vendor)?;
    connection
        .execute(
            "INSERT OR REPLACE INTO koha_keys (kind, koha_key, local_id) VALUES (?1, ?2, ?3)",
            params![VENDOR_KEY, koha.koha_id.to_string(), id.0],
        )
        .map_err(storage)?;
    add_contracts(connection, id, koha, &mut fitted)?;
    Ok(VendorOutput::Switched {
        id,
        again: false,
        fitted,
    })
}

/// The fields of vendor `id` with its empty ones taken from Koha's, if Koha fills any.
fn fill(connection: &Connection, id: VendorId, koha: &Purchasing) -> Written<Option<Purchasing>> {
    let fresh: bool = connection
        .query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM vendor_purchasing WHERE vendor_id = ?1)",
            [id.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    let Some(stored) = crate::vendors::read_vendor(connection, id).map_err(storage)? else {
        return Ok(None);
    };
    Ok(KohaVendor::filled(&stored.vendor.purchasing, koha, fresh))
}

/// Adds to vendor `id` each Koha contract an earlier switch did not bring, keeping its Koha
/// number (item 25.6).
fn add_contracts(
    connection: &Connection,
    id: VendorId,
    koha: &KohaVendor,
    fitted: &mut VendorSwitched,
) -> Written<()> {
    for contract in &koha.contracts {
        let brought: bool = connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM koha_keys k
                     JOIN vendor_contracts c ON c.id = k.local_id
                     WHERE k.kind = ?1 AND k.koha_key = ?2 AND c.vendor_id = ?3)",
                params![CONTRACT_KEY, contract.koha_id.to_string(), id.0],
                |row| row.get(0),
            )
            .map_err(storage)?;
        if brought {
            continue;
        }
        let VendorOutput::ContractSaved(saved) =
            crate::vendor_contracts::add(connection, id, &contract.contract)?
        else {
            // `add` answers only `ContractSaved`; any other answer writes no key.
            continue;
        };
        connection
            .execute(
                "INSERT OR REPLACE INTO koha_keys (kind, koha_key, local_id) VALUES (?1, ?2, ?3)",
                params![CONTRACT_KEY, contract.koha_id.to_string(), saved.0],
            )
            .map_err(storage)?;
        fitted.contracts_added += 1;
    }
    Ok(())
}

/// The vendors the switch brought, by Koha's `id`, for `verify-koha` (item 26).
pub(crate) fn koha_vendors(
    connection: &Connection,
) -> Result<std::collections::BTreeMap<String, Vendor>, StoreError> {
    let mut statement = connection.prepare(
        "SELECT k.koha_key, v.id FROM koha_keys k JOIN vendors v ON v.id = k.local_id
         WHERE k.kind = ?1",
    )?;
    let keyed = statement
        .query_map([VENDOR_KEY], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut vendors = std::collections::BTreeMap::new();
    for (number, id) in keyed {
        if let Some(stored) = crate::vendors::read_vendor(connection, VendorId(id))? {
            vendors.insert(number, stored.vendor);
        }
    }
    Ok(vendors)
}

/// The contracts the switch brought, by `contractnumber`, with their vendor's Koha `id`
/// when it has one, for `verify-koha` (item 26).
pub(crate) fn koha_contracts(
    connection: &Connection,
) -> Result<std::collections::BTreeMap<String, FoundContract>, StoreError> {
    let mut statement = connection.prepare(
        "SELECT k.koha_key, c.id, c.vendor_id, c.name, c.description, c.start_day, c.end_day,
                (SELECT v.koha_key FROM koha_keys v WHERE v.kind = ?2 AND v.local_id = c.vendor_id)
         FROM koha_keys k JOIN vendor_contracts c ON c.id = k.local_id
         WHERE k.kind = ?1",
    )?;
    let rows = statement
        .query_map(params![CONTRACT_KEY, VENDOR_KEY], |row| {
            let day = |index: usize| -> rusqlite::Result<jiff::civil::Date> {
                let text: String = row.get(index)?;
                text.parse().map_err(|error: jiff::Error| {
                    rusqlite::Error::FromSqlConversionFailure(
                        index,
                        rusqlite::types::Type::Text,
                        error.into(),
                    )
                })
            };
            Ok((
                row.get::<_, String>(0)?,
                FoundContract {
                    vendor: row.get(7)?,
                    contract: Contract {
                        name: row.get(3)?,
                        description: row.get(4)?,
                        start: day(5)?,
                        end: day(6)?,
                    },
                },
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}
