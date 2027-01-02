// SPDX-License-Identifier: GPL-3.0-or-later
//! The server where the files of a connection come and go
//! (docs/specs/acquisitions/edifact.md, items 91 to 98).

use elzevir_app::edi::{
    EdiConnectionId, EdiOutput, EdiRefusal, EdiServer, SecretKind, ServerDetails, ServerKind,
};
use rusqlite::{Connection, OptionalExtension as _, Row, params};

use super::{Failed, connection_version, read, refused, storage};
use crate::cached::CachedStatements;

/// The server of `id`.
pub(super) fn of(db: &Connection, id: EdiConnectionId) -> rusqlite::Result<Option<EdiServer>> {
    db.prepare_cached(
        "SELECT s.connection_id, c.row_version, s.kind, s.host, s.port, s.user_name,
                s.secret_kind, s.takes_from, s.puts_in, s.secret_file, s.host_key
         FROM edi_servers s JOIN edi_connections c ON c.id = s.connection_id
         WHERE s.connection_id = ?1",
    )?
    .query_row([id.0], server)
    .optional()
}

/// The private files that servers name.
pub(super) fn secret_files(db: &Connection) -> rusqlite::Result<Vec<String>> {
    db.prepare_cached("SELECT secret_file FROM edi_servers WHERE secret_file IS NOT NULL")?
        .query_map([], |row| row.get(0))?
        .collect()
}

fn server(row: &Row<'_>) -> rusqlite::Result<EdiServer> {
    let kind: String = row.get(2)?;
    let by: String = row.get(6)?;
    Ok(EdiServer {
        connection: EdiConnectionId(row.get(0)?),
        row_version: row.get(1)?,
        details: ServerDetails {
            kind: ServerKind::of(&kind).ok_or_else(|| read::unknown(2, &kind))?,
            host: row.get(3)?,
            port: row.get(4)?,
            user: row.get(5)?,
            by: SecretKind::of(&by).ok_or_else(|| read::unknown(6, &by))?,
            takes_from: row.get(7)?,
            puts_in: row.get(8)?,
        },
        secret: row.get(9)?,
        host_key: row.get(10)?,
    })
}

/// Says the server of a connection. What was typed as the secret, and the key a person
/// confirmed, stay while they are still of that server (items 92 and 93).
pub(super) fn set(
    db: &Connection,
    (id, version): (EdiConnectionId, i64),
    details: &ServerDetails,
    secret: Option<String>,
) -> Result<EdiOutput, Failed> {
    connection_version(db, id, version)?;
    let by_folder = db
        .prepare_cached("SELECT 1 FROM edi_connections WHERE id = ?1 AND folder IS NOT NULL")
        .and_then(|mut query| query.exists([id.0]))
        .map_err(storage)?;
    if by_folder {
        return Err(refused(EdiRefusal::FolderAndServer));
    }
    let kept = of(db, id).map_err(storage)?;
    let same = |one: &EdiServer| one.details.secret_address() == details.secret_address();
    let (kept_secret, host_key) = match kept {
        None => (None, None),
        Some(kept) => (
            kept.secret.clone().filter(|_| same(&kept)),
            (kept.host_key.clone()).filter(|_| kept.details.is_where(details)),
        ),
    };
    db.execute_cached(
        "INSERT OR REPLACE INTO edi_servers
             (connection_id, kind, host, port, user_name, secret_kind, takes_from, puts_in,
              secret_file, host_key)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            id.0,
            details.kind.stored(),
            details.host,
            details.port,
            details.user,
            details.by.stored(),
            details.takes_from,
            details.puts_in,
            secret.or(kept_secret),
            host_key,
        ],
    )
    .map_err(storage)?;
    changed(db, id)
}

/// Takes `key` for the one of the server (item 93).
pub(super) fn confirm(
    db: &Connection,
    (id, version): (EdiConnectionId, i64),
    key: &str,
) -> Result<EdiOutput, Failed> {
    connection_version(db, id, version)?;
    let found = db
        .execute_cached(
            "UPDATE edi_servers SET host_key = ?2 WHERE connection_id = ?1 AND kind = 'sftp'",
            params![id.0, key],
        )
        .map_err(storage)?;
    if found == 0 {
        return Err(refused(EdiRefusal::NoServer));
    }
    changed(db, id)
}

/// Leaves a connection with no server.
pub(super) fn remove(
    db: &Connection,
    (id, version): (EdiConnectionId, i64),
) -> Result<EdiOutput, Failed> {
    connection_version(db, id, version)?;
    let found = db
        .execute_cached("DELETE FROM edi_servers WHERE connection_id = ?1", [id.0])
        .map_err(storage)?;
    if found == 0 {
        return Err(refused(EdiRefusal::NoServer));
    }
    changed(db, id)
}

/// The connection is another one now, and what was told was of it as it was.
fn changed(db: &Connection, id: EdiConnectionId) -> Result<EdiOutput, Failed> {
    db.execute_cached(
        "UPDATE edi_connections SET row_version = row_version + 1 WHERE id = ?1",
        [id.0],
    )
    .and_then(|_| db.execute_cached("DELETE FROM edi_faults WHERE connection_id = ?1", [id.0]))
    .map_err(storage)?;
    Ok(EdiOutput::Connection(id))
}
