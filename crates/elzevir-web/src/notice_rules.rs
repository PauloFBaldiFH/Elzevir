// SPDX-License-Identifier: GPL-3.0-or-later
//! The notices screen: the overdue notice rules by branch and patron category, and how
//! each category hears of a waiting hold (docs/specs/circulation/notices.md, items 28 to 30).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::circulation_rules::{
    CirculationDeskError, CirculationRefusal, NoticeChange, NoticeRules, OverdueNoticeRule,
    RuleBook,
};
use elzevir_app::notices::{PhoneChannel, PhoneTestError};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::due_notice::DueNotices;
use elzevir_domain::mobile_number::MobileNumber;
use elzevir_domain::notice::{NoticeLevel, OverdueLevel, Transports};
use elzevir_domain::notice_text::{
    NoticeText, NoticeTextError, NoticeTextKind, checked_short_text, checked_text,
};
use elzevir_domain::patron::PatronCategoryId;
use elzevir_web_templates::{
    I18n, NoticeLevelRow, NoticePreview, NoticeRuleLine, NoticeTextForm, NoticeTextState,
    StaffNoticeRules,
};
use serde::Deserialize;

use crate::circulation_rules::{Names, choices, chosen, names, open_for};
use crate::notice_preview::{Previewed, Sample};
use crate::print_notices::built_in_text;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::short_notices::built_in_short_text;
use crate::{AppState, render};

const PATH: &str = "/equipe/admin/avisos";

/// The session and the rule book, for who may change the notices
/// (docs/specs/operations/staff-profiles.md, item 43d).
fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn RuleBook>), Box<Response>> {
    open_for(state, headers, &[Permission::NoticesPolicy])
}

const LEVELS: [NoticeLevel; 3] = [NoticeLevel::First, NoticeLevel::Second, NoticeLevel::Third];

/// The fields of one level as the form holds them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct LevelFields {
    delay: String,
    transports: Transports,
    restrict: bool,
}

/// The overdue rule being shown: its scope and, after a refusal, the levels as typed.
#[derive(Default)]
struct Shown {
    branch: Option<BranchId>,
    category: Option<PatronCategoryId>,
    typed: Option<[LevelFields; 3]>,
    /// A notice text as typed, after a refusal.
    typed_text: Option<(NoticeTextKind, NoticeText)>,
    saved: bool,
    refused: Option<String>,
    /// A short text as typed, after a refusal.
    typed_short: Option<(NoticeTextKind, String)>,
    /// What became of the test message just sent.
    tested: Option<String>,
    /// The text to preview, already checked.
    preview: Option<(NoticeTextKind, Previewed)>,
}

/// Query string of the page.
#[derive(Deserialize)]
pub(crate) struct NoticeParams {
    branch: Option<i64>,
    category: Option<i64>,
    saved: Option<String>,
}

fn url_of(branch: Option<BranchId>, category: Option<PatronCategoryId>) -> String {
    format!(
        "{PATH}?branch={}&category={}",
        branch.map_or(0, |id| id.0),
        category.map_or(0, |id| id.0),
    )
}

/// `GET /equipe/admin/avisos`.
pub(crate) async fn notices(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<NoticeParams>,
) -> Response {
    match open(&state, &headers) {
        Ok((session, book)) => {
            let shown = Shown {
                branch: chosen(params.branch).map(BranchId),
                category: chosen(params.category).map(PatronCategoryId),
                typed: None,
                typed_text: None,
                saved: params.saved.is_some(),
                refused: None,
                ..Shown::default()
            };
            page(&state, &session, book, shown, StatusCode::OK).await
        }
        Err(response) => *response,
    }
}

/// The posted overdue rule: the scope, then `d1`..`d3` (days) and `e`, `p`, `r` with the
/// level's number for e-mail, print and restriction.
fn read_rule(
    fields: &[(String, String)],
) -> Option<(String, Option<BranchId>, PatronCategoryId, [LevelFields; 3])> {
    let mut csrf = String::new();
    let mut branch = None;
    let mut category = None;
    let mut levels: [LevelFields; 3] = Default::default();
    for (name, value) in fields {
        let id = || value.parse::<i64>().ok();
        let (field, number) = name.split_at(name.len().saturating_sub(1));
        let level = number
            .parse::<usize>()
            .ok()
            .and_then(|number| levels.get_mut(number.checked_sub(1)?));
        match (name.as_str(), field, level) {
            ("csrf", ..) => csrf.clone_from(value),
            ("branch", ..) => branch = chosen(Some(id()?)).map(BranchId),
            ("category", ..) => category = chosen(Some(id()?)).map(PatronCategoryId),
            (_, "d", Some(level)) => value.trim().clone_into(&mut level.delay),
            (_, "e", Some(level)) => level.transports.email = true,
            (_, "p", Some(level)) => level.transports.print = true,
            (_, "r", Some(level)) => level.restrict = true,
            _ => return None,
        }
    }
    Some((csrf, branch, category?, levels))
}

/// The levels with days; `None` when some days are not a whole number above zero.
fn levels_of(typed: &[LevelFields; 3]) -> Option<Vec<OverdueLevel>> {
    LEVELS
        .iter()
        .zip(typed)
        .filter(|(_, fields)| !fields.delay.is_empty())
        .map(|(level, fields)| {
            let delay = fields.delay.parse::<u16>().ok().filter(|days| *days > 0)?;
            Some(OverdueLevel {
                level: *level,
                delay,
                transports: fields.transports,
                restrict: fields.restrict,
            })
        })
        .collect()
}

/// `POST /equipe/admin/avisos`.
pub(crate) async fn set_overdue_rule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let (session, book) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some((csrf, branch, category, typed)) = read_rule(&fields) else {
        return (StatusCode::BAD_REQUEST, "unknown field").into_response();
    };
    if !tokens_match(&session.csrf, &csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let refusal = match levels_of(&typed) {
        None => Some(state.inner.i18n.get("notices-error-days")),
        Some(levels) => {
            let change = NoticeChange::Overdue(OverdueNoticeRule {
                branch,
                category,
                levels,
            });
            match apply(&book, &session, change).await {
                Ok(()) => None,
                Err(CirculationDeskError::Refused(refusal)) => {
                    Some(refusal_text(&state.inner.i18n, &refusal))
                }
                Err(CirculationDeskError::Busy | CirculationDeskError::Unavailable(_)) => {
                    return StatusCode::SERVICE_UNAVAILABLE.into_response();
                }
            }
        }
    };
    if refusal.is_none() {
        let url = format!("{}&saved=1#notice-rule", url_of(branch, Some(category)));
        return Redirect::to(&url).into_response();
    }
    let shown = Shown {
        branch,
        category: Some(category),
        typed: Some(typed),
        typed_text: None,
        saved: false,
        refused: refusal,
        ..Shown::default()
    };
    page(
        &state,
        &session,
        book,
        shown,
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await
}

async fn apply(
    book: &Arc<dyn RuleBook>,
    session: &ActiveSession,
    change: NoticeChange,
) -> Result<(), CirculationDeskError> {
    let book = Arc::clone(book);
    let actor = session.identity.id;
    tokio::task::spawn_blocking(move || book.set_notice_rule(actor, change).map(|_| ()))
        .await
        .map_err(|error| CirculationDeskError::Unavailable(error.to_string()))?
}

fn due_notices_of(stored: &NoticeRules, category: PatronCategoryId) -> DueNotices {
    stored
        .due
        .iter()
        .find(|(id, _)| *id == category)
        .map(|(_, notices)| *notices)
        .unwrap_or_default()
}

/// `POST /equipe/admin/avisos/vencimento`: the notices before and on the due date of each
/// category, in fields ending with `.<category>`; only the categories that changed are
/// sent (docs/specs/circulation/due-notices.md, item 2).
pub(crate) async fn set_due_notices(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let (session, book) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let csrf = fields
        .iter()
        .find(|(name, _)| name == "csrf")
        .map_or("", |(_, value)| value.as_str());
    if !tokens_match(&session.csrf, csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let (Some(names), Some(stored)) = (names(&state).await, stored(&book).await) else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let boxes = crate::due_notices::Boxes::of(&state).await;
    let mut changes = Vec::new();
    for (category, _) in &names.categories {
        let Some(wanted) = crate::due_notices::read_fields(
            &fields,
            &format!(".{}", category.0),
            due_notices_of(&stored, *category),
            boxes,
        ) else {
            let shown = Shown {
                branch: None,
                category: None,
                typed: None,
                typed_text: None,
                saved: false,
                refused: Some(state.inner.i18n.get("due-notices-error-days")),
                ..Shown::default()
            };
            return page(
                &state,
                &session,
                book,
                shown,
                StatusCode::UNPROCESSABLE_ENTITY,
            )
            .await;
        };
        if wanted != due_notices_of(&stored, *category) {
            changes.push(NoticeChange::Due {
                category: *category,
                notices: wanted,
            });
        }
    }
    for change in changes {
        if apply(&book, &session, change).await.is_err() {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    }
    Redirect::to(&format!("{PATH}?saved=1#notice-due")).into_response()
}

async fn stored(book: &Arc<dyn RuleBook>) -> Option<NoticeRules> {
    let book = Arc::clone(book);
    tokio::task::spawn_blocking(move || book.notice_rules())
        .await
        .ok()?
        .ok()
}

async fn page(
    state: &AppState,
    session: &ActiveSession,
    book: Arc<dyn RuleBook>,
    shown: Shown,
    status: StatusCode,
) -> Response {
    let (Some(stored), Some(names)) = (stored(&book).await, names(state).await) else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let preview = shown
        .preview
        .as_ref()
        .map(|(kind, text)| (*kind, preview_of(state, &names, *kind, text)));
    let category = shown
        .category
        .or_else(|| names.categories.first().map(|(id, _)| *id));
    let typed = shown.typed.unwrap_or_else(|| {
        let levels = stored
            .overdue
            .iter()
            .find(|rule| rule.branch == shown.branch && Some(rule.category) == category)
            .map_or(&[][..], |rule| rule.levels.as_slice());
        fields_of(levels)
    });
    let boxes = crate::due_notices::Boxes::of(state).await;
    let mut response = render(&StaffNoticeRules {
        t,
        csrf: &session.csrf,
        rules: stored
            .overdue
            .iter()
            .map(|rule| line(t, &names, rule, shown.branch, category))
            .collect(),
        branches: choices(
            t,
            names
                .branches
                .iter()
                .map(|row| (row.id, row.id.0, row.name.clone())),
            shown.branch,
        ),
        categories: choices(
            t,
            names
                .categories
                .iter()
                .map(|(id, name)| (*id, id.0, name.clone())),
            category,
        )
        .into_iter()
        .skip(1)
        .collect(),
        levels: LEVELS
            .iter()
            .zip(typed)
            .map(|(level, fields)| NoticeLevelRow {
                number: level.number(),
                delay: fields.delay,
                email: fields.transports.email,
                print: fields.transports.print,
                restrict: fields.restrict,
            })
            .collect(),
        due: names
            .categories
            .iter()
            .map(|(id, name)| {
                let notices = due_notices_of(&stored, *id);
                (
                    name.clone(),
                    crate::due_notices::form_of(notices, format!(".{}", id.0), boxes),
                )
            })
            .collect(),
        texts: NoticeTextKind::ALL
            .iter()
            .filter(|kind| offered(state, **kind))
            .map(|kind| {
                let typed = (shown.typed_text.as_ref(), shown.typed_short.as_ref());
                NoticeTextForm {
                    preview: preview
                        .as_ref()
                        .filter(|(previewed, _)| previewed == kind)
                        .map(|(_, preview)| preview.clone()),
                    ..text_form(t, &stored, typed, *kind)
                }
            })
            .collect(),
        phone: state.phone.is_some(),
        tested: shown.tested,
        saved: shown.saved,
        refused: shown.refused,
    });
    *response.status_mut() = status;
    response
}

/// `text` filled in for a fictional reader of the library's first branch (spec, item 53).
fn preview_of(
    state: &AppState,
    names: &Names,
    kind: NoticeTextKind,
    text: &Previewed,
) -> NoticePreview {
    let t = &state.inner.i18n;
    let branch = names.branches.first().map(|row| row.name.clone());
    let sample = Sample {
        t,
        now: crate::circulation::now(state),
        library: branch.unwrap_or_else(|| t.get("card-sample-1-home-branch")),
    };
    let channels = state.phone.as_ref().map(|phone| phone.channels());
    sample.preview(kind, text, &channels.unwrap_or_default())
}

/// Whether the screen shows the text of `kind`: the decisions on purchase suggestions only
/// while the library takes them (suggestions.md, item 24), the claim only while it can send
/// one (late-issues.md, item 19), the order and the claim of late order lines likewise
/// (orders.md, item 8; late-orders.md, item 12), and the alert of a new serial issue only
/// with serials (history-and-alerts.md, item 27).
fn offered(state: &AppState, kind: NoticeTextKind) -> bool {
    match kind {
        NoticeTextKind::Suggestion(_) => state.suggestion_settings.is_some(),
        NoticeTextKind::Claim => state.claim_mail.is_some(),
        NoticeTextKind::Order | NoticeTextKind::OrderClaim => state.order_mail.is_some(),
        NoticeTextKind::SerialAlert => state.serial_alerts.is_some(),
        _ => true,
    }
}

/// The refusal as the screen says it, with the placeholder it names.
fn refusal_text(t: &I18n, refusal: &CirculationRefusal) -> String {
    match refusal {
        CirculationRefusal::NoticeText(NoticeTextError::UnknownPlaceholder(placeholder)) => {
            t.get_with(refusal.message_key(), "placeholder", placeholder)
        }
        _ => t.get(refusal.message_key()),
    }
}

/// A notice's texts as typed, after a refusal: the e-mail text and the short one.
type Typed<'a> = (
    Option<&'a (NoticeTextKind, NoticeText)>,
    Option<&'a (NoticeTextKind, String)>,
);

/// The form of one notice's text: as typed, the library's, or the built-in one.
fn text_form(
    t: &I18n,
    stored: &NoticeRules,
    (typed, typed_short): Typed<'_>,
    kind: NoticeTextKind,
) -> NoticeTextForm {
    let short_own = stored
        .short_texts
        .iter()
        .find(|(stored, _)| *stored == kind)
        .map(|(_, text)| text);
    let saved_short = short_own
        .cloned()
        .unwrap_or_else(|| built_in_short_text(t, kind));
    let short = typed_short
        .filter(|(typed, _)| *typed == kind)
        .map_or_else(|| saved_short.clone(), |(_, text)| text.clone());
    let own = stored
        .texts
        .iter()
        .find(|(stored, _)| *stored == kind)
        .map(|(_, text)| text);
    let saved = own.cloned().unwrap_or_else(|| built_in_text(t, kind));
    let text = typed
        .filter(|(typed, _)| *typed == kind)
        .map_or_else(|| saved.clone(), |(_, text)| text.clone());
    let placeholders = kind
        .placeholders()
        .iter()
        .map(|name| format!("{{{name}}}"))
        .collect::<Vec<_>>()
        .join(" ");
    NoticeTextForm {
        state: NoticeTextState {
            own: own.is_some(),
            unsaved: text != saved,
        },
        short_state: NoticeTextState {
            own: short_own.is_some(),
            unsaved: short != saved_short,
        },
        kind: kind.as_str(),
        title: t.get(&format!(
            "notices-text-{}",
            kind.as_str().to_ascii_lowercase().replace('_', "-")
        )),
        subject: text.subject,
        body: text.body,
        placeholders: t.get_with("notices-text-placeholders", "list", &placeholders),
        waits: kind.waits_for_library_text(),
        short: kind.has_short_text().then_some(short),
        preview: None,
    }
}

/// The posted text of one notice.
#[derive(Deserialize)]
pub(crate) struct TextFields {
    csrf: String,
    kind: String,
    subject: String,
    body: String,
    /// Present when the built-in text is wanted back.
    default: Option<String>,
}

/// `POST /equipe/admin/avisos/textos`: the library's text of a notice; the built-in text,
/// or the button that asks for it, removes the library's (spec, items 35 and 36).
pub(crate) async fn set_text(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<TextFields>,
) -> Response {
    let (session, book) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(kind) = NoticeTextKind::from_name(&fields.kind) else {
        return (StatusCode::BAD_REQUEST, "unknown notice").into_response();
    };
    let t = &state.inner.i18n;
    let typed = NoticeText {
        subject: fields.subject,
        body: fields.body.replace("\r\n", "\n"),
    };
    let built_in = built_in_text(t, kind);
    // Saving the text offered for a notice that waits for the library's is what turns it on.
    let own = kind.waits_for_library_text()
        || typed.subject.trim() != built_in.subject
        || typed.body.trim() != built_in.body;
    let text = (fields.default.is_none() && own).then(|| typed.clone());
    let refused = match apply(&book, &session, NoticeChange::Text { kind, text }).await {
        Ok(()) => {
            return Redirect::to(&format!("{PATH}?saved=1#notice-texts")).into_response();
        }
        Err(CirculationDeskError::Refused(refusal)) => refusal_text(t, &refusal),
        Err(CirculationDeskError::Busy | CirculationDeskError::Unavailable(_)) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    let shown = Shown {
        branch: None,
        category: None,
        typed: None,
        typed_text: Some((kind, typed)),
        saved: false,
        refused: Some(refused),
        ..Shown::default()
    };
    page(
        &state,
        &session,
        book,
        shown,
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await
}

/// The posted short text of one notice.
#[derive(Deserialize)]
pub(crate) struct ShortTextFields {
    csrf: String,
    kind: String,
    text: String,
    /// Present when the built-in text is wanted back.
    default: Option<String>,
}

/// `POST /equipe/admin/avisos/textos-curtos`: the library's short text of a notice for the
/// phone; the built-in text, or the button that asks for it, removes the library's
/// (docs/specs/circulation/message-preferences.md, item 23).
pub(crate) async fn set_short_text(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<ShortTextFields>,
) -> Response {
    let (session, book) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(kind) = NoticeTextKind::from_name(&fields.kind).filter(|kind| kind.has_short_text())
    else {
        return (StatusCode::BAD_REQUEST, "unknown notice").into_response();
    };
    let t = &state.inner.i18n;
    let text = (fields.default.is_none() && fields.text.trim() != built_in_short_text(t, kind))
        .then(|| fields.text.clone());
    let refused = match apply(&book, &session, NoticeChange::ShortText { kind, text }).await {
        Ok(()) => {
            return Redirect::to(&format!("{PATH}?saved=1#notice-texts")).into_response();
        }
        Err(CirculationDeskError::Refused(refusal)) => refusal_text(t, &refusal),
        Err(CirculationDeskError::Busy | CirculationDeskError::Unavailable(_)) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    let shown = Shown {
        typed_short: Some((kind, fields.text)),
        refused: Some(refused),
        ..Shown::default()
    };
    page(
        &state,
        &session,
        book,
        shown,
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await
}

/// `POST /equipe/admin/avisos/textos/previa`: the e-mail text of the form filled in for a
/// fictional reader, and the form as typed; nothing is stored (spec, items 51 to 55).
pub(crate) async fn preview_text(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<TextFields>,
) -> Response {
    let Some(kind) = NoticeTextKind::from_name(&fields.kind).filter(|kind| offered(&state, *kind))
    else {
        return (StatusCode::BAD_REQUEST, "unknown notice").into_response();
    };
    let typed = NoticeText {
        subject: fields.subject,
        body: fields.body.replace("\r\n", "\n"),
    };
    let text = checked_text(kind, &typed).map(Previewed::Mail);
    let shown = Shown {
        typed_text: Some((kind, typed)),
        ..Shown::default()
    };
    previewed(&state, &headers, &fields.csrf, (kind, text), shown).await
}

/// `POST /equipe/admin/avisos/textos-curtos/previa`: the same for the short text, by each
/// channel the library has.
pub(crate) async fn preview_short_text(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<ShortTextFields>,
) -> Response {
    let Some(kind) = NoticeTextKind::from_name(&fields.kind)
        .filter(|kind| state.phone.is_some() && kind.has_short_text() && offered(&state, *kind))
    else {
        return (StatusCode::BAD_REQUEST, "unknown notice").into_response();
    };
    let text = checked_short_text(kind, &fields.text).map(Previewed::Short);
    let shown = Shown {
        typed_short: Some((kind, fields.text)),
        ..Shown::default()
    };
    previewed(&state, &headers, &fields.csrf, (kind, text), shown).await
}

/// The page with the preview of `text`, or with the reason the save would refuse it.
async fn previewed(
    state: &AppState,
    headers: &HeaderMap,
    csrf: &str,
    (kind, text): (NoticeTextKind, Result<Previewed, NoticeTextError>),
    mut shown: Shown,
) -> Response {
    let (session, book) = match open(state, headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let status = match text {
        Ok(text) => {
            shown.preview = Some((kind, text));
            StatusCode::OK
        }
        Err(error) => {
            let refusal = CirculationRefusal::NoticeText(error);
            shown.refused = Some(refusal_text(&state.inner.i18n, &refusal));
            StatusCode::UNPROCESSABLE_ENTITY
        }
    };
    page(state, &session, book, shown, status).await
}

/// The posted test message.
#[derive(Deserialize)]
pub(crate) struct TestFields {
    csrf: String,
    number: String,
}

/// `POST /equipe/admin/avisos/teste`: a test message to a typed mobile number, by the
/// library's channels; nothing is recorded (docs/specs/circulation/message-preferences.md,
/// item 24).
pub(crate) async fn send_test(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<TestFields>,
) -> Response {
    let (session, book) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(phone) = state.phone.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let t = &state.inner.i18n;
    let key = match MobileNumber::read(&fields.number, &state.inner.config.numbers) {
        Err(_) => "notices-test-bad-number",
        Ok((number, _)) => {
            let text = t.get("notices-test-text");
            match tokio::task::spawn_blocking(move || phone.send_test(&number, &text)).await {
                Ok(Ok(PhoneChannel::WhatsApp)) => "notices-test-sent-whatsapp",
                Ok(Ok(PhoneChannel::Sms)) => "notices-test-sent-sms",
                // A typed number has no chat; the channel never takes the test.
                Ok(Ok(PhoneChannel::Telegram)) => "notices-test-sent-telegram",
                Ok(Err(PhoneTestError::NotTaken)) => "notices-test-not-taken",
                Ok(Err(PhoneTestError::Unreachable)) | Err(_) => "notices-test-unreachable",
            }
        }
    };
    let shown = Shown {
        tested: Some(t.get(key)),
        ..Shown::default()
    };
    page(&state, &session, book, shown, StatusCode::OK).await
}

/// The form's fields for stored levels.
fn fields_of(levels: &[OverdueLevel]) -> [LevelFields; 3] {
    LEVELS.map(|wanted| {
        levels
            .iter()
            .find(|level| level.level == wanted)
            .map(|level| LevelFields {
                delay: level.delay.to_string(),
                transports: level.transports,
                restrict: level.restrict,
            })
            .unwrap_or_default()
    })
}

/// One rule of the list, its levels in words (spec, item 28).
fn line(
    t: &I18n,
    names: &Names,
    rule: &OverdueNoticeRule,
    branch: Option<BranchId>,
    category: Option<PatronCategoryId>,
) -> NoticeRuleLine {
    let levels = rule
        .levels
        .iter()
        .map(|level| {
            let mut parts = vec![t.get_numbers(
                "notices-level-days",
                &[
                    ("level", u64::from(level.level.number())),
                    ("days", u64::from(level.delay)),
                ],
            )];
            for (on, key) in [
                (level.transports.email, "notices-email"),
                (level.transports.print, "notices-print"),
                (level.restrict, "notices-restrict"),
            ] {
                if on {
                    parts.push(t.get(key));
                }
            }
            parts.join(", ")
        })
        .collect();
    NoticeRuleLine {
        url: format!("{}#notice-rule", url_of(rule.branch, Some(rule.category))),
        branch: names.branch(t, rule.branch),
        category: names.category(t, Some(rule.category)),
        levels,
        current: rule.branch == branch && Some(rule.category) == category,
    }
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
    fn the_form_reads_its_scope_and_levels() {
        let (csrf, branch, category, levels) = read_rule(&fields(&[
            ("csrf", "t"),
            ("branch", "0"),
            ("category", "4"),
            ("d1", " 3 "),
            ("e1", "1"),
            ("r1", "1"),
            ("d2", ""),
            ("d3", "10"),
            ("p3", "1"),
        ]))
        .unwrap();
        assert_eq!(
            (csrf.as_str(), branch, category),
            ("t", None, PatronCategoryId(4))
        );
        let levels = levels_of(&levels).unwrap();
        assert_eq!(
            levels
                .iter()
                .map(|level| (level.level.number(), level.delay, level.restrict))
                .collect::<Vec<_>>(),
            [(1, 3, true), (3, 10, false)]
        );
        assert!(levels[0].transports.email && !levels[0].transports.print);
        assert!(read_rule(&fields(&[("csrf", "t"), ("category", "4"), ("x9", "1")])).is_none());
        assert!(read_rule(&fields(&[("csrf", "t")])).is_none());
    }

    #[test]
    fn days_must_be_a_whole_number_above_zero() {
        for delay in ["0", "-1", "2.5", "três"] {
            let mut typed: [LevelFields; 3] = Default::default();
            delay.clone_into(&mut typed[0].delay);
            assert_eq!(levels_of(&typed), None, "{delay}");
        }
    }

    #[test]
    fn stored_levels_fill_their_rows() {
        let typed = fields_of(&[OverdueLevel {
            level: NoticeLevel::Second,
            delay: 7,
            transports: Transports {
                email: true,
                print: false,
            },
            restrict: true,
        }]);
        assert_eq!(typed[0], LevelFields::default());
        assert_eq!(typed[1].delay, "7");
        assert!(typed[1].restrict && typed[1].transports.email);
    }
}
