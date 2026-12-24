// SPDX-License-Identifier: GPL-3.0-or-later
//! What a label prints, read from the catalog (docs/specs/catalog/labels.md, items 34 and
//! 60): the store gathers each Item's columns and its Instance's description, and
//! [`label_values`] turns them into the value of every part, the same way for every print.
//!
//! The parts come from the model, never from MARC tags: the title and subtitle from the
//! Instance's title as written (`main : rest`, the way MARC export splits it again), the
//! series and its numbering from the series statement (`name ; number`), the main
//! contributor and its dates from the Work's main entry and the parts of its heading.

#[cfg(test)]
mod tests;

use elzevir_domain::catalog::{InstanceId, ItemId, NamePartKind};
use elzevir_domain::label_design::{LabelValues, Part};
use elzevir_domain::statement::{Description, Value};

use crate::catalog::NamePart;

/// What the store reads for one Item of a print.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelSource {
    /// The Item.
    pub item: ItemId,
    /// The name of its home branch.
    pub branch: Option<String>,
    /// Its call number.
    pub call_number: Option<String>,
    /// Its copy number.
    pub copy_number: Option<String>,
    /// Its accession number.
    pub accession_number: Option<String>,
    /// Its barcode.
    pub barcode: Option<String>,
    /// The name of its type (its circulation policy).
    pub item_type: Option<String>,
    /// The name of its shelving place.
    pub location: Option<String>,
    /// The name of its collection.
    pub collection: Option<String>,
    /// The Instance's title as written, `main : rest`.
    pub title: String,
    /// The Instance's series statement, `name ; number`.
    pub series: Option<String>,
    /// Place of publication.
    pub place: Option<String>,
    /// Publisher.
    pub publisher: Option<String>,
    /// Date of publication.
    pub date: Option<String>,
    /// Extent.
    pub extent: Option<String>,
    /// The Instance's first ISBN.
    pub isbn: Option<String>,
    /// The Instance's first ISSN.
    pub issn: Option<String>,
    /// The heading of the Work's main entry and where each part after the name starts.
    pub contributor: Option<(String, Vec<NamePart>)>,
    /// The heading of the Work's first subject, its subdivisions after ` -- `.
    pub subject: Option<String>,
    /// The Instance's statements, for its other physical details and dimensions.
    pub instance: Description,
}

/// The value of every part of item 34 for one Item; a part with no text has no value.
#[must_use]
pub fn label_values(source: &LabelSource) -> LabelValues {
    let (title, subtitle) = match source.title.split_once(" : ") {
        Some((main, rest)) => (Some(main), Some(rest)),
        None => (Some(source.title.as_str()), None),
    };
    let (series, numbering) = match source.series.as_deref().map(|s| s.rsplit_once(" ; ")) {
        Some(Some((name, number))) => (Some(name), Some(number)),
        Some(None) => (source.series.as_deref(), None),
        None => (None, None),
    };
    let (name, dates) = match &source.contributor {
        Some((heading, parts)) => (Some(name_of(heading, parts)), dates_of(heading, parts)),
        None => (None, None),
    };
    let subject = source
        .subject
        .as_deref()
        .map(|heading| heading.split_once(" -- ").map_or(heading, |(main, _)| main));
    let details = notes_of(&source.instance, "physical details");
    let dimensions = literals_of(&source.instance, "dimensions");
    let values = [
        (Part::Branch, source.branch.as_deref()),
        (Part::Title, title),
        (Part::Subtitle, subtitle),
        (Part::MainContributor, name.as_deref()),
        (Part::ContributorDates, dates.as_deref()),
        (Part::CallNumber, source.call_number.as_deref()),
        (Part::SeriesTitle, series),
        (Part::SeriesNumbering, numbering),
        (Part::PlaceOfPublication, source.place.as_deref()),
        (Part::Publisher, source.publisher.as_deref()),
        (Part::DateOfPublication, source.date.as_deref()),
        (Part::Extent, source.extent.as_deref()),
        (Part::OtherPhysicalDetails, details),
        (Part::Dimensions, dimensions),
        (Part::Isbn, source.isbn.as_deref()),
        (Part::Issn, source.issn.as_deref()),
        (Part::Subject, subject),
        (Part::ItemType, source.item_type.as_deref()),
        (Part::Location, source.location.as_deref()),
        (Part::Collection, source.collection.as_deref()),
        (Part::CopyNumber, source.copy_number.as_deref()),
        (Part::AccessionNumber, source.accession_number.as_deref()),
        (Part::Barcode, source.barcode.as_deref()),
    ];
    LabelValues(
        values
            .into_iter()
            .filter_map(|(part, text)| {
                let text = text?.trim();
                (!text.is_empty()).then(|| (part, text.to_owned()))
            })
            .collect(),
    )
}

/// The name in `heading`: the text before its first part (Koha's `100 $a`, as written).
fn name_of(heading: &str, parts: &[NamePart]) -> String {
    let end = parts.iter().map(|part| part.start).min();
    match end {
        Some(end) => heading.chars().take(end).collect(),
        None => heading.to_owned(),
    }
}

/// The dates in `heading`: the text of its first part of kind date, up to the next part.
fn dates_of(heading: &str, parts: &[NamePart]) -> Option<String> {
    let start = parts
        .iter()
        .find(|part| part.kind == NamePartKind::Date)?
        .start;
    let end = parts
        .iter()
        .map(|part| part.start)
        .filter(|other| *other > start)
        .min();
    let text: String = heading
        .chars()
        .skip(start)
        .take(end.map_or(usize::MAX, |end| end - start))
        .collect();
    Some(text)
}

/// The text of the first note of `instance` whose type is `kind`.
fn notes_of<'a>(instance: &'a Description, kind: &str) -> Option<&'a str> {
    instance.statements.iter().find_map(|statement| {
        let Value::Resource(note) = &statement.value else {
            return None;
        };
        let typed = note.statements.iter().any(|inner| {
            inner.property == "noteType"
                && matches!(&inner.value, Value::Literal { text, .. } if text == kind)
        });
        (statement.property == "note" && typed)
            .then_some(note.label.as_deref())
            .flatten()
    })
}

/// The first literal of `instance` under `property`.
fn literals_of<'a>(instance: &'a Description, property: &str) -> Option<&'a str> {
    instance
        .statements
        .iter()
        .find_map(|statement| match &statement.value {
            Value::Literal { text, .. } if statement.property == property => Some(text.as_str()),
            _ => None,
        })
}

/// Why the catalog could not be read for a print.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the catalog could not be read for labels: {0}")]
pub struct LabelReadError(pub String);

/// Reads what labels print (item 60).
pub trait LabelReader: Send + Sync {
    /// The sources of `items`, in their order, one per Item that still exists; an Item
    /// named twice comes twice.
    ///
    /// # Errors
    ///
    /// [`LabelReadError`] when storage fails.
    fn label_sources(&self, items: &[ItemId]) -> Result<Vec<LabelSource>, LabelReadError>;

    /// What a label of an Item of `instance` that is not saved yet can print: the parts of
    /// the Instance and of its Work. `None` when the Instance does not exist.
    ///
    /// # Errors
    ///
    /// [`LabelReadError`] when storage fails.
    fn instance_label(&self, instance: InstanceId) -> Result<Option<LabelValues>, LabelReadError>;
}
