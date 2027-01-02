// SPDX-License-Identifier: GPL-3.0-or-later
//! Positional authority columns. Repeated variant and reference columns retain their order.
use super::{ControlKey, MAX_RECORDS, Prepared, Reference, Unit};
use crate::{
    catalog::{AuthorityLink, NewSubject},
    import::table::{Delimiter, Encoding, TableReader},
};
use elzevir_domain::authority_relation::AuthorityRelation;
use elzevir_domain::catalog::{AuthorityLinkKind, SubjectKind};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Column {
    Agency,
    ExternalId,
    Kind,
    Preferred,
    Variant,
    RecordIdentifier,
    RealWorldIri,
    RelatedControl,
    Source,
    Omit,
}

pub(super) fn check(columns: &[Column]) -> Result<(), String> {
    if columns.len() > crate::import::table::MAX_TABLE_COLUMNS
        || [
            Column::Agency,
            Column::ExternalId,
            Column::Kind,
            Column::Preferred,
        ]
        .into_iter()
        .any(|key| columns.iter().filter(|c| **c == key).count() != 1)
    {
        return Err(
            "authority table needs a unique agency, identifier, native class and preferred form"
                .into(),
        );
    }
    Ok(())
}

fn heading(kind: SubjectKind, value: &str) -> NewSubject {
    NewSubject {
        kind,
        heading: value.into(),
        thesaurus: None,
        uncontrolled: false,
        subdivisions: Vec::new(),
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority: None,
    }
}

fn project(
    columns: &[Column],
    cells: &[String],
    offset: u64,
    encoding: Encoding,
) -> Result<Unit, &'static str> {
    if columns.len() != cells.len() {
        return Err("unexpected column count");
    }
    let get = |kind| {
        columns
            .iter()
            .zip(cells)
            .find_map(|(column, cell)| (*column == kind).then_some(cell.as_str()))
            .filter(|v| !v.trim().is_empty())
    };
    let kind = serde_json::from_value(serde_json::Value::String(
        get(Column::Kind).ok_or("missing class")?.into(),
    ))
    .map_err(|_| "unknown native class")?;
    let agency = get(Column::Agency).ok_or("missing agency")?;
    let number = get(Column::ExternalId).ok_or("missing control number")?;
    if agency.contains(['(', ')'])
        || agency.len() > 256
        || number.len() > 256
        || agency.chars().chain(number.chars()).any(char::is_control)
    {
        return Err("invalid control key");
    }
    let mut unit = Unit {
        key: Some(ControlKey {
            agency: agency.into(),
            number: number.into(),
        }),
        authorized: heading(
            kind,
            get(Column::Preferred).ok_or("missing preferred form")?,
        ),
        compound: false,
        variants: Vec::new(),
        sources: Vec::new(),
        relations: Vec::new(),
        identifiers: Vec::new(),
        heading_use: None,
        facts: Vec::new(),
        notes: Vec::new(),
        unprojected: Vec::new(),
        original: Vec::new(),
        offset,
        decoded: format!("{encoding:?}"),
    };
    for (position, (column, cell)) in columns.iter().zip(cells).enumerate() {
        if cell.is_empty() {
            continue;
        }
        match column {
            Column::Variant => unit.variants.push(heading(kind, cell)),
            Column::Source => unit.sources.push(cell.clone()),
            Column::RecordIdentifier | Column::RealWorldIri => {
                let kind = if *column == Column::RecordIdentifier {
                    AuthorityLinkKind::AuthorityRecord
                } else {
                    AuthorityLinkKind::RealWorldObject
                };
                unit.authorized.identifiers.push(AuthorityLink {
                    kind,
                    value: cell.clone(),
                });
            }
            Column::RelatedControl => {
                let (a, n) = cell
                    .strip_prefix('(')
                    .and_then(|s| s.split_once(')'))
                    .filter(|(a, n)| !a.is_empty() && !n.is_empty())
                    .ok_or("expected a qualified target control")?;
                unit.relations.push(Reference {
                    form: None,
                    target: Some(ControlKey {
                        agency: a.into(),
                        number: n.into(),
                    }),
                    field: position + 1,
                    needs_review: false,
                    relation: AuthorityRelation::Related,
                });
            }
            Column::Omit => unit.unprojected.push(position + 1),
            Column::Agency | Column::ExternalId | Column::Kind | Column::Preferred => {}
        }
    }
    Ok(unit)
}

pub(super) fn read(
    bytes: &[u8],
    delimiter: Delimiter,
    encoding: Encoding,
    columns: &[Column],
) -> Result<Prepared, String> {
    let mut table =
        TableReader::new(bytes, delimiter, encoding).map_err(|_| "invalid authority table")?;
    let header = table
        .next()
        .ok_or("missing authority header")?
        .map_err(|_| "invalid authority header")?;
    if header.cells.len() != columns.len() {
        return Err("authority header width differs from mapping".into());
    }
    let mut prepared = Prepared::default();
    for record in table {
        let row = record.map_err(|e| format!("invalid authority row {}", e.row))?;
        if prepared.units.len() >= MAX_RECORDS {
            return Err("authority row limit exceeded".into());
        }
        prepared.units.push(
            project(columns, &row.cells, row.offset, encoding)
                .map_err(|e| format!("row {}: {e}", row.number))?,
        );
    }
    let mut end = bytes.len();
    for unit in prepared.units.iter_mut().rev() {
        let start = usize::try_from(unit.offset).map_err(|_| "invalid source offset")?;
        unit.original = bytes
            .get(start..end)
            .ok_or("invalid authority row")?
            .to_vec();
        end = start;
    }
    Ok(prepared)
}
