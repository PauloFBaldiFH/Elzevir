// SPDX-License-Identifier: GPL-3.0-or-later
//! The form of a Work or an Instance as every property the ontology gives it, always, in
//! fixed sections (docs/specs/catalog/complete-bibframe.md, items 24 to 26): no field is
//! hidden behind "expand" and none depends on the category of material.
//!
//! A property with a typed part of the model has that part's fields; every other one, and
//! a typed one that also takes statements (a variant title, a described classification),
//! has a field of rows that edits its statements.

use elzevir_app::catalog::NewRecord;
use elzevir_app::listing::sort_key;
use elzevir_app::profiles::{InstanceField, WorkField};
use elzevir_app::statement_rows::{StatementRow, class_choices, is_literal, is_relation, row_of};
use elzevir_data::bibframe::{self, Class, Entity, Property, properties_of};
use elzevir_domain::catalog::IdentifierKind;
use elzevir_domain::form_template::{self, FieldName};
use elzevir_domain::initial_articles::starts;
use elzevir_domain::quality::{self, QualityRule};
use elzevir_domain::statement::{EntityKind, Statement, Value, is_typed};
use elzevir_web_templates::{
    ColumnKind, DetailCell, FieldAsked, FormCell, FormColumn, FormField, FormInput, FormOption,
    FormSection, I18n,
};

use crate::concepts;
use crate::detail_lines::detail_cell;
use crate::icons::concept_icon;
use crate::record_form::{instance_field, work_field};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    Title,
    Content,
    Contributions,
    Subjects,
    Classification,
    Responsibility,
    Edition,
    Provision,
    PhysicalDescription,
    MediaAndCarrier,
    Identifiers,
    Series,
    Relations,
    Notes,
    ElectronicLocator,
    Location,
    AdminMetadata,
}

/// How the form of one entity is laid out.
struct Layout<F: 'static> {
    entity: Entity,
    /// The sections, in order, with the message key of each heading.
    sections: &'static [(Section, &'static str)],
    /// The typed parts, by the property they hold.
    typed: &'static [(&'static str, &'static [F])],
    /// Typed properties that also take statements of another shape.
    with_statements: &'static [&'static str],
    /// What is edited elsewhere: the structure of the catalogue (the entities above and
    /// below) and the typed parts of an Item, which the item grid edits.
    elsewhere: &'static [&'static str],
    /// Typed properties that have no field yet. The list only shrinks.
    pending: &'static [&'static str],
    section_of: fn(&Property) -> Section,
}

const WORK: Layout<WorkField> = Layout {
    entity: Entity::Work,
    sections: &[
        (Section::Title, "edit-section-title"),
        (Section::Content, "edit-section-content"),
        (Section::Contributions, "edit-section-contributions"),
        (Section::Subjects, "edit-section-subjects"),
        (Section::Classification, "edit-section-classification"),
        (Section::Relations, "edit-section-relations"),
        (Section::Notes, "edit-section-notes"),
        (Section::AdminMetadata, "edit-section-admin-metadata"),
    ],
    typed: &[
        ("title", &[WorkField::Title, WorkField::TitleOrder]),
        ("contribution", &[WorkField::Contributions]),
        ("classification", &[WorkField::Classification]),
        ("language", &[WorkField::Languages]),
        ("subject", &[WorkField::Subjects]),
        ("summary", &[WorkField::Summary]),
        ("intendedAudience", &[WorkField::Audience]),
        // One field holds the five typed relations, each row with its kind.
        ("translationOf", &[WorkField::Relations]),
        ("derivativeOf", &[]),
        ("partOf", &[]),
        ("supplementTo", &[]),
        ("continues", &[]),
    ],
    // Variant titles, the languages of parts, the other summaries, coded audiences. Classifications are rows of
    // their own field (editing.md, item 50).
    with_statements: &["title", "language", "summary", "intendedAudience"],
    elsewhere: &["expressionOf", "hasExpression", "hasInstance"],
    pending: &[],
    section_of: work_section,
};

const INSTANCE: Layout<InstanceField> = Layout {
    entity: Entity::Instance,
    sections: &[
        (Section::Title, "edit-section-title"),
        (Section::Responsibility, "edit-section-responsibility"),
        (Section::Edition, "edit-section-edition"),
        (Section::Provision, "edit-section-provision"),
        (
            Section::PhysicalDescription,
            "edit-section-physical-description",
        ),
        (Section::MediaAndCarrier, "edit-section-media-and-carrier"),
        (Section::Content, "edit-section-content"),
        (Section::Identifiers, "edit-section-identifiers"),
        (Section::Series, "edit-section-series"),
        (Section::Relations, "edit-section-relations"),
        (Section::Notes, "edit-section-notes"),
        (
            Section::ElectronicLocator,
            "edit-section-electronic-locator",
        ),
        (Section::AdminMetadata, "edit-section-admin-metadata"),
    ],
    typed: &[
        ("title", &[InstanceField::Title]),
        ("editionStatement", &[InstanceField::Edition]),
        (
            "provisionActivity",
            &[
                InstanceField::Place,
                InstanceField::Publisher,
                InstanceField::Date,
            ],
        ),
        ("extent", &[InstanceField::Extent]),
        ("seriesStatement", &[InstanceField::Series]),
        ("identifiedBy", &[InstanceField::Identifiers]),
        ("note", &[InstanceField::Notes]),
    ],
    // Variant titles, production, distribution, manufacture and the coded publication,
    // numbers of a named agency, notes of a type.
    with_statements: &["title", "provisionActivity", "identifiedBy", "note"],
    elsewhere: &["instanceOf", "hasItem"],
    pending: &[],
    section_of: instance_section,
};

const HUB: Layout<WorkField> = Layout {
    entity: Entity::Hub,
    sections: &[
        (Section::Title, "edit-section-title"),
        (Section::Contributions, "edit-section-contributions"),
        (Section::Content, "edit-section-content"),
        (Section::Identifiers, "edit-section-identifiers"),
        (Section::Relations, "edit-section-relations"),
        (Section::AdminMetadata, "edit-section-admin-metadata"),
    ],
    typed: &[],
    // The main title is the Hub's own column; other titles are variant ones.
    with_statements: &["title"],
    elsewhere: &["hasExpression"],
    pending: &[],
    section_of: hub_section,
};

const ITEM: Layout<WorkField> = Layout {
    entity: Entity::Item,
    sections: &[
        (Section::Title, "edit-section-title"),
        (Section::Content, "edit-section-content"),
        (
            Section::PhysicalDescription,
            "edit-section-physical-description",
        ),
        (Section::Location, "edit-section-location"),
        (Section::Relations, "edit-section-relations"),
        (Section::Notes, "edit-section-notes"),
        (Section::AdminMetadata, "edit-section-admin-metadata"),
    ],
    typed: &[],
    // A number given by a named agency, beside the barcode of the grid.
    with_statements: &["identifiedBy"],
    elsewhere: &[
        "itemOf",
        "shelfMark",
        "heldBy",
        "sublocation",
        "status",
        "usageAndAccessPolicy",
        "immediateAcquisition",
    ],
    pending: &[],
    section_of: item_section,
};

fn hub_section(property: &Property) -> Section {
    match property.name {
        "title" => Section::Title,
        "contribution" => Section::Contributions,
        "identifiedBy" => Section::Identifiers,
        "adminMetadata" => Section::AdminMetadata,
        _ if is_relation(property) => Section::Relations,
        _ => Section::Content,
    }
}

fn item_section(property: &Property) -> Section {
    match property.name {
        "title" => Section::Title,
        "contribution" | "subject" | "genreForm" | "classification" | "identifiedBy" => {
            Section::Content
        }
        "physicalLocation"
        | "electronicLocator"
        | "enumerationAndChronology"
        | "shelfMark"
        | "sublocation"
        | "heldBy"
        | "status"
        | "usageAndAccessPolicy" => Section::Location,
        "adminMetadata" => Section::AdminMetadata,
        "immediateAcquisition" => Section::Notes,
        _ if is_note(property) => Section::Notes,
        _ if is_relation(property) => Section::Relations,
        _ => Section::PhysicalDescription,
    }
}

/// Every field of a Hub or an Item described by `statements`: neither has a typed part
/// here (the Hub's title is its card's, the Item's typed parts are the grid's).
pub(crate) fn described_sections(
    t: &I18n,
    entity: Entity,
    statements: &[Statement],
) -> Vec<FormSection> {
    let layout = if entity == Entity::Hub { &HUB } else { &ITEM };
    lay_out(t, layout, Vec::new(), statements, |_| None)
}

fn work_section(property: &Property) -> Section {
    match property.name {
        "title" => Section::Title,
        "contribution" => Section::Contributions,
        "subject" | "genreForm" | "geographicCoverage" | "temporalCoverage" => Section::Subjects,
        "classification" => Section::Classification,
        "adminMetadata" => Section::AdminMetadata,
        _ if is_note(property) => Section::Notes,
        _ if is_relation(property) => Section::Relations,
        _ => Section::Content,
    }
}

fn instance_section(property: &Property) -> Section {
    match property.name {
        "title" => Section::Title,
        "responsibilityStatement" | "contribution" => Section::Responsibility,
        "editionStatement" | "editionEnumeration" => Section::Edition,
        "provisionActivity"
        | "provisionActivityStatement"
        | "publicationStatement"
        | "productionStatement"
        | "distributionStatement"
        | "manufactureStatement"
        | "copyrightDate"
        | "phonogramDate"
        | "copyrightRegistration" => Section::Provision,
        "media" | "carrier" | "issuance" => Section::MediaAndCarrier,
        "identifiedBy" => Section::Identifiers,
        "seriesStatement"
        | "seriesEnumeration"
        | "subseriesStatement"
        | "subseriesEnumeration"
        | "hasSeries"
        | "hasSubseries"
        | "seriesOf"
        | "subseriesOf" => Section::Series,
        "subject"
        | "genreForm"
        | "classification"
        | "intendedAudience"
        | "illustrativeContent"
        | "supplementaryContent"
        | "natureOfContent"
        | "contentAccessibility"
        | "colorContent"
        | "soundContent"
        | "notation"
        | "musicFormat"
        | "cartographicAttributes"
        | "scale"
        | "aspectRatio"
        | "duration"
        | "dissertation"
        | "frequency"
        | "pubFrequency"
        | "firstIssue"
        | "lastIssue"
        | "status" => Section::Content,
        "electronicLocator" => Section::ElectronicLocator,
        "adminMetadata" => Section::AdminMetadata,
        _ if is_note(property) => Section::Notes,
        _ if is_relation(property) => Section::Relations,
        _ => Section::PhysicalDescription,
    }
}

/// What a library may expect of `entity`, in the sections of its form, each by the message
/// key of its heading (docs/specs/catalog/quality-rules.md, item 12). A section with
/// nothing to expect is left out.
pub(crate) fn expected_sections(entity: EntityKind) -> Vec<(&'static str, Vec<QualityRule>)> {
    in_sections(
        entity,
        &quality::offered(entity),
        QualityRule::ontology_property,
    )
}

/// What a record template may show of `entity`, in the same sections
/// (docs/specs/catalog/record-templates.md, item 3).
pub(crate) fn template_sections(entity: EntityKind) -> Vec<(&'static str, Vec<FieldName>)> {
    in_sections(entity, &form_template::offered(entity), |field| {
        field.ontology_property()
    })
}

/// `named` in the sections of the form of `entity`, by the property `of` gives of each.
fn in_sections<T: Clone>(
    entity: EntityKind,
    named: &[T],
    of: impl Fn(&T) -> &'static str,
) -> Vec<(&'static str, Vec<T>)> {
    let grouped = |sections: &[(Section, &'static str)], section_of: fn(&Property) -> Section| {
        let in_section = |section: Section| -> Vec<T> {
            named
                .iter()
                .filter(|one| {
                    bibframe::property(of(one))
                        .is_some_and(|property| section_of(property) == section)
                })
                .cloned()
                .collect()
        };
        sections
            .iter()
            .map(|(section, heading)| (*heading, in_section(*section)))
            .filter(|(_, named)| !named.is_empty())
            .collect()
    };
    match entity {
        EntityKind::Hub => grouped(HUB.sections, HUB.section_of),
        EntityKind::Work => grouped(WORK.sections, WORK.section_of),
        EntityKind::Instance => grouped(INSTANCE.sections, INSTANCE.section_of),
        EntityKind::Item => grouped(ITEM.sections, ITEM.section_of),
    }
}

fn is_note(property: &Property) -> bool {
    matches!(
        property.name,
        "note"
            | "summary"
            | "tableOfContents"
            | "review"
            | "awards"
            | "credits"
            | "preferredCitation"
            | "custodialHistory"
            | "historyOfWork"
            | "acquisitionSource"
            | "acquisitionTerms"
    )
}

/// Every field of the Work of `record`, by section.
pub(crate) fn work_sections(t: &I18n, record: &NewRecord) -> Vec<FormSection> {
    // The classes are not a property: they open the content.
    let category = (Section::Content, work_field(t, record, WorkField::Classes));
    lay_out(
        t,
        &WORK,
        vec![category],
        &record.work_description.statements,
        // A title of one word, or none yet, has one place.
        |part| {
            (part != WorkField::TitleOrder || starts(&record.work_title, 2).len() > 1)
                .then(|| work_field(t, record, part))
        },
    )
}

/// Every field of the Instance of `record`, by section.
pub(crate) fn instance_sections(t: &I18n, record: &NewRecord) -> Vec<FormSection> {
    // A new identifier starts as the usual one: an ISSN for a serial, else an ISBN.
    let serial = record
        .work_description
        .classes
        .iter()
        .any(|class| class == "Serial");
    let identifier = if serial {
        IdentifierKind::Issn
    } else {
        IdentifierKind::Isbn
    };
    let category = (
        Section::MediaAndCarrier,
        instance_field(t, record, identifier, InstanceField::Classes),
    );
    // Hiding from the OPAC is no property either: it is how the library shows the record.
    let hidden = (
        Section::AdminMetadata,
        instance_field(t, record, identifier, InstanceField::OpacHidden),
    );
    lay_out(
        t,
        &INSTANCE,
        vec![category, hidden],
        &record.instance.description.statements,
        |part| Some(instance_field(t, record, identifier, part)),
    )
}

fn lay_out<F: Copy>(
    t: &I18n,
    layout: &Layout<F>,
    untyped: Vec<(Section, FormField)>,
    statements: &[Statement],
    typed_field: impl Fn(F) -> Option<FormField>,
) -> Vec<FormSection> {
    let mut sections: Vec<(Section, FormSection)> = layout
        .sections
        .iter()
        .map(|(section, key)| {
            (
                *section,
                FormSection {
                    heading_key: Some(key),
                    name: None,
                    folded: false,
                    out: false,
                    fields: Vec::new(),
                },
            )
        })
        .collect();
    let mut push = |section: Section, field: FormField| {
        if let Some((_, form)) = sections.iter_mut().find(|(s, _)| *s == section) {
            form.fields.push(field);
        }
    };
    for (section, field) in untyped {
        push(section, field);
    }
    for property in properties_of(layout.entity) {
        if layout.elsewhere.contains(&property.name) || layout.pending.contains(&property.name) {
            continue;
        }
        let section = (layout.section_of)(property);
        if let Some((_, parts)) = layout.typed.iter().find(|(name, _)| *name == property.name) {
            for mut field in parts.iter().filter_map(|part| typed_field(*part)) {
                // The field of the typed relations holds five properties.
                if !is_relation(property) {
                    field.term = property.name;
                }
                push(section, field);
            }
        }
        if !is_typed(layout.entity, property.name)
            || layout.with_statements.contains(&property.name)
        {
            push(
                section,
                statement_field(t, layout.entity, property, statements),
            );
        }
    }
    sections.into_iter().map(|(_, form)| form).collect()
}

/// The rows of the statements of `property` among `statements`.
pub(crate) fn statement_field(
    t: &I18n,
    entity: Entity,
    property: &'static Property,
    statements: &[Statement],
) -> FormField {
    // Host entries and named parts have their own field ("Contained in"); the store keeps
    // them when this one is saved (parts-and-host.md, item 21).
    let stored: Vec<&Value> = statements
        .iter()
        .filter(|statement| statement.property == property.name)
        .filter(|statement| !elzevir_app::host_editing::is_entry(statement))
        .map(|statement| &statement.value)
        .collect();
    let columns = columns_of(t, entity, property, &stored);
    let rows = stored
        .iter()
        .map(|value| {
            let row = row_of(value);
            cells(&columns, &row, &detail_cell(t, entity, property, &row))
        })
        .collect();
    FormField {
        change: "Statements",
        error: property.name,
        label_key: "",
        input: FormInput::Rows {
            rows,
            blank: cells(
                &columns,
                &StatementRow::default(),
                &detail_cell(t, entity, property, &StatementRow::default()),
            ),
        },
        property: property.name,
        ontology_label: property.label,
        term: property.name,
        inherited: None,
        expected: false,
        tucked: false,
        asked: FieldAsked::default(),
    }
}

const fn column(name: &'static str, label_key: &'static str, kind: ColumnKind) -> FormColumn {
    FormColumn {
        name,
        label_key,
        kind,
        optional: true,
    }
}

/// A literal is a text and its language; any other value a concept of the property's
/// vocabularies (when it has one), a label or an IRI.
fn columns_of(t: &I18n, entity: Entity, property: &Property, stored: &[&Value]) -> Vec<FormColumn> {
    let kept = column("kept", "edit-column-kept", ColumnKind::Hidden);
    if is_literal(property) {
        return vec![
            column("text", "edit-column-text", ColumnKind::Text),
            column("language", "edit-column-language", ColumnKind::Text),
            kept,
        ];
    }
    let mut columns = Vec::new();
    let mut options = concepts::options(t, property.name);
    for option in &mut options {
        option.icon = concept_icon(&option.value);
    }
    if !options.is_empty() {
        // A stored concept the Library of Congress has since deprecated stays choosable.
        for value in stored {
            if let Value::Concept { scheme, code } = value {
                let value = format!("{scheme}/{code}");
                if !options.iter().any(|option| option.value == value) {
                    options.push(FormOption {
                        label: concepts::stored(t, &value),
                        value,
                        icon: None,
                    });
                }
            }
        }
        options.insert(
            0,
            FormOption {
                value: String::new(),
                label: String::new(),
                icon: None,
            },
        );
        columns.push(column(
            "concept",
            "edit-column-concept",
            ColumnKind::Select(options),
        ));
    }
    let classes = class_options(t, entity, property, stored);
    let named = classes.is_empty();
    if !named {
        columns.push(FormColumn {
            // An empty choice is sent as such: a stored kind is never dropped unsaid.
            optional: false,
            ..column("class", "edit-column-kind", ColumnKind::Select(classes))
        });
    }
    let has = |shown: fn(&Value) -> bool| stored.iter().any(|value| shown(value));
    // An activity is its place, agent and date, which are lines; an identifier is its number.
    if property.name == "identifiedBy" {
        columns.push(column("text", "edit-column-number", ColumnKind::Text));
    } else if named || has(|value| matches!(value, Value::Resource(r) if r.label.is_some())) {
        columns.push(column("text", "edit-column-label", ColumnKind::Text));
    }
    if named || has(|value| matches!(value, Value::Iri(_))) {
        columns.push(column("iri", "edit-column-iri", ColumnKind::Text));
    }
    // A nested resource is a group: its own statements, one named line each
    // (editing.md, item 57).
    columns.push(column(
        "details",
        "edit-column-details",
        ColumnKind::Details,
    ));
    columns.push(kept);
    columns
}

/// The name of a class where it is chosen and where it says what a value is: the ontology's,
/// and for an activity also who does it.
pub(crate) fn class_label(t: &I18n, class: &Class) -> String {
    match class.name {
        "Production" => t.get("edit-provision-production"),
        "Distribution" => t.get("edit-provision-distribution"),
        "Manufacture" => t.get("edit-provision-manufacture"),
        "Modification" => t.get("edit-provision-modification"),
        name => t.ontology(name, class.label),
    }
}

/// The kinds a row of `property` chooses from, in the order of their names, the empty one
/// first (editing.md, item 59a); none for a property that has no such choice. A stored kind
/// that is not offered, such as a cancelled ISBN, stays choosable.
fn class_options(
    t: &I18n,
    entity: Entity,
    property: &Property,
    stored: &[&Value],
) -> Vec<FormOption> {
    let kind = EntityKind::ALL
        .into_iter()
        .find(|kind| kind.bibframe() == entity);
    let mut classes = kind.map_or_else(Vec::new, |kind| class_choices(kind, property.name));
    if classes.is_empty() {
        return Vec::new();
    }
    for value in stored {
        if let Value::Resource(resource) = value
            && !classes.iter().any(|class| class.name == resource.class)
        {
            classes.extend(bibframe::class(&resource.class));
        }
    }
    let mut options: Vec<FormOption> = classes
        .into_iter()
        .map(|class| FormOption {
            value: class.name.to_owned(),
            label: class_label(t, class),
            icon: None,
        })
        .collect();
    options.sort_by_cached_key(|option| sort_key(&option.label));
    options.insert(
        0,
        FormOption {
            value: String::new(),
            label: t.get("edit-choose-kind"),
            icon: None,
        },
    );
    options
}

fn cells(columns: &[FormColumn], row: &StatementRow, details: &DetailCell) -> Vec<FormCell> {
    columns
        .iter()
        .map(|column| {
            let value = match column.name {
                "text" => &row.text,
                "language" => &row.language,
                "concept" => &row.concept,
                "class" => &row.class,
                "iri" => &row.iri,
                _ => &row.kept,
            };
            FormCell {
                column: column.clone(),
                value: value.clone().unwrap_or_default(),
                details: if column.name == "details" {
                    details.clone()
                } else {
                    DetailCell::default()
                },
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {

    use super::*;
    use crate::new_record::blank;

    fn uncovered<F>(layout: &Layout<F>, sections: &[FormSection]) -> Vec<&'static str> {
        let fields: Vec<&FormField> = sections.iter().flat_map(|s| &s.fields).collect();
        properties_of(layout.entity)
            .map(|property| property.name)
            .filter(|name| {
                let typed = layout.typed.iter().any(|(typed, _)| typed == name);
                let rows = fields.iter().any(|field| field.property == *name);
                let left = layout.elsewhere.contains(name) || layout.pending.contains(name);
                !(typed || rows || left)
            })
            .collect()
    }

    /// Form coverage (bibframe-completo.md, step 6): every property of a Work and of an
    /// Instance has a field, except the structure of the catalogue and what is pending.
    #[test]
    fn every_property_of_a_work_and_an_instance_has_a_field() {
        let t = I18n::english().unwrap();
        let record = blank();
        for (sections, missing, count) in [
            (
                work_sections(&t, &record),
                uncovered(&WORK, &work_sections(&t, &record)),
                WORK.sections.len(),
            ),
            (
                instance_sections(&t, &record),
                uncovered(&INSTANCE, &instance_sections(&t, &record)),
                INSTANCE.sections.len(),
            ),
        ] {
            assert!(
                missing.is_empty(),
                "properties without a field: {missing:?}"
            );
            assert_eq!(sections.len(), count);
            assert!(sections.iter().all(|section| !section.fields.is_empty()));
            let fields = || sections.iter().flat_map(|s| &s.fields);
            assert!(fields().any(|field| field.change == "Classes"));
        }
        assert!(WORK.pending.is_empty() && INSTANCE.pending.is_empty());
        for (layout, entity) in [(&HUB, Entity::Hub), (&ITEM, Entity::Item)] {
            let sections = described_sections(&t, entity, &[]);
            assert!(uncovered(layout, &sections).is_empty(), "{entity:?}");
            assert!(sections.iter().all(|section| !section.fields.is_empty()));
            assert!(layout.pending.is_empty());
        }
    }

    #[test]
    fn stored_statements_are_rows_that_keep_their_value() {
        let property = bibframe::property("content").unwrap();
        let statements = [Statement {
            property: "content".to_owned(),
            value: Value::Concept {
                scheme: "contentTypes".to_owned(),
                code: "txt".to_owned(),
            },
        }];
        let field = statement_field(
            &I18n::english().unwrap(),
            Entity::Work,
            property,
            &statements,
        );
        let FormInput::Rows { rows, blank } = field.input else {
            panic!("rows")
        };
        let names: Vec<_> = blank.iter().map(|cell| cell.column.name).collect();
        assert_eq!(names, ["concept", "text", "iri", "details", "kept"]);
        assert_eq!(rows[0][0].value, "contentTypes/txt");
        assert!(rows[0][4].value.contains("\"txt\""));
        assert_eq!(field.ontology_label, property.label);
    }

    #[test]
    fn a_number_and_an_activity_choose_their_kind_and_an_activity_asks_where_who_and_when() {
        use elzevir_domain::statement::Resource;

        let t = I18n::portuguese().unwrap();
        let blank_of = |entity, property: &str, stored: &[Statement]| {
            let property = bibframe::property(property).unwrap();
            let FormInput::Rows { blank, .. } = statement_field(&t, entity, property, stored).input
            else {
                panic!("rows")
            };
            blank
        };
        let names = |cells: &[FormCell]| -> Vec<&str> {
            cells.iter().map(|cell| cell.column.name).collect()
        };
        let options = |cells: &[FormCell]| -> Vec<(String, String)> {
            let ColumnKind::Select(options) = &cells[0].column.kind else {
                panic!("a select")
            };
            options
                .iter()
                .map(|option| (option.value.clone(), option.label.clone()))
                .collect()
        };

        let printer = blank_of(Entity::Instance, "provisionActivity", &[]);
        assert_eq!(names(&printer), ["class", "details", "kept"]);
        assert!(!printer[0].column.optional);
        assert_eq!(options(&printer).len(), 5);
        assert_eq!(options(&printer)[0].1, "Escolha o tipo");
        let asked: Vec<_> = printer[1]
            .details
            .lines
            .iter()
            .map(|line| line.property.as_str())
            .collect();
        assert_eq!(asked, ["place", "agent", "date"]);

        let number = blank_of(Entity::Instance, "identifiedBy", &[]);
        assert_eq!(names(&number), ["class", "text", "details", "kept"]);
        let kinds = options(&number);
        assert_eq!(kinds.len(), 47);
        assert!(kinds.iter().all(|(class, _)| class != "Isbn"));
        // A cancelled ISBN is a statement, and its row keeps its kind.
        let cancelled = Statement {
            property: "identifiedBy".to_owned(),
            value: Value::Resource(Resource {
                class: "Isbn".to_owned(),
                label: Some("8500000000".to_owned()),
                statements: Vec::new(),
            }),
        };
        let kinds = options(&blank_of(
            Entity::Instance,
            "identifiedBy",
            std::slice::from_ref(&cancelled),
        ));
        assert!(kinds.iter().any(|(class, _)| class == "Isbn"));
        assert_eq!(
            options(&blank_of(Entity::Item, "identifiedBy", &[])).len(),
            48
        );
    }

    /// The probe of the audit (P3-CAT-01, `labels.js`) with its assertion inverted: 19 of
    /// 234 labels were in Portuguese, and now none is left in English.
    #[test]
    fn every_field_has_a_label_in_portuguese_and_the_ontology_s_term() {
        let t = I18n::portuguese().unwrap();
        let record = blank();
        let mut terms = std::collections::BTreeSet::new();
        for section in [
            work_sections(&t, &record),
            instance_sections(&t, &record),
            described_sections(&t, Entity::Hub, &[]),
            described_sections(&t, Entity::Item, &[]),
        ]
        .into_iter()
        .flatten()
        {
            for field in section.fields {
                if !field.ontology_label.is_empty() {
                    let own = t.ontology(field.property, "");
                    assert!(!own.is_empty(), "{} has no label", field.property);
                    assert_eq!(field.label(&t), own);
                }
                terms.insert(field.term);
            }
        }
        // What is no property of the ontology, or five of them, has no term.
        assert!(terms.contains("") && terms.contains("aspectRatio") && terms.contains("title"));
        let ratio = bibframe::property("aspectRatio").unwrap();
        let field = statement_field(&t, Entity::Work, ratio, &[]);
        assert_eq!(field.label(&t), "Proporção da imagem");
        assert_eq!(field.label(&I18n::english().unwrap()), "Aspect ratio");
    }
}
