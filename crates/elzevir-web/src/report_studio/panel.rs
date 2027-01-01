// SPDX-License-Identifier: GPL-3.0-or-later
//! The manager's page: what the reports the library follows come to, each opening its report
//! (docs/specs/operations/reports.md, "Manager's page").

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Instant;

use axum::extract::{Form, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::reports::compiler::{CompileError, Filled};
use elzevir_app::reports::definition::{Checked, Show};
use elzevir_app::reports::panel::{Followed, MAX_PINS, Offered, Pinned, Unfit, fits};
use elzevir_app::reports::run::{Asked, DEADLINE, ReportPage, RunError};
use elzevir_app::reports::studio::{LibraryChange, PreviewError};
use elzevir_app::reports::{ReportError, ReportReader};
use elzevir_app::staff::{Permission, StaffAccount, StaffId};
use elzevir_web_templates::{I18n, PanelCard, ReportPanel};
use jiff::civil::Time;
use serde::Deserialize;

use super::kept_numbers::Whose;
use super::lines::View;
use super::questions::{LIST, Runs, refusal};
use super::{access, run_access};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// Where the page is.
pub(super) const PANEL: &str = "/equipe/relatorios/painel";

#[derive(Deserialize)]
pub(super) struct Told {
    /// The report that was just pinned or taken off, for the page to say so.
    pinned: Option<i64>,
    #[serde(default)]
    removed: bool,
    /// Counts every number again, those kept included.
    #[serde(default)]
    again: bool,
}

#[derive(Deserialize)]
pub(super) struct Change {
    csrf: String,
    /// The report to pin and the revision offered, as `7.2`.
    pin: Option<String>,
    /// The report to take off.
    remove: Option<i64>,
}

/// A report of the page before it runs.
struct Report {
    name: String,
    definition: String,
    fit: Result<Checked, Unfit>,
    /// The number of a pinned one, and whether its last revision is the one pinned.
    pin: Option<(i64, bool)>,
}

/// What came of a report.
enum Came {
    /// With the time it was counted, when that was some minutes ago.
    To(Box<ReportPage>, Option<Time>),
    /// The time of the page was over before its turn.
    Late,
    Stopped(RunError),
    Unfit(Unfit),
}

/// Everything the page reads.
struct Read {
    ran: Vec<(Report, Came)>,
    pinned: Vec<Pinned>,
    offered: Vec<Offered>,
}

/// Whether the account chooses what the page shows, which is a choice of the institution.
fn chooses(account: &StaffAccount) -> bool {
    writes(account) && account.permissions.contains(&Permission::System)
}

/// Whether the account opens any report, and not only those of the institution.
fn writes(account: &StaffAccount) -> bool {
    account.permissions.contains(&Permission::ReportStudio)
}

const fn why(unfit: Unfit) -> &'static str {
    match unfit {
        Unfit::NotBlocks => "report-panel-not-blocks",
        Unfit::Asks => "report-panel-asks",
        Unfit::Personal => "report-panel-personal",
    }
}

pub(super) async fn page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(told): Query<Told>,
) -> Response {
    match run_access(&state, &headers).await {
        Ok(who) => show(&state, &who, &Outcome::Told(told)).await,
        Err(response) => *response,
    }
}

/// What the page says first.
enum Outcome {
    Told(Told),
    Refused(StatusCode, String),
}

async fn show(
    state: &AppState,
    (session, account): &(ActiveSession, StaffAccount),
    outcome: &Outcome,
) -> Response {
    let Some(reader) = state.reports.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let t = &state.inner.i18n;
    let slot = Arc::clone(&state.inner.report_slots).try_acquire_owned();
    let busy = slot.is_err();
    let (words, operator, chooses) = (state.clone(), account.id, chooses(account));
    let writes = writes(account);
    let permissions = account.permissions.clone();
    let again = matches!(outcome, Outcome::Told(Told { again: true, .. }));
    let read = tokio::task::spawn_blocking(move || {
        let runs = Turn {
            may_run: slot.is_ok(),
            again,
        };
        read(
            &words,
            reader.as_ref(),
            (operator, &permissions),
            chooses,
            runs,
        )
    })
    .await;
    let Ok(Ok(Read {
        ran,
        pinned,
        offered,
    })) = read
    else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let Shown {
        cards,
        unseen,
        branches,
        kept,
    } = shown(t, ran, writes, busy);
    let (status, said, refused) = match outcome {
        Outcome::Refused(status, why) => (*status, None, Some(why.clone())),
        Outcome::Told(told) => (StatusCode::OK, said(t, told, &pinned), None),
    };
    let page = ReportPanel {
        t,
        csrf: &session.csrf,
        opens: LIST,
        address: PANEL,
        again: kept.then(|| format!("{PANEL}?again=true")),
        cards,
        unseen,
        branches: branches.map(|names| match names.as_slice() {
            [] => t.get("report-panel-no-branches"),
            names => t.get_with("report-panel-branches", "branches", &names.join(", ")),
        }),
        chooses,
        writes,
        only_runs: t.get_with(
            "report-panel-only-runs",
            "permission",
            &t.get("staff-permission-report_studio"),
        ),
        most: t.get_numbers("report-panel-pin-hint", &[("most", u64::from(MAX_PINS))]),
        full: pinned.len() >= usize::from(MAX_PINS),
        offered: (offered.into_iter())
            .map(|one| {
                let again = pinned.iter().any(|pin| pin.report_id == one.report_id);
                let name = if again {
                    t.get_with("report-panel-again", "name", &one.name)
                } else {
                    one.name
                };
                (format!("{}.{}", one.report_id, one.revision), name)
            })
            .collect(),
        pinned: (pinned.into_iter())
            .map(|pin| (pin.report_id, pin.name))
            .collect(),
        said,
        refused,
    };
    let head = [(header::CACHE_CONTROL, "no-store")];
    (status, head, render(&page)).into_response()
}

/// The reports of the page in words.
struct Shown {
    cards: Vec<PanelCard>,
    /// What the account does not see, with why.
    unseen: Vec<(String, String)>,
    /// Which branches the numbers are of, when some are of branches.
    branches: Option<Vec<String>>,
    /// Whether a number was counted some minutes ago.
    kept: bool,
}

fn shown(t: &I18n, ran: Vec<(Report, Came)>, writes: bool, busy: bool) -> Shown {
    let mut cards = Vec::new();
    let mut unseen = Vec::new();
    let mut branches = None;
    let mut kept = false;
    for (report, came) in ran {
        let mut card = PanelCard {
            name: report.name,
            definition: writes.then_some(report.definition),
            runs_at: None,
            figures: Vec::new(),
            note: None,
            counted: None,
        };
        // The number of a revision of before is not the total of the report as it is now.
        let mut before = None;
        if let Some((id, last)) = report.pin
            && !writes
        {
            card.runs_at = Some(format!("/equipe/relatorios/estudio/{id}/rodar"));
            before = (!last).then(|| t.get("report-panel-before"));
        }
        match (came, report.fit) {
            (Came::To(mut page, counted), Ok(report)) => {
                branches = branches.or_else(|| page.branches.take());
                card.figures = figures(t, report, *page);
                card.note = before;
                kept |= counted.is_some();
                card.counted = counted.map(|at| {
                    t.get_with(
                        "report-panel-counted",
                        "time",
                        &crate::patrons::clock(t, at),
                    )
                });
            }
            (Came::Unfit(unfit), _) | (_, Err(unfit)) => {
                card.definition = None;
                card.runs_at = None;
                card.note = Some(t.get(why(unfit)));
            }
            (Came::Late, _) if busy => card.note = Some(t.get("studio-run-busy")),
            (Came::Late, _) => card.note = Some(t.get("report-panel-late")),
            (Came::Stopped(error), _) => {
                let (_, words) = refusal(t, &error);
                if matches!(
                    error,
                    RunError::Refused(CompileError::Closed { .. } | CompileError::Forbidden { .. })
                ) {
                    unseen.push((card.name, words));
                    continue;
                }
                card.note = Some(words);
            }
        }
        cards.push(card);
    }
    Shown {
        cards,
        unseen,
        branches,
        kept,
    }
}

/// What was just done, in words.
fn said(t: &I18n, told: &Told, pinned: &[Pinned]) -> Option<String> {
    if told.removed {
        return Some(t.get("report-panel-removed"));
    }
    let pin = pinned
        .iter()
        .find(|pin| Some(pin.report_id) == told.pinned)?;
    Some(t.get_with("report-panel-pinned", "name", &pin.name))
}

/// How the reports of the page run this time.
#[derive(Clone, Copy)]
struct Turn {
    /// Whether one of the places for running reports is free.
    may_run: bool,
    /// Whether the numbers kept are counted again too.
    again: bool,
}

/// Runs the reports of the page one after the other, until its time is over. Those that took
/// long some minutes ago are not run again.
fn read(
    state: &AppState,
    reader: &dyn ReportReader,
    (operator, permissions): (StaffId, &BTreeSet<Permission>),
    chooses: bool,
    turn: Turn,
) -> Result<Read, ReportError> {
    let t = &state.inner.i18n;
    let pinned = reader.pinned_reports()?;
    let offered = if chooses {
        reader.reports_to_pin()?
    } else {
        Vec::new()
    };
    let followed = Followed::ALL.into_iter().filter_map(|followed| {
        // Each is JSON, which a test makes sure of.
        let definition = followed.written(|key| t.get(key)).ok()?;
        Some((t.get(followed.title()), definition, None))
    });
    let reports = followed.chain(pinned.iter().map(|pin| {
        let place = Some((pin.report_id, pin.last));
        (pin.name.clone(), pin.definition.clone(), place)
    }));
    let now = crate::patrons::now(state);
    let today = now.date();
    let branches = reader.granted_branches(operator)?;
    let numbers = &state.inner.kept_numbers;
    let started = Instant::now();
    let ran = reports
        .map(|(name, definition, pin)| {
            let fit = fits(&definition);
            let whose = Whose {
                operator,
                permissions: permissions.clone(),
                branches: branches.clone(),
                day: today,
                definition: definition.clone(),
            };
            let kept = (!turn.again)
                .then(|| numbers.of(&whose, Instant::now()))
                .flatten();
            let came = match (&fit, kept) {
                (Err(unfit), _) => Came::Unfit(*unfit),
                (Ok(_), Some((page, at))) => Came::To(Box::new(page), Some(at)),
                (Ok(_), None) if !turn.may_run || started.elapsed() >= DEADLINE => Came::Late,
                (Ok(report), None) => {
                    let filled = Filled {
                        report,
                        answers: &[],
                        today,
                        funds: state.technical().fund_values(),
                    };
                    let (skip, most) = (0, 1);
                    let from = Instant::now();
                    match reader.run_report(operator, Asked { filled, skip, most }) {
                        Ok(page) => {
                            let moment = (Instant::now(), now.time());
                            numbers.keep(whose, &page, from.elapsed(), moment);
                            Came::To(Box::new(page), None)
                        }
                        Err(error) => Came::Stopped(error),
                    }
                }
            };
            let report = Report {
                name,
                definition,
                fit,
                pin,
            };
            (report, came)
        })
        .collect();
    Ok(Read {
        ran,
        pinned,
        offered,
    })
}

/// What a report comes to: each number with what it is of.
fn figures(t: &I18n, report: Checked, page: ReportPage) -> Vec<(String, String)> {
    let total = page.total;
    // The columns of a total that say something, before those of the values across.
    let (columns, whole) = match &report.definition().show {
        Show::Rows(rows) => (0..rows.columns.len(), false),
        Show::Summary(summary) => {
            let groups = summary.groups.len();
            (groups..groups + summary.measures.len(), groups == 0)
        }
    };
    let rows = matches!(report.definition().show, Show::Rows(_));
    let filled: Vec<bool> = (page.totals.iter().flatten())
        .map(Option::is_some)
        .collect();
    let view = View::read(|_| None);
    let shown = Runs::Blocks(Arc::new(report)).shown(t, view, page, Vec::new(), None);
    let measured: Vec<_> = (shown.headings.iter().enumerate())
        .filter(|(at, _)| !rows && columns.contains(at))
        .map(|(_, heading)| heading.text.clone())
        .collect();
    let line = if whole {
        shown.lines.into_iter().next().unwrap_or_default()
    } else {
        shown.totals
    };
    let mut figures: Vec<_> = (shown.headings.into_iter().zip(line).enumerate())
        .filter(|(at, _)| columns.contains(at) && (whole || filled.get(*at) == Some(&true)))
        .map(|(_, (heading, cell))| (heading.text, cell.text))
        .collect();
    if figures.is_empty() && total == 0 && !filled.is_empty() {
        // Nothing passed the filter of a summary with totals: each measure is of nothing.
        figures = (measured.into_iter())
            .map(|name| (name, "0".to_owned()))
            .collect();
    }
    if rows || figures.is_empty() {
        figures.insert(0, (t.get("report-panel-lines"), total.to_string()));
    }
    figures
}

/// Pins a report to the page, or takes one off.
pub(super) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<Change>,
) -> Response {
    let who = match access(&state, &headers).await {
        Ok(who) => who,
        Err(response) => return *response,
    };
    if !tokens_match(&who.0.csrf, &form.csrf) || !chooses(&who.1) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(reader) = state.reports.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let named = form.pin.as_deref().and_then(|pin| {
        let (report, revision) = pin.split_once('.')?;
        Some((report.parse().ok()?, revision.parse().ok()?))
    });
    let (report_id, revision, pinned) = match (named, form.remove) {
        (Some((report, revision)), None) => (report, revision, true),
        (None, Some(report)) if form.pin.is_none() => (report, 0, false),
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    let operator = who.1.id;
    let changed = tokio::task::spawn_blocking(move || {
        let change = LibraryChange::Pin { revision, pinned };
        match reader.change_library(operator, report_id, change) {
            Err(PreviewError::Refused | PreviewError::Told(_)) if pinned => {
                Ok(Some(refused(reader.as_ref(), operator, report_id)?))
            }
            // Someone took it off meanwhile, which is what was asked.
            Ok(()) | Err(PreviewError::Refused | PreviewError::Told(_)) => Ok(None),
            Err(PreviewError::Unavailable) => {
                Err(ReportError("the writer did not answer".to_owned()))
            }
        }
    })
    .await;
    match changed {
        Ok(Ok(None)) if pinned => {
            Redirect::to(&format!("{PANEL}?pinned={report_id}")).into_response()
        }
        Ok(Ok(None)) => Redirect::to(&format!("{PANEL}?removed=true")).into_response(),
        Ok(Ok(Some(why))) => {
            let words = state.inner.i18n.get(why);
            show(&state, &who, &Outcome::Refused(StatusCode::CONFLICT, words)).await
        }
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// Why a report was not pinned.
fn refused(
    reader: &dyn ReportReader,
    operator: StaffId,
    report_id: i64,
) -> Result<&'static str, ReportError> {
    let of_all = reader
        .history(operator, report_id, None, true)?
        .filter(|report| report.of_institution);
    let Some(report) = of_all else {
        return Ok("report-panel-not-of-all");
    };
    Ok(match fits(&report.selected.body) {
        Err(unfit) => why(unfit),
        Ok(_) if reader.pinned_reports()?.len() >= usize::from(MAX_PINS) => "report-panel-full",
        // The page was open while the report was saved again.
        Ok(_) => "report-panel-changed",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A number of before says its time, and one just counted says nothing.
    #[test]
    fn a_number_counted_minutes_ago_says_when() {
        let t = I18n::english().unwrap();
        let ran = |at: Option<Time>| {
            let definition = Followed::Items.written(|key| t.get(key)).unwrap();
            let fit = fits(&definition);
            let report = Report {
                name: "Items".to_owned(),
                definition,
                fit,
                pin: None,
            };
            let page = ReportPage {
                heads: Vec::new(),
                lines: Vec::new(),
                total: 7,
                totals: None,
                drawn: Vec::new(),
                keys: elzevir_app::reports::run::Keys::default(),
                branches: None,
                personal: Vec::new(),
            };
            vec![(report, Came::To(Box::new(page), at))]
        };
        let at = jiff::civil::time(14, 5, 0, 0);
        let before = shown(&t, ran(Some(at)), true, false);
        assert!(before.kept);
        let words = t.get_with(
            "report-panel-counted",
            "time",
            &crate::patrons::clock(&t, at),
        );
        assert_eq!(before.cards[0].counted.as_deref(), Some(words.as_str()));
        let now = shown(&t, ran(None), true, false);
        assert!(!now.kept && now.cards[0].counted.is_none());
    }
}
