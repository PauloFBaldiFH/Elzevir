// SPDX-License-Identifier: GPL-3.0-or-later
//! The change of the Items a list found, and its result per Item
//! (docs/specs/catalog/item-batches.md, items 7 to 10, 15 to 18, 21).

use std::sync::Arc;

use axum::Form;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::catalog::{CatalogOutput, CatalogRefusal, CodeLists, Place};
use elzevir_app::editing::{Edit, EditFailed};
use elzevir_app::item_list::{
    FormChoice, ItemList, ItemListChange, ItemResult, ListColumn, ListKind, ListLoans, ListSet,
    ListedOutcome, may_change_lists,
};
use elzevir_app::item_status::{ItemStatusRefusal, StatusKind, StatusName};
use elzevir_app::items::ItemColumn;
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::ItemId;
use elzevir_domain::item_fields::ItemFields;
use elzevir_web_templates::{
    BatchNote, BatchOption, BatchOutcomeRow, BatchSelect, BatchText, I18n, ItemBatchChange,
    ItemBatchResult,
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
    /// A note's text with "No change" (item 21).
    NoMode(ListColumn),
    /// "Replace" or "Add to the end" of a note with no text.
    NoText(ListColumn),
}

/// The name of a note's choice.
fn mode_name(column: ListColumn) -> String {
    format!("{}-mode", column.name())
}

/// What the form asks of a note (item 21): its choice and its text.
fn note_choice(pairs: &Pairs, column: ListColumn) -> Result<FormChoice<'_>, FormProblem> {
    let text = value(pairs, column.name()).unwrap_or_default();
    let blank = text.trim().is_empty();
    match (value(pairs, &mode_name(column)).unwrap_or_default(), blank) {
        ("", true) => Ok(FormChoice::Keep),
        ("", false) => Err(FormProblem::NoMode(column)),
        ("set" | "append", true) => Err(FormProblem::NoText(column)),
        ("set", false) => Ok(FormChoice::Set(text)),
        ("append", false) => Ok(FormChoice::Append(text)),
        ("clear", true) => Ok(FormChoice::Clear),
        ("clear", false) => Err(FormProblem::Both(column)),
        _ => Err(FormProblem::Field(column)),
    }
}

/// The changes the form asks for (items 7 and 15), in the form's order.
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
    for column in ListColumn::NOTES {
        if let Some(set) = column
            .posted(note_choice(pairs, column)?)
            .map_err(FormProblem::Field)?
        {
            sets.push(set);
        }
    }
    for column in ListColumn::STATUSES {
        let choice = match value(pairs, column.name()).unwrap_or_default().trim() {
            "" => FormChoice::Keep,
            typed => FormChoice::Set(typed),
        };
        if let Some(set) = column.posted(choice).map_err(FormProblem::Field)? {
            sets.push(set);
        }
    }
    Ok(sets)
}

/// What the form asks of the loans (item 18).
fn loans_of(pairs: &Pairs) -> ListLoans {
    if value(pairs, "returned").is_some() {
        ListLoans::MarkedReturned
    } else {
        ListLoans::Kept
    }
}

/// Whether the form asks for anything only the desk may do: a status or the loans
/// marked returned (items 17 and 18).
fn asks_the_desk(pairs: &Pairs) -> bool {
    loans_of(pairs) == ListLoans::MarkedReturned
        || ListColumn::STATUSES.iter().any(|column| {
            !value(pairs, column.name())
                .unwrap_or_default()
                .trim()
                .is_empty()
        })
}

/// The kind of status a column changes; restricted has no names in Elzevir yet.
const fn status_kind(column: ListColumn) -> Option<StatusKind> {
    match column {
        ListColumn::Lost => Some(StatusKind::Lost),
        ListColumn::Damaged => Some(StatusKind::Damaged),
        ListColumn::Withdrawn => Some(StatusKind::Withdrawn),
        ListColumn::NotForLoan => Some(StatusKind::NotForLoan),
        _ => None,
    }
}

/// The names of the status numbers when `session` may change statuses (item 17), or
/// `None` when the status fields are not offered. A library that names nothing, or a
/// server without the desk's reads, offers the generic names.
pub(crate) async fn status_names_for(
    state: &AppState,
    session: &crate::session::ActiveSession,
) -> Option<Vec<StatusName>> {
    if !session.identity.can(Permission::CirculationBackOffice) {
        return None;
    }
    let Some(desk) = state.item_statuses.clone() else {
        return Some(Vec::new());
    };
    let read = tokio::task::spawn_blocking(move || desk.status_names()).await;
    // A failed read still offers the generic names: the numbers are what is sent.
    Some(match read {
        Ok(Ok(names)) => names,
        _ => Vec::new(),
    })
}

/// The fields `session` changes: every one with cataloguing, and the ones the library chose
/// otherwise (items 40 and 41).
pub(crate) async fn fields_for(
    state: &AppState,
    session: &crate::session::ActiveSession,
) -> Result<ItemFields, StatusCode> {
    if session.identity.can(Permission::Cataloguing) {
        return Ok(ItemFields::NONE);
    }
    let policy = crate::policy_in_force::read_staff(state).await?;
    Ok(policy.limited_item_fields().value)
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
    // Staff who may only delete Items open the screen but change nothing (item 22).
    if !may_change_lists(&session.identity.permissions)
        || !tokens_match(&session.csrf, value(&pairs, "csrf").unwrap_or_default())
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    // A request made by hand that carries a status without the back office of circulation is
    // refused whole (item 17).
    if asks_the_desk(&pairs) && !session.identity.can(Permission::CirculationBackOffice) {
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
                FormProblem::NoMode(column) => ("item-batches-error-no-mode", column),
                FormProblem::NoText(column) => ("item-batches-error-no-text", column),
            };
            let field = t.get(&field_key(column.name()));
            return refused(t.get_texts(key, &[("field", &field)])).await;
        }
    };
    let at = crate::circulation::now(&state);
    let change = match ItemListChange::with_loans(items, sets, loans_of(&pairs), at) {
        Ok(change) => change.made_at(crate::active_branch::active(&state, &session).await),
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
                let fields = match fields_for(state, session).await {
                    Ok(fields) => fields,
                    Err(status) => return (status, "library choices unavailable").into_response(),
                };
                let statuses = status_names_for(state, session).await;
                shown.change = form_of(t, &codes, &found, (statuses.as_deref(), fields), pairs);
                shown.deletion =
                    crate::item_batch_delete::form_of(t, session, &found, false, false);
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
/// form), the status fields when `statuses` names the numbers, and only the `fields` the
/// account changes (item 41); `None` when the list found no Item.
pub(crate) fn form_of(
    t: &I18n,
    codes: &CodeLists,
    found: &Found,
    (statuses, fields): (Option<&[StatusName]>, ItemFields),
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
    let mut selects = vec![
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
    selects.retain(|select| fields.allows(select.name));
    let texts = ListColumn::ALL
        .into_iter()
        .filter(|column| !is_select(*column) && fields.allows(column.name()))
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
    let notes = ListColumn::NOTES
        .into_iter()
        .filter(|column| fields.allows(column.name()))
        .map(|column| {
            let label = t.get(&field_key(column.name()));
            BatchNote {
                name: column.name(),
                text_label: t.get_texts("item-batches-note-text", &[("field", &label)]),
                label,
                mode: value(pairs, &mode_name(column))
                    .unwrap_or_default()
                    .to_owned(),
                value: value(pairs, column.name()).unwrap_or_default().to_owned(),
            }
        })
        .collect();
    let status_selects = statuses.map_or_else(Vec::new, |names| {
        ListColumn::STATUSES
            .into_iter()
            .filter(|column| fields.allows(column.name()))
            .map(|column| select(column, status_options(t, names, column)))
            .collect()
    });
    Some(ItemBatchChange {
        items: found.items.iter().map(|item| item.0).collect(),
        missing: found.missing,
        limited: fields != ItemFields::NONE,
        selects,
        texts,
        notes,
        statuses: status_selects,
        offers_returns: statuses.is_some(),
        returned: value(pairs, "returned").is_some(),
    })
}

/// The numbers a status offers (item 15): None (0), each number the library named, and
/// the generic first number; restricted offers 0 and 1 with its generic name.
fn status_options(t: &I18n, names: &[StatusName], column: ListColumn) -> Vec<(i64, String)> {
    let Some(kind) = status_kind(column) else {
        return vec![
            (0, t.get("item-status-none")),
            (1, format!("{} (1)", t.get("item-status-restricted"))),
        ];
    };
    let mut numbers: Vec<i64> = std::iter::once(0)
        .chain(
            names
                .iter()
                .filter(|name| name.kind == kind)
                .map(|name| name.number),
        )
        .chain(std::iter::once(1))
        .collect();
    numbers.sort_unstable();
    numbers.dedup();
    numbers
        .into_iter()
        .map(|number| (number, crate::item_status::label(t, names, kind, number)))
        .collect()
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
                ItemResult::Changed {
                    columns,
                    circulation,
                    returned,
                } => {
                    let mut parts = Vec::new();
                    if !columns.is_empty() {
                        parts.push(
                            columns
                                .iter()
                                .map(|column| t.get(&field_key(column.name())))
                                .collect::<Vec<_>>()
                                .join(", "),
                        );
                    }
                    // What the desk's rules did, told as the desk tells it (item 16).
                    parts.extend(
                        crate::item_status::rule_notices(t, circulation)
                            .into_iter()
                            .map(|notice| notice.text),
                    );
                    if *returned {
                        parts.push(t.get("item-batches-returned"));
                    }
                    // The fields read as a list; what the rules did, as sentences.
                    let detail = match parts.split_first() {
                        Some((fields, rest)) if !columns.is_empty() && !rest.is_empty() => {
                            format!("{fields}. {}", rest.join(" "))
                        }
                        _ => parts.join(" "),
                    };
                    (0, "changed", detail)
                }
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
                ItemResult::NotWithdrawn { because } => (
                    2,
                    "refused",
                    t.get(ItemStatusRefusal::NotWithdrawn(*because).message_key()),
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
        ..ItemBatchResult::default()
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

    #[test]
    fn the_result_tells_what_the_desks_rules_did() {
        use elzevir_app::item_status::{ItemStatusChanged, LostFound};
        use elzevir_domain::account::DebitType;
        use elzevir_domain::catalog::Money;
        let t = I18n::english().unwrap();
        let lost = ItemResult::Changed {
            columns: vec![ListColumn::Lost],
            circulation: ItemStatusChanged {
                charged: vec![
                    (DebitType::Processing, Money(300)),
                    (DebitType::Lost, Money(4500)),
                ],
                loan_ended: true,
                ..ItemStatusChanged::default()
            },
            returned: false,
        };
        let found = ItemResult::Changed {
            columns: vec![ListColumn::Lost],
            circulation: ItemStatusChanged {
                found: LostFound {
                    lost_refunded: Some(Money(4500)),
                    ..LostFound::default()
                },
                ..ItemStatusChanged::default()
            },
            returned: false,
        };
        let returned = ItemResult::Changed {
            columns: Vec::new(),
            circulation: ItemStatusChanged::default(),
            returned: true,
        };
        let shown = result(
            &t,
            &[outcome(1, lost), outcome(2, found), outcome(3, returned)],
            0,
        );
        let details: Vec<&str> = shown.rows.iter().map(|row| row.detail.as_str()).collect();
        assert_eq!(details[0].split(". ").next(), Some("Lost"));
        assert!(details[0].contains(t.get("item-status-loan-ended").as_str()));
        assert_eq!(details[0].matches("The patron was charged").count(), 2);
        assert!(details[1].starts_with("Lost. "), "{}", details[1]);
        assert_eq!(details[2], "The loan was marked returned.");
        assert_eq!(
            shown.summary,
            "3 changed, 0 unchanged, 0 refused, 0 not found"
        );
    }
}
