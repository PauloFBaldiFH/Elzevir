// SPDX-License-Identifier: GPL-3.0-or-later
//! EDIFACT with vendors: the connections, the codes of the library, and the messages that
//! were received (docs/specs/acquisitions/edifact.md, items 23 to 36).
//!
//! Koha: `admin/edi_accounts.pl`, `admin/edi_ean_accounts.pl`, `acqui/edifactmsgs.pl`.

mod seen;

use crate::vendors::VendorId;
use elzevir_domain::catalog::BranchId;
use elzevir_edifact::{MessageKind, read};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::read_mark::ReadMark;
use crate::staff::{Permission, StaffId};

pub use elzevir_edifact::EdifactError;
pub use seen::{Answer, LineSeen, MessageSeen, Trouble, seen};

/// The most connections a library keeps.
pub const MAX_CONNECTIONS: usize = 200;
/// Most characters of the description of one.
pub const MAX_DESCRIPTION: usize = 100;
/// Most characters of a code, as the header of an interchange has room for.
pub const MAX_CODE: usize = 35;
/// Most characters of the reason a message is set aside for.
pub const MAX_REASON: usize = 500;
/// Most characters kept of the name of a file.
pub const MAX_FILE_NAME: usize = 200;
/// The most messages of one file.
pub const MAX_MESSAGES: usize = 1_000;
/// The largest file read.
pub const MAX_FILE: usize = elzevir_edifact::MAX_BYTES;
/// Messages on one page of the list.
pub const MESSAGE_PAGE_SIZE: usize = 50;

/// A connection with a vendor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct EdiConnectionId(pub i64);

/// A message that was received.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct EdiMessageId(pub i64);

/// Who gives a code (item 25).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GivenBy {
    /// EAN International, now GS1.
    Ean,
    /// The agency of the Standard Address Number.
    San,
    /// The vendor.
    Vendor,
    /// The library.
    Library,
}

impl GivenBy {
    /// Each of them, in the order offered.
    pub const ALL: [Self; 4] = [Self::Ean, Self::San, Self::Vendor, Self::Library];

    /// As the header of an interchange says it.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Ean => "14",
            Self::San => "31B",
            Self::Vendor => "91",
            Self::Library => "92",
        }
    }

    /// The one of `code`.
    #[must_use]
    pub fn of(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.code() == code)
    }
}

/// What a message that is received is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EdiKind {
    /// What the vendor offers.
    Quote,
    /// What it answers to an order.
    Response,
    /// What it charges for.
    Invoice,
}

impl EdiKind {
    /// Each of them, in the order of a purchase.
    pub const ALL: [Self; 3] = [Self::Quote, Self::Response, Self::Invoice];

    /// As it is stored, and as Fluent keys use it.
    #[must_use]
    pub const fn stored(self) -> &'static str {
        match self {
            Self::Quote => "quote",
            Self::Response => "response",
            Self::Invoice => "invoice",
        }
    }

    /// The one stored as `text`.
    #[must_use]
    pub fn of(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.stored() == text)
    }

    /// The kind, and the code of the message when a library does not receive such.
    fn received(kind: &MessageKind) -> Result<Self, &str> {
        match kind {
            MessageKind::Quote => Ok(Self::Quote),
            MessageKind::OrderResponse => Ok(Self::Response),
            MessageKind::Invoice => Ok(Self::Invoice),
            MessageKind::Order => Err("ORDERS"),
            MessageKind::Other(code) => Err(code),
        }
    }
}

/// A code as stored: no space around, and nothing in it that an interchange has no room for.
fn code(text: &str) -> Result<String, EdiRefusal> {
    let text = text.trim();
    let fits = (1..=MAX_CODE).contains(&text.chars().count());
    if fits && text.chars().all(|one| one.is_ascii_graphic()) {
        Ok(text.to_owned())
    } else {
        Err(EdiRefusal::BadCode)
    }
}

/// What the library says of a connection (item 25).
///
/// Koha: `vendor_edi_accounts`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectionDetails {
    /// What the staff call it.
    pub description: String,
    /// The vendor.
    pub vendor: VendorId,
    /// The vendor's code (Koha: `san`).
    pub code: String,
    /// Who gives it (Koha: `id_code_qualifier`).
    pub given_by: GivenBy,
    /// The messages that come from it (Koha: `quotes_enabled`, `responses_enabled`,
    /// `invoices_enabled`).
    pub kinds: Vec<EdiKind>,
    /// Whether it is on.
    pub on: bool,
}

impl ConnectionDetails {
    /// The details as stored.
    ///
    /// # Errors
    ///
    /// The description or the code is not taken, or nothing comes from it.
    pub fn checked(&self) -> Result<Self, EdiRefusal> {
        let description = self.description.trim();
        let length = description.chars().count();
        if !(1..=MAX_DESCRIPTION).contains(&length) || description.chars().any(char::is_control) {
            return Err(EdiRefusal::BadDescription);
        }
        let kinds: Vec<EdiKind> = EdiKind::ALL
            .into_iter()
            .filter(|kind| self.kinds.contains(kind))
            .collect();
        if kinds.is_empty() {
            return Err(EdiRefusal::NoKind);
        }
        Ok(Self {
            description: description.to_owned(),
            code: code(&self.code)?,
            kinds,
            ..*self
        })
    }
}

/// A code a vendor knows the library by (item 28).
///
/// Koha: `edifact_ean`
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct OwnCode {
    /// The branch; none for the whole library.
    pub branch: Option<BranchId>,
    /// The code.
    pub code: String,
    /// Who gives it, as [`GivenBy::code`] says it.
    pub given_by: String,
}

/// The mark of the codes of the library, in whatever order they come.
#[must_use]
pub fn own_codes_mark(codes: &[OwnCode]) -> ReadMark {
    let mut codes: Vec<&OwnCode> = codes.iter().collect();
    codes.sort();
    ReadMark::of(&codes)
}

/// A message found in a file, with what it is known by (item 31).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundMessage {
    /// The interchange it is in, from 0.
    pub interchange_at: u32,
    /// Its place there, from 0.
    pub message_at: u32,
    /// The code of who sent it.
    pub sender: String,
    /// The number of the interchange.
    pub interchange: String,
    /// Its own number there.
    pub reference: String,
    /// What it is for, or its code when a library does not receive such.
    pub kind: Result<EdiKind, String>,
    /// The number of the document.
    pub number: String,
    /// The library's order it names.
    pub order_number: Option<String>,
    /// How many lines it has.
    pub lines: u32,
    /// How many things do not add up in it, or in its interchange.
    pub warnings: u32,
    /// Its sender marked it as a test.
    pub test: bool,
}

/// A file to keep, with what was found in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceivedFile {
    /// Its name.
    pub name: String,
    /// The file. The audit log does not keep it (item 35).
    #[serde(skip)]
    pub bytes: Vec<u8>,
    /// Its messages.
    pub messages: Vec<FoundMessage>,
}

impl ReceivedFile {
    /// Reads `bytes` whole (item 29).
    ///
    /// # Errors
    ///
    /// [`EdiRefusal::Unreadable`] says what is wrong with it, and
    /// [`EdiRefusal::TooManyMessages`] that it has more than are taken.
    pub fn read(name: &str, bytes: Vec<u8>) -> Result<Self, EdiRefusal> {
        let interchanges = read(&bytes).map_err(EdiRefusal::Unreadable)?;
        let count = |length: usize| u32::try_from(length).unwrap_or(u32::MAX);
        let mut messages = Vec::new();
        for (interchange_at, interchange) in (0..).zip(&interchanges) {
            for (message_at, message) in (0..).zip(&interchange.messages) {
                messages.push(FoundMessage {
                    interchange_at,
                    message_at,
                    sender: interchange.sender.code.clone(),
                    interchange: interchange.reference.clone(),
                    reference: message.reference.clone(),
                    kind: EdiKind::received(&message.kind).map_err(str::to_owned),
                    number: message.number.clone(),
                    order_number: message.order_number().map(str::to_owned),
                    lines: count(message.lines.len()),
                    warnings: count(interchange.warnings.len() + message.warnings.len()),
                    test: interchange.test,
                });
            }
        }
        if messages.len() > MAX_MESSAGES {
            return Err(EdiRefusal::TooManyMessages);
        }
        let name = name.chars().filter(|one| !one.is_control());
        Ok(Self {
            name: name.take(MAX_FILE_NAME).collect(),
            bytes,
            messages,
        })
    }
}

/// A change of the connections, of the codes of the library, or of the messages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EdiCommand {
    /// Adds a connection.
    Connect(ConnectionDetails),
    /// Changes one.
    Change {
        /// The connection.
        connection: EdiConnectionId,
        /// The version the change was made over.
        row_version: i64,
        /// What is said of it.
        details: ConnectionDetails,
    },
    /// Removes one that has no message (item 27).
    Remove {
        /// The connection.
        connection: EdiConnectionId,
        /// The version the person read.
        row_version: i64,
    },
    /// Leaves the library with these codes (item 28).
    SetOwnCodes {
        /// Every code it is left with.
        codes: Vec<OwnCode>,
        /// What the form had read.
        read: ReadMark,
    },
    /// Keeps what a file brings (items 29 to 31).
    Receive(ReceivedFile),
    /// Says how a message stands (item 34).
    Stand {
        /// The message.
        message: EdiMessageId,
        /// The version the person read.
        row_version: i64,
        /// How it stands now.
        standing: Standing,
    },
}

/// How a message stands (item 34).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Standing {
    /// Nobody said what was done with it.
    Waiting,
    /// It was dealt with.
    Done,
    /// It is not to be used, for this reason.
    SetAside(String),
}

impl Standing {
    /// As it is stored, without the reason.
    #[must_use]
    pub const fn stored(&self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Done => "done",
            Self::SetAside(_) => "set_aside",
        }
    }

    /// Why the message is not to be used.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::SetAside(reason) => Some(reason),
            Self::Waiting | Self::Done => None,
        }
    }
}

impl EdiCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Connect(_) => "edi.connect",
            Self::Change { .. } => "edi.change",
            Self::Remove { .. } => "edi.remove",
            Self::SetOwnCodes { .. } => "edi.own_codes",
            Self::Receive(_) => "edi.receive",
            Self::Stand { .. } => "edi.stand",
        }
    }

    /// The permission it takes (item 24).
    #[must_use]
    pub const fn permission(&self) -> Permission {
        match self {
            Self::Connect(_)
            | Self::Change { .. }
            | Self::Remove { .. }
            | Self::SetOwnCodes { .. } => Permission::EdiConnections,
            Self::Receive(_) | Self::Stand { .. } => Permission::EdiMessages,
        }
    }

    /// The command with what is stored as it is stored.
    ///
    /// # Errors
    ///
    /// Something typed is not taken.
    pub fn checked(&self) -> Result<Self, EdiRefusal> {
        Ok(match self {
            Self::Connect(details) => Self::Connect(details.checked()?),
            Self::Change {
                connection,
                row_version,
                details,
            } => Self::Change {
                connection: *connection,
                row_version: *row_version,
                details: details.checked()?,
            },
            Self::SetOwnCodes { codes, read } => Self::SetOwnCodes {
                codes: own_codes(codes)?,
                read: read.clone(),
            },
            Self::Stand {
                message,
                row_version,
                standing: Standing::SetAside(reason),
            } => {
                let reason = reason.trim();
                if !(1..=MAX_REASON).contains(&reason.chars().count()) {
                    return Err(EdiRefusal::BadReason);
                }
                Self::Stand {
                    message: *message,
                    row_version: *row_version,
                    standing: Standing::SetAside(reason.to_owned()),
                }
            }
            Self::Remove { .. } | Self::Receive(_) | Self::Stand { .. } => self.clone(),
        })
    }
}

/// The codes as stored: one for each branch, and none of them twice.
fn own_codes(codes: &[OwnCode]) -> Result<Vec<OwnCode>, EdiRefusal> {
    let mut checked: Vec<OwnCode> = Vec::with_capacity(codes.len());
    for own in codes {
        let own = OwnCode {
            branch: own.branch,
            code: code(&own.code)?,
            given_by: GivenBy::of(&own.given_by)
                .ok_or(EdiRefusal::BadCode)?
                .code()
                .to_owned(),
        };
        let twice = |other: &OwnCode| {
            other.branch == own.branch || other.code.eq_ignore_ascii_case(&own.code)
        };
        if checked.iter().any(twice) {
            return Err(EdiRefusal::CodeTwice(own.code));
        }
        checked.push(own);
    }
    Ok(checked)
}

/// A message of a file that was not kept, and why (item 30).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftOut {
    /// The number of the document, or that of the message when it has none.
    pub number: String,
    /// Why.
    pub why: WhyLeftOut,
}

/// Why a message was not kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WhyLeftOut {
    /// No connection has the code of its sender.
    UnknownSender(String),
    /// The connection is off.
    ConnectionOff(String),
    /// Its kind does not come from the connection.
    NotFromIt(EdiKind),
    /// It is of a kind a library does not receive.
    OtherKind(String),
    /// It came before.
    CameBefore(Date),
}

/// What a command did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EdiOutput {
    /// A connection was added, changed or removed.
    Connection(EdiConnectionId),
    /// The codes of the library were saved.
    OwnCodes,
    /// A file was received.
    Received {
        /// The messages kept.
        kept: Vec<EdiMessageId>,
        /// The ones left out.
        left: Vec<LeftOut>,
    },
    /// How a message stands was said.
    Message(EdiMessageId),
}

/// Why something was not done.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EdiRefusal {
    /// The description is empty, too long, or has more than one line.
    #[error("the description has 1 to {MAX_DESCRIPTION} characters")]
    BadDescription,
    /// A code is empty, too long, or has a space or an accent.
    #[error("a code has 1 to {MAX_CODE} letters, digits or marks")]
    BadCode,
    /// Nothing comes from the connection.
    #[error("no kind of message comes from the connection")]
    NoKind,
    /// There are too many connections.
    #[error("at most {MAX_CONNECTIONS} connections")]
    TooManyConnections,
    /// Another connection has the code.
    #[error("the connection {0} has the code")]
    CodeTaken(String),
    /// A code, or a branch, is there twice among those of the library.
    #[error("the code {0} or its branch is there twice")]
    CodeTwice(String),
    /// There is no such vendor.
    #[error("there is no such vendor")]
    UnknownVendor,
    /// There is no such branch.
    #[error("there is no such branch")]
    UnknownBranch,
    /// There is no such connection.
    #[error("there is no such connection")]
    UnknownConnection,
    /// Somebody changed it since it was read.
    #[error("changed by someone else")]
    Stale,
    /// The connection has messages.
    #[error("the connection has {0} messages")]
    HasMessages(u64),
    /// The file cannot be read.
    #[error(transparent)]
    Unreadable(#[from] EdifactError),
    /// The file has too many messages.
    #[error("at most {MAX_MESSAGES} messages a file")]
    TooManyMessages,
    /// Nothing of the file was kept.
    #[error("no message of the file was kept")]
    NothingToKeep(Vec<LeftOut>),
    /// There is no such message.
    #[error("there is no such message")]
    UnknownMessage,
    /// The reason is empty or too long.
    #[error("the reason has 1 to {MAX_REASON} characters")]
    BadReason,
    /// The message stands so already.
    #[error("the message already stands so")]
    StandsSo,
}

/// A connection on the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdiConnection {
    /// The connection.
    pub id: EdiConnectionId,
    /// Its version.
    pub row_version: i64,
    /// What is said of it.
    pub details: ConnectionDetails,
    /// The name of the vendor.
    pub vendor_name: String,
    /// How many messages came from it.
    pub messages: u64,
}

/// A message on the list (item 32).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdiMessage {
    /// The message.
    pub id: EdiMessageId,
    /// Its version.
    pub row_version: i64,
    /// The connection it came from.
    pub connection: EdiConnectionId,
    /// The vendor.
    pub vendor: VendorId,
    /// The name of the vendor.
    pub vendor_name: String,
    /// What it is for.
    pub kind: EdiKind,
    /// The number of the document.
    pub number: String,
    /// The library's order it names.
    pub order_number: Option<String>,
    /// How many lines it has.
    pub lines: u64,
    /// How many things do not add up.
    pub warnings: u64,
    /// Its sender marked it as a test.
    pub test: bool,
    /// The name of the file it came in.
    pub file_name: String,
    /// The day it came.
    pub received_on: Date,
    /// How it stands.
    pub standing: Standing,
}

/// A page of messages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdiMessagePage {
    /// The messages of the page.
    pub rows: Vec<EdiMessage>,
    /// How many stand so.
    pub total: usize,
}

/// The connections or the messages could not be read or changed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EdiError {
    /// It was refused.
    #[error(transparent)]
    Refused(#[from] EdiRefusal),
    /// The account may not do it.
    #[error("not permitted")]
    Denied,
    /// The writer queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("EDIFACT unavailable: {0}")]
    Unavailable(String),
}

/// Port: EDIFACT with vendors. The store implements it.
pub trait Edi: Send + Sync {
    /// The connections, by the name of the vendor and the description.
    ///
    /// # Errors
    ///
    /// [`EdiError::Unavailable`] when storage fails.
    fn connections(&self) -> Result<Vec<EdiConnection>, EdiError>;

    /// The codes of the library: that of the whole of it first, then by branch.
    ///
    /// # Errors
    ///
    /// [`EdiError::Unavailable`] when storage fails.
    fn own_codes(&self) -> Result<Vec<OwnCode>, EdiError>;

    /// The messages that stand as `standing`, one of [`Standing::stored`], the newest first,
    /// from the one at `offset`, at most [`MESSAGE_PAGE_SIZE`].
    ///
    /// # Errors
    ///
    /// [`EdiError::Unavailable`] when storage fails.
    fn messages(&self, standing: &'static str, offset: usize) -> Result<EdiMessagePage, EdiError>;

    /// A message with what its file says of it; `None` when there is no such message.
    ///
    /// # Errors
    ///
    /// [`EdiError::Unavailable`] when storage fails.
    fn message(&self, id: EdiMessageId) -> Result<Option<(EdiMessage, MessageSeen)>, EdiError>;

    /// The name and the bytes of the file a message came in.
    ///
    /// # Errors
    ///
    /// [`EdiError::Unavailable`] when storage fails.
    fn file_of(&self, id: EdiMessageId) -> Result<Option<(String, Vec<u8>)>, EdiError>;

    /// Does what `command` says, for the staff account `actor`.
    ///
    /// # Errors
    ///
    /// [`EdiError::Refused`] says why it did not happen.
    fn change_edi(&self, actor: StaffId, command: EdiCommand) -> Result<EdiOutput, EdiError>;
}

#[cfg(test)]
mod tests;
