// SPDX-License-Identifier: GPL-3.0-or-later
//! The call number of an Item that an import brings without one
//! (docs/specs/catalog/items.md, item 56).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::import::ImportOptions;
use elzevir_app::import::preview::preview;
use elzevir_app::marc_mapping::{give_call_numbers, marc_to_bibframe};
use elzevir_domain::technical_policy::CallNumberFrom;
use elzevir_marc::{Field, Record, Subfield, Tag};

fn field(tag: [u8; 3], subfields: &[(u8, &str)]) -> Field {
    Field::Data {
        tag: Tag::new(tag),
        indicators: *b"  ",
        subfields: subfields
            .iter()
            .map(|(code, value)| Subfield {
                code: *code,
                value: value.as_bytes().to_vec(),
            })
            .collect(),
    }
}

/// A fictional record with two Items: one without a call number and one with its own.
fn record(numbers: &[Field]) -> Record {
    let item = |barcode, number: &[(u8, &'static str)]| {
        let mut subfields = vec![(b'a', "CEN"), (b'p', barcode), (b'y', "LIV")];
        subfields.extend(number);
        field(*b"952", &subfields)
    };
    let mut fields = numbers.to_vec();
    fields.push(field(*b"245", &[(b'a', "Livro ficticio")]));
    fields.push(item("F1", &[]));
    fields.push(item("F2", &[(b'o', "R 030")]));
    Record {
        leader: *b"00000nam a2200000 i 4500",
        fields,
    }
}

/// The call number of each Item when `from` is the library's choice.
fn numbers(record: &Record, from: CallNumberFrom) -> Vec<Option<String>> {
    let mut items = marc_to_bibframe(record, None).unwrap().items;
    give_call_numbers(from, record, &mut items);
    let items = items.marc().iter();
    items.map(|item| item.call_number.clone()).collect()
}

fn dewey() -> Field {
    field(*b"082", &[(b'a', "869.93"), (b'2', "21")])
}

/// The example of the MARC 21 format for a number with auxiliaries.
fn universal() -> Field {
    let auxiliaries = [
        (b'a', "821.113.1-992"),
        (b'x', "(494)"),
        (b'x', "\"19\""),
        (b'x', "(084.121)"),
        (b'b', "F42"),
    ];
    field(*b"080", &auxiliaries)
}

#[test]
fn the_library_chooses_the_classification() {
    use CallNumberFrom::{Dewey, Nothing, Udc};
    let both = record(&[universal(), dewey()]);
    for (from, number) in [
        (Dewey, Some("869.93")),
        (Udc, Some("821.113.1-992(494)\"19\"(084.121) F42")),
        (Nothing, None),
    ] {
        let read = numbers(&both, from);
        let expected = [number.map(str::to_owned), Some("R 030".to_owned())];
        assert_eq!(read, expected, "{from:?}");
    }
    // One is never taken for the other.
    assert_eq!(numbers(&record(&[dewey()]), Udc).first(), Some(&None));
    assert_eq!(numbers(&record(&[universal()]), Dewey).first(), Some(&None));
}

#[test]
fn the_call_number_of_the_record_comes_first() {
    let own = field(*b"090", &[(b'a', "869.3"), (b'b', "A848d")]);
    let record = record(&[own, universal(), dewey()]);
    for from in [
        CallNumberFrom::Dewey,
        CallNumberFrom::Udc,
        CallNumberFrom::Nothing,
    ] {
        let read = numbers(&record, from);
        assert_eq!(read.first(), Some(&Some("869.3 A848d".to_owned())));
    }
}

#[test]
fn the_review_counts_the_items_that_stay_without_one() {
    let mut file = Vec::new();
    for numbers in [vec![dewey()], vec![universal()], vec![]] {
        record(&numbers).write_iso2709(&mut file).unwrap();
    }
    for (call_number_from, without) in [
        (CallNumberFrom::Dewey, 2),
        (CallNumberFrom::Udc, 2),
        (CallNumberFrom::Nothing, 3),
    ] {
        let options = ImportOptions {
            call_number_from,
            ..ImportOptions::default()
        };
        let report = preview(file.as_slice(), None, &options).unwrap();
        assert_eq!(report.left.unnumbered(), without, "{call_number_from:?}");
    }
}
