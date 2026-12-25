// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items whose loans are not renewed (docs/specs/circulation/renewal.md, item 9b).

use serde::{Deserialize, Serialize};

use crate::catalog::{CollectionId, PolicyId, SublocationId};

/// What an Item has when its loan is not renewed. One is enough.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoRenewal {
    /// It is in this location, or in none.
    Location(Option<SublocationId>),
    /// It is in this collection, or in none.
    Collection(Option<CollectionId>),
    /// It follows this circulation policy.
    Policy(PolicyId),
    /// It has this lost status.
    Lost(i64),
    /// It has this damaged status.
    Damaged(i64),
    /// It has this withdrawn status.
    Withdrawn(i64),
    /// It has this "not for loan" status.
    NotForLoan(i64),
}

/// The Item of a loan, as those conditions read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RenewalItem {
    /// Its location.
    pub location: Option<SublocationId>,
    /// Its collection.
    pub collection: Option<CollectionId>,
    /// Its circulation policy.
    pub policy: PolicyId,
    /// Its lost status.
    pub lost: i64,
    /// Its damaged status.
    pub damaged: i64,
    /// Its withdrawn status.
    pub withdrawn: i64,
    /// Its "not for loan" status.
    pub not_for_loan: i64,
}

impl NoRenewal {
    /// Whether `item` has it.
    #[must_use]
    pub fn matches(self, item: &RenewalItem) -> bool {
        match self {
            Self::Location(place) => item.location == place,
            Self::Collection(collection) => item.collection == collection,
            Self::Policy(policy) => item.policy == policy,
            Self::Lost(status) => item.lost == status,
            Self::Damaged(status) => item.damaged == status,
            Self::Withdrawn(status) => item.withdrawn == status,
            Self::NotForLoan(status) => item.not_for_loan == status,
        }
    }
}

/// The first of `listed` that `item` has, which stops the renewal.
///
/// Koha: `Koha::Item::is_denied_renewal` (`ItemsDeniedRenewal`).
#[must_use]
pub fn left_out(listed: &[NoRenewal], item: &RenewalItem) -> Option<NoRenewal> {
    listed.iter().copied().find(|rule| rule.matches(item))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ITEM: RenewalItem = RenewalItem {
        location: Some(SublocationId(3)),
        collection: None,
        policy: PolicyId(2),
        lost: 0,
        damaged: 1,
        withdrawn: 0,
        not_for_loan: -1,
    };

    #[test]
    fn one_condition_is_enough() {
        assert_eq!(left_out(&[], &ITEM), None);
        for rule in [
            NoRenewal::Location(Some(SublocationId(3))),
            NoRenewal::Collection(None),
            NoRenewal::Policy(PolicyId(2)),
            NoRenewal::Damaged(1),
            NoRenewal::NotForLoan(-1),
        ] {
            assert_eq!(left_out(&[NoRenewal::Lost(1), rule], &ITEM), Some(rule));
        }
        for rule in [
            NoRenewal::Location(None),
            NoRenewal::Location(Some(SublocationId(4))),
            NoRenewal::Collection(Some(CollectionId(1))),
            NoRenewal::Policy(PolicyId(1)),
            NoRenewal::Withdrawn(1),
            NoRenewal::NotForLoan(1),
        ] {
            assert_eq!(left_out(&[rule], &ITEM), None, "{rule:?}");
        }
    }
}
