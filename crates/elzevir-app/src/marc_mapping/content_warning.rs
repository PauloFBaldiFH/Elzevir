// SPDX-License-Identifier: GPL-3.0-or-later
//! The field where the library's files keep content warnings, read as MARC21's own content
//! advice, `520` with first indicator 4 (docs/specs/catalog/marc21-mapping.md, "Content
//! warnings").

use elzevir_marc::{Field, Record, Tag};

/// The tag of the field the library chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WarningField([u8; 3]);

impl WarningField {
    /// The field of a tag as written: three digits, of a field with subfields.
    #[must_use]
    pub fn read(tag: &str) -> Option<Self> {
        let tag = <[u8; 3]>::try_from(tag.trim().as_bytes()).ok()?;
        (tag.iter().all(u8::is_ascii_digit) && tag >= *b"010").then_some(Self(tag))
    }

    /// Moves the content warnings of `source` to where MARC21 has content advice in
    /// `record`, which is `source` itself or its projection to MARC21. In `520` the
    /// indicator already tells a warning from a summary, so nothing moves.
    ///
    /// Koha: the `content-warning` template of `MARC21slimUtils.xsl`, which shows every
    /// field of the tag, `$a` and then the rest.
    pub fn follow(self, source: &Record, record: &mut Record) {
        if self.0 == *b"520" {
            return;
        }
        let is_field = |field: &Field| *field.tag().as_bytes() == self.0;
        let warnings: Vec<Field> = source
            .fields
            .iter()
            .filter(|field| is_field(field))
            .filter_map(|field| match field {
                Field::Data { subfields, .. } => Some(Field::Data {
                    tag: Tag::new(*b"520"),
                    indicators: *b"4 ",
                    subfields: subfields.clone(),
                }),
                Field::Control { .. } => None,
            })
            // A file this library exported says the warning in both fields.
            .filter(|warning| !source.fields.contains(warning))
            .collect();
        record.fields.retain(|field| !is_field(field));
        record.fields.extend(warnings);
    }
}

#[cfg(test)]
mod tests {
    use elzevir_marc::Subfield;

    use super::super::marc_to_bibframe;
    use super::*;
    use crate::description::content_warnings;

    fn field(tag: [u8; 3], indicators: [u8; 2], text: &str) -> Field {
        Field::Data {
            tag: Tag::new(tag),
            indicators,
            subfields: vec![Subfield {
                code: b'a',
                value: text.as_bytes().to_vec(),
            }],
        }
    }

    fn record(fields: Vec<Field>) -> Record {
        let mut all = vec![field(*b"245", *b"00", "Um livro")];
        all.extend(fields);
        Record {
            leader: *b"00000nam a2200000 i 4500",
            fields: all,
        }
    }

    #[test]
    fn a_tag_is_three_digits_of_a_field_with_subfields() {
        for (tag, read) in [
            ("590", true),
            (" 584 ", true),
            ("008", false),
            ("59", false),
            ("59x", false),
            ("", false),
        ] {
            assert_eq!(WarningField::read(tag).is_some(), read, "{tag}");
        }
    }

    #[test]
    fn content_advice_and_the_field_of_the_library_warn_and_the_summary_stays() {
        let source = record(vec![
            field(*b"520", *b"4 ", "Cenas de violência."),
            field(*b"520", *b"  ", "Uma família no sertão."),
            field(*b"590", *b"  ", "Linguagem ofensiva."),
        ]);
        let read = |field: Option<&str>| {
            let mut followed = source.clone();
            if let Some(field) = field {
                WarningField::read(field)
                    .unwrap()
                    .follow(&source, &mut followed);
            }
            marc_to_bibframe(&followed, None).unwrap()
        };
        let plain = read(None);
        assert_eq!(plain.summary.as_deref(), Some("Uma família no sertão."));
        assert_eq!(
            content_warnings(&[&plain.work_description]),
            ["Cenas de violência."]
        );
        assert_eq!(plain.instance.notes.len(), 1);

        let chosen = read(Some("590"));
        assert_eq!(chosen.summary, plain.summary);
        assert_eq!(
            content_warnings(&[&chosen.work_description]),
            ["Cenas de violência.", "Linguagem ofensiva."]
        );
        // It is no local note as well.
        assert!(chosen.instance.notes.is_empty());
        assert_eq!(read(Some("520")), plain);
    }

    #[test]
    fn a_warning_said_in_both_fields_comes_once() {
        let source = record(vec![
            field(*b"520", *b"4 ", "Suicídio."),
            field(*b"584", *b"  ", "Suicídio."),
        ]);
        let mut followed = source.clone();
        WarningField::read("584")
            .unwrap()
            .follow(&source, &mut followed);
        let read = marc_to_bibframe(&followed, None).unwrap();
        assert_eq!(content_warnings(&[&read.work_description]), ["Suicídio."]);
    }
}
