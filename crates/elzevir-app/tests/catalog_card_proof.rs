// SPDX-License-Identifier: GPL-3.0-or-later
//! The proof of task 9.7 (docs/specs/catalog/catalog-card.md, section 3): Elzevir's catalog
//! cards of four books against the cards librarians prepared for them.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::path::Path;

use elzevir_app::citation::{CatalogCard, catalog_card};
use elzevir_marc::{MarcTextReader, MrkLimits, Record};

/// A card as paragraphs, in the order the card prints them.
#[derive(Debug, Default, PartialEq, Eq)]
struct Card {
    margin: String,
    heading: String,
    body: String,
    paragraphs: Vec<String>,
    tracings: String,
    classification: Vec<String>,
}

fn data(name: &str) -> Vec<u8> {
    std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data")
            .join(name),
    )
    .unwrap()
}

/// The librarians' cards, with their titles, each documented difference made.
fn librarians() -> Vec<(String, Card)> {
    let text = String::from_utf8(data("catalog-card-proof.txt")).unwrap();
    let mut cards: Vec<(String, Card)> = Vec::new();
    for line in text.lines() {
        if let Some(title) = line.strip_prefix("# ")
            && title.starts_with(|c: char| c.is_ascii_digit())
        {
            cards.push((title.to_owned(), Card::default()));
            continue;
        }
        let Some((label, value)) = line.split_once(": ") else {
            continue;
        };
        let Some((_, card)) = cards.last_mut() else {
            continue;
        };
        let value = value.to_owned();
        match label {
            "margin" => card.margin = value,
            "heading" => card.heading = value,
            "body" => card.body = value,
            "paragraph" => card.paragraphs.push(value),
            "tracings" => card.tracings = value,
            "classification" => card.classification.push(value),
            "difference" => {
                let (librarian, elzevir) = value.split_once(" => ").unwrap();
                card.body = card.body.replace(librarian, elzevir);
                card.tracings = card.tracings.replace(librarian, elzevir);
                for paragraph in &mut card.paragraphs {
                    *paragraph = paragraph.replace(librarian, elzevir);
                }
            }
            _ => panic!("unknown label {label}"),
        }
    }
    cards
}

fn records() -> Vec<Record> {
    MarcTextReader::new(
        data("catalog-card-proof.mrk").as_slice(),
        MrkLimits::default(),
    )
    .collect::<Result<_, _>>()
    .unwrap()
}

fn elzevir(card: &CatalogCard) -> Card {
    Card {
        margin: card.call_number.join(" "),
        heading: card.heading.clone().unwrap_or_default(),
        body: card.body.clone(),
        paragraphs: card.paragraphs.clone(),
        tracings: card.tracings.clone(),
        classification: card.classification.clone(),
    }
}

/// What the comparison leaves aside: each librarian writes these their own way, and each
/// rule is listed in the spec (section 3).
fn comparable(card: &Card) -> Card {
    Card {
        margin: card.margin.clone(),
        heading: card.heading.clone(),
        body: dashes(&card.body),
        paragraphs: card
            .paragraphs
            .iter()
            .map(|paragraph| dashes(paragraph).replace("ISBN: ", "ISBN "))
            .collect(),
        tracings: dashes(&card.tracings),
        classification: card.classification.iter().map(|line| class(line)).collect(),
    }
}

/// A hyphen or an em dash between spaces, as the en dash Elzevir writes.
fn dashes(text: &str) -> String {
    text.replace(" - ", " – ").replace(" — ", " – ")
}

/// `CDD`, its edition and its number, written `CDD 22. ed. – 362.10981` or `CDD 869.909`
/// whatever separators the card uses (`CDD - 23.ed. – 371.35`, `CDD: 791.43`).
fn class(line: &str) -> String {
    let (name, rest) = line.split_at(3);
    let rest = rest.trim_start_matches([' ', '-', '–', '—', ':']);
    let edition = rest
        .split_once(".ed.")
        .or_else(|| rest.split_once(". ed."))
        .filter(|(edition, _)| edition.chars().all(|c| c.is_ascii_digit()));
    match edition {
        Some((edition, number)) => {
            let number = number.trim_start_matches([' ', '-', '–', '—', ':']);
            format!("{name} {edition}. ed. – {number}")
        }
        None => format!("{name} {rest}"),
    }
}

#[test]
fn elzevir_s_cards_are_the_librarians_cards() {
    let librarians = librarians();
    let records = records();
    assert_eq!(librarians.len(), 4);
    assert_eq!(records.len(), librarians.len());
    for ((title, librarian), record) in librarians.iter().zip(&records) {
        assert_eq!(
            comparable(&elzevir(&catalog_card(record))),
            comparable(librarian),
            "{title}"
        );
    }
}
