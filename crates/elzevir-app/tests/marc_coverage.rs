// SPDX-License-Identifier: GPL-3.0-or-later
//! The coverage register, `data/elzevir/marc-coverage.json`, says what the MARC21 reader
//! really does (docs/specs/catalog/marc-coverage.md, items 1 to 4). Every field and subfield
//! of the framework is read here by `marc_to_bibframe`, and the register must agree.
#![expect(clippy::unwrap_used, reason = "tests may panic")]

use std::collections::BTreeSet;

use elzevir_app::import::ImportOptions;
use elzevir_app::import::preview::preview;
use elzevir_app::marc_mapping::{LeftPart, left_in_source, marc_to_bibframe};
use elzevir_data::MarcFieldDefinition;
use elzevir_data::marc_coverage::{self, Coverage, Occurrences};
use elzevir_marc::{Field, Record, Subfield, Tag};

/// Values that between them satisfy every reader: words, numbers, codes, dates, addresses.
const VALUES: [&str; 13] = [
    "Texto",
    "0378-5955",
    "9788535914849",
    "por",
    "2020-01-01",
    "http://example.org/1",
    "1",
    "45.90",
    "rdacarrier",
    // Codes of `337 $b`, `336 $b`, `338 $b` and `045 $a`.
    "n",
    "txt",
    "nc",
    "x9x9",
];

/// Indicators under which some reader answers.
const INDICATORS: [[u8; 2]; 7] = [*b"  ", *b"10", *b"42", *b" 1", *b"77", *b"0 ", *b" 2"];

fn tag(tag: &str) -> Tag {
    Tag::new(tag.as_bytes().try_into().unwrap())
}

fn field(name: &str, indicators: [u8; 2], subfields: &[(char, &str)]) -> Field {
    Field::Data {
        tag: tag(name),
        indicators,
        subfields: subfields
            .iter()
            .map(|(code, value)| Subfield {
                code: u8::try_from(*code).unwrap(),
                value: value.as_bytes().to_vec(),
            })
            .collect(),
    }
}

/// What the model has of a small record with `extra` fields; the title gives way to one of
/// `extra`.
fn model(extra: &[Field]) -> String {
    let mut fields = Vec::new();
    if !extra.iter().any(|field| field.tag() == tag("245")) {
        fields.push(field("245", *b"10", &[('a', "Título")]));
    }
    fields.extend(extra.iter().cloned());
    let record = Record {
        leader: *b"00000nam a2200000 a 4500",
        fields,
    };
    format!("{:?}", marc_to_bibframe(&record, None).unwrap())
}

/// The subfields a field cannot be without.
fn required(name: &str) -> &'static [(char, &'static str)] {
    match name {
        "245" => &[('a', "Nome")],
        "952" => &[('a', "CENTRAL"), ('y', "LIVRO")],
        _ => &[],
    }
}

/// Whether some value of subfield `code` changes the model.
fn is_read(def: &MarcFieldDefinition, codes: &[char], code: char) -> bool {
    let need: Vec<_> = (required(def.tag).iter().copied())
        .filter(|(other, _)| *other != code)
        .collect();
    if need.len() != required(def.tag).len() {
        return true;
    }
    let with = |more: &[(char, &'static str)]| -> Vec<(char, &'static str)> {
        let mut context = need.clone();
        context.extend(more.iter().filter(|(other, _)| {
            *other != code && codes.contains(other) && !need.iter().any(|(n, _)| n == other)
        }));
        context
    };
    let all: Vec<_> = codes.iter().map(|other| (*other, "Outro")).collect();
    let contexts = [
        with(&[]),
        with(&[('a', "Nome")]),
        with(&[('t', "Nome")]),
        with(&[('a', "10.1000/182"), ('2', "doi")]),
        with(&all),
    ];
    INDICATORS.iter().any(|indicators| {
        contexts.iter().any(|context| {
            let before = if context.is_empty() {
                model(&[])
            } else {
                model(&[field(def.tag, *indicators, context)])
            };
            VALUES.iter().any(|value| {
                let mut with = context.clone();
                with.push((code, value));
                before != model(&[field(def.tag, *indicators, &with)])
            })
        })
    })
}

/// The subfields of the framework that the reader takes, and those it leaves.
fn survey(def: &MarcFieldDefinition) -> (String, String) {
    let codes: BTreeSet<char> = (def.subfields.iter())
        .map(|subfield| subfield.code)
        .filter(char::is_ascii_alphanumeric)
        .collect();
    let codes: Vec<char> = codes.into_iter().collect();
    codes.iter().partition(|code| is_read(def, &codes, **code))
}

/// Control subfields, silent in every field unless its line names them.
const CONTROL: &str = "012456789w";

/// What the register gets wrong about one field, if anything.
fn disagreement(def: &MarcFieldDefinition) -> Option<String> {
    let line = marc_coverage::of(def.tag.as_bytes().try_into().unwrap());
    let (read, unread) = survey(def);
    let says = |what: &str| {
        Some(format!(
            "{}: {what} (read {read:?}, unread {unread:?})",
            def.tag
        ))
    };
    let Some(line) = line else {
        let local = def.label.contains("OBSOLETE")
            || def.label.contains("LOCAL")
            || ["(OCLC", "(RLIN", "OCLC)", "RLIN)"]
                .iter()
                .any(|of| def.label.contains(of))
            || def.tag.starts_with('9');
        return match (read.is_empty(), local) {
            (false, _) => says("it is read, and has no line"),
            (true, false) => says("it is of the format, and has no line"),
            (true, true) => None,
        };
    };
    // `863` and `876` are read only through each other (docs/specs/catalog/marc21-mapping.md, 1.4).
    if line.coverage != Coverage::Read || matches!(def.tag, "863" | "876") {
        return if read.is_empty() {
            None
        } else {
            says("it is read")
        };
    }
    let expected: String = (unread.chars())
        .filter(|code| !line.quiet.contains(*code))
        .filter(|code| line.left.contains(*code) || !CONTROL.contains(*code))
        .collect();
    let sorted = |codes: &str| codes.chars().collect::<BTreeSet<_>>();
    if sorted(&expected) != sorted(line.left) {
        return says(&format!(
            "left should be {expected:?}, and is {:?}",
            line.left
        ));
    }
    if line.quiet.chars().any(|code| read.contains(code)) {
        return says("a quiet subfield is read");
    }
    None
}

#[test]
fn the_register_says_what_the_reader_does() {
    let framework: Vec<_> = elzevir_data::marc21_framework()
        .filter(|def| def.tag >= "010")
        .collect();
    let threads = std::thread::available_parallelism().unwrap().get();
    let mut wrong: Vec<String> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|worker| {
                let mine = framework.iter().skip(worker).step_by(threads);
                scope.spawn(move || mine.filter_map(|def| disagreement(def)).collect::<Vec<_>>())
            })
            .collect();
        (workers.into_iter())
            .flat_map(|worker| worker.join().unwrap())
            .collect()
    });
    wrong.sort();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Two different fields of `tag` that the reader understands, when any text will not do.
fn two(name: &str) -> [Vec<(char, &'static str)>; 2] {
    match name {
        "020" => [vec![('a', "9788535914849")], vec![('a', "9788535902778")]],
        "022" => [vec![('a', "0378-5955")], vec![('a', "0317-8471")]],
        "024" => [
            vec![('a', "10.1000/182"), ('2', "doi")],
            vec![('a', "10.1000/183"), ('2', "doi")],
        ],
        "041" => [vec![('a', "por")], vec![('a', "eng")]],
        "043" => [vec![('a', "s-bl---")], vec![('a', "n-us---")]],
        "045" => [vec![('a', "x9x9")], vec![('a', "x8x8")]],
        "336" => [vec![('b', "txt")], vec![('b', "sti")]],
        "337" => [vec![('b', "n")], vec![('b', "c")]],
        "338" => [vec![('b', "nc")], vec![('b', "sd")]],
        "775" => [
            vec![('t', "Um"), ('w', "1")],
            vec![('t', "Dois"), ('w', "2")],
        ],
        "856" => [
            vec![('u', "http://example.org/1")],
            vec![('u', "http://example.org/2")],
        ],
        "952" => [
            vec![('a', "CENTRAL"), ('y', "LIVRO"), ('p', "1")],
            vec![('a', "CENTRAL"), ('y', "LIVRO"), ('p', "2")],
        ],
        _ => [vec![('a', "Um")], vec![('a', "Dois")]],
    }
}

#[test]
fn the_register_says_when_only_the_first_field_is_read() {
    let mut wrong = Vec::new();
    for def in elzevir_data::marc21_framework().filter(|def| def.tag >= "010") {
        let Some(line) = marc_coverage::of(def.tag.as_bytes().try_into().unwrap()) else {
            continue;
        };
        // Koha's framework gives the title, the main entry and `040` once to a record.
        if line.coverage != Coverage::Read || matches!(def.tag, "040" | "130" | "240" | "245") {
            continue;
        }
        let [one, other] = two(def.tag);
        for first in *b" 01234567" {
            for second in *b" 01234567" {
                let of = |subfields: &[_]| field(def.tag, [first, second], subfields);
                let alone = model(&[of(&one)]);
                if alone == model(&[]) {
                    continue;
                }
                let ignored = alone == model(&[of(&one), of(&other)]);
                let said = match line.occurrences {
                    Occurrences::All => false,
                    Occurrences::First => true,
                    Occurrences::FirstWithSecond(digit) => second == digit,
                    Occurrences::FirstWithoutFirst(digit) => first != digit,
                };
                if ignored != said {
                    wrong.push(format!(
                        "{} with indicators {:?}: the second is {}",
                        def.tag,
                        [first, second].map(char::from),
                        if ignored { "ignored" } else { "read" }
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn record(leader: [u8; 24], fields: Vec<Field>) -> Record {
    Record { leader, fields }
}

fn control(name: &str, value: &str) -> Field {
    Field::Control {
        tag: tag(name),
        value: value.as_bytes().to_vec(),
    }
}

const BOOK: [u8; 24] = *b"00000nam a2200000 a 4500";

/// What a record leaves in the source, as `700 $t`, `520+` (from the second on) or `502`.
fn left(record: &Record) -> Vec<String> {
    (left_in_source(record).fields.iter())
        .map(|left| {
            let tag = std::str::from_utf8(&left.tag).unwrap().to_owned();
            match left.part {
                LeftPart::Whole => tag,
                LeftPart::AfterFirst => format!("{tag}+"),
                LeftPart::Subfields => {
                    format!("{tag} ${}", left.codes.iter().collect::<String>())
                }
            }
        })
        .collect()
}

/// A book as Koha exports it, with its own control fields and the counters of the item.
fn ordinary_book() -> Vec<Field> {
    vec![
        control("001", "42"),
        control("003", "BR"),
        control("005", "20260102030405.0"),
        control("007", "ta"),
        control("008", "250321s1995    bl a          000 1 por d"),
        field("020", *b"  ", &[('a', "9788535914849"), ('q', "broch.")]),
        field("040", *b"  ", &[('a', "BR"), ('b', "por"), ('c', "BR")]),
        field("082", *b"04", &[('a', "869.3"), ('2', "23")]),
        field(
            "100",
            *b"1 ",
            &[('a', "Autoria Fictícia,"), ('d', "1950-"), ('9', "7")],
        ),
        field(
            "245",
            *b"10",
            &[
                ('a', "Título :"),
                ('b', "resto /"),
                ('c', "Autoria Fictícia."),
            ],
        ),
        field("250", *b"  ", &[('a', "2. ed.")]),
        field(
            "260",
            *b"  ",
            &[('a', "São Paulo :"), ('b', "Editora,"), ('c', "1995.")],
        ),
        field("300", *b"  ", &[('a', "200 p. ;"), ('c', "21 cm.")]),
        field(
            "336",
            *b"  ",
            &[('a', "texto"), ('b', "txt"), ('2', "rdacontent")],
        ),
        field(
            "337",
            *b"  ",
            &[('a', "sem mediação"), ('b', "n"), ('2', "rdamedia")],
        ),
        field(
            "338",
            *b"  ",
            &[('a', "volume"), ('b', "nc"), ('2', "rdacarrier")],
        ),
        field("490", *b"0 ", &[('a', "Coleção ;"), ('v', "v. 3")]),
        field("500", *b"  ", &[('a', "Inclui índice.")]),
        field("520", *b"  ", &[('a', "Resumo.")]),
        field(
            "650",
            *b"04",
            &[('a', "Romance"), ('x', "História"), ('9', "9")],
        ),
        field("700", *b"1 ", &[('a', "Outra Pessoa"), ('e', "trad.")]),
        field(
            "942",
            *b"  ",
            &[('2', "ddc"), ('c', "LIVRO"), ('n', "0"), ('k', "869")],
        ),
        field(
            "952",
            *b"  ",
            &[
                ('0', "0"),
                ('2', "ddc"),
                ('6', "869_3"),
                ('7', "0"),
                ('9', "15"),
                ('a', "CENTRAL"),
                ('b', "CENTRAL"),
                ('d', "2026-01-02"),
                ('g', "45.90"),
                ('l', "3"),
                ('o', "869.3 A"),
                ('p', "0001"),
                ('r', "2026-02-02"),
                ('s', "2026-02-01"),
                ('v', "50,00"),
                ('w', "2026-01-02"),
                ('y', "LIVRO"),
            ],
        ),
        field("999", *b"  ", &[('c', "42"), ('d', "42")]),
    ]
}

#[test]
fn an_ordinary_book_leaves_nothing_in_the_source() {
    let book = record(BOOK, ordinary_book());
    assert_eq!(left(&book), Vec::<String>::new());
    assert!(left_in_source(&book).prices.is_empty());
}

/// A kind of material: its name, leader and fields, and the tags that stay in the source.
type Kind = (&'static str, [u8; 24], Vec<Field>, &'static [&'static str]);

#[test]
fn each_kind_of_material_gives_its_exact_list() {
    let title = || field("245", *b"10", &[('a', "Título")]);
    let text = |tag: &str| field(tag, *b"  ", &[('a', "Texto")]);
    let coded = |codes: &str| control("008", &format!("250321s1995    bl {codes:<17}por d"));
    let kinds: [Kind; 8] = [
        ("thesis", BOOK, vec![title(), text("502")], &["502"]),
        (
            "music on disc",
            *b"00000njm a2200000 a 4500",
            vec![
                control("007", "sd fsngnnmmned"),
                field("024", *b"1 ", &[('a', "7891430012345")]),
                text("028"),
                field(
                    "245",
                    *b"10",
                    &[('a', "Título"), ('h', "[gravação de som]")],
                ),
                text("306"),
                text("511"),
                field(
                    "700",
                    *b"12",
                    &[('a', "Alguém"), ('t', "Canção"), ('n', "n. 2")],
                ),
            ],
            &["007", "024", "028", "245 $h", "306", "511", "700 $nt"],
        ),
        (
            "score",
            *b"00000ncm a2200000 a 4500",
            vec![coded("sya"), title(), text("254"), text("382"), text("384")],
            &["008", "254", "382", "384"],
        ),
        (
            "map",
            *b"00000nem a2200000 a 4500",
            vec![title(), text("034"), text("255")],
            &["034", "255"],
        ),
        (
            "film",
            *b"00000ngm a2200000 a 4500",
            vec![title(), text("257"), text("508"), text("538"), text("586")],
            &["257", "508", "538", "586"],
        ),
        (
            "journal",
            *b"00000nas a2200000 a 4500",
            vec![coded("mr"), title(), text("853"), text("866"), text("310")],
            &["008", "853", "866"],
        ),
        (
            "electronic resource",
            BOOK,
            vec![
                title(),
                field(
                    "856",
                    *b"40",
                    &[('u', "http://example.org/1"), ('y', "Texto completo")],
                ),
            ],
            &["856 $y"],
        ),
        (
            "what comes more than once",
            BOOK,
            vec![
                title(),
                text("490"),
                text("490"),
                text("520"),
                field("520", *b"4 ", &[('a', "Aviso de conteúdo")]),
                text("520"),
                field("264", *b" 1", &[('a', "São Paulo")]),
                field("264", *b" 3", &[('a', "Campinas")]),
                field("264", *b" 1", &[('a', "Rio de Janeiro")]),
            ],
            &["490+", "520+", "264+"],
        ),
    ];
    for (kind, leader, fields, expected) in kinds {
        assert_eq!(left(&record(leader, fields)), expected, "{kind}");
    }
}

#[test]
fn local_fields_and_those_of_old_versions_have_no_official_name() {
    let fields = vec![
        field("245", *b"10", &[('a', "Título")]),
        field("901", *b"  ", &[('a', "Da biblioteca")]),
        field("305", *b"  ", &[('a', "Antigo")]),
    ];
    let left = left_in_source(&record(BOOK, fields));
    let seen: Vec<_> = left
        .fields
        .iter()
        .map(|left| (left.tag, left.coverage))
        .collect();
    assert_eq!(seen, [(*b"901", None), (*b"305", None)]);
}

/// The counts of the review: each record once, and the place of each price not read.
#[test]
fn the_review_counts_records_and_names_the_prices_by_place() {
    let item = |barcode, price| {
        field(
            "952",
            *b"  ",
            &[
                ('a', "CENTRAL"),
                ('y', "LIVRO"),
                ('p', barcode),
                ('g', price),
            ],
        )
    };
    let mut file = Vec::new();
    for (at, extra) in [
        vec![
            item("1", "R$ 45,90"),
            item("2", "45,90"),
            item("3", "1.234,56"),
        ],
        vec![
            field("502", *b"  ", &[('a', "Tese A")]),
            field("502", *b"  ", &[('a', "Tese B")]),
        ],
        vec![
            field("502", *b"  ", &[('a', "Tese C")]),
            item("4", "doação"),
        ],
    ]
    .into_iter()
    .enumerate()
    {
        let title = format!("Título {at}");
        let mut fields = vec![field("245", *b"10", &[('a', &title)])];
        fields.extend(extra);
        record(BOOK, fields).write_iso2709(&mut file).unwrap();
    }
    let report = preview(file.as_slice(), None, &ImportOptions::default()).unwrap();
    let lines: Vec<_> = (report.left.lines().into_iter())
        .map(|line| (line.tag, line.records))
        .collect();
    assert_eq!(lines, [("502".to_owned(), 2)]);
    assert_eq!(report.left.prices(), 3);
    let places: Vec<_> = (report.left.named_prices().iter())
        .map(|price| (price.record, price.item))
        .collect();
    assert_eq!(places, [(0, 0), (0, 2), (2, 0)]);
    assert_eq!((report.left.measured(), report.left.unmeasured()), (3, 0));
}
