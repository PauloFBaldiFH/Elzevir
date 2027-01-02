// SPDX-License-Identifier: GPL-3.0-or-later
//! Files that come and go by themselves, and messages applied with nobody at the page
//! (docs/specs/acquisitions/edifact.md, items 78 to 90).
//!
//! Koha: `misc/cronjobs/edi_cron.pl`, `Koha/Edifact/Transport.pm`.

use serde::{Deserialize, Serialize};

use super::{
    BasketId, EdiCommand, EdiConnectionId, EdiKind, EdiMessageId, EdiOrderId, EdiRefusal,
    InvoiceSeen, LineFate, OrdersGo, QuoteSeen,
};
use crate::staff::StaffId;

/// Most characters of the name of a folder.
pub(super) const MAX_FOLDER: usize = 50;
/// The most files taken from a folder at once (item 81).
pub const MAX_TAKEN: usize = 200;

/// What a connection does with nobody at the page.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alone {
    /// The folder its files come and go by; none for by hand (item 78).
    #[serde(default)]
    pub folder: Option<String>,
    /// The kinds of message applied by themselves (item 86).
    #[serde(default)]
    pub applies: Vec<EdiKind>,
    /// The order of the basket of a quote is made too (item 89; Koha: `auto_orders`).
    #[serde(default)]
    pub orders: bool,
}

impl Alone {
    /// As stored, for a connection that brings `kinds` and whose orders `go` so.
    ///
    /// # Errors
    ///
    /// The name of the folder is not taken.
    pub(super) fn checked(&self, kinds: &[EdiKind], go: OrdersGo) -> Result<Self, EdiRefusal> {
        let folder = match self.folder.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(name) if is_folder(name) => Some(name.to_owned()),
            Some(_) => return Err(EdiRefusal::BadFolder),
        };
        let applies: Vec<EdiKind> = (kinds.iter().copied())
            .filter(|kind| self.applies.contains(kind))
            .collect();
        Ok(Self {
            folder,
            orders: self.orders && go != OrdersGo::No && applies.contains(&EdiKind::Quote),
            applies,
        })
    }
}

/// Whether `name` is that of a folder: nothing that leads anywhere else.
fn is_folder(name: &str) -> bool {
    name.len() <= MAX_FOLDER
        && (name.bytes()).all(|one| one.is_ascii_alphanumeric() || matches!(one, b'-' | b'_'))
}

/// What could not be done at a round (item 85).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum FaultKind {
    /// The folder cannot be opened.
    NoFolder,
    /// A file cannot be opened.
    NotOpened,
    /// A file is too large, or has too many messages.
    TooLarge,
    /// A file cannot be read whole as EDIFACT.
    Unreadable,
    /// A message of a file is not kept.
    NotKept,
    /// A file that was taken cannot leave where it came.
    NotMoved,
    /// An order cannot be written.
    NotWritten,
    /// In whose name messages are applied cannot do it.
    MayNot,
    /// The server does not answer.
    Silent,
    /// Nobody confirmed the key of the server.
    Key,
    /// The server does not let the library in.
    User,
    /// The server has no files for the library.
    NoFiles,
    /// The directory files are taken from is not there.
    TakesFrom,
    /// The directory orders are put in is not there.
    PutsIn,
    /// The directory has too many files.
    TooMany,
    /// The password or the key has to be typed again.
    NoSecret,
}

impl FaultKind {
    /// Each of them.
    pub const ALL: [Self; 16] = [
        Self::NoFolder,
        Self::NotOpened,
        Self::TooLarge,
        Self::Unreadable,
        Self::NotKept,
        Self::NotMoved,
        Self::NotWritten,
        Self::MayNot,
        Self::Silent,
        Self::Key,
        Self::User,
        Self::NoFiles,
        Self::TakesFrom,
        Self::PutsIn,
        Self::TooMany,
        Self::NoSecret,
    ];

    /// As it is stored, and as Fluent keys use it.
    #[must_use]
    pub const fn stored(self) -> &'static str {
        match self {
            Self::NoFolder => "no-folder",
            Self::NotOpened => "not-opened",
            Self::TooLarge => "too-large",
            Self::Unreadable => "unreadable",
            Self::NotKept => "not-kept",
            Self::NotMoved => "not-moved",
            Self::NotWritten => "not-written",
            Self::MayNot => "may-not",
            Self::Silent => "silent",
            Self::Key => "key",
            Self::User => "user",
            Self::NoFiles => "no-files",
            Self::TakesFrom => "takes-from",
            Self::PutsIn => "puts-in",
            Self::TooMany => "too-many",
            Self::NoSecret => "no-secret",
        }
    }

    /// The one stored as `text`.
    #[must_use]
    pub fn of(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.stored() == text)
    }
}

/// What could not be done, and with which file.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Fault {
    /// The name of the file; empty when it is of none.
    pub file: String,
    /// What.
    pub kind: FaultKind,
}

/// An order that waits to go (item 83).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outgoing {
    /// The order.
    pub order: EdiOrderId,
    /// Its basket.
    pub basket: BasketId,
    /// The file.
    pub bytes: Vec<u8>,
}

impl Outgoing {
    /// The name of its file.
    ///
    /// Koha: `Koha::Edifact::Order::filename`
    #[must_use]
    pub fn file_name(&self) -> String {
        order_file_name(self.basket, self.order)
    }
}

/// The name of the file of `order`, of `basket`.
///
/// Koha: `Koha::Edifact::Order::filename`
#[must_use]
pub fn order_file_name(basket: BasketId, order: EdiOrderId) -> String {
    format!("ordr{}-{}.CEP", basket.0, order.0)
}

/// Where the files of a connection come and go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Way {
    /// By this folder (item 78).
    Folder(String),
    /// By its server (item 91).
    Server,
}

/// A connection whose files do not go by hand, with what waits to go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exchange {
    /// The connection.
    pub connection: EdiConnectionId,
    /// Where its files come and go.
    pub way: Way,
    /// The orders, the oldest first.
    pub orders: Vec<Outgoing>,
}

/// A message that waits and is of a kind its connection applies by itself (item 87).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToApply {
    /// The message.
    pub message: EdiMessageId,
    /// Its version.
    pub row_version: i64,
    /// What it is for.
    pub kind: EdiKind,
    /// The connection it came from.
    pub connection: EdiConnectionId,
    /// In whose name.
    pub in_name_of: StaffId,
    /// The order of the basket it makes is made too.
    pub orders: bool,
}

impl EdiCommand {
    /// The command as Elzevir does it by itself, in the name of somebody (item 88).
    #[must_use]
    pub fn alone(self) -> Self {
        Self::Alone(Box::new(self))
    }
}

impl QuoteSeen {
    /// Whether nothing is left for a person to look over (item 87).
    #[must_use]
    pub fn is_clear(&self) -> bool {
        !self.lines.is_empty()
            && self.bad_currency.is_none()
            && self.namesake.is_none()
            && !self.no_rule
            && !(self.asks.fund || self.asks.branch || self.asks.policy)
            && (self.lines.iter()).all(|line| line.orders.is_ok() && line.unknown.is_empty())
    }
}

impl InvoiceSeen {
    /// Whether nothing is left for a person to look over (item 87).
    #[must_use]
    pub fn is_clear(&self) -> bool {
        !self.lines.is_empty()
            && self.counts
            && self.bad_currency.is_none()
            && self.namesake.is_none()
            && !(self.asks.branch || self.asks.policy)
            && self.lines.iter().all(|line| {
                line.trouble.is_none() && line.unknown.is_empty() && line.taken_barcodes.is_empty()
            })
    }
}

/// Whether every line of a response does something (item 87).
#[must_use]
pub fn all_do(fates: &[LineFate]) -> bool {
    !fates.is_empty() && fates.iter().all(|fate| fate.basket().is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_a_name_and_leads_nowhere_else() {
        let checked = |name: &str| {
            let alone = Alone {
                folder: Some(name.to_owned()),
                ..Alone::default()
            };
            Ok::<_, EdiRefusal>(alone.checked(&[], OrdersGo::No)?.folder)
        };
        assert_eq!(checked(" livraria-1 "), Ok(Some("livraria-1".to_owned())));
        assert_eq!(checked("  "), Ok(None));
        for wrong in ["..", "a/b", "C:", "a\\b", "ação", "a.b", &"a".repeat(51)] {
            assert_eq!(checked(wrong), Err(EdiRefusal::BadFolder), "{wrong}");
        }
    }

    #[test]
    fn only_what_comes_is_applied_and_orders_need_a_quote() {
        let alone = Alone {
            folder: None,
            applies: vec![EdiKind::Invoice, EdiKind::Quote],
            orders: true,
        };
        let of = |kinds: &[EdiKind], go| alone.checked(kinds, go).unwrap();
        let both = of(&[EdiKind::Quote, EdiKind::Invoice], OrdersGo::ForReal);
        assert_eq!(both.applies, [EdiKind::Quote, EdiKind::Invoice]);
        assert!(both.orders);
        assert!(!of(&[EdiKind::Quote], OrdersGo::No).orders);
        let invoices = of(&[EdiKind::Invoice], OrdersGo::ForReal);
        assert_eq!(invoices.applies, [EdiKind::Invoice]);
        assert!(!invoices.orders);
    }

    #[test]
    fn a_fault_is_stored_by_a_name_of_its_own() {
        for kind in FaultKind::ALL {
            assert_eq!(FaultKind::of(kind.stored()), Some(kind));
        }
    }
}
