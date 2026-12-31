// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages that write the news, pages and home page blocks
//! (docs/specs/interface/news-and-pages.md, items 1 to 9; appearance.md, item 12).

use std::sync::Arc;

use std::collections::{BTreeMap, HashMap};

use axum::Form;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::catalog::Named;
use elzevir_app::content_translations::WrittenLanguage;
use elzevir_app::contents::{
    BlockPlace, Content, ContentAudience, ContentBody, ContentCommand, ContentDates, ContentDraft,
    ContentError, ContentFieldError, ContentFormat, ContentId, ContentKind, ContentLibrary,
    ContentOutput, ContentRefusal, ContentStatus, ContentText, ContentTitle, PageLinks,
    PageReaders, PageState, Position, listed,
};
use elzevir_app::page_address::PageSlug;
use elzevir_app::page_document::{
    BlockType, DocumentProblem, DocumentRefusal, PageDocument, TypedBlock,
};
use elzevir_app::page_history::PageVersion;
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::language::Language;
use elzevir_web_templates::{
    ContentChoice, ContentPreview, ContentPreviewFrame, ContentRow, ContentTab, I18n,
    PageStateForm, StaffContentForm, StaffContents,
};
use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::Deserialize;

use crate::content_blocks::{self, Edit, PageChoice};
use crate::content_history;
use crate::content_translation;
use crate::contents_shown::Drawn;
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
        return Err(Box::new(crate::refusal::lacks(&[Permission::NewsAndPages])));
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
        BlockPlace::OpacMaintenance => "contents-place-opac-maintenance",
        BlockPlace::OpacNoResults => "contents-place-opac-no-results",
        BlockPlace::StaffHome => "contents-place-staff-home",
        BlockPlace::StaffSignIn => "contents-place-staff-sign-in",
        BlockPlace::RoutingSlip => "contents-place-routing-slip",
    }
}

/// The Fluent key and pill class of a status.
const fn status_key(status: ContentStatus) -> (&'static str, &'static str) {
    match status {
        ContentStatus::Draft => ("contents-status-draft", "status-draft"),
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
        ContentFieldError::FooterPage => "contents-error-footer",
        ContentFieldError::SlugTooLong => "contents-error-slug-long",
        ContentFieldError::SlugCharacters => "contents-error-slug-characters",
        ContentFieldError::SlugDigits => "contents-error-slug-digits",
        ContentFieldError::BlocksNotHere => "contents-error-blocks-here",
        ContentFieldError::FooterBlocks => "contents-error-footer-blocks",
    }
}

const fn refusal_key(refusal: ContentRefusal) -> &'static str {
    match refusal {
        ContentRefusal::Full => "contents-error-full",
        ContentRefusal::Stale | ContentRefusal::NotFound => "contents-error-stale",
        ContentRefusal::UnknownBranch => "contents-error-branch",
        ContentRefusal::BlocksNotHere => "contents-error-blocks-here",
        ContentRefusal::ImagesFull => "contents-error-images-full",
        ContentRefusal::SlugTaken => "contents-error-slug-taken",
        ContentRefusal::MissingImage { .. } => "contents-error-missing-image",
        ContentRefusal::MissingBranch { .. } => "contents-error-missing-branch",
    }
}

/// Why the store refused a content, as shown; a missing image or branch names its block.
pub(crate) fn refusal_text(t: &I18n, refusal: ContentRefusal) -> String {
    match refusal {
        ContentRefusal::MissingImage { block } | ContentRefusal::MissingBranch { block } => {
            t.get_with(refusal_key(refusal), "number", &block.to_string())
        }
        _ => t.get(refusal_key(refusal)),
    }
}

/// Reads off the async runtime; `None` when storage failed.
async fn read<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, ContentError> + Send + 'static,
) -> Option<T> {
    tokio::task::spawn_blocking(work).await.ok()?.ok()
}

/// The pages a button may go to, for the editor of a content for `audience`: each marked
/// shown when it is published today and on the same interface (page-builder.md, item 12).
async fn page_choices(state: &AppState, audience: &str) -> Vec<PageChoice> {
    let Some(library) = state.contents.clone() else {
        return Vec::new();
    };
    let on = today(state);
    let on_opac = ContentAudience::from_name(audience).is_none_or(ContentAudience::on_opac);
    // The error is the store's to log; the editor then offers no page.
    let contents = tokio::task::spawn_blocking(move || library.contents())
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default();
    contents
        .iter()
        .filter(|content| content.draft.dates.kind() == ContentKind::Page)
        .map(|content| {
            let audience = content.draft.audience;
            let same_side = if on_opac {
                audience.on_opac()
            } else {
                audience.on_staff()
            };
            PageChoice {
                id: content.id.0,
                title: content.draft.title.as_str().to_owned(),
                shown: same_side && content.draft.dates.status(on) == ContentStatus::Published,
            }
        })
        .collect()
}

/// The branches, by name; an unreadable catalog leaves only "every branch".
async fn branches(state: &AppState) -> Vec<Named<BranchId>> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    match tokio::task::spawn_blocking(move || catalog.codes()).await {
        Ok(Ok(codes)) => codes.branches,
        Ok(Err(_)) | Err(_) => Vec::new(),
    }
}

/// What the list needs to draw a row: the texts, the branches, today and the library's
/// time zone.
struct RowContext<'a> {
    t: &'a I18n,
    branches: &'a [Named<BranchId>],
    on: Date,
    zone: &'a TimeZone,
    /// The other languages each content is written in.
    written: &'a HashMap<ContentId, Vec<WrittenLanguage>>,
}

fn row(drawn: &RowContext<'_>, content: &Content) -> ContentRow {
    let RowContext {
        t,
        branches,
        on,
        zone,
        written,
    } = *drawn;
    let status = Some(status_key(content.draft.dates.status(on)));
    let (period, status) = match content.draft.dates {
        ContentDates::News { published, expires } => (period(t, published, expires), status),
        ContentDates::Page {
            first: Some(first),
            last,
            ..
        } => (period(t, first, last), status),
        ContentDates::Page {
            first: None,
            last: Some(last),
            ..
        } => (
            t.get_with("contents-period-until", "until", &shown(t, last)),
            status,
        ),
        ContentDates::Page { .. } => (String::new(), status),
        ContentDates::Block(_) => (String::new(), None),
    };
    let audience_key = match content.draft.dates {
        ContentDates::Block(place) => place_key(place),
        ContentDates::News { .. } | ContentDates::Page { .. } => {
            audience_key(content.draft.audience)
        }
    };
    let id = content.id.0;
    let (links, view, duplicate) = match content.draft.dates {
        ContentDates::Page { links, .. } => (
            page_keys(links, content.draft.dates.restricted()),
            Some(view_url(content, on)),
            Some(format!("/equipe/conteudo/{id}/duplicar")),
        ),
        ContentDates::News { .. } => (Vec::new(), Some(view_url(content, on)), None),
        ContentDates::Block(_) => (Vec::new(), None, None),
    };
    ContentRow {
        url: format!("/equipe/conteudo/{id}"),
        address: crate::contents_shown::page_address(content),
        title: content.draft.title.as_str().to_owned(),
        audience_key,
        branch: content.draft.branch.map(|id| branch_name(branches, id)),
        position: content.draft.position.map(Position::get),
        period,
        status,
        links,
        author: content.author.clone(),
        changed: shown(t, content.updated_at.to_zoned(zone.clone()).date()),
        view,
        duplicate,
        languages: written.get(&content.id).map_or_else(Vec::new, |written| {
            content_translation::listed(content.id, written)
        }),
    }
}

/// Fluent keys of where a page is linked and of who reads it; a page linked nowhere is
/// standalone (page-builder.md, item 8; docs/specs/opac/restricted-pages.md, item 6).
fn page_keys(links: PageLinks, restricted: bool) -> Vec<&'static str> {
    let mut keys = Vec::new();
    if links.home {
        keys.push("contents-link-home");
    }
    if links.footer {
        keys.push("contents-link-footer");
    }
    if keys.is_empty() {
        keys.push("contents-link-standalone");
    }
    if restricted {
        keys.push("contents-restricted");
    }
    keys
}

/// Where "View" opens a news item or page: where readers see it when it is published,
/// otherwise the editor's preview (page-builder.md, item 8).
fn view_url(content: &Content, on: Date) -> String {
    match content.draft.dates.status(on) {
        ContentStatus::Published => crate::contents_shown::reader_url(content),
        ContentStatus::Draft | ContentStatus::Scheduled | ContentStatus::Expired => {
            format!("/equipe/conteudo/{}/ver", content.id.0)
        }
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

/// Query string of the list: the tab, its filter, and what the last change did
/// (page-builder.md, item 8).
#[derive(Deserialize)]
pub(crate) struct ListParams {
    #[serde(default)]
    feito: Option<String>,
    #[serde(default)]
    tab: Option<String>,
    /// Title words: each must start a word of the title.
    #[serde(default)]
    q: String,
    /// Present when "Show expired" is ticked.
    #[serde(default)]
    expiradas: Option<String>,
}

/// The kind of content a tab lists.
const fn tab_kind(tab: ContentTab) -> ContentKind {
    match tab {
        ContentTab::News => ContentKind::News,
        ContentTab::Pages => ContentKind::Page,
        ContentTab::Areas => ContentKind::Block,
    }
}

/// What the last change did, as shown at the top of the list.
fn list_notice(t: &I18n, done: Option<&str>) -> Option<String> {
    let key = match done? {
        "salvo" => "contents-saved",
        "publicado" => "contents-published",
        "rascunho" => "contents-unpublished",
        "removido" => "contents-removed",
        _ => return None,
    };
    Some(t.get(key))
}

/// `GET /equipe/conteudo`: one tab of the news, the pages and the site areas, filtered
/// by title on the server (page-builder.md, item 8).
pub(crate) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ListParams>,
) -> Response {
    let (session, contents) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let everything = move || Ok((contents.contents()?, contents.written_languages()?));
    let Some((stored, written)) = read(everything).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let branches = branches(&state).await;
    let t = &state.inner.i18n;
    let on = today(&state);
    let tab = params
        .tab
        .as_deref()
        .and_then(ContentTab::from_name)
        .unwrap_or(ContentTab::News);
    // Site areas have no window, so nothing of theirs is ever expired.
    let show_expired = params.expiradas.is_some() || tab == ContentTab::Areas;
    let context = RowContext {
        t,
        branches: &branches,
        on,
        zone: &state.inner.config.time_zone,
        written: &written,
    };
    let in_tab: Vec<&Content> = stored
        .iter()
        .filter(|content| content.draft.dates.kind() == tab_kind(tab))
        .collect();
    let rows = in_tab
        .iter()
        .filter(|content| listed(content, on, show_expired, &params.q))
        .map(|content| row(&context, content))
        .collect();
    render(&StaffContents {
        t,
        csrf: &session.csrf,
        tab,
        rows,
        total: in_tab.len(),
        closure_branches: if tab == ContentTab::News
            && state.calendar.is_some()
            && session.identity.can(Permission::CirculationPolicy)
        {
            branches
                .iter()
                .map(|branch| ContentChoice {
                    value: branch.id.0.to_string(),
                    label: branch.name.clone(),
                    selected: false,
                })
                .collect()
        } else {
            Vec::new()
        },
        words: params.q.trim().to_owned(),
        show_expired: params.expiradas.is_some(),
        notice: list_notice(t, params.feito.as_deref()),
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
    pub(crate) row_version: i64,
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
    /// `publish` when "Publish" was pressed (page-builder.md, item 3).
    #[serde(default)]
    action: String,
    /// `1` when the page is ticked for its home's list.
    #[serde(default)]
    on_home: String,
    /// `1` when the page is ticked for the footer links.
    #[serde(default)]
    in_footer: String,
    /// `1` when only who signed in reads the page on the OPAC.
    #[serde(default)]
    restricted: String,
    /// `markdown` or `blocks` (page-builder.md, item 10).
    #[serde(default)]
    format: String,
    /// The editor button pressed, other than saving (page-builder.md, items 17 and 18).
    #[serde(default)]
    op: String,
    /// The blocks typed, read from their own fields.
    #[serde(skip)]
    blocks: Vec<TypedBlock>,
    /// The type picked beside each "Add block".
    #[serde(skip)]
    adding: BTreeMap<usize, String>,
    /// The block the editor opens when the form is drawn again: the one a button moved or
    /// added, or the one a refusal names (page-builder.md, item 20).
    #[serde(skip)]
    open: Option<usize>,
}

impl ContentFields {
    /// The fields with the editor opening `block`, when there is one to open.
    pub(crate) fn opening(mut self, block: Option<usize>) -> Self {
        if block.is_some() {
            self.open = block;
        }
        self
    }

    /// Reads a posted form, with its blocks.
    pub(crate) fn posted(body: &[u8]) -> Result<Self, StatusCode> {
        let posted = content_blocks::posted::<Self>(body)?;
        Ok(Self {
            blocks: posted.blocks,
            adding: posted.adding,
            ..posted.fields
        })
    }

    /// The title typed.
    pub(crate) fn title(&self) -> &str {
        &self.title
    }

    /// The form's token.
    pub(crate) fn csrf(&self) -> &str {
        &self.csrf
    }

    /// The version the form was opened with.
    pub(crate) const fn row_version(&self) -> i64 {
        self.row_version
    }

    /// These fields, to be saved over `row_version`.
    pub(crate) fn over_version(mut self, row_version: i64) -> Self {
        self.row_version = row_version;
        self
    }

    /// The title and the text typed, with everything else as in `content`: what a text in
    /// another language may change.
    pub(crate) fn over(self, content: Self) -> Self {
        Self {
            csrf: self.csrf,
            row_version: self.row_version,
            title: self.title,
            text: self.text,
            format: self.format,
            op: self.op,
            blocks: self.blocks,
            adding: self.adding,
            open: self.open,
            ..content
        }
    }

    /// Whether the form holds blocks.
    fn in_blocks(&self) -> bool {
        self.format == ContentFormat::Blocks.as_str()
    }
}

/// Why the typed fields are no content: a field's rule, or a day that is no date.
#[derive(Clone, Copy)]
pub(crate) enum Typed {
    Field(ContentFieldError),
    Document(DocumentRefusal),
    Day,
    Malformed,
}

/// Why the typed fields were refused, as shown; `None` for a form no page sends.
pub(crate) fn typed_refusal(t: &I18n, typed: Typed) -> Option<String> {
    match typed {
        Typed::Field(error) => Some(t.get(field_key(error))),
        Typed::Document(refusal) => {
            content_blocks::refusal_text(t, refusal, |error| t.get(field_key(error)))
        }
        Typed::Day => Some(t.get("contents-error-date")),
        Typed::Malformed => None,
    }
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

/// The text typed: Markdown, or a page's blocks.
pub(crate) fn typed_body(fields: &ContentFields) -> Result<ContentBody, Typed> {
    match ContentFormat::from_name(&fields.format).unwrap_or(ContentFormat::Markdown) {
        ContentFormat::Markdown => ContentText::new(&fields.text)
            .map(ContentBody::Markdown)
            .map_err(Typed::Field),
        ContentFormat::Blocks => PageDocument::typed(&fields.blocks)
            .map(ContentBody::Blocks)
            .map_err(|refusal| match refusal.problem {
                DocumentProblem::UnknownType | DocumentProblem::UnknownChoice => Typed::Malformed,
                _ => Typed::Document(refusal),
            }),
    }
}

/// Refuses HTML that is new or changed when the operator may not write it (page-builder.md,
/// item 38); `kept` is what the content already says.
pub(crate) fn may_write(
    session: &ActiveSession,
    typed: &ContentBody,
    kept: &[&ContentBody],
) -> Result<(), Typed> {
    let ContentBody::Blocks(document) = typed else {
        return Ok(());
    };
    if session.identity.can(Permission::OpacStyle) {
        return Ok(());
    }
    let kept: Vec<&PageDocument> = kept
        .iter()
        .filter_map(|body| match body {
            ContentBody::Blocks(document) => Some(document),
            ContentBody::Markdown(_) => None,
        })
        .collect();
    document.without_new_html(&kept).map_err(Typed::Document)
}

/// The draft the fields describe for a content of `kind`; a page takes `state`.
fn draft(
    kind: ContentKind,
    state: PageState,
    fields: &ContentFields,
) -> Result<ContentDraft, Typed> {
    let title = ContentTitle::new(&fields.title).map_err(Typed::Field)?;
    let body = typed_body(fields)?;
    let dates = match kind {
        ContentKind::News => {
            let published = typed_day(&fields.published)?.ok_or(Typed::Day)?;
            ContentDates::news(published, typed_day(&fields.expires)?).map_err(Typed::Field)?
        }
        ContentKind::Page => ContentDates::page(
            state,
            typed_day(&fields.published)?,
            typed_day(&fields.expires)?,
            PageLinks {
                home: !fields.on_home.is_empty(),
                footer: !fields.in_footer.is_empty(),
            },
        )
        .map_err(Typed::Field)?,
        ContentKind::Block => {
            ContentDates::Block(BlockPlace::from_name(&fields.place).ok_or(Typed::Malformed)?)
        }
    };
    body.takes(&dates).map_err(Typed::Field)?;
    let audience = match dates {
        // A block has no audience field: its place decides it.
        ContentDates::Block(place) => place.audience(),
        ContentDates::News { .. } | ContentDates::Page { .. } => {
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
    // A page the OPAC does not show has no readers there to choose.
    let dates = if audience.on_opac() && !fields.restricted.is_empty() {
        dates.read_by(PageReaders::SignedIn)
    } else {
        dates
    };
    dates
        .linked_as_shown(audience, branch)
        .map_err(Typed::Field)?;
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
        body,
        audience,
        branch,
        position,
    })
}

/// What a content's form is about: its kind, its number once stored, and a page's
/// stored state (a new page is a draft).
#[derive(Clone, Copy)]
pub(crate) struct Subject {
    kind: ContentKind,
    pub(crate) id: Option<ContentId>,
    state: PageState,
    /// The language the form writes in, when it is not the content's own text
    /// (docs/specs/opac/language.md, item 16).
    pub(crate) language: Option<Language>,
}

impl Subject {
    /// The same content, with the form writing its text in `language`.
    pub(crate) const fn written_in(mut self, language: Language) -> Self {
        self.language = Some(language);
        self
    }

    /// Where the form posts.
    fn action(self) -> String {
        match (self.id, self.language) {
            (None, _) => "/equipe/conteudo".to_owned(),
            (Some(id), None) => format!("/equipe/conteudo/{}", id.0),
            (Some(id), Some(language)) => content_translation::address(id, language),
        }
    }

    /// Where the remove button posts; `None` while there is nothing to remove.
    fn remove(self, row_version: i64) -> Option<String> {
        let nothing = self.id.is_none() || (self.language.is_some() && row_version == 0);
        (!nothing).then(|| format!("{}/remover", self.action()))
    }

    /// What a page's form offers for its state; a text in another language follows the
    /// page's.
    fn page_state(self) -> Option<PageStateForm> {
        if self.kind != ContentKind::Page || self.language.is_some() {
            return None;
        }
        Some(match (self.state, self.id) {
            (PageState::Published, Some(id)) => PageStateForm::Published {
                unpublish: format!("/equipe/conteudo/{}/estado", id.0),
            },
            (PageState::Published | PageState::Draft, _) => PageStateForm::Draft,
        })
    }

    fn heading_key(self) -> &'static str {
        match (self.kind, self.id.is_some()) {
            (ContentKind::News, false) => "contents-new-news-title",
            (ContentKind::News, true) => "contents-edit-news-title",
            (ContentKind::Page, false) => "contents-new-page-title",
            (ContentKind::Page, true) => "contents-edit-page-title",
            (ContentKind::Block, false) => "contents-new-block-title",
            (ContentKind::Block, true) => "contents-edit-block-title",
        }
    }

    pub(crate) fn of(content: &Content) -> Self {
        let state = match content.draft.dates {
            ContentDates::Page { state, .. } => state,
            ContentDates::News { .. } | ContentDates::Block(_) => PageState::Draft,
        };
        Self {
            kind: content.draft.dates.kind(),
            id: Some(content.id),
            state,
            language: None,
        }
    }

    const fn new(kind: ContentKind) -> Self {
        Self {
            kind,
            id: None,
            state: PageState::Draft,
            language: None,
        }
    }
}

/// How a page reaches readers, as the form's sentences (page-builder.md, item 9).
fn reach(t: &I18n, subject: Subject, fields: &ContentFields, prefix: &str) -> Vec<String> {
    if subject.kind != ContentKind::Page || subject.language.is_some() {
        return Vec::new();
    }
    if subject.state == PageState::Draft {
        return vec![t.get("contents-reach-draft")];
    }
    let mut sentences = Vec::new();
    let slug = fields.slug.trim();
    if !slug.is_empty() {
        let address = format!("{prefix}{slug}");
        sentences.push(t.get_with("contents-reach-address", "address", &address));
    }
    let (home, footer) = (!fields.on_home.is_empty(), !fields.in_footer.is_empty());
    if home {
        sentences.push(t.get("contents-reach-home"));
    }
    if footer {
        sentences.push(t.get("contents-reach-footer"));
    }
    if !home && !footer {
        sentences.push(t.get("contents-reach-standalone"));
    }
    if !fields.restricted.is_empty() {
        sentences.push(t.get("contents-reach-restricted"));
    }
    sentences
}

/// The form showing `fields` for `subject`.
/// What the form says above its fields.
pub(crate) enum Said {
    Nothing,
    /// A calendar suggestion that has never been saved.
    Closure,
    /// Why the last change was refused.
    Refused(String),
    /// What the last change did.
    Done(String),
}

/// The branch choice of the form: every branch, then each branch, with `chosen` ticked.
fn branch_choices(t: &I18n, branches: &[Named<BranchId>], chosen: &str) -> Vec<ContentChoice> {
    let mut choices = vec![ContentChoice {
        value: String::new(),
        label: t.get("contents-every-branch"),
        selected: chosen.is_empty(),
    }];
    choices.extend(branches.iter().map(|branch| ContentChoice {
        selected: chosen == branch.id.0.to_string(),
        value: branch.id.0.to_string(),
        label: branch.name.clone(),
    }));
    choices
}

pub(crate) async fn form(
    state: &AppState,
    session: &ActiveSession,
    subject: Subject,
    fields: ContentFields,
    said: Said,
    status: StatusCode,
) -> Response {
    let branches = branches(state).await;
    form_with_branches(state, session, subject, fields, said, status, &branches).await
}

// Keep the choice list and suggested title on the same branch snapshot.
async fn form_with_branches(
    state: &AppState,
    session: &ActiveSession,
    subject: Subject,
    fields: ContentFields,
    said: Said,
    status: StatusCode,
    branches: &[Named<BranchId>],
) -> Response {
    let Subject { kind, id, .. } = subject;
    let review_closure = matches!(said, Said::Closure);
    let (refused, notice) = match said {
        Said::Closure => (None, Some(state.inner.i18n.get("contents-closure-review"))),
        Said::Nothing => (None, None),
        Said::Refused(why) => (Some(why), None),
        Said::Done(what) => (None, Some(what)),
    };
    let in_blocks = fields.in_blocks();
    let blocks = fields.blocks.clone();
    let taken = taken_types(kind, &fields.place);
    let pages = if in_blocks {
        page_choices(state, &links_audience(kind, &fields)).await
    } else {
        Vec::new()
    };
    let offers = crate::content_showcase::offered(state, in_blocks, taken).await;
    // The history is the page's own text's.
    let versions_of = id.filter(|_| subject.language.is_none());
    let (history, history_title) = content_history::of_form(state, kind, versions_of).await;
    let languages = content_translation::of_form(state, subject).await;
    let t = &state.inner.i18n;
    let branch_choices = branch_choices(t, branches, fields.branch.trim());
    let address_prefix = if fields.audience == ContentAudience::Staff.as_str() {
        "/equipe/pagina/"
    } else {
        "/page/"
    };
    let page = StaffContentForm {
        closure_confirmation: review_closure.then(|| t.get("contents-closure-confirm")),
        t,
        csrf: &session.csrf,
        kind: kind.as_str(),
        heading_key: subject.heading_key(),
        action: subject.action(),
        remove: subject.remove(fields.row_version),
        languages,
        row_version: fields.row_version,
        audiences: ContentAudience::ALL
            .into_iter()
            .map(|audience| ContentChoice {
                value: audience.as_str().to_owned(),
                label: t.get(audience_key(audience)),
                selected: audience.as_str() == fields.audience,
            })
            .collect(),
        // An entry in blocks may move only where blocks go (page-builder.md, item 32).
        places: BlockPlace::ALL
            .into_iter()
            .filter(|place| !in_blocks || place.takes_blocks())
            .map(|place| ContentChoice {
                value: place.as_str().to_owned(),
                label: t.get(place_key(place)),
                selected: place.as_str() == fields.place,
            })
            .collect(),
        branches: branch_choices,
        address_prefix,
        page_state: subject.page_state(),
        on_home: !fields.on_home.is_empty(),
        in_footer: !fields.in_footer.is_empty(),
        restricted: !fields.restricted.is_empty(),
        reach: reach(t, subject, &fields, address_prefix),
        title: fields.title,
        text: fields.text,
        slug: fields.slug,
        position: fields.position,
        published: fields.published,
        expires: fields.expires,
        refused,
        notice,
        format: if in_blocks {
            ContentFormat::Blocks.as_str()
        } else {
            ContentFormat::Markdown.as_str()
        },
        blocks: content_blocks::block_forms(t, &blocks, &pages, branches, &offers),
        editor: content_blocks::editor_texts(t, fields.open),
        block_types: content_blocks::block_types(t, taken),
        block_kinds: content_blocks::block_kinds(t, taken),
        new_blocks: if in_blocks {
            content_blocks::new_blocks(t, taken, &pages, branches, &offers)
        } else {
            Vec::new()
        },
        can_convert: !in_blocks && !taken.is_empty(),
        history,
        history_title,
    };
    (status, render(&page)).into_response()
}

/// The block types a content of `kind` may be written in; an area entry's are its
/// place's (page-builder.md, item 32), and news takes none.
fn taken_types(kind: ContentKind, place: &str) -> &'static [BlockType] {
    match kind {
        ContentKind::Page => &BlockType::ALL,
        ContentKind::Block => BlockPlace::from_name(place).map_or(&[], BlockPlace::block_types),
        ContentKind::News => &[],
    }
}

/// Whose pages a content's buttons may lead to: a page's audience, or an area entry's
/// place's.
fn links_audience(kind: ContentKind, fields: &ContentFields) -> String {
    match (kind, BlockPlace::from_name(&fields.place)) {
        (ContentKind::Block, Some(place)) => place.audience().as_str().to_owned(),
        _ => fields.audience.clone(),
    }
}

/// Query string of a new form.
#[derive(Deserialize)]
pub(crate) struct NewParams {
    #[serde(default)]
    kind: String,
    closure_branch: Option<i64>,
    #[serde(default)]
    closed_from: String,
    #[serde(default)]
    closed_through: String,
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
    if params.closure_branch.is_some()
        || !params.closed_from.is_empty()
        || !params.closed_through.is_empty()
    {
        if kind != ContentKind::News {
            return StatusCode::BAD_REQUEST.into_response();
        }
        return closure_news(&state, &headers, &session, params)
            .await
            .into_response();
    }
    // A news item starts today; a page starts with no window, in its home's list, as
    // every page did before (page-builder.md, items 4 and 5).
    let page = kind == ContentKind::Page;
    let fields = ContentFields {
        audience: ContentAudience::Opac.as_str().to_owned(),
        place: BlockPlace::OpacHome.as_str().to_owned(),
        published: if page {
            String::new()
        } else {
            today(&state).to_string()
        },
        on_home: if page { "1".to_owned() } else { String::new() },
        ..ContentFields::default()
    };
    form(
        &state,
        &session,
        Subject::new(kind),
        fields,
        Said::Nothing,
        StatusCode::OK,
    )
    .await
}

/// Read only the closing dates. Holiday titles and descriptions can contain
/// staff notes and must never enter a public announcement.
async fn closure_news(
    state: &AppState,
    headers: &HeaderMap,
    session: &ActiveSession,
    params: NewParams,
) -> Result<Response, StatusCode> {
    use StatusCode as Status;
    let operator = session.identity.clone();
    if !operator.can(Permission::CirculationPolicy) {
        return Err(Status::FORBIDDEN);
    }
    let book = state.calendar.clone().ok_or(Status::NOT_FOUND)?;
    let branch = BranchId(params.closure_branch.ok_or(Status::BAD_REQUEST)?);
    let parse = |value: &str| value.parse::<Date>().map_err(|_| Status::BAD_REQUEST);
    let first = parse(&params.closed_from)?;
    let last = if params.closed_through.is_empty() {
        first
    } else {
        parse(&params.closed_through)?
    };
    let directory = Arc::clone(&state.inner.staff);
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let (branches, calendar) = tokio::task::spawn_blocking(move || {
        let check_grants = || {
            let account = directory
                .by_login(&operator.login)
                .map_err(|_| Status::SERVICE_UNAVAILABLE)?
                .ok_or(Status::FORBIDDEN)?;
            if !account.active
                || account.id != operator.id
                || account.login != operator.login
                || ![
                    Permission::StaffInterface,
                    Permission::CirculationPolicy,
                    Permission::NewsAndPages,
                ]
                .iter()
                .all(|p| operator.can(*p) && account.permissions.contains(p))
            {
                return Err(Status::FORBIDDEN);
            }
            Ok(())
        };
        check_grants()?;
        let branches = catalog
            .codes()
            .map_err(|_| Status::SERVICE_UNAVAILABLE)?
            .branches;
        if !branches.iter().any(|entry| entry.id == branch) {
            return Err(Status::NOT_FOUND);
        }
        let calendar = book
            .calendar(branch)
            .map_err(|_| Status::SERVICE_UNAVAILABLE)?;
        check_grants()?;
        Ok((branches, calendar))
    })
    .await
    .map_err(|_| Status::SERVICE_UNAVAILABLE)??;
    let on = today(state);
    let t = &state.inner.i18n;
    let mut fields = ContentFields {
        audience: ContentAudience::Opac.as_str().to_owned(),
        branch: branch.0.to_string(),
        published: on.to_string(),
        ..ContentFields::default()
    };
    let (said, status) = if elzevir_app::contents::closed_for_news(&calendar, on, first, last) {
        let name = branch_name(&branches, branch);
        let title = t.get_with("contents-closure-title", "branch", &name);
        ContentTitle::new(&title).map_err(|_| Status::UNPROCESSABLE_ENTITY)?;
        fields.title = title;
        fields.text = closure_text(t, first, last);
        fields.expires = last.to_string();
        (Said::Closure, Status::OK)
    } else {
        (
            Said::Refused(t.get("contents-closure-invalid")),
            Status::UNPROCESSABLE_ENTITY,
        )
    };
    let mut response = form_with_branches(
        state,
        session,
        Subject::new(ContentKind::News),
        fields,
        said,
        status,
        &branches,
    )
    .await;
    if current_session(state, headers).is_none_or(|live| live.identity != session.identity) {
        return Err(Status::FORBIDDEN);
    }
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    Ok(response)
}

// Only localized dates enter Markdown. The branch name stays in the escaped title.
fn closure_text(t: &I18n, first: Date, last: Date) -> String {
    if first == last {
        t.get_with("contents-closure-day", "day", &shown(t, first))
    } else {
        t.get_texts(
            "contents-closure-period",
            &[("first", &shown(t, first)), ("last", &shown(t, last))],
        )
    }
}

/// The stored content as the form's fields.
pub(crate) fn fields_of(content: &Content) -> ContentFields {
    let day = |day: Option<Date>| day.map(|day| day.to_string()).unwrap_or_default();
    let (published, expires) = match content.draft.dates {
        ContentDates::News { published, expires } => (published.to_string(), day(expires)),
        ContentDates::Page { first, last, .. } => (day(first), day(last)),
        ContentDates::Block(_) => (String::new(), String::new()),
    };
    let place = match content.draft.dates {
        ContentDates::Block(place) => place,
        ContentDates::News { .. } | ContentDates::Page { .. } => BlockPlace::OpacHome,
    };
    let links = content.draft.dates.links();
    let ticked = |ticked: bool| {
        if ticked {
            "1".to_owned()
        } else {
            String::new()
        }
    };
    ContentFields {
        csrf: String::new(),
        kind: content.draft.dates.kind().as_str().to_owned(),
        row_version: content.row_version,
        title: content.draft.title.as_str().to_owned(),
        text: body_text(&content.draft.body),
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
        action: String::new(),
        on_home: ticked(links.home),
        in_footer: ticked(links.footer),
        restricted: ticked(content.draft.dates.restricted()),
        format: content.draft.body.format().as_str().to_owned(),
        op: String::new(),
        blocks: body_blocks(&content.draft.body),
        adding: BTreeMap::new(),
        open: None,
    }
}

/// The Markdown of a body, as the form holds it; empty for blocks.
fn body_text(body: &ContentBody) -> String {
    body.markdown()
        .map(|text| text.as_str().to_owned())
        .unwrap_or_default()
}

/// The blocks of a body, as the form holds them; none for Markdown.
fn body_blocks(body: &ContentBody) -> Vec<TypedBlock> {
    match body {
        ContentBody::Blocks(document) => document.blocks().iter().map(TypedBlock::from).collect(),
        ContentBody::Markdown(_) => Vec::new(),
    }
}

/// The form's fields with the words of an earlier version put back (page-builder.md,
/// item 35); the rest stays as the page has it, with its current version to save over.
fn restored(fields: ContentFields, version: &PageVersion) -> ContentFields {
    ContentFields {
        title: version.title.as_str().to_owned(),
        text: body_text(&version.body),
        format: version.body.format().as_str().to_owned(),
        blocks: body_blocks(&version.body),
        ..fields
    }
}

/// One stored content, or the answer that ends the request.
pub(crate) async fn stored(
    contents: &Arc<dyn ContentLibrary>,
    id: i64,
) -> Result<Content, Box<Response>> {
    let contents = Arc::clone(contents);
    match tokio::task::spawn_blocking(move || contents.content(ContentId(id))).await {
        Ok(Ok(Some(content))) => Ok(content),
        Ok(Ok(None)) => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        Ok(Err(_)) | Err(_) => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// Query string of the edit form: what the last change did.
#[derive(Deserialize)]
pub(crate) struct EditParams {
    #[serde(default)]
    feito: Option<String>,
    /// An earlier version to put back into the form (page-builder.md, item 35).
    #[serde(default)]
    versao: Option<i64>,
}

/// `GET /equipe/conteudo/{id}`: a stored content to edit.
pub(crate) async fn edit_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<EditParams>,
) -> Response {
    let (session, contents) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let content = match stored(&contents, id).await {
        Ok(content) => content,
        Err(response) => return *response,
    };
    let mut fields = fields_of(&content);
    let t = &state.inner.i18n;
    let mut said = match params.feito.as_deref() {
        Some("duplicado") => Said::Done(t.get("contents-duplicated")),
        done => content_translation::notice(t, done).map_or(Said::Nothing, Said::Done),
    };
    if let Some(number) = params.versao {
        if content.draft.dates.kind() != ContentKind::Page {
            return StatusCode::NOT_FOUND.into_response();
        }
        let version = match content_history::version(&contents, content.id, number).await {
            Ok(version) => version,
            Err(response) => return *response,
        };
        let when = content_history::saved_text(t, &state.inner.config.time_zone, version.saved_at);
        said = Said::Done(t.get_with("contents-history-restored", "when", &when));
        fields = restored(fields, &version);
    }
    form(
        &state,
        &session,
        Subject::of(&content),
        fields,
        said,
        StatusCode::OK,
    )
    .await
}

/// `POST /equipe/conteudo`: creates a content, or redraws its form after an editor
/// button.
pub(crate) async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    match ContentFields::posted(&body) {
        Ok(fields) => save(state, headers, None, fields).await,
        Err(status) => status.into_response(),
    }
}

/// `POST /equipe/conteudo/{id}`: rewrites a content, or redraws its form after an
/// editor button.
pub(crate) async fn update(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    body: Bytes,
) -> Response {
    match ContentFields::posted(&body) {
        Ok(fields) => save(state, headers, Some(id), fields).await,
        Err(status) => status.into_response(),
    }
}

/// Applies an editor button to the fields typed and answers with the form drawn again,
/// saving nothing (page-builder.md, items 17 and 18); the fields come back unchanged when
/// the form was sent to be saved.
pub(crate) async fn edited(
    state: &AppState,
    session: &ActiveSession,
    subject: Subject,
    mut fields: ContentFields,
) -> Result<ContentFields, Response> {
    let edit = match content_blocks::edit(&fields.op, &fields.adding) {
        Ok(Some(edit)) => edit,
        Ok(None) => return Ok(fields),
        Err(status) => return Err(status.into_response()),
    };
    let said = match edit {
        // Only Markdown that may become blocks has the button.
        Edit::Convert
            if !fields.in_blocks() && !taken_types(subject.kind, &fields.place).is_empty() =>
        {
            fields.blocks = vec![TypedBlock {
                kind: BlockType::Text.as_str().to_owned(),
                text: std::mem::take(&mut fields.text),
                ..TypedBlock::default()
            }];
            ContentFormat::Blocks
                .as_str()
                .clone_into(&mut fields.format);
            Said::Nothing
        }
        // An area entry whose place was just changed to a sign-in page, which stays in
        // Markdown (page-builder.md, item 32).
        Edit::Convert if subject.kind == ContentKind::Block && !fields.in_blocks() => {
            Said::Refused(state.inner.i18n.get("contents-error-blocks-here"))
        }
        Edit::Convert => return Err(StatusCode::BAD_REQUEST.into_response()),
        Edit::Move(_) if !fields.in_blocks() => return Err(StatusCode::BAD_REQUEST.into_response()),
        Edit::Move(moved) => match moved.apply(&mut fields.blocks) {
            Ok(()) => {
                fields.open = content_blocks::opened(moved, fields.blocks.len());
                Said::Nothing
            }
            Err(problem) => {
                let refusal = DocumentRefusal {
                    block: None,
                    item: None,
                    problem,
                };
                let t = &state.inner.i18n;
                content_blocks::refusal_text(t, refusal, |error| t.get(field_key(error)))
                    .map_or(Said::Nothing, Said::Refused)
            }
        },
    };
    Err(form(state, session, subject, fields, said, StatusCode::OK).await)
}

/// The block a typed refusal names, which the editor opens when it redraws the form.
pub(crate) fn typed_block(typed: &Typed) -> Option<usize> {
    match typed {
        Typed::Document(DocumentRefusal {
            block: Some((number, _)),
            ..
        }) => Some(*number),
        _ => None,
    }
}

/// The block a store refusal names, which the editor opens when it redraws the form.
pub(crate) fn refused_block(refusal: &ContentRefusal) -> Option<usize> {
    match refusal {
        ContentRefusal::MissingImage { block } | ContentRefusal::MissingBranch { block } => {
            Some(*block)
        }
        _ => None,
    }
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
    let (subject, before) = match id {
        Some(id) => match stored(&contents, id).await {
            Ok(content) => (Subject::of(&content), Some(content.draft.body)),
            Err(response) => return *response,
        },
        None => match ContentKind::from_name(&fields.kind) {
            Some(kind) => (Subject::new(kind), None),
            None => return (StatusCode::BAD_REQUEST, "unknown kind").into_response(),
        },
    };
    let fields = match edited(&state, &session, subject, fields).await {
        Ok(fields) => fields,
        Err(redrawn) => return redrawn,
    };
    let Subject { kind, id: was, .. } = subject;
    // "Publish" publishes; "Save" keeps the page's state, and a new page is a draft
    // (page-builder.md, item 3).
    let publish = kind == ContentKind::Page && fields.action == "publish";
    let page_state = if publish {
        PageState::Published
    } else {
        subject.state
    };
    let t = &state.inner.i18n;
    let draft = match draft(kind, page_state, &fields).and_then(|draft| {
        let kept: Vec<&ContentBody> = before.iter().collect();
        may_write(&session, &draft.body, &kept)?;
        Ok((draft, typed_slug(kind, &fields)?))
    }) {
        Ok(draft) => draft,
        Err(typed) => {
            let fields = fields.opening(typed_block(&typed));
            let Some(refused) = typed_refusal(t, typed) else {
                return (StatusCode::BAD_REQUEST, "bad form").into_response();
            };
            let said = Said::Refused(refused);
            return form(&state, &session, subject, fields, said, UNPROCESSABLE).await;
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
        Ok(()) if publish => Redirect::to(&done(kind, "publicado")).into_response(),
        Ok(()) => Redirect::to(&done(kind, "salvo")).into_response(),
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
            let fields = fields.opening(refused_block(&refusal));
            let refused = refusal_text(t, refusal);
            form(
                &state,
                &session,
                subject,
                fields,
                Said::Refused(refused),
                UNPROCESSABLE,
            )
            .await
        }
        Err(ContentError::Busy | ContentError::Unavailable(_)) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

pub(crate) const UNPROCESSABLE: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;

/// The list's tab for a content of `kind`, saying what was `done`.
fn done(kind: ContentKind, done: &str) -> String {
    let tab = match kind {
        ContentKind::News => ContentTab::News,
        ContentKind::Page => ContentTab::Pages,
        ContentKind::Block => ContentTab::Areas,
    };
    format!("/equipe/conteudo?tab={}&feito={done}", tab.as_str())
}

/// Fields of the remove button.
#[derive(Deserialize)]
pub(crate) struct RemoveFields {
    csrf: String,
    #[serde(default)]
    row_version: i64,
}

impl RemoveFields {
    /// The form's token.
    pub(crate) fn csrf(&self) -> &str {
        &self.csrf
    }

    /// The version the person saw.
    pub(crate) const fn row_version(&self) -> i64 {
        self.row_version
    }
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
    // The list opens on the tab the content was in.
    let kind = match stored(&contents, id).await {
        Ok(content) => content.draft.dates.kind(),
        Err(response) => return *response,
    };
    let command = ContentCommand::Remove {
        id: ContentId(id),
        row_version: fields.row_version,
    };
    match apply(&state, &contents, &session, command).await {
        Ok(()) => Redirect::to(&done(kind, "removido")).into_response(),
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

/// Fields of the "Return to draft" button.
#[derive(Deserialize)]
pub(crate) struct StateFields {
    csrf: String,
    #[serde(default)]
    row_version: i64,
    #[serde(default)]
    state: String,
}

/// `POST /equipe/conteudo/{id}/estado`: publishes a page or returns it to draft, changing
/// nothing else (page-builder.md, items 3 and 7).
pub(crate) async fn set_state(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<StateFields>,
) -> Response {
    let (session, contents) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(page_state) = PageState::from_name(&fields.state) else {
        return (StatusCode::BAD_REQUEST, "unknown state").into_response();
    };
    let command = ContentCommand::SetPageState {
        id: ContentId(id),
        row_version: fields.row_version,
        state: page_state,
    };
    match apply(&state, &contents, &session, command).await {
        Ok(()) => Redirect::to(&done(
            ContentKind::Page,
            match page_state {
                PageState::Published => "publicado",
                PageState::Draft => "rascunho",
            },
        ))
        .into_response(),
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

/// Fields of the "Duplicate" button.
#[derive(Deserialize)]
pub(crate) struct DuplicateFields {
    csrf: String,
}

/// `POST /equipe/conteudo/{id}/duplicar`: a new draft page with the same text, window
/// and links, titled "… (copy)" and named from that title (page-builder.md, item 8).
pub(crate) async fn duplicate(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<DuplicateFields>,
) -> Response {
    let (session, contents) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let content = match stored(&contents, id).await {
        Ok(content) => content,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let suffixed = |title: &str| t.get_with("contents-copy-suffix", "title", title);
    let Some(draft) = content
        .draft
        .title
        .copied(suffixed)
        .and_then(|title| content.draft.duplicated(title))
    else {
        // Only a page has a "Duplicate" button.
        return StatusCode::NOT_FOUND.into_response();
    };
    let command = ContentCommand::Create {
        draft,
        slug: None,
        author: session.identity.id,
        at: jiff::Timestamp::now(),
    };
    let library = Arc::clone(&contents);
    let actor = session.identity.id;
    let (original, copied_from) = (content.id, state.clone());
    let made = tokio::task::spawn_blocking(move || {
        let made = library.change(actor, command)?;
        if let ContentOutput::Created(copy) = made {
            let at = jiff::Timestamp::now();
            content_translation::copy(&copied_from, &*library, original, copy, actor, at)?;
        }
        Ok(made)
    });
    match made.await {
        Ok(Ok(ContentOutput::Created(copy))) => {
            Redirect::to(&format!("/equipe/conteudo/{}?feito=duplicado", copy.0)).into_response()
        }
        Ok(Err(ContentError::Refused(refusal))) => {
            let mut fields = fields_of(&content);
            fields.row_version = content.row_version;
            let refused = refusal_text(t, refusal);
            let subject = Subject::of(&content);
            form(
                &state,
                &session,
                subject,
                fields,
                Said::Refused(refused),
                UNPROCESSABLE,
            )
            .await
        }
        Ok(Ok(_) | Err(ContentError::Busy | ContentError::Unavailable(_))) | Err(_) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// `GET /equipe/conteudo/{id}/ver`: a news item or page as readers will see it, with a
/// note when they do not see it yet (page-builder.md, item 8). A site area's entry has
/// no page of its own.
pub(crate) async fn view(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    let (_, contents) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    match stored(&contents, id).await {
        Ok(content) if content.draft.dates.kind() == ContentKind::Block => {
            StatusCode::NOT_FOUND.into_response()
        }
        Ok(content) => crate::contents_shown::preview(&state, &content).await,
        Err(response) => *response,
    }
}

/// `POST /equipe/conteudo/previa`: the title and text as the reader will see them
/// (spec, item 8). Nothing is stored.
pub(crate) async fn preview(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let fields = match ContentFields::posted(&body) {
        Ok(fields) => fields,
        Err(status) => return status.into_response(),
    };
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
    let body = match typed_body(&fields) {
        Ok(body) => body,
        Err(typed) => {
            let Some(refused) = typed_refusal(t, typed) else {
                return StatusCode::BAD_REQUEST.into_response();
            };
            return (StatusCode::UNPROCESSABLE_ENTITY, refused).into_response();
        }
    };
    let kind = ContentKind::from_name(&fields.kind).unwrap_or(ContentKind::Page);
    let audience =
        ContentAudience::from_name(&links_audience(kind, &fields)).unwrap_or(ContentAudience::Opac);
    let pages = crate::contents_shown::PageAddresses::for_preview(&state, audience)
        .await
        .with_branches(&state, [&body])
        .await
        .with_showcases(&state, [&body])
        .await;
    // An area entry shows no title where it is drawn, and its Hero no first-level
    // heading (page-builder.md, item 32).
    let (drawn, own_heading) = if kind == ContentKind::Block {
        (Drawn::InArea, true)
    } else {
        (Drawn::OwnPage, crate::contents_shown::own_heading(&body))
    };
    render(&ContentPreview {
        t,
        title: fields.title.trim().to_owned(),
        html: crate::contents_shown::body_html(t, &body, &pages, drawn),
        own_heading,
    })
    .into_response()
}

/// The page policy of the live preview's frame and of the slip of a hold: the server's own
/// pages may frame them and nothing else may (page-builder.md, item 24; holds.md, item 50a).
const FRAME_POLICY: &str =
    "default-src 'self'; base-uri 'self'; frame-ancestors 'self'; form-action 'self'";

/// `GET /equipe/conteudo/previa/quadro`: the empty page of the live preview, with the
/// reader's styles and the library's accent, which the editor's script fills from
/// [`preview`] and draws light or dark without changing the staff page's theme.
pub(crate) async fn preview_frame(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(response) = open(&state, &headers) {
        return *response;
    }
    let mut response = render(&ContentPreviewFrame {
        t: &state.inner.i18n,
    })
    .into_response();
    framed_by_own_pages(&mut response);
    response
}

/// Lets the server's own pages, and nothing else, show the response in a frame.
pub(crate) fn framed_by_own_pages(response: &mut Response) {
    let framed = response.headers_mut();
    framed.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(FRAME_POLICY),
    );
    framed.insert(
        header::X_FRAME_OPTIONS,
        HeaderValue::from_static("SAMEORIGIN"),
    );
}

pub(crate) async fn apply(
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
    fn a_page_in_blocks_is_its_document_and_news_stay_in_markdown() {
        let block = |text: &str| TypedBlock {
            kind: "text".to_owned(),
            text: text.to_owned(),
            ..TypedBlock::default()
        };
        let mut page = fields("page");
        page.format = "blocks".to_owned();
        page.blocks = vec![block("## Semana"), block("Segunda a sexta.")];
        let drafted = draft(ContentKind::Page, PageState::Draft, &page)
            .ok()
            .unwrap();
        assert!(
            matches!(&drafted.body, ContentBody::Blocks(document) if document.blocks().len() == 2)
        );
        page.blocks.push(block("  "));
        assert!(matches!(
            draft(ContentKind::Page, PageState::Draft, &page),
            Err(Typed::Document(DocumentRefusal {
                block: Some((3, BlockType::Text)),
                ..
            }))
        ));
        page.blocks = vec![TypedBlock {
            kind: "slider".to_owned(),
            text: "x".to_owned(),
            ..TypedBlock::default()
        }];
        assert!(matches!(
            draft(ContentKind::Page, PageState::Draft, &page),
            Err(Typed::Malformed)
        ));
        let mut news = fields("news");
        news.format = "blocks".to_owned();
        news.blocks = vec![block("x")];
        assert!(matches!(
            draft(ContentKind::News, PageState::Draft, &news),
            Err(Typed::Field(ContentFieldError::BlocksNotHere))
        ));
    }

    #[test]
    fn a_news_item_needs_its_publication_day_and_a_page_has_none() {
        let news = draft(ContentKind::News, PageState::Draft, &fields("news"))
            .ok()
            .unwrap();
        assert_eq!(news.title.as_str(), "Horário de fim de ano");
        assert_eq!(
            news.dates,
            ContentDates::News {
                published: jiff::civil::date(2026, 12, 5),
                expires: None
            }
        );
        let page = draft(ContentKind::Page, PageState::Draft, &fields("page"))
            .ok()
            .unwrap();
        // A page's window is optional: the publication field is its first day.
        assert_eq!(
            page.dates,
            ContentDates::page(
                PageState::Draft,
                Some(jiff::civil::date(2026, 12, 5)),
                None,
                PageLinks::default()
            )
            .unwrap()
        );
        let mut open = fields("page");
        open.published = String::new();
        open.on_home = "1".to_owned();
        let open = draft(ContentKind::Page, PageState::Published, &open)
            .ok()
            .unwrap();
        assert_eq!(open.dates, ContentDates::listed_page());
        let mut undated = fields("news");
        undated.published = String::new();
        assert!(matches!(
            draft(ContentKind::News, PageState::Draft, &undated),
            Err(Typed::Day)
        ));
    }

    #[test]
    fn a_block_takes_its_place_and_its_place_s_audience() {
        let mut fields = fields("block");
        fields.place = "staff_home".to_owned();
        let block = draft(ContentKind::Block, PageState::Draft, &fields)
            .ok()
            .unwrap();
        assert_eq!(block.dates, ContentDates::Block(BlockPlace::StaffHome));
        assert_eq!(block.audience, ContentAudience::Staff);
        fields.place = "sidebar".to_owned();
        assert!(matches!(
            draft(ContentKind::Block, PageState::Draft, &fields),
            Err(Typed::Malformed)
        ));
        // The footer shows only blocks for every branch (appearance.md, item 11).
        fields.place = "opac_footer".to_owned();
        fields.branch = "3".to_owned();
        assert!(matches!(
            draft(ContentKind::Block, PageState::Draft, &fields),
            Err(Typed::Field(ContentFieldError::BlockBranch))
        ));
    }

    #[test]
    fn typed_fields_are_refused_with_their_rule() {
        let mut early = fields("news");
        early.expires = "2026-12-04".to_owned();
        assert!(matches!(
            draft(ContentKind::News, PageState::Draft, &early),
            Err(Typed::Field(ContentFieldError::ExpiresBeforePublished))
        ));
        let mut position = fields("page");
        position.position = "0".to_owned();
        assert!(matches!(
            draft(ContentKind::Page, PageState::Draft, &position),
            Err(Typed::Field(ContentFieldError::Position))
        ));
        position.position = "dez".to_owned();
        assert!(matches!(
            draft(ContentKind::Page, PageState::Draft, &position),
            Err(Typed::Field(ContentFieldError::Position))
        ));
        let mut audience = fields("page");
        audience.audience = "slip".to_owned();
        assert!(matches!(
            draft(ContentKind::Page, PageState::Draft, &audience),
            Err(Typed::Malformed)
        ));
        let mut window = fields("page");
        window.expires = "2026-12-04".to_owned();
        assert!(matches!(
            draft(ContentKind::Page, PageState::Draft, &window),
            Err(Typed::Field(ContentFieldError::ExpiresBeforePublished))
        ));
        // The footer links take only an OPAC page for every branch
        // (page-builder.md, item 5).
        let mut footer = fields("page");
        footer.in_footer = "1".to_owned();
        assert!(draft(ContentKind::Page, PageState::Draft, &footer).is_ok());
        footer.audience = "staff".to_owned();
        assert!(matches!(
            draft(ContentKind::Page, PageState::Draft, &footer),
            Err(Typed::Field(ContentFieldError::FooterPage))
        ));
        footer.audience = "both".to_owned();
        footer.branch = "2".to_owned();
        assert!(matches!(
            draft(ContentKind::Page, PageState::Draft, &footer),
            Err(Typed::Field(ContentFieldError::FooterPage))
        ));
        let mut day = fields("news");
        day.published = "05/12/2026".to_owned();
        assert!(matches!(
            draft(ContentKind::News, PageState::Draft, &day),
            Err(Typed::Day)
        ));
    }

    #[test]
    fn every_key_the_pages_use_is_translated() {
        for lang in [I18n::english().unwrap(), I18n::portuguese().unwrap()] {
            for audience in ContentAudience::ALL {
                assert!(lang.has(audience_key(audience)));
            }
            for status in [
                ContentStatus::Draft,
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
                ContentFieldError::FooterPage,
                ContentFieldError::BlocksNotHere,
                ContentFieldError::FooterBlocks,
            ] {
                assert!(lang.has(field_key(error)));
            }
            for place in BlockPlace::ALL {
                assert!(lang.has(place_key(place)));
            }
            for key in [
                "contents-new-block",
                "contents-areas",
                "contents-none-areas",
                "contents-tabs",
                "contents-filter",
                "contents-filter-apply",
                "contents-show-expired",
                "contents-none-match",
                "contents-changed",
                "contents-actions",
                "contents-view",
                "contents-duplicate",
                "contents-copy-suffix",
                "contents-duplicated",
                "contents-link-standalone",
                "contents-preview-draft",
                "contents-preview-scheduled",
                "contents-preview-expired",
                "contents-new-block-title",
                "contents-edit-block-title",
                "contents-field-place",
                "contents-place-hint",
                "contents-period-until",
                "contents-field-first-day",
                "contents-field-last-day",
                "contents-window-hint",
                "contents-field-links",
                "contents-link-home",
                "contents-link-home-hint",
                "contents-link-footer",
                "contents-link-footer-hint",
                "contents-links-standalone",
                "contents-save-draft",
                "contents-publish",
                "contents-unpublish",
                "contents-unpublish-hint",
                "contents-published",
                "contents-unpublished",
                "contents-reach-draft",
                "contents-reach-address",
                "contents-reach-home",
                "contents-reach-footer",
                "contents-reach-standalone",
                "footer-links-label",
            ] {
                assert!(lang.has(key), "{key}");
            }
            for refusal in [
                ContentRefusal::Full,
                ContentRefusal::Stale,
                ContentRefusal::UnknownBranch,
                ContentRefusal::MissingImage { block: 1 },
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
