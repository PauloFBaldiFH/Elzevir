// SPDX-License-Identifier: GPL-3.0-or-later
//! Receiving with the book in hand: what a code read on an invoice's receiving page is
//! for (docs/specs/acquisitions/receiving.md, items 24 to 27). The receipt itself is the
//! receipt form's, so a book read and a line chosen from the list end the same way.

use std::sync::Arc;

use elzevir_app::catalog::CatalogReadError;
use elzevir_app::listing::{Scan, scan, scanned_isbn};
use elzevir_app::order_lines::{LineId, OrderLines};
use elzevir_app::order_receipts::{AwaitingLine, InvoiceLine, lines_for_book};
use elzevir_app::staff::Permission;
use elzevir_app::vendors::VendorId;
use elzevir_domain::acquisitions::order_line::LineStatus;
use elzevir_domain::catalog::InstanceId;
use elzevir_web_templates::{BasketFact, I18n, ReadingAnswer, ReadingLink};

use crate::AppState;
use crate::baskets::{basket_page, baskets_of, manages};
use crate::session::ActiveSession;

/// The most open baskets offered for a book that was not ordered.
const MAX_BASKETS: usize = 5;

/// What the code read is for.
pub(crate) enum Reading {
    /// One line waits for it: its receipt form opens.
    Line(LineId),
    /// Anything else is said on the page, with the lines to choose from when several
    /// wait for it.
    Said(Box<ReadingAnswer>, Option<Vec<LineId>>),
}

/// The receiving page a code was read on: its vendor, and the lines it lists.
pub(crate) struct Page<'a> {
    pub(crate) vendor: VendorId,
    pub(crate) awaiting: &'a [AwaitingLine],
    pub(crate) received: &'a [InvoiceLine],
}

/// What `typed` is for: the catalog's own rule says what the code is (barcode-scan.md,
/// items 3 to 5), and the vendor's lines waiting say what to do with it.
///
/// # Errors
///
/// When the catalog cannot be read.
pub(crate) async fn read(
    state: &AppState,
    session: &ActiveSession,
    page: Page<'_>,
    typed: &str,
) -> Result<Reading, CatalogReadError> {
    let t = &state.inner.i18n;
    let typed = typed.trim();
    let listing = Arc::clone(&state.inner.staff_ports.listing);
    let query = typed.to_owned();
    let found = tokio::task::spawn_blocking(move || scan(listing.as_ref(), &query))
        .await
        .map_err(|error| CatalogReadError(error.to_string()))??;
    let (isbn, owner) = match found {
        // The barcode of an Item that is also a valid ISBN is the Item's.
        Scan::Known(owner) if owner.item.is_some() => (None, Some(owner.instance)),
        Scan::Known(owner) => (scanned_isbn(typed), Some(owner.instance)),
        Scan::NewIsbn(isbn) => (Some(isbn), None),
        Scan::Text => return Ok(not_a_book(t, typed)),
    };
    let waiting = lines_for_book(page.awaiting, isbn.as_deref(), owner);
    Ok(match waiting.as_slice() {
        [line] => Reading::Line(*line),
        [] => {
            let code = isbn.unwrap_or_else(|| typed.to_owned());
            Reading::Said(
                Box::new(not_awaited(state, session, &page, &code, owner).await),
                None,
            )
        }
        several => Reading::Said(
            Box::new(ReadingAnswer {
                refused: false,
                text: t.get_numbers(
                    "receiving-read-several",
                    &[("count", u64::try_from(several.len()).unwrap_or(u64::MAX))],
                ),
                ..ReadingAnswer::default()
            }),
            Some(waiting),
        ),
    })
}

/// The answer to a code that is neither a book's nor an Item's.
fn not_a_book(t: &I18n, typed: &str) -> Reading {
    // The code is echoed short: a whole paragraph may have been pasted.
    let shown: String = typed.chars().take(64).collect();
    Reading::Said(
        Box::new(ReadingAnswer {
            refused: true,
            text: t.get_with("receiving-read-not-a-book", "code", &shown),
            ..ReadingAnswer::default()
        }),
        None,
    )
}

/// The answer to a book no line of the vendor waits for (item 27): what the library
/// knows of it, and the ways it can still come in.
async fn not_awaited(
    state: &AppState,
    session: &ActiveSession,
    page: &Page<'_>,
    code: &str,
    record: Option<InstanceId>,
) -> ReadingAnswer {
    let t = &state.inner.i18n;
    let mut answer = ReadingAnswer {
        refused: true,
        text: t.get_with("receiving-read-not-awaited", "code", code),
        ..ReadingAnswer::default()
    };
    if let (Some(record), Some(lines)) = (record, state.order_lines.clone()) {
        let (title, open) = known(Arc::clone(&lines), record, page.vendor).await;
        if let Some(title) = title {
            answer.text = t.get_texts(
                "receiving-read-title-not-awaited",
                &[("code", code), ("title", &title)],
            );
        }
        answer.facts = facts(state, &lines, record, page.received).await;
        answer.links.extend(open);
    }
    answer
        .links
        .extend(ways(state, session, page.vendor, code, record).await);
    answer
}

/// The title of `record`, and the vendor's baskets that hold a line of it and are still
/// open: closing one makes the line wait.
async fn known(
    lines: Arc<dyn OrderLines>,
    record: InstanceId,
    vendor: VendorId,
) -> (Option<String>, Vec<ReadingLink>) {
    let read = tokio::task::spawn_blocking(move || {
        let title = lines.record_title(record).ok().flatten();
        let mut open: Vec<_> = lines
            .record_lines(record)
            .unwrap_or_default()
            .into_iter()
            .filter(|line| line.vendor == vendor && line.status == LineStatus::New)
            .map(|line| ReadingLink {
                key: "receiving-read-close",
                name: line.basket_name,
                href: basket_page(line.basket),
            })
            .collect();
        open.dedup();
        (title, open)
    });
    read.await.unwrap_or_default()
}

/// What the library has of `record`, with the copies this invoice already received.
async fn facts(
    state: &AppState,
    lines: &Arc<dyn OrderLines>,
    record: InstanceId,
    received: &[InvoiceLine],
) -> Vec<BasketFact> {
    let here: i64 = received
        .iter()
        .filter(|line| line.instance == Some(record))
        .map(|line| line.received)
        .sum();
    let mut facts = Vec::new();
    if here > 0 {
        facts.push(BasketFact {
            label: state.inner.i18n.get("receiving-read-here"),
            value: here.to_string(),
        });
    }
    facts.extend(crate::order_line_source::held(state, lines, record).await);
    facts
}

/// The ways a book that was not ordered can still come in, each only for staff who may:
/// a new line in an open basket of the vendor or in a new one, or the catalog, without a
/// purchase.
async fn ways(
    state: &AppState,
    session: &ActiveSession,
    vendor: VendorId,
    code: &str,
    record: Option<InstanceId>,
) -> Vec<ReadingLink> {
    let mut links = Vec::new();
    let query = |name: &str| serde_urlencoded::to_string([(name, code)]).unwrap_or_default();
    if crate::baskets::keeps_baskets(state, session)
        && let Some(port) = state.baskets.clone()
    {
        let read = tokio::task::spawn_blocking(move || {
            port.baskets(vendor)
                .unwrap_or_default()
                .into_iter()
                .filter(|basket| basket.closed_on.is_none())
                .filter_map(|basket| port.basket(basket.id).ok().flatten())
                .collect::<Vec<_>>()
        });
        let wanted =
            record.map_or_else(|| query("busca"), |record| format!("registro={}", record.0));
        links.extend(
            read.await
                .unwrap_or_default()
                .into_iter()
                .filter(|basket| manages(session, basket))
                .take(MAX_BASKETS)
                .map(|basket| ReadingLink {
                    key: "receiving-read-order",
                    href: format!("{}/linhas/nova?{wanted}", basket_page(basket.id)),
                    name: basket.basket.name,
                }),
        );
        links.push(ReadingLink {
            key: "receiving-read-new-basket",
            name: String::new(),
            href: format!("{}/nova", baskets_of(vendor)),
        });
    }
    if session.identity.can(Permission::Cataloguing) {
        // The catalog's own field answers the code: the record's Items, or a new record
        // with the ISBN filled in (barcode-scan.md, item 4).
        links.push(ReadingLink {
            key: if record.is_some() {
                "receiving-read-add-copies"
            } else {
                "receiving-read-catalog"
            },
            name: String::new(),
            href: format!("/equipe/acervo?{}", query("q")),
        });
    }
    links
}
