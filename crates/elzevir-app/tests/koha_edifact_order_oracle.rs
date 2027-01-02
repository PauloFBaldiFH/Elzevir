// SPDX-License-Identifier: GPL-3.0-or-later
//! The order of a basket and what the response of a vendor does to it, against what Koha
//! itself wrote and did on the oracle (docs/specs/acquisitions/edifact.md, items 37 to 57;
//! `tools/koha-parity/edifact_order.pl`). Nothing was sent: Koha wrote the order to text.
//!
//! What is left aside of an order is what the specification says is different: the numbers and
//! the moment of a message, the counts that follow from them, and where a text is cut.
#![expect(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration test: a mismatch fails the test"
)]

use elzevir_app::baskets::BasketId;
use elzevir_app::edi::{
    Answer, CopyKnown, CopyPlace, EdiOrderId, GivenBy, LineFacts, LineFate, OrderFacts, OrdersBy,
    OrdersGo, OwnCode, seen,
};
use elzevir_domain::acquisitions::order_line::LineStatus;
use jiff::civil::date;

const ORACLE: &str = include_str!("data/koha-edifact-order-oracle.tsv");

/// The title with more letters than a segment has room for.
const TITLE: &str = "D'água: o que há de ficção + história? Um título inventado que passa de \
                     setenta letras para ser cortado";

/// What Koha recorded of `case`, each with its values.
fn recorded<'a>(case: &str, what: &str) -> Vec<Vec<&'a str>> {
    (ORACLE.lines())
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .filter(|line| line[0] == case && (what.is_empty() || line[1] == what))
        .map(|line| line[1..].to_vec())
        .collect()
}

/// The segments of a text, without the mark that ends each.
fn segments(text: &str) -> Vec<String> {
    let mut all = vec![String::new()];
    let mut letters = text.chars();
    while let Some(letter) = letters.next() {
        match (letter, all.last_mut().unwrap()) {
            ('?', now) => {
                now.push('?');
                now.extend(letters.next());
            }
            ('\'', _) => all.push(String::new()),
            (other, now) => now.push(other),
        }
    }
    all.retain(|one| !one.is_empty());
    all
}

/// The pieces of a description put together again.
fn whole(pieces: &str) -> String {
    (pieces.replace("?:", "\u{1}").replace(':', "")).replace('\u{1}', "?:")
}

/// What an order says, apart from what differs on purpose.
fn said(segments: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut said: Vec<String> = Vec::new();
    for segment in segments {
        let (tag, rest) = segment.split_once('+').unwrap_or((&segment, ""));
        match tag {
            // The moment, the numbers, and what is counted.
            "UNA" | "UNB" | "UNH" | "UNT" | "UNZ" | "DTM" | "BGM" => {}
            "IMD" => {
                let (what, pieces) = rest.split_once("+:::").unwrap();
                let start = format!("IMD+{what}+:::");
                match said.last_mut().filter(|last| last.starts_with(&start)) {
                    Some(last) => last.push_str(&whole(pieces)),
                    None => said.push(format!("{start}{}", whole(pieces))),
                }
            }
            // Item 42: the number of thirteen digits goes in the line, and the one of ten
            // beside it; Koha leaves the line without a number and puts it beside.
            "LIN" => match rest.split_once("++") {
                Some((at, number)) => {
                    said.push(format!("LIN+{at}"));
                    said.push(format!("PIA+5+{number}"));
                }
                None => said.push(segment),
            },
            "PIA" if rest.ends_with(":IB") => {}
            _ => said.push(segment),
        }
    }
    said
}

fn of_koha(case: &str) -> Vec<String> {
    let text: String = (recorded(case, "segment").iter())
        .map(|line| line[1])
        .collect();
    said(segments(&text))
}

fn book(line: i64, price: i64, copies: Vec<CopyKnown>) -> LineFacts {
    LineFacts {
        line,
        isbn: Some("9780000000026".to_owned()),
        author: Some("Inventada, Ana".to_owned()),
        title: TITLE.to_owned(),
        publisher: Some("Editora Fictícia".to_owned()),
        published: Some("2026".to_owned()),
        quantity: 2,
        fund: "FIC+27".to_owned(),
        price,
        copies,
        ..LineFacts::default()
    }
}

fn order(lines: Vec<LineFacts>) -> OrderFacts {
    OrderFacts {
        basket: BasketId(7),
        name: "Ficcao 2027".to_owned(),
        note: String::new(),
        vendor: ("7890000000017".to_owned(), GivenBy::Ean),
        by: OrdersBy {
            go: OrdersGo::ForReal,
            sequence: Some(CopyPlace::Sublocation),
            sublocation: Some(CopyPlace::Collection),
            ..OrdersBy::default()
        },
        buyer: Some(OwnCode {
            branch: None,
            code: "7890000000024".to_owned(),
            given_by: "14".to_owned(),
        }),
        lines,
    }
}

/// What is written here for the order, with the numbers of the lines as Koha's recording
/// names them.
fn of_elzevir(order: &OrderFacts) -> Vec<String> {
    let at = date(2027, 1, 4).at(9, 5, 0, 0);
    let bytes = order.file(EdiOrderId(42), at).unwrap().bytes;
    let text: String = bytes.into_iter().map(char::from).collect();
    let header = segments(&text);
    assert!(
        header[1].starts_with("UNB+UNOC:3+7890000000024:14+7890000000017:14+")
            && header[1].ends_with("++ORDERS"),
        "both sides as Koha says them: {}",
        header[1]
    );
    assert!(header[2].ends_with("+ORDERS:D:96A:UN:EAN008"));
    (said(header).into_iter())
        .map(|one| match one.strip_prefix("RFF+LI:") {
            Some(number) => {
                let name = char::from(u8::try_from(number.parse::<u32>().unwrap() + 64).unwrap());
                format!("RFF+LI:{name}")
            }
            None => one,
        })
        .collect()
}

#[test]
fn an_order_with_its_items_made_says_what_koha_s_says() {
    let copy = CopyKnown {
        branch: Some("FICTEDI".to_owned()),
        kind: Some("FICTEDT".to_owned()),
        ..CopyKnown::default()
    };
    let known = CopyKnown {
        sublocation: Some("EST:A".to_owned()),
        collection: Some("FICC".to_owned()),
        shelfmark: Some("869.3 I62d".to_owned()),
        ..copy.clone()
    };
    let mut first = book(1, 20_000_000, vec![known, copy]);
    first.note = "Capa dura: sim? É d'água + sal".to_owned();
    let bare = LineFacts {
        line: 2,
        title: "Sem número".to_owned(),
        quantity: 1,
        fund: "FIC+27".to_owned(),
        ..LineFacts::default()
    };
    assert_eq!(of_elzevir(&order(vec![first, bare])), of_koha("ordering"));
    assert_eq!(recorded("ordering", "file"), [["file", "ordrBASKET.CEP"]]);
}

#[test]
fn an_order_with_its_items_made_later_says_what_koha_s_says() {
    let copy = CopyKnown {
        branch: Some("FICTEDI".to_owned()),
        ..CopyKnown::default()
    };
    let lines = (3..=7).map(|line| book(line, 7_500_000, vec![copy.clone(); 2]));
    // Item 43: a record here has no kind of Item, and its class is no shelfmark.
    let koha: Vec<String> = (of_koha("receiving").into_iter())
        .map(|one| one.replace("+FICTEDT:LST+869.3:LSM", ""))
        .collect();
    assert_eq!(of_elzevir(&order(lines.collect())), koha);
}

/// The response recorded, with the numbers 3 to 7 for the lines named C to G.
const RESPONSE: &str = "UNA:+.? 'UNB+UNOC:3+7890000000017:14+7890000000024:14+270110:1200+77'\
    UNH+1+ORDRSP:D:96A:UN:EAN005'BGM+231+77+4'\
    LIN+1+5'DTM+44:20270301:102'FTX+LIN++IB:8B:28'RFF+LI:3'\
    LIN+2+2'FTX+LIN++OP:8B:28'RFF+LI:4'\
    LIN+3+5'RFF+LI:5'\
    LIN+4+3'FTX+LIN++ZZ:8B:28'RFF+LI:6'\
    LIN+5+2'RFF+LI:7'UNS+S'CNT+2:5'UNT+19+1'UNZ+1+77'";

#[test]
fn a_response_does_to_each_line_what_koha_did() {
    let seen = seen(RESPONSE.as_bytes(), (0, 0), &[]).unwrap();
    let stood = [
        LineStatus::Ordered,
        LineStatus::Ordered,
        LineStatus::Ordered,
        LineStatus::Ordered,
        LineStatus::PartlyReceived,
    ];
    let koha = recorded("response", "");
    assert_eq!((seen.lines.len(), koha.len()), (5, 5));
    for ((line, stood), koha) in seen.lines.iter().zip(stood).zip(&koha) {
        let value = |name: &str| {
            (koha[1].split('|'))
                .find_map(|one| one.strip_prefix(name)?.strip_prefix('='))
                .unwrap_or_else(|| panic!("{name} was recorded"))
        };
        let basket = BasketId(7);
        let fate = LineFate::of(&line.action, basket, stood, true);
        let cancelled = value("orderstatus") == "cancelled";
        assert_eq!(fate == LineFate::Cancels(basket), cancelled, "{}", koha[0]);
        // The words of each code are the interface's; the recording has Koha's.
        let words = (line.answers.iter())
            .map(|answer| match answer {
                Answer::Known("IB") => "In stock".to_owned(),
                Answer::Known("OP") => "Out of print".to_owned(),
                Answer::Known(other) => panic!("{other} was not recorded"),
                Answer::Other(code) => code.clone(),
            })
            .next();
        if cancelled {
            let reason = words.unwrap_or_else(|| "NULL".to_owned());
            assert_eq!(reason, value("cancellationreason"), "{}", koha[0]);
            assert_eq!(value("suppliers_report"), "NULL");
        } else {
            let day = line
                .available_on
                .map(|day| format!(" Available: {}", day.strftime("%Y%m%d")));
            let report = words.unwrap_or_default() + &day.unwrap_or_default();
            assert_eq!(report, value("suppliers_report"), "{}", koha[0]);
        }
        assert_eq!(value("quantity"), "2", "nothing else of the line changes");
    }
}
