// SPDX-License-Identifier: GPL-3.0-or-later
//! Who asked leaves a request between libraries
//! (docs/specs/circulation/interlibrary-loan.md, item 28).

use elzevir_app::audit_entities::AuditEntity;
use elzevir_domain::patron::PatronId;
use rusqlite::{Connection, params};

/// Takes `patron` off every request, open ones too: a request without a patron waits for
/// somebody to give it up.
///
/// Koha: `illrequests.borrowernumber`, `ON DELETE SET NULL`.
pub(crate) fn forget_patron(connection: &Connection, patron: PatronId) -> rusqlite::Result<()> {
    let requests = found(connection, "patron_id = ?1", patron.0)?;
    forget(connection, &requests)
}

/// The daily run: the finished requests of every patron who keeps no reading history, and
/// those of any patron that ended before `cutoff`.
pub(crate) fn retain(connection: &Connection, cutoff: Option<&str>) -> rusqlite::Result<usize> {
    let requests = found(
        connection,
        "finished_on IS NOT NULL AND patron_id IS NOT NULL
         AND ((?1 IS NOT NULL AND finished_on < ?1)
              OR EXISTS (SELECT 1 FROM patrons p
                         WHERE p.id = patron_id AND p.reading_history = 0))",
        cutoff,
    )?;
    forget(connection, &requests)?;
    Ok(requests.len())
}

/// The requests that `whose`, a fixed text, chooses by `value`.
fn found(
    connection: &Connection,
    whose: &str,
    value: impl rusqlite::ToSql,
) -> rusqlite::Result<Vec<i64>> {
    connection
        .prepare_cached(&format!(
            "SELECT id FROM interlibrary_requests WHERE {whose}"
        ))?
        .query_map([value], |row| row.get(0))?
        .collect()
}

/// Takes off each request its patron, and what the staff wrote of them, here and in the
/// audit log.
fn forget(connection: &Connection, requests: &[i64]) -> rusqlite::Result<()> {
    for request in requests {
        connection
            .prepare_cached(
                "UPDATE interlibrary_requests SET patron_id = NULL, note = '', patron_note = ''
                 WHERE id = ?1",
            )?
            .execute([request])?;
        connection
            .prepare_cached("DELETE FROM interlibrary_comments WHERE request_id = ?1")?
            .execute([request])?;
        connection
            .prepare_cached("UPDATE interlibrary_messages SET note = '' WHERE request_id = ?1")?
            .execute([request])?;
        connection
            .prepare_cached("UPDATE article_copies SET files = '' WHERE request_id = ?1")?
            .execute([request])?;
        connection
            .prepare_cached(
                "UPDATE audit_log SET command = json_replace(command,
                     '$.Interlibrary.Request.Create.asker.Patron', NULL,
                     '$.Interlibrary.Request.Create.details.note', '',
                     '$.Interlibrary.Request.Change.details.note', '',
                     '$.Interlibrary.Request.Comment.text', '',
                     '$.Interlibrary.Request.Tell.text', '',
                     '$.Interlibrary.Batch.Fill.filling.asker.Patron', NULL,
                     '$.Interlibrary.Heard.says.note', '',
                     '$.Interlibrary.Own.Ask.patron', NULL,
                     '$.Interlibrary.Own.Ask.details.note', '',
                     '$.Interlibrary.Own.GiveUp.patron', NULL,
                     '$.Interlibrary.Own.Say.patron', NULL,
                     '$.Interlibrary.Own.Say.note', '',
                     '$.Interlibrary.Copy.Ask.patron', NULL,
                     '$.Interlibrary.Copy.Ask.asked.details.note', '',
                     '$.Interlibrary.Copy.Take.step.Deliver.files', json('[]'),
                     '$.Interlibrary.Copy.Change.details.note', '',
                     '$.Interlibrary.Copy.Comment.text', '',
                     '$.Interlibrary.Copy.GiveUp.patron', NULL,
                     '$.Circulation.ChargeRequest.request', NULL)
                 WHERE seq IN (SELECT audit_seq FROM audit_entities
                               WHERE entity_kind IN (?1, ?2) AND entity_id = ?3)",
            )?
            .execute(params![
                AuditEntity::InterlibraryRequest.number(),
                AuditEntity::ArticleCopy.number(),
                request
            ])?;
        untie(connection, *request)?;
    }
    Ok(())
}

/// Takes the charges off `request`: they stay on the account of the patron, which would say
/// who asked (item 83). The log of each was told to forget the request already.
fn untie(connection: &Connection, request: i64) -> rusqlite::Result<()> {
    connection
        .prepare_cached(
            "DELETE FROM audit_entities
             WHERE entity_kind = ?1 AND entity_id = ?2
               AND audit_seq IN (SELECT seq FROM audit_log WHERE kind = 'circ.charge_request')",
        )?
        .execute(params![AuditEntity::InterlibraryRequest.number(), request])?;
    connection
        .prepare_cached("DELETE FROM interlibrary_charges WHERE request_id = ?1")?
        .execute([request])?;
    Ok(())
}
