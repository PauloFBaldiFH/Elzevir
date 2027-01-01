// SPDX-License-Identifier: GPL-3.0-or-later
//! What an author writes of a work, kept to go on later (items 16 to 18).

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse as _, Redirect, Response};
use elzevir_app::repository::Licence;
use elzevir_app::submissions::{
    MAX_SUPPLEMENTS, SendRules, SentFile, SentRole, SentWork, Submission, SubmissionAction,
    SubmissionId, SubmissionRefusal, WorkForm,
};
use elzevir_web_templates::{
    FormOption, I18n, Notice, OpacWork, OpacWorkFile, OpacWorkForm, WorkAnswer, WorkTyped,
};
use serde::Deserialize;

use super::{Author, PAGE, address, author, explained, rules, with, words};
use crate::circulation::{ok, refused};
use crate::patron_login::no_store;
use crate::patrons::{shown, today};
use crate::security::tokens_match;
use crate::{AppState, render};

/// What the last action did.
#[derive(Deserialize)]
pub(super) struct Done {
    aviso: Option<String>,
}

/// The form as it is sent: the change of the work it was opened from, and what was typed.
#[derive(Deserialize)]
pub(super) struct Sent {
    csrf: String,
    #[serde(default)]
    version: i64,
    /// `enviar` for the button that saves and goes on to the sending.
    #[serde(default)]
    then: String,
    #[serde(flatten)]
    form: WorkForm,
}

fn option(value: &str, label: String) -> FormOption {
    FormOption {
        value: value.to_owned(),
        label,
        icon: None,
    }
}

/// The files of `work`, as its page lists them.
pub(super) fn files(t: &I18n, work: &Submission) -> Vec<OpacWorkFile> {
    let one = |file: &SentFile| OpacWorkFile {
        href: format!("{}/arquivos/{}", address(work.id), file.id.0),
        name: file.name.clone(),
        size: crate::opac::size_text(t, file.object.bytes),
        main: file.role == SentRole::Main,
    };
    work.files.iter().map(one).collect()
}

/// What was typed, for the fields of the page.
pub(super) fn typed(form: WorkForm) -> WorkTyped {
    WorkTyped {
        kind: form.kind,
        title: form.title,
        authors: form.authors,
        advisors: form.advisors,
        degree: form.degree,
        institution: form.institution,
        summary: form.summary,
        keywords: form.keywords,
        language: form.language,
        year: form.year,
        licence: form.licence,
        embargo_until: form.embargo_until,
        embargo_reason: form.embargo_reason,
        embargo_words: form.embargo_words,
    }
}

/// What the fields of a work offer, for its author and for who decides.
pub(super) struct Options {
    pub(super) languages: Vec<FormOption>,
    pub(super) licences: Vec<FormOption>,
    pub(super) reasons: Vec<FormOption>,
}

impl Options {
    pub(super) fn of(t: &I18n, form: &WorkForm) -> Self {
        let licence = |licence: Licence| {
            let name = crate::repository_staff::terms::name(t, licence);
            option(licence.code(), name)
        };
        let reasons = [
            ("author", "terms-reason-author"),
            ("publisher", "terms-reason-publisher"),
            ("patent", "terms-reason-patent"),
            ("other", "terms-reason-other"),
        ];
        Self {
            languages: crate::concepts::languages(t, std::slice::from_ref(&form.language)),
            licences: Licence::ALL.into_iter().map(licence).collect(),
            reasons: reasons.map(|(code, key)| option(code, t.get(key))).into(),
        }
    }
}

/// The kinds of the library. One it took away stays to be read, and is refused when the
/// author sends it.
pub(super) fn kinds(t: &I18n, offered: &[String], chosen: &str) -> Vec<FormOption> {
    let gone = (!chosen.is_empty() && !offered.iter().any(|kind| kind == chosen)).then_some(chosen);
    (offered.iter().map(String::as_str).chain(gone))
        .map(|kind| option(kind, words::kind(t, kind)))
        .collect()
}

/// The page of the form: of `work`, or of a new one.
pub(super) async fn page(
    state: &AppState,
    author: &Author,
    work: Option<&Submission>,
    (form, notice): (WorkForm, Option<Notice>),
) -> Response {
    let rules = match rules(state).await {
        Ok(rules) => rules,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let answers = match work {
        Some(work) => answers(state, author, work).await,
        None => Vec::new(),
    };
    let wrong = notice.as_ref().is_some_and(|notice| notice.refused);
    let mut response = no_store(render(&fields(
        t,
        (author, today(state).to_string()),
        (&rules, work, answers),
        (form, notice),
    )));
    if wrong && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

fn fields<'a>(
    t: &'a I18n,
    (author, today): (&'a Author, String),
    (rules, work, answers): (&SendRules, Option<&Submission>, Vec<WorkAnswer>),
    (form, notice): (WorkForm, Option<Notice>),
) -> OpacWorkForm<'a> {
    let options = Options::of(t, &form);
    let files = work.map_or_else(Vec::new, |work| files(t, work));
    let supplements = files.iter().filter(|file| !file.main).count();
    OpacWorkForm {
        t,
        csrf: &author.session.csrf,
        list: PAGE,
        action: work.map_or_else(|| PAGE.to_owned(), |work| address(work.id)),
        begun: work.is_some(),
        version: work.map_or(0, |work| work.version),
        warns: notice.as_ref().is_some_and(|notice| notice.refused),
        notice,
        kinds: kinds(t, &rules.kinds, &form.kind),
        languages: options.languages,
        licences: options.licences,
        reasons: options.reasons,
        embargo: (rules.embargo_months > 0).then(|| {
            t.get_with(
                "works-embargo-hint",
                "months",
                &rules.embargo_months.to_string(),
            )
        }),
        today,
        typed: typed(form),
        answers,
        discards: work.is_none_or(|work| work.state.may_discard()),
        has_main: files.iter().any(|file| file.main),
        takes_supplements: supplements < MAX_SUPPLEMENTS,
        files,
        file_hint: t.get_with(
            if rules.only_pdf {
                "works-file-hint-pdf"
            } else {
                "works-file-hint"
            },
            "most",
            &rules.file_megabytes.to_string(),
        ),
        main_accept: if rules.only_pdf { ".pdf" } else { "" },
    }
}

/// What was written, by the name of each field, the empty ones too.
pub(super) fn lines(t: &I18n, written: &SentWork) -> Vec<(String, String)> {
    let mut lines = vec![
        (t.get("works-kind"), words::kind(t, &written.kind)),
        (t.get("works-authors"), written.authors.join("; ")),
        (t.get("works-advisors"), written.advisors.join("; ")),
        (t.get("works-degree"), written.degree.clone()),
        (t.get("works-institution"), written.institution.clone()),
        (t.get("works-keywords"), written.keywords.join("; ")),
        (
            t.get("works-language"),
            crate::concepts::language_names(t, std::slice::from_ref(&written.language)).join(""),
        ),
        (
            t.get("works-year"),
            written
                .year
                .map_or_else(String::new, |year| year.to_string()),
        ),
        (
            t.get("works-licence"),
            written.licence().map_or_else(String::new, |licence| {
                crate::repository_staff::terms::name(t, licence)
            }),
        ),
    ];
    let (until, words) = written
        .embargo
        .as_ref()
        .map_or_else(Default::default, |embargo| {
            (shown(t, embargo.last_day), embargo.words().to_owned())
        });
    lines.push((t.get("works-embargo-until"), until));
    lines.push((t.get("works-embargo-words"), words));
    lines
}

/// What the library answered about `work`, for its author: the record once the public sees it.
async fn answers(state: &AppState, author: &Author, work: &Submission) -> Vec<WorkAnswer> {
    let (patron, id) = (author.id(), work.id);
    // The page stays readable without them.
    let found = with(&author.works, move |port| port.decisions(patron, id))
        .await
        .unwrap_or_default();
    super::review::answers(&state.inner.i18n, state, &work.work, &found, |one| {
        let record = one.record.filter(|_| one.shows)?;
        Some(format!("/record/{}", record.0))
    })
}

/// The page of a work that was sent, which nothing changes.
async fn sent_page(
    state: &AppState,
    author: &Author,
    work: &Submission,
    notice: Option<Notice>,
) -> Response {
    let t = &state.inner.i18n;
    let written = &work.work;
    let (status, status_class) = words::state(t, work.state);
    let mut lines = lines(t, written);
    if let Some(day) = work.sent_on {
        lines.push((t.get("works-sent-day"), shown(t, day)));
    }
    lines.retain(|(_, value)| !value.is_empty());
    let wrong = notice.as_ref().is_some_and(|notice| notice.refused);
    let mut response = no_store(render(&OpacWork {
        t,
        csrf: &author.session.csrf,
        list: PAGE,
        action: address(work.id),
        notice,
        title: &written.title,
        status,
        status_class,
        lines,
        summary: &written.summary,
        files: files(t, work),
        answers: answers(state, author, work).await,
        declaration: work.declared.as_ref().map(|declared| &*declared.text),
        withdraws: work.state.may_withdraw(),
    }));
    if wrong && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// `GET /conta/trabalhos/novo`.
pub(super) async fn new(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let author = match author(&state, &headers, &format!("{PAGE}/novo")).await {
        Ok(author) => author,
        Err(response) => return *response,
    };
    if let Some(bar) = author.standing.bar {
        let refusal = SubmissionRefusal::MayNotSend(bar).into();
        return match explained(&state.inner.i18n, &refusal) {
            // The list says why, and has no form to fill in for nothing.
            Ok(_) => Redirect::to(PAGE).into_response(),
            Err(response) => *response,
        };
    }
    let form = WorkForm {
        authors: author.standing.name.clone(),
        year: today(&state).year().to_string(),
        ..WorkForm::default()
    };
    page(&state, &author, None, (form, None)).await
}

/// `POST /conta/trabalhos`.
pub(super) async fn begin(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(sent): Form<Sent>,
) -> Response {
    keep(&state, &headers, None, sent).await
}

/// `GET /conta/trabalhos/{work}`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Query(done): Query<Done>,
) -> Response {
    let id = SubmissionId(number);
    let author = match author(&state, &headers, &address(id)).await {
        Ok(author) => author,
        Err(response) => return *response,
    };
    let work = match author.work(id).await {
        Ok(work) => work,
        Err(response) => return *response,
    };
    let notice = match done.aviso.as_deref() {
        Some("salvo") => Some("works-saved"),
        Some("arquivo") => Some("works-file-kept"),
        Some("sem-arquivo") => Some("works-file-gone"),
        _ => None,
    };
    let notice = notice.map(|key| ok(state.inner.i18n.get(key)));
    work_page(&state, &author, &work, notice).await
}

/// The page of a work: the form while it is being written, and what was sent after that.
pub(super) async fn work_page(
    state: &AppState,
    author: &Author,
    work: &Submission,
    notice: Option<Notice>,
) -> Response {
    if work.state.may_change() {
        page(state, author, Some(work), (work.work.form(), notice)).await
    } else {
        sent_page(state, author, work, notice).await
    }
}

/// `POST /conta/trabalhos/{work}`.
pub(super) async fn write(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(sent): Form<Sent>,
) -> Response {
    keep(&state, &headers, Some(SubmissionId(number)), sent).await
}

/// Keeps what was typed, in the work `id` or in a new one.
async fn keep(
    state: &AppState,
    headers: &HeaderMap,
    id: Option<SubmissionId>,
    sent: Sent,
) -> Response {
    let here = id.map_or_else(|| PAGE.to_owned(), address);
    let author = match author(state, headers, &here).await {
        Ok(author) => author,
        Err(response) => return *response,
    };
    if !tokens_match(&author.session.csrf, &sent.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let work = match id {
        Some(id) => match author.work(id).await {
            Ok(work) => Some(work),
            Err(response) => return *response,
        },
        None => None,
    };
    let t = &state.inner.i18n;
    let written = match sent.form.read() {
        Ok(written) => Box::new(written),
        Err(wrong) => {
            let notice = refused(words::problems(t, &wrong));
            return page(state, &author, work.as_ref(), (sent.form, Some(notice))).await;
        }
    };
    let action = match id {
        Some(id) => SubmissionAction::Write {
            id,
            version: sent.version,
            work: written,
        },
        None => SubmissionAction::Begin(written),
    };
    match author.act(state, action).await {
        Ok(id) if sent.then == "enviar" => {
            Redirect::to(&format!("{}/enviar", address(id))).into_response()
        }
        Ok(id) => Redirect::to(&format!("{}?aviso=salvo", address(id))).into_response(),
        Err(error) => match explained(t, &error) {
            // One that was sent meanwhile has no form any more.
            Ok(why) => match work.as_ref().filter(|work| !work.state.may_change()) {
                Some(work) => work_page(state, &author, work, Some(refused(why))).await,
                None => {
                    page(
                        state,
                        &author,
                        work.as_ref(),
                        (sent.form, Some(refused(why))),
                    )
                    .await
                }
            },
            Err(response) => *response,
        },
    }
}
