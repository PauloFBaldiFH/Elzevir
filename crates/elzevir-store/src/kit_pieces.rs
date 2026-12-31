// SPDX-License-Identifier: GPL-3.0-or-later
//! `circ.count_pieces` and what is missing of the kits (docs/specs/circulation/kits.md).

use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::kit_pieces::{
    CountPieces, CountPiecesRefusal, IncompleteKit, IncompleteKits, ItemPieces, KITS_PER_PAGE,
    KitsAsked,
};
use elzevir_app::loans::PartsTold;
use elzevir_domain::catalog::ItemId;
use elzevir_domain::item_note::ItemNotes;
use elzevir_domain::pieces::{
    MissingPiece, missing_after, missing_told, pieces_of, still_missing, told,
};
use elzevir_domain::statement::{EntityKind, EntityRef};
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

/// What `item` comes with: its pieces, then the note of its parts (item 4; docs/specs/circulation/check-in.md, item 34).
pub(crate) fn desk_parts(c: &Connection, item: ItemId) -> Result<Option<PartsTold>, StoreError> {
    let statements = read_statements(c, subject(item))?;
    let pieces = pieces_of(&statements);
    let missing = if pieces.is_empty() {
        Vec::new()
    } else {
        still_missing(&pieces, &recorded(c, item)?)
    };
    let both = [told(&pieces), ItemNotes::of(&statements).parts];
    let parts: Vec<String> = both.into_iter().flatten().collect();
    Ok((!parts.is_empty()).then(|| PartsTold {
        parts: parts.join("; "),
        missing: missing_told(&missing),
    }))
}

/// The same for a checkout, whose facts have the two apart (item 9).
pub(crate) fn told_apart(
    c: &Connection,
    item: ItemId,
) -> Result<(Option<String>, Option<String>), StoreError> {
    Ok(desk_parts(c, item)?.map_or((None, None), |told| (Some(told.parts), told.missing)))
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
    }))
}

/// Applies `circ.count_pieces` (item 6).
pub(crate) fn count(connection: &Connection, asked: &CountPieces) -> Applied {
    let kit = pieces_of_item(connection, asked.item)?
        .ok_or_else(|| refused(CountPiecesRefusal::UnknownItem))?;
    let pieces = kit.pieces();
    if pieces.is_empty() {
        return Err(refused(CountPiecesRefusal::NoPieces));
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
    Ok(WriteOutput::Circulation(CirculationOutput::PiecesCounted {
        missing,
    }))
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
       AND EXISTS (
         SELECT 1 FROM missing_pieces m
         JOIN statements s ON s.subject_kind = 4 AND s.subject_id = m.item_id
          AND s.parent IS NULL AND s.label = m.piece
         JOIN ontology_names p ON p.id = s.property AND p.name = 'hasPart'
         JOIN ontology_names k ON k.id = s.class AND k.name = 'Item'
         WHERE m.item_id = i.id
           AND (SELECT count(*) FROM statements c WHERE c.parent = s.id) = 1
           AND EXISTS (SELECT 1 FROM statements c JOIN ontology_names q ON q.id = c.property
                       WHERE c.parent = s.id AND q.name = 'count' AND c.literal IS NOT NULL))";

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
             {INCOMPLETE} ORDER BY n.title, i.id LIMIT ?2 OFFSET ?3"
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
                    },
                ))
            },
        )?
        .collect::<Result<_, _>>()?;
    let mut kits = Vec::with_capacity(read.len());
    for (item, mut kit) in read {
        kit.missing = pieces_of_item(c, ItemId(item))?.map_or_else(Vec::new, |one| one.missing());
        kits.push(kit);
    }
    Ok(IncompleteKits {
        total: u64::try_from(total).unwrap_or_default(),
        kits,
    })
}
