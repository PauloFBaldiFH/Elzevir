// SPDX-License-Identifier: GPL-3.0-or-later
//! Until when a deposit does not reach the public, and what the author lets others do with it
//! (docs/specs/repository/academic-output.md, sections 2 and 3).
use super::{RepositoryError, Result};
use jiff::civil::Date;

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
