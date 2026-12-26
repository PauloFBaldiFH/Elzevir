// SPDX-License-Identifier: GPL-3.0-or-later
//! How each staff account likes its interface: the screen that opens after it signs in, the
//! space between the lines of tables, and the view that some screens open in
//! (docs/specs/interface/account-preferences.md). A preference never changes what the
//! account may do. Screens are names of the registry the web crate holds.

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::language::Language;
use elzevir_domain::staff_policy::FirstWeekday;
use serde::{Deserialize, Serialize};

use crate::search_combination::{CombinationUsed, SearchCombination};
use crate::staff::{StaffDirectoryError, StaffId};

/// The space above and below the lines of tables (item 10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Density {
    /// More lines on the screen.
    Compact,
    /// More room between them.
    Roomy,
}

impl Density {
    /// Every density an account may choose in place of the standard one.
    pub const ALL: [Self; 2] = [Self::Compact, Self::Roomy];

    /// Its stored name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Roomy => "roomy",
        }
    }

    /// The density stored as `name`.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|density| density.as_str() == name)
    }
}

/// The view that the screens with a compact and a full one open in (item 11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpeningView {
    /// What identifies each record, and the desk's actions.
    Compact,
    /// Every detail.
    Full,
}

impl OpeningView {
    /// Every view an account may choose in place of each screen's own.
    pub const ALL: [Self; 2] = [Self::Compact, Self::Full];

    /// Its stored name, which is also the name the pages use.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Full => "full",
        }
    }

    /// The view stored as `name`.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|view| view.as_str() == name)
    }
}

/// What the desk says by sound, besides in words (item 25).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sound {
    /// Nothing, whatever the library's accounts start with (item 31).
    Silence,
    /// Only what needs attention: a refusal, a hold to set aside.
    Attention,
    /// That, and another sound for what went well.
    Every,
}

impl Sound {
    /// Every choice an account may make in place of the library's.
    pub const ALL: [Self; 3] = [Self::Silence, Self::Attention, Self::Every];

    /// Its stored name, which is also the name the pages use.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Silence => "silence",
            Self::Attention => "attention",
            Self::Every => "every",
        }
    }

    /// The choice stored as `name`.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|sound| sound.as_str() == name)
    }
}

/// What the desk says by sound to an account that chose `chosen`, in a library whose accounts
/// start `with_sounds` or not (items 25 and 31).
#[must_use]
pub const fn sound_in_force(chosen: Option<Sound>, with_sounds: bool) -> Sound {
    match chosen {
        Some(sound) => sound,
        None if with_sounds => Sound::Every,
        None => Sound::Silence,
    }
}

/// An account's preferences, whole: saving replaces what was stored. What is `None` was not
/// chosen and follows the standard.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preferences {
    /// The route of the screen that opens after signing in, as the registry declares it.
    pub first_screen: Option<String>,
    /// The space between the lines of tables.
    pub density: Option<Density>,
    /// The view of the screens that have two.
    pub opening_view: Option<OpeningView>,
    /// The language of the staff interface; the library's when not chosen.
    #[serde(default)]
    pub language: Option<Language>,
    /// What the desk says by sound; what the library's accounts start with when not chosen.
    #[serde(default)]
    pub sound: Option<Sound>,
    /// The day its calendars start the week on; the library's when not chosen.
    #[serde(default)]
    pub first_weekday: Option<FirstWeekday>,
    /// Whether the catalog shows it only the Items of the branch its session is at; what the
    /// library's accounts start with when not chosen.
    #[serde(default)]
    pub own_branch_items: Option<bool>,
}

/// What is stored for an account.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StoredPreferences {
    /// How many times it was saved; 0 for an account that never chose.
    pub revision: i64,
    /// The preferences.
    pub preferences: Preferences,
}

/// An account saves its preferences.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreferencesSaved {
    /// The account, which sends the command itself.
    pub staff: StaffId,
    /// The revision its form was drawn from (item 2).
    pub replaces: i64,
    /// The preferences.
    pub preferences: Preferences,
}

/// How an account sees one list (items 16 to 24): the default is the list as everyone sees it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListView {
    /// The columns left out, by the key of their name. What is kept is what was left out, so
    /// a column that a later version brings shows.
    pub hidden: BTreeSet<String>,
    /// The order the list opens in, by the name its address gives it.
    pub order: Option<String>,
}

/// The lists an account changed, by the route of their screens.
pub type ListViews = BTreeMap<String, ListView>;

/// An account keeps how it sees one list, in place of what it kept for that list before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListViewSaved {
    /// The account, which sends the command itself.
    pub staff: StaffId,
    /// The route of the list's screen, as the registry declares it.
    pub list: String,
    /// What it sees.
    pub view: ListView,
}

/// Why a saving did not happen.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PreferencesError {
    /// Another window or computer of the account saved after this form was drawn.
    #[error("the preferences were saved elsewhere meanwhile")]
    Changed,
    /// The store could not do it.
    #[error(transparent)]
    Storage(#[from] StaffDirectoryError),
}

/// Port: the stored preferences of the staff accounts.
pub trait StaffPreferences: Send + Sync {
    /// What `staff` chose; the default for an account that never chose.
    ///
    /// # Errors
    ///
    /// Storage failures.
    fn preferences(&self, staff: StaffId) -> Result<StoredPreferences, StaffDirectoryError>;

    /// Stores the account's preferences in place of the earlier ones.
    ///
    /// # Errors
    ///
    /// Preferences saved elsewhere meanwhile, and storage failures.
    fn save_preferences(&self, saved: PreferencesSaved) -> Result<(), PreferencesError>;

    /// The lists `staff` changed; none for an account that never did.
    ///
    /// # Errors
    ///
    /// Storage failures.
    fn list_views(&self, staff: StaffId) -> Result<ListViews, StaffDirectoryError>;

    /// Stores how the account sees one list; the default forgets the list.
    ///
    /// # Errors
    ///
    /// Storage failures.
    fn save_list_view(&self, saved: ListViewSaved) -> Result<(), StaffDirectoryError>;

    /// The combination of fields `staff` last searched the catalog by
    /// (docs/specs/catalog/advanced-search.md, item 64); `None` before the first, and when
    /// this version cannot read it.
    ///
    /// # Errors
    ///
    /// Storage failures.
    fn last_combination(
        &self,
        staff: StaffId,
    ) -> Result<Option<SearchCombination>, StaffDirectoryError>;

    /// Stores the combination in place of the earlier one.
    ///
    /// # Errors
    ///
    /// Storage failures.
    fn keep_combination(&self, used: CombinationUsed) -> Result<(), StaffDirectoryError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_value_is_read_back_from_its_name_and_no_other_is() {
        for density in Density::ALL {
            assert_eq!(Density::parse(density.as_str()), Some(density));
        }
        for view in OpeningView::ALL {
            assert_eq!(OpeningView::parse(view.as_str()), Some(view));
        }
        for sound in Sound::ALL {
            assert_eq!(Sound::parse(sound.as_str()), Some(sound));
        }
        assert_eq!(Sound::parse("none"), None);
        assert_eq!(Density::parse("full"), None);
        assert_eq!(OpeningView::parse(""), None);
    }
    #[test]
    fn the_accounts_own_sound_wins_over_the_librarys() {
        assert_eq!(sound_in_force(None, false), Sound::Silence);
        assert_eq!(sound_in_force(None, true), Sound::Every);
        for sound in Sound::ALL {
            assert_eq!(sound_in_force(Some(sound), true), sound);
            assert_eq!(sound_in_force(Some(sound), false), sound);
        }
    }
}
