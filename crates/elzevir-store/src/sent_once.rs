// SPDX-License-Identifier: GPL-3.0-or-later
//! A form sent twice, by a double click or the page sent again, is done once
//! (docs/specs/acquisitions/orders.md, item 29). The form names its sending, the command
//! carries the name into the audit log, and the writer looks for it there: the payments have a
//! column of their own for it ([`crate::accounts::recorded`]).

use elzevir_app::accounts::SendId;
use elzevir_app::audit_entities::AuditEntity;
use rusqlite::{OptionalExtension, params};

use crate::WriteTx;

/// How long after the first sending the same one is recognized. A page left open longer than
/// this is sent as new.
const WITHIN: &str = "-7 days";

/// The entry of the audit log an earlier sending `send` of a command of this `kind` left, whose
/// name is at `path` in the command.
pub(crate) fn earlier(
    tx: &WriteTx<'_>,
    (kind, path): (&str, &str),
    send: Option<&SendId>,
) -> rusqlite::Result<Option<i64>> {
    let Some(send) = send else {
        return Ok(None);
    };
    tx.connection()
        .query_row(
            "SELECT seq FROM audit_log
             WHERE kind = ?1 AND at >= strftime('%Y-%m-%dT%H:%M:%SZ', 'now', ?2)
               AND seq <> ?3 AND json_extract(command, ?4) = ?5
             ORDER BY seq LIMIT 1",
            params![kind, WITHIN, tx.audit_seq(), path, send.as_str()],
            |row| row.get(0),
        )
        .optional()
}

/// The `entity` the entry `seq` of the audit log made or changed.
pub(crate) fn touched(
    tx: &WriteTx<'_>,
    seq: i64,
    entity: AuditEntity,
) -> rusqlite::Result<Option<i64>> {
    tx.connection()
        .query_row(
            "SELECT entity_id FROM audit_entities
             WHERE audit_seq = ?1 AND entity_kind = ?2 ORDER BY entity_id LIMIT 1",
            params![seq, entity.number()],
            |row| row.get(0),
        )
        .optional()
}

/// The newest `entity` the entry `seq` of the audit log names: of one copied and its copy, the
/// copy, since numbers only grow.
pub(crate) fn newest_touched(
    tx: &WriteTx<'_>,
    seq: i64,
    entity: AuditEntity,
) -> rusqlite::Result<Option<i64>> {
    tx.connection().query_row(
        "SELECT max(entity_id) FROM audit_entities WHERE audit_seq = ?1 AND entity_kind = ?2",
        params![seq, entity.number()],
        |row| row.get(0),
    )
}
