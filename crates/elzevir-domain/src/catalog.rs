// SPDX-License-Identifier: GPL-3.0-or-later
//! The bibliographic model: Hub, Work, Instance, Item, Agent, Subject
//! (docs/specs/catalog/bibliographic-model.md, ADR 0001 and 0002).
//!
//! This module holds the identities and the fixed vocabularies. Every fixed vocabulary
//! has a stable number, which is what the database stores; never renumber a variant.

/// Declares an `i64` row identifier newtype.
macro_rules! row_id {
    ($(#[$doc:meta] $name:ident),+ $(,)?) => {$(
        #[$doc]
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash,
            serde::Serialize, serde::Deserialize,
        )]
        pub struct $name(pub i64);
    )+};
}

row_id! {
    /// A Hub: groups Works that share an origin (translations, adaptations, uniform title).
    HubId,
    /// A Work: the intellectual content.
    WorkId,
    /// An Instance: one published edition of a Work.
    InstanceId,
    /// An Item: one physical copy of an Instance.
    ItemId,
    /// An Agent: a person, organization, meeting or family.
    AgentId,
    /// A Subject heading.
    SubjectId,
    /// A library branch: a `bf:Organization` that holds Items (`bf:heldBy`).
    BranchId,
    /// A shelving place inside a branch (`bf:sublocation`).
    SublocationId,
    /// A collection of a branch.
    CollectionId,
    /// A circulation policy of the library (`bf:usageAndAccessPolicy`).
    PolicyId,
    /// A code in one of the [`Vocabulary`] lists.
    TermId,
    /// A batch: an operation on many rows that is undone as a whole (ADR 0026, decision 10).
    BatchId,
}

/// Declares a fixed vocabulary with a stable storage number per variant.
macro_rules! stable_enum {
    (
        $(#[$doc:meta])* $name:ident {
            $($(#[$variant_doc:meta])* $variant:ident = $code:literal,)+
        }
    ) => {
        $(#[$doc])*
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash,
            serde::Serialize, serde::Deserialize,
        )]
        #[serde(rename_all = "snake_case")]
        pub enum $name {
            $($(#[$variant_doc])* $variant,)+
        }

        impl $name {
            /// Every variant, in storage-number order.
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];

            /// The number stored in the database.
            #[must_use]
            pub const fn code(self) -> u8 {
                match self {
                    $(Self::$variant => $code,)+
                }
            }

            /// The variant stored as `code`; `None` for a number this build does not know.
            #[must_use]
            pub const fn from_code(code: u8) -> Option<Self> {
                match code {
                    $($code => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }
    };
}

stable_enum! {
    /// What kind of entity an Agent is (BIBFRAME `Person`, `Organization`, `Meeting`,
    /// `Family`; MARC21 X00, X10, X11 and X00 with first indicator 3).
    AgentKind {
        /// A person.
        Person = 1,
        /// An organization (corporate body).
        Organization = 2,
        /// A meeting or conference.
        Meeting = 3,
        /// A family.
        Family = 4,
    }
}

impl AgentKind {
    /// Local BIBFRAME class name of an Agent.
    #[must_use]
    pub const fn bibframe_class(self) -> &'static str {
        match self {
            Self::Person => "Person",
            Self::Organization => "Organization",
            Self::Meeting => "Meeting",
            Self::Family => "Family",
        }
    }
}

stable_enum! {
    /// A part of an agent's name after the first, as the elements of a MADS name
    /// (`madsrdf:elementList`): `Eichner, Alfred S.,` is the name, `1937-1988` its dates.
    NamePartKind {
        /// The ordinal or roman numeral of a person (MARC21 X00 `$b`).
        Numeration = 1,
        /// Titles and words associated with a name, such as `Sir` (X00 `$c`).
        TermsOfAddress = 2,
        /// Dates of the agent or of the meeting (`$d`).
        Date = 3,
        /// The fuller form of a name (X00 `$q`).
        FullerForm = 4,
        /// A subordinate unit of an organization or a meeting (X10 `$b`, X11 `$q`).
        Subordinate = 5,
        /// The place of a meeting (X10 and X11 `$c`).
        Place = 6,
        /// The number of a meeting or part (`$n`).
        Number = 7,
        /// The title of a work the name heading is joined to (`$t`; MADS `TitleElement`).
        Title = 8,
    }
}

stable_enum! {
    /// What an authority link of a name or subject points at (MARC21 `$0` and `$1`).
    AuthorityLinkKind {
        /// An authority record that describes the entity, such as a LC name authority.
        AuthorityRecord = 1,
        /// The entity itself, as another dataset names it, such as VIAF or Wikidata.
        RealWorldObject = 2,
    }
}

stable_enum! {
    /// What a Subject heading names (MARC21 6XX tags).
    SubjectKind {
        /// A topic (650).
        Topic = 1,
        /// A geographic name (651).
        Place = 2,
        /// A person as subject (600); headings stored before the agent kinds were told
        /// apart have this number too, as they were written back as 600.
        #[serde(alias = "agent")]
        Person = 3,
        /// A uniform title as subject (630).
        Title = 4,
        /// A genre or form (655).
        GenreForm = 5,
        /// A chronological term (648).
        Temporal = 6,
        /// An organization as subject (610).
        Organization = 7,
        /// A meeting as subject (611).
        Meeting = 8,
        /// A family as subject (600 with first indicator 3).
        Family = 9,
    }
}

impl SubjectKind {
    /// Local BIBFRAME class name of what a heading names.
    #[must_use]
    pub const fn bibframe_class(self) -> &'static str {
        match self {
            Self::Topic => "Topic",
            Self::Place => "Place",
            Self::Person => "Person",
            Self::Title => "Title",
            Self::GenreForm => "GenreForm",
            Self::Temporal => "Temporal",
            Self::Organization => "Organization",
            Self::Meeting => "Meeting",
            Self::Family => "Family",
        }
    }

    /// The kind of agent a subject of this kind is, if it names one (BIBFRAME `Agent`
    /// subclasses as subject).
    #[must_use]
    pub const fn agent(self) -> Option<AgentKind> {
        match self {
            Self::Person => Some(AgentKind::Person),
            Self::Organization => Some(AgentKind::Organization),
            Self::Meeting => Some(AgentKind::Meeting),
            Self::Family => Some(AgentKind::Family),
            Self::Topic | Self::Place | Self::Title | Self::GenreForm | Self::Temporal => None,
        }
    }
}

stable_enum! {
    /// Kinds of note on an Instance.
    NoteKind {
        /// A general note (MARC21 500).
        General = 1,
        /// A formatted contents note (MARC21 505).
        Contents = 2,
        /// A local note (MARC21 590).
        Local = 3,
    }
}

stable_enum! {
    /// Kinds of Instance identifier.
    IdentifierKind {
        /// ISBN (MARC21 020).
        Isbn = 1,
        /// ISSN (MARC21 022).
        Issn = 2,
        /// Library of Congress control number (MARC21 010).
        Lccn = 3,
        /// EAN or other standard number (MARC21 024).
        Ean = 4,
        /// Control number from another system (MARC21 035).
        SystemControlNumber = 5,
        /// Digital Object Identifier (MARC21 024, first indicator 7, source `doi`).
        Doi = 6,
        /// International Standard Music Number (MARC21 024, first indicator 2).
        Ismn = 7,
        /// OCLC number (MARC21 035 with the `(OCoLC)` prefix), kept as written.
        OclcNumber = 8,
    }
}

impl IdentifierKind {
    /// Local BIBFRAME class name of an Instance identifier.
    #[must_use]
    pub const fn bibframe_class(self) -> &'static str {
        match self {
            Self::Isbn => "Isbn",
            Self::Issn => "Issn",
            Self::Lccn => "Lccn",
            Self::Ean => "Ean",
            Self::SystemControlNumber => "Local",
            Self::Doi => "Doi",
            Self::Ismn => "Ismn",
            Self::OclcNumber => "OclcNumber",
        }
    }
}

stable_enum! {
    /// The vocabularies kept in the shared `terms` table. Branches and item types have
    /// tables of their own because circulation rules point at them.
    Vocabulary {
        /// Language codes (MARC21 language codes, as in 008/35-37 and 041).
        Language = 1,
        /// Relator terms and codes for contributions (MARC21 $e and $4).
        Relator = 2,
        // 3 and 4 held shelving locations and collections until migration 15 moved them
        // to the registries of each branch; the numbers are not reused.
        /// Classification schemes (Koha `class_sources`, such as `ddc`).
        ClassificationScheme = 5,
        /// Subject thesauri (MARC21 6XX second indicator and $2).
        Thesaurus = 6,
    }
}

stable_enum! {
    /// How a preserved source record is encoded.
    SourceFormat {
        /// ISO 2709 (MARC21), UTF-8.
        Marc21Iso2709 = 1,
    }
}

stable_enum! {
    /// How one Work relates to another. Stored one way only: the Work that holds the
    /// row is the translation, the adaptation, the part or the continuation.
    WorkRelationKind {
        /// This Work is a translation of the related Work.
        TranslationOf = 1,
        /// This Work is an adaptation of the related Work.
        AdaptationOf = 2,
        /// This Work is part of the related Work.
        PartOf = 3,
        /// This Work is a supplement to the related Work.
        SupplementTo = 4,
        /// This Work continues the related Work.
        ContinuationOf = 5,
    }
}

impl WorkRelationKind {
    /// Local BIBFRAME property name in the stored direction, from this Work to its target.
    #[must_use]
    pub const fn bibframe_property(self) -> &'static str {
        match self {
            Self::TranslationOf => "translationOf",
            Self::AdaptationOf => "derivativeOf",
            Self::PartOf => "partOf",
            Self::SupplementTo => "supplementTo",
            Self::ContinuationOf => "continues",
        }
    }
}

stable_enum! {
    /// A rule for finding a stored record equal to one being imported (Koha's default
    /// matching rules, docs/specs/catalog/record-matching.md).
    MatchRule {
        /// Same ISBN, normalized to ISBN-13.
        Isbn = 1,
        /// Same ISSN.
        Issn = 2,
        /// Same Koha `biblionumber` (`999 $c` of the source record).
        KohaBiblionumber = 3,
        /// Same control number of the same agency (`001` with `003`), the library's own
        /// included. No key is stored for it: each record's control number is.
        ControlNumber = 4,
    }
}

/// The ISBN as a match key: ISBN-13 digits when `text` holds a valid ISBN-10 or ISBN-13,
/// otherwise `None`. Only digits and `X` count, so hyphens, spaces and stray words are
/// ignored.
///
/// Koha: `Koha::Util::Normalize::ISBN` (`C4::Koha::NormalizeISBN` with `ISBN-13` and no
/// hyphens). Koha also checks the group and publisher ranges; this checks the digit.
#[must_use]
pub fn isbn13(text: &str) -> Option<String> {
    let symbols: Vec<u32> = text
        .chars()
        .filter_map(|c| match c {
            'X' | 'x' => Some(10),
            _ => c.to_digit(10),
        })
        .collect();
    match symbols.as_slice() {
        [first9 @ .., check] if symbols.len() == 10 => {
            if first9.contains(&10) || isbn10_check(first9) != *check {
                return None;
            }
            let mut digits = vec![9, 7, 8];
            digits.extend_from_slice(first9);
            let check = isbn13_check(&digits);
            digits.push(check);
            Some(digits_to_string(&digits))
        }
        [first12 @ .., check] if symbols.len() == 13 => {
            let prefix_ok = first12.starts_with(&[9, 7, 8]) || first12.starts_with(&[9, 7, 9]);
            (prefix_ok && !symbols.contains(&10) && isbn13_check(first12) == *check)
                .then(|| digits_to_string(&symbols))
        }
        _ => None,
    }
}

/// The ISBN-10 of `isbn13`, thirteen digits as [`isbn13`] gives them: the nine digits after
/// a `978` prefix with their own check digit (`X` for 10); `None` for a `979` ISBN, which
/// has no ISBN-10, or for anything else.
#[must_use]
pub fn isbn10(isbn13: &str) -> Option<String> {
    let rest = isbn13.strip_prefix("978")?;
    let digits: Vec<u32> = rest
        .chars()
        .map(|c| c.to_digit(10))
        .collect::<Option<_>>()?;
    let [first9 @ .., _] = digits.as_slice() else {
        return None;
    };
    if digits.len() != 10 {
        return None;
    }
    let mut text = digits_to_string(first9);
    match isbn10_check(first9) {
        10 => text.push('X'),
        check => text.push_str(&check.to_string()),
    }
    Some(text)
}

/// Compute the last character from nine or twelve decimal digits for a
/// transcription check. This calculation alone cannot validate a prefix
/// or establish that the number belongs to a publication. See [`isbn13`].
#[must_use]
pub fn isbn_check_digit(stem: &str) -> Option<char> {
    if !matches!(stem.len(), 9 | 12) {
        return None;
    }
    let digits = stem
        .chars()
        .map(|c| c.to_digit(10))
        .collect::<Option<Vec<_>>>()?;
    let check = match digits.len() {
        9 => isbn10_check(&digits),
        12 => isbn13_check(&digits),
        _ => return None,
    };
    match check {
        10 => Some('X'),
        _ => char::from_digit(check, 10),
    }
}

/// Check digit of an ISBN-10 from its first nine digits; 10 stands for `X`.
fn isbn10_check(digits: &[u32]) -> u32 {
    let sum: u32 = digits.iter().zip((2..=10).rev()).map(|(d, w)| d * w).sum();
    (11 - sum % 11) % 11
}

/// Check digit of an ISBN-13 (EAN-13) from its first twelve digits.
fn isbn13_check(digits: &[u32]) -> u32 {
    let sum: u32 = digits
        .iter()
        .zip([1, 3].into_iter().cycle())
        .map(|(d, w)| d * w)
        .sum();
    (10 - sum % 10) % 10
}

fn digits_to_string(digits: &[u32]) -> String {
    digits
        .iter()
        .filter_map(|&d| char::from_digit(d, 10))
        .collect()
}

/// An amount of money in cents. Never a float.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct Money(pub i64);

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trips<T: Copy + PartialEq + std::fmt::Debug>(
        all: &[T],
        code: fn(T) -> u8,
        from: fn(u8) -> Option<T>,
    ) {
        for &variant in all {
            assert_eq!(from(code(variant)), Some(variant));
        }
        let mut codes: Vec<u8> = all.iter().map(|&v| code(v)).collect();
        codes.dedup();
        assert_eq!(codes.len(), all.len(), "codes must be unique and ascending");
        assert_eq!(from(0), None);
        assert_eq!(from(u8::MAX), None);
    }

    #[test]
    fn stable_codes_round_trip_and_reject_unknown_numbers() {
        round_trips(AgentKind::ALL, AgentKind::code, AgentKind::from_code);
        round_trips(SubjectKind::ALL, SubjectKind::code, SubjectKind::from_code);
        round_trips(
            NamePartKind::ALL,
            NamePartKind::code,
            NamePartKind::from_code,
        );
        round_trips(
            IdentifierKind::ALL,
            IdentifierKind::code,
            IdentifierKind::from_code,
        );
        round_trips(NoteKind::ALL, NoteKind::code, NoteKind::from_code);
        round_trips(Vocabulary::ALL, Vocabulary::code, Vocabulary::from_code);
        round_trips(
            WorkRelationKind::ALL,
            WorkRelationKind::code,
            WorkRelationKind::from_code,
        );
        round_trips(
            SourceFormat::ALL,
            SourceFormat::code,
            SourceFormat::from_code,
        );
        round_trips(MatchRule::ALL, MatchRule::code, MatchRule::from_code);
    }

    proptest::proptest! {
        #[test]
        fn computed_isbn_digits_agree_with_catalog_validation(
            stem in "(97[89])?[0-9]{9}",
        ) {
            let check = isbn_check_digit(&stem).unwrap();
            let number = format!("{stem}{check}");
            let canonical = isbn13(&number).unwrap();
            if stem.len() == 9 {
                assert_eq!(isbn10(&canonical), Some(number));
            } else {
                assert_eq!(canonical, number);
            }
        }
    }

    #[test]
    fn isbns_become_isbn13() {
        // ISBN-10 with and without hyphens, and with X as check digit.
        assert_eq!(isbn13("85-60342-01-X").as_deref(), Some("9788560342013"));
        assert_eq!(isbn13("856034201x").as_deref(), Some("9788560342013"));
        assert_eq!(isbn13("0-8044-2957-X").as_deref(), Some("9780804429573"));
        assert_eq!(isbn13("080442957x").as_deref(), Some("9780804429573"));
        // ISBN-13 stays, hyphens and spaces go.
        assert_eq!(
            isbn13("978-85-60342-01-3").as_deref(),
            Some("9788560342013")
        );
        assert_eq!(
            isbn13("979 10 90636 07 1").as_deref(),
            Some("9791090636071")
        );
        // Wrong check digit, wrong prefix, wrong length, X inside.
        assert_eq!(isbn13("8560342013"), None);
        assert_eq!(isbn13("9778560342013"), None);
        assert_eq!(isbn13("978856034201"), None);
        assert_eq!(isbn13("85603X2016"), None);
        assert_eq!(isbn13(""), None);
    }

    #[test]
    fn a_978_isbn_has_an_isbn10() {
        assert_eq!(isbn10("9788560342013").as_deref(), Some("856034201X"));
        assert_eq!(isbn10("9788535910667").as_deref(), Some("8535910662"));
        assert_eq!(isbn10("9791090636071"), None);
        assert_eq!(isbn10("978856034201"), None);
        assert_eq!(isbn10("97885603420X3"), None);
        for ten in ["856034201X", "080442957X", "8535910662"] {
            assert_eq!(
                isbn13(ten)
                    .and_then(|thirteen| isbn10(&thirteen))
                    .as_deref(),
                Some(ten)
            );
        }
    }
}
