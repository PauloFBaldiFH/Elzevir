// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's own names for where a request is
//! (docs/specs/circulation/interlibrary-loan.md, section 12).

use elzevir_app::interlibrary::requests::{RequestId, RequestRefusal};
use elzevir_domain::interlibrary_labels::Label;
use rusqlite::{Connection, params};

use super::requests::{Failed, at, refused, storage};
use crate::WriteTx;
use crate::cached::CachedStatements;

/// Gives where the request is the name `name` of the library; none when it is empty.
///
/// Koha: `Koha::ILL::Request::status_alias`.
pub(super) fn name(
    tx: &WriteTx<'_>,
    read: (RequestId, i64),
    name: &str,
) -> Result<RequestId, Failed> {
    let kept = at(tx, read)?;
    let name = name.trim();
    let label = if name.is_empty() {
        Label::default()
    } else {
        super::own::portal(tx.connection())
            .map_err(storage)?
            .labels()
            .into_iter()
            .find(|label| label.name == name)
            .ok_or_else(|| refused(RequestRefusal::UnknownName(name.to_owned())))?
    };
    tx.connection()
        .execute_cached(
            "UPDATE interlibrary_requests
             SET label = ?2, public_label = ?3, row_version = row_version + 1 WHERE id = ?1",
            params![kept.id.0, label.name, label.public],
        )
        .map_err(storage)?;
    Ok(kept.id)
}

/// The names that may be given.
pub(super) fn names(connection: &Connection) -> rusqlite::Result<Vec<String>> {
    let labels = super::own::portal(connection)?.labels();
    Ok(labels.into_iter().map(|label| label.name).collect())
}
