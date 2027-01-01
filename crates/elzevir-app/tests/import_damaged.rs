// SPDX-License-Identifier: GPL-3.0-or-later
//! Files with one damaged record of ten, and files in each character set, through the review
//! of a prepared import (docs/specs/catalog/import.md, items 2a to 2e).
#![expect(
    clippy::unwrap_used,
    reason = "the files of the test are built to be read"
)]

use std::fmt::Write as _;

use elzevir_app::import::edits::{Recipe, RenderReport, render};
use elzevir_app::import::preview::{
    Defect, IssueKind, MAX_IMPORT_FILE_BYTES, PreviewIssue, PreviewReport, preview,
};
use elzevir_app::import::{ImportOptions, accents::FileCharset};

const TITLE: &str = "Educação ambiental na praça de São João";

/// An ISO 2709 record with leader position 9 as given; its bytes are not checked.
fn iso(number: u32, coding: u8, title: &[u8]) -> Vec<u8> {
    let fields = [
        ("001", format!("ISO{number:04}").into_bytes()),
        ("003", b"XX-XxFIC".to_vec()),
        ("245", [b"10\x1fa", title].concat()),
    ];
    let (mut directory, mut body) = (String::new(), Vec::new());
    for (tag, value) in fields {
        write!(directory, "{tag}{:04}{:05}", value.len() + 1, body.len()).unwrap();
        body.extend(value);
        body.push(0x1e);
    }
    let base = 24 + directory.len() + 1;
    let length = base + body.len() + 1;
    let coding = char::from(coding);
    [
        format!("{length:05}nam {coding}22{base:05}   4500{directory}\x1e").into_bytes(),
        body,
        b"\x1d".to_vec(),
    ]
    .concat()
}

fn ten() -> Vec<Vec<u8>> {
    (1..=10)
        .map(|number| iso(number, b'a', format!("{TITLE} {number}").as_bytes()))
        .collect()
}

fn xml(number: u32, leader: &str, indicators: &str, title: &str) -> String {
    format!(
        "<record>{leader}<controlfield tag=\"001\">XML{number:04}</controlfield>\
         <datafield tag=\"245\"{indicators}><subfield code=\"a\">{title}</subfield></datafield></record>\n"
    )
}

/// Ten MARCXML records, the fifth as given.
fn xml_file(fifth: &str) -> String {
    let leader = "<leader>00000nam a2200000 a 4500</leader>";
    let records: String = (1..=10)
        .map(|number| match number {
            5 => fifth.to_owned(),
            _ => xml(number, leader, " ind1=\"1\" ind2=\"0\"", TITLE),
        })
        .collect();
    format!("<collection xmlns=\"http://www.loc.gov/MARC21/slim\">\n{records}</collection>")
}

/// Ten records of mnemonic text, the fifth as given.
fn text_file(fifth: &str) -> String {
    (1..=10)
        .map(|number| match number {
            5 => fifth.to_owned(),
            _ => format!("=LDR  00000nam a2200000 a 4500\n=245  10$a{TITLE} {number}\n"),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn review(file: &[u8], recipe: &Recipe) -> (RenderReport, PreviewReport) {
    let mut kept = Vec::new();
    let rendered = render(file, &mut kept, recipe, MAX_IMPORT_FILE_BYTES).unwrap();
    let mut report = preview(kept.as_slice(), None, &ImportOptions::default()).unwrap();
    rendered.review(&mut report, recipe);
    (rendered, report)
}

/// The one-based record of an issue that it cannot be read, and why.
fn unreadable(issue: &PreviewIssue) -> Option<(u64, Defect)> {
    match issue.kind {
        IssueKind::Unreadable(defect) => Some((issue.index + 1, defect)),
        _ => None,
    }
}

fn leave_out() -> Recipe {
    Recipe {
        leave_out_unreadable: true,
        ..Recipe::default()
    }
}

#[test]
fn one_damaged_record_is_named_and_the_others_enter_without_it() {
    let good = ten();
    let with = |change: &dyn Fn(&mut Vec<Vec<u8>>)| {
        let mut records = good.clone();
        change(&mut records);
        records.concat()
    };
    let leader = "<leader>00000nam a2200000 a 4500</leader>";
    let pair = " ind1=\"1\" ind2=\"0\"";
    // The file, the damaged record, what is wrong with it, and how many others are read.
    let cases: Vec<(&str, Vec<u8>, u64, Defect, u64)> = vec![
        (
            "the last one cut",
            with(&|records| records.last_mut().unwrap().truncate(60)),
            10,
            Defect::Cut,
            9,
        ),
        (
            "a length too long",
            with(&|records| {
                let length = records[4].len() + 7;
                records[4].splice(..5, format!("{length:05}").into_bytes());
            }),
            5,
            Defect::Length,
            9,
        ),
        (
            "a length too short",
            with(&|records| {
                let length = records[4].len() - 7;
                records[4].splice(..5, format!("{length:05}").into_bytes());
            }),
            5,
            Defect::Length,
            9,
        ),
        (
            "no end of record: the sixth goes with it",
            with(&|records| {
                records[4].pop();
            }),
            5,
            Defect::Length,
            8,
        ),
        (
            "MARCXML with a bare &",
            xml_file(&xml(5, leader, pair, "Livro & praça")).into_bytes(),
            5,
            Defect::Structure,
            9,
        ),
        (
            "MARCXML without the leader",
            xml_file(&xml(5, "", pair, TITLE)).into_bytes(),
            5,
            Defect::Structure,
            9,
        ),
        (
            "MARCXML without indicators",
            xml_file(&xml(5, leader, "", TITLE)).into_bytes(),
            5,
            Defect::Structure,
            9,
        ),
        (
            "text without the leader",
            text_file("=245  10$aSem líder\n").into_bytes(),
            5,
            Defect::Structure,
            9,
        ),
        (
            "text with an unknown code",
            text_file("=LDR  00000nam a2200000 a 4500\n=245  10$aLivro {inexistente}\n")
                .into_bytes(),
            5,
            Defect::Structure,
            9,
        ),
    ];
    for (name, file, damaged, defect, others) in cases {
        let (_, report) = review(&file, &Recipe::default());
        let found: Vec<_> = report.issues.iter().filter_map(unreadable).collect();
        assert_eq!(found, [(damaged, defect)], "{name}");

        let (rendered, report) = review(&file, &leave_out());
        assert_eq!(report.issues.len(), 0, "{name}");
        assert_eq!(report.prepared, others, "{name}");
        assert_eq!(rendered.unreadable.len(), 1, "{name}");
    }
}

#[test]
fn separators_between_records_are_not_records() {
    let good = ten();
    for separator in ["\n", "\r\n", "\x1a", "\0\0", " "] {
        let file = good.join(separator.as_bytes());
        let (rendered, report) = review(&file, &Recipe::default());
        assert_eq!(report.issues.len(), 0, "{separator:?}");
        assert_eq!((rendered.read, report.prepared), (10, 10), "{separator:?}");
    }
}

#[test]
fn leaving_out_every_record_keeps_the_problem_on_the_screen() {
    let mut only = ten().swap_remove(0);
    only.truncate(60);
    let (_, report) = review(&only, &leave_out());
    assert_eq!(report.issues.len(), 1);
}

/// `text` as MARC-8 writes it: each accent before its letter.
fn marc8(text: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    for letter in text.chars() {
        match letter {
            'ç' => bytes.extend(b"\xf0c"),
            'ã' => bytes.extend(b"\xe4a"),
            'á' => bytes.extend(b"\xe2a"),
            'é' => bytes.extend(b"\xe2e"),
            letter => bytes.push(u8::try_from(letter).unwrap()),
        }
    }
    bytes
}

fn latin1(text: &str) -> Vec<u8> {
    text.chars()
        .map(|letter| u8::try_from(letter).unwrap())
        .collect()
}

fn titles(file: &[u8], recipe: &Recipe) -> (Vec<String>, RenderReport) {
    let (rendered, report) = review(file, recipe);
    let titles = report.samples.iter().map(|sample| sample.work.clone());
    (titles.collect(), rendered)
}

#[test]
fn the_six_combinations_of_text_and_leader_end_in_the_same_title() {
    let encodings: [(&str, Vec<u8>); 3] = [
        ("UTF-8", TITLE.as_bytes().to_vec()),
        ("MARC-8", marc8(TITLE)),
        ("Latin-1", latin1(TITLE)),
    ];
    for (name, title) in encodings {
        for coding in *b"a " {
            let file = iso(1, coding, &title);
            let (found, rendered) = titles(&file, &Recipe::default());
            let accents = &rendered.accents;
            if name == "Latin-1" {
                // Every accent of this title has a letter after it, so MARC-8 reads it too,
                // with letters Portuguese does not have: the review says so and the choice
                // mends it.
                assert_eq!((accents.marc8, accents.unusual), (1, 1), "leader {coding}");
                let (_, word) = accents.sample.as_ref().unwrap();
                assert_ne!(word, "Educação");
                let chosen = Recipe {
                    charset: Some(FileCharset::Latin1),
                    ..Recipe::default()
                };
                assert_eq!(titles(&file, &chosen).0, [TITLE], "leader {coding}");
                continue;
            }
            assert_eq!(found, [TITLE], "{name}, leader {coding}");
            let counted = (accents.utf8, accents.marc8, accents.latin1);
            let expected = if name == "UTF-8" {
                (1, 0, 0)
            } else {
                (0, 1, 0)
            };
            assert_eq!(counted, expected, "{name}, leader {coding}");
            assert_eq!(accents.sample, None, "{name}, leader {coding}");
        }
    }
}

#[test]
fn a_last_letter_with_an_accent_is_enough_to_tell_latin_1() {
    for word in ["Paraná", "Café", "Manhã", "Ceará"] {
        let (found, _) = titles(&iso(1, b' ', &latin1(word)), &Recipe::default());
        assert_eq!(found, [word]);
        let (found, _) = titles(&iso(1, b' ', &marc8(word)), &Recipe::default());
        assert_eq!(found, [word]);
    }
}

#[test]
fn the_character_set_chosen_for_the_file_is_the_one_used() {
    // In Latin-1, but every accent is before a letter it could belong to in MARC-8.
    let file = iso(1, b' ', &latin1("Ação"));
    let chosen = |charset| Recipe {
        charset: Some(charset),
        ..Recipe::default()
    };
    assert_eq!(titles(&file, &chosen(FileCharset::Latin1)).0, ["Ação"]);

    let (read, rendered) = titles(&file, &chosen(FileCharset::Marc8));
    assert_ne!(read, ["Ação"]);
    let (record, word) = rendered.accents.sample.unwrap();
    assert_eq!(record, 1);
    assert!(!word.is_empty());

    // Chosen as UTF-8, it is not: the record is damaged, not changed in silence.
    let (_, report) = review(&file, &chosen(FileCharset::Utf8));
    assert_eq!(
        report.issues.first().and_then(unreadable),
        Some((1, Defect::Charset))
    );
}
