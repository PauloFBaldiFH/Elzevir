// SPDX-License-Identifier: GPL-3.0-or-later
//! One run over the notices that wait for a channel (docs/specs/circulation/notices.md, items
//! 19 to 21c): which go first, what one refusal means for the others, and what is recorded.
//!
//! A mailbox that is full never holds the notices of the others, and a server that takes
//! nothing never makes them fail.

use std::sync::atomic::{AtomicBool, Ordering};

use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::notices::{
    NoticeFailure, NoticeId, NoticeOutcome, NoticeQueue, PendingNotice, PostponedNotice,
};
use elzevir_domain::notice::Transport;
use elzevir_store::ElzevirStore;
use jiff::tz::TimeZone;

/// Most notices one run tries, first of those never tried and then of those refused before.
pub(crate) const BATCH: usize = 100;

/// How many refusals in a row end the run: the channel takes nothing for now, and asking it
/// for each notice that waits would only make that last longer.
const REFUSALS_IN_A_ROW: usize = 5;

/// What became of one notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Delivery {
    /// Taken or refused for good: recorded on the notice.
    Done(NoticeOutcome),
    /// This notice was refused for now, with the reply code: the others go on.
    Postponed(Option<u16>),
    /// Not tried, because the channel it needs is down in this run: the others go on.
    Waits,
    /// The channel takes nothing now, or the fault is of the library's own account: every
    /// notice waits for the next run.
    Stop,
    /// The same, because nobody answered.
    NoAnswer,
    /// The same, because the library's password or key is not accepted any more.
    KeyRefused,
}

/// The notice will not go out, and why (notices.md, item 44).
pub(crate) const fn failed(why: NoticeFailure) -> Delivery {
    Delivery::Done(NoticeOutcome::NotDelivered(why))
}

/// The channels whose password or key was refused at the last try, for the page of the
/// system's health (docs/specs/operations/system-health.md, item 10b).
#[derive(Debug, Default)]
pub(crate) struct RefusedKeys {
    /// The mail server's.
    pub(crate) email: AtomicBool,
    /// That of a channel to the phone.
    pub(crate) mobile: AtomicBool,
}

impl RefusedKeys {
    /// Of which transport it is.
    fn of(&self, transport: Transport) -> Option<&AtomicBool> {
        match transport {
            Transport::Email => Some(&self.email),
            Transport::Mobile => Some(&self.mobile),
            Transport::Print => None,
        }
    }

    /// Whether the last try of `transport` found its key refused.
    pub(crate) fn has(&self, transport: Transport) -> bool {
        self.of(transport)
            .is_some_and(|refused| refused.load(Ordering::Relaxed))
    }

    /// Keeps what the last try of `transport` found.
    pub(crate) fn set(&self, transport: Transport, refused: bool) {
        if let Some(kept) = self.of(transport) {
            kept.store(refused, Ordering::Relaxed);
        }
    }
}

/// What one run did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Done {
    /// How many went out.
    pub(crate) sent: u64,
    /// How many failed for good.
    pub(crate) failed: u64,
    /// How many were refused for now.
    pub(crate) postponed: u64,
    /// Why the run ended before its time, when it did: the channel took nothing.
    pub(crate) stopped: Option<Stopped>,
}

/// Why nothing more goes out by a channel in a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stopped {
    /// The password or the key of the library was refused.
    KeyRefused,
    /// Nobody answered.
    NoAnswer,
    /// It takes nothing for now, or not from the library.
    Unavailable,
    /// It refused one notice after another.
    RefusesAll,
    /// The queue of the notices could not be read or written.
    Unreachable,
}

impl Stopped {
    /// Its name in the log (docs/specs/operations/operational-logs.md, item 13).
    pub(crate) const fn cause(self) -> &'static str {
        match self {
            Self::KeyRefused => "key_refused",
            Self::NoAnswer => "no_connection",
            Self::Unavailable => "unavailable",
            Self::RefusesAll => "refused",
            Self::Unreachable => "database",
        }
    }
}

/// Where a run is, and what it did so far.
struct Run<'a> {
    store: &'a ElzevirStore,
    time_zone: &'a TimeZone,
    done: Done,
    tried: usize,
    in_a_row: usize,
}

/// The queue or the record of an outcome could not be reached.
struct Unreachable;

impl Run<'_> {
    /// Records what became of a notice that `before` tells of, when it was refused before;
    /// whether the run goes on.
    fn settle(
        &mut self,
        notice: NoticeId,
        before: Option<&PostponedNotice>,
        delivery: Delivery,
    ) -> Result<bool, Unreachable> {
        let went = self.done.sent > 0 || before.is_some_and(|before| before.others_went);
        let tried =
            match delivery {
                Delivery::Waits => return Ok(true),
                Delivery::Stop | Delivery::NoAnswer | Delivery::KeyRefused => {
                    self.done.stopped = Some(match delivery {
                        Delivery::KeyRefused => Stopped::KeyRefused,
                        Delivery::NoAnswer => Stopped::NoAnswer,
                        _ => Stopped::Unavailable,
                    });
                    return Ok(false);
                }
                Delivery::Postponed(code) => Err(code),
                // The answer blames no address. While nothing else goes out, the server may be
                // saying it to everyone, and then no notice fails for it (item 21b).
                Delivery::Done(NoticeOutcome::NotDelivered(NoticeFailure::NotAccepted {
                    code,
                })) if !went => Err(Some(code)),
                Delivery::Done(NoticeOutcome::NotDelivered(NoticeFailure::NotTaken)) if !went => {
                    Err(None)
                }
                Delivery::Done(outcome) => Ok(outcome),
            };
        self.tried += 1;
        self.in_a_row = if tried.is_err() { self.in_a_row + 1 } else { 0 };
        let now = jiff::Timestamp::now().to_zoned(self.time_zone.clone());
        let outcome = match (tried, before) {
            (Ok(outcome), _) => outcome,
            (Err(code), None) => NoticeOutcome::Postponed { code },
            (Err(code), Some(before)) if before.is_given_up(&now) => {
                NoticeOutcome::NotDelivered(NoticeFailure::GaveUp { code })
            }
            // When it was first refused is recorded already.
            (Err(_), Some(_)) => {
                self.done.postponed += 1;
                return Ok(self.goes_on());
            }
        };
        let marked = self
            .store
            .submit(WriteCommand::Circulation(CirculationCommand::MarkNotice {
                notice,
                outcome,
                at: now,
            }))
            .map(elzevir_store::Pending::wait);
        if !matches!(
            marked,
            Ok(Ok(WriteOutput::Circulation(
                CirculationOutput::NoticeMarked { .. }
            )))
        ) {
            return Err(Unreachable);
        }
        match outcome {
            NoticeOutcome::Sent | NoticeOutcome::SentWithCopies(_) => self.done.sent += 1,
            NoticeOutcome::Failed | NoticeOutcome::NotDelivered(_) => self.done.failed += 1,
            NoticeOutcome::Postponed { .. } => self.done.postponed += 1,
        }
        Ok(self.goes_on())
    }

    /// Whether the channel still seems to take something, or may.
    fn goes_on(&mut self) -> bool {
        self.done.stopped = (self.in_a_row >= REFUSALS_IN_A_ROW).then_some(Stopped::RefusesAll);
        self.done.stopped.is_none()
    }
}

/// Tries with `deliver` the notices that wait for `transport`, the oldest first: up to
/// [`BATCH`] that were never tried, then up to as many that were refused for now, from the
/// one after `turn` on, where the last run was. `deliver` also hears whether the notice was
/// refused before. `None` when the queue could not be read or an outcome not recorded.
///
/// Koha: `C4::Letters::SendQueuedMessages`, which fails a message at its first refusal.
pub(crate) fn run(
    (store, transport, time_zone): (&ElzevirStore, Transport, &TimeZone),
    turn: &mut NoticeId,
    mut deliver: impl FnMut(&mut PendingNotice, bool) -> Delivery,
) -> Option<Done> {
    let mut run = Run {
        store,
        time_zone,
        done: Done::default(),
        tried: 0,
        in_a_row: 0,
    };
    // Read before anything is tried, so that no notice is tried twice in one run.
    let mut refused_before = store.postponed(transport, *turn, BATCH).ok()?;
    if refused_before.len() < BATCH {
        // Around to the first ones, each once.
        let missing = BATCH - refused_before.len();
        let first = store.postponed(transport, NoticeId(0), missing).ok()?;
        let first = first
            .into_iter()
            .take_while(|one| one.notice.id.0 <= turn.0);
        refused_before.extend(first);
    }
    let mut after = NoticeId(0);
    // Those whose channel is down take no one's place, so there may be more than one page.
    while run.tried < BATCH {
        let mut page = store.fresh(transport, after, BATCH - run.tried).ok()?;
        let Some(last) = page.last() else {
            break;
        };
        after = last.id;
        for notice in &mut page {
            let delivery = deliver(notice, false);
            if !run.settle(notice.id, None, delivery).ok()? {
                return Some(run.done);
            }
        }
    }
    run.in_a_row = 0;
    for one in &mut refused_before {
        let delivery = deliver(&mut one.notice, true);
        *turn = one.notice.id;
        if !run.settle(one.notice.id, Some(one), delivery).ok()? {
            break;
        }
    }
    Some(run.done)
}

#[cfg(test)]
mod tests {
    use super::*;
    use elzevir_app::notices::DAYS_OF_TRIES;
    use jiff::{SignedDuration, Timestamp, Zoned};

    const ZONE: &str = "America/Sao_Paulo";

    /// A library of one patron with `count` e-mail notices waiting, the oldest first.
    struct Library {
        _dir: tempfile::TempDir,
        store: ElzevirStore,
        path: std::path::PathBuf,
        zone: TimeZone,
        turn: NoticeId,
    }

    impl Library {
        fn with(count: i64) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("elzevir.db");
            let store = ElzevirStore::open(
                &path,
                &elzevir_store::StoreConfig::default(),
                elzevir_store::ElzevirHandler,
            )
            .unwrap();
            let library = Self {
                _dir: dir,
                store,
                path,
                zone: TimeZone::get(ZONE).unwrap(),
                turn: NoticeId(0),
            };
            library.write(&format!(
                "INSERT INTO branches (id, name) VALUES (1, 'Central');
                 INSERT INTO patron_categories (id, name, enrolment_months)
                 VALUES (1, 'Adulto', 12);
                 INSERT INTO patrons (id, cardnumber, surname, email, branch_id, category_id,
                                      enrolled, expires)
                 SELECT n, n, 'Fictícia', 'p' || n || '@example.org', 1, 1,
                        '2026-01-31', '2027-01-31'
                 FROM (WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM c WHERE n < {count})
                       SELECT n FROM c);
                 INSERT INTO notices (id, patron_id, kind, level, branch_id, transport,
                                      to_address, day, created_at)
                 SELECT id, id, 'WELCOME', 1, 1, 'email', email, '2026-11-19',
                        '2026-11-19T08:00:00-03:00[America/Sao_Paulo]'
                 FROM patrons;"
            ));
            library
        }

        fn write(&self, sql: &str) {
            rusqlite::Connection::open(&self.path)
                .unwrap()
                .execute_batch(sql)
                .unwrap();
        }

        /// One run in which the server answers each notice as `answer` says; what it did and
        /// the notices it was asked to send, in order.
        fn run(&mut self, answer: impl Fn(i64) -> Delivery) -> (Done, Vec<i64>) {
            let mut asked = Vec::new();
            let how = (&self.store, Transport::Email, &self.zone);
            let done = run(how, &mut self.turn, |notice, _| {
                asked.push(notice.id.0);
                answer(notice.id.0)
            });
            (done.unwrap(), asked)
        }

        /// The status of each notice.
        fn statuses(&self) -> Vec<String> {
            let connection = rusqlite::Connection::open(&self.path).unwrap();
            let mut statement = connection
                .prepare("SELECT status FROM notices ORDER BY id")
                .unwrap();
            let rows = statement.query_map([], |row| row.get(0)).unwrap();
            rows.map(Result::unwrap).collect()
        }

        /// As if `days` had passed since the refusals.
        fn days_later(&self, days: i64) {
            let then: Zoned = (Timestamp::now() - SignedDuration::from_hours(24 * days))
                .to_zoned(self.zone.clone());
            self.write(&format!(
                "UPDATE notices SET sent_at = '{then}' WHERE status = 'pending'"
            ));
        }
    }

    const SENT: Delivery = Delivery::Done(NoticeOutcome::Sent);
    const FULL: Delivery = Delivery::Postponed(Some(450));
    const SPAM: Delivery = failed(NoticeFailure::NotAccepted { code: 554 });

    /// A run that reached its end.
    fn done(sent: u64, failed: u64, postponed: u64) -> Done {
        Done {
            sent,
            failed,
            postponed,
            stopped: None,
        }
    }

    /// notices.md, item 21b: E-2 of the audit, a full mailbox at the head, in the middle and
    /// at the end of the queue.
    #[test]
    fn a_full_mailbox_never_holds_the_notices_of_the_others() {
        for full in [1, 6, 12] {
            let mut library = Library::with(12);
            let answer = |id| if id == full { FULL } else { SENT };
            let (first, asked) = library.run(answer);
            assert_eq!(first, done(11, 0, 1));
            assert_eq!(asked, (1..=12).collect::<Vec<_>>(), "each one once");
            let waits = library.statuses();
            assert_eq!(
                waits.iter().filter(|status| *status == "pending").count(),
                1
            );
            // The next run asks only for it, and it goes when the mailbox has room.
            assert_eq!(library.run(answer), (done(0, 0, 1), vec![full]));
            assert_eq!(library.run(|_| SENT), (done(1, 0, 0), vec![full]));
        }
    }

    /// Item 21c.
    #[test]
    fn a_mailbox_that_never_has_room_is_given_up_after_five_days() {
        let mut library = Library::with(2);
        let answer = |id| if id == 1 { FULL } else { SENT };
        assert_eq!(library.run(answer).0, done(1, 0, 1));
        library.days_later(DAYS_OF_TRIES - 1);
        // The other notice went out in the meantime.
        library.write("UPDATE notices SET sent_at = '2199-01-01T00:00:00Z' WHERE id = 2");
        assert_eq!(library.run(answer).0, done(0, 0, 1));
        library.days_later(DAYS_OF_TRIES);
        assert_eq!(library.run(answer).0, done(0, 1, 0));
        assert_eq!(library.statuses(), ["failed", "sent"]);
        assert_eq!(library.run(answer), (Done::default(), vec![]));
    }

    /// Item 21c: with nothing else going out, the fault may be the server's.
    #[test]
    fn a_server_that_takes_nothing_makes_no_notice_fail() {
        let mut library = Library::with(12);
        for answer in [FULL, SPAM] {
            // It is not asked for every notice that waits.
            let (now, asked) = library.run(|_| answer);
            let stopped = Some(Stopped::RefusesAll);
            assert!(
                now.stopped == stopped && asked.len() == 5,
                "{now:?} {asked:?}"
            );
            library.days_later(DAYS_OF_TRIES * 2);
            for _ in 0..4 {
                assert_eq!(library.run(|_| answer).0.failed, 0);
            }
        }
        assert!(library.statuses().iter().all(|status| status == "pending"));
        assert_eq!(library.run(|_| SENT).0, done(12, 0, 0));
    }

    /// Operational logs, item 13: the log says why nothing goes, by a name that stays.
    #[test]
    fn a_channel_that_takes_nothing_says_why() {
        for (answer, cause) in [
            (Delivery::KeyRefused, "key_refused"),
            (Delivery::NoAnswer, "no_connection"),
            (Delivery::Stop, "unavailable"),
        ] {
            let mut library = Library::with(3);
            let (now, asked) = library.run(|_| answer);
            assert_eq!(now.stopped.map(Stopped::cause), Some(cause));
            assert_eq!(asked, [1], "the others wait");
        }
    }

    /// Item 21b: one message taken for spam among others that go does fail.
    #[test]
    fn a_message_refused_while_the_others_go_fails() {
        let mut library = Library::with(3);
        let answer = |id| if id == 2 { SPAM } else { SENT };
        assert_eq!(library.run(answer).0, done(2, 1, 0));
        // The first of the queue is known only once the others went.
        let mut library = Library::with(3);
        let answer = |id| if id == 1 { SPAM } else { SENT };
        assert_eq!(library.run(answer).0, done(2, 0, 1));
        library.write("UPDATE notices SET sent_at = '2199-01-01T00:00:00Z' WHERE status = 'sent'");
        assert_eq!(library.run(answer).0, done(0, 1, 0));
    }

    /// Item 21: the server is away, or the library's password was refused.
    #[test]
    fn a_server_that_is_away_is_asked_once() {
        let mut library = Library::with(3);
        for answer in [Delivery::Stop, Delivery::KeyRefused] {
            let (now, asked) = library.run(|_| answer);
            assert!(now.stopped.is_some() && now.failed == 0 && asked == [1]);
        }
        assert_eq!(library.run(|_| SENT).0, done(3, 0, 0));
    }

    /// Those that wait for a channel that is down take no one's place, however many.
    #[test]
    fn a_channel_that_is_down_holds_only_its_own() {
        let mut library = Library::with(130);
        let answer = |id| if id <= 110 { Delivery::Waits } else { SENT };
        assert_eq!(library.run(answer).0, done(20, 0, 0));
    }

    /// Those refused before take turns, so that a few at the head never hide the others.
    #[test]
    fn the_refused_ones_take_turns() {
        let mut library = Library::with(12);
        for _ in 0..3 {
            library.run(|_| FULL);
        }
        // Every one was asked for, and now the first eight never have room.
        let answer = |id| if id <= 8 { FULL } else { SENT };
        for _ in 0..3 {
            library.run(answer);
        }
        assert_eq!(library.statuses()[8..], ["sent"; 4]);
    }
}
