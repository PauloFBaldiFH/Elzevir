// SPDX-License-Identifier: GPL-3.0-or-later
//! The desk exception: the permission to go past a rule that the block matrix sends to an
//! exception, and the library's register of reasons for one
//! (docs/specs/circulation/desk-exceptions.md).

use serde::{Deserialize, Serialize};

/// Most characters of a reason's name.
pub const MAX_REASON_CHARS: usize = 100;

/// An exception reason of the library's register.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ExceptionReasonId(pub i64);

/// A reason as the library named it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExceptionReason {
    /// Which reason.
    pub id: ExceptionReasonId,
    /// Its name, as the desk and the History show it.
    pub name: String,
    /// Whether the desk no longer offers it (item 5).
    pub retired: bool,
}

/// A change to the register of exception reasons (desk-exceptions.md, item 4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExceptionReasonChange {
    /// A new reason.
    Add {
        /// Its name.
        name: String,
    },
    /// Another name for a reason; the exceptions that gave it show the new name.
    Rename {
        /// The reason.
        id: ExceptionReasonId,
        /// Its new name.
        name: String,
    },
    /// The desk no longer offers the reason. It stays in the register, so that the
    /// exceptions that gave it keep its name (item 5).
    Retire {
        /// The reason.
        id: ExceptionReasonId,
        /// Its name, as the page showed it: the History names what was retired, and a
        /// reason renamed since the page was read is not retired by mistake.
        name: String,
    },
}

impl ExceptionReasonChange {
    /// The kind recorded in `audit_log`, under the circulation choices.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Add { .. } => "circulation_settings.add_exception_reason",
            Self::Rename { .. } => "circulation_settings.rename_exception_reason",
            Self::Retire { .. } => "circulation_settings.retire_exception_reason",
        }
    }

    /// The name the change gives or retires.
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Self::Add { name } | Self::Rename { name, .. } | Self::Retire { name, .. } => name,
        }
    }

    /// The change as stored: the name trimmed.
    ///
    /// # Errors
    ///
    /// [`ExceptionReasonRefusal::BadName`] for an empty name or one longer than
    /// [`MAX_REASON_CHARS`].
    pub fn checked(self) -> Result<Self, ExceptionReasonRefusal> {
        let named = |name: &str| {
            let name = name.trim();
            if name.is_empty() || name.chars().count() > MAX_REASON_CHARS {
                Err(ExceptionReasonRefusal::BadName)
            } else {
                Ok(name.to_owned())
            }
        };
        Ok(match self {
            Self::Add { name } => Self::Add {
                name: named(&name)?,
            },
            Self::Rename { id, name } => Self::Rename {
                id,
                name: named(&name)?,
            },
            Self::Retire { id, name } => Self::Retire {
                id,
                name: named(&name)?,
            },
        })
    }
}

/// Why a change to the register was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ExceptionReasonRefusal {
    /// The name is empty or longer than [`MAX_REASON_CHARS`].
    #[error("a reason needs a name of 1 to {MAX_REASON_CHARS} characters")]
    BadName,
    /// Another reason the desk offers has this name, ignoring case.
    #[error("another reason has this name")]
    Taken,
    /// No reason the desk offers has this id.
    #[error("no such reason")]
    Unknown,
}

impl ExceptionReasonRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::BadName => "exception-reasons-error-name",
            Self::Taken => "exception-reasons-error-taken",
            Self::Unknown => "exception-reasons-error-unknown",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_trimmed_and_bounded() {
        let add = |name: &str| {
            ExceptionReasonChange::Add {
                name: name.to_owned(),
            }
            .checked()
        };
        assert_eq!(
            add("  Course reading "),
            Ok(ExceptionReasonChange::Add {
                name: "Course reading".to_owned()
            })
        );
        assert_eq!(add(" \t "), Err(ExceptionReasonRefusal::BadName));
        assert!(add(&"x".repeat(MAX_REASON_CHARS)).is_ok());
        assert_eq!(
            add(&"é".repeat(MAX_REASON_CHARS + 1)),
            Err(ExceptionReasonRefusal::BadName)
        );
        let rename = ExceptionReasonChange::Rename {
            id: ExceptionReasonId(2),
            name: String::new(),
        };
        assert_eq!(rename.checked(), Err(ExceptionReasonRefusal::BadName));
        let retire = |name: &str| ExceptionReasonChange::Retire {
            id: ExceptionReasonId(3),
            name: name.to_owned(),
        };
        assert_eq!(retire(" Old ").checked(), Ok(retire("Old")));
    }

    #[test]
    fn a_change_is_logged_by_its_variant() {
        let change = ExceptionReasonChange::Retire {
            id: ExceptionReasonId(4),
            name: "Old".to_owned(),
        };
        let json = serde_json::to_string(&change).unwrap();
        assert_eq!(json, r#"{"Retire":{"id":4,"name":"Old"}}"#);
        assert_eq!(
            change.kind(),
            "circulation_settings.retire_exception_reason"
        );
        assert_eq!(
            serde_json::from_str::<ExceptionReasonChange>(&json).unwrap(),
            change
        );
    }
}
