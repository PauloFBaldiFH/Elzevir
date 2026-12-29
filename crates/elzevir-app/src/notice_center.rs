// SPDX-License-Identifier: GPL-3.0-or-later
//! The notice center: the patrons' notices by state and channel, and the daily runs
//! (docs/specs/circulation/notices.md, items 41 to 50).

use elzevir_domain::notice::Transport;
use elzevir_domain::notice_text::NoticeTextKind;
use elzevir_domain::patron::PatronId;
use jiff::civil::Date;

use crate::notices::{NoticeFailure, NoticeId};
use crate::tasks::Task;

/// Lines of one page of the center.
pub const NOTICES_PER_PAGE: usize = 50;

/// Where a notice is on its way to the patron (notices.md, item 42).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NoticeState {
    /// Waits for the sender.
    ToSend,
    /// Waits to be printed.
    ToPrint,
    /// Went out.
    Sent,
    /// Did not go out.
    Failed,
    /// Waits, and what it says is over: the loan was returned or renewed, the hold no longer
    /// waits, the day passed. It never goes out (docs/specs/circulation/notices.md, item 21a).
    Settled,
}

impl NoticeState {
    /// Every state, in the order the page shows them.
    pub const ALL: [Self; 5] = [
        Self::ToSend,
        Self::ToPrint,
        Self::Sent,
        Self::Failed,
        Self::Settled,
    ];

    /// The states a stored notice has whatever happened since, which reports go by.
    pub const STORED: [Self; 4] = [Self::ToSend, Self::ToPrint, Self::Sent, Self::Failed];

    /// What a report in SQL has for it, whatever the language.
    #[must_use]
    pub const fn term(self) -> &'static str {
        match self {
            Self::ToSend => "to-send",
            Self::ToPrint => "to-print",
            Self::Sent => "sent",
            Self::Failed => "failed",
            Self::Settled => "settled",
        }
    }

    /// The number a report has for it.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::ToSend => 1,
            Self::ToPrint => 2,
            Self::Sent => 3,
            Self::Failed => 4,
            Self::Settled => 5,
        }
    }

    /// The state of a notice stored as `status` that goes by `transport`; `None` for a
    /// status the store never writes.
    #[must_use]
    pub fn of(status: &str, transport: Transport) -> Option<Self> {
        match (status, transport) {
            ("pending", Transport::Print) => Some(Self::ToPrint),
            ("pending", _) => Some(Self::ToSend),
            ("sent", _) => Some(Self::Sent),
            ("failed", _) => Some(Self::Failed),
            ("settled", _) => Some(Self::Settled),
            _ => None,
        }
    }
}

/// Which notices the page asks for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NoticeAsk {
    /// Only these; `None` for every state.
    pub state: Option<NoticeState>,
    /// Only by this channel; `None` for every channel.
    pub channel: Option<Transport>,
    /// Only this patron's; `None` for every patron.
    pub patron: Option<PatronId>,
    /// The page, from 1.
    pub page: usize,
    /// Lines a page.
    pub per_page: usize,
}

/// Why a failed notice did not go out (notices.md, item 44).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailedBecause {
    /// It was queued without an address or a number.
    NoAddress,
    /// The sender said why.
    Said(NoticeFailure),
    /// It failed before the reason was recorded.
    NotRecorded,
}

/// One notice of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticeLine {
    /// The notice.
    pub id: NoticeId,
    /// Whose it is.
    pub patron: PatronId,
    /// The patron's surname.
    pub surname: String,
    /// The patron's first name.
    pub first_name: Option<String>,
    /// Which notice.
    pub kind: NoticeTextKind,
    /// The branch it comes from.
    pub branch: String,
    /// How it goes.
    pub channel: Transport,
    /// The day it was queued.
    pub day: Date,
    /// Where it is.
    pub state: NoticeState,
    /// The day it went out or failed.
    pub done: Option<Date>,
    /// Why a failed one did not go out.
    pub because: Option<FailedBecause>,
    /// The address or number of a failed one, which is what has to be corrected.
    pub to: Option<String>,
    /// To how many of the patron's guarantors a sent one went.
    pub guarantors: u32,
}

/// One page of the center.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NoticesPage {
    /// The notices in each state, in the order of [`NoticeState::ALL`], by the channel and
    /// patron asked, whatever the state asked.
    pub counts: [usize; NoticeState::ALL.len()],
    /// The lines, the newest first.
    pub lines: Vec<NoticeLine>,
}

impl NoticesPage {
    /// How many notices the ask matches, on every page.
    #[must_use]
    pub fn total(&self, state: Option<NoticeState>) -> usize {
        NoticeState::ALL
            .iter()
            .zip(self.counts)
            .filter(|(of, _)| state.is_none_or(|state| state == **of))
            .map(|(_, count)| count)
            .sum()
    }

    /// The patrons named, each once.
    #[must_use]
    pub fn patrons(&self) -> Vec<PatronId> {
        let mut patrons: Vec<PatronId> = self.lines.iter().map(|line| line.patron).collect();
        patrons.sort_unstable();
        patrons.dedup();
        patrons
    }
}

/// A daily run of circulation (notices.md, item 48).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunName {
    /// The overdue notices.
    OverdueNotices,
    /// The notices before and on the due date.
    DueNotices,
    /// The automatic renewals.
    AutoRenewals,
    /// The notices of enrolments about to end (expiry-notices.md, item 4).
    ExpiryNotices,
    /// The reminders of holds waiting for pickup (hold-reminder.md, item 3).
    HoldReminders,
    /// The fines of overdue loans.
    Fines,
    /// The end of holds past their last day.
    ExpiredHolds,
}

impl RunName {
    /// Every run, in the order the page shows them.
    pub const ALL: [Self; 7] = [
        Self::OverdueNotices,
        Self::DueNotices,
        Self::AutoRenewals,
        Self::ExpiryNotices,
        Self::HoldReminders,
        Self::Fines,
        Self::ExpiredHolds,
    ];

    /// The task it is in the registry (docs/specs/operations/tasks.md, item 1).
    #[must_use]
    pub const fn task(self) -> Task {
        match self {
            Self::OverdueNotices => Task::OverdueNotices,
            Self::DueNotices => Task::DueNotices,
            Self::AutoRenewals => Task::AutoRenewals,
            Self::ExpiryNotices => Task::ExpiryNotices,
            Self::HoldReminders => Task::HoldReminders,
            Self::Fines => Task::Fines,
            Self::ExpiredHolds => Task::ExpiredHolds,
        }
    }
}

/// When a run last went through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DailyRun {
    /// Which run.
    pub name: RunName,
    /// The last day it went through; `None` when it never did.
    pub day: Option<Date>,
    /// The notices it queued that day; `None` for a run that queues none.
    pub queued: Option<usize>,
}

/// Why a notice was not put to be sent again (notices.md, item 46).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ResendRefusal {
    /// No such notice, or an anonymized patron's.
    #[error("no such notice")]
    Gone,
    /// It already waits.
    #[error("the notice already waits to go out")]
    StillPending,
    /// The message about a hold cancelled or placed went out, and what it said is not kept
    /// (holds.md, item 24; renewal-and-hold-placed-notices.md, item 6), or the patron
    /// asked to forget the loan or the hold it was about (lgpd.md, item 39a).
    #[error("what the notice said is no longer kept")]
    Forgotten,
    /// The patron has no address or number for its channel.
    #[error("the patron has no address for this channel")]
    NoAddress {
        /// The patron, whose record lacks it.
        patron: PatronId,
        /// The channel.
        channel: Transport,
    },
    /// The message to the library, whose branch has no e-mail address
    /// (docs/specs/circulation/renewal-and-hold-placed-notices.md, item 8).
    #[error("the branch has no e-mail address")]
    NoBranchAddress,
    /// A reminder of holds that no longer wait with the day it tells
    /// (docs/specs/circulation/hold-reminder.md, item 9).
    #[error("no hold of this reminder still waits")]
    NoLongerWaiting,
}

impl ResendRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(&self) -> &'static str {
        match self {
            Self::Gone => "notice-center-refused-gone",
            Self::StillPending => "notice-center-refused-pending",
            Self::Forgotten => "notice-center-refused-forgotten",
            Self::NoAddress {
                channel: Transport::Mobile,
                ..
            } => "notice-center-refused-no-number",
            Self::NoAddress { .. } => "notice-center-refused-no-email",
            Self::NoBranchAddress => "notice-center-refused-no-branch-email",
            Self::NoLongerWaiting => "notice-center-refused-not-waiting",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pending_notice_waits_for_the_sender_or_the_printer() {
        assert_eq!(
            NoticeState::of("pending", Transport::Print),
            Some(NoticeState::ToPrint)
        );
        assert_eq!(
            NoticeState::of("pending", Transport::Mobile),
            Some(NoticeState::ToSend)
        );
        assert_eq!(
            NoticeState::of("sent", Transport::Print),
            Some(NoticeState::Sent)
        );
        assert_eq!(NoticeState::of("deleted", Transport::Email), None);
    }

    #[test]
    fn the_total_follows_the_state_asked() {
        let page = NoticesPage {
            counts: [1, 2, 4, 8, 16],
            lines: Vec::new(),
        };
        assert_eq!(page.total(None), 31);
        assert_eq!(page.total(Some(NoticeState::Sent)), 4);
    }
}
