// SPDX-License-Identifier: GPL-3.0-or-later
//! The projections each domain offers to the Report Studio
//! (docs/specs/circulation/lgpd.md, items 31 to 33).
//!
//! The Studio builds reports on these projections, not on tables. A source declares who
//! owns it, which permissions it asks for, the column that restricts it to a unit, and
//! which of its fields carry personal data, so the web, the store and the tests read one
//! answer instead of repeating it.

use std::collections::BTreeSet;

use super::catalog::{BlockSource, BranchSource, Field};
use crate::staff::Permission;

/// The domain that owns a projection and answers for what it exposes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    /// Works, Instances, Items, agents, subjects and Hubs.
    Catalog,
    /// Loans, returns and local uses.
    Circulation,
    /// Patron registrations.
    Patrons,
    /// Subscriptions and their issues.
    Serials,
    /// Budgets, funds and order lines.
    Acquisitions,
    /// The library's own registries, such as its branches.
    Institution,
}

/// What restricts a projection's rows to the units an operator may see.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    /// Institution-wide: every row is visible to whoever may open the projection.
    Institution,
    /// One row per branch assigned to the operator for reports (W1-9).
    AssignedBranch,
    /// One row per fund the operator may name.
    PermittedFund,
}

impl Unit {
    /// The projection field that names the unit of each row, if any.
    #[must_use]
    pub const fn field(self) -> Option<Field> {
        match self {
            Self::Institution => None,
            Self::AssignedBranch => Some(Field::BranchName),
            Self::PermittedFund => Some(Field::FundCode),
        }
    }
}

/// A projection field that carries a personal column of the personal data declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PersonalField {
    /// The field in the projection.
    pub field: Field,
    /// The declared table the value comes from.
    pub table: &'static str,
    /// The declared personal column the value comes from.
    pub column: &'static str,
}

/// One source of the Report Studio as its owner declares it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Projection {
    /// The domain that answers for the projection.
    pub owner: Owner,
    /// Every one of these permissions is needed.
    pub all_of: &'static [Permission],
    /// At least one of these is needed as well; empty when none is.
    pub any_of: &'static [Permission],
    /// What restricts the rows to the operator's units.
    pub unit: Unit,
    /// Fields that carry personal data; empty for catalog and aggregate projections.
    pub personal: &'static [PersonalField],
}

/// What every account needs to run a report in the Studio.
pub const STUDIO: &[Permission] = &[Permission::StaffInterface, Permission::ReportStudio];

const BRANCH_TOTALS: &[Permission] = &[
    Permission::StaffInterface,
    Permission::ReportStudio,
    Permission::OperateDesk,
];

const FUNDS: &[Permission] = &[Permission::Budgets, Permission::Funds, Permission::AllFunds];

impl Projection {
    /// Whether an operator holding `permissions` may open the projection.
    #[must_use]
    pub fn permits(&self, permissions: &BTreeSet<Permission>) -> bool {
        self.all_of.iter().all(|grant| permissions.contains(grant))
            && (self.any_of.is_empty() || self.any_of.iter().any(|g| permissions.contains(g)))
    }

    /// Whether the permissions asked for include one that may see patrons
    /// (doc 05, section 6, rule 3).
    #[must_use]
    pub fn sees_patrons(&self) -> bool {
        let sees = |grant: &Permission| permission_sees_patrons(*grant);
        self.all_of.iter().any(sees) || (!self.any_of.is_empty() && self.any_of.iter().all(sees))
    }
}

/// Whether this permission alone may see patrons (doc 05, section 6, rule 3).
pub(super) const fn permission_sees_patrons(grant: Permission) -> bool {
    matches!(
        grant,
        Permission::SeePatrons | Permission::EditPatrons | Permission::OperateDesk
    )
}

impl BlockSource {
    /// Every source the Studio offers, in the order of their block versions.
    pub fn all() -> impl Iterator<Item = Self> {
        super::catalog::InventorySource::ALL
            .into_iter()
            .map(Self::Inventory)
            .chain([
                Self::Assigned(BranchSource::Circulation),
                Self::Assigned(BranchSource::Patrons),
                Self::FundOrders,
            ])
    }

    /// The projection this source's owner declares (lgpd.md, item 31).
    #[must_use]
    pub const fn projection(self) -> Projection {
        match self {
            Self::Inventory(_) => Projection {
                owner: Owner::Catalog,
                all_of: STUDIO,
                any_of: &[],
                unit: Unit::Institution,
                personal: &[],
            },
            Self::Assigned(BranchSource::Circulation) => Projection {
                owner: Owner::Circulation,
                all_of: BRANCH_TOTALS,
                any_of: &[],
                unit: Unit::AssignedBranch,
                personal: &[],
            },
            Self::Assigned(BranchSource::Patrons) => Projection {
                owner: Owner::Patrons,
                all_of: BRANCH_TOTALS,
                any_of: &[],
                unit: Unit::AssignedBranch,
                personal: &[],
            },
            Self::FundOrders => Projection {
                owner: Owner::Acquisitions,
                all_of: STUDIO,
                any_of: FUNDS,
                unit: Unit::PermittedFund,
                personal: &[],
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grants(list: &[Permission]) -> BTreeSet<Permission> {
        list.iter().copied().collect()
    }

    #[test]
    fn a_projection_with_personal_fields_asks_for_a_permission_that_sees_patrons() {
        for source in BlockSource::all() {
            let projection = source.projection();
            assert!(
                projection.personal.is_empty() || projection.sees_patrons(),
                "{} shows personal data without the patrons or circulation permission",
                source.name()
            );
        }
    }

    #[test]
    fn personal_and_unit_fields_belong_to_the_projection() {
        for source in BlockSource::all() {
            let projection = source.projection();
            let fields = source.fields();
            for field in projection.personal.iter().map(|p| p.field) {
                assert!(fields.contains(&field), "{}: {field:?}", source.name());
            }
            if let Some(field) = projection.unit.field() {
                assert!(fields.contains(&field), "{}: {field:?}", source.name());
            }
        }
    }

    #[test]
    fn every_source_is_listed_once() {
        let names: Vec<_> = BlockSource::all().map(BlockSource::name).collect();
        let distinct: BTreeSet<_> = names.iter().collect();
        assert_eq!(names.len(), distinct.len());
        assert_eq!(
            names.len(),
            super::super::catalog::InventorySource::ALL.len() + 3
        );
    }

    #[test]
    fn the_branch_totals_need_circulation_and_the_funds_one_acquisitions_grant() {
        let branch = BlockSource::Assigned(BranchSource::Patrons).projection();
        assert!(branch.permits(&grants(BRANCH_TOTALS)));
        assert!(!branch.permits(&grants(STUDIO)));
        let funds = BlockSource::FundOrders.projection();
        assert!(!funds.permits(&grants(STUDIO)));
        let mut one = grants(STUDIO);
        one.insert(Permission::Funds);
        assert!(funds.permits(&one));
        one.remove(&Permission::ReportStudio);
        assert!(!funds.permits(&one));
        let catalog = BlockSource::Inventory(super::super::catalog::InventorySource::Works);
        assert!(catalog.projection().permits(&grants(STUDIO)));
        assert!(!catalog.projection().sees_patrons());
    }
}
