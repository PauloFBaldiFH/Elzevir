// SPDX-License-Identifier: GPL-3.0-or-later
//! The shapes of the registry of staff screens (interface §22, item 5). The registry itself
//! is data, `data/elzevir/staff-screens.json`, which `cargo xtask codegen` writes into
//! `generated/staff_screens.rs` and `cargo xtask check-entries` compares with the router.

use crate::AppState;
use crate::session::ActiveSession;

/// Who may use a screen or an entry, judged on the server for the header and again for the
/// dispatch.
pub(crate) type Allowed = fn(&AppState, &ActiveSession) -> bool;

/// One staff screen of the registry.
pub(crate) struct Screen {
    /// The router's address, with `{…}` for a parameter.
    pub(crate) route: &'static str,
    /// The Fluent key of the screen's name.
    pub(crate) name_key: &'static str,
    /// Its home hub (§22 item 18), or `home`.
    pub(crate) hub: &'static str,
    /// What it is, which decides the section of the hub page that lists it (§22 item 19).
    pub(crate) kind: &'static str,
    /// The screen that sends it what it needs (a selection, a kind), for a screen that
    /// answers nothing useful alone; the hub page lists that screen instead (§22 item 19).
    pub(crate) from: Option<&'static str>,
    /// Search words beside its name, in both languages, lower case, for "Go to" and the
    /// system map (§22 item 18).
    pub(crate) words: &'static [&'static str],
    /// The access test the screen applies.
    pub(crate) allowed: Allowed,
}

/// One hub of §22 item 18 and the address of its page (item 19).
pub(crate) struct HubEntry {
    pub(crate) key: &'static str,
    pub(crate) route: &'static str,
    pub(crate) name_key: &'static str,
    pub(crate) tone: &'static str,
    /// The search scope the bar starts with on its screens (§22 item 7).
    pub(crate) scope: Option<&'static str>,
}

/// One search scope: what the operator types and the screen that answers.
pub(crate) struct ScopeEntry {
    /// The value of `escopo`.
    pub(crate) key: &'static str,
    pub(crate) label_key: &'static str,
    pub(crate) hint_key: &'static str,
    pub(crate) icon: &'static str,
    pub(crate) tone: &'static str,
    /// Letter used with Alt (§22 item 6); `None` for "Go to", whose `Alt+M` waits for the
    /// browser and screen reader check (§22 item 18).
    pub(crate) shortcut: Option<char>,
    /// Path of the screen that answers and the query parameter it reads.
    pub(crate) target: (&'static str, &'static str),
    /// Whether it acts on an Item instead of searching (the draft's "operations").
    pub(crate) operation: bool,
    /// The only hub on whose screens the bar offers it (§22 item 7).
    pub(crate) only_in: Option<&'static str>,
    pub(crate) allowed: Allowed,
}

/// One link of the header, the drawer or the home: a module, a tool or a "New" entry.
pub(crate) struct LinkEntry {
    pub(crate) label_key: &'static str,
    pub(crate) icon: &'static str,
    pub(crate) tone: &'static str,
    /// Where it goes: a list entry always has a screen (§22 item 13).
    pub(crate) href: &'static str,
    /// The hub whose work it is; the "New" menu puts the current hub's entries first
    /// (§22 item 4).
    pub(crate) hub: &'static str,
    pub(crate) allowed: Allowed,
}

/// One key of the header itself, for the keyboard help (§22 item 6).
pub(crate) struct KeyEntry {
    /// The keys as the help writes them: `/`, `?` or `Alt+` and a letter.
    pub(crate) keys: &'static str,
    pub(crate) label_key: &'static str,
    pub(crate) allowed: Allowed,
}

/// One key of a single screen, for that screen's keyboard help (§13, §22 item 6).
pub(crate) struct ScreenKeyEntry {
    /// The screen's route, as the registry declares it.
    pub(crate) screen: &'static str,
    /// The keys as the help writes them, such as `G, then A H W I X`.
    pub(crate) keys: &'static str,
    pub(crate) label_key: &'static str,
    pub(crate) allowed: Allowed,
}

/// A count of pending work that a domain's reading port gives (§22 item 19; doc 05,
/// section 6, rule 1). Each is the size of one work list, as that list opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Count {
    /// Circulation: rows of the list of holds to pull.
    HoldsToPull,
    /// Circulation: loans overdue at the active branch.
    OverdueLoans,
    /// Circulation: holds waiting for pickup.
    WaitingHolds,
    /// Circulation: Items on the hold shelf whose hold ended by itself, to collect.
    LeftOnHoldShelf,
    /// Circulation: notices to print.
    NoticesToPrint,
    /// Circulation: patrons' notes on loans nobody has seen.
    LoanNotes,
    /// Circulation: Items patrons say they returned, to be looked for at the active branch.
    ClaimedItems,
    /// Circulation: lines of the offline desks that wait for a person.
    OfflineLines,
    /// Circulation: counts of the cash registers that wait for a reason.
    CashCounts,
    /// Circulation: periods of courses that end within the days the library chose.
    PeriodsEnding,
    /// Circulation: Items of the active branch a course that ended left out of their place.
    ItemsToPutBack,
    /// Patrons: registrations made on the OPAC that wait for the staff.
    SelfRegistrations,
    /// Patrons: requests to change details.
    DetailRequests,
    /// Patrons: requests to erase data.
    ErasureRequests,
    /// Patrons: requests for the statement that a patron owes nothing.
    DischargeRequests,
    /// Patrons: enrolments of the active branch about to end.
    EnrolmentsEnding,
    /// Patrons: those of the active branch over the ages of a category that has a next one.
    GrownPatrons,
    /// Acquisitions: purchase suggestions waiting on the pending tab.
    PendingSuggestions,
    /// Acquisitions: late order lines.
    LateOrderLines,
    /// Acquisitions: funds of active budgets near their limit or past it.
    FundsNearLimit,
    /// Acquisitions: baskets still open after 30 days.
    BasketsLeftOpen,
    /// Acquisitions: order lines whose price is uncertain.
    UncertainPrices,
    /// Acquisitions: invoices still open; the line opens the list with only them.
    OpenInvoices,
    /// Serials: open subscriptions ending in the next 30 days or already past; the line
    /// opens the worklist with that period filled in.
    ExpiringSubscriptions,
    /// Groups of authorities with the same identifier (`authority_duplicates`).
    SharedIdentifiers,
    /// Authorities: headings the Works use that no authority record names.
    UnrecordedHeadings,
    /// Headings that repeat a form of one authority record and wait to be linked to it.
    HeadingsToLink,
    /// Authorities: agents and subjects no Work uses.
    UnusedAuthorities,
    /// Catalog: records that miss something the library expects.
    IncompleteRecords,
    /// Catalog: titles received on an order that wait for cataloging.
    TitlesToCatalog,
    /// Catalog: mistakes the public reported that wait.
    RecordReports,
    /// Portal: problems the public reported in the pages that wait.
    PageProblems,
    /// Catalog: minimal records of the desk that wait for a review.
    DeskRecords,
    /// Catalog: deletions past the period the bin keeps them; the line opens the bin with
    /// only them.
    PastBin,
    /// The tasks of the server that need attention (docs/specs/operations/tasks.md, item 19).
    LateTasks,
    /// The parts of the system that need attention (docs/specs/operations/system-health.md,
    /// item 18).
    HealthTroubles,
    /// Catalog: groups of records that share a number.
    DuplicateRecords,
    /// Catalog: every operator's staged import batches.
    StagedBatches,
    /// Authorities: the operator's own authority import batches.
    AuthorityImports,
    /// Patrons: the operator's own patron import batches.
    PatronImports,
}

/// One line of a hub page's "Pending" section: the work list it opens, with its count. The
/// line takes the hub and the access test of its list, so it shows only where the list
/// itself would open.
pub(crate) struct PendingEntry {
    /// The work list's route.
    pub(crate) route: &'static str,
    /// The Fluent key of the line, which takes `$count`.
    pub(crate) text_key: &'static str,
    /// The list's hub.
    pub(crate) hub: &'static str,
    /// Which count the line shows.
    pub(crate) count: Count,
    /// The list's access test.
    pub(crate) allowed: Allowed,
}

/// Whether the registry marks the staff route at `path` as one whose answers may show a
/// patron's name, card number or ID number (docs/specs/circulation/lgpd.md, item 28). The
/// route must match the whole path, a `{…}` segment standing for any one segment.
pub(crate) fn shows_patron_data(path: &str) -> bool {
    crate::generated::staff_screens::PATRON_DATA_ROUTES
        .iter()
        .any(|route| matches_route(route, path))
}

/// Whether `path` is the route `route`, segment by segment.
fn matches_route(route: &str, path: &str) -> bool {
    let mut segments = path.split('/');
    route.split('/').all(|expected| {
        segments.next().is_some_and(|segment| {
            segment == expected || (expected.starts_with('{') && !segment.is_empty())
        })
    }) && segments.next().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_marked_route_matches_its_own_paths_only() {
        assert!(shows_patron_data("/equipe/leitores/7"));
        assert!(shows_patron_data("/equipe/leitores/7/recibo"));
        assert!(shows_patron_data("/equipe/aquisicao/sugestoes"));
        assert!(!shows_patron_data("/equipe/leitores/7/nothing-here"));
        assert!(!shows_patron_data("/equipe/leitores//recibo"));
        assert!(!shows_patron_data("/equipe/acervo"));
    }
}
