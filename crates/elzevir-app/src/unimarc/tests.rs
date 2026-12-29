// SPDX-License-Identifier: GPL-3.0-or-later
//! UNIMARC both ways (docs/specs/catalog/unimarc.md, §3).

use elzevir_marc::{Field, Limits, Record, RecordRef, Subfield, Tag};

use super::{from_marc21, keep_unread, to_marc21, with_links};
use crate::catalog::{NewRecord, TitleCounts};
use crate::marc_mapping::{bibframe_to_marc, marc_to_bibframe};

/// The first 200 records of the test base (crates/elzevir-app/tests/citation.rs).
const SAMPLE: &[u8] = include_bytes!("../../tests/data/koha-staff-bibs-1-200.mrc");

/// The sample records MARC21 cannot hand to UNIMARC whole (item 14), by reason.
const LOSSES: [(usize, &str); 29] = [
    (
        16,
        "order of subjects: a local subject (690) is a 606, so it comes back before the \
         place (651, 607) it followed",
    ),
    (18, "relator term ($e)"),
    (19, "relator term ($e)"),
    (20, "relator term ($e)"),
    (55, "subject heading with a title (610 $t)"),
    (96, "form of work (380)"),
    (97, "relator term ($e)"),
    (99, "literary form: novels"),
    (102, "relator term ($e)"),
    (103, "relator term ($e)"),
    (105, "variant title: distinctive"),
    (109, "relator term ($e)"),
    (114, "relator term ($e)"),
    (121, "relator term ($e)"),
    (126, "variant title: distinctive"),
    (
        134,
        "variant title: distinctive; script of the language note (546 $b)",
    ),
    (140, "literary form: novels"),
    (141, "variant title: portion"),
    (145, "relator term ($e)"),
    (146, "relator term ($e)"),
    (149, "relator term ($e)"),
    (150, "relator term ($e)"),
    (152, "relator term ($e)"),
    (156, "relator term ($e)"),
    (169, "audience: specialized"),
    (172, "audience: specialized"),
    (174, "relator term ($e)"),
    (176, "relator term ($e)"),
    (178, "relator term ($e)"),
];

fn sample() -> Vec<Record> {
    SAMPLE
        .split_inclusive(|&b| b == 0x1d)
        .filter(|raw| raw.len() > 1)
        .map(|raw| {
            let mut record = Record::from_ref(&RecordRef::parse(raw, &Limits::default()).unwrap());
            record.marc21_to_utf8();
            record
        })
        .collect()
}

/// The model of a UNIMARC record, as the import maps it.
fn model(unimarc: &Record) -> NewRecord {
    let mut model = marc_to_bibframe(&to_marc21(unimarc), None).unwrap();
    model.source = None;
    model
}

/// The UNIMARC export of a model.
fn exported(model: &NewRecord) -> Record {
    from_marc21(&bibframe_to_marc(model, None))
}

#[test]
fn a_unimarc_record_comes_back_as_it_went() {
    for (position, record) in sample().iter().enumerate() {
        // The first export carries the ISBD punctuation of the MARC21 writer around
        // relator terms, which UNIMARC drops; from the second on, nothing changes.
        let unimarc = exported(&model(&exported(&marc_to_bibframe(record, None).unwrap())));
        let read = model(&unimarc);
        let again = exported(&read);
        assert_eq!(again.leader, unimarc.leader, "{position}");
        assert_eq!(again.fields, unimarc.fields, "{position}");
        assert_eq!(model(&again), read, "{position}");
    }
}

#[test]
fn marc21_records_lose_only_what_unimarc_cannot_hold() {
    let mut differing = Vec::new();
    for (position, record) in sample().iter().enumerate() {
        let mut before = marc_to_bibframe(record, None).unwrap();
        before.source = None;
        let mut after = model(&exported(&before));
        // UNIMARC marks the characters to ignore inside the title, which is not written
        // yet: the article of the language stands for the count.
        before.instance.nonsort = TitleCounts::default();
        after.instance.nonsort = TitleCounts::default();
        if after != before {
            differing.push(position);
        }
    }
    assert_eq!(differing, LOSSES.map(|(position, _)| position));
}

fn data(tag: [u8; 3], indicators: [u8; 2], subfields: &[(u8, &str)]) -> Field {
    Field::Data {
        tag: Tag::new(tag),
        indicators,
        subfields: subfields
            .iter()
            .map(|(code, value)| Subfield {
                code: *code,
                value: value.as_bytes().to_vec(),
            })
            .collect(),
    }
}

fn field(record: &Record, tag: [u8; 3]) -> &Field {
    record
        .fields
        .iter()
        .find(|field| *field.tag().as_bytes() == tag)
        .unwrap()
}

fn marc21(fields: Vec<Field>) -> Record {
    Record {
        leader: *b"00000nam a2200000 a 4500",
        fields,
    }
}

#[test]
fn names_titles_and_subjects_take_their_unimarc_places() {
    let record = marc21(vec![
        Field::Control {
            tag: Tag::new(*b"008"),
            value: b"261126s2009    bl a          000 1 por d".to_vec(),
        },
        data(
            *b"100",
            *b"1 ",
            &[(b'a', "Lemos, Ana Maria"), (b'd', "1950-"), (b'4', "aut")],
        ),
        data(
            *b"245",
            *b"14",
            &[(b'a', "The rio"), (b'b', "um romance"), (b'c', "Ana Lemos")],
        ),
        data(
            *b"650",
            *b" 0",
            &[(b'a', "Rivers"), (b'z', "Brazil"), (b'v', "Fiction")],
        ),
        data(
            *b"952",
            *b"  ",
            &[(b'a', "CEN"), (b'p', "0001"), (b'o', "869.3 L557r")],
        ),
    ]);
    let unimarc = from_marc21(&record);
    assert_eq!(&unimarc.leader, b"00000nam  2200000   4500");
    assert_eq!(
        field(&unimarc, *b"700"),
        &data(
            *b"700",
            *b" 1",
            &[
                (b'a', "Lemos"),
                (b'b', "Ana Maria"),
                (b'f', "1950-"),
                (b'4', "aut")
            ]
        )
    );
    assert_eq!(
        field(&unimarc, *b"200"),
        &data(
            *b"200",
            *b"1 ",
            &[(b'a', "The rio"), (b'e', "um romance"), (b'f', "Ana Lemos")]
        )
    );
    assert_eq!(
        field(&unimarc, *b"606"),
        &data(
            *b"606",
            *b"  ",
            &[
                (b'a', "Rivers"),
                (b'y', "Brazil"),
                (b'j', "Fiction"),
                (b'2', "lcsh")
            ]
        )
    );
    assert_eq!(
        field(&unimarc, *b"995"),
        &data(
            *b"995",
            *b"  ",
            &[(b'b', "CEN"), (b'f', "0001"), (b'k', "869.3 L557r")]
        )
    );
    let Field::Data { subfields, .. } = field(&unimarc, *b"100") else {
        panic!()
    };
    let general = &subfields[0].value;
    assert_eq!(general.len(), 36);
    assert_eq!(&general[..17], b"20261126d2009    ");
    assert_eq!(&general[26..30], b"50  ");
    assert_eq!(
        field(&unimarc, *b"105"),
        &data(*b"105", *b"  ", &[(b'a', "a   z   000ay")])
    );
    let back = to_marc21(&unimarc);
    assert_eq!(
        field(&back, *b"100"),
        &data(
            *b"100",
            *b"1 ",
            &[(b'a', "Lemos, Ana Maria"), (b'd', "1950-"), (b'4', "aut")]
        )
    );
    assert_eq!(
        field(&back, *b"650"),
        &data(
            *b"650",
            *b" 0",
            &[(b'a', "Rivers"), (b'z', "Brazil"), (b'v', "Fiction")]
        )
    );
}

#[test]
fn other_agencies_fields_and_sorting_marks_are_read() {
    let unimarc = Record {
        leader: *b"00000nam  2200000   4500",
        fields: vec![
            data(*b"200", *b"1 ", &[(b'a', "\u{98}Le \u{9c}petit prince")]),
            data(
                *b"702",
                *b" 1",
                &[(b'a', "Silva"), (b'b', "Ana"), (b'4', "trl")],
            ),
            data(*b"712", *b"02", &[(b'a', "Editora Exemplo")]),
            data(*b"606", *b"  ", &[(b'a', "Contos"), (b'2', "local")]),
        ],
    };
    let marc21 = to_marc21(&unimarc);
    assert_eq!(
        field(&marc21, *b"245"),
        &data(*b"245", *b"10", &[(b'a', "Le petit prince")])
    );
    assert_eq!(
        field(&marc21, *b"700"),
        &data(*b"700", *b"1 ", &[(b'a', "Silva, Ana"), (b'4', "trl")])
    );
    assert_eq!(
        field(&marc21, *b"710"),
        &data(*b"710", *b"2 ", &[(b'a', "Editora Exemplo")])
    );
    assert_eq!(
        field(&marc21, *b"650"),
        &data(*b"650", *b" 7", &[(b'a', "Contos"), (b'2', "local")])
    );
}

/// Every relation of a linking entry has its own UNIMARC tag, and comes back from it.
#[test]
fn each_linking_entry_takes_the_unimarc_tag_of_its_relation() {
    let pairs: [(&[u8; 3], u8, &[u8; 3]); 24] = [
        (b"762", b' ', b"411"),
        (b"765", b' ', b"454"),
        (b"767", b' ', b"453"),
        (b"770", b' ', b"421"),
        (b"772", b' ', b"422"),
        (b"776", b' ', b"452"),
        (b"777", b' ', b"423"),
        (b"780", b'0', b"430"),
        (b"780", b'1', b"431"),
        (b"780", b'2', b"432"),
        (b"780", b'3', b"433"),
        (b"780", b'4', b"436"),
        (b"780", b'5', b"434"),
        (b"780", b'6', b"435"),
        (b"780", b'7', b"437"),
        (b"785", b'0', b"440"),
        (b"785", b'1', b"441"),
        (b"785", b'2', b"442"),
        (b"785", b'3', b"443"),
        (b"785", b'4', b"444"),
        (b"785", b'5', b"445"),
        (b"785", b'6', b"446"),
        (b"785", b'7', b"447"),
        (b"785", b'8', b"448"),
    ];
    for (tag, second, unimarc) in pairs {
        let link = data(*tag, [b'0', second], &[(b't', "Boletim do Farol")]);
        let there = from_marc21(&marc21(vec![link.clone()]));
        assert_eq!(
            field(&there, *unimarc),
            &data(*unimarc, *b" 1", &[(b't', "Boletim do Farol")])
        );
        assert_eq!(field(&to_marc21(&there), *tag), &link);
    }
}

#[test]
fn a_linking_entry_keeps_its_description_and_its_note_mark() {
    let link = data(
        *b"780",
        *b"10",
        &[
            (b'a', "Farol (Associação)"),
            (b't', "Boletim do Farol"),
            (b'b', "2. ed."),
            (b'd', "Santos : Farol Editora, 1950-1961"),
            (b'h', "11 v."),
            (b'k', "Série Mar"),
            (b'x', "1234-5679"),
            (b'z', "9780000000002"),
            (b'y', "BOFAR1"),
            (b'w', "(XX-Ficticia)70001"),
            (b'g', "Vol. 1 (1950)"),
        ],
    );
    let there = from_marc21(&marc21(vec![link.clone()]));
    assert_eq!(
        field(&there, *b"430"),
        &data(
            *b"430",
            *b" 0",
            &[
                (b'a', "Farol (Associação)"),
                (b't', "Boletim do Farol"),
                (b'e', "2. ed."),
                (b'c', "Santos"),
                (b'n', "Farol Editora"),
                (b'd', "1950-1961"),
                (b'p', "11 v."),
                (b's', "Série Mar"),
                (b'x', "1234-5679"),
                (b'y', "9780000000002"),
                (b'z', "BOFAR1"),
                (b'0', "(XX-Ficticia)70001"),
                (b'v', "Vol. 1 (1950)"),
            ]
        )
    );
    assert_eq!(field(&to_marc21(&there), *b"780"), &link);
}

/// A publication that is not "place : publisher, date" loses nothing either way.
#[test]
fn the_publication_of_a_linking_entry_comes_back_whole() {
    for publication in [
        "Santos : Farol Editora, 1950",
        "Santos : Farol Editora",
        "Santos, 1950",
        "Santos",
        "1950-1961",
        "Santos, SP : Farol Editora, 1950",
        "Santos : Farol Editora, Filial",
        "Santos : Farol : Mar, 1950",
        "Rio 40 graus : Farol",
    ] {
        let link = data(*b"785", *b"00", &[(b't', "Revista"), (b'd', publication)]);
        let there = from_marc21(&marc21(vec![link.clone()]));
        assert_eq!(field(&to_marc21(&there), *b"785"), &link, "{publication}");
    }
}

/// The older technique, still usual in some countries: `$1` embeds whole fields.
#[test]
fn embedded_fields_say_what_the_subfields_of_an_entry_say() {
    let unimarc = Record {
        leader: *b"00000nas  2200000   4500",
        fields: vec![
            data(*b"200", *b"1 ", &[(b'a', "Revista da Costa")]),
            data(
                *b"430",
                *b" 1",
                &[
                    (b'1', "001BR-70001"),
                    (b'1', "011  "),
                    (b'a', "1234-5679"),
                    (b'1', "2001 "),
                    (b'a', "\u{98}O \u{9c}Boletim"),
                    (b'e', "notícias do farol"),
                    (b'1', "210  "),
                    (b'a', "Santos"),
                    (b'c', "Farol Editora"),
                    (b'd', "1950"),
                    (b'1', "700 1"),
                    (b'a', "Lemos"),
                    (b'b', "Ana Maria"),
                ],
            ),
        ],
    };
    assert_eq!(
        field(&to_marc21(&unimarc), *b"780"),
        &data(
            *b"780",
            *b"00",
            &[
                (b'w', "BR-70001"),
                (b'x', "1234-5679"),
                (b't', "O Boletim : notícias do farol"),
                (b'd', "Santos : Farol Editora, 1950"),
                (b'a', "Lemos, Ana Maria"),
            ]
        )
    );
}

#[test]
fn another_related_work_is_a_740_by_its_title_and_a_787_by_more() {
    let unimarc = Record {
        leader: *b"00000nam  2200000   4500",
        fields: vec![
            data(*b"488", *b" 1", &[(b't', "Farol")]),
            data(*b"488", *b" 1", &[(b't', "Mar"), (b'x', "1234-5679")]),
        ],
    };
    let tags: Vec<[u8; 3]> = to_marc21(&unimarc)
        .fields
        .iter()
        .map(|field| *field.tag().as_bytes())
        .filter(|tag| tag[0] == b'7')
        .collect();
    assert_eq!(tags, [*b"740", *b"787"]);
}

/// An article, a thesis, a film and a score say in UNIMARC what they are part of, what they
/// are and by what number they are sold (items 6 and 9a), and come back the same.
#[test]
fn hosts_theses_casts_and_product_numbers_go_and_come_back() {
    let record = marc21(vec![
        data(*b"024", *b"0 ", &[(b'a', "BRX979900001")]),
        data(*b"024", *b"1 ", &[(b'a', "012345678905")]),
        data(*b"024", *b"2 ", &[(b'a', "9790000000001")]),
        data(
            *b"024",
            *b"3 ",
            &[(b'a', "7890000000017"), (b'c', "R$ 30,00")],
        ),
        data(*b"024", *b"7 ", &[(b'a', "10.5555/farol"), (b'2', "doi")]),
        data(*b"028", *b"42", &[(b'a', "FV-001"), (b'b', "Farol Video")]),
        data(*b"245", *b"00", &[(b'a', "O farol")]),
        data(
            *b"502",
            *b"  ",
            &[(b'a', "Tese (doutorado) - Universidade Ficticia, 2001")],
        ),
        data(*b"508", *b"  ", &[(b'a', "Fotografia: Caio Fontes")]),
        data(*b"511", *b"0 ", &[(b'a', "Ana Lemos, Rui Lima")]),
        data(*b"521", *b"  ", &[(b'a', "Livre")]),
        data(*b"538", *b"  ", &[(b'a', "Requer leitor de DVD")]),
        data(
            *b"773",
            *b"0 ",
            &[
                (b't', "Revista de historia"),
                (b'w', "(X)345"),
                (b'g', "v. 12, p. 45"),
            ],
        ),
        data(
            *b"774",
            *b"0 ",
            &[(b't', "Mapa da costa"), (b'w', "(X)346")],
        ),
    ]);
    let unimarc = from_marc21(&record);
    assert_eq!(
        field(&unimarc, *b"461"),
        &data(
            *b"461",
            *b" 1",
            &[
                (b't', "Revista de historia"),
                (b'0', "(X)345"),
                (b'v', "v. 12, p. 45"),
            ],
        )
    );
    for tag in [
        *b"013", *b"016", *b"017", *b"071", *b"072", *b"073", *b"322", *b"323", *b"328", *b"333",
        *b"337", *b"464",
    ] {
        field(&unimarc, tag);
    }
    let back = to_marc21(&unimarc);
    for wanted in record.fields.iter().filter(|field| {
        // The type of the entry the number makes has no place.
        *field.tag().as_bytes() != *b"028"
    }) {
        assert!(back.fields.contains(wanted), "{wanted:?}");
    }
    assert_eq!(
        field(&back, *b"028"),
        &data(*b"028", *b"4 ", &[(b'a', "FV-001"), (b'b', "Farol Video")])
    );
}

/// An article of another agency may name the issue it is in, and a title alone is still the
/// title of a part.
#[test]
fn every_level_that_holds_an_article_is_its_host() {
    let unimarc = Record {
        leader: *b"00000naa  2200000   4500",
        fields: vec![
            data(*b"461", *b" 1", &[(b't', "Revista de historia")]),
            data(*b"463", *b" 1", &[(b't', "N. 12"), (b'v', "p. 45")]),
            data(*b"464", *b" 1", &[(b't', "O mar")]),
            data(*b"464", *b" 1", &[(b't', "O rio"), (b'3', "77")]),
        ],
    };
    let tags: Vec<[u8; 3]> = to_marc21(&unimarc)
        .fields
        .iter()
        .map(|field| *field.tag().as_bytes())
        .filter(|tag| tag >= b"010")
        .collect();
    assert_eq!(tags, [*b"740", *b"773", *b"773", *b"774"]);
}

/// A record brought before a row of the table existed keeps, when it is edited and
/// exported, the field that the version that read it left out (item 19).
#[test]
fn a_field_read_only_now_leaves_as_it_came() {
    let host = data(*b"461", *b" 1", &[(b't', "Revista de historia")]);
    let original = Record {
        leader: *b"00000naa  2200000   4500",
        fields: vec![
            data(*b"200", *b"1 ", &[(b'a', "O farol")]),
            data(*b"300", *b"  ", &[(b'a', "Nota")]),
            host.clone(),
        ],
    };
    let now = to_marc21(&original);
    let mut before = now.clone();
    before
        .fields
        .retain(|field| *field.tag().as_bytes() != *b"773");
    let kept = |stored: &Record| {
        let mut out = from_marc21(stored);
        // The note was taken out here.
        out.fields
            .retain(|field| *field.tag().as_bytes() != *b"300");
        keep_unread(&mut out, &original, Some(stored));
        out
    };
    for stored in [&before, &now] {
        let out = kept(stored);
        let hosts = out.fields.iter().filter(|field| **field == host).count();
        assert_eq!(hosts, 1);
        assert!(out.fields.iter().all(|f| *f.tag().as_bytes() != *b"300"));
    }
}

/// What the pass over the stored records does to the projection of one read from UNIMARC
/// by a version that did not read its linking entries.
#[test]
fn a_stored_projection_gains_the_links_of_its_original() {
    let original = Record {
        leader: *b"00000nas  2200000   4500",
        fields: vec![
            data(*b"200", *b"1 ", &[(b'a', "Revista da Costa")]),
            data(*b"430", *b" 1", &[(b't', "Boletim do Farol")]),
            data(*b"488", *b" 1", &[(b't', "Mar"), (b'x', "1234-5679")]),
            data(*b"856", *b"4 ", &[(b'u', "https://library.example/1")]),
        ],
    };
    let bytes = |record: &Record| {
        let mut out = Vec::new();
        record.write_iso2709(&mut out).unwrap();
        out
    };
    let now = to_marc21(&original);
    let mut before = now.clone();
    before
        .fields
        .retain(|field| *field.tag().as_bytes() != *b"780");
    let gained = with_links(&bytes(&before), &bytes(&original)).unwrap();
    let read = Record::from_ref(&RecordRef::parse(&gained, &Limits::default()).unwrap());
    assert_eq!(read.fields, now.fields);
    // Once it has them there is nothing to add.
    assert_eq!(with_links(&gained, &bytes(&original)), None);
}
