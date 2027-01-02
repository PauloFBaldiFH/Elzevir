// SPDX-License-Identifier: GPL-3.0-or-later
//! Editing Works and Instances from the staff screen (docs/specs/catalog/editing.md,
//! items 16 to 24, and docs/specs/catalog/record-creation.md): content validation before the command, and the port the store
//! implements.

use elzevir_domain::catalog::{IdentifierKind, SubjectKind, isbn10, isbn13};
use elzevir_domain::statement::{Description, EntityKind, check_description};

use crate::batch::ItemsChange;
use crate::catalog::{
    AgentUpdate, AuthorityLink, CatalogCommand, CatalogOutput, CatalogRefusal, ClassChoice,
    InstanceChange, InstanceUpdate, NewIdentifier, NewInstanceOfWork, NewRecord, NewSubject,
    PropertyEdit, SubjectUpdate, WorkAuthority, WorkChange, WorkUpdate,
};
use crate::items::ItemsUpdate;
use crate::registries::RegistryChange;
use crate::staff::StaffId;
use crate::typed_names::typed_name_parts;

/// One edit from the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    /// Parts of a Work.
    Work(WorkUpdate),
    /// Parts of an Instance.
    Instance(InstanceUpdate),
    /// One verified transcription from the staff identifier review.
    ConfirmIdentifier(Box<crate::batch::identifiers::Correction>),
    /// A single decision covering verified transcriptions on distinct Instances.
    ConfirmIdentifiers(Vec<crate::batch::identifiers::Correction>),
    /// A new family: a Work and its first Instance (docs/specs/catalog/record-creation.md).
    NewRecord(Box<NewRecord>),
    /// A new family contained in other records (docs/specs/catalog/parts-and-host.md,
    /// item 23).
    NewPart(Box<crate::host_editing::NewPart>),
    /// A new Instance of a stored Work (docs/specs/catalog/record-creation.md).
    NewInstance(Box<NewInstanceOfWork>),
    /// A new Work with no Instance (docs/specs/catalog/copy-cataloging.md, item 27e).
    NewWork(Box<NewRecord>),
    /// A new Work and its first Instance as another expression of a stored Work, in its
    /// Hub (docs/specs/catalog/record-creation.md, items 23 to 28).
    NewExpression(Box<crate::expression::NewWorkBeside>),
    /// A new Work and its first Instance related to a stored Work, outside any Hub
    /// (docs/specs/catalog/record-creation.md, items 23 to 28).
    NewRelatedWork(Box<crate::expression::NewWorkBeside>),
    /// A batch of an Instance's Items (docs/specs/catalog/items.md).
    Items(Box<ItemsUpdate>),
    /// An Item moved to another Instance (docs/specs/catalog/moving.md).
    MoveItem(crate::item_move::ItemMove),
    /// Moves an Instance to another Work (docs/specs/catalog/moving.md, §4).
    MoveInstance(crate::instance_move::InstanceMove),
    /// Moves a Work to another Hub or out of its own (docs/specs/catalog/moving.md, §5b).
    MoveWork(crate::work_move::WorkMove),
    /// Every Item of the selected families' Instances (docs/specs/catalog/batch.md,
    /// part b).
    BatchItems(Box<ItemsChange>),
    /// The Items of a list of barcodes (docs/specs/catalog/item-batches.md, part a1).
    ItemList(Box<crate::item_list::ItemListChange>),
    /// Items taken to another place for some days
    /// (docs/specs/catalog/temporary-places.md).
    TemporaryPlace(Box<crate::temporary_places::TemporaryPlaceCommand>),
    /// The deletion of the Items of a list (docs/specs/catalog/item-batches.md, part b1).
    DeleteItems(crate::item_deletion::ItemDeletion),
    /// Deletes a block with everything under it (docs/specs/catalog/record-bin.md, item 23).
    DeleteBlock(crate::block_deletion::BlockDeletion),
    /// Brings a block back from the bin (docs/specs/catalog/record-bin.md, item 11).
    Restore(crate::record_bin::Restore),
    /// Brings everything of a deletion back (docs/specs/catalog/record-bin.md, item 36).
    RestoreDeletion(crate::record_bin::RestoreDeletion),
    /// Says a title received is cataloged (docs/specs/catalog/quality-rules.md, item 26).
    FinishCataloging(elzevir_domain::catalog::InstanceId),
    /// Creates a minimal record at the desk (docs/specs/circulation/desk-record.md, item 2).
    AddDeskRecord(Box<crate::desk_record::DeskRecord>),
    /// Reviews a minimal record of the desk (item 15 of the same).
    ReviewDeskRecord(crate::desk_record::DeskRecordReview),
    /// Deletes for good what a deletion has in the bin (docs/specs/catalog/record-bin.md,
    /// item 42).
    PurgeDeletion(crate::record_bin::PurgeDeletion),
    /// Writes back what a save changed (docs/specs/catalog/undo.md, item 7).
    UndoSave(crate::undo::UndoSave),
    /// Undoes a merge of records.
    UndoMerge(crate::record_merge::UndoMerge),
    /// Tells Instances with a number in common apart, or takes that back
    /// (docs/specs/catalog/record-merge.md, items 46 and 47).
    TellApart(crate::record_duplicates::TellApart),
    /// Merges an Instance into another (docs/specs/catalog/record-merge.md, item 1).
    MergeInstances(crate::record_merge::InstanceMerge),
    /// Merges a Work into another (docs/specs/catalog/record-merge.md, item 20).
    MergeWorks(crate::record_merge::WorkMerge),
    /// Merges a Hub into another (docs/specs/catalog/record-merge.md, item 23).
    MergeHubs(crate::record_merge::HubMerge),
    /// A batch that changes one property in many records
    /// (docs/specs/catalog/record-batches.md).
    Batch(Box<crate::record_batches::RecordBatchCommand>),
    /// A batch of reviewed call numbers (docs/specs/catalog/call-number.md, section 43).
    CallNumbers(Box<crate::call_batches::CallBatchCommand>),
    /// Call numbers the library keeps as they are, or no longer
    /// (docs/specs/catalog/call-number.md, section 44).
    KeepNumbers(crate::kept_numbers::KeepNumbers),
    /// What a person says of the spine labels to replace
    /// (docs/specs/catalog/call-number.md, section 46).
    TellLabels(crate::spine_labels::TellLabels),
    /// A saved list of families (docs/specs/catalog/batch.md, part c).
    SavedList(crate::worklist::SavedListChange),
    /// A saved search (docs/specs/catalog/advanced-search.md, item 56).
    SavedSearch(crate::saved_searches::SavedSearchChange),
    /// A template of a change of many records (docs/specs/catalog/record-batches.md, items 42
    /// to 46).
    Template(Box<crate::record_batches::TemplateEdit>),
    /// A change to the registries (docs/specs/catalog/complete-bibframe.md, item 23d).
    Registry(RegistryChange),
    /// The statements of some properties of a Hub or an Item (bibframe-completo.md,
    /// items 24 to 26).
    Statements(Box<PropertyEdit>),
    /// An agent, and so every record that names it (docs/specs/catalog/authorities.md).
    Agent(Box<AgentUpdate>),
    /// An authority linked to a Work (docs/specs/catalog/authorities.md).
    Link(Box<WorkAuthority>),
    /// An authority unlinked from Works (docs/specs/catalog/authorities.md, items 17 to
    /// 27).
    Unlink(Box<crate::authority_unlink::AuthorityUnlink>),
    /// A name corrected in one Work only (docs/specs/catalog/authorities.md, items 49 to
    /// 54).
    NameInWork(Box<crate::authority_in_work::NameInWork>),
    /// Two authorities merged into one (docs/specs/catalog/authority-merge.md, items 1
    /// to 16).
    Merge(Box<crate::authority_merge::AuthorityMerge>),
    /// Authorities marked as not the same (docs/specs/catalog/authority-merge.md, item
    /// 18).
    Distinct(Box<crate::authority_duplicates::DistinctAuthorities>),
    /// Unused authorities deleted (docs/specs/catalog/authority-merge.md, item 25).
    DeleteUnused(Box<crate::authority_unused::AuthorityDeletion>),
    /// An authority made (docs/specs/catalog/authorities.md, item 105).
    MakeAuthority(Box<crate::authority_page::NewAuthority>),
    /// What the library writes of an authority (the same, item 106).
    DescribeAuthority(Box<crate::authority_page::AuthorityDescription>),
    /// Writes or removes a relation between two authorities.
    RelateAuthorities(Box<crate::authority_own_relations::AuthorityRelating>),
    /// Headings linked to authority records (docs/specs/catalog/authority-merge.md, item
    /// 32).
    LinkToRecords(Box<crate::authority_linking::RecordLinking>),
    /// Undoes the merge of two authorities (docs/specs/catalog/authority-merge.md, item 57).
    UndoAuthorityMerge(crate::authority_unmerge::UndoAuthorityMerge),
    /// The undoing of an import (docs/specs/catalog/undoing-an-import.md, item 24).
    Import(crate::import::register::ImportCommand),
    /// A Hub turned into a series (docs/specs/catalog/series.md).
    HubToSeries(Box<crate::hub_series::HubToSeries>),
    /// A subject, and so every record that names it (docs/specs/catalog/authorities.md).
    Subject(Box<SubjectUpdate>),
    /// A reading of the shelf (docs/specs/catalog/inventory.md).
    Inventory(Box<crate::inventory::InventoryScan>),
}

impl From<Edit> for CatalogCommand {
    /// The command an edit is.
    fn from(edit: Edit) -> Self {
        match edit {
            Edit::Work(update) => Self::UpdateWork(Box::new(update)),
            Edit::ConfirmIdentifiers(changes) => Self::ConfirmIdentifiers(changes),
            Edit::ConfirmIdentifier(change) => Self::ConfirmIdentifier(change),
            Edit::Instance(update) => Self::UpdateInstance(Box::new(update)),
            Edit::NewRecord(record) => Self::AddRecord(record),
            Edit::NewPart(part) => Self::AddPart(part),
            Edit::NewInstance(new) => Self::AddInstance(new),
            Edit::NewWork(record) => Self::AddWork(record),
            Edit::NewExpression(new) => Self::AddExpression(new),
            Edit::NewRelatedWork(new) => Self::AddRelatedWork(new),
            Edit::Items(update) => Self::SaveItems(update),
            Edit::MoveItem(movement) => Self::MoveItem(movement),
            Edit::MoveInstance(movement) => Self::MoveInstance(movement),
            Edit::MoveWork(movement) => Self::MoveWork(movement),
            Edit::BatchItems(change) => Self::ChangeItems(change),
            Edit::ItemList(change) => Self::ChangeItemList(change),
            Edit::TemporaryPlace(command) => Self::TemporaryPlace(command),
            Edit::DeleteItems(deletion) => Self::DeleteItems(deletion),
            Edit::DeleteBlock(deletion) => Self::DeleteBlock(deletion),
            Edit::Restore(restore) => Self::Restore(restore),
            Edit::RestoreDeletion(restore) => Self::RestoreDeletion(restore),
            Edit::FinishCataloging(instance) => Self::FinishCataloging(instance),
            Edit::AddDeskRecord(record) => Self::AddDeskRecord(record),
            Edit::ReviewDeskRecord(review) => Self::ReviewDeskRecord(review),
            Edit::PurgeDeletion(purge) => Self::PurgeDeletion(purge),
            Edit::UndoSave(undo) => Self::UndoSave(undo),
            Edit::UndoMerge(undo) => Self::UndoMerge(undo),
            Edit::TellApart(told) => Self::TellApart(told),
            Edit::MergeInstances(merge) => Self::MergeInstances(merge),
            Edit::MergeWorks(merge) => Self::MergeWorks(merge),
            Edit::MergeHubs(merge) => Self::MergeHubs(merge),
            Edit::Batch(command) => Self::Batch(command),
            Edit::CallNumbers(command) => Self::CallNumbers(command),
            Edit::KeepNumbers(command) => Self::KeepNumbers(command),
            Edit::TellLabels(command) => Self::TellLabels(command),
            Edit::Import(command) => Self::Import(command),
            Edit::SavedList(change) => Self::ChangeSavedList(change),
            Edit::SavedSearch(change) => Self::ChangeSavedSearch(change),
            Edit::Template(edit) => Self::ChangeTemplate(edit),
            Edit::Registry(change) => Self::ChangeRegistry(change),
            Edit::Statements(edit) => Self::EditStatements(edit),
            Edit::Agent(update) => Self::UpdateAgent(update),
            Edit::Link(link) => Self::LinkAuthority(link),
            Edit::Unlink(unlink) => Self::UnlinkAuthority(unlink),
            Edit::NameInWork(change) => Self::NameInWork(change),
            Edit::Merge(merge) => Self::MergeAuthorities(merge),
            Edit::Distinct(marked) => Self::MarkDistinct(marked),
            Edit::DeleteUnused(deletion) => Self::DeleteAuthorities(deletion),
            Edit::MakeAuthority(new) => Self::MakeAuthority(new),
            Edit::DescribeAuthority(description) => Self::DescribeAuthority(description),
            Edit::RelateAuthorities(relating) => Self::RelateAuthorities(relating),
            Edit::LinkToRecords(linking) => Self::LinkToRecords(linking),
            Edit::UndoAuthorityMerge(undo) => Self::UndoAuthorityMerge(undo),
            Edit::HubToSeries(change) => Self::HubToSeries(change),
            Edit::Subject(update) => Self::UpdateSubject(update),
            Edit::Inventory(scan) => Self::Inventory(scan),
        }
    }
}

/// Why an edit was not stored.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EditFailed {
    /// The catalog refused it (stale version, unknown record).
    #[error(transparent)]
    Refused(#[from] CatalogRefusal),
    /// The writer queue is full; try again shortly.
    #[error("the catalog is busy")]
    Busy,
    /// Storage failed or the writer stopped.
    #[error("the catalog is unavailable: {0}")]
    Unavailable(String),
}

/// Port: applies an edit on behalf of a staff account. The store implements it with the
/// writer queue; the call blocks until the writer answers.
pub trait CatalogEditor {
    /// Applies `edit` as `actor`, who is recorded in the audit log.
    ///
    /// # Errors
    ///
    /// [`EditFailed`] when the edit is refused or cannot be stored.
    fn apply(&self, actor: StaffId, edit: Edit) -> Result<CatalogOutput, EditFailed>;
}

/// A field the validation refused, and the message key that says why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FieldError {
    /// The part of the record, as named in the edit (`title`, `identifiers`).
    pub field: &'static str,
    /// Fluent key of the message.
    pub message_key: &'static str,
}

/// Validates and normalizes the changes of a Work edit (item 19). Every error is
/// reported at once; nothing is stored when there is one.
///
/// # Errors
///
/// The fields that cannot be stored as written.
pub fn validate_work_changes(changes: &mut [WorkChange]) -> Result<(), Vec<FieldError>> {
    let mut errors = Vec::new();
    for change in changes.iter_mut() {
        match change {
            WorkChange::Title(title) => {
                trim(title);
                if title.is_empty() {
                    errors.push(error("title", "edit-error-title-empty"));
                }
            }
            WorkChange::Classes(classes) => {
                if !normalize_classes(EntityKind::Work, classes) {
                    errors.push(error("classes", "edit-error-class"));
                }
            }
            WorkChange::Classification { number, scheme } => {
                optional(number);
                optional(scheme);
            }
            WorkChange::Summary(text) | WorkChange::Audience(text) => optional(text),
            WorkChange::Languages(codes) => {
                for code in codes.iter_mut() {
                    trim(code);
                }
                codes.retain(|code| !code.is_empty());
                if !codes.iter().all(|code| is_language_code(code)) {
                    errors.push(error("languages", "edit-error-language-code"));
                }
            }
            WorkChange::Contributions(contributions) => {
                for contribution in contributions.iter_mut() {
                    trim(&mut contribution.heading);
                    optional(&mut contribution.role);
                    if contribution.name_parts.is_empty() {
                        contribution.name_parts =
                            typed_name_parts(contribution.kind, &contribution.heading);
                    }
                }
                contributions.retain(|contribution| !contribution.heading.is_empty());
                if !contributions
                    .iter_mut()
                    .all(|c| links_fit(&mut c.identifiers))
                {
                    errors.push(error("contributions", "edit-error-authority-link"));
                }
            }
            WorkChange::Subjects(subjects) => {
                for subject in subjects.iter_mut() {
                    trim(&mut subject.heading);
                    optional(&mut subject.thesaurus);
                    name_subject_parts(subject);
                }
                subjects.retain(|subject| !subject.heading.is_empty());
                if !subjects.iter().all(subdivisions_fit) {
                    errors.push(error("subjects", "edit-error-subdivision-kind"));
                }
                if !subjects.iter_mut().all(|s| links_fit(&mut s.identifiers)) {
                    errors.push(error("subjects", "edit-error-authority-link"));
                }
                // A term from no list names no list and has no subdivisions
                // (local-subjects.md, items 3 and 13).
                if subjects.iter().any(|s| {
                    s.uncontrolled && (s.thesaurus.is_some() || s.heading.contains(" -- "))
                }) {
                    errors.push(error("subjects", "edit-error-uncontrolled"));
                }
            }
            // The form's rows were read and checked by `statement_rows`; the store checks
            // the whole description again.
            WorkChange::TitleOrder(_)
            | WorkChange::Relations(_)
            | WorkChange::Statements { .. } => {}
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Validates and normalizes the changes of an Instance edit (item 19).
///
/// # Errors
///
/// The fields that cannot be stored as written.
pub fn validate_instance_changes(changes: &mut [InstanceChange]) -> Result<(), Vec<FieldError>> {
    let mut errors = Vec::new();
    for change in changes.iter_mut() {
        match change {
            InstanceChange::Title(title) => {
                trim(title);
                if title.is_empty() {
                    errors.push(error("title", "edit-error-title-empty"));
                }
            }
            InstanceChange::Classes(classes) => {
                if !normalize_classes(EntityKind::Instance, classes) {
                    errors.push(error("classes", "edit-error-class"));
                }
            }
            InstanceChange::Edition(text)
            | InstanceChange::Place(text)
            | InstanceChange::Publisher(text)
            | InstanceChange::Date(text)
            | InstanceChange::Extent(text)
            | InstanceChange::Series(text) => optional(text),
            InstanceChange::Identifiers(identifiers) => {
                for identifier in identifiers.iter_mut() {
                    trim(&mut identifier.value);
                    optional(&mut identifier.qualifier);
                }
                identifiers.retain(|identifier| !identifier.value.is_empty());
                for identifier in identifiers.iter_mut() {
                    if let Err(message_key) = normalize_identifier(identifier) {
                        errors.push(error("identifiers", message_key));
                    }
                }
            }
            InstanceChange::Notes(notes) => {
                for note in notes.iter_mut() {
                    trim(&mut note.text);
                }
                notes.retain(|note| !note.text.is_empty());
            }
            // Read and checked by `statement_rows`; the store checks them again.
            InstanceChange::Statements { .. } | InstanceChange::OpacHidden(_) => {}
            InstanceChange::Hosts(choices) => {
                if let Err(refused) = crate::host_editing::normalize(choices) {
                    let mut keys: Vec<&'static str> =
                        refused.iter().map(|r| r.problem.message_key()).collect();
                    keys.sort_unstable();
                    keys.dedup();
                    errors.extend(keys.into_iter().map(|key| error("hosts", key)));
                }
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Trims the chosen classes and drops the empty rows and repeats; whether every one left
/// is a subclass of the entity's class, as the store will check again.
fn normalize_classes(entity: EntityKind, classes: &mut Vec<ClassChoice>) -> bool {
    for choice in classes.iter_mut() {
        trim(&mut choice.class);
    }
    let mut seen = Vec::new();
    classes.retain(|choice| {
        let keep = !choice.class.is_empty() && !seen.contains(&choice.class);
        if keep {
            seen.push(choice.class.clone());
        }
        keep
    });
    check_description(
        entity,
        &Description {
            classes: seen,
            statements: Vec::new(),
        },
    )
    .is_ok()
}

/// The parts of a subject that names a person or a family, typed as text: counted in
/// its name, before the subdivisions (item 56).
fn name_subject_parts(subject: &mut NewSubject) {
    if !subject.name_parts.is_empty() {
        return;
    }
    if let Some(agent) = subject.kind.agent() {
        let name = subject
            .heading
            .split_once(" -- ")
            .map_or(subject.heading.as_str(), |(name, _)| name);
        subject.name_parts = typed_name_parts(agent, name);
    }
}

/// Whether the links a heading carries can be stored, trimmed: each one not empty and no
/// longer than an approved control number (editing.md, item 54).
fn links_fit(links: &mut [AuthorityLink]) -> bool {
    links.iter_mut().all(|link| {
        trim(&mut link.value);
        !link.value.is_empty() && link.value.chars().count() <= crate::authorities::MAX_IDENTIFIER
    })
}

/// Whether a subject's kinds of subdivisions name each of its subdivisions, with a kind a
/// subdivision can have (docs/specs/catalog/editing.md, item 47). None says nothing.
fn subdivisions_fit(subject: &NewSubject) -> bool {
    subject.subdivisions.is_empty()
        || (subject.subdivisions.len() == subject.heading.matches(" -- ").count()
            && subject.subdivisions.iter().all(|kind| {
                matches!(
                    kind,
                    SubjectKind::Topic
                        | SubjectKind::Place
                        | SubjectKind::Temporal
                        | SubjectKind::GenreForm
                )
            }))
}

const fn error(field: &'static str, message_key: &'static str) -> FieldError {
    FieldError { field, message_key }
}

fn trim(text: &mut String) {
    let trimmed = text.trim();
    if trimmed.len() != text.len() {
        *text = trimmed.to_owned();
    }
}

/// Trims an optional text; an empty one clears the field.
fn optional(text: &mut Option<String>) {
    if let Some(value) = text {
        trim(value);
        if value.is_empty() {
            *text = None;
        }
    }
}

/// Whether a content language code has the form accepted by the catalog editor.
#[must_use]
pub fn is_language_code(code: &str) -> bool {
    code.len() == 3 && code.bytes().all(|byte| byte.is_ascii_lowercase())
}

/// ISBN and ISSN are stored without separators (ISBN) or as `NNNN-NNNC` (ISSN), with a
/// right check digit; other identifiers are stored as written.
pub(crate) fn normalize_identifier(identifier: &mut NewIdentifier) -> Result<(), &'static str> {
    match identifier.kind {
        IdentifierKind::Isbn => {
            let compact = compact(&identifier.value);
            if !is_isbn(&compact) {
                return Err("edit-error-isbn");
            }
            identifier.value = compact;
        }
        IdentifierKind::Issn => {
            let compact = compact(&identifier.value);
            if !is_issn(&compact) {
                return Err("edit-error-issn");
            }
            let (left, right) = compact.split_at(4);
            identifier.value = format!("{left}-{right}");
        }
        _ => {}
    }
    Ok(())
}

/// The identifier without hyphens and spaces, with a lowercase check `x` made uppercase.
fn compact(value: &str) -> String {
    value
        .chars()
        .filter(|character| *character != '-' && !character.is_whitespace())
        .map(|character| character.to_ascii_uppercase())
        .collect()
}

/// The rule of [`isbn13`], on a value already without separators: digits only, `X` only
/// as the last character of an ISBN-10.
fn is_isbn(value: &str) -> bool {
    let last = value.len().saturating_sub(1);
    value
        .chars()
        .enumerate()
        .all(|(index, character)| character.is_ascii_digit() || (character == 'X' && index == last))
        && isbn13(value).is_some()
}

/// What the ISBN field says when the cataloguer leaves it (docs/specs/catalog/editing.md,
/// item 38).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IsbnCheck {
    /// Nothing typed: nothing to say.
    Empty,
    /// Not an ISBN: wrong length, characters or check digit.
    Invalid,
    /// An ISBN, written as the field keeps it: an ISBN-10 becomes its ISBN-13.
    Valid {
        /// The ISBN-13 the field holds.
        isbn13: String,
        /// The ISBN-10 that was typed, when one was.
        typed_isbn10: Option<String>,
        /// The ISBN-10 of a `978` ISBN-13 that was typed.
        isbn10: Option<String>,
    },
}

/// Checks the ISBN typed in a field, by the same rule the edit command uses.
#[must_use]
pub fn check_isbn(typed: &str) -> IsbnCheck {
    let compact = compact(typed);
    if compact.is_empty() {
        return IsbnCheck::Empty;
    }
    if !is_isbn(&compact) {
        return IsbnCheck::Invalid;
    }
    let Some(thirteen) = isbn13(&compact) else {
        return IsbnCheck::Invalid;
    };
    if compact.len() == 10 {
        IsbnCheck::Valid {
            isbn13: thirteen,
            typed_isbn10: Some(compact),
            isbn10: None,
        }
    } else {
        IsbnCheck::Valid {
            isbn10: isbn10(&thirteen),
            isbn13: thirteen,
            typed_isbn10: None,
        }
    }
}

/// Evidence for manual review of an Instance ISBN. A checksum cannot
/// identify which character was transcribed incorrectly.
#[derive(Debug, PartialEq, Eq)]
pub struct IsbnReview {
    /// Original symbols, without separators.
    pub entered: String,
    /// Last character implied by the other digits.
    pub expected: char,
    /// Same length and stem, for comparison with the publication only.
    pub candidate: String,
}

// Suggestions must never quote arbitrary text or control characters.
pub(crate) fn review_symbols(typed: &str) -> bool {
    typed
        .bytes()
        .all(|b| matches!(b, b'0'..=b'9' | b'X' | b'x' | b'-' | b' '))
}

/// Explain a refused field only when replacing its final symbol would
/// pass the edit command. Do not suggest ISBNs for the ISMN range.
#[must_use]
pub fn review_isbn(typed: &str) -> Option<IsbnReview> {
    if typed.len() > 64 || !review_symbols(typed) {
        return None;
    }
    let entered = compact(typed);
    let last = entered.chars().next_back()?;
    let stem = entered.strip_suffix(last)?;
    if entered.len() == 13 && (entered.starts_with("9790") || last == 'X') {
        return None;
    }
    let expected = elzevir_domain::catalog::isbn_check_digit(stem)?;
    let candidate = format!("{stem}{expected}");
    (candidate != entered && is_isbn(&candidate)).then_some(IsbnReview {
        entered,
        expected,
        candidate,
    })
}

/// Validate a compact ISSN with an uppercase check character.
pub(crate) fn is_issn(value: &str) -> bool {
    issn_check_digit(value).is_some_and(|expected| value.ends_with(expected))
}

/// Compute the check character only for a complete, well-formed number.
/// The first seven digits carry weights 8 through 2. With the last character
/// (weight 1, X counts as 10), the total must be divisible by 11.
fn issn_check_digit(value: &str) -> Option<char> {
    let (last, stem) = value.as_bytes().split_last()?;
    if stem.len() != 7 || !(last.is_ascii_digit() || *last == b'X') {
        return None;
    }
    let sum = stem
        .iter()
        .zip((2..=8).rev())
        .try_fold(0, |total, (&byte, weight)| {
            char::from(byte)
                .to_digit(10)
                .map(|digit| total + digit * weight)
        })?;
    match (11 - sum % 11) % 11 {
        10 => Some('X'),
        digit => char::from_digit(digit, 10),
    }
}

/// Read-only feedback for an Instance ISSN field.
#[derive(Debug, PartialEq, Eq)]
pub enum IssnReview {
    /// Empty or consistent with the command's check digit rule.
    Clear,
    /// All zeros pass the checksum but do not identify a serial.
    Placeholder,
    /// No safe comparison to offer.
    Invalid,
    /// A comparison based on the first seven digits, never a replacement.
    Mismatch {
        /// Symbols entered by the cataloguer, in four-character groups.
        entered: String,
        /// Last character implied by the first seven digits.
        expected: char,
        /// Number to verify against the serial.
        candidate: String,
    },
}

/// Maximum bytes for a single ISSN field review.
pub const ISSN_REVIEW_LIMIT: usize = 64;

/// Review a single value without guessing missing digits or assignment.
#[must_use]
pub fn review_issn(typed: &str) -> IssnReview {
    if typed.len() > ISSN_REVIEW_LIMIT {
        return IssnReview::Invalid;
    }
    if typed.trim().is_empty() {
        return IssnReview::Clear;
    }
    let value = compact(typed);
    if value == "00000000" {
        return IssnReview::Placeholder;
    }
    let Some(expected) = issn_check_digit(&value) else {
        return IssnReview::Invalid;
    };
    if value.ends_with(expected) {
        return IssnReview::Clear;
    }
    if value.starts_with("0000000") || !review_symbols(typed) {
        return IssnReview::Invalid;
    }
    // The checksum check established eight ASCII characters.
    let (left, right) = value.split_at(4);
    let (middle, _) = right.split_at(3);
    IssnReview::Mismatch {
        entered: format!("{left}-{right}"),
        expected,
        candidate: format!("{left}-{middle}{expected}"),
    }
}

#[cfg(test)]
mod tests {
    use elzevir_domain::catalog::NoteKind;

    use super::*;
    use crate::catalog::NewNote;

    fn identifier(kind: IdentifierKind, value: &str) -> NewIdentifier {
        NewIdentifier {
            kind,
            value: value.to_owned(),
            qualifier: Some("  ".to_owned()),
        }
    }

    fn subject(heading: &str, subdivisions: Vec<SubjectKind>) -> NewSubject {
        NewSubject {
            kind: SubjectKind::Topic,
            heading: heading.to_owned(),
            thesaurus: None,
            uncontrolled: false,
            subdivisions,
            name_parts: Vec::new(),
            identifiers: Vec::new(),
            authority: None,
        }
    }

    #[test]
    fn an_approved_control_number_is_trimmed_and_bounded() {
        use elzevir_domain::catalog::AuthorityLinkKind;

        let with_link = |value: &str| {
            let mut subject = subject("Democracia", Vec::new());
            subject.identifiers = vec![AuthorityLink {
                kind: AuthorityLinkKind::AuthorityRecord,
                value: value.to_owned(),
            }];
            vec![WorkChange::Subjects(vec![subject])]
        };
        let mut changes = with_link(" (DLC)sh 85037203 ");
        assert!(validate_work_changes(&mut changes).is_ok());
        let WorkChange::Subjects(subjects) = &changes[0] else {
            panic!("the subjects");
        };
        assert_eq!(subjects[0].identifiers[0].value, "(DLC)sh 85037203");
        let refused = Err(vec![error("subjects", "edit-error-authority-link")]);
        assert_eq!(validate_work_changes(&mut with_link("  ")), refused);
        let long = "1".repeat(crate::authorities::MAX_IDENTIFIER + 1);
        assert_eq!(validate_work_changes(&mut with_link(&long)), refused);
    }

    #[test]
    fn subdivision_kinds_name_every_subdivision_with_a_subdivision_kind() {
        let check = |subjects: Vec<NewSubject>| {
            validate_work_changes(&mut [WorkChange::Subjects(subjects)])
        };
        let typed = vec![SubjectKind::Place, SubjectKind::Temporal];
        assert!(
            check(vec![subject(
                " Contos -- Brasil -- Século XX ",
                typed.clone()
            )])
            .is_ok()
        );
        assert!(check(vec![subject("Contos -- Crítica", Vec::new())]).is_ok());
        let refused = Err(vec![error("subjects", "edit-error-subdivision-kind")]);
        // One kind for two subdivisions, or two for none.
        assert_eq!(
            check(vec![subject(
                "Contos -- Brasil -- Século XX",
                vec![SubjectKind::Place]
            )]),
            refused
        );
        assert_eq!(check(vec![subject("Contos", typed)]), refused);
        // A person is a subject, never a subdivision.
        assert_eq!(
            check(vec![subject("Contos -- Assis", vec![SubjectKind::Person])]),
            refused
        );
    }

    #[test]
    fn the_isbn_field_is_checked_and_an_isbn10_becomes_an_isbn13() {
        assert_eq!(check_isbn("  "), IsbnCheck::Empty);
        assert_eq!(check_isbn("85-60342-01-3"), IsbnCheck::Invalid);
        assert_eq!(check_isbn("9778560342013"), IsbnCheck::Invalid);
        assert_eq!(check_isbn("85603X2016"), IsbnCheck::Invalid);
        assert_eq!(
            check_isbn("85-60342-01-x"),
            IsbnCheck::Valid {
                isbn13: "9788560342013".to_owned(),
                typed_isbn10: Some("856034201X".to_owned()),
                isbn10: None,
            }
        );
        assert_eq!(
            check_isbn("978-85-60342-01-3"),
            IsbnCheck::Valid {
                isbn13: "9788560342013".to_owned(),
                typed_isbn10: None,
                isbn10: Some("856034201X".to_owned()),
            }
        );
        assert_eq!(
            check_isbn("979 10 90636 07 1"),
            IsbnCheck::Valid {
                isbn13: "9791090636071".to_owned(),
                typed_isbn10: None,
                isbn10: None,
            }
        );
    }

    #[test]
    fn isbn_review_only_explains_a_mismatch_in_a_complete_number() {
        for (input, entered, expected, candidate) in [
            ("85-60342-01-3", "8560342013", 'X', "856034201X"),
            ("853591066x", "853591066X", '2', "8535910662"),
            ("9788535910668", "9788535910668", '7', "9788535910667"),
            ("979 10 90636 07 2", "9791090636072", '1', "9791090636071"),
        ] {
            assert_eq!(check_isbn(input), IsbnCheck::Invalid);
            let review = review_isbn(input).unwrap();
            assert_eq!(review.entered, entered);
            assert_eq!(review.expected, expected);
            assert_eq!(review.candidate, candidate);
            assert!(matches!(check_isbn(candidate), IsbnCheck::Valid { .. }));
        }
        for input in [
            "",
            "85-60342-01-x",
            "9788535910667",
            "9791090636071",
            "856034201",
            "978853591066",
            "97885359106681",
            "85603X2016",
            "978853591066X",
            "9790535910668",
            "9778535910668",
            "ISBN:8560342013",
            "8560342013\n",
            "8560342013💡",
            &format!("{:>65}", "8560342013"),
        ] {
            assert_eq!(review_isbn(input), None, "{input:?}");
        }
    }

    #[test]
    fn isbn_and_issn_check_digits() {
        assert!(is_isbn("8571390584"));
        assert!(is_isbn("080442957X"));
        assert!(!is_isbn("0804429571"));
        assert!(is_isbn("9788535910667"));
        assert!(!is_isbn("9788535910668"));
        assert!(!is_isbn("857139058"));
        assert!(!is_isbn("978853591066X"));
        assert!(is_issn("03785955"));
        assert!(is_issn("2434561X"));
        assert!(!is_issn("03785956"));
    }

    #[test]
    fn issn_review_distinguishes_mismatches_from_placeholders_and_malformed_values() {
        for (typed, entered, expected, candidate) in [
            ("0378-5956", "0378-5956", '5', "0378-5955"),
            ("2434 5610", "2434-5610", 'X', "2434-561X"),
            ("2049363x", "2049-363X", '0', "2049-3630"),
        ] {
            assert_eq!(
                review_issn(typed),
                IssnReview::Mismatch {
                    entered: entered.to_owned(),
                    expected,
                    candidate: candidate.to_owned(),
                }
            );
            assert_eq!(review_issn(candidate), IssnReview::Clear);
        }
        for typed in ["", "   ", "2434-561x", "03785955"] {
            assert_eq!(review_issn(typed), IssnReview::Clear);
        }
        assert_eq!(review_issn("0000-0000"), IssnReview::Placeholder);
        assert!(is_issn("00000000"));
        assert_eq!(
            review_issn(&format!("{:>64}", "03785955")),
            IssnReview::Clear
        );
        assert_eq!(
            review_issn(&format!("{:>65}", "03785955")),
            IssnReview::Invalid
        );
        for typed in [
            "-",
            "00000001",
            "0000-000X",
            "2434561",
            "2434561XX",
            "X4345610",
            "0378595A",
            "03785956\n",
            "0378595é",
            "0378595０",
        ] {
            assert_eq!(review_issn(typed), IssnReview::Invalid, "{typed:?}");
        }
    }

    proptest::proptest! {
        #[test]
        fn edit_and_import_keep_the_original_issn_weighted_sum_rule(stem in "[0-9]{7}") {
            for last in "0123456789X".chars() {
                let value = format!("{stem}{last}");
                let total: u32 = value.chars().zip((1..=8).rev())
                    .map(|(c, weight)| c.to_digit(10).unwrap_or(10) * weight).sum();
                assert_eq!(is_issn(&value), total.is_multiple_of(11), "{value}");
            }
        }
    }

    #[test]
    fn identifiers_are_normalized_or_refused() {
        let mut changes = [InstanceChange::Identifiers(vec![
            identifier(IdentifierKind::Isbn, " 978-85-359-1066-7 "),
            identifier(IdentifierKind::Issn, "2434 561x"),
            identifier(IdentifierKind::Lccn, " 2001012345 "),
            identifier(IdentifierKind::Isbn, ""),
        ])];
        validate_instance_changes(&mut changes).unwrap();
        let [InstanceChange::Identifiers(identifiers)] = &changes else {
            panic!("the change keeps its kind")
        };
        let values: Vec<_> = identifiers.iter().map(|id| id.value.as_str()).collect();
        assert_eq!(values, ["9788535910667", "2434-561X", "2001012345"]);
        assert!(identifiers.iter().all(|id| id.qualifier.is_none()));

        let mut wrong = [InstanceChange::Identifiers(vec![
            identifier(IdentifierKind::Isbn, "9788535910668"),
            identifier(IdentifierKind::Issn, "03785956"),
        ])];
        assert_eq!(
            validate_instance_changes(&mut wrong).unwrap_err(),
            [
                error("identifiers", "edit-error-isbn"),
                error("identifiers", "edit-error-issn"),
            ]
        );
    }

    #[test]
    fn titles_cannot_be_empty_and_empty_text_clears_a_field() {
        let mut work = [
            WorkChange::Title("   ".to_owned()),
            WorkChange::Summary(Some("  ".to_owned())),
            WorkChange::Languages(vec![" por ".to_owned(), "PT".to_owned()]),
        ];
        assert_eq!(
            validate_work_changes(&mut work).unwrap_err(),
            [
                error("title", "edit-error-title-empty"),
                error("languages", "edit-error-language-code"),
            ]
        );
        assert_eq!(work[1], WorkChange::Summary(None));

        let mut instance = [
            InstanceChange::Title(" Dom Casmurro ".to_owned()),
            InstanceChange::Edition(Some(String::new())),
            InstanceChange::Notes(vec![NewNote {
                visibility: None,
                kind: NoteKind::General,
                text: " ".to_owned(),
            }]),
        ];
        validate_instance_changes(&mut instance).unwrap();
        assert_eq!(
            instance[0],
            InstanceChange::Title("Dom Casmurro".to_owned())
        );
        assert_eq!(instance[1], InstanceChange::Edition(None));
        assert_eq!(instance[2], InstanceChange::Notes(Vec::new()));
    }
}
