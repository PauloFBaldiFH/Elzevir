// SPDX-License-Identifier: GPL-3.0-or-later
//! The entries without a purchase on SQLite (docs/specs/acquisitions/gifts.md, items 17
//! to 26).

use elzevir_app::accounts::SendId;
use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::catalog::CatalogRefusal;
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::donors::{DonorId, DonorName};
use elzevir_app::entity_image::SourceImage;
use elzevir_app::gifts::{
    Acceptance, Accepted, AcceptedAs, CopyCounts, Decision, EntryLine, EntryPage, EntryQuery,
    GiftChangeRefusal, GiftCommand, GiftEntry, GiftEntryId, GiftOutput, GiftTitleId, Gifts,
    GiftsError, ItemPlace, PAGE_SIZE, StoredEntry, StoredTitle,
};
use elzevir_app::order_lines::LineChangeRefusal;
use elzevir_app::staff::StaffId;
use elzevir_domain::acquisitions::gift::{
    Destination, GiftKind, GiftTitle, ItemSource, MAX_TITLES, check_entry, left_waiting,
};
use elzevir_domain::catalog::{
    BranchId, CollectionId, InstanceId, ItemId, PolicyId, SublocationId,
};
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::order_line_items::make_copies;
use crate::titles_to_catalog::{Arrival, announce_first_copy, announce_no_copy};
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;

fn refused(refusal: impl Into<GiftChangeRefusal>) -> Failed {
    CommandFailed::Rejected(WriteRefusal::Gifts(refusal.into()))
}

fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

/// Refuses an entry already sent, naming the one it opened, while that one is there
/// (orders.md, item 29).
fn opened_before(tx: &WriteTx<'_>, kind: &str, send: Option<&SendId>) -> Result<(), Failed> {
    let at = (kind, "$.Gifts.Create.send");
    let Some(earlier) = crate::sent_once::earlier(tx, at, send).map_err(storage)? else {
        return Ok(());
    };
    let made = crate::sent_once::touched(tx, earlier, AuditEntity::GiftEntry).map_err(storage)?;
    let there: Option<i64> = tx
        .connection()
        .query_row("SELECT id FROM gift_entries WHERE id = ?1", [made], |row| {
            row.get(0)
        })
        .optional()
        .map_err(storage)?;
    there.map_or(Ok(()), |id| {
        Err(refused(GiftChangeRefusal::AlreadyOpened(GiftEntryId(id))))
    })
}

/// Applies a command of the entries.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &GiftCommand) -> Result<WriteOutput, Failed> {
    let connection = tx.connection();
    let output = match command {
        GiftCommand::Create { entry, today, send } => {
            opened_before(tx, command.kind(), send.as_ref())?;
            let note = checked(connection, entry, *today, None)?;
            connection
                .execute(
                    "INSERT INTO gift_entries (kind, donor_id, branch_id, received_on, note)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        entry.kind.as_str(),
                        entry.donor.map(|donor| donor.0),
                        entry.branch.0,
                        entry.received_on.to_string(),
                        kept(&note),
                    ],
                )
                .map_err(storage)?;
            GiftOutput::Saved(GiftEntryId(connection.last_insert_rowid()))
        }
        GiftCommand::Edit {
            id,
            row_version,
            entry,
            today,
        } => edit(connection, (*id, *row_version), entry, *today)?,
        GiftCommand::Delete { id, row_version } => delete(connection, *id, *row_version)?,
        GiftCommand::AddTitle { entry, title, send } => {
            let at = (command.kind(), "$.Gifts.AddTitle.send");
            let sent = crate::sent_once::earlier(tx, at, send.as_ref()).map_err(storage)?;
            if sent.is_some() {
                return Err(refused(GiftChangeRefusal::AlreadySent));
            }
            add_title(connection, *entry, title)?
        }
        GiftCommand::EditTitle {
            entry,
            id,
            row_version,
            title,
        } => {
            undecided(connection, *entry, *id, *row_version)?;
            let title = title.clone().checked().map_err(refused)?;
            write_title(connection, *id, &title)?;
            GiftOutput::TitleSaved(*entry, *id)
        }
        GiftCommand::RemoveTitle {
            entry,
            id,
            row_version,
        } => {
            undecided(connection, *entry, *id, *row_version)?;
            connection
                .execute("DELETE FROM gift_titles WHERE id = ?1", [id.0])
                .map_err(storage)?;
            GiftOutput::Saved(*entry)
        }
        GiftCommand::Refuse {
            entry,
            id,
            row_version,
            destination,
            today,
        } => {
            undecided(connection, *entry, *id, *row_version)?;
            connection
                .execute(
                    "UPDATE gift_titles SET decision = 'refused', decided_on = ?2,
                         destination = ?3, row_version = row_version + 1
                     WHERE id = ?1",
                    params![id.0, today.to_string(), destination.as_str()],
                )
                .map_err(storage)?;
            GiftOutput::TitleSaved(*entry, *id)
        }
        GiftCommand::Accept { entry, acceptance } => {
            GiftOutput::Accepted(Box::new(accept(tx, *entry, acceptance)?))
        }
        GiftCommand::Reopen {
            entry,
            id,
            row_version,
        } => reopen(tx, *entry, *id, *row_version)?,
    };
    Ok(WriteOutput::Gifts(output))
}

/// An empty text is kept as none.
fn kept(text: &str) -> Option<&str> {
    (!text.is_empty()).then_some(text)
}

fn exists(connection: &Connection, sql: &'static str, id: i64) -> Result<bool, Failed> {
    connection
        .prepare_cached(sql)
        .and_then(|mut statement| statement.exists([id]))
        .map_err(storage)
}

/// The note of `entry`, once its rules hold and what it names exists. `before` is the donor
/// it had, who may have been erased since.
fn checked(
    connection: &Connection,
    entry: &GiftEntry,
    today: Date,
    before: Option<DonorId>,
) -> Result<String, Failed> {
    let note = check_entry(
        entry.kind,
        entry.donor.is_some(),
        entry.received_on,
        &entry.note,
        today,
    )
    .map_err(refused)?;
    if !exists(
        connection,
        "SELECT 1 FROM branches WHERE id = ?1",
        entry.branch.0,
    )? {
        return Err(refused(GiftChangeRefusal::UnknownBranch));
    }
    if let Some(donor) = entry.donor.filter(|donor| Some(*donor) != before) {
        let erased = connection
            .query_row(
                "SELECT name IS NULL AND patron_id IS NULL FROM donors WHERE id = ?1",
                [donor.0],
                |row| row.get(0),
            )
            .optional()
            .map_err(storage)?;
        match erased {
            None => return Err(refused(GiftChangeRefusal::UnknownDonor)),
            Some(true) => return Err(refused(GiftChangeRefusal::ErasedDonor)),
            Some(false) => {}
        }
    }
    Ok(note)
}

/// The donor of entry `id`, once `row_version` is the version it has.
fn current(
    connection: &Connection,
    id: GiftEntryId,
    row_version: i64,
) -> Result<Option<DonorId>, Failed> {
    let stored = connection
        .query_row(
            "SELECT row_version, donor_id FROM gift_entries WHERE id = ?1",
            [id.0],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Option<i64>>(1)?)),
        )
        .optional()
        .map_err(storage)?
        .ok_or_else(|| refused(GiftChangeRefusal::UnknownEntry(id)))?;
    if stored.0 != row_version {
        return Err(refused(GiftChangeRefusal::Stale));
    }
    Ok(stored.1.map(DonorId))
}

fn edit(
    connection: &Connection,
    (id, row_version): (GiftEntryId, i64),
    entry: &GiftEntry,
    today: Date,
) -> Result<GiftOutput, Failed> {
    let before = current(connection, id, row_version)?;
    let note = checked(connection, entry, today, before)?;
    connection
        .execute(
            "UPDATE gift_entries SET kind = ?2, donor_id = ?3, branch_id = ?4,
                 received_on = ?5, note = ?6, row_version = row_version + 1
             WHERE id = ?1",
            params![
                id.0,
                entry.kind.as_str(),
                entry.donor.map(|donor| donor.0),
                entry.branch.0,
                entry.received_on.to_string(),
                kept(&note),
            ],
        )
        .map_err(storage)?;
    // The Items say how they came, so a gift corrected to an exchange corrects them too.
    connection
        .execute(
            "UPDATE item_sources SET source = ?2
             WHERE title_id IN (SELECT id FROM gift_titles WHERE entry_id = ?1)",
            params![id.0, entry.kind.source().as_str()],
        )
        .map_err(storage)?;
    // The staff's search filters by it, so the records are written to the index again.
    connection
        .execute(
            "INSERT OR IGNORE INTO availability_changes (instance_id)
             SELECT i.instance_id FROM gift_titles t JOIN item_sources s ON s.title_id = t.id
                  JOIN items i ON i.id = s.item_id
             WHERE t.entry_id = ?1",
            [id.0],
        )
        .map_err(storage)?;
    Ok(GiftOutput::Saved(id))
}

fn delete(
    connection: &Connection,
    id: GiftEntryId,
    row_version: i64,
) -> Result<GiftOutput, Failed> {
    current(connection, id, row_version)?;
    let titles: u32 = connection
        .query_row(
            "SELECT count(*) FROM gift_titles WHERE entry_id = ?1 AND decision = 'accepted'",
            [id.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if titles > 0 {
        return Err(refused(GiftChangeRefusal::HasAccepted { titles }));
    }
    connection
        .execute("DELETE FROM gift_entries WHERE id = ?1", [id.0])
        .map_err(storage)?;
    Ok(GiftOutput::Deleted(id))
}

fn add_title(
    connection: &Connection,
    entry: GiftEntryId,
    title: &GiftTitle,
) -> Result<GiftOutput, Failed> {
    if !exists(
        connection,
        "SELECT 1 FROM gift_entries WHERE id = ?1",
        entry.0,
    )? {
        return Err(refused(GiftChangeRefusal::UnknownEntry(entry)));
    }
    let title = title.clone().checked().map_err(refused)?;
    let titles: i64 = connection
        .query_row(
            "SELECT count(*) FROM gift_titles WHERE entry_id = ?1",
            [entry.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if usize::try_from(titles).is_ok_and(|titles| titles >= MAX_TITLES) {
        return Err(refused(GiftChangeRefusal::TooManyTitles));
    }
    insert_title(connection, entry, &title).map(|id| GiftOutput::TitleSaved(entry, id))
}

fn insert_title(
    connection: &Connection,
    entry: GiftEntryId,
    title: &GiftTitle,
) -> Result<GiftTitleId, Failed> {
    connection
        .execute(
            "INSERT INTO gift_titles (entry_id, title, author, isbn, year, copies)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                entry.0,
                title.title,
                title.author,
                title.isbn,
                title.year,
                title.copies,
            ],
        )
        .map_err(storage)?;
    Ok(GiftTitleId(connection.last_insert_rowid()))
}

fn write_title(connection: &Connection, id: GiftTitleId, title: &GiftTitle) -> Result<(), Failed> {
    connection
        .execute(
            "UPDATE gift_titles SET title = ?2, author = ?3, isbn = ?4, year = ?5, copies = ?6,
                 row_version = row_version + 1
             WHERE id = ?1",
            params![
                id.0,
                title.title,
                title.author,
                title.isbn,
                title.year,
                title.copies,
            ],
        )
        .map_err(storage)?;
    Ok(())
}

/// The stored title `id` of `entry`, once `row_version` is the version it has.
fn title_of(
    connection: &Connection,
    entry: GiftEntryId,
    id: GiftTitleId,
    row_version: i64,
) -> Result<StoredTitle, Failed> {
    let stored = connection
        .prepare_cached(&format!(
            "SELECT {TITLE_COLUMNS} FROM gift_titles t WHERE t.id = ?1 AND t.entry_id = ?2"
        ))
        .and_then(|mut statement| statement.query_row([id.0, entry.0], title).optional())
        .map_err(storage)?
        .ok_or_else(|| refused(GiftChangeRefusal::UnknownTitle))?;
    if stored.row_version == row_version {
        return Ok(stored);
    }
    // Accepting it twice, by sending the form again, says what happened (item 22).
    Err(refused(match stored.decision {
        Decision::Accepted { .. } => GiftChangeRefusal::AlreadyAccepted,
        Decision::Waiting | Decision::Refused { .. } => GiftChangeRefusal::Stale,
    }))
}

/// The stored title, unless it was accepted: an accepted one is a book of the library.
fn undecided(
    connection: &Connection,
    entry: GiftEntryId,
    id: GiftTitleId,
    row_version: i64,
) -> Result<StoredTitle, Failed> {
    let stored = title_of(connection, entry, id, row_version)?;
    match stored.decision {
        Decision::Accepted { .. } => Err(refused(GiftChangeRefusal::AlreadyAccepted)),
        Decision::Waiting | Decision::Refused { .. } => Ok(stored),
    }
}

/// Accepts a title: its record, stored now when new, its Items with their source, and the
/// copies not accepted left waiting as a title of their own (item 22).
fn accept(
    tx: &WriteTx<'_>,
    entry: GiftEntryId,
    acceptance: &Acceptance,
) -> Result<Accepted, Failed> {
    let connection = tx.connection();
    let id = acceptance.title;
    let stored = undecided(connection, entry, id, acceptance.row_version)?;
    let waiting = left_waiting(stored.title.copies, acceptance.accepted).map_err(refused)?;
    let instance = match &acceptance.record {
        AcceptedAs::Stored(instance) => {
            if !exists(
                connection,
                "SELECT 1 FROM instances WHERE id = ?1",
                instance.0,
            )? {
                return Err(refused(GiftChangeRefusal::UnknownRecord));
            }
            *instance
        }
        AcceptedAs::New(record) => {
            crate::catalog::add_record_for(tx, record).map_err(|failure| match failure {
                CommandFailed::Rejected(WriteRefusal::Catalog(
                    CatalogRefusal::HeadingsNotInCatalog(_),
                )) => refused(GiftChangeRefusal::AuthorNotInCatalog),
                CommandFailed::Rejected(_) => refused(GiftChangeRefusal::RecordRefused),
                failure => failure,
            })?
        }
    };
    let items = make_copies(
        connection,
        instance,
        &acceptance.copies,
        (acceptance.accepted, 0),
    )
    .map_err(|failure| match failure {
        CommandFailed::Rejected(WriteRefusal::OrderLines(LineChangeRefusal::Items(refusal))) => {
            refused(GiftChangeRefusal::Items(refusal))
        }
        failure => failure,
    })?;
    let kind: String = connection
        .query_row(
            "SELECT kind FROM gift_entries WHERE id = ?1",
            [entry.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    let source = GiftKind::from_name(&kind).unwrap_or_default().source();
    for item in &items {
        set_source(connection, *item, source, Some(id)).map_err(storage)?;
    }
    connection
        .execute(
            "UPDATE gift_titles SET decision = 'accepted', decided_on = ?2, destination = NULL,
                 instance_id = ?3, copies = ?4, row_version = row_version + 1
             WHERE id = ?1",
            params![
                id.0,
                acceptance.today.to_string(),
                instance.0,
                acceptance.accepted
            ],
        )
        .map_err(storage)?;
    if waiting > 0 {
        let rest = GiftTitle {
            copies: waiting,
            ..stored.title
        };
        insert_title(connection, entry, &rest)?;
    }
    crate::catalog::record_changed(tx, instance)?;
    announce_first_copy(tx, instance, Arrival::GiftTitle(id.0), acceptance.today)?;
    Ok(Accepted {
        entry,
        title: id,
        instance,
        items,
    })
}

/// Says how the library came to have `item`; `title` is the title of an entry that made it.
pub(crate) fn set_source(
    connection: &Connection,
    item: ItemId,
    source: ItemSource,
    title: Option<GiftTitleId>,
) -> rusqlite::Result<()> {
    connection
        .prepare_cached(
            "INSERT INTO item_sources (item_id, source, title_id) VALUES (?1, ?2, ?3)
             ON CONFLICT (item_id) DO UPDATE SET source = ?2, title_id = ?3",
        )?
        .execute(params![item.0, source.as_str(), title.map(|title| title.0)])?;
    Ok(())
}

/// Gives a restored Item its source back; whether its title took it back too: one put back
/// to wait since, or with other Items in their place, does not (item 25).
pub(crate) fn restore_source(
    connection: &Connection,
    item: ItemId,
    instance: InstanceId,
    kept: SourceImage,
) -> rusqlite::Result<bool> {
    let title = match kept.title {
        Some(title) => connection
            .prepare_cached(
                "UPDATE gift_titles SET instance_id = coalesce(instance_id, ?2)
                 WHERE id = ?1 AND decision = 'accepted'
                   AND (SELECT count(*) FROM item_sources s WHERE s.title_id = ?1) < copies
                 RETURNING id",
            )?
            .query_row([title.0, instance.0], |row| row.get(0).map(GiftTitleId))
            .optional()?,
        None => None,
    };
    set_source(connection, item, kept.source, title)?;
    Ok(title == kept.title)
}

fn reopen(
    tx: &WriteTx<'_>,
    entry: GiftEntryId,
    id: GiftTitleId,
    row_version: i64,
) -> Result<GiftOutput, Failed> {
    let connection = tx.connection();
    let given = match title_of(connection, entry, id, row_version)?.decision {
        Decision::Waiting => return Err(refused(GiftChangeRefusal::AlreadyWaiting)),
        Decision::Accepted { items, .. } if items > 0 => {
            return Err(refused(GiftChangeRefusal::HasItems { items }));
        }
        Decision::Accepted { instance, .. } => instance,
        Decision::Refused { .. } => None,
    };
    connection
        .execute(
            "UPDATE gift_titles SET decision = 'waiting', decided_on = NULL, destination = NULL,
                 instance_id = NULL, row_version = row_version + 1
             WHERE id = ?1",
            [id.0],
        )
        .map_err(storage)?;
    if let Some(instance) = given {
        announce_no_copy(tx, instance)?;
    }
    Ok(GiftOutput::TitleSaved(entry, id))
}

/// The columns [`title`] reads, of `gift_titles t`.
const TITLE_COLUMNS: &str = "t.id, t.row_version, t.title, t.author, t.isbn, t.year, t.copies, \
     t.decision, t.decided_on, t.destination, t.instance_id, \
     (SELECT count(*) FROM item_sources s WHERE s.title_id = t.id)";

/// A stored text the schema's `CHECK` does not allow.
fn unreadable(at: usize, text: &str) -> rusqlite::Error {
    crate::late_orders::conversion(at, text)
}

fn title(row: &Row<'_>) -> rusqlite::Result<StoredTitle> {
    let decision: String = row.get(7)?;
    let decision = match decision.as_str() {
        "waiting" => Decision::Waiting,
        "accepted" => Decision::Accepted {
            instance: row.get::<_, Option<i64>>(10)?.map(InstanceId),
            items: row.get(11)?,
            on: crate::baskets::day(row, 8)?,
        },
        "refused" => {
            let destination: String = row.get(9)?;
            Decision::Refused {
                destination: Destination::from_name(&destination)
                    .ok_or_else(|| unreadable(9, &destination))?,
                on: crate::baskets::day(row, 8)?,
            }
        }
        other => return Err(unreadable(7, other)),
    };
    Ok(StoredTitle {
        id: GiftTitleId(row.get(0)?),
        row_version: row.get(1)?,
        title: GiftTitle {
            title: row.get(2)?,
            author: row.get(3)?,
            isbn: row.get(4)?,
            year: row.get(5)?,
            copies: row.get(6)?,
        },
        decision,
    })
}

/// The stored kind of the column `at`.
pub(crate) fn kind(row: &Row<'_>, at: usize) -> rusqlite::Result<GiftKind> {
    let name: String = row.get(at)?;
    GiftKind::from_name(&name).ok_or_else(|| unreadable(at, &name))
}

/// How the library came to have an Item, in column `at` of `row`; none when not known.
pub(crate) fn source_at(row: &Row<'_>, at: usize) -> rusqlite::Result<Option<ItemSource>> {
    row.get::<_, Option<String>>(at)?
        .map(|name| ItemSource::from_name(&name).ok_or_else(|| unreadable(at, &name)))
        .transpose()
}

fn read(
    connection: &Connection,
    id: GiftEntryId,
    names_for: Option<StaffId>,
) -> Result<Option<StoredEntry>, StoreError> {
    let stored = connection
        .prepare_cached(
            "SELECT row_version, kind, donor_id, branch_id, received_on, note
             FROM gift_entries WHERE id = ?1",
        )?
        .query_row([id.0], |row| {
            Ok((
                row.get(0)?,
                GiftEntry {
                    kind: kind(row, 1)?,
                    donor: row.get::<_, Option<i64>>(2)?.map(DonorId),
                    branch: BranchId(row.get(3)?),
                    received_on: crate::baskets::day(row, 4)?,
                    note: row.get::<_, Option<String>>(5)?.unwrap_or_default(),
                },
            ))
        })
        .optional()?;
    let Some((row_version, entry)) = stored else {
        return Ok(None);
    };
    let titles = connection
        .prepare_cached(&format!(
            "SELECT {TITLE_COLUMNS} FROM gift_titles t WHERE t.entry_id = ?1 ORDER BY t.id"
        ))?
        .query_map([id.0], title)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let sight = crate::donors::sight_of(connection, names_for)?;
    let donor = entry
        .donor
        .map(|donor| crate::donors::name(connection, donor, &sight))
        .transpose()?;
    Ok(Some(StoredEntry {
        id,
        row_version,
        entry,
        donor,
        titles,
    }))
}

/// Which entries a query of the list takes; `?1` is the donor and `?2` whether only the
/// ones with a title waiting.
const ASKED: &str = "(?1 IS NULL OR e.donor_id = ?1)
     AND (NOT ?2 OR EXISTS (SELECT 1 FROM gift_titles t
                            WHERE t.entry_id = e.id AND t.decision = 'waiting'))";

fn list(connection: &Connection, query: &EntryQuery) -> Result<EntryPage, StoreError> {
    let donor = query.donor.map(|donor| donor.0);
    let total: i64 = connection
        .prepare_cached(&format!(
            "SELECT count(*) FROM gift_entries e WHERE {ASKED}"
        ))?
        .query_row(params![donor, query.waiting], |row| row.get(0))?;
    let limit = i64::try_from(PAGE_SIZE).unwrap_or(i64::MAX);
    let offset = i64::try_from(query.page.saturating_mul(PAGE_SIZE)).unwrap_or(i64::MAX);
    let mut lines = connection
        .prepare_cached(&format!(
            "SELECT e.id, e.kind, e.donor_id, e.branch_id, e.received_on,
                    coalesce(sum(t.copies) FILTER (WHERE t.decision = 'waiting'), 0),
                    coalesce(sum(t.copies) FILTER (WHERE t.decision = 'accepted'), 0),
                    coalesce(sum(t.copies) FILTER (WHERE t.decision = 'refused'), 0)
             FROM gift_entries e LEFT JOIN gift_titles t ON t.entry_id = e.id
             WHERE {ASKED}
             GROUP BY e.id ORDER BY e.received_on DESC, e.id DESC LIMIT ?3 OFFSET ?4"
        ))?
        .query_map(params![donor, query.waiting, limit, offset], |row| {
            Ok(EntryLine {
                id: GiftEntryId(row.get(0)?),
                kind: kind(row, 1)?,
                donor: row
                    .get::<_, Option<i64>>(2)?
                    .map(|donor| (DonorId(donor), DonorName::Erased)),
                branch: BranchId(row.get(3)?),
                received_on: crate::baskets::day(row, 4)?,
                copies: CopyCounts {
                    waiting: row.get(5)?,
                    accepted: row.get(6)?,
                    refused: row.get(7)?,
                },
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let sight = crate::donors::sight_of(connection, query.names_for)?;
    for line in &mut lines {
        if let Some((donor, name)) = &mut line.donor {
            *name = crate::donors::name(connection, *donor, &sight)?;
        }
    }
    Ok(EntryPage {
        lines,
        total: usize::try_from(total).unwrap_or_default(),
    })
}

/// The place of the Item made last from the entry (item 31).
fn last_place(connection: &Connection, id: GiftEntryId) -> rusqlite::Result<Option<ItemPlace>> {
    connection
        .prepare_cached(
            "SELECT i.home_branch, i.policy_id, i.sublocation_id, i.collection_id
             FROM gift_titles t JOIN item_sources s ON s.title_id = t.id
                  JOIN items i ON i.id = s.item_id
             WHERE t.entry_id = ?1 ORDER BY i.id DESC LIMIT 1",
        )?
        .query_row([id.0], |row| {
            Ok(ItemPlace {
                branch: BranchId(row.get(0)?),
                policy: row.get::<_, Option<i64>>(1)?.map(PolicyId),
                location: row.get::<_, Option<i64>>(2)?.map(SublocationId),
                collection: row.get::<_, Option<i64>>(3)?.map(CollectionId),
            })
        })
        .optional()
}

fn unavailable(error: &impl std::fmt::Display) -> GiftsError {
    GiftsError::Unavailable(error.to_string())
}

impl Gifts for ElzevirStore {
    fn gift_entries(&self, query: &EntryQuery) -> Result<EntryPage, GiftsError> {
        self.readers()
            .read(|connection| list(connection, query))
            .map_err(|error: StoreError| unavailable(&error))
    }

    fn gift_entry(
        &self,
        id: GiftEntryId,
        names_for: Option<StaffId>,
    ) -> Result<Option<StoredEntry>, GiftsError> {
        self.readers()
            .read(|connection| read(connection, id, names_for))
            .map_err(|error: StoreError| unavailable(&error))
    }

    fn last_place(&self, id: GiftEntryId) -> Result<Option<ItemPlace>, GiftsError> {
        self.readers()
            .read(|connection| last_place(connection, id))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn change_gifts(&self, actor: StaffId, command: GiftCommand) -> Result<GiftOutput, GiftsError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::Gifts(command))
            .map_err(|error| match error {
                SubmitError::Busy => GiftsError::Busy,
                SubmitError::Closed => unavailable(&error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::Gifts(output)) => Ok(output),
            Ok(_) => Err(GiftsError::Unavailable(
                "the writer answered with another result".to_owned(),
            )),
            Err(CommandFailed::Rejected(WriteRefusal::Gifts(refusal))) => {
                Err(GiftsError::Refused(refusal))
            }
            Err(error) => Err(unavailable(&error)),
        }
    }
}
