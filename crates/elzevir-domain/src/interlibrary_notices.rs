// SPDX-License-Identifier: GPL-3.0-or-later
//! What is told of a request between libraries, and to whom
//! (docs/specs/circulation/interlibrary-loan.md, section 7).

use serde::{Deserialize, Serialize};

/// A message about a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum RequestNotice {
    /// The book arrived, to the patron (Koha: `ILL_PICKUP_READY`).
    Arrived,
    /// It cannot be had, to the patron (Koha: `ILL_REQUEST_UNAVAIL`).
    Unavailable,
    /// What the staff write, to the patron (Koha: `ILL_REQUEST_UPDATE`).
    News,
    /// The patron wants it no more, to the library (Koha: `ILL_REQUEST_CANCEL`).
    GivenUp,
    /// The patron changed what they say, to the library (Koha: `ILL_REQUEST_MODIFIED`).
    NoteChanged,
    /// A copy from our shelves was asked for, to the patron (Koha: `AR_REQUESTED`;
    /// docs/specs/circulation/article-copies.md, item 19).
    CopyAsked,
    /// It will be made, to the patron (Koha: `AR_PENDING`).
    CopyApproved,
    /// It is being made, to the patron (Koha: `AR_PROCESSING`).
    CopyBeingMade,
    /// It is ready, to the patron, with where the file is (Koha: `AR_COMPLETED`).
    CopyReady,
    /// It will not be made, to the patron (Koha: `AR_CANCELED`).
    CopyNotMade,
}

impl RequestNotice {
    /// Every one.
    pub const ALL: [Self; 10] = [
        Self::Arrived,
        Self::Unavailable,
        Self::News,
        Self::GivenUp,
        Self::NoteChanged,
        Self::CopyAsked,
        Self::CopyApproved,
        Self::CopyBeingMade,
        Self::CopyReady,
        Self::CopyNotMade,
    ];

    /// Its name where it is stored, which is Koha's.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Arrived => "ILL_PICKUP_READY",
            Self::Unavailable => "ILL_REQUEST_UNAVAIL",
            Self::News => "ILL_REQUEST_UPDATE",
            Self::GivenUp => "ILL_REQUEST_CANCEL",
            Self::NoteChanged => "ILL_REQUEST_MODIFIED",
            Self::CopyAsked => "AR_REQUESTED",
            Self::CopyApproved => "AR_PENDING",
            Self::CopyBeingMade => "AR_PROCESSING",
            Self::CopyReady => "AR_COMPLETED",
            Self::CopyNotMade => "AR_CANCELED",
        }
    }

    /// Whether it goes to the library, and not to the patron.
    #[must_use]
    pub const fn to_library(self) -> bool {
        matches!(self, Self::GivenUp | Self::NoteChanged)
    }

    /// The placeholder of what was said, for those that say something.
    #[must_use]
    pub const fn said(self) -> Option<&'static str> {
        match self {
            Self::Arrived
            | Self::GivenUp
            | Self::CopyAsked
            | Self::CopyApproved
            | Self::CopyBeingMade => None,
            Self::Unavailable | Self::CopyNotMade => Some("reason"),
            Self::CopyReady => Some("files"),
            Self::News => Some("message"),
            Self::NoteChanged => Some("note"),
        }
    }
}

/// The messages about requests that the library asks for (Koha: `ILLSendStaffNotices`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RequestMails {
    /// That a patron wants it no more.
    pub given_up: bool,
    /// That a patron changed what they say.
    pub note_changed: bool,
}

impl RequestMails {
    /// None, Koha's default.
    pub const NONE: Self = Self {
        given_up: false,
        note_changed: false,
    };

    /// The messages of the names joined by commas, as the institution row keeps them.
    #[must_use]
    pub fn from_text(text: &str) -> Self {
        let has = |notice: RequestNotice| text.split(',').any(|name| name == notice.as_str());
        Self {
            given_up: has(RequestNotice::GivenUp),
            note_changed: has(RequestNotice::NoteChanged),
        }
    }

    /// Whether the library asks for `notice`.
    #[must_use]
    pub const fn has(self, notice: RequestNotice) -> bool {
        match notice {
            RequestNotice::GivenUp => self.given_up,
            RequestNotice::NoteChanged => self.note_changed,
            RequestNotice::Arrived
            | RequestNotice::Unavailable
            | RequestNotice::News
            | RequestNotice::CopyAsked
            | RequestNotice::CopyApproved
            | RequestNotice::CopyBeingMade
            | RequestNotice::CopyReady
            | RequestNotice::CopyNotMade => false,
        }
    }

    /// The names of the messages.
    pub fn names(self) -> impl Iterator<Item = &'static str> {
        RequestNotice::ALL
            .into_iter()
            .filter(move |notice| self.has(*notice))
            .map(RequestNotice::as_str)
    }
}

/// Whether the patron who asked can be told of it (item 61).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// They want the message, and there is where to send it.
    Reached,
    /// They do not want it.
    Unwanted,
    /// They want it, and have neither the address nor the number for it.
    NoAddress,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_library_is_told_only_what_it_asked_for() {
        let mails = RequestMails::from_text("ILL_REQUEST_MODIFIED,ILL_PICKUP_READY");
        assert!(mails.has(RequestNotice::NoteChanged));
        assert!(!mails.has(RequestNotice::GivenUp) && !mails.has(RequestNotice::Arrived));
        assert_eq!(mails.names().collect::<Vec<_>>(), ["ILL_REQUEST_MODIFIED"]);
        assert_eq!(RequestMails::from_text(""), RequestMails::NONE);
    }
}
