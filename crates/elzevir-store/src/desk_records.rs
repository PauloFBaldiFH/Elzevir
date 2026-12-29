// SPDX-License-Identifier: GPL-3.0-or-later
//! Minimal records written at the desk, and the list where they wait for a cataloger, on
//! SQLite (docs/specs/circulation/desk-record.md).

use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::desk_record::{
    DESK_RECORDS_PER_PAGE, DeskDoubt, DeskRecord, DeskRecordRefusal, DeskRecordReview,
    StoredRecord, WaitingDeskRecord, WaitingDeskRecords, alike_key,
};
use elzevir_app::editing::FieldError;

use elzevir_app::quality_rules::QualityRulesError;
use elzevir_domain::catalog::{InstanceId, ItemId, MatchRule, WorkId, isbn13};
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::cached::CachedStatements;
use crate::{CommandFailed, ElzevirStore, StoreError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;

fn refused(refusal: DeskRecordRefusal) -> Failed {
    crate::catalog::refused(CatalogRefusal::DeskRecord(refusal))
}

/// Creates the record with its one Item, hidden from the public, and puts it on the list
/// (items 2, 3 and 5 to 8).
pub(crate) fn add(tx: &WriteTx<'_>, typed: &DeskRecord) -> Result<CatalogOutput, Failed> {
    let connection = tx.connection();
    // Saved as a scan of the label is read, so that the loan that comes next finds it
    // (docs/specs/circulation/checkout.md, item 12a).
    let read = crate::policy::scanned_barcode(connection, typed.code());
    let read = read.map_err(StoreError::from)?.into_owned();
    let typed = &DeskRecord {
        barcode: read,
        ..typed.clone()
    };
    let known: bool = connection
        .prepare_cached("SELECT EXISTS (SELECT 1 FROM circulation_policies WHERE id = ?1)")
        .and_then(|mut known| known.query_row([typed.policy.0], |row| row.get(0)))
        .map_err(StoreError::from)?;
    let mut errors = Vec::new();
    if !known {
        errors.push(FieldError {
            field: "policy",
            message_key: "desk-record-error-policy",
        });
    }
    let record = match typed.record() {
        Ok(record) if errors.is_empty() => record,
        Ok(_) => return Err(refused(DeskRecordRefusal::Fields(errors))),
        Err(found) => {
            errors.extend(found);
            return Err(refused(DeskRecordRefusal::Fields(errors)));
        }
    };
    if let Some(refusal) = holder(connection, typed.code(), &record.instance.title)? {
        return Err(refused(refusal));
    }
    // Every finding goes back while one is new, so that the person confirms what they read.
    let doubts = doubts(connection, typed)?;
    if doubts
        .iter()
        .any(|doubt| !typed.confirmed.contains(&doubt.kind()))
    {
        return Err(refused(DeskRecordRefusal::Doubts(doubts)));
    }
    let output = crate::catalog::added(tx, &record, &[])?;
    if let CatalogOutput::Record { instance, .. } = &output {
        // An actor that is no staff account comes from the code itself, and has no name to
        // show.
        connection
            .execute_cached(
                "INSERT INTO instances_to_catalog (instance_id, origin, since, created_by)
                 VALUES (?1, 'desk', ?2, (SELECT id FROM staff_accounts WHERE id = ?3))",
                params![instance.0, typed.on.to_string(), tx.actor()],
            )
            .map_err(StoreError::from)?;
    }
    Ok(output)
}

/// Why the barcode cannot be used, when an Item has it: the same form sent again (item 8),
/// or another record (item 6).
fn holder(
    connection: &Connection,
    code: &str,
    title: &str,
) -> Result<Option<DeskRecordRefusal>, StoreError> {
    let found = connection
        .prepare_cached(
            "SELECT i.id, i.work_id, i.title, t.id,
                    EXISTS (SELECT 1 FROM instances_to_catalog q
                            WHERE q.instance_id = i.id AND q.origin = 'desk')
             FROM items t JOIN instances i ON i.id = t.instance_id WHERE t.barcode = ?1",
        )?
        .query_row([code], |row| {
            Ok((stored(row)?, ItemId(row.get(3)?), row.get::<_, bool>(4)?))
        })
        .optional()?;
    Ok(found.map(|(record, item, from_desk)| {
        if from_desk && record.title == title {
            DeskRecordRefusal::Repeated {
                instance: record.instance,
                item,
            }
        } else {
            DeskRecordRefusal::BarcodeTaken(record)
        }
    }))
}

/// Everything the person has to see before a record is created (item 7).
fn doubts(connection: &Connection, typed: &DeskRecord) -> Result<Vec<DeskDoubt>, StoreError> {
    let mut doubts = Vec::new();
    if let Some(isbn) = typed.isbn_as_barcode() {
        doubts.push(DeskDoubt::IsbnAsBarcode(isbn));
    }
    doubts.extend(alike(connection, typed.code())?);
    let isbn = isbn13(&typed.isbn).or_else(|| typed.isbn_as_barcode());
    if let Some(isbn) = isbn {
        let record = connection
            .prepare_cached(
                "SELECT i.id, i.work_id, i.title FROM match_keys k
                 JOIN instances i ON i.id = k.instance_id
                 WHERE k.rule = ?1 AND k.key = ?2 ORDER BY i.id LIMIT 1",
            )?
            .query_row(params![MatchRule::Isbn.code(), isbn], stored)
            .optional()?;
        doubts.extend(record.map(DeskDoubt::SameIsbn));
    }
    Ok(doubts)
}

/// The first Item whose barcode is `code` written another way. The rule is one function of
/// the application, so every barcode is read through it, from the index of barcodes.
fn alike(connection: &Connection, code: &str) -> Result<Option<DeskDoubt>, StoreError> {
    let key = alike_key(code);
    if key.is_empty() {
        return Ok(None);
    }
    let mut barcodes =
        connection.prepare_cached("SELECT barcode FROM items WHERE barcode IS NOT NULL")?;
    let mut rows = barcodes.query([])?;
    while let Some(row) = rows.next()? {
        let barcode = row.get_ref(0)?.as_str().map_err(rusqlite::Error::from)?;
        if alike_key(barcode) != key {
            continue;
        }
        let record = connection
            .prepare_cached(
                "SELECT i.id, i.work_id, i.title FROM items t
                 JOIN instances i ON i.id = t.instance_id WHERE t.barcode = ?1",
            )?
            .query_row([barcode], stored)?;
        return Ok(Some(DeskDoubt::AlikeBarcode {
            barcode: barcode.to_owned(),
            record,
        }));
    }
    Ok(None)
}

/// The record in the first three columns: Instance, Work and title.
fn stored(row: &Row<'_>) -> rusqlite::Result<StoredRecord> {
    Ok(StoredRecord {
        instance: InstanceId(row.get(0)?),
        work: WorkId(row.get(1)?),
        title: row.get(2)?,
    })
}

/// Takes a record off the list because a cataloger reviewed it, and shows it to the public
/// when asked (items 15 and 16).
pub(crate) fn review(tx: &WriteTx<'_>, review: DeskRecordReview) -> Result<CatalogOutput, Failed> {
    let connection = tx.connection();
    if !leave(connection, review.instance)? {
        return Err(refused(DeskRecordRefusal::NotWaiting(review.instance)));
    }
    if review.show {
        connection
            .execute_cached(
                "UPDATE instances SET opac_hidden = 0 WHERE id = ?1",
                [review.instance.0],
            )
            .map_err(StoreError::from)?;
    }
    crate::catalog::record_changed(tx, review.instance)?;
    Ok(CatalogOutput::DeskRecordReviewed(review.instance))
}

/// Takes `instance` off the list, and says whether it was there. The record's form calls it
/// when it shows the record to the public (item 15).
pub(crate) fn leave(connection: &Connection, instance: InstanceId) -> Result<bool, StoreError> {
    let left = connection.execute_cached(
        "DELETE FROM instances_to_catalog WHERE instance_id = ?1 AND origin = 'desk'",
        [instance.0],
    )?;
    Ok(left > 0)
}

fn page(connection: &Connection, asked: usize) -> Result<WaitingDeskRecords, StoreError> {
    let total: i64 = connection
        .prepare_cached("SELECT count(*) FROM instances_to_catalog WHERE origin = 'desk'")?
        .query_row([], |row| row.get(0))?;
    let total = u64::try_from(total).unwrap_or(0);
    let last = usize::try_from(total)
        .unwrap_or(usize::MAX)
        .div_ceil(DESK_RECORDS_PER_PAGE)
        .max(1);
    let page = asked.clamp(1, last);
    let mut records = connection
        .prepare_cached(
            "SELECT i.id, i.work_id, i.title, q.since, a.login
             FROM instances_to_catalog q
             JOIN instances i ON i.id = q.instance_id
             LEFT JOIN staff_accounts a ON a.id = q.created_by
             WHERE q.origin = 'desk'
             ORDER BY q.since, q.instance_id LIMIT ?1 OFFSET ?2",
        )?
        .query_map(
            params![
                i64::try_from(DESK_RECORDS_PER_PAGE).unwrap_or(i64::MAX),
                i64::try_from((page - 1).saturating_mul(DESK_RECORDS_PER_PAGE)).unwrap_or(i64::MAX)
            ],
            |row| {
                Ok(WaitingDeskRecord {
                    record: stored(row)?,
                    barcodes: Vec::new(),
                    since: row.get::<_, String>(3)?.parse().map_err(|error| {
                        rusqlite::Error::FromSqlConversionFailure(3, Type::Text, Box::new(error))
                    })?,
                    created_by: row.get(4)?,
                    missing: Vec::new(),
                })
            },
        )?
        .collect::<Result<Vec<_>, _>>()?;
    let instances: Vec<_> = records
        .iter()
        .map(|record| record.record.instance)
        .collect();
    let mut missing = crate::quality_rules::missing_of(connection, &instances)?;
    let mut barcodes = connection.prepare_cached(
        "SELECT barcode FROM items WHERE instance_id = ?1 AND barcode IS NOT NULL ORDER BY id",
    )?;
    for record in &mut records {
        record.missing = missing.remove(&record.record.instance).unwrap_or_default();
        record.barcodes = barcodes
            .query_map([record.record.instance.0], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
    }
    Ok(WaitingDeskRecords {
        records,
        total,
        page,
    })
}

/// The page `asked` of the list, for the port of the rules.
pub(crate) fn read(
    store: &ElzevirStore,
    asked: usize,
) -> Result<WaitingDeskRecords, QualityRulesError> {
    store
        .readers()
        .read(|connection| page(connection, asked))
        .map_err(|error| QualityRulesError::Unavailable(error.to_string()))
}
