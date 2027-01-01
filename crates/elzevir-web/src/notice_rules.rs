// SPDX-License-Identifier: GPL-3.0-or-later
//! The notices screen: the overdue notice rules by branch and patron category, and how
//! each category hears of a waiting hold (docs/specs/circulation/notices.md, items 28 to 30).

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use elzevir_app::circulation_rules::{
    CirculationDeskError, CirculationRefusal, NoticeChange, NoticeRules, OverdueNoticeRule,
    RuleBook,
};
use elzevir_app::notices::{PhoneChannel, PhoneTestError};
use elzevir_app::read_mark::ReadMark;
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::due_notice::DueNotices;
use elzevir_domain::language::Language;
use elzevir_domain::mobile_number::MobileNumber;
use elzevir_domain::notice::{NoticeLevel, OverdueLevel, Transports};
use elzevir_domain::notice_text::{
    NoticeText, NoticeTextError, NoticeTextKind, checked_short_text, checked_text,
};
use elzevir_domain::patron::PatronCategoryId;
use elzevir_web_templates::{
    DueNoticesForm, I18n, NoticeLevelRow, NoticePreview, NoticeRuleLine, NoticeTextBranch,
    NoticeTextForm, NoticeTextLanguage, NoticeTextState, StaffNoticeRules,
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

/// The notices screen and what its forms send.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(PATH, get(notices).post(set_overdue_rule))
        .route("/equipe/admin/avisos/textos", post(set_text))
        .route("/equipe/admin/avisos/textos/previa", post(preview_text))
        .route("/equipe/admin/avisos/textos-curtos", post(set_short_text))
        .route(
            "/equipe/admin/avisos/textos-curtos/previa",
            post(preview_short_text),
        )
        .route("/equipe/admin/avisos/teste", post(send_test))
        .route("/equipe/admin/avisos/vencimento", post(set_due_notices))
}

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
    /// The message preferences of each category as typed, after a refusal, with the mark each
    /// was read with.
    typed_due: Option<Vec<(PatronCategoryId, DueNotices, String)>>,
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
    /// Whose texts are shown, and in which language.
    scope: Scope,
    /// The mark the form of what was typed was read with.
    read: String,
}

/// Query string of the page.
#[derive(Deserialize)]
pub(crate) struct NoticeParams {
    branch: Option<i64>,
    category: Option<i64>,
    saved: Option<String>,
    /// The tag of the language to show the texts in (docs/specs/circulation/notice-language.md,
    /// item 5).
    idioma: Option<String>,
    /// The branch to show the texts of, zero being the library (docs/specs/circulation/notices.md,
    /// item 57).
    unidade: Option<i64>,
}

/// Whose texts are shown or written: a branch, or `None` for the library; and in which
/// language, `None` for the library's own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Scope {
    branch: Option<BranchId>,
    language: Option<Language>,
}

/// The other language named by `tag`, among those the library offers now; `None` is the
/// library's own.
fn other_language(state: &AppState, tag: Option<&str>) -> Option<Language> {
    let language = Language::from_tag(tag?)?;
    state
        .other_languages()
        .contains(&language)
        .then_some(language)
}

/// The posted scope of a text and its notice; `Err` for a language the library does not
/// offer, for another language in a notice that never goes to a patron, and for a branch in
/// one that goes to a vendor, which only has the library's.
fn text_scope(
    state: &AppState,
    (branch, tag): (Option<i64>, Option<&str>),
    kind: NoticeTextKind,
) -> Result<Scope, Box<Response>> {
    let refused = |why: &'static str| Box::new((StatusCode::BAD_REQUEST, why).into_response());
    let language = match tag {
        None => None,
        Some(tag) => Some(
            other_language(state, Some(tag))
                .filter(|_| kind.to_patron())
                .ok_or_else(|| refused("unknown language"))?,
        ),
    };
    if branch.is_some() && !kind.of_a_branch() {
        return Err(refused("this notice has no text of a branch"));
    }
    Ok(Scope {
        branch: branch.map(BranchId),
        language,
    })
}

/// The address of the texts of `scope`, where zero is the library; `saved` once one of them
/// was.
fn texts_url(scope: Scope, saved: bool) -> String {
    let mut query = Vec::new();
    if saved {
        query.push("saved=1".to_owned());
    }
    query.push(format!("unidade={}", scope.branch.map_or(0, |id| id.0)));
    if let Some(language) = scope.language {
        query.push(format!("idioma={}", language.tag()));
    }
    format!("{PATH}?{}#notice-texts", query.join("&"))
}

/// The languages the texts are written in, the library's first; none while it offers one.
fn text_languages(state: &AppState, scope: Scope) -> Vec<NoticeTextLanguage> {
    let others = state.other_languages();
    if others.is_empty() {
        return Vec::new();
    }
    let row = |shown: Language, other: bool| {
        let language = other.then_some(shown);
        NoticeTextLanguage {
            tag: shown.tag(),
            name: shown.own_name(),
            url: texts_url(Scope { language, ..scope }, false),
            current: scope.language == language,
            other,
        }
    };
    std::iter::once(row(state.library_language(), false))
        .chain(others.into_iter().map(|language| row(language, true)))
        .collect()
}

/// Whose texts there are, the library's first; none while it has one branch.
fn text_branches(t: &I18n, names: &Names, scope: Scope) -> Vec<NoticeTextBranch> {
    if names.branches.len() < 2 {
        return Vec::new();
    }
    let row = |branch: Option<BranchId>, name: String| NoticeTextBranch {
        id: branch.map(|branch| branch.0),
        name,
        url: texts_url(Scope { branch, ..scope }, false),
        current: scope.branch == branch,
    };
    std::iter::once(row(None, t.get("notices-texts-library")))
        .chain(
            names
                .branches
                .iter()
                .map(|branch| row(Some(branch.id), branch.name.clone())),
        )
        .collect()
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
            let branch =
                crate::active_branch::rules_open_at(&state, &session, params.branch, |policy| {
                    policy.overdue_notices_at_session_branch().value
                })
                .await;
            let of =
                crate::active_branch::rules_open_at(&state, &session, params.unidade, |policy| {
                    policy.notice_texts_at_session_branch().value
                })
                .await;
            let shown = Shown {
                branch,
                category: chosen(params.category).map(PatronCategoryId),
                typed: None,
                typed_text: None,
                saved: params.saved.is_some(),
                refused: None,
                scope: Scope {
                    branch: of,
                    language: other_language(&state, params.idioma.as_deref()),
                },
                ..Shown::default()
            };
            page(&state, &session, book, shown, StatusCode::OK).await
        }
        Err(response) => *response,
    }
}

/// An overdue rule as posted.
struct PostedRule {
    csrf: String,
    branch: Option<BranchId>,
    category: PatronCategoryId,
    levels: [LevelFields; 3],
    /// The mark of the rule as the form showed it; empty when it sent none.
    read: String,
}

/// The posted overdue rule: the scope, then `d1`..`d3` (days) and `e`, `p`, `r` with the
/// level's number for e-mail, print and restriction.
fn read_rule(fields: &[(String, String)]) -> Option<PostedRule> {
    let (mut csrf, mut read) = (String::new(), String::new());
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
            ("read", ..) => read.clone_from(value),
            ("branch", ..) => branch = chosen(Some(id()?)).map(BranchId),
            ("category", ..) => category = chosen(Some(id()?)).map(PatronCategoryId),
            (_, "d", Some(level)) => value.trim().clone_into(&mut level.delay),
            (_, "e", Some(level)) => level.transports.email = true,
            (_, "p", Some(level)) => level.transports.print = true,
            (_, "r", Some(level)) => level.restrict = true,
            _ => return None,
        }
    }
    Some(PostedRule {
        csrf,
        branch,
        category: category?,
        levels,
        read,
    })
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
    let Some(PostedRule {
        csrf,
        branch,
        category,
        levels: typed,
        read,
    }) = read_rule(&fields)
    else {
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
                read: ReadMark::sent(&read),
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
        read,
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

/// `POST /equipe/admin/avisos/vencimento`: the notices before and on the due date of each
/// category, in fields ending with `.<category>`; only the categories whose fields changed
/// since the page was opened are sent, and all of them are refused when someone else changed
/// one of those (docs/specs/circulation/due-notices.md, item 2).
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
    let mut typed = Vec::new();
    let mut changed_meanwhile = false;
    for (category, _) in &names.categories {
        let kept = stored.due_of(*category);
        let suffix = format!(".{}", category.0);
        let Some(wanted) = crate::due_notices::read_fields(&fields, &suffix, kept, boxes) else {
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
        let name = format!("lido{suffix}");
        let sent = (fields.iter().find(|(field, _)| *field == name))
            .map_or_else(String::new, |(_, mark)| mark.clone());
        let read = ReadMark::sent(&sent);
        typed.push((*category, wanted, sent));
        // A category left as it was read keeps what someone else gave it meanwhile.
        if wanted == kept || read == Some(ReadMark::of(&wanted)) {
            continue;
        }
        changed_meanwhile |= (read.as_ref()).is_some_and(|read| *read != ReadMark::of(&kept));
        changes.push(NoticeChange::Due {
            category: *category,
            notices: wanted,
            read,
        });
    }
    if !changed_meanwhile {
        for change in changes {
            match apply(&book, &session, change).await {
                Ok(()) => {}
                Err(CirculationDeskError::Refused(CirculationRefusal::Stale)) => {
                    changed_meanwhile = true;
                }
                Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
            }
        }
    }
    if changed_meanwhile {
        let shown = Shown {
            typed_due: Some(typed),
            refused: Some(refusal_text(&state.inner.i18n, &CirculationRefusal::Stale)),
            ..Shown::default()
        };
        let status = StatusCode::UNPROCESSABLE_ENTITY;
        return page(&state, &session, book, shown, status).await;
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
    let preview = shown.preview.as_ref().map(|(kind, text)| {
        let preview = preview_of(state, &names, shown.scope, (*kind, text));
        (*kind, preview)
    });
    let category = shown
        .category
        .or_else(|| names.categories.first().map(|(id, _)| *id));
    let (typed, levels_read) = if let Some(typed) = shown.typed {
        (typed, shown.read.clone())
    } else {
        let levels = category.map_or(&[][..], |id| stored.levels_at(shown.branch, id));
        (fields_of(levels), ReadMark::of(&levels).as_str().to_owned())
    };
    let boxes = crate::due_notices::Boxes::of(state).await;
    let mut response = render(&StaffNoticeRules {
        t,
        csrf: &session.csrf,
        gaps: stored.overdue_gaps(&names.branches, &names.categories),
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
        levels_read,
        due: due_rows(&names, &stored, shown.typed_due.as_deref(), boxes),
        texts: NoticeTextKind::ALL
            .iter()
            .filter(|kind| offered(state, **kind))
            .filter(|kind| shown.scope.language.is_none() || kind.to_patron())
            .filter(|kind| shown.scope.branch.is_none() || kind.of_a_branch())
            .map(|kind| {
                let typed = Typed {
                    text: shown.typed_text.as_ref(),
                    short: shown.typed_short.as_ref(),
                    read: &shown.read,
                };
                NoticeTextForm {
                    preview: preview
                        .as_ref()
                        .filter(|(previewed, _)| previewed == kind)
                        .map(|(_, preview)| preview.clone()),
                    ..text_form(state, &in_force(state, &stored, shown.scope), &typed, *kind)
                }
            })
            .collect(),
        languages: text_languages(state, shown.scope),
        text_branches: text_branches(t, &names, shown.scope),
        phone: state.phone.is_some(),
        tested: shown.tested,
        saved: shown.saved,
        refused: shown.refused,
    });
    *response.status_mut() = status;
    response
}

/// The notices of each category, as stored or as they were typed, with the mark of what the
/// person read.
fn due_rows(
    names: &Names,
    stored: &NoticeRules,
    typed: Option<&[(PatronCategoryId, DueNotices, String)]>,
    boxes: crate::due_notices::Boxes,
) -> Vec<(String, DueNoticesForm, String)> {
    let row = |(id, name): &(PatronCategoryId, String)| {
        let mut typed = typed.into_iter().flatten();
        let (notices, read) = if let Some((_, notices, read)) = typed.find(|(of, ..)| of == id) {
            (*notices, read.clone())
        } else {
            let notices = stored.due_of(*id);
            (notices, ReadMark::of(&notices).as_str().to_owned())
        };
        let form = crate::due_notices::form_of(notices, format!(".{}", id.0), boxes);
        (name.clone(), form, read)
    };
    names.categories.iter().map(row).collect()
}

/// `text` filled in for a fictional reader of the branch whose text it is, or of the first one
/// (spec, item 53).
fn preview_of(
    state: &AppState,
    names: &Names,
    scope: Scope,
    (kind, text): (NoticeTextKind, &Previewed),
) -> NoticePreview {
    let screen = &state.inner.i18n;
    let t = scope
        .language
        .map_or(screen, |language| state.texts_in(language));
    let mut branches = names.branches.iter();
    let branch = branches.find(|row| scope.branch.is_none_or(|branch| row.id == branch));
    let contact = branch
        .and_then(|branch| names.contacts.iter().find(|(id, _)| *id == branch.id))
        .map(|(_, contact)| contact.clone());
    let sample = Sample {
        t,
        screen,
        now: crate::circulation::now(state),
        library: branch.map_or_else(
            || t.get("card-sample-1-home-branch"),
            |row| row.name.clone(),
        ),
        contact: contact.unwrap_or_default(),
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
        NoticeTextKind::Suggestion(_) => state.takes_suggestions(),
        NoticeTextKind::Claim => state.claim_mail.is_some(),
        NoticeTextKind::Order | NoticeTextKind::OrderClaim => state.order_mail.is_some(),
        NoticeTextKind::SerialAlert => state.serial_alerts.is_some(),
        NoticeTextKind::Request(_) => state.modules.requests().is_some(),
        NoticeTextKind::Booking(_) => state.modules.has_bookings(),
        NoticeTextKind::AskedBack => state.modules.has_recalls(),
        NoticeTextKind::Work(_) => state.modules.works().is_some(),
        NoticeTextKind::PartnerRequest => {
            state.ask_mail.is_some() && state.modules.requests().is_some()
        }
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

/// A notice's text as typed, after a refusal or for its preview: the e-mail text or the short
/// one, and the mark it was read with.
struct Typed<'a> {
    text: Option<&'a (NoticeTextKind, NoticeText)>,
    short: Option<&'a (NoticeTextKind, String)>,
    read: &'a str,
}

/// The texts of one scope, and what goes out where it has none.
struct InForce<'a> {
    stored: &'a NoticeRules,
    scope: Scope,
    /// The interface texts in its language, with the built-in texts of the notices.
    t: &'a I18n,
}

fn in_force<'a>(state: &'a AppState, stored: &'a NoticeRules, scope: Scope) -> InForce<'a> {
    let language = scope.language;
    InForce {
        stored,
        scope,
        t: language.map_or(&state.inner.i18n, |language| state.texts_in(language)),
    }
}

impl InForce<'_> {
    /// The text `kind` has at `scope`, in the list of what is stored.
    fn at(&self, scope: Scope, kind: NoticeTextKind) -> Option<&NoticeText> {
        self.stored.text_at(scope.branch, scope.language, kind)
    }

    fn at_short(&self, scope: Scope, kind: NoticeTextKind) -> Option<&String> {
        self.stored
            .short_text_at(scope.branch, scope.language, kind)
    }

    /// Where a text is looked for when this scope has none, in order: the library's in the
    /// same language, then the branch's and the library's in the library's language
    /// (docs/specs/circulation/notices.md, item 56).
    fn others(&self) -> impl Iterator<Item = Scope> + use<> {
        let own = self.scope;
        let library = Scope {
            branch: None,
            ..own
        };
        let main = Scope {
            language: None,
            ..own
        };
        [library, main, Scope::default()]
            .into_iter()
            .filter(move |scope| *scope != own)
    }

    /// The text that goes out while this scope has none, when somebody wrote one.
    fn fallback(&self, kind: NoticeTextKind) -> Option<&NoticeText> {
        self.others().find_map(|scope| self.at(scope, kind))
    }

    fn fallback_short(&self, kind: NoticeTextKind) -> Option<&String> {
        self.others().find_map(|scope| self.at_short(scope, kind))
    }

    /// What goes out while this scope has no text: the first one written, or the built-in one.
    fn without_own(&self, kind: NoticeTextKind) -> NoticeText {
        self.fallback(kind)
            .cloned()
            .unwrap_or_else(|| built_in_text(self.t, kind))
    }

    fn without_own_short(&self, kind: NoticeTextKind) -> String {
        self.fallback_short(kind)
            .cloned()
            .unwrap_or_else(|| built_in_short_text(self.t, kind))
    }
}

/// The form of one notice's text: as typed, the library's, or what goes out without it.
fn text_form(
    state: &AppState,
    texts: &InForce<'_>,
    typed: &Typed<'_>,
    kind: NoticeTextKind,
) -> NoticeTextForm {
    let t = &state.inner.i18n;
    let short_own = texts.at_short(texts.scope, kind);
    let saved_short = short_own
        .cloned()
        .unwrap_or_else(|| texts.without_own_short(kind));
    let typed_short = typed.short.filter(|(typed, _)| *typed == kind);
    let short = typed_short.map_or_else(|| saved_short.clone(), |(_, text)| text.clone());
    let own = texts.at(texts.scope, kind);
    let saved = own.cloned().unwrap_or_else(|| texts.without_own(kind));
    let typed_text = typed.text.filter(|(typed, _)| *typed == kind);
    let text = typed_text.map_or_else(|| saved.clone(), |(_, text)| text.clone());
    let read = |as_typed: bool, stored: ReadMark| {
        let mark = if as_typed {
            typed.read
        } else {
            stored.as_str()
        };
        mark.to_owned()
    };
    let placeholders = kind
        .placeholders()
        .iter()
        .map(|name| format!("{{{name}}}"))
        .collect::<Vec<_>>()
        .join(" ");
    NoticeTextForm {
        read: read(typed_text.is_some(), ReadMark::of(&own)),
        short_read: read(typed_short.is_some(), ReadMark::of(&short_own)),
        state: NoticeTextState {
            own: own.is_some(),
            main: own.is_none() && texts.fallback(kind).is_some(),
            unsaved: text != saved,
        },
        short_state: NoticeTextState {
            own: short_own.is_some(),
            main: short_own.is_none() && texts.fallback_short(kind).is_some(),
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
    /// The tag of the language it is written in, when it is not the library's.
    idioma: Option<String>,
    /// The branch it is of, when it is not the library's.
    unidade: Option<i64>,
    /// The mark of the text as the form showed it.
    #[serde(default)]
    read: String,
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
    let scope = match text_scope(&state, (fields.unidade, fields.idioma.as_deref()), kind) {
        Ok(scope) => scope,
        Err(response) => return *response,
    };
    let Some(stored) = stored(&book).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let offered = in_force(&state, &stored, scope).without_own(kind);
    // Saving the text offered for a notice that waits for the library's is what turns it on;
    // only the one in the library's language does.
    let own = (kind.waits_for_library_text() && scope.language.is_none())
        || typed.subject.trim() != offered.subject.trim()
        || typed.body.trim() != offered.body.trim();
    let text = (fields.default.is_none() && own).then(|| typed.clone());
    let change = NoticeChange::Text {
        kind,
        branch: scope.branch,
        language: scope.language,
        text,
        read: ReadMark::sent(&fields.read),
    };
    let refused = match apply(&book, &session, change).await {
        Ok(()) => return Redirect::to(&texts_url(scope, true)).into_response(),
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
        scope,
        read: fields.read,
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
    /// The tag of the language it is written in, when it is not the library's.
    idioma: Option<String>,
    /// The branch it is of, when it is not the library's.
    unidade: Option<i64>,
    /// The mark of the text as the form showed it.
    #[serde(default)]
    read: String,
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
    let scope = match text_scope(&state, (fields.unidade, fields.idioma.as_deref()), kind) {
        Ok(scope) => scope,
        Err(response) => return *response,
    };
    let Some(stored) = stored(&book).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let offered = in_force(&state, &stored, scope).without_own_short(kind);
    let text = (fields.default.is_none() && fields.text.trim() != offered.trim())
        .then(|| fields.text.clone());
    let change = NoticeChange::ShortText {
        kind,
        branch: scope.branch,
        language: scope.language,
        text,
        read: ReadMark::sent(&fields.read),
    };
    let refused = match apply(&book, &session, change).await {
        Ok(()) => return Redirect::to(&texts_url(scope, true)).into_response(),
        Err(CirculationDeskError::Refused(refusal)) => refusal_text(t, &refusal),
        Err(CirculationDeskError::Busy | CirculationDeskError::Unavailable(_)) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    let shown = Shown {
        typed_short: Some((kind, fields.text)),
        refused: Some(refused),
        scope,
        read: fields.read,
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
    let scope = match text_scope(&state, (fields.unidade, fields.idioma.as_deref()), kind) {
        Ok(scope) => scope,
        Err(response) => return *response,
    };
    let text = checked_text(kind, &typed).map(Previewed::Mail);
    let shown = Shown {
        typed_text: Some((kind, typed)),
        scope,
        read: fields.read,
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
    let scope = match text_scope(&state, (fields.unidade, fields.idioma.as_deref()), kind) {
        Ok(scope) => scope,
        Err(response) => return *response,
    };
    let text = checked_short_text(kind, &fields.text).map(Previewed::Short);
    let shown = Shown {
        typed_short: Some((kind, fields.text)),
        scope,
        read: fields.read,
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
        let posted = read_rule(&fields(&[
            ("csrf", "t"),
            ("read", "seen"),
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
            (posted.csrf.as_str(), posted.branch, posted.category),
            ("t", None, PatronCategoryId(4))
        );
        assert_eq!(posted.read, "seen");
        let levels = levels_of(&posted.levels).unwrap();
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
