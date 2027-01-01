// SPDX-License-Identifier: GPL-3.0-or-later
//! What is refused, what is read with a warning, and that what is written is read back
//! (docs/specs/acquisitions/edifact.md).
use elzevir_edifact::{
    Amount, EdifactError, Envelope, MAX_BYTES, MessageKind, MessageWriter, Party, Warning,
    interchange,
};
use proptest::prelude::*;

const INVOICE: &str = include_str!("data/invoice.edi");

/// The only interchange of a file.
fn read(bytes: &[u8]) -> Result<elzevir_edifact::Interchange, EdifactError> {
    elzevir_edifact::read(bytes).map(|mut all| {
        assert_eq!(all.len(), 1);
        all.remove(0)
    })
}

fn changed(from: &str, to: &str) -> Result<elzevir_edifact::Interchange, EdifactError> {
    assert!(INVOICE.contains(from), "{from}");
    read(INVOICE.replacen(from, to, 1).as_bytes())
}

#[test]
fn a_file_cut_anywhere_is_refused() {
    let whole = INVOICE.trim_end();
    for (at, _) in whole.char_indices() {
        let error = read(&whole.as_bytes()[..at]).unwrap_err();
        assert!(
            matches!(
                error,
                EdifactError::Truncated | EdifactError::NotEdifact | EdifactError::BadMarks
            ),
            "{at}: {error}"
        );
    }
}

#[test]
fn what_is_no_interchange_is_refused() {
    for text in [
        "",
        "  \n",
        "%PDF-1.7",
        "QTY+1:1'",
        "UNH+1+INVOIC'UNT+2+1'",
        "UNA:+.? '",
    ] {
        assert_eq!(
            read(text.as_bytes()),
            Err(EdifactError::NotEdifact),
            "{text}"
        );
    }
    assert_eq!(
        read(&vec![b' '; MAX_BYTES + 1]),
        Err(EdifactError::TooLarge(MAX_BYTES + 1))
    );
}

#[test]
fn a_file_may_have_several_interchanges() {
    let one = read(INVOICE.as_bytes()).unwrap();
    for between in ["", "'\n'\r\n"] {
        let two = format!("{INVOICE}{between}{INVOICE}");
        assert_eq!(
            elzevir_edifact::read(two.as_bytes()),
            Ok(vec![one.clone(), one.clone()])
        );
    }
    // One that did not end spoils the file, also when another one is whole.
    let cut = format!("{INVOICE}{}", INVOICE.replace("UNZ+2+I0000001'", ""));
    assert_eq!(read(cut.as_bytes()), Err(EdifactError::Truncated));
    assert_eq!(
        read(format!("{INVOICE}LIN+1'").as_bytes()),
        Err(EdifactError::OutOfPlace {
            at: 54,
            tag: "LIN".to_owned()
        })
    );
}

#[test]
fn a_segment_out_of_its_place_is_named() {
    let at = |read: Result<_, EdifactError>| match read {
        Err(EdifactError::OutOfPlace { at, tag }) => (at, tag),
        other => panic!("{other:?}"),
    };
    // A message inside another, and a line of no message.
    assert_eq!(at(changed("UNT+34+F1'", "")), (35, "UNH".to_owned()));
    assert_eq!(
        at(changed("UNH+F1+INVOIC:D:96A:UN:EAN008'", "")),
        (2, "BGM".to_owned())
    );
    // The last message did not end.
    assert_eq!(changed("UNT+17+F2'", ""), Err(EdifactError::Truncated));
}

#[test]
fn the_first_line_may_be_absent_and_the_marks_may_be_others() {
    let plain = read(INVOICE.as_bytes()).unwrap();
    assert_eq!(changed("UNA:+.? '", "").unwrap(), plain);
    let others = INVOICE
        .replacen("UNA:+.? '", "UNA|^,\\ ~", 1)
        .replace(':', "|")
        .replace('+', "^")
        .replace('\'', "~");
    assert_eq!(read(others.as_bytes()).unwrap(), plain);
}

#[test]
fn latin_1_gives_the_same_as_utf_8() {
    let latin: Vec<u8> = INVOICE
        .chars()
        .map(|character| u8::try_from(u32::from(character)).unwrap())
        .collect();
    assert_ne!(latin, INVOICE.as_bytes());
    assert_eq!(read(&latin), read(INVOICE.as_bytes()));
}

#[test]
fn counts_and_references_that_do_not_add_up_are_told() {
    let text = |text: &str| text.to_owned();
    assert_eq!(
        changed("UNZ+2+I0000001", "UNZ+3+I9").unwrap().warnings,
        [
            Warning::Messages {
                said: text("3"),
                found: 2
            },
            Warning::Reference {
                opened: text("I0000001"),
                closed: text("I9")
            }
        ]
    );
    assert_eq!(
        changed("UNOC:3", "UNOE:3").unwrap().warnings,
        [Warning::UnknownCharacters(text("UNOE"))]
    );
    // A line lost on the way: the count of lines and that of segments both say so.
    let first = |from, to| changed(from, to).unwrap().messages.remove(0).warnings;
    assert_eq!(
        first("CNT+2:1'MOA+129:66.02'", "CNT+2:2'"),
        [
            Warning::Lines {
                said: text("2"),
                found: 1
            },
            Warning::Segments {
                said: text("34"),
                found: 33
            }
        ]
    );
    assert_eq!(
        first("UNT+34+F1", "UNT+34+F9"),
        [Warning::Reference {
            opened: text("F1"),
            closed: text("F9")
        }]
    );
}

#[test]
fn an_amount_that_is_no_number_is_told_and_not_guessed() {
    let broken = changed("PRI+AAA:33.01", "PRI+AAA:33.O1").unwrap();
    let message = &broken.messages[0];
    assert_eq!(message.lines[0].price("AAA"), None);
    assert_eq!(
        message.warnings,
        [Warning::Unreadable {
            line: "1".to_owned(),
            what: "PRI AAA".to_owned(),
            text: "33.O1".to_owned()
        }]
    );
    for (from, to, what) in [
        ("QTY+47:2'", "QTY+47:1.5'", "QTY 47"),
        ("MOA+203:66.02", "MOA+203:1.066,02", "MOA 203"),
        ("MOA+8:12.50", "MOA+8:twelve", "MOA 8"),
    ] {
        let message = changed(from, to).unwrap().messages.remove(0);
        let [Warning::Unreadable { what: told, .. }] = message.warnings.as_slice() else {
            panic!("{:?}", message.warnings)
        };
        assert_eq!(told, what);
    }
}

/// Koha adds up every amount before the lines as the delivery.
#[test]
fn only_the_delivery_is_the_delivery() {
    let with = |charges| {
        let text = format!("ALC+C++++DL::28'MOA+8:12.50'{charges}");
        let read = changed("ALC+C++++DL::28'MOA+8:12.50'", &text).unwrap();
        read.messages[0].delivery()
    };
    assert_eq!(with("ALC+C++++PC::28'MOA+8:3'"), Some(Amount(12_500_000)));
    assert_eq!(with("TAX+7+VAT'MOA+124:2'"), Some(Amount(12_500_000)));
    assert_eq!(with("ALC+A++++DL::28'MOA+8:1'"), Some(Amount(12_500_000)));
    assert_eq!(
        with("ALC+C++++DL::28'PCD+3:5'MOA+8:2'"),
        Some(Amount(14_500_000))
    );
}

/// Up to five numbers come in one segment; Koha takes the first.
#[test]
fn every_number_of_a_product_is_read() {
    let line = changed(
        "PRI+AAB:41.50'",
        "PRI+AAB:41.50'PIA+1+0000000019:IB+V-77:SA'",
    );
    let line = line.unwrap().messages.remove(0).lines.remove(0);
    let numbers: Vec<_> = (line.products.iter())
        .map(|product| (product.number.as_str(), product.kind.as_str()))
        .collect();
    assert_eq!(
        numbers,
        [
            ("9780000000019", "EN"),
            ("0000000019", "IB"),
            ("V-77", "SA")
        ]
    );
}

fn envelope() -> Envelope {
    let party = |code: &str| Party {
        code: code.to_owned(),
        given_by: "14".to_owned(),
    };
    Envelope {
        sender: party("7890000000024"),
        recipient: party("7890000000017"),
        prepared: jiff::civil::date(2027, 1, 4).at(9, 5, 0, 0),
        reference: "42".to_owned(),
        application: "ORDERS".to_owned(),
        test: false,
    }
}

#[test]
fn the_text_of_an_order_is_as_koha_writes_one() {
    let mut order = MessageWriter::new("ME1", &["ORDERS", "D", "96A", "UN", "EAN008"]);
    order.segment("BGM", &[&["220"], &["00000000012"], &["9"]]);
    order.segment("LIN", &[&["1"], &[], &["9780000000019", "EN"]]);
    order.segment(
        "IMD",
        &[&["L"], &["050"], &["", "", "", "D'Água: a+b?", ""]],
    );
    order.segment("UNS", &[&["S"]]);
    assert_eq!(
        interchange(&envelope(), "UNOC", vec![order]),
        "UNA:+.? 'UNB+UNOC:3+7890000000024:14+7890000000017:14+270104:0905+42++ORDERS'\
         UNH+ME1+ORDERS:D:96A:UN:EAN008'BGM+220+00000000012+9'LIN+1++9780000000019:EN'\
         IMD+L+050+:::D?'Água?: a?+b??'UNS+S'UNT+6+ME1'UNZ+1+42'"
    );
    let as_a_test = Envelope {
        test: true,
        ..envelope()
    };
    let text = interchange(&as_a_test, "UNOC", Vec::new());
    assert!(text.contains("+42++ORDERS++++1'UNZ+0+42'"), "{text}");
    assert!(read(text.as_bytes()).unwrap().test);
}

proptest! {
    /// Any text goes out and comes back, but for ends of line, which are spaces.
    #[test]
    fn what_is_written_is_read_back(
        title in "[^\\p{Cc}]{1,80}",
        note in "[ -~\r\n\t]{0,80}",
        reference in "[A-Z0-9:+?']{1,14}",
    ) {
        let mut order = MessageWriter::new(&reference, &["ORDERS", "D", "96A", "UN", "EAN008"]);
        order.segment("BGM", &[&["220"], &[&title], &["9"]]);
        order.segment("LIN", &[&["1"]]);
        order.segment("FTX", &[&["LIN"], &[], &[], &[&note]]);
        order.segment("UNS", &[&["S"]]);
        let text = interchange(&envelope(), "UNOY", vec![order]);
        let back = read(text.as_bytes()).unwrap();
        prop_assert_eq!(&back.warnings, &[]);
        let message = &back.messages[0];
        prop_assert_eq!(&message.warnings, &[]);
        prop_assert_eq!(&message.kind, &MessageKind::Order);
        prop_assert_eq!(&message.reference, &reference);
        prop_assert_eq!(&message.number, &title);
        let spaced = note.replace(['\r', '\n', '\t'], " ");
        prop_assert_eq!(&message.lines[0].notes[0].text, &spaced);
    }

    /// No bytes stop the reader.
    #[test]
    fn no_bytes_stop_the_reader(bytes in prop::collection::vec(any::<u8>(), 0..400), at in 0_usize..1800) {
        drop(read(&bytes));
        let mut file = INVOICE.as_bytes().to_vec();
        let at = at.min(file.len());
        file.splice(at..at, bytes);
        drop(read(&file));
    }
}
