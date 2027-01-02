// SPDX-License-Identifier: GPL-3.0-or-later
//! The page where a report is written in SQL over the relations of the report model
//! (docs/specs/operations/reports.md, "Relations for SQL").

use std::sync::Arc;

use axum::Router;
use axum::extract::{self, DefaultBodyLimit, Form, Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use elzevir_app::reports::ReportReader;
use elzevir_app::reports::compiler::{Access, Published, published};
use elzevir_app::reports::model::EntityId;
use elzevir_app::reports::run::RunError;
use elzevir_app::reports::sql::{self, MAX_COLUMNS, MAX_STATEMENT, Query, SqlError, Wrong};
use elzevir_app::reports::studio::{Download, Draft, Operation, Run, RunRevision};
use elzevir_app::staff::{Permission, StaffAccount, StaffId};
use elzevir_web_templates::{
    I18n, ReportQuestion, ReportRunLines, ReportStatement, SqlColumn, SqlRelation,
};
use serde::Deserialize;

use super::editor::{Refusal, keep};
use super::lines::View;
use super::questions::files::{Failed, Format, csv_options};
use super::questions::{Questions, Refused, Running, Runs, Stopped, Typed, values};
use super::{Input, access, asks, questions, start};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// Room for a statement well over its limit, so that the page can say it is too long.
const MAX_FORM: usize = 64 * 1024;

const STUDIO: &str = "/equipe/relatorios/estudio";

/// What a new page starts with.
const FIRST: &str = "SELECT branch.name, count(*) AS items
FROM item
JOIN branch ON branch.id = item.home_branch
WHERE item.withdrawn = 0
GROUP BY branch.name
ORDER BY branch.name";

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/relatorios/estudio/sql", get(blank).post(new))
        .route(
            "/equipe/relatorios/estudio/{id}/sql",
            get(open).post(change),
        )
        .layer(DefaultBodyLimit::max(MAX_FORM))
}

/// Where the statement of a saved report is changed.
pub(super) fn address(id: i64) -> String {
    format!("{STUDIO}/{id}/sql")
}

/// What the page shows.
#[derive(Default)]
pub(super) struct Shown {
    /// 0 for a new report.
    id: i64,
    /// The latest revision when the page was opened; 0 for a new report.
    revision: i64,
    /// The earlier revision the statement comes from.
    source: Option<i64>,
    name: String,
    query: Query,
    /// The questions to answer for this run.
    answering: Vec<ReportQuestion>,
    /// The title and the revision the statement was copied from.
    copied: Option<(String, i64)>,
    /// Whether the statement is not that of the library.
    changed: bool,
    saved: bool,
    refusal: Option<String>,
    /// Where in the statement the refusal is: line, column, and place of the caret.
    at: Option<(u64, u64, usize)>,
    /// The revision that came in between, when that is the refusal.
    newer: Option<i64>,
    result: Option<ReportRunLines>,
}

impl Shown {
    /// A statement over the relations that is not from this page: a copy, or a file.
    pub(super) fn unsaved(input: &Input, copied: Option<(String, i64)>) -> Option<Self> {
        (input.mode == "sql" && !sql::reads_sample(&input.sql)).then(|| Self {
            id: input.id,
            revision: input.revision,
            source: input.source_revision,
            name: input.name.clone(),
            query: written(&input.sql),
            copied,
            changed: true,
            ..Self::default()
        })
    }

    pub(super) fn answer(
        self,
        status: StatusCode,
        state: &AppState,
        session: &ActiveSession,
        account: &StaffAccount,
    ) -> Response {
        let t = &state.inner.i18n;
        let modules = state.module_switches();
        let number = |key, n: i64| t.get_texts(key, &[("revision", &n.to_string())]);
        let mut published = published(Access {
            branches: &[],
            permissions: &account.permissions.iter().copied().collect(),
            funds: &[],
        });
        // The page names nothing of a module that is off, and a statement that reads it runs.
        published.retain(|one| (one.entity.module()).is_none_or(|module| modules.is_on(module)));
        let action = if self.id == 0 {
            format!("{STUDIO}/sql")
        } else {
            address(self.id)
        };
        let page = ReportStatement {
            t,
            csrf: &session.csrf,
            action: &action,
            id: (self.id != 0).then_some(self.id),
            revision: self.revision,
            name: &self.name,
            statement: &self.query.statement,
            asks: asks::rows(&self.query.questions),
            answers: asks::typed(t),
            lists: asks::offered(t, &published, &self.query.questions),
            answering: self.answering,
            limit: MAX_STATEMENT,
            source: self.source.map(|n| number("studio-sql-source", n)),
            copied: (self.copied.as_ref()).map(|(name, n)| {
                let places = [("name", name.as_str()), ("revision", &n.to_string())];
                t.get_texts("studio-sql-copied", &places)
            }),
            unsaved: self.changed,
            saved: (self.saved).then(|| number("studio-editor-saved", self.revision)),
            refusal: self.refusal.as_deref(),
            at: self.at.map(|(line, column, offset)| {
                let place = [("line", line), ("column", column)];
                (offset, t.get_numbers("studio-sql-position", &place))
            }),
            newer: self.newer,
            result: self.result,
            relations: dictionary(t, published),
        };
        (status, [(header::CACHE_CONTROL, "no-store")], render(&page)).into_response()
    }
}

/// The query a text of the library holds. One whose questions cannot be read is shown as it is.
fn written(text: &str) -> Query {
    Query::read(text).unwrap_or_else(|_| Query::plain(text))
}

/// The relations this account can read, by name, with the columns it may see.
fn dictionary(t: &I18n, mut published: Vec<Published>) -> Vec<SqlRelation> {
    published.sort_unstable_by_key(|published| published.entity.entity().name);
    (published.into_iter())
        .map(|published| {
            let entity = published.entity.entity();
            SqlRelation {
                name: entity.name,
                label: t.get(entity.label),
                columns: (published.columns.into_iter())
                    .map(|name| {
                        let relation = entity.relation(name);
                        let label = relation.map(|relation| relation.label);
                        let label = label.or_else(|| entity.field(name).map(|field| field.label));
                        SqlColumn {
                            name,
                            label: label.map_or_else(String::new, |label| t.get(label)),
                            leads_to: relation.map(|relation| relation.target.entity().name),
                        }
                    })
                    .collect(),
            }
        })
        .collect()
}

/// Lets in who may write reports in SQL.
async fn writer(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, StaffAccount), Box<Response>> {
    let (session, account) = access(state, headers).await?;
    if !account.permissions.contains(&Permission::ReportSql) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    Ok((session, account))
}

/// A new report.
async fn blank(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let (session, account) = match writer(&state, &headers).await {
        Ok(pair) => pair,
        Err(response) => return *response,
    };
    let shown = Shown {
        query: Query::plain(FIRST),
        ..Shown::default()
    };
    shown.answer(StatusCode::OK, &state, &session, &account)
}

#[derive(Deserialize)]
struct Opening {
    /// An earlier revision to start from. Saving still follows the latest one.
    revision: Option<i64>,
    /// Whether the person comes from saving it.
    #[serde(default)]
    saved: bool,
}

/// The statement of a report of one's own.
async fn open(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    extract::Query(opening): extract::Query<Opening>,
) -> Response {
    let (session, account) = match writer(&state, &headers).await {
        Ok(pair) => pair,
        Err(response) => return *response,
    };
    let Some(reader) = state.reports.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let (owner, revision) = (account.id, opening.revision);
    let found = tokio::task::spawn_blocking(move || reader.history(owner, id, revision, true));
    let history = match found.await {
        Ok(Ok(Some(history))) => history,
        Ok(Ok(None)) => return StatusCode::NOT_FOUND.into_response(),
        _ => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let Some(latest) = history.revisions.first().map(|last| last.number) else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let draft = history.selected;
    if draft.mode != "sql" || !questions::runs_here(&draft) {
        return Redirect::to(&format!("{STUDIO}?id={id}")).into_response();
    }
    let source = (draft.revision < latest).then_some(draft.revision);
    let shown = Shown {
        id,
        revision: latest,
        source,
        name: draft.name,
        query: written(&draft.body),
        changed: source.is_some(),
        saved: opening.saved && source.is_none(),
        ..Shown::default()
    };
    shown.answer(StatusCode::OK, &state, &session, &account)
}

async fn new(state: State<AppState>, headers: HeaderMap, form: Form<Typed>) -> Response {
    act(state, headers, 0, form).await
}

async fn change(
    state: State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    form: Form<Typed>,
) -> Response {
    act(state, headers, id, form).await
}

/// Runs the statement as it is in the form, or saves it.
async fn act(
    State(state): State<AppState>,
    headers: HeaderMap,
    id: i64,
    Form(typed): Form<Typed>,
) -> Response {
    let (session, account) = match writer(&state, &headers).await {
        Ok(pair) => pair,
        Err(response) => return *response,
    };
    let field = |name| {
        (typed.iter())
            .find(|(field, _)| field == name)
            .map(|(_, value)| value.as_str())
    };
    let number = |name| field(name).and_then(|text| text.parse::<i64>().ok());
    if !tokens_match(&session.csrf, field("csrf").unwrap_or_default()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(reader) = state.reports.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let revision = number("revision").unwrap_or_default();
    if (id == 0) != (revision == 0) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let mut shown = Shown {
        id,
        revision,
        source: number("source"),
        name: field("name").unwrap_or_default().trim().to_owned(),
        query: Query {
            // A form sends two characters for the end of a line, and the box counts one.
            statement: (field("sql").unwrap_or_default()).replace("\r\n", "\n"),
            questions: asks::read(&typed),
        },
        changed: true,
        ..Shown::default()
    };
    if let Err(wrong) = shown.query.check() {
        let t = &state.inner.i18n;
        shown.refusal = Some(asks::mistake(t, &wrong));
        return shown.answer(StatusCode::UNPROCESSABLE_ENTITY, &state, &session, &account);
    }
    let format = field("format").filter(|format| !format.is_empty());
    if format == Some("save") || number("over").is_some() {
        return save(&state, &session, &account, (reader, number("over")), shown).await;
    }
    if sql::reads_sample(&shown.query.statement) && shown.query.questions.is_empty() {
        // The sources of before have a form of their own, with what a sample is.
        let input = Input {
            id,
            revision,
            source_revision: shown.source,
            name: shown.name,
            mode: "sql".into(),
            sql: shown.query.statement,
            ..Input::default()
        };
        return start(&state, &session, &account, &input, None).await;
    }
    let format = match format {
        None => None,
        Some(name) => match Format::named(name, &csv_options(&state.inner.i18n, &typed)) {
            Some(format) => Some(format),
            None => return StatusCode::BAD_REQUEST.into_response(),
        },
    };
    let asked = (View::read(field), format);
    run(&state, (&session, &account), reader, shown, asked, &typed).await
}

async fn save(
    state: &AppState,
    session: &ActiveSession,
    account: &StaffAccount,
    (reader, over): (Arc<dyn ReportReader>, Option<i64>),
    mut shown: Shown,
) -> Response {
    let t = &state.inner.i18n;
    let Ok(body) = shown.query.write() else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let draft = Draft {
        id: shown.id,
        revision: over.unwrap_or(shown.revision),
        name: shown.name.clone(),
        mode: "sql".into(),
        body,
    };
    let revision = draft.revision;
    let refusal = match keep(reader, account, draft).await {
        Ok(id) => return Redirect::to(&format!("{}?saved=true", address(id))).into_response(),
        Err(Refusal::Gone) => return StatusCode::NOT_FOUND.into_response(),
        Err(Refusal::Unavailable) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Err(refusal) => refusal,
    };
    shown.revision = revision;
    shown.refusal = Some(match refusal {
        // The name, the revision, and the library are as they should be.
        Refusal::Other => t.get("studio-sql-not-saved"),
        _ => refusal.text(t),
    });
    shown.newer = match refusal {
        Refusal::Newer(revision) => Some(revision),
        _ => None,
    };
    shown.answer(refusal.status(), state, session, account)
}

async fn run(
    state: &AppState,
    (session, account): (&ActiveSession, &StaffAccount),
    reader: Arc<dyn ReportReader>,
    mut shown: Shown,
    (view, format): (View, Option<Format>),
    typed: &Typed,
) -> Response {
    let t = &state.inner.i18n;
    let report = Runs::Sql(Arc::new(shown.query.clone()));
    let questions = {
        let (state, reader, report) = (state.clone(), Arc::clone(&reader), report.clone());
        let permissions = account.permissions.clone();
        let load =
            move || Questions::load(&state.inner.i18n, reader.as_ref(), &report, &permissions);
        match tokio::task::spawn_blocking(load).await {
            Ok(Ok(questions)) => questions,
            _ => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        }
    };
    if !questions.is_empty() && values(typed, "asked").next().is_none() {
        shown.answering = questions.shown(t, typed, &[], true);
        return shown.answer(StatusCode::OK, state, session, account);
    }
    let answers = match questions.read(t, typed) {
        Ok(answers) => answers,
        Err(mistakes) => {
            shown.answering = questions.shown(t, typed, &mistakes, true);
            return shown.answer(StatusCode::UNPROCESSABLE_ENTITY, state, session, account);
        }
    };
    shown.answering = questions.shown(t, typed, &[], false);
    let running = Running {
        blocks: None,
        operator: account.id,
        can_export: account.permissions.contains(&Permission::ReportExport),
        reader: Arc::clone(&reader),
        report,
        name: if shown.name.is_empty() {
            t.get("studio-sql-title")
        } else {
            shown.name.clone()
        },
    };
    let (failed, words) = if let Some(format) = format {
        let noted = Some(format.noted);
        match running.download(state, answers, view, format).await {
            Ok((file, personal)) => {
                return if record(reader, account.id, &shown, noted, &personal).await {
                    file
                } else {
                    StatusCode::SERVICE_UNAVAILABLE.into_response()
                };
            }
            Err(no_file) => {
                let words = no_file.words(t);
                match no_file.failed {
                    Failed::Run(stopped) => (Some(stopped), words),
                    _ => (None, words),
                }
            }
        }
    } else {
        match running.run(state, answers, view).await {
            Ok((view, page)) => {
                if !record(reader, account.id, &shown, None, &page.personal).await {
                    return StatusCode::SERVICE_UNAVAILABLE.into_response();
                }
                let again = [
                    ("name", shown.name.clone()),
                    ("revision", shown.revision.to_string()),
                    (
                        "source",
                        shown.source.map_or_else(String::new, |n| n.to_string()),
                    ),
                    ("sql", shown.query.statement.clone()),
                ];
                let asked = (typed.iter())
                    .filter(|(name, _)| {
                        name == "asked" || name.starts_with("ask.") || name.starts_with("q.")
                    })
                    .cloned();
                let again = (again
                    .map(|(name, value)| (name.to_owned(), value))
                    .into_iter())
                .chain(asked)
                .collect();
                let csv = running.can_export.then(|| csv_options(t, typed));
                shown.result = Some(running.report.shown(t, view, page, again, csv));
                return shown.answer(StatusCode::OK, state, session, account);
            }
            Err(stopped) => {
                let words = stopped.words(t);
                (Some(stopped), words)
            }
        }
    };
    let (status, mut words) = words;
    if let Some(Stopped::Sql(SqlError::Wrong(flaw))) = failed {
        shown.at = (flaw.at).and_then(|at| place(&shown.query.statement, at));
        if let Some(better) = asks::explain(t, &mut shown.query, &flaw.what) {
            words = better;
        }
    }
    shown.refusal = Some(words);
    shown.answer(status, state, session, account)
}

/// The line and the column of a byte of the statement, from 1, and how many places the caret of
/// a text box goes from the start to reach it.
fn place(statement: &str, at: usize) -> Option<(u64, u64, usize)> {
    let before = statement.get(..at)?;
    let line = before.matches('\n').count() + 1;
    let column = before.rsplit('\n').next()?.chars().count() + 1;
    let caret = before.encode_utf16().count();
    Some((line.try_into().ok()?, column.try_into().ok()?, caret))
}

/// Notes that the statement ran, with the personal fields it read. Nothing of it leaves before.
async fn record(
    reader: Arc<dyn ReportReader>,
    operator: StaffId,
    shown: &Shown,
    download: Option<Download>,
    personal: &[&'static str],
) -> bool {
    let (id, text) = (shown.id, shown.query.write().ok());
    let patron_fields = personal.iter().map(|&name| name.to_owned()).collect();
    let recorded = tokio::task::spawn_blocking(move || {
        // It is of the library only as it is there.
        let saved = match id {
            0 => None,
            id => (reader.draft(operator, id, true).ok()?)
                .filter(|draft| draft.mode == "sql" && Some(&draft.body) == text.as_ref())
                .map(|draft| RunRevision {
                    report_id: id,
                    revision: draft.revision,
                }),
        };
        let run = Run {
            sql: true,
            operation: match download {
                Some(_) => Operation::Full,
                None => Operation::Browse,
            },
            download,
            unsaved: saved.is_none(),
            saved,
            patron_fields,
            sent_to: None,
        };
        reader.record_run(operator, run).ok()
    });
    matches!(recorded.await, Ok(Some(())))
}

/// Why a statement gave no answer.
pub(super) fn refusal(t: &I18n, error: &SqlError) -> Refused {
    let unprocessable = StatusCode::UNPROCESSABLE_ENTITY;
    let permission =
        |permission: Permission| t.get(&format!("staff-permission-{}", permission.as_str()));
    let names = |relations: &[EntityId]| {
        let names: Vec<_> = (relations.iter())
            .map(|relation| relation.entity().name)
            .collect();
        names.join(", ")
    };
    match error {
        SqlError::NotAllowed => {
            let sql = permission(Permission::ReportSql);
            let words = t.get_with("studio-sql-not-allowed", "permission", &sql);
            (StatusCode::FORBIDDEN, words)
        }
        SqlError::Refused(error) => questions::refusal(t, &RunError::Refused(error.clone())),
        SqlError::Wrong(flaw) => (unprocessable, wrong(t, &flaw.what)),
        SqlError::TooSlow { limit, copying } => {
            let seconds = ("seconds", limit.as_secs());
            let words = if copying.is_empty() {
                t.get_numbers("studio-sql-slow", &[seconds])
            } else {
                let relations = names(copying);
                t.get_count_and_texts(
                    "studio-sql-slow-copy",
                    seconds,
                    &[("relations", &relations)],
                )
            };
            (unprocessable, words)
        }
        SqlError::TooLarge(relations) => {
            let words = t.get_with("studio-sql-large", "relations", &names(relations));
            (unprocessable, words)
        }
        SqlError::Unavailable(_) => (StatusCode::SERVICE_UNAVAILABLE, t.get("studio-run-failed")),
    }
}

/// What to change in a statement that cannot run.
fn wrong(t: &I18n, what: &Wrong) -> String {
    let named = |key, name: &str| t.get_with(key, "name", name);
    match what {
        Wrong::Long => {
            let limit = u64::try_from(MAX_STATEMENT).unwrap_or(u64::MAX);
            t.get_numbers("studio-sql-long", &[("limit", limit)])
        }
        Wrong::NotOneRead => t.get("studio-sql-not-one-read"),
        Wrong::Relation(name) => named("studio-sql-no-relation", name),
        Wrong::Column(name) => named("studio-sql-no-column", name),
        Wrong::Ambiguous(name) => named("studio-sql-ambiguous", name),
        Wrong::Function(name) => named("studio-sql-no-function", name),
        Wrong::Parameter(name) => named("studio-sql-no-parameter", name),
        Wrong::Unused(name) => named("studio-sql-ask-unused", name),
        Wrong::Clock => t.get("studio-sql-clock"),
        Wrong::Syntax(Some(near)) => named("studio-sql-syntax", near),
        Wrong::Syntax(None) => t.get("studio-sql-incomplete"),
        Wrong::Complex => t.get_numbers("studio-sql-complex", &[("columns", MAX_COLUMNS.into())]),
        Wrong::Unshowable => t.get("studio-sql-unshowable"),
        Wrong::Heavy => t.get("studio-sql-heavy"),
        Wrong::Other(words) => named("studio-sql-other", words),
    }
}

#[cfg(test)]
mod tests {
    use super::place;

    #[test]
    fn a_place_is_counted_as_the_text_box_counts() {
        let statement = "SELECT 'ação 📚'\nFROM elsewhere";
        let at = statement.find("elsewhere").unwrap();
        // The book is two places of the box, and the accents one each.
        assert_eq!(place(statement, at), Some((2, 6, 22)));
        assert_eq!(place(statement, 0), Some((1, 1, 0)));
        assert_eq!(place(statement, 1000), None);
    }
}
