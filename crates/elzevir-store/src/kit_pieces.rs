// SPDX-License-Identifier: GPL-3.0-or-later
//! `circ.count_pieces` and what is missing of the kits (docs/specs/circulation/kits.md).

use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::kit_pieces::{
    CountPieces, CountPiecesRefusal, InKit, IncompleteKit, IncompleteKits, ItemPieces,
    KITS_PER_PAGE, KitCommand, KitItem, KitRefusal, KitsAsked,
};
use elzevir_domain::catalog::ItemId;
use elzevir_domain::item_note::ItemNotes;
use elzevir_domain::pieces::{
    CountRefusal, MissingPiece, PartsTold, missing_after, missing_told, pieces_of, still_missing,
    told,
};
use elzevir_domain::statement::{EntityKind, EntityRef};
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, params};

use crate::holds::date;
use crate::statements::read_statements;
use crate::{CommandFailed, StoreError};

type Applied = Result<WriteOutput, CommandFailed<WriteRefusal>>;

fn refused(refusal: CountPiecesRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Pieces(
        refusal,
    )))
}

const fn subject(item: ItemId) -> EntityRef {
    EntityRef {
        entity: EntityKind::Item,
        id: item.0,
    }
}

/// Most Items in a kit.
const MAX_ITEMS: usize = 200;

/// The Items kept in `kit`, by title (item 14).
fn items_in(c: &Connection, kit: ItemId) -> rusqlite::Result<Vec<KitItem>> {
    c.prepare_cached(
        "SELECT k.item_id, i.barcode, n.title, k.missing_since
         FROM kit_items k JOIN items i ON i.id = k.item_id JOIN instances n ON n.id = i.instance_id
         WHERE k.kit_id = ?1 ORDER BY n.title COLLATE NAMES, i.barcode, i.id",
    )?
    .query_map([kit.0], |row| {
        Ok(KitItem {
            item: ItemId(row.get(0)?),
            barcode: row.get(1)?,
            title: row.get(2)?,
            missing_since: (row.get::<_, Option<String>>(3)?)
                .map(|day| date(&day, 3))
                .transpose()?,
        })
    })?
    .collect()
}

/// The numbers of the Items kept in `kit` (item 22).
pub(crate) fn kept_in(c: &Connection, kit: ItemId) -> rusqlite::Result<Vec<ItemId>> {
    c.prepare_cached("SELECT item_id FROM kit_items WHERE kit_id = ?1 ORDER BY item_id")?
        .query_map([kit.0], |row| row.get(0).map(ItemId))?
        .collect()
}

/// The kit `item` is in (item 17).
pub(crate) fn kit_of(c: &Connection, item: ItemId) -> rusqlite::Result<Option<InKit>> {
    c.prepare_cached(
        "SELECT i.id, coalesce(i.barcode, n.title)
         FROM kit_items k JOIN items i ON i.id = k.kit_id JOIN instances n ON n.id = i.instance_id
         WHERE k.item_id = ?1",
    )?
    .query_row([item.0], |row| {
        Ok(InKit {
            kit: ItemId(row.get(0)?),
            name: row.get(1)?,
        })
    })
    .optional()
}

/// `item` was read at the desk: it is missing from its kit no more (item 19). Returns the kit.
pub(crate) fn seen(c: &Connection, item: ItemId) -> rusqlite::Result<Option<InKit>> {
    let kit = kit_of(c, item)?;
    if kit.is_some() {
        c.prepare_cached("UPDATE kit_items SET missing_since = NULL WHERE item_id = ?1")?
            .execute([item.0])?;
    }
    Ok(kit)
}

fn kit_refused(refusal: KitRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Kit(refusal)))
}

/// Whether the query over one Item finds anything.
fn any(c: &Connection, sql: &str, item: ItemId) -> Result<bool, StoreError> {
    Ok(c.prepare_cached(sql)?.exists([item.0])?)
}

const OUT: &str = "SELECT 1 FROM items_out WHERE item_id = ?1";

/// Applies [`KitCommand`] (items 14 to 16).
///
/// Koha: `Koha::Item::add_to_bundle` and `Koha::Item::remove_from_bundle`.
pub(crate) fn change(connection: &Connection, command: &KitCommand) -> Applied {
    let item = match command {
        KitCommand::Put { kit, barcode, at } => {
            let scanned = crate::policy::scanned_barcode(connection, barcode.trim())
                .map_err(StoreError::from)?;
            let item = connection
                .prepare_cached("SELECT id FROM items WHERE barcode = ?1")
                .and_then(|mut found| found.query_row([scanned], |row| row.get(0)).optional())
                .map_err(StoreError::from)?
                .map(ItemId)
                .ok_or_else(|| kit_refused(KitRefusal::UnknownItem))?;
            if let Some(refusal) = kept_from(connection, *kit, item)? {
                return Err(kit_refused(refusal));
            }
            connection
                .execute(
                    "INSERT INTO kit_items (item_id, kit_id, since) VALUES (?1, ?2, ?3)",
                    params![item.0, kit.0, at.date().to_string()],
                )
                .map_err(StoreError::from)?;
            item
        }
        KitCommand::TakeOut { kit, item } => {
            let within = kit_of(connection, *item).map_err(StoreError::from)?;
            if within.is_none_or(|within| within.kit != *kit) {
                return Err(kit_refused(KitRefusal::NotInKit));
            }
            if any(connection, OUT, *kit)? {
                return Err(kit_refused(KitRefusal::KitOnLoan));
            }
            connection
                .execute("DELETE FROM kit_items WHERE item_id = ?1", [item.0])
                .map_err(StoreError::from)?;
            *item
        }
    };
    Ok(WriteOutput::Circulation(CirculationOutput::KitChanged(
        item,
    )))
}

/// Why `item` does not go into `kit` (item 15).
fn kept_from(c: &Connection, kit: ItemId, item: ItemId) -> Result<Option<KitRefusal>, StoreError> {
    if !any(c, "SELECT 1 FROM items WHERE id = ?1", kit)? {
        return Ok(Some(KitRefusal::UnknownKit));
    }
    if kit == item {
        return Ok(Some(KitRefusal::Itself));
    }
    if any(c, "SELECT 1 FROM kit_items WHERE kit_id = ?1", item)? {
        return Ok(Some(KitRefusal::IsKit));
    }
    if kit_of(c, kit)?.is_some() {
        return Ok(Some(KitRefusal::KitInKit));
    }
    if let Some(within) = kit_of(c, item)? {
        return Ok(Some(KitRefusal::AlreadyInKit(within.name)));
    }
    if any(c, OUT, kit)? {
        return Ok(Some(KitRefusal::KitOnLoan));
    }
    if any(c, OUT, item)? {
        return Ok(Some(KitRefusal::ItemOnLoan));
    }
    if any(c, "SELECT 1 FROM holds WHERE item_id = ?1", item)? {
        return Ok(Some(KitRefusal::ItemOnHold));
    }
    Ok((items_in(c, kit)?.len() >= MAX_ITEMS).then_some(KitRefusal::Full))
}

/// What `item` comes with: its pieces, then the note of its parts (item 4; docs/specs/circulation/check-in.md, item 34).
pub(crate) fn desk_parts(c: &Connection, item: ItemId) -> Result<Option<PartsTold>, StoreError> {
    let statements = read_statements(c, subject(item))?;
    let pieces = pieces_of(&statements);
    let missing = if pieces.is_empty() {
        Vec::new()
    } else {
        still_missing(&pieces, &recorded(c, item)?)
    };
    let items = items_in(c, item)?;
    let list = |which: &dyn Fn(&&KitItem) -> bool| {
        let told: Vec<String> = items.iter().filter(which).map(KitItem::told).collect();
        (!told.is_empty()).then(|| told.join(", "))
    };
    let all = [
        told(&pieces),
        list(&|_| true),
        ItemNotes::of(&statements).parts,
    ];
    let parts: Vec<String> = all.into_iter().flatten().collect();
    let gone = [
        missing_told(&missing),
        list(&|one| one.missing_since.is_some()),
    ];
    let gone: Vec<String> = gone.into_iter().flatten().collect();
    Ok((!parts.is_empty()).then(|| PartsTold {
        parts: parts.join("; "),
        missing: (!gone.is_empty()).then(|| gone.join(", ")),
    }))
}

/// What the last count of `item` missed.
fn recorded(c: &Connection, item: ItemId) -> rusqlite::Result<Vec<MissingPiece>> {
    c.prepare_cached(
        "SELECT piece, missing, since FROM missing_pieces WHERE item_id = ?1 ORDER BY piece",
    )?
    .query_map([item.0], |row| {
        let since: String = row.get(2)?;
        Ok(MissingPiece {
            name: row.get(0)?,
            missing: row.get(1)?,
            since: date(&since, 2)?,
        })
    })?
    .collect()
}

/// The pieces of `item`, or `None` when it is not in the catalog.
pub(crate) fn pieces_of_item(
    c: &Connection,
    item: ItemId,
) -> Result<Option<ItemPieces>, StoreError> {
    let row_version = c
        .prepare_cached("SELECT row_version FROM items WHERE id = ?1")?
        .query_row([item.0], |row| row.get(0))
        .optional()?;
    let Some(row_version) = row_version else {
        return Ok(None);
    };
    Ok(Some(ItemPieces {
        row_version,
        statements: read_statements(c, subject(item))?,
        recorded: recorded(c, item)?,
        items: items_in(c, item)?,
        within: kit_of(c, item)?,
    }))
}

/// Applies `circ.count_pieces` (item 6).
pub(crate) fn count(connection: &Connection, asked: &CountPieces) -> Applied {
    let kit = pieces_of_item(connection, asked.item)?
        .ok_or_else(|| refused(CountPiecesRefusal::UnknownItem))?;
    let pieces = kit.pieces();
    if !kit.is_kit() {
        return Err(refused(CountPiecesRefusal::NoPieces));
    }
    // The Items counted are those of the kit, as its pieces are those of the list.
    let mut counted: Vec<ItemId> = asked.items.iter().map(|(item, _)| *item).collect();
    let mut kept: Vec<ItemId> = kit.items.iter().map(|one| one.item).collect();
    counted.sort_unstable();
    kept.sort_unstable();
    if counted != kept {
        return Err(refused(CountRefusal::Stale.into()));
    }
    let known = (pieces.as_slice(), kit.recorded.as_slice());
    let missing = missing_after(known, &asked.counted, asked.at.date())
        .map_err(|refusal| refused(refusal.into()))?;
    forget(connection, asked.item).map_err(StoreError::from)?;
    let mut line = connection
        .prepare_cached(
            "INSERT INTO missing_pieces (item_id, piece, missing, since) VALUES (?1, ?2, ?3, ?4)",
        )
        .map_err(StoreError::from)?;
    for piece in &missing {
        line.execute(params![
            asked.item.0,
            piece.name,
            piece.missing,
            piece.since.to_string()
        ])
        .map_err(StoreError::from)?;
    }
    count_items(connection, &asked.items, asked.at.date()).map_err(StoreError::from)?;
    Ok(WriteOutput::Circulation(CirculationOutput::PiecesCounted {
        missing,
    }))
}

/// Each Item that is not here is missing since the first day it was not (item 18).
fn count_items(c: &Connection, items: &[(ItemId, bool)], today: Date) -> rusqlite::Result<()> {
    let mut line = c.prepare_cached(
        "UPDATE kit_items
         SET missing_since = CASE WHEN ?2 THEN NULL ELSE coalesce(missing_since, ?3) END
         WHERE item_id = ?1",
    )?;
    for (item, here) in items {
        line.execute(params![item.0, here, today.to_string()])?;
    }
    Ok(())
}

fn forget(connection: &Connection, item: ItemId) -> rusqlite::Result<()> {
    connection
        .prepare_cached("DELETE FROM missing_pieces WHERE item_id = ?1")?
        .execute([item.0])?;
    Ok(())
}

/// The Items of `deletion` go for good, and what was missing of them too (item 13).
pub(crate) fn forget_deleted(connection: &Connection, deletion: i64) -> rusqlite::Result<()> {
    connection.execute(
        "DELETE FROM missing_pieces
         WHERE item_id IN (SELECT id FROM deleted_items
                           WHERE audit_seq = ?1 AND image IS NOT NULL AND purged_at IS NULL)",
        [deletion],
    )?;
    Ok(())
}

/// The kits with a piece missing at the branch `?1`, or at any: a line counts while its piece
/// is on the list of the Item, in the shape [`pieces_of`] reads.
const INCOMPLETE: &str = "FROM items i JOIN instances n ON n.id = i.instance_id
     WHERE (?1 IS NULL OR i.holding_branch = ?1)
       AND (EXISTS (SELECT 1 FROM kit_items k WHERE k.kit_id = i.id AND k.missing_since IS NOT NULL)
         OR EXISTS (
         SELECT 1 FROM missing_pieces m
         JOIN statements s ON s.subject_kind = 4 AND s.subject_id = m.item_id
          AND s.parent IS NULL AND s.label = m.piece
         JOIN ontology_names p ON p.id = s.property AND p.name = 'hasPart'
         JOIN ontology_names k ON k.id = s.class AND k.name = 'Item'
         WHERE m.item_id = i.id
           AND (SELECT count(*) FROM statements c WHERE c.parent = s.id) = 1
           AND EXISTS (SELECT 1 FROM statements c JOIN ontology_names q ON q.id = c.property
                       WHERE c.parent = s.id AND q.name = 'count' AND c.literal IS NOT NULL)))";

/// A page of the kits with a piece missing (item 11).
pub(crate) fn incomplete(c: &Connection, asked: KitsAsked) -> Result<IncompleteKits, StoreError> {
    let branch = asked.branch.map(|branch| branch.0);
    let total: i64 = c
        .prepare_cached(&format!("SELECT count(*) {INCOMPLETE}"))?
        .query_row([branch], |row| row.get(0))?;
    let skipped = asked.page.saturating_sub(1).saturating_mul(KITS_PER_PAGE);
    let read: Vec<(i64, IncompleteKit)> = c
        .prepare_cached(&format!(
            "SELECT i.id, i.barcode, n.title,
                    (SELECT name FROM branches b WHERE b.id = i.holding_branch)
             {INCOMPLETE} ORDER BY n.title COLLATE NAMES, i.id LIMIT ?2 OFFSET ?3"
        ))?
        .query_map(
            params![
                branch,
                i64::try_from(KITS_PER_PAGE).unwrap_or(i64::MAX),
                i64::try_from(skipped).unwrap_or(i64::MAX)
            ],
            |row| {
                Ok((
                    row.get(0)?,
                    IncompleteKit {
                        barcode: row.get(1)?,
                        title: row.get(2)?,
                        branch: row.get(3)?,
                        missing: Vec::new(),
                        items: Vec::new(),
                    },
                ))
            },
        )?
        .collect::<Result<_, _>>()?;
    let mut kits = Vec::with_capacity(read.len());
    for (item, mut kit) in read {
        if let Some(one) = pieces_of_item(c, ItemId(item))? {
            kit.missing = one.missing();
            kit.items = one.items;
            kit.items.retain(|item| item.missing_since.is_some());
        }
        kits.push(kit);
    }
    Ok(IncompleteKits {
        total: u64::try_from(total).unwrap_or_default(),
        kits,
    })
}
