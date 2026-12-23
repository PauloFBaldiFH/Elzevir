// SPDX-License-Identifier: GPL-3.0-or-later
//! How a server knows who asks (docs/specs/catalog/copy-cataloging.md, items 10 to 11c).

use std::fmt;

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use super::{ServerAccess, ServerEntry, ServerProblem, ServerState};

/// Most characters of a group, a login or a password.
pub const MAX_LOGIN_CHARS: usize = 200;

/// Where the password of a server stands. The password itself is never here.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PasswordState {
    /// The server asks for none.
    #[default]
    None,
    /// It needs one, and nobody typed it here yet.
    Needed,
    /// It is in the private file of this name, which says nothing about the server.
    Kept(String),
}

/// How a server knows who asks; empty for a server open to everybody.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerLogin {
    /// The group, which only Z39.50 has.
    pub group: String,
    /// The login the other library gave.
    pub name: String,
    /// Its password.
    pub password: PasswordState,
}

impl ServerLogin {
    /// The login as stored: trimmed, and one `access` can send.
    pub(crate) fn checked(self, access: &ServerAccess) -> Result<Self, ServerProblem> {
        let one = |text: &str| {
            let text = text.trim();
            (text.is_empty() || is_login(text)).then(|| text.to_owned())
        };
        let checked = Self {
            group: one(&self.group).ok_or(ServerProblem::Group)?,
            name: one(&self.name).ok_or(ServerProblem::Login)?,
            password: self.password,
        };
        if matches!(access, ServerAccess::Sru(_)) {
            if !checked.group.is_empty() {
                return Err(ServerProblem::Group);
            }
            // RFC 7617, section 2: the first colon ends the login.
            if checked.name.contains(':') {
                return Err(ServerProblem::Login);
            }
        }
        Ok(checked)
    }
}

fn is_login(text: &str) -> bool {
    text.chars().count() <= MAX_LOGIN_CHARS && !text.chars().any(char::is_control)
}

impl ServerEntry {
    /// Whether it needs a password that nobody typed yet.
    #[must_use]
    pub fn needs_password(&self) -> bool {
        self.login.password == PasswordState::Needed
    }

    /// Whether a search may ask it at all: it is not hidden, and lacks no password, without
    /// which it would refuse (item 10c).
    #[must_use]
    pub fn can_be_asked(&self) -> bool {
        self.state != ServerState::Hidden && !self.needs_password()
    }

    /// The only place its password may go to: the protocol, the host and the port.
    #[must_use]
    pub fn password_address(&self) -> String {
        match &self.access {
            ServerAccess::Z3950(z3950) => {
                format!("z3950://{}:{}", z3950.host.to_ascii_lowercase(), z3950.port)
            }
            ServerAccess::Sru(sru) => super::host_and_path(&sru.url).0.to_ascii_lowercase(),
        }
    }
}

/// A password, as typed or as read from its file. It never shows itself.
#[derive(Clone, PartialEq, Eq)]
pub struct ServerPassword(Zeroizing<String>);

impl ServerPassword {
    /// The password `text`, spaces included; `None` when no server can have it.
    #[must_use]
    pub fn new(text: &str) -> Option<Self> {
        (!text.is_empty() && is_login(text)).then(|| Self(Zeroizing::new(text.to_owned())))
    }

    /// The password, to be sent to its server or written in its file.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ServerPassword {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ServerPassword(redacted)")
    }
}
