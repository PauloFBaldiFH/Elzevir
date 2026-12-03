// SPDX-License-Identifier: GPL-3.0-or-later
//! The reasons a library gives for cancelling a hold at the desk
//! (docs/specs/circulation/holds.md, items 20 to 24).

use serde::{Deserialize, Serialize};

/// Most characters of a reason's name.
pub const MAX_REASON_CHARS: usize = 100;

/// A cancellation reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct CancellationReasonId(pub i64);

/// A reason as the library named it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CancellationReason {
    /// Which reason.
    pub id: CancellationReasonId,
    /// Its name, as the desk and the history show it.
    pub name: String,
}

/// A change to the reasons (item 20).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReasonChange {
    /// A new reason.
    Add {
        /// Its name.
        name: String,
    },
    /// Another name for a reason.
    Rename {
        /// The reason.
        id: CancellationReasonId,
        /// Its new name.
        name: String,
    },
    /// The reason is no longer offered; the history keeps its name (item 22).
    Remove {
        /// The reason.
        id: CancellationReasonId,
    },
}

/// Why a change to the reasons was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ReasonRefusal {
    /// The name is empty or longer than [`MAX_REASON_CHARS`].
    #[error("a reason needs a name of 1 to {MAX_REASON_CHARS} characters")]
    BadName,
    /// Another reason has this name, ignoring case.
    #[error("another reason has this name")]
    Taken,
    /// No reason has this id.
    #[error("no such reason")]
    Unknown,
}

impl ReasonRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::BadName => "hold-reason-error-name",
            Self::Taken => "hold-reason-error-taken",
            Self::Unknown => "hold-reason-error-unknown",
        }
    }
}

/// The change as stored: the name trimmed.
///
/// # Errors
///
/// [`ReasonRefusal::BadName`].
pub fn checked_reason_change(change: ReasonChange) -> Result<ReasonChange, ReasonRefusal> {
    let checked = |name: &str| {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > MAX_REASON_CHARS {
            Err(ReasonRefusal::BadName)
        } else {
            Ok(name.to_owned())
        }
    };
    Ok(match change {
        ReasonChange::Add { name } => ReasonChange::Add {
            name: checked(&name)?,
        },
        ReasonChange::Rename { id, name } => ReasonChange::Rename {
            id,
            name: checked(&name)?,
        },
        remove @ ReasonChange::Remove { .. } => remove,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_trimmed_and_bounded() {
        let add = |name: &str| {
            checked_reason_change(ReasonChange::Add {
                name: name.to_owned(),
            })
        };
        assert_eq!(
            add("  Exemplar danificado "),
            Ok(ReasonChange::Add {
                name: "Exemplar danificado".to_owned()
            })
        );
        assert_eq!(add("   "), Err(ReasonRefusal::BadName));
        assert_eq!(add(&"x".repeat(MAX_REASON_CHARS)).map(|_| ()), Ok(()));
        assert_eq!(
            add(&"é".repeat(MAX_REASON_CHARS + 1)),
            Err(ReasonRefusal::BadName)
        );
        let remove = ReasonChange::Remove {
            id: CancellationReasonId(3),
        };
        assert_eq!(checked_reason_change(remove.clone()), Ok(remove));
    }
}
