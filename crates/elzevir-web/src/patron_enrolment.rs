// SPDX-License-Identifier: GPL-3.0-or-later
//! Renewing a patron's enrolment, replacing their card and merging a duplicate record into
//! theirs, from the record (docs/specs/circulation/patrons.md, items 27 to 36).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::patron_enrolment::{
    EnrolmentCommand, EnrolmentOutput, LinksLeft, MergeChanges, merged_cardnumber, typed_cardnumber,
};
use elzevir_app::patrons::{PatronCommand, PatronDeskError, PatronOutput, PatronRefusal};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{I18n, Notice};

use crate::AppState;
use crate::circulation::{Outcome, answer, money, ok, open, refused};
use crate::patrons::{shown, today};
use crate::security::tokens_match;

/// What the record's form posted to these routes.
struct EnrolmentForm {
    csrf: String,
    desk: Option<i64>,
    new_cardnumber: String,
    merged_cardnumber: String,
    /// The box that says both records are the same person, ticked.
    merge_confirmed: bool,
}

fn read_form(fields: Vec<(String, String)>) -> EnrolmentForm {
    let mut form = EnrolmentForm {
        csrf: String::new(),
        desk: None,
        new_cardnumber: String::new(),
        merged_cardnumber: String::new(),
        merge_confirmed: false,
    };
    // The record's one form posts its other fields too (the checkout box); they are not
    // read here.
    for (name, value) in fields {
        match name.as_str() {
            "csrf" => form.csrf = value,
            "desk" => form.desk = value.parse().ok(),
            "new_cardnumber" => form.new_cardnumber = value,
            "merged_cardnumber" => form.merged_cardnumber = value,
            "merge_confirm" => form.merge_confirmed = value == "1",
            _ => {}
        }
    }
    form
}

/// `POST /equipe/leitores/{id}/matricula`: renews the enrolment (item 27).
pub(crate) async fn renew(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let policy = match crate::policy_in_force::read(&state).await {
        Ok(policy) => policy,
        Err(status) => return status.into_response(),
    };
    let base = policy.enrolment_renewal_base().value;
    let today = today(&state);
    run(
        state,
        headers,
        id,
        fields,
        Permission::EditPatrons,
        move |patron, _| {
            Ok(EnrolmentCommand::Renew {
                patron,
                today,
                base,
            })
        },
    )
    .await
}

/// `POST /equipe/leitores/{id}/carteirinha`: gives the patron a new card number (item 29).
pub(crate) async fn replace_card(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let today = today(&state);
    run(
        state,
        headers,
        id,
        fields,
        Permission::EditPatrons,
        move |patron, form| {
            Ok(EnrolmentCommand::ReplaceCard {
                patron,
                cardnumber: typed_cardnumber(&form.new_cardnumber)
                    .map_err(PatronRefusal::message_key)?,
                today,
            })
        },
    )
    .await
}

/// `POST /equipe/leitores/{id}/mesclar`: merges the record with the card number typed
/// into this one, only with the box ticked (item 32).
pub(crate) async fn merge(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let today = today(&state);
    run(
        state,
        headers,
        id,
        fields,
        Permission::MergePatrons,
        move |keeper, form| {
            let cardnumber =
                merged_cardnumber(&form.merged_cardnumber).map_err(PatronRefusal::message_key)?;
            if !form.merge_confirmed {
                return Err("patron-merge-unconfirmed");
            }
            Ok(EnrolmentCommand::Merge {
                keeper,
                cardnumber,
                today,
            })
        },
    )
    .await
}

/// Checks the session and the permission `needed`, runs the command and shows the record
/// with what happened.
async fn run(
    state: AppState,
    headers: HeaderMap,
    id: i64,
    fields: Vec<(String, String)>,
    needed: Permission,
    command: impl FnOnce(PatronId, &EnrolmentForm) -> Result<EnrolmentCommand, &'static str>,
) -> Response {
    let (session, patrons, loans) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    // Merging needs its own permission, as it cannot be undone (staff-profiles.md, item 41).
    if !session.identity.can(needed) {
        return crate::refusal::lacks(&[needed]);
    }
    let form = read_form(fields);
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let patron = PatronId(id);
    let t = &state.inner.i18n;
    let notices = match command(patron, &form) {
        Err(key) => vec![refused(t.get(key))],
        Ok(command) => {
            let actor = session.identity.id;
            let writer = Arc::clone(&patrons);
            let done = tokio::task::spawn_blocking(move || {
                writer.apply(actor, PatronCommand::Enrolment(command))
            })
            .await;
            match done {
                Ok(Ok(PatronOutput::Enrolment(output))) => done_notices(&state, &output),
                Ok(Ok(_)) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
                Ok(Err(PatronDeskError::Refused(refusal))) => {
                    vec![refused(t.get(refusal.message_key()))]
                }
                Ok(Err(_)) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
            }
        }
    };
    let outcome = Outcome {
        notices,
        desk: form.desk.map(BranchId),
        ..Outcome::default()
    };
    answer(
        &state,
        &session,
        &headers,
        (patrons, loans),
        patron,
        outcome,
    )
    .await
}

/// What the record says after the write: what was done and, for a merge, what of the other
/// record did not come as it was (item 34).
fn done_notices(state: &AppState, output: &EnrolmentOutput) -> Vec<Notice> {
    let mut notices = vec![done_notice(state, output)];
    if let EnrolmentOutput::Merged(merged) = output {
        notices.extend(merge_changes(&state.inner.i18n, &merged.changed).map(ok));
    }
    notices
}

/// One sentence for each thing a merge changed on the way (items 33a to 33c).
fn merge_changes(t: &I18n, changed: &MergeChanges) -> impl Iterator<Item = String> {
    let unnamed = (changed.unnamed_loans > 0 || changed.unnamed_holds > 0).then(|| {
        t.get_numbers(
            "patron-merged-unnamed",
            &[
                ("loans", u64::from(changed.unnamed_loans)),
                ("holds", u64::from(changed.unnamed_holds)),
            ],
        )
    });
    let holds = (!changed.ended_holds.is_empty()).then(|| {
        t.get_with(
            "patron-merged-holds",
            "titles",
            &changed.ended_holds.join("; "),
        )
    });
    let guarantees = names_in(
        t,
        "patron-merged-guarantees-left",
        &changed.guarantees_left,
    );
    let guarantors = names_in(
        t,
        "patron-merged-guarantors-left",
        &changed.guarantors_left,
    );
    [unnamed, holds, guarantees, guarantors]
        .into_iter()
        .flatten()
}

/// The sentence `key` with the people of `links`, those the account does not see only counted;
/// `None` without anyone.
pub(crate) fn names_in(t: &I18n, key: &str, links: &LinksLeft) -> Option<String> {
    let elsewhere = (links.elsewhere > 0).then(|| {
        t.get_numbers(
            "patron-merged-elsewhere",
            &[("count", u64::from(links.elsewhere))],
        )
    });
    let people: Vec<String> = links.names.iter().cloned().chain(elsewhere).collect();
    (!links.is_empty()).then(|| t.get_with(key, "names", &people.join("; ")))
}

/// What the record says was done.
fn done_notice(state: &AppState, output: &EnrolmentOutput) -> Notice {
    let t = &state.inner.i18n;
    match output {
        EnrolmentOutput::Renewed {
            expires,
            fee: Some(fee),
            ..
        } => ok(t.get_texts(
            "patron-enrolment-renewed-fee",
            &[("date", &shown(t, *expires)), ("amount", &money(t, *fee))],
        )),
        // Accepting a registration answers from its own list (waiting_registrations.rs).
        EnrolmentOutput::Renewed { expires, .. }
        | EnrolmentOutput::RegistrationAccepted { expires, .. } => {
            ok(t.get_with("patron-enrolment-renewed", "date", &shown(t, *expires)))
        }
        EnrolmentOutput::CardReplaced { cardnumber, .. } => {
            ok(t.get_with("patron-card-replaced", "cardnumber", cardnumber))
        }
        EnrolmentOutput::Merged(merged) => ok(t.get_texts(
            "patron-merged",
            &[
                ("cardnumber", &merged.cardnumber),
                ("loans", &merged.loans.to_string()),
                ("holds", &merged.holds.to_string()),
                ("lines", &merged.account_lines.to_string()),
            ],
        )),
    }
}
