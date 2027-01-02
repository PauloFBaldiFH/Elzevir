// SPDX-License-Identifier: GPL-3.0-or-later
//! Cataloguer-only interface for a single institution.
mod canvas;
pub(crate) mod terms;
pub(crate) mod transfer;
use crate::{AppState, render, security::tokens_match, staff::current_session};
use axum::{
    Form, Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, Method, StatusCode, header},
    middleware,
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
pub(crate) use canvas::{deposit_states, state_key};
use elzevir_app::repository as r;
use elzevir_web_templates::{
    DeskFileFormat, DeskText, DeskVersionRow, StaffDeposit, StaffDepositFile,
};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::Arc;
use tokio::sync::Semaphore;

#[derive(Clone)]
pub(super) struct Desk {
    port: Arc<dyn r::RepositoryDesk>,
    upload: Arc<Semaphore>,
    reads: Arc<Semaphore>,
    plays: Arc<Semaphore>,
}
impl Desk {
    pub(super) fn new(port: Arc<dyn r::RepositoryDesk>) -> Self {
        Self {
            port,
            upload: Arc::new(Semaphore::new(1)),
            reads: Arc::new(Semaphore::new(2)),
            plays: crate::delivery::play_slots(),
        }
    }
}
impl Desk {
    /// The repository itself, for the assistant (docs/specs/interface/assistant.md,
    /// section 5.15).
    pub(super) fn port(&self) -> &dyn r::RepositoryDesk {
        &*self.port
    }
}
/// The screen of the deposit of `instance`, or the offer to start one.
pub(super) fn deposit_page(instance: r::InstanceId) -> String {
    format!("/equipe/acervo/instancia/{}/deposito", instance.0)
}
/// The identity of a new deposit; `None` when the system gives no random bytes.
pub(super) fn new_deposit() -> Option<r::DepositId> {
    fresh().ok().map(r::DepositId)
}
const ROOT: &str = "/equipe/repositorio";
const MAX_FILE: usize = 1 << 30;
#[derive(Clone, Copy)]
/// Why a request of the repository was not done, by its code.
pub(crate) struct Failure(pub(crate) StatusCode, pub(crate) &'static str);
impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        (self.0, axum::Extension(self), ()).into_response()
    }
}
fn bad() -> Failure {
    Failure(StatusCode::BAD_REQUEST, "invalid_request")
}
fn error(e: r::RepositoryError) -> Failure {
    use r::RepositoryError as E;
    let status = match e {
        E::InstanceNotFound | E::NotVisible => StatusCode::NOT_FOUND,
        E::PermissionDenied => StatusCode::FORBIDDEN,
        E::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
        E::InsufficientSpace => StatusCode::INSUFFICIENT_STORAGE,
        E::ChecksumMismatch => StatusCode::UNPROCESSABLE_ENTITY,
        E::Unavailable | E::ObjectUnavailable | E::CommitUnknown | E::UploadBusy => {
            StatusCode::SERVICE_UNAVAILABLE
        }
        _ => StatusCode::CONFLICT,
    };
    Failure(status, e.code())
}
async fn work<T: Send + 'static>(
    run: impl FnOnce() -> r::Result<T> + Send + 'static,
) -> Result<T, Failure> {
    tokio::task::spawn_blocking(run)
        .await
        .map_err(|_| error(r::RepositoryError::Unavailable))?
        .map_err(error)
}
fn id(text: &str) -> Result<u128, Failure> {
    crate::repository::id(text).map_err(|_| bad())
}
fn fresh() -> Result<u128, Failure> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| error(r::RepositoryError::Unavailable))?;
    Ok(u128::from_be_bytes(bytes))
}
fn authorized(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(Desk, r::Operator, String), Failure> {
    let session = current_session(state, headers)
        .ok_or(Failure(StatusCode::UNAUTHORIZED, "login_required"))?;
    let actor = r::Operator::try_from(&session.identity).map_err(error)?;
    let desk = state
        .modules
        .repository_desk()
        .cloned()
        .ok_or(Failure(StatusCode::NOT_FOUND, "not_visible"))?;
    Ok((desk, actor, session.csrf))
}
fn csrf(expected: &str, supplied: &str) -> Result<(), Failure> {
    if tokens_match(expected, supplied) {
        Ok(())
    } else {
        Err(Failure(StatusCode::FORBIDDEN, "invalid_csrf"))
    }
}
pub(super) fn routes(state: &AppState) -> Router<AppState> {
    let inner = Arc::clone(&state.inner);
    Router::new()
        .route(ROOT, get(canvas::moved).post(draft))
        .route(
            "/equipe/acervo/instancia/{instance}/deposito",
            get(canvas::show).post(canvas::start),
        )
        .route(
            "/equipe/acervo/instancia/{instance}/deposito/arquivos",
            get(canvas::card),
        )
        .route("/equipe/repositorio/{deposit}", get(view).post(change))
        .route(
            "/equipe/repositorio/{deposit}/files/{file}/upload",
            post(transfer::upload).layer(DefaultBodyLimit::max(MAX_FILE + 65536)),
        )
        .route(
            "/equipe/repositorio/{deposit}/files/{file}/download",
            get(transfer::download),
        )
        .layer(middleware::from_fn(
            move |request: Request, next: middleware::Next| {
                let inner = Arc::clone(&inner);
                async move {
                    let page = request.method() == Method::GET
                        && crate::refusal::reads_html(request.headers());
                    let mut response = next.run(request).await;
                    if let Some(failure) = response.extensions().get::<Failure>() {
                        // Left empty, the refusal and the address of nothing get the page of
                        // the staff frame that explains them (`refusal::explain`).
                        let explained =
                            matches!(failure.0, StatusCode::FORBIDDEN | StatusCode::NOT_FOUND);
                        response = if page && explained {
                            failure.0.into_response()
                        } else {
                            let key = format!("desk-error-{}", failure.1);
                            (failure.0, inner.i18n.get(&key)).into_response()
                        };
                    }
                    response.headers_mut().insert(
                        header::CACHE_CONTROL,
                        header::HeaderValue::from_static("no-store"),
                    );
                    response
                }
            },
        ))
}
fn redirect(id: r::DepositId) -> Response {
    Redirect::to(&format!("{ROOT}/{:032x}", id.0)).into_response()
}
/// The message key of a file's role.
pub(super) const fn role_key(role: r::FileRole) -> &'static str {
    match role {
        r::FileRole::Primary => "desk-primary",
        r::FileRole::Supplement => "desk-supplement",
        r::FileRole::Administrative => "desk-administrative",
        r::FileRole::Label => "desk-label",
    }
}
#[derive(Default, Deserialize)]
struct Lookup {
    instance: Option<i64>,
    #[serde(default)]
    filter: String,
}
#[derive(Deserialize)]
struct Draft {
    instance: i64,
    csrf: String,
}
async fn draft(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(f): Form<Draft>,
) -> Result<Response, Failure> {
    let (desk, actor, token) = authorized(&state, &headers)?;
    csrf(&token, &f.csrf)?;
    let id = r::DepositId(fresh()?);
    work(move || desk.port.draft(actor, id, r::InstanceId(f.instance))).await?;
    Ok(redirect(id))
}
async fn view(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(key): Path<String>,
    Query(q): Query<Lookup>,
) -> Result<Response, Failure> {
    page(&state, &headers, key, q, None).await
}
/// The screen of the deposit `key`, with what was typed in the form that was `refused`.
async fn page(
    state: &AppState,
    headers: &HeaderMap,
    key: String,
    q: Lookup,
    refused: Option<terms::Refused>,
) -> Result<Response, Failure> {
    let (desk, actor, token) = authorized(state, headers)?;
    let deposit = r::DepositId(id(&key)?);
    if q.filter.len() > 1024 {
        return Err(bad());
    }
    let filter = q.filter.clone();
    let data = work(move || desk.port.view(actor, deposit, &filter)).await?;
    let state_key = state_key(data.deposit.state);
    let published = data.deposit.state == r::DepositState::Published;
    let t = &state.inner.i18n;
    let terms = terms::view(
        t,
        &data.deposit,
        crate::patrons::today(state),
        refused.as_ref(),
    );
    let zone = &state.inner.config.time_zone;
    let mut versions: BTreeMap<r::FileId, Vec<r::DeskVersion>> = BTreeMap::new();
    for version in data.versions {
        versions.entry(version.file).or_default().push(version);
    }
    let groups: BTreeMap<r::FileId, (bool, bool)> = [
        r::FileRole::Primary,
        r::FileRole::Supplement,
        r::FileRole::Administrative,
        r::FileRole::Label,
    ]
    .into_iter()
    .flat_map(|role| {
        let group = data.deposit.of_role(role);
        let last = group.len().saturating_sub(1);
        group
            .into_iter()
            .enumerate()
            .map(move |(at, file)| (file, (at > 0, at < last)))
    })
    .collect();
    let mut heads: Vec<_> = data.deposit.files.into_values().collect();
    canvas::order(&mut heads);
    let mut texts = texts(&heads);
    let files = heads
        .into_iter()
        .map(|f| {
            let text = texts.remove(&f.description.id);
            let rows = versions.remove(&f.description.id).unwrap_or_default();
            let moves = groups.get(&f.description.id).copied().unwrap_or_default();
            desk_file(t, zone, (&key, published, moves), f, rows)
                .map(|shown| StaffDepositFile { text, ..shown })
        })
        .collect::<Result<_, Failure>>()?;
    let collections = data
        .collections
        .into_iter()
        .map(|(id, name)| {
            (
                format!("{:032x}", id.0),
                name,
                data.deposit.collections.contains(&id),
            )
        })
        .collect();
    let shown = render(&StaffDeposit {
        t,
        csrf: token,
        instance: Some(data.deposit.instance.0),
        title: data.title,
        opac_hidden: !data.opac_visible,
        print: data.print,
        id: Some(key),
        state_key,
        files,
        collections,
        filter: q.filter,
        terms: Some(terms),
    });
    Ok(match refused {
        Some(refused) => (refused.why.0, shown).into_response(),
        None => shown,
    })
}
/// For each supplement that may be the text of a recording of the deposit, the recordings and
/// the one it goes with ("Audio and video on the record", item 5). A recording is not a text,
/// and a file that has texts is a recording.
fn texts(heads: &[r::FileHead]) -> BTreeMap<r::FileId, DeskText> {
    let plays = |head: &r::FileHead| {
        head.current.as_ref().is_some_and(|sent| {
            r::shown_inline(&sent.upload.media_type, &sent.upload.display_name)
                .is_some_and(|(_, showing)| showing.plays())
        })
    };
    // A recording whose version was withdrawn keeps its texts, so it is still offered.
    let has_texts = |id| {
        heads
            .iter()
            .any(|head| head.text_of.is_some_and(|text| text.recording == id))
    };
    let recordings: Vec<_> = heads
        .iter()
        .filter(|head| plays(head) || has_texts(head.description.id))
        .map(|head| &head.description)
        .collect();
    if recordings.is_empty() {
        return BTreeMap::new();
    }
    heads
        .iter()
        .filter(|head| head.description.role == r::FileRole::Supplement)
        .filter(|head| !recordings.iter().any(|one| one.id == head.description.id))
        .map(|head| {
            let recordings = (recordings.iter())
                .map(|one| {
                    let chosen = head.text_of.is_some_and(|text| text.recording == one.id);
                    (format!("{:032x}", one.id.0), one.label.clone(), chosen)
                })
                .collect();
            let transcript =
                (head.text_of).is_some_and(|text| text.kind == r::TextKind::Transcript);
            let text = DeskText {
                recordings,
                transcript,
            };
            (head.description.id, text)
        })
        .collect()
}
/// A file's card on the deposit screen, with its version history newest first (stage 5,
/// item 19).
///
/// `place` is the deposit's key, whether it is published, and whether the file can move
/// earlier and later among the files of its role.
fn desk_file(
    t: &elzevir_web_templates::I18n,
    zone: &jiff::tz::TimeZone,
    (deposit, published, (earlier, later)): (&str, bool, (bool, bool)),
    head: r::FileHead,
    versions: Vec<r::DeskVersion>,
) -> Result<StaffDepositFile, Failure> {
    let id = format!("{:032x}", head.description.id.0);
    let current = head.current.as_ref().map_or(0, |c| c.version.seq);
    // Withdrawing the current public primary file of a published deposit must withdraw
    // the deposit too (stage 4c), so only that row offers it.
    let guarded = published
        && head.description.role == r::FileRole::Primary
        && head.description.access == r::FileAccess::Public;
    let versions = versions
        .into_iter()
        .map(|v| {
            let status_key = if v.withdrawn {
                "desk-status-withdrawn"
            } else if v.seq == current {
                "desk-status-current"
            } else {
                "desk-status-older"
            };
            DeskVersionRow {
                uploaded: uploaded(t, zone, v.at),
                operator: operator(t, &v),
                name: v.display_name,
                size: crate::opac::size_text(t, v.bytes),
                status_key,
                withdrawable: !v.withdrawn,
                takes_deposit: guarded && v.seq == current,
                download_url: format!("{ROOT}/{deposit}/files/{id}/download?seq={}", v.seq),
                seq: v.seq,
            }
        })
        .collect();
    Ok(StaffDepositFile {
        shown: head.current.map(|c| DeskFileFormat {
            format: crate::icons::file_format_badge(elzevir_app::search::file_format(
                &c.upload.media_type,
            )),
            size: crate::opac::size_text(t, c.object.bytes),
        }),
        operation: format!("{:032x}", fresh()?),
        label: head.description.label,
        role: role_key(head.description.role),
        restricted: head.description.access == r::FileAccess::Staff,
        current,
        versions,
        earlier,
        later,
        text: None,
        id,
    })
}
/// Who uploaded a version: the offline command line, a login, or the number of an account
/// removed since.
fn operator(t: &elzevir_web_templates::I18n, version: &r::DeskVersion) -> String {
    if version.actor.0 == 0 {
        return t.get("desk-operator-offline");
    }
    version
        .login
        .clone()
        .unwrap_or_else(|| format!("#{}", version.actor.0))
}
/// An upload moment as the library reads it: its day and time in the library's zone.
fn uploaded(t: &elzevir_web_templates::I18n, zone: &jiff::tz::TimeZone, at: i64) -> String {
    jiff::Timestamp::from_second(at).map_or_else(
        |_| String::new(),
        |moment| {
            let moment = moment.to_zoned(zone.clone());
            crate::patrons::moment_text(t, moment.datetime())
        },
    )
}
#[derive(Deserialize)]
struct Change {
    csrf: String,
    action: String,
    name: Option<String>,
    role: Option<String>,
    access: Option<String>,
    collection: Option<String>,
    file: Option<String>,
    seq: Option<u64>,
    together: Option<String>,
    /// The recording a file is the text of, empty for none, and what the text is to it.
    recording: Option<String>,
    kind: Option<String>,
    #[serde(flatten)]
    terms: terms::Terms,
}
impl Change {
    fn edit(self, today: jiff::civil::Date) -> Result<r::DeskEdit, Failure> {
        let name = || {
            self.name
                .filter(|s| !s.trim().is_empty() && s.chars().count() <= 256)
                .ok_or_else(bad)
        };
        Ok(match self.action.as_str() {
            "file" => r::DeskEdit::File(r::FileDescription {
                id: r::FileId(fresh()?),
                label: name()?,
                role: match self.role.as_deref() {
                    Some("primary") => r::FileRole::Primary,
                    Some("supplement") => r::FileRole::Supplement,
                    Some("administrative") => r::FileRole::Administrative,
                    Some("label") => r::FileRole::Label,
                    _ => return Err(bad()),
                },
                access: match self.access.as_deref() {
                    Some("public") => r::FileAccess::Public,
                    Some("staff") => r::FileAccess::Staff,
                    _ => return Err(bad()),
                },
            }),
            "collection" => r::DeskEdit::Collection(r::DigitalCollectionId(fresh()?), name()?),
            "join" => r::DeskEdit::Join(r::DigitalCollectionId(id(self
                .collection
                .as_deref()
                .ok_or_else(bad)?)?)),
            "embargo" => self.terms.embargo(today)?,
            "lift" => self.terms.lift()?,
            "licence" => self.terms.licence()?,
            "publish" => r::DeskEdit::Publish,
            "withdraw" => r::DeskEdit::Withdraw,
            "earlier" | "later" => r::DeskEdit::Move(
                r::FileId(id(self.file.as_deref().ok_or_else(bad)?)?),
                if self.action == "earlier" {
                    r::Step::Earlier
                } else {
                    r::Step::Later
                },
            ),
            "text" => r::DeskEdit::Text(
                r::FileId(id(self.file.as_deref().ok_or_else(bad)?)?),
                match self.recording.as_deref().ok_or_else(bad)? {
                    "" => None,
                    recording => Some(r::TextOf {
                        recording: r::FileId(id(recording)?),
                        kind: (self.kind.as_deref())
                            .and_then(r::TextKind::from_code)
                            .ok_or_else(bad)?,
                    }),
                },
            ),
            "retire" => r::DeskEdit::Retire(
                r::FileId(id(self.file.as_deref().ok_or_else(bad)?)?),
                self.seq.filter(|n| *n > 0).ok_or_else(bad)?,
                self.together.as_deref() == Some("yes"),
            ),
            _ => return Err(bad()),
        })
    }
}
async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(key): Path<String>,
    Form(f): Form<Change>,
) -> Result<Response, Failure> {
    let (desk, actor, token) = authorized(&state, &headers)?;
    csrf(&token, &f.csrf)?;
    let deposit = r::DepositId(id(&key)?);
    // What was typed about the embargo or the licence comes back in the page that refuses it.
    let typed = matches!(f.action.as_str(), "embargo" | "lift" | "licence")
        .then(|| (f.action.clone(), f.terms.clone()));
    let refused = |why: Failure| match typed {
        Some((action, sent)) if why.0 == StatusCode::CONFLICT => {
            Ok(terms::Refused { action, sent, why })
        }
        _ => Err(why),
    };
    let edit = match f.edit(crate::patrons::today(&state)) {
        Ok(edit) => edit,
        Err(why) => {
            return page(
                &state,
                &headers,
                key,
                Lookup::default(),
                Some(refused(why)?),
            )
            .await;
        }
    };
    let location = match &edit {
        r::DeskEdit::Collection(_, name) => Some(format!(
            "{ROOT}/{key}?filter={}",
            elzevir_web_templates::url_encode(name)
        )),
        _ => None,
    };
    if let Err(why) = work(move || desk.port.change(actor, deposit, edit)).await {
        return page(
            &state,
            &headers,
            key,
            Lookup::default(),
            Some(refused(why)?),
        )
        .await;
    }
    Ok(location.map_or_else(
        || redirect(deposit),
        |path| Redirect::to(&path).into_response(),
    ))
}
