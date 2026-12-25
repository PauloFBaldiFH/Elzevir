// SPDX-License-Identifier: GPL-3.0-or-later
//! One line that waits, with what the library knows now, and what a person decides about it
//! (docs/specs/circulation/offline.md, item 32).

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::offline::{
    ActKind, LineDecision, LineNow, LineState, NamedPatron, OfflineError, OfflineLineId,
    OfflineLineView, OfflineRefusal, WaitReason,
};
use elzevir_app::staff::Permission;
use elzevir_web_templates::{
    I18n, Notice, OfflineAccept, OfflineDecision, OfflineFact, OfflineField, OfflineLinePage,
};

use super::file::{Links, details};
use super::{Desks, PATH, failed, go, notice, opened, stored_moment, with};
use crate::active_branch::{institution_branches, within_reach};
use crate::circulation::{money, now, ok, refused};
use crate::patron_sight::Elsewhere;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The page of `line`.
pub(super) fn address(line: OfflineLineId) -> String {
    format!("/equipe/circulacao/offline/linhas/{}", line.0)
}

/// What a person sent.
#[derive(Debug, Default)]
struct Typed {
    csrf: String,
    /// Whether the line is applied; otherwise it is closed without applying.
    applies: bool,
    card: Option<String>,
    barcode: Option<String>,
    accepted: Vec<WaitReason>,
    reason: String,
}

impl Typed {
    /// Reads the fields of the form; a reason to go past comes once for each box ticked.
    fn read(fields: Vec<(String, String)>) -> Option<Self> {
        let mut typed = Self::default();
        let mut action = false;
        for (name, value) in fields {
            match name.as_str() {
                "csrf" => typed.csrf = value,
                "acao" => {
                    typed.applies = match value.as_str() {
                        "aplicar" => true,
                        "encerrar" => false,
                        _ => return None,
                    };
                    action = true;
                }
                "cartao" => typed.card = Some(value.trim().to_owned()),
                "codigo" => typed.barcode = Some(value.trim().to_owned()),
                "aceito" => typed.accepted.push(WaitReason::parse(&value)?),
                "motivo" => value.trim().clone_into(&mut typed.reason),
                _ => {}
            }
        }
        action.then_some(typed)
    }

    fn decision(&self) -> LineDecision {
        let given = |field: &Option<String>| field.clone().filter(|value| !value.is_empty());
        if self.applies {
            LineDecision::Apply {
                card: given(&self.card),
                barcode: given(&self.barcode),
                accepted: self.accepted.clone(),
            }
        } else {
            LineDecision::Discard {
                reason: self.reason.clone(),
            }
        }
    }
}

type Read = (OfflineLineView, LineNow);

/// The line `number`, for who works at its branch.
async fn of_reach(
    state: &AppState,
    session: &ActiveSession,
    desks: &Desks,
    number: i64,
) -> Result<Read, Response> {
    let at = now(state);
    let read = with(desks, move |port| {
        port.offline_line(OfflineLineId(number), &at)
    });
    let found = match read.await {
        Ok(Some(found)) => found,
        Ok(None) => return Err(StatusCode::NOT_FOUND.into_response()),
        Err(error) => return Err(failed(&error)),
    };
    let branch = found.0.branch;
    within_reach(state, session, branch, Permission::OfflineOperations).await?;
    Ok(found)
}

/// `GET /equipe/circulacao/offline/linhas/{line}`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    let (session, desks) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let read = match of_reach(&state, &session, &desks, number).await {
        Ok(read) => read,
        Err(response) => return response,
    };
    let notice = notice(&state, &headers, &session, &address(read.0.id));
    page(&state, &session, read, &Typed::default(), notice).await
}

/// A patron as this account may see them.
fn person(label: String, who: &NamedPatron, elsewhere: &Elsewhere, links: Links) -> OfflineFact {
    let url = crate::after_post::record_page(who.id);
    let (value, url) = elsewhere.person(who.id, who.name.clone(), url);
    OfflineFact {
        label,
        value,
        url: url.filter(|_| links.patrons),
    }
}

/// What the library knows now of who and what the line names.
fn known(t: &I18n, now: &LineNow, elsewhere: &Elsewhere, links: Links) -> Vec<OfflineFact> {
    let mut facts = Vec::new();
    if let Some(patron) = &now.patron {
        facts.push(person(
            t.get("offline-now-patron"),
            patron,
            elsewhere,
            links,
        ));
        if let Some(owed) = now.owed.filter(|_| elsewhere.words(patron.id).is_none()) {
            facts.push(fact(t.get("offline-now-owed"), money(t, owed)));
        }
    }
    if let Some((_, title)) = &now.item {
        facts.push(fact(t.get("offline-now-item"), title.clone()));
    }
    if let Some((who, since)) = &now.loan {
        let label = t.get_with("offline-now-loan", "when", &stored_moment(t, since));
        facts.push(person(label, who, elsewhere, links));
    }
    if let Some(who) = &now.aside {
        facts.push(person(t.get("offline-now-aside"), who, elsewhere, links));
    }
    facts
}

fn fact(label: String, value: String) -> OfflineFact {
    OfflineFact {
        label,
        value,
        url: None,
    }
}

/// What may be decided: each field with what the file has, or what the person just typed.
fn decision(t: &I18n, line: &OfflineLineView, typed: &Typed) -> OfflineDecision {
    let waits = |reason| line.waits.contains(&reason);
    let field = |given: &Option<String>, kept: &str, wrong| OfflineField {
        value: given.clone().unwrap_or_else(|| kept.to_owned()),
        wrong,
    };
    OfflineDecision {
        card: (line.act != ActKind::Return)
            .then(|| field(&typed.card, &line.card, waits(WaitReason::UnknownCard))),
        barcode: (line.act != ActKind::Payment).then(|| {
            field(
                &typed.barcode,
                &line.barcode,
                waits(WaitReason::UnknownBarcode),
            )
        }),
        accepts: line
            .waits
            .iter()
            .filter(|wait| wait.can_be_accepted())
            .map(|wait| OfflineAccept {
                key: wait.as_str(),
                label: t.get(&format!("offline-accept-{}", wait.as_str())),
                ticked: typed.accepted.contains(wait),
            })
            .collect(),
        reason: typed.reason.clone(),
        reason_wrong: false,
    }
}

async fn page(
    state: &AppState,
    session: &ActiveSession,
    (line, now): Read,
    typed: &Typed,
    notice: Option<Notice>,
) -> Response {
    let named = [
        now.patron.as_ref(),
        now.loan.as_ref().map(|(who, _)| who),
        now.aside.as_ref(),
    ];
    let named = named.into_iter().flatten().map(|who| who.id).collect();
    let elsewhere = match Elsewhere::among(state, session, named).await {
        Ok(elsewhere) => elsewhere,
        Err(status) => return status.into_response(),
    };
    let t = &state.inner.i18n;
    let links = Links {
        items: crate::item_status::marks_items(state, session),
        patrons: crate::patrons::sees_patrons(session),
    };
    let waiting = line.state == LineState::Waiting;
    let branches = institution_branches(state).await;
    let when = crate::patrons::moment_text(t, line.made_at);
    let act = super::act(t, &line);
    let mut wrote = vec![
        fact(t.get("offline-act"), act.clone()),
        fact(t.get("offline-when"), when.clone()),
        fact(
            t.get("offline-branch"),
            branches.get(&line.branch.0).cloned().unwrap_or_default(),
        ),
    ];
    if !line.card.is_empty() {
        wrote.push(fact(t.get("offline-card"), line.card.clone()));
    }
    if let Some(amount) = line.amount {
        wrote.push(fact(t.get("offline-amount"), money(t, amount)));
    } else {
        wrote.push(OfflineFact {
            label: t.get("offline-barcode"),
            value: line.barcode.clone(),
            url: links.item(&line.barcode).filter(|_| now.item.is_some()),
        });
    }
    let mut why = details(t, &line);
    if !waiting {
        why.insert(0, t.get(&format!("offline-state-{}", line.state.as_str())));
    }
    render(&OfflineLinePage {
        t,
        csrf: &session.csrf,
        url: address(line.id),
        file_url: super::file::address(line.file),
        list_url: PATH,
        title: t.get_texts("offline-line-title", &[("act", &act), ("when", &when)]),
        notice,
        wrote,
        why,
        now: if waiting {
            known(t, &now, &elsewhere, links)
        } else {
            Vec::new()
        },
        decision: waiting.then(|| decision(t, &line, typed)),
    })
}

/// `POST /equipe/circulacao/offline/linhas/{line}`: applies the line, or closes it without
/// applying, and goes to the next one that waits.
pub(super) async fn decide(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let (session, desks) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(typed) = Typed::read(fields) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&session.csrf, &typed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let (line, _) = match of_reach(&state, &session, &desks, number).await {
        Ok(read) => read,
        Err(response) => return response,
    };
    let (actor, at, asked) = (session.identity.id, now(&state), typed.decision());
    let id = line.id;
    let done = with(&desks, move |port| {
        let result = port.decide(actor, id, asked, &at)?;
        Ok((result, port.next_waiting(id)?))
    })
    .await;
    let t = &state.inner.i18n;
    let (result, next) = match done {
        Ok(done) => done,
        Err(OfflineError::Refused(refusal)) => {
            let key = match refusal {
                OfflineRefusal::Settled => "offline-decided-before",
                OfflineRefusal::Reason => "offline-reason-needed",
                OfflineRefusal::UnknownBranch | OfflineRefusal::UnknownLine => {
                    return StatusCode::NOT_FOUND.into_response();
                }
            };
            return again(&state, &session, &desks, (id, typed), t.get(key)).await;
        }
        Err(error) => return failed(&error),
    };
    if result.state == Some(LineState::Waiting) {
        return again(
            &state,
            &session,
            &desks,
            (id, typed),
            t.get("offline-still-waits"),
        )
        .await;
    }
    let what = t.get_texts(
        "offline-line-title",
        &[
            ("act", &super::act(t, &line)),
            ("when", &crate::patrons::moment_text(t, line.made_at)),
        ],
    );
    let key = match result.state {
        Some(LineState::Discarded) => "offline-decided-closed",
        Some(LineState::Known) => "offline-decided-known",
        Some(LineState::Applied) => "offline-decided-applied",
        _ => "offline-decided-before",
    };
    let said = ok(t.get_with(key, "line", &what));
    let to = next.map_or_else(|| PATH.to_owned(), address);
    go(&state, (&headers, &session), &to, vec![said])
}

/// The page again, with what was typed and why nothing was done.
async fn again(
    state: &AppState,
    session: &ActiveSession,
    desks: &Desks,
    (line, typed): (OfflineLineId, Typed),
    said: String,
) -> Response {
    let read = match of_reach(state, session, desks, line.0).await {
        Ok(read) => read,
        Err(response) => return response,
    };
    let mut response = page(state, session, read, &typed, Some(refused(said))).await;
    if response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::CONFLICT;
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(all: &[(&str, &str)]) -> Vec<(String, String)> {
        all.iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn the_form_says_what_to_do_with_the_line() {
        let typed = Typed::read(fields(&[
            ("acao", "aplicar"),
            ("cartao", " 0012 "),
            ("codigo", ""),
            ("aceito", "seen_since"),
            ("aceito", "too_old"),
        ]))
        .unwrap();
        assert_eq!(
            typed.decision(),
            LineDecision::Apply {
                card: Some("0012".to_owned()),
                barcode: None,
                accepted: vec![WaitReason::SeenSince, WaitReason::TooOld],
            }
        );
        let closed = fields(&[("acao", "encerrar"), ("motivo", " repetida ")]);
        assert_eq!(
            Typed::read(closed).unwrap().decision(),
            LineDecision::Discard {
                reason: "repetida".to_owned()
            }
        );
        // Neither an unknown action nor an unknown reason is taken for another.
        assert!(Typed::read(fields(&[("acao", "apagar")])).is_none());
        assert!(Typed::read(fields(&[("acao", "aplicar"), ("aceito", "x")])).is_none());
        assert!(Typed::read(fields(&[("cartao", "1")])).is_none());
    }
}
