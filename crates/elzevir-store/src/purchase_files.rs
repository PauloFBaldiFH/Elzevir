// SPDX-License-Identifier: GPL-3.0-or-later
//! The register of the documents of purchases on SQLite
//! (docs/specs/acquisitions/purchase-documents.md). Their bytes are in the digital
//! repository's storage, which asks here too before it forgets a file
//! (`repository::backup` and `MetadataStore::retains`).

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::invoices::InvoiceId;
use elzevir_app::purchase_files::{
    MAX_DOCUMENTS, NewPurchaseFile, PurchaseFile, PurchaseFileCommand, PurchaseFileId,
    PurchaseFileRefusal, PurchaseFileRegister, PurchaseFilesError, PurchaseOwner,
};
use elzevir_app::repository::{ObjectHash, ObjectInfo};
use elzevir_app::staff::StaffId;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, params};

use crate::baskets::Manager;
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

type Checked<T> = Result<T, CommandFailed<WriteRefusal>>;

fn refused(refusal: PurchaseFileRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::PurchaseFiles(refusal))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// The basket and the invoice of `owner`, as the table's two columns.
const fn columns(owner: PurchaseOwner) -> (Option<i64>, Option<i64>) {
    match owner {
        PurchaseOwner::Basket(id) => (Some(id.0), None),
        PurchaseOwner::Invoice(id) => (None, Some(id.0)),
    }
}

/// The rows of one owner; `?1` is a basket and `?2` an invoice, one of them NULL, which
/// equals nothing.
const OF_OWNER: &str = "(f.basket_id = ?1 OR f.invoice_id = ?2)";

/// Applies a change to the documents of a purchase.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &PurchaseFileCommand) -> Checked<WriteOutput> {
    let connection = tx.connection();
    let owner = command.owner();
    may_change(connection, tx.actor(), owner)?;
    match command {
        PurchaseFileCommand::Attach { file, .. } => attach(connection, tx.actor(), owner, file)?,
        PurchaseFileCommand::Detach { id, .. } => {
            let (basket, invoice) = columns(owner);
            let gone = connection
                .execute(
                    &format!("DELETE FROM purchase_files AS f WHERE {OF_OWNER} AND f.id = ?3"),
                    params![basket, invoice, id.0],
                )
                .map_err(storage)?;
            if gone == 0 {
                return Err(refused(PurchaseFileRefusal::Unknown));
            }
        }
    }
    Ok(WriteOutput::PurchaseFiles)
}

/// Refuses an unknown owner, or a basket that `actor` may not manage. An invoice has no
/// managers of its own: the permission of the command is enough.
fn may_change(connection: &Connection, actor: Option<i64>, owner: PurchaseOwner) -> Checked<()> {
    match owner {
        PurchaseOwner::Basket(id) => {
            let creator: Option<Option<i64>> = connection
                .query_row(
                    "SELECT creator_id FROM baskets WHERE id = ?1",
                    [id.0],
                    |row| row.get(0),
                )
                .optional()
                .map_err(storage)?;
            let Some(creator) = creator else {
                return Err(refused(PurchaseFileRefusal::UnknownOwner));
            };
            if let Some(manager) = Manager::read(connection, actor)?
                && !manager.manages(connection, id, creator.map(StaffId))?
            {
                return Err(refused(PurchaseFileRefusal::NotYours));
            }
        }
        PurchaseOwner::Invoice(id) => {
            let exists: bool = connection
                .query_row(
                    "SELECT EXISTS (SELECT 1 FROM invoices WHERE id = ?1)",
                    [id.0],
                    |row| row.get(0),
                )
                .map_err(storage)?;
            if !exists {
                return Err(refused(PurchaseFileRefusal::UnknownOwner));
            }
        }
    }
    Ok(())
}

fn attach(
    connection: &Connection,
    actor: Option<i64>,
    owner: PurchaseOwner,
    file: &NewPurchaseFile,
) -> Checked<()> {
    let (basket, invoice) = columns(owner);
    let (kept, same): (i64, bool) = connection
        .query_row(
            &format!(
                "SELECT count(*), coalesce(max(f.object_hash = ?3), 0) FROM purchase_files f
                 WHERE {OF_OWNER}"
            ),
            params![basket, invoice, file.sha256],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(storage)?;
    if same {
        return Err(refused(PurchaseFileRefusal::AlreadyHere));
    }
    if usize::try_from(kept).is_ok_and(|kept| kept >= MAX_DOCUMENTS) {
        return Err(refused(PurchaseFileRefusal::TooMany));
    }
    let bytes = i64::try_from(file.bytes).map_err(|_| refused(PurchaseFileRefusal::TooLarge))?;
    connection
        .execute(
            "INSERT INTO repo_objects (sha256, bytes, created_at, last_verified_at, integrity)
             VALUES (?1, ?2, ?3, ?3, 'ok') ON CONFLICT (sha256) DO NOTHING",
            params![file.sha256, bytes, file.at],
        )
        .map_err(storage)?;
    connection
        .execute(
            "INSERT INTO purchase_files
                 (basket_id, invoice_id, name, description, media_type, object_hash,
                  added_by, added_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                basket,
                invoice,
                file.name,
                file.description,
                file.media_type,
                file.sha256,
                actor,
                file.at
            ],
        )
        .map_err(storage)?;
    Ok(())
}

/// How many documents `owner` has: one with documents is not deleted (item 7).
pub(crate) fn count(connection: &Connection, owner: PurchaseOwner) -> rusqlite::Result<u32> {
    let (basket, invoice) = columns(owner);
    connection.query_row(
        &format!("SELECT count(*) FROM purchase_files f WHERE {OF_OWNER}"),
        params![basket, invoice],
        |row| row.get(0),
    )
}

/// Moves the documents of invoice `from` to `to`, which it is merged into (item 8).
pub(crate) fn move_to_invoice(
    connection: &Connection,
    from: InvoiceId,
    to: InvoiceId,
) -> rusqlite::Result<()> {
    connection.execute(
        "UPDATE purchase_files SET invoice_id = ?1 WHERE invoice_id = ?2",
        params![to.0, from.0],
    )?;
    Ok(())
}

fn read(connection: &Connection, owner: PurchaseOwner) -> rusqlite::Result<Vec<PurchaseFile>> {
    let (basket, invoice) = columns(owner);
    connection
        .prepare_cached(&format!(
            "SELECT f.id, f.name, f.description, f.media_type, f.object_hash, o.bytes,
                    s.login, f.added_at
             FROM purchase_files f
             JOIN repo_objects o ON o.sha256 = f.object_hash
             LEFT JOIN staff_accounts s ON s.id = f.added_by
             WHERE {OF_OWNER} ORDER BY f.id"
        ))?
        .query_map(params![basket, invoice], |row| {
            Ok(PurchaseFile {
                id: PurchaseFileId(row.get(0)?),
                name: row.get(1)?,
                description: row.get(2)?,
                media_type: row.get(3)?,
                object: ObjectInfo {
                    hash: ObjectHash(row.get(4)?),
                    bytes: u64::try_from(row.get::<_, i64>(5)?).map_err(|error| {
                        rusqlite::Error::FromSqlConversionFailure(5, Type::Integer, Box::new(error))
                    })?,
                },
                added_by: row.get(6)?,
                added_at: row.get(7)?,
            })
        })?
        .collect()
}

fn unavailable(error: &impl std::fmt::Display) -> PurchaseFilesError {
    PurchaseFilesError::Unavailable(error.to_string())
}

impl PurchaseFileRegister for ElzevirStore {
    fn files_of(&self, owner: PurchaseOwner) -> Result<Vec<PurchaseFile>, PurchaseFilesError> {
        self.readers()
            .read(|connection| read(connection, owner))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn change_files(
        &self,
        actor: Option<StaffId>,
        command: PurchaseFileCommand,
    ) -> Result<(), PurchaseFilesError> {
        let command = WriteCommand::PurchaseFiles(command);
        let pending = match actor {
            Some(actor) => self.submit_as(actor.0, command),
            None => self.submit(command),
        }
        .map_err(|error| match error {
            SubmitError::Busy | SubmitError::Closed => unavailable(&error),
        })?;
        match pending.wait() {
            Ok(WriteOutput::PurchaseFiles) => Ok(()),
            Ok(_) => Err(PurchaseFilesError::Unavailable(
                "the writer answered with another result".to_owned(),
            )),
            Err(CommandFailed::Rejected(WriteRefusal::PurchaseFiles(refusal))) => {
                Err(refusal.into())
            }
            Err(failure) => Err(unavailable(&failure)),
        }
    }
}
