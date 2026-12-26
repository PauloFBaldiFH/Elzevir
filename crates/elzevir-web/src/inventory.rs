// SPDX-License-Identifier: GPL-3.0-or-later
//! The inventory screen: a reading of the shelf and its report, on the page or as CSV
//! (docs/specs/catalog/inventory.md, items 10 to 13).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use axum::Form;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::catalog::{CatalogOutput, CatalogRefusal, CodeLists, Place};
use elzevir_app::editing::{Edit, EditFailed};
use elzevir_app::inventory::{
    BarcodesRead, BranchSide, InventoryArea, InventoryFilters, InventoryReport, InventoryScan,
    read_barcodes,
};
use elzevir_app::item_status::{StatusKind, StatusName};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{BranchId, CollectionId, PolicyId, SublocationId};
use elzevir_domain::inventory::InventoryProblem;
use elzevir_domain::shelf_order::ShelfScheme;
use elzevir_web_templates::{
    I18n, InventoryChoice, InventoryForm, InventoryRow, InventoryView, StaffInventory,
};
use jiff::civil::Date;
use serde::Deserialize;

use crate::circulation::now;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// Most characters of the barcode text: 20,000 barcodes of 64 characters and a separator.
const MAX_TEXT: usize = 20_000 * 65;

/// The fields of the form, as posted.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct InventoryFields {
    #[serde(default)]
    pub(crate) csrf: String,
    #[serde(default)]
    pub(crate) branch: String,
    holding: Option<String>,
    #[serde(default)]
    sublocation: String,
    #[serde(default)]
    collection: String,
    #[serde(default)]
    call_number_from: String,
    #[serde(default)]
    call_number_to: String,
    #[serde(default)]
    seen_on: String,
    #[serde(default)]
    not_seen_since: String,
    skip_on_loan: Option<String>,
    skip_waiting_holds: Option<String>,
    compare: Option<String>,
    out_of_order: Option<String>,
    #[serde(default)]
    barcodes: String,
    /// The order of the shelves, for a live inventory.
    #[serde(default)]
    pub(crate) ordem: String,
    /// `csv` for the report as a file.
    #[serde(rename = "as")]
    format: Option<String>,
    /// The boxes of the policies and situations marked, by name: a form posts each box as a
    /// field of its own, as Koha's does.
    #[serde(flatten)]
    marks: BTreeMap<String, String>,
}

/// The orders a shelf may have, the ones of the shelf order contract (item 9).
const SCHEMES: [ShelfScheme; 4] = [
    ShelfScheme::Dewey,
    ShelfScheme::Udc,
    ShelfScheme::LibraryOfCongress,
    ShelfScheme::Other,
];

/// The message key of an order.
pub(crate) const fn scheme_key(scheme: ShelfScheme) -> &'static str {
    match scheme {
        ShelfScheme::Dewey => "shelf-order-ddc",
        ShelfScheme::Udc => "shelf-order-udc",
        ShelfScheme::LibraryOfCongress => "shelf-order-lcc",
        ShelfScheme::Other => "shelf-order-other",
    }
}

fn policy_box(policy: PolicyId) -> String {
    format!("politica-{}", policy.0)
}

fn status_box(kind: StatusKind, number: i64) -> String {
    format!("situacao-{}-{number}", kind.code())
}

impl InventoryFields {
    /// The order chosen; Dewey, the first one offered, when the form names none.
    pub(crate) fn scheme(&self) -> ShelfScheme {
        match self.ordem.trim() {
            "" => ShelfScheme::Dewey,
            code => ShelfScheme::from_code(code),
        }
    }

    fn policies(&self) -> Vec<PolicyId> {
        let ids = self.marks.keys().filter_map(|name| {
            let id = name.strip_prefix("politica-")?.parse().ok()?;
            Some(PolicyId(id))
        });
        ids.collect()
    }

    fn statuses(&self) -> Vec<(StatusKind, i64)> {
        let marks = self.marks.keys().filter_map(|name| {
            let (kind, number) = name.strip_prefix("situacao-")?.rsplit_once('-')?;
            Some((StatusKind::from_code(kind)?, number.parse().ok()?))
        });
        marks.collect()
    }

    /// The blank form of a live inventory in the branch `here` (item 30).
    pub(crate) fn at_the_shelf(here: Option<BranchId>) -> Self {
        let marked = || Some("1".to_owned());
        Self {
            branch: here.map(|branch| branch.0.to_string()).unwrap_or_default(),
            skip_on_loan: marked(),
            skip_waiting_holds: marked(),
            ..Self::default()
        }
    }
}

pub(crate) fn session_of(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<ActiveSession, Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    if !session.identity.can(Permission::Cataloguing) {
        return Err(Box::new(crate::refusal::lacks(&[Permission::Cataloguing])));
    }
    Ok(session)
}

/// `GET /equipe/acervo/inventario`: the blank form, read today.
pub(crate) async fn form(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let session = match session_of(&state, &headers) {
        Ok(session) => session,
        Err(response) => return *response,
    };
    let fields = InventoryFields {
        seen_on: now(&state).date().to_string(),
        compare: Some("1".to_owned()),
        ..InventoryFields::default()
    };
    page(&state, &session, &fields, (None, None), StatusCode::OK).await
}

/// A list's chosen id; empty is none.
fn chosen(text: &str) -> Result<Option<i64>, ()> {
    let text = text.trim();
    if text.is_empty() {
        Ok(None)
    } else {
        text.parse().map(Some).map_err(|_| ())
    }
}

fn day(text: &str) -> Result<Option<Date>, ()> {
    let text = text.trim();
    if text.is_empty() {
        Ok(None)
    } else {
        text.parse().map(Some).map_err(|_| ())
    }
}

fn text(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()).then(|| value.chars().take(64).collect())
}

/// The part of the collection the form names and which of its Items it expects, or the
/// message key of why not.
pub(crate) fn counted(
    fields: &InventoryFields,
) -> Result<(InventoryArea, InventoryFilters), &'static str> {
    let not_seen_since = day(&fields.not_seen_since).map_err(|()| "inventory-error-date")?;
    let ids = (
        chosen(&fields.branch),
        chosen(&fields.sublocation),
        chosen(&fields.collection),
    );
    let (Ok(branch), Ok(sublocation), Ok(collection)) = ids else {
        return Err("inventory-error-no-barcodes");
    };
    Ok((
        InventoryArea {
            branch: branch.map(BranchId),
            side: if fields.holding.is_some() {
                BranchSide::Holding
            } else {
                BranchSide::Home
            },
            sublocation: sublocation.map(SublocationId),
            collection: collection.map(CollectionId),
            call_number_from: text(&fields.call_number_from),
            call_number_to: text(&fields.call_number_to),
        },
        InventoryFilters {
            not_seen_since,
            skip_on_loan: fields.skip_on_loan.is_some(),
            skip_waiting_holds: fields.skip_waiting_holds.is_some(),
            policies: fields.policies(),
            statuses: fields.statuses(),
        },
    ))
}

/// The scan the form asks for, or the message key of why not.
fn scan_of(
    fields: &InventoryFields,
    (at, desk): (jiff::Zoned, Option<BranchId>),
) -> Result<(InventoryScan, BarcodesRead), &'static str> {
    let bad = "inventory-error-date";
    let seen_on = day(&fields.seen_on).map_err(|()| bad)?.ok_or(bad)?;
    let (area, filters) = counted(fields)?;
    let (barcodes, read) = read_barcodes(&fields.barcodes);
    Ok((
        InventoryScan {
            barcodes,
            seen_on,
            at,
            desk,
            area,
            filters,
            scheme: fields.scheme(),
            compare: fields.compare.is_some(),
            out_of_order: fields.out_of_order.is_some(),
        },
        read,
    ))
}

/// `POST /equipe/acervo/inventario`: the reading, and its report on the page or as CSV.
pub(crate) async fn read(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<InventoryFields>,
) -> Response {
    let session = match session_of(&state, &headers) {
        Ok(session) => session,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if fields.barcodes.len() > MAX_TEXT {
        let refused = Some("inventory-error-too-many");
        return page(
            &state,
            &session,
            &fields,
            (refused, None),
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await;
    }
    let desk = crate::active_branch::active(&state, &session).await;
    let (scan, left_out) = match scan_of(&fields, (now(&state), desk)) {
        Ok(scan) => scan,
        Err(key) => {
            return page(
                &state,
                &session,
                &fields,
                (Some(key), None),
                StatusCode::UNPROCESSABLE_ENTITY,
            )
            .await;
        }
    };
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let actor = session.identity.id;
    let outcome =
        tokio::task::spawn_blocking(move || editor.apply(actor, Edit::Inventory(Box::new(scan))))
            .await;
    let report = match outcome {
        Ok(Ok(CatalogOutput::Inventory(report))) => report,
        Ok(Ok(_)) => {
            return (StatusCode::INTERNAL_SERVER_ERROR, "unexpected answer").into_response();
        }
        Ok(Err(EditFailed::Refused(refusal))) => {
            let key = match refusal {
                CatalogRefusal::TooManyItems { .. } => "inventory-error-too-many",
                _ => "inventory-error-no-barcodes",
            };
            return page(
                &state,
                &session,
                &fields,
                (Some(key), None),
                StatusCode::UNPROCESSABLE_ENTITY,
            )
            .await;
        }
        Ok(Err(EditFailed::Busy | EditFailed::Unavailable(_))) | Err(_) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    let t = &state.inner.i18n;
    if fields.format.as_deref() == Some("csv") {
        return csv(t, &report);
    }
    let view = view(t, &report, left_out);
    page(
        &state,
        &session,
        &fields,
        (None, Some(view)),
        StatusCode::OK,
    )
    .await
}

pub(crate) fn problems(t: &I18n, problems: &[InventoryProblem]) -> String {
    problems
        .iter()
        .map(|problem| {
            t.get(match problem {
                InventoryProblem::UnknownBarcode => "inventory-problem-unknown-barcode",
                InventoryProblem::Withdrawn => "inventory-problem-withdrawn",
                InventoryProblem::CheckedOut => "inventory-problem-checked-out",
                InventoryProblem::WrongPlace => "inventory-problem-wrong-place",
                InventoryProblem::SetAside => "inventory-problem-set-aside",
                InventoryProblem::WasLost => "inventory-problem-was-lost",
                InventoryProblem::OutOfOrder => "inventory-problem-out-of-order",
                InventoryProblem::NotScanned => "inventory-problem-not-scanned",
                InventoryProblem::NoBarcode => "inventory-problem-no-barcode",
            })
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn rows(t: &I18n, report: &InventoryReport) -> Vec<InventoryRow> {
    report
        .lines
        .iter()
        .map(|line| InventoryRow {
            barcode: line.barcode.clone().unwrap_or_default(),
            title: line.title.clone().unwrap_or_default(),
            call_number: line.call_number.clone().unwrap_or_default(),
            problems: problems(t, &line.problems),
        })
        .collect()
}

fn count(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

fn view(t: &I18n, report: &InventoryReport, left_out: BarcodesRead) -> InventoryView {
    let skipped = left_out.repeated + left_out.too_long + left_out.unprintable;
    InventoryView {
        summary: t.get_numbers(
            "inventory-summary",
            &[
                ("read", count(report.read)),
                ("marked", count(report.marked)),
                ("expected", count(report.expected)),
            ],
        ),
        left_out: if skipped == 0 {
            String::new()
        } else {
            t.get_numbers(
                "inventory-left-out",
                &[
                    ("repeated", count(left_out.repeated)),
                    ("too_long", count(left_out.too_long)),
                    ("unprintable", count(left_out.unprintable)),
                ],
            )
        },
        lines: rows(t, report),
    }
}

/// One CSV cell: quoted when it holds a separator, a quote or a line break, and with a
/// leading `'` when a spreadsheet would read it as a formula.
pub(crate) fn cell(value: &str) -> String {
    let value = if value.starts_with(['=', '+', '-', '@']) {
        format!("'{value}")
    } else {
        value.to_owned()
    };
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value
    }
}

/// The columns every list of the inventory has.
pub(crate) const LIST_COLUMNS: [&str; 4] = [
    "inventory-barcode",
    "inventory-item-title",
    "inventory-call-number",
    "inventory-problems",
];

/// Item 12: the report as CSV, with the header in the page's language.
fn csv(t: &I18n, report: &InventoryReport) -> Response {
    let lines: Vec<Vec<String>> = rows(t, report)
        .into_iter()
        .map(|row| vec![row.barcode, row.title, row.call_number, row.problems])
        .collect();
    csv_file(
        "inventario.csv",
        &LIST_COLUMNS.map(|key| t.get(key)),
        &lines,
    )
}

/// A file with `header_row` and `rows`, every cell safe for a spreadsheet (item 12).
pub(crate) fn csv_file(name: &str, header_row: &[String], rows: &[Vec<String>]) -> Response {
    let body = csv_line(header_row) + &rows.iter().map(|row| csv_line(row)).collect::<String>();
    csv_response(name, body.into())
}

/// One line of a file.
pub(crate) fn csv_line(row: &[String]) -> String {
    let line: Vec<String> = row.iter().map(|value| cell(value)).collect();
    line.join(",") + "\r\n"
}

/// The lines of `body` as a file called `name`.
pub(crate) fn csv_response(name: &str, body: Body) -> Response {
    (
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{name}\""),
            ),
            (header::CACHE_CONTROL, "no-store".to_owned()),
        ],
        body,
    )
        .into_response()
}

fn choices<Id: Copy>(
    places: &[Place<Id>],
    codes: &CodeLists,
    key: fn(Id) -> i64,
    selected: &str,
) -> Vec<InventoryChoice> {
    places
        .iter()
        .map(|place| {
            let value = key(place.id).to_string();
            InventoryChoice {
                selected: value == selected.trim(),
                name: format!("{} · {}", codes.branch(place.branch), place.name),
                value,
            }
        })
        .collect()
}

/// A box of the form, with whether it is marked.
fn mark(fields: &InventoryFields, value: String, name: String) -> InventoryChoice {
    InventoryChoice {
        selected: fields.marks.contains_key(&value),
        value,
        name,
    }
}

/// A box for each number of `kind`: without it, the ones the library named, and the
/// generic first one.
fn status_marks(
    t: &I18n,
    fields: &InventoryFields,
    names: &[StatusName],
    kind: StatusKind,
) -> Vec<InventoryChoice> {
    let own = names
        .iter()
        .filter(|name| name.kind == kind)
        .map(|name| name.number);
    let numbers: BTreeSet<i64> = [0, 1].into_iter().chain(own).collect();
    numbers
        .into_iter()
        .map(|number| {
            let name = crate::item_status::label(t, names, kind, number);
            mark(fields, status_box(kind, number), name)
        })
        .collect()
}

pub(crate) fn form_of(
    t: &I18n,
    fields: &InventoryFields,
    codes: &CodeLists,
    names: &[StatusName],
) -> InventoryForm {
    InventoryForm {
        schemes: SCHEMES
            .into_iter()
            .map(|scheme| InventoryChoice {
                value: scheme.code().to_owned(),
                name: t.get(scheme_key(scheme)),
                selected: scheme == fields.scheme(),
            })
            .collect(),
        policies: codes
            .policies
            .iter()
            .map(|policy| mark(fields, policy_box(policy.id), policy.name.clone()))
            .collect(),
        statuses: StatusKind::ALL
            .into_iter()
            .map(|kind| {
                let title = t.get(crate::item_status::generic_key(kind));
                (title, status_marks(t, fields, names, kind))
            })
            .collect(),
        branches: codes
            .branches
            .iter()
            .map(|branch| {
                let value = branch.id.0.to_string();
                InventoryChoice {
                    selected: value == fields.branch.trim(),
                    name: branch.name.clone(),
                    value,
                }
            })
            .collect(),
        holding: fields.holding.is_some(),
        sublocations: choices(&codes.locations, codes, |id| id.0, &fields.sublocation),
        collections: choices(&codes.collections, codes, |id| id.0, &fields.collection),
        call_number_from: fields.call_number_from.clone(),
        call_number_to: fields.call_number_to.clone(),
        seen_on: fields.seen_on.clone(),
        not_seen_since: fields.not_seen_since.clone(),
        skip_on_loan: fields.skip_on_loan.is_some(),
        skip_waiting_holds: fields.skip_waiting_holds.is_some(),
        compare: fields.compare.is_some(),
        out_of_order: fields.out_of_order.is_some(),
        barcodes: fields.barcodes.clone(),
    }
}

async fn page(
    state: &AppState,
    session: &ActiveSession,
    fields: &InventoryFields,
    (refused, report): (Option<&'static str>, Option<InventoryView>),
    status: StatusCode,
) -> Response {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let statuses = state.item_statuses.clone();
    let read = tokio::task::spawn_blocking(move || {
        let names = statuses.and_then(|desk| desk.status_names().ok());
        catalog
            .codes()
            .map(|codes| (codes, names.unwrap_or_default()))
    });
    let Ok(Ok((codes, names))) = read.await else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    let mut form = form_of(&state.inner.i18n, fields, &codes, &names);
    // After a reading, the box is ready for the next shelf.
    if report.is_some() {
        form.barcodes = String::new();
    }
    let mut response = render(&StaffInventory {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        form,
        refused,
        report,
        live: state.shelf_inventories.is_some(),
    });
    *response.status_mut() = status;
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_cells_are_quoted_and_never_formulas() {
        assert_eq!(cell("Dom Casmurro"), "Dom Casmurro");
        assert_eq!(cell("Assis, Machado"), "\"Assis, Machado\"");
        assert_eq!(cell("O \"alienista\""), "\"O \"\"alienista\"\"\"");
        assert_eq!(cell("=HYPERLINK(1)"), "'=HYPERLINK(1)");
    }
}
