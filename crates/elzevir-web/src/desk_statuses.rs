// SPDX-License-Identifier: GPL-3.0-or-later
//! The "not for loan" status an Item gets when it passes the desk: its rules, on the page
//! of the status names, and what the check-in says of it
//! (docs/specs/circulation/lost-items.md, item 2a).

use axum::extract::{Form, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationDeskError};
use elzevir_app::desk_statuses::{DeskMoment, DeskStatusChange, DeskStatusRule, StatusMove};
use elzevir_app::item_status::{StatusKind, StatusName};
use elzevir_app::loans::CheckedIn;
use elzevir_app::order_line_items::ON_ORDER;
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::PolicyId;
use elzevir_web_templates::{Choice, DeskStatusLine, DeskStatusPart, I18n, Notice};
use serde::Deserialize;

use crate::AppState;
use crate::circulation::{ok, refusal_notices, refused};
use crate::circulation_rules::Names;
use crate::item_status::{Typed, label, names_page, open};
use crate::security::tokens_match;
use crate::session::ActiveSession;

/// The option of a rule that only tells the staff.
const TELL: &str = "avisar";

/// The part of the form that says which statuses fill no hold.
const HOLDS: &str = "reservas";

/// The part of the form that says which statuses are read at the library.
const READING: &str = "consulta";

/// A rule written or taken out.
#[derive(Deserialize)]
pub(crate) struct RuleForm {
    csrf: String,
    /// `devolucao` or `emprestimo`, [`HOLDS`] for a status that fills no hold, or
    /// [`READING`] for one read at the library.
    momento: String,
    /// The policy, `0` for all.
    #[serde(default)]
    policy: i64,
    from: String,
    /// The new status, or [`TELL`].
    #[serde(default)]
    to: String,
    #[serde(default)]
    remove: Option<String>,
}

impl RuleForm {
    const fn scope(&self) -> Option<PolicyId> {
        if self.policy == 0 {
            None
        } else {
            Some(PolicyId(self.policy))
        }
    }

    fn status(&self) -> Option<i64> {
        self.from.trim().parse().ok()
    }
}

pub(crate) const fn code(moment: DeskMoment) -> &'static str {
    match moment {
        DeskMoment::CheckIn => "devolucao",
        DeskMoment::CheckOut => "emprestimo",
    }
}

pub(crate) const fn moment_key(moment: DeskMoment) -> &'static str {
    match moment {
        DeskMoment::CheckIn => "desk-status-check-in",
        DeskMoment::CheckOut => "desk-status-check-out",
    }
}

pub(crate) fn moment(code_given: &str) -> Option<DeskMoment> {
    [DeskMoment::CheckIn, DeskMoment::CheckOut]
        .into_iter()
        .find(|moment| code(*moment) == code_given)
}

/// The section of the rules, with what was typed after a refusal.
pub(crate) fn part(
    t: &I18n,
    session: &ActiveSession,
    (names, scopes): (&[StatusName], &Names),
    (rules, left_out, read_here): (&[DeskStatusRule], &[i64], &[i64]),
    typed: Option<&RuleForm>,
) -> DeskStatusPart {
    // What was refused belongs to one of the three forms.
    let typed_in = |part: &str| {
        typed
            .filter(|form| form.momento == part)
            .map(|form| form.from.clone())
            .unwrap_or_default()
    };
    let (typed_status, typed_reading) = (typed_in(HOLDS), typed_in(READING));
    let typed = typed.filter(|form| form.momento != HOLDS && form.momento != READING);
    let label_of = |number| label(t, names, StatusKind::NotForLoan, number);
    let mut numbers = vec![ON_ORDER, 0, 1];
    numbers.extend(
        names
            .iter()
            .filter(|name| name.kind == StatusKind::NotForLoan)
            .map(|name| name.number),
    );
    numbers.extend(
        rules
            .iter()
            .flat_map(|rule| [Some(rule.from), rule.to])
            .flatten(),
    );
    numbers.sort_unstable();
    numbers.dedup();
    let options = |chosen: Option<i64>| {
        numbers
            .iter()
            .map(|number| Choice {
                id: *number,
                name: label_of(*number),
                chosen: chosen == Some(*number),
            })
            .collect()
    };
    DeskStatusPart {
        lines: rules
            .iter()
            .map(|rule| DeskStatusLine {
                moment: code(rule.moment),
                moment_name: t.get(moment_key(rule.moment)),
                policy: rule.policy.map_or(0, |policy| policy.0),
                policy_name: scopes.policy(t, rule.policy),
                from: rule.from,
                from_name: label_of(rule.from),
                to_name: rule
                    .to
                    .map_or_else(|| t.get("desk-status-only-tell"), label_of),
            })
            .collect(),
        lending: typed.is_some_and(|form| moment(&form.momento) == Some(DeskMoment::CheckOut)),
        policies: crate::circulation_rules::choices(
            t,
            scopes
                .policies
                .iter()
                .map(|row| (row.id, row.id.0, row.name.clone())),
            typed.and_then(RuleForm::scope),
        ),
        from: options(typed.map_or(Some(ON_ORDER), RuleForm::status)),
        to: options(Some(typed.map_or(0, |form| form.to.parse().unwrap_or(0)))),
        without_holds: left_out
            .iter()
            .map(|status| (*status, label_of(*status)))
            .collect(),
        typed_status,
        read_here: read_here
            .iter()
            .map(|status| (*status, label_of(*status)))
            .collect(),
        typed_reading,
        only_tell: typed.is_some_and(|form| form.to == TELL),
        refused: typed.is_some(),
        locked: crate::staff_bar::locked(t, session, Permission::CirculationPolicy),
    }
}

/// The rule or the removal the form asks for; `None` when a field is not one of the page's.
fn asked(form: &RuleForm) -> Option<DeskStatusChange> {
    let from = form.status()?;
    if form.momento == HOLDS {
        return Some(DeskStatusChange::FillsHolds {
            status: from,
            fills: form.remove.is_some(),
        });
    }
    if form.momento == READING {
        return Some(DeskStatusChange::ReadHere {
            status: from,
            read_here: form.remove.is_none(),
        });
    }
    let moment = moment(&form.momento)?;
    let policy = form.scope();
    if form.remove.is_some() {
        return Some(DeskStatusChange::Remove {
            moment,
            policy,
            from,
        });
    }
    let to = if form.to == TELL {
        None
    } else {
        Some(form.to.parse().ok()?)
    };
    Some(DeskStatusChange::Set(DeskStatusRule {
        moment,
        policy,
        from,
        to,
    }))
}

/// `POST /equipe/circulacao/situacoes/balcao`.
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<RuleForm>,
) -> Response {
    let (session, loans, statuses) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !session.identity.can(Permission::CirculationPolicy) {
        return crate::refusal::lacks(&[Permission::CirculationPolicy]);
    }
    let Some(change) = asked(&form) else {
        return StatusCode::UNPROCESSABLE_ENTITY.into_response();
    };
    let actor = session.identity.id;
    let command = CirculationCommand::ChangeDeskStatus(change);
    let done = tokio::task::spawn_blocking(move || loans.circulate(actor, command)).await;
    let t = &state.inner.i18n;
    let notices = match done {
        Ok(Ok(_)) => {
            let saved = vec![ok(t.get("desk-status-saved"))];
            return names_page(&state, &session, statuses, (saved, Typed::Nothing)).await;
        }
        Ok(Err(CirculationDeskError::Refused(refusal))) => refusal_notices(t, &refusal),
        Ok(Err(CirculationDeskError::Busy)) => vec![refused(t.get("circulation-busy"))],
        Ok(Err(CirculationDeskError::Unavailable(_))) | Err(_) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    names_page(&state, &session, statuses, (notices, Typed::Desk(form))).await
}

/// What the check-in did to the status and to the location, for the desk.
pub(crate) async fn moved_notice(state: &AppState, back: &CheckedIn) -> Vec<Notice> {
    let status = status_notice(state, back.status).await;
    let place = crate::shelf_rules::moved_notice(state, back.place).await;
    status.into_iter().chain(place).collect()
}

async fn status_notice(state: &AppState, moved: Option<StatusMove>) -> Option<Notice> {
    let moved = moved?;
    let statuses = state.item_statuses.clone()?;
    let names = tokio::task::spawn_blocking(move || statuses.status_names())
        .await
        .ok()?
        .unwrap_or_default();
    let t = &state.inner.i18n;
    let label_of = |number| label(t, &names, StatusKind::NotForLoan, number);
    Some(match moved.to {
        Some(to) => ok(t.get_texts(
            "checkin-status-moved",
            &[("from", &label_of(moved.from)), ("to", &label_of(to))],
        )),
        None => refused(t.get_with("checkin-status-told", "status", &label_of(moved.from))),
    })
}
