// SPDX-License-Identifier: GPL-3.0-or-later
//! A thesis of the Work back to `502` (docs/specs/catalog/thesis.md).

use elzevir_domain::statement::{Resource, Statement, Value};
use elzevir_marc::Field;

use super::super::dissertation::{TAGS, of_field};
use super::super::titles::Owner;
use super::described::StatementFields;
use super::fields::data_field;

/// The thesis note.
pub(super) const THESES: StatementFields = StatementFields {
    tags: &TAGS,
    read: of_field,
    write: field_of,
    twins: &[],
};

/// The `502` of a thesis; `None` for any other statement, and for one that says nothing
/// this field has a place for.
fn field_of(owner: Owner, statement: &Statement) -> Option<Field> {
    let Value::Resource(thesis) = &statement.value else {
        return None;
    };
    if owner != Owner::Work || statement.property != "dissertation" {
        return None;
    }
    let mut subfields: Vec<(u8, &str)> = Vec::new();
    subfields.extend(thesis.label.as_deref().map(|note| (b'a', note)));
    for (code, property) in [
        (b'b', "degree"),
        (b'c', "grantingInstitution"),
        (b'd', "date"),
        (b'g', "note"),
        (b'o', "identifiedBy"),
    ] {
        // `$b`, `$c` and `$d` come once in the field.
        let most = if matches!(code, b'g' | b'o') {
            usize::MAX
        } else {
            1
        };
        subfields.extend(texts(thesis, property).take(most).map(|text| (code, text)));
    }
    (!subfields.is_empty()).then(|| data_field(*b"502", *b"  ", &subfields))
}

/// The texts of `property`, as literals or as the labels of resources.
fn texts<'a>(of: &'a Resource, property: &'a str) -> impl Iterator<Item = &'a str> {
    of.statements
        .iter()
        .filter(move |statement| statement.property == property)
        .filter_map(|statement| match &statement.value {
            Value::Literal { text, .. } => Some(text.as_str()),
            Value::Resource(resource) => resource.label.as_deref(),
            _ => None,
        })
}

#[cfg(test)]
mod tests {
    use elzevir_domain::statement::Description;
    use elzevir_marc::Record;

    use super::super::super::Marc;
    use super::super::super::dissertation::of_work;
    use super::super::described::write;
    use super::*;

    #[test]
    fn a_thesis_in_words_and_one_in_parts_come_back_as_they_were() {
        let fields = vec![
            data_field(
                *b"502",
                *b"  ",
                &[(
                    b'a',
                    "Tese (Doutorado em História) - Universidade Fictícia, 2009.",
                )],
            ),
            data_field(
                *b"502",
                *b"  ",
                &[
                    (b'b', "Mestrado em História"),
                    (b'c', "Universidade Fictícia"),
                    (b'd', "2005"),
                    (b'g', "Orientação: Ana Exemplo"),
                    (b'o', "T-17"),
                ],
            ),
        ];
        let source = Record {
            leader: *b"00000nam a2200000 i 4500",
            fields: fields.clone(),
        };
        let work = Description {
            classes: Vec::new(),
            statements: of_work(&Marc(&source)),
        };
        assert_eq!(work.statements.len(), 2);
        let mut out = Record {
            leader: source.leader,
            fields: Vec::new(),
        };
        write(&mut out, &THESES, &work, &Description::default(), None);
        assert_eq!(out.fields, fields);
    }
}
