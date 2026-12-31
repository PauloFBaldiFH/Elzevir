// SPDX-License-Identifier: GPL-3.0-or-later
use std::sync::Mutex;

use elzevir_marc::Subfield;

use super::*;

/// Pages in order.
struct Pages(Mutex<Vec<Page>>);

impl Repository for Pages {
    fn page(&self, _: &HarvestRequest, _: Option<&str>) -> Result<Page, PageError> {
        let mut pages = self.0.lock().unwrap();
        if pages.is_empty() {
            return Err(PageError::NoResponse("no response".to_owned()));
        }
        Ok(pages.remove(0))
    }
}

fn request() -> HarvestRequest {
    HarvestRequest::new("https://repositorio.example/oai", "marcxml", None, None).unwrap()
}

fn run(pages: Vec<Page>) -> Result<Harvested, HarvestError> {
    harvest(&Pages(Mutex::new(pages)), &request(), &mut Every(|| ()))
}

fn page(records: Vec<Sent>, token: Option<&str>) -> Page {
    Page {
        records,
        token: token.map(str::to_owned),
    }
}

fn titled(identifier: &str, title: &str) -> Sent {
    Sent {
        identifier: Some(identifier.to_owned()),
        deleted: false,
        content: Content::DublinCore(vec![Element {
            name: "title".to_owned(),
            text: title.to_owned(),
        }]),
    }
}

fn deleted(identifier: &str) -> Sent {
    Sent {
        deleted: true,
        ..titled(identifier, "")
    }
}

fn marc(leader: [u8; 24], fields: Vec<(&[u8; 3], &str)>) -> Sent {
    let fields = fields
        .into_iter()
        .map(|(tag, value)| {
            let tag = Tag::new(*tag);
            let value = value.as_bytes().to_vec();
            if tag.is_control() {
                return Field::Control { tag, value };
            }
            Field::Data {
                tag,
                indicators: *b"  ",
                subfields: vec![Subfield { code: b'a', value }],
            }
        })
        .collect();
    Sent {
        content: Content::Marc(Record { leader, fields }),
        ..titled("oai:x:9", "")
    }
}

/// Item 3: the last word of a repository about a record is the one that stays.
#[test]
fn a_record_that_comes_again_replaces_the_first() {
    let harvested = run(vec![
        page(vec![titled("1", "Antigo"), titled("2", "Outro")], Some("a")),
        page(vec![titled("1", "Novo"), deleted("2"), deleted("3")], None),
    ])
    .unwrap();
    assert_eq!((harvested.brought, harvested.repeated), (1, 2));
    assert!(harvested.marcxml.contains("Novo") && !harvested.marcxml.contains("Antigo"));
    assert_eq!(
        harvested.left_out,
        [
            ("2".to_owned(), LeftOut::Deleted),
            ("3".to_owned(), LeftOut::Deleted)
        ]
    );
}

#[test]
fn what_cannot_enter_is_told_with_its_reason() {
    let mut nameless = titled("x", "Sem número");
    nameless.identifier = None;
    let unknown = Sent {
        content: Content::Unknown,
        ..titled("5", "")
    };
    let harvested = run(vec![page(vec![nameless, titled("4", " "), unknown], None)]).unwrap();
    assert_eq!((harvested.brought, harvested.unidentified), (0, 1));
    assert_eq!(harvested.marcxml, "");
    assert_eq!(
        harvested.left_out,
        [
            ("4".to_owned(), LeftOut::NoTitle),
            ("5".to_owned(), LeftOut::Unknown)
        ]
    );
}

/// Item 4.
#[test]
fn a_record_keeps_its_number_and_one_without_gets_the_identifier() {
    let own = marc(
        *b"00000nam  2200000 a 4500",
        vec![(b"001", "77"), (b"003", "BR-X"), (b"245", "Livro")],
    );
    let xml = run(vec![page(vec![own], None)]).unwrap().marcxml;
    assert!(xml.contains("tag=\"001\">77<") && xml.contains("tag=\"003\">BR-X<"));

    let nobodys = marc(
        *b"00000nam  2200000 a 4500",
        vec![(b"001", "77"), (b"245", "Livro")],
    );
    let xml = run(vec![page(vec![nobodys], None)]).unwrap().marcxml;
    assert!(xml.contains("tag=\"001\">77<"));
    assert!(xml.contains("tag=\"003\">repositorio.example<"));

    let none = marc(
        *b"00000nam  2200000 a 4500",
        vec![(b"001", " "), (b"003", "BR-X"), (b"245", "Livro")],
    );
    let xml = run(vec![page(vec![none], None)]).unwrap().marcxml;
    assert!(xml.contains("tag=\"001\">oai:x:9<"));
    assert!(xml.contains("tag=\"003\">repositorio.example<") && !xml.contains("BR-X"));

    let unimarc = marc(*b"00000nam0 2200000   450 ", vec![(b"200", "Livre")]);
    let xml = run(vec![page(vec![unimarc], None)]).unwrap().marcxml;
    assert!(xml.contains("tag=\"001\">oai:x:9<") && !xml.contains("tag=\"003\""));
}

/// Items 7 and 8.
#[test]
fn a_harvest_that_does_not_end_keeps_nothing() {
    let looping = vec![
        page(vec![titled("1", "A")], Some("a")),
        page(vec![titled("2", "B")], Some("a")),
    ];
    assert_eq!(run(looping), Err(HarvestError::Loop { page: 2 }));

    let cut = vec![page(vec![titled("1", "A")], Some("a"))];
    assert!(matches!(run(cut), Err(HarvestError::Page { page: 2, .. })));

    let many = (0..=MAX_RECORDS).map(|n| deleted(&n.to_string())).collect();
    assert_eq!(
        run(vec![page(many, None)]),
        Err(HarvestError::TooLarge(Limit::Records))
    );
}

#[test]
fn a_request_is_checked_before_it_is_made() {
    let new = |address, format, set| HarvestRequest::new(address, format, set, None);
    assert!(matches!(
        new("ftp://x.example", "marcxml", None),
        Err(RequestProblem::Address(_))
    ));
    assert_eq!(
        new("https://x.example/oai?verb=Identify", "marcxml", None),
        Err(RequestProblem::Query)
    );
    assert_eq!(
        new("https://x.example/oai", " ", None),
        Err(RequestProblem::Format)
    );
    assert_eq!(
        new("https://x.example/oai", "oai_dc", Some("a b")),
        Err(RequestProblem::Set)
    );
}
