// SPDX-License-Identifier: GPL-3.0-or-later
//! Recipe version 4: patrons of one member (ADR 0020, step 4n, increment 3).
//!
//! A version 4 recipe maps one member to patron registrations. On a set
//! captured for patrons the recipe holds nothing else ([`PatronRecipe`]); on a
//! mixed set it sits beside the catalog mapping ([`Mapping::patrons`]). This
//! module parses and validates the mapping. It reads no rows.
use super::{
    Decision, Engine, Format, IGNORE, Mapping, Member, Observed, PENDING, Recipe, RecipeError,
    Source, Status,
};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

/// Format version of a recipe with patrons.
pub const VERSION_PATRONS: u8 = 4;
/// Longest agency, in bytes, as in a registration plan.
pub const MAX_AGENCY_BYTES: usize = 128;
/// Most source values one branch or category map may hold.
pub const MAX_MAP_VALUES: usize = 256;
/// Longest source value in a branch or category map, in bytes.
pub const MAX_MAP_VALUE_BYTES: usize = 64;
/// Decision of the column a branch map reads.
pub const BRANCH: &str = "branch";
/// Decision of the column a category map reads.
pub const CATEGORY: &str = "category";
/// The patron targets, as in a registration plan, in form order.
pub const PATRON_TARGETS: [&str; 10] = [
    "cardnumber",
    "surname",
    "first_name",
    "cpf",
    "email",
    "phone",
    "address",
    "date_of_birth",
    "expires",
    "staff_note",
];
/// Targets a complete patron mapping must hold.
const REQUIRED: [&str; 2] = ["cardnumber", "surname"];

/// Where each column of the patron member goes.
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PatronMapping {
    /// 1-based member whose rows each describe one patron.
    pub member: usize,
    /// Source system of the external ids, scoped by the batch origin; left out
    /// while the recipe is a draft.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agency: Option<String>,
    /// The home branch of every row, or of each row through a map.
    pub branch: Choice,
    /// The category of every row, or of each row through a map.
    pub category: Choice,
    /// Enrolment date of every row; left out while the recipe is a draft.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enrolled: Option<Date>,
    /// One decision per column of the member, in position order.
    pub columns: Vec<Decision>,
}

/// A branch or a category: chosen once, read through a map, or not chosen yet.
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(untagged)]
pub enum Choice {
    /// Not chosen yet; the recipe is a draft.
    Pending(Pending),
    /// One native id for every row.
    Fixed(i64),
    /// A column read through a map of source values to native ids.
    Mapped(ValueMap),
}

/// The word `pending`.
#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pending {
    /// `"pending"`.
    #[serde(rename = "pending")]
    Pending,
}

/// A column of the patron member read through a map the recipe spells out.
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ValueMap {
    /// 1-based column of the patron member.
    pub column: usize,
    /// Source value, as read after the column's options, to native id.
    pub map: BTreeMap<String, i64>,
}

/// Which of the two choices a problem is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    /// The home branch.
    Branch,
    /// The patron category.
    Category,
}

impl std::fmt::Display for Field {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Branch => BRANCH,
            Self::Category => CATEGORY,
        })
    }
}

/// A patron mapping that breaks a rule of version 4.
#[derive(Debug, thiserror::Error, PartialEq, Eq, Clone, Copy)]
pub enum PatronProblem {
    /// Patrons appear in a recipe of an earlier version.
    #[error("patrons need version 4")]
    NeedsVersionFour,
    /// A version 4 recipe has no patron mapping.
    #[error("a version 4 recipe maps patrons")]
    NoPatrons,
    /// The patron member is not listed, or is a member the catalog mapping reads.
    #[error("the patron member is not a listed member outside the catalog mapping")]
    Member,
    /// The patron member has no primary key.
    #[error("the patron member needs a primary key")]
    Key,
    /// The agency is empty, too long, padded or holds a control character.
    #[error("invalid agency")]
    Agency,
    /// Decisions do not cover each column of the patron member once, in order.
    #[error("decisions must cover each column of the patron member once, in order")]
    Coverage,
    /// A column has a decision outside the patron targets.
    #[error("patron member column {position} has a target outside the patron fields")]
    Target {
        /// 1-based column of the patron member.
        position: usize,
    },
    /// A patron target appears twice.
    #[error("patron member column {position} repeats an earlier target")]
    RepeatedTarget {
        /// 1-based column of the patron member.
        position: usize,
    },
    /// A fixed id is below 1, or a map is empty, too large, has an invalid
    /// value or id, or reads a column whose decision is not the map's.
    #[error("invalid {field}")]
    Choice {
        /// Branch or category.
        field: Field,
    },
}

/// A recipe for a set captured for patrons: one patron mapping and nothing else.
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PatronRecipe {
    /// Always [`Format::ElzevirImport`].
    pub recipe: Format,
    /// Always [`VERSION_PATRONS`].
    pub version: u8,
    /// Versions the recipe was reviewed under.
    pub engine: Engine,
    /// What the staged source is.
    pub source: Source,
    /// The patron mapping.
    pub mapping: PatronOnly,
}

/// The mapping of a [`PatronRecipe`].
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PatronOnly {
    /// Where each column of the patron member goes.
    pub patrons: PatronMapping,
}

/// A parsed recipe of either kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Document {
    /// A catalog recipe, with patrons when it is version 4.
    Catalog(Recipe),
    /// A recipe with patrons only.
    Patrons(PatronRecipe),
}

/// Only what tells the two kinds apart; every other field is checked by the
/// kind's own parser.
#[derive(Deserialize)]
struct Probe {
    mapping: ProbeMapping,
}

#[derive(Deserialize)]
struct ProbeMapping {
    #[serde(default)]
    subject: Option<serde::de::IgnoredAny>,
}

impl Document {
    /// Parses and validates a recipe of either kind: a mapping with a
    /// `subject` is a catalog recipe, one without is a patron recipe.
    ///
    /// # Errors
    /// Returns the first rule the document breaks.
    pub fn parse(bytes: &[u8]) -> Result<Self, RecipeError> {
        if bytes.len() > super::MAX_BYTES {
            return Err(RecipeError::TooLarge);
        }
        let probe: Probe = serde_json::from_slice(bytes).map_err(|_| RecipeError::Malformed)?;
        if probe.mapping.subject.is_some() {
            Recipe::parse(bytes).map(Self::Catalog)
        } else {
            PatronRecipe::parse(bytes).map(Self::Patrons)
        }
    }

    /// Declares a cleaning step on one source column (spec "Column
    /// diagnosis and declared cleaning").
    ///
    /// # Errors
    /// Refuses a column the source does not list and a step that does not
    /// fit the column's destination.
    pub fn declare(&mut self, edit: super::Edit) -> Result<(), RecipeError> {
        match self {
            Self::Catalog(recipe) => {
                recipe.source.declare(edit)?;
                recipe.validate()
            }
            Self::Patrons(recipe) => {
                recipe.source.declare(edit)?;
                recipe.validate()
            }
        }
    }

    /// The patron mapping, when the recipe has one.
    #[must_use]
    pub fn patrons(&self) -> Option<&PatronMapping> {
        match self {
            Self::Catalog(recipe) => recipe.mapping.patrons.as_ref(),
            Self::Patrons(recipe) => Some(&recipe.mapping.patrons),
        }
    }
}

impl PatronRecipe {
    /// Parses and validates a document, canonical or not.
    ///
    /// # Errors
    /// Returns the first rule the document breaks.
    pub fn parse(bytes: &[u8]) -> Result<Self, RecipeError> {
        if bytes.len() > super::MAX_BYTES {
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
        if self.version != VERSION_PATRONS {
            return Err(RecipeError::Version {
                found: self.version,
            });
        }
        super::validate_source(&self.source)?;
        validate_patrons(
            &self.mapping.patrons,
            &self.source.members,
            &BTreeSet::new(),
        )?;
        if self.canonical()?.len() > super::MAX_BYTES {
            return Err(RecipeError::TooLarge);
        }
        Ok(())
    }

    /// Whether this valid recipe is still a draft.
    #[must_use]
    pub fn status(&self) -> Status {
        self.mapping.patrons.status()
    }

    /// Canonical bytes, as [`Recipe::canonical`] writes them.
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

    /// Checks the recipe against this build and the batch's decoded headers,
    /// as [`Recipe::check`] does.
    ///
    /// # Errors
    /// Returns the first mismatch.
    pub fn check(&self, observed: &[Observed<'_>]) -> Result<(), RecipeError> {
        super::check_source(&self.engine, &self.source, observed)
    }
}

impl PatronMapping {
    /// Whether this valid mapping is still a draft: a decision is pending, a
    /// required target has no column, or the agency, the enrolment date, the
    /// branch or the category is not chosen.
    #[must_use]
    pub fn status(&self) -> Status {
        let targets: BTreeSet<&str> = self.columns.iter().map(|d| d.target.as_str()).collect();
        let draft = targets.contains(PENDING)
            || REQUIRED.iter().any(|target| !targets.contains(target))
            || self.agency.is_none()
            || self.enrolled.is_none()
            || matches!(self.branch, Choice::Pending(_))
            || matches!(self.category, Choice::Pending(_));
        if draft {
            Status::Draft
        } else {
            Status::Complete
        }
    }
}

impl Recipe {
    /// The version 4 rules on a catalog recipe's patron mapping.
    pub(super) fn validate_patrons(&self) -> Result<(), RecipeError> {
        let problem = |problem| Err(RecipeError::Patrons(problem));
        let Some(patrons) = &self.mapping.patrons else {
            return if self.version == VERSION_PATRONS {
                problem(PatronProblem::NoPatrons)
            } else {
                Ok(())
            };
        };
        if self.version != VERSION_PATRONS {
            return problem(PatronProblem::NeedsVersionFour);
        }
        validate_patrons(
            patrons,
            &self.source.members,
            &catalog_members(&self.mapping),
        )
    }
}

/// The members the catalog mapping reads: the subject, the item member and
/// every member a link mapping reads.
fn catalog_members(mapping: &Mapping) -> BTreeSet<usize> {
    let mut members = BTreeSet::from([mapping.subject]);
    members.extend(mapping.items.iter().map(|items| items.member));
    for link in mapping.links.iter().flatten() {
        members.insert(link.member);
        members.extend(link.via);
    }
    members
}

fn validate_patrons(
    patrons: &PatronMapping,
    members: &[Member],
    taken: &BTreeSet<usize>,
) -> Result<(), RecipeError> {
    let problem = |problem| Err(RecipeError::Patrons(problem));
    let member = patrons
        .member
        .checked_sub(1)
        .and_then(|index| members.get(index))
        .filter(|_| !taken.contains(&patrons.member));
    let Some(member) = member else {
        return problem(PatronProblem::Member);
    };
    if member.primary_key.is_none() {
        return problem(PatronProblem::Key);
    }
    if patrons
        .agency
        .as_deref()
        .is_some_and(|agency| !valid_agency(agency))
    {
        return problem(PatronProblem::Agency);
    }
    let decisions = &patrons.columns;
    if decisions.len() != member.columns.len()
        || decisions
            .iter()
            .enumerate()
            .any(|(index, decision)| decision.position != index + 1)
    {
        return problem(PatronProblem::Coverage);
    }
    validate_choice(&patrons.branch, Field::Branch, decisions)?;
    validate_choice(&patrons.category, Field::Category, decisions)?;
    let mut used = BTreeSet::new();
    for decision in decisions {
        let target = decision.target.as_str();
        if matches!(target, IGNORE | PENDING) {
            continue;
        }
        let map = match target {
            BRANCH => Some(&patrons.branch),
            CATEGORY => Some(&patrons.category),
            _ => None,
        };
        if let Some(choice) = map {
            // A map column is checked by its choice; here only that the
            // choice reads this very column.
            let reads = matches!(choice, Choice::Mapped(map) if map.column == decision.position);
            if !reads {
                let field = if target == BRANCH {
                    Field::Branch
                } else {
                    Field::Category
                };
                return problem(PatronProblem::Choice { field });
            }
            continue;
        }
        if !PATRON_TARGETS.contains(&target) {
            return problem(PatronProblem::Target {
                position: decision.position,
            });
        }
        if !used.insert(target) {
            return problem(PatronProblem::RepeatedTarget {
                position: decision.position,
            });
        }
    }
    super::validate_steps(patrons.member, member, decisions)
}

fn valid_agency(agency: &str) -> bool {
    !agency.is_empty()
        && agency.len() <= MAX_AGENCY_BYTES
        && agency.trim() == agency
        && !agency.chars().any(char::is_control)
}

/// A fixed id is at least 1; a map holds 1 to [`MAX_MAP_VALUES`] nonblank
/// values of at most [`MAX_MAP_VALUE_BYTES`], each to an id of at least 1, and
/// reads a column whose decision is the map's own.
fn validate_choice(
    choice: &Choice,
    field: Field,
    decisions: &[Decision],
) -> Result<(), RecipeError> {
    let valid = match choice {
        Choice::Pending(_) => true,
        Choice::Fixed(id) => *id >= 1,
        Choice::Mapped(map) => {
            let own = match field {
                Field::Branch => BRANCH,
                Field::Category => CATEGORY,
            };
            !map.map.is_empty()
                && map.map.len() <= MAX_MAP_VALUES
                && map.map.iter().all(|(value, id)| {
                    !value.trim().is_empty()
                        && value.len() <= MAX_MAP_VALUE_BYTES
                        && !value.chars().any(char::is_control)
                        && *id >= 1
                })
                && map
                    .column
                    .checked_sub(1)
                    .and_then(|index| decisions.get(index))
                    .is_some_and(|decision| decision.target == own)
        }
    };
    if valid {
        Ok(())
    } else {
        Err(RecipeError::Patrons(PatronProblem::Choice { field }))
    }
}
