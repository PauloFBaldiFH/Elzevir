// SPDX-License-Identifier: GPL-3.0-or-later
//! The vendors' contracts on SQLite (docs/specs/acquisitions/vendors.md, items 21 and 22).
//!
//! The rules of one contract are checked by [`ContractDraft::checked`]; the vendor and the
//! contract are found here, in the command's transaction.

use elzevir_app::commands::WriteRefusal;
use elzevir_app::vendors::{
    ContractId, StoredContract, VendorChangeRefusal, VendorId, VendorOutput,
};
use elzevir_domain::acquisitions::contract::{Contract, ContractDraft};
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, Row, params};

use crate::{CommandFailed, StoreError};

fn refused(refusal: VendorChangeRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Vendors(refusal))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

fn checked(draft: &ContractDraft) -> Result<Contract, CommandFailed<WriteRefusal>> {
    draft
        .clone()
        .checked()
        .map_err(|refusal| refused(refusal.into()))
}

/// Adds a contract to vendor `vendor` (item 22).
pub(crate) fn add(
    connection: &Connection,
    vendor: VendorId,
    draft: &ContractDraft,
) -> Result<VendorOutput, CommandFailed<WriteRefusal>> {
    let contract = checked(draft)?;
    let exists: bool = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM vendors WHERE id = ?1)",
            [vendor.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if !exists {
        return Err(refused(VendorChangeRefusal::Unknown(vendor)));
    }
    connection
        .execute(
            "INSERT INTO vendor_contracts (vendor_id, name, description, start_day, end_day)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                vendor.0,
                contract.name,
                contract.description,
                contract.start.to_string(),
                contract.end.to_string(),
            ],
        )
        .map_err(storage)?;
    Ok(VendorOutput::ContractSaved(ContractId(
        connection.last_insert_rowid(),
    )))
}

/// Saves contract `id` (item 22).
pub(crate) fn edit(
    connection: &Connection,
    id: ContractId,
    draft: &ContractDraft,
) -> Result<VendorOutput, CommandFailed<WriteRefusal>> {
    let contract = checked(draft)?;
    let changed = connection
        .execute(
            "UPDATE vendor_contracts SET name = ?2, description = ?3, start_day = ?4,
                 end_day = ?5
             WHERE id = ?1",
            params![
                id.0,
                contract.name,
                contract.description,
                contract.start.to_string(),
                contract.end.to_string(),
            ],
        )
        .map_err(storage)?;
    if changed == 0 {
        return Err(refused(VendorChangeRefusal::UnknownContract(id)));
    }
    Ok(VendorOutput::ContractSaved(id))
}

/// Deletes contract `id` (item 22). Baskets name contracts from task 11.4 on, which adds
/// the refusal that counts them.
pub(crate) fn delete(
    connection: &Connection,
    id: ContractId,
) -> Result<VendorOutput, CommandFailed<WriteRefusal>> {
    let baskets = crate::baskets::baskets_of_contract(connection, id).map_err(storage)?;
    if baskets > 0 {
        return Err(refused(VendorChangeRefusal::ContractInUse { baskets }));
    }
    let periods =
        crate::online_collection::periods_of_contract(connection, id.0).map_err(storage)?;
    if periods > 0 {
        return Err(refused(VendorChangeRefusal::ContractOfAgreement {
            periods,
        }));
    }
    let changed = connection
        .execute("DELETE FROM vendor_contracts WHERE id = ?1", [id.0])
        .map_err(storage)?;
    if changed == 0 {
        return Err(refused(VendorChangeRefusal::UnknownContract(id)));
    }
    // Its Koha number goes too, so a contract that later takes the same row number is not
    // taken for it (item 25.6).
    connection
        .execute(
            "DELETE FROM koha_keys WHERE kind = ?1 AND local_id = ?2",
            params![crate::koha_vendors::CONTRACT_KEY, id.0],
        )
        .map_err(storage)?;
    Ok(VendorOutput::ContractDeleted(id))
}

/// The contracts of vendor `vendor`, by start day, then name, then number (item 23).
pub(crate) fn read_contracts(
    connection: &Connection,
    vendor: VendorId,
) -> Result<Vec<StoredContract>, rusqlite::Error> {
    let mut statement = connection.prepare(
        "SELECT id, vendor_id, name, description, start_day, end_day FROM vendor_contracts
         WHERE vendor_id = ?1 ORDER BY start_day, name COLLATE NOCASE, id",
    )?;
    statement.query_map([vendor.0], contract_row)?.collect()
}

fn contract_row(row: &Row<'_>) -> Result<StoredContract, rusqlite::Error> {
    let day = |column: usize| -> Result<Date, rusqlite::Error> {
        let text: String = row.get(column)?;
        text.parse::<Date>().map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(column, Type::Text, error.to_string().into())
        })
    };
    Ok(StoredContract {
        id: ContractId(row.get(0)?),
        vendor: VendorId(row.get(1)?),
        contract: Contract {
            name: row.get(2)?,
            description: row.get(3)?,
            start: day(4)?,
            end: day(5)?,
        },
    })
}
