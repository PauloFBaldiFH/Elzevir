// SPDX-License-Identifier: GPL-3.0-or-later
//! Anonymous OPAC transport. Every request resolves the link before opening bytes.
use crate::AppState;
use crate::delivery::{self, Delivery};
use crate::patron_login::{network, visitor};
use axum::{
    Router,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header, request::Parts},
    middleware,
    response::{Redirect, Response},
    routing::get,
};
use elzevir_app::opac::OpacScope;
use elzevir_app::repository::{DepositId, FileId, PublicRepository, RepositoryError, VersionRef};
use elzevir_app::sign_in_guard::Origin;
use elzevir_web_templates::url_encode;
use serde::Deserialize;
use std::{
    collections::HashMap,
    io::{self, Read},
    net::IpAddr,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// Files read whole at once, for the check of their SHA-256 (deposit.md, stage 5, item 12).
const CHECKS: usize = 2;
/// How long a download waits for its turn to be checked.
const TURN: Duration = Duration::from_secs(20);
/// Files sent at once.
const TRANSFERS: usize = 64;
/// Files sent at once to one visitor. A slow connection keeps its transfer for long, so one
/// visitor must not hold them all.
const OF_ONE_VISITOR: usize = 6;

#[derive(Clone)]
pub(super) struct Access {
    pub(super) port: Arc<dyn PublicRepository>,
    /// Pages and search never wait on a download (deposit.md, stage 5, item 12).
    checks: Arc<Semaphore>,
    transfers: Transfers,
    /// The players that read a recording to its end, apart from the downloads.
    plays: Arc<Semaphore>,
}

/// The files being sent.
#[derive(Clone)]
struct Transfers {
    all: Arc<Semaphore>,
    visitors: Arc<Visitors>,
}

/// The transfers each visitor has open.
#[derive(Default)]
struct Visitors(Mutex<HashMap<IpAddr, usize>>);

impl Visitors {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<IpAddr, usize>> {
        // A poisoned lock only means a request panicked mid-update of one count.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// One file being sent. Its place is free again when it is dropped.
struct Transfer {
    _slot: OwnedSemaphorePermit,
    visitor: Option<IpAddr>,
    visitors: Arc<Visitors>,
}

impl Drop for Transfer {
    fn drop(&mut self) {
        let Some(visitor) = self.visitor else { return };
        let mut open = self.visitors.lock();
        if let Some(count) = open.get_mut(&visitor) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                open.remove(&visitor);
            }
        }
    }
}

impl Access {
    pub(super) fn new(port: Arc<dyn PublicRepository>) -> Self {
        Self {
            port,
            checks: Arc::new(Semaphore::new(CHECKS)),
            transfers: Transfers::default(),
            plays: delivery::play_slots(),
        }
    }

    /// The turn to read a whole file, which is short: it waits a little instead of refusing.
    async fn turn(&self) -> Result<OwnedSemaphorePermit, StatusCode> {
        tokio::time::timeout(TURN, Arc::clone(&self.checks).acquire_owned())
            .await
            .ok()
            .and_then(Result::ok)
            .ok_or(StatusCode::SERVICE_UNAVAILABLE)
    }
}

impl Default for Transfers {
    fn default() -> Self {
        Self {
            all: Arc::new(Semaphore::new(TRANSFERS)),
            visitors: Arc::default(),
        }
    }
}

impl Transfers {
    /// A place to send a file to who is at `visitor`; 503 when all are taken, or when that
    /// visitor has as many as one may. A visitor whose address is not known counts only
    /// among all.
    fn take(&self, visitor: Origin) -> Result<Transfer, StatusCode> {
        let slot = Arc::clone(&self.all)
            .try_acquire_owned()
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        let visitor = network(visitor);
        if let Some(visitor) = visitor {
            let mut open = self.visitors.lock();
            let count = open.entry(visitor).or_default();
            if *count >= OF_ONE_VISITOR {
                return Err(StatusCode::SERVICE_UNAVAILABLE);
            }
            *count += 1;
        }
        Ok(Transfer {
            _slot: slot,
            visitor,
            visitors: Arc::clone(&self.visitors),
        })
    }
}
pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/repository", get(old_search))
        .route("/repository/{deposit}", get(page))
        .route(
            "/repository/{deposit}/files/{file}/versions/{seq}",
            get(download),
        )
        .layer(middleware::map_response(
            |mut response: Response| async move {
                response.headers_mut().insert(
                    header::CACHE_CONTROL,
                    header::HeaderValue::from_static("no-store"),
                );
                response
            },
        ))
}

/// `GET /repository?q=&collection=&page=`: the address of the former repository search,
/// sent to the OPAC search in the Repository scope with 308. An invalid collection ID is
/// dropped (docs/specs/repository/deposit.md, stage 5, item 8).
async fn old_search(
    State(state): State<AppState>,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Result<Redirect, StatusCode> {
    if state.modules.repository().is_none() {
        return Err(StatusCode::NOT_FOUND);
    }
    let last = |name: &str| {
        pairs
            .iter()
            .rev()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    };
    let collection = last("collection")
        .and_then(|value| id(value).ok())
        .map(|collection| format!("&f=digital_collection:{collection:032x}"))
        .unwrap_or_default();
    let page = last("page")
        .and_then(|page| page.parse::<usize>().ok())
        .map(|page| format!("&page={page}"))
        .unwrap_or_default();
    let target = format!(
        "/search?escopo={}&q={}{collection}{page}",
        OpacScope::Repository.key(),
        url_encode(last("q").unwrap_or_default())
    );
    Ok(Redirect::permanent(&target))
}

pub(super) fn id(value: &str) -> Result<u128, StatusCode> {
    if value.len() != 32
        || !value
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    {
        return Err(StatusCode::NOT_FOUND);
    }
    u128::from_str_radix(value, 16).map_err(|_| StatusCode::NOT_FOUND)
}
fn status(error: RepositoryError) -> StatusCode {
    match error {
        RepositoryError::Withdrawn => StatusCode::GONE,
        RepositoryError::NotVisible => StatusCode::NOT_FOUND,
        _ => StatusCode::SERVICE_UNAVAILABLE,
    }
}
async fn page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(deposit): Path<String>,
) -> Result<Response, StatusCode> {
    let deposit = DepositId(id(&deposit)?);
    let access = state.modules.repository().ok_or(StatusCode::NOT_FOUND)?;
    let port = Arc::clone(&access.port);
    let page = tokio::task::spawn_blocking(move || port.page(deposit))
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
        .map_err(status)?;
    // The stable address shows the record of its Instance (stage 5, item 10).
    Ok(crate::opac::record_page(state, &headers, page.instance, Some(page)).await)
}

/// The query of a file address: `view=1` asks to show it in the browser (deposit.md, stage
/// 5, item 13).
#[derive(Default, Deserialize)]
struct Shown {
    view: Option<String>,
}

async fn download(
    State(state): State<AppState>,
    Path((deposit, file, seq)): Path<(String, String, String)>,
    Query(shown): Query<Shown>,
    parts: Parts,
) -> Result<Response, StatusCode> {
    let seq = seq
        .parse::<u64>()
        .ok()
        .filter(|n| *n > 0 && n.to_string() == seq)
        .ok_or(StatusCode::NOT_FOUND)?;
    let version = VersionRef {
        deposit: DepositId(id(&deposit)?),
        file: FileId(id(&file)?),
        seq,
    };
    let delivery = if shown.view.as_deref() == Some("1") {
        Delivery::View
    } else {
        Delivery::Attachment
    };
    let access = state.modules.repository().ok_or(StatusCode::NOT_FOUND)?;
    if let Some(range) = delivery::player_range(delivery, parts.headers.get(header::RANGE)) {
        let (port, slots) = (Arc::clone(&access.port), Arc::clone(&access.plays));
        let asked = parts.method.clone();
        let answer = tokio::task::spawn_blocking(move || match port.play(version) {
            Ok(playing) => delivery::play(playing, &slots, &asked, &range)
                .map(Some)
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE),
            // Not a recording, or not there: the download below says which.
            Err(RepositoryError::NotVisible) => Ok(None),
            Err(refused) => Err(status(refused)),
        });
        if let Some(answer) = answer
            .await
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)??
        {
            return Ok(answer);
        }
    }
    let transfer = access.transfers.take(visitor(&parts))?;
    let turn = access.turn().await?;
    let port = Arc::clone(&access.port);
    // Authorization and the SHA-256 check of the whole object come before any range
    // (item 14).
    let download = tokio::task::spawn_blocking(move || {
        let _turn = turn;
        port.download(version)
    })
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
    .map_err(status)?;
    Ok(delivery::respond(
        download,
        transfer,
        &parts.method,
        delivery,
        parts.headers.get(header::RANGE),
    ))
}

pub(crate) fn stream(reader: io::Take<Box<dyn Read + Send>>, permit: impl Send + 'static) -> Body {
    // One blocking read per demand from the socket. Dropping the body releases its slot.
    Body::from_stream(futures_util::stream::try_unfold(
        (reader, permit),
        |(mut reader, permit)| async move {
            if reader.limit() == 0 {
                return Ok(None);
            }
            tokio::task::spawn_blocking(move || {
                let mut bytes = vec![
                    0;
                    usize::try_from(reader.limit().min(256 * 1024))
                        .map_err(io::Error::other)?
                ];
                let count = reader.read(&mut bytes)?;
                if count == 0 {
                    return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
                }
                bytes.truncate(count);
                Ok(Some((bytes, (reader, permit))))
            })
            .await
            .map_err(io::Error::other)?
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt as _;

    #[test]
    fn one_visitor_never_holds_every_transfer() {
        let transfers = Transfers::default();
        let from = |last: u8| Some(IpAddr::from([192, 0, 2, last]));
        let taken = |visitor: Origin| {
            (0..100)
                .map_while(|_| transfers.take(visitor).ok())
                .collect::<Vec<_>>()
        };
        let slow = taken(from(1));
        assert_eq!(slow.len(), OF_ONE_VISITOR);
        assert_eq!(
            transfers.all.available_permits(),
            TRANSFERS - OF_ONE_VISITOR
        );
        let next = transfers.take(from(2)).unwrap();
        // Those without an address share what is left, and then everybody waits.
        let rest = taken(None);
        assert_eq!(rest.len(), TRANSFERS - OF_ONE_VISITOR - 1);
        assert!(transfers.take(from(3)).is_err());
        drop((slow, next, rest));
        assert_eq!(transfers.all.available_permits(), TRANSFERS);
        assert!(transfers.visitors.lock().is_empty());
        assert_eq!(taken(from(1)).len(), OF_ONE_VISITOR);
    }

    #[tokio::test]
    async fn transfer_is_bounded_and_dropping_the_body_releases_its_slot() {
        let slots = Arc::new(Semaphore::new(1));
        let reader: Box<dyn Read + Send> = Box::new(io::repeat(42));
        let mut body = stream(
            reader.take(1024 * 1024),
            Arc::clone(&slots).try_acquire_owned().unwrap(),
        );
        assert_eq!(slots.available_permits(), 0);
        let frame = body.frame().await.unwrap().unwrap().into_data().unwrap();
        assert_eq!(frame.len(), 256 * 1024);
        assert_eq!(slots.available_permits(), 0);
        drop(body);
        assert_eq!(slots.available_permits(), 1);
    }
}
