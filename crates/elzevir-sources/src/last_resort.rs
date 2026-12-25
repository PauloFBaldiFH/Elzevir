// SPDX-License-Identifier: GPL-3.0-or-later
//! The Brazilian Book Chamber, Open Library and Crossref, asked for one ISBN when no server
//! had it (docs/specs/catalog/copy-cataloging.md, items 35 to 35e): one request at a time to each,
//! a second apart, and none while one asks to be left alone.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use elzevir_app::basic_records::{BasicAnswers, BasicIsbn, BasicSource};
use elzevir_app::record_address::AtAddress;
use elzevir_app::source_health::PauseReason;
use elzevir_app::source_search::NoAnswer;

use crate::{HttpAnswer, Transport, TransportError, no_answer};

/// The time a service has to answer.
const TIME_LIMIT: Duration = Duration::from_secs(10);
/// The time between two requests to one service: what Open Library asks of a program that
/// does not say who runs it.
const APART: Duration = Duration::from_secs(1);
/// How long a service that asks for less, and does not say for how long, is left alone.
const REST: Duration = Duration::from_mins(1);
/// The longest it is left alone.
const MOST_REST: Duration = Duration::from_hours(24);

/// When each service may be asked again, for every search of the program.
#[derive(Default)]
pub(crate) struct Turns([Mutex<Turn>; BasicSource::ALL.len()]);

/// The turn of one service. Whoever holds it is the one asking.
#[derive(Default)]
struct Turn {
    /// When the next request may go.
    next: Option<Instant>,
    /// Until when the service asked to be left alone.
    rest: Option<Instant>,
}

impl Turn {
    /// How long to wait at `now` before the next request, or how long the service is still
    /// left alone.
    fn wait(&self, now: Instant) -> Result<Duration, Duration> {
        let left = |until: Option<Instant>| {
            until.map_or(Duration::ZERO, |until| until.saturating_duration_since(now))
        };
        let rest = left(self.rest);
        if rest.is_zero() {
            Ok(left(self.next))
        } else {
            Err(rest)
        }
    }

    /// Counts a request that ended at `now` with `answer`.
    fn ended(&mut self, now: Instant, answer: Option<&HttpAnswer>) {
        self.next = now.checked_add(APART);
        if let Some(answer) = answer.filter(|answer| matches!(answer.status, 429 | 503)) {
            let rest = answer.retry_after.unwrap_or(REST).min(MOST_REST);
            self.rest = now.checked_add(rest);
        }
    }
}

/// What the services know of `isbn`: each is asked only when those before give nothing, and
/// only when it can know it.
pub(crate) fn basic_records(
    transport: &impl Transport,
    turns: &Turns,
    isbn: &BasicIsbn,
) -> BasicAnswers {
    let mut answers = BasicAnswers::new();
    for (source, turn) in BasicSource::ALL.into_iter().zip(&turns.0) {
        if !source.may_know(isbn) {
            continue;
        }
        let answer = asked(transport, turn, source, isbn);
        let found = matches!(answer, AtAddress::Found(_));
        answers.push((source, answer));
        if found {
            break;
        }
    }
    answers
}

fn asked(
    transport: &impl Transport,
    turn: &Mutex<Turn>,
    source: BasicSource,
    isbn: &BasicIsbn,
) -> AtAddress {
    // The times are whole even when somebody panicked while asking.
    let mut turn = turn.lock().unwrap_or_else(PoisonError::into_inner);
    match turn.wait(Instant::now()) {
        Ok(wait) => std::thread::sleep(wait),
        Err(left) => {
            return AtAddress::NoResponse(NoAnswer::Paused {
                why: PauseReason::AskedForLess,
                left,
            });
        }
    }
    let answer = transport.get_as(&source.address(isbn), "application/json", TIME_LIMIT);
    turn.ended(Instant::now(), answer.as_ref().ok());
    match answer {
        Ok(answer) if (200..300).contains(&answer.status) => source
            .draft(isbn, &answer.body)
            .map_or(AtAddress::NoRecord, |draft| AtAddress::Found(vec![draft])),
        // How `BrasilAPI` says that there is no such book.
        Ok(answer) if answer.status == 404 => AtAddress::NoRecord,
        Ok(answer) => AtAddress::Status(answer.status),
        Err(TransportError::TooLarge) => AtAddress::NoRecord,
        Err(error) => AtAddress::NoResponse(no_answer(error, true, TIME_LIMIT)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FOUND: &str = r#"{"message": {"items": [{"title": ["The river"]}]}}"#;

    /// What each service answers, and what was asked.
    struct Services {
        chamber: (u16, &'static str),
        open_library: (u16, &'static str),
        crossref: (u16, &'static str),
        asked: Mutex<Vec<String>>,
    }

    impl Services {
        fn new(open_library: (u16, &'static str), crossref: (u16, &'static str)) -> Self {
            Self {
                chamber: (404, ""),
                open_library,
                crossref,
                asked: Mutex::default(),
            }
        }
    }

    impl Transport for Services {
        fn get(
            &self,
            url: &str,
            login: Option<&str>,
            own_network: bool,
            _: Duration,
        ) -> Result<HttpAnswer, TransportError> {
            assert!(login.is_none() && !own_network);
            self.asked.lock().unwrap().push(url.to_owned());
            let (status, body) = if url.starts_with("https://brasilapi.com.br/") {
                self.chamber
            } else if url.starts_with("https://openlibrary.org/") {
                self.open_library
            } else {
                assert!(url.starts_with("https://api.crossref.org/"), "{url}");
                self.crossref
            };
            Ok(HttpAnswer {
                status,
                body: body.as_bytes().to_vec(),
                retry_after: None,
                moved_to: None,
            })
        }
    }

    #[test]
    fn the_second_service_is_asked_only_when_the_first_has_nothing() {
        let isbn = BasicIsbn::new("9780000000002").unwrap();
        let known = r#"{"ISBN:9780000000002": {"title": "The river"}}"#;
        let ask = |open_library, crossref| {
            let services = Services::new(open_library, crossref);
            let answers = basic_records(&services, &Turns::default(), &isbn);
            let found = |answer| matches!(answer, AtAddress::Found(_));
            let answers: Vec<_> = answers
                .into_iter()
                .map(|(source, answer)| (source, found(answer)))
                .collect();
            assert_eq!(services.asked.into_inner().unwrap().len(), answers.len());
            answers
        };
        let (first, second) = (BasicSource::OpenLibrary, BasicSource::Crossref);
        assert_eq!(ask((200, known), (200, FOUND)), [(first, true)]);
        assert_eq!(
            ask((200, "{}"), (200, FOUND)),
            [(first, false), (second, true)]
        );
        assert_eq!(ask((500, ""), (404, "")), [(first, false), (second, false)]);
    }

    /// Item 35e.
    #[test]
    fn a_book_of_brazil_is_asked_for_first_where_it_was_registered() {
        let isbn = BasicIsbn::new("9788500000003").unwrap();
        let ask = |chamber| {
            let mut services = Services::new((200, "{}"), (200, FOUND));
            services.chamber = chamber;
            basic_records(&services, &Turns::default(), &isbn)
        };
        let found = ask((200, r#"{"title": "O rio"}"#));
        assert!(
            matches!(
                found.as_slice(),
                [(BasicSource::BrazilianBookChamber, AtAddress::Found(_))]
            ),
            "{found:?}"
        );
        let missing = ask((404, r#"{"message": "ISBN não encontrado"}"#));
        assert_eq!(missing.len(), 3);
        assert_eq!(missing[0].1, AtAddress::NoRecord);
        assert_eq!(ask((500, ""))[0].1, AtAddress::Status(500));
    }

    #[test]
    fn a_service_that_asks_for_less_is_left_alone() {
        let isbn = BasicIsbn::new("9780000000002").unwrap();
        let (services, turns) = (Services::new((429, ""), (200, "{}")), Turns::default());
        let first = basic_records(&services, &turns, &isbn);
        assert_eq!(first[0].1, AtAddress::Status(429));
        let second = asked(&services, &turns.0[1], BasicSource::OpenLibrary, &isbn);
        let AtAddress::NoResponse(NoAnswer::Paused { why, .. }) = second else {
            panic!("it is left alone: {second:?}");
        };
        assert_eq!(why, PauseReason::AskedForLess);
        assert_eq!(services.asked.into_inner().unwrap().len(), 2);
    }

    /// Item 35b, with a simulated clock.
    #[test]
    fn requests_go_a_second_apart_and_a_rest_lasts_what_was_asked() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let answer = |status, wait: Option<u64>| HttpAnswer {
            status,
            body: Vec::new(),
            retry_after: wait.map(Duration::from_secs),
            moved_to: None,
        };
        let mut turn = Turn::default();
        assert_eq!(turn.wait(at(0)), Ok(Duration::ZERO));
        turn.ended(at(0), None);
        assert_eq!(turn.wait(at(0)), Ok(APART));
        assert_eq!(turn.wait(at(1)), Ok(Duration::ZERO));

        turn.ended(at(10), Some(&answer(429, None)));
        assert_eq!(turn.wait(at(10)), Err(REST));
        assert_eq!(turn.wait(at(70)), Ok(Duration::ZERO));
        turn.ended(at(100), Some(&answer(503, Some(300))));
        assert_eq!(turn.wait(at(399)), Err(Duration::from_secs(1)));
        assert_eq!(turn.wait(at(400)), Ok(Duration::ZERO));
        turn.ended(at(500), Some(&answer(429, Some(1_000_000))));
        assert_eq!(turn.wait(at(500)), Err(MOST_REST));
        // Any other refusal asks for no rest.
        let mut other = Turn::default();
        other.ended(at(0), Some(&answer(404, Some(300))));
        assert_eq!(other.wait(at(1)), Ok(Duration::ZERO));
    }
}
