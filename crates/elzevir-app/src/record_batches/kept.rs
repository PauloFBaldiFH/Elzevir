// SPDX-License-Identifier: GPL-3.0-or-later
//! What a batch keeps of a block (docs/specs/catalog/record-batches.md, item 22): its image
//! in the format of the bin, with only what the batch changes in it, so that a batch of
//! 5,000 records does not keep 5,000 records twice.

use elzevir_domain::statement::Description;

use super::RecordChange;
use super::property::BatchProperty;
use crate::entity_image::{EntityImage, InstanceImage, WorkImage};

/// `image` with nothing but its number, its version, its title and what `change` is about.
#[must_use]
pub fn only(change: &RecordChange, image: EntityImage) -> EntityImage {
    let property = change.property();
    match image {
        EntityImage::Work(work) => EntityImage::Work(Box::new(only_work(property, *work))),
        EntityImage::Instance(instance) => {
            EntityImage::Instance(Box::new(only_instance(property, *instance)))
        }
        other @ (EntityImage::Hub(_) | EntityImage::Item(_)) => other,
    }
}

/// `value` when `property` is one of `names`; else nothing.
fn when<T: Default>(property: Option<BatchProperty>, names: &[&str], value: T) -> T {
    if property.is_some_and(|property| names.contains(&property.name())) {
        value
    } else {
        T::default()
    }
}

fn only_described(property: Option<BatchProperty>, description: Description) -> Description {
    let Description {
        classes,
        mut statements,
    } = description;
    statements
        .retain(|statement| property.is_some_and(|property| property.name() == statement.property));
    Description {
        classes: when(property, &["type"], classes),
        statements,
    }
}

fn only_work(property: Option<BatchProperty>, mut work: WorkImage) -> WorkImage {
    work.relations.retain(|relation| {
        property.is_some_and(|property| property.name() == relation.kind.bibframe_property())
    });
    WorkImage {
        id: work.id,
        row_version: work.row_version,
        title: work.title,
        nonsort: work.nonsort,
        hub: None,
        classification: when(property, &["classification"], work.classification),
        classification_scheme: when(property, &["classification"], work.classification_scheme),
        summary: when(property, &["summary"], work.summary),
        audience: when(property, &["intendedAudience"], work.audience),
        languages: when(property, &["language"], work.languages),
        contributions: when(property, &["contribution"], work.contributions),
        subjects: when(property, &["subject"], work.subjects),
        relations: work.relations,
        description: only_described(property, work.description),
        saved_lists: Vec::new(),
        reading_entries: Vec::new(),
    }
}

fn only_instance(property: Option<BatchProperty>, instance: InstanceImage) -> InstanceImage {
    InstanceImage {
        edition: when(property, &["editionStatement"], instance.edition),
        place: when(property, &["provisionActivity.place"], instance.place),
        publisher: when(property, &["provisionActivity.agent"], instance.publisher),
        date: when(property, &["provisionActivity.date"], instance.date),
        extent: when(property, &["extent"], instance.extent),
        series: when(property, &["seriesStatement"], instance.series),
        notes: when(property, &["note"], instance.notes),
        contributions: Vec::new(),
        places: Vec::new(),
        description: only_described(property, instance.description),
        identifiers: Vec::new(),
        match_keys: Vec::new(),
        origins: Vec::new(),
        identities: Vec::new(),
        source_rows: Vec::new(),
        source_record: None,
        original_record: None,
        covers: Vec::new(),
        cover_link: None,
        cover_lookup: None,
        cover_search: None,
        lists: Vec::new(),
        suggestions: Vec::new(),
        reading_entries: Vec::new(),
        online_titles: Vec::new(),
        ..instance
    }
}
