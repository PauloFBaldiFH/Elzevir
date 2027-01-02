// SPDX-License-Identifier: GPL-3.0-or-later
//! The SIP2 listener of `elzevir serve` (docs/specs/circulation/sip2.md, items 16 and 17):
//! `[sip2]` in `elzevir.toml`, one thread per terminal connection, at most
//! [`MAX_CONNECTIONS`] at a time.

use std::collections::VecDeque;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use elzevir_app::card_tries::Attempts;
use elzevir_app::sign_in_guard::SignInGuard;
use elzevir_app::sip_terminals::{
    Encoding, FileEntered, FiledTerminal, LeftOut, SipTerminals, TerminalCommand, TerminalOutput,
    TerminalWays, Terminator, is_payment_type,
};
use elzevir_app::terminal_board::TerminalBoard;
use elzevir_sip2::{Desk, SipEvent, serve_telling};
use elzevir_store::ElzevirStore;
use jiff::tz::TimeZone;
use rustls::{ServerConnection, StreamOwned};
use serde::Deserialize;

use crate::logging;
use crate::sip2_tls::{Certificate, Files};

/// Most terminal connections at a time; the next one is closed (spec, item 17).
pub(crate) const MAX_CONNECTIONS: usize = 64;
/// How many more there may be while those shown out end (item 17).
const LEAVING: usize = 16;
/// Inactivity that closes a connection when the configuration sets none (Koha:
/// `client_timeout`).
const DEFAULT_TIMEOUT: Duration = Duration::from_mins(5);
/// How often a waiting connection or the listener looks at the stop flag.
const POLL: Duration = Duration::from_millis(250);

/// `[sip2]` as written.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Sip2Section {
    listen: String,
    timeout_seconds: Option<u64>,
    currency: Option<String>,
    certificate: Option<String>,
    key: Option<String>,
    #[serde(default)]
    terminals: Vec<TerminalSection>,
}

/// One `[[sip2.terminals]]`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TerminalSection {
    login: String,
    unit: String,
    terminator: Option<String>,
    encoding: Option<String>,
    overpayment: Option<bool>,
    writeoff_type: Option<String>,
}

/// `[sip2]`, checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Sip2Settings {
    pub(crate) listen: SocketAddr,
    pub(crate) timeout: Duration,
    pub(crate) currency: Option<String>,
    /// The certificate and its key, when the connections are secure (spec, item 43).
    pub(crate) secure: Option<Files>,
    /// The terminals the file still names, which enter the register once (spec, item 36).
    pub(crate) terminals: Vec<FiledTerminal>,
}

impl Sip2Section {
    /// The settings, with the files they name in `data_dir`, or what is wrong with them.
    pub(crate) fn settings(&self, data_dir: &Path) -> Result<Sip2Settings, String> {
        let listen = self
            .listen
            .parse::<SocketAddr>()
            .map_err(|e| format!("listen: {e}"))?;
        let timeout = match self.timeout_seconds {
            None => DEFAULT_TIMEOUT,
            Some(0) => return Err("timeout_seconds must be more than zero".to_owned()),
            Some(seconds) => Duration::from_secs(seconds),
        };
        if let Some(currency) = &self.currency
            && (currency.is_empty() || currency.chars().count() > 3)
        {
            return Err("currency has one to three letters".to_owned());
        }
        let secure = match (&self.certificate, &self.key) {
            (None, None) => None,
            (Some(certificate), Some(key)) => Some(Files {
                certificate: data_dir.join(certificate),
                key: data_dir.join(key),
            }),
            _ => return Err("certificate and key go together".to_owned()),
        };
        let mut terminals: Vec<FiledTerminal> = Vec::with_capacity(self.terminals.len());
        for (index, terminal) in self.terminals.iter().enumerate() {
            let terminal = terminal
                .filed()
                .map_err(|error| format!("terminals[{index}]: {error}"))?;
            if terminals.iter().any(|seen| seen.login == terminal.login) {
                return Err(format!("terminals[{index}]: login is repeated"));
            }
            terminals.push(terminal);
        }
        Ok(Sip2Settings {
            listen,
            timeout,
            currency: self.currency.clone(),
            secure,
            terminals,
        })
    }
}

impl TerminalSection {
    /// The terminal the section names, or what is wrong with it.
    fn filed(&self) -> Result<FiledTerminal, String> {
        let known = TerminalWays::default();
        let terminator = match self.terminator.as_deref() {
            None => known.terminator,
            Some(name) => Terminator::from_name(name)
                .ok_or_else(|| format!("terminator {name:?} is cr or crlf"))?,
        };
        // Koha writes Latin-1 when the account sets no `encoding` (spec, item 16a).
        let encoding = match self.encoding.as_deref() {
            None => known.encoding,
            Some(name) => Encoding::from_name(name)
                .ok_or_else(|| format!("encoding {name:?} is latin-1 or utf-8"))?,
        };
        if self.login.trim().is_empty() || self.unit.trim().is_empty() {
            return Err("login and unit are required".to_owned());
        }
        if let Some(code) = &self.writeoff_type
            && !is_payment_type(code)
        {
            return Err(format!("writeoff_type {code:?} has two digits"));
        }
        Ok(FiledTerminal {
            login: self.login.clone(),
            branch: self.unit.trim().to_owned(),
            ways: TerminalWays {
                terminator,
                encoding,
                keeps_excess: self.overpayment.unwrap_or(known.keeps_excess),
                writeoff_type: self.writeoff_type.clone(),
            },
        })
    }
}

/// Brings the terminals of the file into the register, once, and says what came of them.
fn enter(terminals: &[FiledTerminal], store: &dyn SipTerminals) -> Result<(), String> {
    if terminals.is_empty() {
        return Ok(());
    }
    let command = TerminalCommand::EnterFromFile(terminals.to_vec());
    let done = store
        .change_terminals(None, command)
        .map_err(|error| format!("sip2: the terminals of the file: {error}"))?;
    if let TerminalOutput::Entered(Some(entered)) = done {
        println!("{}", summary(&entered));
    }
    Ok(())
}

/// What came of the terminals of the file, for who starts the server.
fn summary(entered: &FileEntered) -> String {
    let mut lines = vec![format!(
        "SIP2: {} terminals of elzevir.toml are in the register now; the file is not read for \
         them again",
        entered.entered.len()
    )];
    for (login, why) in &entered.left_out {
        let why = match why {
            LeftOut::UnknownAccount => "no staff account has this login",
            LeftOut::AccountTaken => "its account is of another terminal",
            LeftOut::UnknownBranch => "no branch has the name in its unit",
            LeftOut::Refused => "it cannot be kept as it is written",
        };
        lines.push(format!("SIP2: terminal {login} was left out: {why}"));
    }
    lines.join("\n")
}

/// A running listener; [`Listener::stop`] ends it and its connections.
pub(crate) struct Listener {
    stop: Arc<AtomicBool>,
    active: Arc<AtomicUsize>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Listener {
    /// Stops accepting, closes the connections and waits for them, so that the store
    /// they hold can shut down.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            // A panicking listener thread has nothing left to clean up.
            let _joined = thread.join().is_ok();
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        while self.active.load(Ordering::SeqCst) > 0 && Instant::now() < deadline {
            std::thread::sleep(POLL);
        }
    }
}

/// What the terminals share with the screens: what each is doing, and the refused passwords,
/// theirs and the patrons'.
pub(crate) type Shared = (Arc<TerminalBoard>, Arc<SignInGuard>, Arc<Attempts>);

/// Opens the listener when `[sip2]` is set, and says where.
pub(crate) fn open(
    settings: Option<(&Sip2Settings, &Shared)>,
    store: &Arc<ElzevirStore>,
    time_zone: &TimeZone,
    instance: &str,
) -> Result<Option<Listener>, String> {
    let Some(settings) = settings else {
        return Ok(None);
    };
    let (listener, address) = start(settings, store, time_zone.clone(), instance)?;
    println!("SIP2 on {address}");
    if settings.0.secure.is_some() {
        println!("SIP2: the connections are secure (TLS)");
    }
    Ok(Some(listener))
}

/// Opens the listener of `settings` on `store`; what the terminals do goes to `board`, and
/// the refused passwords to `sign_ins` and, those of patrons, to `attempts`.
pub(crate) fn start(
    (settings, (board, sign_ins, attempts)): (&Sip2Settings, &Shared),
    store: &Arc<ElzevirStore>,
    time_zone: TimeZone,
    instance: &str,
) -> Result<(Listener, SocketAddr), String> {
    let certificate = settings
        .secure
        .clone()
        .map(|files| Certificate::open(files).map_err(|e| format!("sip2: {e}")))
        .transpose()?
        .map(Arc::new);
    if let Some(certificate) = &certificate {
        board.secured(certificate.until());
    }
    enter(&settings.terminals, store.as_ref())?;
    let doors = Doors {
        certificate,
        instance: instance.to_owned(),
        timeout: settings.timeout,
    };
    let instance = instance.to_owned();
    let desk = Desk {
        staff: Arc::clone(store) as _,
        patrons: Arc::clone(store) as _,
        messages: Arc::clone(store) as _,
        accounts: Arc::clone(store) as _,
        loans: Arc::clone(store) as _,
        self_check: Arc::clone(store) as _,
        policy: Arc::clone(store) as _,
        currency: settings.currency.clone(),
        terminals: Arc::clone(store) as _,
        sign_ins: Arc::clone(sign_ins),
        attempts: Arc::clone(attempts),
        clock: Arc::new(move || jiff::Timestamp::now().to_zoned(time_zone.clone())),
        board: Arc::clone(board),
        log: Arc::new(move |event: SipEvent| {
            logging::sip2_message(
                &instance,
                event.terminal.as_deref().unwrap_or_default(),
                &event.message,
                event.outcome.as_str(),
            );
        }),
    };
    let listener = TcpListener::bind(settings.listen)
        .map_err(|e| format!("sip2: cannot listen on {}: {e}", settings.listen))?;
    let address = listener.local_addr().map_err(|e| e.to_string())?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let stop = Arc::new(AtomicBool::new(false));
    let active = Arc::new(AtomicUsize::new(0));
    let thread = {
        let (stop, active) = (Arc::clone(&stop), Arc::clone(&active));
        std::thread::Builder::new()
            .name("sip2".to_owned())
            .spawn(move || accept(&listener, &desk, &stop, &active, &doors))
            .map_err(|e| e.to_string())?
    };
    Ok((
        Listener {
            stop,
            active,
            thread: Some(thread),
        },
        address,
    ))
}

/// How a machine is let in.
#[derive(Clone)]
struct Doors {
    /// The certificate, when the connections are secure.
    certificate: Option<Arc<Certificate>>,
    instance: String,
    timeout: Duration,
}

/// The connections whose machine has not signed in yet, the oldest first.
#[derive(Clone, Default)]
struct Waiting(Arc<Mutex<VecDeque<(u64, TcpStream)>>>);

impl Waiting {
    /// Keeps the connection `number`, until its machine signs in or it ends.
    fn enter(&self, number: u64, stream: &TcpStream) {
        // One that cannot be kept is served all the same, and not shown out.
        if let (Ok(mut waiting), Ok(stream)) = (self.0.lock(), stream.try_clone()) {
            waiting.push_back((number, stream));
        }
    }

    fn leave(&self, number: u64) {
        if let Ok(mut waiting) = self.0.lock() {
            waiting.retain(|(kept, _)| *kept != number);
        }
    }

    /// Closes the oldest, so that a machine that arrives has its place; whether there was one.
    fn show_out(&self) -> bool {
        let oldest = self.0.lock().ok().and_then(|mut all| all.pop_front());
        oldest.is_some_and(|(_, stream)| stream.shutdown(Shutdown::Both).is_ok())
    }
}

fn accept(
    listener: &TcpListener,
    desk: &Desk,
    stop: &Arc<AtomicBool>,
    active: &Arc<AtomicUsize>,
    doors: &Doors,
) {
    let waiting = Waiting::default();
    let mut number = 0;
    while !stop.load(Ordering::SeqCst) {
        let (stream, peer) = match listener.accept() {
            Ok(accepted) => accepted,
            Err(error) if error.kind() == ErrorKind::WouldBlock => {
                std::thread::sleep(POLL);
                continue;
            }
            Err(_) => {
                std::thread::sleep(POLL);
                continue;
            }
        };
        let now = active.load(Ordering::SeqCst);
        if now >= MAX_CONNECTIONS + LEAVING || (now >= MAX_CONNECTIONS && !waiting.show_out()) {
            // Dropping the stream closes it without a response (spec, item 17).
            drop(stream);
            continue;
        }
        active.fetch_add(1, Ordering::SeqCst);
        let (desk, stop, active) = (desk.clone(), Arc::clone(stop), Arc::clone(active));
        let doors = doors.clone();
        number += 1;
        waiting.enter(number, &stream);
        let waiting_here = waiting.clone();
        let spawned = std::thread::Builder::new()
            .name("sip2-terminal".to_owned())
            .spawn({
                let active = Arc::clone(&active);
                move || {
                    if let Ok(mut connection) = Connection::new(stream, stop, doors, &desk.board) {
                        // A write that fails means the terminal is gone.
                        let from = Some(peer.ip().to_canonical());
                        let signed_in = || waiting_here.leave(number);
                        let _closed =
                            serve_telling(&mut connection, from, &desk, signed_in).is_ok();
                    }
                    waiting_here.leave(number);
                    active.fetch_sub(1, Ordering::SeqCst);
                }
            });
        if spawned.is_err() {
            waiting.leave(number);
            active.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// A terminal's connection: reads wake up often to see the stop flag, and give up
/// after the inactivity timeout.
struct Connection {
    stream: Line,
    stop: Arc<AtomicBool>,
    doors: Doors,
}

/// What the bytes go through.
enum Line {
    Plain(TcpStream),
    Secure(Box<StreamOwned<ServerConnection, TcpStream>>),
}

impl Connection {
    fn new(
        stream: TcpStream,
        stop: Arc<AtomicBool>,
        doors: Doors,
        board: &TerminalBoard,
    ) -> io::Result<Self> {
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(POLL))?;
        stream.set_write_timeout(Some(doors.timeout))?;
        let stream = match &doors.certificate {
            None => Line::Plain(stream),
            // The two sides agree on the keys while the first message is read.
            Some(certificate) => {
                let secure = certificate.accept().map_err(io::Error::other)?;
                board.secured(certificate.until());
                Line::Secure(Box::new(StreamOwned::new(secure, stream)))
            }
        };
        Ok(Self {
            stream,
            stop,
            doors,
        })
    }
}

impl Read for Connection {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let deadline = Instant::now() + self.doors.timeout;
        loop {
            if self.stop.load(Ordering::SeqCst) || Instant::now() >= deadline {
                return Err(io::Error::from(ErrorKind::TimedOut));
            }
            let read = match &mut self.stream {
                Line::Plain(stream) => stream.read(buffer),
                Line::Secure(stream) => stream.read(buffer),
            };
            match read {
                Err(error)
                    if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                Err(error) if error.kind() == ErrorKind::InvalidData => {
                    // A machine that does not speak TLS, or refused the certificate.
                    logging::sip2_not_secure(&self.doors.instance, &error);
                    return Err(error);
                }
                other => return other,
            }
        }
    }
}

impl Write for Connection {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        match &mut self.stream {
            Line::Plain(stream) => stream.write(bytes),
            Line::Secure(stream) => stream.write(bytes),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match &mut self.stream {
            Line::Plain(stream) => stream.flush(),
            Line::Secure(stream) => stream.flush(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(text: &str) -> Result<Sip2Settings, String> {
        toml::from_str::<Sip2Section>(text)
            .map_err(|e| e.to_string())?
            .settings(Path::new("data"))
    }

    #[test]
    fn a_section_takes_the_defaults_and_its_terminals() {
        let read = settings(
            "listen = \"127.0.0.1:6001\"\n\
             [[terminals]]\nlogin = \"term1\"\nunit = \" Central \"\n\
             [[terminals]]\nlogin = \"term2\"\nunit = \"Anexo\"\nterminator = \"cr\"\n\
             encoding = \"utf-8\"\noverpayment = false\nwriteoff_type = \"06\"\n",
        )
        .unwrap();
        assert_eq!(read.timeout, DEFAULT_TIMEOUT);
        assert_eq!((read.currency, read.secure), (None, None));
        assert_eq!(
            read.terminals,
            [
                FiledTerminal {
                    login: "term1".to_owned(),
                    branch: "Central".to_owned(),
                    ways: TerminalWays {
                        terminator: Terminator::CrLf,
                        encoding: Encoding::Latin1,
                        keeps_excess: true,
                        writeoff_type: None
                    }
                },
                FiledTerminal {
                    login: "term2".to_owned(),
                    branch: "Anexo".to_owned(),
                    ways: TerminalWays {
                        terminator: Terminator::Cr,
                        encoding: Encoding::Utf8,
                        keeps_excess: false,
                        writeoff_type: Some("06".to_owned())
                    }
                },
            ]
        );
    }

    #[test]
    fn who_starts_the_server_is_told_which_terminals_of_the_file_were_left_out() {
        let entered = FileEntered {
            entered: vec![elzevir_app::sip_terminals::TerminalId(1)],
            left_out: vec![("old".to_owned(), LeftOut::UnknownAccount)],
        };
        assert_eq!(
            summary(&entered),
            "SIP2: 1 terminals of elzevir.toml are in the register now; the file is not read for \
             them again\nSIP2: terminal old was left out: no staff account has this login"
        );
    }

    #[test]
    fn a_wrong_section_says_what_is_wrong() {
        for (text, error) in [
            ("listen = \"nowhere\"", "listen"),
            (
                "listen = \"127.0.0.1:6001\"\ncertificate = \"sip2.crt\"",
                "certificate and key go together",
            ),
            (
                "listen = \"127.0.0.1:6001\"\ntimeout_seconds = 0",
                "timeout_seconds",
            ),
            (
                "listen = \"127.0.0.1:6001\"\ncurrency = \"REAL\"",
                "currency",
            ),
            ("listen = \"127.0.0.1:6001\"\nport = 6001", "port"),
            (
                "listen = \"127.0.0.1:6001\"\n[[terminals]]\nlogin = \"t\"\nunit = \"C\"\nterminator = \"lf\"",
                "terminator",
            ),
            (
                "listen = \"127.0.0.1:6001\"\n[[terminals]]\nlogin = \"t\"\nunit = \"C\"\nencoding = \"utf8\"",
                "encoding",
            ),
            (
                "listen = \"127.0.0.1:6001\"\n[[terminals]]\nlogin = \"t\"\nunit = \"C\"\n[[terminals]]\nlogin = \"t\"\nunit = \"D\"",
                "repeated",
            ),
            (
                "listen = \"127.0.0.1:6001\"\n[[terminals]]\nlogin = \"t\"\nunit = \"C\"\nwriteoff_type = \"6\"",
                "two digits",
            ),
            (
                "listen = \"127.0.0.1:6001\"\n[[terminals]]\nlogin = \" \"\nunit = \"C\"",
                "required",
            ),
        ] {
            let refused = settings(text).unwrap_err();
            assert!(refused.contains(error), "{text}: {refused}");
        }
    }
}
