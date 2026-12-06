// SPDX-License-Identifier: GPL-3.0-or-later
//! The reference of a book in the ABNT format, NBR 6023 (docs/specs/catalog/catalog-card.md,
//! items 4 to 14), from the MARC21 record the export writes.

use elzevir_marc::Record;

use super::{DataField, chop, control, fields, fields_of, first_field};

/// A reference in three parts, so that the title can be set in bold.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reference {
    /// The authorship, or the title when there is none, with what follows it up to the
    /// title in bold.
    pub before: String,
    /// The title in bold; empty when the reference starts with the title (item 7).
    pub title: String,
    /// Everything after the title in bold.
    pub after: String,
}

impl Reference {
    /// The reference as plain text.
    #[must_use]
    pub fn text(&self) -> String {
        format!("{}{}{}", self.before, self.title, self.after)
    }
}

/// The ISBD punctuation that ends a title or a subtitle (item 8).
const TITLE_END: &str = " /:;=,.";

/// The ABNT reference of `record` (items 4 to 13).
#[must_use]
pub fn abnt(record: &Record) -> Reference {
    let (title, subtitle) = title(record);
    let subtitle = subtitle.map(|text| format!(": {text}")).unwrap_or_default();
    let mut rest = vec![sentence(&subtitle)];
    rest.extend(edition(record).map(|edition| sentence(&edition)));
    rest.push(sentence(&publication(record)));
    rest.extend(pages(record).map(|pages| sentence(&pages)));
    rest.extend(series(record).map(|series| sentence(&series)));
    // The subtitle's sentence holds the full stop that ends the title.
    let first = rest.remove(0);
    let first = if first.is_empty() {
        ".".to_owned()
    } else {
        first
    };
    let after = std::iter::once(first)
        .chain(rest.into_iter().map(|part| format!(" {part}")))
        .collect::<String>();
    // The title never ends with a full stop (it is chopped), so `after` never doubles one.
    match authorship(record) {
        Some(names) => Reference {
            before: format!("{} ", sentence(&names)),
            title,
            after,
        },
        None => Reference {
            before: capitalized_entry(&title, nonfiling(record)),
            title: String::new(),
            after,
        },
    }
}

/// `text` ending with one full stop.
fn sentence(text: &str) -> String {
    if text.is_empty() || text.ends_with('.') {
        text.to_owned()
    } else {
        format!("{text}.")
    }
}

/// The title proper (`$a`, `$n`, `$p`) and the subtitle (`$b`), without their ISBD
/// punctuation (item 8).
fn title(record: &Record) -> (String, Option<String>) {
    let Some(field) = first_field(record, *b"245") else {
        return (String::new(), None);
    };
    let proper = chop(field.select(b"anp").trim(), TITLE_END);
    let subtitle = field
        .first(b'b')
        .map(|text| chop(text.trim(), TITLE_END))
        .filter(|text| !text.is_empty());
    (proper, subtitle)
}

/// How many characters of the title an article takes (the second indicator of `245`).
fn nonfiling(record: &Record) -> usize {
    first_field(record, *b"245")
        .and_then(|field| char::from(field.indicators[1]).to_digit(10))
        .map_or(0, |digit| digit as usize)
}

/// The title as the entry of a reference without authorship: its first word in capitals,
/// and the word after an article too (item 7).
fn capitalized_entry(title: &str, nonfiling: usize) -> String {
    let words = if nonfiling > 0 { 2 } else { 1 };
    let mut end = 0;
    let mut seen = 0;
    let mut in_word = false;
    for (index, character) in title.char_indices() {
        if character.is_whitespace() {
            if in_word {
                seen += 1;
                in_word = false;
                if seen == words {
                    end = index;
                    break;
                }
            }
        } else {
            in_word = true;
        }
        end = index + character.len_utf8();
    }
    let (head, tail) = title.split_at(end);
    format!("{}{tail}", head.to_uppercase())
}

/// The names of the reference (items 5 and 6), joined by `; `.
fn authorship(record: &Record) -> Option<String> {
    let mut authors: Vec<String> = fields_of(record, &[b"100", b"110", b"111"])
        .map(|(tag, field)| name(tag_bytes(tag), field))
        .collect();
    let added = || {
        fields_of(record, &[b"700", b"710", b"711"])
            .filter(|(_, field)| field.indicators[1] != b'2')
    };
    authors.extend(
        added()
            .filter(|(_, field)| relator(*field).is_none_or(|role| AUTHOR.contains(&role.as_str())))
            .map(|(tag, field)| name(tag_bytes(tag), field)),
    );
    authors.retain(|name| !name.is_empty());
    if !authors.is_empty() {
        return Some(authors.join("; "));
    }
    let responsible: Vec<(String, &str)> = added()
        .filter_map(|(tag, field)| {
            let role = relator(field)?;
            let abbreviation = RESPONSIBILITY
                .iter()
                .find(|(names, _)| names.contains(&role.as_str()))?
                .1;
            Some((name(tag_bytes(tag), field), abbreviation))
        })
        .filter(|(name, _)| !name.is_empty())
        .collect();
    let (_, role) = responsible.first()?;
    let names: Vec<&str> = responsible.iter().map(|(name, _)| name.as_str()).collect();
    Some(format!("{} ({role})", names.join("; ")))
}

fn tag_bytes(tag: elzevir_marc::Tag) -> [u8; 3] {
    *tag.as_bytes()
}

/// The relators of an author (item 5).
const AUTHOR: [&str; 3] = ["aut", "author", "autor"];

/// The relators of a responsibility and their abbreviations (item 6).
const RESPONSIBILITY: [(&[&str], &str); 4] = [
    (&["edt", "editor"], "ed."),
    (&["org", "organizer", "organizador", "organizadora"], "org."),
    (
        &["coord", "coordinator", "coordenador", "coordenadora"],
        "coord.",
    ),
    (&["com", "compiler", "compilador", "compiladora"], "comp."),
];

/// The relator of a name field (`$4`, else `$e`), in lower case without punctuation.
fn relator(field: DataField<'_>) -> Option<String> {
    field
        .first(b'4')
        .or_else(|| field.first(b'e'))
        .map(|role| {
            role.trim_matches(|c: char| c.is_whitespace() || matches!(c, '.' | ',' | '(' | ')'))
                .to_lowercase()
        })
        .filter(|role| !role.is_empty())
}

/// One name of the authorship (item 5).
fn name(tag: [u8; 3], field: DataField<'_>) -> String {
    let main = name_part(&field.value(b'a'));
    match (tag[1], tag[2]) {
        (b'1', b'0') => {
            let mut parts = vec![main.to_uppercase()];
            parts.extend(field.all(b'b').map(|unit| name_part(&unit)));
            parts.retain(|part| !part.is_empty());
            parts.join(". ")
        }
        (b'1', b'1') => {
            let mut parts = vec![main.to_uppercase()];
            parts.extend(
                field
                    .subfields
                    .iter()
                    .filter(|subfield| matches!(subfield.code, b'n' | b'd' | b'c'))
                    .map(|subfield| {
                        String::from_utf8_lossy(&subfield.value)
                            .trim_matches(|c: char| c.is_whitespace() || "():;,".contains(c))
                            .to_owned()
                    }),
            );
            parts.retain(|part| !part.is_empty());
            parts.join(", ")
        }
        _ => person(&main, field.indicators[0]),
    }
}

/// A person: `SURNAME, Forenames` when entered by the surname, else all in capitals. Many
/// records leave the indicator blank; a name with a comma is then read by the surname.
fn person(name: &str, entry: u8) -> String {
    match name.split_once(", ") {
        Some((surname, forenames)) if matches!(entry, b'1' | b' ') => {
            format!("{}, {forenames}", surname.to_uppercase())
        }
        _ => name.to_uppercase(),
    }
}

/// A name without its trailing `,` or `:`, and without a trailing full stop unless it
/// ends an initial.
fn name_part(text: &str) -> String {
    let text = text
        .trim()
        .trim_end_matches(|c: char| c.is_whitespace() || matches!(c, ',' | ':' | ';' | '/'));
    match text.strip_suffix('.') {
        Some(without) if !ends_with_initial(without) => without.to_owned(),
        _ => text.to_owned(),
    }
}

/// Whether `text` ends with a word of one letter, as an initial does.
fn ends_with_initial(text: &str) -> bool {
    let word = text
        .rsplit(|c: char| c.is_whitespace() || matches!(c, ',' | '.'))
        .next()
        .unwrap_or_default();
    word.chars().count() == 1
}

/// The edition, unless it is the first (item 9).
fn edition(record: &Record) -> Option<String> {
    let edition = chop(first_field(record, *b"250")?.value(b'a').trim(), " /=;:,-");
    let compact: String = edition.chars().filter(|c| !c.is_whitespace()).collect();
    let mut characters = compact.chars();
    let first = characters.next() == Some('1')
        && !characters.next().is_some_and(|c| c.is_ascii_digit())
        && compact.to_lowercase().contains("ed");
    (!edition.is_empty() && !first).then_some(edition)
}

/// `Place: Publisher, date`, with `[S. l.]` and `[s. n.]` for what is unknown (item 10).
fn publication(record: &Record) -> String {
    let field = fields(record, *b"264")
        .find(|field| field.indicators[1] == b'1')
        .or_else(|| first_field(record, *b"260"));
    let first = |code: u8, end: &str| {
        field
            .and_then(|field| field.first(code))
            .map(|text| chop(text.trim(), end))
            .unwrap_or_default()
    };
    let place = unknown(&first(b'a', " :;,/"), "s.l.");
    let publisher = unknown(&first(b'b', " :;,/"), "s.n.");
    let date = first(b'c', " .;,:");
    let date = if date.is_empty() {
        coded_date(record)
    } else {
        date
    };
    let source = match (place, publisher) {
        (None, None) => "[S. l.: s. n.]".to_owned(),
        (place, publisher) => format!(
            "{}: {}",
            place.unwrap_or_else(|| "[S. l.]".to_owned()),
            publisher.unwrap_or_else(|| "[s. n.]".to_owned())
        ),
    };
    format!("{source}, {date}")
}

/// `text`, unless it is empty or the record's own way of saying it is unknown.
fn unknown(text: &str, marker: &str) -> Option<String> {
    let compact: String = text
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_lowercase();
    // The two halves of `[S.l. : s.n.]` come in two subfields, each with one bracket.
    let bare = compact.trim_matches(['[', ']']);
    (!bare.is_empty() && bare != marker).then(|| text.to_owned())
}

/// The first date of `008` in brackets, its unknown digits as `-?` (item 11).
fn coded_date(record: &Record) -> String {
    let date: String = control(record, *b"008")
        .map(|value| value.chars().skip(7).take(4).collect())
        .unwrap_or_default();
    let digits = date.chars().filter(char::is_ascii_digit).count();
    if date.chars().count() != 4 || digits == 0 || !date.starts_with(|c: char| c.is_ascii_digit()) {
        return "[s. d.]".to_owned();
    }
    if digits == 4 {
        return format!("[{date}]");
    }
    if date.chars().all(|c| c.is_ascii_digit() || c == 'u') {
        return format!("[{}?]", date.replace('u', "-"));
    }
    "[s. d.]".to_owned()
}

/// `300 $a` without its trailing punctuation (item 12).
fn pages(record: &Record) -> Option<String> {
    let pages = chop(first_field(record, *b"300")?.value(b'a').trim(), " :;+,-");
    (!pages.is_empty()).then_some(pages)
}

/// The series in parentheses (item 12).
fn series(record: &Record) -> Option<String> {
    let field = [*b"490", *b"440", *b"830"]
        .into_iter()
        .find_map(|tag| first_field(record, tag))?;
    let title = chop(field.value(b'a').trim(), " .;,/:=");
    if title.is_empty() {
        return None;
    }
    let number = field
        .first(b'v')
        .map(|number| chop(number.trim(), " .;,)"))
        .filter(|number| !number.is_empty());
    Some(match number {
        Some(number) => format!("({title}, {number})"),
        None => format!("({title})"),
    })
}
