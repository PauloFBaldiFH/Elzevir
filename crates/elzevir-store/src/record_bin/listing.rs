// SPDX-License-Identifier: GPL-3.0-or-later
//! What the "Bin" screen lists (docs/specs/catalog/record-bin.md, items 35 to 38).

use std::collections::HashMap;

use elzevir_app::bin_listing::{
    BinBlock, BinCounts, BinDeletion, BinLine, BinPage, BinQuery, BinRow, DELETIONS_PER_PAGE,
    Sought,
};
use elzevir_app::entity_image::EntityImage;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::statement::{EntityKind, EntityRef};
use rusqlite::{Connection, OptionalExtension, Row, params};

use super::entity;

/// From the most abstract to the copies, as the list names a deletion by its first block.
const KINDS: [EntityKind; 4] = [
    EntityKind::Hub,
    EntityKind::Work,
    EntityKind::Instance,
    EntityKind::Item,
];

/// What is in the bin of `kind`, deleted from `?1` to `?2`, by number. A Hub that became a
/// series left its number and nothing to restore (item 8).
const fn in_bin(kind: EntityKind) -> &'static str {
    match kind {
        EntityKind::Hub => {
            "SELECT id, title, NULL, NULL, audit_seq, image IS NOT NULL, deleted_at, deleted_by
             FROM deleted_hubs
             WHERE purged_at IS NULL AND image IS NOT NULL
               AND substr(deleted_at, 1, 10) BETWEEN ?1 AND ?2 ORDER BY id"
        }
        EntityKind::Work => {
            "SELECT id, title, NULL, NULL, audit_seq, image IS NOT NULL, deleted_at, deleted_by
             FROM deleted_works
             WHERE purged_at IS NULL AND substr(deleted_at, 1, 10) BETWEEN ?1 AND ?2
             ORDER BY id"
        }
        EntityKind::Instance => {
            "SELECT id, title, NULL, NULL, audit_seq, image IS NOT NULL, deleted_at, deleted_by
             FROM deleted_instances
             WHERE purged_at IS NULL AND substr(deleted_at, 1, 10) BETWEEN ?1 AND ?2
             ORDER BY id"
        }
        EntityKind::Item => {
            "SELECT id, title, barcode, inventory_number, audit_seq, image IS NOT NULL,
                    deleted_at, deleted_by
             FROM deleted_items
             WHERE purged_at IS NULL AND substr(deleted_at, 1, 10) BETWEEN ?1 AND ?2
             ORDER BY id"
        }
    }
}

/// A line being put together: who deleted it is a number until the page is known.
struct Gathered {
    row: BinRow,
    by: Option<i64>,
    found: bool,
}

/// A page of the deletions that still have something in the bin (item 35).
pub(crate) fn deletions(connection: &Connection, query: &BinQuery) -> rusqlite::Result<BinPage> {
    let from = query.from.map_or_else(String::new, |date| date.to_string());
    // Above every date the column can hold.
    let to = query
        .to
        .map_or_else(|| "~".to_owned(), |date| date.to_string());
    let sought = Sought::new(&query.text);
    let mut lines: Vec<Gathered> = Vec::new();
    let mut places: HashMap<i64, usize> = HashMap::new();
    for kind in KINDS {
        let mut statement = connection.prepare_cached(in_bin(kind))?;
        let mut rows = statement.query(params![from, to])?;
        while let Some(row) = rows.next()? {
            gather(row, kind, sought.as_ref(), &mut lines, &mut places)?;
        }
    }
    lines.retain(|line| line.found);
    // The newest first; what one second deleted, by its entry in the log.
    lines.sort_by(|one, other| {
        let order = |line: &Gathered| match line.row.line {
            BinLine::Deletion(deletion) => (1, deletion),
            BinLine::DescriptionOnly(block) => (0, block.id),
        };
        (&other.row.at, order(other)).cmp(&(&one.row.at, order(one)))
    });
    let total = lines.len();
    let page = query
        .page
        .clamp(1, total.div_ceil(DELETIONS_PER_PAGE).max(1));
    let mut rows = Vec::with_capacity(DELETIONS_PER_PAGE);
    for line in lines
        .into_iter()
        .skip((page - 1).saturating_mul(DELETIONS_PER_PAGE))
        .take(DELETIONS_PER_PAGE)
    {
        rows.push(BinRow {
            by: login(connection, line.by)?,
            ..line.row
        });
    }
    Ok(BinPage { rows, total, page })
}

/// The deletions with an image in the bin, deleted on `until` or before, the oldest first
/// (item 52).
pub(crate) fn past_deletions(
    connection: &Connection,
    until: jiff::civil::Date,
) -> rusqlite::Result<Vec<i64>> {
    connection
        .prepare_cached(
            "SELECT audit_seq FROM deleted_hubs
              WHERE image IS NOT NULL AND purged_at IS NULL AND substr(deleted_at, 1, 10) <= ?1
             UNION SELECT audit_seq FROM deleted_works
              WHERE image IS NOT NULL AND purged_at IS NULL AND substr(deleted_at, 1, 10) <= ?1
             UNION SELECT audit_seq FROM deleted_instances
              WHERE image IS NOT NULL AND purged_at IS NULL AND substr(deleted_at, 1, 10) <= ?1
             UNION SELECT audit_seq FROM deleted_items
              WHERE image IS NOT NULL AND purged_at IS NULL AND substr(deleted_at, 1, 10) <= ?1
             ORDER BY 1",
        )?
        .query_map(params![until.to_string()], |row| row.get(0))?
        .collect()
}

/// Adds a block to the line of its deletion.
fn gather(
    row: &Row<'_>,
    kind: EntityKind,
    sought: Option<&Sought>,
    lines: &mut Vec<Gathered>,
    places: &mut HashMap<i64, usize>,
) -> rusqlite::Result<()> {
    let id: i64 = row.get(0)?;
    let title = row.get_ref(1)?.as_str()?;
    let found = match sought {
        Some(sought) => sought.finds(
            id,
            title,
            [
                row.get_ref(2)?.as_str_or_null()?,
                row.get_ref(3)?.as_str_or_null()?,
            ],
        ),
        None => true,
    };
    let kept: bool = row.get(5)?;
    let deletion = row.get::<_, Option<i64>>(4)?.filter(|_| kept);
    if let Some(at) = deletion.and_then(|deletion| places.get(&deletion))
        && let Some(line) = lines.get_mut(*at)
    {
        line.row.counts.add(kind);
        line.found |= found;
        return Ok(());
    }
    let mut counts = BinCounts::default();
    counts.add(kind);
    if let Some(deletion) = deletion {
        places.insert(deletion, lines.len());
    }
    lines.push(Gathered {
        row: BinRow {
            line: deletion.map_or_else(
                || BinLine::DescriptionOnly(entity(kind, id)),
                BinLine::Deletion,
            ),
            title: title.to_owned(),
            kind,
            counts,
            at: row.get(6)?,
            by: None,
        },
        by: row.get(7)?,
        found,
    });
    Ok(())
}

pub(super) fn login(
    connection: &Connection,
    staff: Option<i64>,
) -> rusqlite::Result<Option<String>> {
    let Some(staff) = staff else { return Ok(None) };
    connection
        .prepare_cached("SELECT login FROM staff_accounts WHERE id = ?1")?
        .query_row(params![staff], |row| row.get(0))
        .optional()
}

/// What is left in the bin of `deletion` (item 38).
pub(crate) fn deletion(
    connection: &Connection,
    deletion: i64,
) -> rusqlite::Result<Option<BinDeletion>> {
    let mut found: Option<BinDeletion> = None;
    for kind in KINDS {
        let mut statement = connection.prepare_cached(blocks_of(kind))?;
        let mut rows = statement.query(params![deletion])?;
        while let Some(row) = rows.next()? {
            let block = BinBlock {
                entity: entity(kind, row.get(0)?),
                title: row.get(1)?,
                parent: parent(kind, row)?,
                code: row.get(3)?,
                call_number: row.get(4)?,
                branch: row.get(5)?,
            };
            if let Some(found) = &mut found {
                found.blocks.push(block);
                continue;
            }
            found = Some(BinDeletion {
                deletion,
                at: row.get(6)?,
                by: login(connection, row.get(7)?)?,
                blocks: vec![block],
                records: Vec::new(),
                needed: Vec::new(),
            });
        }
    }
    if let Some(found) = &mut found {
        found.records = connection
            .prepare_cached(
                "SELECT DISTINCT i.id FROM deleted_items d JOIN instances i ON i.id = d.instance_id
                 WHERE d.audit_seq = ?1 AND d.image IS NOT NULL AND d.purged_at IS NULL
                 ORDER BY i.id",
            )?
            .query_map(params![deletion], |row| Ok(InstanceId(row.get(0)?)))?
            .collect::<Result<_, _>>()?;
        found.needed = super::purge::needed(connection, deletion)?;
    }
    Ok(found)
}

/// The blocks of `kind` deletion `?1` left in the bin.
const fn blocks_of(kind: EntityKind) -> &'static str {
    match kind {
        EntityKind::Hub => {
            "SELECT id, title, NULL, NULL, NULL, NULL, deleted_at, deleted_by FROM deleted_hubs
             WHERE audit_seq = ?1 AND image IS NOT NULL AND purged_at IS NULL ORDER BY id"
        }
        EntityKind::Work => {
            "SELECT id, title, image, NULL, NULL, NULL, deleted_at, deleted_by
             FROM deleted_works
             WHERE audit_seq = ?1 AND image IS NOT NULL AND purged_at IS NULL ORDER BY id"
        }
        EntityKind::Instance => {
            "SELECT id, title, work_id, NULL, NULL, NULL, deleted_at, deleted_by
             FROM deleted_instances
             WHERE audit_seq = ?1 AND image IS NOT NULL AND purged_at IS NULL ORDER BY id"
        }
        EntityKind::Item => {
            "SELECT d.id, d.title, d.instance_id, coalesce(d.barcode, d.inventory_number),
                    d.call_number, b.name, d.deleted_at, d.deleted_by
             FROM deleted_items d LEFT JOIN branches b ON b.id = d.home_branch
             WHERE d.audit_seq = ?1 AND d.image IS NOT NULL AND d.purged_at IS NULL
             ORDER BY d.id"
        }
    }
}

/// The block that one of `kind`, read by [`blocks_of`], was under. The Hub of a Work is only
/// in its image; one that does not read shows apart, and the restoration says why.
fn parent(kind: EntityKind, row: &Row<'_>) -> rusqlite::Result<Option<EntityRef>> {
    Ok(match kind {
        EntityKind::Hub => None,
        EntityKind::Work => match EntityImage::decode(row.get_ref(2)?.as_str()?) {
            Ok(EntityImage::Work(work)) => work.hub.map(|hub| entity(EntityKind::Hub, hub.0)),
            _ => None,
        },
        EntityKind::Instance => Some(entity(EntityKind::Work, row.get(2)?)),
        EntityKind::Item => Some(entity(EntityKind::Instance, row.get(2)?)),
    })
}
