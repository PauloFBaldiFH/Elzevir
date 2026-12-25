// SPDX-License-Identifier: GPL-3.0-or-later
//! The Bib-1 attributes a Z39.50 server is asked with
//! (docs/specs/catalog/copy-cataloging.md, items 12 to 12d).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use super::{ServerProblem, ServerRecords};
use crate::drafts::DraftField;

/// Most attributes of one term. Bib-1 has six types, and some servers add their own.
pub const MAX_ATTRIBUTES: usize = 10;
/// Highest type of attribute read.
const MAX_TYPE: u8 = 99;
/// The type that names the index searched.
const USE: u8 = 1;
/// The ways Koha's library names the Bib-1 set before an attribute.
const BIB1_NAMES: [&str; 3] = ["bib-1", "bib1", "1.2.840.10003.3.1"];

/// Bib-1 attributes, each type once, in the order written: `1=4 5=100`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueryAttributes(Vec<(u8, u16)>);

impl QueryAttributes {
    /// Reads `4=1 5=100`, with spaces or commas between them, or as Koha writes them:
    /// `@attr 4=1 @attr 5=100`. Of a type written twice the last one stays, as in the
    /// library Koha asks with. `None` when it is anything else.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let mut read = Vec::new();
        let mut words = text
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|word| !word.is_empty())
            .peekable();
        while let Some(word) = words.next() {
            let word = if word == "@attr" {
                let named = |word: &&str| BIB1_NAMES.contains(&&*word.to_ascii_lowercase());
                words.next_if(named);
                words.next()?
            } else {
                word
            };
            let (kind, value) = word.split_once('=')?;
            let kind = number::<u8>(kind).filter(|kind| (USE..=MAX_TYPE).contains(kind))?;
            let value = number(value)?;
            read.retain(|(other, _)| *other != kind);
            read.push((kind, value));
        }
        (read.len() <= MAX_ATTRIBUTES).then_some(Self(read))
    }

    /// Whether there is none.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn has(&self, kind: u8) -> bool {
        self.0.iter().any(|(other, _)| *other == kind)
    }
}

/// A number written only with digits, since `parse` alone takes a sign.
fn number<T: std::str::FromStr>(text: &str) -> Option<T> {
    text.bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| text.parse().ok())?
}

impl fmt::Display for QueryAttributes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (at, (kind, value)) in self.0.iter().enumerate() {
            let space = if at == 0 { "" } else { " " };
            write!(f, "{space}{kind}={value}")?;
        }
        Ok(())
    }
}

/// The attributes every server is asked with, unless it has its own.
///
/// Koha: `C4::Breeding::_bib_build_query` and `_auth_build_query`.
#[must_use]
pub const fn usual_attributes(field: DraftField) -> &'static [(u8, u16)] {
    match field {
        DraftField::Author => &[(1, 1003)],
        DraftField::Isbn => &[(1, 7), (5, 1)],
        DraftField::Issn => &[(1, 8), (5, 1)],
        DraftField::Any => &[(1, 1016)],
        DraftField::Title => &[(1, 4)],
        DraftField::PersonalName => &[(1, 1)],
        DraftField::CorporateName => &[(1, 2)],
        DraftField::MeetingName => &[(1, 3)],
        DraftField::Name => &[(1, 1002)],
        DraftField::Subject => &[(1, 21)],
        DraftField::UniformTitle => &[(1, 6)],
        DraftField::Year => &[(1, 31)],
        DraftField::LcCallNumber => &[(1, 16), (2, 3), (3, 1), (4, 1), (5, 1), (6, 1)],
        // Koha asks the index of LC call numbers for a Dewey number, whose own one is 13
        // (docs/specs/catalog/copy-cataloging.md, item 16d).
        DraftField::Dewey => &[(1, 16)],
        DraftField::ControlNumber => &[(1, 12)],
        DraftField::StandardIdentifier => &[(1, 1007)],
    }
}

/// The attributes one Z39.50 server is asked with; empty for the usual ones.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuerySettings {
    /// Added to every term that has none of the same type (Koha
    /// `z3950servers.attributes`).
    pub every: QueryAttributes,
    /// In place of the usual ones of each search field.
    pub fields: BTreeMap<DraftField, QueryAttributes>,
}

impl QuerySettings {
    /// Reads the attributes of every term and of each field, as typed. An empty text is
    /// none.
    ///
    /// # Errors
    ///
    /// [`ServerProblem::Attributes`] for the first text that is not a list of them.
    pub fn read<'a>(
        every: &str,
        fields: impl IntoIterator<Item = (DraftField, &'a str)>,
    ) -> Result<Self, ServerProblem> {
        let read = |field, text: &str| {
            QueryAttributes::parse(text).ok_or_else(|| ServerProblem::Attributes {
                field,
                written: text.trim().to_owned(),
            })
        };
        Ok(Self {
            every: read(None, every)?,
            fields: fields
                .into_iter()
                .map(|(field, text)| Ok((field, read(Some(field), text)?)))
                .collect::<Result<_, _>>()?,
        })
    }

    /// The attributes of a term of `field`, in the order Koha sends them: those of the
    /// field, then those of every term whose type the field does not have, each group
    /// from the last written to the first.
    ///
    /// Koha: `C4::Breeding::Z3950Search`, which writes `attributes` before the query, as
    /// its ZOOM library reads it.
    #[must_use]
    pub fn of(&self, field: DraftField) -> Vec<(u8, u16)> {
        let own: &[(u8, u16)] = self
            .fields
            .get(&field)
            .map_or_else(|| usual_attributes(field), |own| &own.0);
        let has = |kind: u8| own.iter().any(|(other, _)| *other == kind);
        let every = self.every.0.iter().filter(|(kind, _)| !has(*kind));
        own.iter().rev().chain(every.rev()).copied().collect()
    }

    /// The settings for a server that did not understand these: with `plain`, only the
    /// index of each field, and the words of the fields `in_any` in the index for any field
    /// (docs/specs/catalog/copy-cataloging.md, item 16e).
    #[must_use]
    pub fn simpler(&self, plain: bool, in_any: &BTreeSet<DraftField>) -> Self {
        let own = |field| {
            let asked = if in_any.contains(&field) {
                DraftField::Any
            } else {
                field
            };
            let mut own = self.of(asked);
            // As written, which is the reverse of how it is sent.
            own.reverse();
            own.retain(|(kind, _)| !plain || *kind == USE);
            (field, QueryAttributes(own))
        };
        Self {
            every: QueryAttributes::default(),
            fields: DraftField::ALL.into_iter().map(own).collect(),
        }
    }

    /// The settings as stored: without empty lists, each one of a field that `records`
    /// are searched by and that says where to search.
    pub(super) fn checked(mut self, records: ServerRecords) -> Result<Self, ServerProblem> {
        self.fields.retain(|_, own| !own.is_empty());
        for (field, own) in &self.fields {
            records.searched_by(*field)?;
            if !own.has(USE) && !self.every.has(USE) {
                return Err(ServerProblem::NoUse(*field));
            }
        }
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Option<String> {
        QueryAttributes::parse(text).map(|attributes| attributes.to_string())
    }

    #[test]
    fn attributes_are_read_as_typed_or_as_koha_writes_them() {
        for (text, kept) in [
            ("", ""),
            (" 4=1 ", "4=1"),
            ("1=4, 5=100", "1=4 5=100"),
            ("@attr 4=1 @attr 5=100", "4=1 5=100"),
            ("@attr bib-1 1=4", "1=4"),
            ("@attr 4=1 @attr 4=6", "4=6"),
        ] {
            assert_eq!(read(text).as_deref(), Some(kept), "{text}");
        }
        for text in [
            "4",
            "4=",
            "=1",
            "0=1",
            "100=1",
            "4=+1",
            "4=70000",
            "1=title",
            "@attr",
            "@and 1=4",
            "@attr gils 1=4",
            "4=1;5=1",
        ] {
            assert_eq!(read(text), None, "{text}");
        }
        let many = |most: usize| (1..=most).fold(String::new(), |all, at| format!("{all} {at}=1"));
        assert!(read(&many(MAX_ATTRIBUTES)).is_some());
        assert!(read(&many(MAX_ATTRIBUTES + 1)).is_none());
    }

    #[test]
    fn the_attributes_of_a_field_win_over_those_of_every_term() {
        let settings = QuerySettings::read(
            "2=3 4=6 5=100",
            [(DraftField::Title, "1=5 4=1"), (DraftField::Author, "")],
        )
        .unwrap()
        .checked(ServerRecords::Bibliographic)
        .unwrap();
        assert_eq!(settings.fields.len(), 1, "an empty list is none");
        assert_eq!(
            settings.of(DraftField::Title),
            [(4, 1), (1, 5), (5, 100), (2, 3)]
        );
        assert_eq!(
            settings.of(DraftField::Isbn),
            [(5, 1), (1, 7), (4, 6), (2, 3)]
        );
        assert_eq!(QuerySettings::default().of(DraftField::Title), [(1, 4)]);
    }

    #[test]
    fn a_simpler_search_says_only_where_and_may_look_in_any_field() {
        let settings = QuerySettings::read("4=1", [(DraftField::Title, "1=5 5=100")]).unwrap();
        let any = BTreeSet::from([DraftField::Isbn]);
        let loose = settings.simpler(false, &any);
        assert_eq!(loose.of(DraftField::Title), settings.of(DraftField::Title));
        assert_eq!(loose.of(DraftField::Isbn), [(1, 1016), (4, 1)]);
        let plain = settings.simpler(true, &any);
        assert_eq!(plain.of(DraftField::Title), [(1, 5)]);
        assert_eq!(plain.of(DraftField::Isbn), [(1, 1016)]);
        assert_eq!(plain.of(DraftField::LcCallNumber), [(1, 16)]);
    }

    #[test]
    fn a_field_says_where_it_searches_and_belongs_to_the_records() {
        let checked = |every, field, own| {
            QuerySettings::read(every, [(field, own)])
                .unwrap()
                .checked(ServerRecords::Bibliographic)
        };
        assert_eq!(
            checked("", DraftField::Isbn, "5=100"),
            Err(ServerProblem::NoUse(DraftField::Isbn))
        );
        assert!(checked("1=1016", DraftField::Isbn, "5=100").is_ok());
        assert!(checked("", DraftField::Any, "1=1035").is_ok());
        assert!(matches!(
            checked("", DraftField::PersonalName, "1=1"),
            Err(ServerProblem::Field { .. })
        ));
        assert_eq!(
            QuerySettings::read("", [(DraftField::Isbn, " 1=x ")]),
            Err(ServerProblem::Attributes {
                field: Some(DraftField::Isbn),
                written: "1=x".to_owned()
            })
        );
    }
}
