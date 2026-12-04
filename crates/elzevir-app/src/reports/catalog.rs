// SPDX-License-Identifier: GPL-3.0-or-later
//! Versioned analytical vocabulary for inventory reporting. Each row represents one Item.

use serde::{Deserialize, Serialize};

use super::studio::Predicate;

/// Public name of the isolated Item projection.
pub const INVENTORY_SOURCE: &str = "inventory_v1";

/// Versioned Item-grain analytical relations available to inventory staff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum InventorySource {
    /// Original five required inventory fields.
    Inventory = 1,
    /// Inventory with functional relationships to Work and optional Hub.
    Bibliographic = 2,
}

impl InventorySource {
    /// Source used by a saved block definition.
    #[must_use]
    pub const fn for_version(version: u8) -> Option<Self> {
        match version {
            1 => Some(Self::Inventory),
            2 => Some(Self::Bibliographic),
            _ => None,
        }
    }

    /// Public analytical relation name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Inventory => INVENTORY_SOURCE,
            Self::Bibliographic => "inventory_v2",
        }
    }

    /// Recognizes a source identifier using SQLite's case rules.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Inventory, Self::Bibliographic]
            .into_iter()
            .find(|source| source.name().eq_ignore_ascii_case(name))
    }

    /// Available columns in snapshot order.
    #[must_use]
    pub const fn fields(self) -> &'static [Field] {
        match self {
            Self::Inventory => &Field::ALL,
            Self::Bibliographic => &Field::BIBLIOGRAPHIC,
        }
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

/// Aggregates permitted over the integer inventory projection.
pub const INTEGER_AGGREGATES: [&str; 5] = ["count", "sum", "min", "max", "avg"];

/// Stable identifiers for inventory columns across supported sources.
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
    /// Work embodied by the Item’s Instance.
    WorkId,
    /// Optional Hub referenced by the Work.
    HubId,
}

impl Field {
    /// Unique identifier of the Item represented by each inventory row.
    pub const ROW_KEY: Self = Self::ItemId;
    /// SQLite storage class of the inventory fields, including the optional Hub ID.
    pub const SQL_TYPE: &str = "INTEGER";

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
        matches!(self, Self::HubId)
    }

    /// Stable SQL identifier and Fluent description key.
    #[must_use]
    pub const fn dictionary_entry(self) -> (&'static str, &'static str) {
        match self {
            Self::ItemId => ("item_id", "studio-item"),
            Self::InstanceId => ("instance_id", "studio-instance"),
            Self::HomeBranchId => ("home_branch_id", "studio-home"),
            Self::HoldingBranchId => ("holding_branch_id", "studio-holding"),
            Self::WorkId => ("work_id", "studio-work"),
            Self::HubId => ("hub_id", "studio-hub"),
            Self::Withdrawn => ("withdrawn", "studio-withdrawn"),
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

/// A comparison accepted for every v1 integer field.
#[derive(Clone, Copy)]
pub struct IntegerComparison {
    /// Stable key in the saved block JSON.
    pub block: &'static str,
    /// Fluent label for the operator palette.
    pub label: &'static str,
    /// Canonical SQL spelling.
    pub symbol: &'static str,
    build: fn(Field) -> Predicate,
}

impl IntegerComparison {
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
            build,
        }
    }
    pub(super) const EQ: Self = Self::new("equal", "studio-equal", "=", Predicate::Equal);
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

    /// Palette order for the v1 editor.
    pub const ALL: [Self; 6] = [Self::EQ, Self::GT, Self::NE, Self::LT, Self::LE, Self::GE];

    pub(super) fn parse(symbol: &str, field: Field) -> Option<Predicate> {
        let canonical = if symbol == "!=" { "<>" } else { symbol };
        Self::ALL
            .iter()
            .find(|op| op.symbol == canonical)
            .map(|op| (op.build)(field))
    }

    pub(super) fn sql(self, field: Field, source: InventorySource) -> Option<String> {
        source
            .fields()
            .contains(&field)
            .then(|| format!("{} {} :value", field.name(), self.symbol))
    }
}
