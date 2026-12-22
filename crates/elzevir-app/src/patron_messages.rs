// SPDX-License-Identifier: GPL-3.0-or-later
//! The messages about and to a patron: a reminder for the desk, or a text for the patron's
//! own account (docs/specs/circulation/patron-messages.md).

use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronId;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::patron_account::PatronAccountError;
use crate::patrons::{PatronDeskError, PatronRefusal};

/// Most characters of a message (item 2).
pub const MAX_TEXT: usize = 2_000;

/// Ended messages on one page of the record (item 5).
pub const EARLIER_PAGE: usize = 20;

/// A message's number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PatronMessageId(pub i64);

/// Who reads a message (item 1).
///
/// Koha: `messages.message_type`, `L` and `B`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Audience {
    /// Whoever serves the patron.
    Desk,
    /// The patron, on their account.
    Patron,
}

impl Audience {
    /// The name the database and the forms use.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Desk => "desk",
            Self::Patron => "patron",
        }
    }

    /// The audience of that name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Desk, Self::Patron]
            .into_iter()
            .find(|audience| audience.as_str() == name)
    }
}

/// How a message ended (items 4 and 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MessageEnd {
    /// The staff resolved it, or took it back; the login, while the account exists.
    Staff(Option<String>),
    /// The patron read it.
    Read,
}

/// A message, as the record and the patron's account show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatronMessage {
    /// Its number.
    pub id: PatronMessageId,
    /// Who reads it.
    pub audience: Audience,
    /// The text, with its line breaks.
    pub text: String,
    /// When it was written.
    pub written_at: Timestamp,
    /// The author: a login, or the name Koha had; `None` when neither is known.
    pub author: Option<String>,
    /// The branch it was written at.
    pub branch: Option<String>,
    /// When and how it ended; `None` while it is open.
    pub ended: Option<(Timestamp, MessageEnd)>,
}

/// A page of the ended messages, the last to end first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EarlierMessages {
    /// The messages of the page.
    pub messages: Vec<PatronMessage>,
    /// How many there are in all.
    pub total: usize,
    /// The page shown, from 1.
    pub page: usize,
}

/// A write on a patron's messages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum MessageCommand {
    /// The staff write a message (item 2); its author is the staff account that submits.
    Write {
        /// The patron.
        patron: PatronId,
        /// Who reads it.
        audience: Audience,
        /// The text.
        text: String,
        /// The branch of the session.
        branch: Option<BranchId>,
        /// When.
        at: Timestamp,
    },
    /// The staff resolve a message, or take back one the patron has not read (item 5).
    Close {
        /// The patron.
        patron: PatronId,
        /// The message.
        message: PatronMessageId,
        /// When.
        at: Timestamp,
    },
    /// The patron read a message (item 4); no staff member acts.
    Read {
        /// The patron.
        patron: PatronId,
        /// The message.
        message: PatronMessageId,
        /// When.
        at: Timestamp,
    },
}

impl MessageCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Write { .. } => "patrons.write_message",
            Self::Close { .. } => "patrons.close_message",
            Self::Read { .. } => "patrons.read_message",
        }
    }

    /// The patron it is about.
    #[must_use]
    pub const fn patron(&self) -> PatronId {
        match self {
            Self::Write { patron, .. } | Self::Close { patron, .. } | Self::Read { patron, .. } => {
                *patron
            }
        }
    }

    /// What `audit_log` keeps: who reads the message or which one it is, never the text
    /// (item 6).
    #[must_use]
    pub const fn audited(&self) -> (Option<Audience>, Option<PatronMessageId>) {
        match self {
            Self::Write { audience, .. } => (Some(*audience), None),
            Self::Close { message, .. } | Self::Read { message, .. } => (None, Some(*message)),
        }
    }
}

/// The text as it is kept: without the spaces around it and with one kind of line break.
///
/// # Errors
/// [`PatronRefusal::MessageText`] for an empty text or one over [`MAX_TEXT`].
pub fn checked_text(text: &str) -> Result<String, PatronRefusal> {
    let text = text.replace("\r\n", "\n");
    let text = text.trim();
    if text.is_empty() || text.chars().count() > MAX_TEXT {
        return Err(PatronRefusal::MessageText);
    }
    Ok(text.to_owned())
}

/// The messages, as the record and the patron's account read and end them.
pub trait PatronMessages: Send + Sync {
    /// Every open message of the patron, the latest first.
    ///
    /// # Errors
    /// [`PatronDeskError`] when storage fails.
    fn open_messages(&self, patron: PatronId) -> Result<Vec<PatronMessage>, PatronDeskError>;

    /// Page `page` of the patron's ended messages; past the last page, the last one.
    ///
    /// # Errors
    /// [`PatronDeskError`] when storage fails.
    fn earlier_messages(
        &self,
        patron: PatronId,
        page: usize,
    ) -> Result<EarlierMessages, PatronDeskError>;

    /// Ends a message the patron read.
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails; the inner refusal for a message that is
    /// not the patron's, is not for the patron, or already ended.
    fn read_message(
        &self,
        patron: PatronId,
        message: PatronMessageId,
        at: Timestamp,
    ) -> Result<Result<(), PatronRefusal>, PatronAccountError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_trimmed_and_an_empty_or_long_one_refused() {
        assert_eq!(
            checked_text("  Avisar:\r\n<b>carteirinha</b> \n"),
            Ok("Avisar:\n<b>carteirinha</b>".to_owned())
        );
        assert_eq!(checked_text(" \r\n "), Err(PatronRefusal::MessageText));
        let long = "é".repeat(MAX_TEXT);
        assert_eq!(checked_text(&long), Ok(long.clone()));
        assert_eq!(
            checked_text(&format!("{long}e")),
            Err(PatronRefusal::MessageText)
        );
    }

    #[test]
    fn the_audit_log_never_gets_the_text() {
        let command = MessageCommand::Write {
            patron: PatronId(7),
            audience: Audience::Desk,
            text: "segredo".to_owned(),
            branch: None,
            at: Timestamp::UNIX_EPOCH,
        };
        assert_eq!(command.audited(), (Some(Audience::Desk), None));
        assert_eq!(command.patron(), PatronId(7));
        assert_eq!(Audience::from_name("patron"), Some(Audience::Patron));
        assert_eq!(Audience::from_name("L"), None);
    }
}
