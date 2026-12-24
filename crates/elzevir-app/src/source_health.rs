// SPDX-License-Identifier: GPL-3.0-or-later
//! When a server of the list is left alone, and for how long
//! (docs/specs/catalog/copy-cataloging.md, items 17 to 21). Pure rules: the time and the
//! random part come from whoever asks.

use std::time::Duration;

use jiff::civil::Date;
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use crate::server_test::TestStep;
use crate::source_search::NoAnswer;
use crate::source_servers::ServerId;

/// Failures in a row that pause a server (item 17).
pub const FAILURES_IN_A_ROW: u32 = 3;
/// Failures within [`A_WHILE`] that pause a server, whatever came between them (item 17).
pub const FAILURES_IN_A_WHILE: usize = 5;
/// See [`FAILURES_IN_A_WHILE`].
pub const A_WHILE: SignedDuration = SignedDuration::from_mins(10);
/// The first pause. Each one after it, without an answer between, takes twice as long.
pub const FIRST_PAUSE: SignedDuration = SignedDuration::from_mins(5);
/// The longest pause, and the one of a server that blocks (items 17 and 17a).
pub const LONGEST_PAUSE: SignedDuration = SignedDuration::from_hours(24);
/// A connection closed sooner than this was cut on purpose (item 17a).
pub const CUT_WITHIN: Duration = Duration::from_secs(1);
/// The first rest of a server that asks for less without saying how long (item 18).
pub const FIRST_REST: SignedDuration = SignedDuration::from_mins(1);
/// The longest rest of a server that does not say how long, before its random part.
pub const LONGEST_REST: SignedDuration = SignedDuration::from_hours(1);
/// How long a provider is asked more slowly after one of its servers asked for less.
pub const SLOWER_FOR: SignedDuration = SignedDuration::from_hours(24);
/// Fewest servers of a search that can tell the library's network from the servers (item 20).
pub const ENOUGH_TO_TELL: usize = 3;

/// What being asked once said about a server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sign {
    /// It answered, with records, with none, or refusing the query.
    Answered,
    /// It did not answer.
    Silent(NoAnswer),
    /// It does not want Elzevir there.
    Blocked,
    /// It asks for less, and may say for how long.
    AskedForLess(Option<Duration>),
}

impl Sign {
    /// Whether the server could not even be reached.
    #[must_use]
    pub const fn is_unreached(self) -> bool {
        matches!(self, Self::Silent(why) if why.is_unreached())
    }
}

/// One server asked in a search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    /// Which server.
    pub server: ServerId,
    /// What it said.
    pub sign: Sign,
    /// How long it took.
    pub took: Duration,
    /// The address it said it moved to for good (item 19a).
    pub moved_to: Option<String>,
}

/// Who keeps the health of the servers and says which ones a search leaves alone.
pub trait Watch: Send + Sync {
    /// Why `server` is not asked now; `None` when it is.
    fn leave_alone(&self, server: ServerId) -> Option<NoAnswer>;

    /// Whether the provider of `server` is asked more slowly now (item 18).
    fn is_slower(&self, server: ServerId) -> bool;

    /// Counts what the servers asked in one search said. A search is never held by what
    /// goes wrong here.
    fn heard(&self, asked: Vec<Asked>);
}

/// Whether the library's network, and not the servers, is the likely reason of a search of
/// `asked` servers that could not reach `unreached` of them (item 20).
#[must_use]
pub const fn is_network_suspect(asked: usize, unreached: usize) -> bool {
    asked >= ENOUGH_TO_TELL && unreached > asked / 2
}

/// The servers of a search whose signs count, one line each (item 20).
#[must_use]
pub fn counted(mut asked: Vec<Asked>) -> Vec<Asked> {
    // One left alone, at an address it may not have, said nothing of itself (item 22).
    asked.retain(|one| !matches!(one.sign, Sign::Silent(why) if why.is_not_asked()));
    let unreached = asked.iter().filter(|one| one.sign.is_unreached()).count();
    if is_network_suspect(asked.len(), unreached) {
        asked.retain(|one| !one.sign.is_unreached());
    }
    asked
}

/// Why a server is paused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PauseReason {
    /// It did not answer, several times.
    Failures,
    /// It blocks Elzevir.
    Blocked,
    /// It asked for less.
    AskedForLess,
}

/// What is wrong with the settings of a server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Misconfigured {
    /// No address has its name.
    NoAddress,
    /// Nothing answers on its port.
    NotListening,
    /// Its certificate is not valid.
    Insecure,
}

impl Misconfigured {
    const fn of(why: NoAnswer) -> Option<Self> {
        match why {
            NoAnswer::NoAddress => Some(Self::NoAddress),
            NoAnswer::NotListening => Some(Self::NotListening),
            NoAnswer::Insecure => Some(Self::Insecure),
            _ => None,
        }
    }
}

/// Whether a server is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Standing {
    /// In every search.
    #[default]
    Asked,
    /// Not before `until`.
    Paused {
        /// Why.
        why: PauseReason,
        /// When a search asks it again.
        until: Timestamp,
    },
    /// Not until somebody changes it.
    Misconfigured(Misconfigured),
}

/// How a server has been answering.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Health {
    /// Whether it is asked.
    pub standing: Standing,
    /// Failures since its last answer.
    pub failures: u32,
    /// Pauses since its last answer.
    pub pauses: u32,
    /// Until when its provider is asked more slowly.
    pub slower_until: Option<Timestamp>,
    /// The address its last answer said it moved to for good (item 19a).
    #[serde(skip)]
    pub moved_to: Option<String>,
    /// Its failures of the last [`A_WHILE`].
    #[serde(skip)]
    recent: Vec<Timestamp>,
    /// Of `failures`, the last ones that were a connection cut at once.
    #[serde(skip)]
    cuts: u32,
}

impl Health {
    /// What is kept from one run of the program to the next.
    #[must_use]
    pub const fn kept(
        standing: Standing,
        failures: u32,
        pauses: u32,
        slower_until: Option<Timestamp>,
    ) -> Self {
        Self {
            standing,
            failures,
            pauses,
            slower_until,
            moved_to: None,
            recent: Vec::new(),
            cuts: 0,
        }
    }

    /// Why the server is not asked at `now`; `None` when it is.
    #[must_use]
    pub fn leave_alone(&self, now: Timestamp) -> Option<NoAnswer> {
        match self.standing {
            Standing::Paused { why, until } if until > now => {
                let left = until.duration_since(now).unsigned_abs();
                Some(NoAnswer::Paused { why, left })
            }
            Standing::Asked | Standing::Paused { .. } => None,
            Standing::Misconfigured(what) => Some(NoAnswer::Misconfigured(what)),
        }
    }

    /// Whether its provider is asked more slowly at `now` (item 18).
    #[must_use]
    pub fn is_slower(&self, now: Timestamp) -> bool {
        self.slower_until.is_some_and(|until| until > now)
    }

    /// Counts what being asked once said, at `now`. `chance`, from 0 to 1,000, is the random part
    /// of a rest.
    pub fn note(&mut self, sign: Sign, took: Duration, now: Timestamp, chance: u16) {
        match sign {
            Sign::Answered => {
                self.standing = Standing::Asked;
                (self.failures, self.pauses, self.cuts) = (0, 0, 0);
            }
            Sign::Blocked => self.pause(PauseReason::Blocked, LONGEST_PAUSE, now),
            Sign::AskedForLess(wait) => {
                self.slower_until = later(now, SLOWER_FOR);
                let wait = wait.map_or_else(
                    || rest_after(self.pauses, chance),
                    |wait| {
                        SignedDuration::try_from(wait)
                            .unwrap_or(LONGEST_PAUSE)
                            .min(LONGEST_PAUSE)
                    },
                );
                self.pause(PauseReason::AskedForLess, wait, now);
            }
            Sign::Silent(why) => self.failed(why, took, now),
        }
    }

    fn failed(&mut self, why: NoAnswer, took: Duration, now: Timestamp) {
        // A search that started before the pause says nothing new.
        if self.leave_alone(now).is_some() {
            return;
        }
        self.failures = self.failures.saturating_add(1);
        self.cuts = if why == NoAnswer::Broken && took < CUT_WITHIN {
            self.cuts.saturating_add(1)
        } else {
            0
        };
        self.recent.push(now);
        self.recent.retain(|at| now.duration_since(*at) <= A_WHILE);
        if self.cuts >= FAILURES_IN_A_ROW {
            self.pause(PauseReason::Blocked, LONGEST_PAUSE, now);
        } else if self.pauses > 0
            && let Some(what) = Misconfigured::of(why)
        {
            self.standing = Standing::Misconfigured(what);
        } else if self.pauses > 0
            || self.failures >= FAILURES_IN_A_ROW
            || self.recent.len() >= FAILURES_IN_A_WHILE
        {
            let pause = doubled(FIRST_PAUSE, self.pauses, LONGEST_PAUSE);
            self.pause(PauseReason::Failures, pause, now);
        }
    }

    fn pause(&mut self, why: PauseReason, pause: SignedDuration, now: Timestamp) {
        self.pauses = self.pauses.saturating_add(1);
        self.recent.clear();
        // A clock at the end of time leaves the server asked.
        self.standing =
            later(now, pause).map_or(Standing::Asked, |until| Standing::Paused { why, until });
    }
}

/// What a server said in one day (item 21), never what was searched or by whom.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DaySums {
    /// Times it answered.
    pub answered: u32,
    /// Times its name had no address in time.
    pub no_name: u32,
    /// Times the connection did not open, or was not secure.
    pub no_connection: u32,
    /// Times the answer did not come.
    pub no_answer: u32,
    /// Times it blocked.
    pub blocked: u32,
    /// Times it asked for less.
    pub asked_for_less: u32,
    /// Time of its answers, in milliseconds.
    pub answered_in: u64,
}

impl DaySums {
    /// Times the server was asked.
    #[must_use]
    pub const fn asked(&self) -> u32 {
        self.answered
            .saturating_add(self.no_name)
            .saturating_add(self.no_connection)
            .saturating_add(self.no_answer)
            .saturating_add(self.blocked)
            .saturating_add(self.asked_for_less)
    }

    /// How long its answers took, one with another; `None` when it gave none.
    #[must_use]
    pub fn usual_time(&self) -> Option<Duration> {
        self.answered_in
            .checked_div(self.answered.into())
            .map(Duration::from_millis)
    }

    /// These sums and `other` together.
    #[must_use]
    pub const fn and(self, other: Self) -> Self {
        Self {
            answered: self.answered.saturating_add(other.answered),
            no_name: self.no_name.saturating_add(other.no_name),
            no_connection: self.no_connection.saturating_add(other.no_connection),
            no_answer: self.no_answer.saturating_add(other.no_answer),
            blocked: self.blocked.saturating_add(other.blocked),
            asked_for_less: self.asked_for_less.saturating_add(other.asked_for_less),
            answered_in: self.answered_in.saturating_add(other.answered_in),
        }
    }

    /// The sums of being asked once.
    #[must_use]
    pub fn of(sign: Sign, took: Duration) -> Self {
        let mut sums = Self::default();
        let place = match sign {
            Sign::Answered => {
                sums.answered_in = u64::try_from(took.as_millis()).unwrap_or(u64::MAX);
                &mut sums.answered
            }
            Sign::Blocked => &mut sums.blocked,
            Sign::AskedForLess(_) => &mut sums.asked_for_less,
            Sign::Silent(
                NoAnswer::NoAddress
                | NoAnswer::TimedOut {
                    step: TestStep::Name,
                    ..
                },
            ) => &mut sums.no_name,
            Sign::Silent(
                NoAnswer::NotListening
                | NoAnswer::Insecure
                | NoAnswer::TimedOut {
                    step: TestStep::Connection | TestStep::Security,
                    ..
                },
            ) => &mut sums.no_connection,
            Sign::Silent(_) => &mut sums.no_answer,
        };
        *place = 1;
        sums
    }
}

/// Days the sums are kept (item 21).
pub const KEPT_DAYS: i64 = 90;

/// How a server is after a search asked it, or after it passed a test.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Heard {
    /// Which server.
    pub server: ServerId,
    /// How it is now.
    pub health: Health,
    /// The day, in the library's time zone.
    pub day: Date,
    /// What that day gains; nothing after a test, which is no search.
    pub sums: DaySums,
}

fn later(now: Timestamp, wait: SignedDuration) -> Option<Timestamp> {
    now.checked_add(wait).ok()
}

/// `first`, doubled `times`, at most `longest`.
fn doubled(first: SignedDuration, times: u32, longest: SignedDuration) -> SignedDuration {
    2_i32
        .checked_pow(times)
        .and_then(|factor| first.checked_mul(factor))
        .map_or(longest, |wait| wait.min(longest))
}

/// The rest of a server that asked for less without saying how long, `times` it was left
/// alone since its last answer.
fn rest_after(times: u32, chance: u16) -> SignedDuration {
    let wait = doubled(FIRST_REST, times, LONGEST_REST);
    let more = wait.as_secs() * i64::from(chance.min(1_000)) / 2_000;
    wait.saturating_add(SignedDuration::from_secs(more))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SILENT: Sign = Sign::Silent(NoAnswer::TimedOut {
        step: TestStep::Search,
        limit: Duration::from_secs(10),
    });
    const REFUSED: Sign = Sign::Silent(NoAnswer::NotListening);
    const CUT: Sign = Sign::Silent(NoAnswer::Broken);

    /// A server under a clock of its own.
    struct Clocked {
        health: Health,
        now: Timestamp,
    }

    impl Clocked {
        fn new() -> Self {
            Self {
                health: Health::default(),
                now: "2026-12-23T12:00:00Z".parse().unwrap(),
            }
        }

        fn wait(&mut self, minutes: i64) -> &mut Self {
            self.now += SignedDuration::from_mins(minutes);
            self
        }

        fn hears(&mut self, sign: Sign) -> &mut Self {
            let took = Duration::from_millis(1_500);
            self.health.note(sign, took, self.now, 0);
            self
        }

        /// How long the server is left alone, in minutes, and why.
        fn left(&self) -> Option<(PauseReason, u64)> {
            match self.health.leave_alone(self.now)? {
                NoAnswer::Paused { why, left } => Some((why, left.as_secs() / 60)),
                other => panic!("not paused: {other:?}"),
            }
        }
    }

    #[test]
    fn three_failures_in_a_row_pause_and_each_pause_doubles_up_to_a_day() {
        let mut server = Clocked::new();
        assert_eq!(server.hears(SILENT).wait(30).hears(SILENT).left(), None);
        assert_eq!(
            server.wait(30).hears(SILENT).left(),
            Some((PauseReason::Failures, 5))
        );
        assert_eq!(server.wait(4).left(), Some((PauseReason::Failures, 1)));
        assert_eq!(server.wait(1).left(), None, "one request tries it");
        for expected in [10, 20, 40, 80, 160, 320, 640, 1280, 1440, 1440] {
            let left = server.hears(SILENT).left();
            assert_eq!(left, Some((PauseReason::Failures, expected)));
            server.wait(1440);
        }
        // An answer ends the matter: it takes three failures again.
        server.hears(Sign::Answered);
        assert_eq!(server.hears(SILENT).hears(SILENT).left(), None);
        assert_eq!(
            server.hears(SILENT).left(),
            Some((PauseReason::Failures, 5))
        );
    }

    #[test]
    fn five_failures_in_ten_minutes_pause_even_with_answers_between() {
        let mut server = Clocked::new();
        for _ in 0..4 {
            server.hears(SILENT).hears(Sign::Answered).wait(2);
        }
        assert_eq!(
            server.hears(SILENT).left(),
            Some((PauseReason::Failures, 5))
        );

        let mut slower = Clocked::new();
        for _ in 0..8 {
            slower.hears(SILENT).hears(Sign::Answered).wait(3);
        }
        assert_eq!(slower.left(), None, "four at most in any ten minutes");
    }

    #[test]
    fn a_block_pauses_for_a_day_at_once() {
        let mut server = Clocked::new();
        assert_eq!(
            server.hears(Sign::Blocked).left(),
            Some((PauseReason::Blocked, 1440))
        );
        // A connection closed at once is one after the third.
        let mut cut = Clocked::new();
        for expected in [None, None, Some((PauseReason::Blocked, 1440))] {
            let quick = Duration::from_millis(80);
            cut.health.note(CUT, quick, cut.now, 0);
            assert_eq!(cut.left(), expected);
        }
        // One that closes after a while just failed.
        let mut late = Clocked::new();
        late.hears(CUT).hears(CUT).hears(CUT);
        assert_eq!(late.left(), Some((PauseReason::Failures, 5)));
    }

    #[test]
    fn a_server_that_asks_for_less_gets_it() {
        let mut server = Clocked::new();
        let wait = |minutes| Sign::AskedForLess(Some(Duration::from_mins(minutes)));
        assert_eq!(
            server.hears(wait(7)).left(),
            Some((PauseReason::AskedForLess, 7))
        );
        assert!(server.health.is_slower(server.now));
        assert_eq!(
            server.hears(wait(9_000)).left(),
            Some((PauseReason::AskedForLess, 1440))
        );
        server.wait(1440);
        assert!(!server.health.is_slower(server.now));

        let mut vague = Clocked::new();
        for expected in [1, 2, 4, 8, 16, 32, 60, 60] {
            let left = vague.hears(Sign::AskedForLess(None)).left();
            assert_eq!(left, Some((PauseReason::AskedForLess, expected)));
            vague.wait(60);
        }
        // Several libraries do not come back together.
        let mut chance = Clocked::new();
        let took = Duration::ZERO;
        chance
            .health
            .note(Sign::AskedForLess(None), took, chance.now, 1_000);
        assert_eq!(
            chance.health.leave_alone(chance.now),
            Some(NoAnswer::Paused {
                why: PauseReason::AskedForLess,
                left: Duration::from_secs(90)
            })
        );
    }

    #[test]
    fn what_is_still_wrong_after_a_pause_is_a_wrong_setting() {
        for (sign, expected) in [
            (NoAnswer::NoAddress, Misconfigured::NoAddress),
            (NoAnswer::NotListening, Misconfigured::NotListening),
            (NoAnswer::Insecure, Misconfigured::Insecure),
        ] {
            let mut server = Clocked::new();
            for _ in 0..3 {
                server.hears(Sign::Silent(sign));
            }
            assert_eq!(server.left(), Some((PauseReason::Failures, 5)));
            server.wait(5).hears(Sign::Silent(sign)).wait(100_000);
            assert_eq!(
                server.health.leave_alone(server.now),
                Some(NoAnswer::Misconfigured(expected))
            );
        }
    }

    #[test]
    fn a_day_counts_each_sign_in_its_place() {
        let took = Duration::from_millis(1_200);
        let answered = DaySums::of(Sign::Answered, took);
        assert_eq!((answered.answered, answered.answered_in), (1, 1_200));
        let slower = DaySums::of(Sign::Answered, Duration::from_millis(1_800));
        let blocked = DaySums::of(Sign::Blocked, took);
        let day = answered.and(slower).and(blocked);
        assert_eq!(day.asked(), 3);
        assert_eq!(day.usual_time(), Some(Duration::from_millis(1_500)));
        assert_eq!(blocked.usual_time(), None);
        let late = |step| NoAnswer::TimedOut {
            step,
            limit: Duration::from_secs(3),
        };
        for (sign, expected) in [
            (Sign::Silent(NoAnswer::NoAddress), [1, 0, 0, 0, 0]),
            (Sign::Silent(late(TestStep::Name)), [1, 0, 0, 0, 0]),
            (REFUSED, [0, 1, 0, 0, 0]),
            (Sign::Silent(late(TestStep::Connection)), [0, 1, 0, 0, 0]),
            (Sign::Silent(NoAnswer::Insecure), [0, 1, 0, 0, 0]),
            (SILENT, [0, 0, 1, 0, 0]),
            (CUT, [0, 0, 1, 0, 0]),
            (Sign::Blocked, [0, 0, 0, 1, 0]),
            (Sign::AskedForLess(None), [0, 0, 0, 0, 1]),
        ] {
            let sums = DaySums::of(sign, took);
            assert_eq!(
                [
                    sums.no_name,
                    sums.no_connection,
                    sums.no_answer,
                    sums.blocked,
                    sums.asked_for_less
                ],
                expected,
                "{sign:?}"
            );
            assert_eq!((sums.answered, sums.answered_in), (0, 0));
        }
    }

    #[test]
    fn a_search_that_reaches_almost_nobody_blames_the_network() {
        let asked = |signs: &[Sign]| {
            let servers = signs.iter().zip(1..).map(|(sign, id)| Asked {
                server: ServerId(id),
                sign: *sign,
                took: Duration::ZERO,
                moved_to: None,
            });
            counted(servers.collect())
                .iter()
                .map(|one| one.server.0)
                .collect::<Vec<_>>()
        };
        assert_eq!(asked(&[REFUSED, REFUSED, Sign::Answered]), [3]);
        assert_eq!(asked(&[REFUSED, REFUSED, SILENT, SILENT]), [1, 2, 3, 4]);
        assert_eq!(asked(&[REFUSED, REFUSED]), [1, 2], "too few to tell");
        assert_eq!(asked(&[SILENT, SILENT, SILENT]), [1, 2, 3], "all reached");
        // One whose address is inside a private network was not asked (item 22b).
        let inside = Sign::Silent(NoAnswer::NotPublic);
        assert_eq!(asked(&[inside, SILENT]), [2]);
        assert_eq!(
            asked(&[inside, REFUSED, REFUSED]),
            [2, 3],
            "too few to tell"
        );
    }
}
