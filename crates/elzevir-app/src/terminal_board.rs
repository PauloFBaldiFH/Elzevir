// SPDX-License-Identifier: GPL-3.0-or-later
//! What the self-check terminals are doing since the server started
//! (docs/specs/circulation/sip2.md, item 41): how many connections each has open and the
//! last message it sent. A connection ends with the server, so none of this is stored.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use jiff::Timestamp;

use crate::sip_terminals::TerminalId;

/// What came of a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The server answered it.
    Answered,
    /// The terminal could not sign in.
    Refused,
    /// The terminal could not sign in, and its password was not looked at: too many wrong
    /// ones came before (docs/specs/circulation/sip2.md, item 18a).
    Waiting,
    /// The storage failed, and the terminal was asked to send it again.
    Unavailable,
    /// The connection was closed: the terminal must sign in again.
    Closed,
}

impl Outcome {
    /// Stable name, in the log.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Answered => "answered",
            Self::Refused => "refused",
            Self::Waiting => "waiting",
            Self::Unavailable => "unavailable",
            Self::Closed => "closed",
        }
    }
}

/// The last message of a terminal: its code alone, never whom or what it was about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastMessage {
    /// The two digits that name the message.
    pub code: String,
    /// What came of it.
    pub outcome: Outcome,
    /// When it came.
    pub at: Timestamp,
}

/// What one terminal is doing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TerminalSeen {
    /// Its open connections.
    pub connections: usize,
    /// The last message it sent.
    pub last: Option<LastMessage>,
}

/// What every terminal is doing, written by the connections and read by the screen.
#[derive(Debug, Default)]
pub struct TerminalBoard {
    seen: Mutex<BTreeMap<TerminalId, TerminalSeen>>,
    secure_until: Mutex<Option<Timestamp>>,
}

impl TerminalBoard {
    fn seen(&self) -> MutexGuard<'_, BTreeMap<TerminalId, TerminalSeen>> {
        // Each change is one assignment, so a panic elsewhere leaves nothing half written.
        self.seen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Records that the connections are secure, with a certificate that holds until then.
    pub fn secured(&self, until: Timestamp) {
        *self
            .secure_until
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(until);
    }

    /// Until when the certificate of the connections holds; `None` when they are not secure.
    #[must_use]
    pub fn secure_until(&self) -> Option<Timestamp> {
        *self
            .secure_until
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Records the last message of a terminal.
    pub fn heard(&self, terminal: TerminalId, last: LastMessage) {
        self.seen().entry(terminal).or_default().last = Some(last);
    }

    /// Counts one more connection of a terminal, until what it returns is dropped.
    #[must_use]
    pub fn connected(&self, terminal: TerminalId) -> Connected<'_> {
        self.seen().entry(terminal).or_default().connections += 1;
        Connected {
            board: self,
            terminal,
        }
    }

    /// What each terminal that was heard from is doing now.
    #[must_use]
    pub fn now(&self) -> BTreeMap<TerminalId, TerminalSeen> {
        self.seen().clone()
    }
}

/// A connection of a terminal, open while this lives.
#[derive(Debug)]
pub struct Connected<'board> {
    board: &'board TerminalBoard,
    terminal: TerminalId,
}

impl Connected<'_> {
    /// Whose connection it is.
    #[must_use]
    pub const fn terminal(&self) -> TerminalId {
        self.terminal
    }
}

impl Drop for Connected<'_> {
    fn drop(&mut self) {
        let mut seen = self.board.seen();
        if let Some(seen) = seen.get_mut(&self.terminal) {
            seen.connections = seen.connections.saturating_sub(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_connection_counts_while_it_is_open_and_the_last_message_stays() {
        let board = TerminalBoard::default();
        let (door, desk) = (TerminalId(1), TerminalId(2));
        let first = board.connected(door);
        let second = board.connected(door);
        let last = LastMessage {
            code: "11".to_owned(),
            outcome: Outcome::Answered,
            at: Timestamp::UNIX_EPOCH,
        };
        board.heard(door, last.clone());
        assert_eq!(second.terminal(), door);
        assert_eq!(board.now().get(&door).map(|seen| seen.connections), Some(2));
        drop(first);
        drop(second);
        let now = board.now();
        assert_eq!(
            now.get(&door),
            Some(&TerminalSeen {
                connections: 0,
                last: Some(last)
            })
        );
        assert_eq!(now.get(&desk), None);
    }
}
