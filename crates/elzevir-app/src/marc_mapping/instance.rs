// SPDX-License-Identifier: GPL-3.0-or-later
//! The Instance: title, publication, extent, series, identifiers (spec §1.1, §1.3).

use elzevir_domain::catalog::{IdentifierKind, NoteKind};

use super::{DataField, Marc, text};
use crate::catalog::{NewIdentifier, NewInstance, NewNote, TitleCounts};

pub(super) fn map(marc: &Marc<'_>) -> NewInstance {
    let publication = publication(marc);
    NewInstance {
        origin: None,
        reviewed: None,
        import: None,
        original: None,
        title: marc.first(b"245").map(title).unwrap_or_default(),
        nonsort: TitleCounts::default(),
        description: elzevir_domain::statement::Description::default(),
        edition: marc.first_text(b"250", b'a'),
        // Several places and publishers of one publication, joined as ISBD does.
        place: publication.and_then(|field| field.joined(b"a", " ; ")),
        publisher: publication.and_then(|field| field.joined(b"b", " : ")),
        date: publication.and_then(|field| field.text(b'c')),
        extent: marc.first(b"300").and_then(super::physical::extent),
        series: series(marc),
        identifiers: identifiers(marc),
        notes: notes(marc),
        opac_hidden: opac_hidden(marc),
    }
}

/// Koha's `942 $n` (`biblio.opac_suppressed`, a yes/no value): `1` hides the record from
/// the OPAC; `0` or nothing shows it.
///
/// Koha: `C4::Biblio::TransformMarcToKoha` (`biblio.opac_suppressed` from `942 $n`).
fn opac_hidden(marc: &Marc<'_>) -> bool {
    marc.first(b"942")
        .and_then(|field| field.raw(b'n'))
        .is_some_and(|value| value.trim() == "1")
}

/// The field of the publication: the first `264` with second indicator `1`, else `260`.
pub(super) fn publication<'a>(marc: &Marc<'a>) -> Option<DataField<'a>> {
    marc.data(b"264")
        .find(|field| field.indicators[1] == b'1')
        .or_else(|| marc.first(b"260"))
}

/// `245`: `$a`, `$n`, `$p` in field order, then ` : ` and `$b`.
pub(super) fn title(field: DataField<'_>) -> String {
    let main = field.joined(b"anp", " ").unwrap_or_default();
    match field.text(b'b') {
        Some(rest) if !main.is_empty() => format!("{main} : {rest}"),
        Some(rest) => rest,
        None => main,
    }
}

/// Whether the record describes an electronic edition of a Work that is not itself a
/// computer file (Leader/06 `m`): `007/00` `c`, or a form of item (`008/23`) online or
/// electronic where that position exists (texts, music, mixed material).
pub(super) fn electronic(marc: &Marc<'_>) -> bool {
    let record_type = marc.leader_byte(6);
    if record_type == b'm' {
        return false;
    }
    let physical = marc.control(*b"007").and_then(|value| value.first()) == Some(&b'c');
    let form_applies = matches!(record_type, b'a' | b't' | b'c' | b'd' | b'o' | b'p');
    let form = marc
        .control(*b"008")
        .and_then(|value| value.get(23))
        .copied();
    physical || (form_applies && matches!(form, Some(b'o' | b'q' | b's')))
}

fn series(marc: &Marc<'_>) -> Option<String> {
    if let Some(field) = marc.first(b"490")
        && let Some(name) = field.text(b'a')
    {
        return Some(match field.text(b'v') {
            Some(number) => format!("{name} ; {number}"),
            None => name,
        });
    }
    marc.first_text(b"830", b'a')
        .or_else(|| marc.first_text(b"440", b'a'))
}

/// Tags of the identifier fields.
pub(super) const IDENTIFIER_TAGS: [&[u8; 3]; 5] = [b"010", b"020", b"022", b"024", b"035"];

fn identifiers(marc: &Marc<'_>) -> Vec<NewIdentifier> {
    marc.data_in(&IDENTIFIER_TAGS)
        .filter_map(|(tag, field)| identifier_of(*tag, field))
        .collect()
}

/// The identifier one field holds, if it is one the model knows.
pub(super) fn identifier_of(tag: [u8; 3], field: DataField<'_>) -> Option<NewIdentifier> {
    let kind = match &tag {
        b"010" => IdentifierKind::Lccn,
        b"020" => IdentifierKind::Isbn,
        b"022" => IdentifierKind::Issn,
        b"035" => control_number_kind(field),
        _ => standard_number_kind(field)?,
    };
    let written = field.raw(b'a')?;
    let (value, in_parentheses) = split_qualifier(&written);
    let qualifier = in_parentheses.or_else(|| field.raw(b'q'));
    Some(NewIdentifier {
        kind,
        value,
        qualifier,
    })
}

/// Tags of the note fields.
pub(super) const NOTE_TAGS: [&[u8; 3]; 3] = [b"500", b"505", b"590"];

pub(super) fn notes(marc: &Marc<'_>) -> Vec<NewNote> {
    marc.data_in(&NOTE_TAGS)
        .filter_map(|(tag, field)| note_of(*tag, field))
        .collect()
}

/// The note one field holds. Notes keep their punctuation: they are sentences.
pub(super) fn note_of(tag: [u8; 3], field: DataField<'_>) -> Option<NewNote> {
    let (kind, text) = match &tag {
        b"500" => (NoteKind::General, field.raw(b'a')),
        // An enhanced contents note splits each part into `$g`, `$t` and `$r`.
        b"505" => (NoteKind::Contents, field.raw_joined(b"agtr")),
        b"590" => (NoteKind::Local, field.raw(b'a')),
        _ => return None,
    };
    Some(NewNote {
        visibility: None,
        kind,
        text: text?,
    })
}

/// The prefix that marks a `035` as an OCLC number.
pub(super) const OCLC_PREFIX: &str = "(OCoLC)";

/// `035`: an OCLC number when `$a` starts with `(OCoLC)`, as in LC's
/// conversion; any other control number keeps the general kind.
fn control_number_kind(field: DataField<'_>) -> IdentifierKind {
    if field
        .raw(b'a')
        .is_some_and(|value| value.trim_start().starts_with(OCLC_PREFIX))
    {
        IdentifierKind::OclcNumber
    } else {
        IdentifierKind::SystemControlNumber
    }
}

/// `024`: the first indicator (and `$2`) says which standard number it is.
fn standard_number_kind(field: DataField<'_>) -> Option<IdentifierKind> {
    match field.indicators[0] {
        b'7' if field
            .raw(b'2')
            .is_some_and(|source| source.eq_ignore_ascii_case("doi")) =>
        {
            Some(IdentifierKind::Doi)
        }
        b'2' => Some(IdentifierKind::Ismn),
        b'3' => Some(IdentifierKind::Ean),
        _ => None,
    }
}

/// `8535910662 (broch.)` → value `8535910662`, qualifier `(broch.)`.
fn split_qualifier(written: &str) -> (String, Option<String>) {
    match written.split_once(" (") {
        Some((value, rest)) => (
            value.trim().to_owned(),
            text::trimmed(format!("({rest}").as_bytes()),
        ),
        None => (written.to_owned(), None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isbn_qualifiers_in_parentheses_are_split_off() {
        assert_eq!(
            split_qualifier("8535910662 (broch.)"),
            ("8535910662".to_owned(), Some("(broch.)".to_owned()))
        );
        assert_eq!(
            split_qualifier("8535910662"),
            ("8535910662".to_owned(), None)
        );
    }
}
