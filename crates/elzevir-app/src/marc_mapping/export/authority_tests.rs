// SPDX-License-Identifier: GPL-3.0-or-later
//! The authority record of each case of docs/specs/catalog/authority-export.md, items 10
//! to 14.

use std::collections::BTreeMap;

use elzevir_domain::authority_relation::AuthorityRelation;
use elzevir_domain::catalog::{AgentId, NamePartKind};

use super::*;
use crate::authority_export::{AuthorityLinkOut, AuthorityPosition};
use crate::authority_unlink::LinkedAuthority;
use crate::catalog::NamePart;
use crate::import::authority::{ControlKey, Unit};

fn key(agency: &str, number: &str) -> ControlKey {
    ControlKey {
        agency: agency.into(),
        number: number.into(),
    }
}

fn subject(kind: SubjectKind, heading: &str) -> NewSubject {
    NewSubject {
        kind,
        heading: heading.into(),
        thesaurus: None,
        subdivisions: Vec::new(),
        uncontrolled: false,
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority: None,
    }
}

fn authority(form: NewSubject, original: Original) -> StoredAuthority {
    StoredAuthority {
        withdrawn: Vec::new(),
        position: AuthorityPosition::Record(1),
        key: key("ORG", "7"),
        entity: LinkedAuthority::Agent(AgentId(1)),
        source_key: Some(key("ORG", "7")),
        form,
        variants: Vec::new(),
        links: Vec::new(),
        local_links: BTreeMap::new(),
        sources: Vec::new(),
        notes: Vec::new(),
        original,
    }
}

fn control(tag: [u8; 3], value: &str) -> Field {
    Field::Control {
        tag: Tag::new(tag),
        value: value.into(),
    }
}

/// An original with a date, a note Elzevir does not read and the links given.
fn original(links: Vec<Field>) -> Record {
    let mut fields = vec![
        control(*b"001", "7"),
        control(*b"003", "ORG"),
        control(*b"005", "20200101000000.0"),
        data_field(
            *b"100",
            *b"1 ",
            &[(b'a', "Amado, Jorge,"), (b'd', "1912-2001")],
        ),
        data_field(*b"400", *b"1 ", &[(b'w', "nne"), (b'a', "Amado, J.")]),
    ];
    fields.extend(links);
    fields.push(data_field(*b"678", *b"0 ", &[(b'a', "Novelist")]));
    Record {
        leader: *b"00000nz  a2200000n  4500",
        fields,
    }
}

fn read(record: &Record) -> Unit {
    authority_import::project(record, Vec::new(), 0, String::new()).unwrap()
}

/// Each field as `TAG ii $a …`, to compare whole records at a glance.
fn lines(record: &Record) -> Vec<String> {
    record
        .fields
        .iter()
        .map(|field| match field {
            Field::Control { tag, value } => format!(
                "{} {}",
                String::from_utf8_lossy(tag.as_bytes()),
                String::from_utf8_lossy(value)
            ),
            Field::Data {
                tag,
                indicators,
                subfields,
            } => {
                let subfields: Vec<String> = subfields
                    .iter()
                    .map(|s| {
                        let value = String::from_utf8_lossy(&s.value);
                        format!("${} {value}", char::from(s.code))
                    })
                    .collect();
                format!(
                    "{} {} {}",
                    String::from_utf8_lossy(tag.as_bytes()),
                    String::from_utf8_lossy(indicators).replace(' ', "_"),
                    subfields.join(" ")
                )
            }
        })
        .collect()
}

const TODAY: Date = jiff::civil::date(2026, 12, 21);

#[test]
fn an_unchanged_record_goes_out_as_it_came() {
    let record = original(vec![data_field(
        *b"510",
        *b"2 ",
        &[(b'a', "Academia"), (b'0', "(ORG)9")],
    )]);
    let mut stored = authority(read(&record).authorized, Original::Record(record.clone()));
    stored.variants = read(&record).variants;
    stored.links = vec![AuthorityLinkOut {
        entity: LinkedAuthority::Agent(AgentId(2)),
        field: 6,
        target: key("ORG", "9"),
        form: subject(SubjectKind::Organization, "Academia"),
        changed: false,
        relation: AuthorityRelation::Related,
    }];
    assert_eq!(authority_to_marc(&stored, TODAY), record);
}

#[test]
fn a_rename_a_gained_variant_and_a_thesaurus_are_written_over_the_original() {
    let record = original(Vec::new());
    let mut form = subject(SubjectKind::Person, "Amado, Jorge, 1912-");
    form.name_parts = vec![NamePart {
        kind: NamePartKind::Date,
        start: 14,
    }];
    form.thesaurus = Some("lcsh".into());
    let mut stored = authority(form, Original::Record(record.clone()));
    stored.variants = read(&record).variants;
    stored
        .variants
        .push(subject(SubjectKind::Person, "Amado de Faria, Jorge"));
    let out = authority_to_marc(&stored, TODAY);
    assert_eq!(
        lines(&out),
        [
            "001 7",
            "003 ORG",
            "005 20200101000000.0",
            "008 261221|||a|annaabn          || a||     d",
            "040 __ $f lcsh",
            "100 1_ $a Amado, Jorge, $d 1912-",
            "400 1_ $w nne $a Amado, J.",
            "400 1_ $a Amado de Faria, Jorge",
            "678 0_ $a Novelist",
        ]
    );
    let back = read(&out);
    assert_eq!(back.authorized, stored.form);
    assert_eq!(back.variants.len(), 2);
}

#[test]
fn a_koha_link_number_becomes_the_key_of_its_record() {
    let record = original(vec![
        data_field(*b"510", *b"2 ", &[(b'a', "Old name"), (b'9', "12")]),
        data_field(
            *b"511",
            *b"2 ",
            &[(b'w', "g"), (b'a', "Congress"), (b'9', " 13 ")],
        ),
        data_field(*b"550", *b"  ", &[(b'a', "Novel"), (b'9', "99")]),
    ]);
    let mut stored = authority(read(&record).authorized, Original::Record(record));
    stored.links = vec![AuthorityLinkOut {
        entity: LinkedAuthority::Agent(AgentId(2)),
        field: 6,
        target: key("ORG", "12"),
        form: subject(SubjectKind::Organization, "New name"),
        changed: true,
        relation: AuthorityRelation::Related,
    }];
    stored.local_links = BTreeMap::from([
        ("12".to_owned(), key("ORG", "12")),
        ("13".to_owned(), key("ORG", "13")),
    ]);
    let out = lines(&authority_to_marc(&stored, TODAY));
    assert!(out.contains(&"510 2_ $a New name $0 (ORG)12".to_owned()));
    assert!(out.contains(&"511 2_ $w g $a Congress $0 (ORG)13".to_owned()));
    assert!(out.contains(&"550 __ $a Novel".to_owned()));
}

#[test]
fn a_record_whose_key_was_taken_keeps_its_first_one_in_035() {
    let record = original(Vec::new());
    let mut stored = authority(read(&record).authorized, Original::Record(record));
    stored.key = key("Elzevir", "record-4");
    stored.source_key = Some(key("ORG", "7"));
    let out = authority_to_marc(&stored, TODAY);
    assert_eq!(
        lines(&out)[..4],
        [
            "001 record-4",
            "003 Elzevir",
            "005 20200101000000.0",
            "035 __ $a (ORG)7"
        ]
    );
    // A file that goes through two such exports does not gather copies of it.
    stored.original = Original::Record(out.clone());
    assert_eq!(authority_to_marc(&stored, TODAY), out);
}

#[test]
fn an_authority_made_here_is_written_from_the_model() {
    let mut form = subject(SubjectKind::Topic, "Bibliotecas -- Automação -- Brasil");
    form.subdivisions = vec![SubjectKind::Topic, SubjectKind::Place];
    form.thesaurus = Some("lcsh".into());
    form.identifiers = vec![
        AuthorityLink {
            kind: AuthorityLinkKind::AuthorityRecord,
            value: "(DLC)sh1".into(),
        },
        AuthorityLink {
            kind: AuthorityLinkKind::RealWorldObject,
            value: "https://example.org/entity/Q1".into(),
        },
        AuthorityLink {
            kind: AuthorityLinkKind::AuthorityRecord,
            value: "sh1".into(),
        },
    ];
    let mut stored = authority(form.clone(), Original::Missing);
    stored.key = key("Elzevir", "subject-5");
    stored.source_key = None;
    stored.variants = vec![subject(SubjectKind::Topic, "Automação de bibliotecas")];
    stored.links = vec![AuthorityLinkOut {
        entity: LinkedAuthority::Agent(AgentId(2)),
        field: 1,
        target: key("ORG", "9"),
        form: subject(SubjectKind::Place, "Brasil"),
        changed: false,
        relation: AuthorityRelation::Related,
    }];
    stored.sources = vec!["Thesaurus".into()];
    let out = authority_to_marc(&stored, TODAY);
    assert_eq!(
        lines(&out),
        [
            "001 subject-5",
            "003 Elzevir",
            "008 261221|||a|annbabn          || a||     d",
            "024 7_ $a https://example.org/entity/Q1 $1 https://example.org/entity/Q1 $2 uri",
            "024 8_ $a sh1",
            "035 __ $a (DLC)sh1",
            "040 __ $a Elzevir $c Elzevir $f lcsh",
            "150 __ $a Bibliotecas $x Automação $z Brasil",
            "450 __ $a Automação de bibliotecas",
            "551 __ $a Brasil $0 (ORG)9",
            "670 __ $a Thesaurus",
        ]
    );
    let back = read(&out);
    form.identifiers.clear();
    assert_eq!(back.authorized, form);
    assert_eq!(back.relations[0].followed(), Some(&key("ORG", "9")));
}

#[test]
fn a_broader_and_a_narrower_term_say_so_and_come_back() {
    for (relation, line) in [
        (AuthorityRelation::Broader, "550 __ $w g $a Aves $0 (ORG)9"),
        (AuthorityRelation::Narrower, "550 __ $w h $a Aves $0 (ORG)9"),
        (AuthorityRelation::Related, "550 __ $a Aves $0 (ORG)9"),
    ] {
        let mut stored = authority(subject(SubjectKind::Topic, "Papagaios"), Original::Missing);
        stored.links = vec![AuthorityLinkOut {
            entity: LinkedAuthority::Agent(AgentId(2)),
            field: 1,
            target: key("ORG", "9"),
            form: subject(SubjectKind::Topic, "Aves"),
            changed: false,
            relation,
        }];
        let out = authority_to_marc(&stored, TODAY);
        assert!(
            lines(&out).iter().any(|written| written == line),
            "{:?}",
            lines(&out)
        );
        let back = read(&out);
        assert_eq!(back.relations[0].relation, relation);
        assert_eq!(back.relations[0].followed(), Some(&key("ORG", "9")));
    }
}

#[test]
fn every_class_comes_back_as_itself_from_a_whole_fixed_field() {
    for (kind, tag) in [
        (SubjectKind::Person, "100"),
        (SubjectKind::Family, "100"),
        (SubjectKind::Organization, "110"),
        (SubjectKind::Meeting, "111"),
        (SubjectKind::Title, "130"),
        (SubjectKind::Temporal, "148"),
        (SubjectKind::Topic, "150"),
        (SubjectKind::Place, "151"),
        (SubjectKind::GenreForm, "155"),
    ] {
        let mut stored = authority(subject(kind, "Heading"), Original::Missing);
        stored.variants = vec![subject(kind, "Variant")];
        stored.links = vec![AuthorityLinkOut {
            entity: LinkedAuthority::Agent(AgentId(2)),
            field: 1,
            target: key("ORG", "9"),
            form: subject(kind, "Linked"),
            changed: false,
            relation: AuthorityRelation::Related,
        }];
        let out = authority_to_marc(&stored, TODAY);
        let fixed = out
            .fields
            .iter()
            .find_map(|field| match field {
                Field::Control { tag, value } if tag.as_bytes() == b"008" => Some(value.len()),
                _ => None,
            })
            .unwrap();
        assert_eq!(fixed, 40);
        assert!(lines(&out).iter().any(|line| line.starts_with(tag)));
        let back = read(&out);
        assert_eq!(back.authorized, stored.form, "{kind:?}");
        assert_eq!(back.variants, stored.variants, "{kind:?}");
        assert_eq!(back.relations.len(), 1, "{kind:?}");
        assert_eq!(
            back.relations[0].followed(),
            Some(&key("ORG", "9")),
            "{kind:?}"
        );
    }
}

#[test]
fn identifiers_taken_leave_every_field_that_said_them_and_the_new_ones_come_in_order() {
    let link = |value: &str| AuthorityLink {
        kind: AuthorityLinkKind::RealWorldObject,
        value: value.into(),
    };
    let mut record = original(Vec::new());
    record.fields[3] = data_field(
        *b"100",
        *b"1 ",
        &[
            (b'a', "Amado, Jorge,"),
            (b'd', "1912-2001"),
            (b'0', "(DLC)n1"),
            (b'1', "http://www.wikidata.org/entity/Q1"),
        ],
    );
    record.fields.insert(
        3,
        data_field(*b"024", *b"7 ", &[(b'a', "10"), (b'2', "viaf")]),
    );
    record.fields.insert(
        3,
        data_field(*b"024", *b"7 ", &[(b'a', "11"), (b'2', "viaf")]),
    );
    let mut stored = authority(read(&record).authorized, Original::Record(record));
    stored.withdrawn = vec![
        link("http://viaf.org/viaf/11"),
        link("http://www.wikidata.org/entity/Q1"),
    ];
    stored.form.identifiers = vec![
        link("http://viaf.org/viaf/10"),
        link("https://orcid.org/0000-0002-1825-0097"),
    ];
    let lines = lines(&authority_to_marc(&stored, TODAY));
    assert_eq!(
        lines[3..6],
        [
            "024 7_ $a 10 $2 viaf",
            "024 7_ $a https://orcid.org/0000-0002-1825-0097 \
             $1 https://orcid.org/0000-0002-1825-0097 $2 uri",
            "100 1_ $a Amado, Jorge, $d 1912-2001 $0 (DLC)n1",
        ]
    );
}
