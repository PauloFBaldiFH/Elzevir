// SPDX-License-Identifier: GPL-3.0-or-later
//! The effect outbox as the indexer's [`EffectLog`] (docs/specs/catalog/search.md).

use elzevir_app::acquisition_search::{
    REINDEX_INVOICE, REINDEX_ORDER_LINE, REINDEX_SUGGESTION, REINDEX_VENDOR,
};
use elzevir_app::authority_search::REINDEX_AUTHORITY;
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::invoices::InvoiceId;
use elzevir_app::order_lines::LineId;
use elzevir_app::page_search::REINDEX_PAGES;
use elzevir_app::purchase_suggestions::SuggestionId;
use elzevir_app::search::{Effect, EffectLog, EffectLogError, LoggedEffect, REINDEX_INSTANCE};
use elzevir_app::subscription_search::REINDEX_SUBSCRIPTION;
use elzevir_app::subscriptions::SubscriptionId;
use elzevir_app::vendors::VendorId;
use elzevir_domain::catalog::{AgentId, InstanceId, SubjectId};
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
                } else if kind == REINDEX_PAGES {
                    Effect::ReindexPages
                } else {
                    Effect::Other
                };
                Ok(LoggedEffect { id, effect })
            })
            .collect()
    }
}
