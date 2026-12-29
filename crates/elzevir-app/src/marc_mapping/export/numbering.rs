// SPDX-License-Identifier: GPL-3.0-or-later
//! The first and last issue and the numbering notes back to `362`, as LC's reverse
//! conversion writes them (`bibframe2marc`, `06-3XX.xml` and `07-5XX.xml`;
//! complete-bibframe.md, item 29, part 10.2a).

use elzevir_domain::statement::Description;
use elzevir_marc::{Field, Record};

use super::super::numbering::{Numbering, TAG, of_description, of_field};
use super::fields::data_field;
use super::{mapped_many, renamed};

/// Rewrites the `362` fields when what the Instance says differs from `before`; a field
/// whose statements did not change is kept as it was.
pub(super) fn write(out: &mut Record, instance: &Description, before: Option<&Description>) {
    let wanted = of_description(instance);
    if before.is_some_and(|before| of_description(before) == wanted) {
        return;
    }
    let current = mapped_many(out, &[&TAG], |_, field| of_field(field));
    renamed::rebuild(out, &current, &wanted, field_of, |_, _, _| None);
}

/// A first and last issue as a formatted `362 0#` joined by a hyphen, open when the last
/// is not known; a note as an unformatted `362 1#`.
fn field_of(numbering: &Numbering) -> Field {
    match numbering {
        Numbering::Issues { first, last } => {
            let text = format!(
                "{}-{}",
                first.as_deref().unwrap_or_default(),
                last.as_deref().unwrap_or_default()
            );
            data_field(TAG, *b"0 ", &[(b'a', &text)])
        }
        Numbering::Note(text) => data_field(TAG, *b"1 ", &[(b'a', text)]),
    }
}

#[cfg(test)]
mod tests {
    use elzevir_marc::{Subfield, Tag};

    use super::super::super::Marc;
    use super::super::super::numbering::{of_instance, statements};
    use super::*;

    fn record(fields: &[([u8; 2], &str)]) -> Record {
        Record {
            leader: *b"00000nas a2200000 i 4500",
            fields: fields
                .iter()
                .map(|(indicators, text)| data_field(TAG, *indicators, &[(b'a', text)]))
                .collect(),
        }
    }

    fn texts(record: &Record) -> Vec<String> {
        record
            .fields
            .iter()
            .filter_map(|field| match field {
                Field::Data {
                    tag,
                    indicators,
                    subfields,
                } if *tag == Tag::new(TAG) => Some(format!(
                    "{}{}",
                    String::from_utf8_lossy(indicators),
                    subfields
                        .iter()
                        .map(|Subfield { value, .. }| String::from_utf8_lossy(value))
                        .collect::<String>()
                )),
                _ => None,
            })
            .collect()
    }

    fn described(record: &Record) -> Description {
        Description {
            classes: Vec::new(),
            statements: of_instance(&Marc(record)),
        }
    }

    #[test]
    fn an_unchanged_field_is_kept_as_written() {
        let source = record(&[(*b"0 ", "Vol.1,n.1(jan./mar.1997)-    . -")]);
        let instance = described(&source);
        let mut out = source.clone();
        write(&mut out, &instance, None);
        assert_eq!(texts(&out), ["0 Vol.1,n.1(jan./mar.1997)-    . -"]);
    }

    #[test]
    fn each_statement_goes_back_to_its_field() {
        let instance = Description {
            classes: Vec::new(),
            statements: statements(&[
                Numbering::Issues {
                    first: Some("v. 1 (1999)".to_owned()),
                    last: Some("v. 3 (2001)".to_owned()),
                },
                Numbering::Issues {
                    first: Some("v. 4 (2002)".to_owned()),
                    last: None,
                },
                Numbering::Note("Suspended 1990-1992.".to_owned()),
            ]),
        };
        let mut out = record(&[(*b"0 ", "v. 1 (1999)-")]);
        let before = described(&out);
        write(&mut out, &instance, Some(&before));
        assert_eq!(
            texts(&out),
            [
                "0 v. 1 (1999)-v. 3 (2001)",
                "0 v. 4 (2002)-",
                "1 Suspended 1990-1992."
            ]
        );
        // Read again, the fields say what the Instance said.
        assert_eq!(described(&out), instance);
        // Nothing changed since: nothing is written.
        let mut again = out.clone();
        write(&mut again, &instance, Some(&instance));
        assert_eq!(again, out);
    }
}
