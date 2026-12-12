// SPDX-License-Identifier: GPL-3.0-or-later
//! The vendor registry on SQLite (docs/specs/acquisitions/vendors.md, items 1 to 8).
//!
//! The rules of one vendor are checked by [`Vendor::checked`]; the version read is checked
//! here, in the command's transaction, and a vendor's contacts are replaced together, as
//! Koha's `Bookseller::contacts` does.

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::staff::StaffId;
use elzevir_app::vendors::{
    StoredVendor, VendorChangeRefusal, VendorCommand, VendorId, VendorLine, VendorOutput, Vendors,
    VendorsError,
};
use elzevir_domain::acquisitions::vendor::{Contact, Vendor};
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

type Applied = Result<WriteOutput, CommandFailed<WriteRefusal>>;

fn refused(refusal: VendorChangeRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Vendors(refusal))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// Applies a vendor command.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &VendorCommand) -> Applied {
    let connection = tx.connection();
    let output = match command {
        VendorCommand::Add(vendor) => add(connection, vendor)?,
        VendorCommand::Edit {
            id,
            row_version,
            vendor,
        } => edit(connection, *id, *row_version, vendor)?,
        VendorCommand::Delete { id, row_version } => delete(connection, *id, *row_version)?,
        VendorCommand::MigrateKoha(koha) => crate::koha_vendors::migrate(connection, koha)?,
    };
    Ok(WriteOutput::Vendors(output))
}

fn checked(vendor: &Vendor) -> Result<Vendor, CommandFailed<WriteRefusal>> {
    vendor
        .clone()
        .checked()
        .map_err(|refusal| refused(refusal.into()))
}

fn add(
    connection: &Connection,
    vendor: &Vendor,
) -> Result<VendorOutput, CommandFailed<WriteRefusal>> {
    let id = insert(connection, vendor)?;
    Ok(VendorOutput::Saved { id, row_version: 1 })
}

/// Checks a new vendor and writes it with its contacts, at version 1.
pub(crate) fn insert(
    connection: &Connection,
    vendor: &Vendor,
) -> Result<VendorId, CommandFailed<WriteRefusal>> {
    let vendor = checked(vendor)?;
    connection
        .execute(
            "INSERT INTO vendors (name, active, notes) VALUES (?1, ?2, ?3)",
            params![vendor.name, vendor.active, vendor.notes],
        )
        .map_err(storage)?;
    let id = VendorId(connection.last_insert_rowid());
    write_contacts(connection, id, &vendor.contacts)?;
    Ok(id)
}

fn edit(
    connection: &Connection,
    id: VendorId,
    row_version: i64,
    vendor: &Vendor,
) -> Result<VendorOutput, CommandFailed<WriteRefusal>> {
    let vendor = checked(vendor)?;
    current(connection, id, row_version)?;
    connection
        .execute(
            "UPDATE vendors SET name = ?2, active = ?3, notes = ?4, row_version = row_version + 1
             WHERE id = ?1",
            params![id.0, vendor.name, vendor.active, vendor.notes],
        )
        .map_err(storage)?;
    connection
        .execute("DELETE FROM vendor_contacts WHERE vendor_id = ?1", [id.0])
        .map_err(storage)?;
    write_contacts(connection, id, &vendor.contacts)?;
    Ok(VendorOutput::Saved {
        id,
        row_version: row_version + 1,
    })
}

fn delete(
    connection: &Connection,
    id: VendorId,
    row_version: i64,
) -> Result<VendorOutput, CommandFailed<WriteRefusal>> {
    current(connection, id, row_version)?;
    let subscriptions: i64 = connection
        .query_row(
            "SELECT count(*) FROM subscription_vendors WHERE vendor_id = ?1",
            [id.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if subscriptions > 0 {
        return Err(refused(VendorChangeRefusal::InUse {
            subscriptions: usize::try_from(subscriptions).unwrap_or(usize::MAX),
        }));
    }
    // The contacts go with it, by the foreign key (item 7). Its Koha number goes too, so
    // a vendor that later takes the same row number is not taken for it (item 13).
    connection
        .execute("DELETE FROM vendors WHERE id = ?1", [id.0])
        .map_err(storage)?;
    connection
        .execute(
            "DELETE FROM koha_keys WHERE kind = ?1 AND local_id = ?2",
            params![crate::koha_vendors::VENDOR_KEY, id.0],
        )
        .map_err(storage)?;
    Ok(VendorOutput::Deleted(id))
}

/// Refuses an unknown vendor, or one changed since `row_version` was read (item 5).
fn current(
    connection: &Connection,
    id: VendorId,
    row_version: i64,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let stored: Option<i64> = connection
        .query_row(
            "SELECT row_version FROM vendors WHERE id = ?1",
            [id.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?;
    match stored {
        None => Err(refused(VendorChangeRefusal::Unknown(id))),
        Some(stored) if stored != row_version => Err(refused(VendorChangeRefusal::Stale)),
        Some(_) => Ok(()),
    }
}

fn write_contacts(
    connection: &Connection,
    id: VendorId,
    contacts: &[Contact],
) -> Result<(), CommandFailed<WriteRefusal>> {
    let mut statement = connection
        .prepare(
            "INSERT INTO vendor_contacts (vendor_id, place, name, position, phone, other_phone,
                 email, notes, serial_claims, serials_primary)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        )
        .map_err(storage)?;
    for (place, contact) in contacts.iter().enumerate() {
        statement
            .execute(params![
                id.0,
                i64::try_from(place).unwrap_or(i64::MAX),
                contact.name,
                contact.position,
                contact.phone,
                contact.other_phone,
                contact.email,
                contact.notes,
                contact.serial_claims,
                contact.serials_primary,
            ])
            .map_err(storage)?;
    }
    Ok(())
}

fn read_vendors(connection: &Connection) -> Result<Vec<VendorLine>, rusqlite::Error> {
    let mut statement = connection.prepare(
        "SELECT v.id, v.name, v.active,
                (SELECT count(*) FROM vendor_contacts c WHERE c.vendor_id = v.id)
         FROM vendors v ORDER BY v.name COLLATE NOCASE, v.id",
    )?;
    statement
        .query_map([], |row| {
            Ok(VendorLine {
                id: VendorId(row.get(0)?),
                name: row.get(1)?,
                active: row.get(2)?,
                contacts: row.get(3)?,
            })
        })?
        .collect()
}

fn read_vendor(
    connection: &Connection,
    id: VendorId,
) -> Result<Option<StoredVendor>, rusqlite::Error> {
    let Some((name, active, notes, row_version)) = connection
        .query_row(
            "SELECT name, active, notes, row_version FROM vendors WHERE id = ?1",
            [id.0],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?
    else {
        return Ok(None);
    };
    let mut statement = connection.prepare(
        "SELECT name, position, phone, other_phone, email, notes, serial_claims,
                serials_primary
         FROM vendor_contacts WHERE vendor_id = ?1 ORDER BY place",
    )?;
    let contacts = statement
        .query_map([id.0], contact_row)?
        .collect::<Result<_, _>>()?;
    Ok(Some(StoredVendor {
        id,
        row_version,
        vendor: Vendor {
            name,
            active,
            notes,
            contacts,
        },
    }))
}

fn contact_row(row: &Row<'_>) -> Result<Contact, rusqlite::Error> {
    Ok(Contact {
        name: row.get(0)?,
        position: row.get(1)?,
        phone: row.get(2)?,
        other_phone: row.get(3)?,
        email: row.get(4)?,
        notes: row.get(5)?,
        serial_claims: row.get(6)?,
        serials_primary: row.get(7)?,
    })
}

fn unavailable(error: &impl std::fmt::Display) -> VendorsError {
    VendorsError::Unavailable(error.to_string())
}

impl Vendors for ElzevirStore {
    fn vendors(&self) -> Result<Vec<VendorLine>, VendorsError> {
        self.readers()
            .read(read_vendors)
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn vendor(&self, id: VendorId) -> Result<Option<StoredVendor>, VendorsError> {
        self.readers()
            .read(|connection| read_vendor(connection, id))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn change(&self, actor: StaffId, command: VendorCommand) -> Result<VendorOutput, VendorsError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::Vendors(command))
            .map_err(|error| match error {
                SubmitError::Busy => VendorsError::Busy,
                SubmitError::Closed => unavailable(&error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::Vendors(output)) => Ok(output),
            Ok(_) => Err(VendorsError::Unavailable(
                "the writer answered with another result".to_owned(),
            )),
            Err(CommandFailed::Rejected(WriteRefusal::Vendors(refusal))) => {
                Err(VendorsError::Refused(refusal))
            }
            Err(failure) => Err(unavailable(&failure)),
        }
    }
}
