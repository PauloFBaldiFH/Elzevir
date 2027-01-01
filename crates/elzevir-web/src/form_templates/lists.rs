// SPDX-License-Identifier: GPL-3.0-or-later
//! The lists of values that the record templates offer
//! (docs/specs/catalog/record-templates.md, items 22 and 23). A list is written as one text,
//! a value on each line, so the page needs no script.

use axum::extract::{Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::form_templates::{
    FormTemplateCommand, FormTemplateError, FormTemplateRefusal, KeptList, KeptTemplate,
};
use elzevir_domain::value_list::{ValueList, ValueListId};
use elzevir_web_templates::{I18n, ValueListForm, ValueListPage, ValueListRow, ValueListsPage};
use serde::Deserialize;

use super::{PageParams, Port, failed, kept, kept_lists, numbered, open, refusal, send};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The address of the lists.
pub(super) const PAGE: &str = "/equipe/admin/modelos-de-cadastro/listas";

/// What the library keeps: its lists, and the templates that use them.
struct Kept {
    lists: Vec<KeptList>,
    templates: Vec<KeptTemplate>,
}

impl Kept {
    async fn read(store: &Port) -> Result<Self, FormTemplateError> {
        Ok(Self {
            lists: kept_lists(store).await?,
            templates: kept(store).await?,
        })
    }

    /// The names of the templates that use `list`.
    fn users(&self, list: ValueListId) -> Vec<&str> {
        let users = self.templates.iter().filter(|kept| kept.uses_list(list));
        users.map(|kept| kept.template.name.as_str()).collect()
    }
}

fn in_words(t: &I18n, users: &[&str]) -> String {
    if users.is_empty() {
        t.get("value-lists-unused")
    } else {
        t.get_with("value-lists-used", "names", &users.join(", "))
    }
}

type Notice = Option<(String, bool)>;

/// The page, refused when its notice is a refusal.
fn answered(body: Response, notice: Option<bool>) -> Response {
    if notice == Some(true) {
        (StatusCode::UNPROCESSABLE_ENTITY, body).into_response()
    } else {
        body
    }
}

fn list_page(
    state: &AppState,
    session: &ActiveSession,
    kept: &Kept,
    notice: Notice,
    typed: ValueListForm,
) -> Response {
    let t = &state.inner.i18n;
    let count = |key, count| t.get_numbers(key, &[("count", numbered(count))]);
    let rows = kept.lists.iter().map(|one| ValueListRow {
        url: format!("{PAGE}/{}", one.id.0),
        name: one.list.name.clone(),
        values: count("value-lists-count", one.list.values.len()),
        users: in_words(t, &kept.users(one.id)),
    });
    let refused = notice.as_ref().map(|(_, refused)| *refused);
    let body = render(&ValueListsPage {
        t,
        csrf: &session.csrf,
        total: count("value-lists-total", kept.lists.len()),
        rows: rows.collect(),
        notice,
        typed,
    });
    answered(body, refused)
}

/// The page of `one`, with what was `typed` when it was refused.
fn edit_page(
    state: &AppState,
    session: &ActiveSession,
    kept: &Kept,
    one: &KeptList,
    notice: Notice,
    typed: Option<(ValueListForm, i64)>,
) -> Response {
    let t = &state.inner.i18n;
    let users = kept.users(one.id);
    let (form, row_version) = typed.unwrap_or_else(|| {
        let form = ValueListForm {
            name: one.list.name.clone(),
            values: one.list.values.join("\n"),
        };
        (form, one.row_version)
    });
    let refused = notice.as_ref().map(|(_, refused)| *refused);
    let body = render(&ValueListPage {
        t,
        csrf: &session.csrf,
        url: format!("{PAGE}/{}", one.id.0),
        row_version,
        kept_name: one.list.name.clone(),
        form,
        users: in_words(t, &users),
        deletable: users.is_empty(),
        notice,
    });
    answered(body, refused)
}

/// `GET /equipe/admin/modelos-de-cadastro/listas`.
pub(super) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<PageParams>,
) -> Response {
    let (session, store) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let done = match params.feito.as_deref() {
        Some("criada") => Some("value-lists-created"),
        Some("apagada") => Some("value-lists-deleted"),
        _ => None,
    };
    let notice = done.map(|key| (state.inner.i18n.get(key), false));
    match Kept::read(&store).await {
        Ok(kept) => list_page(&state, &session, &kept, notice, ValueListForm::default()),
        Err(error) => failed(&error),
    }
}

/// `GET /equipe/admin/modelos-de-cadastro/listas/{id}`.
pub(super) async fn edit(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<PageParams>,
) -> Response {
    let (session, store) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let kept = match Kept::read(&store).await {
        Ok(kept) => kept,
        Err(error) => return failed(&error),
    };
    let Some(one) = kept.lists.iter().find(|one| one.id.0 == id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let saved = params.feito.as_deref() == Some("salva");
    let notice = saved.then(|| (state.inner.i18n.get("value-lists-saved"), false));
    edit_page(&state, &session, &kept, one, notice, None)
}

/// A posted list, or the button that deletes it.
#[derive(Deserialize)]
pub(super) struct ListForm {
    csrf: String,
    #[serde(default)]
    acao: String,
    #[serde(default)]
    row_version: i64,
    #[serde(default)]
    nome: String,
    #[serde(default)]
    valores: String,
}

impl ListForm {
    fn list(&self) -> ValueList {
        ValueList {
            name: self.nome.clone(),
            values: self.valores.lines().map(str::to_owned).collect(),
        }
    }

    fn typed(self) -> ValueListForm {
        ValueListForm {
            name: self.nome,
            values: self.valores,
        }
    }
}

/// `POST /equipe/admin/modelos-de-cadastro/listas`: a new list.
pub(super) async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<ListForm>,
) -> Response {
    let (session, store) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let command = FormTemplateCommand::AddList(form.list());
    match send(&store, &session, command).await {
        Ok(_) => Redirect::to(&format!("{PAGE}?feito=criada")).into_response(),
        Err(FormTemplateError::Refused(why)) => {
            let notice = Some((refusal(&state.inner.i18n, &why), true));
            match Kept::read(&store).await {
                Ok(kept) => list_page(&state, &session, &kept, notice, form.typed()),
                Err(error) => failed(&error),
            }
        }
        Err(error) => failed(&error),
    }
}

/// `POST /equipe/admin/modelos-de-cadastro/listas/{id}`: saves or deletes the list.
pub(super) async fn write(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<ListForm>,
) -> Response {
    let (session, store) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let kept = match Kept::read(&store).await {
        Ok(kept) => kept,
        Err(error) => return failed(&error),
    };
    let id = ValueListId(id);
    let Some(one) = kept.lists.iter().find(|one| one.id == id) else {
        let notice = Some((refusal(t, &FormTemplateRefusal::StaleList), true));
        return list_page(&state, &session, &kept, notice, form.typed());
    };
    let row_version = form.row_version;
    let (command, done) = match form.acao.as_str() {
        "salvar" => {
            let list = form.list();
            let save = FormTemplateCommand::SaveList {
                id,
                list,
                row_version,
            };
            (save, format!("{PAGE}/{}?feito=salva", id.0))
        }
        "apagar" => {
            let delete = FormTemplateCommand::DeleteList {
                id,
                name: one.list.name.clone(),
                row_version,
            };
            (delete, format!("{PAGE}?feito=apagada"))
        }
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    let deletes = form.acao == "apagar";
    match send(&store, &session, command).await {
        Ok(_) => Redirect::to(&done).into_response(),
        Err(FormTemplateError::Refused(why)) => {
            let notice = Some((refusal(t, &why), true));
            // The button that deletes carries nothing else: the form stays as kept.
            let typed = (!deletes).then(|| (form.typed(), row_version));
            edit_page(&state, &session, &kept, one, notice, typed)
        }
        Err(error) => failed(&error),
    }
}
