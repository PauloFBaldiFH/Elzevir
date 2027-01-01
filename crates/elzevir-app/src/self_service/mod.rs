// SPDX-License-Identifier: GPL-3.0-or-later
//! The stations where patrons serve themselves in a browser
//! (docs/specs/circulation/self-service.md): what a station is, what may be written about it
//! and at it, and the port that keeps them.
//!
//! Koha: `opac/sco/sco-main.pl` and `opac/sci/sci-main.pl`, which run as a staff account.

use elzevir_domain::catalog::{BranchId, ItemId};
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::circulation_rules::{CirculationCommand, CirculationDeskError, CirculationOutput};
use crate::commands::WriteCommand;
use crate::loans::CheckoutRequest;
use crate::staff::StaffId;

mod visit;

pub use visit::{Accepted, Counter, Handed, LendAnswer, NotRenewed, NotTaken, TakenBack, Why};

/// The most books read in one go (item 8a).
pub const MOST_IN_ONE_GO: usize = 50;
/// The most stations a library keeps.
pub const MAX_STATIONS: usize = 200;
/// The longest name of a station, in characters.
pub const MAX_STATION_NAME: usize = 80;
/// The fewest seconds without use until a station clears itself.
pub const SHORTEST_IDLE: u16 = 15;
/// The most seconds without use until a station clears itself.
pub const LONGEST_IDLE: u16 = 600;
/// For how many minutes a code authorizes a browser (item 3).
pub const CODE_MINUTES: i64 = 15;
/// The characters of a code: no digit or letter taken for another.
pub const CODE_CHARACTERS: &[u8; 32] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
/// How many characters a code has.
pub const CODE_LENGTH: usize = 8;

/// A station of the register.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct StationId(pub i64);

/// The hash of a code or of what a browser keeps. The value itself is never stored.
#[derive(Clone, PartialEq, Eq)]
pub struct StationSecret([u8; 32]);

impl StationSecret {
    /// Of what the browser of a station keeps.
    #[must_use]
    pub fn of_key(key: &str) -> Self {
        Self(Sha256::digest(key.as_bytes()).into())
    }

    /// Of a code as somebody typed it, whatever its case, spaces and hyphens.
    #[must_use]
    pub fn of_code(typed: &str) -> Self {
        let plain: String = typed
            .chars()
            .filter(|typed| !typed.is_whitespace() && *typed != '-')
            .map(|typed| typed.to_ascii_uppercase())
            .collect();
        Self::of_key(&plain)
    }

    /// Its bytes, as they are stored.
    #[must_use]
    pub const fn bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl std::fmt::Debug for StationSecret {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("StationSecret(..)")
    }
}

/// What a station does (item 4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent choices of the library for one station"
)]
pub struct StationEntry {
    /// Its name among the stations, whatever the case of the letters A to Z.
    pub name: String,
    /// Its branch.
    pub branch: BranchId,
    /// It lends and renews.
    pub lends: bool,
    /// It takes Items back.
    pub takes_back: bool,
    /// The card alone identifies the patron, with no password.
    pub card_alone: bool,
    /// The loans the patron already has show without being asked for.
    pub shows_loans: bool,
    /// The holds of the patron show without being asked for.
    pub shows_holds: bool,
    /// A loan is renewed whatever the patron owes.
    pub renews_owing: bool,
    /// The categories whose patrons may read several books in one go, in the order of their
    /// numbers.
    pub several: Vec<PatronCategoryId>,
    /// Seconds without use until it clears itself.
    pub idle_seconds: u16,
    /// Whether it is on; one turned off keeps what was said of it.
    pub active: bool,
}

impl StationEntry {
    /// A new station of `branch`, as section 4 of the specification has it at first.
    #[must_use]
    pub const fn new(branch: BranchId) -> Self {
        Self {
            name: String::new(),
            branch,
            lends: true,
            takes_back: false,
            card_alone: false,
            shows_loans: false,
            shows_holds: false,
            renews_owing: true,
            several: Vec::new(),
            idle_seconds: 60,
            active: true,
        }
    }

    /// The entry as it is kept, with its name trimmed.
    ///
    /// # Errors
    ///
    /// The name or the time cannot be kept, or the station would do nothing.
    pub fn checked(&self) -> Result<Self, StationRefusal> {
        let name = self.name.trim();
        let length = name.chars().count();
        if length == 0 || length > MAX_STATION_NAME || name.chars().any(char::is_control) {
            return Err(StationRefusal::Name);
        }
        if !(SHORTEST_IDLE..=LONGEST_IDLE).contains(&self.idle_seconds) {
            return Err(StationRefusal::Idle);
        }
        if !self.lends && !self.takes_back {
            return Err(StationRefusal::DoesNothing);
        }
        let mut several = self.several.clone();
        several.sort_unstable();
        several.dedup();
        Ok(Self {
            name: name.to_owned(),
            several,
            ..self.clone()
        })
    }
}

/// A station as the database holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Station {
    /// The station.
    pub id: StationId,
    /// Its version.
    pub row_version: i64,
    /// What the library says of it.
    pub entry: StationEntry,
    /// The name of its branch.
    pub branch_name: String,
    /// Since when a browser is authorized as this station.
    pub authorized: Option<Timestamp>,
    /// Until when its code may still be typed.
    pub code_until: Option<Timestamp>,
    /// When something was last done at it.
    pub last_used: Option<Timestamp>,
}

/// A change of the stations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum StationCommand {
    /// Adds one.
    Add(StationEntry),
    /// Says one another way.
    Change {
        /// The station.
        id: StationId,
        /// The version the change was made over.
        row_version: i64,
        /// What it becomes.
        entry: StationEntry,
    },
    /// Takes one away. What was done at it keeps its name.
    Remove {
        /// The station.
        id: StationId,
        /// The version the page showed.
        row_version: i64,
        /// Its name, for the History.
        name: String,
    },
    /// Gives one a code to authorize a browser. The browser it had is no longer the station.
    GiveCode {
        /// The station.
        id: StationId,
        /// Its name, for the History.
        name: String,
        /// The code. It never reaches the audit log.
        #[serde(skip)]
        code: Option<StationSecret>,
    },
    /// Takes the authorization of its browser away.
    Revoke {
        /// The station.
        id: StationId,
        /// Its name, for the History.
        name: String,
    },
    /// A browser gave a code and becomes the station. It comes with no staff account.
    Authorize {
        /// The code it gave.
        #[serde(skip)]
        code: Option<StationSecret>,
        /// What it keeps from now on.
        #[serde(skip)]
        key: Option<StationSecret>,
    },
}

impl StationCommand {
    /// The command's name in the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Add(_) => "self_service.add",
            Self::Change { .. } => "self_service.change",
            Self::Remove { .. } => "self_service.remove",
            Self::GiveCode { .. } => "self_service.give_code",
            Self::Revoke { .. } => "self_service.revoke",
            Self::Authorize { .. } => "self_service.authorize",
        }
    }

    /// The name it gives a station, for its line in the History; `None` where it names none.
    #[must_use]
    pub fn station_name(&self) -> Option<&str> {
        match self {
            Self::Add(entry) | Self::Change { entry, .. } => Some(entry.name.trim()),
            Self::Remove { name, .. } | Self::GiveCode { name, .. } | Self::Revoke { name, .. } => {
                Some(name)
            }
            Self::Authorize { .. } => None,
        }
    }
}

/// What a change of the stations did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StationOutput {
    /// One was added or changed, and is at this version now.
    Saved {
        /// The station.
        id: StationId,
        /// Its version now.
        row_version: i64,
    },
    /// One is gone, lost its browser, or got a code.
    Done,
    /// A browser is this station from now on.
    Authorized(StationId),
}

/// Why a change of the stations, or something asked for at one, was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StationRefusal {
    /// The name is empty or too long.
    #[error("the name must have 1 to {MAX_STATION_NAME} characters")]
    Name,
    /// Another station has the name.
    #[error("another station is named {0}")]
    NameTaken(String),
    /// The time until it clears itself is out of bounds.
    #[error("a station clears itself after {SHORTEST_IDLE} to {LONGEST_IDLE} seconds")]
    Idle,
    /// It neither lends nor takes back.
    #[error("the station must lend or take back")]
    DoesNothing,
    /// A category of patrons is gone.
    #[error("a category of patrons is gone")]
    UnknownCategory,
    /// There is no such branch.
    #[error("there is no such branch")]
    UnknownBranch,
    /// The library keeps as many stations as it may.
    #[error("there are {MAX_STATIONS} stations already")]
    TooMany,
    /// The station is gone.
    #[error("the station is gone")]
    Gone,
    /// The station changed meanwhile.
    #[error("the station changed meanwhile")]
    Stale,
    /// No station waits for this code, or its time is over.
    #[error("no station waits for this code")]
    WrongCode,
    /// The station is off, has no browser, or does not do this.
    #[error("the station does not do this")]
    NotHere,
}

/// Where a patron serves themselves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// At this station.
    Station(StationId),
    /// On a phone or computer of their own, signed in to their account (items 18 to 21).
    OwnDevice,
}

/// Something a patron does by themselves, by the rules of a self-check terminal. The audit log
/// keeps it as the command itself, and the place beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StationAct {
    /// Where.
    pub place: Place,
    /// The patron in front of it, whose loan a renewal must be; `None` for a return.
    pub patron: Option<PatronId>,
    /// What is done.
    pub command: Box<WriteCommand>,
}

impl StationAct {
    /// `command` at `place`, by `patron`.
    #[must_use]
    pub fn new(place: Place, patron: Option<PatronId>, command: CirculationCommand) -> Self {
        Self {
            place,
            patron,
            command: Box::new(WriteCommand::Circulation(command)),
        }
    }

    /// The circulation command, when a station that is as `entry` says may do it: a checkout by
    /// the patron, the renewal of a loan, or a return, at its own branch (item 5).
    #[must_use]
    pub fn allowed(&self, entry: &StationEntry) -> Option<&CirculationCommand> {
        let WriteCommand::Circulation(command) = &*self.command else {
            return None;
        };
        let may = match command {
            CirculationCommand::CheckoutAtTerminal(request) => {
                entry.lends && self.patron == Some(request.patron) && request.exception.is_none()
            }
            CirculationCommand::Renew(request) => {
                entry.lends
                    && self.patron.is_some()
                    && request.self_check
                    && !request.override_limit
                    && request.exception.is_none()
                    && request.chosen_due.is_none()
            }
            CirculationCommand::Checkin(request) => {
                entry.takes_back && request.returned.is_none() && !request.parts_checked
            }
            _ => false,
        };
        (may && entry.active && command.desk() == Some(entry.branch)).then_some(command)
    }

    /// The circulation command, when a patron may do it on their own device, at `branch`: a
    /// checkout to themselves (item 18).
    #[must_use]
    pub fn allowed_on_own_device(&self, branch: BranchId) -> Option<&CirculationCommand> {
        let WriteCommand::Circulation(command) = &*self.command else {
            return None;
        };
        let CirculationCommand::CheckoutAtTerminal(request) = command else {
            return None;
        };
        (self.patron == Some(request.patron)
            && request.exception.is_none()
            && request.desk == branch)
            .then_some(command)
    }
}

/// Why the stations could not be read or changed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StationError {
    /// The change was refused.
    #[error(transparent)]
    Refused(#[from] StationRefusal),
    /// The account may not change the stations.
    #[error("the account may not change the stations")]
    Denied,
    /// The system has no room for more commands now.
    #[error("the system is busy")]
    Busy,
    /// The storage failed.
    #[error("the stations cannot be read or kept: {0}")]
    Unavailable(String),
}

/// Port: the register of the stations, and what is done at one.
pub trait SelfService: Send + Sync {
    /// Every station, by name.
    ///
    /// # Errors
    ///
    /// Storage failures.
    fn stations(&self) -> Result<Vec<Station>, StationError>;

    /// The station whose browser keeps `key`, turned on or off.
    ///
    /// # Errors
    ///
    /// Storage failures.
    fn station_with(&self, key: &StationSecret) -> Result<Option<Station>, StationError>;

    /// Whether `patron` may read several books in one go at `station` (item 8a).
    ///
    /// # Errors
    ///
    /// Storage failures.
    fn reads_several(&self, station: StationId, patron: PatronId) -> Result<bool, StationError>;

    /// The branch where `item` would be lent to `patron` on their own device, as the library
    /// chose (item 19); `None` when it lets nobody do it, or the patron or the Item is gone.
    ///
    /// # Errors
    ///
    /// Storage failures.
    fn own_device_branch(
        &self,
        patron: PatronId,
        item: ItemId,
    ) -> Result<Option<BranchId>, StationError>;

    /// Changes the stations: as `actor`, or as the browser that gives a code.
    ///
    /// # Errors
    ///
    /// The refusal, or why storage failed.
    fn change_stations(
        &self,
        actor: Option<StaffId>,
        command: StationCommand,
    ) -> Result<StationOutput, StationError>;

    /// Whether a checkout at a station would happen, writing nothing: what it costs is asked only
    /// of a loan that nothing else stops (item 9).
    ///
    /// # Errors
    ///
    /// [`CirculationDeskError::Refused`] with the refusal it would give, or why storage failed.
    fn would_lend(&self, request: &CheckoutRequest) -> Result<(), CirculationDeskError>;

    /// Runs what a patron asked for at a station.
    ///
    /// # Errors
    ///
    /// [`CirculationDeskError::Refused`] with the refusal, or why storage failed. A station
    /// that no longer does it answers [`AtStationError::NotHere`].
    fn at_station(&self, act: StationAct) -> Result<CirculationOutput, AtStationError>;
}

/// Why something asked for at a station was not done.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AtStationError {
    /// The station is off, has no browser or does not do this any more.
    #[error("the station does not do this")]
    NotHere,
    /// The desk refused it, or could not be asked.
    #[error(transparent)]
    Desk(#[from] CirculationDeskError),
}

impl AtStationError {
    /// What the place needs to know could not be read.
    #[must_use]
    pub fn unread(error: &StationError) -> Self {
        Self::Desk(CirculationDeskError::Unavailable(error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_is_read_whatever_its_case_and_hyphen() {
        assert_eq!(
            StationSecret::of_code(" abcd-2345 "),
            StationSecret::of_code("ABCD2345")
        );
        assert_ne!(
            StationSecret::of_code("ABCD2345"),
            StationSecret::of_code("ABCD2346")
        );
    }

    #[test]
    fn a_station_has_a_name_a_time_and_something_to_do() {
        let good = StationEntry {
            name: " Entrada ".to_owned(),
            ..StationEntry::new(BranchId(1))
        };
        assert_eq!(good.checked().map(|kept| kept.name), Ok("Entrada".into()));
        for (wrong, why) in [
            (StationEntry::new(BranchId(1)), StationRefusal::Name),
            (
                StationEntry {
                    idle_seconds: 14,
                    ..good.clone()
                },
                StationRefusal::Idle,
            ),
            (
                StationEntry {
                    lends: false,
                    ..good.clone()
                },
                StationRefusal::DoesNothing,
            ),
        ] {
            assert_eq!(wrong.checked(), Err(why));
        }
    }

    #[test]
    fn a_code_never_reaches_the_log() {
        let command = StationCommand::GiveCode {
            id: StationId(1),
            name: "Entrada".to_owned(),
            code: Some(StationSecret::of_code("ABCD2345")),
        };
        assert_eq!(
            serde_json::to_string(&command).ok().as_deref(),
            Some(r#"{"GiveCode":{"id":1,"name":"Entrada"}}"#)
        );
    }
}
