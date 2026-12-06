// SPDX-License-Identifier: GPL-3.0-or-later
//! "Look for covers" (covers.md, item 33) on trimmed, fictional answers shaped as Open
//! Library's and the Internet Archive's.

use std::collections::VecDeque;

use super::*;
use crate::cover_lookup::Answer;

fn key() -> ChoiceKey {
    ChoiceKey::new(
        "Contos de exemplo",
        Some("Silva, Ana Fictícia, 1950-"),
        Some("Editora Exemplo"),
        Some("1998"),
    )
    .unwrap()
}

#[test]
fn a_form_value_names_its_source_and_is_checked_again() {
    for source in [
        ChoiceSource::OpenLibrary { cover_number: 42 },
        ChoiceSource::InternetArchive {
            identifier: ArchiveIdentifier::parse("contos00silv").unwrap(),
        },
    ] {
        assert_eq!(ChoiceSource::from_form(&source.form_value()), Some(source));
    }
    for refused in ["ol:0", "ol:-1", "ol:x", "ia:a/b", "ia:", "gb:1", "42"] {
        assert_eq!(ChoiceSource::from_form(refused), None, "{refused}");
    }
    assert_eq!(
        ChoiceSource::from_form("ia:contos00silv")
            .unwrap()
            .picture_url(),
        "https://archive.org/services/img/contos00silv"
    );
    assert_eq!(ChoiceKey::new("  ", None, None, None), None);
}

#[test]
fn only_work_keys_are_followed() {
    let body = br#"{"docs": [{"key": "/works/OL12W"}, {"key": "/works/../x"},
        {"key": "/books/OL1M"}, {"key": "/works/OL7W"}, {"key": "/works/OL8W"}]}"#;
    assert_eq!(
        open_library_works(body).unwrap(),
        ["/works/OL12W", "/works/OL7W"]
    );
    assert_eq!(
        open_library_editions_url("/works/OL12W"),
        "https://openlibrary.org/works/OL12W/editions.json?limit=100"
    );
}

const EDITIONS_BODY: &[u8] = br#"{"size": 3, "entries": [
    {"title": "Contos de exemplo", "publishers": ["Outra Casa"], "publish_date": "2001", "covers": [-1, 77]},
    {"title": "Contos de exemplo", "publishers": ["Editora Exemplo"], "publish_date": "1998", "covers": [55]},
    {"title": "Contos de exemplo", "publishers": ["Editora Exemplo"], "publish_date": "1990"}]}"#;

const ARCHIVE_BODY: &[u8] = br#"{"response": {"numFound": 2, "docs": [
    {"identifier": "contos00silv", "title": "Contos de exemplo",
     "publisher": "Cidade : Editora Exemplo", "year": 1990},
    {"identifier": "bad/id", "title": "x"}]}}"#;

#[test]
fn the_closest_editions_come_first_from_both_sources() {
    let mut fake = Fake {
        answers: VecDeque::from([
            ok(br#"{"docs": [{"key": "/works/OL12W"}]}"#),
            ok(EDITIONS_BODY),
            ok(ARCHIVE_BODY),
        ]),
        asked: Vec::new(),
    };
    let choices = find_choices(&mut fake, &OutsideSource::ALL, &key()).unwrap();
    let sources: Vec<String> = choices.iter().map(|c| c.source.form_value()).collect();
    // Same publisher and year; then the Archive's same publisher; then the rest. The
    // edition without a cover and the bad identifier are left out.
    assert_eq!(sources, ["ol:55", "ia:contos00silv", "ol:77"]);
    assert_eq!(choices[2].publisher.as_deref(), Some("Outra Casa"));
    assert_eq!(choices[2].year.as_deref(), Some("2001"));
    assert_eq!(
        fake.asked[0],
        "https://openlibrary.org/search.json?q=title%3A%22contos+de+exemplo%22+author%3A%22ana\
         +ficticia+silva%22&fields=key&limit=2"
    );
    assert!(fake.asked[2].contains("creator%3A%28ana+AND+ficticia+AND+silva%29"));
    // A refusal stops the search.
    let mut fake = Fake {
        answers: VecDeque::from([Answer {
            status: 429,
            body: Vec::new(),
        }]),
        asked: Vec::new(),
    };
    assert_eq!(
        find_choices(&mut fake, &OutsideSource::ALL, &key()),
        Err(RunStop::Refused)
    );
}

#[test]
fn at_most_twelve_choices_are_shown() {
    let entries: Vec<String> = (1..=20)
        .map(|number| format!(r#"{{"title": "t", "covers": [{number}]}}"#))
        .collect();
    let body = format!(r#"{{"entries": [{}]}}"#, entries.join(","));
    let mut fake = Fake {
        answers: VecDeque::from([
            ok(br#"{"docs": [{"key": "/works/OL1W"}]}"#),
            ok(body.as_bytes()),
        ]),
        asked: Vec::new(),
    };
    let choices = find_choices(&mut fake, &[OutsideSource::OpenLibrary], &key()).unwrap();
    assert_eq!(choices.len(), MAX_CHOICES);
}

struct Fake {
    answers: VecDeque<Answer>,
    asked: Vec<String>,
}

impl Fetch for Fake {
    fn get(&mut self, url: &str, _limit: usize) -> Result<Answer, RunStop> {
        self.asked.push(url.to_owned());
        self.answers.pop_front().ok_or(RunStop::Unreachable)
    }
}

fn ok(body: &[u8]) -> Answer {
    Answer {
        status: 200,
        body: body.to_vec(),
    }
}
