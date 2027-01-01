// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages that write a news item, page or area entry in another language
//! (docs/specs/opac/language.md, items 16 to 21): the content's own form, with its title and
//! text alone.

use std::sync::Arc;

use axum::Form;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use elzevir_app::content_translations::{ContentTranslation, StoredTranslation, WrittenLanguage};
use elzevir_app::contents::{
    Content, ContentBody, ContentCommand, ContentError, ContentId, ContentLibrary, ContentRefusal,
    ContentTitle,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::language::Language;
use elzevir_web_templates::{ContentLanguage, ContentLanguages, I18n, LanguageState};
use jiff::Timestamp;

use crate::AppState;
use crate::contents::{
    ContentFields, RemoveFields, Said, Subject, Typed, UNPROCESSABLE, apply, edited, fields_of,
    form, may_write, open, refusal_text, refused_block, stored, typed_block, typed_body,
    typed_refusal,
};
use crate::contents_shown::{Drawn, PageAddresses, body_html};
use crate::security::tokens_match;
use crate::session::ActiveSession;

/// The addresses of the texts in other languages.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/conteudo/{id}/idioma/{tag}", get(edit).post(save))
        .route("/equipe/conteudo/{id}/idioma/{tag}/remover", post(remove))
}

/// Where the text of `id` in `language` is written.
pub(crate) fn address(id: ContentId, language: Language) -> String {
    format!("/equipe/conteudo/{}/idioma/{}", id.0, language.tag())
}

/// The texts of `content` in other languages, or the answer that ends the request.
async fn translations(
    contents: &Arc<dyn ContentLibrary>,
    content: ContentId,
) -> Result<Vec<StoredTranslation>, Box<Response>> {
    let contents = Arc::clone(contents);
    match tokio::task::spawn_blocking(move || contents.translations(content)).await {
        Ok(Ok(found)) => Ok(found),
        Ok(Err(_)) | Err(_) => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// The languages `content` may be written in besides its own: those the OPAC offers, and
/// those it is already written in, so a text is never out of reach once its language stops
/// being offered. A content only the staff reads has none, since the staff interface is in
/// the library's language.
fn languages(
    state: &AppState,
    content: &Content,
    written: impl Iterator<Item = Language>,
) -> Vec<Language> {
    let mut languages = if content.draft.shown_on().on_opac() {
        state.other_languages()
    } else {
        Vec::new()
    };
    languages.extend(written);
    languages.sort_unstable();
    languages.dedup();
    languages
}

/// How a content stands in a language, for the list and the form.
pub(crate) const fn standing(behind: bool) -> LanguageState {
    if behind {
        LanguageState::Behind
    } else {
        LanguageState::Written
    }
}

/// The languages `written` as the staff list shows them.
pub(crate) fn listed(id: ContentId, written: &[WrittenLanguage]) -> Vec<ContentLanguage> {
    written
        .iter()
        .map(|written| ContentLanguage {
            tag: written.language.tag(),
            name: written.language.own_name(),
            url: address(id, written.language),
            state: standing(written.behind),
            current: false,
        })
        .collect()
}

/// The languages the form of `subject` leads to, and the content's own text when it writes
/// another one; nothing for a new content, or where there is no other language. A text that
/// cannot be read leaves them out: the form still works.
pub(crate) async fn of_form(state: &AppState, subject: Subject) -> ContentLanguages {
    let (Some(id), Some(contents)) = (subject.id, state.contents.as_ref()) else {
        return ContentLanguages::default();
    };
    let Ok(content) = stored(contents, id.0).await else {
        return ContentLanguages::default();
    };
    let Ok(written) = translations(contents, id).await else {
        return ContentLanguages::default();
    };
    let t = &state.inner.i18n;
    let others = languages(state, &content, written.iter().map(|text| text.language));
    if others.is_empty() {
        return ContentLanguages::default();
    }
    let own = t.language();
    let mut choices = vec![ContentLanguage {
        tag: own.tag(),
        name: own.own_name(),
        url: format!("/equipe/conteudo/{}", id.0),
        state: LanguageState::Own,
        current: subject.language.is_none(),
    }];
    choices.extend(others.into_iter().map(|language| {
        ContentLanguage {
            tag: language.tag(),
            name: language.own_name(),
            url: address(id, language),
            state: written
                .iter()
                .find(|text| text.language == language)
                .map_or(LanguageState::Missing, |text| {
                    standing(text.behind(&content))
                }),
            current: subject.language == Some(language),
        }
    }));
    let original = match subject.language {
        Some(_) => Some(original(state, &content).await),
        None => None,
    };
    ContentLanguages { choices, original }
}

/// The content's own title and text as safe HTML, to translate from.
async fn original(state: &AppState, content: &Content) -> (String, String) {
    let body = &content.draft.body;
    let pages = PageAddresses::for_preview(state, content.draft.shown_on())
        .await
        .with_branches(state, [body])
        .await
        .with_showcases(state, [body])
        .await;
    (
        content.draft.title.as_str().to_owned(),
        body_html(&state.inner.i18n, body, &pages, Drawn::InArea),
    )
}

/// What an address `/equipe/conteudo/{id}/idioma/{tag}` names.
struct Named {
    session: ActiveSession,
    contents: Arc<dyn ContentLibrary>,
    content: Content,
    language: Language,
    /// Its text there now, if any.
    written: Option<StoredTranslation>,
}

/// The content and the language of an address, or the answer that ends the request: 404
/// for a language the content may not be written in.
async fn named(
    state: &AppState,
    headers: &HeaderMap,
    id: i64,
    tag: &str,
) -> Result<Named, Box<Response>> {
    let (session, contents) = open(state, headers)?;
    let content = stored(&contents, id).await?;
    let written = translations(&contents, content.id).await?;
    let language = Language::from_tag(tag)
        .filter(|language| {
            languages(state, &content, written.iter().map(|text| text.language)).contains(language)
        })
        .ok_or_else(|| Box::new(StatusCode::NOT_FOUND.into_response()))?;
    let written = written.into_iter().find(|text| text.language == language);
    Ok(Named {
        session,
        contents,
        content,
        language,
        written,
    })
}

/// The form's fields for a text in another language: what is written there, or else the
/// content's own text, to be written over (item 16).
fn fields(content: &Content, written: Option<StoredTranslation>) -> ContentFields {
    let mut as_there = content.clone();
    let row_version = written.as_ref().map_or(0, |text| text.row_version);
    if let Some(text) = written {
        as_there.draft.title = text.said.title;
        as_there.draft.body = text.said.body;
    }
    let mut fields = fields_of(&as_there);
    fields.row_version = row_version;
    fields
}

/// `GET /equipe/conteudo/{id}/idioma/{tag}`: the title and the text in another language.
async fn edit(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, tag)): Path<(i64, String)>,
) -> Response {
    let named = match named(&state, &headers, id, &tag).await {
        Ok(named) => named,
        Err(response) => return *response,
    };
    let subject = Subject::of(&named.content).written_in(named.language);
    let fields = fields(&named.content, named.written);
    form(
        &state,
        &named.session,
        subject,
        fields,
        Said::Nothing,
        StatusCode::OK,
    )
    .await
}

/// The title and the text typed, for `content`.
fn said(content: &Content, fields: &ContentFields) -> Result<ContentTranslation, Typed> {
    let title = ContentTitle::new(fields.title()).map_err(Typed::Field)?;
    let body = typed_body(fields)?;
    body.takes(&content.draft.dates).map_err(Typed::Field)?;
    Ok(ContentTranslation { title, body })
}

/// `POST /equipe/conteudo/{id}/idioma/{tag}`: writes the text in another language, or
/// redraws its form after an editor button.
async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, tag)): Path<(i64, String)>,
    body: Bytes,
) -> Response {
    let typed = match ContentFields::posted(&body) {
        Ok(fields) => fields,
        Err(status) => return status.into_response(),
    };
    let Named {
        session,
        contents,
        content,
        language,
        written,
    } = match named(&state, &headers, id, &tag).await {
        Ok(named) => named,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, typed.csrf()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let subject = Subject::of(&content).written_in(language);
    // What does not change with the language is the content's, whatever the form says.
    let typed = typed.over(fields_of(&content));
    let typed = match edited(&state, &session, subject, typed).await {
        Ok(fields) => fields,
        Err(redrawn) => return redrawn,
    };
    let t = &state.inner.i18n;
    let kept: Vec<&ContentBody> = [&content.draft.body]
        .into_iter()
        .chain(written.as_ref().map(|text| &text.said.body))
        .collect();
    let allowed = said(&content, &typed).and_then(|said| {
        may_write(&session, &said.body, &kept)?;
        Ok(said)
    });
    let said = match allowed {
        Ok(said) => said,
        Err(refusal) => {
            let fields = typed.opening(typed_block(&refusal));
            let Some(refused) = typed_refusal(t, refusal) else {
                return (StatusCode::BAD_REQUEST, "bad form").into_response();
            };
            let said = Said::Refused(refused);
            return form(&state, &session, subject, fields, said, UNPROCESSABLE).await;
        }
    };
    let command = ContentCommand::Translate {
        id: content.id,
        language,
        row_version: typed.row_version(),
        said,
        author: session.identity.id,
        at: Timestamp::now(),
    };
    match apply(&state, &contents, &session, command).await {
        Ok(()) => saved(content.id, "traduzido"),
        Err(ContentError::Refused(ContentRefusal::NotFound)) => {
            StatusCode::NOT_FOUND.into_response()
        }
        Err(ContentError::Refused(refusal)) => {
            let mut fields = typed.opening(refused_block(&refusal));
            if refusal == ContentRefusal::Stale
                && let Ok(texts) = translations(&contents, content.id).await
            {
                // The form now carries the stored version, so saving again replaces it.
                let there = texts.iter().find(|text| text.language == language);
                fields = fields.over_version(there.map_or(0, |text| text.row_version));
            }
            let said = Said::Refused(refusal_text(t, refusal));
            form(&state, &session, subject, fields, said, UNPROCESSABLE).await
        }
        Err(ContentError::Busy | ContentError::Unavailable(_)) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// Back to the content's own form, which says what was `done` and lists its languages.
fn saved(id: ContentId, done: &str) -> Response {
    Redirect::to(&format!("/equipe/conteudo/{}?feito={done}", id.0)).into_response()
}

/// `POST /equipe/conteudo/{id}/idioma/{tag}/remover`: takes the text in another language
/// away; who reads that language sees the content's own again.
async fn remove(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, tag)): Path<(i64, String)>,
    Form(posted): Form<RemoveFields>,
) -> Response {
    let named = match named(&state, &headers, id, &tag).await {
        Ok(named) => named,
        Err(response) => return *response,
    };
    if !tokens_match(&named.session.csrf, posted.csrf()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let command = ContentCommand::RemoveTranslation {
        id: named.content.id,
        language: named.language,
        row_version: posted.row_version(),
    };
    match apply(&state, &named.contents, &named.session, command).await {
        Ok(()) => saved(named.content.id, "traducao-removida"),
        Err(ContentError::Refused(ContentRefusal::NotFound)) => {
            StatusCode::NOT_FOUND.into_response()
        }
        Err(ContentError::Refused(_)) => {
            // Someone changed it meanwhile: the form shows what it says now.
            Redirect::to(&address(named.content.id, named.language)).into_response()
        }
        Err(ContentError::Busy | ContentError::Unavailable(_)) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// What the last change to a text in another language did, as shown.
pub(crate) fn notice(t: &I18n, done: Option<&str>) -> Option<String> {
    match done? {
        "traduzido" => Some(t.get("contents-language-saved")),
        "traducao-removida" => Some(t.get("contents-language-removed")),
        _ => None,
    }
}

/// Copies to the page `copy` what `original` says in other languages, each title marked as
/// a copy in its own language (page-builder.md, item 8).
///
/// Blocking: it reads the store and waits for the writer.
///
/// # Errors
/// [`ContentError`] when a text cannot be read or written.
pub(crate) fn copy(
    state: &AppState,
    library: &dyn ContentLibrary,
    original: ContentId,
    copy: ContentId,
    actor: StaffId,
    at: Timestamp,
) -> Result<(), ContentError> {
    for text in library.translations(original)? {
        let t = state.texts_in(text.language);
        let suffixed = |title: &str| t.get_with("contents-copy-suffix", "title", title);
        let title = text.said.title.copied(suffixed).unwrap_or(text.said.title);
        let command = ContentCommand::Translate {
            id: copy,
            language: text.language,
            row_version: 0,
            said: ContentTranslation {
                title,
                body: text.said.body,
            },
            author: actor,
            at,
        };
        library.change(actor, command)?;
    }
    Ok(())
}
