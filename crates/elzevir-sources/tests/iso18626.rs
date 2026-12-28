// SPDX-License-Identifier: GPL-3.0-or-later
//! What is written to a partner's system, and what it answers, against what Koha took and
//! answered on the oracle (`tools/koha-parity/interlibrary_iso18626.pl`;
//! docs/specs/circulation/interlibrary-loan.md, item 121).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helpers fail the test on error"
)]

use elzevir_app::interlibrary::partner_system::{
    PartnerSystem, SecurityCode, Symbol, SymbolList, SystemAsk, SystemRefusal,
};
use elzevir_app::interlibrary::partner_told::{ToTell, Told};
use elzevir_app::interlibrary::partners::PartnerId;
use elzevir_app::interlibrary::requests::WorkAsked;
use elzevir_domain::interlibrary::RequestKind;
use elzevir_sources::iso18626::{Confirmation, MAX_ANSWER_BYTES, action, confirmation, request};

const RECORDED: &str = include_str!("data/koha-iso18626-oracle.tsv");

/// The rest of the line of Koha that starts with `kind` and `case`.
fn recorded(kind: &str, case: &str) -> &'static str {
    let start = format!("{kind}\t{case}\t");
    RECORDED
        .lines()
        .find_map(|line| line.strip_prefix(&start))
        .unwrap_or_else(|| panic!("no {kind} of {case}"))
}

fn system() -> PartnerSystem {
    let symbol = |value: &str| Symbol {
        list: SymbolList::Isil,
        value: value.to_owned(),
    };
    PartnerSystem {
        address: "https://ill.example.org/iso18626".to_owned(),
        ours: symbol("XX-REQ"),
        theirs: symbol("XX-SUP"),
        account: "conta-ficticia".to_owned(),
        ..PartnerSystem::default()
    }
}

/// A message as the recording has them: with no declaration, and its hours as `HOUR`.
fn written(number: &str, ask: &SystemAsk) -> String {
    let code = SecurityCode::new("codigo-ficticio").unwrap();
    let now = "2026-12-27T12:00:00.123456Z".parse().unwrap();
    let message = request((&system(), &code), (number, now), ask);
    message
        .strip_prefix("<?xml version=\"1.0\" encoding=\"UTF-8\"?>")
        .unwrap()
        .replace("2026-12-27T12:00:00Z", "HOUR")
        .replace("2027-01-31T23:59:59Z", "HOUR")
}

fn book() -> SystemAsk {
    SystemAsk {
        kind: RequestKind::Loan,
        work: WorkAsked {
            title: "Livro fictício".to_owned(),
            author: "Autora Fictícia".to_owned(),
            edition: "2. ed.".to_owned(),
            publisher: "Editora Fictícia".to_owned(),
            year: "1999".to_owned(),
            number: "978-85-00-00000-3".to_owned(),
            ..WorkAsked::default()
        },
        needed_before: Some("2027-01-31T23:59:59Z".parse().unwrap()),
        branch: "Biblioteca Fictícia".to_owned(),
        note: "Obrigado".to_owned(),
    }
}

fn bare(kind: RequestKind, work: WorkAsked) -> SystemAsk {
    SystemAsk {
        kind,
        work,
        needed_before: None,
        branch: String::new(),
        note: String::new(),
    }
}

#[test]
fn what_is_written_is_what_koha_took() {
    assert_eq!(
        written("E-1", &book()),
        recorded("sent", "a book, with everything")
    );
    let copy = WorkAsked {
        title: "Artigo fictício".to_owned(),
        author: "Autor Fictício".to_owned(),
        container: "Revista fictícia".to_owned(),
        volume: "12".to_owned(),
        issue: "3".to_owned(),
        pages: "45-67".to_owned(),
        year: "2001".to_owned(),
        number: "0000-0019".to_owned(),
        ..WorkAsked::default()
    };
    assert_eq!(
        written("E-2", &bare(RequestKind::Copy, copy)),
        recorded("sent", "a copy")
    );
    for case in ["a book, with everything", "a copy"] {
        assert!(recorded("answer", case).starts_with("201\t"));
    }
}

#[test]
fn what_is_told_is_what_koha_took() {
    let code = SecurityCode::new("codigo-ficticio").unwrap();
    let now = "2026-12-27T12:00:00Z".parse().unwrap();
    let written = |what: Told, reference: &str| {
        let told = ToTell {
            position: 1,
            partner: PartnerId(1),
            name: "Fictional partner".to_owned(),
            number: "E-8".to_owned(),
            reference: reference.to_owned(),
            what,
        };
        action((&system(), &code), &told, now)
            .strip_prefix("<?xml version=\"1.0\" encoding=\"UTF-8\"?>")
            .unwrap()
            .replace("2026-12-27T12:00:00Z", "HOUR")
    };
    for (what, case) in [
        (Told::Arrived, "action Received"),
        (Told::SentBack, "action ShippedReturn"),
        (Told::NoLonger, "action Cancel"),
        (Told::WhereIsIt, "action StatusRequest"),
    ] {
        assert_eq!(written(what, "KOHA-ID"), recorded("sent", case));
        assert!(recorded("answer", case).starts_with("201\t"), "{case}");
    }
    // One that gave no number is told all the same, though Koha refuses it.
    let case = "with no number of Koha";
    assert_eq!(written(Told::WhereIsIt, ""), recorded("sent", case));
}

#[test]
fn a_text_is_only_text_and_a_number_that_is_none_does_not_go() {
    let mut ask = book();
    ask.work.title = "A & B <c> \"d\"".to_owned();
    ask.work.number = "sem número".to_owned();
    ask.work.publisher = String::new();
    ask.work.year = " ".to_owned();
    let message = written("7-a", &ask);
    assert!(message.contains("<title>A &amp; B &lt;c&gt; &quot;d&quot;</title>"));
    assert!(!message.contains("bibliographicItemId"));
    assert!(!message.contains("publicationInfo"));
}

#[test]
fn every_answer_of_koha_to_a_request_is_read() {
    let mut read = 0;
    for line in RECORDED.lines() {
        let mut fields = line.split('\t');
        let (Some("answer"), Some(case), Some(status), Some(body)) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        read += 1;
        let found = confirmation(body.as_bytes()).unwrap();
        assert_eq!(found == Confirmation::Taken, status == "201", "{case}");
    }
    assert_eq!(read, 37);

    let why = |case: &str| match confirmation(recorded("answer", case).as_bytes_after_status()) {
        Some(Confirmation::Refused { why, said }) => (why, said),
        other => panic!("{case}: {other:?}"),
    };
    let (account, said) = why("an account Koha does not know");
    assert_eq!(account, SystemRefusal::Account);
    assert!(said.contains("Invalid accountId or securityCode"));
    assert_eq!(why("with no kind of service").0, SystemRefusal::Message);
    assert_eq!(why("action Renew").0, SystemRefusal::Action);
    assert_eq!(why("an action once it ended").0, SystemRefusal::Action);
    let (unknown, said) = why("with no number of Koha");
    assert_eq!(unknown, SystemRefusal::Value);
    assert!(said.contains("supplyingAgencyRequestId"));
}

trait AfterStatus {
    fn as_bytes_after_status(&self) -> &[u8];
}

impl AfterStatus for str {
    fn as_bytes_after_status(&self) -> &[u8] {
        self.split_once('\t').unwrap().1.as_bytes()
    }
}

#[test]
fn what_is_not_a_confirmation_is_none() {
    let ok = "<requestConfirmation><confirmationHeader><messageStatus>OK</messageStatus></confirmationHeader></requestConfirmation>";
    assert_eq!(confirmation(ok.as_bytes()), Some(Confirmation::Taken));
    let prefixed = ok
        .replace("</", "</ill:")
        .replace("<r", "<ill:r")
        .replace("<c", "<ill:c")
        .replace("<m", "<ill:m");
    assert_eq!(confirmation(prefixed.as_bytes()), Some(Confirmation::Taken));

    let deep = format!("{}{}", "<a>".repeat(40), "</a>".repeat(40));
    let doctype = format!("<!DOCTYPE a [<!ENTITY b \"c\">]>{ok}");
    let long = format!("{ok}{}", " ".repeat(MAX_ANSWER_BYTES));
    for bad in [
        "",
        "<html><body>OK</body></html>",
        "{\"error\":\"not found\"}",
        ok.strip_suffix("</requestConfirmation>").unwrap(),
        &ok.replace("OK", "MAYBE"),
        &format!("{ok}{ok}"),
        &deep,
        &doctype,
        &long,
    ] {
        assert_eq!(confirmation(bad.as_bytes()), None, "{bad:.60}");
    }
}
