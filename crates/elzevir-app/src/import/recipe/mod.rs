// SPDX-License-Identifier: GPL-3.0-or-later
//! Executable import recipe, versions 1 (ADR 0015, step 4k), 2 (ADR 0018,
//! step 4n) and 3 (ADR 0019, step 4n, increment 2).
//!
//! A recipe states what a staged tabular source is and where each column of
//! its subject member goes. Version 2 also says where the columns of its
//! Items go, on the subject member or on one item member, and version 3 where
//! each title's contributions, subjects and place are. This module parses,
//! validates and writes the
//! canonical form, and checks a recipe against the decoded headers of a
//! batch. It reads no rows and writes nothing to the catalog.
use super::evidence::{self, keys::pass};
use super::sheet::description_targets;
use super::table::{Delimiter, ITEM_CATALOG_COLUMNS};
use super::thesaurus;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

pub use clean::{Clean, DateOrder, Edit, Form, Step};
pub use links::{LINK, LinkMapping, LinkProblem, VERSION_LINKS};
pub use patrons::{
    Choice, Document, PatronMapping, PatronOnly, PatronProblem, PatronRecipe, VERSION_PATRONS,
};
pub use untitled::{NoTitle, Untitled, UntitledCount, UntitledRow};

pub mod clean;
pub mod confirm;
pub mod convert;
pub mod copies;
pub mod item_write;
pub mod link_keys;
pub mod link_values;
pub mod links;
pub mod own_links;
pub mod patron_rows;
pub mod patron_write;
pub mod patrons;
pub mod project;
pub mod propose;
pub mod propose_patrons;
pub mod ready;
pub mod rehearse;
pub mod untitled;
pub mod whole;
pub mod write;

/// Format version of a recipe without Items.
pub const VERSION: u8 = 1;
/// Format version of a recipe with Items (ADR 0018).
pub const VERSION_ITEMS: u8 = 2;
/// Largest accepted recipe document.
pub const MAX_BYTES: usize = 256 * 1024;
/// Most members one recipe may list.
pub const MAX_MEMBERS: usize = 64;
/// Most columns one member may list.
pub const MAX_COLUMNS: usize = 1024;
/// Most columns in one primary or foreign key.
pub const MAX_KEY_COLUMNS: usize = 8;
/// Most foreign keys declared on one member.
pub const MAX_FOREIGN_KEYS: usize = 64;
/// Most extra missing-value tokens on one column.
pub const MAX_NULL_TOKENS: usize = 16;
/// Longest extra missing-value token, in bytes.
pub const MAX_NULL_BYTES: usize = 64;

const PRESERVE: &str = "preserve";
/// Leaves the column out of the record and of what is kept with it.
const IGNORE: &str = "ignore";
const PENDING: &str = "pending";
const TITLE: &str = "Work.title";
const ITEM_PREFIX: &str = "Item.catalog.";

/// The `Item.catalog.*` targets a version 2 recipe can hold, in form order.
#[must_use]
pub fn item_targets() -> Vec<String> {
    ITEM_CATALOG_COLUMNS
        .iter()
        .map(|field| format!("{ITEM_PREFIX}{field}"))
        .collect()
}

/// Item fields a recipe can give the same value in every copy.
pub const FIXED_ITEM_FIELDS: [&str; 5] = [
    "home_branch",
    "holding_branch",
    "policy",
    "location",
    "collection",
];
/// Longest value of `fixed`, in bytes.
pub const MAX_FIXED_VALUE_BYTES: usize = 256;
/// Most columns `leave_out` takes.
pub const MAX_LEAVE_OUT: usize = 8;

/// Whether one of the 1-based columns `leave_out` has a value in this row.
pub(super) fn leaves_out(columns: &[Column], leave_out: &[usize], cells: &[String]) -> bool {
    leave_out.iter().any(|position| {
        position
            .checked_sub(1)
            .and_then(|index| Some((columns.get(index)?, cells.get(index)?)))
            .is_some_and(|(column, cell)| rehearse::present(column, cell).is_some())
    })
}

pub(super) fn is_item_target(target: &str) -> bool {
    item_field(target).is_some()
}

/// The Item field an `Item.catalog.*` target names.
pub(super) fn item_field(target: &str) -> Option<&'static str> {
    let field = target.strip_prefix(ITEM_PREFIX)?;
    ITEM_CATALOG_COLUMNS
        .iter()
        .copied()
        .find(|allowed| *allowed == field)
}

/// The decisions' targets as the description mapping reads them. `ignore` writes
/// nothing into the description, as `preserve` does; the field review (4h) has no
/// `ignore`, so the shared mapping is given `preserve` in its place. Item targets
/// write nothing into the description either; their cells are read as Items.
fn description_names(decisions: &[&Decision]) -> Vec<String> {
    decisions
        .iter()
        .map(|d| {
            if matches!(d.target.as_str(), IGNORE | LINK) || is_item_target(&d.target) {
                PRESERVE
            } else {
                d.target.as_str()
            }
            .to_owned()
        })
        .collect()
}

/// Why a recipe was refused. Variants never carry document text.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum RecipeError {
    /// The document is larger than [`MAX_BYTES`].
    #[error("the recipe exceeds {MAX_BYTES} bytes")]
    TooLarge,
    /// Not JSON, an unknown or duplicate field, or a wrong value type.
    #[error("the document is not an import recipe")]
    Malformed,
    /// Another format version.
    #[error("recipe version {found} is not supported")]
    Version {
        /// Version stated by the document.
        found: u8,
    },
    /// Reviewed under other inference or ontology versions.
    #[error("the recipe was reviewed under another engine version")]
    Engine,
    /// Member count outside 1 to [`MAX_MEMBERS`].
    #[error("a recipe lists 1 to {MAX_MEMBERS} members, not {count}")]
    Members {
        /// Members listed.
        count: usize,
    },
    /// A member digest is not 64 lowercase hexadecimal digits.
    #[error("member {member} has an invalid digest")]
    Digest {
        /// 1-based member.
        member: usize,
    },
    /// Two members name the same bytes.
    #[error("member {member} repeats the digest of an earlier member")]
    RepeatedMember {
        /// 1-based member.
        member: usize,
    },
    /// Columns are missing, out of order or too many.
    #[error("member {member} must list 1 to {MAX_COLUMNS} columns in position order")]
    Columns {
        /// 1-based member.
        member: usize,
    },
    /// A column option is invalid.
    #[error("member {member}, column {position}: {problem}")]
    Column {
        /// 1-based member.
        member: usize,
        /// 1-based column.
        position: usize,
        /// What is wrong.
        problem: ColumnProblem,
    },
    /// A primary or foreign key is invalid.
    #[error("member {member}: {problem}")]
    Key {
        /// 1-based member.
        member: usize,
        /// What is wrong.
        problem: KeyProblem,
    },
    /// The mapping does not fit the subject member.
    #[error("mapping: {0}")]
    Mapping(MappingProblem),
    /// The Items of a version 2 recipe are not mapped as the format requires.
    #[error("items: {0}")]
    Items(ItemProblem),
    /// The link mappings of a version 3 recipe break a rule.
    #[error("links: {0}")]
    Links(LinkProblem),
    /// The patron mapping of a version 4 recipe breaks a rule.
    #[error("patrons: {0}")]
    Patrons(PatronProblem),
    /// A member is not among the batch's verified members.
    #[error("member {member} is not in the batch")]
    MissingMember {
        /// 1-based member.
        member: usize,
    },
    /// A member digest occurs more than once in the batch.
    #[error("member {member} occurs more than once in the batch")]
    AmbiguousMember {
        /// 1-based member.
        member: usize,
    },
    /// The decoded header differs from the recipe's columns.
    #[error("the header of member {member} differs from the recipe")]
    Header {
        /// 1-based member.
        member: usize,
    },
    /// The serializer failed; not expected for these types.
    #[error("cannot write the recipe")]
    Write,
}

/// An invalid column option.
#[derive(Debug, thiserror::Error, PartialEq, Eq, Clone, Copy)]
pub enum ColumnProblem {
    /// Too many tokens, or an empty or overlong token.
    #[error("invalid missing-value tokens")]
    NullTokens,
    /// The separator is the delimiter, a quote or a line break.
    #[error("invalid list separator")]
    Separator,
    /// The declared cleaning step cannot serve the column's destination.
    #[error("the cleaning step does not fit the column's destination")]
    Clean,
    /// The member or the column is not listed.
    #[error("no such column")]
    Unknown,
}

/// An invalid key.
#[derive(Debug, thiserror::Error, PartialEq, Eq, Clone, Copy)]
pub enum KeyProblem {
    /// The primary key is empty, too long, repeats or leaves the member.
    #[error("invalid primary key")]
    Primary,
    /// The foreign key list is empty or longer than [`MAX_FOREIGN_KEYS`].
    #[error("a member lists 1 to {MAX_FOREIGN_KEYS} foreign keys")]
    ForeignKeys,
    /// A foreign key is invalid.
    #[error("invalid foreign key {index}")]
    Foreign {
        /// 1-based foreign key on this member.
        index: usize,
    },
    /// The proposal did not offer this reference as an alternative.
    #[error("the reference was not offered as an alternative")]
    NotOffered,
    /// The child key already has a reference chosen for it.
    #[error("a reference is already chosen for these columns")]
    AlreadyChosen,
}

/// A mapping that does not fit the subject member.
#[derive(Debug, thiserror::Error, PartialEq, Eq, Clone, Copy)]
pub enum MappingProblem {
    /// The subject is not a listed member.
    #[error("the subject is not a listed member")]
    Subject,
    /// Decisions do not cover each column once, in order.
    #[error("decisions must cover each column of the subject once, in order")]
    Coverage,
    /// A target is not available in this recipe's version.
    #[error("column {position} has a target this recipe version cannot hold")]
    Target {
        /// 1-based column.
        position: usize,
    },
    /// A target other than preserve or pending appears twice.
    #[error("column {position} repeats an earlier target")]
    RepeatedTarget {
        /// 1-based column.
        position: usize,
    },
    /// `leave_out` names too many columns, one out of range, out of order,
    /// the title or a key column, or stands beside an item member.
    #[error(
        "leave_out takes up to {MAX_LEAVE_OUT} subject columns in order, not the title or the \
         key, and no item member"
    )]
    LeaveOut,
    /// `untitled` in a recipe whose copies come from another member.
    #[error("untitled takes no recipe with an item member")]
    Untitled,
}

/// Items mapped in a way version 2 does not allow.
#[derive(Debug, thiserror::Error, PartialEq, Eq, Clone, Copy)]
pub enum ItemProblem {
    /// A version 1 recipe names Items.
    #[error("Item targets and an item member need version 2 or 3")]
    NeedsVersionTwo,
    /// A version 2 recipe names no Item target and no item member.
    #[error("a version 2 recipe maps Items")]
    NoItems,
    /// Item targets appear both on the subject and on an item member.
    #[error("Items are mapped on the subject or on an item member, not both")]
    Both,
    /// The item member is not listed, or is the subject.
    #[error("the item member is not a listed member other than the subject")]
    Member,
    /// The item member has no primary key, or not exactly one foreign key to
    /// the subject's primary key.
    #[error("the item member needs a primary key and one foreign key to the subject's primary key")]
    Key,
    /// Decisions do not cover each column of the item member once, in order.
    #[error("decisions must cover each column of the item member once, in order")]
    Coverage,
    /// An item member column has a target other than an Item target,
    /// `preserve`, `ignore` or `pending`.
    #[error("item member column {position} has a target outside the Item fields")]
    Target {
        /// 1-based column of the item member.
        position: usize,
    },
    /// An Item target appears twice on the item member.
    #[error("item member column {position} repeats an earlier target")]
    RepeatedTarget {
        /// 1-based column of the item member.
        position: usize,
    },
    /// `fixed` names a field that is not one of [`FIXED_ITEM_FIELDS`] or
    /// that a column gives, has a blank or long value, or maps no Item.
    #[error(
        "fixed takes a branch, policy, location or collection that no column gives, in a recipe \
         with Items"
    )]
    Fixed,
}

/// The only accepted value of the `recipe` field.
#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// `"elzevir-import"`.
    #[serde(rename = "elzevir-import")]
    ElzevirImport,
}

/// Executable import recipe, versions 1 to 4.
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    /// Always [`Format::ElzevirImport`].
    pub recipe: Format,
    /// [`VERSION_PATRONS`] when patrons are mapped, else [`VERSION_LINKS`]
    /// when links are, else [`VERSION_ITEMS`] when Items are, otherwise
    /// [`VERSION`].
    pub version: u8,
    /// Versions the recipe was reviewed under.
    pub engine: Engine,
    /// What the staged source is.
    pub source: Source,
    /// Where each column of the subject member goes.
    pub mapping: Mapping,
}

/// Inference and ontology versions bound to a recipe.
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Engine {
    /// Inspection evidence version.
    pub evidence: u8,
    /// Identifier detector definition.
    pub detectors: String,
    /// Key discovery version.
    pub keys: u8,
    /// Header thesaurus version.
    pub thesaurus: u8,
    /// Digest of the pinned BIBFRAME ontology.
    pub ontology_sha256: String,
}

impl Engine {
    /// The versions of this build.
    #[must_use]
    pub fn current() -> Self {
        Self {
            evidence: evidence::VERSION,
            detectors: evidence::DEFINITION.to_owned(),
            keys: pass::VERSION,
            thesaurus: thesaurus::VERSION,
            ontology_sha256: elzevir_data::bibframe::ontology().source_sha256.to_owned(),
        }
    }
}

/// The staged members a recipe uses.
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Source {
    /// Members, referred to by their 1-based place in this list.
    pub members: Vec<Member>,
}

/// One staged member, by digest.
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Member {
    /// SHA-256 of the member's bytes, lowercase hexadecimal.
    pub sha256: String,
    /// How the member is decoded.
    pub reader: Reader,
    /// Every column, in header order.
    pub columns: Vec<Column>,
    /// Columns that identify a row, checked at rehearsal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary_key: Option<Vec<usize>>,
    /// References to a key of another member, checked at rehearsal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foreign_keys: Option<Vec<ForeignKey>>,
}

/// Tabular readers available to version 1.
#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reader {
    /// Comma-separated values.
    #[serde(rename = "columns-csv")]
    Csv,
    /// Semicolon-separated values.
    #[serde(rename = "columns-semicolon")]
    Semicolon,
    /// Tab-separated values.
    #[serde(rename = "columns-tsv")]
    Tsv,
}

impl Reader {
    /// The table delimiter this reader decodes.
    #[must_use]
    pub const fn delimiter(self) -> Delimiter {
        match self {
            Self::Csv => Delimiter::Comma,
            Self::Semicolon => Delimiter::Semicolon,
            Self::Tsv => Delimiter::Tab,
        }
    }

    /// The reader for a table delimiter.
    #[must_use]
    pub const fn for_delimiter(delimiter: Delimiter) -> Self {
        match delimiter {
            Delimiter::Comma => Self::Csv,
            Delimiter::Semicolon => Self::Semicolon,
            Delimiter::Tab => Self::Tsv,
        }
    }

    const fn delimiter_char(self) -> char {
        match self {
            Self::Csv => ',',
            Self::Semicolon => ';',
            Self::Tsv => '\t',
        }
    }
}

/// One source column.
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Column {
    /// 1-based place in the header.
    pub position: usize,
    /// Exact decoded header text.
    pub header: String,
    /// Extra tokens that count as missing, compared after trimming.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub null: Vec<String>,
    /// Character that splits a cell into a list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub separator: Option<char>,
    /// Remove surrounding whitespace before interpretation.
    #[serde(default, skip_serializing_if = "is_false")]
    pub trim: bool,
    /// One declared cleaning step (ADR 0036, spec "Column diagnosis and
    /// declared cleaning").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clean: Option<Clean>,
}

/// A reference from columns of one member to a key of another.
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ForeignKey {
    /// Referring columns of this member.
    pub columns: Vec<usize>,
    /// 1-based referenced member, possibly this one.
    pub member: usize,
    /// Referenced columns, as many as `columns`.
    pub key: Vec<usize>,
    /// The operator confirmed that rows reaching no referenced row are left
    /// out (ADR 0022, spec "References with orphans").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orphans: Option<Orphans>,
    /// The operator chose this reference among the alternatives key
    /// discovery left ambiguous (ADR 0036, spec "Choosing among
    /// alternatives"). It records who decided and changes nothing else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen: Option<Chosen>,
}

/// Who chose a reference that key discovery left ambiguous.
#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Chosen {
    /// A person chose it in the proposal's review.
    Person,
}

/// What a confirmed reference does with rows that reach no referenced row.
#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Orphans {
    /// Leave them out: an item row is not written and a link is not made.
    LeaveOut,
}

impl ForeignKey {
    /// Whether orphan rows of this reference are left out.
    #[must_use]
    pub fn leaves_out_orphans(&self) -> bool {
        self.orphans == Some(Orphans::LeaveOut)
    }
}

/// Decisions for the subject member.
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Mapping {
    /// 1-based member whose rows each describe one Work and one Instance.
    pub subject: usize,
    /// One decision per column of the subject, in position order.
    pub columns: Vec<Decision>,
    /// The same value for an Item field of every copy, by `Item.catalog.*`
    /// target, for a source that has no column for it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fixed: BTreeMap<String, String>,
    /// 1-based subject columns that leave a row out when they have a value,
    /// such as the date a title was withdrawn.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub leave_out: Vec<usize>,
    /// What becomes of the rows without a usable title; without a choice
    /// they are invalid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub untitled: Option<Untitled>,
    /// Version 2: the member whose rows each describe one Item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<ItemMapping>,
    /// Version 3: where each title's contributions, subjects and place are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub links: Option<Vec<LinkMapping>>,
    /// Version 4: the member whose rows each describe one patron.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patrons: Option<PatronMapping>,
}

/// Decisions for the item member of a version 2 recipe.
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ItemMapping {
    /// 1-based member, not the subject, whose rows each describe one Item of
    /// the Instance its foreign key points to.
    pub member: usize,
    /// One decision per column of that member, in position order.
    pub columns: Vec<Decision>,
}

/// One column decision.
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Decision {
    /// 1-based column of the subject member.
    pub position: usize,
    /// A native target, `preserve`, `ignore`, `link` or `pending`.
    pub target: String,
}

/// Whether a valid recipe can be offered for execution.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// A decision, item decisions included, is pending, or no column maps to
    /// the Work title.
    Draft,
    /// Every decision is made and the Work title is mapped.
    Complete,
}

/// Decoded header of one verified batch member.
pub struct Observed<'a> {
    /// SHA-256 of the member's bytes.
    pub sha256: &'a str,
    /// Header as decoded by the recipe's reader for that member.
    pub header: &'a [String],
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes skip predicates by reference"
)]
const fn is_false(value: &bool) -> bool {
    !*value
}

impl Recipe {
    /// Parses and validates a document, canonical or not.
    ///
    /// # Errors
    /// Returns the first rule the document breaks.
    pub fn parse(bytes: &[u8]) -> Result<Self, RecipeError> {
        if bytes.len() > MAX_BYTES {
            return Err(RecipeError::TooLarge);
        }
        let recipe: Self = serde_json::from_slice(bytes).map_err(|_| RecipeError::Malformed)?;
        recipe.validate()?;
        Ok(recipe)
    }

    /// Checks every rule that does not need the batch.
    ///
    /// # Errors
    /// Returns the first rule the recipe breaks.
    pub fn validate(&self) -> Result<(), RecipeError> {
        if !matches!(
            self.version,
            VERSION | VERSION_ITEMS | VERSION_LINKS | VERSION_PATRONS
        ) {
            return Err(RecipeError::Version {
                found: self.version,
            });
        }
        validate_source(&self.source)?;
        self.validate_mapping()?;
        self.validate_items()?;
        self.validate_fixed()?;
        self.validate_leave_out()?;
        self.validate_untitled()?;
        self.validate_links()?;
        self.validate_patrons()?;
        let written = self.canonical()?;
        if written.len() > MAX_BYTES {
            return Err(RecipeError::TooLarge);
        }
        Ok(())
    }

    fn validate_mapping(&self) -> Result<(), RecipeError> {
        let subject = self
            .subject()
            .ok_or(RecipeError::Mapping(MappingProblem::Subject))?;
        let decisions = &self.mapping.columns;
        if decisions.len() != subject.columns.len()
            || decisions
                .iter()
                .enumerate()
                .any(|(index, decision)| decision.position != index + 1)
        {
            return Err(RecipeError::Mapping(MappingProblem::Coverage));
        }
        let mut targets: BTreeSet<String> = description_targets().into_iter().collect();
        if self.version >= VERSION_ITEMS {
            targets.extend(item_targets());
        }
        let mut used = BTreeSet::new();
        for decision in decisions {
            let target = decision.target.as_str();
            if matches!(target, PRESERVE | IGNORE | PENDING)
                || (target == LINK && self.version >= VERSION_LINKS)
            {
                continue;
            }
            if !targets.contains(target) {
                return Err(RecipeError::Mapping(MappingProblem::Target {
                    position: decision.position,
                }));
            }
            if !used.insert(target) {
                return Err(RecipeError::Mapping(MappingProblem::RepeatedTarget {
                    position: decision.position,
                }));
            }
        }
        validate_steps(self.mapping.subject, subject, decisions)
    }

    /// The version 2 rules on where Items are mapped.
    fn validate_items(&self) -> Result<(), RecipeError> {
        let problem = |problem| Err(RecipeError::Items(problem));
        let on_subject = self
            .mapping
            .columns
            .iter()
            .any(|decision| is_item_target(&decision.target));
        let Some(items) = &self.mapping.items else {
            return match (self.version, on_subject) {
                (VERSION_ITEMS, false) => problem(ItemProblem::NoItems),
                _ => Ok(()),
            };
        };
        if self.version == VERSION {
            return problem(ItemProblem::NeedsVersionTwo);
        }
        if on_subject {
            return problem(ItemProblem::Both);
        }
        let members = &self.source.members;
        let member = items
            .member
            .checked_sub(1)
            .and_then(|index| members.get(index))
            .filter(|_| items.member != self.mapping.subject);
        let (Some(member), Some(subject)) = (member, self.subject()) else {
            return problem(ItemProblem::Member);
        };
        let mut to_subject = member
            .foreign_keys
            .iter()
            .flatten()
            .filter(|reference| reference.member == self.mapping.subject);
        let reference = to_subject.next();
        if member.primary_key.is_none()
            || to_subject.next().is_some()
            || subject
                .primary_key
                .as_deref()
                .is_none_or(|primary| reference.is_none_or(|reference| reference.key != primary))
        {
            return problem(ItemProblem::Key);
        }
        validate_item_decisions(&items.columns, member.columns.len())?;
        validate_steps(items.member, member, &items.columns)
    }

    /// The rules on Item fields with one value for every copy.
    fn validate_fixed(&self) -> Result<(), RecipeError> {
        let item_columns = self.mapping.items.iter().flat_map(|items| &items.columns);
        let mapped: BTreeSet<&str> = self
            .mapping
            .columns
            .iter()
            .chain(item_columns)
            .map(|decision| decision.target.as_str())
            .collect();
        let fits = |(target, value): (&String, &String)| {
            item_field(target).is_some_and(|field| FIXED_ITEM_FIELDS.contains(&field))
                && !mapped.contains(target.as_str())
                && !value.trim().is_empty()
                && value.len() <= MAX_FIXED_VALUE_BYTES
        };
        if self.mapping.fixed.is_empty()
            || (self.has_items() && self.mapping.fixed.iter().all(fits))
        {
            Ok(())
        } else {
            Err(RecipeError::Items(ItemProblem::Fixed))
        }
    }

    /// The rules on the columns that leave rows out.
    fn validate_leave_out(&self) -> Result<(), RecipeError> {
        let columns = &self.mapping.leave_out;
        let width = self.subject().map_or(0, |subject| subject.columns.len());
        let ordered = columns.windows(2).all(|pair| pair.first() < pair.last());
        let title = self
            .mapping
            .columns
            .iter()
            .find(|decision| decision.target == TITLE)
            .map(|decision| decision.position);
        let fits = |&position: &usize| {
            (1..=width).contains(&position)
                && Some(position) != title
                && !self
                    .subject()
                    .and_then(|subject| subject.primary_key.as_ref())
                    .is_some_and(|key| key.contains(&position))
        };
        // The copies of an item member are read by title, so those of a
        // title left out would go without a word.
        if columns.is_empty()
            || (self.mapping.items.is_none()
                && columns.len() <= MAX_LEAVE_OUT
                && ordered
                && columns.iter().all(fits))
        {
            Ok(())
        } else {
            Err(RecipeError::Mapping(MappingProblem::LeaveOut))
        }
    }

    /// As with `leave_out`, the copies of a title left out would go without
    /// a word.
    fn validate_untitled(&self) -> Result<(), RecipeError> {
        if self.mapping.untitled.is_some() && self.mapping.items.is_some() {
            Err(RecipeError::Mapping(MappingProblem::Untitled))
        } else {
            Ok(())
        }
    }

    /// The subject member, when the mapping names a listed one.
    fn subject(&self) -> Option<&Member> {
        self.mapping
            .subject
            .checked_sub(1)
            .and_then(|index| self.source.members.get(index))
    }

    /// Whether this valid recipe maps Items.
    #[must_use]
    pub fn has_items(&self) -> bool {
        self.mapping.items.is_some()
            || self
                .mapping
                .columns
                .iter()
                .any(|decision| is_item_target(&decision.target))
    }

    /// Whether this valid recipe is still a draft.
    #[must_use]
    pub fn status(&self) -> Status {
        let decisions = &self.mapping.columns;
        let item_decisions = self.mapping.items.iter().flat_map(|items| &items.columns);
        if decisions
            .iter()
            .chain(item_decisions)
            .any(|d| d.target == PENDING)
            || self.links().iter().any(LinkMapping::pending)
            || !decisions.iter().any(|d| d.target == TITLE)
            || self
                .mapping
                .patrons
                .as_ref()
                .is_some_and(|patrons| patrons.status() == Status::Draft)
        {
            Status::Draft
        } else {
            Status::Complete
        }
    }

    /// Canonical bytes: fixed field order, two-space indentation, defaults
    /// omitted, final line feed.
    ///
    /// # Errors
    /// Returns [`RecipeError::Write`] if serialization fails.
    pub fn canonical(&self) -> Result<Vec<u8>, RecipeError> {
        let mut bytes = serde_json::to_vec_pretty(self).map_err(|_| RecipeError::Write)?;
        bytes.push(b'\n');
        Ok(bytes)
    }

    /// SHA-256 of the canonical bytes, lowercase hexadecimal.
    ///
    /// # Errors
    /// Returns [`RecipeError::Write`] if serialization fails.
    pub fn recipe_sha256(&self) -> Result<String, RecipeError> {
        Ok(format!("{:x}", Sha256::digest(self.canonical()?)))
    }

    /// Checks the recipe against this build and the batch's decoded headers.
    ///
    /// The caller decodes each batch member with the reader the recipe names
    /// for it. Each recipe member must occur exactly once, with the same
    /// header text in the same order.
    ///
    /// # Errors
    /// Returns the first mismatch.
    pub fn check(&self, observed: &[Observed<'_>]) -> Result<(), RecipeError> {
        check_source(&self.engine, &self.source, observed)
    }
}

/// The rules on members that every recipe kind shares.
fn validate_source(source: &Source) -> Result<(), RecipeError> {
    let members = &source.members;
    if members.is_empty() || members.len() > MAX_MEMBERS {
        return Err(RecipeError::Members {
            count: members.len(),
        });
    }
    let mut digests = BTreeSet::new();
    for (index, member) in members.iter().enumerate() {
        let number = index + 1;
        if !is_digest(&member.sha256) {
            return Err(RecipeError::Digest { member: number });
        }
        if !digests.insert(member.sha256.as_str()) {
            return Err(RecipeError::RepeatedMember { member: number });
        }
        validate_columns(number, member)?;
        validate_keys(number, member, members)?;
    }
    Ok(())
}

/// Checks a recipe's engine and members against this build and the batch's
/// decoded headers; see [`Recipe::check`].
fn check_source(
    engine: &Engine,
    source: &Source,
    observed: &[Observed<'_>],
) -> Result<(), RecipeError> {
    if *engine != Engine::current() {
        return Err(RecipeError::Engine);
    }
    for (index, member) in source.members.iter().enumerate() {
        let number = index + 1;
        let mut found = observed.iter().filter(|seen| seen.sha256 == member.sha256);
        let seen = found
            .next()
            .ok_or(RecipeError::MissingMember { member: number })?;
        if found.next().is_some() {
            return Err(RecipeError::AmbiguousMember { member: number });
        }
        if seen.header.len() != member.columns.len()
            || seen
                .header
                .iter()
                .zip(&member.columns)
                .any(|(text, column)| *text != column.header)
        {
            return Err(RecipeError::Header { member: number });
        }
    }
    Ok(())
}

fn validate_item_decisions(decisions: &[Decision], width: usize) -> Result<(), RecipeError> {
    if decisions.len() != width
        || decisions
            .iter()
            .enumerate()
            .any(|(index, decision)| decision.position != index + 1)
    {
        return Err(RecipeError::Items(ItemProblem::Coverage));
    }
    let mut used = BTreeSet::new();
    for decision in decisions {
        let target = decision.target.as_str();
        if matches!(target, PRESERVE | IGNORE | PENDING) {
            continue;
        }
        if !is_item_target(target) {
            return Err(RecipeError::Items(ItemProblem::Target {
                position: decision.position,
            }));
        }
        if !used.insert(target) {
            return Err(RecipeError::Items(ItemProblem::RepeatedTarget {
                position: decision.position,
            }));
        }
    }
    Ok(())
}

/// Refuses a cleaning step that cannot serve its column's destination.
fn validate_steps(
    number: usize,
    member: &Member,
    decisions: &[Decision],
) -> Result<(), RecipeError> {
    let misfit = decisions
        .iter()
        .zip(&member.columns)
        .find(|(decision, column)| {
            column
                .clean
                .is_some_and(|clean| !clean.fits(&decision.target))
        });
    match misfit {
        Some((decision, _)) => Err(RecipeError::Column {
            member: number,
            position: decision.position,
            problem: ColumnProblem::Clean,
        }),
        None => Ok(()),
    }
}

fn is_digest(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn validate_columns(number: usize, member: &Member) -> Result<(), RecipeError> {
    let columns = &member.columns;
    if columns.is_empty()
        || columns.len() > MAX_COLUMNS
        || columns
            .iter()
            .enumerate()
            .any(|(index, column)| column.position != index + 1)
    {
        return Err(RecipeError::Columns { member: number });
    }
    let delimiter = member.reader.delimiter_char();
    for column in columns {
        let problem = |problem| RecipeError::Column {
            member: number,
            position: column.position,
            problem,
        };
        if column.null.len() > MAX_NULL_TOKENS
            || column
                .null
                .iter()
                .any(|token| token.trim().is_empty() || token.len() > MAX_NULL_BYTES)
        {
            return Err(problem(ColumnProblem::NullTokens));
        }
        if column
            .separator
            .is_some_and(|c| c == delimiter || matches!(c, '"' | '\n' | '\r'))
        {
            return Err(problem(ColumnProblem::Separator));
        }
    }
    Ok(())
}

fn valid_key(positions: &[usize], width: usize) -> bool {
    let mut seen = BTreeSet::new();
    !positions.is_empty()
        && positions.len() <= MAX_KEY_COLUMNS
        && positions
            .iter()
            .all(|&position| (1..=width).contains(&position) && seen.insert(position))
}

fn validate_keys(number: usize, member: &Member, members: &[Member]) -> Result<(), RecipeError> {
    let problem = |problem| RecipeError::Key {
        member: number,
        problem,
    };
    let width = member.columns.len();
    if let Some(primary) = &member.primary_key
        && !valid_key(primary, width)
    {
        return Err(problem(KeyProblem::Primary));
    }
    let Some(foreign) = &member.foreign_keys else {
        return Ok(());
    };
    if foreign.is_empty() || foreign.len() > MAX_FOREIGN_KEYS {
        return Err(problem(KeyProblem::ForeignKeys));
    }
    for (index, reference) in foreign.iter().enumerate() {
        let target = reference
            .member
            .checked_sub(1)
            .and_then(|target| members.get(target));
        let valid = target.is_some_and(|target| {
            reference.columns.len() == reference.key.len()
                && valid_key(&reference.columns, width)
                && valid_key(&reference.key, target.columns.len())
        });
        if !valid {
            return Err(problem(KeyProblem::Foreign { index: index + 1 }));
        }
    }
    Ok(())
}
