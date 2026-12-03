// SPDX-License-Identifier: GPL-3.0-or-later
//! Version one of the bounded Item report definition and its analytical catalog.

use serde::{Deserialize, Serialize};

/// Stable integer fields of the institution's item inventory.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    /// Local Item identifier.
    ItemId,
    /// Instance to which the Item belongs.
    InstanceId,
    /// Owning library.
    HomeBranchId,
    /// Current holding library.
    HoldingBranchId,
    /// Current withdrawal flag, zero or one.
    Withdrawn,
}

impl Field {
    /// Public SQL identifier, independent of storage.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::ItemId => "item_id",
            Self::InstanceId => "instance_id",
            Self::HomeBranchId => "home_branch_id",
            Self::HoldingBranchId => "holding_branch_id",
            Self::Withdrawn => "withdrawn",
        }
    }
}

/// A predicate with Boolean child sockets. Comparisons take a catalog field and
/// the run's bound integer parameter.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Predicate {
    /// Field equals the parameter.
    Equal(Field),
    /// Field exceeds the parameter.
    Greater(Field),
    /// Field differs from the parameter.
    NotEqual(Field),
    /// Field is less than the parameter.
    Less(Field),
    /// Field is at most the parameter.
    LessOrEqual(Field),
    /// Field is at least the parameter.
    GreaterOrEqual(Field),
    /// Both children are true.
    And(Box<[Self; 2]>),
    /// At least one child is true.
    Or(Box<[Self; 2]>),
    /// Negate the child.
    Not(Box<Self>),
}

impl Predicate {
    fn emit(&self, depth: usize, nodes: &mut usize) -> Option<String> {
        *nodes += 1;
        if depth > 8 || *nodes > 32 {
            return None;
        }
        Some(match self {
            Self::Equal(field) => format!("{} = :value", field.name()),
            Self::Greater(field) => format!("{} > :value", field.name()),
            Self::NotEqual(field) => format!("{} <> :value", field.name()),
            Self::Less(field) => format!("{} < :value", field.name()),
            Self::LessOrEqual(field) => format!("{} <= :value", field.name()),
            Self::GreaterOrEqual(field) => format!("{} >= :value", field.name()),
            Self::Not(child) => format!("NOT ({})", child.emit(depth + 1, nodes)?),
            Self::And(pair) | Self::Or(pair) => {
                let op = if matches!(self, Self::And(_)) {
                    "AND"
                } else {
                    "OR"
                };
                let [left, right] = pair.as_ref();
                let left = left.emit(depth + 1, nodes)?;
                let right = right.emit(depth + 1, nodes)?;
                format!("({left}) {op} ({right})")
            }
        })
    }
}

/// Editable inventory report. Layout is independent of the definition.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    /// Definition format version.
    pub version: u8,
    /// Display order of unique projected fields.
    pub columns: Vec<Field>,
    /// Optional predicate tree.
    pub filter: Option<Predicate>,
}

impl Definition {
    /// Compiles validated catalog identifiers and binds the value separately.
    /// Returns none for unsupported versions, duplicate columns or oversized trees.
    #[must_use]
    pub fn sql(&self) -> Option<String> {
        if self.version != 1 || self.columns.is_empty() || self.columns.len() > 5 {
            return None;
        }
        let mut columns = Vec::new();
        for field in &self.columns {
            if columns.contains(&field.name()) {
                return None;
            }
            columns.push(field.name());
        }
        let mut sql = format!("SELECT {}\nFROM inventory_v1", columns.join(", "));
        if let Some(filter) = &self.filter {
            sql.push_str("\nWHERE ");
            sql.push_str(&filter.emit(1, &mut 0)?);
        }
        sql.push_str("\nORDER BY item_id");
        Some(sql)
    }
}

/// Result of a bounded live preview. A missing cell denotes SQL NULL.
#[derive(Debug)]
pub struct Preview {
    /// Result headings, in projection order.
    pub columns: Vec<String>,
    /// Up to 100 rows.
    pub rows: Vec<Vec<Option<Cell>>>,
    /// Number of source Items in the analytical snapshot.
    pub sampled: usize,
    /// More Items existed at snapshot time.
    pub partial_source: bool,
    /// At least one additional result row exists.
    pub partial_result: bool,
}

/// Failures safe to report to the operator without SQL or operational schema.
#[derive(Debug, thiserror::Error)]
pub enum PreviewError {
    /// The request is invalid, unauthorized by the SQL policy, or exceeds the budget.
    #[error("query refused or preview budget exhausted")]
    Refused,
    /// The operational reader could not take a snapshot.
    #[error("inventory preview unavailable")]
    Unavailable,
}

/// SQLite result storage class. NULL is represented by the outer Option.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Cell {
    /// Exact SQLite integer.
    Integer(i64),
    /// Finite SQLite floating point value.
    Real(f64),
    /// Text, including identifiers with significant leading zeroes.
    Text(String),
}

impl std::fmt::Display for Cell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Integer(n) => n.fmt(f),
            Self::Real(n) => n.fmt(f),
            Self::Text(s) => s.fmt(f),
        }
    }
}

/// One private definition, without parameters or results. Zero id and revision
/// identify a new draft. Positive revisions are checked by the writer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    /// Definition identifier.
    pub id: i64,
    /// Revision opened for editing.
    pub revision: i64,
    /// Staff member's title.
    pub name: String,
    /// Original authoring language.
    pub mode: String,
    /// Versioned blocks or handwritten SQL.
    pub body: String,
}

/// Read-only history of one report, restricted to revisions the owner may open.
pub struct History {
    /// Stored definition at the requested revision, with the current report title.
    pub selected: Draft,
    /// Revision number, authoring mode and UTC save time, newest first.
    pub revisions: Vec<(i64, String, String)>,
}

/// A private library listing of ID, title, current revision, authoring mode and UTC save time (up to 100 definitions).
pub type Library = Vec<(i64, String, i64, String, String)>;
