// SPDX-License-Identifier: GPL-3.0-or-later
//! Correcting one thing writes only that over its field: a name, a role, a language, a
//! place, a number, a barcode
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

#[test]
fn another_role_keeps_the_link_and_the_other_roles_in_codes() {
    let lines = [
        "700 1# $aReis, Ivo,$d1960-$etradutor,$erevisor.$4trl$4rev$0(viaf)222",
        "700 12 $aSá, Ana,$eaut$tA margem.$5BR-X",
    ];
    let written = edited(&lines, |model| {
        for contribution in &mut model.contributions {
            contribution.role = Some("edt".to_owned());
            contribution.role_term = None;
        }
    });
    assert_eq!(
        written,
        [
            "700 1# $aReis, Ivo,$d1960-$4edt$4rev$0(viaf)222",
            "700 12 $aSá, Ana$tA margem.$5BR-X$4edt",
        ]
    );
}

#[test]
fn another_language_keeps_what_the_field_says_of_the_translation() {
    let lines = [
        "041 1# $apor$heng$hlat",
        "041 17 $apt-BR$2bcp47",
        "041 1# $aspa$hfre",
    ];
    let written = |languages: &[&str]| {
        edited(&lines, |model| {
            assert_eq!(model.languages, ["por", "ptb", "spa"]);
            model.languages = languages.iter().map(|code| (*code).to_owned()).collect();
        })
    };
    assert_eq!(
        written(&["por", "ptb", "spa", "eng"]),
        [
            "041 1# $apor$aeng$heng$hlat",
            "041 17 $apt-BR$2bcp47",
            "041 1# $aspa$hfre"
        ]
    );
    // A language taken away takes its field, except what that says of the original.
    assert_eq!(
        written(&["por"]),
        ["041 1# $apor$heng$hlat", "041 1# $hfre"]
    );
    // The first language is the one of the first field.
    assert_eq!(
        written(&["spa", "por"]),
        ["041 1# $aspa$apor$heng$hlat", "041 1# $hfre"]
    );
}

/// The record of two places, each with its publisher.
const PAIRS: &str =
    "264 #1 $31. ed.:$aSão Paulo :$bEditora Farol ;$aLisboa :$bCais Editora,$c2020$cc2019.";

#[test]
fn another_place_publisher_or_date_keeps_each_publisher_with_its_place() {
    let written = |place: &str, publisher: &str, date: &str| {
        edited(&[PAIRS], |model| {
            assert_eq!(model.instance.place.as_deref(), Some("São Paulo ; Lisboa"));
            model.instance.place = Some(place.to_owned());
            model.instance.publisher = Some(publisher.to_owned());
            model.instance.date = Some(date.to_owned());
        })
        .remove(0)
    };
    let (place, publisher) = ("São Paulo ; Lisboa", "Editora Farol : Cais Editora");
    assert_eq!(written(place, publisher, "2020"), PAIRS);
    assert_eq!(
        written("Rio de Janeiro ; Lisboa", publisher, "2020"),
        PAIRS.replace("São Paulo", "Rio de Janeiro")
    );
    assert_eq!(
        written(place, "Editora Farol : Cais Editorial", "2020"),
        PAIRS.replace("Cais Editora", "Cais Editorial")
    );
    assert_eq!(
        written(place, publisher, "2021"),
        PAIRS.replace("$c2020", "$c2021")
    );
    // One taken away, and one more.
    assert_eq!(
        written("São Paulo", "Editora Farol", "2020"),
        "264 #1 $31. ed.:$aSão Paulo :$bEditora Farol,$c2020$cc2019."
    );
    assert_eq!(
        written(
            "São Paulo ; Lisboa ; Porto",
            "Editora Farol : Cais Editora : Douro",
            "2020"
        ),
        "264 #1 $31. ed.:$aSão Paulo :$bEditora Farol ;$aLisboa :$bCais Editora ;$aPorto :$bDouro,$c2020$cc2019."
    );
}

#[test]
fn another_qualifier_keeps_the_price_of_the_number() {
    let lines = [
        "020 ## $a9786585000017$q(brochura) :$c45,00",
        "020 ## $a9786586000016 (capa dura) :$c90,00",
    ];
    let written = edited(&lines, |model| {
        for identifier in &mut model.instance.identifiers {
            identifier.qualifier = Some("(encadernado)".to_owned());
        }
    });
    assert_eq!(
        written,
        [
            "020 ## $a9786585000017$q(encadernado) :$c45,00",
            "020 ## $a9786586000016 (encadernado) :$c90,00",
        ]
    );
    // Another number is another book: its price is not this one's.
    let written = edited(&lines, |model| {
        model.instance.identifiers[0].value = "9786580000012".to_owned();
    });
    assert_eq!(written, ["020 ## $a9786580000012$q(brochura)", lines[1]]);
}

#[test]
fn another_barcode_keeps_where_the_item_came_from() {
    let lines = [
        "952 ## $00$10$40$50$70$99001$aCEN$bCEN$eLivraria$iT1$pA1$yLIV",
        "952 ## $00$10$40$50$70$99002$aCEN$bCEN$eDoação$pA2$yLIV",
        "952 ## $00$10$40$50$70$99003$aCEN$bCEN$eTroca$pA3$yLIV",
    ];
    let barcode = |model: &mut NewRecord, at: usize, barcode: &str| {
        let mut items = std::mem::take(&mut model.items).into_marc();
        items[at].barcode = Some(barcode.to_owned());
        model.items = items.into();
    };
    for (at, line) in lines.iter().enumerate() {
        let written = edited(&lines, |model| barcode(model, at, "NEW"));
        let mut expected = lines.map(str::to_owned);
        expected[at] = line.replace(&format!("$pA{}", at + 1), "$pNEW");
        assert_eq!(written, expected);
    }
    // An item that came in the place of another has no origin of its own.
    let written = edited(&lines, |model| {
        let mut items = std::mem::take(&mut model.items).into_marc();
        items[1].barcode = Some("NEW".to_owned());
        items[1].call_number = Some("869".to_owned());
        items[1].origin = elzevir_app::item_origin::ItemOrigin::default();
        model.items = items.into();
    });
    assert!(!written[1].contains("Doação"), "{}", written[1]);
}
