// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of titles of a package: its page, the page of the file it comes from, and the
//! page of a title (docs/specs/acquisitions/electronic-resources.md, section 7).

use std::time::Duration;

use axum::Form;
use axum::extract::multipart::MultipartRejection;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::online_collection::packages::{Package, PackageId};
use elzevir_app::online_collection::titles::{
    FileEnd, ListId, ListSample, ListState, LoadedList, MAX_FILE_BYTES, PackageTitle, SLICE, Tie,
    TitleCommand, TitleCounts, TitleFilter, TitleId, TitleQuery, TitlesDone, TitlesRefusal,
    asks_again, keyed, read_file,
};
use elzevir_app::online_collection::{
    OnlineCollection, OnlineCommand, OnlineError, OnlineOutput, OnlineRefusal,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::acquisitions::kbart::ListRefusal;
use elzevir_domain::catalog::InstanceId;
use elzevir_web_templates::{
    I18n, Notice, OnlineAct, OnlineField, OnlineFile, OnlineFilePage, OnlineGroup, OnlineInput,
    OnlineListPage, OnlineOption, OnlineRow, OnlineSaid, OnlineTitlePage,
};
use jiff::civil::Date;

use super::forms::Typed;
use super::title_words::{covers, differences, facts, problem, too_large, unread_file};
use super::words::said_of_titles;
use super::{Asked, PACKAGES, Port, SEES, counted, failed, found, go, notice, now, opened, with};
use crate::patron_sheet::bytes;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};
use elzevir_app::staff::Permission;

/// Who may send a list and tie its titles (item 33).
const NEEDED: [Permission; 1] = [Permission::OnlinePackages];
/// Most bytes of the form of a file: the file, and room for the marks around it.
pub(super) const MAX_FORM: usize = MAX_FILE_BYTES + 64 * 1024;
/// Most bytes of another field of that form.
const MAX_FIELD: usize = 4 * 1024;
/// How many times a slice waits for the writer, and how long each time.
pub(super) const WAITS: (usize, Duration) = (40, Duration::from_millis(50));

/// The page of the list of the package.
pub(super) fn address(package: PackageId) -> String {
    format!("{PACKAGES}/{}/titulos", package.0)
}

fn file_address(package: PackageId) -> String {
    format!("{PACKAGES}/{}/titulos/arquivo", package.0)
}

fn title_address(title: TitleId) -> String {
    format!("/equipe/acervo-online/titulos/{}", title.0)
}

pub(super) fn ok(text: String) -> Notice {
    Notice {
        text,
        refused: false,
    }
}

pub(super) fn refused(text: String) -> Notice {
    Notice {
        text,
        refused: true,
    }
}

pub(super) fn changes(session: &ActiveSession) -> bool {
    session.identity.can(Permission::OnlinePackages)
}

/// The way back to the package.
fn to_package(package: &Package) -> OnlineSaid {
    OnlineSaid {
        href: Some(format!("{PACKAGES}/{}", package.id.0)),
        text: package.details.name.clone(),
    }
}

/// The way back to the list of the package.
fn to_list(t: &I18n, package: PackageId) -> OnlineSaid {
    OnlineSaid {
        href: Some(address(package)),
        text: t.get("online-titles"),
    }
}

/// What the page of the package says of its list.
pub(super) fn on_package(t: &I18n, package: PackageId, counts: TitleCounts) -> OnlineSaid {
    OnlineSaid {
        href: Some(address(package)),
        text: said_count(t, "online-titles-there", counts.there),
    }
}

fn said_count(t: &I18n, key: &str, count: u64) -> String {
    t.get_numbers(key, &[("count", count)])
}

/// How the title is tied to the catalog, in a few words.
fn tied(t: &I18n, title: &PackageTitle) -> String {
    title.instance.as_ref().map_or_else(
        || t.get(&format!("online-tie-{}", title.tie.name())),
        |(_, name)| name.clone(),
    )
}

/// What a file that is not at its end asks for.
fn waiting(t: &I18n, list: Option<&LoadedList>) -> Option<OnlineSaid> {
    let list = list?;
    let key = match list.state {
        ListState::Reading => "online-file-reading",
        ListState::Waiting => "online-file-waits",
        ListState::Leaving | ListState::Entering => "online-file-midway",
        ListState::Done => return None,
    };
    Some(OnlineSaid {
        href: Some(file_address(list.package)),
        text: t.get_with(key, "file", &list.file),
    })
}

/// `GET /equipe/acervo-online/pacotes/{package}/titulos`.
pub(super) async fn all(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(package): Path<i64>,
    Query(asked): Query<Asked>,
) -> Response {
    let (session, port) = match opened(&state, &headers, &SEES) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let id = PackageId(package);
    let query = TitleQuery {
        words: asked.words(),
        show: TitleFilter::named(&asked.estado).unwrap_or_default(),
        offset: asked.offset(),
    };
    let read = with(&port, move |port| {
        let Some(package) = port.package(id)? else {
            return Ok(None);
        };
        let last = port.last_title_list(id)?;
        Ok(Some((
            package,
            last,
            port.title_counts(id)?,
            port.package_titles(id, &query)?,
        )))
    });
    let (package, last, counts, read) = match found(read.await) {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let url = address(id);
    let total = usize::try_from(read.total).unwrap_or(usize::MAX);
    let (previous, next) = asked.around(&url, total);
    let is_empty = counts.there + counts.left == 0;
    render(&OnlineListPage {
        t,
        notice: notice(&state, &headers, &session, &url),
        back: to_package(&package),
        warning: waiting(t, last.as_ref()),
        title: t.get_with("online-titles-of", "name", &package.details.name),
        hint: t.get("online-titles-hint"),
        asked: asked.words(),
        filters: vec![filter(t, &asked, counts)],
        new: changes(&session).then(|| OnlineSaid {
            href: Some(file_address(id)),
            text: t.get("online-file-send"),
        }),
        act: (changes(&session) && counts.there > counts.tied).then(|| OnlineAct {
            csrf: session.csrf.clone(),
            url: url.clone(),
            label: t.get("online-look-again"),
            hint: t.get("online-look-again-hint"),
        }),
        total: counted(t, "online-titles-total", total),
        order: t.get("online-order-name"),
        columns: ["online-covers", "online-numbers", "online-in-catalog"]
            .map(|key| t.get(key))
            .to_vec(),
        rows: read
            .titles
            .iter()
            .map(|one| OnlineRow {
                href: title_address(one.id),
                name: one.title.title.clone(),
                cells: vec![
                    covers(t, &one.title),
                    numbers(&one.title.online_number, &one.title.print_number),
                    tied(t, one),
                ],
            })
            .collect(),
        none: t.get(if is_empty {
            "online-titles-empty"
        } else {
            "online-titles-none"
        }),
        previous,
        next,
        url,
    })
}

fn numbers(online: &str, print: &str) -> String {
    [online, print]
        .into_iter()
        .filter(|number| !number.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

/// Which titles to show, each with how many there are.
fn filter(t: &I18n, asked: &Asked, counts: TitleCounts) -> OnlineField {
    let options = TitleFilter::ALL.iter().map(|&one| {
        let count = match one {
            TitleFilter::There => counts.there,
            TitleFilter::Tied => counts.tied,
            TitleFilter::Untied => counts.there.saturating_sub(counts.tied + counts.doubts),
            TitleFilter::Doubts => counts.doubts,
            TitleFilter::Left => counts.left,
        };
        OnlineOption {
            value: one.name().to_owned(),
            label: said_count(t, &format!("online-show-{}", one.name()), count),
        }
    });
    let mut typed = Typed::default();
    typed.put("estado", asked.estado.clone());
    typed.field(
        t,
        "estado",
        "online-show",
        OnlineInput::Choice(options.collect()),
    )
}

/// Sends one command of a list, waiting a little for the writer when its queue is full.
fn send(
    port: &dyn OnlineCollection,
    actor: StaffId,
    command: &TitleCommand,
) -> Result<TitlesDone, OnlineError> {
    let (times, pause) = WAITS;
    for _ in 0..times {
        match port.change_online(actor, OnlineCommand::Titles(command.clone())) {
            Err(OnlineError::Busy) => std::thread::sleep(pause),
            Ok(OnlineOutput::Titles(done)) => return Ok(done),
            Ok(_) => return Err(OnlineError::Unavailable("another answer".to_owned())),
            Err(error) => return Err(error),
        }
    }
    Err(OnlineError::Busy)
}

/// Looks in the catalog for every title of the package without a tie, and tells how many
/// were found.
fn look(
    port: &dyn OnlineCollection,
    actor: StaffId,
    package: PackageId,
) -> Result<u64, OnlineError> {
    let before = port.title_counts(package)?.tied;
    let mut after = None;
    loop {
        let done = send(port, actor, &TitleCommand::LookAgain { package, after })?;
        if done.is_finished {
            return Ok(port.title_counts(package)?.tied.saturating_sub(before));
        }
        after = done.next;
    }
}

/// `POST /equipe/acervo-online/pacotes/{package}/titulos`: looks again (item 30).
pub(super) async fn look_again(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(package): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (session, port) = match opened(&state, &headers, &NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !Typed::sent(pairs).is_some_and(|typed| tokens_match(&session.csrf, &typed.text("csrf"))) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let package = PackageId(package);
    let actor = session.identity.id;
    let t = &state.inner.i18n;
    let said = match with(&port, move |port| look(port, actor, package)).await {
        Ok(count) => ok(said_count(t, "online-look-again-found", count)),
        Err(OnlineError::Refused(OnlineRefusal::Titles(refusal))) => {
            refused(said_of_titles(t, &refusal))
        }
        Err(error) => return failed(&error, &NEEDED),
    };
    go(&state, (&headers, &session), &address(package), said)
}

/// What went wrong with a file: it is no list, or a command was refused.
enum Failure {
    NoList(ListRefusal),
    Online(OnlineError),
}

impl From<OnlineError> for Failure {
    fn from(error: OnlineError) -> Self {
        Self::Online(error)
    }
}

/// Reads the file and compares its rows, a slice at a time (items 23 to 28).
fn load(
    port: &dyn OnlineCollection,
    actor: StaffId,
    package: PackageId,
    (name, bytes): (String, &[u8]),
    on: Date,
) -> Result<(), Failure> {
    let read = read_file(bytes).map_err(Failure::NoList)?;
    let rows = keyed(read.titles);
    let begin = TitleCommand::Begin {
        package,
        file: name,
        total: u64::try_from(rows.len()).unwrap_or(u64::MAX),
        on,
    };
    let list = send(port, actor, &begin)?
        .list
        .ok_or_else(|| OnlineError::Unavailable("a file without a number".to_owned()))?;
    let mut end = Some(FileEnd::of(read.problems));
    let mut slices = rows.chunks(SLICE).peekable();
    while let Some(slice) = slices.next() {
        let command = TitleCommand::Read {
            list,
            rows: slice.to_vec(),
            end: if slices.peek().is_none() {
                end.take()
            } else {
                None
            },
        };
        send(port, actor, &command)?;
    }
    Ok(())
}

/// The form of a file.
#[derive(Default)]
pub(super) struct Sent {
    pub(super) csrf: String,
    pub(super) name: String,
    pub(super) file: Option<Vec<u8>>,
}

/// Reads the form. `file` stays `None` when it is over the limit, or was not sent.
pub(super) async fn sent(form: &mut Multipart) -> Option<Sent> {
    let mut sent = Sent::default();
    while let Some(field) = form.next_field().await.ok()? {
        match field.name().unwrap_or_default() {
            "csrf" => sent.csrf = String::from_utf8(bytes(field, MAX_FIELD).await?).ok()?,
            "file" => {
                sent.name = field
                    .file_name()
                    .unwrap_or_default()
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(200)
                    .collect();
                let read = bytes(field, MAX_FILE_BYTES).await;
                let is_whole = read.is_some();
                sent.file = read;
                if !is_whole {
                    return Some(sent);
                }
            }
            _ => {}
        }
    }
    Some(sent)
}

/// `POST /equipe/acervo-online/pacotes/{package}/titulos/arquivo`.
pub(super) async fn upload(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(package): Path<i64>,
    form: Result<Multipart, MultipartRejection>,
) -> Response {
    // Who may not send one is answered before a byte of it is kept in memory.
    let (session, port) = match opened(&state, &headers, &NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Ok(mut form) = form else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Some(sent) = sent(&mut form).await else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&session.csrf, &sent.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let package = PackageId(package);
    let t = &state.inner.i18n;
    let said = if let Some(file) = sent.file.filter(|file| !file.is_empty()) {
        let actor = session.identity.id;
        let (today, _) = now(&state);
        let port = std::sync::Arc::clone(&port);
        let name = sent.name;
        let loaded =
            tokio::task::spawn_blocking(move || load(&*port, actor, package, (name, &file), today));
        match loaded.await {
            Ok(Ok(())) => {
                return go(
                    &state,
                    (&headers, &session),
                    &file_address(package),
                    ok(t.get("online-file-read")),
                );
            }
            Ok(Err(Failure::NoList(refusal))) => unread_file(t, refusal),
            Ok(Err(Failure::Online(OnlineError::Refused(OnlineRefusal::Titles(refusal))))) => {
                said_of_titles(t, &refusal)
            }
            Ok(Err(Failure::Online(error))) => return failed(&error, &NEEDED),
            Err(error) => {
                return failed(&OnlineError::Unavailable(error.to_string()), &NEEDED);
            }
        }
    } else {
        too_large(t)
    };
    file_page(&state, (&session, &port), package, Some(refused(said))).await
}

/// `GET /equipe/acervo-online/pacotes/{package}/titulos/arquivo`.
pub(super) async fn file(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(package): Path<i64>,
) -> Response {
    let (session, port) = match opened(&state, &headers, &NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let package = PackageId(package);
    let notice = notice(&state, &headers, &session, &file_address(package));
    file_page(&state, (&session, &port), package, notice).await
}

async fn file_page(
    state: &AppState,
    (session, port): (&ActiveSession, &Port),
    id: PackageId,
    notice: Option<Notice>,
) -> Response {
    let read = with(port, move |port| {
        let Some(package) = port.package(id)? else {
            return Ok(None);
        };
        let last = port.last_title_list(id)?;
        let sample = match &last {
            Some(sent) if sent.state == ListState::Waiting => port.title_list_sample(sent)?,
            _ => ListSample::default(),
        };
        Ok(Some((package, last, sample, port.title_counts(id)?)))
    });
    let (package, last, sample, counts) = match found(read.await) {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let is_refused = notice.as_ref().is_some_and(|notice| notice.refused);
    let mut response = render(&OnlineFilePage {
        t,
        csrf: &session.csrf,
        url: file_address(id),
        back: to_list(t, id),
        title: t.get_with("online-file-of", "name", &package.details.name),
        notice,
        send: t.get("online-file-send"),
        hint: t.get("online-file-hint"),
        accepts: ".txt,.tsv,.kbart,text/plain,text/tab-separated-values",
        sends: !last.as_ref().is_some_and(|list| list.state.is_midway()),
        file: last.map(|list| shown(t, &list, &sample, counts)),
    });
    if is_refused && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// What the page shows of the last file (item 26).
fn shown(t: &I18n, list: &LoadedList, sample: &ListSample, counts: TitleCounts) -> OnlineFile {
    let waits = list.state == ListState::Waiting;
    let many = waits && counts.there > 0 && asks_again(list.gone, counts.there);
    let text = t.get_texts(
        &format!("online-file-state-{}", list.state.name()),
        &[
            ("file", list.file.as_str()),
            ("day", &super::words::day(t, list.on)),
        ],
    );
    let row = |name: &str, said: String| (name.to_owned(), said);
    let new = sample.new.iter();
    let changed = sample.changed.iter();
    let gone = sample.gone.iter();
    let groups = vec![
        group(t, "online-file-gone", list.gone, {
            gone.map(|one| row(&one.title, covers(t, one))).collect()
        }),
        group(t, "online-file-changed", list.changed, {
            changed
                .map(|(was, comes)| row(&comes.title, differences(t, was, comes)))
                .collect()
        }),
        group(t, "online-file-new", list.new, {
            new.map(|one| row(&one.title, covers(t, one))).collect()
        }),
    ];
    OnlineFile {
        id: list.id.0,
        text,
        said: vec![
            said_count(t, "online-file-total", list.total),
            said_count(t, "online-file-same", list.same),
        ],
        groups: if waits { groups } else { Vec::new() },
        problems: list.problems.iter().map(|one| problem(t, one)).collect(),
        problems_said: (list.problem_count > 0)
            .then(|| said_count(t, "online-file-problems", list.problem_count)),
        use_label: match list.state {
            ListState::Waiting => Some(t.get("online-file-use")),
            ListState::Leaving | ListState::Entering => Some(t.get("online-file-go-on")),
            ListState::Reading | ListState::Done => None,
        },
        confirm: many.then(|| {
            t.get_numbers(
                "online-file-many",
                &[("count", list.gone), ("of", counts.there)],
            )
        }),
        discards: matches!(list.state, ListState::Waiting | ListState::Reading),
    }
}

fn group(t: &I18n, key: &str, count: u64, rows: Vec<(String, String)>) -> OnlineGroup {
    let left = count.saturating_sub(u64::try_from(rows.len()).unwrap_or(u64::MAX));
    OnlineGroup {
        title: said_count(t, key, count),
        rows,
        more: (left > 0).then(|| said_count(t, "online-file-more", left)),
    }
}

/// Puts the file to use, from where it is, and then looks in the catalog.
fn put_to_use(
    port: &dyn OnlineCollection,
    actor: StaffId,
    (package, list): (PackageId, ListId),
    (on, many_leave): (Date, bool),
) -> Result<(), OnlineError> {
    let command = TitleCommand::Apply {
        list,
        on,
        many_leave,
    };
    while !send(port, actor, &command)?.is_finished {}
    look(port, actor, package).map(|_| ())
}

/// `POST /equipe/acervo-online/pacotes/{package}/titulos/arquivo/{list}`.
pub(super) async fn use_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((package, list)): Path<(i64, i64)>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (session, port) = match opened(&state, &headers, &NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(typed) = Typed::sent(pairs) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&session.csrf, &typed.text("csrf")) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let package = PackageId(package);
    let list = ListId(list);
    let actor = session.identity.id;
    let many_leave = typed.is_ticked("muitos");
    let (today, _) = now(&state);
    let (key, done) = match typed.text("acao").as_str() {
        "usar" => (
            "online-file-used",
            with(&port, move |port| {
                put_to_use(port, actor, (package, list), (today, many_leave))
            })
            .await,
        ),
        "descartar" => (
            "online-file-discarded",
            with(&port, move |port| {
                send(port, actor, &TitleCommand::Discard { list }).map(|_| ())
            })
            .await,
        ),
        _ => return (StatusCode::BAD_REQUEST, "unknown action").into_response(),
    };
    let t = &state.inner.i18n;
    match done {
        Ok(()) => go(
            &state,
            (&headers, &session),
            &address(package),
            ok(t.get(key)),
        ),
        Err(OnlineError::Refused(OnlineRefusal::Titles(refusal))) => {
            let said = refused(said_of_titles(t, &refusal));
            file_page(&state, (&session, &port), package, Some(said)).await
        }
        Err(error) => failed(&error, &NEEDED),
    }
}

/// `GET /equipe/acervo-online/titulos/{title}`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(title): Path<i64>,
) -> Response {
    let (session, port) = match opened(&state, &headers, &SEES) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let title = TitleId(title);
    let notice = notice(&state, &headers, &session, &title_address(title));
    title_page(&state, (&session, &port), title, (notice, String::new())).await
}

async fn title_page(
    state: &AppState,
    (session, port): (&ActiveSession, &Port),
    id: TitleId,
    (notice, typed): (Option<Notice>, String),
) -> Response {
    let cords = state.cords.clone();
    let read = with(port, move |port| {
        let Some(title) = port.package_title(id)? else {
            return Ok(None);
        };
        let candidates = if title.tie == Tie::Doubt {
            port.title_candidates(id)?
        } else {
            Vec::new()
        };
        let page = title.instance.as_ref().and_then(|(instance, _)| {
            crate::relation_map::instance_page(cords.as_ref(), *instance)
        });
        let held = match &title.instance {
            Some((instance, _)) => port.held_titles(*instance)?,
            None => Vec::new(),
        };
        let held = held.into_iter().find(|one| one.id == id);
        Ok(Some((title, candidates, page, held)))
    });
    let (title, candidates, page, held) = match found(read.await) {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let is_refused = notice.as_ref().is_some_and(|notice| notice.refused);
    let mut response = render(&OnlineTitlePage {
        t,
        csrf: &session.csrf,
        url: title_address(id),
        back: to_list(t, title.package),
        title: title.title.title.clone(),
        notice,
        left: title
            .left_on
            .map(|day| t.get_with("online-title-left", "day", &super::words::day(t, day))),
        facts: facts(t, &title.title),
        address: title.title.address.clone(),
        tie: t.get(&format!("online-tie-{}", title.tie.name())),
        instance: title.instance.map(|(_, name)| OnlineSaid {
            href: page,
            text: name,
        }),
        today: held.map(|held| super::title_words::today(t, &held, now(state).0)),
        candidates: candidates
            .into_iter()
            .map(|(instance, name)| {
                let number = instance.0.to_string();
                let said = [("name", name.as_str()), ("number", number.as_str())];
                (instance.0, t.get_texts("online-title-tie-to", &said))
            })
            .collect(),
        has_no_record: title.tie == Tie::NoRecord,
        changes: changes(session),
        typed,
    });
    if is_refused && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// `POST /equipe/acervo-online/titulos/{title}`: ties it by hand (item 31).
pub(super) async fn tie(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(title): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (session, port) = match opened(&state, &headers, &NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(typed) = Typed::sent(pairs) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&session.csrf, &typed.text("csrf")) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let title = TitleId(title);
    let t = &state.inner.i18n;
    let written = typed.text("registro");
    let instance = match typed.text("acao").as_str() {
        "sem-registro" => Ok(None),
        "ligar" => written.trim().parse().map(|id| Some(InstanceId(id))),
        _ => return (StatusCode::BAD_REQUEST, "unknown action").into_response(),
    };
    let actor = session.identity.id;
    let done = match instance {
        Err(_) => Err(OnlineRefusal::from(TitlesRefusal::UnknownInstance).into()),
        Ok(instance) => {
            with(&port, move |port| {
                send(port, actor, &TitleCommand::Tie { title, instance })
            })
            .await
        }
    };
    match done {
        Ok(_) => go(
            &state,
            (&headers, &session),
            &title_address(title),
            ok(t.get("online-saved")),
        ),
        Err(OnlineError::Refused(OnlineRefusal::Titles(TitlesRefusal::UnknownTitle))) => {
            StatusCode::NOT_FOUND.into_response()
        }
        Err(OnlineError::Refused(OnlineRefusal::Titles(refusal))) => {
            let said = refused(said_of_titles(t, &refusal));
            title_page(&state, (&session, &port), title, (Some(said), written)).await
        }
        Err(error) => failed(&error, &NEEDED),
    }
}
