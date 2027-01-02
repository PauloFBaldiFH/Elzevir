// SPDX-License-Identifier: GPL-3.0-or-later
//! The vendor registry on SQLite (docs/specs/acquisitions/vendors.md, items 1 to 8 and 14 to
//! 20); the contracts of items 21 and 22 are in [`crate::vendor_contracts`].
//!
//! The rules of one vendor are checked by [`Vendor::checked`]; the version read and the
//! currencies are checked here, in the command's transaction, and a vendor's contacts,
//! payment methods and other names are replaced together, as Koha's `Bookseller::contacts`
//! and `aliases` do.

use std::collections::BTreeMap;

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::staff::StaffId;
use elzevir_app::vendors::{
    PaymentMethod, PaymentMethodChange, PaymentMethodId, StoredContract, StoredVendor,
    VendorChangeRefusal, VendorCommand, VendorId, VendorLine, VendorOutput, Vendors, VendorsError,
};
use elzevir_domain::acquisitions::currency::CurrencyCode;
use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::acquisitions::rate::{Discount, TaxRate};
use elzevir_domain::acquisitions::vendor::{Contact, Vendor, VendorRefusal};
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::next_id::next_id;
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
        VendorCommand::NameItemSources => VendorOutput::ItemSourcesNamed(
            crate::item_origin::name_vendors(connection).map_err(storage)?,
        ),
        VendorCommand::MigrateKoha(koha) => crate::koha_vendors::migrate(connection, koha)?,
        VendorCommand::ChangePaymentMethod(change) => {
            change_payment_method(connection, change)?;
            VendorOutput::PaymentMethodChanged
        }
        VendorCommand::AddContract { vendor, contract } => {
            crate::vendor_contracts::add(connection, *vendor, contract)?
        }
        VendorCommand::EditContract { id, contract } => {
            crate::vendor_contracts::edit(connection, *id, contract)?
        }
        VendorCommand::DeleteContract(id) => crate::vendor_contracts::delete(connection, *id)?,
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
    let vendor = checked(vendor)?;
    check_payment_methods(connection, &vendor.purchasing, None)?;
    let id = insert(connection, &vendor)?;
    Ok(VendorOutput::Saved { id, row_version: 1 })
}

/// Checks a new vendor and writes it with its contacts, at version 1.
pub(crate) fn insert(
    connection: &Connection,
    vendor: &Vendor,
) -> Result<VendorId, CommandFailed<WriteRefusal>> {
    let vendor = checked(vendor)?;
    check_currencies(connection, &vendor.purchasing, None)?;
    connection
        .execute(
            concat!(
                "INSERT INTO vendors (id, name, active, notes) VALUES (",
                next_id!(vendors),
                ", ?1, ?2, ?3)"
            ),
            params![vendor.name, vendor.active, vendor.notes],
        )
        .map_err(storage)?;
    let id = VendorId(connection.last_insert_rowid());
    write_purchasing(connection, id, &vendor.purchasing)?;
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
    check_currencies(connection, &vendor.purchasing, Some(id))?;
    check_payment_methods(connection, &vendor.purchasing, Some(id))?;
    connection
        .execute(
            "UPDATE vendors SET name = ?2, active = ?3, notes = ?4, row_version = row_version + 1
             WHERE id = ?1",
            params![id.0, vendor.name, vendor.active, vendor.notes],
        )
        .map_err(storage)?;
    for table in [
        "DELETE FROM vendor_contact_acquisitions WHERE vendor_id = ?1",
        "DELETE FROM vendor_contacts WHERE vendor_id = ?1",
        "DELETE FROM vendor_payment_methods WHERE vendor_id = ?1",
        "DELETE FROM vendor_other_names WHERE vendor_id = ?1",
    ] {
        connection.execute(table, [id.0]).map_err(storage)?;
    }
    write_purchasing(connection, id, &vendor.purchasing)?;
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
    let baskets = crate::baskets::baskets_of_vendor(connection, id).map_err(storage)?;
    if baskets > 0 {
        return Err(refused(VendorChangeRefusal::HasBaskets { baskets }));
    }
    let invoices = crate::invoices::count_for_vendor(connection, id).map_err(storage)?;
    if invoices > 0 {
        return Err(refused(VendorChangeRefusal::HasInvoices { invoices }));
    }
    let count = crate::online_collection::of_vendor(connection, id.0).map_err(storage)?;
    if count > 0 {
        return Err(refused(VendorChangeRefusal::HasOnline { count }));
    }
    let count = crate::edi::connections_of_vendor(connection, id).map_err(storage)?;
    if count > 0 {
        return Err(refused(VendorChangeRefusal::HasEdi { count }));
    }
    // The contacts and contracts go with it, by the foreign key (item 7). Its Koha number
    // and its contracts' go too, so a vendor or contract that later takes the same row
    // number is not taken for it (items 13 and 25.6).
    connection
        .execute(
            "DELETE FROM koha_keys WHERE kind = ?1
                 AND local_id IN (SELECT id FROM vendor_contracts WHERE vendor_id = ?2)",
            params![crate::koha_vendors::CONTRACT_KEY, id.0],
        )
        .map_err(storage)?;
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

/// Refuses a currency the registry does not have, and an archived one that the vendor
/// `kept` did not already name (item 15).
fn check_currencies(
    connection: &Connection,
    purchasing: &Purchasing,
    kept: Option<VendorId>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    for code in [purchasing.list_currency, purchasing.invoice_currency]
        .into_iter()
        .flatten()
    {
        let state: Option<String> = connection
            .query_row(
                "SELECT state FROM currencies WHERE code = ?1",
                [code.as_str()],
                |row| row.get(0),
            )
            .optional()
            .map_err(storage)?;
        match state.as_deref() {
            None => return Err(refused(VendorChangeRefusal::UnknownCurrency(code))),
            Some("archived") if !names_currency(connection, kept, code)? => {
                return Err(refused(VendorChangeRefusal::ArchivedCurrency(code)));
            }
            Some(_) => {}
        }
    }
    Ok(())
}

fn names_currency(
    connection: &Connection,
    vendor: Option<VendorId>,
    code: CurrencyCode,
) -> Result<bool, CommandFailed<WriteRefusal>> {
    let Some(vendor) = vendor else {
        return Ok(false);
    };
    connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM vendor_purchasing WHERE vendor_id = ?1
                 AND (list_currency = ?2 OR invoice_currency = ?2))",
            params![vendor.0, code.as_str()],
            |row| row.get(0),
        )
        .map_err(storage)
}

/// Refuses a payment method that is neither on the library's list nor already named by
/// the vendor `kept`, so a hand-made request cannot invent one (item 18).
fn check_payment_methods(
    connection: &Connection,
    purchasing: &Purchasing,
    kept: Option<VendorId>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    if purchasing.payment_methods.is_empty() {
        return Ok(());
    }
    let mut known: Vec<String> = read_payment_methods(connection)
        .map_err(storage)?
        .into_iter()
        .map(|method| method.name.to_lowercase())
        .collect();
    if let Some(id) = kept {
        known.extend(
            names_of(
                connection,
                "SELECT name FROM vendor_payment_methods WHERE vendor_id = ?1 ORDER BY place",
                id,
            )
            .map_err(storage)?
            .into_iter()
            .map(|name| name.to_lowercase()),
        );
    }
    for name in &purchasing.payment_methods {
        if !known.contains(&name.to_lowercase()) {
            return Err(refused(VendorChangeRefusal::UnlistedPaymentMethod));
        }
    }
    Ok(())
}

/// Whether another method than `id` has `name` (names.md, item 3).
fn method_taken(
    connection: &Connection,
    name: &str,
    id: Option<PaymentMethodId>,
) -> Result<bool, CommandFailed<WriteRefusal>> {
    let register = "SELECT id, name FROM payment_methods";
    crate::names::taken(connection, register, [], name, id.map(|id| id.0)).map_err(storage)
}

/// Adds, renames or removes a payment method (item 18), as the suggestion reasons.
fn change_payment_method(
    connection: &Connection,
    change: &PaymentMethodChange,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let change = change.clone().checked().map_err(refused)?;
    let changed = match &change {
        PaymentMethodChange::Add { name } => {
            if method_taken(connection, name, None)? {
                return Err(refused(VendorChangeRefusal::PaymentMethodTaken));
            }
            connection.execute("INSERT INTO payment_methods (name) VALUES (?1)", [name])
        }
        PaymentMethodChange::Rename { id, name } => {
            if method_taken(connection, name, Some(*id))? {
                return Err(refused(VendorChangeRefusal::PaymentMethodTaken));
            }
            connection.execute(
                "UPDATE payment_methods SET name = ?2 WHERE id = ?1",
                params![id.0, name],
            )
        }
        PaymentMethodChange::Remove { id } => {
            connection.execute("DELETE FROM payment_methods WHERE id = ?1", [id.0])
        }
    }
    .map_err(storage)?;
    if changed == 0 {
        return Err(refused(VendorChangeRefusal::UnknownPaymentMethod));
    }
    Ok(())
}

fn read_payment_methods(connection: &Connection) -> Result<Vec<PaymentMethod>, rusqlite::Error> {
    let mut statement = connection
        .prepare("SELECT id, name FROM payment_methods ORDER BY name COLLATE NAMES, id")?;
    statement
        .query_map([], |row| {
            Ok(PaymentMethod {
                id: PaymentMethodId(row.get(0)?),
                name: row.get(1)?,
            })
        })?
        .collect()
}

/// Replaces the acquisitions fields and lists of vendor `id`, checked against its name,
/// and moves its version on (item 25: the switch fills an earlier vendor's empty fields).
pub(crate) fn replace_purchasing(
    connection: &Connection,
    id: VendorId,
    purchasing: &Purchasing,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let name: String = connection
        .query_row("SELECT name FROM vendors WHERE id = ?1", [id.0], |row| {
            row.get(0)
        })
        .map_err(storage)?;
    let purchasing = purchasing.clone().checked(&name).map_err(|refusal| {
        refused(VendorChangeRefusal::Invalid(VendorRefusal::Purchasing(
            refusal,
        )))
    })?;
    check_currencies(connection, &purchasing, Some(id))?;
    for table in [
        "DELETE FROM vendor_payment_methods WHERE vendor_id = ?1",
        "DELETE FROM vendor_other_names WHERE vendor_id = ?1",
        "UPDATE vendors SET row_version = row_version + 1 WHERE id = ?1",
    ] {
        connection.execute(table, [id.0]).map_err(storage)?;
    }
    write_purchasing(connection, id, &purchasing)
}

/// Writes the acquisitions fields of a vendor whose row exists, and its lists, which the
/// caller emptied (items 14 to 19).
fn write_purchasing(
    connection: &Connection,
    id: VendorId,
    purchasing: &Purchasing,
) -> Result<(), CommandFailed<WriteRefusal>> {
    connection
        .execute(
            "INSERT OR REPLACE INTO vendor_purchasing (vendor_id, postal_address,
                 physical_address, phone, fax, website, account_number, kind, list_currency,
                 invoice_currency, list_includes_tax, invoice_includes_tax, tax_rate, discount,
                 delivery_days)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                id.0,
                purchasing.postal_address,
                purchasing.physical_address,
                purchasing.phone,
                purchasing.fax,
                purchasing.website,
                purchasing.account_number,
                purchasing.kind,
                purchasing.list_currency.map(CurrencyCode::as_str),
                purchasing.invoice_currency.map(CurrencyCode::as_str),
                purchasing.list_includes_tax,
                purchasing.invoice_includes_tax,
                purchasing.tax_rate.map(TaxRate::ten_thousandths),
                purchasing.discount.map(Discount::ten_thousandths),
                purchasing.delivery_days,
            ],
        )
        .map_err(storage)?;
    for (sql, names) in [
        (
            "INSERT INTO vendor_payment_methods (vendor_id, place, name) VALUES (?1, ?2, ?3)",
            &purchasing.payment_methods,
        ),
        (
            "INSERT INTO vendor_other_names (vendor_id, place, name) VALUES (?1, ?2, ?3)",
            &purchasing.other_names,
        ),
    ] {
        let mut statement = connection.prepare(sql).map_err(storage)?;
        for (place, name) in names.iter().enumerate() {
            statement
                .execute(params![
                    id.0,
                    i64::try_from(place).unwrap_or(i64::MAX),
                    name
                ])
                .map_err(storage)?;
        }
    }
    Ok(())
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
    let mut acquisitions = connection
        .prepare(
            "INSERT INTO vendor_contact_acquisitions (vendor_id, place, fax, orders,
                 acquisitions_claims, acquisitions_primary)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )
        .map_err(storage)?;
    for (place, contact) in contacts.iter().enumerate() {
        let place = i64::try_from(place).unwrap_or(i64::MAX);
        statement
            .execute(params![
                id.0,
                place,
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
        acquisitions
            .execute(params![
                id.0,
                place,
                contact.fax,
                contact.orders,
                contact.acquisitions_claims,
                contact.acquisitions_primary,
            ])
            .map_err(storage)?;
    }
    Ok(())
}

fn read_vendors(connection: &Connection) -> Result<Vec<VendorLine>, rusqlite::Error> {
    let mut statement = connection.prepare(
        "SELECT v.id, v.name, v.active,
                (SELECT count(*) FROM vendor_contacts c WHERE c.vendor_id = v.id)
         FROM vendors v ORDER BY v.name COLLATE NAMES, v.id",
    )?;
    let mut lines = statement
        .query_map([], |row| {
            Ok(VendorLine {
                id: VendorId(row.get(0)?),
                name: row.get(1)?,
                active: row.get(2)?,
                contacts: row.get(3)?,
                other_names: Vec::new(),
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut other_names: BTreeMap<i64, Vec<String>> = BTreeMap::new();
    let mut statement = connection
        .prepare("SELECT vendor_id, name FROM vendor_other_names ORDER BY vendor_id, place")?;
    for row in statement.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get(1)?)))? {
        let (vendor, name) = row?;
        other_names.entry(vendor).or_default().push(name);
    }
    for line in &mut lines {
        line.other_names = other_names.remove(&line.id.0).unwrap_or_default();
    }
    Ok(lines)
}

pub(crate) fn read_vendor(
    connection: &Connection,
    id: VendorId,
) -> Result<Option<StoredVendor>, rusqlite::Error> {
    let Some((name, active, notes, row_version, mut purchasing)) = connection
        .query_row(
            "SELECT v.name, v.active, v.notes, v.row_version, p.postal_address,
                    p.physical_address, p.phone, p.fax, p.website, p.account_number, p.kind,
                    p.list_currency, p.invoice_currency, p.list_includes_tax,
                    p.invoice_includes_tax, p.tax_rate, p.discount, p.delivery_days,
                    p.vendor_id IS NOT NULL
             FROM vendors v LEFT JOIN vendor_purchasing p ON p.vendor_id = v.id
             WHERE v.id = ?1",
            [id.0],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    purchasing_row(row)?,
                ))
            },
        )
        .optional()?
    else {
        return Ok(None);
    };
    purchasing.payment_methods = names_of(
        connection,
        "SELECT name FROM vendor_payment_methods WHERE vendor_id = ?1 ORDER BY place",
        id,
    )?;
    purchasing.other_names = names_of(
        connection,
        "SELECT name FROM vendor_other_names WHERE vendor_id = ?1 ORDER BY place",
        id,
    )?;
    let mut statement = connection.prepare(
        "SELECT c.name, c.position, c.phone, c.other_phone, c.email, c.notes, c.serial_claims,
                c.serials_primary, coalesce(a.fax, ''), coalesce(a.orders, 0),
                coalesce(a.acquisitions_claims, 0), coalesce(a.acquisitions_primary, 0)
         FROM vendor_contacts c
         LEFT JOIN vendor_contact_acquisitions a
             ON a.vendor_id = c.vendor_id AND a.place = c.place
         WHERE c.vendor_id = ?1 ORDER BY c.place",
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
            purchasing,
        },
    }))
}

/// The acquisitions fields of a vendor row, from column 4 on, or those a new vendor starts
/// with when it has none (a vendor of task 10.4, item 15); a value the column checks
/// should have kept out reads as a conversion error.
fn purchasing_row(row: &Row<'_>) -> Result<Purchasing, rusqlite::Error> {
    if !row.get::<_, bool>(18)? {
        return Ok(Purchasing::new_vendor());
    }
    let currency = |index: usize| -> Result<Option<CurrencyCode>, rusqlite::Error> {
        row.get::<_, Option<String>>(index)?
            .map(|code| CurrencyCode::parse(&code))
            .transpose()
            .map_err(|error| {
                rusqlite::Error::FromSqlConversionFailure(
                    index,
                    rusqlite::types::Type::Text,
                    Box::new(error),
                )
            })
    };
    let rate = |index: usize, error: elzevir_domain::acquisitions::amount::NumberRefusal| {
        rusqlite::Error::FromSqlConversionFailure(
            index,
            rusqlite::types::Type::Integer,
            Box::new(error),
        )
    };
    Ok(Purchasing {
        postal_address: row.get(4)?,
        physical_address: row.get(5)?,
        phone: row.get(6)?,
        fax: row.get(7)?,
        website: row.get(8)?,
        account_number: row.get(9)?,
        kind: row.get(10)?,
        list_currency: currency(11)?,
        invoice_currency: currency(12)?,
        list_includes_tax: row.get(13)?,
        invoice_includes_tax: row.get(14)?,
        tax_rate: row
            .get::<_, Option<i64>>(15)?
            .map(TaxRate::try_from)
            .transpose()
            .map_err(|error| rate(15, error))?,
        discount: row
            .get::<_, Option<i64>>(16)?
            .map(Discount::try_from)
            .transpose()
            .map_err(|error| rate(16, error))?,
        delivery_days: row.get(17)?,
        payment_methods: Vec::new(),
        other_names: Vec::new(),
    })
}

/// The names that `sql` selects for one vendor, in their order.
fn names_of(
    connection: &Connection,
    sql: &str,
    id: VendorId,
) -> Result<Vec<String>, rusqlite::Error> {
    let mut statement = connection.prepare(sql)?;
    statement.query_map([id.0], |row| row.get(0))?.collect()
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
        fax: row.get(8)?,
        orders: row.get(9)?,
        acquisitions_claims: row.get(10)?,
        acquisitions_primary: row.get(11)?,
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

    fn payment_methods(&self) -> Result<Vec<PaymentMethod>, VendorsError> {
        self.readers()
            .read(read_payment_methods)
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn contracts(&self, vendor: VendorId) -> Result<Vec<StoredContract>, VendorsError> {
        self.readers()
            .read(|connection| crate::vendor_contracts::read_contracts(connection, vendor))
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
