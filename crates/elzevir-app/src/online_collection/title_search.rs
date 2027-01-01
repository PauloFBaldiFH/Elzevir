// SPDX-License-Identifier: GPL-3.0-or-later
//! The search of the titles of packages that have no record, beside the catalog's
//! (docs/specs/acquisitions/electronic-resources.md, section 12). They are no records: they
//! are not counted, exported, or given to a partner. A change builds the whole index again;
//! whether a title can be read, and by whom, is asked when it is shown.

use std::borrow::Cow;
use std::num::NonZeroUsize;

use super::titles::TitleId;
use crate::page_search::{PageIndexError, whole_index_until};
use crate::search::{Effect, EffectLog, IndexReport, SearchError};

/// Effect kind asking this index to be built again.
pub const REINDEX_LOOSE_TITLES: &str = "online_titles.reindex";

/// Most titles one search looks at.
pub const MAX_FOUND: usize = 50;

/// Most titles the results show.
pub const MAX_SHOWN: usize = 5;

/// What the index knows of a title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LooseTitle {
    /// Which.
    pub id: TitleId,
    /// Its name.
    pub name: String,
    /// Its numbers, without hyphens, and the author of a book.
    pub others: String,
}

/// One change of the index, committed with the place of the outbox it reaches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LooseTitleBatch {
    /// All it holds from now on; `None` keeps what it held.
    pub titles: Option<Vec<LooseTitle>>,
    /// The last outbox id it covers.
    pub cursor: i64,
}

/// Port: the index.
pub trait LooseTitleIndex: Send + Sync {
    /// The last outbox id in the index; `None` for one never built.
    ///
    /// # Errors
    /// When the index cannot be read.
    fn cursor(&self) -> Result<Option<i64>, SearchError>;

    /// Applies `batch` and commits it with its cursor.
    ///
    /// # Errors
    /// When the index cannot be written.
    fn apply(&self, batch: LooseTitleBatch) -> Result<(), SearchError>;

    /// The titles with every word of `text`, best first; at most [`MAX_FOUND`].
    ///
    /// # Errors
    /// When the index cannot be read.
    fn find_titles(&self, text: &str) -> Result<Vec<TitleId>, SearchError>;
}

/// Port: what the index holds, as stored now.
pub trait LooseTitleDocuments: Send + Sync {
    /// The titles without a record of the packages that show them.
    ///
    /// # Errors
    /// When storage fails.
    fn loose_title_documents(&self) -> Result<Vec<LooseTitle>, SearchError>;
}

/// What the index is asked for `text`: a number typed with hyphens loses them, as the vendors
/// send it.
#[must_use]
pub fn asked(text: &str) -> Cow<'_, str> {
    let text = text.trim();
    let is_number = text.contains('-')
        && text.contains(|one: char| one.is_ascii_digit())
        && text
            .chars()
            .all(|one| one.is_ascii_digit() || matches!(one, '-' | 'x' | 'X'));
    if is_number {
        Cow::Owned(text.replace('-', ""))
    } else {
        Cow::Borrowed(text)
    }
}

/// Brings the index up to the end of the outbox, until `should_stop` says so.
///
/// # Errors
/// [`PageIndexError`] when the outbox, storage, or the index fails.
pub fn index_loose_titles_until<L, D, I>(
    log: &L,
    documents: &D,
    index: &I,
    batch: NonZeroUsize,
    mut should_stop: impl FnMut() -> bool,
) -> Result<IndexReport, PageIndexError>
where
    L: EffectLog + ?Sized,
    D: LooseTitleDocuments + ?Sized,
    I: LooseTitleIndex + ?Sized,
{
    whole_index_until(
        (log, Effect::ReindexLooseTitles),
        || documents.loose_title_documents(),
        || index.cursor(),
        |titles, cursor| index.apply(LooseTitleBatch { titles, cursor }),
        (batch, &mut should_stop),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_number_loses_its_hyphens() {
        assert_eq!(asked(" 1234-567X "), "1234567X");
        assert_eq!(asked("978-85-000-0000-1"), "9788500000001");
        for text in ["12345678", "bem-te-vi", "-", "2020-2021 anais"] {
            assert_eq!(asked(text), text);
        }
    }
}
