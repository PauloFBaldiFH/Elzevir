// SPDX-License-Identifier: GPL-3.0-or-later
//! The catalog card printed on the back of the title page (docs/specs/catalog/catalog-card.md,
//! items 15 and 16), from the MARC21 record the export writes: AACR2 with the ISBD
//! punctuation the record holds.

use elzevir_domain::labels::split_dewey_call_number;
use elzevir_marc::{Field, Record};
use serde::Serialize;

use super::{DataField, fields, fields_of, first_field, text};

/// One catalog card.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CatalogCard {
    /// The call number without its class, one part per line, for the left margin.
    pub call_number: Vec<String>,
    /// The main entry; none for a title main entry (item 16).
    pub heading: Option<String>,
    /// Title, statement of responsibility, edition and publication.
    pub body: String,
    /// The physical description and series, the notes and the standard numbers, one
    /// paragraph each.
    pub paragraphs: Vec<String>,
    /// The subjects and added entries, numbered.
    pub tracings: String,
    /// `CDD` and `CDU` with their numbers.
    pub classification: Vec<String>,
    /// The line under the card naming the librarian who made it, in the reader's language
    /// (item 19); none when the library names nobody.
    pub prepared_by: Option<String>,
}

impl CatalogCard {
    /// The card as lines of text, for copying (item 17).
    #[must_use]
    pub fn text(&self) -> String {
        let mut lines = Vec::new();
        let margin = self.call_number.join(" ");
        match &self.heading {
            Some(heading) => {
                lines.push(format!("{margin}\t{heading}").trim_start().to_owned());
                lines.push(format!("\t\t{}", self.body));
            }
            None => lines.push(format!("{margin}\t{}", self.body).trim_start().to_owned()),
        }
        for paragraph in &self.paragraphs {
            lines.push(format!("\t\t{paragraph}"));
        }
        if !self.tracings.is_empty() {
            lines.push(String::new());
            lines.push(format!("\t\t{}", self.tracings));
        }
        if !self.classification.is_empty() {
            lines.push(String::new());
            lines.push(format!("\t\t\t\t{}", self.classification.join("   ")));
        }
        if let Some(prepared_by) = &self.prepared_by {
            lines.push(String::new());
            lines.push(prepared_by.clone());
        }
        lines.join("\n")
    }
}

/// The separator of the ISBD areas.
const AREA: &str = " – ";

/// The catalog card of `record`.
#[must_use]
pub fn catalog_card(record: &Record) -> CatalogCard {
    let mut paragraphs = Vec::new();
    paragraphs.extend(physical(record));
    paragraphs.extend(notes(record));
    paragraphs.extend(standard_numbers(record));
    let heading = heading(record);
    let tracings = tracings(record);
    CatalogCard {
        call_number: call_number(record),
        heading,
        body: areas(&[
            subfields(record, *b"245", |code| code.is_ascii_lowercase()),
            subfields(record, *b"250", |code| matches!(code, b'a' | b'b')),
            publication(record),
        ]),
        paragraphs,
        tracings,
        classification: classification(record),
        prepared_by: None,
    }
}

/// The call number of the first Item that has one, without its class.
fn call_number(record: &Record) -> Vec<String> {
    let Some(call_number) = fields(record, *b"952")
        .filter_map(|field| field.first(b'o'))
        .map(|text| text.trim().to_owned())
        .find(|text| !text.is_empty())
    else {
        return Vec::new();
    };
    let mut lines = split_dewey_call_number(&call_number);
    if let Some(class) = lines.iter().position(|line| is_class(line)) {
        lines.remove(class);
    }
    lines
}

/// Whether `line` is a class number: digits, maybe with a point and more digits.
fn is_class(line: &str) -> bool {
    line.starts_with(|c: char| c.is_ascii_digit())
        && line.chars().all(|c| c.is_ascii_digit() || c == '.')
}

/// The main entry, without relators and links.
fn heading(record: &Record) -> Option<String> {
    let (tag, field) = fields_of(record, &[b"100", b"110", b"111", b"130"]).next()?;
    let relators: &[u8] = if tag.as_bytes() == b"111" {
        b"j4"
    } else {
        b"e4"
    };
    let heading = joined(field, |code| {
        code.is_ascii_lowercase() && !relators.contains(&code)
    });
    (!heading.is_empty()).then_some(heading)
}

/// The publication area: `264` of publication, else `260`.
fn publication(record: &Record) -> String {
    fields(record, *b"264")
        .find(|field| field.indicators[1] == b'1')
        .or_else(|| first_field(record, *b"260"))
        .map(|field| joined(field, |code| matches!(code, b'a' | b'b' | b'c')))
        .unwrap_or_default()
}

/// The physical description with the series in parentheses.
fn physical(record: &Record) -> Option<String> {
    let extent = subfields(record, *b"300", |code| code.is_ascii_lowercase());
    let series = [*b"490", *b"440", *b"830"]
        .into_iter()
        .find_map(|tag| first_field(record, tag))
        .map(|field| {
            joined(field, |code| matches!(code, b'a' | b'n' | b'p' | b'v'))
                .trim_end_matches(|c: char| c.is_whitespace() || ".;,-".contains(c))
                .trim_end_matches(')')
                .to_owned()
        })
        .filter(|series| !series.is_empty())
        .map(|series| format!("({series})"))
        .unwrap_or_default();
    let paragraph = areas(&[extent, series]);
    (!paragraph.is_empty()).then_some(paragraph)
}

/// The notes, but the summary and local ones.
fn notes(record: &Record) -> Vec<String> {
    record
        .fields
        .iter()
        .filter_map(|field| match field {
            Field::Data {
                tag,
                indicators,
                subfields,
            } => {
                let tag = tag.as_bytes();
                let note = tag[0] == b'5' && tag != b"520" && tag[1] != b'9';
                note.then(|| {
                    joined(
                        DataField {
                            indicators: *indicators,
                            subfields,
                        },
                        |code| code.is_ascii_lowercase(),
                    )
                })
            }
            Field::Control { .. } => None,
        })
        .filter(|note| !note.is_empty())
        .collect()
}

/// `ISBN` and `ISSN` paragraphs.
fn standard_numbers(record: &Record) -> Vec<String> {
    let books = fields(record, *b"020").filter_map(|field| {
        let number = field.first(b'a')?.trim().to_owned();
        let qualifier = field
            .first(b'q')
            .map(|q| format!(" ({})", q.trim().trim_matches(['(', ')'])))
            .unwrap_or_default();
        Some(format!("ISBN {number}{qualifier}"))
    });
    let serials = fields(record, *b"022")
        .filter_map(|field| field.first(b'a'))
        .map(|number| format!("ISSN {}", number.trim()));
    books.chain(serials).collect()
}

/// The subjects in Arabic numerals, then the added entries in Roman numerals.
fn tracings(record: &Record) -> String {
    let subjects: Vec<String> = record
        .fields
        .iter()
        .filter_map(|field| match field {
            Field::Data {
                tag,
                indicators,
                subfields,
            } if tag.as_bytes()[0] == b'6' && tag.as_bytes()[1] != b'9' => {
                Some(subject(DataField {
                    indicators: *indicators,
                    subfields,
                }))
            }
            _ => None,
        })
        .filter(|subject| !subject.is_empty())
        .collect();
    let mut added: Vec<String> = fields_of(record, &[b"700", b"710", b"711", b"730"])
        .map(|(tag, field)| {
            let relators: &[u8] = if tag.as_bytes() == b"711" {
                b"j4"
            } else {
                b"e4"
            };
            joined(field, |code| {
                code.is_ascii_lowercase() && !relators.contains(&code)
            })
        })
        .filter(|name| !name.is_empty())
        .collect();
    // The record says whether the title is traced; Brazilian cards trace it under a title
    // main entry too (the proof's card 2), so the indicator decides alone.
    let traced_title =
        first_field(record, *b"245").is_some_and(|field| field.indicators[0] == b'1');
    if traced_title {
        added.push("Título".to_owned());
    }
    let series = fields_of(record, &[b"440", b"800", b"810", b"811", b"830"]).count();
    added.extend(std::iter::repeat_n("Série".to_owned(), series));
    let numbered = subjects
        .iter()
        .enumerate()
        .map(|(index, subject)| format!("{}. {}", index + 1, ended(subject)))
        .chain(
            added
                .iter()
                .enumerate()
                .map(|(index, entry)| format!("{}. {}", roman(index + 1), ended(entry))),
        );
    numbered.collect::<Vec<_>>().join(" ")
}

/// A subject: its main part, then its subdivisions, joined by ` – `.
fn subject(field: DataField<'_>) -> String {
    let main = joined(field, |code| {
        code.is_ascii_lowercase() && !matches!(code, b'v' | b'x' | b'y' | b'z' | b'e')
    });
    let parts = std::iter::once(main)
        .chain(
            field
                .subfields
                .iter()
                .filter(|subfield| matches!(subfield.code, b'v' | b'x' | b'y' | b'z'))
                .map(|subfield| text(&subfield.value)),
        )
        .map(|part| bare(&part))
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>();
    parts.join(AREA)
}

/// `CDD` and `CDU` with their numbers, the CDD's edition before its number when the
/// record gives it (`CDD 22. ed. – 362.10981`).
fn classification(record: &Record) -> Vec<String> {
    [(*b"082", "CDD"), (*b"080", "CDU")]
        .into_iter()
        .filter_map(|(tag, name)| {
            let field = first_field(record, tag)?;
            let number: String = field
                .first(b'a')?
                .trim()
                .chars()
                .filter(|c| *c != '/' && *c != '\'')
                .collect();
            if number.is_empty() {
                return None;
            }
            // `$2` of `082` is the edition, as `22` or `23/por`.
            let edition: String = (tag == *b"082")
                .then(|| field.first(b'2'))
                .flatten()
                .map(|edition| {
                    edition
                        .trim()
                        .chars()
                        .take_while(char::is_ascii_digit)
                        .collect()
                })
                .unwrap_or_default();
            Some(if edition.is_empty() {
                format!("{name} {number}")
            } else {
                format!("{name} {edition}. ed. – {number}")
            })
        })
        .collect()
}

/// The subfields of the first `tag` whose codes `wanted` takes, as recorded.
fn subfields(record: &Record, tag: [u8; 3], wanted: impl Fn(u8) -> bool) -> String {
    first_field(record, tag)
        .map(|field| joined(field, wanted))
        .unwrap_or_default()
}

/// The subfields of `field` whose codes `wanted` takes, joined by a space.
fn joined(field: DataField<'_>, wanted: impl Fn(u8) -> bool) -> String {
    field
        .subfields
        .iter()
        .filter(|subfield| wanted(subfield.code))
        .map(|subfield| text(&subfield.value).trim().to_owned())
        .filter(|value| !value.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// ISBD areas joined by `. – `: an area that ends with a full stop gets only ` – `. A
/// dash some records keep at an area's end is dropped.
fn areas(parts: &[String]) -> String {
    let mut joined = String::new();
    for part in parts {
        let part = without_dangling_dash(part);
        if part.is_empty() {
            continue;
        }
        if !joined.is_empty() {
            if !joined.ends_with('.') {
                joined.push('.');
            }
            joined.push_str(AREA);
        }
        joined.push_str(part);
    }
    // A series in parentheses closes the paragraph without a full stop.
    if joined.ends_with(')') {
        joined
    } else {
        ended(&joined)
    }
}

/// `text` without the ` -` some records leave at an area's end; an open date (`1997-`)
/// keeps its hyphen.
fn without_dangling_dash(text: &str) -> &str {
    let mut text = text.trim();
    while let Some(before) = text.strip_suffix(" -").or_else(|| text.strip_suffix(" –")) {
        text = before.trim_end();
    }
    text
}

/// `text` without trailing punctuation.
fn bare(text: &str) -> String {
    text.trim()
        .trim_end_matches(|c: char| c.is_whitespace() || ".,;:/".contains(c))
        .to_owned()
}

/// `text` ending with a full stop (or the hyphen of an open date, as `1959-`), a comma
/// or colon left at its end dropped.
fn ended(text: &str) -> String {
    let text = text
        .trim()
        .trim_end_matches(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | ':'));
    if text.is_empty() || text.ends_with(['.', '-', '?', '!']) {
        text.to_owned()
    } else {
        format!("{text}.")
    }
}

/// `number` in Roman numerals.
fn roman(mut number: usize) -> String {
    const NUMERALS: [(usize, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut roman = String::new();
    for (value, numeral) in NUMERALS {
        while number >= value {
            roman.push_str(numeral);
            number -= value;
        }
    }
    roman
}
