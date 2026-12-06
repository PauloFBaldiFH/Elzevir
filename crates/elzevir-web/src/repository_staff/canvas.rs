// SPDX-License-Identifier: GPL-3.0-or-later
//! An Instance's deposit in the cataloging canvas: its "Digital files" card, the offer to
//! start one, and the deposit screen reached from the Instance
//! (docs/specs/repository/deposit.md, stage 5, item 16).
use super::{Failure, authorized, csrf, fresh, redirect, work};
use crate::catalog::DepositStates;
use crate::{AppState, render};
use axum::{
    Form,
    extract::{Path, State},
    http::HeaderMap,
    response::{IntoResponse, Redirect, Response},
};
use elzevir_app::repository as r;
use elzevir_app::search::file_format;
use elzevir_web_templates::{
    DepositCardFile, DepositCardVersion, DepositCardView, StaffDeposit, StaffDepositCard,
};
use serde::Deserialize;

/// The message key of a deposit's state.
pub(crate) const fn state_key(state: r::DepositState) -> &'static str {
    match state {
        r::DepositState::Draft => "desk-draft",
        r::DepositState::Published => "desk-published",
        r::DepositState::Withdrawn => "desk-withdrawn",
    }
}

/// The deposit state of each of `instances` that has a deposit, when the canvas draws
/// digital files: for an operator who catalogues, with the repository on. `None` hides
/// them; an Instance that cannot be read is drawn as having no deposit.
pub(crate) fn deposit_states(
    state: &AppState,
    catalogues: bool,
    instances: &[r::InstanceId],
) -> Option<DepositStates> {
    let repository = state.repository.as_ref().filter(|_| catalogues)?;
    state.desk.as_ref()?;
    // An unreadable batch leaves the offers, so the canvas still opens; the deposit
    // screen reports the failure when the operator acts.
    Some(
        repository
            .port
            .deposit_states(instances)
            .unwrap_or_default(),
    )
}

/// `GET /equipe/acervo/instancia/{instance}/deposito`: the Instance's deposit screen, or
/// the offer to start one.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(instance): Path<i64>,
) -> Result<Response, Failure> {
    let (desk, actor, token) = authorized(&state, &headers)?;
    let found = work(move || desk.port.find(actor, r::InstanceId(instance))).await?;
    if let Some(deposit) = found.deposit {
        return Ok(redirect(deposit));
    }
    Ok(render(&StaffDeposit {
        t: &state.inner.i18n,
        csrf: token,
        instance: Some(instance),
        title: found.title,
        opac_hidden: false,
        id: None,
        state_key: "",
        files: vec![],
        collections: vec![],
        filter: String::new(),
    }))
}

#[derive(Deserialize)]
pub(super) struct Token {
    csrf: String,
}

/// `POST /equipe/acervo/instancia/{instance}/deposito`: starts the Instance's deposit as a
/// draft and opens it. An Instance that has one already opens that one.
pub(super) async fn start(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(instance): Path<i64>,
    Form(form): Form<Token>,
) -> Result<Response, Failure> {
    let (desk, actor, token) = authorized(&state, &headers)?;
    csrf(&token, &form.csrf)?;
    let id = r::DepositId(fresh()?);
    let instance = r::InstanceId(instance);
    let found = work(move || {
        if let Some(existing) = desk.port.find(actor, instance)?.deposit {
            return Ok(existing);
        }
        desk.port.draft(actor, id, instance).map(|()| id)
    })
    .await?;
    Ok(redirect(found))
}

/// The primary file first, then the rest by label, as the OPAC lists them (stage 5,
/// item 9); the canvas card and the deposit screen share this order.
pub(super) fn order(files: &mut [r::FileHead]) {
    files.sort_by(|a, b| {
        let primary = |file: &r::FileHead| file.description.role != r::FileRole::Primary;
        (primary(a), &a.description.label).cmp(&(primary(b), &b.description.label))
    });
}

/// `GET /equipe/acervo/instancia/{instance}/deposito/arquivos`: the files of the Instance's
/// "Digital files" card, with their current versions.
pub(super) async fn card(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(instance): Path<i64>,
) -> Result<Response, Failure> {
    let (desk, actor, _) = authorized(&state, &headers)?;
    let view = work(move || {
        let deposit = desk
            .port
            .find(actor, r::InstanceId(instance))?
            .deposit
            .ok_or(r::RepositoryError::NotVisible)?;
        desk.port.view(actor, deposit, "")
    })
    .await?;
    let t = &state.inner.i18n;
    let deposit = format!("{:032x}", view.deposit.id.0);
    let mut files: Vec<_> = view.deposit.files.into_values().collect();
    order(&mut files);
    let files = files
        .into_iter()
        .map(|file| DepositCardFile {
            current: file.current.map(|current| {
                let download_url = format!(
                    "/equipe/repositorio/{deposit}/files/{:032x}/download?seq={}",
                    file.description.id.0, current.version.seq
                );
                let media_type = &current.upload.media_type;
                DepositCardVersion {
                    format: crate::icons::file_format_badge(file_format(media_type)),
                    size: crate::opac::size_text(t, current.object.bytes),
                    view: r::viewable_inline(media_type).map(|shown| DepositCardView {
                        url: format!("{download_url}&view=1"),
                        viewer: if shown.starts_with("image/") {
                            "image"
                        } else {
                            "document"
                        },
                    }),
                    download_url,
                }
            }),
            label: file.description.label,
            role_key: super::role_key(file.description.role),
            restricted: file.description.access == r::FileAccess::Staff,
        })
        .collect();
    Ok(render(&StaffDepositCard { t, instance, files }))
}

/// `GET /equipe/repositorio`: the Repository scope of the catalog, or an Instance's deposit
/// screen when one is named; the Instance number field is gone.
pub(super) async fn moved(
    State(state): State<AppState>,
    headers: HeaderMap,
    axum::extract::Query(lookup): axum::extract::Query<super::Lookup>,
) -> Result<Response, Failure> {
    authorized(&state, &headers)?;
    let to = lookup.instance.map_or_else(
        || "/equipe/acervo?f=deposit%3Aany".to_owned(),
        |instance| format!("/equipe/acervo/instancia/{instance}/deposito"),
    );
    Ok(Redirect::permanent(&to).into_response())
}
