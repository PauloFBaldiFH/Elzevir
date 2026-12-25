// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of servers as a file: written out, and read with a preview before anything
//! enters (docs/specs/catalog/copy-cataloging.md, items 7 to 8c).

use std::collections::BTreeSet;

use axum::Form;
use axum::extract::multipart::MultipartRejection;
use axum::extract::{Multipart, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::koha_migration::{ServerLeftOut, ServerNote};
use elzevir_app::server_discovery::{Evidence, LatestProblem, StartingList, starting_list};
use elzevir_app::source_servers::{
    ListFormat, ListLine, ListRead, ListUnreadable, MAX_LIST_BYTES, MAX_LIST_SERVERS,
    ServerCommand, ServerEntry, ServerOutput, SourceServer, Standing, compact, read_compact,
    read_list, standings, write_list,
};
use elzevir_web_templates::{I18n, ImportedServer, KeptServer, ServerImportPage, ServerPreview};
use serde::Deserialize;

use super::form::Typed;
use super::list::{ListParams, address, format_of, number};
use super::{change, open, servers};
use crate::patron_sheet::bytes;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// Most bytes of an upload: the file and the form around it.
pub(super) const MAX_UPLOAD: usize = MAX_LIST_BYTES + 64 * 1024;
/// Most bytes of the confirmation. It carries the servers read, which a form writes with
/// up to three bytes for each one.
pub(super) const MAX_CONFIRMATION: usize = 8 * 1024 * 1024;
/// Most names of unread fields shown.
const MAX_UNREAD_SHOWN: usize = 20;

/// The format asked for.
#[derive(Debug, Deserialize)]
pub(super) struct Asked {
    #[serde(default)]
    formato: String,
}

/// `GET /equipe/admin/servidores/exportar` (item 8).
pub(super) async fn export(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Asked>,
) -> Response {
    let (_, port) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let (format, content_type, extension) = match asked.formato.as_str() {
        "" | "json" => (ListFormat::Json, "application/json", "json"),
        "csv" => (ListFormat::Csv, "text/csv; charset=utf-8", "csv"),
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    match servers(&port).await {
        Ok(servers) => (
            [
                (header::CONTENT_TYPE, content_type.to_owned()),
                (
                    header::CONTENT_DISPOSITION,
                    format!("attachment; filename=\"elzevir-servers.{extension}\""),
                ),
            ],
            write_list(&servers, format),
        )
            .into_response(),
        Err(response) => *response,
    }
}

/// `GET /equipe/admin/servidores/importar` (item 7).
pub(super) async fn form(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match open(&state, &headers) {
        Ok((session, _)) => page(&state, &session, None, None),
        Err(response) => *response,
    }
}

fn page(
    state: &AppState,
    session: &ActiveSession,
    refused: Option<String>,
    preview: Option<ServerPreview>,
) -> Response {
    let status = if refused.is_some() {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    let body = render(&ServerImportPage {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        refused,
        latest: state.copying.latest.is_some(),
        preview,
    });
    (status, body).into_response()
}

/// `GET /equipe/admin/servidores/lista-inicial`: the public servers that come with Elzevir,
/// none of them ticked (item 40a).
pub(super) async fn starting(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let (session, port) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let servers = match servers(&port).await {
        Ok(servers) => servers,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    match starting_list() {
        Ok(list) => page(
            &state,
            &session,
            None,
            Some(public_servers(t, &list, &servers)),
        ),
        Err(why) => page(&state, &session, Some(unreadable(t, &why)), None),
    }
}

/// What a button sends with nothing else.
#[derive(Deserialize)]
pub(super) struct Pressed {
    csrf: String,
}

/// `POST /equipe/admin/servidores/lista-inicial`: the latest list the project publishes, or
/// the one that comes with Elzevir and why the other was not read (item 40f).
pub(super) async fn latest(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pressed): Form<Pressed>,
) -> Response {
    let (session, port) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &pressed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(source) = state.copying.latest.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(read) = tokio::task::spawn_blocking(move || source.latest()).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let servers = match servers(&port).await {
        Ok(servers) => servers,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let (refused, list) = match read {
        Ok(list) => (None, Some(list)),
        Err(why) => (Some(not_read(t, why)), starting_list().ok()),
    };
    let preview = list.map(|list| public_servers(t, &list, &servers));
    page(&state, &session, refused, preview)
}

/// Why the latest list was not read, with what to do.
fn not_read(t: &I18n, why: LatestProblem) -> String {
    match why {
        LatestProblem::NoResponse => t.get("sources-latest-no-response"),
        LatestProblem::Status(status) => {
            t.get_with("sources-latest-status", "status", &status.to_string())
        }
        LatestProblem::Unreadable => t.get("sources-latest-unreadable"),
    }
}

/// The servers of a starting list, none ticked, the ones that entered it last first.
fn public_servers(t: &I18n, list: &StartingList, servers: &[SourceServer]) -> ServerPreview {
    let mut lines: Vec<_> = list.read.lines.iter().zip(&list.evidence).collect();
    // A stable order: the rest stay by country and name.
    lines.sort_by_key(|(_, evidence)| std::cmp::Reverse(evidence.added));
    let (lines, evidence): (Vec<ListLine>, Vec<Evidence>) = lines
        .into_iter()
        .map(|(line, evidence)| (line.clone(), evidence.clone()))
        .unzip();
    let read = ListRead {
        lines,
        ..ListRead::default()
    };
    previewed(t, &read, servers, &evidence)
}

/// The token and the file of an upload; the file is `None` when it is too big.
async fn sent(form: &mut Multipart) -> Option<(String, Option<Vec<u8>>)> {
    let mut token = String::new();
    while let Ok(Some(field)) = form.next_field().await {
        match field.name() {
            Some("csrf") => token = String::from_utf8(bytes(field, 256).await?).ok()?,
            // The page writes the token before the file.
            Some("arquivo") => return Some((token, bytes(field, MAX_LIST_BYTES).await)),
            _ => {}
        }
    }
    None
}

/// `POST /equipe/admin/servidores/importar`: what the file would bring; nothing enters
/// (item 7a).
pub(super) async fn preview(
    State(state): State<AppState>,
    headers: HeaderMap,
    form: Result<Multipart, MultipartRejection>,
) -> Response {
    let (session, port) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Ok(mut form) = form else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Some((token, file)) = sent(&mut form).await else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&session.csrf, &token) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let servers = match servers(&port).await {
        Ok(servers) => servers,
        Err(response) => return *response,
    };
    let read = match file {
        None => Err(ListUnreadable::TooBig),
        Some(file) => match tokio::task::spawn_blocking(move || read_list(&file)).await {
            Ok(read) => read,
            Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        },
    };
    let t = &state.inner.i18n;
    match read {
        Ok(read) => {
            let preview = previewed(t, &read, &servers, &[]);
            page(&state, &session, None, Some(preview))
        }
        Err(why) => page(&state, &session, Some(unreadable(t, &why)), None),
    }
}

/// `POST /equipe/admin/servidores/importar/confirmar`: the servers chosen enter, none in
/// use (item 7a).
pub(super) async fn confirm(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (session, port) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let value = |key: &str| {
        let pair = pairs.iter().find(|(name, _)| name == key);
        pair.map_or("", |(_, value)| value.as_str())
    };
    if !tokens_match(&session.csrf, value("csrf")) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let chosen: BTreeSet<usize> = pairs
        .iter()
        .filter(|(name, _)| name == "servidor")
        .filter_map(|(_, number)| number.parse().ok())
        .collect();
    let Ok(read) = read_compact(value("lista")) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let entries: Vec<ServerEntry> = read
        .lines
        .iter()
        .filter(|line| chosen.contains(&line.number))
        .filter_map(|line| line.entry.clone().ok())
        .collect();
    let t = &state.inner.i18n;
    let Some(first) = entries.first() else {
        let servers = match servers(&port).await {
            Ok(servers) => servers,
            Err(response) => return *response,
        };
        let mut preview = previewed(t, &read, &servers, &[]);
        // Public servers were not ticked, and are not now.
        preview.ticked = value("marcados") != "nao";
        let text = t.get("sources-import-none-chosen");
        return page(&state, &session, Some(text), Some(preview));
    };
    let records = first.records;
    match change(&port, &session, ServerCommand::Import(entries)).await {
        Ok(Ok(ServerOutput::Brought(brought))) => {
            let to = ListParams::of(records).imported(brought.entered.len());
            Redirect::to(&to).into_response()
        }
        Ok(_) => StatusCode::BAD_REQUEST.into_response(),
        Err(response) => *response,
    }
}

/// What the file brings, in words: the new servers, those already here and the problems.
/// `evidence` is what the starting list knows of each line; any other file has none, and its
/// servers come ticked.
fn previewed(
    t: &I18n,
    read: &ListRead,
    servers: &[SourceServer],
    evidence: &[Evidence],
) -> ServerPreview {
    let mut new: Vec<ImportedServer> = Vec::new();
    let mut entries: Vec<&ServerEntry> = Vec::new();
    let mut here = Vec::new();
    let mut problems = Vec::new();
    let known = evidence.iter().map(Some).chain(std::iter::repeat(None));
    let standings = standings(&read.lines, servers).into_iter().zip(known);
    for (line, (standing, evidence)) in read.lines.iter().zip(standings) {
        let kept = |why| KeptServer {
            number: line.number,
            name: line.name.clone(),
            why,
        };
        match (standing, &line.entry) {
            (Standing::New(name), Ok(entry)) => {
                entries.push(entry);
                let mut server = imported(t, entries.len(), line, entry, name);
                server
                    .notes
                    .extend(evidence.into_iter().flat_map(|known| known_of(t, known)));
                new.push(server);
            }
            (Standing::Listed(name), _) => {
                here.push(kept(t.get_with("sources-import-listed", "name", &name)));
            }
            (Standing::Repeated(first), _) => {
                let first = [("number", number(first))];
                here.push(kept(t.get_numbers("sources-import-repeated", &first)));
            }
            (Standing::Problem | Standing::New(_), Err(problem)) => {
                problems.push(kept(Typed::of_cells(&line.cells).imported(t, problem)));
            }
            (Standing::Problem, Ok(_)) => {}
        }
    }
    let unread: Vec<&str> = read
        .unknown
        .iter()
        .take(MAX_UNREAD_SHOWN)
        .map(String::as_str)
        .collect();
    ServerPreview {
        summary: t.get_numbers(
            "sources-import-summary",
            &[
                ("total", number(read.lines.len())),
                ("new", number(new.len())),
                ("listed", number(here.len())),
                ("problems", number(problems.len())),
            ],
        ),
        unread: (!unread.is_empty())
            .then(|| t.get_with("sources-import-unread", "fields", &unread.join(", "))),
        list: compact(&entries),
        ticked: evidence.is_empty(),
        new,
        here,
        problems,
    }
}

/// Where a server of the starting list was published, when it last answered, and when it
/// entered the list after the first.
fn known_of(t: &I18n, known: &Evidence) -> Vec<String> {
    let host = known.published.trim_start_matches("https://");
    let host = host.split('/').next().unwrap_or(host);
    let day = known.checked.map(|day| crate::patrons::shown(t, day));
    let place = t.get_texts(
        "sources-starting-known",
        &[("place", host), ("day", day.as_deref().unwrap_or_default())],
    );
    let entered = known.added.map(|day| {
        let day = crate::patrons::shown(t, day);
        t.get_with("sources-starting-added", "day", &day)
    });
    entered.into_iter().chain([place]).collect()
}

/// A server that can enter, as the `place`th of the list the confirmation carries.
fn imported(
    t: &I18n,
    place: usize,
    line: &ListLine,
    entry: &ServerEntry,
    name: String,
) -> ImportedServer {
    let mut notes: Vec<String> = line
        .notes
        .iter()
        .map(|note| t.get(note_key(*note)))
        .collect();
    if entry.needs_password() && !line.notes.contains(&ServerNote::Password) {
        notes.push(t.get(note_key(ServerNote::Password)));
    }
    if name != entry.name {
        notes.insert(0, t.get_with("sources-import-renamed", "name", &entry.name));
    }
    ImportedServer {
        place,
        label: t.get_with("sources-import-choose", "name", &name),
        name,
        records: t.get(&format!("sources-records-{}", entry.records.as_str())),
        format: format_of(&entry.access),
        address: address(&entry.access),
        country: entry.country.clone().unwrap_or_default(),
        notes,
    }
}

/// Why the file is no list, with what to do.
fn unreadable(t: &I18n, why: &ListUnreadable) -> String {
    match why {
        ListUnreadable::TooBig => {
            let limit = number(MAX_LIST_BYTES / (1024 * 1024));
            t.get_numbers("sources-import-too-big", &[("limit", limit)])
        }
        ListUnreadable::TooMany => t.get_numbers(
            "sources-import-too-many",
            &[("limit", number(MAX_LIST_SERVERS))],
        ),
        ListUnreadable::NotText => t.get("sources-import-not-text"),
        ListUnreadable::Broken(line) => t.get_numbers("sources-import-broken", &[("line", *line)]),
        ListUnreadable::NoServers => t.get("sources-import-no-servers"),
    }
}

/// What a server of Koha loses.
const fn note_key(note: ServerNote) -> &'static str {
    match note {
        ServerNote::Password => "sources-import-password",
        ServerNote::Transformation => "sources-koha-transformation",
        ServerNote::Attributes => "sources-koha-attributes",
        ServerNote::Libraries => "sources-koha-libraries",
        ServerNote::Options => "sources-koha-options",
        ServerNote::SearchFields => "sources-koha-fields",
        ServerNote::Charset => "sources-koha-charset",
        ServerNote::TimeLimit => "sources-koha-time-limit",
        ServerNote::Name => "sources-koha-name",
    }
}

/// Why a server of Koha cannot come.
pub(super) const fn left_out_key(why: ServerLeftOut) -> &'static str {
    match why {
        ServerLeftOut::Address => "sources-koha-no-address",
        ServerLeftOut::Database => "sources-koha-no-database",
        ServerLeftOut::Format => "sources-koha-no-format",
    }
}
