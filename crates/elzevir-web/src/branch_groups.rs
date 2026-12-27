// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/admin/grupos-de-unidades`: the groups of branches of a network
//! (docs/specs/operations/branch-groups.md, items 2 to 5).

use std::sync::Arc;

use axum::Form;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::branch_groups::{
    BranchGroupChange, BranchGroupId, BranchGroupRefusal, GroupContent, StoredGroup,
};
use elzevir_app::catalog::CodeLists;
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationRefusal,
};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{BranchChoice, BranchGroupForm, I18n, Notice, StaffBranchGroups};

use crate::circulation::{Opened, ok, open_for, refusal_notices, refused};
use crate::security::tokens_match;
use crate::{AppState, render};

/// The page's address.
pub(crate) const PATH: &str = "/equipe/admin/grupos-de-unidades";

fn form(codes: &CodeLists, id: Option<BranchGroupId>, content: &GroupContent) -> BranchGroupForm {
    let branches: Vec<BranchChoice> = codes
        .branches
        .iter()
        .map(|branch| BranchChoice {
            id: branch.id.0,
            name: branch.name.clone(),
            chosen: content.branches.contains(&branch.id),
        })
        .collect();
    let members: Vec<&str> = branches
        .iter()
        .filter(|branch| branch.chosen)
        .map(|branch| branch.name.as_str())
        .collect();
    BranchGroupForm {
        id: id.map(|id| id.0),
        name: content.name.clone(),
        members: members.join(", "),
        holds: content.holds,
        returns: content.returns,
        public_search: content.public_search,
        staff_search: content.staff_search,
        patrons_seen: content.patrons_seen,
        items_changed: content.items_changed,
        branches,
        open: false,
    }
}

/// The groups on record and the form of a new one. What a refused form `asked` stays typed.
fn forms(
    codes: &CodeLists,
    stored: &[StoredGroup],
    asked: Option<BranchGroupChange>,
) -> Vec<BranchGroupForm> {
    let new = GroupContent {
        name: String::new(),
        holds: true,
        returns: false,
        public_search: false,
        staff_search: false,
        patrons_seen: false,
        items_changed: false,
        branches: Vec::new(),
    };
    let (typed, content) = match asked {
        Some(BranchGroupChange::Create(content)) => (None, Some(content)),
        Some(BranchGroupChange::Update { group, content }) => (Some(group), Some(content)),
        Some(BranchGroupChange::Delete(_)) | None => (None, None),
    };
    stored
        .iter()
        .map(|group| (Some(group.id), &group.content))
        .chain([(None, &new)])
        .map(|(id, on_record)| match &content {
            Some(content) if id == typed => BranchGroupForm {
                open: true,
                ..form(codes, id, content)
            },
            _ => form(codes, id, on_record),
        })
        .collect()
}

async fn page(
    state: &AppState,
    (session, _, loans): Opened,
    notices: Vec<Notice>,
    asked: Option<BranchGroupChange>,
) -> Response {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let read = tokio::task::spawn_blocking(move || {
        let codes = catalog.codes().map_err(|_| ())?;
        let groups = loans.branch_groups().map_err(|_| ())?;
        Ok::<_, ()>((codes, groups))
    })
    .await;
    let Ok(Ok((codes, stored))) = read else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    render(&StaffBranchGroups {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        groups: forms(&codes, &stored, asked),
        notices,
    })
}

/// `GET /equipe/admin/grupos-de-unidades`.
pub(crate) async fn show(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match open_for(&state, &headers, Permission::CirculationPolicy) {
        Ok(opened) => page(&state, opened, Vec::new(), None).await,
        Err(response) => *response,
    }
}

/// The token and the change the form asks for; `None` when the form is malformed.
fn read_form(fields: &[(String, String)]) -> Option<(String, BranchGroupChange)> {
    let mut csrf = String::new();
    let mut group = None;
    let mut delete = false;
    let mut content = GroupContent {
        name: String::new(),
        holds: false,
        returns: false,
        public_search: false,
        staff_search: false,
        patrons_seen: false,
        items_changed: false,
        branches: Vec::new(),
    };
    for (name, value) in fields {
        match name.as_str() {
            "csrf" => csrf.clone_from(value),
            "grupo" => group = Some(BranchGroupId(value.parse().ok()?)),
            "nome" => content.name.clone_from(value),
            "reservas" => content.holds = true,
            "devolucoes" => content.returns = true,
            "busca-publico" => content.public_search = true,
            "busca-equipe" => content.staff_search = true,
            "ver-leitores" => content.patrons_seen = true,
            "mudar-exemplares" => content.items_changed = true,
            "unidade" => content.branches.push(BranchId(value.parse().ok()?)),
            "apagar" => delete = true,
            _ => return None,
        }
    }
    let change = match (group, delete) {
        (Some(group), true) => BranchGroupChange::Delete(group),
        (None, true) => return None,
        (Some(group), false) => BranchGroupChange::Update { group, content },
        (None, false) => BranchGroupChange::Create(content),
    };
    Some((csrf, change))
}

fn refusal(t: &I18n, why: &CirculationRefusal) -> Vec<Notice> {
    if let CirculationRefusal::BranchGroup(BranchGroupRefusal::NameTaken(name)) = why {
        return vec![refused(t.get_with(why.message_key(), "name", name))];
    }
    refusal_notices(t, why)
}

/// `POST /equipe/admin/grupos-de-unidades`: creates, changes or deletes a group.
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let opened = match open_for(&state, &headers, Permission::CirculationPolicy) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some((csrf, asked)) = read_form(&fields) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&opened.0.csrf, &csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let command = CirculationCommand::ChangeBranchGroup(asked.clone());
    let (actor, loans) = (opened.0.identity.id, Arc::clone(&opened.2));
    let done = tokio::task::spawn_blocking(move || loans.circulate(actor, command)).await;
    let t = &state.inner.i18n;
    let (notices, typed) = match done {
        Ok(Ok(_)) => {
            let deleted = matches!(asked, BranchGroupChange::Delete(_));
            let key = if deleted {
                "branch-groups-deleted"
            } else {
                "branch-groups-saved"
            };
            (vec![ok(t.get(key))], None)
        }
        Ok(Err(CirculationDeskError::Refused(why))) => (refusal(t, &why), Some(asked)),
        Ok(Err(CirculationDeskError::Busy)) => {
            (vec![refused(t.get("circulation-busy"))], Some(asked))
        }
        Ok(Err(CirculationDeskError::Unavailable(_))) | Err(_) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    let refused = typed.is_some();
    let mut response = page(&state, opened, notices, typed).await;
    if refused && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn the_form_says_which_change_is_asked_for() {
        let content = GroupContent {
            name: "Downtown".to_owned(),
            holds: true,
            returns: false,
            public_search: false,
            staff_search: false,
            patrons_seen: false,
            items_changed: false,
            branches: vec![BranchId(2), BranchId(4)],
        };
        let typed = [
            ("csrf", "x"),
            ("nome", "Downtown"),
            ("reservas", "1"),
            ("unidade", "2"),
            ("unidade", "4"),
        ];
        assert_eq!(
            read_form(&fields(&typed)),
            Some(("x".to_owned(), BranchGroupChange::Create(content.clone())))
        );
        let mut of_a_group = fields(&typed);
        of_a_group.push(("grupo".to_owned(), "7".to_owned()));
        let group = BranchGroupId(7);
        assert_eq!(
            read_form(&of_a_group),
            Some(("x".to_owned(), BranchGroupChange::Update { group, content }))
        );
        assert_eq!(
            read_form(&fields(&[("csrf", "x"), ("grupo", "7"), ("apagar", "1")])),
            Some(("x".to_owned(), BranchGroupChange::Delete(group)))
        );
        for wrong in [("apagar", "1"), ("unidade", "b"), ("other", "1")] {
            assert_eq!(read_form(&fields(&[wrong])), None, "{wrong:?}");
        }
    }
}
