// SPDX-License-Identifier: GPL-3.0-or-later
//! The test of a server records are copied from (docs/specs/catalog/copy-cataloging.md,
//! items 5 and 5a to 5e): one search and one record, step by step.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::source_servers::{ServerEntry, ServerPassword};

/// Most characters of the word a test looks for.
pub const MAX_WORD_CHARS: usize = 100;

/// A step of the test, in the order they run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TestStep {
    /// Finding the address the server's name stands for.
    Name,
    /// Opening the connection.
    Connection,
    /// Checking the certificate of an `https` address. Only a failure tells it apart from
    /// the search.
    Security,
    /// The greeting that starts a Z39.50 conversation.
    Greeting,
    /// The search. Over SRU the record comes in the same answer.
    Search,
    /// Reading one record.
    Record,
}

impl TestStep {
    /// Its stable name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Connection => "connection",
            Self::Security => "security",
            Self::Greeting => "greeting",
            Self::Search => "search",
            Self::Record => "record",
        }
    }
}

/// Why a step failed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TestFailure {
    /// No address has the server's name.
    NoAddress,
    /// The server's time limit ran out.
    TimedOut,
    /// Nothing answers on that port.
    NotListening,
    /// Its address is not public, and it has no exception (item 22).
    NotPublic,
    /// The connection broke, or closed before the answer.
    Broken,
    /// The certificate or the encryption is not valid.
    Insecure,
    /// The server refused, in its own words, or its answer is not of the protocol.
    Refused(String),
    /// The search found records and the server sent none.
    NotSent,
    /// The record came and is not one the search can use: another format, another
    /// character set, or another kind of record.
    Unreadable,
}

/// How the test ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TestEnd {
    /// Every step worked.
    Read {
        /// How many records the search found.
        total: u64,
        /// The title or the heading of the record read.
        record: String,
    },
    /// The search worked and found nothing, so no record was read.
    NothingFound,
    /// A step failed; the ones after it did not run.
    Failed {
        /// The step.
        step: TestStep,
        /// Why.
        why: TestFailure,
    },
}

/// What a test found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerTest {
    /// The steps that ran, with how long each took. The last one is where a failed test
    /// stopped; over SRU, reading the record is within the search.
    pub steps: Vec<(TestStep, Duration)>,
    /// How it ended.
    pub end: TestEnd,
    /// The other address the server says it moved to, when it does.
    pub moved_to: Option<String>,
}

/// Port: tests a server, whether or not it is in the list.
pub trait ServerTester: Send + Sync {
    /// Looks for `word` in the titles of a bibliographic server, or in the names of persons
    /// of an authority one, and reads the first record, all within the server's time limit.
    /// `password` is the one just typed; without it, the one kept for the server goes.
    fn test(
        &self,
        server: &ServerEntry,
        word: &str,
        password: Option<&ServerPassword>,
    ) -> ServerTest;
}
