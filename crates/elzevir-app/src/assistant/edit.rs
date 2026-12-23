// SPDX-License-Identifier: GPL-3.0-or-later
//! `prepare_edit` and `prepare_subjects`: what an edit of one record would change
//! (docs/specs/interface/assistant.md, sections 5.11 and 5.12). They write nothing: what
//! they leave is a proposal, and [`EditShown::edit`] gives the command only while the
//! record is as the card showed it.

use elzevir_domain::catalog::{InstanceId, SubjectId, WorkId};
use serde::Deserialize;
use serde_json::{Value, json};

use super::search::cut;
use super::subjects::names;
use super::tools::{Outcome, Refused, Stopped, Toolbox};
use super::{References, Shown};
use crate::authorities::{AuthorityReader, SubjectView};
use crate::authority_unlink::LinkedAuthority;
use crate::catalog::{
    CatalogReadError, CatalogReader, InstanceChange, InstanceUpdate, NewRecord, NewSubject,
    WorkChange, WorkUpdate,
};
use crate::editing::{Edit, FieldError, validate_instance_changes, validate_work_changes};
use crate::export::{RecordSource, stored_record};
use crate::listing::{CatalogListing, FamilyHead};
use crate::suggestions::AuthoritySuggestions;

pub(super) const EDIT: &str = "Prepares the change of some fields of one record, with the values \
the person asked for. It changes nothing: Elzevir shows the person a card with each value before \
and after, and only the button of that card changes the record. Never choose a value yourself.";

pub(super) const SUBJECTS: &str = "Prepares more subjects for one record, each one a reference \
that find_subjects gave. It changes nothing: Elzevir shows the person a card, and only the button \
of that card adds them.";

/// Most fields of one call, and most subjects.
const MAX_CHANGES: usize = 5;
/// Longest value, in characters.
const MAX_VALUE: usize = 500;
/// Longest summary, in characters.
const MAX_SUMMARY: usize = 4_000;

/// The ports of the catalog's edits, besides the ones that read records.
#[derive(Clone, Copy)]
pub struct EditSide<'a> {
    /// The stored records, whole.
    pub records: &'a dyn RecordSource,
    /// The authorities by the words of their names.
    pub suggestions: &'a dyn AuthoritySuggestions,
    /// The authorities by id.
    pub authorities: &'a dyn AuthorityReader,
}

/// A field that holds one text.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EditField {
    /// Title as on the publication.
    Title,
    /// Edition statement.
    Edition,
    /// Place of publication.
    Place,
    /// Publisher.
    Publisher,
    /// Date of publication, as written.
    Date,
    /// Extent.
    Extent,
    /// Series statement.
    Series,
    /// Preferred title of the Work.
    WorkTitle,
    /// Summary.
    Summary,
    /// Target audience.
    Audience,
    /// Classification number.
    Classification,
}

impl EditField {
    /// Every field.
    pub const ALL: [Self; 11] = [
        Self::Title,
        Self::Edition,
        Self::Place,
        Self::Publisher,
        Self::Date,
        Self::Extent,
        Self::Series,
        Self::WorkTitle,
        Self::Summary,
        Self::Audience,
        Self::Classification,
    ];

    /// Whether it is of the Work, which every edition shows.
    #[must_use]
    pub const fn of_work(self) -> bool {
        matches!(
            self,
            Self::WorkTitle | Self::Summary | Self::Audience | Self::Classification
        )
    }

    /// Its value in a stored record.
    fn read(self, record: &NewRecord) -> Option<String> {
        let instance = &record.instance;
        let value = match self {
            Self::Title => return Some(instance.title.clone()),
            Self::WorkTitle => return Some(record.work_title.clone()),
            Self::Edition => &instance.edition,
            Self::Place => &instance.place,
            Self::Publisher => &instance.publisher,
            Self::Date => &instance.date,
            Self::Extent => &instance.extent,
            Self::Series => &instance.series,
            Self::Summary => &record.summary,
            Self::Audience => &record.audience,
            Self::Classification => &record.classification,
        };
        value.clone().filter(|value| !value.trim().is_empty())
    }

    /// The change of an Instance that gives it `value`.
    fn of_instance(self, value: Option<String>) -> Option<InstanceChange> {
        Some(match self {
            Self::Title => InstanceChange::Title(value.unwrap_or_default()),
            Self::Edition => InstanceChange::Edition(value),
            Self::Place => InstanceChange::Place(value),
            Self::Publisher => InstanceChange::Publisher(value),
            Self::Date => InstanceChange::Date(value),
            Self::Extent => InstanceChange::Extent(value),
            Self::Series => InstanceChange::Series(value),
            Self::WorkTitle | Self::Summary | Self::Audience | Self::Classification => return None,
        })
    }

    /// The change of the Work of `record` that gives it `value`.
    fn of_its_work(self, value: Option<String>, record: &NewRecord) -> Option<WorkChange> {
        Some(match self {
            Self::WorkTitle => WorkChange::Title(value.unwrap_or_default()),
            Self::Summary => WorkChange::Summary(value),
            Self::Audience => WorkChange::Audience(value),
            Self::Classification => WorkChange::Classification {
                // A number that goes away takes its scheme with it.
                scheme: value
                    .is_some()
                    .then(|| record.classification_scheme.clone())
                    .flatten(),
                number: value,
            },
            Self::Title
            | Self::Edition
            | Self::Place
            | Self::Publisher
            | Self::Date
            | Self::Extent
            | Self::Series => return None,
        })
    }
}

/// One field, as it is and as it would be.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FieldChange {
    /// The field.
    pub field: EditField,
    /// Its value now.
    pub before: Option<String>,
    /// Its value after. `None` empties it.
    pub after: Option<String>,
}

/// What an edit changes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Edited {
    /// Fields, all of the edition or all of the Work.
    Fields(Vec<FieldChange>),
    /// Subjects added to the Work.
    Subjects {
        /// The authorities, which the library already has.
        added: Vec<SubjectView>,
        /// The subjects of the Work now.
        existing: Vec<NewSubject>,
    },
}

/// An edit of one record as it would be, for the screen.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EditShown {
    /// The record.
    pub instance: InstanceId,
    /// Its Work.
    pub work: WorkId,
    /// Its title.
    pub title: String,
    /// How many editions of the Work the library has.
    pub editions: usize,
    /// What changes.
    pub edited: Edited,
}

/// A record as it is now, to prepare an edit of it or to compare with one.
struct Current {
    instance: InstanceId,
    version: i64,
    work: WorkId,
    work_version: i64,
    editions: usize,
    record: NewRecord,
}

fn current(
    catalog: &dyn CatalogReader,
    listing: &dyn CatalogListing,
    records: &dyn RecordSource,
    instance: InstanceId,
) -> Result<Option<Current>, CatalogReadError> {
    // The version first: whatever changes after it makes the command refuse.
    let Some(view) = catalog.instance(instance)? else {
        return Ok(None);
    };
    let Some(stored) = stored_record(records, instance)? else {
        return Ok(None);
    };
    let head = view
        .hub
        .map_or(FamilyHead::Work(view.work), FamilyHead::Hub);
    let family = listing.family_with(head, &[view.work])?;
    let editions = family
        .iter()
        .flat_map(|family| &family.works)
        .find(|work| work.id == view.work)
        .map_or(1, |work| work.instances.len());
    Ok(Some(Current {
        instance,
        version: view.version,
        work: view.work,
        work_version: view.work_version,
        editions,
        record: stored.record,
    }))
}

/// The heading in a Work's list that names this authority.
fn listed(subject: &SubjectView) -> NewSubject {
    NewSubject {
        kind: subject.kind,
        heading: subject.heading.clone(),
        thesaurus: subject.thesaurus.clone(),
        uncontrolled: false,
        subdivisions: Vec::new(),
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority: Some(subject.id),
    }
}

impl EditShown {
    /// Whether it changes the Work, which every edition shows.
    #[must_use]
    pub fn of_work(&self) -> bool {
        match &self.edited {
            Edited::Fields(changes) => changes.iter().any(|change| change.field.of_work()),
            Edited::Subjects { .. } => true,
        }
    }

    /// How many subjects it adds.
    #[must_use]
    pub fn added(&self) -> usize {
        match &self.edited {
            Edited::Fields(_) => 0,
            Edited::Subjects { added, .. } => added.len(),
        }
    }

    /// Whether the two change the same thing of the same record, so that the last one
    /// stands for both.
    #[must_use]
    pub fn replaces(&self, other: &Self) -> bool {
        let subjects = |one: &Self| matches!(one.edited, Edited::Subjects { .. });
        self.work == other.work
            && subjects(self) == subjects(other)
            && self.of_work() == other.of_work()
            && (self.of_work() || self.instance == other.instance)
    }

    /// The edit to apply, or `None` when the record is no longer as this shows it.
    ///
    /// # Errors
    /// When the catalog cannot be read.
    pub fn edit(
        &self,
        catalog: &dyn CatalogReader,
        listing: &dyn CatalogListing,
        side: EditSide<'_>,
    ) -> Result<Option<Edit>, CatalogReadError> {
        let Some(now) = current(catalog, listing, side.records, self.instance)? else {
            return Ok(None);
        };
        let reach = self.of_work() && now.editions != self.editions;
        if now.work != self.work || reach {
            return Ok(None);
        }
        match &self.edited {
            Edited::Fields(changes) => {
                let same = |one: &FieldChange| one.field.read(&now.record) == one.before;
                Ok(changes.iter().all(same).then(|| now.fields(changes)))
            }
            Edited::Subjects { added, existing } => {
                if now.record.subjects != *existing {
                    return Ok(None);
                }
                for one in added {
                    let stored = side.authorities.subject(one.id)?;
                    let same = |stored: &SubjectView| listed(stored) == listed(one);
                    if !stored.as_ref().is_some_and(same) {
                        return Ok(None);
                    }
                }
                Ok(Some(now.subjects(added)))
            }
        }
    }

    /// What the model reads.
    fn told(&self, reference: &str) -> Value {
        let short = |value: &Option<String>| value.as_deref().map(|value| cut(value, 300));
        let (key, changes) = match &self.edited {
            Edited::Fields(changes) => {
                let changes: Vec<Value> = changes
                    .iter()
                    .map(|one| {
                        json!({
                            "field": one.field,
                            "now": short(&one.before),
                            "after": short(&one.after),
                        })
                    })
                    .collect();
                ("fields", json!(changes))
            }
            Edited::Subjects { added, .. } => {
                let headings: Vec<Value> = added
                    .iter()
                    .map(|one| json!({ "heading": cut(&one.heading, 200), "names": names(one.kind) }))
                    .collect();
                ("subjects_to_add", json!(headings))
            }
        };
        let subjects = match &self.edited {
            Edited::Fields(_) => None,
            Edited::Subjects { existing, .. } => Some(existing.len()),
        };
        json!({
            "record": reference,
            key: changes,
            "subjects_now": subjects,
            "editions_that_show_it": if self.of_work() { self.editions } else { 1 },
            "changed_so_far": 0,
        })
    }
}

impl Current {
    fn fields(&self, changes: &[FieldChange]) -> Edit {
        let after = |one: &FieldChange| (one.field, one.after.clone());
        if changes.iter().any(|one| one.field.of_work()) {
            Edit::Work(WorkUpdate {
                work: self.work,
                row_version: self.work_version,
                changes: changes
                    .iter()
                    .map(after)
                    .filter_map(|(field, value)| field.of_its_work(value, &self.record))
                    .collect(),
            })
        } else {
            Edit::Instance(InstanceUpdate {
                instance: self.instance,
                row_version: self.version,
                changes: changes
                    .iter()
                    .map(after)
                    .filter_map(|(field, value)| field.of_instance(value))
                    .collect(),
            })
        }
    }

    fn subjects(&self, added: &[SubjectView]) -> Edit {
        let mut subjects = self.record.subjects.clone();
        subjects.extend(added.iter().map(listed));
        Edit::Work(WorkUpdate {
            work: self.work,
            row_version: self.work_version,
            changes: vec![WorkChange::Subjects(subjects)],
        })
    }

    fn shown(&self, edited: Edited) -> EditShown {
        EditShown {
            instance: self.instance,
            work: self.work,
            title: self.record.instance.title.clone(),
            editions: self.editions,
            edited,
        }
    }
}

/// The subjects of the Work of a record, for the screen that adds more.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkSubjects {
    /// Title of the edition.
    pub title: String,
    /// How many editions of the Work the library has.
    pub editions: usize,
    /// The subjects now, in their order.
    pub subjects: Vec<NewSubject>,
}

/// The subjects of the Work of `instance`, or `None` without the record.
///
/// # Errors
/// When the catalog cannot be read.
pub fn work_subjects(
    catalog: &dyn CatalogReader,
    listing: &dyn CatalogListing,
    records: &dyn RecordSource,
    instance: InstanceId,
) -> Result<Option<WorkSubjects>, CatalogReadError> {
    let now = current(catalog, listing, records, instance)?;
    Ok(now.map(|now| WorkSubjects {
        title: now.record.instance.title,
        editions: now.editions,
        subjects: now.record.subjects,
    }))
}

/// What adding subjects to a record comes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MoreSubjects {
    /// The record is no longer in the catalog.
    NoRecord,
    /// One of the subjects is no longer in the library.
    NoSubject,
    /// The Work already has them all.
    Nothing,
    /// The edit that adds the ones it lacks.
    Edit(Box<EditShown>),
}

/// The edit that adds `chosen`, subjects of the library, to the Work of `instance`.
///
/// # Errors
/// When the catalog cannot be read.
pub fn more_subjects(
    catalog: &dyn CatalogReader,
    listing: &dyn CatalogListing,
    side: EditSide<'_>,
    instance: InstanceId,
    chosen: &[SubjectId],
) -> Result<MoreSubjects, CatalogReadError> {
    let Some(now) = current(catalog, listing, side.records, instance)? else {
        return Ok(MoreSubjects::NoRecord);
    };
    let mut added: Vec<SubjectView> = Vec::new();
    for &id in chosen {
        if added.iter().any(|one| one.id == id) {
            continue;
        }
        let Some(subject) = side.authorities.subject(id)? else {
            return Ok(MoreSubjects::NoSubject);
        };
        let has = now.record.subjects.iter().any(|one| {
            (one.kind, &one.heading, &one.thesaurus)
                == (subject.kind, &subject.heading, &subject.thesaurus)
        });
        if !has {
            added.push(subject);
        }
    }
    if added.is_empty() {
        return Ok(MoreSubjects::Nothing);
    }
    let existing = now.record.subjects.clone();
    let shown = now.shown(Edited::Subjects { added, existing });
    Ok(MoreSubjects::Edit(Box::new(shown)))
}

/// The form's own validation of an edit.
fn validated(edit: Edit) -> Result<(), Vec<FieldError>> {
    match edit {
        Edit::Work(mut update) => validate_work_changes(&mut update.changes),
        Edit::Instance(mut update) => validate_instance_changes(&mut update.changes),
        _ => Ok(()),
    }
}

pub(super) fn edit_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["record", "changes"],
        "properties": {
            "record": { "type": "string", "description": "A reference from this conversation, such as r1." },
            "changes": {
                "type": "array",
                "minItems": 1,
                "maxItems": MAX_CHANGES,
                "description": "title, edition, place, publisher, date, extent and series are of this edition. work_title, summary, audience and classification are of the work, and every edition shows them. Use two calls when the person asks for both.",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["field", "value"],
                    "properties": {
                        "field": { "type": "string", "enum": EditField::ALL },
                        "value": { "type": "string", "description": "The whole new value, as the person gave it. Empty to empty the field." }
                    }
                }
            }
        }
    })
}

/// What the model asked of [`edit`].
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AskedEdit {
    record: String,
    changes: Vec<AskedChange>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AskedChange {
    field: EditField,
    value: String,
}

pub(super) fn subjects_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["record", "subjects"],
        "properties": {
            "record": { "type": "string", "description": "A reference from this conversation, such as r1." },
            "subjects": {
                "type": "array",
                "minItems": 1,
                "maxItems": MAX_CHANGES,
                "items": { "type": "string", "description": "A reference that find_subjects gave, such as a1." }
            }
        }
    })
}

/// What the model asked of [`subjects`].
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AskedSubjects {
    record: String,
    subjects: Vec<String>,
}

fn unavailable(_: CatalogReadError) -> Stopped {
    Stopped::Unavailable
}

fn few(count: usize) -> Result<(), Refused> {
    if (1..=MAX_CHANGES).contains(&count) {
        Ok(())
    } else {
        Err(Refused::because("one call takes from 1 to 5 changes"))
    }
}

/// The record of a reference, as it is now.
fn read(tools: &Toolbox<'_>, references: &References, named: &str) -> Result<Current, Stopped> {
    let instance = references
        .record(named)
        .ok_or_else(|| Refused::because("no record of this conversation has this reference"))?;
    let now = current(
        tools.catalog,
        tools.listing,
        tools.editing.records,
        instance,
    );
    let gone = || Refused::because("this record is no longer in the catalog");
    Ok(now.map_err(unavailable)?.ok_or_else(gone)?)
}

fn prepared(shown: EditShown, reference: &str) -> (Value, Option<Shown>) {
    (shown.told(reference), Some(Shown::Edit(Box::new(shown))))
}

/// The value as the field keeps it.
fn value(asked: &AskedChange) -> Result<Option<String>, Refused> {
    let summary = asked.field == EditField::Summary;
    let limit = if summary { MAX_SUMMARY } else { MAX_VALUE };
    if asked.value.chars().count() > limit {
        return Err(Refused(json!({
            "error": "the value is too long",
            "field": asked.field,
            "most_characters": limit,
        })));
    }
    let value = if summary {
        asked.value.trim().to_owned()
    } else {
        asked.value.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    Ok((!value.is_empty()).then_some(value))
}

pub(super) fn edit(tools: &Toolbox<'_>, references: &References, asked: &AskedEdit) -> Outcome {
    few(asked.changes.len())?;
    let of_work = asked
        .changes
        .iter()
        .filter(|one| one.field.of_work())
        .count();
    if of_work != 0 && of_work != asked.changes.len() {
        return Err(Refused::because(
            "fields of the edition and fields of the work go in two calls",
        )
        .into());
    }
    let reference = asked.record.trim();
    let now = read(tools, references, reference)?;
    let mut changes: Vec<FieldChange> = Vec::new();
    for one in &asked.changes {
        if changes.iter().any(|other| other.field == one.field) {
            return Err(Refused::because("a field goes once in a call").into());
        }
        changes.push(FieldChange {
            field: one.field,
            before: one.field.read(&now.record),
            after: value(one)?,
        });
    }
    changes.retain(|one| one.before != one.after);
    if changes.is_empty() {
        return Err(Refused::because("the record already has these values").into());
    }
    if let Err(errors) = validated(now.fields(&changes)) {
        let fields: Vec<&str> = errors.iter().map(|error| error.field).collect();
        let why: Vec<&str> = errors.iter().map(|error| error.message_key).collect();
        return Err(Refused(json!({
            "error": "the form of the record refuses these values",
            "fields": fields,
            "why": why,
        }))
        .into());
    }
    Ok(prepared(now.shown(Edited::Fields(changes)), reference))
}

pub(super) fn subjects(
    tools: &Toolbox<'_>,
    references: &References,
    asked: &AskedSubjects,
) -> Outcome {
    few(asked.subjects.len())?;
    let reference = asked.record.trim();
    let mut chosen: Vec<SubjectId> = Vec::new();
    for one in &asked.subjects {
        let Some(LinkedAuthority::Subject(id)) = references.authority(one.trim()) else {
            return Err(Refused::because(
                "no subject of this conversation has this reference: find_subjects gives them",
            )
            .into());
        };
        if !chosen.contains(&id) {
            chosen.push(id);
        }
    }
    let instance = references
        .record(reference)
        .ok_or_else(|| Refused::because("no record of this conversation has this reference"))?;
    let more = more_subjects(
        tools.catalog,
        tools.listing,
        tools.editing,
        instance,
        &chosen,
    );
    let why = match more.map_err(unavailable)? {
        MoreSubjects::Edit(shown) => return Ok(prepared(*shown, reference)),
        MoreSubjects::NoRecord => "this record is no longer in the catalog",
        MoreSubjects::NoSubject => "one of these subjects is no longer in the library",
        MoreSubjects::Nothing => "the work already has these subjects",
    };
    Err(Refused::because(why).into())
}
