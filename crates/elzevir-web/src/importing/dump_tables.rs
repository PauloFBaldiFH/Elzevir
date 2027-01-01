// SPDX-License-Identifier: GPL-3.0-or-later
//! The tables of a dump on the staff screen: the list, the choice of tables
//! and columns, and the removal of the dump once its tables are staged (ADR
//! 0047; spec `universal-import-v4.md`, "Tables of a dump as members (6a)").
use axum::extract::{Form, Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::import::batches::{
    BatchCommand, BatchError, BatchReply, BatchSummary, BatchView, MAX_SOURCE_MEMBERS, SourceSet,
};
use elzevir_app::import::dump_tables::{DumpTable, TableChoice};
use elzevir_app::import::isis;
use elzevir_app::import::isis_text::TextCode;
use elzevir_app::import_detection::ImportFormat;
use elzevir_web_templates::{
    DumpColumnRow, DumpOffer, DumpSources, DumpTableRow, DumpTablesView, DumpText, DumpTextChoice,
    ImportDetail, ImportView,
};
use serde::Deserialize;

use super::{AppState, ImportSession, ROOT, scoped, tokens_match};

/// Name of the fields that leave a column out, before the table's name.
const LEAVE: &str = "leave:";

/// The page that shows a set: its class decides which.
fn page_of(batch: &BatchSummary) -> String {
    let root = batch.class.map_or(ROOT, scoped::root);
    format!("{root}/{}", batch.id)
}

/// The members of `set` that may be a dump, and the dump its own tables came
/// from, when the page was opened with it.
pub(super) async fn sources(
    state: &AppState,
    session: &ImportSession,
    set: &SourceSet,
    dump: Option<String>,
) -> DumpSources {
    if !session.can_inventory_sources() {
        return DumpSources::default();
    }
    let candidates = set
        .members
        .iter()
        .filter(|member| {
            let names = set.members.iter().map(|other| other.name.as_str());
            member.extraction.is_none()
                && !isis::is_companion(&member.name, names)
                && matches!(
                    member.format,
                    ImportFormat::Unknown
                        | ImportFormat::KohaSqlDump
                        | ImportFormat::KohaFullBackup
                )
        })
        .map(|member| (member.position, member.name.clone()))
        .collect();
    let offer = match dump {
        Some(dump) => parent(session, set, dump).await.map(|(batch, files)| {
            let removal = super::removal_notice(state, session.translations(state), batch.removal);
            DumpOffer {
                batch: batch.id,
                revision: batch.revision,
                files,
                removal,
            }
        }),
        None => None,
    };
    DumpSources { candidates, offer }
}

/// The batch `dump` and its files' names, when `set` holds tables of one.
async fn parent(
    session: &ImportSession,
    set: &SourceSet,
    dump: String,
) -> Option<(BatchSummary, Vec<String>)> {
    let digest = set.archive_sha256.as_ref()?;
    if !set.members.iter().any(|member| member.extraction.is_some()) {
        return None;
    }
    let Ok(BatchReply::Batch(view)) = session.run(BatchCommand::View(dump, None)).await else {
        return None;
    };
    let BatchView { batch, sources, .. } = *view;
    let members = sources?.members;
    members
        .iter()
        .any(|member| member.sha256 == *digest)
        .then(|| (batch, members.into_iter().map(|m| m.name).collect()))
}

#[derive(Deserialize)]
pub(super) struct Choice {
    /// Position of the dump; the only member when left out.
    member: Option<usize>,
}

/// `GET /equipe/acervo/importar/{id}/tabelas`: the tables of a dump.
pub(super) async fn show(
    State(state): State<AppState>,
    session: ImportSession,
    Path(id): Path<String>,
    Query(choice): Query<Choice>,
) -> Response {
    listing(&state, &session, id, choice.member, (&[], None), None).await
}

/// `POST /equipe/acervo/importar/{id}/tabelas`: the chosen tables as a set.
pub(super) async fn extract(
    State(state): State<AppState>,
    session: ImportSession,
    Path(id): Path<String>,
    Form(form): Form<Vec<(String, String)>>,
) -> Response {
    let field = |name| crate::import_sheets::field(&form, name).unwrap_or_default();
    if !session.can_inventory_sources() || !tokens_match(&session.active.csrf, field("csrf")) {
        return session.error(&state, StatusCode::FORBIDDEN, "import-forbidden", None);
    }
    let (Ok(revision), Ok(member)) = (field("revision").parse(), field("member").parse()) else {
        return session.error(&state, StatusCode::BAD_REQUEST, "import-invalid", None);
    };
    let text = match field("text") {
        "" => None,
        name => match name.parse() {
            Ok(code) => Some(code),
            Err(_) => {
                return session.error(&state, StatusCode::BAD_REQUEST, "import-invalid", None);
            }
        },
    };
    let picks = picks(&form);
    let choices: Vec<TableChoice> = picks
        .iter()
        .filter(|pick| pick.chosen)
        .map(|pick| TableChoice {
            table: pick.table.to_owned(),
            leave_out: pick.leave_out.iter().map(|&c| c.to_owned()).collect(),
        })
        .collect();
    let refusal = match choices.len() {
        0 => Some("import-dump-choose"),
        1..=MAX_SOURCE_MEMBERS => None,
        _ => Some("import-dump-too-many"),
    };
    if let Some(key) = refusal {
        return listing(
            &state,
            &session,
            id,
            Some(member),
            (&picks, text),
            Some((key, None)),
        )
        .await;
    }
    let command = BatchCommand::TableSet(id.clone(), revision, Some(member), choices, text);
    match session.run(command).await {
        Ok(BatchReply::Batch(view)) => {
            Redirect::to(&format!("{}?dump={id}", page_of(&view.batch))).into_response()
        }
        Err(BatchError::Invalid(detail)) => {
            let refusal = ("import-dump-refused", Some(ImportDetail::Technical(detail)));
            listing(
                &state,
                &session,
                id,
                Some(member),
                (&picks, text),
                Some(refusal),
            )
            .await
        }
        Err(error) => session.failure(&state, error),
        Ok(_) => unavailable(&state, &session),
    }
}

fn unavailable(state: &AppState, session: &ImportSession) -> Response {
    let status = StatusCode::SERVICE_UNAVAILABLE;
    session.error(state, status, "import-unavailable", None)
}

/// What the form says about one table.
struct Pick<'f> {
    table: &'f str,
    chosen: bool,
    leave_out: Vec<&'f str>,
}

/// The tables the form names, in its order. A column marked under a table
/// that was not chosen is kept, so a refused form is given back as it was.
fn picks(form: &[(String, String)]) -> Vec<Pick<'_>> {
    let mut picks: Vec<Pick<'_>> = Vec::new();
    let mut places = std::collections::HashMap::new();
    for (name, value) in form {
        let (table, column) = match (name.as_str(), name.strip_prefix(LEAVE)) {
            ("table", _) => (value.as_str(), None),
            (_, Some(table)) => (table, Some(value.as_str())),
            _ => continue,
        };
        let place = *places.entry(table).or_insert_with(|| {
            picks.push(Pick {
                table,
                chosen: false,
                leave_out: Vec::new(),
            });
            picks.len() - 1
        });
        if let Some(pick) = picks.get_mut(place) {
            pick.chosen |= column.is_none();
            pick.leave_out.extend(column);
        }
    }
    picks
}

/// Reads the dump and shows its tables, with `picks` marked and the
/// text of a base of ISIS as `chosen`, or else as proposed.
async fn listing(
    state: &AppState,
    session: &ImportSession,
    id: String,
    member: Option<usize>,
    (picks, chosen): (&[Pick<'_>], Option<TextCode>),
    refusal: Option<(&'static str, Option<ImportDetail>)>,
) -> Response {
    let batch = match session.run(BatchCommand::View(id.clone(), None)).await {
        Ok(BatchReply::Batch(view)) if view.sources.is_some() => {
            let BatchView { batch, .. } = *view;
            batch
        }
        Ok(_) => return session.error(state, StatusCode::NOT_FOUND, "import-missing", None),
        Err(error) => return session.failure(state, error),
    };
    let review = match session
        .run(BatchCommand::DumpTables(id, batch.revision, member))
        .await
    {
        Ok(BatchReply::DumpTables(review)) => *review,
        Err(BatchError::Invalid(detail)) => {
            return session.page(
                state,
                ImportView::DumpUnread(page_of(&batch)),
                StatusCode::UNPROCESSABLE_ENTITY,
                Some("import-dump-unread"),
                Some(ImportDetail::Technical(detail)),
            );
        }
        Err(error) => return session.failure(state, error),
        Ok(_) => return unavailable(state, session),
    };
    let position = review.report.member;
    let name = review
        .sources
        .members
        .into_iter()
        .find(|member| member.position == position)
        .map(|member| member.name)
        .unwrap_or_default();
    let tables = review.report.dump.tables;
    let text = review.report.dump.text.map(|text| {
        let codes = TextCode::ALL.map(|code| DumpTextChoice {
            name: code.name(),
            label: text_label(code),
            chosen: code == chosen.unwrap_or(text.code),
        });
        DumpText {
            codes: codes.into(),
            separator: text.separator,
        }
    });
    let view = DumpTablesView {
        action: format!("{ROOT}/{}/tabelas", batch.id),
        back: page_of(&batch),
        revision: batch.revision,
        member: position,
        name,
        typed: !picks.is_empty(),
        large_objects: review.report.dump.large_objects,
        text,
        tables: tables.into_iter().map(|table| row(table, picks)).collect(),
    };
    let status = refusal
        .as_ref()
        .map_or(StatusCode::OK, |_| StatusCode::UNPROCESSABLE_ENTITY);
    let (notice, detail) = refusal.map_or((None, None), |(key, detail)| (Some(key), detail));
    let view = ImportView::DumpTables(Box::new(view));
    session.page(state, view, status, notice, detail)
}

const fn text_label(code: TextCode) -> &'static str {
    match code {
        TextCode::Cp850 => "import-isis-text-cp850",
        TextCode::Windows1252 => "import-isis-text-windows1252",
        TextCode::Utf8 => "import-isis-text-utf8",
        TextCode::Cp852 => "import-isis-text-cp852",
    }
}

fn row(table: DumpTable, picks: &[Pick<'_>]) -> DumpTableRow {
    let pick = picks.iter().find(|pick| pick.table == table.name);
    let columns: Vec<_> = table
        .columns
        .into_iter()
        .map(|name| DumpColumnRow {
            left_out: pick.is_some_and(|pick| pick.leave_out.contains(&name.as_str())),
            partial: table.partial.contains(&name),
            list: table.lists.contains(&name),
            name,
        })
        .collect();
    DumpTableRow {
        field: format!("{LEAVE}{}", table.name),
        name: table.name,
        rows: table.rows,
        deleted: table.deleted,
        chosen: pick.is_some_and(|pick| pick.chosen),
        unnamed: table.unnamed,
        left_out: columns.iter().filter(|column| column.left_out).count(),
        columns,
    }
}

#[derive(Deserialize)]
pub(super) struct Removal {
    csrf: String,
    dump: String,
    revision: u64,
}

/// `POST /equipe/acervo/importar/{id}/tabelas/apagar-dump`: removes the set
/// that holds the dump the tables of `id` came from, and nothing else.
pub(super) async fn remove(
    State(state): State<AppState>,
    session: ImportSession,
    Path(id): Path<String>,
    Form(form): Form<Removal>,
) -> Response {
    if !session.can_inventory_sources() || !tokens_match(&session.active.csrf, &form.csrf) {
        return session.error(&state, StatusCode::FORBIDDEN, "import-forbidden", None);
    }
    let (batch, set) = match session.run(BatchCommand::View(id, None)).await {
        Ok(BatchReply::Batch(view)) => match *view {
            BatchView {
                batch,
                sources: Some(set),
                ..
            } => (batch, set),
            _ => return session.error(&state, StatusCode::NOT_FOUND, "import-missing", None),
        },
        Err(error) => return session.failure(&state, error),
        Ok(_) => return unavailable(&state, &session),
    };
    let Some((dump, _)) = parent(&session, &set, form.dump).await else {
        return session.error(&state, StatusCode::NOT_FOUND, "import-missing", None);
    };
    match session
        .run(BatchCommand::Cancel(dump.id, Some(form.revision), false))
        .await
    {
        Ok(BatchReply::Cancelled) => Redirect::to(&page_of(&batch)).into_response(),
        Err(error) => session.failure(&state, error),
        Ok(_) => unavailable(&state, &session),
    }
}
