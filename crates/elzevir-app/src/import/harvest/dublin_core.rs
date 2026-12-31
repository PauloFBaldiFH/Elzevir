// SPDX-License-Identifier: GPL-3.0-or-later
//! A MARC21 record from simple Dublin Core (docs/specs/catalog/oai-harvesting.md, items 11
//! and 12). What the model has no place for goes to a note with the name of its element, so
//! nothing is lost in silence.

use elzevir_marc::{Field, Record, Subfield, Tag};

use crate::import::identifiers::Scheme;

/// One element: its local name and its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Element {
    /// The name without a prefix, such as `creator`.
    pub name: String,
    /// Its text, with the ends trimmed.
    pub text: String,
}

/// The record `elements` describe; `None` without a title, which every Work needs.
#[must_use]
pub fn marc21(elements: &[Element]) -> Option<Record> {
    let elements: Vec<(&str, &str)> = elements
        .iter()
        .map(|element| (element.name.as_str(), element.text.trim()))
        .filter(|(_, text)| !text.is_empty())
        .collect();
    let mut conversion = Conversion::default();
    for (name, text) in &elements {
        conversion.take(name, text);
    }
    conversion.finish(&elements)
}

#[derive(Default)]
struct Conversion {
    fields: Vec<Field>,
    has_title: bool,
    has_creator: bool,
    publisher: Option<String>,
    date: Option<String>,
}

impl Conversion {
    fn take(&mut self, name: &str, text: &str) {
        match name {
            "title" if self.has_title => self.add(*b"246", *b"3 ", &[(b'a', text)]),
            "title" => {
                self.has_title = true;
                self.add(*b"245", *b"00", &[(b'a', text)]);
            }
            "creator" => self.name(text, "author"),
            "contributor" => self.name(text, "contributor"),
            "subject" => self.add(*b"653", *b"  ", &[(b'a', text)]),
            "description" => self.add(*b"520", *b"  ", &[(b'a', text)]),
            "publisher" if self.publisher.is_none() => self.publisher = Some(text.to_owned()),
            "date" if self.date.is_none() => self.date = Some(text.to_owned()),
            "type" => self.add(*b"655", *b" 7", &[(b'a', text), (b'2', "local")]),
            "identifier" => self.identifier(text),
            "language" => match language(text) {
                Some(code) => self.add(*b"041", *b"  ", &[(b'a', &code)]),
                None => self.add(*b"546", *b"  ", &[(b'a', text)]),
            },
            _ => self.add(*b"500", *b"  ", &[(b'a', &format!("{name}: {text}"))]),
        }
    }

    /// Dublin Core does not say whether a name is of a person. Repositories write a person
    /// with the surname first, so a comma tells the two apart, and the preview shows it.
    fn name(&mut self, text: &str, role: &str) {
        let first = role == "author" && !self.has_creator;
        self.has_creator |= first;
        let (tag, indicators) = match (first, text.contains(',')) {
            (true, true) => (*b"100", *b"1 "),
            (true, false) => (*b"110", *b"2 "),
            (false, true) => (*b"700", *b"1 "),
            (false, false) => (*b"710", *b"2 "),
        };
        self.add(tag, indicators, &[(b'a', text), (b'e', role)]);
    }

    fn identifier(&mut self, text: &str) {
        if text.starts_with("http://") || text.starts_with("https://") {
            return self.add(*b"856", *b"40", &[(b'u', text)]);
        }
        let bare = without_scheme(text);
        match Scheme::recognize(bare) {
            Some((Scheme::Isbn, _)) => self.add(*b"020", *b"  ", &[(b'a', bare)]),
            Some((Scheme::Issn, _)) => self.add(*b"022", *b"  ", &[(b'a', bare)]),
            Some((Scheme::Doi, _)) => self.add(*b"024", *b"7 ", &[(b'a', bare), (b'2', "doi")]),
            _ => self.add(*b"024", *b"8 ", &[(b'a', text)]),
        }
    }

    fn finish(mut self, elements: &[(&str, &str)]) -> Option<Record> {
        if !self.has_title {
            return None;
        }
        let publication: Vec<(u8, &str)> = [(b'b', &self.publisher), (b'c', &self.date)]
            .into_iter()
            .filter_map(|(code, value)| Some((code, value.as_deref()?)))
            .collect();
        if !publication.is_empty() {
            self.fields.push(data(*b"264", *b" 1", &publication));
        }
        if self.has_creator {
            // The title is an added entry when a name heads the record.
            for field in &mut self.fields {
                if let Field::Data {
                    tag, indicators, ..
                } = field
                    && tag.as_bytes() == b"245"
                {
                    *indicators = *b"10";
                }
            }
        }
        self.fields.sort_by_key(|field| *field.tag().as_bytes());
        let mut leader = *b"00000nam a2200000uu 4500";
        leader[6] = elements
            .iter()
            .filter(|(name, _)| *name == "type")
            .find_map(|(_, text)| record_type(text))
            .unwrap_or(b'a');
        Some(Record {
            leader,
            fields: self.fields,
        })
    }

    fn add(&mut self, tag: [u8; 3], indicators: [u8; 2], subfields: &[(u8, &str)]) {
        self.fields.push(data(tag, indicators, subfields));
    }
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

/// `text` without the scheme that repositories write before a number.
fn without_scheme(text: &str) -> &str {
    ["urn:isbn:", "urn:issn:", "isbn", "issn", "doi:"]
        .into_iter()
        .find_map(|scheme| {
            let start = text.get(..scheme.len())?;
            start
                .eq_ignore_ascii_case(scheme)
                .then(|| text.get(scheme.len()..))?
        })
        .map_or(text, |rest| rest.trim_start_matches([':', ' ']))
}

/// The code of three letters of a language, from one of three or from the tag of two that
/// web pages use, with or without a country, for the languages most repositories hold.
fn language(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    if lower.len() == 3 && lower.bytes().all(|b| b.is_ascii_lowercase()) {
        return Some(lower);
    }
    let code = match lower.split(['-', '_']).next()? {
        "pt" => "por",
        "en" => "eng",
        "es" => "spa",
        "fr" => "fre",
        "de" => "ger",
        "it" => "ita",
        "la" => "lat",
        _ => return None,
    };
    Some(code.to_owned())
}

/// The Leader/06 of a type of the DCMI vocabulary; any other word says nothing.
fn record_type(text: &str) -> Option<u8> {
    Some(match text {
        "Text" => b'a',
        "Image" | "StillImage" => b'k',
        "MovingImage" => b'g',
        "Sound" => b'i',
        "Software" | "Dataset" | "InteractiveResource" => b'm',
        "PhysicalObject" => b'r',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(elements: &[(&str, &str)]) -> Option<Vec<String>> {
        let elements: Vec<Element> = elements
            .iter()
            .map(|(name, text)| Element {
                name: (*name).to_owned(),
                text: (*text).to_owned(),
            })
            .collect();
        let record = marc21(&elements)?;
        Some(
            record
                .fields
                .iter()
                .map(|field| match field {
                    Field::Control { .. } => String::new(),
                    Field::Data {
                        tag,
                        indicators,
                        subfields,
                    } => {
                        let mut line = String::from_utf8_lossy(tag.as_bytes()).into_owned();
                        line.push_str(&String::from_utf8_lossy(indicators));
                        for subfield in subfields {
                            line.push('$');
                            line.push(char::from(subfield.code));
                            line.push_str(&String::from_utf8_lossy(&subfield.value));
                        }
                        line
                    }
                })
                .collect(),
        )
    }

    /// Items 11 and 12.
    #[test]
    fn every_element_has_a_place() {
        let got = lines(&[
            ("title", "Livro de teste"),
            ("title", "Test book"),
            ("creator", "Fictícia, Autora"),
            ("creator", "Instituto Exemplo"),
            ("contributor", "Inventado, Orientador"),
            ("subject", "Memória"),
            ("description", "Um resumo."),
            ("publisher", "Editora Exemplo"),
            ("date", "2024-05-01"),
            ("type", "Text"),
            ("format", "application/pdf"),
            ("identifier", "https://repositorio.example/1"),
            ("identifier", "ISBN 978-85-359-1484-9"),
            ("identifier", "urn:ISSN:0034-723X"),
            ("identifier", "doi:10.1234/abc"),
            ("identifier", "T-42"),
            ("language", "pt_BR"),
            ("language", "eng"),
            ("language", "Português"),
            ("rights", "Acesso aberto"),
            ("invented", "Valor"),
            ("coverage", "  "),
        ])
        .unwrap();
        assert_eq!(
            got,
            [
                "020  $a978-85-359-1484-9",
                "022  $a0034-723X",
                "0247 $a10.1234/abc$2doi",
                "0248 $aT-42",
                "041  $apor",
                "041  $aeng",
                "1001 $aFictícia, Autora$eauthor",
                "24510$aLivro de teste",
                "2463 $aTest book",
                "264 1$bEditora Exemplo$c2024-05-01",
                "500  $aformat: application/pdf",
                "500  $arights: Acesso aberto",
                "500  $ainvented: Valor",
                "520  $aUm resumo.",
                "546  $aPortuguês",
                "653  $aMemória",
                "655 7$aText$2local",
                "7001 $aInventado, Orientador$econtributor",
                "7102 $aInstituto Exemplo$eauthor",
                "85640$uhttps://repositorio.example/1",
            ]
        );
    }

    #[test]
    fn a_second_publisher_or_date_stays_in_a_note() {
        let got = lines(&[
            ("title", "Livro"),
            ("date", "2020"),
            ("date", "2021"),
            ("publisher", "A"),
            ("publisher", "B"),
        ])
        .unwrap();
        assert_eq!(
            got,
            [
                "24500$aLivro",
                "264 1$bA$c2020",
                "500  $adate: 2021",
                "500  $apublisher: B"
            ]
        );
    }

    #[test]
    fn without_a_title_there_is_no_record() {
        assert_eq!(lines(&[("creator", "Fictícia, Autora")]), None);
        assert_eq!(lines(&[("title", "   ")]), None);
    }

    #[test]
    fn the_type_of_the_record_comes_from_the_dcmi_word() {
        let element = |name: &str, text: &str| Element {
            name: name.to_owned(),
            text: text.to_owned(),
        };
        for (text, expected) in [("Sound", b'i'), ("article", b'a'), ("StillImage", b'k')] {
            let record = marc21(&[element("title", "T"), element("type", text)]).unwrap();
            assert_eq!(record.leader[6], expected, "{text}");
        }
    }
}
