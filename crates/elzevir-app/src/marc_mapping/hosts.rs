// SPDX-License-Identifier: GPL-3.0-or-later
//! Host item entries (`773`) and constituent unit entries (`774`) as relations of the
//! Instance (docs/specs/catalog/parts-and-host.md, items 2, 9, 10 and 12).
//!
//! Each `773` becomes a `bf:relation` of the Instance: a `bf:Relation` with the
//! `bf:relationship` `partof`, the host as a `bf:Instance` described in place, and the place
//! in the host (`$g`) as `bf:part`. A `774` is the same with the relationship `part`
//! ("contains") and the part described in place. The indicators, `$7`, `$6` and `$8` are
//! MARC coding and stay in the original record.

use elzevir_domain::statement::{Resource, Statement, Value};
use elzevir_marc::Subfield;

use super::titles::Owner;
use super::{DataField, Marc, text};
use crate::hosts::{ControlNumber, HAS_PART, PART_OF, RELATIONSHIP_SCHEME};

/// The fields this module reads, in tag order.
pub(super) const TAGS: [&[u8; 3]; 2] = [b"773", b"774"];

/// The host entries and named parts of the Instance, in record order.
pub(super) fn of_instance(marc: &Marc<'_>) -> Vec<Statement> {
    marc.data_in(&TAGS)
        .filter_map(|(tag, field)| of_field(*tag, field))
        .map(|(_, statement)| statement)
        .collect()
}

/// The relations of one of the two fields alone, in record order.
pub(super) fn of_tag(marc: &Marc<'_>, tag: [u8; 3]) -> Vec<Statement> {
    marc.data_in(&TAGS)
        .filter(|(field_tag, _)| **field_tag == tag)
        .filter_map(|(field_tag, field)| of_field(*field_tag, field))
        .map(|(_, statement)| statement)
        .collect()
}

/// The relation one `773` or `774` gives; `None` when it neither names nor identifies
/// the other Instance.
pub(super) fn of_field(tag: [u8; 3], field: DataField<'_>) -> Option<(Owner, Statement)> {
    let relationship = match &tag {
        b"773" => PART_OF,
        b"774" => HAS_PART,
        _ => return None,
    };
    let host = described(field);
    let identifies = host
        .iter()
        .any(|s| matches!(s.property.as_str(), "title" | "identifiedBy"));
    if !identifies {
        return None;
    }
    let mut statements = vec![
        Statement {
            property: "relationship".to_owned(),
            value: Value::Concept {
                scheme: RELATIONSHIP_SCHEME.to_owned(),
                code: relationship.to_owned(),
            },
        },
        resource("associatedResource", "Instance", None, host),
    ];
    let places: Vec<String> = field.values(b'g').filter_map(text::trimmed).collect();
    let places = if places.is_empty() {
        field.values(b'q').filter_map(text::trimmed).collect()
    } else {
        places
    };
    statements.extend(places.into_iter().map(|place| literal("part", place)));
    statements.extend(
        field
            .values(b'i')
            .filter_map(text::clean)
            .map(|text| resource("note", "Note", Some(text), Vec::new())),
    );
    Some((
        Owner::Instance,
        resource("relation", "Relation", None, statements),
    ))
}

/// The entry of a `773` written for `host` with `place` as `$g` (item 16).
pub(super) fn linked_entry(host: &Marc<'_>, place: Option<&str>) -> Option<Statement> {
    let mut subfields = host_subfields(host);
    if let Some(place) = place {
        subfields.push(subfield(b'g', place.to_owned()));
    }
    of_field(
        *b"773",
        DataField {
            indicators: *b"0 ",
            subfields: &subfields,
        },
    )
    .map(|(_, statement)| statement)
}

/// The subfields of the `773` that Koha writes for `host` (MARC21), but `$7`, which is MARC
/// coding (item 10), and with `$w` whenever the host has a control number, which Koha adds
/// only with `UseControlNumber`: the link needs it.
///
/// Koha: `Koha::Biblio::generate_marc_host_field`.
fn host_subfields(host: &Marc<'_>) -> Vec<Subfield> {
    let mut out = Vec::new();
    let main_entry = host
        .first(b"100")
        .map(|field| (field, b"94e"))
        .or_else(|| host.first(b"110").map(|field| (field, b"94e")))
        .or_else(|| host.first(b"111").map(|field| (field, b"94j")));
    if let Some((field, dropped)) = main_entry {
        let mut name = as_string(field, |code| !dropped.contains(&code));
        if !ends_in_abbreviation(&name) {
            strip_final_period(&mut name);
        }
        push(&mut out, b'a', name);
    }
    if let Some(field) = host.first(b"245") {
        let title = as_string(field, |code| code != b'c');
        let title =
            title.trim_end_matches(|c: char| c.is_whitespace() || matches!(c, '/' | '\\' | '.'));
        let nonfiling = char::from(field.indicators[1])
            .to_digit(10)
            .map_or(0, |digit| digit as usize);
        let title: String = title.chars().skip(nonfiling).collect();
        push(&mut out, b't', upper_first(&title));
    }
    if let Some(field) = host.first(b"250") {
        let mut edition = as_string(field, |_| true);
        strip_final_period(&mut edition);
        push(&mut out, b'b', edition);
    }
    if let Some(field) = host.first(b"240") {
        push(&mut out, b's', as_string(field, |code| code == b'a'));
    }
    let mut publications: Vec<DataField<'_>> = host.data(b"264").collect();
    if publications.is_empty() {
        publications = host.data(b"260").collect();
    }
    let preferred = publications
        .iter()
        .find(|field| field.indicators[0] == b'3')
        .or(publications.first());
    if let Some(field) = preferred {
        let mut publication = as_string(*field, |code| b"abc".contains(&code));
        strip_final_period(&mut publication);
        push(&mut out, b'd', publication);
    }
    for (_, field) in host.data_in(&SERIES_TAGS) {
        let mut series = as_string(field, |code| b"abcdnjltnp".contains(&code));
        if let Some(issn) = first_value(field, b'x') {
            series.push_str(", ISSN ");
            series.push_str(&issn);
        }
        if let Some(volume) = first_value(field, b'v') {
            series.push_str(" ; ");
            series.push_str(&volume);
        }
        push(&mut out, b'k', series);
    }
    for (tag, code) in [(b"022", b'x'), (b"020", b'z')] {
        for field in host.data(tag) {
            if let Some(number) = first_value(field, b'a') {
                push(&mut out, code, number);
            }
        }
    }
    if let Some(number) = host.control(*b"001").map(String::from_utf8_lossy) {
        let written = match host.control(*b"003").map(String::from_utf8_lossy) {
            Some(agency) => format!("({agency}){number}"),
            None => number.into_owned(),
        };
        push(&mut out, b'w', written);
    }
    out
}

/// The series added entries Koha's `8[013][01]` matches.
const SERIES_TAGS: [&[u8; 3]; 6] = [b"800", b"801", b"810", b"811", b"830", b"831"];

/// `MARC::Field::as_string`: the values of the subfields `wanted` keeps, joined by a space.
fn as_string(field: DataField<'_>, wanted: impl Fn(u8) -> bool) -> String {
    field
        .subfields
        .iter()
        .filter(|subfield| wanted(subfield.code))
        .map(|subfield| String::from_utf8_lossy(&subfield.value))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The first `$code`, when it is not empty (Perl's truth).
fn first_value(field: DataField<'_>, code: u8) -> Option<String> {
    field
        .values(code)
        .next()
        .map(|value| String::from_utf8_lossy(value).into_owned())
        .filter(|value| !value.is_empty() && value != "0")
}

/// Koha's `/\b[a-z]{1,2}\.$/i`: a name that ends in an abbreviation keeps its period.
fn ends_in_abbreviation(name: &str) -> bool {
    let Some(rest) = name.strip_suffix('.') else {
        return false;
    };
    let letters = rest
        .chars()
        .rev()
        .take_while(char::is_ascii_alphabetic)
        .count();
    let before = rest.chars().rev().nth(letters);
    (1..=2).contains(&letters) && !before.is_some_and(|c| c.is_alphanumeric() || c == '_')
}

fn strip_final_period(text: &mut String) {
    if text.ends_with('.') {
        text.pop();
    }
}

/// Perl's `ucfirst`.
fn upper_first(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// Adds `$code` when `value` is not empty, as Koha adds only a true value.
fn push(out: &mut Vec<Subfield>, code: u8, value: String) {
    if !value.is_empty() && value != "0" {
        out.push(subfield(code, value));
    }
}

fn subfield(code: u8, value: String) -> Subfield {
    Subfield {
        code,
        value: value.into_bytes(),
    }
}

/// The other Instance as the field describes it (item 10).
fn described(field: DataField<'_>) -> Vec<Statement> {
    let mut host = Vec::new();
    if let Some(title) = field.text(b't') {
        host.push(resource(
            "title",
            "Title",
            None,
            vec![literal("mainTitle", title)],
        ));
    }
    if let Some(uniform) = field.text(b's') {
        let title = resource("title", "Title", None, vec![literal("mainTitle", uniform)]);
        host.push(resource("instanceOf", "Work", None, vec![title]));
    }
    let texts: [(u8, &str); 5] = [
        (b'a', "responsibilityStatement"),
        (b'b', "editionStatement"),
        (b'd', "provisionActivityStatement"),
        (b'k', "seriesStatement"),
        (b'h', "extent"),
    ];
    for (code, property) in texts {
        for value in field.values(code).filter_map(text::clean) {
            host.push(if property == "extent" {
                resource(property, "Extent", Some(value), Vec::new())
            } else {
                literal(property, value)
            });
        }
    }
    for (code, class) in [(b'x', "Issn"), (b'z', "Isbn"), (b'o', "Identifier")] {
        host.extend(
            field
                .values(code)
                .filter_map(text::trimmed)
                .map(|value| resource("identifiedBy", class, Some(value), Vec::new())),
        );
    }
    host.extend(
        field
            .values(b'w')
            .filter_map(text::trimmed)
            .filter_map(|w| ControlNumber::parse(&w))
            .map(|number| number.statement()),
    );
    host.extend(
        field
            .values(b'n')
            .filter_map(text::clean)
            .map(|note| resource("note", "Note", Some(note), Vec::new())),
    );
    host
}

fn resource(
    property: &str,
    class: &str,
    label: Option<String>,
    statements: Vec<Statement>,
) -> Statement {
    Statement {
        property: property.to_owned(),
        value: Value::Resource(Resource {
            class: class.to_owned(),
            label,
            statements,
        }),
    }
}

fn literal(property: &str, text: String) -> Statement {
    Statement {
        property: property.to_owned(),
        value: Value::Literal {
            text,
            language: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use elzevir_marc::{Field, Record, Tag};

    use super::*;

    fn data(tag: [u8; 3], indicators: [u8; 2], subfields: &[(u8, &str)]) -> Field {
        Field::Data {
            tag: Tag::new(tag),
            indicators,
            subfields: subfields
                .iter()
                .map(|(code, value)| subfield(*code, (*value).to_owned()))
                .collect(),
        }
    }

    fn control(tag: [u8; 3], value: &str) -> Field {
        Field::Control {
            tag: Tag::new(tag),
            value: value.as_bytes().to_vec(),
        }
    }

    fn written(record: &Record) -> Vec<(char, String)> {
        host_subfields(&Marc(record))
            .into_iter()
            .map(|s| (char::from(s.code), String::from_utf8(s.value).unwrap()))
            .collect()
    }

    #[test]
    fn the_host_field_is_written_as_koha_writes_it() {
        let record = Record {
            leader: *b"00000nam a2200000 i 4500",
            fields: vec![
                control(*b"001", "77"),
                control(*b"003", "XX-Ficticia"),
                data(
                    *b"020",
                    *b"  ",
                    &[(b'a', "9788500000001"), (b'q', "broch.")],
                ),
                data(*b"022", *b"  ", &[(b'a', "1234-5679")]),
                data(
                    *b"100",
                    *b"1 ",
                    &[
                        (b'a', "Silva, Ana Fictícia,"),
                        (b'e', "autor."),
                        (b'4', "aut"),
                        (b'9', "12"),
                    ],
                ),
                data(*b"240", *b"10", &[(b'a', "Contos"), (b'l', "Português")]),
                data(
                    *b"245",
                    *b"14",
                    &[
                        (b'a', "The livro inventado :"),
                        (b'b', "contos /"),
                        (b'c', "Ana Fictícia."),
                    ],
                ),
                data(*b"250", *b"  ", &[(b'a', "2. ed.")]),
                data(
                    *b"264",
                    *b" 1",
                    &[(b'a', "Cidade :"), (b'b', "Editora,"), (b'c', "2024.")],
                ),
                data(
                    *b"264",
                    *b"34",
                    &[(b'a', "Outra :"), (b'b', "Casa,"), (b'c', "2025.")],
                ),
                data(
                    *b"830",
                    *b" 0",
                    &[
                        (b'a', "Coleção inventada"),
                        (b'x', "2345-6789"),
                        (b'v', "3"),
                    ],
                ),
            ],
        };
        let pair = |code: char, value: &str| (code, value.to_owned());
        assert_eq!(
            written(&record),
            [
                pair('a', "Silva, Ana Fictícia,"),
                pair('t', "Livro inventado : contos"),
                pair('b', "2. ed"),
                pair('s', "Contos"),
                pair('d', "Outra : Casa, 2025"),
                pair('k', "Coleção inventada, ISSN 2345-6789 ; 3"),
                pair('x', "1234-5679"),
                pair('z', "9788500000001"),
                pair('w', "(XX-Ficticia)77"),
            ]
        );
        let entry = linked_entry(&Marc(&record), Some("p. 10-20")).unwrap();
        let read = crate::host_view::host_entries(std::slice::from_ref(&entry));
        assert_eq!(read[0].place.as_deref(), Some("p. 10-20"));
        assert_eq!(read[0].described.numbers, ["(XX-Ficticia)77"]);
    }

    #[test]
    fn a_name_keeps_the_period_of_an_abbreviation() {
        assert!(ends_in_abbreviation("Silva, J."));
        assert!(ends_in_abbreviation("Ed."));
        assert!(!ends_in_abbreviation("Universidade."));
        assert!(!ends_in_abbreviation("1st."));
        assert!(!ends_in_abbreviation("Silva"));
        let record = Record {
            leader: *b"00000nam a2200000 i 4500",
            fields: vec![data(
                *b"110",
                *b"2 ",
                &[(b'a', "Sociedade."), (b'e', "ed.")],
            )],
        };
        assert_eq!(written(&record), [('a', "Sociedade".to_owned())]);
        // Nothing to name the host by: no entry.
        assert_eq!(linked_entry(&Marc(&record), None), None);
    }
}
