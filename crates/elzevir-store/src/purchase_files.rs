// SPDX-License-Identifier: GPL-3.0-or-later
//! The register of the documents of purchases on SQLite
//! (docs/specs/acquisitions/purchase-documents.md). Their bytes are in the digital
//! repository's storage, which asks here too before it forgets a file
//! (`repository::backup` and `MetadataStore::retains`).

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::invoices::InvoiceId;
use elzevir_app::purchase_files::{
    FileOwner, MAX_DOCUMENTS, NewPurchaseFile, PurchaseFile, PurchaseFileCommand, PurchaseFileId,
    PurchaseFileRefusal, PurchaseFileRegister, PurchaseFilesError,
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

/// The basket, the invoice, and the agreement of `owner`, as the table's three columns.
const fn columns(owner: FileOwner) -> [Option<i64>; 3] {
    match owner {
        FileOwner::Basket(id) => [Some(id.0), None, None],
        FileOwner::Invoice(id) => [None, Some(id.0), None],
        FileOwner::Agreement(id) => [None, None, Some(id.0)],
    }
}

/// The rows of one owner: `?1` is a basket, `?2` an invoice, and `?3` an agreement, two of
/// them NULL, which equals nothing.
const OF_OWNER: &str = "(f.basket_id = ?1 OR f.invoice_id = ?2 OR f.agreement_id = ?3)";

/// Applies a change to the documents of a purchase.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &PurchaseFileCommand) -> Checked<WriteOutput> {
    let connection = tx.connection();
    let owner = command.owner();
    may_change(connection, tx.actor(), owner)?;
    match command {
        PurchaseFileCommand::Attach { file, .. } => attach(connection, tx.actor(), owner, file)?,
        PurchaseFileCommand::Detach { id, .. } => {
            let [basket, invoice, agreement] = columns(owner);
            let gone = connection
                .execute(
                    &format!("DELETE FROM purchase_files AS f WHERE {OF_OWNER} AND f.id = ?4"),
                    params![basket, invoice, agreement, id.0],
                )
                .map_err(storage)?;
            if gone == 0 {
                return Err(refused(PurchaseFileRefusal::Unknown));
            }
        }
    }
    Ok(WriteOutput::PurchaseFiles)
}

/// Refuses an unknown owner, or a basket that `actor` may not manage. An invoice and an
/// agreement have no managers of their own: the permission of the command is enough.
fn may_change(connection: &Connection, actor: Option<i64>, owner: FileOwner) -> Checked<()> {
    match owner {
        FileOwner::Basket(id) => {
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
        FileOwner::Invoice(id) => {
            let sql = "SELECT EXISTS (SELECT 1 FROM invoices WHERE id = ?1)";
            must_exist(connection, sql, id.0)?;
        }
        FileOwner::Agreement(id) => {
            let sql = "SELECT EXISTS (SELECT 1 FROM online_agreements WHERE id = ?1)";
            must_exist(connection, sql, id.0)?;
        }
    }
    Ok(())
}

fn must_exist(connection: &Connection, sql: &str, id: i64) -> Checked<()> {
    match connection.query_row(sql, [id], |row| row.get(0)) {
        Ok(true) => Ok(()),
        Ok(false) => Err(refused(PurchaseFileRefusal::UnknownOwner)),
        Err(error) => Err(storage(error)),
    }
}

fn attach(
    connection: &Connection,
    actor: Option<i64>,
    owner: FileOwner,
    file: &NewPurchaseFile,
) -> Checked<()> {
    let [basket, invoice, agreement] = columns(owner);
    let (kept, same): (i64, bool) = connection
        .query_row(
            &format!(
                "SELECT count(*), coalesce(max(f.object_hash = ?4), 0) FROM purchase_files f
                 WHERE {OF_OWNER}"
            ),
            params![basket, invoice, agreement, file.sha256],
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
                 (basket_id, invoice_id, agreement_id, name, description, media_type,
                  object_hash, added_by, added_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                basket,
                invoice,
                agreement,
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
pub(crate) fn count(connection: &Connection, owner: FileOwner) -> rusqlite::Result<u32> {
    let [basket, invoice, agreement] = columns(owner);
    connection.query_row(
        &format!("SELECT count(*) FROM purchase_files f WHERE {OF_OWNER}"),
        params![basket, invoice, agreement],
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

fn read(connection: &Connection, owner: FileOwner) -> rusqlite::Result<Vec<PurchaseFile>> {
    let [basket, invoice, agreement] = columns(owner);
    connection
        .prepare_cached(&format!(
            "SELECT f.id, f.name, f.description, f.media_type, f.object_hash, o.bytes,
                    s.login, f.added_at
             FROM purchase_files f
             JOIN repo_objects o ON o.sha256 = f.object_hash
             LEFT JOIN staff_accounts s ON s.id = f.added_by
             WHERE {OF_OWNER} ORDER BY f.id"
        ))?
        .query_map(params![basket, invoice, agreement], |row| {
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
    fn files_of(&self, owner: FileOwner) -> Result<Vec<PurchaseFile>, PurchaseFilesError> {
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

#[cfg(test)]
mod tests {
    use rusqlite::Connection;

    #[test]
    fn the_register_written_again_keeps_its_documents_and_its_numbers() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE baskets (id INTEGER PRIMARY KEY);
             CREATE TABLE invoices (id INTEGER PRIMARY KEY);
             CREATE TABLE online_agreements (id INTEGER PRIMARY KEY);
             CREATE TABLE staff_accounts (id INTEGER PRIMARY KEY);
             CREATE TABLE repo_objects (sha256 BLOB PRIMARY KEY);
             INSERT INTO baskets VALUES (7); INSERT INTO invoices VALUES (8);
             INSERT INTO online_agreements VALUES (9); INSERT INTO repo_objects VALUES (x'01');",
        )
        .unwrap();
        db.execute_batch(include_str!("purchase_files.sql"))
            .unwrap();
        let add = |column: &str, owner: i64| {
            db.execute(
                &format!(
                    "INSERT INTO purchase_files ({column}, name, description, media_type,
                         object_hash, added_at) VALUES (?1, 'a.pdf', '', 'application/pdf', x'01', 5)"
                ),
                [owner],
            )
        };
        for (column, owner) in [("basket_id", 7), ("invoice_id", 8), ("basket_id", 7)] {
            add(column, owner).unwrap();
        }
        db.execute("DELETE FROM purchase_files WHERE id = 3", [])
            .unwrap();
        db.execute_batch(include_str!("agreement_files.sql"))
            .unwrap();
        add("agreement_id", 9).unwrap();
        let rows: Vec<(i64, [Option<i64>; 3])> = db
            .prepare(
                "SELECT id, basket_id, invoice_id, agreement_id FROM purchase_files ORDER BY id",
            )
            .unwrap()
            .query_map([], |row| {
                Ok((row.get(0)?, [row.get(1)?, row.get(2)?, row.get(3)?]))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            rows,
            [
                (1, [Some(7), None, None]),
                (2, [None, Some(8), None]),
                (4, [None, None, Some(9)])
            ]
        );
    }
}
