// SPDX-License-Identifier: GPL-3.0-or-later
//! The description of a new order line brought from a draft source, and what the library
//! already has of a stored record (docs/specs/acquisitions/orders.md, items 12a and 13a).
//!
//! Koha: `acqui/z3950_search.pl`

use std::collections::BTreeSet;
use std::sync::Arc;

use elzevir_app::catalog::NewRecord;
use elzevir_app::drafts::{DraftQuery, MAX_DRAFT_PAGE, TypedQuery, approved};
use elzevir_app::listing::{ScanCode, scanned_isbn};
use elzevir_app::order_lines::OrderLines;
use elzevir_app::source_search::AskedServer;
use elzevir_app::source_servers::ServerId;
use elzevir_app::staff::StaffId;
use elzevir_domain::acquisitions::order_line::LineStatus;
use elzevir_domain::catalog::InstanceId;
use elzevir_web_templates::{BasketFact, I18n, OrderLineChoice, OrderLineDraft, OrderLineSource};

use crate::{AppState, move_search};

/// How many records the search offers.
const CHOICES: usize = 10;

/// What the record search was asked, besides the words.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Asked {
    /// The source whose answer the page brings.
    pub(crate) source: Option<ServerId>,
    /// Its page of results.
    pub(crate) page: Option<u32>,
    /// Whether the source is asked even when its answer is kept.
    pub(crate) again: bool,
    /// The accepted suggestion the line is for (item 14).
    pub(crate) suggestion: Option<i64>,
}

impl Asked {
    /// The query of the line's form, up to where the record or the draft is named.
    pub(crate) fn form(self, action: &str, names: &str) -> String {
        self.suggestion.map_or_else(
            || format!("{action}?{names}="),
            |id| format!("{action}?sugestao={id}&{names}="),
        )
    }

    /// The address that searches `words` again in `source`.
    fn search(self, action: &str, words: &str, source: ServerId, page: u32) -> String {
        let mut query = vec![("busca", words.to_owned()), ("fonte", source.to_string())];
        if page > 1 {
            query.push(("pagina", page.to_string()));
        }
        if let Some(id) = self.suggestion {
            query.push(("sugestao", id.to_string()));
        }
        // Encoding pairs of text never fails.
        let query = serde_urlencoded::to_string(query).unwrap_or_default();
        format!("{action}?{query}")
    }
}

/// What a record search found.
pub(crate) struct RecordSearch {
    /// The records of the catalog, each with the address of its form.
    pub(crate) choices: Vec<OrderLineChoice>,
    /// The library's sources, as [`sources`] gives them.
    pub(crate) sources: Vec<OrderLineSource>,
    /// The one record an ISBN names (item 13a).
    pub(crate) only: Option<InstanceId>,
}

/// Searches `words` in the catalog and offers the sources `staff` may ask (items 12a and 13); `action` is
/// the page the record is for. With `at_once`, an ISBN the catalog does not have is asked
/// to every source by the page itself.
pub(crate) async fn look(
    state: &AppState,
    staff: StaffId,
    action: &str,
    words: &str,
    asked: Asked,
    at_once: bool,
) -> Result<RecordSearch, ()> {
    let index = Arc::clone(&state.inner.opac.index);
    let text = words.to_owned();
    let hits = tokio::task::spawn_blocking(move || {
        if text.is_empty() {
            Ok(Vec::new())
        } else {
            move_search::hits(&*index, &text)
        }
    })
    .await
    .map_err(drop)?
    .map_err(drop)?;
    let known = known_isbn(state, words).await?;
    let form = asked.form(action, "registro");
    let mut seen = BTreeSet::new();
    let choices: Vec<OrderLineChoice> = hits
        .into_iter()
        .filter(|hit| seen.insert(hit.instance))
        .take(CHOICES)
        .map(|hit| OrderLineChoice {
            url: format!("{form}{}", hit.instance.0),
            detail: [hit.main_contributor, hit.date]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · "),
            title: hit.title,
        })
        .collect();
    let only = known.filter(|_| choices.len() < 2);
    if only.is_some() {
        return Ok(RecordSearch {
            choices,
            sources: Vec::new(),
            only,
        });
    }
    let at_once = at_once && choices.is_empty() && scanned_isbn(words).is_some();
    let sources = sources(state, staff, action, words, asked, at_once).await;
    Ok(RecordSearch {
        choices,
        sources,
        only,
    })
}

/// The sources `staff` asks for `words`: the one asked with its answer, and the others as
/// links. With `at_once`, an ISBN the catalog does not have, the page asks each of them
/// by itself.
async fn sources(
    state: &AppState,
    staff: StaffId,
    action: &str,
    words: &str,
    asked: Asked,
    at_once: bool,
) -> Vec<OrderLineSource> {
    let Some(drafts) = state.drafts.clone().filter(|_| !words.is_empty()) else {
        return Vec::new();
    };
    let isbn = scanned_isbn(words);
    let query = DraftQuery::new(&TypedQuery {
        isbn: isbn.as_deref().unwrap_or_default(),
        any: if isbn.is_some() { "" } else { words },
        ..TypedQuery::default()
    });
    let Ok(query) = query else {
        return Vec::new();
    };
    let page = asked.page.unwrap_or(1).clamp(1, MAX_DRAFT_PAGE);
    let mut sources = Vec::new();
    for AskedServer { id, name } in drafts.of(staff).sources() {
        let answer = if asked.source == Some(id) {
            let one = (id, asked.again);
            crate::draft_station::ask(state, &drafts, staff, one, query.clone(), page)
                .await
                .ok()
                .flatten()
        } else {
            None
        };
        sources.push(OrderLineSource {
            server: id.0,
            name,
            again_url: asked.search(action, words, id, page) + "&denovo=1",
            url: asked.search(action, words, id, 1),
            next_url: asked.search(action, words, id, page.saturating_add(1)),
            use_url: asked.form(action, "rascunho"),
            at_once: at_once && asked.source.is_none(),
            answer,
        });
    }
    sources
}

/// The address that looks for a suggestion's record in the sources, when there are any:
/// by its ISBN, else by its title and author.
pub(crate) fn suggestion_search(
    state: &AppState,
    action: &str,
    id: i64,
    [isbn, title, author]: [&str; 3],
) -> Option<String> {
    state.drafts.as_ref()?;
    let words = scanned_isbn(isbn).unwrap_or_else(|| format!("{title} {author}"));
    let query = [
        ("sugestao", id.to_string()),
        ("busca", words.trim().to_owned()),
    ];
    serde_urlencoded::to_string(query)
        .ok()
        .map(|query| format!("{action}?{query}"))
}

/// The oldest record with the ISBN in `words`, when that is all they are, read from the
/// catalog itself: a record ordered a moment ago may not be in the index yet.
async fn known_isbn(state: &AppState, words: &str) -> Result<Option<InstanceId>, ()> {
    let Some(isbn) = scanned_isbn(words) else {
        return Ok(None);
    };
    let listing = Arc::clone(&state.inner.staff_ports.listing);
    tokio::task::spawn_blocking(move || listing.scanned(ScanCode::Isbn(&isbn)))
        .await
        .map_err(drop)?
        .map(|found| found.map(|owner| owner.instance))
        .map_err(drop)
}

/// The draft kept under `key` as the line's form shows it; `None` once it expired.
pub(crate) fn shown(state: &AppState, key: &str) -> Option<OrderLineDraft> {
    let draft = state.drafts.as_ref()?.kept(key)?;
    let summary = draft.summary;
    let (_, source) = draft.origin.split_once(':').unwrap_or(("", &draft.origin));
    Some(OrderLineDraft {
        key: key.to_owned(),
        source: source.to_owned(),
        title: summary.title,
        details: [summary.author, summary.edition, summary.publication]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · "),
        isbns: summary.isbns.join(", "),
    })
}

/// The new record of the draft kept under `key`, as the source sent it and as the capture
/// station approves it (capture-station.md, items 11, 13 and 14); `None` once it expired.
pub(crate) fn record(state: &AppState, key: &str) -> Option<NewRecord> {
    let draft = state.drafts.as_ref()?.kept(key)?;
    approved(&draft).ok()
}

/// What the library has of the record of a new line, so that nobody buys twice without
/// knowing (item 13a): its Items, the holds that wait and the copies on order. What
/// cannot be read is left out.
pub(crate) async fn held(
    state: &AppState,
    lines: &Arc<dyn OrderLines>,
    record: InstanceId,
) -> Vec<BasketFact> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let uses = state.record_use.clone();
    let lines = Arc::clone(lines);
    let read = tokio::task::spawn_blocking(move || {
        let items = catalog.items(record).ok().map(|items| items.len());
        let holds = uses
            .and_then(|uses| uses.use_of(&[record]).ok())
            .map(|uses| uses.get(&record).map_or(0, |found| found.holds));
        let ordered = lines.record_lines(record).ok().map(|lines| {
            lines
                .iter()
                .filter(|line| {
                    matches!(
                        line.status,
                        LineStatus::New | LineStatus::Ordered | LineStatus::PartlyReceived
                    )
                })
                .map(|line| {
                    let waiting = line.quantity.saturating_sub(line.received);
                    (line.vendor_name.clone(), waiting)
                })
                .collect::<Vec<_>>()
        });
        (items, holds, ordered)
    })
    .await;
    let Ok((items, holds, ordered)) = read else {
        return Vec::new();
    };
    let t = &state.inner.i18n;
    let fact = |label: &str, value: String| BasketFact {
        label: t.get(label),
        value,
    };
    let mut facts = Vec::new();
    facts.extend(items.map(|count| fact("order-line-held-items", count.to_string())));
    facts.extend(holds.map(|count| fact("order-line-held-holds", count.to_string())));
    facts.extend(ordered.map(|lines| fact("order-line-held-ordered", on_order(t, &lines))));
    facts
}

/// The copies still to come, line by line: "2 (Livraria Fictícia), 1 (Outra)".
fn on_order(t: &I18n, lines: &[(String, u16)]) -> String {
    if lines.is_empty() {
        return t.get("order-line-held-none");
    }
    lines
        .iter()
        .map(|(vendor, copies)| format!("{copies} ({vendor})"))
        .collect::<Vec<_>>()
        .join(", ")
}
