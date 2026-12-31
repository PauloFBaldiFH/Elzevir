// SPDX-License-Identifier: GPL-3.0-or-later
use std::sync::Mutex;

use elzevir_app::import::harvest::{Every, HarvestError, LeftOut, harvest};

use super::*;
use crate::TransportError;

/// Answers in order, and keeps what was asked.
struct Answers {
    answers: Mutex<Vec<(u16, String)>>,
    asked: Mutex<Vec<String>>,
}

impl Transport for Answers {
    fn get(
        &self,
        url: &str,
        authorization: Option<&str>,
        own_network: bool,
        _: Duration,
    ) -> Result<HttpAnswer, TransportError> {
        assert!(authorization.is_none() && !own_network);
        self.asked.lock().unwrap().push(url.to_owned());
        let mut answers = self.answers.lock().unwrap();
        if answers.is_empty() {
            return Err(TransportError::NoResponse);
        }
        let (status, body) = answers.remove(0);
        Ok(HttpAnswer {
            status,
            body: body.into_bytes(),
            retry_after: (status == 503).then_some(Duration::from_secs(7)),
            moved_to: None,
        })
    }
}

fn repository(answers: &[(u16, String)]) -> Answers {
    Answers {
        answers: Mutex::new(answers.to_vec()),
        asked: Mutex::default(),
    }
}

fn answer(inside: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?><OAI-PMH xmlns=\"http://www.openarchives.org/OAI/2.0/\">\
         <responseDate>2026-12-31T00:00:00Z</responseDate><request>x</request>{inside}</OAI-PMH>"
    )
}

fn list(inside: &str) -> String {
    answer(&format!("<ListRecords>{inside}</ListRecords>"))
}

fn dublin_core(identifier: &str, elements: &str) -> String {
    format!(
        "<record><header><identifier>{identifier}</identifier></header><metadata>\
         <oai_dc:dc xmlns:oai_dc=\"http://www.openarchives.org/OAI/2.0/oai_dc/\" \
         xmlns:dc=\"http://purl.org/dc/elements/1.1/\">{elements}</oai_dc:dc></metadata></record>"
    )
}

const MARC: &str = "<record><header><identifier>oai:x:2</identifier></header><metadata>\
    <marc:record xmlns:marc=\"http://www.loc.gov/MARC21/slim\">\
    <marc:leader>00000nam a2200000 a 4500</marc:leader>\
    <marc:controlfield tag=\"001\">77</marc:controlfield>\
    <marc:datafield tag=\"245\" ind1=\"0\" ind2=\"0\"><marc:subfield code=\"a\">Obra &amp; teste\
    </marc:subfield></marc:datafield></marc:record></metadata></record>";

fn request() -> HarvestRequest {
    let from = Some("2026-12-01".parse().unwrap());
    HarvestRequest::new(
        "https://Repositorio.example/oai",
        "oai_dc",
        Some("com:1"),
        from,
    )
    .unwrap()
}

/// Items 1 to 4: two pages, both formats, a deleted record and one that says nothing.
#[test]
fn a_harvest_follows_the_tokens_to_the_end() {
    let first = list(&format!(
        "{}{MARC}<resumptionToken cursor=\"0\">a b|1</resumptionToken>",
        dublin_core(
            "oai:x:1",
            "<dc:title>Mem&#243;ria &lt;1&gt;</dc:title><dc:creator>Fictícia, Autora</dc:creator>\
             <dc:description><p>Um</p> <p>dois</p></dc:description><dc:date/>"
        )
    ));
    let second = list(
        "<record><header status=\"deleted\"><identifier>oai:x:3</identifier></header></record>\
         <record><header><identifier>oai:x:4</identifier></header><metadata><mods/></metadata>\
         </record><resumptionToken/>",
    );
    let transport = repository(&[(200, first), (200, second)]);
    let pauses = Mutex::new(0);
    let brought = harvest(
        &OaiRepository::new(&transport, |_| ()),
        &request(),
        &mut Every(|| {
            *pauses.lock().unwrap() += 1;
        }),
    )
    .unwrap();
    assert_eq!(
        *transport.asked.lock().unwrap(),
        [
            "https://Repositorio.example/oai?verb=ListRecords&metadataPrefix=oai_dc\
             &set=com%3A1&from=2026-12-01",
            "https://Repositorio.example/oai?verb=ListRecords&resumptionToken=a%20b%7C1",
        ]
    );
    assert_eq!(*pauses.lock().unwrap(), 1);
    assert_eq!((brought.brought, brought.pages), (2, 2));
    assert_eq!(
        brought.left_out,
        [
            ("oai:x:3".to_owned(), LeftOut::Deleted),
            ("oai:x:4".to_owned(), LeftOut::Unknown),
        ]
    );
    for expected in [
        "<controlfield tag=\"001\">oai:x:1</controlfield>",
        "<controlfield tag=\"003\">repositorio.example</controlfield>",
        "<subfield code=\"a\">Memória &lt;1&gt;</subfield>",
        "<subfield code=\"a\">Um dois</subfield>",
        "<controlfield tag=\"001\">77</controlfield>",
        "<subfield code=\"a\">Obra &amp; teste</subfield>",
    ] {
        assert!(brought.marcxml.contains(expected), "{expected}");
    }
}

/// Item 6.
#[test]
fn nothing_new_is_an_answer_and_a_refusal_is_not() {
    let nothing = answer("<error code=\"noRecordsMatch\">none</error>");
    let transport = repository(&[(200, nothing)]);
    let brought = harvest(
        &OaiRepository::new(&transport, |_| ()),
        &request(),
        &mut Every(|| ()),
    )
    .unwrap();
    assert_eq!((brought.brought, brought.marcxml.as_str()), (0, ""));

    let refused = answer("<error code=\"noSetHierarchy\">No sets here</error>");
    let transport = repository(&[(200, refused)]);
    assert_eq!(
        harvest(
            &OaiRepository::new(&transport, |_| ()),
            &request(),
            &mut Every(|| ())
        ),
        Err(HarvestError::Page {
            page: 1,
            source: PageError::Refused {
                code: "noSetHierarchy".to_owned(),
                message: "No sets here".to_owned(),
            }
        })
    );
}

/// Item 7: a busy repository is asked again after the time it says, three times.
#[test]
fn a_busy_repository_is_asked_again() {
    let busy = || (503, String::new());
    let waits = Mutex::new(Vec::new());
    let transport = repository(&[busy(), busy(), (200, list(MARC))]);
    let source = OaiRepository::new(&transport, |wait| waits.lock().unwrap().push(wait));
    assert_eq!(source.page(&request(), None).unwrap().records.len(), 1);
    assert_eq!(*waits.lock().unwrap(), [Duration::from_secs(7); 2]);

    let transport = repository(&[busy(), busy(), busy(), busy(), (200, list(MARC))]);
    let source = OaiRepository::new(&transport, |_| ());
    assert_eq!(source.page(&request(), None), Err(PageError::Status(503)));
}

/// Item 8 and the limits of what is read.
#[test]
fn what_is_not_a_whole_answer_is_refused() {
    let whole = list(MARC);
    let cut = whole
        .split_once("</ListRecords>")
        .map(|(start, _)| start.to_owned());
    for body in [
        "<html><body>Hello</body></html>".to_owned(),
        "not xml".to_owned(),
        String::new(),
        cut.unwrap(),
        format!("<!DOCTYPE x [<!ENTITY a \"b\">]>{whole}"),
    ] {
        assert_eq!(read_page(body.as_bytes()), Err(PageError::NotOai), "{body}");
    }
    let transport = repository(&[(404, String::new())]);
    let source = OaiRepository::new(&transport, |_| ());
    assert_eq!(source.page(&request(), None), Err(PageError::Status(404)));
    assert!(matches!(
        source.page(&request(), None),
        Err(PageError::NoResponse(_))
    ));
}
