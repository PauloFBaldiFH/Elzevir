// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages that write the news, pages and home page blocks
//! (docs/specs/interface/news-and-pages.md, items 1 to 9; appearance.md, item 12).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::catalog::Named;
use elzevir_app::contents::{
    BlockPlace, Content, ContentAudience, ContentCommand, ContentDates, ContentDraft, ContentError,
    ContentFieldError, ContentId, ContentKind, ContentLibrary, ContentRefusal, ContentStatus,
    ContentText, ContentTitle, Position,
};
use elzevir_app::page_address::PageSlug;
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{
    ContentChoice, ContentPreview, ContentRow, I18n, StaffContentForm, StaffContents, markdown_html,
};
use jiff::civil::Date;
use serde::Deserialize;

use crate::patrons::{shown, today};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The signed-in operator with the news and pages permission and the store, or the
/// answer that ends the request (spec, item 8).
pub(crate) fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn ContentLibrary>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(contents) = state.contents.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::NewsAndPages) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    Ok((session, contents))
}

/// The Fluent key of an audience's name.
const fn audience_key(audience: ContentAudience) -> &'static str {
    match audience {
        ContentAudience::Opac => "contents-audience-opac",
        ContentAudience::Staff => "contents-audience-staff",
        ContentAudience::Both => "contents-audience-both",
    }
}

/// The Fluent key of a block's place.
const fn place_key(place: BlockPlace) -> &'static str {
    match place {
        BlockPlace::OpacHome => "contents-place-opac-home",
        BlockPlace::OpacFooter => "contents-place-opac-footer",
        BlockPlace::OpacSignIn => "contents-place-opac-sign-in",
        BlockPlace::StaffHome => "contents-place-staff-home",
        BlockPlace::StaffSignIn => "contents-place-staff-sign-in",
    }
}

/// The Fluent key and pill class of a status.
const fn status_key(status: ContentStatus) -> (&'static str, &'static str) {
    match status {
        ContentStatus::Scheduled => ("contents-status-scheduled", "status-scheduled"),
        ContentStatus::Published => ("contents-status-published", "status-published"),
        ContentStatus::Expired => ("contents-status-expired", "status-expired"),
    }
}

const fn field_key(error: ContentFieldError) -> &'static str {
    match error {
        ContentFieldError::TitleEmpty => "contents-error-title-empty",
        ContentFieldError::TitleTooLong => "contents-error-title-long",
        ContentFieldError::TitleControl => "contents-error-title-control",
        ContentFieldError::TextEmpty => "contents-error-text-empty",
        ContentFieldError::TextTooLong => "contents-error-text-long",
        ContentFieldError::Position => "contents-error-position",
        ContentFieldError::ExpiresBeforePublished => "contents-error-expires",
        ContentFieldError::BlockBranch => "contents-error-block-branch",
        ContentFieldError::SlugTooLong => "contents-error-slug-long",
        ContentFieldError::SlugCharacters => "contents-error-slug-characters",
        ContentFieldError::SlugDigits => "contents-error-slug-digits",
    }
}

const fn refusal_key(refusal: ContentRefusal) -> &'static str {
    match refusal {
        ContentRefusal::Full => "contents-error-full",
        ContentRefusal::Stale | ContentRefusal::NotFound => "contents-error-stale",
        ContentRefusal::UnknownBranch => "contents-error-branch",
        ContentRefusal::ImagesFull => "contents-error-images-full",
        ContentRefusal::SlugTaken => "contents-error-slug-taken",
    }
}

/// Reads off the async runtime; `None` when storage failed.
async fn read<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, ContentError> + Send + 'static,
) -> Option<T> {
    tokio::task::spawn_blocking(work).await.ok()?.ok()
}

/// The branches, by name; an unreadable catalog leaves only "every branch".
async fn branches(state: &AppState) -> Vec<Named<BranchId>> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    match tokio::task::spawn_blocking(move || catalog.codes()).await {
        Ok(Ok(codes)) => codes.branches,
        Ok(Err(_)) | Err(_) => Vec::new(),
    }
}

fn row(t: &I18n, content: &Content, branches: &[Named<BranchId>], on: Date) -> ContentRow {
    let (period, status) = match content.draft.dates {
        ContentDates::News { published, expires } => (
            period(t, published, expires),
            Some(status_key(content.draft.dates.status(on))),
        ),
        ContentDates::Page | ContentDates::Block(_) => (String::new(), None),
    };
    let audience_key = match content.draft.dates {
        ContentDates::Block(place) => place_key(place),
        ContentDates::News { .. } | ContentDates::Page => audience_key(content.draft.audience),
    };
    ContentRow {
        url: format!("/equipe/conteudo/{}", content.id.0),
        address: crate::contents_shown::page_address(content),
        title: content.draft.title.as_str().to_owned(),
        audience_key,
        branch: content.draft.branch.map(|id| branch_name(branches, id)),
        position: content.draft.position.map(Position::get),
        period,
        status,
    }
}

/// The days a news item is shown, as one phrase ("from 1 Dec" or "1 Dec –
/// 6 Jan"), so the list fits a narrow screen.
fn period(t: &I18n, published: Date, expires: Option<Date>) -> String {
    let from = shown(t, published);
    match expires {
        Some(day) => t.get_texts(
            "contents-period",
            &[("from", &from), ("until", &shown(t, day))],
        ),
        None => t.get_with("contents-period-open", "from", &from),
    }
}

/// A branch's name; a branch that is gone shows its number.
fn branch_name(branches: &[Named<BranchId>], id: BranchId) -> String {
    branches
        .iter()
        .find(|branch| branch.id == id)
        .map_or_else(|| format!("#{}", id.0), |branch| branch.name.clone())
}

/// Query string of the list: what the last change did.
#[derive(Deserialize)]
pub(crate) struct ListParams {
    #[serde(default)]
    feito: Option<String>,
}

/// `GET /equipe/conteudo`: the news, the pages and the blocks.
pub(crate) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ListParams>,
) -> Response {
    let (_, contents) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(stored) = read(move || contents.contents()).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let branches = branches(&state).await;
    let t = &state.inner.i18n;
    let on = today(&state);
    let rows = |kind: ContentKind| -> Vec<_> {
        stored
            .iter()
            .filter(|content| content.draft.dates.kind() == kind)
            .map(|content| row(t, content, &branches, on))
            .collect()
    };
    let notice = match params.feito.as_deref() {
        Some("salvo") => Some(t.get("contents-saved")),
        Some("removido") => Some(t.get("contents-removed")),
        _ => None,
    };
    render(&StaffContents {
        t,
        news: rows(ContentKind::News),
        pages: rows(ContentKind::Page),
        blocks: rows(ContentKind::Block),
        notice,
    })
    .into_response()
}

/// The fields the form posts, as typed.
#[derive(Deserialize, Default)]
pub(crate) struct ContentFields {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    row_version: i64,
    #[serde(default)]
    title: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    audience: String,
    #[serde(default)]
    place: String,
    #[serde(default)]
    branch: String,
    #[serde(default)]
    position: String,
    #[serde(default)]
    published: String,
    #[serde(default)]
    expires: String,
    #[serde(default)]
    slug: String,
}

/// Why the typed fields are no content: a field's rule, or a day that is no date.
enum Typed {
    Field(ContentFieldError),
    Day,
    Malformed,
}

/// A day typed in a date field; empty is none.
fn typed_day(typed: &str) -> Result<Option<Date>, Typed> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Ok(None);
    }
    typed.parse().map(Some).map_err(|_| Typed::Day)
}

/// The address name typed for a page; empty leaves it to the server (page-builder.md,
/// item 1), and news and blocks have none.
fn typed_slug(kind: ContentKind, fields: &ContentFields) -> Result<Option<PageSlug>, Typed> {
    match kind {
        ContentKind::Page if !fields.slug.trim().is_empty() => {
            PageSlug::new(&fields.slug).map(Some).map_err(Typed::Field)
        }
        ContentKind::Page | ContentKind::News | ContentKind::Block => Ok(None),
    }
}

/// The draft the fields describe for a content of `kind`.
fn draft(kind: ContentKind, fields: &ContentFields) -> Result<ContentDraft, Typed> {
    let title = ContentTitle::new(&fields.title).map_err(Typed::Field)?;
    let text = ContentText::new(&fields.text).map_err(Typed::Field)?;
    let dates = match kind {
        ContentKind::News => {
            let published = typed_day(&fields.published)?.ok_or(Typed::Day)?;
            ContentDates::news(published, typed_day(&fields.expires)?).map_err(Typed::Field)?
        }
        ContentKind::Page => ContentDates::Page,
        ContentKind::Block => {
            ContentDates::Block(BlockPlace::from_name(&fields.place).ok_or(Typed::Malformed)?)
        }
    };
    let audience = match dates {
        // A block has no audience field: its place decides it.
        ContentDates::Block(place) => place.audience(),
        ContentDates::News { .. } | ContentDates::Page => {
            ContentAudience::from_name(&fields.audience).ok_or(Typed::Malformed)?
        }
    };
    let branch = match fields.branch.trim() {
        "" => None,
        id => Some(BranchId(id.parse().map_err(|_| Typed::Malformed)?)),
    };
    if let ContentDates::Block(place) = dates {
        place.takes(branch.is_some()).map_err(Typed::Field)?;
    }
    let position = match fields.position.trim() {
        "" => None,
        number => Some(
            number
                .parse::<i64>()
                .map_err(|_| Typed::Field(ContentFieldError::Position))
                .and_then(|number| Position::new(number).map_err(Typed::Field))?,
        ),
    };
    Ok(ContentDraft {
        dates,
        title,
        text,
        audience,
        branch,
        position,
    })
}

/// The form showing `fields` for a content of `kind`, stored as `id` or new.
async fn form(
    state: &AppState,
    session: &ActiveSession,
    kind: ContentKind,
    id: Option<ContentId>,
    fields: ContentFields,
    refused: Option<String>,
    status: StatusCode,
) -> Response {
    let branches = branches(state).await;
    let t = &state.inner.i18n;
    let chosen_branch = fields.branch.trim().to_owned();
    let mut branch_choices = vec![ContentChoice {
        value: String::new(),
        label: t.get("contents-every-branch"),
        selected: chosen_branch.is_empty(),
    }];
    branch_choices.extend(branches.into_iter().map(|branch| ContentChoice {
        selected: chosen_branch == branch.id.0.to_string(),
        value: branch.id.0.to_string(),
        label: branch.name,
    }));
    let heading_key = match (kind, id.is_some()) {
        (ContentKind::News, false) => "contents-new-news-title",
        (ContentKind::News, true) => "contents-edit-news-title",
        (ContentKind::Page, false) => "contents-new-page-title",
        (ContentKind::Page, true) => "contents-edit-page-title",
        (ContentKind::Block, false) => "contents-new-block-title",
        (ContentKind::Block, true) => "contents-edit-block-title",
    };
    let page = StaffContentForm {
        t,
        csrf: &session.csrf,
        kind: kind.as_str(),
        heading_key,
        action: id.map_or_else(
            || "/equipe/conteudo".to_owned(),
            |id| format!("/equipe/conteudo/{}", id.0),
        ),
        remove: id.map(|id| format!("/equipe/conteudo/{}/remover", id.0)),
        row_version: fields.row_version,
        audiences: ContentAudience::ALL
            .into_iter()
            .map(|audience| ContentChoice {
                value: audience.as_str().to_owned(),
                label: t.get(audience_key(audience)),
                selected: audience.as_str() == fields.audience,
            })
            .collect(),
        places: BlockPlace::ALL
            .into_iter()
            .map(|place| ContentChoice {
                value: place.as_str().to_owned(),
                label: t.get(place_key(place)),
                selected: place.as_str() == fields.place,
            })
            .collect(),
        branches: branch_choices,
        address_prefix: if fields.audience == ContentAudience::Staff.as_str() {
            "/equipe/pagina/"
        } else {
            "/page/"
        },
        title: fields.title,
        text: fields.text,
        slug: fields.slug,
        position: fields.position,
        published: fields.published,
        expires: fields.expires,
        refused,
    };
    (status, render(&page)).into_response()
}

/// Query string of a new form.
#[derive(Deserialize)]
pub(crate) struct NewParams {
    #[serde(default)]
    kind: String,
}

/// `GET /equipe/conteudo/nova?kind=news|page|block`: an empty news item, page or block.
pub(crate) async fn new_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<NewParams>,
) -> Response {
    let (session, _) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(kind) = ContentKind::from_name(&params.kind) else {
        return (StatusCode::BAD_REQUEST, "unknown kind").into_response();
    };
    let fields = ContentFields {
        audience: ContentAudience::Opac.as_str().to_owned(),
        place: BlockPlace::OpacHome.as_str().to_owned(),
        published: today(&state).to_string(),
        ..ContentFields::default()
    };
    form(&state, &session, kind, None, fields, None, StatusCode::OK).await
}

/// The stored content as the form's fields.
fn fields_of(content: &Content) -> ContentFields {
    let (published, expires) = match content.draft.dates {
        ContentDates::News { published, expires } => (
            published.to_string(),
            expires.map(|day| day.to_string()).unwrap_or_default(),
        ),
        ContentDates::Page | ContentDates::Block(_) => (String::new(), String::new()),
    };
    let place = match content.draft.dates {
        ContentDates::Block(place) => place,
        ContentDates::News { .. } | ContentDates::Page => BlockPlace::OpacHome,
    };
    ContentFields {
        csrf: String::new(),
        kind: content.draft.dates.kind().as_str().to_owned(),
        row_version: content.row_version,
        title: content.draft.title.as_str().to_owned(),
        text: content.draft.text.as_str().to_owned(),
        audience: content.draft.audience.as_str().to_owned(),
        place: place.as_str().to_owned(),
        branch: content
            .draft
            .branch
            .map(|branch| branch.0.to_string())
            .unwrap_or_default(),
        position: content
            .draft
            .position
            .map(|position| position.get().to_string())
            .unwrap_or_default(),
        published,
        expires,
        slug: content
            .slug
            .as_ref()
            .map(|slug| slug.as_str().to_owned())
            .unwrap_or_default(),
    }
}

/// One stored content, or the answer that ends the request.
async fn stored(contents: &Arc<dyn ContentLibrary>, id: i64) -> Result<Content, Box<Response>> {
    let contents = Arc::clone(contents);
    match tokio::task::spawn_blocking(move || contents.content(ContentId(id))).await {
        Ok(Ok(Some(content))) => Ok(content),
        Ok(Ok(None)) => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        Ok(Err(_)) | Err(_) => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// `GET /equipe/conteudo/{id}`: a stored content to edit.
pub(crate) async fn edit_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    let (session, contents) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let content = match stored(&contents, id).await {
        Ok(content) => content,
        Err(response) => return *response,
    };
    let kind = content.draft.dates.kind();
    let fields = fields_of(&content);
    form(
        &state,
        &session,
        kind,
        Some(content.id),
        fields,
        None,
        StatusCode::OK,
    )
    .await
}

/// `POST /equipe/conteudo`: creates a content.
pub(crate) async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<ContentFields>,
) -> Response {
    save(state, headers, None, fields).await
}

/// `POST /equipe/conteudo/{id}`: rewrites a content.
pub(crate) async fn update(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<ContentFields>,
) -> Response {
    save(state, headers, Some(id), fields).await
}

async fn save(
    state: AppState,
    headers: HeaderMap,
    id: Option<i64>,
    fields: ContentFields,
) -> Response {
    let (session, contents) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    // A stored content keeps its kind, whatever the form says.
    let (kind, was) = match id {
        Some(id) => match stored(&contents, id).await {
            Ok(content) => (content.draft.dates.kind(), Some(content.id)),
            Err(response) => return *response,
        },
        None => match ContentKind::from_name(&fields.kind) {
            Some(kind) => (kind, None),
            None => return (StatusCode::BAD_REQUEST, "unknown kind").into_response(),
        },
    };
    let t = &state.inner.i18n;
    let draft = match draft(kind, &fields).and_then(|draft| Ok((draft, typed_slug(kind, &fields)?)))
    {
        Ok(draft) => draft,
        Err(Typed::Malformed) => return (StatusCode::BAD_REQUEST, "bad form").into_response(),
        Err(Typed::Day) => {
            let refused = Some(t.get("contents-error-date"));
            return form(&state, &session, kind, was, fields, refused, UNPROCESSABLE).await;
        }
        Err(Typed::Field(error)) => {
            let refused = Some(t.get(field_key(error)));
            return form(&state, &session, kind, was, fields, refused, UNPROCESSABLE).await;
        }
    };
    let author = session.identity.id;
    let at = jiff::Timestamp::now();
    let (draft, slug) = draft;
    let command = match was {
        Some(id) => ContentCommand::Update {
            id,
            row_version: fields.row_version,
            draft,
            slug,
            author,
            at,
        },
        None => ContentCommand::Create {
            draft,
            slug,
            author,
            at,
        },
    };
    match apply(&state, &contents, &session, command).await {
        Ok(()) => Redirect::to("/equipe/conteudo?feito=salvo").into_response(),
        Err(ContentError::Refused(ContentRefusal::NotFound)) => {
            StatusCode::NOT_FOUND.into_response()
        }
        Err(ContentError::Refused(refusal)) => {
            let mut fields = fields;
            if refusal == ContentRefusal::Stale
                && let Some(id) = was
                && let Ok(content) = stored(&contents, id.0).await
            {
                // The form now carries the stored version, so saving again replaces it.
                fields.row_version = content.row_version;
            }
            let refused = Some(t.get(refusal_key(refusal)));
            form(&state, &session, kind, was, fields, refused, UNPROCESSABLE).await
        }
        Err(ContentError::Busy | ContentError::Unavailable(_)) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

const UNPROCESSABLE: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;

/// Fields of the remove button.
#[derive(Deserialize)]
pub(crate) struct RemoveFields {
    csrf: String,
    #[serde(default)]
    row_version: i64,
}

/// `POST /equipe/conteudo/{id}/remover`: takes a content down.
pub(crate) async fn remove(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<RemoveFields>,
) -> Response {
    let (session, contents) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let command = ContentCommand::Remove {
        id: ContentId(id),
        row_version: fields.row_version,
    };
    match apply(&state, &contents, &session, command).await {
        Ok(()) => Redirect::to("/equipe/conteudo?feito=removido").into_response(),
        Err(ContentError::Refused(ContentRefusal::NotFound)) => {
            StatusCode::NOT_FOUND.into_response()
        }
        Err(ContentError::Refused(_)) => {
            // Someone changed it meanwhile: the form shows what it says now.
            Redirect::to(&format!("/equipe/conteudo/{id}")).into_response()
        }
        Err(ContentError::Busy | ContentError::Unavailable(_)) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// `POST /equipe/conteudo/previa`: the title and text as the reader will see them
/// (spec, item 8). Nothing is stored.
pub(crate) async fn preview(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<ContentFields>,
) -> Response {
    let (session, _) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    // The preview shows what saving would store, so a text past the limit is refused the
    // same way rather than rendered.
    let html = match ContentText::new(&fields.text) {
        Ok(text) => markdown_html(text.as_str()),
        Err(error) => {
            return (StatusCode::UNPROCESSABLE_ENTITY, t.get(field_key(error))).into_response();
        }
    };
    render(&ContentPreview {
        t,
        title: fields.title.trim().to_owned(),
        html,
    })
    .into_response()
}

async fn apply(
    state: &AppState,
    contents: &Arc<dyn ContentLibrary>,
    session: &ActiveSession,
    command: ContentCommand,
) -> Result<(), ContentError> {
    let library = Arc::clone(contents);
    let actor = session.identity.id;
    tokio::task::spawn_blocking(move || library.change(actor, command).map(|_| ()))
        .await
        .map_err(|error| ContentError::Unavailable(error.to_string()))??;
    // Any change may touch a block that every page draws.
    crate::contents_shown::refresh_site_blocks(state).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(kind: &str) -> ContentFields {
        ContentFields {
            kind: kind.to_owned(),
            title: " Horário de fim de ano ".to_owned(),
            text: "Fechados de **24 a 26**.".to_owned(),
            audience: "opac".to_owned(),
            published: "2026-12-05".to_owned(),
            ..ContentFields::default()
        }
    }

    #[test]
    fn a_news_item_needs_its_publication_day_and_a_page_has_none() {
        let news = draft(ContentKind::News, &fields("news")).ok().unwrap();
        assert_eq!(news.title.as_str(), "Horário de fim de ano");
        assert_eq!(
            news.dates,
            ContentDates::News {
                published: jiff::civil::date(2026, 12, 5),
                expires: None
            }
        );
        let page = draft(ContentKind::Page, &fields("page")).ok().unwrap();
        assert_eq!(page.dates, ContentDates::Page);
        let mut undated = fields("news");
        undated.published = String::new();
        assert!(matches!(
            draft(ContentKind::News, &undated),
            Err(Typed::Day)
        ));
    }

    #[test]
    fn a_block_takes_its_place_and_its_place_s_audience() {
        let mut fields = fields("block");
        fields.place = "staff_home".to_owned();
        let block = draft(ContentKind::Block, &fields).ok().unwrap();
        assert_eq!(block.dates, ContentDates::Block(BlockPlace::StaffHome));
        assert_eq!(block.audience, ContentAudience::Staff);
        fields.place = "sidebar".to_owned();
        assert!(matches!(
            draft(ContentKind::Block, &fields),
            Err(Typed::Malformed)
        ));
        // The footer shows only blocks for every branch (appearance.md, item 11).
        fields.place = "opac_footer".to_owned();
        fields.branch = "3".to_owned();
        assert!(matches!(
            draft(ContentKind::Block, &fields),
            Err(Typed::Field(ContentFieldError::BlockBranch))
        ));
    }

    #[test]
    fn typed_fields_are_refused_with_their_rule() {
        let mut early = fields("news");
        early.expires = "2026-12-04".to_owned();
        assert!(matches!(
            draft(ContentKind::News, &early),
            Err(Typed::Field(ContentFieldError::ExpiresBeforePublished))
        ));
        let mut position = fields("page");
        position.position = "0".to_owned();
        assert!(matches!(
            draft(ContentKind::Page, &position),
            Err(Typed::Field(ContentFieldError::Position))
        ));
        position.position = "dez".to_owned();
        assert!(matches!(
            draft(ContentKind::Page, &position),
            Err(Typed::Field(ContentFieldError::Position))
        ));
        let mut audience = fields("page");
        audience.audience = "slip".to_owned();
        assert!(matches!(
            draft(ContentKind::Page, &audience),
            Err(Typed::Malformed)
        ));
        let mut day = fields("news");
        day.published = "05/12/2026".to_owned();
        assert!(matches!(draft(ContentKind::News, &day), Err(Typed::Day)));
    }

    #[test]
    fn every_key_the_pages_use_is_translated() {
        for lang in [I18n::english().unwrap(), I18n::portuguese().unwrap()] {
            for audience in ContentAudience::ALL {
                assert!(lang.has(audience_key(audience)));
            }
            for status in [
                ContentStatus::Scheduled,
                ContentStatus::Published,
                ContentStatus::Expired,
            ] {
                assert!(lang.has(status_key(status).0));
            }
            for error in [
                ContentFieldError::TitleEmpty,
                ContentFieldError::TitleTooLong,
                ContentFieldError::TitleControl,
                ContentFieldError::TextEmpty,
                ContentFieldError::TextTooLong,
                ContentFieldError::Position,
                ContentFieldError::ExpiresBeforePublished,
                ContentFieldError::BlockBranch,
            ] {
                assert!(lang.has(field_key(error)));
            }
            for place in BlockPlace::ALL {
                assert!(lang.has(place_key(place)));
            }
            for key in [
                "contents-new-block",
                "contents-blocks",
                "contents-none-blocks",
                "contents-new-block-title",
                "contents-edit-block-title",
                "contents-field-place",
                "contents-place-hint",
            ] {
                assert!(lang.has(key), "{key}");
            }
            for refusal in [
                ContentRefusal::Full,
                ContentRefusal::Stale,
                ContentRefusal::UnknownBranch,
            ] {
                assert!(lang.has(refusal_key(refusal)));
            }
        }
    }

    #[test]
    fn a_news_period_reads_as_one_phrase() {
        let english = I18n::english().unwrap();
        let first = jiff::civil::date(2026, 12, 1);
        let last = jiff::civil::date(2027, 1, 6);
        let open = period(&english, first, None);
        assert!(open.starts_with("From ") && open.contains(&shown(&english, first)));
        let closed = period(&english, first, Some(last));
        assert_eq!(
            closed,
            format!("{} – {}", shown(&english, first), shown(&english, last))
        );
        let portuguese = I18n::portuguese().unwrap();
        assert!(period(&portuguese, first, None).starts_with("A partir de "));
    }
}
