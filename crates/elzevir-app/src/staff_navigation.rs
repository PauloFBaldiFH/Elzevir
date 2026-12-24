// SPDX-License-Identifier: GPL-3.0-or-later
//! What each staff account puts first in its navigation: the screens it pins, a letter for
//! some of them, and the order of its hubs (docs/specs/interface/personal-navigation.md).
//! Screens, letters and hubs are names of the registry of staff screens, which the web
//! crate holds; here they are only kept to a sound shape.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::staff::{StaffDirectoryError, StaffId};
use crate::staff_preferences::StaffPreferences;

/// The most screens an account pins (item 2).
pub const MAX_PINS: usize = 8;

/// One pinned screen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pin {
    /// The screen's route, as the registry declares it.
    pub screen: String,
    /// The letter that opens it with `Alt`.
    pub letter: Option<char>,
}

/// An account's choices, whole: saving replaces what was stored.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Navigation {
    pins: Vec<Pin>,
    hubs: Vec<String>,
}

/// Why choices do not fit together.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NavigationProblem {
    /// More screens than an account pins.
    #[error("{0} screens pinned, more than {MAX_PINS}")]
    TooMany(usize),
    /// The same screen pinned twice.
    #[error("the screen {0} is pinned twice")]
    ScreenTwice(String),
    /// Two pinned screens with the same letter.
    #[error("the letter {0} is given twice")]
    LetterTwice(char),
    /// The same hub placed twice.
    #[error("the hub {0} is placed twice")]
    HubTwice(String),
}

impl Navigation {
    /// The choices, checked against each other (items 2 to 4). No pins and no hubs is the
    /// standard navigation.
    ///
    /// # Errors
    ///
    /// Too many screens, or a screen, a letter or a hub given twice.
    pub fn new(pins: Vec<Pin>, hubs: Vec<String>) -> Result<Self, NavigationProblem> {
        if pins.len() > MAX_PINS {
            return Err(NavigationProblem::TooMany(pins.len()));
        }
        let (mut screens, mut letters, mut placed) =
            (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
        for pin in &pins {
            if !screens.insert(pin.screen.as_str()) {
                return Err(NavigationProblem::ScreenTwice(pin.screen.clone()));
            }
            if let Some(letter) = pin.letter
                && !letters.insert(letter)
            {
                return Err(NavigationProblem::LetterTwice(letter));
            }
        }
        if let Some(twice) = hubs.iter().find(|hub| !placed.insert(hub.as_str())) {
            return Err(NavigationProblem::HubTwice(twice.clone()));
        }
        Ok(Self { pins, hubs })
    }

    /// The pinned screens, in the order chosen.
    #[must_use]
    pub fn pins(&self) -> &[Pin] {
        &self.pins
    }

    /// The hubs' keys in the order chosen; empty for the standard order.
    #[must_use]
    pub fn hubs(&self) -> &[String] {
        &self.hubs
    }
}

/// What is stored for an account.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StoredNavigation {
    /// How many times it was saved; 0 for an account that never chose.
    pub revision: i64,
    /// The choices.
    pub navigation: Navigation,
}

/// An account saves its navigation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NavigationSaved {
    /// The account, which sends the command itself.
    pub staff: StaffId,
    /// The revision its form was drawn from (item 7).
    pub replaces: i64,
    /// The choices.
    pub navigation: Navigation,
}

/// Why a saving did not happen.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NavigationError {
    /// Another window of the account saved after this form was drawn.
    #[error("the navigation was saved elsewhere meanwhile")]
    Changed,
    /// The store could not do it.
    #[error(transparent)]
    Storage(#[from] StaffDirectoryError),
}

/// Port: the stored navigation of the staff accounts. Whoever keeps it keeps their interface
/// preferences too: both are the account's own choices about what it sees.
pub trait StaffNavigations: StaffPreferences {
    /// What `staff` chose; the default for an account that never chose.
    ///
    /// # Errors
    ///
    /// Storage failures.
    fn navigation(&self, staff: StaffId) -> Result<StoredNavigation, StaffDirectoryError>;

    /// Stores the account's choices in place of the earlier ones.
    ///
    /// # Errors
    ///
    /// Choices saved elsewhere meanwhile, and storage failures.
    fn save_navigation(&self, saved: NavigationSaved) -> Result<(), NavigationError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pin(screen: &str, letter: Option<char>) -> Pin {
        Pin {
            screen: screen.to_owned(),
            letter,
        }
    }

    #[test]
    fn a_choice_pins_each_screen_and_letter_once() {
        let kept = Navigation::new(
            vec![pin("/equipe/b", Some('g')), pin("/equipe/a", None)],
            vec!["serials".to_owned(), "catalog".to_owned()],
        )
        .unwrap();
        assert_eq!(kept.pins()[0].screen, "/equipe/b");
        assert_eq!(kept.hubs(), ["serials", "catalog"]);
        assert_eq!(
            Navigation::new(vec![pin("/equipe/a", None), pin("/equipe/a", None)], vec![]),
            Err(NavigationProblem::ScreenTwice("/equipe/a".to_owned()))
        );
        assert_eq!(
            Navigation::new(
                vec![pin("/equipe/a", Some('g')), pin("/equipe/b", Some('g'))],
                vec![]
            ),
            Err(NavigationProblem::LetterTwice('g'))
        );
        assert_eq!(
            Navigation::new(vec![], vec!["catalog".to_owned(), "catalog".to_owned()]),
            Err(NavigationProblem::HubTwice("catalog".to_owned()))
        );
    }

    #[test]
    fn an_account_pins_eight_screens_at_most() {
        let pins = |count: usize| {
            (0..count)
                .map(|n| pin(&format!("/equipe/{n}"), None))
                .collect::<Vec<_>>()
        };
        assert!(Navigation::new(pins(MAX_PINS), vec![]).is_ok());
        assert_eq!(
            Navigation::new(pins(MAX_PINS + 1), vec![]),
            Err(NavigationProblem::TooMany(9))
        );
    }
}
