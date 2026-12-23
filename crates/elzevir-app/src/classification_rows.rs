// SPDX-License-Identifier: GPL-3.0-or-later
//! The Work's classifications as rows of the cataloguing form
//! (docs/specs/catalog/editing.md, items 49 and 50).
//!
//! The first row is the main classification: its number and scheme are the Work's own
//! fields, and what else its field said (the edition of the DDC, whether it is full or
//! abridged) stays in the statement that holds the rest of it, as import leaves it
//! (`marc_mapping::classification`). Every other row is one `bf:classification`
//! statement. A row shows what a cataloguer reads in the scheme's terms: the number, the
//! scheme, and for the DDC and the UDC their edition and whether it is full or abridged.
//! What a row does not show (an item part, the assigner) stays as it was.

use elzevir_domain::statement::{Resource, Statement, Value};
use serde::{Deserialize, Serialize};

use crate::catalog::{NewRecord, WorkChange};
use crate::editing::FieldError;

/// The schemes named by a subclass of `bf:Classification`, the ones MARC21 gives a field
/// of their own (`082`, `080`, `050`). Any other scheme is a plain `bf:Classification`
/// whose source names it, as `084 $2`.
const NAMED: [(&str, &str); 3] = [
    ("ddc", "ClassificationDdc"),
    ("udc", "ClassificationUdc"),
    ("lcc", "ClassificationLcc"),
];

/// The schemes whose source is their edition (`$2` of `082` and `080`) and that are full
/// or abridged (their first indicator).
const EDITIONED: [&str; 2] = ["ddc", "udc"];

/// Whether a DDC or UDC number is of the full or the abridged edition (`bf:edition`).
const VERSIONS: [&str; 2] = ["full", "abridged"];

/// The message of a row that cannot be stored.
const REFUSED: &str = "edit-error-classification";

/// One classification as the form shows and sends it; an empty cell is `None`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ClassificationRow {
    /// The number (`bf:classificationPortion`).
    pub number: Option<String>,
    /// The scheme's code: `ddc`, `udc`, `lcc`, or another source code.
    pub scheme: Option<String>,
    /// The edition of the DDC or the UDC, such as `23`.
    pub edition: Option<String>,
    /// `full` or `abridged`, for the DDC or the UDC.
    pub version: Option<String>,
    /// The stored classification the row was drawn from, as JSON.
    pub kept: Option<String>,
}

/// The rows of the Work's classifications: the main one first, then the others in order.
#[must_use]
pub fn rows_of(record: &NewRecord) -> Vec<ClassificationRow> {
    let stored: Vec<&Resource> = classifications(&record.work_description.statements).collect();
    let scheme = record.classification_scheme.as_deref();
    let rest = record.classification.as_ref().and_then(|_| {
        stored
            .iter()
            .position(|resource| is_rest_of(resource, scheme))
    });
    let mut rows = Vec::new();
    if let Some(number) = &record.classification {
        let mut row = rest
            .and_then(|at| stored.get(at))
            .map_or_else(ClassificationRow::default, |resource| row_of(resource));
        row.number = Some(number.clone());
        row.scheme.clone_from(&record.classification_scheme);
        if !is_editioned(scheme) {
            row.edition = None;
            row.version = None;
        }
        rows.push(row);
    }
    for (at, resource) in stored.iter().enumerate() {
        if Some(at) != rest {
            rows.push(row_of(resource));
        }
    }
    rows
}

/// The changes that store `rows`: the main number and scheme, and the classification
/// statements.
///
/// # Errors
///
/// The classification field, when a row cannot be read.
pub fn changes_of(rows: &[ClassificationRow]) -> Result<[WorkChange; 2], FieldError> {
    let refused = FieldError {
        field: "classification",
        message_key: REFUSED,
    };
    let mut main = None;
    let mut statements = Vec::new();
    for row in rows.iter().map(trimmed) {
        let Some(number) = row.number.clone() else {
            continue;
        };
        if row
            .version
            .as_deref()
            .is_some_and(|version| !VERSIONS.contains(&version))
        {
            return Err(refused);
        }
        let mut resource = resource_of(&row, &number).map_err(|()| refused)?;
        if main.is_none() {
            main = Some((number, row.scheme.clone()));
            // The main number is the Work's own; its statement keeps the rest, if any.
            if let Some(first) = resource
                .statements
                .iter()
                .position(|s| s.property == "classificationPortion")
            {
                resource.statements.remove(first);
            }
            if resource.statements.is_empty() {
                continue;
            }
        }
        statements.push(Statement {
            property: "classification".to_owned(),
            value: Value::Resource(resource),
        });
    }
    let (number, scheme) = main.map_or((None, None), |(number, scheme)| (Some(number), scheme));
    Ok([
        WorkChange::Classification { number, scheme },
        WorkChange::Statements {
            property: "classification".to_owned(),
            statements,
        },
    ])
}

/// Include repeated numbers inside a single classification, even those
/// retained behind the editable row.
pub(crate) fn numbers(record: &NewRecord, scheme: &str) -> std::collections::BTreeSet<String> {
    let mut values = std::collections::BTreeSet::new();
    if (scheme == "primary" || record.classification_scheme.as_deref() == Some(scheme))
        && let Some(value) = &record.classification
    {
        values.insert(value.trim().to_owned());
    }
    if scheme != "primary" {
        for resource in classifications(&record.work_description.statements)
            .filter(|r| scheme_of(r) == Some(scheme))
        {
            for s in &resource.statements {
                if s.property == "classificationPortion"
                    && let Value::Literal { text, .. } = &s.value
                {
                    values.insert(text.trim().to_owned());
                }
            }
        }
    }
    values.remove("");
    values
}

/// The book number recorded with the class number `class` of `scheme` (`bf:itemPortion`,
/// `$b` of `050`), the first one when several classifications have that class.
pub(crate) fn book_number<'a>(record: &'a NewRecord, scheme: &str, class: &str) -> Option<&'a str> {
    let main = record.classification_scheme.as_deref() == Some(scheme)
        && record.classification.as_deref().map(str::trim) == Some(class);
    classifications(&record.work_description.statements)
        .filter(|resource| match number_of(resource) {
            Some(number) => scheme_of(resource) == Some(scheme) && number.trim() == class,
            // What the main classification says besides its number.
            None => main && is_rest_of(resource, Some(scheme)),
        })
        .find_map(|resource| literal(resource, "itemPortion"))
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

/// The scheme a profile's choice means for this record: `primary` is the scheme of the
/// main classification, which may be missing.
pub(crate) fn scheme_code<'a>(record: &'a NewRecord, scheme: &'a str) -> Option<&'a str> {
    if scheme == "primary" {
        record.classification_scheme.as_deref()
    } else {
        Some(scheme)
    }
}

fn classifications(statements: &[Statement]) -> impl Iterator<Item = &Resource> {
    statements
        .iter()
        .filter(|s| s.property == "classification")
        .filter_map(|s| match &s.value {
            Value::Resource(resource) => Some(resource),
            _ => None,
        })
}

/// Whether `resource` holds the rest of the main classification of `scheme`: of its
/// class, without a number, and for another scheme named by it (as the MARC way back
/// finds it).
fn is_rest_of(resource: &Resource, scheme: Option<&str>) -> bool {
    let class = class_of(scheme);
    resource.class == class
        && number_of(resource).is_none()
        && (class != "Classification" || source_of(resource) == scheme)
}

fn row_of(resource: &Resource) -> ClassificationRow {
    let scheme = scheme_of(resource);
    let editioned = is_editioned(scheme);
    ClassificationRow {
        number: number_of(resource).map(str::to_owned),
        scheme: scheme.map(str::to_owned),
        edition: source_of(resource).filter(|_| editioned).map(str::to_owned),
        version: literal(resource, "edition")
            .filter(|_| editioned)
            .map(str::to_owned),
        // A resource serializes; an error would only drop what the row keeps.
        kept: serde_json::to_string(resource).ok(),
    }
}

/// The classification a row stores: the one it was drawn from with the row's number,
/// scheme, edition and version in place, the rest as it was.
fn resource_of(row: &ClassificationRow, number: &str) -> Result<Resource, ()> {
    let kept: Option<Resource> = match row.kept.as_deref() {
        None => None,
        Some(json) => Some(serde_json::from_str(json).map_err(drop)?),
    };
    let scheme = row.scheme.as_deref();
    let class = class_of(scheme);
    let mut statements = match kept {
        // A classification of another scheme loses what only that scheme meant.
        Some(kept) if kept.class == class => kept.statements,
        Some(kept) => kept
            .statements
            .into_iter()
            .filter(|s| !matches!(s.property.as_str(), "source" | "edition"))
            .collect(),
        None => Vec::new(),
    };
    match statements
        .iter_mut()
        .find(|s| s.property == "classificationPortion")
    {
        Some(first) => first.value = text(number),
        None => statements.insert(0, literal_statement("classificationPortion", number)),
    }
    if class == "Classification" {
        set_source(&mut statements, scheme);
    } else if is_editioned(scheme) {
        set_source(&mut statements, row.edition.as_deref());
        set(&mut statements, "edition", row.version.as_deref(), text);
    }
    Ok(Resource {
        class: class.to_owned(),
        label: None,
        statements,
    })
}

/// Puts `code` in the first source, adds one, or takes the first away.
fn set_source(statements: &mut Vec<Statement>, code: Option<&str>) {
    set(statements, "source", code, |code| {
        Value::Resource(Resource {
            class: "Source".to_owned(),
            label: None,
            statements: vec![literal_statement("code", code)],
        })
    });
}

/// Sets the first statement of `property` to `value`, adds it, or takes it away.
fn set(
    statements: &mut Vec<Statement>,
    property: &str,
    value: Option<&str>,
    made: fn(&str) -> Value,
) {
    let at = statements.iter().position(|s| s.property == property);
    match (at, value) {
        (Some(at), Some(value)) => {
            if let Some(statement) = statements.get_mut(at) {
                statement.value = made(value);
            }
        }
        (Some(at), None) => {
            statements.remove(at);
        }
        (None, Some(value)) => statements.push(Statement {
            property: property.to_owned(),
            value: made(value),
        }),
        (None, None) => {}
    }
}

fn class_of(scheme: Option<&str>) -> &'static str {
    match scheme {
        // A number without a scheme is a DDC number, as the MARC way back writes it.
        None => "ClassificationDdc",
        Some(code) => NAMED
            .iter()
            .find(|(named, _)| *named == code)
            .map_or("Classification", |(_, class)| class),
    }
}

/// The scheme of a stored classification: by its class, or the code of its source.
fn scheme_of(resource: &Resource) -> Option<&str> {
    match resource.class.as_str() {
        "ClassificationDdc" => Some("ddc"),
        "ClassificationUdc" => Some("udc"),
        "ClassificationLcc" => Some("lcc"),
        "ClassificationNlm" => Some("nlm"),
        _ => source_of(resource),
    }
}

fn is_editioned(scheme: Option<&str>) -> bool {
    scheme.is_some_and(|scheme| EDITIONED.contains(&scheme))
}

fn number_of(resource: &Resource) -> Option<&str> {
    literal(resource, "classificationPortion")
}

fn literal<'a>(resource: &'a Resource, property: &str) -> Option<&'a str> {
    resource
        .statements
        .iter()
        .filter(|s| s.property == property)
        .find_map(|s| match &s.value {
            Value::Literal { text, .. } => Some(text.as_str()),
            _ => None,
        })
}

/// The code of the first source of a classification.
fn source_of(resource: &Resource) -> Option<&str> {
    resource
        .statements
        .iter()
        .filter(|s| s.property == "source")
        .find_map(|s| match &s.value {
            Value::Resource(source) => literal(source, "code"),
            _ => None,
        })
}

fn text(value: &str) -> Value {
    Value::Literal {
        text: value.to_owned(),
        language: None,
    }
}

fn literal_statement(property: &str, value: &str) -> Statement {
    Statement {
        property: property.to_owned(),
        value: text(value),
    }
}

/// The cells of a row, trimmed, an empty one as `None`.
fn trimmed(row: &ClassificationRow) -> ClassificationRow {
    let cell = |value: &Option<String>| {
        value
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    ClassificationRow {
        number: cell(&row.number),
        scheme: cell(&row.scheme),
        edition: cell(&row.edition),
        version: cell(&row.version),
        kept: cell(&row.kept),
    }
}

#[cfg(test)]
mod tests {
    use elzevir_marc::{Field, Record, Subfield, Tag};

    use super::*;
    use crate::marc_mapping::marc_to_bibframe;

    fn field(tag: [u8; 3], indicators: [u8; 2], subfields: &[(u8, &str)]) -> Field {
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

    fn imported(fields: Vec<Field>) -> NewRecord {
        let mut fields = fields;
        fields.push(field(*b"245", *b"00", &[(b'a', "Política")]));
        let record = Record {
            leader: *b"00000nam a2200000 a 4500",
            fields,
        };
        marc_to_bibframe(&record, None).unwrap()
    }

    fn applied(record: &NewRecord, rows: &[ClassificationRow]) -> NewRecord {
        let mut out = record.clone();
        for change in changes_of(rows).unwrap() {
            match change {
                WorkChange::Classification { number, scheme } => {
                    out.classification = number;
                    out.classification_scheme = scheme;
                }
                WorkChange::Statements { statements, .. } => {
                    out.work_description
                        .statements
                        .retain(|s| s.property != "classification");
                    out.work_description.statements.extend(statements);
                }
                _ => {}
            }
        }
        out
    }

    fn row(
        number: &str,
        scheme: &str,
        edition: Option<&str>,
        version: Option<&str>,
    ) -> ClassificationRow {
        ClassificationRow {
            number: Some(number.to_owned()),
            scheme: Some(scheme.to_owned()),
            edition: edition.map(str::to_owned),
            version: version.map(str::to_owned),
            kept: None,
        }
    }

    fn cells(rows: &[ClassificationRow]) -> Vec<ClassificationRow> {
        rows.iter()
            .map(|row| ClassificationRow {
                kept: None,
                ..row.clone()
            })
            .collect()
    }

    #[test]
    fn profile_can_choose_between_repeated_secondary_classifications() {
        let book = imported(vec![
            field(*b"082", *b"04", &[(b'a', "020")]),
            field(*b"080", *b"  ", &[(b'a', "94(81/83)"), (b'a', "94(44)")]),
        ]);
        assert_eq!(
            numbers(&book, "primary").into_iter().collect::<Vec<_>>(),
            ["020"]
        );
        let p = crate::call_number::Profile {
            scheme: "udc".into(),
            layout: "{class}".into(),
            ..Default::default()
        };
        assert!(
            matches!(p.prepare(&book,None,""),Err(crate::call_number::Issue::Choose(v)) if v.len()==2)
        );
        assert_eq!(
            p.prepare(&book, None, "94(81/83)")
                .unwrap()
                .compose("", "", "")
                .unwrap(),
            "94(81/83)"
        );
    }

    #[test]
    fn rows_name_the_number_scheme_edition_and_version() {
        let record = imported(vec![
            field(*b"050", *b" 0", &[(b'a', "JC423"), (b'b', ".B6")]),
            field(*b"080", *b"  ", &[(b'a', "316.7"), (b'2', "1987")]),
            field(*b"082", *b"14", &[(b'a', "320.5"), (b'2', "23")]),
            field(*b"084", *b"  ", &[(b'a', "340.08"), (b'2', "cddir")]),
        ]);
        let rows = rows_of(&record);
        assert_eq!(
            cells(&rows),
            [
                row("320.5", "ddc", Some("23"), Some("abridged")),
                row("JC423", "lcc", None, None),
                row("316.7", "udc", Some("1987"), None),
                row("340.08", "cddir", None, None),
            ]
        );
        // Rows sent back as they were store the same classifications.
        let back = applied(&record, &rows);
        assert_eq!(back.classification, record.classification);
        assert_eq!(back.classification_scheme, record.classification_scheme);
        let mut stored: Vec<_> = record.work_description.statements.clone();
        let mut again: Vec<_> = back.work_description.statements.clone();
        stored.sort_by_key(|s| format!("{s:?}"));
        again.sort_by_key(|s| format!("{s:?}"));
        assert_eq!(again, stored);
    }

    #[test]
    fn an_edited_row_keeps_what_it_does_not_show() {
        let record = imported(vec![
            field(*b"082", *b"00", &[(b'a', "320.5"), (b'2', "22")]),
            field(*b"050", *b" 0", &[(b'a', "JC423"), (b'b', ".B6")]),
        ]);
        let mut rows = rows_of(&record);
        rows[0].edition = Some("23".to_owned());
        rows[0].version = Some("abridged".to_owned());
        rows[1].number = Some("JC425".to_owned());
        let back = applied(&record, &rows);
        assert_eq!(cells(&rows_of(&back)), cells(&rows));
        // The LC assigner of the 082 and the item part of the 050 stay.
        let resources: Vec<&Resource> =
            classifications(&back.work_description.statements).collect();
        assert!(
            resources[0]
                .statements
                .iter()
                .any(|s| s.property == "assigner")
        );
        assert!(
            resources[1]
                .statements
                .iter()
                .any(|s| s.property == "itemPortion")
        );
    }

    #[test]
    fn another_scheme_drops_what_only_the_old_one_meant() {
        let record = imported(vec![field(
            *b"082",
            *b"04",
            &[(b'a', "320.5"), (b'2', "23")],
        )]);
        let mut rows = rows_of(&record);
        rows[0].scheme = Some("cddir".to_owned());
        let back = applied(&record, &rows);
        assert_eq!(cells(&rows_of(&back)), [row("320.5", "cddir", None, None)]);
        // A new row of the UDC, and removing the main one makes it the main.
        let rows = [row("316.7", "udc", Some("1987"), Some("full"))];
        let back = applied(&record, &rows);
        assert_eq!(back.classification.as_deref(), Some("316.7"));
        assert_eq!(cells(&rows_of(&back)), rows);
    }

    #[test]
    fn a_row_without_a_number_is_not_stored_and_a_wrong_version_is_refused() {
        let [main, statements] = changes_of(&[ClassificationRow::default()]).unwrap();
        assert_eq!(
            main,
            WorkChange::Classification {
                number: None,
                scheme: None
            }
        );
        assert_eq!(
            statements,
            WorkChange::Statements {
                property: "classification".to_owned(),
                statements: Vec::new()
            }
        );
        let refused = changes_of(&[row("320.5", "ddc", None, Some("short"))]);
        assert_eq!(refused.unwrap_err().message_key, REFUSED);
    }
}
