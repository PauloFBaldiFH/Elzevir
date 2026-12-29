// SPDX-License-Identifier: GPL-3.0-or-later
//! What a form had read of a record, for records without a version of their own: the form
//! carries the mark, and the writer refuses the change when the record is another now
//! (docs/specs/acquisitions/budgets.md, item 28).

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The mark of a record as it was read: the SHA-256 of its fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadMark(String);

impl ReadMark {
    /// The mark of `record`.
    #[must_use]
    pub fn of(record: &impl Serialize) -> Self {
        // A record that cannot be written as JSON has no command either; it gets one mark, so
        // it is never refused for having changed.
        let fields = serde_json::to_vec(record).unwrap_or_default();
        Self(format!("{:x}", Sha256::digest(fields)))
    }

    /// The mark a form sent back; `None` when it sent none.
    #[must_use]
    pub fn sent(text: &str) -> Option<Self> {
        (!text.is_empty()).then(|| Self(text.to_owned()))
    }

    /// The mark as the form carries it.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_value_has_another_mark() {
        let read = ReadMark::of(&("Livros", 500));
        assert_eq!(read, ReadMark::of(&("Livros", 500)));
        assert_ne!(read, ReadMark::of(&("Livros", 1_500)));
        assert_eq!(ReadMark::sent(read.as_str()), Some(read));
        assert_eq!(ReadMark::sent(""), None);
    }
}
