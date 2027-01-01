// SPDX-License-Identifier: GPL-3.0-or-later
//! The addresses of this computer and of the local network, with the limits of the public one
//! (docs/specs/operations/http-isolation.md, "Limits of the local addresses").

use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::{ConnectInfo, Request};
use axum::middleware::Next;
use axum::response::Response;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;

use crate::publishing::listener::{Connection, Counts, Place, origin};

#[derive(Clone, Copy)]
struct Limits {
    /// How many connections the other computers have together, and how many this one has. The
    /// desk of this computer opens even when the others took everything they may.
    connections: usize,
    /// How many each of the other computers has. This one is not counted, because a proxy or
    /// a tunnel in it brings everyone.
    per_address: usize,
    /// How long a connection may say nothing at first.
    first: Duration,
    /// And later. It is longer than in the public address, because a large file is read here.
    silence: Duration,
}

const LIMITS: Limits = Limits {
    connections: 512,
    per_address: 128,
    first: Duration::from_mins(1),
    silence: Duration::from_mins(10),
};

/// A local listener that never keeps more connections than its limits.
struct Local {
    listener: TcpListener,
    limits: Limits,
    others: Arc<Semaphore>,
    own: Arc<Semaphore>,
    counts: Counts,
}

impl Local {
    fn new(listener: TcpListener, limits: Limits) -> Self {
        Self {
            listener,
            limits,
            others: Arc::new(Semaphore::new(limits.connections)),
            own: Arc::new(Semaphore::new(limits.connections)),
            counts: Counts::default(),
        }
    }

    fn place(&self, peer: SocketAddr) -> Option<Place> {
        let origin = origin(peer.ip());
        let (room, limit) = if origin.is_loopback() {
            (&self.own, usize::MAX)
        } else {
            (&self.others, self.limits.per_address)
        };
        let permit = Arc::clone(room).try_acquire_owned().ok()?;
        Place::take(&self.counts, origin, limit, permit)
    }
}

impl axum::serve::Listener for Local {
    type Io = Connection<TcpStream>;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            match self.listener.accept().await {
                // With no place for it, the connection closes here.
                Ok((stream, peer)) => {
                    if let Some(place) = self.place(peer) {
                        let Limits { first, silence, .. } = self.limits;
                        return (Connection::new(stream, first, silence, place), peer);
                    }
                }
                // The visit gave up, or this process has no descriptor left for it.
                Err(_) => tokio::time::sleep(Duration::from_millis(200)).await,
            }
        }
    }

    fn local_addr(&self) -> io::Result<Self::Addr> {
        self.listener.local_addr()
    }
}

/// The address of the visitor, which the application asks for as `ConnectInfo<SocketAddr>`.
#[derive(Clone, Copy)]
struct Peer(SocketAddr);

impl axum::extract::connect_info::Connected<axum::serve::IncomingStream<'_, Local>> for Peer {
    fn connect_info(stream: axum::serve::IncomingStream<'_, Local>) -> Self {
        Self(*stream.remote_addr())
    }
}

async fn name_the_visitor(
    ConnectInfo(Peer(address)): ConnectInfo<Peer>,
    mut request: Request,
    next: Next,
) -> Response {
    request.extensions_mut().insert(ConnectInfo(address));
    next.run(request).await
}

/// Serves `app` on `listener` until `stop` ends.
pub(crate) async fn serve(
    listener: TcpListener,
    app: Router,
    stop: impl Future<Output = ()> + Send + 'static,
) -> io::Result<()> {
    serve_within(listener, app, stop, LIMITS).await
}

async fn serve_within(
    listener: TcpListener,
    app: Router,
    stop: impl Future<Output = ()> + Send + 'static,
    limits: Limits,
) -> io::Result<()> {
    let app = app.layer(axum::middleware::from_fn(name_the_visitor));
    axum::serve(
        Local::new(listener, limits),
        app.into_make_service_with_connect_info::<Peer>(),
    )
    .with_graceful_shutdown(stop)
    .await
}

/// Lets the process keep the connections of every address open at once, besides its files.
/// A system that gives fewer is no reason not to start.
#[cfg(unix)]
pub(crate) fn make_room() {
    use rustix::process::{Resource, getrlimit, setrlimit};
    const ENOUGH: u64 = 4096;
    let mut limit = getrlimit(Resource::Nofile);
    let most = limit.maximum.map_or(ENOUGH, |most| most.min(ENOUGH));
    if limit.current.is_some_and(|current| current < most) {
        limit.current = Some(most);
        // The listener also works with the limit as it was.
        if setrlimit(Resource::Nofile, limit).is_err() {
            tracing::warn!(target: "elzevir::ops", event = "listener.few_descriptors");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{ErrorKind, Read as _, Write as _};
    use std::net::TcpStream as Visit;

    use super::*;

    const SMALL: Limits = Limits {
        connections: 4,
        per_address: 2,
        first: Duration::from_millis(400),
        silence: Duration::from_millis(400),
    };

    #[tokio::test]
    async fn one_computer_cannot_take_every_place_nor_that_of_the_desk() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let local = Local::new(listener, SMALL);
        let from = |address: &str| local.place(SocketAddr::new(address.parse().unwrap(), 9));
        let first = from("192.0.2.7").unwrap();
        let _second = from("192.0.2.7").unwrap();
        assert!(from("192.0.2.7").is_none());
        let _others = [from("192.0.2.8").unwrap(), from("192.0.2.9").unwrap()];
        assert!(from("192.0.2.10").is_none(), "the others took all they may");
        let _desk: Vec<_> = (0..4).map(|_| from("127.0.0.1").unwrap()).collect();
        assert!(from("::ffff:127.0.0.1").is_none());
        drop(first);
        assert!(from("192.0.2.10").is_some(), "a place comes back");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn silent_connections_are_cut_and_whoever_comes_next_is_answered() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let app = Router::new().route(
            "/",
            axum::routing::get(|ConnectInfo(peer): ConnectInfo<SocketAddr>| async move {
                peer.ip().to_string()
            }),
        );
        let server = tokio::spawn(serve_within(listener, app, std::future::pending(), SMALL));
        tokio::task::spawn_blocking(move || {
            let visit = || {
                let visit = Visit::connect(address).unwrap();
                visit
                    .set_read_timeout(Some(Duration::from_secs(10)))
                    .unwrap();
                visit
            };
            let ask = |visit: &mut Visit| {
                let request = b"GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n";
                let mut answer = String::new();
                let asked = visit.write_all(request);
                asked.and_then(|()| visit.read_to_string(&mut answer))?;
                Ok::<_, io::Error>(answer)
            };
            let mut silent: Vec<_> = (0..4).map(|_| visit()).collect();
            // One of them says half of a request.
            silent[0].write_all(b"GET / HTTP/1.1\r\nHost:").unwrap();
            for visit in &mut silent {
                let mut rest = Vec::new();
                match visit.read_to_end(&mut rest) {
                    Ok(_) => {}
                    Err(error) => assert_eq!(error.kind(), ErrorKind::ConnectionReset),
                }
            }
            let answer = ask(&mut visit()).unwrap();
            assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
            assert!(answer.ends_with("127.0.0.1"), "{answer}");
        })
        .await
        .unwrap();
        server.abort();
    }
}
