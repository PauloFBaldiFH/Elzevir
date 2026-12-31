// SPDX-License-Identifier: GPL-3.0-or-later
//! One BIBFRAME property of an entity as rows of the cataloguing form
//! (docs/specs/catalog/complete-bibframe.md, items 24 to 26, and editing.md, items 57
//! to 59).
//!
//! Every property gets the same few cells: a literal is a text and its language; any
//! other value is a concept of the property's vocabulary, an IRI, or a resource named by
//! its label. Each row also carries the stored value it was drawn from, so a row left as
//! it was keeps what the cells do not show (a resource's own statements, an entity of
//! the catalogue).

use elzevir_data::bibframe::{self, Class, Property, PropertyKind};
use elzevir_data::vocabulary;
use elzevir_domain::statement::{self, EntityKind, Resource, Statement, StatementRefusal, Value};
use serde::{Deserialize, Serialize};

use crate::editing::FieldError;

/// The message of a property whose rows cannot be stored, when no other says what is wrong.
const REFUSED: &str = "edit-error-statement";
/// The row has a value and not the kind of thing it is (editing.md, item 59b).
const NO_CLASS: &str = "edit-error-row-class";
/// The kind of number was chosen, and the number is missing.
const NO_NUMBER: &str = "edit-error-row-number";
/// A number of `bf:Local` with no `bf:source`: nothing says whose number it is.
const NO_SOURCE: &str = "edit-error-row-source";
/// The activity has neither place, nor agent, nor date.
const NO_PROVISION: &str = "edit-error-row-provision";
/// A note without a type, which has its own field.
const NO_NOTE_TYPE: &str = "edit-error-row-note-type";
/// A text where only an address is taken.
const ONLY_ADDRESS: &str = "edit-error-row-only-address";
/// An address that is not `http://` or `https://`.
const BAD_ADDRESS: &str = "edit-error-row-address";

/// The class a new resource takes where the property names none the form can use.
const NEW_CLASSES: &[(&str, &str)] = &[
    // Only a variant title can be a statement: the preferred one has its own field.
    ("title", "VariantTitle"),
    ("subject", "Topic"),
    ("originPlace", "Place"),
];

/// One row as the form shows and sends it; an empty cell is `None`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StatementRow {
    /// A literal's text, or a resource's label.
    pub text: Option<String>,
    /// A literal's language tag.
    pub language: Option<String>,
    /// The kind of resource, for a property that [`class_choices`] gives a choice.
    pub class: Option<String>,
    /// A concept, as `scheme/code`.
    pub concept: Option<String>,
    /// An outside resource.
    pub iri: Option<String>,
    /// A resource's own statements, as the form's detail lines give them (editing.md,
    /// item 57).
    pub details: Option<Vec<Statement>>,
    /// The stored value the row was drawn from, as JSON.
    pub kept: Option<String>,
}

/// Every row of one property, as one change of an edit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatementRows {
    /// The property's local name.
    pub property: String,
    /// Its rows, in order.
    pub rows: Vec<StatementRow>,
}

/// Why the rows of a property were refused, and which of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RowRefused {
    /// The field and the reason.
    pub error: FieldError,
    /// The row, from 0; none when the refusal is of the whole field.
    pub row: Option<usize>,
    /// The entity the rows are of: a new family sends a Work and an Instance, which both
    /// have fields such as `identifiedBy`.
    pub entity: Option<EntityKind>,
}

impl From<FieldError> for RowRefused {
    fn from(error: FieldError) -> Self {
        Self {
            error,
            row: None,
            entity: None,
        }
    }
}

/// The classes a new row of `property` of an entity of `kind` chooses from (editing.md,
/// item 59a): a provision activity and an identifier say nothing without one. Empty for a
/// property whose resources have one class.
#[must_use]
pub fn class_choices(kind: EntityKind, property: &str) -> Vec<&'static Class> {
    match property {
        "provisionActivity" => statement::OTHER_PROVISIONS
            .iter()
            .filter_map(|name| bibframe::class(name))
            .collect(),
        "identifiedBy" => bibframe::classes()
            .iter()
            .filter(|class| {
                statement::is_other_identifier_class(kind, class.name)
                    // With its source, `bf:Local` is a statement of an Instance too.
                    || (kind == EntityKind::Instance && class.name == "Local")
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Whether the values of `property` are literals rather than resources.
#[must_use]
pub fn is_literal(property: &Property) -> bool {
    property.kind == PropertyKind::Datatype
}

/// Whether `property` relates two resources: `bf:relatedTo` or one of its
/// sub-properties, at any depth.
#[must_use]
pub fn is_relation(property: &Property) -> bool {
    let mut level = vec![property.name];
    // The hierarchy is a few levels deep; the bound stops a cycle in a broken file.
    for _ in 0..bibframe::properties().len() {
        if level
            .iter()
            .any(|name| matches!(*name, "relatedTo" | "relation"))
        {
            return true;
        }
        level = level
            .iter()
            .filter_map(|name| bibframe::property(name))
            .flat_map(|property| property.super_properties.iter().copied())
            .collect();
        if level.is_empty() {
            break;
        }
    }
    false
}

/// The row that shows `value`, carrying it.
#[must_use]
pub fn row_of(value: &Value) -> StatementRow {
    let mut row = cells_of(value);
    // A value serializes; an error would only drop what the row keeps.
    row.kept = serde_json::to_string(value).ok();
    row
}

fn cells_of(value: &Value) -> StatementRow {
    let mut row = StatementRow::default();
    match value {
        Value::Literal { text, language } => {
            row.text = Some(text.clone());
            row.language.clone_from(language);
        }
        Value::Concept { scheme, code } => row.concept = Some(format!("{scheme}/{code}")),
        Value::Iri(iri) => row.iri = Some(iri.clone()),
        Value::Resource(resource) => {
            row.class = Some(resource.class.clone());
            row.text.clone_from(&resource.label);
            row.details = Some(resource.statements.clone()).filter(|d| !d.is_empty());
        }
        Value::Entity(entity) => {
            row.text = Some(format!(
                "{} {}",
                entity.entity.bibframe().class_name(),
                entity.id
            ));
        }
    }
    row
}

/// The statements of `rows` for an entity of `kind`, checked as the store checks them.
///
/// # Errors
///
/// The property's field, with the row that cannot be read or stored and what is missing in
/// it, when one row says it.
pub fn statements_of(
    kind: EntityKind,
    rows: &StatementRows,
) -> Result<(&'static str, Vec<Statement>), RowRefused> {
    let property = bibframe::property(&rows.property)
        .filter(|property| property.applies_to(kind.bibframe()))
        .ok_or(FieldError {
            field: "statements",
            message_key: REFUSED,
        })?;
    let refused = |row: Option<usize>, message_key: &'static str| RowRefused {
        error: FieldError {
            field: property.name,
            message_key,
        },
        row,
        entity: Some(kind),
    };
    let mut statements = Vec::new();
    for (at, row) in rows.rows.iter().enumerate() {
        let value = value_of(kind, property, row).map_err(|key| refused(Some(at), key))?;
        let Some(value) = value else {
            continue;
        };
        let statement = Statement {
            property: property.name.to_owned(),
            value,
        };
        if let Err(refusal) = statement::check(kind, std::slice::from_ref(&statement)) {
            return Err(refused(Some(at), reason(&statement, &refusal)));
        }
        statements.push(statement);
    }
    // Alone each row is right; together they may be too many.
    statement::check(kind, &statements).map_err(|_| refused(None, REFUSED))?;
    Ok((property.name, statements))
}

/// The message that says what is missing in a row the store would refuse.
fn reason(statement: &Statement, refusal: &StatementRefusal) -> &'static str {
    let class = match &statement.value {
        Value::Resource(resource) => resource.class.as_str(),
        Value::Iri(_) if matches!(refusal, StatementRefusal::BadText(_)) => return BAD_ADDRESS,
        _ => "",
    };
    match (refusal, statement.property.as_str(), class) {
        (StatementRefusal::Typed(_), "note", "Note") => NO_NOTE_TYPE,
        (StatementRefusal::Typed(_), "identifiedBy", "Local") => NO_SOURCE,
        _ => REFUSED,
    }
}

/// The value of one row: `None` for an empty row; the message for one that cannot be read.
fn value_of(
    kind: EntityKind,
    property: &Property,
    row: &StatementRow,
) -> Result<Option<Value>, &'static str> {
    let kept: Option<Value> = match row.kept.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(json) => Some(serde_json::from_str(json).map_err(|_| REFUSED)?),
    };
    let cells = trimmed(row);
    let unchanged = |kept: &&Value| {
        let mut stored = trimmed(&cells_of(kept));
        // A row drawn without the choice of a class says nothing of it.
        if row.class.is_none() {
            stored.class = None;
        }
        stored == cells
    };
    if let Some(kept) = kept.as_ref().filter(unchanged) {
        return Ok(Some(kept.clone()));
    }
    if is_literal(property) {
        return Ok(cells.text.map(|text| Value::Literal {
            text,
            language: cells.language,
        }));
    }
    if let Some(concept) = cells.concept {
        let (scheme, code) = concept.split_once('/').ok_or(REFUSED)?;
        return Ok(Some(Value::Concept {
            scheme: scheme.to_owned(),
            code: code.to_owned(),
        }));
    }
    if let Some(iri) = cells.iri {
        return Ok(Some(Value::Iri(iri)));
    }
    if cells.text.is_none() && cells.details.is_none() && cells.class.is_none() {
        return Ok(None);
    }
    let resource = Resource {
        class: class_of(kind, property, row, kept)?,
        label: cells.text,
        statements: cells.details.unwrap_or_default(),
    };
    match property.name {
        "identifiedBy" if resource.label.is_none() => Err(NO_NUMBER),
        "provisionActivity" if resource.statements.is_empty() && resource.label.is_none() => {
            Err(NO_PROVISION)
        }
        _ => Ok(Some(Value::Resource(resource))),
    }
}

/// The class of the resource of a row: the one chosen, else the stored one, else the one
/// that the property gives.
fn class_of(
    kind: EntityKind,
    property: &Property,
    row: &StatementRow,
    kept: Option<Value>,
) -> Result<String, &'static str> {
    let stored = match kept {
        Some(Value::Resource(resource)) => Some(resource.class),
        _ => None,
    };
    let choices = class_choices(kind, property.name);
    if choices.is_empty() {
        return stored
            .or_else(|| new_class(kind, property).map(str::to_owned))
            .ok_or(ONLY_ADDRESS);
    }
    match (row.class.as_deref().map(str::trim), stored) {
        (None, Some(stored)) => Ok(stored),
        (None | Some(""), _) => Err(NO_CLASS),
        (Some(chosen), stored) => {
            let offered = choices.iter().any(|class| class.name == chosen)
                || stored.as_deref() == Some(chosen);
            offered.then(|| chosen.to_owned()).ok_or(REFUSED)
        }
    }
}

/// The cells of a row, trimmed, an empty one as `None`; without what it keeps.
fn trimmed(row: &StatementRow) -> StatementRow {
    let cell = |value: &Option<String>| {
        value
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    StatementRow {
        text: cell(&row.text),
        language: cell(&row.language),
        class: cell(&row.class),
        concept: cell(&row.concept),
        iri: cell(&row.iri),
        details: row.details.clone().filter(|details| !details.is_empty()),
        kept: None,
    }
}

/// The class of a new nested resource of `property` (editing.md, item 58): its range,
/// or the class named like the property; `None` when it has neither, and the line takes
/// only a link.
#[must_use]
pub fn nested_class(property: &Property) -> Option<&'static str> {
    if let Some(range) = property
        .ranges
        .iter()
        .find_map(|range| bibframe::class(range))
    {
        return Some(range.name);
    }
    let mut capital = property.name.to_owned();
    if let Some(first) = capital.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    bibframe::class(&capital).map(|class| class.name)
}

/// The class of a new resource of `property` of an entity of `kind`: named only by its
/// label, or by the lines of its statements (editing.md, item 58).
#[must_use]
pub fn new_class(kind: EntityKind, property: &Property) -> Option<&'static str> {
    if let Some((_, class)) = NEW_CLASSES.iter().find(|(name, _)| *name == property.name) {
        return Some(class);
    }
    if let Some(range) = property
        .ranges
        .iter()
        .find_map(|range| bibframe::class(range))
    {
        return Some(range.name);
    }
    let mut capital = property.name.to_owned();
    if let Some(first) = capital.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    if let Some(class) = bibframe::class(&capital) {
        return Some(class.name);
    }
    // A related resource named only by its label is of the entity's own class.
    is_relation(property).then(|| kind.bibframe().class_name())
}

/// The properties a nested resource of `class` can take, as "+ Detail" offers them
/// (editing.md, item 58): first those whose domain, or without one whose suggested use,
/// is `class` or a class above it; then those the ontology gives to no class. Each list
/// sorted by name.
#[must_use]
pub fn detail_properties(class: &str) -> (Vec<&'static Property>, Vec<&'static Property>) {
    let own = bibframe::properties()
        .iter()
        .filter(|property| {
            let classes = if property.domains.is_empty() {
                property.used_with
            } else {
                property.domains
            };
            classes.iter().any(|named| bibframe::is_a(class, named))
        })
        .collect();
    let anywhere = bibframe::properties()
        .iter()
        .filter(|property| property.domains.is_empty() && property.used_with.is_empty())
        .collect();
    (own, anywhere)
}

/// The concepts a row of `property` can choose, as `(scheme/code, label)`.
pub fn concept_choices(property: &str) -> impl Iterator<Item = (String, &'static str)> {
    vocabulary::schemes_of(property).flat_map(|scheme| {
        scheme
            .offered()
            .map(move |concept| (format!("{}/{}", scheme.name, concept.code), concept.label))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(property: &str, rows: Vec<StatementRow>) -> StatementRows {
        StatementRows {
            property: property.to_owned(),
            rows,
        }
    }

    fn text(value: &str) -> StatementRow {
        StatementRow {
            text: Some(value.to_owned()),
            ..StatementRow::default()
        }
    }

    #[test]
    fn rows_become_literals_concepts_iris_and_resources() {
        let (property, statements) = statements_of(
            EntityKind::Work,
            &rows("awards", vec![text(" Jabuti 1995 "), text("  ")]),
        )
        .unwrap();
        assert_eq!(property, "awards");
        assert_eq!(
            statements[..],
            [Statement {
                property: "awards".to_owned(),
                value: Value::Literal {
                    text: "Jabuti 1995".to_owned(),
                    language: None,
                },
            }]
        );
        let (_, statements) = statements_of(
            EntityKind::Work,
            &rows(
                "content",
                vec![StatementRow {
                    concept: Some("contentTypes/txt".to_owned()),
                    ..StatementRow::default()
                }],
            ),
        )
        .unwrap();
        assert!(matches!(&statements[0].value, Value::Concept { code, .. } if code == "txt"));
        let (_, statements) =
            statements_of(EntityKind::Work, &rows("genreForm", vec![text("Romances")])).unwrap();
        assert!(matches!(&statements[0].value,
            Value::Resource(resource) if resource.class == "GenreForm"));
        let (_, statements) =
            statements_of(EntityKind::Work, &rows("otherEdition", vec![text("Outra")])).unwrap();
        assert!(matches!(&statements[0].value,
            Value::Resource(resource) if resource.class == "Work"));
    }

    #[test]
    fn a_row_left_as_it_was_keeps_what_its_cells_do_not_show() {
        let stored = Value::Resource(Resource {
            class: "Dissertation".to_owned(),
            label: Some("Tese".to_owned()),
            statements: vec![Statement {
                property: "degree".to_owned(),
                value: Value::Literal {
                    text: "Doutorado".to_owned(),
                    language: None,
                },
            }],
        });
        let row = row_of(&stored);
        assert_eq!(row.text.as_deref(), Some("Tese"));
        let (_, statements) =
            statements_of(EntityKind::Work, &rows("dissertation", vec![row.clone()])).unwrap();
        assert_eq!(statements[0].value, stored);
        // A new label keeps the class and the statements under it.
        let renamed = StatementRow {
            text: Some("Tese de doutorado".to_owned()),
            ..row
        };
        let (_, statements) =
            statements_of(EntityKind::Work, &rows("dissertation", vec![renamed])).unwrap();
        let Value::Resource(resource) = &statements[0].value else {
            panic!("a resource")
        };
        assert_eq!(resource.statements.len(), 1);
        assert_eq!(resource.label.as_deref(), Some("Tese de doutorado"));
    }

    #[test]
    fn rows_the_store_would_refuse_are_refused_at_their_field() {
        let refused = |property: &str, row: StatementRow| {
            statements_of(EntityKind::Work, &rows(property, vec![row])).unwrap_err()
        };
        assert_eq!(
            refused(
                "content",
                StatementRow {
                    concept: Some("contentTypes/xyz".to_owned()),
                    ..StatementRow::default()
                }
            ),
            RowRefused {
                error: FieldError {
                    field: "content",
                    message_key: REFUSED
                },
                row: Some(0),
                entity: Some(EntityKind::Work),
            }
        );
        // The preferred title has its own field; a title here is a variant one.
        assert!(statements_of(EntityKind::Work, &rows("title", vec![text("Outro")])).is_ok());
        // Not a property of a Work.
        let elsewhere = refused("dimensions", text("21 cm"));
        assert_eq!((elsewhere.error.field, elsewhere.row), ("statements", None));
        assert_eq!(
            refused(
                "content",
                StatementRow {
                    kept: Some("{".to_owned()),
                    ..StatementRow::default()
                }
            )
            .error
            .field,
            "content"
        );
    }

    #[test]
    fn a_nested_group_is_edited_by_its_lines() {
        let line = |property: &str, value: Value| Statement {
            property: property.to_owned(),
            value,
        };
        let literal = |text: &str| Value::Literal {
            text: text.to_owned(),
            language: None,
        };
        let place = line(
            "place",
            Value::Resource(Resource {
                class: "Place".to_owned(),
                label: Some("Rio de Janeiro".to_owned()),
                statements: vec![line("code", literal("bl"))],
            }),
        );
        let publication = Value::Resource(Resource {
            class: "Production".to_owned(),
            label: None,
            statements: vec![place.clone(), line("date", literal("1899"))],
        });
        let mut row = row_of(&publication);
        assert_eq!(row.details.as_ref().map(Vec::len), Some(2));
        // Left as it was, the row is the stored value.
        let (_, statements) = statements_of(
            EntityKind::Instance,
            &rows("provisionActivity", vec![row.clone()]),
        )
        .unwrap();
        assert_eq!(statements[0].value, publication);
        // A changed line keeps the class; the lines are the statements.
        row.details = Some(vec![place, line("date", literal("1900"))]);
        let (_, statements) =
            statements_of(EntityKind::Instance, &rows("provisionActivity", vec![row])).unwrap();
        let Value::Resource(resource) = &statements[0].value else {
            panic!("a resource")
        };
        assert_eq!(resource.class, "Production");
        assert_eq!(resource.statements[1].value, literal("1900"));
        // Lines alone make a new resource of the property's class.
        let lines = StatementRow {
            details: Some(vec![line("degree", literal("Doutorado"))]),
            ..StatementRow::default()
        };
        let (_, statements) =
            statements_of(EntityKind::Work, &rows("dissertation", vec![lines])).unwrap();
        assert!(matches!(&statements[0].value,
            Value::Resource(resource) if resource.class == "Dissertation" && resource.statements.len() == 1));
        // A line of a property the ontology does not have is refused at the field.
        let unknown = StatementRow {
            details: Some(vec![line("nonsense", literal("x"))]),
            class: Some("Production".to_owned()),
            ..StatementRow::default()
        };
        assert_eq!(
            statements_of(
                EntityKind::Instance,
                &rows("provisionActivity", vec![unknown])
            )
            .unwrap_err()
            .error
            .field,
            "provisionActivity"
        );
    }

    /// The probe of the study (BF-3, EXEM-3) with its assertion inverted: these rows were
    /// always refused, because nothing said the kind.
    #[test]
    fn every_kind_of_number_and_of_provision_is_stored_and_read_again() {
        let number = |class: &str| StatementRow {
            class: Some(class.to_owned()),
            ..text("BR-ABC-12-00001")
        };
        let offered = |kind| class_choices(kind, "identifiedBy").len();
        assert_eq!(offered(EntityKind::Work), 53);
        assert_eq!(offered(EntityKind::Hub), 53);
        // Seven have a field of their own; `Local` is also here, with its source.
        assert_eq!(offered(EntityKind::Instance), 46);
        assert_eq!(offered(EntityKind::Item), 47);
        for kind in EntityKind::ALL {
            for class in class_choices(kind, "identifiedBy") {
                let mut row = number(class.name);
                if class.name == "Local" {
                    row.details = Some(vec![Statement {
                        property: "source".to_owned(),
                        value: Value::Resource(Resource {
                            class: "Source".to_owned(),
                            label: Some("Fundação".to_owned()),
                            statements: Vec::new(),
                        }),
                    }]);
                }
                let (_, stored) = statements_of(kind, &rows("identifiedBy", vec![row])).unwrap();
                assert!(matches!(&stored[0].value,
                    Value::Resource(resource) if resource.class == class.name));
                let again = rows("identifiedBy", vec![row_of(&stored[0].value)]);
                assert_eq!(statements_of(kind, &again).unwrap().1, stored);
            }
        }
        let date = Statement {
            property: "date".to_owned(),
            value: Value::Literal {
                text: "1998".to_owned(),
                language: None,
            },
        };
        let names: Vec<_> = class_choices(EntityKind::Instance, "provisionActivity")
            .iter()
            .map(|class| class.name)
            .collect();
        assert_eq!(
            names,
            ["Production", "Distribution", "Manufacture", "Modification"]
        );
        for class in names {
            let row = StatementRow {
                class: Some(class.to_owned()),
                details: Some(vec![date.clone()]),
                ..StatementRow::default()
            };
            let rows = rows("provisionActivity", vec![row]);
            assert!(
                statements_of(EntityKind::Instance, &rows).is_ok(),
                "{class}"
            );
        }
    }

    #[test]
    fn a_refused_row_says_which_one_and_what_is_missing() {
        let of_class = |class: &str| StatementRow {
            class: Some(class.to_owned()),
            ..StatementRow::default()
        };
        let address = |iri: &str| StatementRow {
            iri: Some(iri.to_owned()),
            ..StatementRow::default()
        };
        for (property, row, message) in [
            ("identifiedBy", text("123"), NO_CLASS),
            (
                "identifiedBy",
                StatementRow {
                    class: Some(String::new()),
                    ..text("123")
                },
                NO_CLASS,
            ),
            ("identifiedBy", of_class("Isrc"), NO_NUMBER),
            (
                "identifiedBy",
                StatementRow {
                    class: Some("Local".to_owned()),
                    ..text("123")
                },
                NO_SOURCE,
            ),
            // The ISBN has its own field, and the page does not offer it here.
            (
                "identifiedBy",
                StatementRow {
                    class: Some("Isbn".to_owned()),
                    ..text("123")
                },
                REFUSED,
            ),
            ("provisionActivity", of_class("Manufacture"), NO_PROVISION),
            ("note", text("Nota"), NO_NOTE_TYPE),
            ("electronicLocator", text("na estante"), ONLY_ADDRESS),
            ("electronicLocator", address("exemplo.org"), BAD_ADDRESS),
        ] {
            let refused = statements_of(
                EntityKind::Instance,
                &rows(property, vec![StatementRow::default(), row]),
            )
            .unwrap_err();
            assert_eq!(
                (refused.error.field, refused.error.message_key, refused.row),
                (property, message, Some(1))
            );
        }
    }

    #[test]
    fn a_stored_row_changes_its_kind_and_never_loses_it() {
        let stored = Value::Resource(Resource {
            class: "Isrc".to_owned(),
            label: Some("BR-ABC-12-00001".to_owned()),
            statements: Vec::new(),
        });
        let of = |row: StatementRow| {
            statements_of(EntityKind::Instance, &rows("identifiedBy", vec![row]))
        };
        let changed = StatementRow {
            class: Some("AudioIssueNumber".to_owned()),
            ..row_of(&stored)
        };
        let (_, statements) = of(changed).unwrap();
        assert!(matches!(&statements[0].value,
            Value::Resource(resource) if resource.class == "AudioIssueNumber"));
        let emptied = StatementRow {
            class: Some(String::new()),
            ..row_of(&stored)
        };
        assert_eq!(of(emptied).unwrap_err().error.message_key, NO_CLASS);
        // A form that does not send the kind keeps it.
        let without = StatementRow {
            class: None,
            ..row_of(&stored)
        };
        assert_eq!(of(without).unwrap().1[0].value, stored);
    }

    #[test]
    fn a_class_offers_its_own_properties_then_those_of_no_class() {
        let names = |properties: Vec<&Property>| -> Vec<&str> {
            properties
                .into_iter()
                .map(|property| property.name)
                .collect()
        };
        let (own, anywhere) = detail_properties("AdminMetadata");
        let own = names(own);
        assert!(own.contains(&"descriptionConventions"), "{own:?}");
        assert!(own.contains(&"creationDate"), "{own:?}");
        assert!(!own.contains(&"date"));
        let anywhere = names(anywhere);
        assert!(anywhere.contains(&"date") && anywhere.contains(&"source"));
        // A subclass takes the properties of the classes above it.
        let (own, _) = detail_properties("Isbn");
        assert_eq!(names(own), ["identifies"]);
        assert_eq!(
            nested_class(bibframe::property("descriptionLanguage").unwrap()),
            Some("Language")
        );
        assert_eq!(nested_class(bibframe::property("relatedTo").unwrap()), None);
    }

    #[test]
    fn relations_are_the_sub_properties_of_related_to() {
        for name in [
            "relatedTo",
            "absorbed",
            "seriesOf",
            "translationOf",
            "relation",
        ] {
            assert!(is_relation(bibframe::property(name).unwrap()), "{name}");
        }
        for name in ["subject", "awards", "genreForm"] {
            assert!(!is_relation(bibframe::property(name).unwrap()), "{name}");
        }
    }
}
