// SPDX-License-Identifier: GPL-3.0-or-later
//! The ways to the full text, kept in the `appearance` row
//! (docs/specs/opac/full-text.md, item 10).

use elzevir_app::appearance::AppearanceRefusal;
use elzevir_app::commands::WriteRefusal;
use elzevir_app::full_text::{FullText, Proxy, Resolver};
use elzevir_app::material::ContentKind;
use rusqlite::types::Type;
use rusqlite::{Connection, Row, params};

use crate::appearance::{add_columns, refused};
use crate::{CommandFailed, StoreError};

const COLUMNS: [(&str, &str); 5] = [
    (
        "proxy_address",
        "ALTER TABLE appearance ADD COLUMN proxy_address TEXT CHECK (proxy_address <> '')",
    ),
    (
        "proxy_sites",
        "ALTER TABLE appearance ADD COLUMN proxy_sites TEXT CHECK (proxy_sites <> '')",
    ),
    (
        "resolver_address",
        "ALTER TABLE appearance ADD COLUMN resolver_address TEXT CHECK (resolver_address <> '')",
    ),
    (
        "resolver_label",
        "ALTER TABLE appearance ADD COLUMN resolver_label TEXT CHECK (resolver_label <> '')",
    ),
    (
        "resolver_kinds",
        "ALTER TABLE appearance ADD COLUMN resolver_kinds TEXT CHECK (resolver_kinds <> '')",
    ),
];

/// Adds the columns that the row lacks.
pub(crate) fn add_columns_of_full_text(connection: &Connection) -> rusqlite::Result<()> {
    add_columns(connection, &COLUMNS)
}

/// Saves `full_text` over the version the person read.
pub(crate) fn save(
    connection: &Connection,
    full_text: &FullText,
    row_version: i64,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let (proxy, resolver) = (&full_text.proxy, &full_text.resolver);
    let kinds = resolver.as_ref().and_then(|resolver| {
        let names = resolver.kinds()?.iter().map(|kind| kind.name());
        Some(names.collect::<Vec<_>>().join(" "))
    });
    let changed = connection
        .execute(
            "UPDATE appearance SET proxy_address = ?1, proxy_sites = ?2, resolver_address = ?3,
                                   resolver_label = ?4, resolver_kinds = ?5,
                                   row_version = row_version + 1
             WHERE id = 1 AND row_version = ?6",
            params![
                proxy.as_ref().map(Proxy::address),
                proxy.as_ref().map(|proxy| proxy.sites().join(" ")),
                resolver.as_ref().map(Resolver::address),
                resolver.as_ref().and_then(Resolver::label),
                kinds,
                row_version
            ],
        )
        .map_err(StoreError::from)?;
    if changed == 0 {
        return Err(refused(AppearanceRefusal::Stale));
    }
    Ok(())
}

/// The ways to the full text in `row`, whose five columns start at `first`.
pub(crate) fn read(row: &Row<'_>, first: usize) -> rusqlite::Result<FullText> {
    let text = |column: usize| -> rusqlite::Result<String> {
        Ok(row
            .get::<_, Option<String>>(first + column)?
            .unwrap_or_default())
    };
    let invalid = |column: usize| {
        rusqlite::Error::InvalidColumnType(first + column, "appearance".to_owned(), Type::Text)
    };
    let kinds = text(4)?;
    let kinds: Vec<ContentKind> = if kinds.is_empty() {
        ContentKind::all().to_vec()
    } else {
        kinds
            .split(' ')
            .filter_map(ContentKind::from_name)
            .collect()
    };
    Ok(FullText {
        proxy: Proxy::typed(&text(0)?, &text(1)?).map_err(|_| invalid(0))?,
        resolver: Resolver::typed(&text(2)?, &text(3)?, kinds).map_err(|_| invalid(2))?,
    })
}
