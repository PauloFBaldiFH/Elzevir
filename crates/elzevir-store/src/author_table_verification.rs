// SPDX-License-Identifier: GPL-3.0-or-later
//! Check a standalone image without replaying commands or loading all retained tables.
use crate::StoreError;
use crate::schema::TABLE_SYSTEM_VERSION;
use elzevir_app::call_number::preview::Version;
use elzevir_domain::call_number::valid_section;
use rusqlite::{Connection, params};
use serde_json::Value;

fn invalid() -> StoreError {
    StoreError::Backup("author table history failed verification".into())
}

/// The first schema with managed sections. Earlier images only contain file settings.
const FIRST_SCHEMA: i64 = 227;

pub(crate) fn verify(
    db: &Connection,
    schema: i64,
    interrupted: &dyn Fn() -> bool,
) -> Result<(), StoreError> {
    let tables: i64 = db.query_row(
        "SELECT count(*) FROM sqlite_schema WHERE type='table'
         AND name IN ('author_table_events','author_table_versions')",
        [],
        |r| r.get(0),
    )?;
    if schema < FIRST_SCHEMA && tables == 0 {
        return Ok(());
    }
    if tables != 2 {
        return Err(invalid());
    }
    // The kind index limits the audit scan to section changes. Counting also
    // catches a deleted final event that would otherwise silently undo a rollback.
    let audits: i64 = db.query_row(
        "SELECT count(*) FROM audit_log WHERE kind IN ('author_table.publish','author_table.rollback')",
        [], |r| r.get(0),
    )?;
    let versions: i64 = db.query_row("SELECT count(*) FROM author_table_versions", [], |r| {
        r.get(0)
    })?;
    let mut events = db.prepare(
        "SELECT e.section,e.revision,e.version,e.audit_seq,a.kind,a.command
         FROM author_table_events e
         JOIN audit_log a ON a.seq=e.audit_seq
         JOIN author_table_versions v ON v.section=e.section AND v.version=e.version
         WHERE a.actor IS NOT NULL
         ORDER BY e.section,e.revision",
    )?;
    let mut rows = events.query([])?;
    let mut previous: Option<(String, i64, i64, i64)> = None;
    let mut checked = 0_i64;
    let mut payloads = 0_i64;
    while let Some(row) = rows.next()? {
        if interrupted() {
            return Err(StoreError::Backup("image verification interrupted".into()));
        }
        let section: String = row.get(0)?;
        let revision: i64 = row.get(1)?;
        let version: i64 = row.get(2)?;
        let seq: i64 = row.get(3)?;
        let kind: String = row.get(4)?;
        let audit: Value =
            serde_json::from_str(&row.get::<_, String>(5)?).map_err(|_| invalid())?;
        let command = audit.get("AuthorTable").ok_or_else(invalid)?;
        let last = previous.as_ref().filter(|p| p.0 == section);
        let expected = last.map_or(0, |p| p.1);
        if !valid_section(&section)
            || expected.checked_add(1) != Some(revision)
            || last.is_some_and(|p| p.2 == version || p.3 >= seq)
            || command["section"] != section
            || command["expected"] != expected
        {
            return Err(invalid());
        }
        match kind.as_str() {
            "author_table.publish" if version == revision => {
                let change = command.pointer("/change/Publish").ok_or_else(invalid)?;
                check_version(db, schema, &section, revision, seq, &change["new"])?;
                payloads += 1;
                if !change["baseline"].is_null() {
                    if revision != 1 {
                        return Err(invalid());
                    }
                    check_version(db, schema, &section, 0, seq, &change["baseline"])?;
                    payloads += 1;
                }
            }
            "author_table.rollback"
                if revision > 1
                    && version < revision
                    && command
                        .pointer("/change/Rollback/version")
                        .and_then(Value::as_i64)
                        == Some(version) => {}
            _ => return Err(invalid()),
        }
        previous = Some((section, revision, version, seq));
        checked += 1;
    }
    let total: i64 = db.query_row("SELECT count(*) FROM author_table_events", [], |r| r.get(0))?;
    if checked != total || checked != audits || payloads != versions {
        return Err(invalid());
    }
    Ok(())
}

fn check_version(
    db: &Connection,
    schema: i64,
    section: &str,
    version: i64,
    seq: i64,
    record: &Value,
) -> Result<(), StoreError> {
    // Images from before CN-05 have no declared system to compare.
    let mut query = db.prepare_cached(if schema < TABLE_SYSTEM_VERSION {
        "SELECT format,sha256,content,source,edition,NULL FROM author_table_versions
         WHERE section=?1 AND version=?2 AND audit_seq=?3"
    } else {
        "SELECT format,sha256,content,source,edition,system FROM author_table_versions
         WHERE section=?1 AND version=?2 AND audit_seq=?3"
    })?;
    let mut rows = query.query(params![section, version, seq])?;
    let row = rows.next()?.ok_or_else(invalid)?;
    let format: u8 = row.get(0)?;
    let digest: String = row.get(1)?;
    if record.pointer("/version/format").and_then(Value::as_u64) != Some(u64::from(format))
        || record.pointer("/version/sha256").and_then(Value::as_str) != Some(digest.as_str())
        || record["source"] != row.get::<_, String>(3)?
        || record["edition"] != row.get::<_, String>(4)?
        || record.get("system").and_then(Value::as_str)
            != row.get::<_, Option<String>>(5)?.as_deref()
    {
        return Err(invalid());
    }
    Version::restore(format, &digest, &row.get::<_, String>(2)?).map_err(|_| invalid())?;
    Ok(())
}
