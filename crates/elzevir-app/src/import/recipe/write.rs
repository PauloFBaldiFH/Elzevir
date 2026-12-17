// SPDX-License-Identifier: GPL-3.0-or-later
//! What writing a recipe would do to each row, decided from what the
//! catalog showed (spec `import-recipe.md`, Writing a recipe, points 4 and
//! 5; ADR 0016). The store gathers what it saw for each row; the decision
//! itself is here, with no I/O, so preview and writer decide alike.
use std::collections::BTreeSet;

use elzevir_domain::catalog::{IdentifierKind, MatchRule};
use elzevir_domain::statement::{Description, Value};
use serde::{Deserialize, Serialize};

use super::project::ProjectedRow;
use crate::catalog::NewRecord;
use crate::import::identifiers::Scheme;
use crate::matching::{MatchKey, identifier_key};

/// What happens to a row whose identifier matches a stored Instance.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum OnMatch {
    /// Keep the stored record and bind the row identity to it.
    Keep,
    /// Create a new record anyway and bind the identity to the new one.
    Create,
}

/// How rows without a known identity meet the catalog.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Choice {
    /// `isbn`, `issn`, or `None` for no matching.
    pub rule: Option<MatchRule>,
    /// What a match leads to.
    pub on_match: OnMatch,
}

impl Choice {
    /// ISBN when the recipe maps it, then ISSN, then no matching; a match
    /// keeps the stored record.
    #[must_use]
    pub fn default_for<'a>(targets: impl IntoIterator<Item = &'a str>) -> Self {
        let mapped: BTreeSet<&str> = targets.into_iter().collect();
        let rule = [
            (Scheme::Isbn, MatchRule::Isbn),
            (Scheme::Issn, MatchRule::Issn),
        ]
        .into_iter()
        .find(|(scheme, _)| mapped.contains(scheme.target()))
        .map(|(_, rule)| rule);
        Self {
            rule,
            on_match: OnMatch::Keep,
        }
    }

    /// Whether the rule is one a recipe can match by.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        matches!(self.rule, None | Some(MatchRule::Isbn | MatchRule::Issn))
    }

    /// The match keys of a projected record under this choice's rule.
    #[must_use]
    pub fn keys(&self, record: &NewRecord) -> Vec<MatchKey> {
        let Some(rule) = self.rule else {
            return Vec::new();
        };
        let mut keys: Vec<MatchKey> = record
            .instance
            .identifiers
            .iter()
            .filter_map(|identifier| identifier_key(identifier.kind, &identifier.value))
            .filter(|key| key.rule == rule)
            .collect();
        keys.sort();
        keys.dedup();
        keys
    }
}

/// What the catalog showed for one row, read by the store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum Seen {
    /// The row identity is already bound to this stored record.
    Bound {
        /// The stored Instance.
        instance: i64,
        /// The stored Work and Instance, read back as a record.
        stored: Box<NewRecord>,
    },
    /// The identity is unknown; Instances sharing a match key, in order.
    Unbound {
        /// Stored Instances with one of the row's keys.
        candidates: Vec<i64>,
    },
}

/// Why a row cannot be written.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    /// Its identifier matches more than one stored Instance.
    Ambiguous,
}

/// What writing would do to one row.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum Outcome {
    /// A new Work and Instance.
    New,
    /// Already imported with the same values; nothing is written.
    Imported {
        /// The stored Instance.
        instance: i64,
    },
    /// Already imported, but these mapped properties now differ; nothing
    /// is written.
    Differs {
        /// The stored Instance.
        instance: i64,
        /// Mapped targets whose values differ, in mapping order.
        properties: Vec<String>,
    },
    /// An identifier match; [`OnMatch`] says what is written.
    Matched {
        /// The stored Instance.
        instance: i64,
    },
    /// The row cannot be written.
    Refused {
        /// Why.
        reason: Refusal,
    },
}

/// Decides one row from what the catalog showed.
#[must_use]
pub fn classify(row: &ProjectedRow, seen: &Seen, choice: Choice, targets: &[String]) -> Outcome {
    match seen {
        Seen::Bound { instance, stored } => {
            let properties = differences(&row.record, stored, targets);
            if properties.is_empty() {
                Outcome::Imported {
                    instance: *instance,
                }
            } else {
                Outcome::Differs {
                    instance: *instance,
                    properties,
                }
            }
        }
        // Candidates only count under a rule.
        Seen::Unbound { candidates } => match (choice.rule, candidates.as_slice()) {
            (None, _) | (Some(_), []) => Outcome::New,
            (Some(_), [instance]) => Outcome::Matched {
                instance: *instance,
            },
            (Some(_), _) => Outcome::Refused {
                reason: Refusal::Ambiguous,
            },
        },
    }
}

/// Mapped targets whose values differ between the two records, in the
/// order given. Order and repetition of values do not count.
#[must_use]
pub fn differences(projected: &NewRecord, stored: &NewRecord, targets: &[String]) -> Vec<String> {
    targets
        .iter()
        .filter(|target| values(projected, target) != values(stored, target))
        .cloned()
        .collect()
}

/// The values a record holds for one mapping target.
fn values(record: &NewRecord, target: &str) -> BTreeSet<String> {
    if let Some(scheme) = Scheme::named(target) {
        return identifiers(record, scheme.kind());
    }
    let one = |value: &Option<String>| value.iter().cloned().collect();
    match target {
        "Work.title" => BTreeSet::from([record.work_title.clone()]),
        "Instance.title" => BTreeSet::from([record.instance.title.clone()]),
        "Work.summary" => one(&record.summary),
        "Work.intendedAudience" => one(&record.audience),
        "Instance.editionStatement" => one(&record.instance.edition),
        "Instance.seriesStatement" => one(&record.instance.series),
        _ => match target.split_once('.') {
            Some(("Work", property)) => statements(&record.work_description, property),
            Some(("Instance", property)) => statements(&record.instance.description, property),
            _ => BTreeSet::new(),
        },
    }
}

fn identifiers(record: &NewRecord, kind: IdentifierKind) -> BTreeSet<String> {
    record
        .instance
        .identifiers
        .iter()
        .filter(|identifier| identifier.kind == kind)
        .map(|identifier| identifier.value.clone())
        .collect()
}

fn statements(description: &Description, property: &str) -> BTreeSet<String> {
    description
        .statements
        .iter()
        .filter(|statement| statement.property == property)
        .map(|statement| match &statement.value {
            Value::Literal {
                text,
                language: None,
            } => text.clone(),
            // Any other value compares by its whole serialization; a value of
            // strings always serializes, so the empty fallback is unreachable.
            other => serde_json::to_string(other).unwrap_or_default(),
        })
        .collect()
}

/// Outcome counts for a preview, with what version 1 leaves out.
#[derive(Serialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct Counts {
    /// Rows that create a record.
    pub new: u64,
    /// Rows already imported with the same values.
    pub imported: u64,
    /// Rows already imported whose values differ.
    pub differs: u64,
    /// Rows matched by identifier.
    pub matched: u64,
    /// Rows that cannot be written.
    pub refused: u64,
    /// Rows whose cells are all missing.
    pub blank: u64,
    /// Subject columns marked `preserve`, not written.
    pub preserved_columns: usize,
    /// Members other than the subject, not written.
    pub other_members: usize,
}

impl Counts {
    /// Adds one row's outcome.
    pub fn add(&mut self, outcome: &Outcome) {
        let count = match outcome {
            Outcome::New => &mut self.new,
            Outcome::Imported { .. } => &mut self.imported,
            Outcome::Differs { .. } => &mut self.differs,
            Outcome::Matched { .. } => &mut self.matched,
            Outcome::Refused { .. } => &mut self.refused,
        };
        *count += 1;
    }
}
