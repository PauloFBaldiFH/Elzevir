// SPDX-License-Identifier: GPL-3.0-or-later
//! The rules of the searches without an ISBN (covers.md, items 30 and 31), on trimmed,
//! fictional answers shaped as Open Library's.

use std::collections::VecDeque;
use std::io::Cursor;

use image::{ImageFormat, Rgb, RgbImage};

use super::*;
use crate::cover_lookup::{Answer, Fetch};

fn key() -> SearchKey {
    SearchKey::new(
        "Contos de Exemplo:",
        "Silva, Ana Fictícia, 1950-",
        "Editora Exemplo,",
        "[1998?]",
    )
    .unwrap()
}

#[test]
fn the_key_is_folded_and_the_heading_read_as_a_name() {
    let key = key();
    assert_eq!(key.title, "contos de exemplo");
    assert_eq!(key.author, "ana ficticia silva");
    assert_eq!(key.publisher, "editora exemplo");
    assert_eq!(key.year, "1998");
    assert_eq!(
        person_name("Grupo Fictício de Teatro"),
        "Grupo Fictício de Teatro"
    );
    assert_eq!(person_name("Silva, 1950-"), "Silva");
    assert_eq!(year("c2019"), Some("2019".to_owned()));
    assert_eq!(year("12345"), None);
    assert_eq!(year("s.d."), None);
    // Item 30: a missing value searches nothing.
    assert_eq!(SearchKey::new("Contos", "Silva, Ana", "", "1998"), None);
    assert_eq!(
        SearchKey::new("Contos", "Silva, Ana", "Exemplo", "s.d."),
        None
    );
}

#[test]
fn the_fingerprint_changes_with_any_of_the_four_values() {
    let base = key().fingerprint();
    assert_eq!(base.len(), 64);
    // Case, accents and punctuation do not change it.
    let same = SearchKey::new(
        "CONTOS DE EXEMPLO",
        "Silva, Ana Ficticia",
        "Editora Exemplo",
        "1998",
    )
    .unwrap();
    assert_eq!(same.fingerprint(), base);
    for other in [
        SearchKey::new(
            "Contos de exemplo 2",
            "Silva, Ana Fictícia",
            "Editora Exemplo",
            "1998",
        ),
        SearchKey::new(
            "Contos de exemplo",
            "Souza, Ana Fictícia",
            "Editora Exemplo",
            "1998",
        ),
        SearchKey::new(
            "Contos de exemplo",
            "Silva, Ana Fictícia",
            "Exemplo",
            "1998",
        ),
        SearchKey::new(
            "Contos de exemplo",
            "Silva, Ana Fictícia",
            "Editora Exemplo",
            "1999",
        ),
    ] {
        assert_ne!(other.unwrap().fingerprint(), base);
    }
}

fn candidate() -> SearchCandidate {
    SearchCandidate {
        instance: InstanceId(4),
        isbns: vec!["not an isbn".to_owned()],
        title: "Contos de exemplo".to_owned(),
        author: Some("Silva, Ana Fictícia, 1950-".to_owned()),
        publisher: Some("Editora Exemplo".to_owned()),
        date: Some("1998".to_owned()),
        last: None,
    }
}

#[test]
fn an_instance_is_searched_once_in_thirty_days_and_never_after_a_removal() {
    let now = Timestamp::from_second(1_800_000_000).unwrap();
    let day = 86_400;
    let mut candidate = candidate();
    assert_eq!(candidate.due(now), Some(key()));
    let searched = |ago: i64, blocked| LastSearch {
        fingerprint: key().fingerprint(),
        at: Timestamp::from_second(1_800_000_000 - ago).unwrap(),
        blocked,
    };
    candidate.last = Some(searched(29 * day, false));
    assert_eq!(candidate.due(now), None);
    candidate.last = Some(searched(30 * day, false));
    assert!(candidate.due(now).is_some());
    candidate.last = Some(searched(400 * day, true));
    assert_eq!(candidate.due(now), None);
    // A changed value searches again at once.
    candidate.publisher = Some("Outra Editora".to_owned());
    assert!(candidate.due(now).is_some());
    // Edge case 23: no year, no search; a valid ISBN is looked up instead (item 30).
    candidate.date = None;
    assert_eq!(candidate.due(now), None);
    let mut with_isbn = self::candidate();
    with_isbn.isbns.push("0-306-40615-2".to_owned());
    assert_eq!(with_isbn.due(now), None);
}

#[test]
fn the_search_address_quotes_each_folded_value() {
    assert_eq!(
        open_library_search_url(&key()),
        "https://openlibrary.org/search.json?q=title%3A%22contos+de+exemplo%22+author%3A%22ana\
         +ficticia+silva%22+publisher%3A%22editora+exemplo%22+publish%5Fyear%3A1998&fields=key,\
         editions,editions.key,editions.title,editions.cover_i,editions.publisher,\
         editions.publish_date&limit=2"
    );
}

fn answer(works: &str) -> Vec<u8> {
    format!(r#"{{"numFound": 1, "start": 0, "docs": [{works}]}}"#).into_bytes()
}

fn work(found: u64, editions: &str) -> String {
    format!(
        r#"{{"key": "/works/OL1W", "editions": {{"numFound": {found}, "docs": [{editions}]}}}}"#
    )
}

const EDITION: &str = r#"{"key": "/books/OL1M", "title": "Contos de exemplo", "cover_i": 4242,
    "publisher": ["Editora Exemplo"], "publish_date": ["março 1998"]}"#;

#[test]
fn only_one_edition_that_matches_all_four_gives_its_cover() {
    let key = key();
    assert_eq!(
        open_library_edition(&answer(&work(1, EDITION)), &key),
        Ok(Some(4242))
    );
    // Edge case 23: several editions match.
    assert_eq!(
        open_library_edition(&answer(&work(4, EDITION)), &key),
        Ok(None)
    );
    // Two Works match.
    let two = format!("{},{}", work(1, EDITION), work(1, EDITION));
    assert_eq!(open_library_edition(&answer(&two), &key), Ok(None));
    // Edge case 24: another publisher, which the search's words let through.
    let other = EDITION.replace("Editora Exemplo", "Exemplo Livros");
    assert_eq!(
        open_library_edition(&answer(&work(1, &other)), &key),
        Ok(None)
    );
    // Another year, another title, no cover.
    let later = EDITION.replace("1998", "2001");
    assert_eq!(
        open_library_edition(&answer(&work(1, &later)), &key),
        Ok(None)
    );
    let longer = EDITION.replace("Contos de exemplo", "Contos de exemplo e outros");
    assert_eq!(
        open_library_edition(&answer(&work(1, &longer)), &key),
        Ok(None)
    );
    let bare = EDITION.replace(r#""cover_i": 4242,"#, "");
    assert_eq!(
        open_library_edition(&answer(&work(1, &bare)), &key),
        Ok(None)
    );
    assert_eq!(open_library_edition(&answer(""), &key), Ok(None));
    assert_eq!(
        open_library_edition(b"<html>", &key),
        Err(RunStop::Unreadable)
    );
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

fn ok(body: Vec<u8>) -> Answer {
    Answer { status: 200, body }
}

fn jpeg() -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    RgbImage::from_pixel(100, 160, Rgb([10, 20, 30]))
        .write_to(&mut bytes, ImageFormat::Jpeg)
        .unwrap();
    bytes.into_inner()
}

#[test]
fn a_found_edition_s_cover_is_fetched_by_its_number_and_kept() {
    let mut fake = Fake {
        answers: VecDeque::from([ok(answer(&work(1, EDITION))), ok(jpeg())]),
        asked: Vec::new(),
    };
    let found = open_library_search(&mut fake, &key()).unwrap();
    assert!(matches!(
        found,
        Some(FoundCover::Kept {
            source: CoverSource::OpenLibrary { cover_number: 4242 },
            ..
        })
    ));
    assert_eq!(
        fake.asked[1],
        "https://covers.openlibrary.org/b/id/4242-M.jpg"
    );
    // A miss asks nothing more; a refusal stops the run.
    let mut fake = Fake {
        answers: VecDeque::from([
            ok(answer(&work(2, EDITION))),
            Answer {
                status: 429,
                body: Vec::new(),
            },
        ]),
        asked: Vec::new(),
    };
    assert_eq!(open_library_search(&mut fake, &key()), Ok(None));
    assert_eq!(fake.asked.len(), 1);
    assert_eq!(
        open_library_search(&mut fake, &key()),
        Err(RunStop::Refused)
    );
}

#[test]
fn the_archive_search_names_the_title_and_the_longer_words() {
    assert_eq!(
        internet_archive_search_url(&key()),
        "https://archive.org/advancedsearch.php?q=title%3A%28%22contos+de+exemplo%22%29+AND\
         +creator%3A%28ana+AND+ficticia+AND+silva%29+AND+publisher%3A%28editora+AND+exemplo%29\
         +AND+year%3A1998+AND+mediatype%3Atexts&fl%5B%5D=identifier&fl%5B%5D=title\
         &fl%5B%5D=publisher&fl%5B%5D=year&rows=2&output=json"
    );
}

fn archive(found: u64, items: &str) -> Vec<u8> {
    format!(r#"{{"responseHeader": {{"status": 0}}, "response": {{"numFound": {found}, "start": 0, "docs": [{items}]}}}}"#)
        .into_bytes()
}

const ITEM: &str = r#"{"identifier": "contosdeexemplo00silv", "title": "Contos de exemplo",
    "publisher": "Cidade Fictícia : Editora Exemplo", "year": 1998}"#;

#[test]
fn only_one_archive_item_that_matches_gives_its_identifier() {
    let key = key();
    let found = internet_archive_item(&archive(1, ITEM), &key)
        .unwrap()
        .unwrap();
    assert_eq!(found.as_str(), "contosdeexemplo00silv");
    // Lists and strings are both read.
    let listed = ITEM
        .replace(
            r#""Cidade Fictícia : Editora Exemplo""#,
            r#"["Outra", "Editora Exemplo"]"#,
        )
        .replace("1998", "\"1998\"");
    assert!(
        internet_archive_item(&archive(1, &listed), &key)
            .unwrap()
            .is_some()
    );
    // Edge case 25: two items match.
    let two = format!("{ITEM},{ITEM}");
    assert_eq!(internet_archive_item(&archive(2, &two), &key), Ok(None));
    // Another publisher, part of a word, another year or title.
    for other in [
        ITEM.replace("Editora Exemplo", "Editora Exemplos"),
        ITEM.replace("1998", "1999"),
        ITEM.replace(r#""title": "Contos de exemplo""#, r#""title": "Contos""#),
        ITEM.replace("contosdeexemplo00silv", "contos/../x"),
    ] {
        assert_eq!(
            internet_archive_item(&archive(1, &other), &key),
            Ok(None),
            "{other}"
        );
    }
    assert_eq!(internet_archive_item(b"[]", &key), Err(RunStop::Unreadable));
}

#[test]
fn the_archive_is_searched_after_open_library_misses() {
    let mut fake = Fake {
        answers: VecDeque::from([
            ok(answer(&work(2, EDITION))),
            ok(archive(1, ITEM)),
            ok(jpeg()),
        ]),
        asked: Vec::new(),
    };
    let mut stopped = StoppedSources::default();
    let found = search(&mut fake, &OutsideSource::ALL, &mut stopped, &key()).unwrap();
    let Some(FoundCover::Kept { source, .. }) = found.found else {
        panic!("the Archive's picture is kept");
    };
    assert_eq!(
        source,
        CoverSource::InternetArchive {
            identifier: ArchiveIdentifier::parse("contosdeexemplo00silv").unwrap()
        }
    );
    assert!(fake.asked[1].starts_with("https://archive.org/advancedsearch.php?"));
    assert_eq!(
        fake.asked[2],
        "https://archive.org/services/img/contosdeexemplo00silv"
    );
    // Only the sources listed are asked, and Open Library's find stops the search.
    let mut fake = Fake {
        answers: VecDeque::from([ok(answer(&work(1, EDITION))), ok(jpeg())]),
        asked: Vec::new(),
    };
    assert!(
        search(&mut fake, &OutsideSource::ALL, &mut stopped, &key())
            .unwrap()
            .found
            .is_some()
    );
    assert_eq!(fake.asked.len(), 2);
    let mut fake = Fake {
        answers: VecDeque::new(),
        asked: Vec::new(),
    };
    let isbn_only = [OutsideSource::Google, OutsideSource::Amazon];
    let nothing = SearchOutcome {
        found: None,
        partial: false,
    };
    assert_eq!(
        search(&mut fake, &isbn_only, &mut stopped, &key()),
        Some(nothing)
    );
    assert!(fake.asked.is_empty());
}

#[test]
fn a_search_goes_on_at_the_archive_when_open_library_is_down() {
    // Edge case 31: Open Library refuses, and the Archive has nothing.
    let refused = || Answer {
        status: 429,
        body: Vec::new(),
    };
    let mut fake = Fake {
        answers: VecDeque::from([refused(), ok(archive(0, ""))]),
        asked: Vec::new(),
    };
    let mut stopped = StoppedSources::default();
    let outcome = search(&mut fake, &OutsideSource::ALL, &mut stopped, &key());
    let partial = SearchOutcome {
        found: None,
        partial: true,
    };
    assert_eq!(outcome, Some(partial.clone()));
    // The next Instance is searched at the Archive alone.
    fake.answers.push_back(ok(archive(0, "")));
    let outcome = search(&mut fake, &OutsideSource::ALL, &mut stopped, &key());
    assert_eq!(outcome, Some(partial));
    assert_eq!(fake.asked.len(), 3);
    assert!(fake.asked[2].starts_with("https://archive.org/"));
    // With both down nothing was learned, so nothing is remembered.
    fake.answers.push_back(refused());
    assert_eq!(
        search(&mut fake, &OutsideSource::ALL, &mut stopped, &key()),
        None
    );
}
