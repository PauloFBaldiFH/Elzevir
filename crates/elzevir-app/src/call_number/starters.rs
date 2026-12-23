// SPDX-License-Identifier: GPL-3.0-or-later
//! Profiles to start from, by kind of library (call-number.md, section 37). Each one fills
//! the form of a new profile; nothing is saved before a person saves it.

use super::{
    BiographyRule, CompiledRule, Corporate, CriticismRule, EventRule, Frequency, LanguageMark,
    Mark, Method, Profile, ShelfArea, TitleRule, TranslatorMark,
};

/// The kind of library a new profile starts from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Starter {
    /// A school or a small library without an author table.
    School,
    /// A public library.
    Public,
    /// A university or college library.
    Academic,
    /// A specialized library with the Universal Decimal Classification.
    Special,
    /// A library with the Library of Congress Classification.
    Congress,
    /// Someone's own books.
    Personal,
}

impl Starter {
    /// Every kind, in the order the page shows them.
    pub const ALL: [Self; 6] = [
        Self::School,
        Self::Public,
        Self::Academic,
        Self::Special,
        Self::Congress,
        Self::Personal,
    ];

    /// Its name in the address of the page.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::School => "school",
            Self::Public => "public",
            Self::Academic => "academic",
            Self::Special => "special",
            Self::Congress => "congress",
            Self::Personal => "personal",
        }
    }

    /// The kind named `code`.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.code() == code)
    }

    /// The settings it starts with.
    #[must_use]
    pub fn profile(self) -> Profile {
        let full = Profile::starting();
        match self {
            Self::School => Profile {
                layout: "{class};{notation};v. {volume};ex. {copy}".into(),
                ..plain(Method::Letters)
            },
            Self::Personal => Profile {
                copy: Frequency::Never,
                shelf: ShelfArea::Library,
                layout: "{class};{notation}".into(),
                ..plain(Method::Letters)
            },
            Self::Public => Profile {
                layout: "{class};{notation};{edition}. ed.;v. {volume};ex. {copy}".into(),
                ..full
            },
            Self::Academic => Profile {
                layout: "{class};{notation};{edition}. ed.;v. {volume};{year};ex. {copy}".into(),
                ..full
            },
            Self::Special => Profile {
                scheme: "udc".into(),
                layout: "{class};{notation};{edition}. ed.;v. {volume};{year};ex. {copy}".into(),
                ..full
            },
            Self::Congress => Profile {
                scheme: "lcc".into(),
                layout: "{class};{notation};{year};v. {volume};c. {copy}".into(),
                ..plain(Method::Lc)
            },
        }
    }
}

/// A profile without marks after the author notation.
fn plain(method: Method) -> Profile {
    Profile {
        method,
        mark: Mark::None,
        edition: Frequency::Never,
        corporate: Corporate::Base,
        compiled: CompiledRule::Title,
        ..Profile::default()
    }
}

impl Profile {
    /// What the form of a new profile starts with when no kind of library is chosen
    /// (call-number.md, section 8). Manuals file an organization or event by its name, not
    /// by its first word, and a translation by its original title with the letter of its
    /// language (section 25). [`Corporate::First`] and the others stay the defaults of the
    /// model, because a profile saved without a rule means them. The letters of the
    /// languages are left to the form, which starts with a list in the reader's language.
    #[must_use]
    pub fn starting() -> Self {
        Self {
            corporate: Corporate::Base,
            title: TitleRule::Preferred,
            translation: LanguageMark::Point,
            translator: TranslatorMark::Always,
            biography: BiographyRule::Subject,
            criticism: CriticismRule::Author,
            compiled: CompiledRule::Title,
            event: EventRule::Year,
            ..Self::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As the form shows it: the interface brings the letters of the languages.
    fn filled(profile: Profile) -> Profile {
        Profile {
            language_letters: "por P; eng I".into(),
            ..profile
        }
    }

    #[test]
    fn every_kind_of_library_starts_with_a_layout_that_works() {
        let shown = |kind: Starter| {
            let profile = filled(kind.profile());
            assert!(profile.valid(), "{kind:?}");
            assert_eq!(Starter::from_code(kind.code()), Some(kind));
            profile.examples().unwrap()
        };
        for (kind, first, second) in [
            (Starter::School, "005.1 SAM", "005.1 SAM v. 3 ex. 2"),
            (
                Starter::Public,
                "005.1 S123p",
                "005.1 S123p 2. ed. v. 3 ex. 2",
            ),
            (
                Starter::Academic,
                "005.1 S123p 2026",
                "005.1 S123p 2. ed. v. 3 2026 ex. 2",
            ),
            (
                Starter::Special,
                "004.4 S123p 2026",
                "004.4 S123p 2. ed. v. 3 2026 ex. 2",
            ),
            (
                Starter::Congress,
                "QA76.73 .S26 2026",
                "QA76.73 .S26 2026 v. 3 c. 2",
            ),
            (Starter::Personal, "005.1 SAM", "005.1 SAM"),
        ] {
            assert_eq!(shown(kind), [first, second], "{kind:?}");
        }
        assert_eq!(Starter::from_code("other"), None);
        assert!(filled(Profile::starting()).valid());
    }
}
