// SPDX-License-Identifier: GPL-3.0-or-later
//! Correcting a name writes only the name over its field
//! (docs/specs/catalog/marc21-mapping.md, §7, item 4a; audit of rules, BIB-1).
#![expect(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "the fields and the models are written here"
)]

use elzevir_app::catalog::{NamePart, NewRecord};
use elzevir_app::marc_mapping::{bibframe_to_marc, marc_to_bibframe};
use elzevir_domain::catalog::NamePartKind;
use elzevir_marc::{Field, Record, Subfield, Tag};

/// A field as the documentation writes it: `700 1# $aPrado, Ana,$eorg.$etrad.`.
fn field(text: &str) -> Field {
    let (start, rest) = text.split_once('$').unwrap();
    let (tag, indicators) = start.trim_end().split_once(' ').unwrap();
    let tag: [u8; 3] = tag.as_bytes().try_into().unwrap();
    let indicators = indicators.replace('#', " ");
    Field::Data {
        tag: Tag::new(tag),
        indicators: indicators.as_bytes().try_into().unwrap(),
        subfields: rest
            .split('$')
            .map(|part| Subfield {
                code: part.as_bytes()[0],
                value: part.as_bytes()[1..].to_vec(),
            })
            .collect(),
    }
}

fn text(field: &Field) -> String {
    let Field::Data {
        tag,
        indicators,
        subfields,
    } = field
    else {
        return String::new();
    };
    let indicators = String::from_utf8_lossy(indicators).replace(' ', "#");
    let mut text = format!("{} {indicators} ", String::from_utf8_lossy(tag.as_bytes()));
    for subfield in subfields {
        text.push('$');
        text.push(char::from(subfield.code));
        text.push_str(&String::from_utf8_lossy(&subfield.value));
    }
    text
}

/// A record with `lines`, the model it gives, and the lines of the same tags after `edit`.
fn edited(lines: &[&str], edit: impl FnOnce(&mut NewRecord)) -> Vec<String> {
    let mut record = Record {
        leader: *b"00000nam a2200000 i 4500",
        fields: vec![field("245 10 $aObra.")],
    };
    record.fields.extend(lines.iter().map(|line| field(line)));
    record.fields.sort_by_key(|field| *field.tag().as_bytes());
    let mut model = marc_to_bibframe(&record, None).unwrap();
    edit(&mut model);
    bibframe_to_marc(&model, Some(&record))
        .fields
        .iter()
        .filter(|field| *field.tag().as_bytes() != *b"245")
        .map(text)
        .filter(|line| !line.is_empty())
        .collect()
}

/// The dates of a name, which start after its heading.
fn dates(start: usize) -> Vec<NamePart> {
    vec![NamePart {
        kind: NamePartKind::Date,
        start,
    }]
}

#[test]
fn a_corrected_name_keeps_the_other_roles_and_the_title_of_the_contained_work() {
    let lines = [
        "700 1# $aPrado, Ana,$eorg.$etrad.",
        "700 12 $aAssis, Machado de,$d1839-1908.$tQuincas Borba.$5BR-X",
        "700 12 $aAssis, Machado de,$d1839-1908.$tHelena.",
    ];
    let written = edited(&lines, |model| {
        model.contributions[0].heading = "Prado, Ana Maria".to_owned();
        for work in &mut model.contributions[1..] {
            work.heading = "Machado de Assis, 1839-1908".to_owned();
            work.name_parts = dates(18);
        }
    });
    assert_eq!(
        written,
        [
            "700 1# $aPrado, Ana Maria,$eorg.$etrad.",
            "700 12 $aMachado de Assis,$d1839-1908.$tQuincas Borba.$5BR-X",
            "700 12 $aMachado de Assis,$d1839-1908.$tHelena.",
        ]
    );
}

#[test]
fn a_corrected_name_keeps_its_indicators_and_codes() {
    let lines = [
        "100 0# $aJoão Paulo II,$cPapa,$d1920-2005",
        "700 1# $aLima, Rui$4edt$4trl$0(BR)123$945",
        "710 1# $aBrasil.$bCongresso Nacional$k(Teste)",
    ];
    let written = edited(&lines, |model| {
        let heading = "João Paulo II, Papa, Santo, 1920-2005";
        model.contributions[0].heading = heading.to_owned();
        model.contributions[0].name_parts = vec![
            NamePart {
                kind: NamePartKind::TermsOfAddress,
                start: 15,
            },
            NamePart {
                kind: NamePartKind::Date,
                start: 28,
            },
        ];
        model.contributions[1].heading = "Lima, Rui de".to_owned();
        model.contributions[2].heading = "Brasil. Congresso".to_owned();
    });
    assert_eq!(
        written,
        [
            "100 0# $aJoão Paulo II,$cPapa, Santo,$d1920-2005",
            "700 1# $aLima, Rui de$4edt$4trl$0(BR)123$945",
            "710 1# $aBrasil.$bCongresso$k(Teste)",
        ]
    );
}

#[test]
fn a_corrected_uniform_title_keeps_its_parts_in_a_subject() {
    let lines = [
        "600 10 $aAssis, Machado de,$d1839-1908$xCrítica e interpretação.",
        "630 00 $aBíblia.$pN.T.$pMateus$vComentários.",
    ];
    let written = edited(&lines, |model| {
        model.subjects[0].heading =
            "Machado de Assis, 1839-1908 -- Crítica e interpretação".to_owned();
        model.subjects[0].name_parts = dates(18);
        model.subjects[1].heading = "Bíblia sagrada -- Comentários".to_owned();
    });
    assert_eq!(
        written,
        [
            "600 10 $aMachado de Assis,$d1839-1908$xCrítica e interpretação.",
            "630 00 $aBíblia sagrada.$pN.T.$pMateus$vComentários.",
        ]
    );
}

/// Another person in the place of one is not a correction: nothing the field said of the
/// first is said of the second.
#[test]
fn another_person_in_the_place_of_one_gets_a_field_of_their_own() {
    let lines = ["700 12 $aAssis, Machado de,$eautor$tHelena."];
    let written = edited(&lines, |model| {
        model.contributions[0].heading = "Prado, Ana".to_owned();
    });
    assert_eq!(written, ["700 1# $aPrado, Ana,$eautor"]);
    // Nor is another role of the same person.
    let written = edited(&["700 1# $aPrado, Ana,$eorg.$etrad."], |model| {
        model.contributions[0].heading = "Prado, Ana Maria".to_owned();
        model.contributions[0].role = Some("ilustrador".to_owned());
        model.contributions[0].role_term = Some("ilustrador".to_owned());
    });
    assert_eq!(written, ["700 1# $aPrado, Ana Maria,$eilustrador"]);
}
