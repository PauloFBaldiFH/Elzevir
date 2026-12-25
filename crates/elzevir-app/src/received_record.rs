// SPDX-License-Identifier: GPL-3.0-or-later
//! A record as a source sent it, brought to MARC21 in UTF-8 when it is UNIMARC
//! (docs/specs/catalog/draft-sources.md, items 14a and 14b), or read into the model when it
//! is BIBFRAME (docs/specs/catalog/copy-cataloging.md, item 33).

use elzevir_marc::Record;

use crate::catalog::OriginalRecord;
use crate::drafts::{Draft, DraftSummary, FoundRecord, without_local_fields};
use crate::rdf::{Node, foreign_record, is_xml, read_rdf_xml};
use crate::unimarc::{UnimarcCharset, decode_as, recognizes, to_marc21};

/// One record of an answer, ready for the mapping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceivedRecord {
    /// The record itself, or the MARC21 projection of a UNIMARC one.
    pub record: FoundRecord,
    /// The UNIMARC record behind a projection, or the BIBFRAME document.
    pub original: Option<OriginalRecord>,
}

impl ReceivedRecord {
    /// A record already in UTF-8, UNIMARC when it has a `200` and no `245`. `None` when
    /// it is UNIMARC and cannot be read.
    #[must_use]
    pub fn of_utf8(record: Record) -> Option<Self> {
        if is_unimarc(&record) {
            Self::unimarc(&record, UnimarcCharset::Utf8)
        } else {
            Some(Self {
                record: record.into(),
                original: None,
            })
        }
    }

    /// The record an RDF/XML document describes in BIBFRAME, with the document kept beside
    /// it. `None` when it cannot be read or describes none.
    #[must_use]
    pub fn bibframe(document: Vec<u8>) -> Option<Self> {
        Self::described(&read_rdf_xml(&document).ok()?, document)
    }

    /// The record `nodes` describe, with the `document` they come from kept beside it.
    pub(crate) fn described(nodes: &[Node], document: Vec<u8>) -> Option<Self> {
        let found = foreign_record(nodes)?;
        let serialization = if is_xml(&document) {
            "RDF/XML"
        } else {
            "Turtle"
        };
        Some(Self {
            record: FoundRecord::Bibframe(Box::new(found)),
            original: Some(OriginalRecord {
                serialization: serialization.to_owned(),
                bytes: document,
                declared: "UTF-8".to_owned(),
                decoded: "UTF-8".to_owned(),
                family: "BIBFRAME".to_owned(),
            }),
        })
    }

    /// The MARC21 projection of the UNIMARC `record`, its characters read as `charset`
    /// says, with the record kept beside it. `None` for an authority record, or when the
    /// characters cannot be read.
    ///
    /// Koha: `C4::Charset::MarcToUTF8Record` with `UNIMARC` as the flavour.
    #[must_use]
    pub fn unimarc(record: &Record, charset: UnimarcCharset) -> Option<Self> {
        if matches!(record.leader.get(6), Some(b'x' | b'y' | b'z')) {
            return None;
        }
        // The lending library's Items (`995`) and local fields stay behind, as in MARC21.
        let mut kept = without_local_fields(record);
        let (declared, decoded) = decode_as(&mut kept, charset).ok()?;
        let mut bytes = Vec::new();
        kept.write_iso2709(&mut bytes).ok()?;
        Some(Self {
            record: to_marc21(&kept).into(),
            original: Some(OriginalRecord {
                serialization: "ISO 2709".to_owned(),
                bytes,
                declared,
                decoded,
                family: "UNIMARC".to_owned(),
            }),
        })
    }

    /// The bibliographic draft of this record from `origin`, when the list can summarize it.
    #[must_use]
    pub fn draft(self, origin: &str) -> Option<Draft> {
        DraftSummary::of(&self.record).map(|summary| Draft {
            origin: origin.to_owned(),
            record: self.record,
            original: self.original,
            summary,
        })
    }
}

/// Whether `record` is UNIMARC: it has a `200` (title) and no `245`.
#[must_use]
pub fn is_unimarc(record: &Record) -> bool {
    recognizes(record)
}

#[cfg(test)]
mod tests {
    use elzevir_marc::{Field, Limits, RecordRef, Subfield, Tag};

    use super::*;
    use crate::drafts::approved;

    fn data(tag: [u8; 3], subfields: &[(u8, &[u8])]) -> Field {
        Field::Data {
            tag: Tag::new(tag),
            indicators: *b"  ",
            subfields: subfields
                .iter()
                .map(|(code, value)| Subfield {
                    code: *code,
                    value: value.to_vec(),
                })
                .collect(),
        }
    }

    /// A UNIMARC book whose `100` declares `charset`, with `title` in that character set.
    fn book(charset: &str, title: &[u8]) -> Record {
        // The character set is in positions 26 to 29.
        let coded = format!("{:<26}{charset}    ba", "20261222d2019    m  y0porb");
        Record {
            leader: *b"00000nam  2200000   4500",
            fields: vec![
                data(*b"010", &[(b'a', b"978-85-0000-000-1")]),
                data(*b"100", &[(b'a', coded.as_bytes())]),
                data(*b"200", &[(b'a', title), (b'f', b"Ana Exemplo")]),
                data(
                    *b"210",
                    &[(b'a', b"Lisboa"), (b'c', b"Margem"), (b'd', b"2019")],
                ),
                data(*b"856", &[(b'u', b"https://example.org/livro")]),
                data(*b"930", &[(b'a', b"local")]),
                data(*b"995", &[(b'f', b"000123")]),
            ],
        }
    }

    #[test]
    fn a_unimarc_record_becomes_a_draft_that_keeps_the_record_received() {
        // ISO 5426: acute accent (0xC2) before the letter.
        let received =
            ReceivedRecord::unimarc(&book("0103", b"O caf\xC2e"), UnimarcCharset::Declared)
                .unwrap();
        let draft = received.draft("z3950:Exemplo").unwrap();
        assert_eq!(draft.summary.title, "O café");
        assert_eq!(
            draft.summary.publication.as_deref(),
            Some("Lisboa · Margem · 2019")
        );

        let new = approved(&draft).unwrap();
        assert!(new.items.is_empty());
        assert_eq!(new.instance.origin.as_deref(), Some("z3950:Exemplo"));
        let original = new.instance.original.unwrap();
        assert_eq!(
            (
                original.family.as_str(),
                original.declared.as_str(),
                original.decoded.as_str()
            ),
            ("UNIMARC", "0103", "ISO 5426")
        );
        let kept = RecordRef::parse(&original.bytes, &Limits::default()).unwrap();
        let tags: Vec<_> = kept.fields().map(|field| *field.tag().as_bytes()).collect();
        assert_eq!(tags, [*b"010", *b"100", *b"200", *b"210", *b"856"]);
        // Kept in UTF-8 and declared so, so that the export reads it again.
        let mut again = Record::from_ref(&kept);
        assert_eq!(
            crate::unimarc::decode(&mut again),
            Ok(("50  ".to_owned(), "UTF-8".to_owned()))
        );
    }

    #[test]
    fn the_servers_character_set_wins_over_a_wrong_declaration() {
        // Declares ISO 5426 and is UTF-8.
        let received =
            ReceivedRecord::unimarc(&book("0103", "Café".as_bytes()), UnimarcCharset::Utf8)
                .unwrap()
                .draft("sru:Exemplo")
                .unwrap();
        assert_eq!(received.summary.title, "Café");
        // Declares UTF-8 and is ISO 5426.
        assert_eq!(
            ReceivedRecord::unimarc(&book("50  ", b"Caf\xC2e"), UnimarcCharset::Declared),
            None
        );
        let forced = ReceivedRecord::unimarc(&book("50  ", b"Caf\xC2e"), UnimarcCharset::Iso5426);
        let draft = forced.unwrap().draft("z3950:Exemplo").unwrap();
        assert_eq!(draft.summary.title, "Café");
        assert_eq!(
            ReceivedRecord::unimarc(&book("0103", b"Caf\xC2e"), UnimarcCharset::Utf8),
            None
        );
    }

    #[test]
    fn an_authority_record_and_a_marc21_record_are_not_unimarc_drafts() {
        let mut authority = book("50  ", b"Exemplo, Ana");
        authority.leader = *b"00000nx  j2200000   4500";
        assert_eq!(ReceivedRecord::of_utf8(authority), None);

        let marc21 = Record {
            leader: *b"00000nam a2200000 a 4500",
            fields: vec![data(*b"245", &[(b'a', b"Dom Casmurro")])],
        };
        let received = ReceivedRecord::of_utf8(marc21.clone()).unwrap();
        assert_eq!(
            (received.record, received.original),
            (FoundRecord::Marc(marc21), None)
        );
    }

    #[test]
    fn a_bibframe_document_becomes_a_draft_that_keeps_it() {
        let document = include_bytes!("../tests/data/bibframe/book.rdf").to_vec();
        let received = ReceivedRecord::bibframe(document.clone()).unwrap();
        let draft = received.draft("sru:Exemplo").unwrap();
        assert_eq!(draft.summary.title, "O rio das águas claras : romance");
        assert_eq!(draft.summary.author.as_deref(), Some("Prado, Lia, 1950-"));
        assert_eq!(draft.summary.isbns, ["9780000000002"]);
        let new = approved(&draft).unwrap();
        assert_eq!(new.source, None);
        assert_eq!(new.instance.origin.as_deref(), Some("sru:Exemplo"));
        let original = new.instance.original.unwrap();
        assert_eq!(original.family, "BIBFRAME");
        assert_eq!(original.bytes, document);
        assert_eq!(ReceivedRecord::bibframe(b"<rdf".to_vec()), None);
    }
}
