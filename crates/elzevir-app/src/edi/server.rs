// SPDX-License-Identifier: GPL-3.0-or-later
//! The server of a vendor, where files come and go
//! (docs/specs/acquisitions/edifact.md, items 91 to 98).
//!
//! Koha: `Koha/File/Transport.pm`, table `file_transports`.

use std::fmt;

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use super::{EdiCommand, EdiConnectionId, EdiError, EdiOutput, EdiRefusal, FaultKind};
use crate::staff::StaffId;

/// Most characters of the address of a server.
pub const MAX_HOST: usize = 253;
/// Most characters of a user.
pub const MAX_USER: usize = 100;
/// Most characters of a directory.
pub const MAX_DIRECTORY: usize = 300;
/// Most bytes of a password or of a private key.
pub const MAX_SECRET: usize = 6 * 1024;
/// How a file that was taken ends, when its name is not one of those of Koha (item 96).
const TAKEN: &str = ".taken";

/// How a server is spoken to.
///
/// Koha: `file_transports.transport`
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ServerKind {
    /// Ciphered, by SSH.
    #[default]
    Sftp,
    /// In the open, with the channel of the files opened from here.
    FtpPassive,
    /// In the open, with the channel of the files opened by the server.
    FtpActive,
}

impl ServerKind {
    /// Each of them.
    pub const ALL: [Self; 3] = [Self::Sftp, Self::FtpPassive, Self::FtpActive];

    /// As it is stored, and as Fluent keys use it.
    #[must_use]
    pub const fn stored(self) -> &'static str {
        match self {
            Self::Sftp => "sftp",
            Self::FtpPassive => "ftp-passive",
            Self::FtpActive => "ftp-active",
        }
    }

    /// The one stored as `text`.
    #[must_use]
    pub fn of(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.stored() == text)
    }

    /// The port when none is said.
    #[must_use]
    pub const fn usual_port(self) -> u16 {
        match self {
            Self::Sftp => 22,
            Self::FtpPassive | Self::FtpActive => 21,
        }
    }
}

/// How the library says who it is (item 92).
///
/// Koha: `file_transports.auth_mode`
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SecretKind {
    /// By a password.
    #[default]
    Password,
    /// By a private key.
    Key,
}

impl SecretKind {
    /// Each of them.
    pub const ALL: [Self; 2] = [Self::Password, Self::Key];

    /// As it is stored, and as Fluent keys use it.
    #[must_use]
    pub const fn stored(self) -> &'static str {
        match self {
            Self::Password => "password",
            Self::Key => "key",
        }
    }

    /// The one stored as `text`.
    #[must_use]
    pub fn of(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.stored() == text)
    }
}

/// What is said of the server of a connection (items 91 and 92).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerDetails {
    /// How it is spoken to.
    pub kind: ServerKind,
    /// Its address.
    pub host: String,
    /// Its port.
    pub port: u16,
    /// The user of the library there.
    pub user: String,
    /// How the library says who it is.
    pub by: SecretKind,
    /// The directory files are taken from; empty for where the user is let in.
    pub takes_from: String,
    /// The directory orders are put in; empty as above.
    pub puts_in: String,
}

impl ServerDetails {
    /// As stored.
    ///
    /// # Errors
    ///
    /// The address, the user or a directory is not taken, or a key is not for FTP.
    pub fn checked(&self) -> Result<Self, EdiRefusal> {
        let host = self.host.trim();
        // A name or a number of the network, and nothing of an address of the web.
        let of_a_host = |one: u8| one.is_ascii_alphanumeric() || matches!(one, b'-' | b'.' | b':');
        if !(1..=MAX_HOST).contains(&host.len()) || !host.bytes().all(of_a_host) {
            return Err(EdiRefusal::BadHost);
        }
        if self.by == SecretKind::Key && self.kind != ServerKind::Sftp {
            return Err(EdiRefusal::KeyWithoutSftp);
        }
        // A line break would say something else to an FTP server.
        let plain = |text: &str| !text.chars().any(char::is_control);
        let user = self.user.trim();
        if !(1..=MAX_USER).contains(&user.chars().count()) || !plain(user) {
            return Err(EdiRefusal::BadUser);
        }
        let directory = |text: &str| {
            let text = text.trim();
            let good = text.chars().count() <= MAX_DIRECTORY && plain(text);
            good.then(|| text.to_owned())
                .ok_or(EdiRefusal::BadDirectory)
        };
        Ok(Self {
            kind: self.kind,
            host: host.to_ascii_lowercase(),
            port: if self.port == 0 {
                self.kind.usual_port()
            } else {
                self.port
            },
            user: user.to_owned(),
            by: self.by,
            takes_from: directory(&self.takes_from)?,
            puts_in: directory(&self.puts_in)?,
        })
    }

    /// What a secret is for: it is not said to another server, nor for another user.
    #[must_use]
    pub fn secret_address(&self) -> String {
        let scheme = match self.kind {
            ServerKind::Sftp => "sftp",
            ServerKind::FtpPassive | ServerKind::FtpActive => "ftp",
        };
        let by = self.by.stored();
        format!("{scheme}:{by}:{}:{}:{}", self.port, self.host, self.user)
    }

    /// Whether `other` is at the same place, so that the key of one is that of the other.
    #[must_use]
    pub fn is_where(&self, other: &Self) -> bool {
        (self.kind, &self.host, self.port) == (other.kind, &other.host, other.port)
    }
}

/// The server of a connection, as it is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdiServer {
    /// The connection.
    pub connection: EdiConnectionId,
    /// The version of the connection.
    pub row_version: i64,
    /// What is said of it.
    pub details: ServerDetails,
    /// The private file with the secret; none when it has to be typed (again).
    pub secret: Option<String>,
    /// The key a person confirmed (item 93).
    pub host_key: Option<String>,
}

/// What opens the server: a password or a private key. It is not shown, not even by mistake.
#[derive(Clone)]
pub struct ServerSecret(Zeroizing<String>);

impl ServerSecret {
    /// The secret typed as `text`, when it can be one of `kind`. A password keeps its spaces.
    #[must_use]
    pub fn new(kind: SecretKind, text: &str) -> Option<Self> {
        let good = (1..=MAX_SECRET).contains(&text.len())
            && match kind {
                SecretKind::Password => !text.chars().any(char::is_control),
                SecretKind::Key => text.contains("PRIVATE KEY-----"),
            };
        good.then(|| Self(Zeroizing::new(text.to_owned())))
    }

    /// The secret itself, for the server it is for.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ServerSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ServerSecret(..)")
    }
}

/// What stopped a visit to a server (items 93, 95 and 98).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ServerTrouble {
    /// Nobody answers at the address, or stopped answering.
    #[error("the server does not answer")]
    Silent,
    /// The key that answered is not one that a person confirmed.
    #[error("the key of the server is {0}")]
    Key(String),
    /// The user, the password or the key is not taken.
    #[error("the server does not take the user")]
    User,
    /// There are no files there for the user.
    #[error("the server has no files for the user")]
    NoFiles,
    /// The directory files are taken from is not there.
    #[error("there is no directory to take files from")]
    TakesFrom,
    /// The directory orders are put in is not there.
    #[error("there is no directory to put orders in")]
    PutsIn,
    /// A directory has too many files.
    #[error("the directory has too many files")]
    TooMany,
    /// One file, or its name, is refused.
    #[error("the server refused it")]
    File,
    /// The secret is not on this computer.
    #[error("the secret has to be typed")]
    NoSecret,
}

impl ServerTrouble {
    /// What it is at a round, when it is not of one file.
    #[must_use]
    pub const fn fault(&self) -> FaultKind {
        match self {
            Self::Silent | Self::File => FaultKind::Silent,
            Self::Key(_) => FaultKind::Key,
            Self::User => FaultKind::User,
            Self::NoFiles => FaultKind::NoFiles,
            Self::TakesFrom => FaultKind::TakesFrom,
            Self::PutsIn => FaultKind::PutsIn,
            Self::TooMany => FaultKind::TooMany,
            Self::NoSecret => FaultKind::NoSecret,
        }
    }
}

/// The servers of the connections, with their secrets, and a way to try them.
pub trait EdiServers: Send + Sync {
    /// The server of `connection`.
    ///
    /// # Errors
    ///
    /// [`EdiError::Unavailable`] when storage fails.
    fn server(&self, connection: EdiConnectionId) -> Result<Option<EdiServer>, EdiError>;

    /// Does what `command` says of a server, for the staff account `actor`, with what was
    /// typed as its secret.
    ///
    /// # Errors
    ///
    /// As [`super::Edi::change_edi`].
    fn change_server(
        &self,
        actor: StaffId,
        command: EdiCommand,
        secret: Option<&ServerSecret>,
    ) -> Result<EdiOutput, EdiError>;

    /// Goes in at the server and looks at its directories (item 95): how many files wait.
    ///
    /// # Errors
    ///
    /// What stopped the visit.
    fn try_server(&self, server: &EdiServer) -> Result<usize, ServerTrouble>;
}

/// The name a file has at the server once it was taken (item 96).
///
/// Koha: `Koha::Edifact::Transport::download_messages`
#[must_use]
pub fn taken_name(name: &str) -> String {
    let at = name.len().saturating_sub(3);
    match (name.get(..at), name.get(at..)) {
        (Some(before), Some(ends)) if ends.starts_with("CE") && before.ends_with('.') => {
            format!("{before}EE{}", ends.get(2..).unwrap_or_default())
        }
        _ => format!("{name}{TAKEN}"),
    }
}

/// Whether the name says that the file was taken.
#[must_use]
pub fn is_taken(name: &str) -> bool {
    let at = name.len().saturating_sub(4);
    name.ends_with(TAKEN) || name.get(at..).is_some_and(|ends| ends.starts_with(".EE"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn details() -> ServerDetails {
        ServerDetails {
            host: " SFTP.livraria.example ".to_owned(),
            user: "biblioteca".to_owned(),
            takes_from: " /entrada ".to_owned(),
            ..ServerDetails::default()
        }
    }

    #[test]
    fn a_server_is_kept_trimmed_with_the_usual_port() {
        let kept = details().checked().unwrap();
        assert_eq!(
            (kept.host.as_str(), kept.port, kept.takes_from.as_str()),
            ("sftp.livraria.example", 22, "/entrada")
        );
        let ftp = ServerDetails {
            kind: ServerKind::FtpActive,
            ..details()
        };
        assert_eq!(ftp.checked().unwrap().port, 21);
    }

    #[test]
    fn what_is_not_a_server_is_refused() {
        let with = |change: fn(&mut ServerDetails)| {
            let mut details = details();
            change(&mut details);
            details.checked().unwrap_err()
        };
        for host in ["", "sftp://a", "a b", "a/b", "a@b"] {
            let wrong = ServerDetails {
                host: host.to_owned(),
                ..details()
            };
            assert_eq!(wrong.checked(), Err(EdiRefusal::BadHost), "{host}");
        }
        assert_eq!(with(|one| one.user.clear()), EdiRefusal::BadUser);
        assert_eq!(
            with(|one| one.user = "a\r\nDELE x".to_owned()),
            EdiRefusal::BadUser
        );
        assert_eq!(
            with(|one| one.puts_in = "a\nb".to_owned()),
            EdiRefusal::BadDirectory
        );
        let key_by_ftp = with(|one| {
            one.kind = ServerKind::FtpPassive;
            one.by = SecretKind::Key;
        });
        assert_eq!(key_by_ftp, EdiRefusal::KeyWithoutSftp);
    }

    #[test]
    fn a_secret_is_for_one_server_and_one_user() {
        let kept = details().checked().unwrap();
        let other = |change: fn(&mut ServerDetails)| {
            let mut other = kept.clone();
            change(&mut other);
            other.secret_address() != kept.secret_address()
        };
        assert!(other(|one| one.host = "b".to_owned()));
        assert!(other(|one| one.port = 2222));
        assert!(other(|one| one.user = "outro".to_owned()));
        assert!(other(|one| one.kind = ServerKind::FtpPassive));
        assert!(other(|one| one.by = SecretKind::Key));
        assert!(!other(|one| one.takes_from = "/outra".to_owned()));
    }

    #[test]
    fn a_secret_is_what_it_says_and_does_not_show() {
        let password = ServerSecret::new(SecretKind::Password, " a b ").unwrap();
        assert_eq!(password.expose(), " a b ");
        assert!(!format!("{password:?}").contains("a b"));
        assert!(ServerSecret::new(SecretKind::Password, "").is_none());
        assert!(ServerSecret::new(SecretKind::Password, "a\r\nb").is_none());
        assert!(ServerSecret::new(SecretKind::Key, "a").is_none());
    }

    #[test]
    fn a_file_that_was_taken_says_so_in_its_name() {
        for (name, taken) in [
            ("A1.CEQ", "A1.EEQ"),
            ("A1.CEI", "A1.EEI"),
            ("invoice.edi", "invoice.edi.taken"),
            ("CEQ", "CEQ.taken"),
            ("ação", "ação.taken"),
        ] {
            assert!(!is_taken(name), "{name}");
            assert_eq!(taken_name(name), taken);
            assert!(is_taken(taken), "{taken}");
        }
    }

    #[test]
    fn a_kind_is_stored_by_a_name_of_its_own() {
        for kind in ServerKind::ALL {
            assert_eq!(ServerKind::of(kind.stored()), Some(kind));
        }
        for kind in SecretKind::ALL {
            assert_eq!(SecretKind::of(kind.stored()), Some(kind));
        }
    }
}
