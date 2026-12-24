// SPDX-License-Identifier: GPL-3.0-or-later
//! What there is to undo (docs/specs/catalog/undo.md, section 5): the last save of a block
//! or an authority, and what a save changed that is still as it left it.

use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::undo::{KeptSave, Saved};
use elzevir_domain::catalog::{AgentId, SubjectId};
use rusqlite::{Connection, OptionalExtension, params};

use super::entity;
use crate::StoreError;
use crate::cached::CachedStatements;
use crate::statements::{kind_number, kind_of};

/// The newest save that is the last one of any of `saved`.
pub(crate) fn last_save(
    connection: &Connection,
    saved: &[Saved],
) -> Result<Option<i64>, StoreError> {
    let mut newest: Option<i64> = None;
    for saved in saved {
        let save = match saved {
            Saved::Block(block) => connection.query_row_cached(
                "SELECT audit_seq FROM last_saves WHERE entity_kind = ?1 AND entity_id = ?2",
                params![kind_number(block.entity), block.id],
                |row| row.get(0),
            ),
            Saved::Authority(authority) => {
                let (class, id) = match authority {
                    LinkedAuthority::Agent(agent) => ("agent", agent.0),
                    LinkedAuthority::Subject(subject) => ("subject", subject.0),
                };
                connection.query_row_cached(
                    "SELECT audit_seq FROM last_renamings WHERE class = ?1 AND id = ?2",
                    params![class, id],
                    |row| row.get(0),
                )
            }
        };
        newest = newest.max(save.optional()?);
    }
    Ok(newest)
}

/// The entry `save` of the log, with what of it can go back.
pub(crate) fn kept_save(
    connection: &Connection,
    save: i64,
) -> Result<Option<KeptSave>, StoreError> {
    let entry: Option<(Option<String>, Option<String>)> = connection
        .query_row_cached(
            "SELECT l.at, s.login FROM audit_log l LEFT JOIN staff_accounts s ON s.id = l.actor
             WHERE l.seq = ?1",
            params![save],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((at, by)) = entry else {
        return Ok(None);
    };
    let mut kept = blocks(connection, save)?;
    kept.extend(names(connection, save)?);
    let merge = crate::record_merge::kept_merge(connection, save)?;
    Ok(Some(KeptSave {
        save,
        at,
        by,
        kept,
        merge,
    }))
}

fn blocks(connection: &Connection, save: i64) -> Result<Vec<(Saved, String)>, StoreError> {
    let mut statement = connection.prepare_cached(
        "SELECT s.entity_kind, s.entity_id, coalesce(h.title, w.title, n.title, i.barcode,
                                                     i.inventory_number, s.entity_id)
         FROM last_saves s
         LEFT JOIN hubs h ON s.entity_kind = 1 AND h.id = s.entity_id
         LEFT JOIN works w ON s.entity_kind = 2 AND w.id = s.entity_id
         LEFT JOIN instances n ON s.entity_kind = 3 AND n.id = s.entity_id
         LEFT JOIN items i ON s.entity_kind = 4 AND i.id = s.entity_id
         WHERE s.audit_seq = ?1 ORDER BY s.entity_kind, s.entity_id",
    )?;
    let rows = statement
        .query_map(params![save], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?
        .collect::<Result<Vec<(i64, i64, String)>, _>>()?;
    rows.into_iter()
        .map(|(kind, id, name)| Ok((Saved::Block(entity(kind_of(kind)?, id)), name)))
        .collect()
}

/// The authority a renaming names first: that of the same record goes with it.
fn names(connection: &Connection, save: i64) -> Result<Vec<(Saved, String)>, StoreError> {
    let saved = super::undo::saving(connection, save)?
        .and_then(|command| elzevir_app::undo::renamed_authority(&command));
    let Some(authority) = saved else {
        return Ok(Vec::new());
    };
    let (class, id) = match authority {
        LinkedAuthority::Agent(AgentId(id)) => ("agent", id),
        LinkedAuthority::Subject(SubjectId(id)) => ("subject", id),
    };
    let heading: Option<String> = connection
        .query_row_cached(
            "SELECT coalesce(a.heading, s.heading) FROM last_renamings r
             LEFT JOIN agents a ON r.class = 'agent' AND a.id = r.id
             LEFT JOIN subjects s ON r.class = 'subject' AND s.id = r.id
             WHERE r.class = ?1 AND r.id = ?2 AND r.audit_seq = ?3",
            params![class, id, save],
            |row| row.get(0),
        )
        .optional()?;
    Ok(heading
        .into_iter()
        .map(|heading| (Saved::Authority(authority), heading))
        .collect())
}
