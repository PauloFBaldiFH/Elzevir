// SPDX-License-Identifier: GPL-3.0-or-later
//! What the patron is charged for a lost Item of a circulation policy when the Item itself
//! does not say, and the note of its processing fee (docs/specs/circulation/lost-items.md,
//! item 4a).

use elzevir_domain::catalog::{Money, PolicyId};
use serde::{Deserialize, Serialize};

/// Most characters of the note of the processing fee.
pub const MAX_FEE_NOTE_CHARS: usize = 255;

/// What a policy says of its lost Items.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LossCharge {
    /// The price charged for an Item without a replacement price of its own; `None` charges
    /// nothing for it (Koha: `itemtypes.defaultreplacecost`).
    pub default_price: Option<Money>,
    /// The text kept with the processing fee, which the patron reads in the account (Koha:
    /// `ProcessingFeeNote`).
    pub fee_note: Option<String>,
}

impl LossCharge {
    /// Whether nothing is set, so there is nothing to store.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.default_price.is_none() && self.fee_note.is_none()
    }
}

/// Replaces what `policy` says of its lost Items.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LossChargeChange {
    /// The policy.
    pub policy: PolicyId,
    /// What it says from now on.
    pub charge: LossCharge,
}

/// Why a change of [`LossCharge`] was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum LossChargeRefusal {
    /// The price is not above zero.
    #[error("the default replacement price must be above zero")]
    BadPrice,
    /// The note is longer than [`MAX_FEE_NOTE_CHARS`].
    #[error("the note of the processing fee is too long")]
    NoteTooLong,
}

impl LossChargeRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::BadPrice => "loss-charge-error-price",
            Self::NoteTooLong => "loss-charge-error-note",
        }
    }
}

/// The change as it is stored: the note trimmed, and none when it is empty.
///
/// # Errors
///
/// [`LossChargeRefusal`] when the price is not above zero or the note is too long.
pub fn checked(change: &LossChargeChange) -> Result<LossCharge, LossChargeRefusal> {
    let default_price = change.charge.default_price;
    if default_price.is_some_and(|price| price.0 <= 0) {
        return Err(LossChargeRefusal::BadPrice);
    }
    let fee_note = change
        .charge
        .fee_note
        .as_deref()
        .map(str::trim)
        .filter(|note| !note.is_empty())
        .map(str::to_owned);
    if fee_note
        .as_ref()
        .is_some_and(|note| note.chars().count() > MAX_FEE_NOTE_CHARS)
    {
        return Err(LossChargeRefusal::NoteTooLong);
    }
    Ok(LossCharge {
        default_price,
        fee_note,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(price: Option<i64>, note: &str) -> LossChargeChange {
        LossChargeChange {
            policy: PolicyId(1),
            charge: LossCharge {
                default_price: price.map(Money),
                fee_note: Some(note.to_owned()),
            },
        }
    }

    #[test]
    fn a_price_is_above_zero_and_a_note_is_short() {
        assert_eq!(
            checked(&change(Some(4500), " Etiqueta e capa ")),
            Ok(LossCharge {
                default_price: Some(Money(4500)),
                fee_note: Some("Etiqueta e capa".to_owned()),
            })
        );
        assert!(checked(&change(None, "  ")).unwrap().is_empty());
        for price in [0, -1] {
            assert_eq!(
                checked(&change(Some(price), "")),
                Err(LossChargeRefusal::BadPrice)
            );
        }
        assert_eq!(
            checked(&change(None, &"a".repeat(MAX_FEE_NOTE_CHARS + 1))),
            Err(LossChargeRefusal::NoteTooLong)
        );
    }
}
