// SPDX-License-Identifier: GPL-3.0-or-later
//! TCP connections that a stopped search leaves at once
//! (docs/specs/catalog/copy-cataloging.md, item 15a).
//!
//! Shutting a connection down from another thread wakes a read that waits on it on Linux,
//! and not on Windows, where the read goes on until its own time ends. So nothing here
//! waits inside the system: a connection with nothing to read is looked at again a moment
//! later, unless the search stopped meanwhile.

use std::fmt;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use elzevir_app::source_search::Stop;
use ureq::unversioned::resolver::Resolver;
use ureq::unversioned::transport::{
    Buffers, ConnectProxyConnector, ConnectionDetails, Connector, Either, LazyBuffers, NextTimeout,
    RustlsConnector, Transport,
};

/// The first pause between two looks at a connection, which doubles up to [`LAST_PAUSE`].
const FIRST_PAUSE: Duration = Duration::from_millis(1);
/// The longest one: what a stop takes, at most, to be noticed.
const LAST_PAUSE: Duration = Duration::from_millis(20);

/// The time left before `deadline`, or a time-out error once it has passed.
pub(crate) fn remaining(deadline: Instant) -> io::Result<Duration> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        Err(io::ErrorKind::TimedOut.into())
    } else {
        Ok(left)
    }
}

/// A connection of one search, which ends with it.
pub(crate) struct Connection {
    stream: TcpStream,
    stop: Stop,
}

impl Connection {
    /// Connects to the first of `addresses` that answers before `deadline`. A stop does not
    /// interrupt this step, which has a short time of its own.
    pub(crate) fn open(
        addresses: &[SocketAddr],
        deadline: Instant,
        stop: &Stop,
    ) -> io::Result<Self> {
        let mut last = io::Error::from(io::ErrorKind::NotFound);
        for address in addresses {
            match TcpStream::connect_timeout(address, remaining(deadline)?) {
                Ok(stream) => {
                    stream.set_nodelay(true)?;
                    stream.set_nonblocking(true)?;
                    let stop = stop.clone();
                    return Ok(Self { stream, stop });
                }
                Err(error) => last = error,
            }
        }
        Err(last)
    }

    /// Reads what there is, waiting for it until `deadline`, if there is one.
    pub(crate) fn read(&self, buffer: &mut [u8], deadline: Option<Instant>) -> io::Result<usize> {
        self.retried(deadline, |mut stream| stream.read(buffer))
    }

    /// Writes what the system takes of `bytes`, waiting until `deadline`, if there is one.
    pub(crate) fn write(&self, bytes: &[u8], deadline: Option<Instant>) -> io::Result<usize> {
        self.retried(deadline, |mut stream| stream.write(bytes))
    }

    /// Whether it is open and quiet, as one between two requests is.
    fn is_quiet(&self) -> bool {
        let read = (&self.stream).read(&mut [0]);
        !self.stop.is_stopped()
            && read.is_err_and(|error| error.kind() == io::ErrorKind::WouldBlock)
    }

    /// What `attempt` gives once it no longer has to wait.
    fn retried(
        &self,
        deadline: Option<Instant>,
        mut attempt: impl FnMut(&TcpStream) -> io::Result<usize>,
    ) -> io::Result<usize> {
        let mut pause = FIRST_PAUSE;
        loop {
            if self.stop.is_stopped() {
                return Err(io::ErrorKind::ConnectionAborted.into());
            }
            let left = deadline.map(remaining).transpose()?;
            match attempt(&self.stream) {
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                done => return done,
            }
            std::thread::sleep(left.map_or(pause, |left| pause.min(left)));
            pause = pause.saturating_mul(2).min(LAST_PAUSE);
        }
    }
}

/// An agent like `agent` whose connections end when `stop` does, and whose names `resolver`
/// looks up. Proxies and certificates follow the same configuration.
pub(crate) fn agent_until(
    stop: &Stop,
    agent: &ureq::Agent,
    resolver: impl Resolver,
) -> ureq::Agent {
    let connector =
        ().chain(ConnectProxyConnector::default())
            .chain(HttpConnector { stop: stop.clone() })
            .chain(RustlsConnector::default());
    ureq::Agent::with_parts(agent.config().clone(), connector, resolver)
}

/// Opens the connections of an agent, in the place of the one of `ureq`.
struct HttpConnector {
    stop: Stop,
}

impl fmt::Debug for HttpConnector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpConnector").finish_non_exhaustive()
    }
}

impl<In: Transport> Connector<In> for HttpConnector {
    type Out = Either<In, HttpConnection>;

    fn connect(
        &self,
        details: &ConnectionDetails<'_>,
        chained: Option<In>,
    ) -> Result<Option<Self::Out>, ureq::Error> {
        // A proxy opened it already.
        if let Some(open) = chained {
            return Ok(Some(Either::A(open)));
        }
        let time = Time::of(details.timeout);
        let deadline = time
            .deadline
            .or_else(|| Instant::now().checked_add(elzevir_sources::MAX_TIMEOUT));
        let deadline = deadline.unwrap_or_else(Instant::now);
        let connection =
            Connection::open(&details.addrs, deadline, &self.stop).map_err(|e| time.error(e))?;
        let config = details.config;
        Ok(Some(Either::B(HttpConnection {
            connection,
            buffers: LazyBuffers::new(config.input_buffer_size(), config.output_buffer_size()),
        })))
    }
}

/// A connection as `ureq` uses it.
struct HttpConnection {
    connection: Connection,
    buffers: LazyBuffers,
}

impl fmt::Debug for HttpConnection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpConnection").finish_non_exhaustive()
    }
}

impl Transport for HttpConnection {
    fn buffers(&mut self) -> &mut dyn Buffers {
        &mut self.buffers
    }

    fn transmit_output(&mut self, amount: usize, timeout: NextTimeout) -> Result<(), ureq::Error> {
        let time = Time::of(timeout.for_write());
        let mut left = self.buffers.output().get(..amount).unwrap_or_default();
        while !left.is_empty() {
            let sent = self.connection.write(left, time.deadline);
            match sent.map_err(|error| time.error(error))? {
                0 => return Err(io::Error::from(io::ErrorKind::WriteZero).into()),
                sent => left = left.get(sent..).unwrap_or_default(),
            }
        }
        Ok(())
    }

    fn await_input(&mut self, timeout: NextTimeout) -> Result<bool, ureq::Error> {
        let time = Time::of(timeout.for_read());
        let read = self
            .connection
            .read(self.buffers.input_append_buf(), time.deadline);
        let read = read.map_err(|error| time.error(error))?;
        self.buffers.input_appended(read);
        Ok(read > 0)
    }

    fn is_open(&mut self) -> bool {
        self.connection.is_quiet()
    }
}

/// When a step of a request ends, and which limit ends it.
struct Time {
    deadline: Option<Instant>,
    reason: ureq::Timeout,
}

impl Time {
    fn of(timeout: NextTimeout) -> Self {
        Self {
            // A limit too far away to be told is none.
            deadline: Instant::now().checked_add(*timeout.after),
            reason: timeout.reason,
        }
    }

    fn error(&self, error: io::Error) -> ureq::Error {
        if error.kind() == io::ErrorKind::TimedOut {
            ureq::Error::Timeout(self.reason)
        } else {
            error.into()
        }
    }
}
