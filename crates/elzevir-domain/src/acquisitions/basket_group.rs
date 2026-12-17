// SPDX-License-Identifier: GPL-3.0-or-later
//! Basket groups (docs/specs/acquisitions/orders.md, item 9): closed baskets of one vendor
//! sent together, with where the library is billed and where the Items are delivered.
//! Koha: `aqbasketgroups`, `NewBasketgroup`, `ModBasketgroup`.

use serde::{Deserialize, Serialize};

use crate::catalog::BranchId;

/// Most characters of a group's name (Koha: `aqbasketgroups.name`, 50).
pub const MAX_GROUP_NAME: usize = 50;

/// Most characters of a free-text delivery place.
pub const MAX_DELIVERY_PLACE: usize = 1_000;

/// Most characters of the delivery comment (Koha: `deliverycomment`, 255).
pub const MAX_DELIVERY_COMMENT: usize = 255;

/// Where a group's Items are delivered: a branch, or a place typed out (Koha:
/// `deliveryplace` or `freedeliveryplace`, one or the other on its form).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Delivery {
    /// Not said.
    #[default]
    Unsaid,
    /// One of the library's branches.
    Branch(BranchId),
    /// A place typed out, such as a street address.
    Place(String),
}

/// A basket group as staff filled it in.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupDraft {
    /// Its name.
    pub name: String,
    /// The branch billed.
    pub billing_branch: Option<BranchId>,
    /// Where the Items are delivered.
    pub delivery: Delivery,
    /// A comment on the delivery.
    pub delivery_comment: String,
}

/// A checked basket group: the name 1 to 50 characters, the place up to 1,000 and the
/// comment up to 255, all trimmed; an empty place is no place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BasketGroup {
    /// Its name.
    pub name: String,
    /// The branch billed.
    pub billing_branch: Option<BranchId>,
    /// Where the Items are delivered.
    pub delivery: Delivery,
    /// A comment on the delivery.
    pub delivery_comment: String,
}

/// Why a basket group is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum GroupRefusal {
    /// The name is empty once trimmed.
    #[error("the basket group needs a name")]
    NameMissing,
    /// The name is longer than 50 characters or holds a control character.
    #[error("the basket group's name takes 1 to 50 characters")]
    NameTooLong,
    /// The delivery place is longer than 1,000 characters.
    #[error("the delivery place takes at most 1,000 characters")]
    PlaceTooLong,
    /// The delivery comment is longer than 255 characters or holds a control character.
    #[error("the delivery comment takes at most 255 characters")]
    CommentTooLong,
}

impl GroupRefusal {
    /// The Fluent key that explains it.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::NameMissing => "basket-group-error-name-missing",
            Self::NameTooLong => "basket-group-error-name-too-long",
            Self::PlaceTooLong => "basket-group-error-place-too-long",
            Self::CommentTooLong => "basket-group-error-comment-too-long",
        }
    }
}

impl GroupDraft {
    /// The group, trimmed and checked. Koha stores an empty name; here a group is named,
    /// as a basket is.
    ///
    /// # Errors
    /// The first [`GroupRefusal`] that applies.
    pub fn checked(self) -> Result<BasketGroup, GroupRefusal> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(GroupRefusal::NameMissing);
        }
        if name.chars().count() > MAX_GROUP_NAME || name.chars().any(char::is_control) {
            return Err(GroupRefusal::NameTooLong);
        }
        let delivery = match self.delivery {
            Delivery::Place(place) => {
                let place = place.trim();
                if place.chars().count() > MAX_DELIVERY_PLACE {
                    return Err(GroupRefusal::PlaceTooLong);
                }
                if place.is_empty() {
                    Delivery::Unsaid
                } else {
                    Delivery::Place(place.to_owned())
                }
            }
            other => other,
        };
        let comment = self.delivery_comment.trim();
        if comment.chars().count() > MAX_DELIVERY_COMMENT || comment.chars().any(char::is_control) {
            return Err(GroupRefusal::CommentTooLong);
        }
        Ok(BasketGroup {
            name: name.to_owned(),
            billing_branch: self.billing_branch,
            delivery,
            delivery_comment: comment.to_owned(),
        })
    }
}

impl BasketGroup {
    /// The group as a form shows it again.
    #[must_use]
    pub fn draft(&self) -> GroupDraft {
        GroupDraft {
            name: self.name.clone(),
            billing_branch: self.billing_branch,
            delivery: self.delivery.clone(),
            delivery_comment: self.delivery_comment.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(name: &str) -> GroupDraft {
        GroupDraft {
            name: name.to_owned(),
            ..GroupDraft::default()
        }
    }

    #[test]
    fn a_group_is_trimmed_and_checked() {
        let checked = GroupDraft {
            delivery: Delivery::Place("  Rua Fictícia, 10  ".to_owned()),
            delivery_comment: " Entregar pela manhã ".to_owned(),
            ..draft("  Livros de março ")
        }
        .checked()
        .unwrap();
        assert_eq!(checked.name, "Livros de março");
        assert_eq!(
            checked.delivery,
            Delivery::Place("Rua Fictícia, 10".to_owned())
        );
        assert_eq!(checked.delivery_comment, "Entregar pela manhã");
        let blank_place = GroupDraft {
            delivery: Delivery::Place("   ".to_owned()),
            ..draft("Março")
        };
        assert_eq!(blank_place.checked().unwrap().delivery, Delivery::Unsaid);
    }

    #[test]
    fn a_group_is_refused_for_its_reasons() {
        assert_eq!(draft(" ").checked(), Err(GroupRefusal::NameMissing));
        assert!(draft(&"é".repeat(MAX_GROUP_NAME)).checked().is_ok());
        assert_eq!(
            draft(&"é".repeat(MAX_GROUP_NAME + 1)).checked(),
            Err(GroupRefusal::NameTooLong)
        );
        assert_eq!(draft("Março\n2").checked(), Err(GroupRefusal::NameTooLong));
        let place = GroupDraft {
            delivery: Delivery::Place("p".repeat(MAX_DELIVERY_PLACE + 1)),
            ..draft("Março")
        };
        assert_eq!(place.checked(), Err(GroupRefusal::PlaceTooLong));
        let comment = GroupDraft {
            delivery_comment: "c".repeat(MAX_DELIVERY_COMMENT + 1),
            ..draft("Março")
        };
        assert_eq!(comment.checked(), Err(GroupRefusal::CommentTooLong));
    }
}
