// SPDX-License-Identifier: GPL-3.0-or-later
//! The cancelled and wrong numbers back to `020 $z`, `022 $y` and `$z`
//! (docs/specs/catalog/cancelled-numbers.md, item 3). They share their fields with the
//! right numbers, so only their subfields change.

use elzevir_domain::statement::{Description, Statement};
use elzevir_marc::{Field, Record};

use super::super::cancelled::{of_subfield, place_of};
use super::fields::{data_field, insert_in_tag_order};

/// Takes out the numbers of `before` that `instance` no longer has, and writes the ones that
/// `out` does not have, each in a field of its own.
pub(super) fn write(out: &mut Record, instance: &Description, before: Option<&Description>) {
    let numbers = |description: &Description| -> Vec<Statement> {
        let all = description.statements.iter();
        all.filter(|statement| place_of(statement).is_some())
            .cloned()
            .collect()
    };
    let wanted = numbers(instance);
    let known = before.map(numbers).unwrap_or_default();
    let mut missing = wanted.clone();
    out.fields.retain_mut(|field| {
        let Field::Data { tag, subfields, .. } = field else {
            return true;
        };
        let tag = *tag.as_bytes();
        let held = subfields.len();
        subfields.retain(|subfield| {
            let Some(said) = of_subfield(tag, subfield.code, &subfield.value) else {
                return true;
            };
            if let Some(at) = missing.iter().position(|one| *one == said) {
                missing.remove(at);
                return true;
            }
            !known.contains(&said)
        });
        // A field that had only the numbers taken out goes with them.
        !subfields.is_empty() || held == 0
    });
    let added = missing
        .iter()
        .filter_map(place_of)
        .map(|(tag, code, number)| data_field(tag, *b"  ", &[(code, number)]))
        .collect();
    insert_in_tag_order(out, added);
}

#[cfg(test)]
mod tests {
    use elzevir_domain::catalog::IdentifierKind;

    use super::super::super::Marc;
    use super::super::super::cancelled::{cancelled_numbers, of_instance};
    use super::*;

    fn record(fields: Vec<Field>) -> Record {
        Record {
            leader: *b"00000nam a2200000 i 4500",
            fields,
        }
    }

    fn read(record: &Record) -> Description {
        Description {
            classes: Vec::new(),
            statements: of_instance(&Marc(record)),
        }
    }

    #[test]
    fn cancelled_numbers_are_read_and_written_beside_the_right_ones() {
        let source = record(vec![
            data_field(
                *b"020",
                *b"  ",
                &[(b'a', "9780804429573"), (b'z', "0804429570")],
            ),
            data_field(*b"022", *b"  ", &[(b'y', "0378-5956"), (b'z', "0378-5950")]),
        ]);
        let all = read(&source);
        assert_eq!(
            cancelled_numbers(&all),
            [
                (IdentifierKind::Isbn, "0804429570".to_owned()),
                (IdentifierKind::Issn, "0378-5956".to_owned()),
                (IdentifierKind::Issn, "0378-5950".to_owned()),
            ]
        );
        // Nothing changed, nothing is written; a new record gets each in its field.
        let mut out = source.clone();
        write(&mut out, &all, Some(&all));
        assert_eq!(out, source);
        let mut new = record(Vec::new());
        write(&mut new, &all, None);
        assert_eq!(read(&new), all);

        // One taken out and one added; the right number stays.
        let mut changed = all.clone();
        changed.statements.truncate(1);
        changed
            .statements
            .extend(of_subfield(*b"020", b'z', b"0804429571"));
        write(&mut out, &changed, Some(&all));
        assert_eq!(
            out.fields,
            [
                source.fields[0].clone(),
                data_field(*b"020", *b"  ", &[(b'z', "0804429571")]),
            ]
        );
    }

    #[test]
    fn a_number_the_model_never_read_stays_in_the_record() {
        let source = record(vec![data_field(*b"020", *b"  ", &[(b'z', "0804429570")])]);
        let mut out = source.clone();
        write(&mut out, &read(&record(Vec::new())), None);
        assert_eq!(out, source);
    }
}
