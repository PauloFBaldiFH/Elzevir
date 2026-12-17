// SPDX-License-Identifier: GPL-3.0-or-later
//! An invoice's adjustment: an amount that may be a credit, a reason from the library's
//! list, a note, and whether it counts as ordered while the invoice is open
//! (docs/specs/acquisitions/receiving.md, items 6 and 7).
//!
//! The invoice and the fund it is charged to are kept outside the domain, as an invoice's
//! shipping fund is.

use serde::{Deserialize, Serialize};

use super::amount::MAX_AMOUNT;

/// Most characters of an adjustment's note.
pub const MAX_ADJUSTMENT_NOTE: usize = 2_000;

/// Most characters of a reason's name (Koha: `authorised_values.lib`, 200 bytes).
pub const MAX_ADJUSTMENT_REASON: usize = 100;

/// An adjustment as staff filled it in (Koha: `aqinvoice_adjustments`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Adjustment {
    /// The amount in millionths of the library's currency; a credit is negative
    /// (Koha: `adjustment`).
    pub amount: i64,
    /// The name of its reason, as the list named it then; none when not given
    /// (Koha: `reason`, an `ADJ_REASON` authorised value).
    pub reason: Option<String>,
    /// Why it was made (Koha: `note`).
    pub note: String,
    /// Whether it counts as ordered while the invoice is open (Koha: `encumber_open`).
    pub encumber_while_open: bool,
}

/// Why an adjustment was refused (item 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum AdjustmentRefusal {
    /// It has neither an amount nor a reason (Koha's `invoice.pl` skips such a row).
    #[error("an adjustment needs an amount or a reason")]
    Empty,
    /// The amount is beyond what an amount may hold.
    #[error("the adjustment's amount is too large")]
    AmountTooLarge,
    /// The reason is longer than 100 characters or holds a control character.
    #[error("the adjustment's reason takes up to 100 characters")]
    ReasonTooLong,
    /// The note is longer than 2,000 characters.
    #[error("the adjustment's note takes up to 2,000 characters")]
    NoteTooLong,
}

impl AdjustmentRefusal {
    /// The Fluent key that explains it.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::Empty => "adjustment-error-empty",
            Self::AmountTooLarge => "adjustment-error-amount",
            Self::ReasonTooLong => "adjustment-error-reason",
            Self::NoteTooLong => "adjustment-error-note",
        }
    }
}

impl Adjustment {
    /// The adjustment with its reason and note trimmed, an empty reason as none.
    ///
    /// # Errors
    /// [`AdjustmentRefusal`] for the rule it breaks.
    pub fn checked(self) -> Result<Self, AdjustmentRefusal> {
        if self.amount.unsigned_abs() > MAX_AMOUNT.unsigned_abs() {
            return Err(AdjustmentRefusal::AmountTooLarge);
        }
        let reason = self
            .reason
            .as_deref()
            .map(str::trim)
            .filter(|reason| !reason.is_empty())
            .map(str::to_owned);
        if reason.as_deref().is_some_and(|reason| {
            reason.chars().count() > MAX_ADJUSTMENT_REASON || reason.chars().any(char::is_control)
        }) {
            return Err(AdjustmentRefusal::ReasonTooLong);
        }
        if self.amount == 0 && reason.is_none() {
            return Err(AdjustmentRefusal::Empty);
        }
        let note = self.note.trim().to_owned();
        if note.chars().count() > MAX_ADJUSTMENT_NOTE {
            return Err(AdjustmentRefusal::NoteTooLong);
        }
        Ok(Self {
            amount: self.amount,
            reason,
            note,
            encumber_while_open: self.encumber_while_open,
        })
    }
}

/// A reason's name for the library's list, trimmed: 1 to 100 characters, no control
/// character (item 7); `None` when it breaks that.
#[must_use]
pub fn reason_name(name: &str) -> Option<String> {
    let name = name.trim();
    (!name.is_empty()
        && name.chars().count() <= MAX_ADJUSTMENT_REASON
        && !name.chars().any(char::is_control))
    .then(|| name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adjustment(amount: i64, reason: Option<&str>) -> Adjustment {
        Adjustment {
            amount,
            reason: reason.map(str::to_owned),
            note: "  conferido  ".to_owned(),
            encumber_while_open: false,
        }
    }

    #[test]
    fn an_adjustment_needs_an_amount_or_a_reason() {
        assert_eq!(
            adjustment(0, Some("   ")).checked(),
            Err(AdjustmentRefusal::Empty)
        );
        let credit = adjustment(-2_500_000, None).checked().unwrap();
        assert_eq!(
            (credit.amount, credit.note.as_str()),
            (-2_500_000, "conferido")
        );
        let reason_only = adjustment(0, Some(" Desconto ")).checked().unwrap();
        assert_eq!(reason_only.reason.as_deref(), Some("Desconto"));
    }

    #[test]
    fn long_or_large_values_are_refused() {
        assert_eq!(
            adjustment(MAX_AMOUNT + 1, None).checked(),
            Err(AdjustmentRefusal::AmountTooLarge)
        );
        assert!(adjustment(-MAX_AMOUNT, None).checked().is_ok());
        let long = "a".repeat(101);
        assert_eq!(
            adjustment(1, Some(&long)).checked(),
            Err(AdjustmentRefusal::ReasonTooLong)
        );
        let mut noted = adjustment(1, None);
        noted.note = "n".repeat(2_001);
        assert_eq!(noted.checked(), Err(AdjustmentRefusal::NoteTooLong));
    }

    #[test]
    fn a_reason_name_is_trimmed_and_bounded() {
        assert_eq!(
            reason_name("  Frete extra "),
            Some("Frete extra".to_owned())
        );
        assert_eq!(reason_name("   "), None);
        assert_eq!(reason_name(&"a".repeat(101)), None);
        assert_eq!(reason_name("a\u{7}"), None);
    }
}
