// SPDX-License-Identifier: GPL-3.0-or-later
//! Where an Item came from, its prices and its address, from a `952` and back
//! (docs/specs/catalog/items.md, items 49 to 55), beside what Koha did with the same fields
//! (`tools/koha-parity/item_origin.pl`).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{ItemData, NewRecord};
use elzevir_app::marc_mapping::{KohaPrices, bibframe_to_marc, left_in_source, marc_to_bibframe};
use elzevir_domain::catalog::Money;
use elzevir_marc::{Field, Record, Subfield, Tag};
use jiff::civil::date;

const ORACLE: &str = include_str!("data/koha-item-origin-oracle.tsv");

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

fn record(item: &[(u8, &str)]) -> Record {
    let mut subfields = vec![(b'a', "CEN"), (b'b', "CEN"), (b'p', "F1"), (b'y', "LIV")];
    subfields.extend(item);
    Record {
        leader: *b"00000nam a2200000 i 4500",
        fields: vec![
            field(*b"245", &[(b'a', "Livro fictício")]),
            field(*b"952", &subfields),
        ],
    }
}

fn model(record: &Record) -> NewRecord {
    marc_to_bibframe(record, None).unwrap()
}

/// The model with its Item changed by `change`.
fn edited(record: &Record, change: impl FnOnce(&mut ItemData)) -> NewRecord {
    let mut model = model(record);
    let mut items = std::mem::take(&mut model.items).into_marc();
    change(items.first_mut().unwrap());
    model.items = items.into();
    model
}

/// The subfield `code` of the `952`.
fn says(record: &Record, code: u8) -> Option<String> {
    record.fields.iter().find_map(|field| match field {
        Field::Data { tag, subfields, .. } if tag.as_bytes() == b"952" => subfields
            .iter()
            .find(|subfield| subfield.code == code)
            .map(|subfield| String::from_utf8(subfield.value.clone()).unwrap()),
        _ => None,
    })
}

#[test]
fn every_price_koha_kept_is_read_and_so_are_the_ones_it_dropped() {
    let mut beyond = Vec::new();
    for line in ORACLE
        .lines()
        .filter(|line| line.starts_with("prices imported"))
    {
        let mut columns = line.split('\t').skip(1);
        let (written, koha) = (columns.next().unwrap(), columns.next().unwrap());
        let model = model(&record(&[(b'g', written), (b'v', written)]));
        let item = model.items.marc().first().unwrap();
        assert_eq!(item.price, item.replacement_price, "{written}");
        let read = item.price.map(|Money(cents)| cents);
        if koha == "-" {
            beyond.push((written.to_owned(), read));
        } else {
            let (whole, cents) = koha.split_once('.').unwrap();
            assert_eq!(read, format!("{whole}{cents}").parse().ok(), "{written}");
        }
    }
    let expected = [
        ("45,90", Some(4_590)),
        ("R$ 45,90", Some(4_590)),
        ("1.234,56", Some(123_456)),
        ("1,234.56", Some(123_456)),
        ("1234,56", Some(123_456)),
        ("45,9", Some(4_590)),
        ("doacao", None),
    ];
    assert_eq!(beyond, expected.map(|(text, read)| (text.to_owned(), read)));
}

#[test]
fn the_source_the_address_and_the_day_go_out_as_koha_sends_them_after_an_edit() {
    let line = ORACLE
        .lines()
        .find_map(|line| line.strip_prefix("exported\t"))
        .unwrap();
    for (code, name) in [(b'e', "$e="), (b'u', "$u="), (b'w', "$w=")] {
        let value = line.split(name).nth(1).unwrap();
        let value = value.split(" $").next().unwrap();
        let was = record(&[(code, value), (b'o', "869 F1")]);
        let after = edited(&was, |item| item.call_number = Some("869 F2".to_owned()));
        let out = bibframe_to_marc(&after, Some(&was));
        assert_eq!(says(&out, code).as_deref(), Some(value));
        assert_eq!(says(&out, b'o').as_deref(), Some("869 F2"));
        // The same, of an Item whose record is gone.
        assert_eq!(
            says(&bibframe_to_marc(&after, None), code).as_deref(),
            Some(value)
        );
    }
}

#[test]
fn what_was_not_read_stays_until_a_value_takes_its_place() {
    let was = record(&[
        (b'g', "a combinar"),
        (b'u', "prateleira 3"),
        (b'e', "Troca"),
    ]);
    let left = left_in_source(&was);
    assert_eq!(left.prices, [0]);
    assert!(
        left.fields
            .iter()
            .any(|left| left.tag == *b"952" && left.codes.iter().eq(['u']))
    );
    let out = bibframe_to_marc(
        &edited(&was, |item| {
            item.copy_number = Some("2".to_owned());
            item.origin.came_from = None;
        }),
        Some(&was),
    );
    assert_eq!(says(&out, b'g').as_deref(), Some("a combinar"));
    assert_eq!(says(&out, b'u').as_deref(), Some("prateleira 3"));
    assert_eq!(says(&out, b'e'), None, "the library took it off");
    let out = bibframe_to_marc(
        &edited(&was, |item| {
            item.price = Some(Money(1_250));
            item.origin.address = Some("https://example.org/x".to_owned());
        }),
        Some(&was),
    );
    assert_eq!(says(&out, b'g').as_deref(), Some("12.50"));
    assert_eq!(says(&out, b'u').as_deref(), Some("https://example.org/x"));
}

/// Each line of the recording that says what an import did: what was written, the price and
/// the day of the replacement price.
#[test]
fn the_library_that_chose_kohas_way_keeps_what_koha_kept() {
    let today = date(2027, 1, 2);
    let koha = KohaPrices { today: Some(today) };
    let mut seen = 0;
    for line in ORACLE
        .lines()
        .filter(|line| line.starts_with("prices imported"))
    {
        let mut columns = line.split('\t').skip(1);
        let mut next = || columns.next().unwrap();
        let (written, price, replacement, day) = (next(), next(), next(), next());
        let mut read = record(&[(b'g', written), (b'v', written)]);
        koha.follow(&mut read);
        let model = model(&read);
        let item = model.items.marc().first().unwrap();
        let text = |money: Option<Money>| {
            money.map_or_else(
                || "-".to_owned(),
                |Money(cents)| format!("{}.{:02}", cents / 100, cents % 100),
            )
        };
        assert_eq!(text(item.price), price, "{written}");
        assert_eq!(text(item.replacement_price), replacement, "{written}");
        assert_eq!(day, "TODAY");
        assert_eq!(
            item.origin.replacement_price_on.as_deref(),
            Some("2027-01-02"),
            "{written}"
        );
        seen += 1;
    }
    assert_eq!(seen, 8);

    // A day that came stays, and a preview gives none.
    let dated = record(&[(b'v', "45.90"), (b'w', "2020-03-04")]);
    let mut read = dated.clone();
    koha.follow(&mut read);
    assert_eq!(read, dated);
    let mut previewed = record(&[(b'v', "45.90")]);
    KohaPrices { today: None }.follow(&mut previewed);
    assert_eq!(says(&previewed, b'w'), None);
}
