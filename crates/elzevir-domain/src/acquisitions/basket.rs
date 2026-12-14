// SPDX-License-Identifier: GPL-3.0-or-later
//! A basket of orders for one vendor: its name, notes, branches, whether it is standing and
//! when its Items are made, and who may manage it (docs/specs/acquisitions/orders.md, items
//! 1 to 4).

use serde::{Deserialize, Serialize};

use crate::catalog::BranchId;

/// Most characters of a basket's name, as Koha's `aqbasket.basketname`.
pub const MAX_BASKET_NAME: usize = 50;

/// Most characters of each of a basket's notes.
pub const MAX_BASKET_NOTE: usize = 2_000;

/// When the Items of a basket's lines are made (item 1; Koha: `aqbasket.create_items`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemsMade {
    /// When the line is saved.
    Ordering,
    /// When the line is received.
    Receiving,
    /// When the record is catalogued.
    Cataloguing,
}

impl ItemsMade {
    /// Every moment, in the form's order.
    pub const ALL: [Self; 3] = [Self::Ordering, Self::Receiving, Self::Cataloguing];

    /// The name stored in the database and used in forms, which is also Koha's.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ordering => "ordering",
            Self::Receiving => "receiving",
            Self::Cataloguing => "cataloguing",
        }
    }

    /// The moment of a stored, posted or Koha name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|made| made.as_str() == name)
    }
}

/// A basket's fields as staff filled them in; [`BasketDraft::checked`] makes them a
/// [`Basket`]. The vendor, the contract and the people are kept outside the domain.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BasketDraft {
    /// Its name.
    pub name: String,
    /// The note for staff.
    pub note: String,
    /// The note for the vendor.
    pub vendor_note: String,
    /// The branch that pays.
    pub billing_branch: Option<BranchId>,
    /// The branch the Items go to.
    pub delivery_branch: Option<BranchId>,
    /// The branch that manages it.
    pub managing_branch: Option<BranchId>,
    /// Whether it stays open for lines bought again and again (item 2).
    pub standing: bool,
    /// When its Items are made; `None` takes the library's default (item 3).
    pub items_made: Option<ItemsMade>,
}

/// A checked basket (item 1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Basket {
    /// Its name, 1 to 50 characters, trimmed.
    pub name: String,
    /// The note for staff, up to 2,000 characters, trimmed.
    pub note: String,
    /// The note for the vendor, up to 2,000 characters, trimmed.
    pub vendor_note: String,
    /// The branch that pays.
    pub billing_branch: Option<BranchId>,
    /// The branch the Items go to.
    pub delivery_branch: Option<BranchId>,
    /// The branch that manages it.
    pub managing_branch: Option<BranchId>,
    /// Whether it is standing (item 2).
    pub standing: bool,
    /// When its Items are made; `None` takes the library's default (item 3).
    pub items_made: Option<ItemsMade>,
}

/// Why a basket was refused (item 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum BasketRefusal {
    /// The name is empty once trimmed.
    #[error("the basket needs a name")]
    NameMissing,
    /// The name is longer than 50 characters or holds a control character.
    #[error("the basket's name takes 1 to 50 characters")]
    NameTooLong,
    /// The note for staff is longer than 2,000 characters.
    #[error("the basket's note takes at most 2,000 characters")]
    NoteTooLong,
    /// The note for the vendor is longer than 2,000 characters.
    #[error("the note for the vendor takes at most 2,000 characters")]
    VendorNoteTooLong,
}

impl BasketRefusal {
    /// The Fluent key that explains it.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::NameMissing => "basket-error-name-missing",
            Self::NameTooLong => "basket-error-name-too-long",
            Self::NoteTooLong => "basket-error-note-too-long",
            Self::VendorNoteTooLong => "basket-error-vendor-note-too-long",
        }
    }
}

impl BasketDraft {
    /// The basket, trimmed and checked (item 1). Koha stores an empty name; here the form
    /// offers one and an empty name is refused.
    ///
    /// Koha: `C4::Acquisition::NewBasket` and `ModBasketHeader`.
    ///
    /// # Errors
    /// The first [`BasketRefusal`] found, in the form's order.
    pub fn checked(self) -> Result<Basket, BasketRefusal> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(BasketRefusal::NameMissing);
        }
        if name.chars().count() > MAX_BASKET_NAME || name.chars().any(char::is_control) {
            return Err(BasketRefusal::NameTooLong);
        }
        let note = self.note.trim();
        if note.chars().count() > MAX_BASKET_NOTE {
            return Err(BasketRefusal::NoteTooLong);
        }
        let vendor_note = self.vendor_note.trim();
        if vendor_note.chars().count() > MAX_BASKET_NOTE {
            return Err(BasketRefusal::VendorNoteTooLong);
        }
        Ok(Basket {
            name: name.to_owned(),
            note: note.to_owned(),
            vendor_note: vendor_note.to_owned(),
            billing_branch: self.billing_branch,
            delivery_branch: self.delivery_branch,
            managing_branch: self.managing_branch,
            standing: self.standing,
            items_made: self.items_made,
        })
    }
}

impl Basket {
    /// The fields again, as a form shows them.
    #[must_use]
    pub fn draft(&self) -> BasketDraft {
        BasketDraft {
            name: self.name.clone(),
            note: self.note.clone(),
            vendor_note: self.vendor_note.clone(),
            billing_branch: self.billing_branch,
            delivery_branch: self.delivery_branch,
            managing_branch: self.managing_branch,
            standing: self.standing,
            items_made: self.items_made,
        }
    }
}

/// The people a basket names, for [`may_manage`]; `S` is the staff account's id.
#[derive(Debug, Clone, Copy)]
pub struct BasketPeople<'a, S> {
    /// Who created it (Koha: `authorisedby`); `None` when the account is gone or the
    /// basket came without one.
    pub creator: Option<&'a S>,
    /// Its users (Koha: `aqbasketusers`).
    pub users: &'a [S],
}

/// A staff member about to see or change a basket.
#[derive(Debug, Clone, Copy)]
pub struct OrderManager<'a, S> {
    /// The staff account.
    pub id: &'a S,
    /// Holds the permission `orders`.
    pub orders: bool,
    /// Holds the permission `all_orders`, which manages every basket.
    pub all_orders: bool,
}

/// Whether `who` may manage the basket (item 4): `all_orders` manages every basket;
/// `orders` manages the baskets one created or is a user of, as Koha does with
/// `AcqViewBaskets` set to `user`, its default.
///
/// Koha: `C4::Acquisition::CanUserManageBasket`.
#[must_use]
pub fn may_manage<S: Eq>(basket: &BasketPeople<'_, S>, who: &OrderManager<'_, S>) -> bool {
    if who.all_orders {
        return true;
    }
    who.orders && (basket.creator == Some(who.id) || basket.users.contains(who.id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(name: &str) -> BasketDraft {
        BasketDraft {
            name: name.to_owned(),
            ..BasketDraft::default()
        }
    }

    #[test]
    fn a_basket_is_trimmed_and_needs_a_name() {
        let basket = BasketDraft {
            note: "  Pedido do semestre ".to_owned(),
            vendor_note: " Entregar na biblioteca central ".to_owned(),
            billing_branch: Some(BranchId(1)),
            standing: true,
            items_made: Some(ItemsMade::Receiving),
            ..draft("  Livros 2027  ")
        }
        .checked()
        .unwrap();
        assert_eq!(basket.name, "Livros 2027");
        assert_eq!(basket.note, "Pedido do semestre");
        assert_eq!(basket.vendor_note, "Entregar na biblioteca central");
        assert_eq!(basket.billing_branch, Some(BranchId(1)));
        assert!(basket.standing);
        assert_eq!(basket.items_made, Some(ItemsMade::Receiving));
        assert_eq!(basket.draft().checked(), Ok(basket));
        for empty in ["", "   "] {
            assert_eq!(draft(empty).checked(), Err(BasketRefusal::NameMissing));
        }
    }

    #[test]
    fn names_and_notes_have_their_limits() {
        let name = "é".repeat(MAX_BASKET_NAME);
        assert!(draft(&name).checked().is_ok());
        assert_eq!(
            draft(&format!("{name}é")).checked(),
            Err(BasketRefusal::NameTooLong)
        );
        assert_eq!(draft("a\u{7}b").checked(), Err(BasketRefusal::NameTooLong));
        let note = "n".repeat(MAX_BASKET_NOTE);
        let long = format!("{note}n");
        assert!(
            BasketDraft {
                note: note.clone(),
                vendor_note: note,
                ..draft("Cesta")
            }
            .checked()
            .is_ok()
        );
        assert_eq!(
            BasketDraft {
                note: long.clone(),
                ..draft("Cesta")
            }
            .checked(),
            Err(BasketRefusal::NoteTooLong)
        );
        assert_eq!(
            BasketDraft {
                vendor_note: long,
                ..draft("Cesta")
            }
            .checked(),
            Err(BasketRefusal::VendorNoteTooLong)
        );
    }

    #[test]
    fn items_made_reads_koha_names() {
        for made in ItemsMade::ALL {
            assert_eq!(ItemsMade::from_name(made.as_str()), Some(made));
        }
        assert_eq!(ItemsMade::from_name(""), None);
        assert_eq!(ItemsMade::from_name("Ordering"), None);
    }

    #[test]
    fn who_may_manage_a_basket() {
        let (creator, user, other) = (1, 2, 3);
        let users = [user];
        let basket = BasketPeople {
            creator: Some(&creator),
            users: &users,
        };
        let with = |id: &i32, orders: bool, all_orders: bool| {
            may_manage(
                &basket,
                &OrderManager {
                    id,
                    orders,
                    all_orders,
                },
            )
        };
        assert!(with(&creator, true, false));
        assert!(with(&user, true, false));
        assert!(!with(&other, true, false));
        assert!(with(&other, false, true));
        // Without `orders`, being named is not enough (Koha returns 0 without
        // `order_manage`).
        assert!(!with(&creator, false, false));
        let orphan = BasketPeople::<i32> {
            creator: None,
            users: &[],
        };
        assert!(!may_manage(
            &orphan,
            &OrderManager {
                id: &creator,
                orders: true,
                all_orders: false
            }
        ));
    }
}
