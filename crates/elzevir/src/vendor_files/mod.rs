// SPDX-License-Identifier: GPL-3.0-or-later
//! Where the files of a vendor come and go: a folder of this server, or a server of the
//! vendor (docs/specs/acquisitions/edifact.md, items 79 to 85 and 91 to 98).
//!
//! Koha: `Koha/File/Transport.pm`.

mod folder;
mod ftp;
mod sftp;

use std::time::{Duration, Instant, SystemTime};

use elzevir_app::edi::{
    FaultKind, ServerDetails, ServerKind, ServerSecret, ServerTrouble, is_taken, taken_name,
};
use tokio::runtime::Handle;

pub(crate) use folder::Folder;

/// How long a file has to be left alone before it is taken: it may still be being written.
const SETTLED: Duration = Duration::from_mins(1);
/// How a file ends while somebody writes it.
const UNFINISHED: [&str; 3] = ["tmp", "part", "filepart"];
/// How long a server may say nothing (item 98).
const SILENCE: Duration = Duration::from_secs(30);
/// How long a visit to a server takes at most.
const VISIT: Duration = Duration::from_mins(10);
/// The most names of a directory that are read.
const MAX_LISTED: usize = 5_000;

/// What stopped something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stop {
    /// Only this one file; the others may go.
    OfFile,
    /// Everything there.
    All(FaultKind),
}

impl From<std::io::Error> for Stop {
    fn from(_: std::io::Error) -> Self {
        Self::OfFile
    }
}

impl From<ServerTrouble> for Stop {
    fn from(trouble: ServerTrouble) -> Self {
        match trouble {
            ServerTrouble::File => Self::OfFile,
            other => Self::All(other.fault()),
        }
    }
}

/// A place the files of a vendor come and go by.
pub(crate) trait Place {
    /// The names of the files that wait at `now`, the oldest first, at most `most` (item 81).
    fn waiting(&mut self, now: SystemTime, most: usize) -> Result<Vec<String>, Stop>;

    /// The file `name`; `None` when it has more than `most` bytes.
    fn read(&mut self, name: &str, most: usize) -> Result<Option<Vec<u8>>, Stop>;

    /// Takes the file `name` out of the way of the next round (items 82 and 96).
    fn taken(&mut self, name: &str) -> Result<(), Stop>;

    /// Puts an order, whole or not at all, in place of one of the same name (items 83, 84
    /// and 97).
    fn put(&mut self, name: &str, bytes: &[u8]) -> Result<(), Stop>;
}

/// A server to go in at.
pub(crate) struct Entrance {
    pub(crate) details: ServerDetails,
    pub(crate) secret: ServerSecret,
    /// The fingerprint a person confirmed.
    pub(crate) host_key: Option<String>,
}

/// A file of a directory.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Listed {
    name: String,
    /// When it changed, in seconds of the clock of the server, when the server says it well.
    changed: Option<i64>,
}

/// The two ways of speaking to a server.
enum Line {
    Sftp(Handle, Box<sftp::Sftp>),
    Ftp(Box<ftp::Ftp>),
}

/// A visit to the server of a vendor.
pub(crate) struct Visit {
    line: Line,
    takes_from: String,
    puts_in: String,
    until: Instant,
}

impl Visit {
    /// Goes in. Waits for the network, so it is not for a thread of the runtime.
    pub(crate) fn open(runtime: &Handle, entrance: &Entrance) -> Result<Self, ServerTrouble> {
        let until = Instant::now() + VISIT;
        let details = &entrance.details;
        let line = match details.kind {
            ServerKind::Sftp => {
                let sftp = runtime.block_on(sftp::Sftp::open(entrance))?;
                Line::Sftp(runtime.clone(), Box::new(sftp))
            }
            ServerKind::FtpPassive | ServerKind::FtpActive => {
                Line::Ftp(Box::new(ftp::Ftp::open(entrance)?))
            }
        };
        Ok(Self {
            line,
            takes_from: details.takes_from.clone(),
            puts_in: details.puts_in.clone(),
            until,
        })
    }

    /// How many files wait, once both directories are seen to be there (item 95).
    pub(crate) fn look(&mut self) -> Result<usize, ServerTrouble> {
        let waiting = self.names(SystemTime::now())?.len();
        match &mut self.line {
            Line::Sftp(runtime, sftp) => runtime.block_on(sftp.there(&self.puts_in)),
            Line::Ftp(ftp) => ftp.there(&self.puts_in),
        }
        .map_err(|trouble| of_directory(trouble, ServerTrouble::PutsIn))?;
        Ok(waiting)
    }

    /// The names that wait, the oldest first.
    fn names(&mut self, now: SystemTime) -> Result<Vec<String>, ServerTrouble> {
        let listed = match &mut self.line {
            Line::Sftp(runtime, sftp) => runtime.block_on(sftp.list(&self.takes_from)),
            Line::Ftp(ftp) => ftp.list(&self.takes_from),
        };
        let listed = listed.map_err(|trouble| of_directory(trouble, ServerTrouble::TakesFrom))?;
        let mut found: Vec<_> = (listed.into_iter())
            .filter(|one| is_finished(&one.name) && is_name(&one.name) && !is_taken(&one.name))
            .filter(|one| one.changed.is_none_or(|changed| is_settled(now, changed)))
            .map(|one| (one.changed, one.name))
            .collect();
        found.sort();
        Ok(found.into_iter().map(|(_, name)| name).collect())
    }

    /// Whether there is time for one more file (item 98).
    fn on_time(&self) -> Result<(), ServerTrouble> {
        if Instant::now() < self.until {
            Ok(())
        } else {
            Err(ServerTrouble::Silent)
        }
    }
}

/// What a directory that is refused is.
fn of_directory(trouble: ServerTrouble, missing: ServerTrouble) -> ServerTrouble {
    match trouble {
        ServerTrouble::File => missing,
        other => other,
    }
}

/// Whether a file left alone since `changed` is whole. A clock ahead of this one says nothing.
fn is_settled(now: SystemTime, changed: i64) -> bool {
    let now = now
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
        });
    let settled = i64::try_from(SETTLED.as_secs()).unwrap_or(i64::MAX);
    changed > now || now - changed >= settled
}

/// Whether nobody hides the file or says that it is still being written.
fn is_finished(name: &str) -> bool {
    let ends = std::path::Path::new(name)
        .extension()
        .and_then(std::ffi::OsStr::to_str);
    !name.starts_with('.')
        && ends.is_none_or(|ends| !UNFINISHED.iter().any(|one| ends.eq_ignore_ascii_case(one)))
}

/// Whether what a server says is the name of a file in its directory, and leads nowhere else.
fn is_name(name: &str) -> bool {
    !name.is_empty() && !name.contains(['/', '\\']) && !name.chars().any(char::is_control)
}

impl Place for Visit {
    fn waiting(&mut self, now: SystemTime, most: usize) -> Result<Vec<String>, Stop> {
        let mut names = self.names(now)?;
        names.truncate(most);
        Ok(names)
    }

    fn read(&mut self, name: &str, most: usize) -> Result<Option<Vec<u8>>, Stop> {
        self.on_time()?;
        let at = (self.takes_from.as_str(), name);
        Ok(match &mut self.line {
            Line::Sftp(runtime, sftp) => runtime.block_on(sftp.read(at, most)),
            Line::Ftp(ftp) => ftp.read(at, most),
        }?)
    }

    fn taken(&mut self, name: &str) -> Result<(), Stop> {
        let to = taken_name(name);
        let (at, names) = (self.takes_from.as_str(), (name, to.as_str()));
        Ok(match &mut self.line {
            Line::Sftp(runtime, sftp) => runtime.block_on(sftp.rename(at, names)),
            Line::Ftp(ftp) => ftp.rename(at, names),
        }?)
    }

    fn put(&mut self, name: &str, bytes: &[u8]) -> Result<(), Stop> {
        self.on_time()?;
        let at = (self.puts_in.as_str(), name);
        Ok(match &mut self.line {
            Line::Sftp(runtime, sftp) => runtime.block_on(sftp.put(at, bytes)),
            Line::Ftp(ftp) => ftp.put(at, bytes),
        }?)
    }
}

impl Drop for Visit {
    fn drop(&mut self) {
        match &mut self.line {
            Line::Sftp(runtime, sftp) => runtime.block_on(sftp.leave()),
            Line::Ftp(ftp) => ftp.leave(),
        }
    }
}

#[cfg(test)]
#[path = "../../tests/vendor_server/mod.rs"]
mod vendor_server;

#[cfg(test)]
mod tests {
    use elzevir_app::edi::SecretKind;

    use super::vendor_server::ftp::FtpServer;
    use super::vendor_server::{PASSWORD, USER};
    use super::*;

    fn at(server: &FtpServer, kind: ServerKind) -> Entrance {
        Entrance {
            details: ServerDetails {
                kind,
                host: "127.0.0.1".into(),
                port: server.port,
                user: USER.into(),
                takes_from: "entrada".into(),
                puts_in: "/saida".into(),
                ..ServerDetails::default()
            },
            secret: ServerSecret::new(SecretKind::Password, PASSWORD).unwrap(),
            host_key: None,
        }
    }

    fn visits(entrance: &Entrance) -> Result<Visit, ServerTrouble> {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        Visit::open(runtime.handle(), entrance)
    }

    #[test]
    fn files_come_and_go_by_ftp_in_both_ways() {
        for kind in [ServerKind::FtpPassive, ServerKind::FtpActive] {
            let vendor = FtpServer::start();
            for name in ["b 1.CEQ", "a.CEI", "c.EEQ", "d.tmp", ".e"] {
                vendor.put(&format!("/entrada/{name}"), b"UNA'\r\n\xe9");
            }
            let mut visit = visits(&at(&vendor, kind)).unwrap();
            assert_eq!(visit.look(), Ok(2));
            let now = SystemTime::now();
            assert_eq!(
                visit.waiting(now, 9),
                Ok(vec!["a.CEI".into(), "b 1.CEQ".into()])
            );
            let read = visit.read("b 1.CEQ", 9).unwrap();
            assert_eq!(read.as_deref(), Some(&b"UNA'\r\n\xe9"[..]));
            assert_eq!(visit.read("nada", 9), Err(Stop::OfFile));
            visit.taken("b 1.CEQ").unwrap();
            vendor.drawer.lock().unwrap().careful = true;
            for bytes in [&b"first"[..], b"again"] {
                visit.put("ordr1-1.CEP", bytes).unwrap();
            }
            drop(visit);
            assert!(vendor.names().contains(&"/entrada/b 1.EEQ".to_owned()));
            let drawer = vendor.drawer.lock().unwrap();
            assert_eq!(drawer.files["/saida/ordr1-1.CEP"], b"again");
            assert!(!drawer.files.contains_key("/saida/ordr1-1.CEP.tmp"));
            assert_eq!(drawer.told.last().unwrap(), "QUIT");
        }
    }

    #[test]
    fn a_file_too_large_by_ftp_does_not_stop_the_next() {
        let vendor = FtpServer::start();
        vendor.put("/entrada/a.CEQ", &vec![7; 3_000_000]);
        vendor.put("/entrada/b.CEQ", b"b");
        let mut visit = visits(&at(&vendor, ServerKind::FtpPassive)).unwrap();
        assert_eq!(visit.read("a.CEQ", 10), Ok(None));
        assert_eq!(visit.read("b.CEQ", 10), Ok(Some(b"b".to_vec())));
    }

    #[test]
    fn an_ftp_server_with_a_list_of_its_own_is_asked_the_names() {
        let vendor = FtpServer::start();
        vendor.drawer.lock().unwrap().odd = true;
        vendor.put("/entrada/a.CEQ", b"a");
        let mut visit = visits(&at(&vendor, ServerKind::FtpPassive)).unwrap();
        assert_eq!(visit.look(), Ok(1));
    }

    #[test]
    fn what_stops_a_visit_by_ftp_is_told() {
        let vendor = FtpServer::start();
        let good = || at(&vendor, ServerKind::FtpPassive);
        let wrong = |change: fn(&mut Entrance)| {
            let mut entrance = good();
            change(&mut entrance);
            visits(&entrance).and_then(|mut visit| visit.look())
        };
        assert_eq!(
            wrong(|one| one.details.user = "outra".into()),
            Err(ServerTrouble::User)
        );
        assert_eq!(
            wrong(|one| one.details.takes_from = "nada".into()),
            Err(ServerTrouble::TakesFrom)
        );
        assert_eq!(
            wrong(|one| one.details.puts_in = "nada".into()),
            Err(ServerTrouble::PutsIn)
        );
        let port = {
            let nobody = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            nobody.local_addr().unwrap().port()
        };
        let mut silent = good();
        silent.details.port = port;
        assert_eq!(visits(&silent).err(), Some(ServerTrouble::Silent));
    }

    #[test]
    fn a_name_of_a_server_leads_nowhere_else() {
        for wrong in ["", "../a", "a/b", "a\\b", "a\r\nDELE b"] {
            assert!(!is_name(wrong), "{wrong}");
        }
        assert!(is_name("ação 1.CEQ"));
    }

    #[test]
    fn a_file_just_written_waits_unless_the_clock_is_ahead() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000);
        assert!(!is_settled(now, 990));
        assert!(is_settled(now, 940));
        assert!(is_settled(now, 4_600));
    }
}
