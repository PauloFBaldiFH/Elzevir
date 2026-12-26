// SPDX-License-Identifier: GPL-3.0-or-later
//! The searches a patron asked to keep on their own account
//! (docs/specs/opac/own-searches.md, section 1a).
//!
//! Koha: `C4::Search::History`, which keeps those of every signed-in patron without asking.

use elzevir_domain::patron::PatronId;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::patron_account::PatronAccountError;
use crate::patrons::PatronRefusal;

/// How many searches an account keeps (item 11): the latest ones.
pub const MOST_KEPT: usize = 50;

/// How many days a search stays on the account after it was last made (item 11).
pub const KEPT_DAYS: u32 = 180;

/// The longest address kept (section 2): the address of a search made by hand is far shorter.
const LONGEST_ADDRESS: usize = 2_000;

/// The longest search in words kept.
const LONGEST_SAID: usize = 500;

/// A search of the OPAC, as the list shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptSearch {
    /// Its address, without a page.
    pub address: String,
    /// The search in words.
    pub said: String,
    /// How many records it found when it was last made.
    pub found: usize,
}

impl KeptSearch {
    /// The search at `address`, said as `said`; `None` when the address is of no search of
    /// the OPAC or is too long to keep.
    #[must_use]
    pub fn new(address: &str, said: &str, found: usize) -> Option<Self> {
        let is_search = address.starts_with("/search?") && address.len() <= LONGEST_ADDRESS;
        (is_search && !said.trim().is_empty()).then(|| Self {
            address: address.to_owned(),
            said: said.chars().take(LONGEST_SAID).collect(),
            found,
        })
    }
}

/// What a patron does with the searches of their account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeptSearchCommand {
    /// Starts keeping them, or stops and forgets them all (items 9 and 13).
    Choose {
        /// The patron.
        patron: PatronId,
        /// Whether they are kept from now on.
        keeps: bool,
        /// When the patron chose.
        at: Timestamp,
    },
    /// A search the patron made; kept only while they ask for it (item 10).
    Add {
        /// The patron.
        patron: PatronId,
        /// The search.
        search: KeptSearch,
        /// When it was made.
        at: Timestamp,
    },
    /// Forgets one search, or every one (item 12).
    Forget {
        /// The patron.
        patron: PatronId,
        /// Its address; `None` for every one.
        address: Option<String>,
    },
}

impl KeptSearchCommand {
    /// The patron.
    #[must_use]
    pub fn patron(&self) -> PatronId {
        match self {
            Self::Choose { patron, .. }
            | Self::Add { patron, .. }
            | Self::Forget { patron, .. } => *patron,
        }
    }

    /// Stable name of the command in the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Choose { .. } => "patrons.choose_kept_searches",
            Self::Add { .. } => "patrons.keep_search",
            Self::Forget { .. } => "patrons.forget_searches",
        }
    }

    /// What the audit log keeps (item 14): whose choice and which, and of a search nothing,
    /// not even whose it was.
    #[must_use]
    pub fn audited(&self) -> Option<(PatronId, bool)> {
        match self {
            Self::Choose { patron, keeps, .. } => Some((*patron, *keeps)),
            Self::Add { .. } | Self::Forget { .. } => None,
        }
    }
}

/// The searches kept on the accounts, as the OPAC reads and writes them.
pub trait KeptSearches: Send + Sync {
    /// Whether the patron asked to keep their searches.
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails.
    fn keeps(&self, patron: PatronId) -> Result<bool, PatronAccountError>;

    /// The searches kept, the latest first; `None` for a patron who did not ask for it.
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails.
    fn kept(&self, patron: PatronId) -> Result<Option<Vec<KeptSearch>>, PatronAccountError>;

    /// Runs what the patron asked, with no staff actor.
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails; the inner [`PatronRefusal`] for a patron
    /// who is gone.
    fn change(
        &self,
        command: KeptSearchCommand,
    ) -> Result<Result<(), PatronRefusal>, PatronAccountError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_search_of_the_opac_is_kept_and_never_a_huge_one() {
        let kept = KeptSearch::new("/search?q=machado", "machado", 3).unwrap();
        assert_eq!((kept.said.as_str(), kept.found), ("machado", 3));
        assert_eq!(KeptSearch::new("//elsewhere/search?q=a", "a", 1), None);
        assert_eq!(KeptSearch::new("/record/1", "a", 1), None);
        assert_eq!(KeptSearch::new("/search?q=", " ", 1), None);
        let long = format!("/search?q={}", "a".repeat(LONGEST_ADDRESS));
        assert_eq!(KeptSearch::new(&long, "a", 1), None);
        let said = "é".repeat(LONGEST_SAID + 1);
        let kept = KeptSearch::new("/search?q=e", &said, 1).unwrap();
        assert_eq!(kept.said.chars().count(), LONGEST_SAID);
    }

    #[test]
    fn the_log_says_who_chose_and_never_what_was_searched() {
        let (patron, at) = (PatronId(7), Timestamp::UNIX_EPOCH);
        let choose = KeptSearchCommand::Choose {
            patron,
            keeps: true,
            at,
        };
        assert_eq!(choose.audited(), Some((patron, true)));
        let search = KeptSearch::new("/search?q=a", "a", 1).unwrap();
        let add = KeptSearchCommand::Add { patron, search, at };
        assert_eq!(add.audited(), None);
        let address = Some("/search?q=a".to_owned());
        assert_eq!(
            KeptSearchCommand::Forget { patron, address }.audited(),
            None
        );
    }
}
