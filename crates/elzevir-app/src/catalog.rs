// SPDX-License-Identifier: GPL-3.0-or-later
//! Catalog commands and the read port (docs/specs/catalog/bibliographic-model.md).
//!
//! Commands name vocabulary entries by their codes (`MAIN`, `BK`, `por`); the writer
//! resolves codes to numeric identities. Branches and item types must exist already;
//! other vocabulary codes (languages, relators, locations, collections, schemes,
//! thesauri) are created on first use with the code as their label.

use elzevir_domain::acquisitions::gift::ItemSource;
use elzevir_domain::barcode_format::BarcodePrefix;
use elzevir_domain::catalog::{
    AgentId, AgentKind, AuthorityLinkKind, BranchId, CollectionId, HubId, IdentifierKind,
    InstanceId, ItemId, Money, NamePartKind, NoteKind, PolicyId, SubjectId, SubjectKind,
    SublocationId, WorkId, WorkRelationKind,
};
use elzevir_domain::course_rule::CourseRule;
use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::temporary_place::{TemporaryPlace, place_on};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::codes::{CodeTable, NamedCode, NamingCount};
use crate::items::{ItemColumn, ItemFields, ItemsUpdate, RowProblem, RowRefusal};
use crate::koha_types::TypeTranslations;
use crate::matching::Matching;
use crate::material::Material;
use crate::opac_rules::{Hiding, OpacSight};
use crate::registries::{BranchContact, RegistryChange, RegistryEntry, RegistryRefusal};
use crate::repository::DigitalCollectionId;
pub use elzevir_domain::item_note::ItemNotes;

pub use crate::item_origin::ItemOrigin;
use elzevir_domain::statement::{Description, EntityRef, Statement, StatementRefusal};
use elzevir_domain::work_network::WorkNetwork;

/// Catalog commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CatalogCommand {
    /// Creates a branch.
    CreateBranch {
        /// Display name.
        name: String,
    },
    /// Creates a circulation policy.
    CreatePolicy {
        /// Display name.
        name: String,
    },
    /// Creates a Hub that Works can join.
    CreateHub {
        /// Title shared by the Works of the Hub, such as a uniform title.
        title: String,
    },
    /// Adds one bibliographic record: a new Work and its first Instance.
    AddRecord(Box<NewRecord>),
    /// Adds a new family and its host entries in one transaction
    /// (docs/specs/catalog/parts-and-host.md, item 23).
    AddPart(Box<crate::host_editing::NewPart>),
    /// Adds an Item to an Instance.
    AddItem(Box<NewItem>),
    /// Imports one record, matching it with a stored one first
    /// (docs/specs/catalog/record-matching.md).
    ImportRecord(Box<ImportRecord>),
    /// Replaces the description of a stored record (its Instance and Work) with `record`,
    /// keeping the ids, the Items, the Hub and the relations between Works. The Items of
    /// `record` are not used (docs/specs/catalog/record-matching.md, item 16).
    ReplaceRecord {
        /// The Instance to replace.
        instance: InstanceId,
        /// The new description.
        record: Box<NewRecord>,
    },
    /// Changes parts of a Work, if it is still at `row_version`
    /// (docs/specs/catalog/editing.md).
    UpdateWork(Box<WorkUpdate>),
    /// Changes parts of an Instance, if its record is still at `row_version`
    /// (docs/specs/catalog/editing.md).
    UpdateInstance(Box<InstanceUpdate>),
    /// One verified transcription from the staff identifier review.
    ConfirmIdentifier(Box<crate::batch::identifiers::Correction>),
    /// A single decision covering verified transcriptions on distinct Instances.
    ConfirmIdentifiers(Vec<crate::batch::identifiers::Correction>),
    /// Adds an Instance, without Items, to an existing Work
    /// (docs/specs/catalog/record-creation.md).
    AddInstance(Box<NewInstanceOfWork>),
    /// Adds the Work of the record alone, with no Instance: what the record says of its
    /// Instance stays out, and the source record stays in the audit log
    /// (docs/specs/catalog/copy-cataloging.md, items 27e and 30).
    AddWork(Box<NewRecord>),
    /// Adds a Work and its first Instance as another expression of a stored Work, in that
    /// Work's Hub, creating the Hub when it has none (docs/specs/catalog/
    /// record-creation.md, items 23 to 28).
    AddExpression(Box<crate::expression::NewWorkBeside>),
    /// Adds a Work and its first Instance related to a stored Work (its relation is in the
    /// record), outside any Hub, sharing the stored Work's authorities by heading
    /// (docs/specs/catalog/record-creation.md, items 25 and 26).
    AddRelatedWork(Box<crate::expression::NewWorkBeside>),
    /// Saves an Instance's Items in one batch, all or nothing
    /// (docs/specs/catalog/items.md).
    SaveItems(Box<ItemsUpdate>),
    /// Moves an Item, with its holds, to another Instance (docs/specs/catalog/moving.md).
    MoveItem(crate::item_move::ItemMove),
    /// Moves an Instance, with its Items, to another Work, removing the emptied Work if
    /// asked (docs/specs/catalog/moving.md, §4).
    MoveInstance(crate::instance_move::InstanceMove),
    /// Moves a Work to another Hub or out of its own, removing the emptied Hub if asked
    /// (docs/specs/catalog/moving.md, §5b).
    MoveWork(crate::work_move::WorkMove),
    /// Changes every Item of some Instances, all or nothing (docs/specs/catalog/batch.md,
    /// part b).
    ChangeItems(Box<crate::batch::ItemsChange>),
    /// Changes the catalog fields of the Items of a list, each Item checked alone
    /// (docs/specs/catalog/item-batches.md, part a1).
    ChangeItemList(Box<crate::item_list::ItemListChange>),
    /// Takes Items to another place for some days, changes the days, ends them, or says that
    /// an Item is back (docs/specs/catalog/temporary-places.md).
    TemporaryPlace(Box<crate::temporary_places::TemporaryPlaceCommand>),
    /// Sends to the search index the records with an Item whose temporary place began or
    /// ended (docs/specs/catalog/temporary-places.md, item 14).
    TemporaryPlacesInSearch,
    /// Deletes the Items of a list, each Item checked alone, keeping each in
    /// `deleted_items` (docs/specs/catalog/item-batches.md, part b1).
    DeleteItems(crate::item_deletion::ItemDeletion),
    /// Deletes a Hub, a Work or an Instance with everything under it, all in the bin
    /// (docs/specs/catalog/record-bin.md, section 5).
    DeleteBlock(crate::block_deletion::BlockDeletion),
    /// Brings a deleted Hub, Work, Instance or Item back from the bin, under the same
    /// number (docs/specs/catalog/record-bin.md, item 11).
    Restore(crate::record_bin::Restore),
    /// Brings back everything one command deleted (docs/specs/catalog/record-bin.md,
    /// item 36).
    RestoreDeletion(crate::record_bin::RestoreDeletion),
    /// Takes a title off the list of the ones that wait for cataloging
    /// (docs/specs/catalog/quality-rules.md, item 26).
    FinishCataloging(InstanceId),
    /// Creates a minimal record at the desk, hidden from the public
    /// (docs/specs/circulation/desk-record.md, item 2).
    AddDeskRecord(Box<crate::desk_record::DeskRecord>),
    /// Takes a minimal record off the cataloger's list (item 15 of the same).
    ReviewDeskRecord(crate::desk_record::DeskRecordReview),
    /// Deletes for good what one deletion still has in the bin
    /// (docs/specs/catalog/record-bin.md, item 42).
    PurgeDeletion(crate::record_bin::PurgeDeletion),
    /// Writes back what a save of blocks changed (docs/specs/catalog/undo.md, item 7).
    UndoSave(crate::undo::UndoSave),
    /// Merges two Instances of the same resource (docs/specs/catalog/record-merge.md, item
    /// 1).
    MergeInstances(crate::record_merge::InstanceMerge),
    /// One Work goes into another (docs/specs/catalog/record-merge.md, section 7).
    MergeWorks(crate::record_merge::WorkMerge),
    /// One Hub goes into another (docs/specs/catalog/record-merge.md, item 23).
    MergeHubs(crate::record_merge::HubMerge),
    /// Undoes a merge, whole (docs/specs/catalog/record-merge.md, item 15).
    UndoMerge(crate::record_merge::UndoMerge),
    /// Opens a batch that changes one property in many records, or runs a slice of it
    /// (docs/specs/catalog/record-batches.md, item 3).
    Batch(Box<crate::record_batches::RecordBatchCommand>),
    /// Applies reviewed call numbers to many Items, by slices of a batch, or undoes the batch
    /// (docs/specs/catalog/call-number.md, section 43).
    CallNumbers(Box<crate::call_batches::CallBatchCommand>),
    /// Marks call numbers as chosen by the library, or takes the marks away
    /// (docs/specs/catalog/call-number.md, section 44).
    KeepNumbers(crate::kept_numbers::KeepNumbers),
    /// Records what a person says of the spine labels to replace
    /// (docs/specs/catalog/call-number.md, section 46).
    TellLabels(crate::spine_labels::TellLabels),
    /// Gives an import of records its number, or ends it
    /// (docs/specs/catalog/undoing-an-import.md, items 1 to 5).
    Import(crate::import::register::ImportCommand),
    /// Says that Instances with a number in common are not one, or takes that back
    /// (docs/specs/catalog/record-merge.md, items 46 and 47).
    TellApart(crate::record_duplicates::TellApart),
    /// Creates, fills, empties or deletes a saved list of families
    /// (docs/specs/catalog/batch.md, part c).
    ChangeSavedList(crate::worklist::SavedListChange),
    /// Creates, renames, replaces or deletes a saved search
    /// (docs/specs/catalog/advanced-search.md, item 56).
    ChangeSavedSearch(crate::saved_searches::SavedSearchChange),
    /// Creates, replaces, renames or deletes a template of a change of many records
    /// (docs/specs/catalog/record-batches.md, items 42 to 46).
    ChangeTemplate(Box<crate::record_batches::TemplateEdit>),
    /// Gives codes of the code tables their names, creating the missing ones
    /// (docs/specs/catalog/code-tables.md).
    NameCodes(Vec<NamedCode>),
    /// Names the shelving locations and collections that still have only their Koha code
    /// (koha-cutover.md, item 8a).
    NameKohaPlaces(Vec<NamedCode>),
    /// Changes the registries of branches, shelving places, collections and policies
    /// (docs/specs/catalog/complete-bibframe.md, item 23d).
    ChangeRegistry(RegistryChange),
    /// Replaces the library's translation of its Koha item types, kept at the MARC edge
    /// (docs/specs/catalog/complete-bibframe.md, item 23e).
    SetTypeTranslations(TypeTranslations),
    /// Replaces every BIBFRAME statement of a Hub, Work, Instance or Item, if it is still
    /// at `row_version` (docs/specs/catalog/complete-bibframe.md, items 10a to 10g).
    SetStatements(Box<StatementsUpdate>),
    /// Replaces the statements of some properties of a Hub, Work, Instance or Item, if it
    /// is still at `row_version` (docs/specs/catalog/complete-bibframe.md, items 24 to 26).
    EditStatements(Box<PropertyEdit>),
    /// Changes an agent, and so every record that names it, if the agent is still at
    /// `row_version` (docs/specs/catalog/authorities.md).
    UpdateAgent(Box<AgentUpdate>),
    /// Links an authority, stored or new, to a Work in one role (docs/specs/catalog/
    /// autoridades.md); the Work and its Instances get new versions.
    LinkAuthority(Box<WorkAuthority>),
    /// Unlinks an agent or a subject from Works still at their `row_version`; the
    /// authority stays (docs/specs/catalog/authorities.md, items 17 to 27).
    UnlinkAuthority(Box<crate::authority_unlink::AuthorityUnlink>),
    /// Corrects a name in one Work only, which names another authority from then on
    /// (docs/specs/catalog/authorities.md, items 49 to 54).
    NameInWork(Box<crate::authority_in_work::NameInWork>),
    /// Merges two agents or two subjects of the same class, both still at their
    /// `row_version`: the links of one move to the other, which keeps its heading as a
    /// variant (docs/specs/catalog/authority-merge.md, items 1 to 12).
    MergeAuthorities(Box<crate::authority_merge::AuthorityMerge>),
    /// Marks authorities as not the same as one of their class, so the list of likely
    /// duplicates leaves them apart (docs/specs/catalog/authority-merge.md, item 18).
    MarkDistinct(Box<crate::authority_duplicates::DistinctAuthorities>),
    /// Deletes agents and subjects that no Work names and no authority record keeps, all
    /// or nothing (docs/specs/catalog/authority-merge.md, items 25 and 26).
    DeleteAuthorities(Box<crate::authority_unused::AuthorityDeletion>),
    /// Makes an authority no Work names yet (docs/specs/catalog/authorities.md, item 105).
    MakeAuthority(Box<crate::authority_page::NewAuthority>),
    /// Replaces what the library writes of an authority (the same, item 106).
    DescribeAuthority(Box<crate::authority_page::AuthorityDescription>),
    /// Writes or removes a relation between two authorities.
    RelateAuthorities(Box<crate::authority_own_relations::AuthorityRelating>),
    /// Merges catalog headings into the authorities that independent authority records
    /// name, all or nothing (docs/specs/catalog/authority-merge.md, items 31 and 32).
    LinkToRecords(Box<crate::authority_linking::RecordLinking>),
    /// Undoes the merge of two authorities (docs/specs/catalog/authority-merge.md, item 57).
    UndoAuthorityMerge(crate::authority_unmerge::UndoAuthorityMerge),
    /// Turns a Hub whose Works are volumes of a series into a `bf:Series` they relate
    /// to, deleting the Hub (docs/specs/catalog/series.md).
    HubToSeries(Box<crate::hub_series::HubToSeries>),
    /// Changes a subject, and so every record that names it, if the subject is still at
    /// `row_version` (docs/specs/catalog/authorities.md).
    UpdateSubject(Box<SubjectUpdate>),
    /// Marks the Items read off the shelf as seen and reports what is wrong
    /// (docs/specs/catalog/inventory.md).
    Inventory(Box<crate::inventory::InventoryScan>),
}

/// An edit of a subject heading, read at `row_version`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubjectUpdate {
    /// The subject.
    pub subject: SubjectId,
    /// The subject's version when the editor read it.
    pub row_version: i64,
    /// What changes, in order; a later change of the same part wins. A subject's parts
    /// are an agent's, so [`AgentChange`] names them.
    pub changes: Vec<AgentChange>,
    /// How many Works the editor was told the edit changes; a save that would change
    /// another number is refused (authorities.md, item 47). `None` does not ask.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub works: Option<usize>,
}

/// An authority linked to a Work in one role.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkAuthority {
    /// The Work.
    pub work: WorkId,
    /// The role, which decides what kind of authority it takes.
    pub role: AuthorityRole,
}

/// The role an authority takes in a Work, with the authority. A contributor can only be
/// an agent, so the type has no room for a topic as contributor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AuthorityRole {
    /// A contributor (`bf:contribution`), added after the others and never as the main
    /// one: the main entry is chosen in the Work's form.
    Contribution {
        /// The kind of agent.
        kind: AgentKind,
        /// Its authorized heading.
        heading: String,
        /// The relator code, such as `ill`.
        relator: Option<String>,
        /// The control number of the authority record it was approved from, kept as `$0`
        /// (fontes-de-autoridade.md, item 20).
        #[serde(default)]
        identifier: Option<String>,
    },
    /// A subject (`bf:subject`): any kind of authority.
    Subject {
        /// What the heading names.
        kind: SubjectKind,
        /// Its heading.
        heading: String,
        /// The thesaurus code, such as `lcsh`.
        thesaurus: Option<String>,
        /// The control number of the authority record it was approved from, kept as `$0`.
        #[serde(default)]
        identifier: Option<String>,
    },
    /// A contributor of one Instance of the Work (`bf:contribution` of a `bf:Instance`),
    /// such as who illustrated only that edition (authorities.md, items 90 to 97).
    EditionContribution {
        /// The Instance, which must be of the Work.
        instance: InstanceId,
        /// The kind of agent.
        kind: AgentKind,
        /// Its authorized heading.
        heading: String,
        /// The relator code, such as `ill`.
        relator: Option<String>,
        /// The control number of the authority record it was approved from, kept as `$0`.
        #[serde(default)]
        identifier: Option<String>,
    },
    /// The place of publication of one Instance of the Work (`bf:place` of its
    /// `bf:provisionActivity`): only a place.
    PublicationPlace {
        /// The Instance, which must be of the Work.
        instance: InstanceId,
        /// The place's authorized heading.
        heading: String,
        /// The control number of the authority record it was approved from, kept as `$0`.
        #[serde(default)]
        identifier: Option<String>,
    },
}

/// An edit of an agent, read at `row_version`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentUpdate {
    /// The agent.
    pub agent: AgentId,
    /// The agent's version when the editor read it.
    pub row_version: i64,
    /// What changes, in order; a later change of the same part wins.
    pub changes: Vec<AgentChange>,
    /// How many Works the editor was told the edit changes; a save that would change
    /// another number is refused (authorities.md, item 47). `None` does not ask.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub works: Option<usize>,
}

/// One part of an agent that an edit replaces.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgentChange {
    /// The authorized heading, such as `Assis, Machado de, 1839-1908`.
    Heading(String),
    /// Whether the heading replaced is forgotten. It becomes a variant form otherwise, so
    /// a search for it still finds the records (authorities.md, item 46).
    DropOldForm(bool),
    /// Whether the new heading also goes to the same name on the other side: the subject of
    /// the name of an agent, with its subdivisions, and the agent of the name of a subject
    /// (authorities.md, item 46a).
    SameName(bool),
    /// Every search-only term, in order: words that find the records of the authority and
    /// are shown nowhere as its name (docs/specs/catalog/authorities.md, items 56 to 64).
    SearchTerms(Vec<String>),
    /// Every identifier of the authority's own in other datasets, in order, as typed: a web
    /// address, a number whose dataset is plain, or a control number with its agency. Those
    /// the Works carry are not here (docs/specs/catalog/authorities.md, items 65 to 73).
    Identifiers(Vec<String>),
}

/// The statements of some properties of one entity, each property replaced whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PropertyEdit {
    /// The entity described.
    pub subject: EntityRef,
    /// The version the editor read: the entity's own, or, for an Instance, its record's.
    pub row_version: i64,
    /// Each property with its new statements, in order.
    pub changes: Vec<PropertyStatements>,
}

/// One property and every statement it now has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PropertyStatements {
    /// The property's local name.
    pub property: String,
    /// Its statements, in order.
    pub statements: Vec<Statement>,
}

/// The statements of one entity, as `catalog.set_statements` stores them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatementsUpdate {
    /// The entity described.
    pub subject: EntityRef,
    /// The version the editor read: the entity's own, or, for an Instance, its record's.
    pub row_version: i64,
    /// Every statement, in order; what is not here is removed.
    pub statements: Vec<Statement>,
}

/// Reads the BIBFRAME statements of an entity (items 10a to 10g).
pub trait StatementReader {
    /// The statements of `subject`, in the order stored; empty for an unknown entity.
    ///
    /// # Errors
    ///
    /// When the store cannot be read.
    fn statements(&self, subject: EntityRef) -> Result<Vec<Statement>, CatalogReadError>;

    /// The classes and statements of `subject` (item 10h); empty for an unknown entity.
    ///
    /// # Errors
    ///
    /// When the store cannot be read.
    fn description(&self, subject: EntityRef) -> Result<Description, CatalogReadError>;

    /// The version an edit of `subject` names (its own, or for an Instance its record's);
    /// `None` for an unknown entity.
    ///
    /// # Errors
    ///
    /// When the store cannot be read.
    fn version(&self, subject: EntityRef) -> Result<Option<i64>, CatalogReadError>;
}

/// A new Instance of a stored Work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewInstanceOfWork {
    /// The Work.
    pub work: WorkId,
    /// The Instance.
    pub instance: NewInstance,
    /// The record it was copied from (MARC21 ISO 2709, UTF-8), kept byte for byte.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Vec<u8>>,
}

/// An edit of a Work, read at `row_version`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkUpdate {
    /// The Work.
    pub work: WorkId,
    /// The Work's version when the editor read it ([`InstanceView::work_version`]).
    pub row_version: i64,
    /// What changes, in order; a later change of the same part wins.
    pub changes: Vec<WorkChange>,
}

/// One part of a Work that an edit replaces. Lists are replaced whole, in the new order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkChange {
    /// Preferred title.
    Title(String),
    /// The word its title is put in order by (title-order.md, items 17 to 20).
    TitleOrder(TitleStart),
    /// The Work's subclasses, replaced whole, in order (bibframe-completo.md, item 14).
    Classes(Vec<ClassChoice>),
    /// Classification number and its scheme code.
    Classification {
        /// The number, such as a DDC number.
        number: Option<String>,
        /// The scheme code, such as `ddc`.
        scheme: Option<String>,
    },
    /// Summary.
    Summary(Option<String>),
    /// Target audience.
    Audience(Option<String>),
    /// Language codes.
    Languages(Vec<String>),
    /// Contributors.
    Contributions(Vec<NewContribution>),
    /// Subjects.
    Subjects(Vec<NewSubject>),
    /// Relations to other Works, replaced whole, in order.
    Relations(Vec<NewWorkRelation>),
    /// The statements of one property, replaced whole (docs/specs/catalog/
    /// bibframe-completo.md, items 24 to 26).
    Statements {
        /// The property's local name.
        property: String,
        /// Its statements, in order.
        statements: Vec<Statement>,
    },
}

/// Where a cataloguer says the order of a title starts. A form sends it as `auto` or as the
/// number of characters before the word.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum TitleStart {
    /// Nobody says: after the initial article of the language.
    Automatic,
    /// After this many characters, `0` for the first letter.
    After(u8),
}

impl TryFrom<String> for TitleStart {
    type Error = std::num::ParseIntError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        if text == "auto" {
            Ok(Self::Automatic)
        } else {
            text.parse().map(Self::After)
        }
    }
}

impl From<TitleStart> for String {
    fn from(start: TitleStart) -> Self {
        match start {
            TitleStart::Automatic => "auto".to_owned(),
            TitleStart::After(count) => count.to_string(),
        }
    }
}

/// One class chosen in a form: a row of its classes field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClassChoice {
    /// The class's local name, such as `Text`.
    pub class: String,
}

/// An edit of an Instance, read at `row_version`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstanceUpdate {
    /// The Instance.
    pub instance: InstanceId,
    /// The record's version when the editor read it ([`InstanceView::version`]).
    pub row_version: i64,
    /// What changes, in order; a later change of the same part wins.
    pub changes: Vec<InstanceChange>,
}

/// One part of an Instance that an edit replaces. Lists are replaced whole, in the new
/// order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum InstanceChange {
    /// Title as on the publication.
    Title(String),
    /// The Instance's subclasses, replaced whole, in order (item 14).
    Classes(Vec<ClassChoice>),
    /// Edition statement.
    Edition(Option<String>),
    /// Place of publication.
    Place(Option<String>),
    /// Publisher.
    Publisher(Option<String>),
    /// Date of publication, as written.
    Date(Option<String>),
    /// Physical description.
    Extent(Option<String>),
    /// Series statement.
    Series(Option<String>),
    /// Identifiers.
    Identifiers(Vec<NewIdentifier>),
    /// Notes.
    Notes(Vec<NewNote>),
    /// Hidden from the public catalogue, or shown again.
    OpacHidden(bool),
    /// The statements of one property, replaced whole (docs/specs/catalog/
    /// bibframe-completo.md, items 24 to 26).
    Statements {
        /// The property's local name.
        property: String,
        /// Its statements, in order.
        statements: Vec<Statement>,
    },
    /// The host entries, replaced whole, in order; the Instance's other relations stay
    /// (docs/specs/catalog/parts-and-host.md, items 21 and 22).
    Hosts(Vec<crate::host_editing::HostChoice>),
}

/// A record to import with a matching rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportRecord {
    /// The record, as mapped from the file.
    pub record: NewRecord,
    /// How it is matched and what happens then.
    pub matching: Matching,
}

/// What importing one record did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportOutcome {
    /// A new record was stored.
    Created {
        /// The new Instance.
        instance: InstanceId,
        /// The stored Instance it matched, when it matched and was created anyway.
        matched: Option<InstanceId>,
        /// What happened to its Items.
        items: ImportedItems,
    },
    /// The record matched a stored one, whose description it replaced.
    Replaced {
        /// The stored Instance, now with the imported description.
        instance: InstanceId,
        /// What happened to its Items.
        items: ImportedItems,
    },
    /// The record matched a stored one, which was kept.
    Matched {
        /// The stored Instance.
        instance: InstanceId,
        /// What happened to its Items.
        items: ImportedItems,
    },
    /// The record matched nothing and was not stored.
    Skipped,
}

/// What happened to the Items of an imported record.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportedItems {
    /// Items stored, in order.
    pub added: Vec<ItemId>,
    /// Stored Items overwritten by an imported one with the same barcode, in order.
    pub replaced: Vec<ItemId>,
    /// Items refused; the others went in.
    pub refused: Vec<RefusedItem>,
}

/// One Item of an imported record that was not stored; the others were.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefusedItem {
    /// Position of the Item in the record (0-based).
    pub position: usize,
    /// Why it was refused.
    pub refusal: CatalogRefusal,
}

/// The Hub a new Work joins (`bf:expressionOf`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum HubLink {
    /// A stored Hub.
    Stored(HubId),
    /// The Hub of this title (a uniform title, MARC `130`/`240` at the edge) and of the
    /// record's main entry: the store joins the Hub that has both, else creates it
    /// ([MARC21 mapping](../../../docs/specs/catalog/marc21-mapping.md)).
    Titled(String),
}

impl HubLink {
    /// The stored Hub, if this link names one.
    #[must_use]
    pub fn stored(&self) -> Option<HubId> {
        match self {
            Self::Stored(hub) => Some(*hub),
            Self::Titled(_) => None,
        }
    }
}

/// How many characters of each title of a record do not count when titles are put in order,
/// as somebody
/// said: `0` for none, `None` when nobody did
/// ([title order](../../../docs/specs/catalog/title-order.md), item 2).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TitleCounts {
    /// Of the Work's preferred title.
    pub work: Option<u8>,
    /// Of the title of the Hub the record names (`HubLink::Titled`).
    pub hub: Option<u8>,
    /// Of the Instance's title.
    pub instance: Option<u8>,
}

impl TitleCounts {
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde gives the field by reference"
    )]
    fn is_silent(&self) -> bool {
        *self == Self::default()
    }
}

/// A new Work with its first Instance.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewRecord {
    /// Preferred title of the Work.
    pub work_title: String,
    /// The Work's classes and statements (bibframe-completo.md, item 10h).
    #[serde(default)]
    pub work_description: Description,
    /// The Hub the Work belongs to, if any.
    pub hub: Option<HubLink>,
    /// Relations from this Work to existing Works, in order.
    pub relations: Vec<NewWorkRelation>,
    /// Classification number, such as a DDC number.
    pub classification: Option<String>,
    /// Classification scheme code, such as `ddc`.
    pub classification_scheme: Option<String>,
    /// Summary.
    pub summary: Option<String>,
    /// Target audience, as written (`521`).
    #[serde(default)]
    pub audience: Option<String>,
    /// Language codes, in order.
    pub languages: Vec<String>,
    /// Contributors, in order.
    pub contributions: Vec<NewContribution>,
    /// Subjects, in order.
    pub subjects: Vec<NewSubject>,
    /// The Instance.
    pub instance: NewInstance,
    /// Items of the Instance, in order.
    pub items: RecordItems,
    /// The record as it arrived (MARC21 ISO 2709, UTF-8), kept byte for byte.
    pub source: Option<Vec<u8>>,
}

/// Items in one submitted record. The legacy JSON array is kept for MARC commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RecordItems {
    /// Items from the MARC edge, in their original order.
    Marc(Vec<ItemData>),
    /// Exemplars from a confirmed Biblivre 949 profile, in field order.
    Biblivre {
        /// Items identified by installation and inventory number.
        biblivre: Vec<NativeItem>,
    },
    /// Native Items with catalog identifiers.
    Native {
        /// Items in sheet order.
        native: Vec<NativeItem>,
    },
}

impl Default for RecordItems {
    fn default() -> Self {
        Self::Marc(Vec::new())
    }
}

impl From<Vec<ItemData>> for RecordItems {
    fn from(items: Vec<ItemData>) -> Self {
        Self::Marc(items)
    }
}

/// An Item from a native input, without MARC codes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeItem {
    /// Acquisition date explicitly mapped by the source profile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acquired_on: Option<String>,
    /// Native catalog fields.
    pub fields: ItemFields,
    /// BIBFRAME classes and statements for this Item.
    pub description: Description,
}

/// One item borrowed from the submitted record.
#[derive(Clone, Copy)]
pub enum RecordItem<'a> {
    /// Item from the MARC edge.
    Marc(&'a ItemData),
    /// Native Item.
    Native(&'a NativeItem),
}

impl RecordItem<'_> {
    /// Barcode supplied for the item.
    #[must_use]
    pub fn barcode(&self) -> Option<&str> {
        match self {
            Self::Marc(item) => item.barcode.as_deref(),
            Self::Native(item) => item.fields.barcode.as_deref(),
        }
    }
}

impl RecordItems {
    /// Total items in the submitted record.
    #[must_use]
    pub fn len(&self) -> usize {
        match self {
            Self::Marc(items) => items.len(),
            Self::Native { native } | Self::Biblivre { biblivre: native } => native.len(),
        }
    }

    /// Whether this record carries no items.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// MARC items, when the record originates at the MARC edge.
    #[must_use]
    pub fn marc(&self) -> &[ItemData] {
        match self {
            Self::Marc(items) => items,
            Self::Native { .. } | Self::Biblivre { .. } => &[],
        }
    }

    /// Takes ownership of the MARC entries, if this record carries them.
    #[must_use]
    pub fn into_marc(self) -> Vec<ItemData> {
        match self {
            Self::Marc(items) => items,
            Self::Native { .. } | Self::Biblivre { .. } => Vec::new(),
        }
    }

    /// Ordered items with their source-specific representation.
    pub fn entries(&self) -> impl Iterator<Item = RecordItem<'_>> {
        let native = match self {
            Self::Native { native } | Self::Biblivre { biblivre: native } => native.as_slice(),
            Self::Marc(_) => &[],
        };
        self.marc()
            .iter()
            .map(RecordItem::Marc)
            .chain(native.iter().map(RecordItem::Native))
    }
}

/// Why the writer refused a particular native item.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NativeItemProblem {
    /// A field failed transactional validation.
    #[error("{column:?}: {problem:?}")]
    Field {
        /// Field that failed.
        column: ItemColumn,
        /// Reason for refusal.
        problem: RowProblem,
    },
    /// An earlier item in the same command used the barcode.
    #[error("duplicate of item {first}")]
    Duplicate {
        /// One-based position of the first item.
        first: usize,
    },
    /// A description or other catalog rule refused the item.
    #[error(transparent)]
    Catalog(Box<CatalogRefusal>),
}

/// A relation from the new Work to an existing one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewWorkRelation {
    /// How the new Work relates to `work`.
    pub kind: WorkRelationKind,
    /// The existing Work.
    pub work: WorkId,
}

/// One contributor of a Work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewContribution {
    /// Kind of agent.
    pub kind: AgentKind,
    /// The agent's heading, as written.
    pub heading: String,
    /// Relator code or term, such as `aut`.
    pub role: Option<String>,
    /// The relator term as the record wrote it, such as `autor`, when it says more than
    /// `role`: beside a code, or with capitals.
    #[serde(default)]
    pub role_term: Option<String>,
    /// Whether this is the main entry (MARC21 1XX).
    pub primary: bool,
    /// Where each part of the heading after the first starts, in order. Empty when the
    /// heading is one part or was typed as text.
    #[serde(default)]
    pub name_parts: Vec<NamePart>,
    /// The agent's identifiers in other datasets (VIAF, Wikidata, LC names), in order.
    #[serde(default)]
    pub identifiers: Vec<AuthorityLink>,
    /// The stored Agent the cataloguer chose from the suggestions: the command links it
    /// while it has this kind and heading (editing.md, item 43). Never set on import.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authority: Option<AgentId>,
}

/// A link of a name or subject to an authority or another dataset, as an IRI or a
/// control number.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthorityLink {
    /// What it points at.
    pub kind: AuthorityLinkKind,
    /// The IRI or number.
    pub value: String,
}

/// A part of an agent's heading after the first: its kind and the character where it
/// starts in the heading.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamePart {
    /// What the part is.
    pub kind: NamePartKind,
    /// The position of its first character in the heading, counted in characters.
    pub start: usize,
}

/// One subject of a Work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewSubject {
    /// Kind of subject.
    pub kind: SubjectKind,
    /// The heading, as written, its subdivisions after ` -- `.
    pub heading: String,
    /// Thesaurus code, such as `lcsh`, or `local` for the library's own list.
    pub thesaurus: Option<String>,
    /// An uncontrolled index term (MARC21 `653`, `bflc:Uncontrolled`): a term taken from no
    /// list, so it has no thesaurus (local-subjects.md, item 3).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub uncontrolled: bool,
    /// What each subdivision names, in order: the last `subdivisions.len()` parts of the
    /// heading, as the components of a `madsrdf:ComplexSubject` (a topic, a place, a period,
    /// a genre or form). Empty when the heading has no typed subdivisions; a subdivision
    /// without a kind is a topic.
    #[serde(default)]
    pub subdivisions: Vec<SubjectKind>,
    /// Where each part of the name starts, for a subject that names an agent: as the
    /// parts of a contribution's heading, counted in its name before the subdivisions.
    #[serde(default)]
    pub name_parts: Vec<NamePart>,
    /// The links the record gives the heading, in order.
    #[serde(default)]
    pub identifiers: Vec<AuthorityLink>,
    /// The stored Subject the cataloguer chose from the suggestions: the command links it
    /// while it has this kind, heading and thesaurus (editing.md, item 43).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authority: Option<SubjectId>,
}

/// An Instance's own data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct NewInstance {
    /// Original record and decoding evidence, before MARC normalization.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original: Option<OriginalRecord>,
    /// Stable installation that supplied the external identifiers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    /// Catalog state approved during staged review, checked inside the writer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewed: Option<Box<crate::matching::MatchScope>>,
    /// The number of the import that brings the record, which keeps what it does to the
    /// catalog (docs/specs/catalog/undoing-an-import.md, item 6).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub import: Option<elzevir_domain::catalog::BatchId>,
    /// Title as on the publication.
    pub title: String,
    /// The characters of the record's titles that do not count in their order.
    #[serde(default, skip_serializing_if = "TitleCounts::is_silent")]
    pub nonsort: TitleCounts,
    /// The Instance's classes and statements (bibframe-completo.md, item 10h).
    #[serde(default)]
    pub description: Description,
    /// Edition statement.
    pub edition: Option<String>,
    /// Place of publication.
    pub place: Option<String>,
    /// Publisher.
    pub publisher: Option<String>,
    /// Date of publication, as written.
    pub date: Option<String>,
    /// Physical description.
    pub extent: Option<String>,
    /// Series statement.
    pub series: Option<String>,
    /// Identifiers, in order.
    pub identifiers: Vec<NewIdentifier>,
    /// Notes, in order.
    #[serde(default)]
    pub notes: Vec<NewNote>,
    /// Hidden from the public catalogue (docs/specs/catalog/opac-visibility.md): a rule of
    /// this catalogue's display, not part of the description, so it is no BIBFRAME
    /// property; at the MARC edge it is Koha's `942 $n`.
    #[serde(default)]
    pub opac_hidden: bool,
}

/// Bytes in the original bibliographic serialization, with decoding evidence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OriginalRecord {
    /// Physical representation of the saved bibliographic record.
    #[serde(default = "iso_serialization")]
    pub serialization: String,
    /// Unmodified bibliographic record, including delimiters in its source format.
    pub bytes: Vec<u8>,
    /// Character encoding declaration in the source.
    pub declared: String,
    /// Decoder actually used.
    pub decoded: String,
    /// Cataloging family used by the mapper.
    pub family: String,
}

fn iso_serialization() -> String {
    "ISO 2709".into()
}

/// One identifier of an Instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewIdentifier {
    /// Kind of identifier.
    pub kind: IdentifierKind,
    /// The value, as written.
    pub value: String,
    /// Qualifier, such as `(broch.)`.
    pub qualifier: Option<String>,
}

/// One note of an Instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewNote {
    /// Explicit publication decision; imported local notes default to staff access.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility: Option<NoteVisibility>,
    /// Kind of note.
    pub kind: NoteKind,
    /// The note, as written.
    pub text: String,
}

/// Which readers may see a note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoteVisibility {
    /// Include in patron-facing services.
    Public,
    /// Cataloging staff only.
    Staff,
}

impl NewNote {
    /// Applies the catalog default when no explicit policy was supplied.
    #[must_use]
    pub fn is_public(&self) -> bool {
        self.visibility.map_or(self.kind != NoteKind::Local, |v| {
            v == NoteVisibility::Public
        })
    }
}

/// A new Item of an existing Instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewItem {
    /// The Instance it belongs to.
    pub instance: InstanceId,
    /// The Item's data.
    pub item: ItemData,
}

/// The circulation status numbers of an Item; 0 means normal, other values are defined by
/// the library, as Koha's authorised values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ItemStatus {
    /// Not for loan.
    pub not_for_loan: i64,
    /// Damaged.
    pub damaged: i64,
    /// Lost.
    pub lost: i64,
    /// Withdrawn.
    pub withdrawn: i64,
    /// Restricted.
    pub restricted: i64,
}

impl ItemStatus {
    /// Whether every status is 0: the Item can be lent when it is on the shelf (see
    /// [`ItemState::is_available`]).
    ///
    /// Koha: the OPAC shows an Item as available unless it is not for loan, damaged, lost,
    /// withdrawn or restricted (`opac-detail.pl`, `Koha::Item`).
    #[must_use]
    pub const fn is_available(&self) -> bool {
        self.not_for_loan == 0
            && self.damaged == 0
            && self.lost == 0
            && self.withdrawn == 0
            && self.restricted == 0
    }
}

/// Where an Item moves in circulation, apart from a loan; never for whom.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Movement {
    /// On its shelf.
    #[default]
    Shelved,
    /// In transit between branches.
    InTransit,
    /// Waiting on the hold shelf for a patron's hold.
    OnHoldShelf,
    /// Kept in a kit, and lent with it only: it reads as not for loan
    /// (docs/specs/circulation/kits.md, item 17).
    InKit,
}

/// What the public catalog knows of an Item's availability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ItemState {
    /// Its status numbers.
    pub status: ItemStatus,
    /// Whether it is on loan.
    pub on_loan: bool,
    /// Whether it is in transit or on the hold shelf.
    pub movement: Movement,
}

impl ItemState {
    /// Whether the Item is on the shelf and can be lent: every status 0, not on loan, not
    /// in transit and not waiting for a hold.
    ///
    /// Koha: `opac-detail.pl` and `item-status.inc` show "Available" only when the Item is
    /// not lost, checked out, in transit, waiting, withdrawn, not for loan or damaged.
    #[must_use]
    pub const fn is_available(&self) -> bool {
        self.status.is_available() && !self.on_loan && matches!(self.movement, Movement::Shelved)
    }
}

/// The counter signal of an Item in the staff listing (UI spec §2,
/// docs/specs/catalog/listing.md, items 5 and 6). The order of the variants is the order
/// in which the listing counts them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ShelfSignal {
    /// Every status is 0, it is not on loan and it does not move: it can be lent.
    Available,
    /// On loan (interface §18.2: the yellow pill).
    OnLoan,
    /// Waiting on the hold shelf for a patron's hold.
    OnHold,
    /// In transit between branches.
    InTransit,
    /// Not for loan or restricted, but on the shelf.
    NotForLoan,
    /// Lost or damaged.
    OutOfCirculation,
    /// Withdrawn from the collection.
    Withdrawn,
}

impl ShelfSignal {
    /// Every signal, in the order the listing counts them.
    pub const ALL: [Self; 7] = [
        Self::Available,
        Self::OnLoan,
        Self::OnHold,
        Self::InTransit,
        Self::NotForLoan,
        Self::OutOfCirculation,
        Self::Withdrawn,
    ];
}

impl ItemStatus {
    /// The signal its status numbers give, apart from loans and movements. Withdrawn wins
    /// over lost or damaged, which win over not for loan: a lost reference book is not on
    /// the shelf, and a withdrawn one has left the collection.
    #[must_use]
    pub const fn signal(&self) -> ShelfSignal {
        if self.withdrawn != 0 {
            ShelfSignal::Withdrawn
        } else if self.lost != 0 || self.damaged != 0 {
            ShelfSignal::OutOfCirculation
        } else if self.not_for_loan != 0 || self.restricted != 0 {
            ShelfSignal::NotForLoan
        } else {
            ShelfSignal::Available
        }
    }
}

/// An Item's own data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemData {
    /// Free-text issue designation, such as Koha 952$h, without guessing its parts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue_statement: Option<String>,
    /// Enumeration as transcribed on a serial issue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enumeration: Option<String>,
    /// Chronology as transcribed on a serial issue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chronology: Option<String>,
    /// Barcode, unique when present.
    pub barcode: Option<String>,
    /// Inventory number (tombo), not necessarily unique.
    pub inventory_number: Option<String>,
    /// Home branch code.
    pub home_branch: String,
    /// Holding branch code.
    pub holding_branch: String,
    /// Item type code.
    pub item_type: String,
    /// Call number.
    pub call_number: Option<String>,
    /// Shelving location code.
    pub location: Option<String>,
    /// Collection code.
    pub collection: Option<String>,
    /// Purchase price.
    pub price: Option<Money>,
    /// Replacement price.
    pub replacement_price: Option<Money>,
    /// Copy number.
    pub copy_number: Option<String>,
    /// Circulation status numbers.
    pub status: ItemStatus,
    /// Date of acquisition, ISO 8601 as written.
    pub acquired_on: Option<String>,
    /// The public and the staff note (Koha `952$z` and `952$x`; item-batches.md, item 19).
    #[serde(default, skip_serializing_if = "ItemNotes::is_empty")]
    pub notes: ItemNotes,
    /// Where it came from, and its own address (items.md, items 49 to 55).
    #[serde(default, skip_serializing_if = "ItemOrigin::is_empty")]
    pub origin: ItemOrigin,
}

impl ItemData {
    /// An Item of `item_type` at `branch`, its home and current branch, with nothing else.
    #[must_use]
    pub fn new(branch: &str, item_type: &str) -> Self {
        Self {
            issue_statement: None,
            enumeration: None,
            chronology: None,
            barcode: None,
            inventory_number: None,
            home_branch: branch.to_owned(),
            holding_branch: branch.to_owned(),
            item_type: item_type.to_owned(),
            call_number: None,
            location: None,
            collection: None,
            price: None,
            replacement_price: None,
            copy_number: None,
            status: ItemStatus::default(),
            acquired_on: None,
            notes: ItemNotes::default(),
            origin: ItemOrigin::default(),
        }
    }
}

/// What a catalog command created.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogOutput {
    /// Editions whose verified identifier corrections committed together.
    IdentifiersConfirmed(Vec<InstanceId>),
    /// A branch was created.
    Branch(BranchId),
    /// A circulation policy was created.
    Policy(PolicyId),
    /// A Hub was created.
    Hub(HubId),
    /// An Item moved, with its holds, from one Instance to another.
    ItemMoved {
        /// The Item.
        item: ItemId,
        /// The Instance it left.
        from: InstanceId,
        /// The Instance it joined.
        to: InstanceId,
        /// How many current holds moved with it.
        holds: usize,
    },
    /// An Instance moved, with its Items, from one Work to another.
    InstanceMoved {
        /// The Instance.
        instance: InstanceId,
        /// The Work it left.
        from: WorkId,
        /// The Work it joined.
        to: WorkId,
        /// What the move deleted with it.
        removed: crate::instance_move::Removed,
    },
    /// A Work moved to another Hub, or out of its own.
    WorkMoved {
        /// The Work.
        work: WorkId,
        /// The Hub it left.
        from: Option<HubId>,
        /// The Hub it joined.
        to: Option<HubId>,
        /// Whether the Hub it left was deleted with the move.
        removed: bool,
    },
    /// An authority was unlinked from these Works, which have new versions.
    AuthorityUnlinked {
        /// The Works, in the order of the command.
        works: Vec<WorkId>,
        /// The Instances whose own link went, in the order of the command.
        editions: Vec<InstanceId>,
    },
    /// Two authorities were merged into `kept`.
    AuthoritiesMerged {
        /// The authority kept.
        kept: crate::authority_unlink::LinkedAuthority,
        /// The audit entry, which with the one removed says what to undo
        /// (docs/specs/catalog/authority-merge.md, item 61).
        entry: i64,
        /// The authority removed.
        removed: crate::authority_unlink::LinkedAuthority,
        /// The Works that named the one removed, by id: their links changed.
        works: Vec<WorkId>,
    },
    /// A merged authority is two again.
    AuthoritiesApart(crate::authority_unmerge::AuthoritiesApart),
    /// Authorities were marked as not the same; nothing else changed.
    MarkedDistinct,
    /// The records were told apart, or the pair may be one again.
    ToldApart,
    /// An authority was made, or what the library writes of it changed.
    AuthorityWritten {
        /// The authority.
        authority: crate::authority_unlink::LinkedAuthority,
        /// Its version now.
        row_version: i64,
    },
    /// Unused authorities were deleted; no Work changed.
    AuthoritiesDeleted {
        /// How many.
        count: usize,
    },
    /// Catalog headings were merged into the authorities records name.
    HeadingsLinked {
        /// How many headings.
        links: usize,
        /// The Works whose links changed, each once.
        works: Vec<WorkId>,
    },
    /// A Hub became a series: its Works, which have new versions, left it.
    HubTurnedSeries {
        /// The deleted Hub.
        hub: HubId,
        /// Its Works, in the order of the command.
        works: Vec<WorkId>,
    },
    /// A record was added.
    Record {
        /// The new Work.
        work: WorkId,
        /// Its Instance.
        instance: InstanceId,
        /// Its Items, in order.
        items: Vec<ItemId>,
    },
    /// An Item was added.
    Item(ItemId),
    /// A record was imported.
    Imported(ImportOutcome),
    /// A record's description was replaced.
    Replaced(InstanceId),
    /// A Work was edited; it is now at `row_version`.
    WorkUpdated {
        /// The Work.
        work: WorkId,
        /// Its new version.
        row_version: i64,
    },
    /// An Instance was edited; its record is now at `row_version`.
    InstanceUpdated {
        /// The Instance.
        instance: InstanceId,
        /// Its record's new version.
        row_version: i64,
    },
    /// A batch of Items was saved; the record is now at `row_version`.
    ItemsSaved {
        /// The Instance.
        instance: InstanceId,
        /// Its record's new version.
        row_version: i64,
        /// The Items of the batch's rows, in the batch's order.
        items: Vec<ItemId>,
        /// The automatic barcode each row was given, in the batch's order: `None` for a
        /// row that kept its own (docs/specs/catalog/automatic-barcodes.md, item 8).
        automatic: Vec<Option<String>>,
    },
    /// A batch change was made (docs/specs/catalog/batch.md, item 13).
    ItemsChanged {
        /// The Instances whose Items changed, each once.
        instances: Vec<InstanceId>,
        /// Items changed.
        items: usize,
    },
    /// The Items of a list were changed, refused or found gone, each in the list's order
    /// (docs/specs/catalog/item-batches.md, item 9).
    ItemListChanged(Vec<crate::item_list::ListedOutcome>),
    /// What came of each Item taken somewhere, or given back.
    TemporaryPlaces(Vec<crate::temporary_places::TemporaryPlaceOutcome>),
    /// How many records were sent to the search index for their Items' places.
    PlacesInSearch(usize),
    /// The Items of a list were deleted, refused or found gone, by Item number, and the
    /// Instances left without Items deleted or kept when asked (docs/specs/catalog/
    /// item-batches.md, items 26 and 31).
    ItemsDeleted(crate::item_deletion::DeletedList),
    /// An entity came back from the bin, with what came along and what no longer fits
    /// (docs/specs/catalog/record-bin.md, item 13).
    Restored(crate::record_bin::Restored),
    /// The title is off the list of the ones that wait for cataloging.
    CatalogingFinished(InstanceId),
    /// The minimal record of the desk is off the cataloger's list.
    DeskRecordReviewed(InstanceId),
    /// What a deletion had in the bin went for good (docs/specs/catalog/record-bin.md, item
    /// 42).
    Purged(crate::record_bin::Purged),
    /// What a save changed went back (docs/specs/catalog/undo.md).
    Undone(crate::undo::Undone),
    /// Two records are one (docs/specs/catalog/record-merge.md).
    Merged(crate::record_merge::Merged),
    /// A merged record is two again (docs/specs/catalog/record-merge.md, item 15).
    Unmerged(crate::record_merge::Unmerged),
    /// A batch of records was opened, or a slice of it ran
    /// (docs/specs/catalog/record-batches.md).
    Batch(crate::record_batches::RecordSlice),
    /// A batch of call numbers was opened, or a slice of it or of its undoing ran
    /// (docs/specs/catalog/call-number.md, section 43).
    CallNumbers(crate::call_batches::CallSlice),
    /// Marks of kept call numbers were made or taken away
    /// (docs/specs/catalog/call-number.md, section 44).
    NumbersKept(crate::kept_numbers::NumbersKept),
    /// What a person said of the spine labels to replace was recorded
    /// (docs/specs/catalog/call-number.md, section 46).
    LabelsTold(crate::spine_labels::LabelsTold),
    /// An import of records has its number, or ended.
    Import(crate::import::register::ImportStep),
    /// A block went to the bin with everything under it.
    BlockDeleted(crate::block_deletion::DeletedBlock),
    /// A saved list changed (docs/specs/catalog/batch.md, item 21).
    SavedListChanged(crate::worklist::SavedListId),
    /// A saved search changed (docs/specs/catalog/advanced-search.md, item 56).
    SavedSearchChanged(crate::saved_searches::SavedSearchId),
    /// A template of a change changed (docs/specs/catalog/record-batches.md, item 43).
    TemplateChanged(crate::record_batches::TemplateId),
    /// Codes were named, counted per table in [`crate::codes::CodeTable::ALL`] order.
    CodesNamed([NamingCount; 4]),
    /// A registry changed; the row, when it was created, renamed or given contact data.
    RegistryChanged(Option<RegistryEntry>),
    /// The translation of Koha item types was replaced; how many types it has.
    TypeTranslationsSet(usize),
    /// The statements of an entity were replaced.
    StatementsSet {
        /// The entity.
        subject: EntityRef,
        /// Its new version.
        row_version: i64,
    },
    /// An agent was edited; it is now at `row_version`, and its records were given new
    /// versions.
    AgentUpdated {
        /// The agent.
        agent: AgentId,
        /// Its new version.
        row_version: i64,
    },
    /// A subject was edited; it is now at `row_version`, and its records were given new
    /// versions.
    SubjectUpdated {
        /// The subject.
        subject: SubjectId,
        /// Its new version.
        row_version: i64,
    },
    /// What a reading of the shelf did and found.
    Inventory(Box<crate::inventory::InventoryReport>),
    /// An Instance was added to a Work.
    InstanceAdded {
        /// The Work.
        work: WorkId,
        /// The new Instance.
        instance: InstanceId,
    },
    /// A Work was added with no Instance.
    WorkAdded {
        /// The Work.
        work: WorkId,
    },
    /// A Work was added as another expression in a Hub.
    ExpressionAdded {
        /// The Hub, new or the stored Work's.
        hub: HubId,
        /// The Hub's title, which places its family in the listing.
        hub_title: String,
        /// The new Work.
        work: WorkId,
        /// Its Instance.
        instance: InstanceId,
    },
}

/// A heading that would create an authority.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewHeading {
    /// Whether it is a subject's; a contributor's otherwise.
    pub subject: bool,
    /// Its place among the contributors or the subjects sent, from 0.
    pub row: usize,
    /// The heading, as typed.
    pub heading: String,
}

/// Why a catalog command was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CatalogRefusal {
    /// The identifier needs another review before it can change.
    #[error("identifier review conflict")]
    IdentifierConflict,
    /// Headings of no authority, where the library has who catalogs choose one it has
    /// (docs/specs/catalog/quality-rules.md, item 37).
    #[error("{} headings are not in the catalog", .0.len())]
    HeadingsNotInCatalog(Vec<NewHeading>),
    /// Host entries that cannot be stored, all of them (docs/specs/catalog/
    /// parts-and-host.md, item 4).
    #[error("{} host entries were refused", .0.len())]
    Hosts(Vec<crate::host_editing::HostRefusal>),
    /// The reviewed target is ambiguous, inconsistent or has changed.
    #[error("import requires review: {0}")]
    ImportConflict(String),
    /// No branch has this code.
    #[error("unknown branch `{0}`")]
    UnknownBranch(String),
    /// No circulation policy has this Koha item type code at the MARC edge.
    #[error("unknown item type `{0}`")]
    UnknownItemType(String),
    /// No Instance has this id.
    #[error("unknown instance {}", .0.0)]
    UnknownInstance(InstanceId),
    /// No Hub has this id.
    #[error("unknown hub {}", .0.0)]
    UnknownHub(HubId),
    /// No Work has this id.
    #[error("unknown work {}", .0.0)]
    UnknownWork(WorkId),
    /// Another Item has this barcode.
    #[error("barcode `{0}` is already in use")]
    BarcodeTaken(String),
    /// A code or name of `catalog.name_codes` is empty or too long; the position.
    #[error("code {0} of the list is empty or too long")]
    BadCodeName(usize),
    /// A registry change was refused.
    #[error("registry change refused: {0:?}")]
    Registry(RegistryRefusal),
    /// A statement breaks a rule of the ontology.
    #[error("{0}")]
    BadStatement(StatementRefusal),
    /// No Hub, Work, Instance or Item has this id.
    #[error("unknown {:?} {}", .0.entity, .0.id)]
    UnknownEntity(EntityRef),
    /// Cells of an Item batch that cannot be stored, all of them.
    #[error("{} cells of the item batch were refused", .0.len())]
    ItemRows(Vec<RowRefusal>),
    /// Items a batch change cannot make, all of them (docs/specs/catalog/batch.md,
    /// item 11).
    #[error("{} items of the batch change were refused", .0.len())]
    BatchItems(Vec<crate::batch::ItemRefusal>),
    /// A change of the Items of a list was refused whole
    /// (docs/specs/catalog/item-batches.md, items 4 and 8).
    #[error("item list change refused: {0}")]
    ItemList(crate::item_list::ListRefusal),
    /// Nothing was taken anywhere (docs/specs/catalog/temporary-places.md, item 8).
    #[error("temporary place refused: {0}")]
    TemporaryPlace(crate::temporary_places::TemporaryPlaceRefusal),
    /// Nothing came back from the bin (docs/specs/catalog/record-bin.md, item 16).
    #[error("restore refused: {0}")]
    Restore(crate::record_bin::RestoreRefusal),
    /// The title does not wait for cataloging (docs/specs/catalog/quality-rules.md,
    /// item 28).
    #[error("Instance {} does not wait for cataloging", .0.0)]
    NotWaitingForCataloging(InstanceId),
    /// No minimal record was created or reviewed (docs/specs/circulation/desk-record.md,
    /// items 5 to 8 and 16).
    #[error("minimal record refused: {0}")]
    DeskRecord(crate::desk_record::DeskRecordRefusal),
    /// Nothing of the bin was deleted for good (docs/specs/catalog/record-bin.md, item 43).
    #[error("purge refused: {0}")]
    Purge(crate::record_bin::PurgeRefusal),
    /// Nothing of a save can go back (docs/specs/catalog/undo.md, item 15).
    #[error(transparent)]
    Undo(crate::undo::UndoRefusal),
    /// The records were not merged (docs/specs/catalog/record-merge.md, items 8 to 11).
    #[error("merge refused: {0}")]
    Merge(crate::record_merge::MergeRefusal),
    /// The merge was not undone (docs/specs/catalog/record-merge.md, item 17).
    #[error("undoing the merge refused: {0}")]
    Unmerge(crate::record_merge::UnmergeRefusal),
    /// The batch of records was not opened, or a slice of it did not run
    /// (docs/specs/catalog/record-batches.md, items 4 and 17).
    #[error("batch refused: {0}")]
    Batch(crate::record_batches::RecordBatchRefusal),
    /// A batch of call numbers was refused (docs/specs/catalog/call-number.md, section 43).
    #[error("call numbers refused: {0}")]
    CallNumbers(crate::call_batches::CallBatchRefusal),
    /// No import going on has this number (docs/specs/catalog/undoing-an-import.md, item 5).
    #[error("no import going on has the number {}", .0.0)]
    NotImporting(elzevir_domain::catalog::BatchId),
    /// An import was not undone (docs/specs/catalog/undoing-an-import.md, item 27).
    #[error(transparent)]
    ImportUndo(#[from] crate::import::register::ImportUndoRefusal),
    /// The merge of two authorities was not undone (docs/specs/catalog/authority-merge.md,
    /// item 60).
    #[error("undoing the merge refused: {0}")]
    AuthorityUnmerge(crate::authority_unmerge::AuthorityUnmergeRefusal),
    /// The block was not deleted (docs/specs/catalog/record-bin.md, items 24 to 28).
    #[error("deletion refused: {0}")]
    Deletion(crate::block_deletion::DeletionRefusal),
    /// An inventory without a barcode to read and without the list of the expected Items.
    #[error("the inventory read no barcode")]
    NoBarcodes,
    /// A batch change with nothing to change, or no Instance.
    #[error("the batch change names no change or no instance")]
    NothingToChange,
    /// A batch change reaches more Items than it may.
    #[error("the batch reaches {count} items, more than {max}")]
    TooManyItems {
        /// Items reached.
        count: usize,
        /// Most allowed.
        max: usize,
    },
    /// A change of the saved lists was refused.
    #[error("saved list change refused: {0:?}")]
    SavedList(crate::worklist::SavedListRefusal),
    /// A change of the saved searches was refused.
    #[error("saved search change refused: {0:?}")]
    SavedSearch(crate::saved_searches::SavedSearchRefusal),
    /// A write of a template of a change was refused.
    #[error("template refused: {0}")]
    Template(crate::record_batches::TemplateRefusal),
    /// A native Item failed revalidation in the writer.
    #[error("item {position}{barcode}: {problem}", barcode = barcode_label(.barcode.as_deref()))]
    NativeItem {
        /// One-based item position within the submitted record.
        position: usize,
        /// Exact barcode from the refused row, when supplied.
        barcode: Option<String>,
        /// The refused field or condition.
        problem: NativeItemProblem,
    },
    /// Native items cannot carry an original MARC blob.
    #[error("a native record cannot carry a MARC source")]
    NativeItemSource,
    /// No agent has this id.
    #[error("unknown agent {}", .0.0)]
    UnknownAgent(AgentId),
    /// Another agent of the same kind has this heading; joining them is a merge
    /// (docs/specs/catalog/authority-merge.md, item 15).
    #[error("agent {} is already named `{heading}`", .other.0)]
    AgentHeadingTaken {
        /// The heading asked for.
        heading: String,
        /// The agent that has it.
        other: AgentId,
    },
    /// No subject has this id.
    #[error("unknown subject {}", .0.0)]
    UnknownSubject(SubjectId),
    /// No Item has this id.
    #[error("unknown item {}", .0.0)]
    UnknownItem(ItemId),
    /// The Item already belongs to this Instance.
    #[error("the item already belongs to instance {}", .0.0)]
    ItemAlreadyThere(InstanceId),
    /// The Instance already belongs to this Work.
    #[error("the instance already belongs to work {}", .0.0)]
    InstanceAlreadyThere(WorkId),
    /// The Work is already in this Hub, or in none.
    #[error("the work is already there")]
    WorkAlreadyThere,
    /// Another block links to this Hub, so it cannot be removed.
    #[error("another block links to hub {}", .0.0)]
    HubStillNamed(HubId),
    /// One of the two has a book of a partner library, which is not mixed with ours
    /// (docs/specs/circulation/interlibrary-loan.md, item 33).
    #[error("the book of a partner library stays in its own record")]
    OfPartner,
    /// Another Work relates to this Work, so it cannot be removed.
    #[error("another work relates to work {}", .0.0)]
    WorkStillRelated(WorkId),
    /// Another subject of the same kind and thesaurus has this heading; joining them is a
    /// merge (docs/specs/catalog/authority-merge.md, item 15).
    #[error("subject {} is already headed `{heading}`", .other.0)]
    SubjectHeadingTaken {
        /// The heading asked for.
        heading: String,
        /// The subject that has it.
        other: SubjectId,
    },
    /// A variant form written is the name of another authority of the same class: they are
    /// two, or they are to be merged (docs/specs/catalog/authorities.md, item 107).
    #[error("`{heading}` is the name of another authority")]
    VariantIsAnAuthority {
        /// The variant form.
        heading: String,
        /// The authority with that name.
        other: crate::authority_unlink::LinkedAuthority,
    },
    /// An authority was to be related to itself.
    #[error("an authority is not related to itself")]
    RelatedToItself,
    /// The two authorities have a relation already, and have only one
    /// (docs/specs/catalog/authorities.md, item 121).
    #[error("the two authorities are related already")]
    AlreadyRelated(elzevir_domain::authority_relation::AuthorityRelation),
    /// The relation would put an authority above itself: the way from it back to it.
    #[error("that closes a circle: {}", .0.join(" > "))]
    RelationCircle(Vec<String>),
    /// The library wrote no such relation of the two.
    #[error("the two authorities have no such relation")]
    NotRelated,
    /// The authority has as many relations as the library may write.
    #[error("an authority has at most {0} relations")]
    TooManyRelations(usize),
    /// An authority to delete orders others (item 122).
    #[error("`{0}` has relations with other authorities")]
    AuthorityHasRelations(String),
    /// The order of a title was asked to start where none of its words does.
    #[error("no word of the title starts after {0} characters")]
    NotAWordOfTheTitle(u8),
    /// A search-only term is already a name of the authority, which the search finds.
    #[error("the search-only term `{term}` is already the name `{name}` of the authority")]
    SearchTermIsAName {
        /// The term asked for.
        term: String,
        /// The heading or variant form it repeats.
        name: String,
    },
    /// What was typed is no identifier of a dataset, or its number is misspelt.
    #[error("`{0}` is not an identifier")]
    NotAnIdentifier(String),
    /// The new heading has a different number of subdivisions than the typed ones the
    /// subject keeps; they are changed in the Work's form.
    #[error("the heading `{0}` does not keep the subject's subdivisions")]
    SubdivisionsChanged(String),
    /// The edit of an authority would change another number of Works than the editor was
    /// told.
    #[error("the edit was to change {read} Works and would change {current}")]
    ReachChanged {
        /// The Works the editor was told.
        read: usize,
        /// The Works the edit would change now.
        current: usize,
    },
    /// The Work does not name the authority being unlinked.
    #[error("work {} does not name this authority", .0.0)]
    NotLinked(WorkId),
    /// An unlink named no Work.
    #[error("no work to unlink the authority from")]
    NothingToUnlink,
    /// The name typed for one Work is the authority's own.
    #[error("the authority is already named `{0}`")]
    SameName(String),
    /// More than one other authority has the name typed for one Work.
    #[error("more than one authority is named `{0}`")]
    SeveralNamed(String),
    /// A merge named the same authority twice.
    #[error("an authority cannot be merged into itself")]
    MergeIntoItself,
    /// A merge named authorities of different kinds.
    #[error("only authorities of the same kind can be merged")]
    MergeKindDiffers,
    /// A Work names an authority sent to be deleted, by its heading.
    #[error("`{0}` is in use by a work")]
    AuthorityInUse(String),
    /// An authority record keeps an authority sent to be deleted, by its heading.
    #[error("`{0}` has an authority record")]
    AuthorityHasRecord(String),
    /// A heading to link gained an authority record, or the authority it goes into lost
    /// its own, since the plan was read; by the heading.
    #[error("`{0}` changed since the plan was read")]
    LinkTargetChanged(String),
    /// The Works sent are not the Hub's Works any more.
    #[error("the works of hub {} changed; reload", .0.0)]
    HubWorksChanged(HubId),
    /// The Work already has this authority in this role.
    #[error("the work already names `{0}` in this role")]
    AlreadyLinked(String),
    /// Someone changed the row after the editor read it.
    #[error("changed by someone else (version {current}, edit read {read}); reload")]
    Stale {
        /// The version the edit was read at.
        read: i64,
        /// The version stored now.
        current: i64,
    },
}

fn barcode_label(barcode: Option<&str>) -> String {
    barcode.map_or_else(String::new, |code| format!(" (barcode {code:?})"))
}

/// Who took part in a Work, and in what.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contributor {
    /// Person, organization, meeting or family.
    pub kind: AgentKind,
    /// The heading.
    pub name: String,
    /// The code of the role, as the record gives it; none when it gives no role.
    pub role: Option<String>,
    /// The term of the role, as the record writes it.
    pub role_term: Option<String>,
}

impl Contributor {
    /// A contributor whose record gives no role.
    #[must_use]
    pub const fn new(kind: AgentKind, name: String) -> Self {
        Self {
            kind,
            name,
            role: None,
            role_term: None,
        }
    }
}

/// An Instance as the catalog shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceView {
    /// The Instance.
    pub id: InstanceId,
    /// The record's version: it grows whenever the Instance, its Work or its Items
    /// change. An Instance edit names it.
    pub version: i64,
    /// Its Work.
    pub work: WorkId,
    /// The Work's version: it grows whenever the Work changes. A Work edit names it.
    pub work_version: i64,
    /// The Work's preferred title.
    pub work_title: String,
    /// Where the Work's title stands in a list, without its initial article
    /// ([title order](../../../docs/specs/catalog/title-order.md)).
    pub title_key: String,
    /// The Work's Hub, if any.
    pub hub: Option<HubId>,
    /// The content and carrier its description gives.
    pub material: Material,
    /// Relations from the Work to other Works, in order.
    pub relations: Vec<(WorkRelationKind, WorkId)>,
    /// The Instance's title.
    pub title: String,
    /// The other titles of the Work and of the Instance (variant, parallel, abbreviated),
    /// each as its main title and subtitle.
    pub other_titles: Vec<String>,
    /// The titles it is also looked for by: its Hub's, which the original title of a
    /// translation names, those of the resources the Work continues or that continue it, and
    /// those of its original, its other editions and related works (search.md, item 2).
    pub chain_titles: Vec<String>,
    /// The Instance's series statement, as transcribed.
    pub series: Option<String>,
    /// The titles of the series the Work belongs to (`bf:relation` of relationship
    /// `series`), in order.
    pub series_titles: Vec<String>,
    /// The edition statement, as written.
    pub edition: Option<String>,
    /// The extent, as written.
    pub extent: Option<String>,
    /// Place of publication, as written.
    pub place: Option<String>,
    /// Publisher.
    pub publisher: Option<String>,
    /// Date of publication.
    pub date: Option<String>,
    /// The Work's classification number, such as a DDC number.
    pub classification: Option<String>,
    /// The Work's summary.
    pub summary: Option<String>,
    /// The Work's target audience.
    pub audience: Option<String>,
    /// The codes of the Work's coded target audiences (`maudience`), in order.
    pub audience_codes: Vec<String>,
    /// The codes of the Work's supplementary contents (`msupplcont`), in order.
    pub supplements: Vec<String>,
    /// The codes of the languages of the Work's original (`041 $h`), in order.
    pub original_languages: Vec<String>,
    /// The labels of the Work's genres and forms, in order.
    pub genres: Vec<String>,
    /// The contributors, in order: the first is the main one.
    pub contributors: Vec<Contributor>,
    /// Subject headings with their kind, in order.
    pub subjects: Vec<(SubjectKind, String)>,
    /// The variant forms of its contributors' agents, which search finds as contributors
    /// (docs/specs/catalog/authority-merge.md, item 9).
    pub contributor_variants: Vec<String>,
    /// The variant forms of its subjects, which search finds as subjects (item 9).
    pub subject_variants: Vec<String>,
    /// Identifiers, in order.
    pub identifiers: Vec<(IdentifierKind, String)>,
    /// Its cancelled and wrong numbers, in order, which are no identifiers of it
    /// (docs/specs/catalog/cancelled-numbers.md, item 1).
    pub cancelled_numbers: Vec<(IdentifierKind, String)>,
    /// Notes with their kind, in order.
    pub notes: Vec<(NoteKind, String)>,
    /// The notes with a type from the `mnotetype` list, of the Work and of the Instance, but
    /// the ones that are the staff's.
    pub typed_notes: Vec<crate::description::TypedNote>,
    /// What warns the reader of the content (docs/specs/catalog/editing.md, item 69).
    pub content_warnings: Vec<String>,
    /// The Work's summaries after the first, in order.
    pub other_summaries: Vec<String>,
    /// The physical description, as ISBD writes it.
    pub physical: Option<String>,
    /// What the OPAC shows under "More details" (docs/specs/opac/search-and-record.md,
    /// item 7b).
    pub details: Vec<crate::description::PublicDetail>,
    /// Language codes, in order.
    pub languages: Vec<String>,
    /// The titles and numbers of its hosts, which search finds it by
    /// (docs/specs/catalog/parts-and-host.md, item 25).
    pub hosts: crate::host_view::IndexedHosts,
    /// The Instance's electronic locations, in order (docs/specs/opac/search-and-record.md,
    /// item 22).
    pub electronic_locations: Vec<crate::description::ElectronicLocation>,
    /// Hidden from the public catalogue by its own flag, which the staff edits and MARC
    /// carries. The public asks [`InstanceView::is_public`].
    pub opac_hidden: bool,
    /// Hidden from the public catalogue because the rules hide every Item it has
    /// (docs/specs/catalog/opac-visibility.md, item 10).
    pub hidden_by_rule: bool,
    /// Where the cover it shows comes from, if it has one from a source: a kept main
    /// cover, or else an outside address (docs/specs/opac/cover-carousel.md, item 1).
    pub cover: Option<crate::carousel::CoverOrigin>,
}

impl InstanceView {
    /// Whether the public sees this Instance: neither its flag nor a rule hides it
    /// (docs/specs/catalog/opac-visibility.md, item 9).
    #[must_use]
    pub const fn is_public(&self) -> bool {
        self.is_seen(OpacSight::Public)
    }

    /// Whether `sight` sees this Instance in the OPAC (docs/specs/catalog/
    /// opac-visibility.md, item 26).
    #[must_use]
    pub const fn is_seen(&self, sight: OpacSight) -> bool {
        sight.sees_instance(Hiding::of(self.opac_hidden, self.hidden_by_rule))
    }
}

/// Until when an Item is on loan (docs/specs/catalog/listing.md, item 6a).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LoanedUntil {
    /// The day it is due.
    Day(Date),
    /// The day kept cannot be read. It is on loan all the same.
    Unread,
}

impl LoanedUntil {
    /// The day it is due, when it can be read.
    #[must_use]
    pub const fn day(self) -> Option<Date> {
        match self {
            Self::Day(day) => Some(day),
            Self::Unread => None,
        }
    }
}

/// An Item as the catalog shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemView {
    /// The Item.
    pub id: ItemId,
    /// Barcode.
    pub barcode: Option<String>,
    /// Inventory number (tombo).
    pub inventory_number: Option<String>,
    /// Home branch.
    pub home_branch: BranchId,
    /// The branch it is at now, or was lent from.
    pub holding_branch: BranchId,
    /// Circulation policy.
    pub policy: PolicyId,
    /// Call number.
    pub call_number: Option<String>,
    /// Shelving place.
    pub location: Option<SublocationId>,
    /// Collection.
    pub collection: Option<CollectionId>,
    /// Circulation status numbers.
    pub status: ItemStatus,
    /// Until when it is on loan, while it is; never who has it.
    pub due: Option<LoanedUntil>,
    /// Whether it is in transit or on the hold shelf.
    pub movement: Movement,
    /// The acquisition date as recorded (`952 $d`), read by
    /// [`acquisition_day`](crate::search::acquisition_day).
    pub acquired_on: Option<String>,
    /// How the library came to have it, when that is known
    /// (docs/specs/acquisitions/gifts.md, item 24).
    pub source: Option<ItemSource>,
    /// Hidden from the public by a rule (docs/specs/catalog/opac-visibility.md, item 8).
    pub opac_hidden: bool,
    /// What the courses change about it, each on its days
    /// (docs/specs/circulation/course-reserves.md, item 23).
    pub courses: Vec<CourseRule>,
    /// Where the staff took it, each on its days
    /// (docs/specs/catalog/temporary-places.md, item 12).
    pub taken: Vec<TemporaryPlace>,
}

impl ItemView {
    /// The location where the search finds it: the temporary one the index was told of
    /// (docs/specs/catalog/temporary-places.md, item 14), or its own.
    #[must_use]
    pub fn searched_location(&self) -> Option<SublocationId> {
        let taken = self.taken.iter().find(|place| place.in_search);
        taken.map(|place| place.location).or(self.location)
    }

    /// Puts in place of its own location and collection the ones where it stands on `today`,
    /// for a page that says where to find it.
    pub fn stand_on(&mut self, today: Date) {
        (self.location, self.collection) = place_on(
            (self.location, self.collection),
            &self.courses,
            &self.taken,
            today,
        );
    }

    /// Every status the Item has now, as the staff's item status facet names them
    /// (docs/specs/catalog/advanced-search.md, item 45): each status number that is set,
    /// and on loan, in transit or on the hold shelf; none when it can be lent.
    ///
    /// Koha: `catalogue/itemsearch.pl` filters each of `onloan`, `itemlost`, `withdrawn`,
    /// `damaged` and `notforloan` on its own, so a damaged Item on loan is both.
    #[must_use]
    pub fn statuses(&self) -> Vec<&'static str> {
        let status = self.status_shown();
        let movement = match self.movement {
            Movement::Shelved | Movement::InKit => None,
            Movement::InTransit => Some("in_transit"),
            Movement::OnHoldShelf => Some("on_hold_shelf"),
        };
        [
            (self.due.is_some()).then_some("on_loan"),
            movement,
            (status.lost != 0).then_some("lost"),
            (status.withdrawn != 0).then_some("withdrawn"),
            (status.damaged != 0).then_some("damaged"),
            (status.restricted != 0).then_some("restricted"),
            (status.not_for_loan != 0).then_some("not_for_loan"),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    /// Its status numbers as they are shown: one kept in a kit reads as not for loan, and its
    /// own number is left alone (docs/specs/circulation/kits.md, item 17).
    #[must_use]
    pub const fn status_shown(&self) -> ItemStatus {
        let mut status = self.status;
        if status.not_for_loan == 0 && matches!(self.movement, Movement::InKit) {
            status.not_for_loan = 1;
        }
        status
    }

    /// What the public catalog knows of its availability.
    #[must_use]
    pub const fn state(&self) -> ItemState {
        ItemState {
            status: self.status,
            on_loan: self.due.is_some(),
            movement: self.movement,
        }
    }

    /// The signal shown (docs/specs/catalog/listing.md, item 6): on loan wins over
    /// everything, because the loan keeps the status; then withdrawn, lost or damaged;
    /// then the hold shelf and transit, because the Item is not on its shelf; then not for
    /// loan.
    #[must_use]
    pub const fn signal(&self) -> ShelfSignal {
        if self.due.is_some() {
            return ShelfSignal::OnLoan;
        }
        let status = self.status_shown().signal();
        match (status, self.movement) {
            (ShelfSignal::Withdrawn | ShelfSignal::OutOfCirculation, _)
            | (_, Movement::Shelved | Movement::InKit) => status,
            (_, Movement::OnHoldShelf) => ShelfSignal::OnHold,
            (_, Movement::InTransit) => ShelfSignal::InTransit,
        }
    }
}

/// One row of a registry an Item refers to, with the name people read
/// (docs/specs/catalog/items.md, item 29).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named<Id> {
    /// The row.
    pub id: Id,
    /// Its name.
    pub name: String,
}

/// A shelving place or a collection: a row of a branch's list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place<Id> {
    /// The row.
    pub id: Id,
    /// The branch it belongs to.
    pub branch: BranchId,
    /// Its name.
    pub name: String,
}

/// The registries an Item refers to, each in name order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CodeLists {
    /// Branches.
    pub branches: Vec<Named<BranchId>>,
    /// The contact data of each branch that has some.
    pub contacts: Vec<(BranchId, BranchContact)>,
    /// The barcode prefix of each branch that has one, in branch name order
    /// (docs/specs/catalog/automatic-barcodes.md, item 6).
    pub barcode_prefixes: Vec<(BranchId, BarcodePrefix)>,
    /// The network of each branch that has one
    /// (docs/specs/operations/staff-profiles.md, item 57).
    pub work_networks: BTreeMap<BranchId, WorkNetwork>,
    /// The address each branch that has one reads the messages about requests to other
    /// libraries at (docs/specs/circulation/interlibrary-loan.md, item 99).
    pub requests_mails: BTreeMap<BranchId, String>,
    /// The branches marked for who enrols on the OPAC to choose; none marked, any
    /// (docs/specs/opac/patron-account.md, item 35).
    pub registration_branches: BTreeSet<BranchId>,
    /// Where the new Items of each branch that chose a shelving place start
    /// (docs/specs/catalog/items.md, item 44).
    pub new_item_places: BTreeMap<BranchId, SublocationId>,
    /// The "not for loan" statuses whose Items are read at the library
    /// (docs/specs/opac/search-and-record.md, item 4a).
    pub read_here: Vec<i64>,
    /// The branches the public does not see (docs/specs/opac/branches.md, item 11).
    pub not_public: BTreeSet<BranchId>,
    /// The branches where no hold is picked up (docs/specs/circulation/holds.md, item 5b).
    pub without_pickup: BTreeSet<BranchId>,
    /// The groups of branches, by name (docs/specs/operations/branch-groups.md).
    pub groups: Vec<crate::branch_groups::StoredGroup>,
    /// Circulation policies.
    pub policies: Vec<Named<PolicyId>>,
    /// The policies of the types Koha lent no Item of, filled by
    /// [`CatalogReader::codes_for_new_items`] alone (docs/specs/catalog/items.md, item 48).
    pub not_lent_in_koha: BTreeSet<PolicyId>,
    /// Shelving places of every branch.
    pub locations: Vec<Place<SublocationId>>,
    /// Collections of every branch.
    pub collections: Vec<Place<CollectionId>>,
    /// The Koha codes of the MARC edge, each with the name of the branch, shelving place,
    /// collection or circulation policy it stands for (bibframe-completo.md, items 23b
    /// and 23c).
    pub edge: Vec<NamedCode>,
    /// The names of the digital collections a search shown counts or filters, read from
    /// the repository by the screen that shows them (docs/specs/repository/deposit.md,
    /// stage 5, item 22); empty where no screen asked.
    pub digital_collections: BTreeMap<DigitalCollectionId, String>,
}

impl CodeLists {
    /// Whether an Item in this state is there to be read at the library: nothing but a "not
    /// for loan" status that says so keeps it from being lent (search-and-record.md, item
    /// 4a).
    #[must_use]
    pub fn is_read_here(&self, state: &ItemState) -> bool {
        let kept = state.status.not_for_loan;
        let lent = ItemState {
            status: ItemStatus {
                not_for_loan: 0,
                ..state.status
            },
            ..*state
        };
        kept != 0 && self.read_here.contains(&kept) && lent.is_available()
    }

    /// The name of a branch.
    #[must_use]
    pub fn branch(&self, id: BranchId) -> &str {
        self.branches
            .iter()
            .find(|entry| entry.id == id)
            .map_or("", |entry| entry.name.as_str())
    }

    /// The branches the public sees, in name order.
    pub fn public_branches(&self) -> impl Iterator<Item = &Named<BranchId>> {
        self.branches
            .iter()
            .filter(|branch| !self.not_public.contains(&branch.id))
    }

    /// The branches where holds are picked up, in name order.
    pub fn pickup_branches(&self) -> impl Iterator<Item = &Named<BranchId>> {
        self.branches
            .iter()
            .filter(|branch| !self.without_pickup.contains(&branch.id))
    }

    /// The name of a circulation policy.
    #[must_use]
    pub fn policy(&self, id: PolicyId) -> &str {
        self.policies
            .iter()
            .find(|entry| entry.id == id)
            .map_or("", |entry| entry.name.as_str())
    }

    /// The name of a shelving place.
    #[must_use]
    pub fn location(&self, id: SublocationId) -> &str {
        self.locations
            .iter()
            .find(|entry| entry.id == id)
            .map_or("", |entry| entry.name.as_str())
    }

    /// The name of a collection.
    #[must_use]
    pub fn collection(&self, id: CollectionId) -> &str {
        self.collections
            .iter()
            .find(|entry| entry.id == id)
            .map_or("", |entry| entry.name.as_str())
    }

    /// The name of what a Koha code of the edge stands for; the text itself when no row
    /// has the code, since the edge writes the name of a row without one.
    #[must_use]
    pub fn edge_name<'a>(&'a self, table: CodeTable, code: &'a str) -> &'a str {
        self.edge
            .iter()
            .find(|entry| entry.table == table && entry.code == code)
            .map_or(code, |entry| entry.name.as_str())
    }
}

/// An Item as the list of results reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CopyNow {
    /// Its Instance.
    pub instance: InstanceId,
    /// The branch it belongs to.
    pub home: BranchId,
    /// The branch it is at now.
    pub holding: BranchId,
    /// Its status.
    pub state: ItemState,
}

/// Port: reading the catalog.
pub trait CatalogReader: Send + Sync {
    /// One Instance, or `None`.
    ///
    /// # Errors
    ///
    /// When storage fails or holds a value this build does not understand.
    fn instance(&self, id: InstanceId) -> Result<Option<InstanceView>, CatalogReadError>;

    /// Whether `id` left the catalog while the OPAC showed it, so that its address says it
    /// was withdrawn (docs/specs/catalog/record-bin.md, item 57). One hidden from the OPAC
    /// when it was deleted, one that came back and one that never was are not.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn withdrawn(&self, id: InstanceId) -> Result<bool, CatalogReadError>;

    /// The Instance that stands for the number `id`: the one it was merged into, through as
    /// many merges as there were, or itself (docs/specs/catalog/record-merge.md, item 39).
    /// It may be gone from the catalog, or never have been there.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn standing(&self, id: InstanceId) -> Result<InstanceId, CatalogReadError>;

    /// The Items of an Instance, in creation order.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn items(&self, instance: InstanceId) -> Result<Vec<ItemView>, CatalogReadError>;

    /// The content warnings of those of `instances` that have one, for the rows of a list
    /// (docs/specs/catalog/editing.md, item 69).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn content_warnings(
        &self,
        instances: &[InstanceId],
    ) -> Result<BTreeMap<InstanceId, Vec<String>>, CatalogReadError> {
        let _ = instances;
        Ok(BTreeMap::new())
    }

    /// The public and the staff note of each Item of an Instance that has either
    /// (docs/specs/catalog/item-batches.md, item 19). The public pages show the public note
    /// only. A catalog without Item notes has none.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn item_notes(
        &self,
        instance: InstanceId,
    ) -> Result<BTreeMap<ItemId, ItemNotes>, CatalogReadError> {
        let _ = instance;
        Ok(BTreeMap::new())
    }

    /// The web address of each Item of an Instance that has one of its own
    /// (docs/specs/catalog/items.md, item 53). A catalog without them has none.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn item_addresses(
        &self,
        instance: InstanceId,
    ) -> Result<BTreeMap<ItemId, String>, CatalogReadError> {
        let _ = instance;
        Ok(BTreeMap::new())
    }

    /// The version of an Instance's record: it grows whenever the Instance, its Work or its
    /// Items change, so a page rendered for one version is valid until the next. `None` if
    /// the Instance does not exist or the public does not see it: a rule hides a record
    /// without moving its version (docs/specs/catalog/opac-visibility.md, item 9).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn public_version(&self, id: InstanceId) -> Result<Option<i64>, CatalogReadError>;

    /// A Work's preferred title, or `None` when no Work has this id.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn work_title(&self, id: WorkId) -> Result<Option<String>, CatalogReadError>;

    /// The status of every Item of these Instances that `sight` sees, in one read, for a
    /// page of the OPAC's results.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn item_statuses(
        &self,
        instances: &[InstanceId],
        sight: OpacSight,
    ) -> Result<Vec<CopyNow>, CatalogReadError>;

    /// The address that opens each of `instances` online: its first electronic location
    /// that gives online access ([`crate::description::ElectronicLocation::gives_online_access`]).
    /// An Instance without one is left out. One read for all of them
    /// (docs/specs/opac/search-and-record.md, items 4 and 24).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn online_access(
        &self,
        instances: &[InstanceId],
    ) -> Result<BTreeMap<InstanceId, String>, CatalogReadError>;

    /// The code tables, for showing names in place of codes.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn codes(&self) -> Result<CodeLists, CatalogReadError>;

    /// The same lists for a screen that makes Items, with the types Koha lent none of
    /// (docs/specs/catalog/items.md, item 48).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn codes_for_new_items(&self) -> Result<CodeLists, CatalogReadError> {
        self.codes()
    }

    /// The Instance the switch from Koha brought from `biblionumber`, for Koha's record
    /// addresses (docs/specs/catalog/advanced-search.md, item 52). A catalog that never
    /// switched from Koha has none.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn koha_instance(&self, biblionumber: u64) -> Result<Option<InstanceId>, CatalogReadError> {
        let _ = biblionumber;
        Ok(None)
    }

    /// The places the switch brought from Koha's branch, location and collection codes,
    /// for Koha's search addresses (item 51). A catalog that never switched has none.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn koha_places(&self) -> Result<crate::koha_addresses::KohaPlaces, CatalogReadError> {
        Ok(crate::koha_addresses::KohaPlaces::default())
    }

    /// An Item as the move dialog shows it (docs/specs/catalog/moving.md, item 12).
    /// `None` when there is no such Item.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn moving_item(
        &self,
        id: ItemId,
    ) -> Result<Option<crate::item_move::MovingItem>, CatalogReadError>;

    /// An Instance as the move dialog shows it (docs/specs/catalog/moving.md, item 25).
    /// `None` when there is no such Instance.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn moving_instance(
        &self,
        id: InstanceId,
    ) -> Result<Option<crate::instance_move::MovingInstance>, CatalogReadError>;

    /// A Work as the dialog that moves it shows it (docs/specs/catalog/moving.md, item 42).
    /// `None` when there is no such Work.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn moving_work(
        &self,
        id: WorkId,
    ) -> Result<Option<crate::work_move::MovingWork>, CatalogReadError>;

    /// What deleting a Hub, a Work or an Instance would take, and what stands in the way
    /// (docs/specs/catalog/record-bin.md, items 24 to 28). `None` when it is not in the
    /// catalog, or is an Item.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn deletion_preview(
        &self,
        block: EntityRef,
    ) -> Result<Option<crate::block_deletion::DeletionPreview>, CatalogReadError>;

    /// The two blocks side by side, and what merging `absorbed` into `kept` would move
    /// (docs/specs/catalog/record-merge.md, section 8). `None` when one of them is not in
    /// the catalog, when they are not of one level, or when they are Items.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn merge_preview(
        &self,
        kept: EntityRef,
        absorbed: EntityRef,
    ) -> Result<Option<crate::record_merge::MergePreview>, CatalogReadError>;

    /// A page of the deletions that still have something in the bin
    /// (docs/specs/catalog/record-bin.md, item 35).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn deletions(
        &self,
        query: &crate::bin_listing::BinQuery,
    ) -> Result<crate::bin_listing::BinPage, CatalogReadError>;

    /// The deletions with something in the bin that can be purged, deleted on `until` or
    /// before, the oldest first, by their entries in the audit log
    /// (docs/specs/catalog/record-bin.md, item 52).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn past_deletions(&self, until: Date) -> Result<Vec<i64>, CatalogReadError>;

    /// What is left in the bin of one deletion, by its entry in the audit log
    /// (docs/specs/catalog/record-bin.md, item 38). `None` when nothing is.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn deletion(
        &self,
        deletion: i64,
    ) -> Result<Option<crate::bin_listing::BinDeletion>, CatalogReadError>;

    /// What was kept of a block deleted before the bin kept images
    /// (docs/specs/catalog/record-bin.md, item 65). `None` when it is not one in the bin.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn described(
        &self,
        block: EntityRef,
    ) -> Result<Option<crate::bin_listing::DescribedBlock>, CatalogReadError>;

    /// A Hub as the series dialog shows it (docs/specs/catalog/series.md, item 5). `None`
    /// when there is no such Hub.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn series_hub(
        &self,
        id: HubId,
    ) -> Result<Option<crate::hub_series::SeriesHub>, CatalogReadError>;

    /// A Work as the move dialog names it (item 25). `None` when there is no such Work.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn move_work(
        &self,
        id: WorkId,
    ) -> Result<Option<crate::instance_move::MoveWork>, CatalogReadError>;

    /// The `limit` Instances catalogued last, newest first, leaving out those hidden from
    /// the OPAC (docs/specs/opac/search-and-record.md, home page).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn recent_instances(&self, limit: usize) -> Result<Vec<RecentInstance>, CatalogReadError>;
}

/// What the OPAC home shows of an Instance catalogued recently.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentInstance {
    /// The Instance.
    pub id: InstanceId,
    /// Its title.
    pub title: String,
    /// The first contributor of its Work, if any.
    pub contributor: Option<String>,
    /// Its date of publication.
    pub date: Option<String>,
    /// The call number of its first Item that has one, or else the Work's classification.
    pub call_number: Option<String>,
}

/// The catalog could not be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("cannot read the catalog: {0}")]
pub struct CatalogReadError(pub String);

/// What the tests of other modules build on.
#[cfg(test)]
pub(crate) mod tests_support {
    use super::{InstanceId, InstanceView, Material, WorkId};

    /// An Instance with a title and nothing else.
    pub(crate) fn plain_instance() -> InstanceView {
        InstanceView {
            id: InstanceId(1),
            version: 1,
            work: WorkId(1),
            work_version: 1,
            work_title: "Work".to_owned(),
            title_key: "work".to_owned(),
            hub: None,
            material: Material::default(),
            relations: Vec::new(),
            title: "Title".to_owned(),
            other_titles: Vec::new(),
            chain_titles: Vec::new(),
            series: None,
            series_titles: Vec::new(),
            edition: None,
            extent: None,
            place: None,
            cancelled_numbers: Vec::new(),
            typed_notes: Vec::new(),
            content_warnings: Vec::new(),
            other_summaries: Vec::new(),
            physical: None,
            details: Vec::new(),
            publisher: None,
            date: None,
            classification: None,
            summary: None,
            audience: None,
            genres: Vec::new(),
            audience_codes: Vec::new(),
            supplements: Vec::new(),
            original_languages: Vec::new(),
            contributors: Vec::new(),
            subjects: Vec::new(),
            contributor_variants: Vec::new(),
            subject_variants: Vec::new(),
            identifiers: Vec::new(),
            notes: Vec::new(),
            languages: Vec::new(),
            hosts: crate::host_view::IndexedHosts::default(),
            electronic_locations: Vec::new(),
            opac_hidden: false,
            hidden_by_rule: false,
            cover: None,
        }
    }
}
