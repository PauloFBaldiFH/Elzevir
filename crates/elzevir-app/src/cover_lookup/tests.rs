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
        .map(|looked| match &looked.found {
            Some(FoundCover::Kept { source, .. }) => Some(source.clone()),
            _ => None,
        })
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
    let Some(FoundCover::Kept { cover, .. }) = &looked[0].found else {
        panic!("a kept cover");
    };
    assert_eq!(cover.image().width, 100);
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

/// Google's answer, trimmed: a cover, a book without one, and an address elsewhere.
const GOOGLE: &[u8] = br#"var _GBSBookInfo = {"ISBN:8571647593":{"bib_key":"ISBN:8571647593",
  "thumbnail_url":"https://books.google.com/books/content?id=AbC-12_x\u0026printsec=frontcover\u0026img=1\u0026zoom=5\u0026edge=curl"},
  "ISBN:0306406152":{"bib_key":"ISBN:0306406152","preview":"noview"},
  "ISBN:080442957X":{"thumbnail_url":"https://elsewhere.example/books/content?id=1"},
  "ISBN:8535900001":{"thumbnail_url":"https://books.google.com/books/content?id=a\"onerror=x"}};"#;

#[test]
fn google_gives_addresses_on_its_own_host_only() {
    let links = google_links(GOOGLE).unwrap();
    // Edge case 19, and an address with a character no Google address has.
    assert_eq!(links.keys().collect::<Vec<_>>(), ["8571647593"]);
    let link = &links["8571647593"];
    assert_eq!(link.source(), LinkSource::Google);
    assert_eq!(
        link.thumbnail_url(),
        "https://books.google.com/books/content?id=AbC-12_x&printsec=frontcover&img=1&zoom=5&edge=curl"
    );
    assert_eq!(
        link.url(),
        "https://books.google.com/books/content?id=AbC-12_x&printsec=frontcover&img=1&zoom=1&edge=curl"
    );
    assert_eq!(google_links(b"<html>"), Err(RunStop::Unreadable));
    assert_eq!(
        CoverLink::stored("google", link.address()),
        Some(link.clone())
    );
}

#[test]
fn amazon_addresses_are_made_from_an_isbn_10() {
    let link = CoverLink::amazon("080442957X").unwrap();
    assert_eq!(
        link.url(),
        "https://images-na.ssl-images-amazon.com/images/P/080442957X.01.LZZZZZZZ.jpg"
    );
    assert_eq!(
        link.thumbnail_url(),
        "https://images-na.ssl-images-amazon.com/images/P/080442957X.01.TZZZZZZZ.jpg"
    );
    assert_eq!(CoverLink::stored("amazon", link.address()), Some(link));
    assert_eq!(CoverLink::amazon("9791090636071"), None);
    assert_eq!(CoverLink::amazon("08044\"957X"), None);
    assert_eq!(CoverLink::stored("syndetics", "https://x"), None);
}

/// Amazon's answer when it has no cover: a 1 × 1 GIF of 43 bytes.
const BLANK_GIF: &[u8] = &[
    0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x01, 0x00, 0x01, 0x00, 0x80, 0x00, 0x00, 0xff, 0xff, 0xff,
    0x00, 0x00, 0x00, 0x21, 0xf9, 0x04, 0x01, 0x00, 0x00, 0x00, 0x00, 0x2c, 0x00, 0x00, 0x00, 0x00,
    0x01, 0x00, 0x01, 0x00, 0x00, 0x02, 0x02, 0x44, 0x01, 0x00, 0x3b,
];

#[test]
fn amazon_keeps_an_address_only_for_a_jpeg() {
    let mut fake = Fake {
        answers: VecDeque::from([Ok(ok(&jpeg())), Ok(ok(BLANK_GIF))]),
        asked: Vec::new(),
    };
    assert_eq!(BLANK_GIF.len(), 43);
    let found = amazon(&mut fake, "0306406152").unwrap().unwrap();
    // The cover is one dark colour, 10 20 30, which is 1 1 2 in four bits.
    assert_eq!(found.sketch().unwrap().as_str(), "112".repeat(54));
    // Edge case 18.
    assert_eq!(amazon(&mut fake, "8571647593"), Ok(None));
    // An ISBN-13 asks nothing (edge case 12).
    assert_eq!(amazon(&mut fake, "9791090636071"), Ok(None));
    assert_eq!(fake.asked.len(), 2);
}

#[test]
fn the_sources_are_asked_in_order_each_for_what_is_still_missing() {
    let batch = [
        (InstanceId(1), "0306406152".to_owned()),
        (InstanceId(2), "8571647593".to_owned()),
        (InstanceId(3), "080442957X".to_owned()),
        (InstanceId(4), "9791090636071".to_owned()),
    ];
    let books = br#"{"ISBN:0306406152": {"cover": {"medium": "https://covers.openlibrary.org/b/id/7-M.jpg"}}}"#;
    let mut fake = Fake {
        answers: VecDeque::from([
            Ok(ok(books)),
            Ok(ok(&jpeg())),
            Ok(ok(GOOGLE)),
            Ok(ok(&jpeg())),
            Ok(ok(&jpeg())),
        ]),
        asked: Vec::new(),
    };
    let looked = look_up(
        &mut fake,
        &OutsideSource::ALL,
        &mut StoppedSources::default(),
        &batch,
    );
    assert_eq!(
        fake.asked[2],
        "https://books.google.com/books?bibkeys=ISBN:8571647593,ISBN:080442957X,\
         ISBN:9791090636071&jscmd=viewapi"
    );
    // Item 29: the list picture of Google's address is asked once, for its sketch.
    assert!(fake.asked[3].starts_with("https://books.google.com/books/content?id=AbC-12_x"));
    // Edge case 17: Google had 8571647593, so Amazon is asked only for 080442957X, and
    // never for the ISBN-13.
    assert_eq!(
        fake.asked[4],
        "https://images-na.ssl-images-amazon.com/images/P/080442957X.01.MZZZZZZZ.jpg"
    );
    assert_eq!(fake.asked.len(), 5);
    let kinds: Vec<Option<&str>> = looked
        .iter()
        .map(|entry| match &entry.found {
            Some(FoundCover::Kept { .. }) => Some("kept"),
            Some(FoundCover::Link(link)) => Some(link.source().as_str()),
            None => None,
        })
        .collect();
    assert_eq!(kinds, [Some("kept"), Some("google"), Some("amazon"), None]);
    let sketches = looked.iter().filter(|entry| match &entry.found {
        Some(FoundCover::Kept { cover, .. }) => !cover.sketch().as_str().is_empty(),
        Some(FoundCover::Link(link)) => link.sketch().is_some(),
        None => false,
    });
    assert_eq!(sketches.count(), 3);
}

#[test]
fn a_source_that_fails_is_passed_over_and_the_others_go_on() {
    let batch = [
        (InstanceId(1), "8571647593".to_owned()),
        (InstanceId(2), "0306406152".to_owned()),
    ];
    // Edge case 31: Open Library does not answer; Google has the first, and Amazon refuses
    // the second.
    let mut fake = Fake {
        answers: VecDeque::from([
            Err(RunStop::Unreachable),
            Ok(ok(GOOGLE)),
            Ok(ok(&jpeg())),
            Ok(Answer {
                status: 403,
                body: Vec::new(),
            }),
        ]),
        asked: Vec::new(),
    };
    let mut stopped = StoppedSources::default();
    let looked = look_up(&mut fake, &OutsideSource::ALL, &mut stopped, &batch);
    assert!(matches!(looked[0].found, Some(FoundCover::Link(_))));
    assert_eq!((&looked[1].found, looked[1].partial), (&None, true));
    assert_eq!(
        stopped.reasons().collect::<Vec<_>>(),
        [
            (OutsideSource::OpenLibrary, RunStop::Unreachable),
            (OutsideSource::Amazon, RunStop::Refused),
        ]
    );
    // The next batch asks Google alone.
    fake.answers.push_back(Ok(ok(b"var _GBSBookInfo = {};")));
    let looked = look_up(&mut fake, &OutsideSource::ALL, &mut stopped, &batch);
    assert_eq!(fake.asked.len(), 5);
    assert!(fake.asked[4].starts_with("https://books.google.com/books?"));
    assert!(looked.iter().all(|entry| entry.partial));
    // Once Google fails too, nothing is learned, so nothing is remembered.
    fake.answers.push_back(Ok(ok(b"<html>")));
    assert!(look_up(&mut fake, &OutsideSource::ALL, &mut stopped, &batch).is_empty());
    assert!(
        !OutsideSource::ALL[..3]
            .iter()
            .any(|source| stopped.asks(*source))
    );
}

#[test]
fn what_was_found_before_the_requests_ended_is_kept() {
    let batch = [
        (InstanceId(1), "0306406152".to_owned()),
        (InstanceId(2), "8571647593".to_owned()),
    ];
    let mut fake = Fake {
        answers: VecDeque::from([Ok(ok(&jpeg())), Err(RunStop::Spent)]),
        asked: Vec::new(),
    };
    let mut stopped = StoppedSources::default();
    let looked = look_up(
        &mut fake,
        &[OutsideSource::Amazon, OutsideSource::Google],
        &mut stopped,
        &batch,
    );
    // The second was not asked everywhere, so the next run looks it up again.
    assert_eq!(looked.len(), 1);
    assert_eq!(looked[0].instance, InstanceId(1));
    assert!(looked[0].found.is_some());
    assert!(stopped.spent());
}

#[test]
fn a_partial_miss_is_due_again_the_next_day() {
    let now = at(1_800_000_000);
    assert_eq!(remembered_from(now, false, false), now);
    assert_eq!(remembered_from(now, true, true), now);
    let from = remembered_from(now, false, true);
    assert_eq!(from + REMEMBER, now + RETRY);
}

#[test]
fn a_link_whose_picture_does_not_come_is_kept_without_a_sketch() {
    let link = CoverLink::amazon("0306406152").unwrap();
    let mut fake = Fake {
        answers: VecDeque::from([
            Ok(Answer {
                status: 404,
                body: Vec::new(),
            }),
            Ok(ok(b"<html>")),
            Ok(Answer {
                status: 429,
                body: Vec::new(),
            }),
        ]),
        asked: Vec::new(),
    };
    assert_eq!(sketched(&mut fake, link.clone()), Ok(link.clone()));
    assert_eq!(sketched(&mut fake, link.clone()), Ok(link.clone()));
    assert_eq!(sketched(&mut fake, link), Err(RunStop::Refused));
    assert_eq!(
        fake.asked[0],
        "https://images-na.ssl-images-amazon.com/images/P/0306406152.01.TZZZZZZZ.jpg"
    );
}

#[test]
fn no_source_asks_nothing_and_the_order_is_the_libraries() {
    let batch = [(InstanceId(1), "0306406152".to_owned())];
    let mut fake = Fake {
        answers: VecDeque::new(),
        asked: Vec::new(),
    };
    // Edge case 16.
    let looked = look_up(&mut fake, &[], &mut StoppedSources::default(), &batch);
    assert!(fake.asked.is_empty());
    assert_eq!(looked[0].found, None);
    let mut fake = Fake {
        answers: VecDeque::from([Ok(ok(&jpeg()))]),
        asked: Vec::new(),
    };
    let looked = look_up(
        &mut fake,
        &[OutsideSource::Amazon, OutsideSource::Google],
        &mut StoppedSources::default(),
        &batch,
    );
    assert_eq!(fake.asked.len(), 1);
    assert!(matches!(looked[0].found, Some(FoundCover::Link(_))));
}
