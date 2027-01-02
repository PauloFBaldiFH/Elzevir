// SPDX-License-Identifier: GPL-3.0-or-later
//! The image of a Hub, Work, Instance or Item: its whole state in the terms of the model,
//! as versioned JSON, from which it can be restored (ADR 0026, decision 1;
//! docs/specs/catalog/record-bin.md, items 1 to 5).
//!
//! An image never holds the data of a patron: a place in a patron's list is the number of
//! the list.

use elzevir_domain::acquisitions::gift::ItemSource;
use elzevir_domain::catalog::{
    AgentId, AgentKind, BranchId, CollectionId, HubId, InstanceId, ItemId, MatchRule, Money,
    PolicyId, SourceFormat, SubjectId, SubjectKind, SublocationId, WorkId,
};
use elzevir_domain::statement::{Description, EntityKind, EntityRef};
use serde::{Deserialize, Serialize};

use crate::catalog::{
    AuthorityLink, ItemStatus, NamePart, NewIdentifier, NewNote, NewWorkRelation,
};
use crate::gifts::GiftTitleId;

/// The number of the format this build writes. A change that an older build could not
/// read back whole raises it; a new optional member does not.
pub const FORMAT: u32 = 1;

/// The state of one entity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityImage {
    /// A Hub.
    Hub(HubImage),
    /// A Work.
    Work(Box<WorkImage>),
    /// An Instance.
    Instance(Box<InstanceImage>),
    /// An Item.
    Item(Box<ItemImage>),
}

/// Why a kept image cannot be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ImageError {
    /// A newer build wrote it.
    #[error("the image has format {found}, newer than {FORMAT}")]
    Newer {
        /// The format it says.
        found: u32,
    },
    /// It is not an image.
    #[error("the image cannot be read: {0}")]
    Damaged(String),
}

/// The image with its format, as it is kept.
#[derive(Serialize)]
struct Written<'a> {
    format: u32,
    entity: &'a EntityImage,
}

impl EntityImage {
    /// The image as it is kept.
    ///
    /// # Errors
    /// When it cannot be written as JSON.
    pub fn encode(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(&Written {
            format: FORMAT,
            entity: self,
        })
    }

    /// The image `text` holds.
    ///
    /// # Errors
    /// [`ImageError::Newer`] before anything else of a newer format is read, and
    /// [`ImageError::Damaged`].
    pub fn decode(text: &str) -> Result<Self, ImageError> {
        #[derive(Deserialize)]
        struct Format {
            format: u32,
        }
        #[derive(Deserialize)]
        struct Read {
            entity: EntityImage,
        }
        let damaged = |error: serde_json::Error| ImageError::Damaged(error.to_string());
        let Format { format } = serde_json::from_str(text).map_err(damaged)?;
        if format > FORMAT {
            return Err(ImageError::Newer { found: format });
        }
        let Read { entity } = serde_json::from_str(text).map_err(damaged)?;
        Ok(entity)
    }

    /// The entity it is the image of.
    #[must_use]
    pub const fn entity(&self) -> EntityRef {
        let (entity, id) = match self {
            Self::Hub(hub) => (EntityKind::Hub, hub.id.0),
            Self::Work(work) => (EntityKind::Work, work.id.0),
            Self::Instance(instance) => (EntityKind::Instance, instance.id.0),
            Self::Item(item) => (EntityKind::Item, item.id.0),
        };
        EntityRef { entity, id }
    }
}

/// The place of a family in a saved list, which has a name of its own and no other.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedPlace {
    /// The list's name.
    pub list: String,
    /// The order in which the family joined it.
    pub added: i64,
}

/// A Hub.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HubImage {
    /// Its number.
    pub id: HubId,
    /// Its version.
    pub row_version: i64,
    /// Its title.
    pub title: String,
    /// How many characters of the title do not count in order, when it was said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nonsort: Option<u8>,
    /// Its classes and statements.
    pub description: Description,
    /// The saved lists it is in, as the head of its family.
    pub saved_lists: Vec<SavedPlace>,
}

/// An agent as a contribution names it, with what tells it apart if its number was given
/// to another since.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentImage {
    /// Its number.
    pub id: AgentId,
    /// Its class.
    pub kind: AgentKind,
    /// Its heading.
    pub heading: String,
    /// Where each part of the heading after the first starts.
    pub name_parts: Vec<NamePart>,
    /// What tells it apart from another agent of the same heading.
    pub identity: String,
}

/// A contribution of a Work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContributionImage {
    /// The agent.
    pub agent: AgentImage,
    /// The relator code.
    pub role: Option<String>,
    /// The relator term as the record wrote it.
    pub role_term: Option<String>,
    /// Whether it is the main entry.
    pub primary: bool,
    /// The links the record gave the heading.
    pub identifiers: Vec<AuthorityLink>,
}

/// A subject as a Work names it, with what tells it apart if its number was given to
/// another since.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubjectImage {
    /// Its number.
    pub id: SubjectId,
    /// Its class.
    pub kind: SubjectKind,
    /// Its heading.
    pub heading: String,
    /// The thesaurus code.
    pub thesaurus: Option<String>,
    /// What each subdivision names.
    pub subdivisions: Vec<SubjectKind>,
    /// Where each part of the name starts, for a subject that names an agent.
    pub name_parts: Vec<NamePart>,
    /// What tells it apart from another subject of the same heading.
    pub identity: String,
    /// Whether it is an uncontrolled index term.
    pub uncontrolled: bool,
    /// The links the record gave the heading.
    pub identifiers: Vec<AuthorityLink>,
}

/// A Work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkImage {
    /// Its number.
    pub id: WorkId,
    /// Its version.
    pub row_version: i64,
    /// Its title.
    pub title: String,
    /// How many characters of the title do not count in order, when it was said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nonsort: Option<u8>,
    /// Its Hub.
    pub hub: Option<HubId>,
    /// The classification number.
    pub classification: Option<String>,
    /// The code of the classification's scheme.
    pub classification_scheme: Option<String>,
    /// The summary.
    pub summary: Option<String>,
    /// The intended audience.
    pub audience: Option<String>,
    /// The codes of its languages, in order.
    pub languages: Vec<String>,
    /// Its contributions, in order.
    pub contributions: Vec<ContributionImage>,
    /// Its subjects, in order.
    pub subjects: Vec<SubjectImage>,
    /// Its relations to other Works, in order.
    pub relations: Vec<NewWorkRelation>,
    /// Its classes and statements.
    pub description: Description,
    /// The saved lists it is in, as the head of its family.
    pub saved_lists: Vec<SavedPlace>,
    /// The entries of reading lists that ask for any edition of it, by number.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reading_entries: Vec<i64>,
}

/// A key that matches an Instance in an import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchKeyImage {
    /// The rule.
    pub rule: MatchRule,
    /// The key.
    pub key: String,
}

/// The number of an Instance or Item in a system it came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalIdentity {
    /// The installation.
    pub origin: String,
    /// What the number is, such as `koha.biblionumber`.
    pub system: String,
    /// The number.
    pub external_id: String,
}

/// The import that wrote a source row. It is kept whole, because the store deletes an
/// import that ended when its last row goes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportActivity {
    /// The batch.
    pub batch: String,
    /// The selection of the batch.
    pub selection: String,
    /// What was imported.
    pub kind: String,
    /// The origin the operator named.
    pub origin: String,
    /// The digest of the file.
    pub member_sha256: String,
    /// The digest of the recipe.
    pub recipe_sha256: String,
    /// The engine, as JSON.
    pub engine: String,
    /// The staff account that ran it.
    pub staff: Option<i64>,
    /// When it started.
    pub started_at: String,
    /// When it ended.
    pub ended_at: Option<String>,
}

/// A row of a file an Instance came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceRowImage {
    /// The row's identity.
    #[serde(flatten)]
    pub identity: ExternalIdentity,
    /// The digest of the row.
    pub row_sha256: String,
    /// The preserved cells, as JSON.
    pub preserved: String,
    /// The import that brought it.
    pub activity: ImportActivity,
}

/// A picture of a cover: its size in pixels. The bytes are kept beside the image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PictureSize {
    /// The width.
    pub width: i64,
    /// The height.
    pub height: i64,
}

/// A cover of an Instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoverImage {
    /// Its place among the covers.
    pub position: i64,
    /// Where it came from: `local`, `open_library` or `internet_archive`.
    pub source: String,
    /// Its number in Open Library.
    pub open_library_number: Option<i64>,
    /// Its name in the Internet Archive.
    pub archive_identifier: Option<String>,
    /// The type of its picture.
    pub media_type: String,
    /// The picture.
    pub picture: PictureSize,
    /// The thumbnail.
    pub thumbnail: PictureSize,
    /// The staff account that added it.
    pub added_by: Option<i64>,
    /// When, in seconds since 1970.
    pub added_at: i64,
    /// Its sketch, which finds alike covers.
    pub sketch: Option<String>,
}

/// The address of a cover kept outside.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoverLinkImage {
    /// The source.
    pub source: String,
    /// The address.
    pub address: String,
    /// When it was found, in seconds since 1970.
    pub found_at: i64,
    /// Its sketch.
    pub sketch: Option<String>,
}

/// The last time a source was asked for a cover, so that one the library refused is not
/// asked for again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoverAsked {
    /// The ISBN, or the digest of the description, it was asked by.
    pub by: String,
    /// When, in seconds since 1970.
    pub at: i64,
    /// Whether the library refused what was found.
    pub blocked: bool,
}

/// How the original record was read. Its bytes are kept beside the image.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OriginalImage {
    /// Its physical representation.
    pub serialization: String,
    /// The encoding it declared.
    pub declared: String,
    /// The encoding it was read in.
    pub decoded: String,
    /// The family of formats.
    pub family: String,
    /// The installation it came from.
    pub origin: Option<String>,
}

/// The place of an Instance in a library's or a patron's list: never who added it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListPlace {
    /// The list's number.
    pub list: i64,
    /// When it was added, as the list keeps it.
    pub added_at: i64,
}

/// A purchase suggestion the Instance answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuggestionRef {
    /// Its number.
    pub suggestion: i64,
    /// The title it asks for.
    pub title: String,
}

/// An Instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstanceImage {
    /// Its number.
    pub id: InstanceId,
    /// Its version.
    pub row_version: i64,
    /// Its Work.
    pub work: WorkId,
    /// Its title.
    pub title: String,
    /// How many characters of the title do not count in order, when it was said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nonsort: Option<u8>,
    /// The edition statement.
    pub edition: Option<String>,
    /// The place of publication.
    pub place: Option<String>,
    /// The publisher.
    pub publisher: Option<String>,
    /// The date of publication.
    pub date: Option<String>,
    /// The physical description.
    pub extent: Option<String>,
    /// The series statement.
    pub series: Option<String>,
    /// Whether it is hidden from the OPAC.
    pub opac_hidden: bool,
    /// Its identifiers, in order.
    pub identifiers: Vec<NewIdentifier>,
    /// Its notes, in order.
    pub notes: Vec<NewNote>,
    /// Its own contributors, in order; none is a main entry (authorities.md, item 91).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contributions: Vec<ContributionImage>,
    /// Its places of publication, in order (authorities.md, item 100).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub places: Vec<SubjectImage>,
    /// Its classes and statements.
    pub description: Description,
    /// Whether the model already read the linking entries of its source record when the
    /// image was taken (docs/specs/catalog/linking-entries.md, item 11). One that did not
    /// say reads them on the way back.
    #[serde(default)]
    pub linking_entries_read: bool,
    /// The keys that match it in an import.
    pub match_keys: Vec<MatchKeyImage>,
    /// The installations it came from.
    pub origins: Vec<String>,
    /// Its numbers there.
    pub identities: Vec<ExternalIdentity>,
    /// The rows of the files it came from.
    pub source_rows: Vec<SourceRowImage>,
    /// The format of its source record.
    pub source_record: Option<SourceFormat>,
    /// How its original record was read.
    pub original_record: Option<OriginalImage>,
    /// Its covers, in order.
    pub covers: Vec<CoverImage>,
    /// The address of its cover, kept outside.
    pub cover_link: Option<CoverLinkImage>,
    /// The last search of a cover by ISBN.
    pub cover_lookup: Option<CoverAsked>,
    /// The last search of a cover by description.
    pub cover_search: Option<CoverAsked>,
    /// The lists it is in.
    pub lists: Vec<ListPlace>,
    /// The purchase suggestions it answers.
    pub suggestions: Vec<SuggestionRef>,
    /// The entries of reading lists that ask for it, by number.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reading_entries: Vec<i64>,
    /// The titles of packages of electronic resources tied to it, by number.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub online_titles: Vec<i64>,
}

/// A registry row an Item names: its number and its name, for the person who reads what
/// no longer fits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Named<Id> {
    /// Its number.
    pub id: Id,
    /// Its name when the image was taken.
    pub name: String,
}

/// The serial numbering of an Item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Numbering {
    /// The enumeration.
    pub enumeration: Option<String>,
    /// The chronology.
    pub chronology: Option<String>,
    /// The statement of the issue.
    pub statement: Option<String>,
}

/// The serial issue an Item is, with what tells the issue apart if its number was given
/// to another since.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueRef {
    /// The issue.
    pub issue: i64,
    /// Its subscription.
    pub subscription: i64,
    /// Its number, as published.
    pub number: Option<String>,
}

/// The place of an Item in a batch of labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LabelPlace {
    /// The batch.
    pub batch: i64,
    /// Its place there.
    pub position: i64,
}

/// What a course changes about an Item set aside for it
/// (docs/specs/circulation/course-reserves.md, item 1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CourseRuleImage {
    /// The offering of the course.
    pub offering: i64,
    /// The policy it is lent by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy: Option<Named<PolicyId>>,
    /// The location it stands in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sublocation: Option<Named<SublocationId>>,
    /// The collection it belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection: Option<Named<CollectionId>>,
    /// The day it was put back, once the course ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub put_back: Option<jiff::civil::Date>,
}

/// A place an Item was taken to for some days
/// (docs/specs/catalog/temporary-places.md, item 18).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TakenImage {
    /// The location.
    pub sublocation: Named<SublocationId>,
    /// Why.
    pub reason: String,
    /// The first day.
    pub first: jiff::civil::Date,
    /// The last one, when there was one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<jiff::civil::Date>,
    /// The day it was put back, once the days ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub put_back: Option<jiff::civil::Date>,
}

/// The place an Item goes back to from the one it only passes through
/// (docs/specs/circulation/lost-items.md, item 2b).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Passing {
    /// Its own place, when it has one.
    pub own: Option<Named<SublocationId>>,
}

/// An Item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemImage {
    /// Its number.
    pub id: ItemId,
    /// Its version.
    pub row_version: i64,
    /// Its Instance.
    pub instance: InstanceId,
    /// Its barcode.
    pub barcode: Option<String>,
    /// Its accession number.
    pub inventory_number: Option<String>,
    /// The branch it belongs to.
    pub home_branch: Named<BranchId>,
    /// The branch it is at.
    pub holding_branch: Named<BranchId>,
    /// Its circulation policy.
    pub policy: Named<PolicyId>,
    /// Its call number.
    pub call_number: Option<String>,
    /// Its copy number.
    pub copy_number: Option<String>,
    /// Its shelving place.
    pub sublocation: Option<Named<SublocationId>>,
    /// Set while it only passes through that place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passing: Option<Passing>,
    /// Its collection.
    pub collection: Option<Named<CollectionId>>,
    /// Its statuses.
    pub status: ItemStatus,
    /// When it was marked lost.
    pub lost_on: Option<String>,
    /// When it was marked damaged.
    pub damaged_on: Option<String>,
    /// When it was withdrawn.
    pub withdrawn_on: Option<String>,
    /// What it cost.
    pub price: Option<Money>,
    /// What replacing it costs.
    pub replacement_price: Option<Money>,
    /// When it was acquired.
    pub acquired_on: Option<String>,
    /// Who it came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub came_from: Option<String>,
    /// When its replacement price was set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replacement_price_on: Option<String>,
    /// When it was last seen.
    pub last_seen: Option<String>,
    /// Its serial numbering.
    pub numbering: Option<Numbering>,
    /// Its classes and statements.
    pub description: Description,
    /// Its numbers in the systems it came from.
    pub identities: Vec<ExternalIdentity>,
    /// The serial issue it is.
    pub issue: Option<IssueRef>,
    /// The order line it came from.
    pub order_line: Option<i64>,
    /// The label batches it is in.
    pub label_batches: Vec<LabelPlace>,
    /// What the courses it is set aside for change about it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub course_rules: Vec<CourseRuleImage>,
    /// Where the staff took it for some days.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub taken: Vec<TakenImage>,
    /// How the library came to have it, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<SourceImage>,
}

/// How the library came to have an Item (docs/specs/acquisitions/gifts.md, item 24).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceImage {
    /// Purchase, gift or exchange.
    pub source: ItemSource,
    /// The title of an entry that made it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<GiftTitleId>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hub() -> EntityImage {
        EntityImage::Hub(HubImage {
            id: HubId(7),
            row_version: 3,
            title: "Dom Casmurro".to_owned(),
            nonsort: None,
            description: Description::default(),
            saved_lists: vec![SavedPlace {
                list: "Revisão".to_owned(),
                added: 4,
            }],
        })
    }

    #[test]
    fn an_image_reads_back_with_its_format() {
        let text = hub().encode().unwrap();
        assert!(text.starts_with(r#"{"format":1,"entity":{"hub":{"id":7,"#));
        assert_eq!(EntityImage::decode(&text), Ok(hub()));
        assert_eq!(
            hub().entity(),
            EntityRef {
                entity: EntityKind::Hub,
                id: 7
            }
        );
    }

    #[test]
    fn a_newer_format_is_refused_before_it_is_read() {
        // Its entity is something this build has never seen.
        assert_eq!(
            EntityImage::decode(r#"{"format":2,"entity":{"collection":{}}}"#),
            Err(ImageError::Newer { found: 2 })
        );
    }

    #[test]
    fn a_damaged_image_says_so() {
        for text in [
            "",
            "{}",
            r#"{"format":1}"#,
            r#"{"format":1,"entity":{"hub":{}}}"#,
        ] {
            assert!(
                matches!(EntityImage::decode(text), Err(ImageError::Damaged(_))),
                "{text}"
            );
        }
    }
}
