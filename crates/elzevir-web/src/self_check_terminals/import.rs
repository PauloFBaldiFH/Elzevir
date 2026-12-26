// SPDX-License-Identifier: GPL-3.0-or-later
//! The terminals of Koha's `SIPconfig.xml`, pasted, shown and only then added
//! (docs/specs/circulation/sip2.md, item 42). What was pasted has passwords: it is read and
//! dropped, and no page or refusal carries it back.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Form;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::sip_config::{ConfigUnreadable, MAX_CONFIG_BYTES, read};
use elzevir_app::sip_terminals::{
    Encoding, MAX_TERMINALS, TerminalCommand, TerminalEntry, TerminalError, TerminalWays,
    Terminator, is_payment_type,
};
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{
    BroughtTerminal, I18n, TerminalChoice, TerminalImportPage, TerminalLeftOut, TerminalPreview,
};

use super::{LIST, Library, library, open, operates, refused_text, unavailable};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// Most bytes of the form: the text, which a form writes with up to three bytes for each.
pub(super) const MAX_BODY: usize = 3 * MAX_CONFIG_BYTES + 64 * 1024;

/// A terminal of the text, and what the person chose for it.
struct Brought {
    login: String,
    institution: String,
    ways: TerminalWays,
    unused: String,
    branch: Option<BranchId>,
    ticked: bool,
}

/// `GET /equipe/admin/autoatendimento/importar`.
pub(super) async fn form(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match open(&state, &headers) {
        Ok((session, _)) => page(&state, &session, None, None),
        Err(response) => *response,
    }
}

fn page(
    state: &AppState,
    session: &ActiveSession,
    refused: Option<String>,
    preview: Option<TerminalPreview>,
) -> Response {
    let status = if refused.is_some() {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    let body = render(&TerminalImportPage {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        refused,
        preview,
    });
    (status, body).into_response()
}

/// `POST /equipe/admin/autoatendimento/importar`: shows what was pasted, or adds what was
/// chosen of it.
pub(super) async fn send(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let (session, port) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let fields: BTreeMap<String, String> = fields.into_iter().collect();
    let field = |name: &str| fields.get(name).map_or("", String::as_str);
    if !tokens_match(&session.csrf, field("csrf")) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok(kept) = library(&state, &port).await else {
        return unavailable();
    };
    let t = &state.inner.i18n;
    match field("acao") {
        "ler" => match read(field("texto")) {
            Ok(terminals) => {
                let brought: Vec<_> = terminals
                    .into_iter()
                    .map(|one| Brought {
                        branch: branch_of(&kept, &one.institution),
                        login: one.login,
                        institution: one.institution,
                        ways: one.ways,
                        unused: one.unused.into_iter().collect::<Vec<_>>().join(", "),
                        ticked: true,
                    })
                    .collect();
                page(&state, &session, None, Some(preview(t, &kept, &brought)))
            }
            Err(why) => page(&state, &session, Some(unreadable(t, why)), None),
        },
        "incluir" => {
            let Some(brought) = chosen(&fields) else {
                return StatusCode::BAD_REQUEST.into_response();
            };
            let commands = match additions(t, &kept, &brought) {
                Ok(commands) => commands,
                Err(why) => {
                    let shown = preview(t, &kept, &brought);
                    return page(&state, &session, Some(why), Some(shown));
                }
            };
            let (actor, terminals) = (session.identity.id, Arc::clone(&port.terminals));
            let added = tokio::task::spawn_blocking(move || {
                commands.into_iter().try_for_each(|(login, command)| {
                    terminals
                        .change_terminals(Some(actor), command)
                        .map(|_| ())
                        .map_err(|error| (login, error))
                })
            })
            .await;
            match added {
                Ok(Ok(())) => Redirect::to(&format!("{LIST}?feito=incluidos")).into_response(),
                // Somebody changed the library since the page was shown: those before this
                // one were added, and the page says which are left.
                Ok(Err((login, TerminalError::Refused(refusal)))) => {
                    let (why, _) = refused_text(t, &refusal);
                    let Ok(now) = library(&state, &port).await else {
                        return unavailable();
                    };
                    let said = t.get_texts(
                        "terminals-import-stopped",
                        &[("login", &login), ("why", &why)],
                    );
                    page(
                        &state,
                        &session,
                        Some(said),
                        Some(preview(t, &now, &brought)),
                    )
                }
                _ => unavailable(),
            }
        }
        _ => StatusCode::BAD_REQUEST.into_response(),
    }
}

/// The branch an institution of the file is, when its name says so, or when there is no other.
fn branch_of(kept: &Library, institution: &str) -> Option<BranchId> {
    let named = kept
        .branches
        .iter()
        .find(|(_, name)| name.to_lowercase() == institution.to_lowercase());
    match (named, kept.branches.as_slice()) {
        (Some((id, _)), _) | (None, [(id, _)]) => Some(*id),
        _ => None,
    }
}

/// The terminals the preview posted back; `None` when a field is not one it writes.
fn chosen(fields: &BTreeMap<String, String>) -> Option<Vec<Brought>> {
    let mut brought = Vec::new();
    for place in 0..MAX_TERMINALS {
        let field = |name: &str| {
            fields
                .get(&format!("{name}-{place}"))
                .map_or("", String::as_str)
        };
        // Only those that may be added are in the form, so the places have gaps.
        if field("login").is_empty() {
            continue;
        }
        let writeoff = field("perdao");
        if !writeoff.is_empty() && !is_payment_type(writeoff) {
            return None;
        }
        brought.push(Brought {
            login: field("login").to_owned(),
            institution: field("instituicao").to_owned(),
            ways: TerminalWays {
                terminator: Terminator::from_name(field("fim"))?,
                encoding: Encoding::from_name(field("codificacao"))?,
                keeps_excess: field("excesso") == "credito",
                writeoff_type: (!writeoff.is_empty()).then(|| writeoff.to_owned()),
            },
            unused: field("sobra").to_owned(),
            branch: field("filial").parse().ok().map(BranchId),
            ticked: !field("incluir").is_empty(),
        });
    }
    Some(brought)
}

/// What adding those ticked asks, each with its login, or what is still to be said.
fn additions(
    t: &I18n,
    kept: &Library,
    brought: &[Brought],
) -> Result<Vec<(String, TerminalCommand)>, String> {
    let mut commands = Vec::new();
    for one in brought.iter().filter(|one| one.ticked) {
        let Some(branch) = one.branch else {
            return Err(t.get_with("terminals-import-no-branch", "login", &one.login));
        };
        // One the page would not offer any more is told by the page itself.
        if left_out(kept, &one.login).is_some() {
            continue;
        }
        let Some(account) = kept.accounts.iter().find(|has| has.login == one.login) else {
            continue;
        };
        let entry = TerminalEntry {
            name: one.login.clone(),
            staff: account.id,
            branch,
            ways: one.ways.clone(),
            active: true,
        };
        commands.push((one.login.clone(), TerminalCommand::Add(entry)));
    }
    if commands.is_empty() {
        return Err(t.get("terminals-import-none"));
    }
    Ok(commands)
}

/// Why the terminal of `login` cannot be added, as the library is now.
fn left_out(kept: &Library, login: &str) -> Option<&'static str> {
    let Some(account) = kept.accounts.iter().find(|has| has.login == login) else {
        return Some("terminals-import-no-account");
    };
    if kept
        .terminals
        .iter()
        .any(|has| has.entry.staff == account.id)
    {
        return Some("terminals-import-here");
    }
    kept.terminals
        .iter()
        .any(|has| has.entry.name.eq_ignore_ascii_case(login))
        .then_some("terminals-import-named")
}

/// What was read, for the person to choose from.
fn preview(t: &I18n, kept: &Library, brought: &[Brought]) -> TerminalPreview {
    let mut new = Vec::new();
    let mut out = Vec::new();
    for (place, one) in brought.iter().enumerate() {
        if let Some(why) = left_out(kept, &one.login) {
            out.push(TerminalLeftOut {
                login: one.login.clone(),
                why: t.get(why),
            });
            continue;
        }
        let account = kept.accounts.iter().find(|has| has.login == one.login);
        let warning = account.and_then(|account| {
            if !account.active {
                Some("terminals-account-disabled")
            } else if operates(account) {
                None
            } else {
                Some("terminals-account-no-desk")
            }
        });
        new.push(BroughtTerminal {
            place,
            label: t.get_with("terminals-import-add-one", "login", &one.login),
            branch_label: t.get_with("terminals-import-branch-of", "login", &one.login),
            login: one.login.clone(),
            institution: one.institution.clone(),
            ending: one.ways.terminator.as_str(),
            encoding: one.ways.encoding.as_str(),
            keeps_excess: one.ways.keeps_excess,
            writeoff_type: one.ways.writeoff_type.clone().unwrap_or_default(),
            branches: kept
                .branches
                .iter()
                .map(|(id, name)| TerminalChoice {
                    value: id.0,
                    label: name.clone(),
                    chosen: one.branch == Some(*id),
                })
                .collect(),
            warning: warning.map(|key| t.get(key)),
            unused: one.unused.clone(),
            ticked: one.ticked,
        });
    }
    let count = u64::try_from(brought.len()).unwrap_or(u64::MAX);
    TerminalPreview {
        summary: t.get_numbers("terminals-import-read", &[("count", count)]),
        new,
        out,
    }
}

fn unreadable(t: &I18n, why: ConfigUnreadable) -> String {
    let number = |count: usize| u64::try_from(count).unwrap_or(u64::MAX);
    match why {
        ConfigUnreadable::TooLong => t.get_numbers(
            "terminals-import-too-long",
            &[("limit", number(MAX_CONFIG_BYTES / 1024))],
        ),
        ConfigUnreadable::Broken => t.get("terminals-import-broken"),
        ConfigUnreadable::NoTerminals => t.get("terminals-import-empty"),
        ConfigUnreadable::TooMany => {
            t.get_numbers("terminals-import-many", &[("limit", number(MAX_TERMINALS))])
        }
    }
}
