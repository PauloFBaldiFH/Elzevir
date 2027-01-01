// SPDX-License-Identifier: GPL-3.0-or-later
//! The effect outbox as the indexer's [`EffectLog`] (docs/specs/catalog/search.md).

use elzevir_app::acquisition_search::{
    REINDEX_INVOICE, REINDEX_ORDER_LINE, REINDEX_SUGGESTION, REINDEX_VENDOR,
};
use elzevir_app::authority_search::REINDEX_AUTHORITY;
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::invoices::InvoiceId;
use elzevir_app::lone_works::REINDEX_LONE_WORK;
use elzevir_app::online_collection::title_search::REINDEX_LOOSE_TITLES;
use elzevir_app::opac_rules::OpacSight;
use elzevir_app::order_lines::LineId;
use elzevir_app::page_search::REINDEX_PAGES;
use elzevir_app::purchase_suggestions::SuggestionId;
use elzevir_app::search::{
    Effect, EffectLog, EffectLogError, LoggedEffect, OpacVisibility, REINDEX_INSTANCE, SearchError,
};
use elzevir_app::subscription_search::REINDEX_SUBSCRIPTION;
use elzevir_app::subscriptions::SubscriptionId;
use elzevir_app::vendors::VendorId;
use elzevir_domain::catalog::{AgentId, InstanceId, SubjectId, WorkId};
use rusqlite::params;

use crate::{CommandHandler, Store};

/// Payload of [`REINDEX_INSTANCE`].
#[derive(serde::Deserialize)]
struct ReindexPayload {
    instance: i64,
}

/// Payload of [`REINDEX_SUGGESTION`].
#[derive(serde::Deserialize)]
struct SuggestionPayload {
    suggestion: i64,
}

/// Payload of [`REINDEX_VENDOR`].
#[derive(serde::Deserialize)]
struct VendorPayload {
    vendor: i64,
}

/// Payload of [`REINDEX_ORDER_LINE`].
#[derive(serde::Deserialize)]
struct LinePayload {
    line: i64,
}

/// Payload of [`REINDEX_INVOICE`].
#[derive(serde::Deserialize)]
struct InvoicePayload {
    invoice: i64,
}

/// Payload of [`REINDEX_SUBSCRIPTION`].
#[derive(serde::Deserialize)]
struct SubscriptionPayload {
    subscription: i64,
}

/// Payload of [`REINDEX_LONE_WORK`].
#[derive(serde::Deserialize)]
struct WorkPayload {
    work: i64,
}

/// Payload of [`REINDEX_AUTHORITY`]: `{"agent": id}` or `{"subject": id}`.
#[derive(serde::Deserialize)]
#[serde(rename_all = "lowercase")]
enum AuthorityPayload {
    Agent(i64),
    Subject(i64),
}

impl<H: CommandHandler> EffectLog for Store<H>
where
    Store<H>: Send + Sync,
{
    fn after(&self, cursor: i64, limit: usize) -> Result<Vec<LoggedEffect>, EffectLogError> {
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let rows = self
            .readers()
            .read(|c| {
                let mut statement = c.prepare(
                    "SELECT id, kind, payload FROM effect_outbox WHERE id > ?1 ORDER BY id LIMIT ?2",
                )?;
                statement
                    .query_map(params![cursor, limit], |row| {
                        Ok((
                            row.get::<_, i64>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, String>(2)?,
                        ))
                    })?
                    .collect::<Result<Vec<_>, _>>()
            })
            .map_err(|e: rusqlite::Error| EffectLogError(e.to_string()))?;
        rows.into_iter()
            .map(|(id, kind, payload)| {
                let unreadable =
                    |e: serde_json::Error| EffectLogError(format!("effect {id} ({kind}): {e}"));
                let effect = if kind == REINDEX_INSTANCE {
                    let payload: ReindexPayload =
                        serde_json::from_str(&payload).map_err(unreadable)?;
                    Effect::ReindexInstance(InstanceId(payload.instance))
                } else if kind == REINDEX_SUGGESTION {
                    let payload: SuggestionPayload =
                        serde_json::from_str(&payload).map_err(unreadable)?;
                    Effect::ReindexSuggestion(SuggestionId(payload.suggestion))
                } else if kind == REINDEX_VENDOR {
                    let payload: VendorPayload =
                        serde_json::from_str(&payload).map_err(unreadable)?;
                    Effect::ReindexVendor(VendorId(payload.vendor))
                } else if kind == REINDEX_ORDER_LINE {
                    let payload: LinePayload =
                        serde_json::from_str(&payload).map_err(unreadable)?;
                    Effect::ReindexOrderLine(LineId(payload.line))
                } else if kind == REINDEX_INVOICE {
                    let payload: InvoicePayload =
                        serde_json::from_str(&payload).map_err(unreadable)?;
                    Effect::ReindexInvoice(InvoiceId(payload.invoice))
                } else if kind == REINDEX_SUBSCRIPTION {
                    let payload: SubscriptionPayload =
                        serde_json::from_str(&payload).map_err(unreadable)?;
                    Effect::ReindexSubscription(SubscriptionId(payload.subscription))
                } else if kind == REINDEX_AUTHORITY {
                    let payload: AuthorityPayload =
                        serde_json::from_str(&payload).map_err(unreadable)?;
                    Effect::ReindexAuthority(match payload {
                        AuthorityPayload::Agent(id) => LinkedAuthority::Agent(AgentId(id)),
                        AuthorityPayload::Subject(id) => LinkedAuthority::Subject(SubjectId(id)),
                    })
                } else if kind == REINDEX_LONE_WORK {
                    let payload: WorkPayload =
                        serde_json::from_str(&payload).map_err(unreadable)?;
                    Effect::ReindexLoneWork(WorkId(payload.work))
                } else if kind == REINDEX_PAGES {
                    Effect::ReindexPages
                } else if kind == REINDEX_LOOSE_TITLES {
                    Effect::ReindexLooseTitles
                } else {
                    Effect::Other
                };
                Ok(LoggedEffect { id, effect })
            })
            .collect()
    }
}

impl<H: CommandHandler> Store<H>
where
    Store<H>: Send + Sync,
{
    /// How many recorded effects come after `cursor`: what the index has still to take
    /// (docs/specs/operations/tasks.md).
    ///
    /// # Errors
    ///
    /// Fails when the outbox cannot be read.
    pub fn effects_after(&self, cursor: i64) -> Result<u32, EffectLogError> {
        self.readers()
            .read(|c| {
                c.query_row(
                    "SELECT count(*) FROM effect_outbox WHERE id > ?1",
                    [cursor],
                    |row| row.get(0),
                )
            })
            .map_err(|e: rusqlite::Error| EffectLogError(e.to_string()))
    }
}

/// The most outbox effects read to find what the index may not hold yet. Past it the
/// backlog is a new or rebuilt index, and every hidden Instance is read instead: one pass
/// over the Instances costs less than one over a long outbox, which holds many effects
/// per Instance.
const VISIBILITY_WINDOW: i64 = 4096;

impl<H: CommandHandler> OpacVisibility for Store<H>
where
    Store<H>: Send + Sync,
{
    fn hidden_after(&self, cursor: i64, sight: OpacSight) -> Result<Vec<InstanceId>, SearchError> {
        self.readers()
            .read(|c| hidden_after(c, cursor, sight, VISIBILITY_WINDOW))
            .map_err(|e: rusqlite::Error| SearchError(format!("OPAC visibility: {e}")))
    }
}

/// [`OpacVisibility::hidden_after`], reading at most `window` effects before falling back
/// to every hidden Instance and every Instance with a hidden Item, whose document may
/// still name it (docs/specs/catalog/opac-visibility.md, item 13).
fn hidden_after(
    connection: &rusqlite::Connection,
    cursor: i64,
    sight: OpacSight,
    window: i64,
) -> rusqlite::Result<Vec<InstanceId>> {
    if sight == OpacSight::InsideExempt {
        return Ok(Vec::new());
    }
    let waiting: i64 = connection.query_row(
        "SELECT count(*) FROM (SELECT 1 FROM effect_outbox WHERE id > ?1 LIMIT ?2)",
        params![cursor, window.saturating_add(1)],
        |row| row.get(0),
    )?;
    let ids: Vec<i64> = if waiting > window {
        connection
            .prepare_cached(match sight {
                OpacSight::Public => {
                    "SELECT id FROM opac_hidden_instances UNION
                     SELECT instance_id FROM opac_hidden_items ORDER BY 1"
                }
                OpacSight::Exempt | OpacSight::InsideExempt => {
                    "SELECT id FROM instances WHERE opac_hidden = 1 ORDER BY id"
                }
                OpacSight::Inside => {
                    "SELECT h.id FROM opac_hidden_instances h
                     JOIN instances i ON i.id = h.id AND i.opac_hidden = 0 UNION
                     SELECT instance_id FROM opac_hidden_items ORDER BY 1"
                }
            })?
            .query_map([], |row| row.get(0))?
            .collect::<Result<_, _>>()?
    } else {
        connection
            .prepare_cached(match sight {
                OpacSight::Public => {
                    "SELECT DISTINCT i.id FROM effect_outbox o
                     JOIN instances i ON i.id = json_extract(o.payload, '$.instance')
                     WHERE o.id > ?1 AND o.kind = ?2
                       AND (json_extract(o.payload, '$.hid_copy') = 1
                            OR EXISTS (SELECT 1 FROM opac_hidden_instances h WHERE h.id = i.id))
                     ORDER BY i.id"
                }
                OpacSight::Inside => {
                    "SELECT DISTINCT i.id FROM effect_outbox o
                     JOIN instances i ON i.id = json_extract(o.payload, '$.instance')
                     WHERE o.id > ?1 AND o.kind = ?2
                       AND (json_extract(o.payload, '$.hid_copy') = 1
                            OR (i.opac_hidden = 0 AND EXISTS
                                (SELECT 1 FROM opac_hidden_instances h WHERE h.id = i.id)))
                     ORDER BY i.id"
                }
                OpacSight::Exempt | OpacSight::InsideExempt => {
                    "SELECT DISTINCT i.id FROM effect_outbox o
                     JOIN instances i ON i.id = json_extract(o.payload, '$.instance')
                     WHERE o.id > ?1 AND o.kind = ?2 AND i.opac_hidden = 1
                     ORDER BY i.id"
                }
            })?
            .query_map(params![cursor, REINDEX_INSTANCE], |row| row.get(0))?
            .collect::<Result<_, _>>()?
    };
    Ok(ids.into_iter().map(InstanceId).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Instances 1 to 3, the second and third hidden, and one reindex effect for each
    /// after effect 10.
    fn outbox() -> rusqlite::Connection {
        let connection = rusqlite::Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE instances (id INTEGER PRIMARY KEY, opac_hidden INTEGER NOT NULL);
                 CREATE TABLE copies (id INTEGER PRIMARY KEY, instance_id INTEGER, hidden INTEGER);
                 CREATE VIEW opac_hidden_instances (id) AS
                     SELECT id FROM instances WHERE opac_hidden = 1;
                 CREATE VIEW opac_hidden_items (id, instance_id) AS
                     SELECT id, instance_id FROM copies WHERE hidden = 1;
                 CREATE TABLE effect_outbox (id INTEGER PRIMARY KEY, kind TEXT, payload TEXT);
                 INSERT INTO instances VALUES (1, 0), (2, 1), (3, 1);",
            )
            .unwrap();
        for (id, instance) in [(11, 1), (12, 2), (13, 2)] {
            connection
                .execute(
                    "INSERT INTO effect_outbox VALUES (?1, ?2, json_object('instance', ?3))",
                    params![id, REINDEX_INSTANCE, instance],
                )
                .unwrap();
        }
        connection
            .execute(
                "INSERT INTO effect_outbox VALUES (14, 'other', json_object('instance', 3))",
                [],
            )
            .unwrap();
        connection
    }

    #[test]
    fn a_short_backlog_names_the_hidden_instances_it_changes() {
        let connection = outbox();
        // Instance 3 is hidden, but no reindex effect waits for it: the index holds it.
        assert_eq!(
            hidden_after(&connection, 10, OpacSight::Public, 8).unwrap(),
            [InstanceId(2)]
        );
        assert_eq!(
            hidden_after(&connection, 13, OpacSight::Public, 8).unwrap(),
            []
        );
    }

    #[test]
    fn a_long_backlog_names_every_hidden_instance() {
        let connection = outbox();
        assert_eq!(
            hidden_after(&connection, 0, OpacSight::Public, 3).unwrap(),
            [InstanceId(2), InstanceId(3)]
        );
        // Exactly the window still reads the backlog.
        assert_eq!(
            hidden_after(&connection, 10, OpacSight::Public, 4).unwrap(),
            [InstanceId(2)]
        );
    }

    #[test]
    fn an_instance_that_lost_a_copy_to_a_rule_waits_for_the_index() {
        let connection = outbox();
        connection
            .execute_batch("INSERT INTO copies VALUES (1, 1, 1), (2, 1, 0);")
            .unwrap();
        // An effect that hid no copy, such as a loan, keeps the record in the results.
        assert_eq!(
            hidden_after(&connection, 10, OpacSight::Public, 8).unwrap(),
            [InstanceId(2)]
        );
        connection
            .execute(
                "INSERT INTO effect_outbox VALUES (15, ?1, json_object('instance', 1, 'hid_copy', 1))",
                [REINDEX_INSTANCE],
            )
            .unwrap();
        assert_eq!(
            hidden_after(&connection, 10, OpacSight::Public, 8).unwrap(),
            [InstanceId(1), InstanceId(2)]
        );
        assert_eq!(
            hidden_after(&connection, 0, OpacSight::Public, 3).unwrap(),
            [InstanceId(1), InstanceId(2), InstanceId(3)]
        );
    }
}
