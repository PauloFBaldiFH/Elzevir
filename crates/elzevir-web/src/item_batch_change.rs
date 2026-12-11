// SPDX-License-Identifier: GPL-3.0-or-later
//! The change of the Items a list found, and its result per Item
//! (docs/specs/catalog/item-batches.md, items 7 to 10).

use std::sync::Arc;

use axum::Form;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::catalog::{CatalogOutput, CatalogRefusal, CodeLists, Place};
use elzevir_app::editing::{Edit, EditFailed};
use elzevir_app::item_list::{
    FormChoice, ItemList, ItemListChange, ItemResult, ListColumn, ListKind, ListSet, ListedOutcome,
};
use elzevir_app::items::ItemColumn;
use elzevir_domain::catalog::ItemId;
use elzevir_web_templates::{
    BatchOption, BatchOutcomeRow, BatchSelect, BatchText, I18n, ItemBatchChange, ItemBatchResult,
};

use crate::AppState;
use crate::item_batches::{
    Found, Posted, Shown, field_key, lines_of, number, page, refusal_text, report, session_of,
};
use crate::security::tokens_match;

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

/// Whether the field is chosen from a list rather than typed.
const fn is_select(column: ListColumn) -> bool {
    matches!(
        column,
        ListColumn::HomeBranch
            | ListColumn::HoldingBranch
            | ListColumn::Policy
            | ListColumn::Location
            | ListColumn::Collection
    )
}

/// The name of a typed field's "Clear" box.
fn clear_name(column: ListColumn) -> String {
    format!("{}-clear", column.name())
}

/// Why the form cannot be read into a change.
enum FormProblem {
    /// A value the field does not take.
    Field(ListColumn),
    /// A value and "Clear" at once.
    Both(ListColumn),
}

/// The changes the form asks for (item 7), in the form's order.
fn sets_of(pairs: &Pairs) -> Result<Vec<ListSet>, FormProblem> {
    let mut sets = Vec::new();
    for column in ListColumn::ALL {
        let typed = value(pairs, column.name()).unwrap_or_default().trim();
        let choice = if is_select(column) {
            match typed {
                "" => FormChoice::Keep,
                "none" => FormChoice::Clear,
                typed => FormChoice::Set(typed),
            }
        } else {
            match (
                value(pairs, &clear_name(column)).is_some(),
                typed.is_empty(),
            ) {
                (true, false) => return Err(FormProblem::Both(column)),
                (true, true) => FormChoice::Clear,
                (false, true) => FormChoice::Keep,
                (false, false) => FormChoice::Set(typed),
            }
        };
        if let Some(set) = column.posted(choice).map_err(FormProblem::Field)? {
            sets.push(set);
        }
    }
    Ok(sets)
}

/// `POST /equipe/acervo/exemplares/lote/alteracao`: the change of the Items found, and
/// the result per Item (items 8 to 10).
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let session = match session_of(&state, &headers) {
        Ok(session) => session,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, value(&pairs, "csrf").unwrap_or_default()) {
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
    let refused = |text: String| again(&state, &session, &posted, &pairs, text);
    let sets = match sets_of(&pairs) {
        Ok(sets) => sets,
        Err(problem) => {
            let (key, column) = match problem {
                FormProblem::Field(column) => ("item-batches-error-field", column),
                FormProblem::Both(column) => ("item-batches-error-both", column),
            };
            let field = t.get(&field_key(column.name()));
            return refused(t.get_texts(key, &[("field", &field)])).await;
        }
    };
    let change = match ItemListChange::new(items, sets, crate::circulation::now(&state)) {
        Ok(change) => change,
        Err(refusal) => return refused(refusal_text(t, refusal)).await,
    };
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let actor = session.identity.id;
    let outcome =
        tokio::task::spawn_blocking(move || editor.apply(actor, Edit::ItemList(Box::new(change))))
            .await;
    let outcomes = match outcome {
        Ok(Ok(CatalogOutput::ItemListChanged(outcomes))) => outcomes,
        Ok(Err(EditFailed::Refused(CatalogRefusal::ItemList(refusal)))) => {
            return refused(refusal_text(t, refusal)).await;
        }
        Ok(Ok(_) | Err(EditFailed::Refused(_))) => {
            return (StatusCode::INTERNAL_SERVER_ERROR, "unexpected answer").into_response();
        }
        Ok(Err(EditFailed::Busy | EditFailed::Unavailable(_))) | Err(_) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    let shown = Shown {
        result: Some(result(t, &outcomes, missing)),
        ..Shown::default()
    };
    page(&state, &session, &posted, shown, StatusCode::OK)
}

/// The page again after a refused change: the list read anew, its report, and the form
/// as it was sent, with why.
async fn again(
    state: &AppState,
    session: &crate::session::ActiveSession,
    posted: &Posted,
    pairs: &Pairs,
    text: String,
) -> Response {
    let mut shown = Shown {
        refused: Some(text),
        ..Shown::default()
    };
    if let Ok(list) = ItemList::read(posted.kind, &posted.list) {
        match lines_of(state, list).await {
            Ok((lines, repeated, codes)) => {
                let t = &state.inner.i18n;
                let (read, found) = report(t, &lines, repeated, &codes);
                shown.change = form_of(t, &codes, &found, pairs);
                shown.report = Some(read);
            }
            Err(response) => return *response,
        }
    }
    page(
        state,
        session,
        posted,
        shown,
        StatusCode::UNPROCESSABLE_ENTITY,
    )
}

/// The change form for the Items found, with the values of `pairs` (empty for a blank
/// form); `None` when the list found no Item.
pub(crate) fn form_of(
    t: &I18n,
    codes: &CodeLists,
    found: &Found,
    pairs: &Pairs,
) -> Option<ItemBatchChange> {
    if found.items.is_empty() {
        return None;
    }
    let chosen = |column: ListColumn| value(pairs, column.name()).unwrap_or_default().trim();
    let select = |column: ListColumn, options: Vec<(i64, String)>| BatchSelect {
        name: column.name(),
        label: t.get(&field_key(column.name())),
        clears: column.clears(),
        cleared: chosen(column) == "none",
        options: options
            .into_iter()
            .map(|(id, name)| {
                let value = id.to_string();
                BatchOption {
                    selected: value == chosen(column),
                    value,
                    name,
                }
            })
            .collect(),
    };
    let branches: Vec<(i64, String)> = codes
        .branches
        .iter()
        .map(|branch| (branch.id.0, branch.name.clone()))
        .collect();
    let policies = codes
        .policies
        .iter()
        .map(|policy| (policy.id.0, policy.name.clone()))
        .collect();
    let selects = vec![
        select(ListColumn::HomeBranch, branches.clone()),
        select(ListColumn::HoldingBranch, branches),
        select(ListColumn::Policy, policies),
        select(
            ListColumn::Location,
            placed(codes, &codes.locations, |id| id.0),
        ),
        select(
            ListColumn::Collection,
            placed(codes, &codes.collections, |id| id.0),
        ),
    ];
    let texts = ListColumn::ALL
        .into_iter()
        .filter(|column| !is_select(*column))
        .map(|column| BatchText {
            name: column.name(),
            label: t.get(&field_key(column.name())),
            kind: if column == ListColumn::AcquiredOn {
                "date"
            } else {
                "text"
            },
            value: chosen(column).to_owned(),
            cleared: value(pairs, &clear_name(column)).is_some(),
        })
        .collect();
    Some(ItemBatchChange {
        items: found.items.iter().map(|item| item.0).collect(),
        missing: found.missing,
        selects,
        texts,
    })
}

/// Shelving places or collections, each named with its branch.
fn placed<Id: Copy>(
    codes: &CodeLists,
    places: &[Place<Id>],
    key: fn(Id) -> i64,
) -> Vec<(i64, String)> {
    places
        .iter()
        .map(|place| {
            (
                key(place.id),
                format!("{} · {}", codes.branch(place.branch), place.name),
            )
        })
        .collect()
}

/// The label of a field a refusal names.
fn refused_field(t: &I18n, column: ItemColumn) -> String {
    match column {
        ItemColumn::Row | ItemColumn::Barcode => t.get("item-batches-barcode"),
        column => t.get(&field_key(column.name())),
    }
}

/// The result of the change (item 9): each Item, then the counts, the lines not found
/// counting the Items gone meanwhile (item 10).
fn result(t: &I18n, outcomes: &[ListedOutcome], missing: usize) -> ItemBatchResult {
    let mut counts = [0_usize; 4];
    let rows = outcomes
        .iter()
        .map(|outcome| {
            let (index, kind, detail) = match &outcome.result {
                ItemResult::Changed { columns, .. } => (
                    0,
                    "changed",
                    columns
                        .iter()
                        .map(|column| t.get(&field_key(column.name())))
                        .collect::<Vec<_>>()
                        .join(", "),
                ),
                ItemResult::Unchanged => (1, "unchanged", String::new()),
                ItemResult::Refused { problems } => (
                    2,
                    "refused",
                    problems
                        .iter()
                        .map(|(column, problem)| {
                            format!(
                                "{}: {}",
                                refused_field(t, *column),
                                t.get(problem.message_key())
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("; "),
                ),
                ItemResult::Gone => (3, "gone", t.get("item-batches-gone-detail")),
            };
            if let Some(count) = counts.get_mut(index) {
                *count += 1;
            }
            BatchOutcomeRow {
                label: outcome.label.clone(),
                kind,
                outcome: t.get(&format!("item-batches-{kind}")),
                detail,
            }
        })
        .collect();
    let [changed, unchanged, refused, gone] = counts;
    ItemBatchResult {
        summary: t.get_numbers(
            "item-batches-result-summary",
            &[
                ("changed", number(changed)),
                ("unchanged", number(unchanged)),
                ("refused", number(refused)),
                ("missing", number(missing.saturating_add(gone))),
            ],
        ),
        rows,
    }
}

#[cfg(test)]
mod tests {
    use elzevir_app::items::RowProblem;
    use elzevir_domain::catalog::InstanceId;

    use super::*;

    fn outcome(item: i64, result: ItemResult) -> ListedOutcome {
        ListedOutcome {
            item: ItemId(item),
            instance: Some(InstanceId(1)),
            label: format!("LV{item:04}"),
            result,
        }
    }

    #[test]
    fn the_result_names_each_outcome_and_counts_the_gone_as_not_found() {
        let t = I18n::english().unwrap();
        let outcomes = [
            outcome(
                1,
                ItemResult::Changed {
                    columns: vec![ListColumn::HoldingBranch, ListColumn::Price],
                    circulation: elzevir_app::item_status::ItemStatusChanged::default(),
                    returned: false,
                },
            ),
            outcome(2, ItemResult::Unchanged),
            outcome(
                3,
                ItemResult::Refused {
                    problems: vec![(ItemColumn::Location, RowProblem::NotInBranch)],
                },
            ),
            outcome(4, ItemResult::Gone),
        ];
        let shown = result(&t, &outcomes, 2);
        assert_eq!(
            shown.summary,
            "1 changed, 1 unchanged, 1 refused, 3 not found"
        );
        let kinds: Vec<_> = shown.rows.iter().map(|row| row.kind).collect();
        assert_eq!(kinds, ["changed", "unchanged", "refused", "gone"]);
        assert_eq!(shown.rows[0].detail, "Current branch, Price");
        assert_eq!(
            shown.rows[2].detail,
            "Shelving location: The home branch has no such shelving place or collection."
        );
        assert_eq!(shown.rows[2].outcome, "Refused");
        assert_eq!(shown.rows[3].label, "LV0004");
    }
}
