// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::import::authority::koha::{KohaAuthorityRow, koha_authorities};
use elzevir_marc::Tag;

fn authority(authid: u64, field: &str) -> KohaAuthorityRow {
    KohaAuthorityRow {
        authid,
        xml: Some(
            format!(
                "<record xmlns=\"http://www.loc.gov/MARC21/slim\"><leader>00000nz  a2200000n  4500</leader>\
                 <controlfield tag=\"001\">{authid}</controlfield>{field}</record>"
            )
            .into_bytes(),
        ),
    }
}

fn headings() -> KohaHeadings {
    koha_authorities(
        &[
            authority(1, "<datafield tag=\"100\" ind1=\"1\" ind2=\" \"><subfield code=\"a\">Valente, Ana</subfield></datafield>"),
            authority(2, "<datafield tag=\"150\" ind1=\" \" ind2=\" \"><subfield code=\"a\">Hortas</subfield></datafield>"),
            authority(
                3,
                "<datafield tag=\"100\" ind1=\"1\" ind2=\" \"><subfield code=\"a\">Valente, Ana.</subfield>\
                 <subfield code=\"t\">Contos</subfield></datafield>",
            ),
        ],
        Some("XX-Lib"),
    )
    .headings()
}

fn field(tag: &str, ind1: u8, subfields: &[(u8, &str)]) -> Field {
    Field::Data {
        tag: Tag::new(tag.as_bytes().try_into().unwrap()),
        indicators: [ind1, b' '],
        subfields: subfields
            .iter()
            .map(|(code, value)| Subfield {
                code: *code,
                value: value.as_bytes().to_vec(),
            })
            .collect(),
    }
}

fn record(fields: Vec<Field>) -> Record {
    Record {
        leader: *b"00000nam a2200000 a 4500",
        fields,
    }
}

fn zero(field: &Field) -> Vec<&[u8]> {
    match field {
        Field::Data { subfields, .. } => subfields
            .iter()
            .filter(|s| s.code == b'0')
            .map(|s| s.value.as_slice())
            .collect(),
        Field::Control { .. } => Vec::new(),
    }
}

#[test]
fn a_field_naming_a_record_by_9_gets_the_link_the_import_follows() {
    let mut marc = record(vec![
        field("100", b'1', &[(b'a', "Valente, Ana,"), (b'9', "1")]),
        field("700", b'1', &[(b'a', "Valente, A."), (b'9', "1")]),
        field("650", b' ', &[(b'a', "Hortas."), (b'9', "2")]),
    ]);
    let followed = headings().follow(&mut marc);
    assert_eq!(followed.linked, 3);
    assert_eq!(followed.other_text, 1, "only the 700 is written otherwise");
    assert!(followed.not_followed.is_empty());
    for (field, control) in marc
        .fields
        .iter()
        .zip(["(XX-Lib)1", "(XX-Lib)1", "(XX-Lib)2"])
    {
        assert_eq!(zero(field), [control.as_bytes()]);
    }
}

#[test]
fn a_9_that_cannot_be_followed_leaves_the_field_as_typed_with_its_reason() {
    let mut marc = record(vec![
        // Another system's identifier, and an authid no row has.
        field(
            "100",
            b'1',
            &[(b'a', "Valente, Ana"), (b'9', "a8b0126a-2bfe")],
        ),
        field("700", b'1', &[(b'a', "Valente, Ana"), (b'9', "40")]),
        // A topic named by a person's field, and a family pointing at a person.
        field("700", b'1', &[(b'a', "Hortas"), (b'9', "2")]),
        field("600", b'3', &[(b'a', "Valente"), (b'9', "1")]),
        field(
            "650",
            b' ',
            &[(b'a', "Hortas"), (b'x', "História"), (b'9', "2")],
        ),
        field("700", b'1', &[(b'a', "Valente, Ana."), (b'9', "3")]),
        field(
            "700",
            b'1',
            &[(b'a', "Valente, Ana"), (b'9', "1"), (b'9', "3")],
        ),
        // Not a heading tag the records name.
        field("830", b' ', &[(b'a', "Série"), (b'9', "1")]),
    ]);
    let followed = headings().follow(&mut marc);
    assert_eq!(
        followed.linked,
        0,
        "{followed:?} {:?}",
        marc.fields.iter().map(zero).collect::<Vec<_>>()
    );
    assert_eq!(
        followed.not_followed.into_iter().collect::<Vec<_>>(),
        [
            (NotFollowed::NoRecord, 2),
            (NotFollowed::OtherKind, 2),
            (NotFollowed::Subdivisions, 1),
            (NotFollowed::NameTitle, 1),
            (NotFollowed::Repeated, 1),
        ]
    );
    assert!(marc.fields.iter().all(|field| zero(field).is_empty()));
}

#[test]
fn counts_add_up_across_records() {
    let mut total = Followed::default();
    let one = Followed {
        linked: 2,
        other_text: 1,
        not_followed: BTreeMap::from([(NotFollowed::NoRecord, 1)]),
    };
    total.add(&one);
    total.add(&one);
    assert_eq!(total.linked, 4);
    assert_eq!(total.other_text, 2);
    assert_eq!(total.not_followed[&NotFollowed::NoRecord], 2);
}
