// SPDX-License-Identifier: GPL-3.0-or-later
//! The deletion of the Items a list found: a first click asks, naming the count, a second
//! one deletes, and the result says what happened to each Item and, when asked, to each
//! record left without Items (docs/specs/catalog/item-batches.md, items 22 to 26 and 31).

use std::sync::Arc;

use axum::Form;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::editing::{Edit, EditFailed};
use elzevir_app::item_deletion::{
    DeletedList, DeletedResult, DeletionCounts, ItemDeletion, RecordOutcome, RecordResult,
};
use elzevir_app::item_list::{ItemList, ListKind};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::ItemId;
use elzevir_web_templates::{BatchOutcomeRow, I18n, ItemBatchDelete, ItemBatchResult};

use crate::AppState;
use crate::item_batches::{
    Found, Posted, Shown, lines_of, number, page, refusal_text, report, session_of,
};
use crate::security::tokens_match;
use crate::session::ActiveSession;

/// The posted form, name and value, in order.
type Pairs = [(String, String)];

/// The value of `name`, the last one sent.
fn value<'a>(pairs: &'a Pairs, name: &str) -> Option<&'a str> {
    pairs
        .iter()
        .rev()
        .find(|(field, _)| field == name)
        .map(|(_, value)| value.as_str())
}

/// The deletion form for the Items found, when `session` may delete Items and the list
/// found some (item 22); `confirming` is the second click, and `delete_empty` whether the
/// box of item 31 is ticked, which only staff who also catalogue are offered.
pub(crate) fn form_of(
    t: &I18n,
    session: &ActiveSession,
    found: &Found,
    confirming: bool,
    delete_empty: bool,
) -> Option<ItemBatchDelete> {
    if !session.identity.can(Permission::DeleteItems) || found.items.is_empty() {
        return None;
    }
    let count = [("count", number(found.items.len()))];
    Some(ItemBatchDelete {
        items: found.items.iter().map(|item| item.0).collect(),
        missing: found.missing,
        confirming,
        question: t.get_numbers("item-batches-delete-question", &count),
        button: t.get_numbers(
            if confirming {
                "item-batches-delete-confirm"
            } else {
                "item-batches-delete-ask"
            },
            &count,
        ),
        offers_records: session.identity.can(Permission::DeleteRecords),
        delete_empty: delete_empty && session.identity.can(Permission::DeleteRecords),
    })
}

/// `POST /equipe/acervo/exemplares/lote/exclusao`: without `confirm`, the list read again
/// and the question that names its count; with it, the deletion of the Items sent and
/// the result per Item (item 26).
pub(crate) async fn delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let session = match session_of(&state, &headers) {
        Ok(session) => session,
        Err(response) => return *response,
    };
    // The box of item 31 needs the cataloguing permission too, as the writer checks.
    let delete_empty = value(&pairs, "delete_empty") == Some("1");
    if !session.identity.can(Permission::DeleteItems)
        || (delete_empty && !session.identity.can(Permission::DeleteRecords))
        || !tokens_match(&session.csrf, value(&pairs, "csrf").unwrap_or_default())
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let posted = Posted {
        csrf: String::new(),
        kind: if value(&pairs, "kind") == Some("numbers") {
            ListKind::ItemNumbers
        } else {
            ListKind::Barcodes
        },
        list: value(&pairs, "list").unwrap_or_default().to_owned(),
    };
    if value(&pairs, "confirm") != Some("1") {
        return asked(&state, &session, (&posted, delete_empty), None).await;
    }
    let items: Option<Vec<ItemId>> = pairs
        .iter()
        .filter(|(name, _)| name == "item")
        .map(|(_, id)| id.parse().ok().map(ItemId))
        .collect();
    let Some(items) = items else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let missing = value(&pairs, "missing")
        .and_then(|count| count.parse::<usize>().ok())
        .unwrap_or(0);
    let t = &state.inner.i18n;
    let deletion = match ItemDeletion::new(items) {
        Ok(deletion) if delete_empty => deletion.deleting_empty(),
        Ok(deletion) => deletion,
        Err(refusal) => {
            return asked(
                &state,
                &session,
                (&posted, delete_empty),
                Some(refusal_text(t, refusal)),
            )
            .await;
        }
    };
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let actor = session.identity.id;
    let outcome =
        tokio::task::spawn_blocking(move || editor.apply(actor, Edit::DeleteItems(deletion))).await;
    let deleted = match outcome {
        Ok(Ok(CatalogOutput::ItemsDeleted(deleted))) => deleted,
        Ok(Err(EditFailed::Refused(CatalogRefusal::ItemList(refusal)))) => {
            return asked(
                &state,
                &session,
                (&posted, delete_empty),
                Some(refusal_text(t, refusal)),
            )
            .await;
        }
        Ok(Ok(_) | Err(EditFailed::Refused(_))) => {
            return (StatusCode::INTERNAL_SERVER_ERROR, "unexpected answer").into_response();
        }
        Ok(Err(EditFailed::Busy | EditFailed::Unavailable(_))) | Err(_) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    let shown = Shown {
        result: Some(result(t, &deleted, missing)),
        ..Shown::default()
    };
    page(&state, &session, &posted, shown, StatusCode::OK)
}

/// The list read again with its report and the second click that names its count, so
/// what is deleted is what the list finds now; with `refused`, why the deletion was not
/// sent.
async fn asked(
    state: &AppState,
    session: &ActiveSession,
    (posted, delete_empty): (&Posted, bool),
    refused: Option<String>,
) -> Response {
    let t = &state.inner.i18n;
    let list = match ItemList::read(posted.kind, &posted.list) {
        Ok(list) => list,
        Err(refusal) => {
            let shown = Shown {
                refused: Some(refusal_text(t, refusal)),
                ..Shown::default()
            };
            return page(
                state,
                session,
                posted,
                shown,
                StatusCode::UNPROCESSABLE_ENTITY,
            );
        }
    };
    let (lines, repeated, codes) = match lines_of(state, list).await {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let (read, found) = report(t, &lines, repeated, &codes);
    let status = if refused.is_some() {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    let shown = Shown {
        refused,
        report: Some(read),
        deletion: form_of(t, session, &found, true, delete_empty),
        ..Shown::default()
    };
    page(state, session, posted, shown, status)
}

/// The result of a deletion (item 26): the counts, with the reasons that kept Items, and
/// each Item by Item number. The Items gone since the list was read count as not found,
/// with the lines the report did not find. The records left without Items follow, when
/// the box asked for them (item 31).
fn result(t: &I18n, deleted: &DeletedList, missing: usize) -> ItemBatchResult {
    let outcomes = deleted.items.as_slice();
    let counts = DeletionCounts::of(outcomes);
    let refused = t.get_numbers(
        "item-batches-refused-count",
        &[("count", number(counts.refused_total()))],
    );
    let refused = if counts.refused.is_empty() {
        refused
    } else {
        let reasons: Vec<String> = counts
            .refused
            .iter()
            .map(|(reason, count)| {
                t.get_numbers(
                    &format!("item-batches-refusals-{}", reason.name()),
                    &[("count", number(*count))],
                )
            })
            .collect();
        t.get_texts(
            "item-batches-refused-reasons",
            &[("refused", &refused), ("reasons", &reasons.join(", "))],
        )
    };
    let summary = t.get_texts(
        "item-batches-deleted-summary",
        &[
            (
                "deleted",
                &t.get_numbers(
                    "item-batches-deleted-count",
                    &[("count", number(counts.deleted))],
                ),
            ),
            ("refused", &refused),
            (
                "missing",
                &t.get_numbers(
                    "item-batches-not-found-count",
                    &[("count", number(counts.gone + missing))],
                ),
            ),
        ],
    );
    let rows = outcomes
        .iter()
        .map(|outcome| {
            let (kind, outcome_key, detail) = match outcome.result {
                DeletedResult::Deleted => (
                    "deleted",
                    "item-batches-deleted",
                    t.get("item-batches-deleted-detail"),
                ),
                DeletedResult::Refused(reason) => (
                    "refused",
                    "item-batches-refused",
                    t.get(&format!("item-batches-refusal-{}", reason.name())),
                ),
                DeletedResult::Gone => (
                    "gone",
                    "item-batches-gone",
                    t.get("item-batches-gone-detail"),
                ),
            };
            BatchOutcomeRow {
                label: outcome.label.clone(),
                kind,
                outcome: t.get(outcome_key),
                detail,
            }
        })
        .collect();
    ItemBatchResult {
        summary,
        rows,
        records_summary: records_summary(t, deleted),
        records: deleted
            .records
            .iter()
            .map(|record| record_row(t, record))
            .collect(),
    }
}

/// The counts of the records left without Items, deleted and kept; empty when none was
/// looked at.
fn records_summary(t: &I18n, deleted: &DeletedList) -> String {
    if deleted.records.is_empty() {
        return String::new();
    }
    let removed = deleted.records_deleted();
    let kept = deleted.records.len() - removed;
    t.get_texts(
        "item-batches-records-summary",
        &[
            (
                "deleted",
                &t.get_numbers(
                    "item-batches-records-deleted-count",
                    &[("count", number(removed))],
                ),
            ),
            (
                "kept",
                &t.get_numbers(
                    "item-batches-records-kept-count",
                    &[("count", number(kept))],
                ),
            ),
        ],
    )
}

/// One record left without Items, by its title: deleted, saying whether its Work went too,
/// or kept with its reason.
fn record_row(t: &I18n, record: &RecordOutcome) -> BatchOutcomeRow {
    let (kind, outcome_key, detail) = match record.result {
        RecordResult::Deleted { work: Some(_) } => (
            "deleted",
            "item-batches-record-deleted",
            t.get("item-batches-record-work-deleted"),
        ),
        RecordResult::Deleted { work: None } => (
            "deleted",
            "item-batches-record-deleted",
            t.get("item-batches-record-deleted-detail"),
        ),
        RecordResult::Kept { reason } => (
            "kept",
            "item-batches-record-kept",
            t.get(&format!("item-batches-keep-{}", reason.name())),
        ),
    };
    BatchOutcomeRow {
        label: record.title.clone(),
        kind,
        outcome: t.get(outcome_key),
        detail,
    }
}

#[cfg(test)]
mod tests {
    use elzevir_app::item_deletion::{DeleteRefusal, DeletedOutcome, KeepRecord};
    use elzevir_domain::catalog::{InstanceId, WorkId};

    use super::*;

    fn outcome(item: i64, result: DeletedResult) -> DeletedOutcome {
        DeletedOutcome {
            item: ItemId(item),
            instance: Some(InstanceId(1)),
            label: format!("FICT-{item}"),
            result,
        }
    }

    #[test]
    fn the_result_counts_each_reason_and_the_gone_as_not_found() {
        let outcomes = [
            outcome(1, DeletedResult::Deleted),
            outcome(2, DeletedResult::Refused(DeleteRefusal::LastItemForHold)),
            outcome(3, DeletedResult::Refused(DeleteRefusal::OnLoan)),
            outcome(4, DeletedResult::Gone),
            outcome(5, DeletedResult::Deleted),
        ];
        let english = I18n::english().unwrap();
        let deleted = DeletedList {
            items: outcomes.to_vec(),
            records: Vec::new(),
        };
        let shown = result(&english, &deleted, 1);
        assert!(shown.records.is_empty() && shown.records_summary.is_empty());
        assert_eq!(
            shown.summary,
            "2 deleted, 2 refused (1 on loan, 1 last Item of a record with holds), 2 not found"
        );
        let kinds: Vec<_> = shown.rows.iter().map(|row| row.kind).collect();
        assert_eq!(kinds, ["deleted", "refused", "refused", "gone", "deleted"]);
        assert_eq!(shown.rows[1].detail, "Last Item of a record with holds");
        let portuguese = I18n::portuguese().unwrap();
        let first = DeletedList {
            items: outcomes[..1].to_vec(),
            records: Vec::new(),
        };
        let shown = result(&portuguese, &first, 0);
        assert_eq!(shown.summary, "1 apagado, 0 recusados, 0 não encontrados");
        assert_eq!(shown.rows[0].outcome, "Apagado");
    }

    #[test]
    fn the_result_lists_each_record_left_without_items() {
        let record = |instance: i64, title: &str, result| RecordOutcome {
            instance: InstanceId(instance),
            title: title.to_owned(),
            result,
        };
        let deleted = DeletedList {
            items: vec![outcome(1, DeletedResult::Deleted)],
            records: vec![
                record(
                    1,
                    "Registro livre",
                    RecordResult::Deleted {
                        work: Some(WorkId(1)),
                    },
                ),
                record(2, "Registro irmão", RecordResult::Deleted { work: None }),
                record(
                    3,
                    "Registro com assinatura",
                    RecordResult::Kept {
                        reason: KeepRecord::Subscription,
                    },
                ),
            ],
        };
        let english = I18n::english().unwrap();
        let shown = result(&english, &deleted, 0);
        assert_eq!(shown.records_summary, "2 records deleted, 1 record kept");
        let rows: Vec<(&str, &str, &str)> = shown
            .records
            .iter()
            .map(|row| (row.label.as_str(), row.kind, row.detail.as_str()))
            .collect();
        assert_eq!(
            rows,
            [
                (
                    "Registro livre",
                    "deleted",
                    "Kept among the deleted records, with its MARC. Its Work went too, as nothing else was left of it."
                ),
                (
                    "Registro irmão",
                    "deleted",
                    "Kept among the deleted records, with its MARC."
                ),
                ("Registro com assinatura", "kept", "It has a subscription"),
            ]
        );
        let portuguese = I18n::portuguese().unwrap();
        let shown = result(&portuguese, &deleted, 0);
        assert_eq!(
            shown.records_summary,
            "2 registros apagados, 1 registro mantido"
        );
        assert_eq!(shown.records[2].outcome, "Mantido");
        // Every reason has its words in both languages.
        for reason in KeepRecord::ALL {
            let key = format!("item-batches-keep-{}", reason.name());
            assert_ne!(english.get(&key), key);
            assert_ne!(portuguese.get(&key), key);
        }
    }
}
