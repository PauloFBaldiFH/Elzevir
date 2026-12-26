// SPDX-License-Identifier: GPL-3.0-or-later
//! The orders of a search, and the one it starts in where the library chose it
//! (docs/specs/catalog/advanced-search.md, items 10 and 10a).

/// The order of a search's hits (docs/specs/catalog/advanced-search.md, item 10). Ties
/// keep the Instance order; Instances without the key come last either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Sort {
    /// Best match first.
    Relevance,
    /// By the Work's title sort key, A to Z.
    Title,
    /// By the Work's title sort key, Z to A.
    TitleDesc,
    /// By the main contributor, A to Z.
    Author,
    /// By the main contributor, Z to A.
    AuthorDesc,
    /// By year of publication, newest first.
    Date,
    /// The records catalogued or imported last first (Paulo, 2026-12-06: the strip's
    /// "Newest").
    Newest,
    /// By year of publication, oldest first.
    DateAsc,
    /// By the shelf key of the first Item's call number, as on the shelf; staff only
    /// (item 49).
    CallNumber,
    /// By the shelf key, from the end of the shelf; staff only.
    CallNumberDesc,
    /// By the oldest Item's acquisition date, oldest first; staff only (item 49).
    Acquired,
    /// By the newest Item's acquisition date, newest first; staff only.
    AcquiredDesc,
}

impl Sort {
    /// Every order, as the panel lists them.
    pub const ALL: [Self; 12] = [
        Self::Relevance,
        Self::Title,
        Self::TitleDesc,
        Self::Author,
        Self::AuthorDesc,
        Self::Date,
        Self::DateAsc,
        Self::Newest,
        Self::CallNumber,
        Self::CallNumberDesc,
        Self::Acquired,
        Self::AcquiredDesc,
    ];

    /// Whether only the staff may ask for this order: the OPAC keeps its default
    /// (docs/specs/catalog/advanced-search.md, item 50).
    #[must_use]
    pub const fn is_staff_only(self) -> bool {
        matches!(
            self,
            Self::CallNumber | Self::CallNumberDesc | Self::Acquired | Self::AcquiredDesc
        )
    }

    /// The name in the address (`sort=title-desc`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Relevance => "relevance",
            Self::Title => "title",
            Self::TitleDesc => "title-desc",
            Self::Author => "author",
            Self::AuthorDesc => "author-desc",
            Self::Date => "date",
            Self::DateAsc => "date-asc",
            Self::Newest => "newest",
            Self::CallNumber => "call-number",
            Self::CallNumberDesc => "call-number-desc",
            Self::Acquired => "acquired",
            Self::AcquiredDesc => "acquired-desc",
        }
    }

    /// The order a search starts in when the library chose this one: `None` for relevance,
    /// which is the default with words and gives way to the title without them
    /// (docs/specs/catalog/advanced-search.md, item 10a).
    #[must_use]
    pub fn starting(self) -> Option<Self> {
        (self != Self::Relevance).then_some(self)
    }

    /// The order named `name`, if any.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|sort| sort.name() == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_library_that_chose_relevance_starts_as_before() {
        assert_eq!(Sort::Relevance.starting(), None);
        assert_eq!(Sort::Date.starting(), Some(Sort::Date));
        for sort in Sort::ALL {
            assert_eq!(Sort::from_name(sort.name()), Some(sort));
        }
    }
}
