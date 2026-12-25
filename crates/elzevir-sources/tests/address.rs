// SPDX-License-Identifier: GPL-3.0-or-later
//! The record at an address, from a site whose pages are a table
//! (docs/specs/catalog/copy-cataloging.md, items 34 to 34c). No test touches the network.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helpers fail the test on error"
)]

use std::sync::Mutex;
use std::time::Duration;

use elzevir_app::drafts::{Draft, approved};
use elzevir_app::record_address::{AtAddress, RecordAddress};
use elzevir_app::source_search::NoAnswer;
use elzevir_sources::{ACCEPTED, HttpAnswer, TIME_LIMIT, Transport, TransportError, record_at};

/// The fixture of the mapping: one document with the Work and its Instance.
const BOOK: &str = include_str!("../../elzevir-app/tests/data/bibframe/book.rdf");
const MARC: &[u8] = include_bytes!("../../elzevir-app/tests/data/bibframe/book.xml");

/// What a page answers: its status and its bytes.
type Page = Result<(u16, Vec<u8>), TransportError>;

/// A site by the path of each page, and the paths asked for.
struct Site {
    pages: Vec<(&'static str, Page)>,
    asked: Mutex<Vec<String>>,
}

impl Transport for Site {
    fn get(
        &self,
        url: &str,
        _: Option<&str>,
        _: bool,
        _: Duration,
    ) -> Result<HttpAnswer, TransportError> {
        panic!("{url} is asked for in the forms this catalog reads");
    }

    fn get_as(
        &self,
        url: &str,
        accept: &str,
        timeout: Duration,
    ) -> Result<HttpAnswer, TransportError> {
        assert_eq!(accept, ACCEPTED);
        assert!(timeout <= TIME_LIMIT);
        let path = url.strip_prefix("https://catalog.example.org/").unwrap();
        self.asked.lock().unwrap().push(path.to_owned());
        let page = self.pages.iter().find(|(own, _)| *own == path);
        let (status, body) = page.map_or(Ok((404, Vec::new())), |(_, page)| page.clone())?;
        Ok(HttpAnswer {
            status,
            body,
            retry_after: None,
            moved_to: None,
        })
    }
}

/// What is at `path`, and the paths asked for.
fn read(path: &str, pages: Vec<(&'static str, Page)>) -> (AtAddress, Vec<String>) {
    let site = Site {
        pages,
        asked: Mutex::default(),
    };
    let address = RecordAddress::new(&format!("https://catalog.example.org/{path}")).unwrap();
    let found = record_at(&site, &address);
    (found, site.asked.into_inner().unwrap())
}

/// The titles of the Work and of the Instance of each draft.
fn titles(found: &AtAddress) -> Vec<(String, String)> {
    let AtAddress::Found(drafts) = found else {
        panic!("a record was found: {found:?}");
    };
    let both = |draft: &Draft| {
        let new = approved(draft).unwrap();
        assert_eq!(
            new.instance.origin.as_deref(),
            Some("address:catalog.example.org")
        );
        (new.work_title, new.instance.title)
    };
    drafts.iter().map(both).collect()
}

fn page(resources: &str) -> (u16, Vec<u8>) {
    let page = format!(
        "@prefix bf: <http://id.loc.gov/ontologies/bibframe/> .\n\
         @prefix c: <https://catalog.example.org/> .\n{resources}"
    );
    (200, page.into_bytes())
}

fn instance(number: u8) -> (u16, Vec<u8>) {
    page(&format!(
        "c:i{number} a bf:Instance ; bf:instanceOf c:w ;\n\
         bf:title [ a bf:Title ; bf:mainTitle \"O rio, {number}\" ] ."
    ))
}

fn work() -> (u16, Vec<u8>) {
    page(
        "c:w a bf:Work ; bf:title [ a bf:Title ; bf:mainTitle \"The river\" ] ;\n\
         bf:hasInstance c:i1, c:i2, c:i3, c:i4 .",
    )
}

#[test]
fn one_document_or_one_for_each_resource_give_the_record() {
    let (found, asked) = read("book", vec![("book", Ok((200, BOOK.into())))]);
    let AtAddress::Found(drafts) = &found else {
        panic!("{found:?}");
    };
    assert_eq!(drafts[0].summary.title, "O rio das águas claras : romance");
    assert_eq!((drafts.len(), asked.len()), (1, 1));

    let (found, _) = read("marc", vec![("marc", Ok((200, MARC.into())))]);
    let AtAddress::Found(drafts) = &found else {
        panic!("{found:?}");
    };
    assert_eq!(drafts[0].summary.isbns, ["9780000000002"]);

    // The Instance names its Work, which has an address of its own.
    let (found, asked) = read("i1", vec![("i1", Ok(instance(1))), ("w", Ok(work()))]);
    assert_eq!(titles(&found), [("The river".into(), "O rio, 1".into())]);
    assert_eq!(asked, ["i1", "w"]);
    // Without it, the Instance is still a record.
    let (found, _) = read("i1", vec![("i1", Ok(instance(1)))]);
    assert_eq!(titles(&found), [("O rio, 1".into(), "O rio, 1".into())]);

    // A Work gives a record for each of its first Instances that answers.
    let pages = vec![
        ("w", Ok(work())),
        ("i1", Ok(instance(1))),
        ("i3", Ok(instance(3))),
    ];
    let (found, asked) = read("w", pages);
    assert_eq!(
        titles(&found),
        [
            ("The river".into(), "O rio, 1".into()),
            ("The river".into(), "O rio, 3".into())
        ]
    );
    assert_eq!(asked, ["w", "i1", "i2", "i3"]);
}

#[test]
fn an_address_without_a_record_says_why() {
    let html = b"<!DOCTYPE html><html><title>Catalog</title></html>".to_vec();
    for (answer, expected) in [
        (Ok((200, html)), AtAddress::NoRecord),
        (Ok((200, b"{}".to_vec())), AtAddress::NoRecord),
        (Ok((200, Vec::new())), AtAddress::NoRecord),
        (Ok((429, Vec::new())), AtAddress::Status(429)),
        (Err(TransportError::TooLarge), AtAddress::NoRecord),
        (
            Err(TransportError::NotPublic),
            AtAddress::NoResponse(NoAnswer::NotPublic),
        ),
    ] {
        let (found, asked) = read("page", vec![("page", answer)]);
        assert_eq!((found, asked.len()), (expected, 1));
    }
}
