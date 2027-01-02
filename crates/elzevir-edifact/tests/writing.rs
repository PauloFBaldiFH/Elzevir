// SPDX-License-Identifier: GPL-3.0-or-later
//! The order of a library as a file (docs/specs/acquisitions/edifact.md, items 42 to 45).
//! Every title, vendor and code is invented.

use elzevir_edifact::{Amount, CopyFact, Envelope, MessageKind, Order, OrderLine, Party, read};

fn envelope() -> Envelope {
    let party = |code: &str| Party {
        code: code.to_owned(),
        given_by: "14".to_owned(),
    };
    Envelope {
        sender: party("7890000000024"),
        recipient: party("7890000000017"),
        prepared: jiff::civil::date(2027, 1, 4).at(9, 5, 0, 0),
        reference: "00000000000042".to_owned(),
        application: "ORDERS".to_owned(),
        test: false,
    }
}

fn line() -> OrderLine {
    let copy = || {
        vec![
            (CopyFact::Fund, "LIVROS".to_owned()),
            (CopyFact::Branch, "CENTRAL".to_owned()),
            (CopyFact::StockCategory, "LV".to_owned()),
            (CopyFact::Sequence, "ESTANTE".to_owned()),
            (CopyFact::Shelfmark, "869.3 A".to_owned()),
        ]
    };
    OrderLine {
        ean: Some("9780000000019".to_owned()),
        other: Some(("0000000019".to_owned(), "IB")),
        description: vec![
            ("009", "Inventado, Autor".to_owned()),
            ("050", "D\u{2019}Água: a+b?".to_owned()),
            ("109", "Editora Fictícia".to_owned()),
            ("170", "2026".to_owned()),
        ],
        quantity: 2,
        copies: vec![copy(), copy()],
        note: "Capa dura".to_owned(),
        price: Some(Amount(25_500_000)),
        number: "1202".to_owned(),
        ..OrderLine::default()
    }
}

#[test]
fn an_answer_to_a_quote_says_what_the_vendor_called_its_lines() {
    let mut answer = order(vec![OrderLine {
        vendor_product: Some("F-77".to_owned()),
        vendor_line: Some(("QLI".to_owned(), "Q1/2".to_owned())),
        ..line()
    }]);
    assert!(text(&answer).contains("PIA+5+F-77:SA'"));
    assert!(text(&answer).contains("RFF+LI:1202'RFF+QLI:Q1/2'"));
    answer.answers_quote = true;
    assert!(text(&answer).contains("BGM+22V+00000000012+9'"));
}

fn order(lines: Vec<OrderLine>) -> Order {
    Order {
        reference: "ME000000000042".to_owned(),
        number: "00000000012".to_owned(),
        note: String::new(),
        currency: None,
        answers_quote: false,
        lines,
    }
}

fn text(order: &Order) -> String {
    let bytes = order.write(&envelope());
    bytes.iter().copied().map(char::from).collect()
}

#[test]
fn an_order_has_the_segments_koha_writes() {
    let expected = "UNA:+.? '\
        UNB+UNOC:3+7890000000024:14+7890000000017:14+270104:0905+00000000000042++ORDERS'\
        UNH+ME000000000042+ORDERS:D:96A:UN:EAN008'BGM+220+00000000012+9'DTM+137:20270104:102'\
        NAD+BY+7890000000024::9'NAD+SU+7890000000017::9'\
        LIN+1++9780000000019:EN'PIA+5+0000000019:IB'\
        IMD+L+009+:::Inventado, Autor'IMD+L+050+:::D?'Água?: a?+b??'\
        IMD+L+109+:::Editora Fictícia'IMD+L+170+:::2026'QTY+21:2'\
        GIR+001+LIVROS:LFN+CENTRAL:LLO+LV:LST+ESTANTE:LSQ+869.3 A:LSM'\
        GIR+002+LIVROS:LFN+CENTRAL:LLO+LV:LST+ESTANTE:LSQ+869.3 A:LSM'\
        FTX+LIN+++Capa dura'PRI+AAE:25.50:CA'RFF+LI:1202'\
        UNS+S'CNT+2:1'UNT+20+ME000000000042'UNZ+1+00000000000042'";
    assert_eq!(text(&order(vec![line()])), expected);
}

#[test]
fn what_is_long_goes_in_pieces_and_is_read_back_whole() {
    let title = "Uma história comprida ".repeat(6);
    let note = "Embrulhe cada exemplar em separado. ".repeat(12);
    let mut long = line();
    long.description = vec![("050", title.clone())];
    long.note.clone_from(&note);
    for (fact, value) in [(CopyFact::Sublocation, "REFERENCIA"), (CopyFact::Size, "G")] {
        long.copies[0].push((fact, value.to_owned()));
    }
    let mut order = order(vec![long]);
    order.note = "Entregar pela manhã".to_owned();
    order.currency = Some("BRL".to_owned());
    let text = text(&order);
    assert!(text.contains("FTX+GEN+++Entregar pela manhã'"), "{text}");
    assert!(text.contains("CUX+2:BRL:9'"), "{text}");
    assert!(text.contains("LSM'GIR+001+REFERENCIA:LSL+G:LSZ'"), "{text}");

    let read = read(&order.write(&envelope())).unwrap();
    let message = &read[0].messages[0];
    assert!(read[0].warnings.is_empty() && message.warnings.is_empty());
    assert_eq!(message.kind, MessageKind::Order);
    let line = &message.lines[0];
    let same = |text: &str| text.replace(' ', "");
    assert_eq!(same(line.described("050").unwrap()), same(&title));
    let said: Vec<&str> = line.notes.iter().map(|one| one.text.as_str()).collect();
    assert_eq!(said.join(" "), note.trim());
    assert_eq!(line.quantity("21"), Some(2));
    assert_eq!(line.reference("LI"), Some("1202"));
    assert_eq!(line.price("AAE"), Some(Amount(25_500_000)));
    assert_eq!(line.copies.len(), 2);
    assert_eq!(
        line.copies[0].fact(CopyFact::Sublocation),
        Some("REFERENCIA")
    );
}

#[test]
fn a_letter_latin_1_has_not_goes_in_utf_8() {
    let mut other = line();
    other.description = vec![("009", "Čapek, Karel".to_owned())];
    let bytes = order(vec![other]).write(&envelope());
    let text = String::from_utf8(bytes).unwrap();
    assert!(
        text.contains("UNB+UNOW:3+") && text.contains("Čapek"),
        "{text}"
    );
    assert!(read(text.as_bytes()).unwrap()[0].warnings.is_empty());
}

#[test]
fn a_title_with_no_number_goes_by_its_description() {
    let bare = OrderLine {
        description: vec![("050", "Cordel".to_owned())],
        quantity: 1,
        number: "7".to_owned(),
        ..OrderLine::default()
    };
    let text = text(&order(vec![bare]));
    assert!(text.contains("SU+7890000000017::9'LIN+1'IMD+L+050+:::Cordel'QTY+21:1'RFF+LI:7'"));
}
