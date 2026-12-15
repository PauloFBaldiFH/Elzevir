// SPDX-License-Identifier: GPL-3.0-or-later
//! Barcode ranges (docs/specs/catalog/labels.md, items 71 and 72): the range form of the
//! Batches tab and the range's print form, preview and PDF, which are the print form of
//! [`crate::label_print`] with the range's numbers as labels.

use std::sync::Arc;

use axum::Router;
use axum::extract::{Query, RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use elzevir_app::item_copies::{CopiesFormat, FreeBarcodesError};
use elzevir_app::item_list::{ItemList, ListKind, ListLine};
use elzevir_app::label_printing::range::{
    RangeRefusal, automatic_refusal, next_free_barcodes, numbers_between, range_count, run_refusal,
};
use elzevir_domain::barcode::AutoBarcode;
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{I18n, PrintChoice, StaffLabelRange, url_encode};

use crate::label_batches::{LIST, open};
use crate::label_print::{PrintParams, Source, opened, pdf_answer, print_page};
use crate::print_adjustments::tabs;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The range form (item 71).
pub(crate) const RANGE: &str = "/equipe/etiquetas/lotes/faixa";

/// The range's print form (item 72).
pub(crate) const RANGE_PRINT: &str = "/equipe/etiquetas/lotes/faixa/impressao";

/// The most numbers some Item holds that the print form lists (item 72).
const HELD_LISTED: usize = 30;

/// The routes of barcode ranges.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(RANGE, get(form))
        .route(RANGE_PRINT, get(print_form))
        .route("/equipe/etiquetas/lotes/faixa/impressao/pdf", get(pdf))
}

/// The fields that name a range, as the forms send them.
#[derive(Debug, Default, Clone)]
struct RangeFields {
    /// `proximos` for the next free barcodes, anything else for from and to.
    next_free: bool,
    from: String,
    to: String,
    count: String,
    branch: Option<BranchId>,
}

impl RangeFields {
    fn of(pairs: &[(String, String)]) -> Self {
        let field = |name: &str| {
            pairs
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.trim().to_owned())
                .unwrap_or_default()
        };
        Self {
            next_free: field("modo") == "proximos",
            from: field("de"),
            to: field("ate"),
            count: field("quantos"),
            branch: field("biblioteca").parse().ok().map(BranchId),
        }
    }

    /// The fields again, for the print form to send and for the way back.
    fn pairs(&self) -> Vec<(String, String)> {
        let mut pairs = vec![(
            "modo".to_owned(),
            if self.next_free {
                "proximos"
            } else {
                "numeros"
            }
            .to_owned(),
        )];
        if self.next_free {
            pairs.push(("quantos".to_owned(), self.count.clone()));
            if let Some(branch) = self.branch {
                pairs.push(("biblioteca".to_owned(), branch.0.to_string()));
            }
        } else {
            pairs.push(("de".to_owned(), self.from.clone()));
            pairs.push(("ate".to_owned(), self.to.clone()));
        }
        pairs
    }
}

/// The range form's address filled with `fields`, the print form's way back.
pub(crate) fn range_page_with(fields: &[(String, String)]) -> String {
    let query: Vec<String> = fields
        .iter()
        .map(|(name, value)| format!("{name}={}", url_encode(value)))
        .collect();
    format!("{RANGE}?{}", query.join("&"))
}

/// What the print form says about a range: how many numbers, the numbers some Item
/// already holds, and, for the next free barcodes, that printing reserves none (item 72).
pub(crate) fn range_notes(
    t: &I18n,
    numbers: &[String],
    held: &[String],
    fields: &[(String, String)],
) -> Vec<String> {
    let count = |value: usize| u64::try_from(value).unwrap_or(u64::MAX);
    let first = numbers.first().map_or("", String::as_str);
    let last = numbers.last().map_or("", String::as_str);
    let mut notes = vec![t.get_texts(
        "label-range-summary",
        &[
            ("count", &numbers.len().to_string()),
            ("first", first),
            ("last", last),
        ],
    )];
    if !held.is_empty() {
        let listed: Vec<&str> = held.iter().take(HELD_LISTED).map(String::as_str).collect();
        notes.push(t.get_texts(
            "label-range-held",
            &[
                ("count", &count(held.len()).to_string()),
                ("barcodes", &listed.join(", ")),
            ],
        ));
    }
    if RangeFields::of(fields).next_free {
        notes.push(t.get("label-range-not-reserved"));
    }
    notes
}

/// The words of a range refusal.
fn refusal_text(t: &I18n, refusal: RangeRefusal) -> String {
    match refusal {
        RangeRefusal::NotDigits => t.get("label-range-error-digits"),
        RangeRefusal::TooLong => t.get("label-range-error-long"),
        RangeRefusal::FromAfterTo => t.get("label-range-error-order"),
        RangeRefusal::Lengths => t.get("label-range-error-lengths"),
        RangeRefusal::TooMany { count } => {
            t.get_numbers("label-range-error-too-many", &[("count", count)])
        }
        RangeRefusal::BadCount => t.get("label-range-error-count"),
        RangeRefusal::Off => t.get("label-range-error-off"),
        RangeRefusal::NoPrefix => t.get("label-range-error-prefix"),
        RangeRefusal::NoRun => t.get("label-range-error-run"),
    }
}

/// The format in force, the branches with a prefix and the operator, for the range form.
async fn format_and_branches(
    state: &AppState,
) -> Result<(AutoBarcode, Vec<(BranchId, String)>), Box<Response>> {
    let format = crate::catalog_settings::auto_barcode(state).await?;
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let read = tokio::task::spawn_blocking(move || catalog.codes()).await;
    let Ok(Ok(codes)) = read else {
        return Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response()));
    };
    let branches = codes
        .barcode_prefixes
        .iter()
        .map(|(branch, _)| (*branch, codes.branch(*branch).to_owned()))
        .collect();
    Ok((format, branches))
}

/// Draws the range form with `fields` and, when refused, why.
async fn range_page(
    state: &AppState,
    session: &ActiveSession,
    fields: &RangeFields,
    refused: Option<RangeRefusal>,
) -> Response {
    let t = &state.inner.i18n;
    let (format, branches) = match format_and_branches(state).await {
        Ok(read) => read,
        Err(response) => return *response,
    };
    // The next free barcodes need the format in force and the store that counts them.
    let offered = format != AutoBarcode::Off && state.catalog_settings.is_some();
    let page = render(&StaffLabelRange {
        t,
        tabs: tabs(t, session, LIST),
        action: RANGE_PRINT.to_owned(),
        next_free: fields.next_free && offered,
        from: fields.from.clone(),
        to: fields.to.clone(),
        count: if fields.count.is_empty() {
            "10".to_owned()
        } else {
            fields.count.clone()
        },
        format: offered.then(|| {
            t.get_with(
                "label-range-next-format",
                "format",
                &t.get(crate::catalog_settings::label_key(format)),
            )
        }),
        branches: if format == AutoBarcode::BranchYearMonth {
            branches
                .into_iter()
                .map(|(id, name)| PrintChoice {
                    value: id.0.to_string(),
                    label: name,
                    selected: Some(id) == fields.branch,
                })
                .collect()
        } else {
            Vec::new()
        },
        refused: refused.map(|refusal| refusal_text(t, refusal)),
    });
    if refused.is_some() {
        (StatusCode::UNPROCESSABLE_ENTITY, page).into_response()
    } else {
        page
    }
}

/// `GET /equipe/etiquetas/lotes/faixa` (item 71).
async fn form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let (session, _) = match open(&state, &headers) {
        Ok(open) => open,
        Err(response) => return *response,
    };
    range_page(&state, &session, &RangeFields::of(&pairs), None).await
}

/// The numbers `fields` name, or why they are refused.
async fn numbers_of(
    state: &AppState,
    fields: &RangeFields,
) -> Result<Result<Vec<String>, RangeRefusal>, Box<Response>> {
    if !fields.next_free {
        return Ok(numbers_between(&fields.from, &fields.to));
    }
    let count = match range_count(&fields.count) {
        Ok(count) => count,
        Err(refusal) => return Ok(Err(refusal)),
    };
    let format = crate::catalog_settings::auto_barcode(state).await?;
    let Some(store) = state
        .catalog_settings
        .clone()
        .filter(|_| format != AutoBarcode::Off)
    else {
        return Ok(Err(RangeRefusal::Off));
    };
    let today = crate::circulation::now(state).date();
    let items = Arc::clone(&state.inner.staff_ports.items);
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let branch = fields.branch;
    let read = tokio::task::spawn_blocking(move || {
        let prefixes = catalog.codes().map_err(|e| e.to_string())?.barcode_prefixes;
        let prefix = prefixes
            .into_iter()
            .find(|(id, _)| Some(*id) == branch)
            .map(|(_, prefix)| prefix);
        let next = store
            .next_barcodes(today, prefix.as_ref())
            .map_err(|e| e.to_string())?;
        let first = match next.into_iter().find(|next| next.format == format) {
            Some(next) => match next.next {
                Ok(Some(first)) => first,
                Ok(None) => return Ok(Err(RangeRefusal::Off)),
                Err(refusal) => return Ok(Err(automatic_refusal(refusal))),
            },
            None => return Ok(Err(RangeRefusal::Off)),
        };
        let rule = CopiesFormat {
            format,
            today,
            prefix,
        };
        match next_free_barcodes(&*items, &first, count, &rule) {
            Ok(barcodes) => Ok(Ok(barcodes)),
            Err(FreeBarcodesError::Refused(refusal)) => Ok(Err(run_refusal(refusal))),
            Err(FreeBarcodesError::Read(error)) => Err(error.to_string()),
        }
    })
    .await;
    match read {
        Ok(Ok(numbers)) => Ok(numbers),
        Ok(Err(_)) | Err(_) => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// The numbers some Item already holds, in the range's order.
async fn held_of(state: &AppState, numbers: &[String]) -> Result<Vec<String>, Box<Response>> {
    let items = Arc::clone(&state.inner.staff_ports.items);
    let list = ItemList {
        kind: ListKind::Barcodes,
        entries: numbers.to_vec(),
        repeated: 0,
    };
    let read = tokio::task::spawn_blocking(move || items.listed_items(&list)).await;
    match read {
        Ok(Ok(lines)) => Ok(lines
            .into_iter()
            .filter_map(|line| match line {
                ListLine::Found { entry, .. } => Some(entry),
                ListLine::NotFound(_) => None,
            })
            .collect()),
        _ => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// The range the query names, once the operator may print, or the answer that ends the
/// request: the range form with its refusal.
async fn range_source(
    state: &AppState,
    headers: &HeaderMap,
    pairs: &[(String, String)],
) -> Result<Source, Box<Response>> {
    let (session, _) = open(state, headers)?;
    let fields = RangeFields::of(pairs);
    let numbers = match numbers_of(state, &fields).await? {
        Ok(numbers) => numbers,
        Err(refusal) => {
            return Err(Box::new(
                range_page(state, &session, &fields, Some(refusal)).await,
            ));
        }
    };
    let held = held_of(state, &numbers).await?;
    Ok(Source::Range {
        numbers,
        held,
        fields: fields.pairs(),
    })
}

/// `GET /equipe/etiquetas/lotes/faixa/impressao?modo=…` (item 72).
async fn print_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let source = match range_source(&state, &headers, &pairs).await {
        Ok(source) => source,
        Err(response) => return *response,
    };
    let params = PrintParams::of(&pairs);
    match opened(&state, &headers, &source, &params).await {
        Ok((session, read)) => print_page(&state, &session, &source, &params, &read).await,
        Err(response) => *response,
    }
}

/// `GET /equipe/etiquetas/lotes/faixa/impressao/pdf?modo=…`: the range as
/// `etiquetas-faixa.pdf` (item 72).
async fn pdf(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let source = match range_source(&state, &headers, &pairs).await {
        Ok(source) => source,
        Err(response) => return *response,
    };
    let params = PrintParams::of(&pairs);
    pdf_answer(&state, &headers, &source, query, &params).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fields_go_back_as_they_came() {
        let pairs = |list: &[(&str, &str)]| -> Vec<(String, String)> {
            list.iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect()
        };
        let typed = RangeFields::of(&pairs(&[("de", " 0001 "), ("ate", "0010")]));
        assert_eq!(
            range_page_with(&typed.pairs()),
            "/equipe/etiquetas/lotes/faixa?modo=numeros&de=0001&ate=0010"
        );
        let next = RangeFields::of(&pairs(&[
            ("modo", "proximos"),
            ("quantos", "20"),
            ("biblioteca", "3"),
        ]));
        assert_eq!(
            range_page_with(&next.pairs()),
            "/equipe/etiquetas/lotes/faixa?modo=proximos&quantos=20&biblioteca=3"
        );
    }

    #[test]
    fn every_refusal_has_words() {
        let t = I18n::english().unwrap();
        for refusal in [
            RangeRefusal::NotDigits,
            RangeRefusal::TooLong,
            RangeRefusal::FromAfterTo,
            RangeRefusal::Lengths,
            RangeRefusal::TooMany { count: 6_000 },
            RangeRefusal::BadCount,
            RangeRefusal::Off,
            RangeRefusal::NoPrefix,
            RangeRefusal::NoRun,
        ] {
            let text = refusal_text(&t, refusal);
            assert!(!text.starts_with("label-range-"), "{text}");
        }
    }
}
