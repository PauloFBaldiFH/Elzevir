// SPDX-License-Identifier: GPL-3.0-or-later
//! The "Contained in" field of the Instance form (docs/specs/catalog/parts-and-host.md,
//! item 21): one row per host entry, each a stored entry kept with its place, a record of
//! the catalog chosen in the find-a-record dialog, or a host described in the row.

use elzevir_app::catalog::NewRecord;
use elzevir_app::host_view::{EntryText, host_entries};
use elzevir_web_templates::{
    ColumnKind, DetailCell, FormCell, FormColumn, FormField, FormInput, FormSection, I18n,
};

use crate::form_sections::instance_sections;

/// The section the field opens.
const RELATIONS: &str = "edit-section-relations";

/// The sections of the form that edits a stored Instance: every field of
/// [`instance_sections`] and "Contained in" first among the relations. A new record has
/// no such field: "New part" gives it its host (item 23).
pub(crate) fn edited_instance_sections(t: &I18n, record: &NewRecord) -> Vec<FormSection> {
    let mut sections = instance_sections(t, record);
    if let Some(section) = sections
        .iter_mut()
        .find(|section| section.heading_key == Some(RELATIONS))
    {
        section.fields.insert(0, hosts_field(record));
    }
    sections
}

/// The field: a stored entry shows its host as text and keeps its place editable; a new
/// row chooses a record or describes the host.
fn hosts_field(record: &NewRecord) -> FormField {
    let rows = host_entries(&record.instance.description.statements)
        .into_iter()
        .enumerate()
        .map(|(position, entry)| kept_row(position, entry))
        .collect();
    let blank = vec![
        cell("kept", ColumnKind::Hidden, String::new()),
        cell("record", ColumnKind::Chosen, String::new()),
        cell("host", ColumnKind::HostChooser, String::new()),
        cell("title", ColumnKind::Text, String::new()),
        cell("author", ColumnKind::Text, String::new()),
        cell("publication", ColumnKind::Text, String::new()),
        cell("issn", ColumnKind::Text, String::new()),
        cell("isbn", ColumnKind::Text, String::new()),
        cell("place", ColumnKind::Text, String::new()),
    ];
    FormField {
        change: "Hosts",
        error: "hosts",
        label_key: "staff-fields-hosts",
        input: FormInput::Rows { rows, blank },
        property: "",
        ontology_label: "",
        inherited: None,
    }
}

fn kept_row(position: usize, entry: EntryText) -> Vec<FormCell> {
    vec![
        cell("kept", ColumnKind::Hidden, position.to_string()),
        cell("host", ColumnKind::HostKept, summary(&entry)),
        cell("place", ColumnKind::Text, entry.place.unwrap_or_default()),
    ]
}

/// How a stored entry names its host: its relationship text, title, author and
/// publication, or its control numbers when it has no title.
fn summary(entry: &EntryText) -> String {
    let host = &entry.described;
    let named = match &host.title {
        Some(title) => [Some(title), host.author.as_ref(), host.publication.as_ref()]
            .into_iter()
            .flatten()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(" · "),
        None => host.numbers.join(", "),
    };
    match &entry.relationship {
        Some(relationship) => format!("{relationship}: {named}"),
        None => named,
    }
}

fn cell(name: &'static str, kind: ColumnKind, value: String) -> FormCell {
    FormCell {
        column: FormColumn {
            name,
            label_key: label_key(name),
            kind,
            optional: true,
        },
        value,
        details: DetailCell::default(),
    }
}

const fn label_key(name: &str) -> &'static str {
    match name.as_bytes() {
        b"title" => "hosts-column-title",
        b"author" => "hosts-column-author",
        b"publication" => "hosts-column-publication",
        b"issn" => "hosts-column-issn",
        b"isbn" => "hosts-column-isbn",
        b"place" => "hosts-column-place",
        b"kept" => "edit-column-kept",
        _ => "hosts-column-host",
    }
}

#[cfg(test)]
mod tests {
    use elzevir_app::host_editing::{HostDescription, described_entry};
    use elzevir_web_templates::I18n;

    use super::*;

    #[test]
    fn a_stored_entry_is_a_kept_row_and_the_field_opens_the_relations() {
        let mut record = crate::new_record::blank();
        record.instance.description.statements = vec![described_entry(
            &HostDescription {
                title: Some("Revista inventada".to_owned()),
                publication: Some("Cidade, 2024".to_owned()),
                ..HostDescription::default()
            },
            Some("v. 2"),
        )];
        let t = I18n::english().unwrap();
        let sections = edited_instance_sections(&t, &record);
        let relations = sections
            .iter()
            .find(|section| section.heading_key == Some(RELATIONS))
            .unwrap();
        let field = &relations.fields[0];
        assert_eq!(field.change, "Hosts");
        let FormInput::Rows { rows, blank } = &field.input else {
            panic!("rows")
        };
        let values: Vec<&str> = rows[0].iter().map(|cell| cell.value.as_str()).collect();
        assert_eq!(values, ["0", "Revista inventada · Cidade, 2024", "v. 2"]);
        assert_eq!(blank.len(), 9);
        // The generic relations field does not show the entry again.
        assert!(relations.fields.iter().skip(1).all(
            |field| !matches!(&field.input, FormInput::Rows { rows, .. } if !rows.is_empty())
        ));
    }
}
