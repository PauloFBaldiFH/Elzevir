// SPDX-License-Identifier: GPL-3.0-or-later
//! Whether a published server can be used (docs/specs/catalog/copy-cataloging.md, items 38
//! and 39).

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::server_test::{ServerTest, ServerTester, TestEnd, TestFailure, TestStep};
use crate::source_servers::{ServerEntry, ServerRecords};

/// Most searches one check makes.
pub const MOST_SEARCHES: usize = 3;
/// A server whose search takes longer than this works, and makes people wait.
const SLOW: Duration = Duration::from_secs(5);
/// A word no title and no name has.
const NOWHERE: &str = "qzxwvkjqz";

/// Why a server that works comes with a warning.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reservation {
    /// Its answer took more than five seconds.
    Slow,
    /// It answered once and then stopped answering.
    Unsteady,
}

/// Why a server that answers is of no use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Useless {
    /// It finds records for a word that no record has: it ignores what is asked.
    FindsAnything,
    /// It finds nothing for words that any catalog has.
    FindsNothing,
}

/// What a check says of a server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Verdict {
    /// It can be used.
    Ready,
    /// It can be used, with this warning.
    Reserved(Reservation),
    /// It refused the greeting or the request of somebody it does not know.
    NeedsPassword(String),
    /// It answers at another address.
    Moved(String),
    /// It answers, and is not accepted.
    Useless(Useless),
    /// It did not answer, or its answer is not usable, at this step.
    Failed(TestStep, TestFailure),
}

impl Verdict {
    /// Whether the server can enter the list as it is.
    #[must_use]
    pub const fn is_usable(&self) -> bool {
        matches!(self, Self::Ready | Self::Reserved(_))
    }
}

/// Asks `server` up to [`MOST_SEARCHES`] searches: one or two for a word that any catalog
/// has, reading one record and its characters, and one for a word that none has. `rest` is
/// called between two searches.
pub fn check(tester: &dyn ServerTester, server: &ServerEntry, mut rest: impl FnMut()) -> Verdict {
    // Written the same in most languages of the Latin alphabet.
    let words = match server.records {
        ServerRecords::Bibliographic => ["atlas", "history"],
        ServerRecords::Authority => ["maria", "john"],
    };
    let mut found = None;
    for (nth, word) in words.into_iter().enumerate() {
        if nth > 0 {
            rest();
        }
        let test = tester.test(server, word, None);
        match test.end {
            TestEnd::Read { .. } => {
                found = Some(test);
                break;
            }
            TestEnd::NothingFound => {}
            TestEnd::Failed { step, why } => return failed(step, why),
        }
    }
    let Some(found) = found else {
        return Verdict::Useless(Useless::FindsNothing);
    };
    if let Some(address) = found.moved_to.clone() {
        return Verdict::Moved(address);
    }
    rest();
    match tester.test(server, NOWHERE, None).end {
        TestEnd::Read { .. }
        | TestEnd::Failed {
            step: TestStep::Record,
            ..
        } => Verdict::Useless(Useless::FindsAnything),
        // Some servers refuse, instead of finding nothing.
        TestEnd::NothingFound
        | TestEnd::Failed {
            step: TestStep::Search,
            why: TestFailure::Refused(_),
        } if took(&found) <= SLOW => Verdict::Ready,
        TestEnd::NothingFound
        | TestEnd::Failed {
            why: TestFailure::Refused(_),
            ..
        } => Verdict::Reserved(Reservation::Slow),
        TestEnd::Failed { .. } => Verdict::Reserved(Reservation::Unsteady),
    }
}

fn took(test: &ServerTest) -> Duration {
    test.steps.iter().map(|(_, took)| *took).sum()
}

fn failed(step: TestStep, why: TestFailure) -> Verdict {
    match (step, why) {
        (TestStep::Greeting, TestFailure::Refused(words)) => Verdict::NeedsPassword(words),
        (_, TestFailure::Refused(words)) if words == "HTTP 401" => Verdict::NeedsPassword(words),
        (step, why) => Verdict::Failed(step, why),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::super::directory::z3950;
    use super::*;
    use crate::source_servers::ServerPassword;

    /// A server that gives `ends` in their order, each after `seconds`.
    struct Made {
        ends: Mutex<Vec<TestEnd>>,
        words: Mutex<Vec<String>>,
        seconds: u64,
        moved_to: Option<String>,
    }

    impl ServerTester for Made {
        fn test(
            &self,
            _: &ServerEntry,
            word: &str,
            password: Option<&ServerPassword>,
        ) -> ServerTest {
            assert!(password.is_none());
            self.words.lock().unwrap().push(word.to_owned());
            ServerTest {
                steps: vec![(TestStep::Search, Duration::from_secs(self.seconds))],
                end: self.ends.lock().unwrap().remove(0),
                moved_to: self.moved_to.clone(),
            }
        }
    }

    fn read() -> TestEnd {
        TestEnd::Read {
            total: 40,
            record: "Atlas".to_owned(),
        }
    }

    fn refused(step: TestStep) -> TestEnd {
        TestEnd::Failed {
            step,
            why: TestFailure::Refused("no".to_owned()),
        }
    }

    fn verdict(ends: Vec<TestEnd>, seconds: u64) -> (Verdict, usize) {
        let server = z3950("A", "a.example.org", 210, "b").unwrap();
        let made = Made {
            ends: Mutex::new(ends),
            words: Mutex::default(),
            seconds,
            moved_to: None,
        };
        let mut rests = 0;
        let verdict = check(&made, &server, || rests += 1);
        let asked = made.words.into_inner().unwrap().len();
        assert!(asked <= MOST_SEARCHES);
        assert_eq!(rests + 1, asked, "it rests between two searches");
        (verdict, asked)
    }

    /// Item 38.
    #[test]
    fn a_server_that_finds_everything_or_nothing_is_not_accepted() {
        let nothing = || TestEnd::NothingFound;
        assert_eq!(verdict(vec![read(), nothing()], 1), (Verdict::Ready, 2));
        assert_eq!(
            verdict(vec![nothing(), read(), nothing()], 1),
            (Verdict::Ready, 3)
        );
        let refuses = vec![read(), refused(TestStep::Search)];
        assert_eq!(verdict(refuses, 1), (Verdict::Ready, 2));
        assert_eq!(
            verdict(vec![read(), read()], 1).0,
            Verdict::Useless(Useless::FindsAnything)
        );
        assert_eq!(
            verdict(vec![nothing(), nothing()], 1),
            (Verdict::Useless(Useless::FindsNothing), 2)
        );
    }

    /// Item 39.
    #[test]
    fn each_result_has_its_reason() {
        let slow = verdict(vec![read(), TestEnd::NothingFound], 6).0;
        assert_eq!(slow, Verdict::Reserved(Reservation::Slow));
        let silent = |step| TestEnd::Failed {
            step,
            why: TestFailure::TimedOut,
        };
        let unsteady = verdict(vec![read(), silent(TestStep::Connection)], 1).0;
        assert_eq!(unsteady, Verdict::Reserved(Reservation::Unsteady));
        assert!(unsteady.is_usable());

        let gone = verdict(vec![silent(TestStep::Connection)], 1);
        let expected = Verdict::Failed(TestStep::Connection, TestFailure::TimedOut);
        assert_eq!(gone, (expected, 1));
        assert!(!gone.0.is_usable());
        assert_eq!(
            verdict(vec![refused(TestStep::Greeting)], 1).0,
            Verdict::NeedsPassword("no".to_owned())
        );

        let made = Made {
            ends: Mutex::new(vec![read()]),
            words: Mutex::default(),
            seconds: 1,
            moved_to: Some("https://new.example.org/sru".to_owned()),
        };
        let server = z3950("A", "a.example.org", 210, "b").unwrap();
        assert_eq!(
            check(&made, &server, || {}),
            Verdict::Moved("https://new.example.org/sru".to_owned())
        );
    }
}
