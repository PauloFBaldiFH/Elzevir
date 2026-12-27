// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff profiles and patron categories a kind of library starts from
//! (docs/specs/operations/library-profiles.md, items 22 to 28).
//!
//! Each becomes an ordinary staff profile or patron category, made by the command of its
//! own page: nothing ties it to the profile afterwards.

use std::collections::BTreeSet;

use elzevir_data::library_profile::{
    LibraryProfile, NETWORK_STAFF, StarterCategory, StarterGuarantors, StarterStaff,
};
use elzevir_domain::guarantor::{GuaranteeLimits, GuaranteeRule};
use elzevir_domain::patron::{Enrolment, PatronCategoryId};

use crate::patrons::CategoryChange;
use crate::staff::Permission;

/// What a person creates from the profile of a library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Starter {
    /// A staff profile.
    Staff(&'static StarterStaff),
    /// A patron category.
    Category(&'static StarterCategory),
}

impl Starter {
    /// The stable name the form sends back.
    #[must_use]
    pub fn name(self) -> String {
        match self {
            Self::Staff(staff) => format!("staff:{}", staff.key),
            Self::Category(category) => format!("category:{}", category.key),
        }
    }

    /// The permission that creates it, the one of its own page.
    #[must_use]
    pub const fn needs(self) -> Permission {
        match self {
            Self::Staff(_) => Permission::StaffAccounts,
            Self::Category(_) => Permission::EditPatrons,
        }
    }
}

/// Everything the profile offers: its staff profiles, those of a library with several
/// branches, and its patron categories.
pub fn starters(profile: LibraryProfile) -> impl Iterator<Item = Starter> {
    let info = profile.info();
    info.staff
        .iter()
        .chain(NETWORK_STAFF)
        .map(Starter::Staff)
        .chain(info.categories.iter().map(Starter::Category))
}

/// What a staff profile may do.
#[must_use]
pub fn permissions(staff: &StarterStaff) -> BTreeSet<Permission> {
    match staff.permissions {
        None => Permission::ALL.into_iter().collect(),
        // A test keeps every name of the registry known.
        Some(names) => names
            .iter()
            .filter_map(|name| Permission::from_name(name))
            .collect(),
    }
}

/// The change that creates a category under `name`.
#[must_use]
pub const fn create(category: &StarterCategory, name: String) -> CategoryChange {
    CategoryChange::Create {
        name,
        enrolment: Enrolment::Months(category.months),
    }
}

/// The change that says what the new category `id` is to guarantors; `None` when a new
/// category already is so.
#[must_use]
pub fn guarantee(category: &StarterCategory, id: PatronCategoryId) -> Option<CategoryChange> {
    let rule = match category.guarantors {
        StarterGuarantors::Never => GuaranteeRule::Never,
        StarterGuarantors::Allowed => GuaranteeRule::Allowed,
        StarterGuarantors::Required => GuaranteeRule::Required,
    };
    (rule != GuaranteeRule::Never || category.may_guarantee).then_some(
        CategoryChange::SetGuarantee {
            category: id,
            rule,
            may_guarantee: category.may_guarantee,
            limits: GuaranteeLimits::default(),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patrons::checked_category;

    fn staff() -> impl Iterator<Item = &'static StarterStaff> {
        LibraryProfile::ALL
            .into_iter()
            .flat_map(starters)
            .filter_map(|starter| match starter {
                Starter::Staff(staff) => Some(staff),
                Starter::Category(_) => None,
            })
    }

    #[test]
    fn every_permission_of_the_registry_exists_and_every_profile_signs_in() {
        for staff in staff() {
            let permissions = permissions(staff);
            if let Some(names) = staff.permissions {
                assert_eq!(permissions.len(), names.len(), "{}", staff.key);
            }
            assert!(
                permissions.contains(&Permission::StaffInterface),
                "{} cannot sign in",
                staff.key
            );
        }
    }

    /// Who passes a limit, erases a person or takes money off does it by a profile that
    /// says so.
    #[test]
    fn only_the_profiles_made_for_it_go_past_a_limit() {
        for staff in staff().filter(|staff| staff.permissions.is_some()) {
            let has = |permission| permissions(staff).contains(&permission);
            assert_eq!(has(Permission::DeskException), staff.key == "exceptions");
            assert_eq!(has(Permission::AnonymizePatrons), staff.key == "privacy");
            assert_eq!(has(Permission::StaffAccounts), staff.key == "network");
            for never in [
                Permission::MergePatrons,
                Permission::WriteOff,
                Permission::PurgeBin,
                Permission::System,
            ] {
                assert!(!has(never), "{} has {never:?}", staff.key);
            }
        }
    }

    /// The desk assistant of a school: patrons in sight, no exception and no money.
    #[test]
    fn the_assistant_sees_patrons_and_touches_no_money() {
        let assistant = staff().find(|staff| staff.key == "assistant").unwrap();
        assert_eq!(
            permissions(assistant),
            BTreeSet::from([
                Permission::StaffInterface,
                Permission::OperateDesk,
                Permission::Holds,
                Permission::SeePatrons,
            ])
        );
    }

    #[test]
    fn every_category_of_the_registry_can_be_created() {
        for starter in LibraryProfile::ALL.into_iter().flat_map(starters) {
            if let Starter::Category(category) = starter {
                checked_category(create(category, category.key.to_owned())).unwrap();
            }
        }
    }

    /// Where a category may have guarantors, another may be one.
    #[test]
    fn a_library_with_dependents_has_who_answers_for_them() {
        for profile in LibraryProfile::ALL {
            let categories = profile.info().categories;
            let dependents = categories
                .iter()
                .any(|category| category.guarantors != StarterGuarantors::Never);
            let guarantors = categories.iter().any(|category| category.may_guarantee);
            assert_eq!(dependents, guarantors, "{}", profile.info().key);
        }
    }
}
