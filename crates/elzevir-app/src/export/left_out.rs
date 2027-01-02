// SPDX-License-Identifier: GPL-3.0-or-later
//! What of a stored record a MARC export leaves out
//! (docs/specs/catalog/marc-left-out.md).
//!
//! The answer is measured, not listed: the record is written as the export writes it, read
//! back as the import reads it, and what neither came back nor stands in the file is what
//! was left out. So a mapping written later changes the answer without a change here.

use elzevir_domain::catalog::InstanceId;
use elzevir_domain::statement::{Description, Statement, Value};
use elzevir_marc::{Field, Limits, NoteBlock, Record, RecordRef};

use super::edition_links::goes;
use super::{
    ExportFailure, RecordFormat, RecordSource, StoredRecord, stored_record, to_unimarc, unchanged,
    written_record,
};
use crate::catalog::{CatalogReadError, NewContribution, NewRecord, NewSubject};
use crate::hosts::own_control_number;
use crate::marc_mapping::marc_to_bibframe;

/// What one export of a record leaves out. The BIBFRAME export has all of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LeftOut {
    /// Classes and statements of the Work.
    pub work: Description,
    /// Classes and statements of the Instance.
    pub instance: Description,
    /// Contributors of the Work whose role did not go, in order.
    pub roles: Vec<NewContribution>,
    /// The contributors of this Instance alone whom the format does not have yet
    /// (authorities.md, items 97 and 102).
    pub edition_contributions: Vec<NewContribution>,
    /// Its places of publication, in UNIMARC; MARC 21 has them in `751`.
    pub edition_places: Vec<NewSubject>,
    /// Links to other Works of this catalog, which are numbers of this catalog alone.
    pub relations: usize,
    /// Whether it goes with no number of its own (item 13a). It is no loss of what the record
    /// says, so [`LeftOut::is_empty`] does not look at it.
    pub unnumbered: bool,
}

impl LeftOut {
    /// Whether everything goes.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.work.classes.is_empty()
            && self.work.statements.is_empty()
            && self.instance.classes.is_empty()
            && self.instance.statements.is_empty()
            && self.roles.is_empty()
            && self.edition_contributions.is_empty()
            && self.edition_places.is_empty()
            && self.relations == 0
    }
}

/// What `instance` loses in `format`; `None` when it does not exist or is the book of a
/// partner library, which no export takes along.
///
/// # Errors
///
/// [`super::RecordExportError`] when the catalog cannot be read or the record cannot be
/// written.
pub fn left_out_of<S: RecordSource + ?Sized>(
    source: &S,
    instance: InstanceId,
    format: RecordFormat,
    limits: &Limits,
) -> Result<Option<LeftOut>, super::RecordExportError> {
    if source.of_partner(instance)? {
        return Ok(None);
    }
    let Some(stored) = stored_record(source, instance)? else {
        return Ok(None);
    };
    Ok(Some(of_stored(&stored, format, limits)?))
}

/// [`left_out`] with what the links of the Instance itself lose.
pub(super) fn of_stored(
    stored: &StoredRecord,
    format: RecordFormat,
    limits: &Limits,
) -> Result<LeftOut, ExportFailure> {
    let mut left = left_out(&stored.record, format, limits)?;
    let unimarc = matches!(format, RecordFormat::Unimarc | RecordFormat::UnimarcXml);
    left.edition_contributions = stored
        .edition_contributions
        .iter()
        .filter(|contribution| unimarc || !goes(contribution))
        .cloned()
        .collect();
    if unimarc {
        left.edition_places.clone_from(&stored.edition_places);
    }
    Ok(left)
}

/// What an export of several records leaves out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SelectionLeftOut {
    /// The records that lose something, in the order asked.
    pub poorer: Vec<(InstanceId, LeftOut)>,
    /// The records that cannot be written at all.
    pub failed: Vec<InstanceId>,
    /// How many go with no number of their own.
    pub unnumbered: usize,
}

/// What each of `instances` loses in `format`.
///
/// # Errors
///
/// When the catalog cannot be read.
pub fn left_out_of_each<S: RecordSource + ?Sized>(
    source: &S,
    instances: &[InstanceId],
    format: RecordFormat,
    limits: &Limits,
) -> Result<SelectionLeftOut, CatalogReadError> {
    let mut of_each = SelectionLeftOut::default();
    for &instance in instances {
        match left_out_of(source, instance, format, limits) {
            Ok(Some(left)) => {
                of_each.unnumbered += usize::from(left.unnumbered);
                if !left.is_empty() {
                    of_each.poorer.push((instance, left));
                }
            }
            Ok(None) => {}
            Err(super::RecordExportError::Read(error)) => return Err(error),
            Err(super::RecordExportError::Failure(_)) => of_each.failed.push(instance),
        }
    }
    Ok(of_each)
}

/// What `record` loses in `format`.
///
/// # Errors
///
/// [`ExportFailure`] when the record cannot be written.
pub fn left_out(
    record: &NewRecord,
    format: RecordFormat,
    limits: &Limits,
) -> Result<LeftOut, ExportFailure> {
    let unnumbered = own_control_number(&record.instance.description.statements).is_none();
    if matches!(format, RecordFormat::Marc21 | RecordFormat::MarcXml)
        && goes_as_it_came(record, limits)
    {
        return Ok(LeftOut {
            unnumbered,
            ..LeftOut::default()
        });
    }
    let (written, as_marc21) = match format {
        RecordFormat::Marc21 | RecordFormat::MarcXml => {
            let written = written_record(record, limits)?;
            fits(&written, format, NoteBlock::Marc21)?;
            (written.clone(), written)
        }
        RecordFormat::Unimarc | RecordFormat::UnimarcXml => {
            let written = to_unimarc(record, limits)?;
            fits(&written, format, NoteBlock::Unimarc)?;
            let back = crate::unimarc::to_marc21(&written);
            (written, back)
        }
    };
    // A file the import refuses brings nothing back; its texts still count.
    let back = marc_to_bibframe(&as_marc21, None).unwrap_or_default();
    let sent = Sent::new(&written, &back);
    Ok(LeftOut {
        work: sent.missing(&record.work_description, &back.work_description),
        instance: sent.missing(&record.instance.description, &back.instance.description),
        roles: record
            .contributions
            .iter()
            .filter(|wanted| !sent.role(wanted, &back.contributions))
            .cloned()
            .collect(),
        edition_contributions: Vec::new(),
        edition_places: Vec::new(),
        relations: record.relations.len(),
        unnumbered,
    })
}

/// Refuses a record that does not fit in `format`.
fn fits(written: &Record, format: RecordFormat, notes: NoteBlock) -> Result<(), ExportFailure> {
    if matches!(format, RecordFormat::MarcXml | RecordFormat::UnimarcXml) {
        return Ok(());
    }
    let mut written = written.clone();
    written.split_long_notes(notes);
    written
        .write_iso2709(&mut Vec::new())
        .map_err(ExportFailure::Write)
}

/// Whether the MARC21 export of `record` is its stored bytes.
fn goes_as_it_came(record: &NewRecord, limits: &Limits) -> bool {
    record
        .source
        .as_deref()
        .and_then(|source| RecordRef::parse(source, limits).ok())
        .is_some_and(|source| unchanged(record, &Record::from_ref(&source)))
}

/// What stands in the written file.
struct Sent {
    /// The text of each subfield.
    texts: Vec<String>,
    /// Every coded value and class that reading the file back gives.
    codes: Vec<(String, String)>,
    /// The days of the record itself that reading the file back gives. They go in control
    /// fields (`005` and `008`), which have no subfields.
    days: Vec<String>,
}

impl Sent {
    fn new(written: &Record, back: &NewRecord) -> Self {
        let texts = written
            .fields
            .iter()
            .filter_map(|field| match field {
                Field::Data { subfields, .. } => Some(subfields),
                Field::Control { .. } => None,
            })
            .flatten()
            .map(|subfield| String::from_utf8_lossy(&subfield.value).into_owned())
            .collect();
        let mut codes = Vec::new();
        for description in [&back.work_description, &back.instance.description] {
            description
                .statements
                .iter()
                .for_each(|statement| codes_of(statement, &mut codes));
        }
        let days = back
            .instance
            .description
            .statements
            .iter()
            .filter_map(|statement| match &statement.value {
                Value::Resource(admin) if statement.property == "adminMetadata" => Some(admin),
                _ => None,
            })
            .flat_map(|admin| &admin.statements)
            .filter(|inner| matches!(inner.property.as_str(), "creationDate" | "changeDate"))
            .filter_map(|inner| match &inner.value {
                Value::Literal { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect();
        Self { texts, codes, days }
    }

    /// The classes and statements of `wanted` that did not go.
    fn missing(&self, wanted: &Description, back: &Description) -> Description {
        let mut left: Vec<&Statement> = back.statements.iter().collect();
        let statements = wanted
            .statements
            .iter()
            .filter(|statement| {
                if let Some(at) = left.iter().position(|other| other == statement) {
                    left.swap_remove(at);
                    return false;
                }
                !self.has(&statement.value)
            })
            .cloned()
            .collect();
        Description {
            classes: wanted
                .classes
                .iter()
                .filter(|class| !back.classes.contains(class) && *class != PRINT)
                .cloned()
                .collect(),
            statements,
        }
    }

    /// Whether every text and every code of `value` went, in whatever form. A link to a
    /// record of this catalog says nothing outside it.
    fn has(&self, value: &Value) -> bool {
        match value {
            Value::Literal { text, .. } | Value::Iri(text) => {
                self.days.contains(text) || self.says(text)
            }
            Value::Concept { scheme, code } => self
                .codes
                .iter()
                .any(|(of, other)| of == scheme && other == code),
            Value::Entity(_) => false,
            Value::Resource(resource) => {
                (resource.label.is_some() || !resource.statements.is_empty())
                    && resource
                        .label
                        .as_deref()
                        .is_none_or(|label| self.says(label))
                    && resource
                        .statements
                        .iter()
                        .all(|statement| self.has(&statement.value))
            }
        }
    }

    /// Whether `text` stands in a subfield, as whole words. A very short text, such as a
    /// volume number, must be all that the subfield says.
    fn says(&self, text: &str) -> bool {
        let text = trimmed(text);
        if text.is_empty() {
            return true;
        }
        let short = text.chars().count() <= SHORT;
        self.texts.iter().any(|sent| {
            if short {
                return trimmed(sent) == text;
            }
            sent.match_indices(text).any(|(at, _)| {
                let before = sent.get(..at).and_then(|part| part.chars().next_back());
                let after = sent
                    .get(at.saturating_add(text.len())..)
                    .and_then(|part| part.chars().next());
                ![before, after]
                    .into_iter()
                    .flatten()
                    .any(char::is_alphanumeric)
            })
        })
    }

    /// Whether the role of `wanted` went, by the contributor that came back or by its term.
    fn role(&self, wanted: &NewContribution, back: &[NewContribution]) -> bool {
        let Some(role) = wanted.role.as_deref().or(wanted.role_term.as_deref()) else {
            return true;
        };
        let came_back = back
            .iter()
            .filter(|other| trimmed(&other.heading) == trimmed(&wanted.heading))
            .any(|other| {
                [&other.role, &other.role_term]
                    .into_iter()
                    .flatten()
                    .any(|said| said == role)
            });
        came_back || self.says(role)
    }
}

/// The class MARC21 gives by saying nothing else: `008/23` blank and no `007`.
const PRINT: &str = "Print";

/// The longest text that must be all that a subfield says.
const SHORT: usize = 3;

/// `text` without the spaces and the punctuation that MARC puts at its end.
fn trimmed(text: &str) -> &str {
    text.trim_matches(|c: char| c.is_whitespace() || matches!(c, '.' | ',' | ':' | ';' | '/' | '='))
}

fn codes_of(statement: &Statement, codes: &mut Vec<(String, String)>) {
    match &statement.value {
        Value::Concept { scheme, code } => codes.push((scheme.clone(), code.clone())),
        Value::Resource(resource) => resource
            .statements
            .iter()
            .for_each(|inner| codes_of(inner, codes)),
        Value::Literal { .. } | Value::Iri(_) | Value::Entity(_) => {}
    }
}
