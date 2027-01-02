// SPDX-License-Identifier: GPL-3.0-or-later
//! EDIFACT with vendors: the connections, the codes of the library, and the messages that
//! were received (docs/specs/acquisitions/edifact.md, items 23 to 48).
//!
//! Koha: `admin/edi_accounts.pl`, `admin/edi_ean_accounts.pl`, `acqui/edifactmsgs.pl`.

mod exchange;
mod invoice;
mod marc;
mod order;
mod quote;
mod response;
mod seen;
mod server;

use crate::vendors::VendorId;
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId};
use elzevir_edifact::{MessageKind, read};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::basket_groups::GroupId;
use crate::baskets::{BasketChangeRefusal, BasketId};
use crate::holds::HoldId;
use crate::invoices::{InvoiceChangeRefusal, InvoiceId};
use crate::order_lines::{LineChangeRefusal, LineId};
use crate::read_mark::ReadMark;
use crate::staff::{Permission, StaffId};

pub use elzevir_edifact::{EdifactError, MAX_NUMBER as MAX_ORDER_NUMBER};
pub use exchange::{
    Alone, Exchange, Fault, FaultKind, MAX_TAKEN, Outgoing, ToApply, Way, all_do, order_file_name,
};
pub use invoice::{
    CopyPrice, InvoiceLineRead, InvoiceRead, InvoiceSeen, InvoicedLine, InvoicedOrder,
};
pub use marc::{
    FindsBy, MARC_REFERENCE, MAX_ORDER_RECORDS, MAX_RULE_VALUE, MAX_RULES, MarcQuote, MarcTerms,
    OrderRule, OrderRuleId, RecordTrouble, SharedMarcTerms, StoredRule, is_marc, marc_extension,
};
pub use order::{
    BasketOrders, CopyKnown, CopyPlace, EdiOrder, EdiOrderId, Goes, LineFacts, OrderFacts,
    OrderFile, OrderNumber, OrdersBy, OrdersGo, line_of,
};
pub use quote::{
    Asks, CopyAsked, LibraryTerms, LineRecord, LineTrouble, Picked, QuoteLine, QuoteRead,
    QuoteSeen, QuotedLine, QuotedOrder, QuotedTitle, VendorRef, copies_asked,
};
pub use response::{CANCELLED, LineFate, MAX_SAID, VendorSaid, WhyNothing, kept as kept_words};
pub use seen::{Answer, LineSeen, MessageSeen, Trouble, seen};
pub use server::{
    EdiServer, EdiServers, MAX_DIRECTORY, MAX_HOST, MAX_SECRET, MAX_USER, SecretKind,
    ServerDetails, ServerKind, ServerSecret, ServerTrouble, is_taken, taken_name,
};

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
pub(crate) fn stored_code(text: &str) -> Result<String, EdiRefusal> {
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
    /// How the library's orders go by it (Koha: `orders_enabled`, `po_is_basketname`).
    #[serde(default)]
    pub orders: OrdersBy,
    /// The fund that pays the delivery of its invoices (Koha: `shipment_budget`).
    #[serde(default)]
    pub delivery_fund: Option<FundId>,
    /// What it does with nobody at the page (items 78 to 89).
    #[serde(default)]
    pub alone: Alone,
}

impl ConnectionDetails {
    /// The details as stored.
    ///
    /// # Errors
    ///
    /// The description or the code is not taken, or nothing comes from it or
    /// goes by it.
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
        if kinds.is_empty() && self.orders.go == OrdersGo::No {
            return Err(EdiRefusal::NoKind);
        }
        Ok(Self {
            description: description.to_owned(),
            code: stored_code(&self.code)?,
            alone: self.alone.checked(&kinds, self.orders.go)?,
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
    /// The connection it came by, when it is of MARC and so does not say it.
    #[serde(default)]
    pub of: Option<EdiConnectionId>,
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
            of: None,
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
    /// Says the server of a connection (item 91).
    SetServer {
        /// The connection.
        connection: EdiConnectionId,
        /// The version the person read.
        row_version: i64,
        /// What is said of it.
        details: ServerDetails,
        /// The private file with what was typed as its secret; none to keep the one there is,
        /// when it is still for that server and user (item 92).
        secret: Option<String>,
    },
    /// Takes the key of the server for the one it has (item 93).
    ConfirmKey {
        /// The connection.
        connection: EdiConnectionId,
        /// The version the person read.
        row_version: i64,
        /// The fingerprint the person saw.
        key: String,
    },
    /// Leaves a connection with no server.
    RemoveServer {
        /// The connection.
        connection: EdiConnectionId,
        /// The version the person read.
        row_version: i64,
    },
    /// Adds a rule for the MARC files of a connection, or changes one (order-files.md, item 7).
    SetRule {
        /// The connection.
        connection: EdiConnectionId,
        /// The version the person read.
        row_version: i64,
        /// The rule changed; none to add one.
        rule: Option<OrderRuleId>,
        /// What it says.
        says: OrderRule,
    },
    /// Removes a rule.
    RemoveRule {
        /// The connection.
        connection: EdiConnectionId,
        /// The version the person read.
        row_version: i64,
        /// The rule.
        rule: OrderRuleId,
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
    /// Does to the lines of the orders what a response says (item 51).
    Respond {
        /// The message.
        message: EdiMessageId,
        /// The version the person read.
        row_version: i64,
        /// What the vendor says of each line of the message, in words.
        said: Vec<String>,
    },
    /// Makes a basket of a quote (item 58).
    MakeBasket {
        /// The message.
        message: EdiMessageId,
        /// The version the person read.
        row_version: i64,
        /// What the person says of it.
        picked: Picked,
        /// What the library settled.
        terms: LibraryTerms,
    },
    /// Makes the invoice of a message and receives its lines (item 69).
    ReceiveInvoice {
        /// The message.
        message: EdiMessageId,
        /// The version the person read.
        row_version: i64,
        /// What the person says of it.
        picked: Picked,
        /// The day the copies came.
        received_on: Date,
        /// What the library settled.
        terms: LibraryTerms,
    },
    /// Makes the order of a basket (item 39).
    Order {
        /// The basket.
        basket: BasketId,
        /// Makes another one when the basket changed since the last (item 46).
        another: bool,
    },
    /// Makes the order of each basket of a closed group (item 99).
    OrderGroup {
        /// The group.
        group: GroupId,
        /// Makes another one of each basket that changed since its last.
        another: bool,
    },
    /// Does this with nobody at the page, in the name of an account (item 88).
    Alone(Box<Self>),
    /// Keeps what a round did with the files of a connection (items 83 and 85). Only the
    /// server says it.
    Exchanged {
        /// The connection.
        connection: EdiConnectionId,
        /// The orders that went.
        sent: Vec<EdiOrderId>,
        /// Everything that could not be done now.
        faults: Vec<Fault>,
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
            Self::SetServer { .. } => "edi.set_server",
            Self::ConfirmKey { .. } => "edi.confirm_key",
            Self::RemoveServer { .. } => "edi.remove_server",
            Self::SetRule { .. } => "edi.set_rule",
            Self::RemoveRule { .. } => "edi.remove_rule",
            Self::SetOwnCodes { .. } => "edi.own_codes",
            Self::Receive(_) => "edi.receive",
            Self::Stand { .. } => "edi.stand",
            Self::Respond { .. } => "edi.respond",
            Self::MakeBasket { .. } => "edi.make_basket",
            Self::ReceiveInvoice { .. } => "edi.receive_invoice",
            Self::Order { .. } => "edi.order",
            Self::OrderGroup { .. } => "edi.order_group",
            Self::Alone(command) => command.kind(),
            Self::Exchanged { .. } => "edi.exchanged",
        }
    }

    /// The permission it takes (item 24).
    #[must_use]
    pub const fn permission(&self) -> Permission {
        match self {
            Self::Connect(_)
            | Self::Change { .. }
            | Self::Remove { .. }
            | Self::SetServer { .. }
            | Self::ConfirmKey { .. }
            | Self::RemoveServer { .. }
            | Self::SetRule { .. }
            | Self::RemoveRule { .. }
            | Self::SetOwnCodes { .. }
            | Self::Exchanged { .. } => Permission::EdiConnections,
            // The writer checks who manages each basket too.
            Self::Receive(_) | Self::Stand { .. } | Self::Respond { .. } => Permission::EdiMessages,
            // That of all orders does too, and the writer checks the basket itself.
            Self::MakeBasket { .. } | Self::Order { .. } | Self::OrderGroup { .. } => {
                Permission::Orders
            }
            Self::ReceiveInvoice { .. } => Permission::ReceiveOrders,
            Self::Alone(command) => command.permission(),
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
            Self::SetServer {
                connection,
                row_version,
                details,
                secret,
            } => Self::SetServer {
                connection: *connection,
                row_version: *row_version,
                details: details.checked()?,
                secret: secret.clone(),
            },
            Self::SetRule {
                connection,
                row_version,
                rule,
                says,
            } => Self::SetRule {
                connection: *connection,
                row_version: *row_version,
                rule: *rule,
                says: says.checked()?,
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
            Self::Remove { .. }
            | Self::ConfirmKey { .. }
            | Self::RemoveServer { .. }
            | Self::RemoveRule { .. }
            | Self::Receive(_)
            | Self::Stand { .. }
            | Self::Respond { .. }
            | Self::MakeBasket { .. }
            | Self::ReceiveInvoice { .. }
            | Self::Order { .. }
            | Self::OrderGroup { .. }
            | Self::Alone(_)
            | Self::Exchanged { .. } => self.clone(),
        })
    }
}

/// The codes as stored: one for each branch, and none of them twice.
fn own_codes(codes: &[OwnCode]) -> Result<Vec<OwnCode>, EdiRefusal> {
    let mut checked: Vec<OwnCode> = Vec::with_capacity(codes.len());
    for own in codes {
        let own = OwnCode {
            branch: own.branch,
            code: stored_code(&own.code)?,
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
    /// A response was applied to the orders.
    Responded {
        /// The message.
        message: EdiMessageId,
        /// The baskets with a line that changed.
        baskets: Vec<BasketId>,
        /// How many lines were cancelled.
        cancelled: usize,
        /// How many have what the vendor said of them.
        noted: usize,
        /// How many lines of the message did nothing.
        nothing: usize,
        /// How many copies of the lines cancelled could not be deleted.
        copies_kept: usize,
    },
    /// A basket was made of a quote.
    BasketMade {
        /// The message.
        message: EdiMessageId,
        /// The basket.
        basket: BasketId,
        /// Its lines.
        lines: Vec<LineId>,
        /// The records they are of.
        records: Vec<InstanceId>,
        /// How many of them were made.
        made: usize,
    },
    /// An invoice was made of a message, and its lines received.
    InvoiceMade {
        /// The message.
        message: EdiMessageId,
        /// The invoice.
        invoice: InvoiceId,
        /// The lines received.
        lines: Vec<LineId>,
        /// How many copies.
        copies: usize,
        /// The Items received.
        items: Vec<ItemId>,
        /// The holds of who suggested the purchases.
        holds: Vec<HoldId>,
    },
    /// The order of a basket was made, or is the same as the last one.
    Ordered {
        /// The basket.
        basket: BasketId,
        /// The order.
        order: EdiOrderId,
        /// Whether it was made before.
        again: bool,
        /// How many of its titles have no number (item 42).
        unnumbered: usize,
    },
    /// The orders of the baskets of a group were made, or are the same as the last ones.
    GroupOrdered(Vec<GroupOrdered>),
}

/// The order of a basket of a group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroupOrdered {
    /// The basket.
    pub basket: BasketId,
    /// Whether it was made before.
    pub again: bool,
    /// How many of its titles have no number (item 42).
    pub unnumbered: usize,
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
    /// The name of the folder is too long, or is none.
    #[error(
        "the folder has 1 to {} letters, digits, `-` or `_`",
        exchange::MAX_FOLDER
    )]
    BadFolder,
    /// Another connection has the folder.
    #[error("the connection {0} has the folder")]
    FolderTaken(String),
    /// Files go by a folder or by a server, and not by both (item 91).
    #[error("files go by a folder or by a server")]
    FolderAndServer,
    /// The address is none of a server.
    #[error("the address of a server has 1 to {MAX_HOST} letters, digits, `-`, `.` or `:`")]
    BadHost,
    /// The user is empty, too long, or has more than one line.
    #[error("the user has 1 to {MAX_USER} characters")]
    BadUser,
    /// A directory is too long, or has more than one line.
    #[error("a directory has at most {MAX_DIRECTORY} characters")]
    BadDirectory,
    /// FTP knows no keys.
    #[error("a private key is for SFTP alone")]
    KeyWithoutSftp,
    /// What was typed is not a password, or not a private key.
    #[error("the password or the key is not one")]
    BadSecret,
    /// The connection has no server.
    #[error("the connection has no server")]
    NoServer,
    /// What should be a field and a subfield is not.
    #[error("a field is written as 949$a")]
    BadField,
    /// A rule has the field without the value, the value without the field, or one too long.
    #[error("the field and the value go together, with at most {MAX_RULE_VALUE} characters")]
    BadRuleValue,
    /// The connection has no such rule.
    #[error("there is no such rule")]
    UnknownRule,
    /// There are too many rules.
    #[error("at most {MAX_RULES} rules a connection")]
    TooManyRules,
    /// Nobody said whose the MARC file is.
    #[error("a MARC file does not say whose it is")]
    MarcOfWhom,
    /// The file has no MARC record that can be read.
    #[error("the file has no MARC record")]
    NoRecords,
    /// The file has too many records.
    #[error("at most {MAX_ORDER_RECORDS} records a file")]
    TooManyRecords,
    /// A code, or a branch, is there twice among those of the library.
    #[error("the code {0} or its branch is there twice")]
    CodeTwice(String),
    /// There is no such vendor.
    #[error("there is no such vendor")]
    UnknownVendor,
    /// There is no such branch.
    #[error("there is no such branch")]
    UnknownBranch,
    /// There is no such fund.
    #[error("there is no such fund")]
    UnknownFund,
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
    /// The message is not the response to an order.
    #[error("the message is not a response")]
    NotAResponse,
    /// The message is a test.
    #[error("the message is a test")]
    IsTest,
    /// The message was applied to the orders before.
    #[error("the message was applied to the orders")]
    Applied,
    /// The message waits no more.
    #[error("the message does not wait")]
    NotWaiting,
    /// No line of the message does anything.
    #[error("no line of the message changes an order")]
    NothingToApply,
    /// Somebody else manages a basket it would change.
    #[error("somebody else manages the basket {}", .0.0)]
    BasketNotYours(BasketId),
    /// The message is not a quote.
    #[error("the message is not a quote")]
    NotAQuote,
    /// The message is not an invoice that stands (item 76).
    #[error("the message is not an invoice that stands")]
    NotAnInvoice,
    /// The registry does not offer the currency of the message.
    #[error("the currency {0} is not offered")]
    CurrencyNotOffered(String),
    /// A line that was picked cannot be applied.
    #[error("line {0} cannot be applied: {1}")]
    LineInTrouble(usize, LineTrouble),
    /// The basket was refused.
    #[error(transparent)]
    Basket(BasketChangeRefusal),
    /// An order line was refused, of this line of the message, from 1.
    #[error("line {0}: {1}")]
    OrderLine(usize, LineChangeRefusal),
    /// The invoice was refused.
    #[error(transparent)]
    Invoice(InvoiceChangeRefusal),
    /// Receiving a line was refused, of this line of the message, from 1.
    #[error("line {0}: {1}")]
    Receipt(usize, InvoiceChangeRefusal),
    /// Another connection takes the orders of the vendor (item 37).
    #[error("the orders of the vendor go by the connection {0}")]
    OrdersTaken(String),
    /// No connection that is on takes the orders of the vendor.
    #[error("no connection takes the orders of the vendor")]
    NoOrdersConnection,
    /// There is no such basket.
    #[error("there is no such basket")]
    UnknownBasket,
    /// Somebody else manages the basket.
    #[error("somebody else manages the basket")]
    NotYours,
    /// The basket is open.
    #[error("the basket is open")]
    BasketOpen,
    /// No line of the basket waits to be received.
    #[error("no line of the basket is ordered")]
    NothingOrdered,
    /// Neither the branch that pays nor the whole library has a code.
    #[error("the library has no code for the basket")]
    NoOwnCode,
    /// The lines have more than one currency.
    #[error("the lines have more than one currency")]
    MixedCurrencies,
    /// The name of the basket has no room as a number.
    #[error("the name of the basket is too long for a number")]
    NameTooLong,
    /// Another basket of the vendor has the name.
    #[error("the basket {} has the same name", .0.0)]
    NameTaken(BasketId),
    /// There is no such group of baskets.
    #[error("there is no such group of baskets")]
    UnknownGroup,
    /// The group of baskets is open.
    #[error("the group of baskets is open")]
    GroupOpen,
    /// The order of a basket of the group was refused, and with it those of all.
    #[error("the basket {number}: {1}", number = .0.0)]
    OfBasket(BasketId, Box<Self>),
    /// The last order made of the basket says other things.
    #[error("the basket changed since its last order")]
    OrderChanged,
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
    /// In whose name its messages are applied by themselves (item 88).
    pub in_name_of: Option<String>,
    /// Its files go by a server (item 91).
    pub by_server: bool,
    /// What could not be done at the last round (item 85).
    pub faults: Vec<Fault>,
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
    /// It is a file of MARC records, and not a message of EDIFACT (order-files.md).
    pub marc: bool,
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
    /// It was applied to the orders.
    pub applied: bool,
    /// What applying it made, while it is there.
    pub made: Option<Made>,
}

/// What applying a message made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Made {
    /// A basket, of a quote.
    Basket(BasketId),
    /// An invoice.
    Invoice(InvoiceId),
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

    /// The rules of a connection for its MARC files, in the order they take them.
    ///
    /// # Errors
    ///
    /// [`EdiError::Unavailable`] when storage fails.
    fn order_rules(&self, connection: EdiConnectionId) -> Result<Vec<StoredRule>, EdiError>;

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

    /// What each line of a response does to the orders, in the order of the message; empty for
    /// another kind of message.
    ///
    /// # Errors
    ///
    /// [`EdiError::Unavailable`] when storage fails.
    fn fates(&self, id: EdiMessageId) -> Result<Vec<LineFate>, EdiError>;

    /// What applying a quote does, for the staff account `actor` and with what was `picked`;
    /// `None` for another kind of message.
    ///
    /// # Errors
    ///
    /// [`EdiError::Unavailable`] when storage fails.
    fn quote(
        &self,
        id: EdiMessageId,
        actor: StaffId,
        picked: &Picked,
        terms: &LibraryTerms,
    ) -> Result<Option<QuoteSeen>, EdiError>;

    /// What applying an invoice does, as [`Self::quote`].
    ///
    /// # Errors
    ///
    /// [`EdiError::Unavailable`] when storage fails.
    fn invoice(
        &self,
        id: EdiMessageId,
        picked: &Picked,
        terms: &LibraryTerms,
    ) -> Result<Option<InvoiceSeen>, EdiError>;

    /// The name and the bytes of the file a message came in.
    ///
    /// # Errors
    ///
    /// [`EdiError::Unavailable`] when storage fails.
    fn file_of(&self, id: EdiMessageId) -> Result<Option<(String, Vec<u8>)>, EdiError>;

    /// What was made of the orders of a basket.
    ///
    /// # Errors
    ///
    /// [`EdiError::Unavailable`] when storage fails.
    fn basket_orders(&self, basket: BasketId) -> Result<BasketOrders, EdiError>;

    /// The name and the bytes of an order made of `basket`.
    ///
    /// # Errors
    ///
    /// [`EdiError::Unavailable`] when storage fails.
    fn order_file(
        &self,
        basket: BasketId,
        order: EdiOrderId,
    ) -> Result<Option<(String, Vec<u8>)>, EdiError>;

    /// The connections that are on and whose files go by a folder or by a server, with what waits to go; none
    /// while the module is off.
    ///
    /// # Errors
    ///
    /// [`EdiError::Unavailable`] when storage fails.
    fn exchanges(&self) -> Result<Vec<Exchange>, EdiError>;

    /// The messages to apply by themselves, if nothing in them is for a person to look over,
    /// the oldest first; none while the module is off.
    ///
    /// # Errors
    ///
    /// [`EdiError::Unavailable`] when storage fails.
    fn to_apply(&self) -> Result<Vec<ToApply>, EdiError>;

    /// Does what `command` says, for the server itself.
    ///
    /// # Errors
    ///
    /// As [`Self::change_edi`].
    fn change_edi_by_itself(&self, command: EdiCommand) -> Result<EdiOutput, EdiError>;

    /// Does what `command` says, for the staff account `actor`.
    ///
    /// # Errors
    ///
    /// [`EdiError::Refused`] says why it did not happen.
    fn change_edi(&self, actor: StaffId, command: EdiCommand) -> Result<EdiOutput, EdiError>;
}

#[cfg(test)]
mod tests;
