// SPDX-License-Identifier: GPL-3.0-or-later
//! What the MARC21 exports say of a record about using its digital files
//! (docs/specs/repository/academic-output.md, items 3 and 11): `540` with the licence of its
//! published deposit, and `506` with the day it opens, while the record shows without it.
//! Both are derived at the boundary and never stored in the record.

use elzevir_domain::catalog::InstanceId;
use elzevir_marc::{Field, Record, Subfield, Tag};
use jiff::civil::Date;

use super::RecordSource;
use crate::catalog::CatalogReadError;
use crate::repository::Licence;

/// How `OpenAIRE` writes that a work is under embargo.
const EMBARGOED: &str = "info:eu-repo/semantics/embargoedAccess";
/// What `540 $a` says of all rights reserved, which has no short name.
const ALL_RIGHTS: &str = "All rights reserved";

/// The two of a record.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct UseTerms {
    licence: Option<Licence>,
    opens_on: Option<Date>,
}

/// The terms of `instance`.
pub(super) fn terms<S: RecordSource + ?Sized>(
    source: &S,
    instance: InstanceId,
) -> Result<UseTerms, CatalogReadError> {
    Ok(UseTerms {
        licence: source
            .deposit(instance)?
            .and_then(|deposit| deposit.licence),
        opens_on: source.opens_on(instance)?,
    })
}

impl UseTerms {
    pub(super) fn is_empty(self) -> bool {
        self == Self::default()
    }

    /// Puts the two in `record`, in tag order. One that is there already, from a record that
    /// came back from this catalog's export, is not written twice.
    pub(super) fn place(self, record: &mut Record) {
        if let Some(day) = self.opens_on {
            let day = day.strftime("%Y%m%d").to_string();
            put(record, *b"506", *b"1 ", &[(b'a', EMBARGOED), (b'g', &day)]);
        }
        if let Some(licence) = self.licence {
            match licence.address() {
                Some(address) => {
                    let name = licence.code();
                    let parts = [(b'a', name), (b'f', name), (b'2', "cc"), (b'u', address)];
                    put(record, *b"540", *b"  ", &parts);
                }
                None => put(record, *b"540", *b"  ", &[(b'a', ALL_RIGHTS)]),
            }
        }
    }
}

fn put(record: &mut Record, tag: [u8; 3], indicators: [u8; 2], parts: &[(u8, &str)]) {
    let subfields = parts.iter().map(|(code, value)| Subfield {
        code: *code,
        value: value.as_bytes().to_vec(),
    });
    let field = Field::Data {
        tag: Tag::new(tag),
        indicators,
        subfields: subfields.collect(),
    };
    record.fields.retain(|present| *present != field);
    let at = record
        .fields
        .iter()
        .position(|present| present.tag().as_bytes() > &tag)
        .unwrap_or(record.fields.len());
    record.fields.insert(at, field);
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    fn fields(record: &Record) -> Vec<String> {
        let line = |field: &Field| match field {
            Field::Data { tag, subfields, .. } => {
                let parts = subfields.iter().map(|part| {
                    let value = String::from_utf8_lossy(&part.value).into_owned();
                    format!("${}{value}", char::from(part.code))
                });
                let tag = String::from_utf8_lossy(tag.as_bytes()).into_owned();
                format!("{tag} {}", parts.collect::<String>())
            }
            Field::Control { .. } => String::new(),
        };
        record.fields.iter().map(line).collect()
    }

    fn empty() -> Record {
        Record {
            leader: *b"00000nam a2200000 a 4500",
            fields: Vec::new(),
        }
    }

    #[test]
    fn the_terms_are_written_once_in_tag_order() {
        let mut record = empty();
        put(&mut record, *b"245", *b"00", &[(b'a', "A thesis")]);
        put(
            &mut record,
            *b"856",
            *b"40",
            &[(b'u', "https://example.org")],
        );
        let terms = UseTerms {
            licence: Some(Licence::CcBy),
            opens_on: Some(date(2027, 3, 1)),
        };
        terms.place(&mut record);
        terms.place(&mut record);
        let expected = [
            "245 $aA thesis",
            "506 $ainfo:eu-repo/semantics/embargoedAccess$g20270301",
            "540 $aCC BY 4.0$fCC BY 4.0$2cc$uhttps://creativecommons.org/licenses/by/4.0/",
            "856 $uhttps://example.org",
        ];
        assert_eq!(fields(&record), expected);
    }

    #[test]
    fn all_rights_reserved_has_words_and_no_address() {
        let mut record = empty();
        let terms = UseTerms {
            licence: Some(Licence::AllRights),
            opens_on: None,
        };
        terms.place(&mut record);
        assert_eq!(fields(&record), ["540 $aAll rights reserved"]);
        assert!(UseTerms::default().is_empty());
    }
}
