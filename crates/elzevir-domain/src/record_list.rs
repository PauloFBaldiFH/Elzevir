// SPDX-License-Identifier: GPL-3.0-or-later
//! A list of Instances that the library publishes or a patron keeps, and the rules of one
//! list (docs/specs/opac/lists.md, items 1 to 4). Lists are entities of their own: the LC
//! ontology has none, and Koha keeps them apart from the records too (`virtualshelves`).

use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::patron::PatronId;

/// The longest list name, in characters (item 2). Koha takes 255.
pub const MAX_NAME: usize = 100;

/// The most entries a list holds (item 4). Koha has no limit.
pub const MAX_ENTRIES: usize = 5_000;

/// The most lists one patron owns (item 4). Koha has no limit.
pub const MAX_PATRON_LISTS: usize = 100;

/// The most invitation links one list has waiting (item 22). Koha has no limit.
pub const MAX_WAITING_LINKS: usize = 20;

/// The most patrons one list is shared with (item 23). Koha has no limit.
pub const MAX_SHAREES: usize = 50;

/// How long an invitation link works, in seconds: 14 days (item 22).
///
/// Koha: `Koha::Virtualshelfshare::SHARE_INVITATION_EXPIRY_DAYS`, 14.
pub const LINK_SECONDS: i64 = 14 * 24 * 60 * 60;

/// Who a list belongs to: the library, whose lists staff publish in the OPAC (items 8 to
/// 14), or one patron, whose lists are private (items 15 to 20).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ListOwner {
    /// A library list.
    Library,
    /// A patron's own list.
    Patron(PatronId),
}

/// A list's name: trimmed, 1 to [`MAX_NAME`] characters (item 2).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ListName(String);

impl ListName {
    /// `text` without spaces at both ends, or why it cannot name a list.
    ///
    /// Koha: `Koha::Virtualshelf::store` refuses no name; its form requires one.
    ///
    /// # Errors
    ///
    /// [`ListRefusal::NameMissing`] for an empty name, [`ListRefusal::NameTooLong`] past
    /// [`MAX_NAME`] characters.
    pub fn parse(text: &str) -> Result<Self, ListRefusal> {
        let name = text.trim();
        if name.is_empty() {
            return Err(ListRefusal::NameMissing);
        }
        if name.chars().count() > MAX_NAME {
            return Err(ListRefusal::NameTooLong);
        }
        Ok(Self(name.to_owned()))
    }

    /// The name as typed, trimmed.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether `other` names the same list, letters compared without case or accents in
    /// any script (item 2).
    ///
    /// Koha: `Koha::Virtualshelf::is_shelfname_valid`, whose database collation
    /// (`utf8mb4_unicode_ci`) ignores case and accents: "Poésia" is "POESIA" there.
    #[must_use]
    pub fn same_as(&self, other: &str) -> bool {
        folded(&self.0) == folded(other.trim())
    }

    /// The name with ` (n)` after it, the name cut so the whole fits in [`MAX_NAME`]
    /// characters: how a list that meets another of the same name in one patron's account
    /// is told apart (items 29 and 34).
    #[must_use]
    pub fn numbered(&self, n: usize) -> Self {
        let suffix = format!(" ({n})");
        let room = MAX_NAME.saturating_sub(suffix.chars().count());
        let base: String = self.0.chars().take(room).collect();
        Self(format!("{}{suffix}", base.trim_end()))
    }
}

/// `text` in lower case without accents, as names are compared.
fn folded(text: &str) -> String {
    // Lowered as a whole, so a final Greek sigma stays final on both sides.
    text.nfd()
        .filter(|c| !is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase()
}

impl TryFrom<String> for ListName {
    type Error = ListRefusal;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text)
    }
}

impl From<ListName> for String {
    fn from(name: ListName) -> Self {
        name.0
    }
}

/// The order a list shows its entries in (item 3).
///
/// Koha: `virtualshelves.sortfield`, the same five, `title` by default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ListSort {
    /// By title.
    #[default]
    Title,
    /// By the first author.
    Author,
    /// By publication date, oldest first.
    PublicationDate,
    /// By call number.
    CallNumber,
    /// The entry added last comes first.
    DateAdded,
}

impl ListSort {
    /// Every sort, in the order the forms offer them.
    pub const ALL: [Self; 5] = [
        Self::Title,
        Self::Author,
        Self::PublicationDate,
        Self::CallNumber,
        Self::DateAdded,
    ];

    /// Stable name used in storage and addresses.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Author => "author",
            Self::PublicationDate => "date",
            Self::CallNumber => "call_number",
            Self::DateAdded => "added",
        }
    }

    /// The sort named `code`, if any.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|sort| sort.code() == code)
    }
}

/// Who may add and remove titles in a patron list (item 18).
///
/// Koha: `virtualshelves.allow_change_from_others`; the owner always may here, since
/// `allow_change_from_owner = 0` is not kept (deviation 3).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WhoMayChange {
    /// Only the owner, the default.
    #[default]
    OnlyOwner,
    /// The owner and the patrons the list is shared with.
    OwnerAndSharees,
}

impl WhoMayChange {
    /// Whether the patrons the list is shared with may add and remove titles, as stored.
    #[must_use]
    pub const fn sharees_change(self) -> bool {
        matches!(self, Self::OwnerAndSharees)
    }

    /// The choice that `sharees_change` stores.
    #[must_use]
    pub const fn from_sharees_change(sharees_change: bool) -> Self {
        if sharees_change {
            Self::OwnerAndSharees
        } else {
            Self::OnlyOwner
        }
    }
}

/// How a patron stands to a patron list (items 16 and 17).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ListStanding {
    /// The patron owns it.
    Owner,
    /// It is shared with the patron.
    Sharee,
    /// Anyone else, to whom the list does not exist (item 17).
    Stranger,
}

/// What a patron asks to do with a patron list (item 18).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ListAct {
    /// See it and its entries.
    See,
    /// Add or remove titles.
    ChangeEntries,
    /// Rename it, sort it, choose who may change it, share it or delete it.
    Manage,
}

/// Whether a patron who stands to a list as `standing` may `act` on it, the list letting
/// `who` change its titles (items 16 to 18).
///
/// Koha: `Koha::Virtualshelf::can_be_viewed`, `can_biblios_be_added`,
/// `can_biblios_be_removed`, `can_be_managed` and `can_be_deleted`, for a private list.
#[must_use]
pub const fn may(standing: ListStanding, who: WhoMayChange, act: ListAct) -> bool {
    match (standing, act) {
        (ListStanding::Owner, _) | (ListStanding::Sharee, ListAct::See) => true,
        (ListStanding::Sharee, ListAct::ChangeEntries) => who.sharees_change(),
        (ListStanding::Sharee, ListAct::Manage) | (ListStanding::Stranger, _) => false,
    }
}

/// Why a change to a list breaks a rule of items 2 and 4.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum ListRefusal {
    /// The name is empty once trimmed.
    #[error("the list needs a name")]
    NameMissing,
    /// The name is longer than [`MAX_NAME`] characters.
    #[error("the list name is longer than {MAX_NAME} characters")]
    NameTooLong,
    /// Another list of the same group has this name, case aside.
    #[error("another list has this name")]
    NameTaken,
    /// The list would hold more than [`MAX_ENTRIES`].
    #[error("a list holds at most {MAX_ENTRIES} titles")]
    TooManyEntries,
    /// The patron would own more than [`MAX_PATRON_LISTS`].
    #[error("a patron owns at most {MAX_PATRON_LISTS} lists")]
    TooManyLists,
    /// The list would have more than [`MAX_WAITING_LINKS`] links waiting.
    #[error("a list has at most {MAX_WAITING_LINKS} links waiting")]
    TooManyLinks,
    /// The list would be shared with more than [`MAX_SHAREES`] patrons.
    #[error("a list is shared with at most {MAX_SHAREES} patrons")]
    TooManySharees,
}

impl ListRefusal {
    /// The Fluent key that explains it.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::NameMissing => "list-error-name-missing",
            Self::NameTooLong => "list-error-name-too-long",
            Self::NameTaken => "list-error-name-taken",
            Self::TooManyEntries => "list-error-too-many-entries",
            Self::TooManyLists => "list-error-too-many-lists",
            Self::TooManyLinks => "list-error-too-many-links",
            Self::TooManySharees => "list-error-too-many-sharees",
        }
    }
}

/// Whether a list holding `held` entries takes `new` more, refused whole past the limit
/// (item 4).
///
/// # Errors
///
/// [`ListRefusal::TooManyEntries`] when `held + new` passes [`MAX_ENTRIES`].
pub const fn entries_fit(held: usize, new: usize) -> Result<(), ListRefusal> {
    if held.saturating_add(new) > MAX_ENTRIES {
        Err(ListRefusal::TooManyEntries)
    } else {
        Ok(())
    }
}

/// Whether a patron who owns `owned` lists may own one more (item 4).
///
/// # Errors
///
/// [`ListRefusal::TooManyLists`] when they own [`MAX_PATRON_LISTS`] already.
pub const fn one_more_list(owned: usize) -> Result<(), ListRefusal> {
    if owned >= MAX_PATRON_LISTS {
        Err(ListRefusal::TooManyLists)
    } else {
        Ok(())
    }
}

/// Whether a list with `waiting` links that still work may have one more (item 22).
///
/// # Errors
///
/// [`ListRefusal::TooManyLinks`] when [`MAX_WAITING_LINKS`] wait already.
pub const fn one_more_link(waiting: usize) -> Result<(), ListRefusal> {
    if waiting >= MAX_WAITING_LINKS {
        Err(ListRefusal::TooManyLinks)
    } else {
        Ok(())
    }
}

/// Whether a list shared with `sharees` patrons may be shared with one more (item 23).
///
/// # Errors
///
/// [`ListRefusal::TooManySharees`] when it is shared with [`MAX_SHAREES`] already.
pub const fn one_more_sharee(sharees: usize) -> Result<(), ListRefusal> {
    if sharees >= MAX_SHAREES {
        Err(ListRefusal::TooManySharees)
    } else {
        Ok(())
    }
}

/// The moment a link made at `made` (in seconds) stops working: the second after
/// [`LINK_SECONDS`], since the link still works at fourteen days exactly (item 22).
///
/// Koha: `Koha::Virtualshelfshare::has_expired`, true only once now is past `sharedate`
/// plus 14 days.
#[must_use]
pub const fn link_expires(made: i64) -> i64 {
    made.saturating_add(LINK_SECONDS).saturating_add(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn a_numbered_name_fits_in_a_hundred_characters() {
        let name = ListName::parse("Leituras").unwrap();
        assert_eq!(name.numbered(2).as_str(), "Leituras (2)");
        let long = ListName::parse(&"ç".repeat(MAX_NAME)).unwrap();
        let numbered = long.numbered(12);
        assert_eq!(numbered.as_str().chars().count(), MAX_NAME);
        assert!(numbered.as_str().ends_with("ç (12)"));
        // A cut that ends on a space leaves no double space.
        let spaced = ListName::parse(&format!("{} b", "a".repeat(MAX_NAME - 5))).unwrap();
        assert_eq!(
            spaced.numbered(2).as_str(),
            format!("{} (2)", "a".repeat(MAX_NAME - 5))
        );
    }

    #[test]
    fn a_name_is_trimmed_and_needs_one_to_a_hundred_characters() {
        assert_eq!(
            ListName::parse("  Leituras de verão ").unwrap().as_str(),
            "Leituras de verão"
        );
        assert_eq!(ListName::parse("   "), Err(ListRefusal::NameMissing));
        assert_eq!(ListName::parse(""), Err(ListRefusal::NameMissing));
        let hundred = "ç".repeat(MAX_NAME);
        assert_eq!(ListName::parse(&hundred).unwrap().as_str(), hundred);
        assert_eq!(
            ListName::parse(&format!("{hundred}a")),
            Err(ListRefusal::NameTooLong)
        );
    }

    #[test]
    fn names_are_the_same_without_regard_to_case_or_accents_in_any_script() {
        let name = ListName::parse("Ação Educativa").unwrap();
        assert!(name.same_as("AÇÃO EDUCATIVA"));
        assert!(name.same_as(" ação educativa "));
        // Koha's collation answers so too (tests/data/koha-list-rules-oracle.tsv).
        assert!(name.same_as("Acao Educativa"));
        assert!(ListName::parse("Ωδές").unwrap().same_as("ΩΔΕΣ"));
        assert!(!name.same_as("Ação Educativa 2"));
    }

    #[test]
    fn a_stored_name_reads_back_only_when_it_keeps_the_rule() {
        let name: ListName = serde_json::from_str("\"Novidades\"").unwrap();
        assert_eq!(serde_json::to_string(&name).unwrap(), "\"Novidades\"");
        assert!(serde_json::from_str::<ListName>("\" \"").is_err());
    }

    #[test]
    fn sorts_round_trip_through_their_codes_and_title_comes_first() {
        for sort in ListSort::ALL {
            assert_eq!(ListSort::from_code(sort.code()), Some(sort));
        }
        assert_eq!(ListSort::default(), ListSort::Title);
        assert_eq!(ListSort::from_code("copyrightdate"), None);
    }

    #[test]
    fn a_list_takes_up_to_five_thousand_entries_and_a_patron_a_hundred_lists() {
        assert_eq!(entries_fit(4_999, 1), Ok(()));
        assert_eq!(entries_fit(4_999, 2), Err(ListRefusal::TooManyEntries));
        assert_eq!(
            entries_fit(0, MAX_ENTRIES + 1),
            Err(ListRefusal::TooManyEntries)
        );
        assert_eq!(entries_fit(usize::MAX, 1), Err(ListRefusal::TooManyEntries));
        assert_eq!(one_more_list(99), Ok(()));
        assert_eq!(one_more_list(100), Err(ListRefusal::TooManyLists));
    }

    #[test]
    fn the_owner_may_do_anything_and_a_sharee_sees_and_changes_titles_only_when_let() {
        use ListAct::{ChangeEntries, Manage, See};
        use ListStanding::{Owner, Sharee, Stranger};
        use WhoMayChange::{OnlyOwner, OwnerAndSharees};
        for who in [OnlyOwner, OwnerAndSharees] {
            for act in [See, ChangeEntries, Manage] {
                assert!(may(Owner, who, act));
                assert!(!may(Stranger, who, act));
            }
            assert!(may(Sharee, who, See));
            assert!(!may(Sharee, who, Manage));
        }
        assert!(!may(Sharee, OnlyOwner, ChangeEntries));
        assert!(may(Sharee, OwnerAndSharees, ChangeEntries));
    }

    #[test]
    fn who_may_change_is_stored_as_whether_sharees_may() {
        assert_eq!(WhoMayChange::default(), WhoMayChange::OnlyOwner);
        for who in [WhoMayChange::OnlyOwner, WhoMayChange::OwnerAndSharees] {
            assert_eq!(WhoMayChange::from_sharees_change(who.sharees_change()), who);
        }
    }

    #[test]
    fn every_refusal_has_its_own_message() {
        let refusals = [
            ListRefusal::NameMissing,
            ListRefusal::NameTooLong,
            ListRefusal::NameTaken,
            ListRefusal::TooManyEntries,
            ListRefusal::TooManyLists,
        ];
        let keys: std::collections::BTreeSet<_> = refusals
            .iter()
            .map(|refusal| refusal.message_key())
            .collect();
        assert_eq!(keys.len(), refusals.len());
    }

    proptest! {
        #[test]
        fn a_parsed_name_keeps_the_rule(text in "\\PC{0,120}") {
            if let Ok(name) = ListName::parse(&text) {
                prop_assert_eq!(name.as_str(), name.as_str().trim());
                prop_assert!(!name.as_str().is_empty());
                prop_assert!(name.as_str().chars().count() <= MAX_NAME);
                prop_assert!(name.same_as(&text));
            }
        }
    }

    #[test]
    fn a_list_has_up_to_twenty_links_and_fifty_sharees_and_a_link_works_fourteen_days() {
        assert_eq!(one_more_link(19), Ok(()));
        assert_eq!(one_more_link(20), Err(ListRefusal::TooManyLinks));
        assert_eq!(one_more_sharee(49), Ok(()));
        assert_eq!(one_more_sharee(50), Err(ListRefusal::TooManySharees));
        assert_eq!(link_expires(1_000), 1_000 + 1_209_600 + 1);
        assert_eq!(link_expires(i64::MAX), i64::MAX);
    }
}
