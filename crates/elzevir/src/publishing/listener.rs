// SPDX-License-Identifier: GPL-3.0-or-later
//! The listener open to strangers: its own limits, then the same application.

use super::settings::Via;
use std::{
    collections::HashMap,
    future::Future as _,
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    pin::Pin,
    sync::{Arc, Mutex, PoisonError},
    task::{Context, Poll},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::{TcpListener, TcpStream},
    sync::{OwnedSemaphorePermit, Semaphore, mpsc},
    task::JoinSet,
    time::{Instant, Sleep},
};
use tokio_rustls::{TlsAcceptor, server::TlsStream};

/// Limits of the listener (docs/specs/operations/publishing.md, §1, item 8).
#[derive(Clone, Copy)]
pub(crate) struct Limits {
    pub(crate) connections: usize,
    pub(crate) per_address: usize,
    pub(crate) handshake: Duration,
    pub(crate) silence: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            connections: 512,
            per_address: 128,
            handshake: Duration::from_secs(10),
            silence: Duration::from_mins(3),
        }
    }
}

/// Opens `port` on every address of this computer, IPv6 included when there is one; for a
/// tunnel, only for programs of this computer.
pub(super) async fn open(port: u16, via: Via) -> io::Result<Vec<TcpListener>> {
    if via == Via::Tunnel {
        return Ok(vec![TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?]);
    }
    let six = TcpListener::bind((Ipv6Addr::UNSPECIFIED, port)).await;
    let four = TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).await;
    match (six, four) {
        (Ok(six), Ok(four)) => Ok(vec![six, four]),
        // Outside Windows an IPv6 listener usually receives the IPv4 visits as well.
        (Ok(six), Err(error)) if !cfg!(windows) && error.kind() == io::ErrorKind::AddrInUse => {
            Ok(vec![six])
        }
        (Err(error), _) if error.kind() == io::ErrorKind::AddrInUse => Err(error),
        (Err(_), Ok(four)) => Ok(vec![four]),
        (_, Err(error)) => Err(error),
    }
}

/// Who counts as one address: a home or a school has a whole `/64` in IPv6.
pub(crate) fn origin(address: IpAddr) -> IpAddr {
    match address.to_canonical() {
        IpAddr::V6(address) => {
            let [a, b, c, d, ..] = address.segments();
            IpAddr::V6(Ipv6Addr::new(a, b, c, d, 0, 0, 0, 0))
        }
        address @ IpAddr::V4(_) => address,
    }
}

/// How many connections each address has open.
pub(crate) type Counts = Arc<Mutex<HashMap<IpAddr, usize>>>;

/// One place taken by a connection, given back when it closes.
pub(crate) struct Place {
    counts: Counts,
    origin: IpAddr,
    _permit: OwnedSemaphorePermit,
}

impl Place {
    /// A place for `origin`, unless it already has `limit` of them.
    pub(crate) fn take(
        counts: &Counts,
        origin: IpAddr,
        limit: usize,
        permit: OwnedSemaphorePermit,
    ) -> Option<Self> {
        let mut open = counts.lock().unwrap_or_else(PoisonError::into_inner);
        let count = open.entry(origin).or_insert(0);
        if *count >= limit {
            return None;
        }
        *count += 1;
        drop(open);
        Some(Self {
            counts: Arc::clone(counts),
            origin,
            _permit: permit,
        })
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut open = self.counts.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(count) = open.get_mut(&self.origin) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                open.remove(&self.origin);
            }
        }
    }
}

/// A connection that closes after a while without traffic.
pub(crate) struct Connection<S> {
    stream: S,
    silence: Duration,
    deadline: Pin<Box<Sleep>>,
    _place: Place,
}

impl<S> Connection<S> {
    /// `first` is how long the first step may take, and `silence` each one after it.
    pub(crate) fn new(stream: S, first: Duration, silence: Duration, place: Place) -> Self {
        Self {
            stream,
            silence,
            deadline: Box::pin(tokio::time::sleep(first)),
            _place: place,
        }
    }

    /// A finished step puts the deadline off; an unfinished one is where it applies.
    fn watch<T>(
        &mut self,
        step: Poll<io::Result<T>>,
        context: &mut Context<'_>,
    ) -> Poll<io::Result<T>> {
        if step.is_ready() {
            let next = Instant::now() + self.silence;
            self.deadline.as_mut().reset(next);
            return step;
        }
        match self.deadline.as_mut().poll(context) {
            Poll::Ready(()) => Poll::Ready(Err(io::ErrorKind::TimedOut.into())),
            Poll::Pending => Poll::Pending,
        }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Connection<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let step = Pin::new(&mut self.stream).poll_read(context, buffer);
        self.watch(step, context)
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Connection<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        let step = Pin::new(&mut self.stream).poll_write(context, bytes);
        self.watch(step, context)
    }

    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(context)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        let step = Pin::new(&mut self.stream).poll_shutdown(context);
        self.watch(step, context)
    }
}

type Encrypted = Connection<TlsStream<TcpStream>>;

/// Encrypted connections, ready for the application.
pub(crate) struct Incoming {
    ready: mpsc::Receiver<(Encrypted, SocketAddr)>,
    local: SocketAddr,
    // Dropping the set ends the accept loops and the handshakes in progress.
    _tasks: JoinSet<()>,
}

impl Incoming {
    pub(crate) fn new(
        listeners: Vec<TcpListener>,
        config: &Arc<rustls::ServerConfig>,
        limits: Limits,
    ) -> io::Result<Self> {
        let local = listeners
            .first()
            .ok_or(io::ErrorKind::AddrNotAvailable)?
            .local_addr()?;
        let (sender, ready) = mpsc::channel(32);
        let room = Arc::new(Semaphore::new(limits.connections));
        let counts = Counts::default();
        let mut tasks = JoinSet::new();
        for listener in listeners {
            tasks.spawn(accept(
                listener,
                TlsAcceptor::from(Arc::clone(config)),
                limits,
                (Arc::clone(&room), Arc::clone(&counts)),
                sender.clone(),
            ));
        }
        Ok(Self {
            ready,
            local,
            _tasks: tasks,
        })
    }
}

async fn accept(
    listener: TcpListener,
    acceptor: TlsAcceptor,
    limits: Limits,
    (room, counts): (Arc<Semaphore>, Counts),
    sender: mpsc::Sender<(Encrypted, SocketAddr)>,
) {
    let mut handshakes = JoinSet::new();
    loop {
        // With no room left, new visits wait in the system's own queue.
        let Ok(permit) = Arc::clone(&room).acquire_owned().await else {
            return;
        };
        let (stream, peer) = loop {
            tokio::select! {
                accepted = listener.accept() => match accepted {
                    Ok(accepted) => break accepted,
                    // The visit gave up, or this process has no descriptor left for it.
                    Err(_) => tokio::time::sleep(Duration::from_millis(200)).await,
                },
                Some(_) = handshakes.join_next(), if !handshakes.is_empty() => {}
            }
        };
        let peer = SocketAddr::new(peer.ip().to_canonical(), peer.port());
        let Some(place) = Place::take(&counts, origin(peer.ip()), limits.per_address, permit)
        else {
            continue;
        };
        let acceptor = acceptor.clone();
        let sender = sender.clone();
        handshakes.spawn(async move {
            let handshake = tokio::time::timeout(limits.handshake, acceptor.accept(stream));
            let Ok(Ok(stream)) = handshake.await else {
                return;
            };
            if stream.get_ref().1.alpn_protocol() == Some(b"acme-tls/1") {
                // The authority only needed the certificate.
                return;
            }
            let connection = Connection::new(stream, limits.silence, limits.silence, place);
            // The application stopped listening when this fails.
            drop(sender.send((connection, peer)).await);
        });
    }
}

impl axum::serve::Listener for Incoming {
    type Io = Encrypted;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        match self.ready.recv().await {
            Some(connection) => connection,
            None => std::future::pending().await,
        }
    }

    fn local_addr(&self) -> io::Result<Self::Addr> {
        Ok(self.local)
    }
}

/// The real address of the visitor, as the other listeners provide it.
#[derive(Clone, Copy)]
pub(crate) struct Peer(pub(crate) SocketAddr);

impl axum::extract::connect_info::Connected<axum::serve::IncomingStream<'_, Incoming>> for Peer {
    fn connect_info(stream: axum::serve::IncomingStream<'_, Incoming>) -> Self {
        Self(*stream.remote_addr())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_home_with_ipv6_counts_as_one_address_and_mapped_ipv4_as_ipv4() {
        let first: IpAddr = "2001:db8:1:2:aaaa::1".parse().unwrap();
        let second: IpAddr = "2001:db8:1:2:bbbb::9".parse().unwrap();
        let other: IpAddr = "2001:db8:1:3::1".parse().unwrap();
        assert_eq!(origin(first), origin(second));
        assert_ne!(origin(first), origin(other));
        let mapped: IpAddr = "::ffff:192.0.2.7".parse().unwrap();
        assert_eq!(origin(mapped), "192.0.2.7".parse::<IpAddr>().unwrap());
    }

    #[tokio::test]
    async fn one_address_cannot_take_every_place_and_gives_them_back() {
        let room = Arc::new(Semaphore::new(8));
        let counts = Counts::default();
        let address: IpAddr = "192.0.2.7".parse().unwrap();
        let permit = || Arc::clone(&room).try_acquire_owned().unwrap();
        let first = Place::take(&counts, address, 2, permit()).unwrap();
        let _second = Place::take(&counts, address, 2, permit()).unwrap();
        assert!(Place::take(&counts, address, 2, permit()).is_none());
        assert!(Place::take(&counts, "192.0.2.8".parse().unwrap(), 2, permit()).is_some());
        drop(first);
        assert!(Place::take(&counts, address, 2, permit()).is_some());
        assert_eq!(room.available_permits(), 7);
    }
}
