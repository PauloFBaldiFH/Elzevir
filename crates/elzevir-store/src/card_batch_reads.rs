// SPDX-License-Identifier: GPL-3.0-or-later
//! Card batches read for the Card batches list and the batch screen
//! (docs/specs/circulation/patron-cards.md, items 36 and 37).

use elzevir_app::card_batches::{
    CardBatchCommand, CardBatchEntry, CardBatchError, CardBatchId, CardBatchOutput, CardBatchPage,
    CardBatchSummary, CardBatches, CardEntryId, CardPrintDefaults, PAGE_SIZE, PatronCardData,
    pages,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::print_settings::{CardDesignId, SheetId};
use elzevir_app::staff::StaffId;
use elzevir_domain::patron::PatronId;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError};

/// A batch with its entry count and the logins of who created and last changed it.
const BATCH: &str = "SELECT b.id, b.description,
        (SELECT count(*) FROM card_batch_entries e WHERE e.batch_id = b.id),
        b.changed_at, changed.login, b.created_at, created.login
    FROM card_batches b
    LEFT JOIN staff_accounts changed ON changed.id = b.changed_by
    LEFT JOIN staff_accounts created ON created.id = b.created_by";

/// The entries of a batch in order, with what the screen shows of each patron (item 36).
const ENTRIES: &str = "SELECT e.id, e.patron_id,
        trim(coalesce(p.preferred_name, p.first_name, '') || ' ' || p.surname), p.cardnumber, c.name, r.name,
        p.expires
    FROM card_batch_entries e
    JOIN patrons p ON p.id = e.patron_id
    LEFT JOIN patron_categories c ON c.id = p.category_id
    LEFT JOIN branches r ON r.id = p.branch_id
    WHERE e.batch_id = ?1
    ORDER BY e.position, e.id
    LIMIT ?2 OFFSET ?3";

fn summary(row: &Row<'_>) -> Result<CardBatchSummary, rusqlite::Error> {
    let entries: i64 = row.get(2)?;
    Ok(CardBatchSummary {
        id: CardBatchId(row.get(0)?),
        description: row.get(1)?,
        entries: usize::try_from(entries).unwrap_or_default(),
        changed_at: row.get(3)?,
        changed_by: row.get(4)?,
    })
}

fn read_batches(connection: &Connection) -> Result<Vec<CardBatchSummary>, rusqlite::Error> {
    connection
        .prepare(&format!("{BATCH} ORDER BY b.id DESC"))?
        .query_map([], summary)?
        .collect()
}

fn entry(row: &Row<'_>) -> Result<CardBatchEntry, rusqlite::Error> {
    Ok(CardBatchEntry {
        entry: CardEntryId(row.get(0)?),
        position: 0,
        patron: PatronId(row.get(1)?),
        name: row.get(2)?,
        card_number: row.get(3)?,
        category: row.get(4)?,
        branch: row.get(5)?,
        expires_on: row.get(6)?,
    })
}

fn read_batch(
    connection: &Connection,
    id: CardBatchId,
    page: usize,
) -> Result<Option<CardBatchPage>, rusqlite::Error> {
    let found = connection
        .query_row(&format!("{BATCH} WHERE b.id = ?1"), params![id.0], |row| {
            Ok((summary(row)?, row.get(5)?, row.get(6)?))
        })
        .optional()?;
    let Some((batch, created_at, created_by)) = found else {
        return Ok(None);
    };
    let page = page.clamp(1, pages(batch.entries));
    let skipped = (page - 1) * PAGE_SIZE;
    let limit = i64::try_from(PAGE_SIZE).unwrap_or(i64::MAX);
    let offset = i64::try_from(skipped).unwrap_or(i64::MAX);
    let mut entries: Vec<CardBatchEntry> = connection
        .prepare(ENTRIES)?
        .query_map(params![id.0, limit, offset], entry)?
        .collect::<Result<_, _>>()?;
    // Positions count the batch in order, so gaps left by removals do not show.
    for (index, entry) in entries.iter_mut().enumerate() {
        entry.position = skipped + index + 1;
    }
    Ok(Some(CardBatchPage {
        batch,
        created_at,
        created_by,
        page,
        entries,
    }))
}

/// Every patron of a batch in entry order, or `None` when there is no such batch.
fn read_patrons(
    connection: &Connection,
    id: CardBatchId,
) -> Result<Option<Vec<PatronId>>, rusqlite::Error> {
    let found = connection
        .query_row("SELECT 1 FROM card_batches WHERE id = ?1", [id.0], |_| {
            Ok(())
        })
        .optional()?;
    if found.is_none() {
        return Ok(None);
    }
    connection
        .prepare(
            "SELECT patron_id FROM card_batch_entries WHERE batch_id = ?1 ORDER BY position, id",
        )?
        .query_map([id.0], |row| Ok(PatronId(row.get(0)?)))?
        .collect::<Result<_, _>>()
        .map(Some)
}

/// The patron each card number finds (item 34): the current card first, then a replaced
/// one; anonymized patrons are never found.
pub(crate) fn read_by_card(
    connection: &Connection,
    numbers: &[String],
) -> Result<Vec<Option<PatronId>>, rusqlite::Error> {
    let mut statement = connection.prepare_cached(
        "SELECT id FROM patrons WHERE cardnumber = ?1 AND anonymized_at IS NULL
         UNION ALL
         SELECT p.id FROM patron_former_cards f JOIN patrons p ON p.id = f.patron_id
         WHERE f.cardnumber = ?1 AND p.anonymized_at IS NULL
         LIMIT 1",
    )?;
    numbers
        .iter()
        .map(|number| {
            statement
                .query_row([number], |row| Ok(PatronId(row.get(0)?)))
                .optional()
        })
        .collect()
}

/// The card printing defaults' single row (item 45).
fn read_defaults(connection: &Connection) -> Result<CardPrintDefaults, rusqlite::Error> {
    connection
        .query_row(
            "SELECT design_id, sheet_id FROM card_print_defaults WHERE id = 1",
            [],
            |row| {
                Ok(CardPrintDefaults {
                    design: row.get::<_, Option<i64>>(0)?.map(CardDesignId),
                    sheet: row.get::<_, Option<i64>>(1)?.map(SheetId),
                })
            },
        )
        .optional()
        .map(Option::unwrap_or_default)
}

fn unavailable(error: &impl std::fmt::Display) -> CardBatchError {
    CardBatchError::Unavailable(error.to_string())
}

impl CardBatches for ElzevirStore {
    fn card_batches(&self) -> Result<Vec<CardBatchSummary>, CardBatchError> {
        self.readers()
            .read(read_batches)
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn card_batch(
        &self,
        id: CardBatchId,
        page: usize,
    ) -> Result<Option<CardBatchPage>, CardBatchError> {
        self.readers()
            .read(|connection| read_batch(connection, id, page))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn card_batch_patrons(&self, id: CardBatchId) -> Result<Option<Vec<PatronId>>, CardBatchError> {
        self.readers()
            .read(|connection| read_patrons(connection, id))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn patrons_by_card(
        &self,
        actor: StaffId,
        numbers: &[String],
    ) -> Result<Vec<Option<PatronId>>, CardBatchError> {
        self.readers()
            .read(|connection| {
                crate::patron_sight::only_seen(
                    connection,
                    actor,
                    read_by_card(connection, numbers)?,
                )
            })
            .map_err(|error: StoreError| unavailable(&error))
    }

    fn card_data(
        &self,
        actor: StaffId,
        patrons: &[PatronId],
    ) -> Result<Vec<Option<PatronCardData>>, CardBatchError> {
        self.readers()
            .read(|connection| {
                let asked = patrons.iter().copied().map(Some).collect();
                let seen = crate::patron_sight::only_seen(connection, actor, asked)?;
                let mut cards = crate::card_print_reads::read_card_data(connection, patrons)?;
                for (card, seen) in cards.iter_mut().zip(seen) {
                    if seen.is_none() {
                        *card = None;
                    }
                }
                Ok(cards)
            })
            .map_err(|error: StoreError| unavailable(&error))
    }

    fn card_print_defaults(&self) -> Result<CardPrintDefaults, CardBatchError> {
        self.readers()
            .read(read_defaults)
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn change_card_batch(
        &self,
        actor: StaffId,
        command: CardBatchCommand,
    ) -> Result<CardBatchOutput, CardBatchError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::CardBatches(command))
            .map_err(|error| match error {
                SubmitError::Busy => CardBatchError::Busy,
                SubmitError::Closed => unavailable(&error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::CardBatches(output)) => Ok(output),
            Ok(_) => Err(CardBatchError::Unavailable(
                "the writer answered another command".to_owned(),
            )),
            Err(CommandFailed::Rejected(WriteRefusal::CardBatches(refusal))) => {
                Err(CardBatchError::Refused(refusal))
            }
            Err(error) => Err(unavailable(&error)),
        }
    }
}
