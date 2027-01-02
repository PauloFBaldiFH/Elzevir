// SPDX-License-Identifier: GPL-3.0-or-later
//! The form of a focused Work or Instance, built from its profile
//! (docs/specs/catalog/editing.md, items 25 to 32). Each field's `change` and each
//! column's `name` are the edit's own JSON names, so the script sends what the route reads.

use elzevir_app::catalog::{NewRecord, NewSubject, TitleStart};
use elzevir_app::classification_rows;
use elzevir_app::profiles::{InstanceField, WorkField};
use elzevir_data::bibframe;
use elzevir_domain::catalog::{AgentKind, IdentifierKind, NoteKind, SubjectKind, WorkRelationKind};
use elzevir_domain::initial_articles::{filed, is_start, starts};
use elzevir_domain::statement::EntityKind;
use elzevir_web_templates::{
    ColumnKind, DetailCell, FieldAsked, FormCell, FormColumn, FormField, FormInput, FormOption,
    I18n, RecordForm,
};

use crate::concepts;
use crate::form_sections::work_sections;
use crate::icons::class_icon;

/// The serde names of the vocabularies, with their labels. A unit test checks each name
/// against the type's own serde form.
const AGENTS: &[(AgentKind, &str, &str)] = &[
    (AgentKind::Person, "person", "staff-agent-person"),
    (
        AgentKind::Organization,
        "organization",
        "staff-agent-organization",
    ),
    (AgentKind::Meeting, "meeting", "staff-agent-meeting"),
    (AgentKind::Family, "family", "staff-agent-family"),
];

const SUBJECTS: &[(SubjectKind, &str, &str)] = &[
    (SubjectKind::Topic, "topic", "staff-subject-topic"),
    (SubjectKind::Place, "place", "staff-subject-place"),
    (SubjectKind::Person, "person", "staff-subject-person"),
    (
        SubjectKind::Organization,
        "organization",
        "staff-subject-organization",
    ),
    (SubjectKind::Meeting, "meeting", "staff-subject-meeting"),
    (SubjectKind::Family, "family", "staff-subject-family"),
    (SubjectKind::Title, "title", "staff-subject-title"),
    (
        SubjectKind::GenreForm,
        "genre_form",
        "staff-subject-genre-form",
    ),
    (SubjectKind::Temporal, "temporal", "staff-subject-temporal"),
];

const IDENTIFIERS: &[(IdentifierKind, &str, &str)] = &[
    (IdentifierKind::Isbn, "isbn", "staff-identifier-isbn"),
    (IdentifierKind::Issn, "issn", "staff-identifier-issn"),
    (IdentifierKind::Lccn, "lccn", "staff-identifier-lccn"),
    (IdentifierKind::Ean, "ean", "staff-identifier-ean"),
    (
        IdentifierKind::SystemControlNumber,
        "system_control_number",
        "staff-identifier-system-control-number",
    ),
    (IdentifierKind::Doi, "doi", "staff-identifier-doi"),
    (IdentifierKind::Ismn, "ismn", "staff-identifier-ismn"),
    (
        IdentifierKind::OclcNumber,
        "oclc_number",
        "staff-identifier-oclc",
    ),
];

const NOTES: &[(NoteKind, &str, &str)] = &[
    (NoteKind::General, "general", "staff-fields-note-general"),
    (NoteKind::Contents, "contents", "staff-fields-note-contents"),
    (NoteKind::Local, "local", "staff-fields-note-local"),
];

/// The id of the page's list of LC relators (editing.md, item 45).
pub(crate) const RELATORS: &str = "lc-relators";

/// The value of a row's chosen entity: its number, or empty.
fn chosen(id: Option<i64>) -> String {
    id.map(|id| id.to_string()).unwrap_or_default()
}

/// The serde name of an agent kind.
pub(crate) fn agent_name(kind: AgentKind) -> &'static str {
    name_of(AGENTS, kind)
}

/// The agent class named `name` in the forms, such as `person`, and its label's message
/// key.
pub(crate) fn agent_kind(name: &str) -> Option<(AgentKind, &'static str)> {
    AGENTS
        .iter()
        .find(|(_, value, _)| *value == name)
        .map(|(kind, _, key)| (*kind, *key))
}

/// The label's message key of an agent kind.
pub(crate) fn agent_label_key(kind: AgentKind) -> &'static str {
    AGENTS
        .iter()
        .find(|(variant, _, _)| *variant == kind)
        .map_or("", |(_, _, key)| key)
}

fn name_of<T: PartialEq + Copy>(
    table: &[(T, &'static str, &'static str)],
    value: T,
) -> &'static str {
    table
        .iter()
        .find(|(variant, _, _)| *variant == value)
        .map_or("", |(_, name, _)| name)
}

/// The subject class named `name` in the forms, such as `genre_form`.
pub(crate) fn subject_kind(name: &str) -> Option<SubjectKind> {
    SUBJECTS
        .iter()
        .find(|(_, value, _)| *value == name)
        .map(|(kind, _, _)| *kind)
}

/// The forms' name of a subject class and its label's message key.
pub(crate) fn subject_names(kind: SubjectKind) -> Option<(&'static str, &'static str)> {
    SUBJECTS
        .iter()
        .find(|(subject, _, _)| *subject == kind)
        .map(|(_, value, label)| (*value, *label))
}

fn options<T>(t: &I18n, table: &[(T, &'static str, &'static str)]) -> Vec<FormOption> {
    table
        .iter()
        .map(|(_, value, key)| FormOption {
            value: (*value).to_owned(),
            label: t.get(key),
            icon: None,
        })
        .collect()
}

const fn column(
    name: &'static str,
    label_key: &'static str,
    kind: ColumnKind,
    optional: bool,
) -> FormColumn {
    FormColumn {
        name,
        label_key,
        kind,
        optional,
    }
}

fn cells(columns: &[FormColumn], values: Vec<String>) -> Vec<FormCell> {
    columns
        .iter()
        .cloned()
        .zip(values)
        .map(|(column, value)| FormCell {
            column,
            value,
            details: DetailCell::default(),
        })
        .collect()
}

fn rows(columns: &[FormColumn], stored: Vec<Vec<String>>, blank: Vec<String>) -> FormInput {
    FormInput::Rows {
        rows: stored.into_iter().map(|row| cells(columns, row)).collect(),
        blank: cells(columns, blank),
    }
}

fn text(value: Option<&str>) -> FormInput {
    FormInput::Text {
        value: value.unwrap_or_default().to_owned(),
        required: false,
    }
}

/// Whether a field holds a value.
pub(crate) fn is_filled(field: &FormField) -> bool {
    match &field.input {
        FormInput::Text { value, .. }
        | FormInput::LongText { value }
        | FormInput::Select { value, .. } => !value.is_empty(),
        FormInput::Rows { rows, .. } => !rows.is_empty(),
        FormInput::Values { values, .. } | FormInput::Texts { values, .. } => !values.is_empty(),
        FormInput::Group { cells } => cells.iter().any(|cell| !cell.value.is_empty()),
        FormInput::Check { checked } => *checked,
    }
}

fn field(
    change: &'static str,
    error: &'static str,
    label_key: &'static str,
    input: FormInput,
) -> FormField {
    FormField {
        change,
        error,
        label_key,
        input,
        property: "",
        ontology_label: "",
        term: "",
        inherited: None,
        expected: false,
        tucked: false,
        asked: FieldAsked::default(),
    }
}

/// The one field of the "+ Authority" form (docs/specs/catalog/authorities.md): the
/// class, the heading the suggestions complete, the role, and the role's details.
pub(crate) fn link_field(t: &I18n) -> FormField {
    let roles = [
        ("contribution", "link-role-contribution"),
        ("edition_contribution", "link-role-edition-contribution"),
        ("publisher", "link-role-publisher"),
        ("printer", "link-role-printer"),
        ("distributor", "link-role-distributor"),
        ("subject", "link-role-subject"),
        ("place", "link-role-place"),
    ]
    .into_iter()
    .map(|(value, key)| FormOption {
        value: value.to_owned(),
        label: t.get(key),
        icon: None,
    })
    .collect();
    let columns = [
        column(
            "kind",
            "link-column-class",
            ColumnKind::Select(options(t, SUBJECTS)),
            false,
        ),
        column("heading", "edit-column-heading", ColumnKind::Text, false),
        column("role", "link-column-role", ColumnKind::Select(roles), false),
        column(
            "relator",
            "link-column-relator",
            ColumnKind::Listed(RELATORS),
            true,
        ),
        column("thesaurus", "edit-column-thesaurus", ColumnKind::Text, true),
        // The control number of an authority approved from a source
        // (fontes-de-autoridade.md, item 19).
        column(
            "identifier",
            "link-column-identifier",
            ColumnKind::Hidden,
            true,
        ),
    ];
    let values = ["person", "", "contribution", "", "", ""].map(str::to_owned);
    field(
        "Link",
        "link",
        "link-authority-field",
        FormInput::Group {
            cells: cells(&columns, values.to_vec()),
        },
    )
}

/// The word the title of a Work is put in order by: the one the language decides, or one
/// of the first words of the title (title-order.md, item 17).
fn title_order_field(t: &I18n, record: &NewRecord) -> FormField {
    /// Words of the title offered.
    const WORDS: usize = 5;
    let title = record.work_title.as_str();
    let said = record
        .instance
        .nonsort
        .work
        .filter(|count| is_start(title, *count));
    let option = |start: TitleStart, key, from: &str| FormOption {
        value: start.into(),
        label: t.get_with(key, "title", from),
        icon: None,
    };
    let mut starts = starts(title, WORDS);
    if let Some(count) = said.filter(|said| starts.iter().all(|(count, _)| count != said)) {
        let from = title.chars().skip(usize::from(count));
        let at = title.len() - from.map(char::len_utf8).sum::<usize>();
        starts.push((count, title.get(at..).unwrap_or(title)));
    }
    let mut options = vec![option(
        TitleStart::Automatic,
        "staff-title-order-automatic",
        filed(title, None, &record.languages),
    )];
    options.extend(
        starts
            .into_iter()
            .map(|(count, from)| option(TitleStart::After(count), "staff-title-order-from", from)),
    );
    field(
        "TitleOrder",
        "title-order",
        "staff-fields-title-order",
        FormInput::Select {
            value: said.map_or(TitleStart::Automatic, TitleStart::After).into(),
            options,
        },
    )
}

pub(crate) fn work_field(t: &I18n, record: &NewRecord, part: WorkField) -> FormField {
    match part {
        WorkField::Title => field(
            "Title",
            "title",
            "staff-fields-preferred-title",
            FormInput::Text {
                value: record.work_title.clone(),
                required: true,
            },
        ),
        WorkField::TitleOrder => title_order_field(t, record),
        WorkField::Classes => classes_field(
            t,
            EntityKind::Work,
            &record.work_description.classes,
            "staff-fields-work-classes",
        ),
        WorkField::Contributions => contributions_field(t, record),
        WorkField::Classification => classification_field(t, record),
        WorkField::Languages => field(
            "Languages",
            "languages",
            "staff-fields-languages",
            FormInput::Values {
                values: record.languages.clone(),
                options: concepts::languages(t, &record.languages),
            },
        ),
        WorkField::Subjects => subjects_field(t, &record.subjects),
        WorkField::Relations => relations_field(t, record),
        WorkField::Summary => field(
            "Summary",
            "summary",
            "staff-fields-summary",
            FormInput::LongText {
                value: record.summary.clone().unwrap_or_default(),
            },
        ),
        WorkField::Audience => field(
            "Audience",
            "audience",
            "staff-fields-audience",
            text(record.audience.as_deref()),
        ),
    }
}

pub(crate) fn instance_field(
    t: &I18n,
    record: &NewRecord,
    new_identifier: IdentifierKind,
    part: InstanceField,
) -> FormField {
    let instance = &record.instance;
    match part {
        InstanceField::Title => field(
            "Title",
            "title",
            "staff-fields-title",
            FormInput::Text {
                value: instance.title.clone(),
                required: true,
            },
        ),
        InstanceField::Edition => field(
            "Edition",
            "edition",
            "staff-fields-edition",
            text(instance.edition.as_deref()),
        ),
        InstanceField::Place => field(
            "Place",
            "place",
            "staff-fields-place",
            text(instance.place.as_deref()),
        ),
        InstanceField::Publisher => field(
            "Publisher",
            "publisher",
            "staff-fields-publisher",
            text(instance.publisher.as_deref()),
        ),
        InstanceField::Date => field(
            "Date",
            "date",
            "staff-fields-date",
            text(instance.date.as_deref()),
        ),
        InstanceField::Extent => field(
            "Extent",
            "extent",
            "staff-fields-extent",
            text(instance.extent.as_deref()),
        ),
        InstanceField::Series => field(
            "Series",
            "series",
            "staff-fields-series",
            text(instance.series.as_deref()),
        ),
        InstanceField::Identifiers => identifiers_field(t, record, new_identifier),
        InstanceField::Notes => notes_field(t, record),
        InstanceField::Classes => classes_field(
            t,
            EntityKind::Instance,
            &instance.description.classes,
            "staff-fields-instance-classes",
        ),
        InstanceField::OpacHidden => field(
            "OpacHidden",
            "opac_hidden",
            "staff-fields-opac-hidden",
            FormInput::Check {
                checked: instance.opac_hidden,
            },
        ),
    }
}

/// The form of the Work of `record`, read at `version`.
pub(crate) fn work_form<'a>(
    t: &'a I18n,
    record: &NewRecord,
    work: i64,
    version: i64,
) -> RecordForm<'a> {
    RecordForm {
        borrowed: None,
        t,
        endpoint: format!("/equipe/acervo/obra/{work}"),
        version,
        sections: work_sections(t, record),
        history: Some(format!("/equipe/acervo/obra/{work}/historico")),
        authority: None,
        missing: None,
        lens: None,
    }
}

/// The form of the Instance of `record`, read at `version`.
pub(crate) fn instance_form<'a>(
    t: &'a I18n,
    record: &NewRecord,
    instance: i64,
    version: i64,
) -> RecordForm<'a> {
    RecordForm {
        borrowed: None,
        t,
        endpoint: format!("/equipe/acervo/instancia/{instance}"),
        version,
        sections: crate::host_field::edited_instance_sections(t, record),
        history: Some(format!("/equipe/acervo/instancia/{instance}/historico")),
        authority: None,
        missing: None,
        lens: None,
    }
}

fn contributions_field(t: &I18n, record: &NewRecord) -> FormField {
    let columns = [
        column("heading", "edit-column-name", ColumnKind::Text, false),
        column(
            "kind",
            "edit-column-kind",
            ColumnKind::Select(options(t, AGENTS)),
            false,
        ),
        column(
            "role",
            "edit-column-role",
            ColumnKind::Listed(RELATORS),
            true,
        ),
        column("primary", "staff-fields-primary", ColumnKind::Check, false),
        column("authority", "edit-column-heading", ColumnKind::Chosen, true),
        column(
            "identifiers",
            "edit-column-heading",
            ColumnKind::Approved,
            true,
        ),
    ];
    let stored = record
        .contributions
        .iter()
        .map(|contribution| {
            vec![
                contribution.heading.clone(),
                name_of(AGENTS, contribution.kind).to_owned(),
                contribution.role.clone().unwrap_or_default(),
                contribution.primary.to_string(),
                chosen(contribution.authority.map(|agent| agent.0)),
                String::new(),
            ]
        })
        .collect();
    let blank = vec![
        String::new(),
        "person".to_owned(),
        String::new(),
        "false".to_owned(),
        String::new(),
        String::new(),
    ];
    field(
        "Contributions",
        "contributions",
        "staff-fields-contributions",
        rows(&columns, stored, blank),
    )
}

/// The classification schemes offered by name, after none (editing.md, item 49).
const SCHEMES: &[((), &str, &str)] = &[
    ((), "", "edit-scheme-none"),
    ((), "ddc", "edit-scheme-ddc"),
    ((), "udc", "edit-scheme-udc"),
    ((), "lcc", "edit-scheme-lcc"),
];

/// Whether a DDC or UDC number is of the full or the abridged edition, after none.
const VERSIONS: &[((), &str, &str)] = &[
    ((), "", "edit-version-none"),
    ((), "full", "edit-version-full"),
    ((), "abridged", "edit-version-abridged"),
];

/// The Work's classifications, the main one first, each a number, its scheme and, for
/// the DDC and the UDC, the edition and whether it is full or abridged (editing.md,
/// item 50).
fn classification_field(t: &I18n, record: &NewRecord) -> FormField {
    let columns = [
        column("number", "edit-column-number", ColumnKind::Text, true),
        column(
            "scheme",
            "edit-column-scheme",
            ColumnKind::Coded(options(t, SCHEMES)),
            true,
        ),
        column(
            "edition",
            "edit-column-edition",
            ColumnKind::Labelled("edit-column-edition-example"),
            true,
        ),
        column(
            "version",
            "edit-column-version",
            ColumnKind::Select(options(t, VERSIONS)),
            true,
        ),
        column("kept", "edit-column-kept", ColumnKind::Hidden, true),
    ];
    let mut stored: Vec<Vec<String>> = classification_rows::rows_of(record)
        .into_iter()
        .map(|row| {
            [row.number, row.scheme, row.edition, row.version, row.kept]
                .map(Option::unwrap_or_default)
                .to_vec()
        })
        .collect();
    let blank = vec![
        String::new(),
        "ddc".to_owned(),
        String::new(),
        String::new(),
        String::new(),
    ];
    // A Work without a classification shows one row to fill, as the number used to be.
    if stored.is_empty() {
        stored.push(blank.clone());
    }
    field(
        "Classifications",
        "classification",
        "staff-fields-classification",
        rows(&columns, stored, blank),
    )
}

fn subjects_field(t: &I18n, subjects: &[NewSubject]) -> FormField {
    let pieces = options(t, SUBJECTS)
        .into_iter()
        .filter(|option| SUBDIVISIONS.contains(&option.value.as_str()))
        .collect();
    let columns = [
        column("heading", "edit-column-heading", ColumnKind::Text, false),
        column(
            "kind",
            "edit-column-kind",
            ColumnKind::Select(options(t, SUBJECTS)),
            false,
        ),
        column("thesaurus", "edit-column-thesaurus", ColumnKind::Text, true),
        column(
            "uncontrolled",
            "edit-column-uncontrolled",
            ColumnKind::Check,
            false,
        ),
        column("authority", "edit-column-heading", ColumnKind::Chosen, true),
        column(
            "identifiers",
            "edit-column-heading",
            ColumnKind::Approved,
            true,
        ),
        column(
            "subdivisions",
            "edit-column-subdivision",
            ColumnKind::Subdivisions(pieces),
            false,
        ),
    ];
    let stored = subjects
        .iter()
        .map(|subject| {
            let (main, pieces) = subject_pieces(subject);
            vec![
                main.to_owned(),
                name_of(SUBJECTS, subject.kind).to_owned(),
                subject.thesaurus.clone().unwrap_or_default(),
                subject.uncontrolled.to_string(),
                chosen(subject.authority.map(|id| id.0)),
                String::new(),
                FormCell::pieces_value(pieces),
            ]
        })
        .collect();
    let blank = vec![
        String::new(),
        "topic".to_owned(),
        String::new(),
        "false".to_owned(),
        String::new(),
        String::new(),
        String::new(),
    ];
    field(
        "Subjects",
        "subjects",
        "staff-fields-subjects",
        rows(&columns, stored, blank),
    )
}

/// The kinds a subdivision can have, by their form names: the components of a
/// `madsrdf:ComplexSubject` after the first (editing.md, item 46).
const SUBDIVISIONS: [&str; 4] = ["topic", "place", "temporal", "genre_form"];

/// A subject's main term and its subdivisions, each with its kind's form name: the stored
/// kinds name the last subdivisions, and one without a kind is a topic.
fn subject_pieces(subject: &NewSubject) -> (&str, Vec<(&'static str, &str)>) {
    let mut parts = subject.heading.split(" -- ");
    let main = parts.next().unwrap_or_default();
    let texts: Vec<&str> = parts.collect();
    let untyped = texts.len().saturating_sub(subject.subdivisions.len());
    let kinds = std::iter::repeat_n("topic", untyped).chain(
        subject
            .subdivisions
            .iter()
            .map(|kind| name_of(SUBJECTS, *kind)),
    );
    (main, kinds.zip(texts).collect())
}

const RELATIONS: &[(WorkRelationKind, &str, &str)] = &[
    (
        WorkRelationKind::TranslationOf,
        "translation_of",
        "staff-relation-translation-of",
    ),
    (
        WorkRelationKind::AdaptationOf,
        "adaptation_of",
        "staff-relation-adaptation-of",
    ),
    (
        WorkRelationKind::PartOf,
        "part_of",
        "staff-relation-part-of",
    ),
    (
        WorkRelationKind::SupplementTo,
        "supplement_to",
        "staff-relation-supplement-to",
    ),
    (
        WorkRelationKind::ContinuationOf,
        "continuation_of",
        "staff-relation-continuation-of",
    ),
];

/// The Works this one relates to, each by its number (bibframe-completo.md, step 6d).
/// The subclasses of the entity's class, one select per row, with the ontology's labels
/// and the icon of the kind each stands for (bibframe-completo.md, item 14).
fn classes_field(
    t: &I18n,
    entity: EntityKind,
    classes: &[String],
    label_key: &'static str,
) -> FormField {
    let parent = entity.bibframe().class_name();
    let mut options: Vec<FormOption> = bibframe::subclasses(parent)
        .map(|class| FormOption {
            value: class.name.to_owned(),
            label: t.ontology(class.name, class.label),
            icon: class_icon(class.name),
        })
        .collect();
    options.sort_by(|a, b| elzevir_domain::names::compare(&a.label, &b.label));
    // A new row starts with no class; an empty one is dropped when the form is sent.
    options.insert(
        0,
        FormOption {
            value: String::new(),
            label: String::new(),
            icon: None,
        },
    );
    let columns = [column(
        "class",
        "edit-column-class",
        ColumnKind::Select(options),
        false,
    )];
    let stored = classes.iter().map(|class| vec![class.clone()]).collect();
    field(
        "Classes",
        "classes",
        label_key,
        rows(&columns, stored, vec![String::new()]),
    )
}

fn relations_field(t: &I18n, record: &NewRecord) -> FormField {
    let columns = [
        column(
            "kind",
            "edit-column-kind",
            ColumnKind::Select(options(t, RELATIONS)),
            false,
        ),
        column("work", "edit-column-work", ColumnKind::Number, false),
    ];
    let stored = record
        .relations
        .iter()
        .map(|relation| {
            vec![
                name_of(RELATIONS, relation.kind).to_owned(),
                relation.work.0.to_string(),
            ]
        })
        .collect();
    let blank = vec!["translation_of".to_owned(), String::new()];
    field(
        "Relations",
        "relations",
        "staff-fields-relations",
        rows(&columns, stored, blank),
    )
}

fn identifiers_field(t: &I18n, record: &NewRecord, new_identifier: IdentifierKind) -> FormField {
    let columns = [
        column(
            "kind",
            "edit-column-kind",
            ColumnKind::Select(options(t, IDENTIFIERS)),
            false,
        ),
        column("value", "edit-column-value", ColumnKind::Text, false),
        column("qualifier", "edit-column-qualifier", ColumnKind::Text, true),
    ];
    let stored = record
        .instance
        .identifiers
        .iter()
        .map(|identifier| {
            vec![
                name_of(IDENTIFIERS, identifier.kind).to_owned(),
                identifier.value.clone(),
                identifier.qualifier.clone().unwrap_or_default(),
            ]
        })
        .collect();
    let blank = vec![
        name_of(IDENTIFIERS, new_identifier).to_owned(),
        String::new(),
        String::new(),
    ];
    field(
        "Identifiers",
        "identifiers",
        "staff-fields-identifiers",
        rows(&columns, stored, blank),
    )
}

fn notes_field(t: &I18n, record: &NewRecord) -> FormField {
    let columns = [
        column(
            "kind",
            "edit-column-kind",
            ColumnKind::Select(options(t, NOTES)),
            false,
        ),
        column("text", "edit-column-text", ColumnKind::Text, false),
    ];
    let stored = record
        .instance
        .notes
        .iter()
        .map(|note| vec![name_of(NOTES, note.kind).to_owned(), note.text.clone()])
        .collect();
    let blank = vec!["general".to_owned(), String::new()];
    field(
        "Notes",
        "notes",
        "edit-field-notes",
        rows(&columns, stored, blank),
    )
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;
    use serde::de::value::{Error, StrDeserializer};

    use super::*;

    fn parses<'de, T: Deserialize<'de> + PartialEq + std::fmt::Debug>(name: &'de str, expected: T) {
        let parsed = T::deserialize(StrDeserializer::<Error>::new(name));
        assert_eq!(parsed.ok(), Some(expected), "{name}");
    }

    /// Every message key the staff catalog's Rust code names exists in the English messages.
    #[test]
    fn every_key_named_in_code_exists() {
        let t = I18n::english().unwrap();
        let sources = [
            include_str!("record_form.rs"),
            include_str!("record_fields.rs"),
            include_str!("form_sections.rs"),
            include_str!("../../elzevir-app/src/editing.rs"),
            include_str!("../../elzevir-app/src/creating.rs"),
        ];
        let mut missing = Vec::new();
        for source in sources {
            for chunk in source.split('"').skip(1).step_by(2) {
                let is_key = ["staff-", "edit-", "content-", "carrier-"]
                    .iter()
                    .any(|prefix| chunk.starts_with(prefix))
                    && !chunk.contains(' ');
                if is_key && !t.has(chunk) {
                    missing.push(chunk.to_owned());
                }
            }
        }
        assert!(missing.is_empty(), "missing Fluent keys: {missing:?}");
    }

    #[test]
    fn every_name_is_the_serde_name_of_its_variant() {
        for (kind, name, _) in AGENTS {
            parses(name, *kind);
        }
        assert_eq!(AGENTS.len(), AgentKind::ALL.len());
        for (kind, name, _) in SUBJECTS {
            parses(name, *kind);
        }
        assert_eq!(SUBJECTS.len(), SubjectKind::ALL.len());
        for (kind, name, _) in IDENTIFIERS {
            parses(name, *kind);
        }
        assert_eq!(IDENTIFIERS.len(), IdentifierKind::ALL.len());
        for (kind, name, _) in RELATIONS {
            parses(name, *kind);
        }
        assert_eq!(RELATIONS.len(), WorkRelationKind::ALL.len());
        for (kind, name, _) in NOTES {
            parses(name, *kind);
        }
        assert_eq!(NOTES.len(), NoteKind::ALL.len());
    }

    /// A stored subject shows its subdivisions as pieces, the stored kinds naming the last
    /// ones (editing.md, item 46).
    #[test]
    fn a_stored_subject_shows_its_subdivisions_as_pieces() {
        use askama::Template;

        let stored = NewSubject {
            kind: SubjectKind::Topic,
            heading: "Contos -- Crítica -- Brasil -- Século XX".to_owned(),
            thesaurus: None,
            uncontrolled: false,
            subdivisions: vec![SubjectKind::Place, SubjectKind::Temporal],
            name_parts: Vec::new(),
            identifiers: Vec::new(),
            authority: None,
        };
        assert_eq!(
            subject_pieces(&stored),
            (
                "Contos",
                vec![
                    ("topic", "Crítica"),
                    ("place", "Brasil"),
                    ("temporal", "Século XX")
                ]
            )
        );
        let t = I18n::english().unwrap();
        let form = RecordForm {
            borrowed: None,
            t: &t,
            endpoint: String::new(),
            version: 1,
            sections: vec![elzevir_web_templates::FormSection {
                heading_key: Some("staff-fields-subjects"),
                name: None,
                folded: false,
                out: false,
                fields: vec![subjects_field(&t, &[stored])],
            }],
            history: None,
            authority: None,
            missing: None,
            lens: None,
        };
        let html = form.render().unwrap();
        assert!(html.contains(r#"data-name="heading" value="Contos""#));
        assert!(html.contains(r#"<option value="place" selected>"#));
        assert!(html.contains(r#"<input type="text" class="piece-text" value="Brasil""#));
        assert!(html.contains(r#"value="Século XX""#));
        // The kinds a piece offers are the subdivisions', not the subjects'.
        let pieces = html.split("piece-kind").nth(1).unwrap();
        assert!(!pieces.split("</select>").next().unwrap().contains("person"));
    }

    #[test]
    fn the_classification_scheme_is_chosen_or_typed_as_another_code() {
        use askama::Template;

        let t = I18n::english().unwrap();
        let render = |scheme: Option<&str>| {
            let mut record = crate::new_record::blank();
            record.classification = Some("340.08".to_owned());
            record.classification_scheme = scheme.map(str::to_owned);
            RecordForm {
                borrowed: None,
                t: &t,
                endpoint: String::new(),
                version: 1,
                sections: vec![elzevir_web_templates::FormSection {
                    heading_key: None,
                    name: None,
                    folded: false,
                    out: false,
                    fields: vec![classification_field(&t, &record)],
                }],
                history: None,
                authority: None,
                missing: None,
                lens: None,
            }
            .render()
            .unwrap()
        };
        let ddc = render(Some("ddc"));
        assert!(ddc.contains(r#"<option value="ddc" selected>"#));
        assert!(ddc.contains(r#"data-name="scheme" data-optional value="ddc""#));
        assert!(ddc.contains(r#"maxlength="100" hidden>"#));
        let other = render(Some("cddir"));
        assert!(other.contains(r#"<option value="*" selected>Other…</option>"#));
        assert!(other.contains(r#"value="cddir""#));
        assert!(other.contains(
            r#"value="cddir" aria-label="Scheme code" placeholder="Scheme code" maxlength="100">"#
        ));
        let none = render(None);
        assert!(none.contains(r#"<option value="" selected>No scheme</option>"#));
    }
}
