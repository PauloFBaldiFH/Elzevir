// SPDX-License-Identifier: GPL-3.0-or-later
//! The self-check terminals of the library (docs/specs/circulation/sip2.md, items 35 to 39):
//! what a terminal is, what may be written about it, and the port that keeps them.
//!
//! Koha: `Koha::SIP2::Account`.

use elzevir_domain::catalog::{BranchId, ItemId};
use serde::{Deserialize, Serialize};

use crate::sort_bins::{KeptSortRule, SortRuleCommand, SortRuleRefusal};
use crate::staff::StaffId;

/// The most terminals a library keeps.
pub const MAX_TERMINALS: usize = 200;
/// The longest name of a terminal, in characters.
pub const MAX_TERMINAL_NAME: usize = 80;

/// A terminal of the register.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct TerminalId(pub i64);

/// How a response to a terminal ends.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Terminator {
    /// CR and LF, Koha's default.
    #[default]
    CrLf,
    /// CR alone.
    Cr,
}

impl Terminator {
    /// Stable name, in storage and in `elzevir.toml`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CrLf => "crlf",
            Self::Cr => "cr",
        }
    }

    /// Parses a stable name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::CrLf, Self::Cr]
            .into_iter()
            .find(|terminator| terminator.as_str() == name)
    }
}

/// How the text of a response becomes bytes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Encoding {
    /// What Koha writes when the account sets no `encoding`: Perl prints the text as
    /// Latin-1, or as UTF-8 when a character does not fit in one byte.
    #[default]
    Latin1,
    /// UTF-8 (Koha: `encoding="utf8"`).
    Utf8,
}

impl Encoding {
    /// Stable name, in storage and in `elzevir.toml`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Latin1 => "latin-1",
            Self::Utf8 => "utf-8",
        }
    }

    /// Parses a stable name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Latin1, Self::Utf8]
            .into_iter()
            .find(|encoding| encoding.as_str() == name)
    }
}

/// How the server answers a terminal, whatever its account and branch are.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalWays {
    /// How its responses end.
    pub terminator: Terminator,
    /// How their text becomes bytes.
    pub encoding: Encoding,
    /// Whether it takes more than the patron owes, which stays as their credit
    /// (Koha: `disallow_overpayment`, the other way around).
    pub keeps_excess: bool,
    /// The way of paying, two digits, that forgives the debt in place of paying it
    /// (Koha: `payment_type_writeoff`).
    pub writeoff_type: Option<String>,
}

impl Default for TerminalWays {
    /// Koha's defaults for an account that sets nothing.
    fn default() -> Self {
        Self {
            terminator: Terminator::default(),
            encoding: Encoding::default(),
            keeps_excess: true,
            writeoff_type: None,
        }
    }
}

/// What the library says of a terminal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalEntry {
    /// Its name among the terminals, whatever the case of the letters A to Z.
    pub name: String,
    /// The staff account it signs in with, of no other terminal.
    pub staff: StaffId,
    /// The branch of its desk.
    pub branch: BranchId,
    /// How it is answered.
    pub ways: TerminalWays,
    /// Whether it may sign in; one turned off keeps what was said of it.
    pub active: bool,
}

/// A terminal as the database holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SipTerminal {
    /// The terminal.
    pub id: TerminalId,
    /// Its version.
    pub row_version: i64,
    /// What the library says of it.
    pub entry: TerminalEntry,
    /// The login of its account.
    pub login: String,
    /// The name of its branch, which its responses carry as the institution.
    pub branch_name: String,
}

/// A terminal as `elzevir.toml` names it, by login and by name of branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FiledTerminal {
    /// The login of its account, which becomes its name.
    pub login: String,
    /// The name of its branch.
    pub branch: String,
    /// How it is answered.
    pub ways: TerminalWays,
}

/// A change of the terminals.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TerminalCommand {
    /// Adds one.
    Add(TerminalEntry),
    /// Says one another way.
    Change {
        /// The terminal.
        id: TerminalId,
        /// The version the change was made over.
        row_version: i64,
        /// What it becomes.
        entry: TerminalEntry,
    },
    /// Takes one away; its account stays.
    Remove {
        /// The terminal.
        id: TerminalId,
        /// The version the page showed.
        row_version: i64,
        /// Its name, for the History.
        name: String,
        /// Its account, for the History.
        staff: StaffId,
    },
    /// Changes the rules of the sorters.
    SortRule(SortRuleCommand),
    /// Brings those of `elzevir.toml`, once; only the server sends it.
    EnterFromFile(Vec<FiledTerminal>),
}

impl TerminalCommand {
    /// The command's name in the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Add(_) => "sip_terminals.add",
            Self::Change { .. } => "sip_terminals.change",
            Self::Remove { .. } => "sip_terminals.remove",
            Self::SortRule(command) => command.kind(),
            Self::EnterFromFile(_) => "sip_terminals.enter",
        }
    }
}

/// Why a terminal of the file did not enter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeftOut {
    /// No staff account has the login.
    UnknownAccount,
    /// The account is of another terminal.
    AccountTaken,
    /// No branch has the name.
    UnknownBranch,
    /// What it says of itself cannot be kept, or there are too many terminals.
    Refused,
}

/// What a change of the terminals did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalOutput {
    /// One was added or changed, and is at this version now.
    Saved {
        /// The terminal.
        id: TerminalId,
        /// Its version now.
        row_version: i64,
    },
    /// One is gone.
    Removed,
    /// The rules of the sorters changed.
    SortRulesChanged,
    /// Those of the file entered; `None` when they had entered before.
    Entered(Option<FileEntered>),
}

/// What came of the terminals of the file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileEntered {
    /// Those that entered.
    pub entered: Vec<TerminalId>,
    /// The logins that did not, and why.
    pub left_out: Vec<(String, LeftOut)>,
}

/// Why a change of the terminals was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TerminalRefusal {
    /// The name is empty or too long.
    #[error("the name must have 1 to {MAX_TERMINAL_NAME} characters")]
    Name,
    /// Another terminal has the name.
    #[error("another terminal is named {0}")]
    NameTaken(String),
    /// The way of paying that forgives is not two digits.
    #[error("the way of paying that forgives has two digits, not {0}")]
    WriteoffType(String),
    /// There is no such staff account.
    #[error("there is no such staff account")]
    UnknownAccount,
    /// The account is of another terminal.
    #[error("the account is of the terminal {0}")]
    AccountTaken(String),
    /// There is no such branch.
    #[error("there is no such branch")]
    UnknownBranch,
    /// A rule of a sorter cannot be kept as it was said.
    #[error(transparent)]
    SortRule(#[from] SortRuleRefusal),
    /// The library keeps as many terminals as it may.
    #[error("there are {MAX_TERMINALS} terminals already")]
    TooMany,
    /// The terminal is gone.
    #[error("the terminal is gone")]
    Gone,
    /// The terminal changed meanwhile.
    #[error("the terminal changed meanwhile")]
    Stale,
}

impl TerminalEntry {
    /// The entry as it is kept, with its name trimmed.
    ///
    /// # Errors
    ///
    /// The name or the way of paying cannot be kept.
    pub fn checked(&self) -> Result<Self, TerminalRefusal> {
        let name = self.name.trim();
        let length = name.chars().count();
        if length == 0 || length > MAX_TERMINAL_NAME || name.chars().any(char::is_control) {
            return Err(TerminalRefusal::Name);
        }
        if let Some(code) = &self.ways.writeoff_type
            && !is_payment_type(code)
        {
            return Err(TerminalRefusal::WriteoffType(code.clone()));
        }
        Ok(Self {
            name: name.to_owned(),
            ..self.clone()
        })
    }
}

/// Whether `code` is a way of paying as message `37` carries it: two digits.
#[must_use]
pub fn is_payment_type(code: &str) -> bool {
    code.len() == 2 && code.bytes().all(|byte| byte.is_ascii_digit())
}

/// Why the terminals could not be read or changed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TerminalError {
    /// The change was refused.
    #[error(transparent)]
    Refused(#[from] TerminalRefusal),
    /// The account may not change the terminals.
    #[error("the account may not change the terminals")]
    Denied,
    /// The system has no room for more commands now.
    #[error("the system is busy")]
    Busy,
    /// The storage failed.
    #[error("the terminals cannot be read or kept: {0}")]
    Unavailable(String),
}

/// Port: the register of the self-check terminals.
pub trait SipTerminals: Send + Sync {
    /// Every terminal, by name.
    ///
    /// # Errors
    ///
    /// Storage failures.
    fn terminals(&self) -> Result<Vec<SipTerminal>, TerminalError>;

    /// The terminal that signs in with `login`, turned on or off.
    ///
    /// # Errors
    ///
    /// Storage failures.
    fn terminal_of(&self, login: &str) -> Result<Option<SipTerminal>, TerminalError>;

    /// The rules of the sorters, in the order they are followed.
    ///
    /// # Errors
    ///
    /// Storage failures.
    fn sort_rules(&self) -> Result<Vec<KeptSortRule>, TerminalError>;

    /// The bin of the sorter of `terminal`, at `branch`, that `item` falls in.
    ///
    /// # Errors
    ///
    /// Storage failures.
    fn sort_bin(
        &self,
        terminal: TerminalId,
        branch: BranchId,
        item: ItemId,
    ) -> Result<Option<String>, TerminalError>;

    /// Changes the terminals, in the name of `actor`; the server has none.
    ///
    /// # Errors
    ///
    /// The change was refused or could not be kept.
    fn change_terminals(
        &self,
        actor: Option<StaffId>,
        command: TerminalCommand,
    ) -> Result<TerminalOutput, TerminalError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, writeoff_type: Option<&str>) -> TerminalEntry {
        TerminalEntry {
            name: name.to_owned(),
            staff: StaffId(1),
            branch: BranchId(1),
            ways: TerminalWays {
                writeoff_type: writeoff_type.map(str::to_owned),
                ..TerminalWays::default()
            },
            active: true,
        }
    }

    #[test]
    fn a_terminal_has_a_name_and_a_way_of_paying_of_two_digits() {
        let kept = entry("  Entrada ", Some("06")).checked().unwrap();
        assert_eq!(kept.name, "Entrada");
        for name in ["", "  ", "a\nb", &"n".repeat(MAX_TERMINAL_NAME + 1)] {
            assert_eq!(entry(name, None).checked(), Err(TerminalRefusal::Name));
        }
        for code in ["", "6", "006", "0a", "é"] {
            assert_eq!(
                entry("t", Some(code)).checked(),
                Err(TerminalRefusal::WriteoffType(code.to_owned()))
            );
        }
    }

    #[test]
    fn the_names_of_the_ways_are_read_back() {
        for terminator in [Terminator::CrLf, Terminator::Cr] {
            assert_eq!(Terminator::from_name(terminator.as_str()), Some(terminator));
        }
        for encoding in [Encoding::Latin1, Encoding::Utf8] {
            assert_eq!(Encoding::from_name(encoding.as_str()), Some(encoding));
        }
        assert_eq!(Terminator::from_name("lf"), None);
        assert_eq!(Encoding::from_name("utf8"), None);
    }
}
