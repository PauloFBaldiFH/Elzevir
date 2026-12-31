// SPDX-License-Identifier: GPL-3.0-or-later
//! What went wrong inside the program, for whoever looks after the server
//! (docs/specs/operations/operational-logs.md, items 7 to 12): the family of the cause, what
//! was being done and which screen answered, and nothing a person typed or a row holds.

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock, PoisonError};

use jiff::Timestamp;

/// The family of a failure's cause. The raw message of a dependency can repeat what was
/// being written, so only the family leaves the store.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FailureCause {
    /// No room left where the database is.
    DiskFull,
    /// The files could not be read or written.
    DiskError,
    /// Another program held the database for too long.
    DatabaseBusy,
    /// A rule of the database refused the change: no check before it did.
    DatabaseRule,
    /// The database file is not whole.
    DatabaseDamaged,
    /// A row holds a value the program cannot read.
    UnreadableValue,
    /// The system had no memory to give.
    OutOfMemory,
    /// A defect of the program.
    Program,
    /// It failed, and what it answered did not keep why.
    Unknown,
}

impl FailureCause {
    /// Every cause.
    pub const ALL: [Self; 9] = [
        Self::DiskFull,
        Self::DiskError,
        Self::DatabaseBusy,
        Self::DatabaseRule,
        Self::DatabaseDamaged,
        Self::UnreadableValue,
        Self::OutOfMemory,
        Self::Program,
        Self::Unknown,
    ];

    /// The name the log has, which does not change.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DiskFull => "disk_full",
            Self::DiskError => "disk_error",
            Self::DatabaseBusy => "database_busy",
            Self::DatabaseRule => "database_rule",
            Self::DatabaseDamaged => "database_damaged",
            Self::UnreadableValue => "unreadable_value",
            Self::OutOfMemory => "out_of_memory",
            Self::Program => "program",
            Self::Unknown => "unknown",
        }
    }
}

/// A read or a change the store did not finish.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoreFailure {
    /// Why.
    pub cause: FailureCause,
    /// The command's kind, as the audit log names it, or [`READING`].
    pub operation: &'static str,
}

/// The [`StoreFailure::operation`] of a read.
pub const READING: &str = "read";

/// An answer that told somebody the system did not finish.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnswerFailure {
    /// What the person reads on the page, to tell whoever looks after the server.
    pub code: String,
    /// The pattern of the address, such as `/equipe/leitores/{id}`; empty when the address
    /// is of no screen. The address itself can name a person.
    pub route: String,
    /// `GET`, `POST`...
    pub method: &'static str,
    /// 500, 503 or another of the same family.
    pub status: u16,
    /// Why the store failed while this was being answered; `None` when it did not.
    pub cause: Option<FailureCause>,
}

/// Something to write in the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// Of the store.
    Store(StoreFailure),
    /// Of an answer.
    Answer(AnswerFailure),
}

/// Who writes the failures down.
type Reporter = Box<dyn Fn(&Failure) + Send + Sync>;

/// A moment in the sequence of failures, to ask later what failed since.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FailureMark(u64);

/// How many failures are kept in memory. More than that while one page is answered would
/// be the same failure repeated.
const KEPT: usize = 32;

#[derive(Debug, Default)]
struct Noted {
    /// How many failures there were since the start.
    count: u64,
    /// The causes of the latest ones, oldest first.
    latest: VecDeque<FailureCause>,
}

/// Where the store and the pages say what failed. Shared by both, so an answer can tell the
/// cause that its handler had lost on the way.
#[derive(Default)]
pub struct FailureWatch {
    noted: Mutex<Noted>,
    reporter: OnceLock<Reporter>,
}

impl std::fmt::Debug for FailureWatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FailureWatch")
            .field("noted", &self.noted)
            .field("reported", &self.reporter.get().is_some())
            .finish()
    }
}

impl FailureWatch {
    /// Hands every failure from now on to `reporter`. Only the first one given counts: the
    /// log is opened once.
    pub fn report_to(&self, reporter: impl Fn(&Failure) + Send + Sync + 'static) {
        // The second reporter is dropped on purpose; see above.
        drop(self.reporter.set(Box::new(reporter)));
    }

    /// The store did not finish something.
    pub fn store_failed(&self, failure: StoreFailure) {
        {
            let mut noted = self.noted();
            noted.count = noted.count.saturating_add(1);
            if noted.latest.len() == KEPT {
                noted.latest.pop_front();
            }
            noted.latest.push_back(failure.cause);
        }
        self.report(&Failure::Store(failure));
    }

    /// Now, for [`Self::answer_failed`].
    #[must_use]
    pub fn mark(&self) -> FailureMark {
        FailureMark(self.noted().count)
    }

    /// An answer begun at `since` said that the system did not finish; the failure as it was
    /// written down, with its code. With several people at work, the cause can be of another
    /// answer given at the same time.
    pub fn answer_failed(
        &self,
        since: FailureMark,
        (method, route, status): (&'static str, String, u16),
        now: Timestamp,
    ) -> AnswerFailure {
        let failure = AnswerFailure {
            code: code_at(now),
            route,
            method,
            status,
            cause: self.latest_since(since),
        };
        self.report(&Failure::Answer(failure.clone()));
        failure
    }

    fn latest_since(&self, since: FailureMark) -> Option<FailureCause> {
        let noted = self.noted();
        (noted.count > since.0)
            .then(|| noted.latest.back().copied())
            .flatten()
    }

    fn noted(&self) -> std::sync::MutexGuard<'_, Noted> {
        // Nothing panics while holding it, and the counts would still be good.
        self.noted.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn report(&self, failure: &Failure) {
        if let Some(reporter) = self.reporter.get() {
            reporter(failure);
        }
    }
}

/// Letters and digits that are not mistaken for one another when read aloud.
const SYMBOLS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// The six characters that name a failure on the page and in the log. They are the moment in
/// thousandths of a second, which repeats after 12 days: the log keeps seven.
fn code_at(now: Timestamp) -> String {
    let millis = now.as_millisecond();
    (0..6_u32)
        .rev()
        .filter_map(|place| {
            let digit = millis.checked_shr(place * 5)?.rem_euclid(32);
            SYMBOLS.get(usize::try_from(digit).ok()?)
        })
        .map(|symbol| char::from(*symbol))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Arc;

    use super::*;

    fn at(millis: i64) -> Timestamp {
        Timestamp::from_millisecond(millis).unwrap()
    }

    fn full(operation: &'static str) -> StoreFailure {
        StoreFailure {
            cause: FailureCause::DiskFull,
            operation,
        }
    }

    #[test]
    fn every_cause_has_a_name_of_its_own() {
        let names: BTreeSet<&str> = FailureCause::ALL.map(FailureCause::as_str).into();
        assert_eq!(names.len(), FailureCause::ALL.len());
    }

    #[test]
    fn a_code_has_six_symbols_and_changes_every_thousandth_of_a_second() {
        let start = 1_798_730_000_000;
        let codes: BTreeSet<String> = (0..2_000).map(|n| code_at(at(start + n))).collect();
        assert_eq!(codes.len(), 2_000);
        assert!(codes.iter().all(|code| code.len() == 6), "{codes:?}");
        // Seven days of log hold no code twice.
        let week = 7 * 24 * 60 * 60 * 1000;
        assert_ne!(code_at(at(start)), code_at(at(start + week)));
    }

    #[test]
    fn an_answer_tells_the_cause_noted_while_it_was_given() {
        let watch = FailureWatch::default();
        watch.store_failed(full("circ.checkout"));
        let since = watch.mark();
        let asked = || ("GET", "/equipe".to_owned(), 503);
        assert_eq!(watch.answer_failed(since, asked(), at(0)).cause, None);
        watch.store_failed(StoreFailure {
            cause: FailureCause::DatabaseRule,
            operation: READING,
        });
        assert_eq!(
            watch.answer_failed(since, asked(), at(0)).cause,
            Some(FailureCause::DatabaseRule)
        );
    }

    #[test]
    fn the_failures_kept_do_not_grow() {
        let watch = FailureWatch::default();
        for _ in 0..1_000 {
            watch.store_failed(full("circ.checkout"));
        }
        assert_eq!(watch.noted().latest.len(), KEPT);
        assert_eq!(watch.noted().count, 1_000);
    }

    #[test]
    fn each_failure_is_reported_once_to_the_first_reporter() {
        let watch = FailureWatch::default();
        watch.store_failed(full("before the log"));
        let heard = Arc::new(Mutex::new(Vec::new()));
        let listener = Arc::clone(&heard);
        watch.report_to(move |failure| listener.lock().unwrap().push(failure.clone()));
        watch.report_to(|_| panic!("a second reporter"));
        watch.store_failed(full("circ.checkout"));
        let told = watch.answer_failed(watch.mark(), ("POST", String::new(), 500), at(0));
        assert_eq!(
            *heard.lock().unwrap(),
            [Failure::Store(full("circ.checkout")), Failure::Answer(told)]
        );
    }
}
