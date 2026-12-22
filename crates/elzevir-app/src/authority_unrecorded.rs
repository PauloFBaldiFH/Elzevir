// SPDX-License-Identifier: GPL-3.0-or-later
//! Headings the Works use that no authority record of the library names
//! (docs/specs/catalog/authority-merge.md, items 50 to 54).

use crate::authority_unlink::LinkedAuthority;

/// Rows shown on one page of the list (item 51).
pub const ROWS_PER_PAGE: usize = 100;

/// An agent or a controlled subject that Works name and no authority record does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnrecordedHeading {
    /// The authority.
    pub authority: LinkedAuthority,
    /// Its kind's stable code ([`elzevir_domain::catalog::AgentKind::code`] or
    /// [`elzevir_domain::catalog::SubjectKind::code`]).
    pub kind: u8,
    /// Its heading.
    pub heading: String,
    /// A subject's vocabulary code, when it has one.
    pub source: Option<String>,
    /// How many Works name it.
    pub works: u64,
}

/// How much the list holds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UnrecordedCount {
    /// How many authority records the library has. Without any, no heading is pending
    /// (item 50).
    pub records: u64,
    /// How many headings the list holds.
    pub headings: u64,
}

impl UnrecordedCount {
    /// How many pages the list has, at least one.
    #[must_use]
    pub fn pages(self) -> usize {
        usize::try_from(self.headings)
            .unwrap_or(usize::MAX)
            .div_ceil(ROWS_PER_PAGE)
            .max(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_has_at_least_one_page_and_one_more_for_what_is_left_over() {
        let pages = |headings| {
            UnrecordedCount {
                records: 1,
                headings,
            }
            .pages()
        };
        assert_eq!([0, 1, 100, 101, 250].map(pages), [1, 1, 1, 2, 3]);
    }
}
