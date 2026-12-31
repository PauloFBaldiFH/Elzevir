// SPDX-License-Identifier: GPL-3.0-or-later
//! Typed notes, custodial history and frequency back to `310`, `321` and the `5XX` fields
//! (bibframe-completo.md, item 29, part 5b).

use elzevir_domain::statement::{Statement, Value, is_content_warning, is_typed_note};
use elzevir_marc::Field;

use super::super::notes::{TAGS, former_status, note_code, of_field};
use super::super::titles::Owner;
use super::described::StatementFields;
use super::fields::data_field;

/// The fields of typed notes, custodial history and frequency.
pub(super) const NOTES: StatementFields = StatementFields {
    tags: &TAGS,
    read: of_field,
    write: field_of,
    twins: &[(*b"544", *b"581")],
};

/// The field one statement is written as; `None` for any other statement.
fn field_of(owner: Owner, statement: &Statement) -> Option<Field> {
    match (owner, &*statement.property, &statement.value) {
        (Owner::Instance, "frequency", Value::Resource(frequency)) => {
            let mut subfields = vec![(b'a', frequency.label.as_deref()?)];
            subfields.extend(frequency.statements.iter().find_map(|s| match &s.value {
                Value::Literal { text, .. } if s.property == "date" => Some((b'b', text.as_str())),
                _ => None,
            }));
            let former = frequency.statements.contains(&former_status());
            Some(data_field(
                if former { *b"321" } else { *b"310" },
                *b"  ",
                &subfields,
            ))
        }
        (Owner::Instance, "custodialHistory", Value::Literal { text, .. }) => {
            Some(data_field(*b"561", *b"  ", &[(b'a', text)]))
        }
        (_, "note", Value::Resource(note)) if is_content_warning(statement) => Some(data_field(
            *b"520",
            *b"4 ",
            &[(b'a', note.label.as_deref()?)],
        )),
        (_, "note", Value::Resource(note)) if is_typed_note(statement) => {
            let label = note.statements.iter().find_map(|s| match &s.value {
                Value::Literal { text, .. } if s.property == "noteType" => Some(text.as_str()),
                _ => None,
            })?;
            let (of, tag, first) = field_for(note_code(label)?)?;
            if of != owner {
                return None;
            }
            Some(data_field(
                tag,
                [first, b' '],
                &[(b'a', note.label.as_deref()?)],
            ))
        }
        _ => None,
    }
}

/// The entity, the tag and the first indicator of a note of `mnotetype` code `code`.
fn field_for(code: &str) -> Option<(Owner, [u8; 3], u8)> {
    let (tag, first) = match code {
        "with" => (*b"501", b' '),
        "biblio" => (*b"504", b' '),
        "refcitation" => (*b"510", b'3'),
        "report" => (*b"513", b' '),
        "issuance" => (*b"515", b' '),
        "computer" => (*b"516", b' '),
        "citeas" => (*b"524", b' '),
        "addphys" => (*b"530", b' '),
        "repro" => (*b"533", b' '),
        "orig" => (*b"534", b' '),
        "fundinfo" => (*b"536", b' '),
        "related" => (*b"544", b' '),
        "biogdata" => (*b"545", b'0'),
        "adminhist" => (*b"545", b'1'),
        "issuing" => (*b"550", b' '),
        "finding" => (*b"555", b'0'),
        "index" => (*b"555", b' '),
        "doc" => (*b"556", b' '),
        "binding" => (*b"563", b' '),
        "exhibit" => (*b"585", b' '),
        "descsource" => (*b"588", b' '),
        _ => {
            let (tag, first) = match code {
                "credits" => (*b"508", b' '),
                "participants" => (*b"511", b'0'),
                "suppl" => (*b"525", b' '),
                "lang" => (*b"546", b' '),
                "award" => (*b"586", b' '),
                "datasource" => (*b"587", b' '),
                "datanf" => (*b"587", b'0'),
                _ => return None,
            };
            return Some((Owner::Work, tag, first));
        }
    };
    Some((Owner::Instance, tag, first))
}

#[cfg(test)]
mod tests {
    use elzevir_domain::statement::Description;
    use elzevir_marc::Record;

    use super::super::super::Marc;
    use super::super::super::notes::{note, of_owner};
    use super::super::described::write;
    use super::*;

    #[test]
    fn every_typed_note_comes_back_from_the_field_it_is_written_to() {
        let codes = [
            "with",
            "biblio",
            "report",
            "issuance",
            "computer",
            "addphys",
            "repro",
            "orig",
            "fundinfo",
            "related",
            "biogdata",
            "adminhist",
            "issuing",
            "finding",
            "index",
            "doc",
            "exhibit",
            "descsource",
            "refcitation",
            "citeas",
            "binding",
        ];
        let of_work = [
            "lang",
            "credits",
            "participants",
            "suppl",
            "award",
            "datasource",
            "datanf",
        ];
        let instance = Description {
            classes: Vec::new(),
            statements: codes
                .iter()
                .map(|code| note(code, format!("Nota {code}.")))
                .collect(),
        };
        let work = Description {
            classes: Vec::new(),
            statements: of_work
                .iter()
                .map(|code| note(code, format!("Nota {code}.")))
                .collect(),
        };
        let mut out = Record {
            leader: *b"00000nam a2200000 i 4500",
            fields: Vec::new(),
        };
        write(&mut out, &NOTES, &work, &instance, None);
        assert_eq!(out.fields.len(), codes.len() + of_work.len());
        let marc = Marc(&out);
        for (owner, written) in [(Owner::Instance, &instance), (Owner::Work, &work)] {
            let mut back = of_owner(&marc, owner);
            back.sort_by_key(|statement| format!("{statement:?}"));
            let mut expected = written.statements.clone();
            expected.sort_by_key(|statement| format!("{statement:?}"));
            assert_eq!(back, expected);
        }
    }

    #[test]
    fn a_former_frequency_goes_back_to_321_and_the_current_one_to_310() {
        use elzevir_domain::statement::Resource;
        let frequency = |label: &str, former: bool| Statement {
            property: "frequency".to_owned(),
            value: Value::Resource(Resource {
                class: "Frequency".to_owned(),
                label: Some(label.to_owned()),
                statements: former.then(former_status).into_iter().collect(),
            }),
        };
        let instance = Description {
            classes: Vec::new(),
            statements: vec![frequency("Mensal", false), frequency("Bimestral", true)],
        };
        let mut out = Record {
            leader: *b"00000nas a2200000 i 4500",
            fields: Vec::new(),
        };
        write(&mut out, &NOTES, &Description::default(), &instance, None);
        let tags: Vec<[u8; 3]> = out
            .fields
            .iter()
            .map(|field| *field.tag().as_bytes())
            .collect();
        assert_eq!(tags, [*b"310", *b"321"]);
        assert_eq!(of_owner(&Marc(&out), Owner::Instance), instance.statements);
    }
}
