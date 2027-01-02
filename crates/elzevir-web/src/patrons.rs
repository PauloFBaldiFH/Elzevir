// SPDX-License-Identifier: GPL-3.0-or-later
//! Patrons behind the wall: search, record and categories
//! (docs/specs/circulation/patrons.md, items 10 to 14; interface §18).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::patrons::{
    CategoryChange, MAX_SEARCH_ROWS, PatronCommand, PatronDesk, PatronDeskError, PatronPage,
    PatronQuery, PatronRefusal,
};
use elzevir_app::read_mark::ReadMark;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::catalog::Money;
use elzevir_domain::guarantor::{GuaranteeLimits, GuaranteeRule};
use elzevir_domain::patron::{Enrolment, PatronCategoryId};
use elzevir_web_templates::{CategoryLine, I18n, StaffPatronCategories, StaffPatrons};
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};
use serde::Deserialize;

use crate::patron_account::typed_amount;
use crate::patron_card::{ZoomScreen, patron_line, zoom};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

const CATEGORIES: &str = "/equipe/leitores/categorias";

/// The search's address.
const SEARCH: &str = "/equipe/leitores";

/// The highest page the address may ask for, so the offset stays small.
const MAX_PAGE: usize = 10_000;

/// The session and the desk, or the response that stops the request.
pub(crate) fn open(
    state: &AppState,
    headers: &HeaderMap,
    allowed: impl Fn(&ActiveSession) -> bool,
) -> Result<(ActiveSession, Arc<dyn PatronDesk>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    if !allowed(&session) {
        return Err(Box::new(crate::refusal::lacking(&session, allowed)));
    }
    let Some(desk) = state.patrons.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    Ok((session, desk))
}

pub(crate) fn sees_patrons(session: &ActiveSession) -> bool {
    session.identity.can(Permission::OperateDesk) || session.identity.can(Permission::SeePatrons)
}

pub(crate) fn failed(error: &PatronDeskError) -> Response {
    match error {
        PatronDeskError::Refused(PatronRefusal::UnknownPatron) => {
            StatusCode::NOT_FOUND.into_response()
        }
        PatronDeskError::Refused(PatronRefusal::OtherBranch(_)) => {
            StatusCode::FORBIDDEN.into_response()
        }
        PatronDeskError::Refused(refusal) => {
            (StatusCode::UNPROCESSABLE_ENTITY, refusal.to_string()).into_response()
        }
        PatronDeskError::Busy | PatronDeskError::Unavailable(_) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// The account a page names patrons for, when it may see patrons at all; the store names
/// only the ones it sees (staff-profiles.md, item 42c).
pub(crate) fn names_for(session: &ActiveSession) -> Option<StaffId> {
    sees_patrons(session).then_some(session.identity.id)
}

/// A date as the library writes it, or the language when it has not chosen
/// (docs/specs/opac/written-forms.md, item 1).
pub(crate) fn shown(t: &I18n, day: Date) -> String {
    t.forms().date.write(t.language(), day)
}

/// The day and the time of `at`, both as the library writes them.
pub(crate) fn moment_text(t: &I18n, at: DateTime) -> String {
    t.forms().moment(t.language(), at)
}

/// A moment of the audit log, which is in UTC and says so: `2026-11-16T15:32:22Z` reads
/// `2026-11-16 15:32 UTC` (docs/specs/catalog/history.md, item 5).
pub(crate) fn logged_text(t: &I18n, at: &str) -> String {
    at.parse::<Timestamp>().map_or_else(
        |_| at.to_owned(),
        |moment| {
            let moment = moment.to_zoned(TimeZone::UTC).datetime();
            format!("{} UTC", moment_text(t, moment))
        },
    )
}

/// A time of the day as the library writes it (docs/specs/opac/written-forms.md, item 1).
pub(crate) fn clock(t: &I18n, time: Time) -> String {
    t.forms().time.write(time)
}

/// Today in the library's time zone.
pub(crate) fn today(state: &AppState) -> Date {
    now(state).date()
}

/// The moment, in the library's time zone.
pub(crate) fn now(state: &AppState) -> Zoned {
    Timestamp::now().to_zoned(state.inner.config.time_zone.clone())
}

pub(crate) fn full_name(surname: &str, first_name: Option<&str>) -> String {
    match first_name {
        Some(first) => format!("{surname}, {first}"),
        None => surname.to_owned(),
    }
}

/// Query string of the search.
#[derive(Deserialize)]
pub(crate) struct SearchParams {
    #[serde(default)]
    q: String,
    /// `1` after a patron was anonymized.
    anonimizado: Option<String>,
    /// `1` after a record made by mistake was deleted.
    apagado: Option<String>,
    /// `encerrado` after a service ended, `nenhum` when there was none to go back to
    /// (interface §24.4, item 5).
    atendimento: Option<String>,
    /// The page asked for, from 1 (docs/specs/circulation/patrons.md, item 10).
    pagina: Option<String>,
}

impl SearchParams {
    /// The message about the record that just left, anonymized or deleted.
    fn done(&self) -> Option<&'static str> {
        if self.anonimizado.as_deref() == Some("1") {
            Some("patron-anonymized")
        } else if self.apagado.as_deref() == Some("1") {
            Some("patron-deleted")
        } else {
            None
        }
    }

    /// The page asked for: 1 when absent or unreadable, at most [`MAX_PAGE`].
    fn page(&self) -> usize {
        self.pagina
            .as_deref()
            .and_then(|page| page.trim().parse().ok())
            .unwrap_or(1)
            .clamp(1, MAX_PAGE)
    }
}

/// The search's address for `typed` on `page`.
fn search_url(typed: &str, page: usize) -> String {
    let mut pairs = vec![("q", typed.to_owned())];
    if page > 1 {
        pairs.push(("pagina", page.to_string()));
    }
    // Encoding pairs of strings cannot fail.
    format!(
        "{SEARCH}?{}",
        serde_urlencoded::to_string(pairs).unwrap_or_default()
    )
}

/// How many pages `total` patrons fill, at least one.
fn pages(total: u64) -> usize {
    usize::try_from(total)
        .unwrap_or(usize::MAX)
        .div_ceil(MAX_SEARCH_ROWS)
        .max(1)
}

/// `GET /equipe/leitores`: the search. A card number found alone opens its record.
pub(crate) async fn search(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<SearchParams>,
) -> Response {
    let (session, desk) = match open(&state, &headers, sees_patrons) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let actor = session.identity.id;
    let query = PatronQuery::parse(&params.q);
    let page = params.page();
    let offset = (page - 1) * MAX_SEARCH_ROWS;
    let PatronPage { rows, total } = match query.clone() {
        None => PatronPage::default(),
        Some(query) => {
            match tokio::task::spawn_blocking(move || desk.search_page(actor, &query, offset)).await
            {
                Ok(Ok(found)) => found,
                Ok(Err(error)) => return failed(&error),
                Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
            }
        }
    };
    if let (Some(query), [only], 1) = (&query, rows.as_slice(), total)
        && only.cardnumber == query.cardnumber
    {
        return Redirect::to(&format!("/equipe/leitores/{}", only.id.0)).into_response();
    }
    // A page past the end shows the last one.
    if rows.is_empty() && page > pages(total) && total > 0 {
        return Redirect::to(&search_url(params.q.trim(), pages(total))).into_response();
    }
    let can_manage = session.identity.can(Permission::EditPatrons);
    let detail_requests = match state.details.clone().filter(|_| can_manage) {
        Some(details) => match tokio::task::spawn_blocking(move || details.waiting(actor)).await {
            Ok(Ok(waiting)) => waiting.len() as u64,
            Ok(Err(_)) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        },
        None => 0,
    };
    let erasure_requests = match crate::patron_erasure::waiting(&state, &session).await {
        Ok(waiting) => waiting.map_or(0, |waiting| waiting.len() as u64),
        Err(status) => return status.into_response(),
    };
    let registrations = if can_manage {
        crate::waiting_registrations::opening_count(&state, &session)
            .await
            .unwrap_or(0)
    } else {
        0
    };
    let keeps = crate::card_batches::keeps_card_batches(&state, &session);
    let ids = || rows.iter().map(|row| row.id.0);
    let card_batch_url = keeps.then(|| crate::card_batch_ways::choose_url(ids()));
    let card_print_url = keeps.then(|| crate::card_print::listed_url(ids()));
    let t = &state.inner.i18n;
    let now = Timestamp::now().to_zoned(state.inner.config.time_zone.clone());
    let typed = params.q.trim();
    let sees_only = crate::patron_sight::sees_only(&state, &session).await;
    let shows_first_name = crate::patron_form_rules::shows_first_name(&state).await;
    render(&StaffPatrons {
        t,
        query: &params.q,
        suggests: crate::patron_suggestions::on(&state).then_some(crate::patron_suggestions::PATH),
        searched: query.is_some(),
        sees_only,
        total,
        first: offset as u64 + 1,
        previous_url: (page > 1).then(|| search_url(typed, page - 1)),
        next_url: (page < pages(total)).then(|| search_url(typed, page + 1)),
        rows: rows
            .into_iter()
            .map(|row| patron_line(t, row, &now, shows_first_name))
            .collect(),
        zoom: zoom(&headers, &session, ZoomScreen::PatronList),
        can_manage,
        done: params.done(),
        service_key: match params.atendimento.as_deref() {
            Some("encerrado") => Some("service-ended"),
            Some("nenhum") => Some("service-none"),
            _ => None,
        },
        detail_requests,
        registrations,
        erasure_requests,
        card_batch_url,
        card_print_url,
    })
}

/// Query string of the categories page.
#[derive(Deserialize)]
pub(crate) struct CategoriesParams {
    saved: Option<String>,
}

impl CategoriesParams {
    /// Whether the page follows a stored change.
    pub(crate) const fn saved(&self) -> bool {
        self.saved.is_some()
    }
}

/// `GET /equipe/leitores/categorias`.
pub(crate) async fn categories(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<CategoriesParams>,
) -> Response {
    match open(&state, &headers, |session| {
        session.identity.can(Permission::EditPatrons)
    }) {
        Ok((session, desk)) => {
            categories_page(&state, &session, desk, params.saved.is_some(), None).await
        }
        Err(response) => *response,
    }
}

/// One posted category form.
#[derive(Deserialize)]
pub(crate) struct CategoryForm {
    csrf: String,
    action: String,
    #[serde(default)]
    id: Option<i64>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    months: String,
    #[serde(default)]
    until: String,
    /// `never`, `allowed` or `required` (docs/specs/circulation/guarantors.md, item 2).
    #[serde(default)]
    guarantee: String,
    #[serde(default)]
    may_guarantee: Option<String>,
    /// Every patron is told that the enrolment is about to end
    /// (docs/specs/circulation/expiry-notices.md, item 3).
    #[serde(default)]
    expiry_notice: Option<String>,
    /// Ticked when the long overdue run leaves the category alone
    /// (docs/specs/circulation/account.md, item 25a).
    #[serde(default)]
    long_overdue_spared: Option<String>,
    /// Ticked when the category's patrons may pick a hold up where the title is on the shelf
    /// (docs/specs/circulation/holds.md, item 4.10).
    #[serde(default)]
    shelf_pickup_allowed: Option<String>,
    /// Ticked when who enrols on the OPAC waits in the category
    /// (docs/specs/opac/patron-account.md, item 35).
    #[serde(default)]
    registration_waits: Option<String>,
    /// `1` when its patrons suggest purchases on the OPAC.
    #[serde(default)]
    may_suggest: Option<String>,
    /// Sent by the form that has the mark, so that one without it changes nothing.
    #[serde(default)]
    sends_shown: String,
    /// Ticked when its patrons send works to the repository
    /// (docs/specs/repository/academic-output.md, item 14).
    #[serde(default)]
    sends_works: Option<String>,
    /// The list of relationships, one per line (item 1).
    #[serde(default)]
    relationships: String,
    /// What the guarantees may owe, empty for no limit (item 10).
    #[serde(default)]
    guarantees_limit: String,
    /// What the family may owe, empty for no limit (item 10).
    #[serde(default)]
    family_limit: String,
    /// The mark of the category, or of the list of relationships, as the form showed it.
    #[serde(default)]
    read: String,
}

impl CategoryForm {
    /// What was typed for a stored category, over what the page shows of it. The mark stays
    /// the one the form was opened with, so that a second "Save" is refused as well.
    fn over(&self, line: &mut CategoryLine) {
        line.name.clone_from(&self.name);
        line.months.clone_from(&self.months);
        line.until.clone_from(&self.until);
        line.guarantee = guarantee_word(self.guarantee());
        line.may_guarantee = self.may_guarantee.is_some();
        line.guarantees_limit.clone_from(&self.guarantees_limit);
        line.family_limit.clone_from(&self.family_limit);
        line.expiry_notice = self.expiry_notice.is_some();
        line.long_overdue_spared = self.long_overdue_spared.is_some();
        line.shelf_pickup_allowed = self.shelf_pickup_allowed.is_some();
        line.registration_waits = self.registration_waits.is_some();
        line.may_suggest = self.may_suggest.is_some();
        line.read.clone_from(&self.read);
    }

    fn guarantee(&self) -> GuaranteeRule {
        match self.guarantee.as_str() {
            "allowed" => GuaranteeRule::Allowed,
            "required" => GuaranteeRule::Required,
            _ => GuaranteeRule::Never,
        }
    }
}

/// A guarantee rule as its `<select>` names it.
fn guarantee_word(rule: GuaranteeRule) -> &'static str {
    match rule {
        GuaranteeRule::Never => "never",
        GuaranteeRule::Allowed => "allowed",
        GuaranteeRule::Required => "required",
    }
}

/// A limit typed on the categories screen; `Ok(None)` when empty.
fn typed_limit(text: &str) -> Result<Option<Money>, PatronRefusal> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    typed_amount(text)
        .map(Some)
        .ok_or(PatronRefusal::BadCategory)
}

/// A limit as its input shows it: empty for none.
pub(crate) fn shown_limit(limit: Option<Money>) -> String {
    limit.map_or_else(String::new, |Money(cents)| {
        format!("{},{:02}", cents / 100, cents % 100)
    })
}

/// The commands a form asks for, in order; `Err` with a refusal for a period that is
/// neither months nor a date, an empty list for a form that makes no sense.
fn category_commands(form: &CategoryForm) -> Result<Vec<PatronCommand>, PatronRefusal> {
    if form.action == "relationships" {
        let names = form
            .relationships
            .lines()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect();
        return Ok(vec![PatronCommand::SetRelationships {
            names,
            read: ReadMark::sent(&form.read),
        }]);
    }
    let mut commands: Vec<PatronCommand> = category_change(form)?
        .into_iter()
        .map(PatronCommand::ChangeCategory)
        .collect();
    if let ("update", Some(id)) = (form.action.as_str(), form.id) {
        commands.push(PatronCommand::ChangeCategory(
            CategoryChange::SetGuarantee {
                category: PatronCategoryId(id),
                rule: form.guarantee(),
                may_guarantee: form.may_guarantee.is_some(),
                limits: GuaranteeLimits {
                    guarantees: typed_limit(&form.guarantees_limit)?,
                    family: typed_limit(&form.family_limit)?,
                },
            },
        ));
        commands.push(PatronCommand::ChangeCategory(
            CategoryChange::SetExpiryNotice {
                category: PatronCategoryId(id),
                always: form.expiry_notice.is_some(),
            },
        ));
        commands.push(PatronCommand::ChangeCategory(
            CategoryChange::SetLongOverdue {
                category: PatronCategoryId(id),
                spared: form.long_overdue_spared.is_some(),
            },
        ));
        commands.push(PatronCommand::ChangeCategory(
            CategoryChange::SetShelfPickup {
                category: PatronCategoryId(id),
                allowed: form.shelf_pickup_allowed.is_some(),
            },
        ));
        commands.push(PatronCommand::ChangeCategory(CategoryChange::SetWaiting {
            category: PatronCategoryId(id),
            waits: form.registration_waits.is_some(),
        }));
        commands.push(PatronCommand::ChangeCategory(CategoryChange::SetSuggests {
            category: PatronCategoryId(id),
            allowed: form.may_suggest.is_some(),
        }));
        if form.sends_shown == "1" {
            commands.push(PatronCommand::ChangeCategory(CategoryChange::SetSends {
                category: PatronCategoryId(id),
                allowed: form.sends_works.is_some(),
            }));
        }
    }
    Ok(commands)
}

/// The change a form asks for; `Err` with a refusal for a period that is neither months
/// nor a date, `Ok(None)` for a form that makes no sense.
fn category_change(form: &CategoryForm) -> Result<Option<CategoryChange>, PatronRefusal> {
    let enrolment = || match (form.months.trim(), form.until.trim()) {
        (months, "") => months
            .parse()
            .map(Enrolment::Months)
            .map_err(|_| PatronRefusal::BadCategory),
        ("", until) => until
            .parse()
            .map(Enrolment::Until)
            .map_err(|_| PatronRefusal::BadCategory),
        _ => Err(PatronRefusal::BadCategory),
    };
    Ok(match (form.action.as_str(), form.id) {
        ("create", _) => Some(CategoryChange::Create {
            name: form.name.clone(),
            enrolment: enrolment()?,
        }),
        ("update", Some(id)) => Some(CategoryChange::Update {
            category: PatronCategoryId(id),
            name: form.name.clone(),
            enrolment: enrolment()?,
            read: ReadMark::sent(&form.read),
        }),
        ("delete", Some(id)) => Some(CategoryChange::Delete(PatronCategoryId(id))),
        _ => None,
    })
}

/// `POST /equipe/leitores/categorias`.
pub(crate) async fn change_category(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<CategoryForm>,
) -> Response {
    let (session, desk) = match open(&state, &headers, |session| {
        session.identity.can(Permission::EditPatrons)
    }) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let commands = match category_commands(&form) {
        Ok(commands) if commands.is_empty() => {
            return (StatusCode::BAD_REQUEST, "unknown change").into_response();
        }
        Ok(commands) => commands,
        Err(refusal) => {
            return refused_page(&state, &session, desk, refusal, &form).await;
        }
    };
    let actor = session.identity.id;
    let writer = Arc::clone(&desk);
    // The rules follow the name and period, and stop at the first refusal.
    let outcome = tokio::task::spawn_blocking(move || {
        commands
            .into_iter()
            .try_fold(None, |_, command| writer.apply(actor, command).map(Some))
    })
    .await;
    match outcome {
        Ok(Ok(_)) => Redirect::to(&format!("{CATEGORIES}?saved=1")).into_response(),
        Ok(Err(PatronDeskError::Refused(refusal))) => {
            refused_page(&state, &session, desk, refusal, &form).await
        }
        Ok(Err(error)) => failed(&error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

async fn refused_page(
    state: &AppState,
    session: &ActiveSession,
    desk: Arc<dyn PatronDesk>,
    refusal: PatronRefusal,
    form: &CategoryForm,
) -> Response {
    let refused = Some((refusal.message_key(), form));
    let mut response = categories_page(state, session, desk, false, refused).await;
    if response.status() == StatusCode::OK {
        *response.status_mut() = match refusal {
            PatronRefusal::CategoryNameTaken
            | PatronRefusal::CategoryInUse
            | PatronRefusal::FormStale => StatusCode::CONFLICT,
            PatronRefusal::UnknownCategory => StatusCode::NOT_FOUND,
            _ => StatusCode::UNPROCESSABLE_ENTITY,
        };
    }
    response
}

async fn categories_page(
    state: &AppState,
    session: &ActiveSession,
    desk: Arc<dyn PatronDesk>,
    saved: bool,
    refused: Option<(&'static str, &CategoryForm)>,
) -> Response {
    let read = tokio::task::spawn_blocking(move || {
        Ok::<_, PatronDeskError>((desk.categories()?, desk.relationships()?))
    })
    .await;
    let (categories, relationships) = match read {
        Ok(Ok(read)) => read,
        Ok(Err(error)) => return failed(&error),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    // A refused list stays as typed, with the mark it was opened with.
    let refused_list = refused
        .map(|(_, form)| form)
        .filter(|form| form.action == "relationships");
    let t = &state.inner.i18n;
    let changes_rules = crate::staff_bar::POLICIES
        .iter()
        .any(|needed| session.identity.can(*needed));
    render(&StaffPatronCategories {
        t,
        csrf: &session.csrf,
        categories: categories
            .into_iter()
            .map(|category| {
                let (months, until) = match category.enrolment {
                    Enrolment::Months(months) => (months.to_string(), String::new()),
                    Enrolment::Until(day) => (String::new(), day.to_string()),
                };
                let read = category.mark().as_str().to_owned();
                let mut line = CategoryLine {
                    id: category.id.0,
                    in_the_file: state.in_the_file(&category.name, false),
                    name: category.name,
                    months,
                    until,
                    patrons: t
                        .get_numbers("patron-category-patrons", &[("count", category.patrons)]),
                    guarantee: guarantee_word(category.guarantee),
                    may_guarantee: category.may_guarantee,
                    expiry_notice: category.expiry_notice,
                    long_overdue_spared: category.long_overdue_spared,
                    shelf_pickup_allowed: category.shelf_pickup_allowed,
                    registration_waits: category.registration_waits,
                    may_suggest: category
                        .may_suggest
                        .unwrap_or_else(|| !state.suggestions_left_out.contains(&category.id)),
                    sends_works: state.modules.works().map(|_| category.sends_works),
                    guarantees_limit: shown_limit(category.limits.guarantees),
                    family_limit: shown_limit(category.limits.family),
                    fee: category.fee.map(|fee| {
                        t.get_with(
                            "enrolment-fee-of",
                            "amount",
                            &crate::circulation::money(t, fee),
                        )
                    }),
                    rules: changes_rules
                        .then(|| crate::circulation_rules::address_of_category(category.id)),
                    read,
                };
                let typed = refused
                    .map(|(_, form)| form)
                    .filter(|form| form.action == "update" && form.id == Some(line.id));
                if let Some(form) = typed {
                    form.over(&mut line);
                }
                line
            })
            .collect(),
        relationships_read: refused_list.map_or_else(
            || ReadMark::of(&relationships).as_str().to_owned(),
            |form| form.read.clone(),
        ),
        relationships: refused_list.map_or_else(
            || relationships.join("\n"),
            |form| form.relationships.clone(),
        ),
        saved,
        refused: refused.map(|(key, _)| key),
    })
}
