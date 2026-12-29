// SPDX-License-Identifier: GPL-3.0-or-later
//! Hub pages (interface §22 item 19; evolution roadmap item W1-5b): one page per hub of
//! item 18, drawn from the registry of staff screens, so a screen appears on its hub's page
//! by being declared and never by someone remembering to add a link.

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::assistant::guide::{DeskCount, DeskCounts, Place};
use elzevir_app::import::independent::Class;
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{HubLink, HubSection, StaffHub};
use futures_util::future::join_all;

use crate::generated::staff_screens::{HUBS, PENDING, SCOPES, SCREENS};
use crate::purchase_pendings::{self, List};
use crate::screens::{Count, HubEntry, PendingEntry, Screen};
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The address of every hub page but Administration's, which keeps `/equipe/admin`.
pub(crate) const PATH: &str = "/equipe/modulo/{hub}";

/// The hub whose page is Administration's.
const ADMINISTRATION: &str = "administration";

/// The sections of a hub page, in their order: the kinds each lists and its heading.
const SECTIONS: [(&[&str], &str); 5] = [
    (&["operation"], "hub-do-now"),
    (&["worklist"], "hub-lists"),
    (&["record"], "hub-records"),
    (&["print"], "hub-print"),
    (&["register", "policy"], "hub-records-and-policy"),
];

/// The heading of the "Pending" section, which comes after "Do now".
const PENDING_HEADING: &str = "hub-pending";

/// The heading of the "Recent" section, which comes after "Pending".
const RECENT_HEADING: &str = "hub-recent";

/// The heading of the section that ends with the link to Administration.
const RECORDS_AND_POLICY: &str = "hub-records-and-policy";

/// Whether the operator may use at least one screen of `hub` besides its page (§22 item 18,
/// "Permission").
pub(crate) fn opens(hub: &str, state: &AppState, session: &ActiveSession) -> bool {
    SCREENS
        .iter()
        .any(|screen| screen.hub == hub && screen.kind != "hub" && (screen.allowed)(state, session))
}

/// The access tests of the hub pages, one per hub, as the registry names them.
macro_rules! openers {
    ($($name:ident => $hub:literal),* $(,)?) => {
        $(
            #[doc = concat!("Whether the ", $hub, " hub's page answers this operator.")]
            pub(crate) fn $name(state: &AppState, session: &ActiveSession) -> bool {
                opens($hub, state, session)
            }
        )*
    };
}

openers! {
    opens_circulation => "circulation",
    opens_patrons => "patrons",
    opens_catalog => "catalog",
    opens_authorities => "authorities",
    opens_repository => "repository",
    opens_serials => "serials",
    opens_acquisitions => "acquisitions",
    opens_reports => "reports",
    opens_portal => "portal",
}

/// `GET /equipe/modulo/{hub}`: the page of the hub whose address ends in `hub`.
pub(crate) async fn hub(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(slug): Path<String>,
) -> Response {
    let Some(entry) = HUBS
        .iter()
        .find(|entry| entry.key != ADMINISTRATION && entry.route.rsplit('/').next() == Some(&slug))
        .filter(|entry| state.modules.has_hub(entry.key))
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    page(&state, &headers, entry).await
}

/// `GET /equipe/admin`: Administration's page (§22 items 17 and 19).
pub(crate) async fn administration(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match HUBS.iter().find(|entry| entry.key == ADMINISTRATION) {
        Some(entry) => page(&state, &headers, entry).await,
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// The page of `hub` for the signed-in operator, or the refusal that names the permission.
async fn page(state: &AppState, headers: &HeaderMap, hub: &HubEntry) -> Response {
    let Some(session) = current_session(state, headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    if !opens(hub.key, state, &session) {
        return crate::refusal::lacking(&session, |session| opens(hub.key, state, session));
    }
    let administration = (hub.key != ADMINISTRATION && opens(ADMINISTRATION, state, &session))
        .then(|| HUBS.iter().find(|entry| entry.key == ADMINISTRATION))
        .flatten()
        .map(|entry| entry.route);
    let t = &state.inner.i18n;
    let mut sections = sections(hub.key, state, &session, administration.is_some());
    let pending = pending(hub.key, state, &session).await;
    let recent = crate::hub_recent::lines(hub.key, state, &session).await;
    // "Pending" then "Recent" come after "Do now", each only with a line.
    let mut after = usize::from(
        sections
            .first()
            .is_some_and(|section| section.heading_key == SECTIONS[0].1),
    );
    for (heading_key, links) in [(PENDING_HEADING, pending), (RECENT_HEADING, recent)] {
        if !links.is_empty() {
            sections.insert(after, HubSection { heading_key, links });
            after += 1;
        }
    }
    render(&StaffHub {
        t,
        name_key: hub.name_key,
        tone: hub.tone,
        sections,
        administration,
        others: HUBS
            .iter()
            .filter(|other| other.key != hub.key && opens(other.key, state, &session))
            .map(|other| HubLink {
                href: Some(other.route.to_owned()),
                text: t.get(other.name_key),
                keys: None,
            })
            .collect(),
    })
}

/// The sections of `hub`'s page with a screen for this operator; "Records and policy" also
/// when it has only the link to Administration.
fn sections(
    hub: &str,
    state: &AppState,
    session: &ActiveSession,
    administration: bool,
) -> Vec<HubSection> {
    SECTIONS
        .iter()
        .map(|(kinds, heading_key)| HubSection {
            heading_key,
            links: SCREENS
                .iter()
                .filter(|screen| {
                    screen.hub == hub
                        && kinds.contains(&screen.kind)
                        && !screen.route.contains('{')
                        && screen.from.is_none()
                        && (screen.allowed)(state, session)
                })
                .map(|screen| HubLink {
                    href: Some(screen.route.to_owned()),
                    text: state.inner.i18n.get(screen.name_key),
                    keys: scope_keys(screen, state, session),
                })
                .collect(),
        })
        .filter(|section| {
            !section.links.is_empty()
                || (administration && section.heading_key == RECORDS_AND_POLICY)
        })
        .collect()
}

/// The counts of Circulation and Patrons, which their reading ports give together, read
/// once for the page.
#[derive(Default)]
struct Counts {
    circulation: Option<elzevir_app::pending::CirculationWork>,
    patrons: Option<elzevir_app::pending::PatronsWork>,
    /// The session's active branch, where the circulation counts are read (§22 item 14).
    branch: Option<BranchId>,
}

impl Counts {
    /// Reads the ports `lines` need; a failed reading is no count.
    async fn read(
        lines: &[&PendingEntry],
        state: &AppState,
        actor: StaffId,
        branch: Option<BranchId>,
    ) -> Self {
        let Some(reader) = state.pending.clone() else {
            return Self::default();
        };
        let wants = |domain: &[Count]| lines.iter().any(|line| domain.contains(&line.count));
        let circulation = wants(&[
            Count::HoldsToPull,
            Count::OverdueLoans,
            Count::ClaimedItems,
            Count::LeftOnHoldShelf,
            Count::WaitingHolds,
            Count::NoticesToPrint,
        ]);
        let patrons = wants(&[
            Count::DetailRequests,
            Count::ErasureRequests,
            Count::DischargeRequests,
        ]);
        if !circulation && !patrons {
            return Self::default();
        }
        let now = jiff::Timestamp::now().to_zoned(state.inner.config.time_zone.clone());
        tokio::task::spawn_blocking(move || Self {
            circulation: circulation
                .then(|| reader.circulation_work(actor, &now, branch).ok())
                .flatten(),
            patrons: patrons.then(|| reader.patrons_work(actor).ok()).flatten(),
            branch,
        })
        .await
        .unwrap_or_default()
    }
}

/// Whether what `count` counts is this operator's: the list of the patrons' requests opens
/// to who answers any of its three kinds, and shows each its own.
fn answers(count: Count, state: &AppState, session: &ActiveSession) -> bool {
    match count {
        Count::DetailRequests
        | Count::EnrolmentsEnding
        | Count::GrownPatrons
        | Count::SelfRegistrations => crate::staff_bar::manages_patrons(state, session),
        Count::ErasureRequests => crate::patron_erasure::answers(state, session),
        Count::DischargeRequests => crate::discharge_requests::answers(state, session),
        _ => true,
    }
}

/// The size of `line`'s list as it opens, and the address that lists exactly what was
/// counted when it is not the list's own (§22 item 19). Each count is read through the
/// port of the domain that owns the list, the one the list itself reads.
async fn count(
    line: &PendingEntry,
    counts: &Counts,
    state: &AppState,
    session: &ActiveSession,
) -> Option<(u64, Option<String>)> {
    let own = |count: Option<u64>| count.map(|count| (count, None));
    // A list counted at the active branch opens at that branch, so it shows what was
    // counted.
    let at_branch = |count: Option<u64>| {
        count.map(|count| {
            let href = counts
                .branch
                .map(|branch| format!("{}?biblioteca={}", line.route, branch.0));
            (count, href)
        })
    };
    if !answers(line.count, state, session) {
        return None;
    }
    match line.count {
        Count::HoldsToPull => at_branch(counts.circulation.map(|work| work.holds_to_pull)),
        // These lists are always the active branch's, so their addresses name none.
        Count::OverdueLoans => own(counts.circulation.map(|work| work.overdue)),
        Count::ClaimedItems => own(counts.circulation.map(|work| work.claimed_items)),
        Count::WaitingHolds => at_branch(counts.circulation.map(|work| work.waiting_holds)),
        Count::LeftOnHoldShelf => at_branch(counts.circulation.map(|work| work.left_on_hold_shelf)),
        Count::LoanNotes => at_branch(counts.circulation.map(|work| work.loan_notes)),
        Count::NoticesToPrint => own(counts.circulation.map(|work| work.notices_to_print)),
        Count::CashCounts => at_branch(crate::cash::opening_count(state, counts.branch).await),
        Count::PeriodsEnding => own(crate::courses::ending_count(state).await),
        Count::ItemsToPutBack => {
            at_branch(crate::courses::to_put_back_count(state, counts.branch).await)
        }
        Count::OfflineLines => at_branch(crate::offline::opening_count(state, counts.branch).await),
        Count::DetailRequests => own(counts.patrons.map(|work| work.detail_requests)),
        Count::SelfRegistrations => {
            own(crate::waiting_registrations::opening_count(state, session).await)
        }
        Count::ErasureRequests => own(counts.patrons.map(|work| work.erasure_requests)),
        Count::DischargeRequests => own(counts.patrons.map(|work| work.discharge_requests)),
        // The list is always the active branch's, so its address names none.
        Count::EnrolmentsEnding => {
            own(crate::enrolments_ending::opening_count(state, session).await)
        }
        Count::GrownPatrons => own(crate::outside_ages::opening_count(state, session).await),
        Count::PendingSuggestions => {
            own(crate::suggestion_worklist::opening_count(state, session.identity.id).await)
        }
        Count::LateOrderLines => own(crate::late_orders::opening_count(state).await),
        Count::FundsNearLimit => {
            purchase_pendings::opening_count(state, session, List::Funds).await
        }
        Count::BasketsLeftOpen => {
            purchase_pendings::opening_count(state, session, List::Baskets).await
        }
        Count::UncertainPrices => {
            purchase_pendings::opening_count(state, session, List::Prices).await
        }
        Count::OpenInvoices => crate::invoices::open_count(state).await,
        Count::ExpiringSubscriptions => crate::serials::expiry::expiring(state)
            .await
            .map(|(count, href)| (count, Some(href))),
        Count::UnrecordedHeadings => own(crate::authority_unrecorded::opening_count(state).await),
        Count::HeadingsToLink => own(crate::authority_linking::opening_count(state).await),
        Count::UnusedAuthorities => own(crate::authority_unused::opening_count(state).await),
        // The staff search opens with the filter on, so it lists exactly the records counted
        // (docs/specs/catalog/quality-rules.md, item 23).
        Count::IncompleteRecords => crate::titles_to_catalog::incomplete_count(state, session)
            .await
            .map(|count| (count, Some(crate::incomplete::any_url()))),
        Count::TitlesToCatalog => own(crate::titles_to_catalog::opening_count(state).await),
        Count::DeskRecords => own(crate::desk_records::opening_count(state).await),
        Count::RecordReports => own(crate::record_reports::opening_count(state).await),
        Count::PageProblems => own(crate::page_problems::opening_count(state).await),
        Count::SharedIdentifiers => crate::authority_duplicates::identifier_count(state)
            .await
            .map(|(count, href)| (count, Some(href))),
        Count::PastBin => crate::bin_period::pending(state).await,
        Count::LateTasks => own(crate::tasks::late_count(state).await),
        Count::HealthTroubles => own(crate::system_health::troubled_count(state).await),
        Count::DuplicateRecords => own(crate::record_duplicates::opening_count(state).await),
        Count::StagedBatches => own(crate::importing::library_count(state, session).await),
        Count::AuthorityImports => {
            own(crate::importing::class_count(state, session, Class::Authorities).await)
        }
        Count::PatronImports => {
            own(crate::importing::class_count(state, session, Class::Patrons).await)
        }
    }
}

/// The "Pending" lines of `hub` for this operator: a line for each work list of the hub
/// that the operator may open and that has work. A count that could not be read leaves its
/// line out, and the page opens without it (§22 item 19).
async fn pending(hub: &str, state: &AppState, session: &ActiveSession) -> Vec<HubLink> {
    let lines: Vec<&PendingEntry> = PENDING
        .iter()
        .filter(|line| line.hub == hub && (line.allowed)(state, session))
        .collect();
    let branch = crate::active_branch::active(state, session).await;
    let counts = Counts::read(&lines, state, session.identity.id, branch).await;
    let t = &state.inner.i18n;
    // Together, so the page waits for the slowest count and not for their sum.
    let found = join_all(
        lines
            .iter()
            .map(|line| count(line, &counts, state, session)),
    )
    .await;
    lines
        .iter()
        .zip(found)
        .filter_map(|(line, found)| {
            let (count, href) = found.filter(|(count, _)| *count > 0)?;
            Some(HubLink {
                href: Some(href.unwrap_or_else(|| line.route.to_owned())),
                text: t.get_numbers(line.text_key, &[("count", count)]),
                keys: None,
            })
        })
        .collect()
}

/// The hubs whose work lists are the desk's, for the assistant's counters.
const DESK: [&str; 2] = ["circulation", "patrons"];

/// The desk's work lists this operator may open, each with its size, zero too
/// (docs/specs/interface/assistant.md, section 5.8).
pub(crate) async fn desk_counts(state: &AppState, session: &ActiveSession) -> DeskCounts {
    let t = &state.inner.i18n;
    // A library that takes no registration has no such list.
    let registers = crate::patron_registration::waiting_category(state)
        .await
        .is_some();
    let desk = || {
        PENDING.iter().filter(|line| {
            DESK.contains(&line.hub)
                && (registers || !matches!(line.count, Count::SelfRegistrations))
        })
    };
    let lines: Vec<&PendingEntry> = desk()
        .filter(|line| (line.allowed)(state, session) && answers(line.count, state, session))
        .collect();
    if lines.is_empty() {
        let needs = crate::refusal::opened_by(session, |session| {
            desk().any(|line| (line.allowed)(state, session))
        });
        return DeskCounts {
            needs: needs
                .into_iter()
                .map(|one| t.get(&format!("staff-permission-{}", one.as_str())))
                .collect(),
            ..DeskCounts::default()
        };
    }
    let branch = crate::active_branch::active(state, session).await;
    let counts = Counts::read(&lines, state, session.identity.id, branch).await;
    let named = crate::active_branch::branches(state, session)
        .await
        .into_iter()
        .find(|one| branch.is_some_and(|branch| one.id == branch.0))
        .map(|one| one.name);
    let mut work = DeskCounts {
        branch: named,
        ..DeskCounts::default()
    };
    for line in lines {
        let Some((count, href)) = count(line, &counts, state, session).await else {
            work.incomplete = true;
            continue;
        };
        let name = |key: Option<&str>| key.map(|key| t.get(key)).unwrap_or_default();
        let screen = SCREENS.iter().find(|screen| screen.route == line.route);
        let hub = HUBS.iter().find(|hub| hub.key == line.hub);
        work.counts.push(DeskCount {
            text: t.get_numbers(line.text_key, &[("count", count)]),
            count,
            list: Place {
                name: name(screen.map(|screen| screen.name_key)),
                area: name(hub.map(|hub| hub.name_key)),
                href: href.unwrap_or_else(|| line.route.to_owned()),
            },
        });
    }
    work
}

/// The letter of the bar's scope that leads to `screen`, for an operator who may use it.
pub(crate) fn scope_keys(
    screen: &Screen,
    state: &AppState,
    session: &ActiveSession,
) -> Option<String> {
    SCOPES
        .iter()
        .find(|scope| scope.target.0 == screen.route && (scope.allowed)(state, session))
        .and_then(|scope| scope.shortcut)
        .map(|letter| format!("Alt+{}", letter.to_ascii_uppercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_count_has_one_line_and_the_line_takes_its_lists_hub() {
        for count in [
            Count::HoldsToPull,
            Count::OverdueLoans,
            Count::WaitingHolds,
            Count::NoticesToPrint,
            Count::SelfRegistrations,
            Count::DetailRequests,
            Count::ErasureRequests,
            Count::DischargeRequests,
            Count::EnrolmentsEnding,
            Count::GrownPatrons,
            Count::PendingSuggestions,
            Count::LateOrderLines,
            Count::FundsNearLimit,
            Count::BasketsLeftOpen,
            Count::UncertainPrices,
            Count::OpenInvoices,
            Count::ExpiringSubscriptions,
            Count::SharedIdentifiers,
            Count::UnrecordedHeadings,
            Count::HeadingsToLink,
            Count::UnusedAuthorities,
            Count::IncompleteRecords,
            Count::TitlesToCatalog,
            Count::DeskRecords,
            Count::SharedIdentifiers,
            Count::PastBin,
            Count::LateTasks,
            Count::HealthTroubles,
            Count::DuplicateRecords,
            Count::StagedBatches,
            Count::AuthorityImports,
            Count::PatronImports,
        ] {
            let lines: Vec<&PendingEntry> =
                PENDING.iter().filter(|line| line.count == count).collect();
            assert_eq!(lines.len(), 1, "{count:?}");
            let screen = SCREENS
                .iter()
                .find(|screen| lines.first().is_some_and(|line| line.route == screen.route));
            assert!(
                screen
                    .is_some_and(|screen| lines.first().is_some_and(|line| line.hub == screen.hub)),
                "{count:?}"
            );
        }
    }
}
