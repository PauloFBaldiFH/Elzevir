// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff list of serial subscriptions: the search, the branch, the vendor and the state
//! (docs/specs/serials/subscriptions.md, items 20 and 22; docs/specs/acquisitions/vendors.md,
//! item 12).

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::serial_issues::SerialIssues;
use elzevir_app::serials::{Frequency, FrequencyId, Pattern, PatternId, SerialSettings};
use elzevir_app::staff::Permission;
use elzevir_app::subscription_search::{
    MAX_WORDS_CHARS, SubscriptionIndex, SubscriptionQuery, SubscriptionState,
};
use elzevir_app::subscriptions::{
    ExpectedIssueRow, SubscriptionDraft, SubscriptionLanguage, SubscriptionLine, Subscriptions,
};
use elzevir_app::vendors::{VendorId, VendorLine};
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{
    ContentChoice, I18n, StaffSubscriptions, SubscriptionLink, SubscriptionRow,
};
use jiff::civil::Date;
use serde::Deserialize;

use super::frequencies::frequency_name;
use super::patterns::{FluentCalendar, shown_pattern, today};
use crate::patrons::shown;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The list's address.
pub(crate) const LIST: &str = "/equipe/periodicos/assinaturas";

/// Rows a page shows (item 22.2).
const PAGE_ROWS: usize = 50;

/// The highest page the address may ask for, so the offset stays small.
const MAX_PAGE: usize = 10_000;

/// The ports the subscription pages read.
pub(super) struct Ports {
    pub(super) subscriptions: Arc<dyn Subscriptions>,
    pub(super) index: Arc<dyn SubscriptionIndex>,
    pub(super) settings: Arc<dyn SerialSettings>,
    pub(super) issues: Arc<dyn SerialIssues>,
}

/// Whether the staff member may see the subscriptions: any of the three permissions
/// (item 22.1), renewing them or checking their expiry (renewal-and-expiry.md, item 14),
/// receiving their issues (receiving.md, item 26), or keeping their routing lists
/// (routing-lists.md, item 6).
pub(crate) fn sees_subscriptions(state: &AppState, session: &ActiveSession) -> bool {
    state.subscriptions.is_some()
        && [
            Permission::CreateSubscriptions,
            Permission::EditSubscriptions,
            Permission::DeleteSubscriptions,
            Permission::RenewSubscriptions,
            Permission::CheckExpiry,
            Permission::ReceiveIssues,
            Permission::RoutingLists,
        ]
        .into_iter()
        .any(|permission| session.identity.can(permission))
}

/// The signed-in staff member who may see the subscriptions, with the ports, or the
/// answer that ends the request.
pub(super) fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Ports), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(ports) = ports(state) else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !sees_subscriptions(state, &session) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    Ok((session, ports))
}

/// The ports the subscriptions' pages read, when the server has them.
pub(super) fn ports(state: &AppState) -> Option<Ports> {
    Some(Ports {
        subscriptions: state.subscriptions.clone()?,
        index: state.subscription_index.clone()?,
        settings: state.serials.clone()?,
        issues: state.serial_issues.clone()?,
    })
}

/// Query string of the list.
#[derive(Deserialize)]
pub(crate) struct ListParams {
    busca: Option<String>,
    biblioteca: Option<String>,
    fornecedor: Option<String>,
    situacao: Option<String>,
    pagina: Option<String>,
    /// What the last change did: `apagada` after a delete.
    feito: Option<String>,
}

/// The `feito` value after a subscription is deleted.
pub(super) const DELETED: &str = "apagada";

/// What the address asks for (item 22.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Filters {
    search: String,
    branch: Option<BranchId>,
    vendor: Option<VendorId>,
    /// `None` shows every state.
    state: Option<SubscriptionState>,
    /// From 1.
    page: usize,
}

/// The state tab named `all`.
const ALL_STATES: &str = "all";

impl Filters {
    pub(super) fn read(params: &ListParams) -> Self {
        let search: String = params
            .busca
            .as_deref()
            .unwrap_or_default()
            .trim()
            .chars()
            .take(MAX_WORDS_CHARS)
            .collect();
        let state = match params.situacao.as_deref() {
            Some(ALL_STATES) => None,
            Some(name) => SubscriptionState::from_name(name).or(Some(SubscriptionState::Open)),
            None => Some(SubscriptionState::Open),
        };
        Self {
            search: search.trim().to_owned(),
            branch: params
                .biblioteca
                .as_deref()
                .and_then(|branch| branch.trim().parse().ok())
                .map(BranchId),
            vendor: params
                .fornecedor
                .as_deref()
                .and_then(|vendor| vendor.trim().parse().ok())
                .map(VendorId),
            state,
            page: params
                .pagina
                .as_deref()
                .and_then(|page| page.trim().parse().ok())
                .unwrap_or(1)
                .clamp(1, MAX_PAGE),
        }
    }

    /// The search these filters ask for on `today`.
    pub(super) fn asked(&self, today: Date) -> SubscriptionQuery<'_> {
        SubscriptionQuery {
            words: &self.search,
            branch: self.branch,
            vendor: self.vendor,
            state: self.state,
            ending: None,
            today,
        }
    }

    fn state_name(state: Option<SubscriptionState>) -> &'static str {
        state.map_or(ALL_STATES, SubscriptionState::name)
    }

    /// The list's address with these filters, on `state` and `page`.
    fn url(&self, state: Option<SubscriptionState>, page: usize) -> String {
        let mut pairs: Vec<(&str, String)> = vec![("situacao", Self::state_name(state).to_owned())];
        if let Some(branch) = self.branch {
            pairs.push(("biblioteca", branch.0.to_string()));
        }
        if let Some(vendor) = self.vendor {
            pairs.push(("fornecedor", vendor.0.to_string()));
        }
        if !self.search.is_empty() {
            pairs.push(("busca", self.search.clone()));
        }
        if page > 1 {
            pairs.push(("pagina", page.to_string()));
        }
        // Encoding pairs of strings cannot fail.
        format!(
            "{LIST}?{}",
            serde_urlencoded::to_string(pairs).unwrap_or_default()
        )
    }
}

/// The texts of a subscription's language, for its numbers' names (item 22.3); the
/// library's when it has none or the pack cannot load.
pub(super) fn texts_of(library: &I18n, language: Option<SubscriptionLanguage>) -> &I18n {
    static ENGLISH: OnceLock<Option<I18n>> = OnceLock::new();
    static PORTUGUESE: OnceLock<Option<I18n>> = OnceLock::new();
    let Some(language) = language else {
        return library;
    };
    if library.lang() == language.tag() {
        return library;
    }
    let pack = match language {
        SubscriptionLanguage::English => ENGLISH.get_or_init(|| I18n::english().ok()),
        SubscriptionLanguage::Portuguese => PORTUGUESE.get_or_init(|| I18n::portuguese().ok()),
    };
    pack.as_ref().unwrap_or(library)
}

/// What a row needs besides the subscription: the names of branches, frequencies and
/// patterns, and today.
struct RowContext<'a> {
    t: &'a I18n,
    branches: &'a HashMap<BranchId, String>,
    frequencies: &'a HashMap<FrequencyId, Frequency>,
    patterns: &'a HashMap<PatternId, Pattern>,
    today: Date,
}

pub(super) fn state_chip(state: SubscriptionState) -> &'static str {
    match state {
        SubscriptionState::Open => "status-published",
        SubscriptionState::Expired => "status-expired",
        SubscriptionState::Closed => "status-draft",
    }
}

/// The expected issue's number, drawn with `pattern` in the subscription's language, and
/// its date (item 22.3).
pub(super) fn expected_issue(
    t: &I18n,
    pattern: Option<&Pattern>,
    draft: &SubscriptionDraft,
    issue: ExpectedIssueRow,
) -> (String, String) {
    let on = issue.planned.unwrap_or(draft.terms.first_issue);
    let day = issue
        .planned
        .map_or_else(|| t.get("subscriptions-no-date"), |day| shown(t, day));
    (number_of(t, pattern, draft.language, issue.values, on), day)
}

/// The number `values` give on `on`, drawn with `pattern` in the subscription's language;
/// empty when the pattern is gone.
pub(super) fn number_of(
    t: &I18n,
    pattern: Option<&Pattern>,
    language: Option<SubscriptionLanguage>,
    values: [i64; 3],
    on: Date,
) -> String {
    let names = texts_of(t, language);
    pattern.map_or_else(String::new, |pattern| {
        shown_pattern(names, pattern).render(values, on, &FluentCalendar(names))
    })
}

fn row(context: &RowContext<'_>, line: SubscriptionLine) -> SubscriptionRow {
    let t = context.t;
    let subscription = &line.subscription;
    let draft = &subscription.draft;
    let state = SubscriptionState::of(subscription.closed, subscription.end_date, context.today);
    let expected = subscription.expected.map(|issue| {
        let pattern = context.patterns.get(&draft.pattern);
        expected_issue(t, pattern, draft, issue)
    });
    SubscriptionRow {
        url: format!("{LIST}/{}", subscription.id.0),
        title: line.title,
        issn: line.issns.join(", "),
        branch: context
            .branches
            .get(&draft.branch)
            .cloned()
            .unwrap_or_default(),
        call_number: draft.terms.call_number.clone(),
        frequency: context
            .frequencies
            .get(&draft.frequency)
            .map(|frequency| frequency_name(t, frequency))
            .unwrap_or_default(),
        expected,
        end_date: subscription.end_date.map(|day| shown(t, day)),
        state: t.get(&format!("subscriptions-state-{}", state.name())),
        state_class: state_chip(state),
    }
}

/// What the page reads: the page of subscriptions, its total, and the names.
struct Read {
    total: usize,
    lines: Vec<SubscriptionLine>,
    branches: Vec<(BranchId, String)>,
    frequencies: Vec<Frequency>,
    patterns: Vec<Pattern>,
    vendors: Vec<VendorLine>,
}

async fn read(state: &AppState, ports: Ports, filters: Filters, today: Date) -> Option<Read> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let vendor_port = state.vendors.clone();
    let read = tokio::task::spawn_blocking(move || {
        let asked = filters.asked(today);
        let offset = filters.page.saturating_sub(1).saturating_mul(PAGE_ROWS);
        let found = ports.index.search(&asked, offset, PAGE_ROWS).ok()?;
        let lines = ports.subscriptions.lines(&found.subscriptions).ok()?;
        let codes = catalog.codes().ok()?;
        Some(Read {
            total: found.total,
            lines,
            branches: codes
                .branches
                .into_iter()
                .map(|branch| (branch.id, branch.name))
                .collect(),
            frequencies: ports.settings.frequencies().ok()?,
            patterns: ports.settings.patterns().ok()?,
            // A server without the vendor registry has no vendor filter.
            vendors: match vendor_port {
                Some(port) => port.vendors().ok()?,
                None => Vec::new(),
            },
        })
    });
    read.await.ok().flatten()
}

/// `GET /equipe/periodicos/assinaturas` (items 20 and 22).
pub(crate) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ListParams>,
) -> Response {
    let (session, ports) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let filters = Filters::read(&params);
    let today = today(&state);
    let Some(found) = read(&state, ports, filters.clone(), today).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let names: HashMap<BranchId, String> = found.branches.iter().cloned().collect();
    let frequencies = found
        .frequencies
        .into_iter()
        .map(|frequency| (frequency.id, frequency))
        .collect();
    let patterns = found
        .patterns
        .into_iter()
        .map(|pattern| (pattern.id, pattern))
        .collect();
    let context = RowContext {
        t,
        branches: &names,
        frequencies: &frequencies,
        patterns: &patterns,
        today,
    };
    let tabs = SubscriptionState::ALL
        .into_iter()
        .map(Some)
        .chain([None])
        .map(|state| SubscriptionLink {
            label: t.get(&format!("subscriptions-tab-{}", Filters::state_name(state))),
            url: filters.url(state, 1),
            current: state == filters.state,
        })
        .collect();
    let shown_to = filters.page.saturating_mul(PAGE_ROWS);
    let address = filters.url(filters.state, 1);
    let query = address
        .split_once('?')
        .map(|(_, query)| query)
        .unwrap_or_default();
    let (change_url, batches_url) = super::batches::links(&state, &session, query);
    render(&StaffSubscriptions {
        t,
        change_url: change_url.filter(|_| found.total > 0),
        batches_url,
        notice: (params.feito.as_deref() == Some(DELETED)).then(|| t.get("subscription-deleted")),
        new_url: session
            .identity
            .can(Permission::CreateSubscriptions)
            .then(|| format!("{LIST}/nova")),
        tabs,
        state: filters.state.map_or("", SubscriptionState::name),
        search: filters.search.clone(),
        branches: found
            .branches
            .into_iter()
            .map(|(id, name)| ContentChoice {
                value: id.0.to_string(),
                label: name,
                selected: filters.branch == Some(id),
            })
            .collect(),
        vendors: vendor_choices(t, &found.vendors, filters.vendor),
        clear_url: Filters {
            search: String::new(),
            ..filters.clone()
        }
        .url(filters.state, 1),
        rows: found
            .lines
            .into_iter()
            .map(|line| row(&context, line))
            .collect(),
        total: t.get_numbers(
            "subscriptions-total",
            &[("count", u64::try_from(found.total).unwrap_or(u64::MAX))],
        ),
        previous: (filters.page > 1).then(|| filters.url(filters.state, filters.page - 1)),
        next: (found.total > shown_to).then(|| filters.url(filters.state, filters.page + 1)),
    })
}

/// The vendors of the filter, inactive ones marked, the chosen one selected (vendors.md,
/// item 12).
fn vendor_choices(
    t: &I18n,
    vendors: &[VendorLine],
    chosen: Option<VendorId>,
) -> Vec<ContentChoice> {
    vendors
        .iter()
        .map(|vendor| ContentChoice {
            value: vendor.id.0.to_string(),
            label: if vendor.active {
                vendor.name.clone()
            } else {
                t.get_texts(
                    "subscription-page-vendor-inactive",
                    &[("name", &vendor.name)],
                )
            },
            selected: chosen == Some(vendor.id),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params(pairs: &[(&str, &str)]) -> ListParams {
        let get = |name: &str| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_owned())
        };
        ListParams {
            busca: get("busca"),
            biblioteca: get("biblioteca"),
            fornecedor: get("fornecedor"),
            situacao: get("situacao"),
            pagina: get("pagina"),
            feito: None,
        }
    }

    #[test]
    fn the_address_opens_on_the_open_subscriptions_and_reads_its_filters() {
        let plain = Filters::read(&params(&[]));
        assert_eq!(plain.state, Some(SubscriptionState::Open));
        assert_eq!(plain.page, 1);
        assert_eq!(
            plain.url(plain.state, 1),
            "/equipe/periodicos/assinaturas?situacao=open"
        );
        let asked = Filters::read(&params(&[
            ("busca", "  revista & ciência "),
            ("biblioteca", "2"),
            ("situacao", "all"),
            ("pagina", "3"),
        ]));
        assert_eq!(asked.search, "revista & ciência");
        assert_eq!(asked.branch, Some(BranchId(2)));
        assert_eq!(asked.state, None);
        assert_eq!(
            asked.url(Some(SubscriptionState::Expired), 2),
            "/equipe/periodicos/assinaturas?situacao=expired&biblioteca=2&busca=revista+%26+ci%C3%AAncia&pagina=2"
        );
        let odd = Filters::read(&params(&[
            ("situacao", "late"),
            ("pagina", "0"),
            ("biblioteca", "x"),
        ]));
        assert_eq!(odd.state, Some(SubscriptionState::Open));
        assert_eq!(odd.page, 1);
        assert_eq!(odd.branch, None);
        let far = Filters::read(&params(&[("pagina", "99999999999")]));
        assert_eq!(far.page, MAX_PAGE);
        let long = "a".repeat(300);
        assert_eq!(
            Filters::read(&params(&[("busca", &long)])).search.len(),
            MAX_WORDS_CHARS
        );
    }
}
