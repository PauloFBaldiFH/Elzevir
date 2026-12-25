// SPDX-License-Identifier: GPL-3.0-or-later
use elzevir_marc::Subfield;

use super::*;

/// A data field from `"<tag> $<code><text>..."`.
fn field(text: &str) -> Field {
    let (tag, rest) = text.split_once(' ').unwrap();
    let tag = Tag::new(tag.as_bytes().try_into().unwrap());
    if tag.is_control() {
        return Field::Control {
            tag,
            value: rest.into(),
        };
    }
    let subfields = rest.split('$').skip(1).map(|part| {
        let mut letters = part.chars();
        Subfield {
            code: u8::try_from(letters.next().unwrap()).unwrap(),
            value: letters.as_str().into(),
        }
    });
    Field::Data {
        tag,
        indicators: *b"  ",
        subfields: subfields.collect(),
    }
}

fn record(fields: &[&str]) -> Record {
    Record {
        leader: *b"00000nam a2200000 a 4500",
        fields: fields.iter().map(|text| field(text)).collect(),
    }
}

fn found(server: i64, fields: &[&str]) -> LineRecord {
    let record = record(fields).into();
    let draft = Draft {
        origin: "sru:Exemplo".to_owned(),
        summary: DraftSummary::of(&record).unwrap(),
        record,
        original: None,
    };
    let key = format!("{server}/{}", fields.join("/"));
    LineRecord::of((ServerId(server), "Exemplo"), 1, key, &draft).unwrap()
}

/// The servers of each line, the one that represents it first.
fn servers(lines: &DraftLines) -> Vec<Vec<i64>> {
    let of = |line: &DraftLine| line.records.iter().map(|record| record.server.0).collect();
    lines.lines.iter().map(of).collect()
}

/// docs/specs/catalog/copy-cataloging.md, items 23 and 24; the case of doc 03.
#[test]
fn nine_records_become_three_lines_with_a_contradiction_kept_apart() {
    let casmurro = "245 $aDom Casmurro";
    let isbn = "020 $a9788535910667";
    let mut lines = DraftLines::default();
    for record in [
        // The ten digits of the same ISBN, and a year in another writing.
        found(1, &[isbn, casmurro, "260 $c1899"]),
        found(2, &["020 $a85-359-1066-2", casmurro, "260 $c[1899?]"]),
        // A subtitle that the others do not have, and the most complete of them.
        found(
            3,
            &[
                isbn,
                "100 $aAssis, Machado de",
                "245 $aDom Casmurro :$bromance",
                "300 $a256 p.",
                "650 $aCiúme",
            ],
        ),
        // The same number in a book of another title, and in another year.
        found(4, &[isbn, "245 $aHelena", "260 $c1899"]),
        found(5, &[isbn, casmurro, "260 $c1998"]),
        found(6, &[isbn, casmurro, "260 $cc1998"]),
        found(7, &[isbn, casmurro, "260 $c1998, 1999"]),
        found(8, &[isbn, casmurro]),
        found(9, &[isbn, "245 $aHelena"]),
    ] {
        lines.join(vec![record], None);
    }
    assert_eq!(
        servers(&lines),
        [vec![3, 1, 2, 8], vec![4, 9], vec![5, 6, 7]]
    );
    let [first, ..] = &lines.lines[..] else {
        panic!("three lines");
    };
    assert_eq!(first.servers(), 4);
    assert_eq!(first.best().unwrap().server, ServerId(3));
    assert_eq!(first.others().len(), 3);
}

/// docs/specs/catalog/copy-cataloging.md, item 23.
#[test]
fn a_number_joins_only_with_its_agency_and_a_title_never_does() {
    let title = "245 $aDom Casmurro";
    let joined = |one: &[&str], other: &[&str]| {
        let mut lines = DraftLines::default();
        lines.join(vec![found(1, one), found(2, other)], None);
        lines.lines.len() == 1
    };
    assert!(!joined(&[title], &[title]));
    assert!(!joined(&["001 123", title], &["001 123", title]));
    let own = ["001 123", "003 BR-RjBN", title];
    assert!(joined(&own, &own));
    assert!(!joined(&own, &["001 123", "003 DLC", title]));
    // Congress's own record, and one that repeats its number.
    assert!(joined(
        &["001    89456123 ", "003 DLC", title],
        &["010 $a   89456123 ", title]
    ));
    assert!(joined(
        &["022 $a1234-5679", title],
        &["022 $a12345679", title]
    ));
}

/// docs/specs/catalog/copy-cataloging.md, item 24.
#[test]
fn completeness_is_a_sum_with_its_parts() {
    let bare = found(1, &["245 $aDom Casmurro"]).completeness;
    // The sample says AACR2 in the leader.
    assert_eq!(bare.parts, BTreeSet::from([Part::Rules]));
    assert_eq!(bare.points(), 1);
    let mut fields = vec![
        "040 $aX$erda",
        "041 $apor",
        "082 $a869.3",
        "100 $aAssis, Machado de",
        "245 $aDom Casmurro",
        "250 $a2. ed.",
        "300 $a256 p.",
    ];
    fields.extend(["700 $aUm, A", "700 $aDois, B", "700 $aTrês, C"]);
    let subjects: Vec<_> = (0..9).map(|n| format!("650 $aAssunto {n}")).collect();
    fields.extend(subjects.iter().map(String::as_str));
    let whole = found(1, &fields).completeness;
    assert_eq!((whole.contributors, whole.subjects), (4, 9));
    assert_eq!(whole.points(), Completeness::MOST);
}

/// docs/specs/catalog/copy-cataloging.md, item 24b.
#[test]
fn an_answer_asked_again_takes_the_place_of_the_one_it_had() {
    let mut lines = DraftLines::default();
    let isbn = "020 $a9788535910667";
    let (casmurro, helena) = ("245 $aDom Casmurro", "245 $aHelena");
    let first = lines.join(vec![found(1, &[isbn, casmurro]), found(1, &[helena])], None);
    assert_eq!((first.lines.len(), first.gone.len()), (2, 0));
    let second = lines.join(vec![found(2, &[isbn, casmurro])], None);
    let numbers = |changed: &LinesChanged| {
        let lines: Vec<_> = changed.lines.iter().map(|line| line.number).collect();
        (lines, changed.gone.clone())
    };
    assert_eq!(numbers(&second), (vec![1], vec![]));
    let again = lines.join(
        vec![found(1, &["245 $aIaiá Garcia"])],
        Some((ServerId(1), 1)),
    );
    // Helena is gone, the other line keeps the second server, and no number comes back.
    assert_eq!(numbers(&again), (vec![1, 3], vec![2]));
    assert_eq!(servers(&lines), [[2], [1]]);
    let other_page = lines.join(Vec::new(), Some((ServerId(1), 2)));
    assert_eq!(other_page, LinesChanged::default());
}
