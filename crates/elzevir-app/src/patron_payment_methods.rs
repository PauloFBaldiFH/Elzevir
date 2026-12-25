// SPDX-License-Identifier: GPL-3.0-or-later
//! The methods the library receives payments in, a register it keeps
//! (docs/specs/circulation/account.md, items 50 to 53). It is not the list of methods vendors
//! are paid by, which acquisitions keeps with another permission.

use serde::{Deserialize, Serialize};

/// Most characters of a method's name.
pub const MAX_METHOD_CHARS: usize = 100;

/// A method of the register.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PaymentMethodId(pub i64);

/// A method a payment may be received in, such as "Pix".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaymentMethod {
    /// Which method.
    pub id: PaymentMethodId,
    /// Its name.
    pub name: String,
    /// Whether money received by it goes into the drawer
    /// (docs/specs/circulation/cash-register.md, item 16).
    pub is_cash: bool,
}

/// A change of the register.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PaymentMethodChange {
    /// A new method.
    Add {
        /// Its name.
        name: String,
    },
    /// Another name; payments already received keep the one they had.
    Rename {
        /// The method.
        id: PaymentMethodId,
        /// Its new name.
        name: String,
    },
    /// Whether the method is cash; lines already written keep what it was.
    SetCash {
        /// The method.
        id: PaymentMethodId,
        /// Whether it is cash.
        is_cash: bool,
    },
    /// The method is no longer offered; payments already received keep its name.
    Remove {
        /// The method.
        id: PaymentMethodId,
    },
}

impl PaymentMethodChange {
    /// The change as stored: the name trimmed.
    ///
    /// # Errors
    ///
    /// [`PaymentMethodRefusal::BadName`].
    pub fn checked(self) -> Result<Self, PaymentMethodRefusal> {
        let checked = |name: &str| {
            let name = name.trim();
            if name.is_empty() || name.chars().count() > MAX_METHOD_CHARS {
                Err(PaymentMethodRefusal::BadName)
            } else {
                Ok(name.to_owned())
            }
        };
        Ok(match self {
            Self::Add { name } => Self::Add {
                name: checked(&name)?,
            },
            Self::Rename { id, name } => Self::Rename {
                id,
                name: checked(&name)?,
            },
            other @ (Self::SetCash { .. } | Self::Remove { .. }) => other,
        })
    }
}

/// Why a change of the register was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PaymentMethodRefusal {
    /// The name is empty or longer than [`MAX_METHOD_CHARS`].
    #[error("a payment method needs a name of 1 to {MAX_METHOD_CHARS} characters")]
    BadName,
    /// Another method has this name, ignoring case.
    #[error("another payment method has this name")]
    Taken,
    /// The method is not in the register.
    #[error("no such payment method")]
    Unknown,
}

impl PaymentMethodRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::BadName => "patron-method-error-name",
            Self::Taken => "patron-method-error-taken",
            Self::Unknown => "patron-method-error-unknown",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_trimmed_and_bounded() {
        let add = |name: &str| PaymentMethodChange::Add {
            name: name.to_owned(),
        };
        assert_eq!(add("  Pix ").checked(), Ok(add("Pix")));
        assert_eq!(add(&"é".repeat(100)).checked(), Ok(add(&"é".repeat(100))));
        for wrong in ["", "   ", &"é".repeat(101)] {
            assert_eq!(add(wrong).checked(), Err(PaymentMethodRefusal::BadName));
        }
    }
}
