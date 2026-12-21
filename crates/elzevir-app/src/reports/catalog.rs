// SPDX-License-Identifier: GPL-3.0-or-later
//! Typed analytical vocabulary for reporting. Each source declares its row key.

use elzevir_domain::catalog::Vocabulary;
use serde::{Deserialize, Serialize};

use super::studio::Predicate;

/// A fund's direct order charges in the library's currency, without subtree rollups.
pub struct FundOrder {
    /// Budget-local fund code.
    pub code: String,
    /// Display name of this fund.
    pub name: String,
    /// The fund's own allocation in the selected budget.
    pub allocated: elzevir_domain::acquisitions::amount::Amount,
    /// Direct ordered and spent charges of lines and invoices at full precision.
    pub totals: elzevir_domain::acquisitions::totals::Totals,
}

/// A financial report never silently truncates a total.
pub enum FundOrders<T = Vec<FundOrder>> {
    /// All visible funds matching the prefix.
    Complete(T),
    /// The operator must narrow the code prefix.
    TooMany,
}

/// One grouping per run. Daily totals remain the default for existing forms.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CirculationGrouping {
    /// One row per active local day.
    #[default]
    Day,
    /// One row per active patron category over the selected period.
    Category,
}

impl CirculationGrouping {
    /// Localized dimension heading for the table and CSV.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Day => "studio-circulation-day",
            Self::Category => "studio-circulation-category",
        }
    }
}

/// The single dimension returned by a branch-scoped circulation query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CirculationGroup {
    /// Day in the recorded offset of each event.
    Day(jiff::civil::Date),
    /// Category name, absent for missing or deleted historical categories.
    Category(Option<String>),
}

/// Counts for one group at a single assigned desk. No event or patron identifiers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CirculationRow {
    /// Local date or patron category.
    pub group: CirculationGroup,
    /// Open and completed loans issued at this desk.
    pub checkouts: u64,
    /// Loans received at this desk, including anonymized returns.
    pub returns: u64,
}

/// A grouped count shared by the table, charts, totals and CSV.
pub struct CountMeasure<Row> {
    /// Translation key for the column and chart.
    pub label: &'static str,
    /// Count for one group.
    pub value: fn(&Row) -> u64,
}

/// Published circulation measures in presentation order.
pub const CIRCULATION_MEASURES: [CountMeasure<CirculationRow>; 2] = [
    CountMeasure {
        label: Field::Checkouts.dictionary_entry().1,
        value: |d| d.checkouts,
    },
    CountMeasure {
        label: Field::Returns.dictionary_entry().1,
        value: |d| d.returns,
    },
];

/// Institutional circulation measures, including uses that have no patron.
pub const BRANCH_CIRCULATION_MEASURES: [CountMeasure<super::CirculationLine>; 3] = [
    CountMeasure {
        label: Field::Checkouts.dictionary_entry().1,
        value: |line| line.checkouts,
    },
    CountMeasure {
        label: Field::Returns.dictionary_entry().1,
        value: |line| line.returns,
    },
    CountMeasure {
        label: Field::LocalUses.dictionary_entry().1,
        value: |line| line.local_uses,
    },
];

/// Current registrations and the subset active since the selected date.
pub const PATRON_MEASURES: [CountMeasure<super::PatronsLine>; 2] = [
    CountMeasure {
        label: Field::Registered.dictionary_entry().1,
        value: |line| line.patrons,
    },
    CountMeasure {
        label: Field::Active.dictionary_entry().1,
        value: |line| line.active,
    },
];

/// Public name of the isolated Item projection.
pub const INVENTORY_SOURCE: &str = "inventory_v1";

/// Block definitions for scoped operational aggregates use a separate version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum BranchSource {
    /// Events in a bounded local period.
    Circulation = 101,
    /// Current home registrations with an inclusive activity threshold.
    Patrons = 102,
}

impl BranchSource {
    /// Resolve only sources that require current circulation grants.
    #[must_use]
    pub fn for_version(version: u8) -> Option<Self> {
        [Self::Circulation, Self::Patrons]
            .into_iter()
            .find(|source| *source as u8 == version)
    }
}

/// Only inventory sources can be selected in handwritten SQL.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockSource {
    /// Institution-wide catalog source.
    Inventory(InventorySource),
    /// One aggregate row per assigned branch.
    Assigned(BranchSource),
    /// Direct charges per permitted fund in one budget.
    FundOrders,
}

impl From<InventorySource> for BlockSource {
    fn from(source: InventorySource) -> Self {
        Self::Inventory(source)
    }
}

impl BlockSource {
    /// Block definition version for the budget-scoped projection.
    pub const FUND_VERSION: u8 = 103;

    /// SQL name and localized description in this source's dictionary.
    #[must_use]
    pub fn dictionary_entry(self, field: Field) -> (&'static str, &'static str) {
        if field == Field::HubId && !self.nullable(field) {
            (field.name(), "studio-hub-id")
        } else {
            field.dictionary_entry()
        }
    }

    /// Name in the disposable database.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Inventory(source) => source.name(),
            Self::FundOrders => "fund_orders_v1",
            Self::Assigned(BranchSource::Circulation) => "branch_circulation_v1",
            Self::Assigned(BranchSource::Patrons) => "branch_patrons_v1",
        }
    }

    /// Columns in insertion order.
    #[must_use]
    pub const fn fields(self) -> &'static [Field] {
        match self {
            Self::Inventory(source) => source.fields(),
            Self::FundOrders => &[
                Field::FundCode,
                Field::FundName,
                Field::AllocatedAmount,
                Field::OrderedAmount,
                Field::SpentAmount,
                Field::AvailableAmount,
            ],
            Self::Assigned(BranchSource::Patrons) => {
                &[Field::BranchName, Field::Registered, Field::Active]
            }
            Self::Assigned(BranchSource::Circulation) => &[
                Field::BranchName,
                Field::Checkouts,
                Field::Returns,
                Field::LocalUses,
            ],
        }
    }

    pub(super) fn inventory(self) -> Option<InventorySource> {
        match self {
            Self::Inventory(source) => Some(source),
            Self::Assigned(_) | Self::FundOrders => None,
        }
    }

    /// Only inventory sources support optional fields.
    #[must_use]
    pub fn nullable(self, field: Field) -> bool {
        self.inventory().is_some_and(|s| s.nullable(field))
    }

    /// Membership filters available for this projection.
    pub fn memberships(self) -> impl Iterator<Item = Membership> {
        self.inventory()
            .into_iter()
            .flat_map(InventorySource::memberships)
    }

    /// Preserve the authorized insertion order for operational rows.
    #[must_use]
    pub fn key_sql(self) -> String {
        self.inventory()
            .map_or_else(|| "rowid".into(), InventorySource::key_sql)
    }
}

/// Versioned analytical relations available to inventory staff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum InventorySource {
    /// Original five required inventory fields.
    Inventory = 1,
    /// Inventory with functional relationships to Work and optional Hub.
    Bibliographic = 2,
    /// One row per Work, including Works without Instances.
    Works = 3,
    /// One row per Instance, including Instances without Items.
    Instances = 4,
    /// One row per ordered contribution to a Work.
    Contributions = 5,
    /// One row per catalog Agent, including those with no Work contributions.
    Agents = 6,
    /// One row per Hub, including Hubs without Works.
    Hubs = 7,
    /// One row per ordered subject assignment on a Work.
    WorkSubjects = 8,
    /// One row per catalog subject, including those with no Work assignments.
    Subjects = 9,
    /// One row per ordered content language of a Work.
    WorkLanguages = 10,
    /// One row per stored, directed relationship between Works.
    WorkRelations = 11,
    /// One row per ordered identifier on an Instance.
    InstanceIdentifiers = 12,
    /// One row per Work with exact totals across all its Instances.
    WorkHoldings = 13,
    /// One row per Instance with exact Item totals, including empty Instances.
    InstanceHoldings = 14,
    /// One row per Hub with exact totals across all linked Works.
    HubHoldings = 15,
}

impl InventorySource {
    /// Published sources understood by the SQL and block editors.
    pub const ALL: [Self; 15] = [
        Self::Inventory,
        Self::Bibliographic,
        Self::Works,
        Self::Instances,
        Self::Contributions,
        Self::Agents,
        Self::Hubs,
        Self::WorkSubjects,
        Self::Subjects,
        Self::WorkLanguages,
        Self::WorkRelations,
        Self::InstanceIdentifiers,
        Self::WorkHoldings,
        Self::InstanceHoldings,
        Self::HubHoldings,
    ];

    /// Source used by a saved block definition.
    #[must_use]
    pub const fn for_version(version: u8) -> Option<Self> {
        match version {
            1 => Some(Self::Inventory),
            2 => Some(Self::Bibliographic),
            3 => Some(Self::Works),
            4 => Some(Self::Instances),
            5 => Some(Self::Contributions),
            6 => Some(Self::Agents),
            7 => Some(Self::Hubs),
            8 => Some(Self::WorkSubjects),
            9 => Some(Self::Subjects),
            10 => Some(Self::WorkLanguages),
            11 => Some(Self::WorkRelations),
            12 => Some(Self::InstanceIdentifiers),
            13 => Some(Self::WorkHoldings),
            14 => Some(Self::InstanceHoldings),
            15 => Some(Self::HubHoldings),
            _ => None,
        }
    }

    /// Public analytical relation name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Inventory => INVENTORY_SOURCE,
            Self::Bibliographic => "inventory_v2",
            Self::Works => "works_v1",
            Self::Instances => "instances_v1",
            Self::Contributions => "contributions_v1",
            Self::Agents => "agents_v1",
            Self::Hubs => "hubs_v1",
            Self::WorkSubjects => "work_subjects_v1",
            Self::Subjects => "subjects_v1",
            Self::WorkLanguages => "work_languages_v1",
            Self::WorkRelations => "work_relations_v1",
            Self::InstanceIdentifiers => "instance_identifiers_v1",
            Self::WorkHoldings => "work_holdings_v1",
            Self::InstanceHoldings => "instance_holdings_v1",
            Self::HubHoldings => "hub_holdings_v1",
        }
    }

    /// Recognizes a source identifier using SQLite's case rules.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|source| source.name().eq_ignore_ascii_case(name))
    }

    /// Leading columns that uniquely identify one row, in pagination order.
    #[must_use]
    pub const fn row_key(self) -> &'static [Field] {
        match self {
            Self::Inventory | Self::Bibliographic => &[Field::ItemId],
            Self::Works | Self::WorkHoldings => &[Field::WorkId],
            Self::Hubs | Self::HubHoldings => &[Field::HubId],
            Self::WorkSubjects => &[Field::WorkId, Field::SubjectPosition],
            Self::Subjects => &[Field::SubjectId],
            Self::WorkLanguages => &[Field::WorkId, Field::LanguagePosition],
            Self::WorkRelations => &[Field::WorkId, Field::RelationPosition],
            Self::InstanceIdentifiers => &[Field::InstanceId, Field::IdentifierPosition],
            Self::Agents => &[Field::AgentId],
            Self::Instances | Self::InstanceHoldings => &[Field::InstanceId],
            Self::Contributions => &[Field::WorkId, Field::ContributionPosition],
        }
    }

    /// Canonical SQL column list for the primary key and ascending order.
    #[must_use]
    pub fn key_sql(self) -> String {
        self.row_key()
            .iter()
            .map(|f| f.name())
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Binary dimension used in the full-count chart.
    #[must_use]
    pub const fn count_dimension(self) -> Field {
        match self {
            Self::Inventory | Self::Bibliographic => Field::Withdrawn,
            Self::HubHoldings
            | Self::Works
            | Self::WorkHoldings
            | Self::Instances
            | Self::InstanceHoldings => Field::HasItems,
            Self::Contributions => Field::IsPrimary,
            Self::Agents => Field::HasContributions,
            Self::Hubs => Field::HasWorks,
            Self::WorkSubjects => Field::IsUncontrolled,
            Self::Subjects => Field::HasAssignments,
            Self::WorkLanguages | Self::InstanceIdentifiers => Field::IsFirst,
            Self::WorkRelations => Field::RelatedHasItems,
        }
    }

    /// Relationships available at the current parent grain.
    pub fn memberships(self) -> impl Iterator<Item = Membership> {
        Membership::ALL
            .into_iter()
            .filter(move |&relation| self.allows_membership(relation))
    }

    /// Only parent projections with the required key can use a membership filter.
    #[must_use]
    pub fn allows_membership(self, relation: Membership) -> bool {
        let work = matches!(self, Self::Works | Self::WorkHoldings);
        if relation == Membership::InstanceWithIdentifierKind {
            return work;
        }
        (work
            || matches!(
                self,
                Self::Instances | Self::InstanceHoldings | Self::Bibliographic
            ))
            && self.fields().contains(&relation.parent())
    }

    /// Available columns in snapshot order.
    #[must_use]
    pub const fn fields(self) -> &'static [Field] {
        match self {
            Self::Inventory => &Field::ALL,
            Self::Bibliographic => &Field::BIBLIOGRAPHIC,
            Self::Contributions => &[
                Field::WorkId,
                Field::ContributionPosition,
                Field::AgentId,
                Field::RoleId,
                Field::IsPrimary,
            ],
            Self::WorkSubjects => &[
                Field::WorkId,
                Field::SubjectPosition,
                Field::SubjectId,
                Field::ThesaurusId,
                Field::IsUncontrolled,
            ],
            Self::Subjects => &[
                Field::SubjectId,
                Field::SubjectKind,
                Field::ThesaurusId,
                Field::IsUncontrolled,
                Field::HasAssignments,
            ],
            Self::InstanceIdentifiers => &[
                Field::InstanceId,
                Field::IdentifierPosition,
                Field::WorkId,
                Field::IdentifierKind,
                Field::IdentifierClass,
                Field::IsFirst,
            ],
            Self::WorkRelations => &[
                Field::WorkId,
                Field::RelationPosition,
                Field::RelationKind,
                Field::RelatedWorkId,
                Field::RelationProperty,
                Field::RelatedHasItems,
            ],
            Self::WorkLanguages => &[
                Field::WorkId,
                Field::LanguagePosition,
                Field::LanguageId,
                Field::LanguageCode,
                Field::IsFirst,
            ],
            Self::HubHoldings => &[
                Field::HubId,
                Field::WorkCount,
                Field::InstanceCount,
                Field::ItemCount,
                Field::WithdrawnCount,
                Field::HasItems,
            ],
            Self::WorkHoldings => &[
                Field::WorkId,
                Field::HubId,
                Field::InstanceCount,
                Field::ItemCount,
                Field::WithdrawnCount,
                Field::HasItems,
            ],
            Self::Works => &[Field::WorkId, Field::HubId, Field::HasItems],
            Self::Hubs => &[Field::HubId, Field::HasWorks],
            Self::Agents => &[Field::AgentId, Field::AgentKind, Field::HasContributions],
            Self::InstanceHoldings => &[
                Field::InstanceId,
                Field::WorkId,
                Field::HubId,
                Field::ItemCount,
                Field::WithdrawnCount,
                Field::HasItems,
            ],
            Self::Instances => &[
                Field::InstanceId,
                Field::WorkId,
                Field::HubId,
                Field::HasItems,
            ],
        }
    }

    /// Optional relationships become required identifiers at their own grain.
    #[must_use]
    pub fn nullable(self, field: Field) -> bool {
        field.nullable() && !self.row_key().contains(&field)
    }

    /// Resolves only fields available to this source.
    #[must_use]
    pub fn field(self, name: &str) -> Option<Field> {
        self.fields()
            .iter()
            .copied()
            .find(|field| field.name().eq_ignore_ascii_case(name))
    }
}

/// Output budget shared by the isolated SQLite connection and the editor.
pub const MAX_PROJECTION: u8 = 16;

/// Existing reports use one scalar operation. Per-column reports pair by position.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(untagged)]
pub enum Aggregation {
    /// Apply the same operation to every column.
    Uniform(ColumnAggregate),
    /// One operation per selected field, including repeated fields.
    ByColumn(Vec<ColumnAggregate>),
}

impl Aggregation {
    pub(super) fn measures(&self, columns: &[Field]) -> Option<Vec<(Field, ColumnAggregate)>> {
        let operations = match self {
            Self::Uniform(op) => vec![*op; columns.len()],
            Self::ByColumn(ops) if ops.len() == columns.len() => ops.clone(),
            Self::ByColumn(_) => return None,
        };
        let mut pairs = Vec::new();
        for (&field, op) in columns.iter().zip(operations) {
            if !op.accepts(field) || pairs.contains(&(field, op)) {
                return None;
            }
            pairs.push((field, op));
        }
        Some(pairs)
    }
}

/// Operation shared by block previews and snapshot summaries.
/// The serialized definition retains the original `count` key.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ColumnAggregate {
    /// Count all non-NULL occurrences, including repeated values.
    Present,
    /// Count unique non-NULL values.
    Distinct,
    /// Total of the observed quantities.
    Sum,
    /// Arithmetic mean of the observed quantities.
    Avg,
    /// Smallest quantity.
    Min,
    /// Largest quantity.
    Max,
}

impl Field {
    /// Holdings totals at the published Hub, Work or Instance grain.
    #[must_use]
    pub const fn is_quantity(self) -> bool {
        matches!(
            self,
            Self::WorkCount | Self::InstanceCount | Self::ItemCount | Self::WithdrawnCount
        )
    }
}

impl ColumnAggregate {
    pub(super) fn accepts(self, field: Field) -> bool {
        matches!(self, Self::Present | Self::Distinct) || field.is_quantity()
    }

    pub(super) fn sql(self, field: Field) -> String {
        let function = match self {
            Self::Present | Self::Distinct => "COUNT",
            Self::Sum => "SUM",
            Self::Avg => "AVG",
            Self::Min => "MIN",
            Self::Max => "MAX",
        };
        let modifier = if self == Self::Distinct {
            "DISTINCT "
        } else {
            ""
        };
        format!("{function}({modifier}{})", field.name())
    }
}

/// Aggregates permitted over the integer inventory projection.
pub const INTEGER_AGGREGATES: [&str; 5] = ["count", "sum", "min", "max", "avg"];

/// Values admitted to the isolated reporting projection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FieldType {
    /// Exact millionths of the library currency.
    Amount,
    /// Display text, with no integer comparisons.
    Text,
    /// Integer identifier, position or flag.
    Integer,
    /// A BIBFRAME property derived from a known Work relationship kind.
    RelationProperty,
    /// A BIBFRAME class derived from a known Instance identifier kind.
    IdentifierClass,
    /// A validated three-letter language code.
    LanguageCode,
}

/// Stable analytical identifiers across supported sources.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    /// Budget-local code.
    FundCode,
    /// Fund label.
    FundName,
    /// Allocation for this fund.
    AllocatedAmount,
    /// Direct charges on received lines.
    SpentAmount,
    /// Allocation less direct charges, possibly negative.
    AvailableAmount,
    /// Unreceived direct order charges in the library currency.
    OrderedAmount,
    /// Non-anonymized registrations at this home branch.
    Registered,
    /// Registrations with a checkout on or after the threshold.
    Active,
    /// Name of the assigned desk.
    BranchName,
    /// Issues at the desk.
    Checkouts,
    /// Returns received at the desk.
    Returns,
    /// Local uses recorded at the desk.
    LocalUses,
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
    /// Work embodied by the Item’s Instance.
    WorkId,
    /// Catalog Hub identifier, optional when reached through a Work.
    HubId,
    /// Works linked to the Hub, including those without Instances.
    WorkCount,
    /// All Instances of the selected Hub or Work, including those without Items.
    InstanceCount,
    /// Items belonging to the selected Hub, Work or Instance, including withdrawn Items.
    ItemCount,
    /// Items in the total with a nonzero withdrawal flag.
    WithdrawnCount,
    /// One if any Item belongs to this entity, including withdrawn Items.
    HasItems,
    /// One when the Hub has at least one Work expression.
    HasWorks,
    /// Stored ordinal within the Work.
    ContributionPosition,
    /// Stored ordinal of a subject assignment within the Work.
    SubjectPosition,
    /// Stored ordinal of an identifier within the Instance.
    IdentifierPosition,
    /// Stable numeric code of the identifier kind.
    IdentifierKind,
    /// Local BIBFRAME class name, absent for an unknown kind.
    IdentifierClass,
    /// Stored ordinal of a relationship within the source Work.
    RelationPosition,
    /// Stable numeric code of the Work relationship.
    RelationKind,
    /// Identifier of the target Work.
    RelatedWorkId,
    /// Local BIBFRAME property name, absent for an unknown kind.
    RelationProperty,
    /// Whether the target Work has any Items across its Instances.
    RelatedHasItems,
    /// Stored ordinal of a content language within the Work.
    LanguagePosition,
    /// Local language vocabulary term ID.
    LanguageId,
    /// Catalog language code, absent for malformed terms.
    LanguageCode,
    /// First stored position within the parent, independent of any filters.
    IsFirst,
    /// Local catalog subject ID.
    SubjectId,
    /// Stable catalog code for what a subject heading names.
    SubjectKind,
    /// One when at least one Work uses this subject.
    HasAssignments,
    /// Optional catalog term identifying the subject vocabulary.
    ThesaurusId,
    /// One for an uncontrolled index term.
    IsUncontrolled,
    /// Bibliographic authority participating in the contribution.
    AgentId,
    /// Stable catalog code for the BIBFRAME Agent class.
    AgentKind,
    /// One when at least one Work credits this Agent.
    HasContributions,
    /// Optional controlled role term identifier.
    RoleId,
    /// Primary contribution flag, zero or one.
    IsPrimary,
}

impl Field {
    /// Type shared by the store projection and predicate validation.
    #[must_use]
    pub const fn field_type(self) -> FieldType {
        match self {
            Self::LanguageCode => FieldType::LanguageCode,
            Self::RelationProperty => FieldType::RelationProperty,
            Self::IdentifierClass => FieldType::IdentifierClass,
            Self::BranchName | Self::FundCode | Self::FundName => FieldType::Text,
            Self::AllocatedAmount
            | Self::OrderedAmount
            | Self::SpentAmount
            | Self::AvailableAmount => FieldType::Amount,
            _ => FieldType::Integer,
        }
    }

    /// Fields in v1 dictionary and snapshot order. All are required integers.
    pub const ALL: [Self; 5] = [
        Self::ItemId,
        Self::InstanceId,
        Self::HomeBranchId,
        Self::HoldingBranchId,
        Self::Withdrawn,
    ];

    const BIBLIOGRAPHIC: [Self; 7] = {
        let [item, instance, home, holding, withdrawn] = Self::ALL;
        [
            item,
            instance,
            home,
            holding,
            withdrawn,
            Self::WorkId,
            Self::HubId,
        ]
    };

    /// Whether a relationship can be absent while the source Item remains.
    #[must_use]
    pub const fn nullable(self) -> bool {
        matches!(
            self,
            Self::HubId
                | Self::RoleId
                | Self::ThesaurusId
                | Self::LanguageCode
                | Self::RelationProperty
                | Self::IdentifierClass
        )
    }

    /// Stable SQL identifier and Fluent description key.
    #[must_use]
    pub const fn dictionary_entry(self) -> (&'static str, &'static str) {
        match self {
            Self::FundCode => ("fund_code", "funds-code"),
            Self::FundName => ("fund_name", "funds-name"),
            Self::AllocatedAmount => ("allocated_amount", "studio-fund-allocated"),
            Self::SpentAmount => ("spent_amount", "funds-spent"),
            Self::AvailableAmount => ("available_amount", "funds-available"),
            Self::OrderedAmount => ("ordered_amount", "funds-ordered"),
            Self::Registered => ("registered", "reports-patron-count"),
            Self::Active => ("active", "reports-active"),
            Self::BranchName => ("branch_name", "reports-branch"),
            Self::Checkouts => ("checkouts", "reports-checkouts"),
            Self::Returns => ("returns", "reports-returns"),
            Self::LocalUses => ("local_uses", "reports-local-uses"),
            Self::ItemId => ("item_id", "studio-item"),
            Self::InstanceId => ("instance_id", "studio-instance"),
            Self::HomeBranchId => ("home_branch_id", "studio-home"),
            Self::HoldingBranchId => ("holding_branch_id", "studio-holding"),
            Self::WorkId => ("work_id", "studio-work"),
            Self::HubId => ("hub_id", "studio-hub"),
            Self::Withdrawn => ("withdrawn", "studio-withdrawn"),
            Self::WorkCount => ("work_count", "studio-work-count"),
            Self::InstanceCount => ("instance_count", "studio-instance-count"),
            Self::ItemCount => ("item_count", "studio-item-count"),
            Self::WithdrawnCount => ("withdrawn_count", "studio-withdrawn-count"),
            Self::HasItems => ("has_items", "studio-has-items"),
            Self::HasWorks => ("has_works", "studio-has-works"),
            Self::ContributionPosition => ("contribution_position", "studio-contribution-position"),
            Self::AgentId => ("agent_id", "studio-agent-id"),
            Self::RoleId => ("role_id", "studio-role-id"),
            Self::AgentKind => ("agent_kind", "studio-agent-kind"),
            Self::HasContributions => ("has_contributions", "studio-has-contributions"),
            Self::IsPrimary => ("is_primary", "studio-primary-flag"),
            Self::SubjectPosition => ("subject_position", "studio-subject-position"),
            Self::RelationPosition => ("relation_position", "studio-relation-position"),
            Self::IdentifierPosition => ("identifier_position", "studio-identifier-position"),
            Self::IdentifierKind => ("identifier_kind", "studio-identifier-kind"),
            Self::IdentifierClass => ("identifier_class", "studio-identifier-class"),
            Self::RelationKind => ("relation_kind", "studio-relation-kind"),
            Self::RelatedWorkId => ("related_work_id", "studio-related-work-id"),
            Self::RelationProperty => ("relation_property", "studio-relation-property"),
            Self::RelatedHasItems => ("related_has_items", "studio-related-has-items"),
            Self::LanguagePosition => ("language_position", "studio-language-position"),
            Self::LanguageId => ("language_id", "studio-language-id"),
            Self::LanguageCode => ("language_code", "studio-language-code"),
            Self::IsFirst => ("is_first", "studio-is-first"),
            Self::SubjectId => ("subject_id", "studio-subject-id"),
            Self::SubjectKind => ("subject_kind", "studio-subject-kind"),
            Self::HasAssignments => ("has_assignments", "studio-has-assignments"),
            Self::ThesaurusId => ("thesaurus_id", "studio-thesaurus-id"),
            Self::IsUncontrolled => ("is_uncontrolled", "studio-uncontrolled-flag"),
        }
    }

    /// Public SQL identifier, independent of storage.
    #[must_use]
    pub const fn name(self) -> &'static str {
        self.dictionary_entry().0
    }

    /// Resolves a v1 SQL identifier using SQLite's ASCII case rules.
    #[must_use]
    pub fn from_sql_name(name: &str) -> Option<Self> {
        InventorySource::Inventory.field(name)
    }
}

/// What a comparison requires in addition to the selected field.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ComparisonInput {
    /// Compare a number with the run parameter.
    Parameter,
    /// Check whether a nullable field is populated.
    Presence,
    /// Check the fixed zero or one value of a binary indicator.
    Flag,
}

/// A field predicate offered by the block editor.
#[derive(Clone, Copy)]
pub struct FieldComparison {
    /// Stable key in the saved block JSON.
    pub block: &'static str,
    /// Fluent label for the operator palette.
    pub label: &'static str,
    /// Canonical SQL spelling.
    pub symbol: &'static str,
    /// Selects the eligible fields and controls parameter binding.
    pub input: ComparisonInput,
    pub(super) build: fn(Field) -> Predicate,
}

impl FieldComparison {
    const fn new(
        block: &'static str,
        label: &'static str,
        symbol: &'static str,
        build: fn(Field) -> Predicate,
    ) -> Self {
        Self {
            block,
            label,
            symbol,
            input: ComparisonInput::Parameter,
            build,
        }
    }
    /// Tests whether a field can be compared with the parameter.
    pub const EQ: Self = Self::new("equal", "studio-equal", "=", Predicate::Equal);
    pub(super) const GT: Self = Self::new("greater", "studio-greater", ">", Predicate::Greater);
    pub(super) const NE: Self =
        Self::new("not_equal", "studio-not-equal", "<>", Predicate::NotEqual);
    pub(super) const LT: Self = Self::new("less", "studio-less", "<", Predicate::Less);
    pub(super) const LE: Self = Self::new(
        "less_or_equal",
        "studio-less-or-equal",
        "<=",
        Predicate::LessOrEqual,
    );
    pub(super) const GE: Self = Self::new(
        "greater_or_equal",
        "studio-greater-or-equal",
        ">=",
        Predicate::GreaterOrEqual,
    );

    pub(super) const IS_NULL: Self = Self {
        input: ComparisonInput::Presence,
        ..Self::new("is_null", "studio-is-null", "IS NULL", Predicate::IsNull)
    };
    pub(super) const IS_NOT_NULL: Self = Self {
        input: ComparisonInput::Presence,
        ..Self::new(
            "is_not_null",
            "studio-is-not-null",
            "IS NOT NULL",
            Predicate::IsNotNull,
        )
    };

    /// A fixed positive answer for binary fields in the current source.
    pub const IS_YES: Self = Self {
        input: ComparisonInput::Flag,
        ..Self::new("is_yes", "studio-is-yes", "= 1", Predicate::IsYes)
    };
    pub(super) const IS_NO: Self = Self {
        input: ComparisonInput::Flag,
        ..Self::new("is_no", "studio-is-no", "= 0", Predicate::IsNo)
    };

    /// Palette order for field predicates.
    pub const ALL: [Self; 10] = [
        Self::EQ,
        Self::GT,
        Self::NE,
        Self::LT,
        Self::LE,
        Self::GE,
        Self::IS_NULL,
        Self::IS_NOT_NULL,
        Self::IS_YES,
        Self::IS_NO,
    ];

    /// Checks source membership and the field contract for this operator.
    #[must_use]
    pub fn accepts(self, source: impl Into<BlockSource>, field: Field) -> bool {
        let source = source.into();
        source.fields().contains(&field)
            && match self.input {
                ComparisonInput::Parameter => {
                    matches!(field.field_type(), FieldType::Integer | FieldType::Amount)
                }
                ComparisonInput::Presence => source.nullable(field),
                ComparisonInput::Flag => matches!(
                    field,
                    Field::Withdrawn
                        | Field::HasItems
                        | Field::HasWorks
                        | Field::HasContributions
                        | Field::HasAssignments
                        | Field::IsPrimary
                        | Field::IsUncontrolled
                        | Field::IsFirst
                        | Field::RelatedHasItems
                ),
            }
    }

    pub(super) fn parse(symbol: &str, source: InventorySource, field: Field) -> Option<Predicate> {
        let canonical = if symbol == "!=" { "<>" } else { symbol };
        Self::ALL
            .iter()
            .find(|op| op.symbol == canonical && op.accepts(source, field))
            .map(|op| (op.build)(field))
    }

    pub(super) fn sql(self, field: Field, source: BlockSource) -> Option<String> {
        let operand = if self.input == ComparisonInput::Parameter {
            " :value"
        } else {
            ""
        };
        self.accepts(source, field)
            .then(|| format!("{} {}{operand}", field.name(), self.symbol))
    }
}

/// A repeated relationship tested without expanding the parent rows.
#[derive(Clone, Copy, Eq, PartialEq, Hash)]
pub enum Membership {
    /// Subject assignments on the Work.
    Subject,
    /// Agents credited through any contribution to the Work.
    Agent,
    /// Agents credited through a primary contribution to the Work.
    PrimaryAgent,
    /// Relator terms identifying the roles of contributors to the Work.
    Role,
    /// One Agent and role on the same contribution.
    Contribution,
    /// Language vocabulary terms assigned to the content of the Work.
    Language,
    /// Direct destinations of links stored on the source Work.
    RelatedWork,
    /// Kinds of outgoing links, regardless of destination.
    RelationKind,
    /// Destination and kind on one direct link from the Work.
    WorkLink,
    /// Identifier types on any Instance of the Work.
    InstanceWithIdentifierKind,
    /// Identifier types on the Instance itself.
    IdentifierKind,
}

impl Membership {
    const ALL: [Self; 11] = [
        Self::Subject,
        Self::Agent,
        Self::PrimaryAgent,
        Self::Role,
        Self::Contribution,
        Self::Language,
        Self::RelatedWork,
        Self::RelationKind,
        Self::WorkLink,
        Self::InstanceWithIdentifierKind,
        Self::IdentifierKind,
    ];

    /// Required first SQL argument and key for the snapshot lookup.
    #[must_use]
    pub const fn parent(self) -> Field {
        match self {
            Self::IdentifierKind => Field::InstanceId,
            _ => Field::WorkId,
        }
    }

    /// Ordered operand fields. One field accepts alternatives, two require a pair.
    #[must_use]
    pub const fn targets(self) -> &'static [Field] {
        match self {
            Self::Subject => &[Field::SubjectId],
            Self::Agent | Self::PrimaryAgent => &[Field::AgentId],
            Self::Role => &[Field::RoleId],
            Self::Contribution => &[Field::AgentId, Field::RoleId],
            Self::Language => &[Field::LanguageId],
            Self::RelatedWork => &[Field::RelatedWorkId],
            Self::IdentifierKind | Self::InstanceWithIdentifierKind => &[Field::IdentifierKind],
            Self::RelationKind => &[Field::RelationKind],
            Self::WorkLink => &[Field::RelatedWorkId, Field::RelationKind],
        }
    }

    /// Both operands must match the same stored relationship.
    #[must_use]
    pub const fn requires_pair(self) -> bool {
        self.targets().len() == 2
    }

    /// Stable SQL function and saved block name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Subject => "has_any_subject",
            Self::Agent => "has_any_agent",
            Self::PrimaryAgent => "has_any_primary_agent",
            Self::Role => "has_any_role",
            Self::Contribution => "has_contribution",
            Self::Language => "has_any_language",
            Self::RelatedWork => "has_any_related_work",
            Self::InstanceWithIdentifierKind => "has_instance_with_identifier_kind",
            Self::IdentifierKind => "has_any_identifier_kind",
            Self::RelationKind => "has_any_relation_kind",
            Self::WorkLink => "has_work_relation",
        }
    }

    /// Recognize a membership function using SQLite identifier case rules.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|relation| relation.name().eq_ignore_ascii_case(name))
    }

    /// Build a block from the list edited by staff.
    #[must_use]
    pub fn predicate(self, list: String) -> Option<Predicate> {
        fn pair(list: &str) -> Option<[String; 2]> {
            let (first, second) = list.split_once(',')?;
            Some([first, second].map(|value| value.trim_ascii().to_owned()))
        }

        Some(match self {
            Self::Subject => Predicate::HasAnySubject(list),
            Self::Agent => Predicate::HasAnyAgent(list),
            Self::PrimaryAgent => Predicate::HasAnyPrimaryAgent(list),
            Self::Role => Predicate::HasAnyRole(list),
            Self::Contribution => Predicate::HasContribution(pair(&list)?),
            Self::WorkLink => Predicate::HasWorkRelation(pair(&list)?),
            Self::Language => Predicate::HasAnyLanguage(list),
            Self::RelatedWork => Predicate::HasAnyRelatedWork(list),
            Self::InstanceWithIdentifierKind => Predicate::HasInstanceWithIdentifierKind(list),
            Self::IdentifierKind => Predicate::HasAnyIdentifierKind(list),
            Self::RelationKind => Predicate::HasAnyRelationKind(list),
        })
    }
}

/// Fixed catalog reads for the Work subject and contribution filters.
pub enum HeadingLookup {
    /// Continue after the last displayed entry in heading and ID order.
    Prefix {
        /// Literal start of a catalog heading.
        prefix: String,
        /// Local ID of the last result, absent on the first page.
        after: Option<i64>,
    },
    /// Resolve only the literal IDs in an existing filter.
    Selected(Vec<MembershipOperand>),
}

/// A local authority heading for display in the block editor only.
#[derive(Debug, Serialize)]
pub struct HeadingChoice {
    /// Decimal text preserves the full SQLite ID in the browser.
    pub id: String,
    /// Bounded catalog heading, which need not be unique.
    pub heading: String,
}

/// A bounded group of heading choices.
pub struct HeadingPage {
    /// Matches for the requested prefix or saved IDs.
    pub choices: Vec<HeadingChoice>,
    /// Another matching heading follows the last result.
    pub more: bool,
}

/// Public vocabulary data for choosing a local term in the editor.
#[derive(Debug, Serialize)]
pub struct TermChoice {
    /// Decimal text preserves the full SQLite ID in the browser.
    pub id: String,
    /// Three-letter language or relator code.
    pub code: &'static str,
    /// Library of Congress name for display and search.
    pub label: &'static str,
}

impl TermChoice {
    /// Only current, recognized codes are offered. Other IDs remain editable by hand.
    #[must_use]
    pub fn from_term(vocabulary: Vocabulary, id: i64, code: &str) -> Option<Self> {
        if id <= 0 {
            return None;
        }
        let scheme = match vocabulary {
            Vocabulary::Language if crate::editing::is_language_code(code) => "languages",
            Vocabulary::Relator => "relators",
            _ => return None,
        };
        let concept = elzevir_data::vocabulary::scheme(scheme)?.concept(code)?;
        (!concept.deprecated).then(|| Self {
            id: id.to_string(),
            code: concept.code,
            label: concept.label,
        })
    }
}

/// The combined budget across all relationships in one report.
pub const MAX_OPERANDS: usize = 16;

/// One argument of a membership predicate.
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum MembershipOperand {
    /// The report's runtime integer parameter.
    Parameter,
    /// Local identifier or stored code in the selected relationship.
    Id(i64),
}

/// An indivisible existence check before or after binding the report parameter.
/// The trusted SQLite lookup receives a JSON array of IDs or ordered pairs.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(untagged)]
pub enum MembershipKey<T> {
    /// A single ID in the selected relationship.
    Id(T),
    /// Two values on the same relationship in catalog order.
    Pair([T; 2]),
}

impl MembershipKey<MembershipOperand> {
    /// Bind the parameter without losing the association between identifiers.
    #[must_use]
    pub fn bind(self, value: i64) -> MembershipKey<i64> {
        let resolve = |operand| match operand {
            MembershipOperand::Parameter => value,
            MembershipOperand::Id(id) => id,
        };
        match self {
            Self::Id(id) => MembershipKey::Id(resolve(id)),
            Self::Pair(pair) => MembershipKey::Pair(pair.map(resolve)),
        }
    }
}

impl MembershipOperand {
    /// Parse the shared SQL and visual-editor operand list.
    #[must_use]
    pub fn parse(list: &str) -> Option<Vec<Self>> {
        let mut result = Vec::new();
        for word in list.split(',').map(str::trim_ascii) {
            if result.len() == MAX_OPERANDS {
                return None;
            }
            let operand = if word == ":value" {
                Self::Parameter
            } else {
                if !word.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                let id = word.parse::<i64>().ok()?;
                if id < 1 {
                    return None;
                }
                Self::Id(id)
            };
            result.push(operand);
        }
        Some(result)
    }

    /// Keep the union of referenced operands within the per-query budget.
    pub fn include(
        all: &mut Vec<(Membership, MembershipKey<Self>)>,
        relation: Membership,
        operands: &[Self],
    ) -> Option<()> {
        let mut insert = |key| {
            if !all.contains(&(relation, key)) {
                all.push((relation, key));
            }
        };
        if relation.requires_pair() {
            let pair: [Self; 2] = operands.try_into().ok()?;
            if pair == [Self::Parameter; 2] {
                return None;
            }
            insert(MembershipKey::Pair(pair));
        } else {
            for &id in operands {
                insert(MembershipKey::Id(id));
            }
        }
        if all
            .iter()
            .map(|(kind, _)| kind.targets().len())
            .sum::<usize>()
            > MAX_OPERANDS
        {
            return None;
        }
        Some(())
    }

    /// Render the validated arguments of the analytical function.
    #[must_use]
    pub(super) fn sql(
        source: InventorySource,
        relation: Membership,
        list: &str,
        all: &mut Vec<(Membership, MembershipKey<Self>)>,
    ) -> Option<String> {
        if !source.allows_membership(relation) {
            return None;
        }
        let args = Self::parse(list)?;
        Self::include(all, relation, &args)?;
        let operands = args
            .into_iter()
            .map(|operand| match operand {
                Self::Parameter => ":value".to_owned(),
                Self::Id(id) => id.to_string(),
            })
            .collect::<Vec<_>>();
        Some(format!(
            "{}({}, {})",
            relation.name(),
            relation.parent().name(),
            operands.join(", ")
        ))
    }
}
