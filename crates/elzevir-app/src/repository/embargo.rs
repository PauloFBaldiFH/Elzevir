// SPDX-License-Identifier: GPL-3.0-or-later
//! Until when a deposit does not reach the public, and what the author lets others do with it
//! (docs/specs/repository/academic-output.md, sections 2 and 3).
use super::{RepositoryError, Result};
use jiff::civil::Date;
use sha2::{Digest as _, Sha256};

/// The most characters of what is written beside the reason of an embargo, or for lifting one.
pub const MAX_WORDS: usize = 200;

/// What somebody wrote about an embargo: 1 to [`MAX_WORDS`] characters, without the spaces
/// around them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmbargoWords(String);

impl EmbargoWords {
    /// The words, or `None` for an empty text.
    ///
    /// # Errors
    /// `WordsTooLong` past the limit.
    pub fn parse(text: &str) -> Result<Option<Self>> {
        let text = text.trim();
        if text.chars().count() > MAX_WORDS {
            return Err(RepositoryError::WordsTooLong);
        }
        Ok((!text.is_empty()).then(|| Self(text.to_owned())))
    }

    /// As they are kept.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Why a work waits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EmbargoReason {
    /// A patent or another right still being asked for.
    Patent(Option<EmbargoWords>),
    /// The publisher of the work asks for it.
    Publisher(Option<EmbargoWords>),
    /// The author asks for it.
    Author(Option<EmbargoWords>),
    /// Something else, which is always said.
    Other(EmbargoWords),
}

impl EmbargoReason {
    /// The stable code of the reason.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Patent(_) => "patent",
            Self::Publisher(_) => "publisher",
            Self::Author(_) => "author",
            Self::Other(_) => "other",
        }
    }

    /// What was written beside it.
    #[must_use]
    pub const fn words(&self) -> Option<&EmbargoWords> {
        match self {
            Self::Patent(words) | Self::Publisher(words) | Self::Author(words) => words.as_ref(),
            Self::Other(words) => Some(words),
        }
    }

    /// The reason of a stored code.
    ///
    /// # Errors
    /// `ReasonMissing` for another reason without words, `InvalidState` for an unknown code.
    pub fn read(code: &str, words: Option<EmbargoWords>) -> Result<Self> {
        match code {
            "patent" => Ok(Self::Patent(words)),
            "publisher" => Ok(Self::Publisher(words)),
            "author" => Ok(Self::Author(words)),
            "other" => words.map(Self::Other).ok_or(RepositoryError::ReasonMissing),
            _ => Err(RepositoryError::InvalidState),
        }
    }
}

/// Until when a deposit waits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Embargo {
    /// The last day it waits, in the time zone of the library.
    pub last_day: Date,
    /// Why.
    pub reason: EmbargoReason,
    /// Whether the record shows meanwhile, without the work.
    pub shows_record: bool,
}

impl Embargo {
    /// Whether `today`, in the time zone of the library, is after its last day.
    #[must_use]
    pub fn is_over(&self, today: Date) -> bool {
        self.last_day < today
    }
}

/// What the embargo or the licence of a deposit was when somebody read it, so that a form never
/// writes over what another person saved meanwhile. Nothing at all is the empty one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TermsMark(String);

impl TermsMark {
    /// The mark of an embargo.
    pub(super) fn of_embargo(embargo: Option<&Embargo>) -> Self {
        let text = |embargo: &Embargo| {
            let words = embargo.reason.words().map_or("", EmbargoWords::as_str);
            let (day, reason) = (embargo.last_day, embargo.reason.code());
            let whole = format!("{day} {reason} {} {words}", embargo.shows_record);
            format!("{:x}", Sha256::digest(whole))
        };
        Self(embargo.map(text).unwrap_or_default())
    }

    /// As a form carries it.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<String> for TermsMark {
    fn from(text: String) -> Self {
        Self(text)
    }
}

/// What the author lets others do with a work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Licence {
    /// Creative Commons Attribution 4.0.
    CcBy,
    /// The same, sharing alike.
    CcBySa,
    /// The same, with no derivatives.
    CcByNd,
    /// The same, for no commercial use.
    CcByNc,
    /// For no commercial use, sharing alike.
    CcByNcSa,
    /// For no commercial use, with no derivatives.
    CcByNcNd,
    /// The work given to the public domain.
    Cc0,
    /// To be read here and nothing more.
    AllRights,
}

impl Licence {
    /// Every one, from what allows most to what allows least.
    pub const ALL: [Self; 8] = [
        Self::Cc0,
        Self::CcBy,
        Self::CcBySa,
        Self::CcByNd,
        Self::CcByNc,
        Self::CcByNcSa,
        Self::CcByNcNd,
        Self::AllRights,
    ];

    /// The stable code, which is also the short name of the Creative Commons ones.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::CcBy => "CC BY 4.0",
            Self::CcBySa => "CC BY-SA 4.0",
            Self::CcByNd => "CC BY-ND 4.0",
            Self::CcByNc => "CC BY-NC 4.0",
            Self::CcByNcSa => "CC BY-NC-SA 4.0",
            Self::CcByNcNd => "CC BY-NC-ND 4.0",
            Self::Cc0 => "CC0 1.0",
            Self::AllRights => "all-rights-reserved",
        }
    }

    /// The licence of a stored code.
    #[must_use]
    pub fn read(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.code() == code)
    }

    /// Where its text is; `None` for all rights reserved, which has none.
    #[must_use]
    pub const fn address(self) -> Option<&'static str> {
        match self {
            Self::CcBy => Some("https://creativecommons.org/licenses/by/4.0/"),
            Self::CcBySa => Some("https://creativecommons.org/licenses/by-sa/4.0/"),
            Self::CcByNd => Some("https://creativecommons.org/licenses/by-nd/4.0/"),
            Self::CcByNc => Some("https://creativecommons.org/licenses/by-nc/4.0/"),
            Self::CcByNcSa => Some("https://creativecommons.org/licenses/by-nc-sa/4.0/"),
            Self::CcByNcNd => Some("https://creativecommons.org/licenses/by-nc-nd/4.0/"),
            Self::Cc0 => Some("https://creativecommons.org/publicdomain/zero/1.0/"),
            Self::AllRights => None,
        }
    }

    /// The licence whose text is at `address`, whatever the scheme and the last slash.
    #[must_use]
    pub fn at(address: &str) -> Option<Self> {
        let bare = |text: &str| {
            let text = text.trim().trim_end_matches('/').to_ascii_lowercase();
            let text = text
                .strip_prefix("https://")
                .or_else(|| text.strip_prefix("http://"))
                .map(str::to_owned)
                .unwrap_or(text);
            text.trim_start_matches("www.").to_owned()
        };
        let sought = bare(address);
        Self::ALL
            .into_iter()
            .find(|one| one.address().is_some_and(|known| bare(known) == sought))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn an_embargo_is_over_only_the_day_after_its_last_one() {
        let embargo = Embargo {
            last_day: date(2027, 2, 28),
            reason: EmbargoReason::Author(None),
            shows_record: false,
        };
        assert!(!embargo.is_over(date(2027, 2, 27)));
        assert!(!embargo.is_over(date(2027, 2, 28)));
        assert!(embargo.is_over(date(2027, 3, 1)));
    }

    #[test]
    fn a_form_that_read_another_embargo_or_licence_changes_nothing() {
        use crate::repository::{Deposit, DepositId, Edit, InstanceId};
        let embargo = |words: &str, shows_record| Embargo {
            last_day: date(2027, 2, 28),
            reason: EmbargoReason::Author(EmbargoWords::parse(words).unwrap()),
            shows_record,
        };
        let mut deposit = Deposit::draft(DepositId(1), InstanceId(1));
        let none = deposit.embargo_mark();
        assert_eq!(none, TermsMark::default());
        let set = |words, shows, read| Edit::SetEmbargo(embargo(words, shows), Some(read));
        deposit
            .apply(&set("In press", false, none.clone()), false)
            .unwrap();
        let first = deposit.embargo_mark();
        let refused = Err(RepositoryError::TermsConflict);
        assert_eq!(deposit.apply(&set("", true, none), false), refused);
        deposit
            .apply(&set("In press", true, first.clone()), false)
            .unwrap();
        let why = EmbargoWords::parse("It came out").unwrap().unwrap();
        let lift = |read| Edit::LiftEmbargo(why.clone(), read);
        assert_eq!(deposit.apply(&lift(first), false), refused);
        assert_eq!(deposit.embargo, Some(embargo("In press", true)));
        // Who decides over whatever there is read nothing.
        deposit
            .apply(&Edit::SetEmbargo(embargo("", false), None), false)
            .unwrap();
        let read = deposit.embargo_mark();
        deposit.apply(&lift(read), false).unwrap();

        let unset = deposit.licence_mark();
        let chosen = |licence, read| Edit::Licence(Some(licence), read);
        deposit
            .apply(&chosen(Licence::CcBy, unset.clone()), false)
            .unwrap();
        assert_eq!(deposit.apply(&chosen(Licence::Cc0, unset), false), refused);
        assert_eq!(deposit.licence, Some(Licence::CcBy));
    }

    #[test]
    fn a_reason_reads_back_and_another_one_is_always_said() {
        let words = EmbargoWords::parse("  A chapter is in press ").unwrap();
        assert_eq!(
            words.as_ref().map(EmbargoWords::as_str),
            Some("A chapter is in press")
        );
        for code in ["patent", "publisher", "author", "other"] {
            let reason = EmbargoReason::read(code, words.clone()).unwrap();
            assert_eq!((reason.code(), reason.words()), (code, words.as_ref()));
        }
        assert_eq!(
            EmbargoReason::read("other", None),
            Err(RepositoryError::ReasonMissing)
        );
        assert_eq!(EmbargoWords::parse(" "), Ok(None));
        assert!(EmbargoWords::parse(&"á".repeat(MAX_WORDS)).is_ok());
        assert_eq!(
            EmbargoWords::parse(&"á".repeat(MAX_WORDS + 1)),
            Err(RepositoryError::WordsTooLong)
        );
    }

    #[test]
    fn a_licence_reads_back_by_its_code_and_by_its_address() {
        for licence in Licence::ALL {
            assert_eq!(Licence::read(licence.code()), Some(licence));
            if let Some(address) = licence.address() {
                assert_eq!(Licence::at(address), Some(licence));
                let typed = address.replace("https://", "http://www.");
                assert_eq!(Licence::at(typed.trim_end_matches('/')), Some(licence));
            }
        }
        assert_eq!(Licence::read("CC BY 3.0"), None);
        let older = "https://creativecommons.org/licenses/by/3.0/";
        assert_eq!(Licence::at(older), None);
        assert_eq!(Licence::at(""), None);
    }
}
