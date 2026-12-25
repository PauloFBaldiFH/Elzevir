// SPDX-License-Identifier: GPL-3.0-or-later
//! Bounded block report definitions compiled against a versioned analytical source.

use elzevir_domain::acquisitions::{amount::AMOUNT_SCALE, totals::Balance};
use serde::{Deserialize, Serialize};

pub use super::catalog::Field;
use super::catalog::{
    Aggregation, BlockSource, BranchSource, FieldComparison, InventorySource, MAX_PROJECTION,
    Membership, MembershipKey, MembershipOperand,
};

/// A field predicate or a Boolean combination of child predicates.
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
    /// The optional field is absent.
    IsNull(Field),
    /// The optional field has a value, including zero.
    IsNotNull(Field),
    /// The binary field is one, independent of the run parameter.
    IsYes(Field),
    /// The binary field is zero, independent of the run parameter.
    IsNo(Field),
    /// Whether the Work has any of the listed catalog subject IDs.
    HasAnySubject(String),
    /// Whether any contribution credits one of the listed catalog Agents.
    HasAnyAgent(String),
    /// Whether a primary contribution credits one of the listed catalog Agents.
    HasAnyPrimaryAgent(String),
    /// Whether a contribution has any of the listed local role IDs.
    HasAnyRole(String),
    /// Agent ID and role ID required on one contribution, in that order.
    HasContribution([String; 2]),
    /// Whether any listed language term describes the content of the Work.
    HasAnyLanguage(String),
    /// Whether a direct outgoing link points to any listed Work ID.
    HasAnyRelatedWork(String),
    /// Whether any outgoing link has one of the listed relationship codes.
    HasAnyRelationKind(String),
    /// Whether any Instance of this Work has one of the listed identifier types.
    HasInstanceWithIdentifierKind(String),
    /// Whether the Instance has any of the listed identifier types.
    HasAnyIdentifierKind(String),
    /// Target Work ID and relationship code required on one outgoing link.
    HasWorkRelation([String; 2]),
    /// Both children are true.
    And(Box<[Self; 2]>),
    /// At least one child is true.
    Or(Box<[Self; 2]>),
    /// Negate the child.
    Not(Box<Self>),
}

impl Predicate {
    fn emit(
        &self,
        source: BlockSource,
        depth: usize,
        nodes: &mut usize,
        operands: &mut Vec<(Membership, MembershipKey<MembershipOperand>)>,
    ) -> Option<String> {
        *nodes += 1;
        if depth > 8 || *nodes > 32 {
            return None;
        }
        Some(match self {
            Self::HasAnySubject(list) => {
                MembershipOperand::sql(source.inventory()?, Membership::Subject, list, operands)?
            }
            Self::HasAnyAgent(list) => {
                MembershipOperand::sql(source.inventory()?, Membership::Agent, list, operands)?
            }
            Self::HasAnyPrimaryAgent(list) => MembershipOperand::sql(
                source.inventory()?,
                Membership::PrimaryAgent,
                list,
                operands,
            )?,
            Self::HasAnyRole(list) => {
                MembershipOperand::sql(source.inventory()?, Membership::Role, list, operands)?
            }
            Self::HasContribution(pair) => MembershipOperand::sql(
                source.inventory()?,
                Membership::Contribution,
                &pair.join(", "),
                operands,
            )?,
            Self::HasAnyLanguage(list) => {
                MembershipOperand::sql(source.inventory()?, Membership::Language, list, operands)?
            }
            Self::HasWorkRelation(pair) => MembershipOperand::sql(
                source.inventory()?,
                Membership::WorkLink,
                &pair.join(", "),
                operands,
            )?,
            Self::HasInstanceWithIdentifierKind(list) => MembershipOperand::sql(
                source.inventory()?,
                Membership::InstanceWithIdentifierKind,
                list,
                operands,
            )?,
            Self::HasAnyIdentifierKind(list) => MembershipOperand::sql(
                source.inventory()?,
                Membership::IdentifierKind,
                list,
                operands,
            )?,
            Self::HasAnyRelationKind(list) => MembershipOperand::sql(
                source.inventory()?,
                Membership::RelationKind,
                list,
                operands,
            )?,
            Self::HasAnyRelatedWork(list) => MembershipOperand::sql(
                source.inventory()?,
                Membership::RelatedWork,
                list,
                operands,
            )?,
            Self::Equal(field) => FieldComparison::EQ.sql(*field, source)?,
            Self::Greater(field) => FieldComparison::GT.sql(*field, source)?,
            Self::NotEqual(field) => FieldComparison::NE.sql(*field, source)?,
            Self::Less(field) => FieldComparison::LT.sql(*field, source)?,
            Self::LessOrEqual(field) => FieldComparison::LE.sql(*field, source)?,
            Self::GreaterOrEqual(field) => FieldComparison::GE.sql(*field, source)?,
            Self::IsNull(field) => FieldComparison::IS_NULL.sql(*field, source)?,
            Self::IsNotNull(field) => FieldComparison::IS_NOT_NULL.sql(*field, source)?,
            Self::IsYes(field) => FieldComparison::IS_YES.sql(*field, source)?,
            Self::IsNo(field) => FieldComparison::IS_NO.sql(*field, source)?,
            Self::Not(child) => {
                format!("NOT ({})", child.emit(source, depth + 1, nodes, operands)?)
            }
            Self::And(pair) | Self::Or(pair) => {
                let op = if matches!(self, Self::And(_)) {
                    "AND"
                } else {
                    "OR"
                };
                let [left, right] = pair.as_ref();
                let left = left.emit(source, depth + 1, nodes, operands)?;
                let right = right.emit(source, depth + 1, nodes, operands)?;
                format!("({left}) {op} ({right})")
            }
        })
    }
}

/// Editable block report. Layout is independent of the definition.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    /// Definition format version.
    pub version: u8,
    /// Aggregation over filtered source rows. Absent for detail rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<Aggregation>,
    /// Ordered partition keys for a count preview, independent of the measures.
    #[serde(default, skip_serializing_if = "Vec::is_empty", with = "group_keys")]
    pub group_by: Vec<Field>,
    /// Display order. A field may repeat with a different operation.
    pub columns: Vec<Field>,
    /// Optional predicate tree.
    pub filter: Option<Predicate>,
}

// Preserve the scalar representation in existing revisions and transfers.
mod group_keys {
    use super::Field;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Keys {
        One(Field),
        Many(Vec<Field>),
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(input: D) -> Result<Vec<Field>, D::Error> {
        Ok(match Option::<Keys>::deserialize(input)? {
            None => Vec::new(),
            Some(Keys::One(key)) => vec![key],
            Some(Keys::Many(keys)) => keys,
        })
    }

    pub(super) fn serialize<S: Serializer>(keys: &[Field], output: S) -> Result<S::Ok, S::Error> {
        match keys {
            [key] => key.serialize(output),
            _ => keys.serialize(output),
        }
    }
}

impl Definition {
    /// Compiles validated catalog identifiers and binds the value separately.
    /// Returns none for unsupported versions, duplicate columns or oversized trees.
    #[must_use]
    pub fn sql(&self) -> Option<String> {
        self.compile(InventorySource::for_version(self.version)?.into())
    }

    /// Only for the isolated assigned-branch aggregate, never an inventory query.
    #[must_use]
    pub fn branch_sql(&self) -> Option<String> {
        self.compile(BlockSource::Assigned(BranchSource::for_version(
            self.version,
        )?))
    }

    /// Only for the isolated fund projection after budget and fund authorization.
    #[must_use]
    pub fn fund_sql(&self) -> Option<String> {
        if self.version != BlockSource::FUND_VERSION {
            return None;
        }
        self.compile(BlockSource::FundOrders)
    }

    fn compile(&self, source: BlockSource) -> Option<String> {
        let names = |fields: &[Field]| {
            if fields.len() > source.fields().len() {
                return None;
            }
            let mut names = Vec::new();
            for field in fields {
                if !source.fields().contains(field) || names.contains(&field.name()) {
                    return None;
                }
                names.push(field.name());
            }
            Some(names)
        };
        if self.columns.is_empty() || (self.count.is_none() && !self.group_by.is_empty()) {
            return None;
        }
        let groups = names(&self.group_by)?;
        let projection = if let Some(count) = &self.count {
            source.inventory()?;
            if self.columns.len() + groups.len() > usize::from(MAX_PROJECTION)
                || self.columns.iter().any(|f| !source.fields().contains(f))
            {
                return None;
            }
            groups
                .iter()
                .copied()
                .map(str::to_owned)
                .chain(
                    count
                        .measures(&self.columns)?
                        .into_iter()
                        .map(|(field, op)| op.sql(field)),
                )
                .collect::<Vec<_>>()
                .join(", ")
        } else {
            names(&self.columns)?.join(", ")
        };
        let mut sql = format!("SELECT {projection}\nFROM {}", source.name());
        if let Some(filter) = &self.filter {
            sql.push_str("\nWHERE ");
            sql.push_str(&filter.emit(source, 1, &mut 0, &mut Vec::new())?);
        }
        if !groups.is_empty() {
            let keys = groups.join(", ");
            sql.push_str("\nGROUP BY ");
            sql.push_str(&keys);
            sql.push_str("\nORDER BY ");
            sql.push_str(&keys);
        } else if self.count.is_none() {
            sql.push_str("\nORDER BY ");
            sql.push_str(&source.key_sql());
        }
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
    /// Number of source entities in the analytical snapshot.
    pub sampled: usize,
    /// More entities existed at snapshot time.
    pub partial_source: bool,
    /// At least one additional result row exists.
    pub partial_result: bool,
}

/// Failures safe to report to the operator without SQL or operational schema.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum PreviewError {
    /// The request is invalid, unauthorized by the SQL policy, or exceeds the budget.
    #[error("query refused or preview budget exhausted")]
    Refused,
    /// The report was not saved or moved, for a reason the person can do something about.
    #[error(transparent)]
    Told(#[from] super::institution::ReportRefusal),
    /// The operational reader could not take a snapshot.
    #[error("inventory preview unavailable")]
    Unavailable,
}

/// Typed preview cell. NULL is represented by the outer Option.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Cell {
    /// A verified balance, exported as exact decimal text in JSON and spreadsheets.
    Amount(#[serde(serialize_with = "serialize_amount")] Balance),
    /// Exact SQLite integer.
    Integer(i64),
    /// Finite SQLite floating point value.
    Real(f64),
    /// Text, including identifiers with significant leading zeroes.
    Text(String),
}

fn serialize_amount<S: serde::Serializer>(
    amount: &Balance,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.collect_str(&Cell::Amount(*amount))
}

impl std::fmt::Display for Cell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Amount(amount) => {
                let units = amount.millionths();
                let sign = if units < 0 { "-" } else { "" };
                let scale = u128::from(AMOUNT_SCALE.unsigned_abs());
                let magnitude = units.unsigned_abs();
                write!(f, "{sign}{}.{:06}", magnitude / scale, magnitude % scale)
            }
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

/// Metadata for a prepared Studio response. No free text crosses the audit boundary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    /// True for handwritten SQL, false for blocks.
    pub sql: bool,
    /// Scope of the prepared response.
    pub operation: Operation,
    /// None for a screen response.
    pub download: Option<Download>,
    /// Present only for a verified private definition.
    pub saved: Option<RunRevision>,
    /// True for blocks run from their editor before they are saved.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unsaved: bool,
    /// The personal fields of a patron it showed or used, by their names in the report model.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub patron_fields: Vec<String>,
    /// The tool that got the records it lists, by its name in the Studio.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent_to: Option<String>,
}

/// The link is evaluated at read time and never stored in the audit.
pub struct RecentRun {
    /// UTC timestamp of the prepared response.
    pub at: String,
    /// Original event without any submitted text.
    pub run: Run,
    /// Whether the owner can currently inspect this exact revision.
    pub can_open: bool,
}

/// Stable identity of a saved definition at execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunRevision {
    /// Definition owned by the operator.
    pub report_id: i64,
    /// Revision that matched the submitted definition.
    pub revision: i64,
}

/// Scope of a Studio run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Operation {
    /// Sample, including operational projections.
    Preview,
    /// A live page.
    Browse,
    /// Full count.
    Count,
    /// Full grouped results.
    Summary,
    /// All matching detail rows.
    Full,
    /// A result that was kept, without a new run.
    Kept,
    /// The whole result, at the address of the report.
    Address,
}

/// File types available for prepared Studio results.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Download {
    /// Comma or semicolon separated.
    Csv,
    /// Tab separated.
    Tsv,
    /// Structured data.
    Json,
    /// `OpenDocument` spreadsheet.
    Ods,
    /// Excel workbook.
    Xlsx,
}

/// Read-only history of one report, restricted to revisions the owner may open.
pub struct History {
    /// Current recipients by ID and login, visible only to the owner.
    pub recipients: Vec<(i64, String)>,
    /// Stored definition at the requested revision, with the current report title.
    pub selected: Draft,
    /// Its revisions, newest first.
    pub revisions: Vec<Revision>,
    /// Whether it is of the institution, and not of the person who opened it.
    pub of_institution: bool,
}

/// One revision of a report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Revision {
    /// Its number, from 1.
    pub number: i64,
    /// Its authoring mode.
    pub mode: String,
    /// When it was saved, in UTC.
    pub saved_at: String,
    /// The login of who saved it, if the account is still there.
    pub saved_by: Option<String>,
}

/// A single owner preference, independent of the current report revision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LibraryChange {
    /// Grant or withdraw access to a specific revision as a new draft.
    Share {
        /// Only a current revision can change hands.
        revision: i64,
        /// Institution-local staff account.
        recipient: crate::staff::StaffId,
        /// True to grant, false to revoke.
        grant: bool,
    },
    /// Mark or unmark a report.
    Favorite(bool),
    /// Replace the category of a report of this person, clearing it when empty.
    Category(String),
    /// Put a report of the institution on the manager's page, or take it off: a choice of
    /// whoever may configure the system.
    Pin {
        /// The revision the page shows; when taking it off, whichever is there goes.
        revision: i64,
        /// True to put, false to take off.
        pinned: bool,
    },
    /// Give a report of this person to the institution.
    Give {
        /// The revision the person saw.
        revision: i64,
        /// Its title there, which no other report of the institution has.
        name: String,
        /// Where it stands.
        shelf: Option<super::institution::Shelf>,
    },
    /// Put a report of the institution on a shelf, or on none.
    Shelve(Option<super::institution::Shelf>),
    /// Remove a report of the institution.
    Remove {
        /// The revision the person saw.
        revision: i64,
        /// The title the person saw, which its History keeps.
        name: String,
    },
}

impl LibraryChange {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Share { .. } => "reports.share",
            Self::Category(_) => "reports.category",
            Self::Favorite(_) => "reports.favorite",
            Self::Pin { .. } => "reports.pin",
            Self::Give { .. } => "reports.give",
            Self::Shelve(_) => "reports.shelve",
            Self::Remove { .. } => "reports.remove",
        }
    }
}

/// Category names are single-line labels, including an empty label to clear.
#[must_use]
pub fn valid_category(name: &str) -> bool {
    !name.chars().any(char::is_control) && name.trim().chars().count() <= 60
}

/// One saved definition of a private library: ID, title, current revision, authoring mode, UTC save time, favorite status, category and whether the form opens it, which it does for SQL and for rows the report model does not have.
pub type SavedReport = (i64, String, i64, String, String, bool, String, bool);

/// A private library, up to 100 definitions.
pub type Library = Vec<SavedReport>;
