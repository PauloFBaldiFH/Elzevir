// SPDX-License-Identifier: GPL-3.0-or-later
//! The rules of the cover lookups (covers.md, items 19 to 23), with fictional ISBNs and
//! a fake network.

use std::collections::VecDeque;
use std::io::Cursor;

use image::{ImageFormat, Rgb, RgbImage};

use super::*;

#[test]
fn isbns_are_normalized_as_koha_does() {
    // Recorded on the oracle: GetNormalizedISBN on fictional texts.
    let recorded = include_str!("../../tests/data/koha-normalized-isbn-oracle.tsv");
    let mut cases = 0;
    for line in recorded.lines().filter(|line| !line.starts_with('#')) {
        let (text, koha) = line.split_once('\t').unwrap();
        let koha = (koha != "(none)").then(|| koha.to_owned());
        assert_eq!(normalized_isbn(text), koha, "{text:?}");
        cases += 1;
    }
    assert_eq!(cases, 21);
}

#[test]
fn the_first_valid_isbn_is_the_one_looked_up() {
    let isbns = ["978-0-306-40615-8", "9791090636071", "0306406152"];
    assert_eq!(first_isbn(isbns), Some("9791090636071".to_owned()));
    assert_eq!(first_isbn(["abc", "123"]), None);
}

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(second).unwrap()
}

#[test]
fn an_instance_is_due_once_in_thirty_days_and_never_after_a_removal() {
    let now = at(1_800_000_000);
    let mut candidate = CoverCandidate {
        instance: InstanceId(1),
        isbns: vec!["0-306-40615-2".to_owned()],
        last: None,
    };
    assert_eq!(candidate.due(now), Some("0306406152".to_owned()));
    let looked = |isbn: &str, ago: i64, blocked| LastLookup {
        isbn: isbn.to_owned(),
        at: at(1_800_000_000 - ago),
        blocked,
    };
    let day = 24 * 3600;
    candidate.last = Some(looked("0306406152", 29 * day, false));
    assert_eq!(candidate.due(now), None);
    candidate.last = Some(looked("0306406152", 30 * day, false));
    assert_eq!(candidate.due(now), Some("0306406152".to_owned()));
    // Edge case 13: a new first ISBN is looked up at once.
    candidate.last = Some(looked("8571647593", day, false));
    assert_eq!(candidate.due(now), Some("0306406152".to_owned()));
    // Item 20: a removed cover is never looked up again for the same ISBN.
    candidate.last = Some(looked("0306406152", 400 * day, true));
    assert_eq!(candidate.due(now), None);
    candidate.isbns = vec!["nothing".to_owned()];
    candidate.last = None;
    assert_eq!(candidate.due(now), None);
}

#[test]
fn sources_are_named_as_the_toml_names_them() {
    for source in OutsideSource::ALL {
        assert_eq!(OutsideSource::from_name(source.as_str()), Some(source));
    }
    assert_eq!(OutsideSource::from_name("syndetics"), None);
}

fn jpeg() -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    RgbImage::from_pixel(100, 160, Rgb([10, 20, 30]))
        .write_to(&mut bytes, ImageFormat::Jpeg)
        .unwrap();
    bytes.into_inner()
}

/// Answers in order, and the addresses asked.
struct Fake {
    answers: VecDeque<Result<Answer, RunStop>>,
    asked: Vec<String>,
}

impl Fetch for Fake {
    fn get(&mut self, url: &str, _limit: usize) -> Result<Answer, RunStop> {
        self.asked.push(url.to_owned());
        self.answers.pop_front().unwrap()
    }
}

fn ok(body: &[u8]) -> Answer {
    Answer {
        status: 200,
        body: body.to_vec(),
    }
}

const BOOKS: &[u8] = br#"{"ISBN:0306406152": {"title": "x", "cover": {
    "small": "https://covers.openlibrary.org/b/id/1162784-S.jpg",
    "medium": "https://covers.openlibrary.org/b/id/1162784-M.jpg"}},
  "ISBN:8571647593": {"title": "y"},
  "ISBN:080442957X": {"cover": {"medium": "https://covers.openlibrary.org/b/id/55-M.jpg"}}}"#;

#[test]
fn open_library_gives_covers_by_number_and_misses_the_rest() {
    let batch = [
        (InstanceId(1), "0306406152".to_owned()),
        (InstanceId(2), "8571647593".to_owned()),
        (InstanceId(3), "080442957X".to_owned()),
        (InstanceId(4), "9791090636071".to_owned()),
    ];
    let mut fake = Fake {
        answers: VecDeque::from([Ok(ok(BOOKS)), Ok(ok(&jpeg())), Ok(ok(b"not a picture"))]),
        asked: Vec::new(),
    };
    let looked = open_library(&mut fake, &batch).unwrap();
    assert_eq!(
        fake.asked,
        [
            "https://openlibrary.org/api/books?bibkeys=ISBN:0306406152,ISBN:8571647593,\
             ISBN:080442957X,ISBN:9791090636071&jscmd=data&format=json",
            "https://covers.openlibrary.org/b/id/1162784-M.jpg",
            "https://covers.openlibrary.org/b/id/55-M.jpg",
        ]
    );
    let found: Vec<Option<CoverSource>> = looked
        .iter()
        .map(|looked| looked.found.as_ref().map(|found| found.source))
        .collect();
    assert_eq!(
        found,
        [
            Some(CoverSource::OpenLibrary {
                cover_number: 1_162_784
            }),
            None,
            // An image the upload rules refuse is a miss.
            None,
            None,
        ]
    );
    assert_eq!(looked[0].found.as_ref().unwrap().cover.image().width, 100);
}

#[test]
fn a_refusal_or_an_unreadable_answer_stops_the_run() {
    let batch = [(InstanceId(1), "0306406152".to_owned())];
    let answer = |status: u16, body: &[u8]| Answer {
        status,
        body: body.to_vec(),
    };
    for (answers, stop) in [
        (vec![Ok(answer(429, b""))], RunStop::Refused),
        (vec![Ok(answer(200, b"<html>"))], RunStop::Unreadable),
        (vec![Ok(answer(500, b""))], RunStop::Unreadable),
        (vec![Err(RunStop::Unreachable)], RunStop::Unreachable),
        (vec![Ok(ok(BOOKS)), Ok(answer(403, b""))], RunStop::Refused),
        (vec![Ok(ok(BOOKS)), Err(RunStop::Spent)], RunStop::Spent),
    ] {
        let mut fake = Fake {
            answers: answers.into(),
            asked: Vec::new(),
        };
        assert_eq!(open_library(&mut fake, &batch), Err(stop));
    }
}
