// SPDX-License-Identifier: GPL-3.0-or-later
//! How a server that does not understand a search is asked more simply
//! (docs/specs/catalog/copy-cataloging.md, items 16e to 16g).

use std::collections::BTreeSet;

use elzevir_app::drafts::DraftField;

/// Most times one search asks a server: as Koha would, and twice more simply.
pub(crate) const MOST_ATTEMPTS: usize = 3;

/// What a server said it does not know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Unknown {
    /// How a word is to be compared: its position, structure, truncation and the like.
    Comparison,
    /// Where a word is to be searched, in the words the server named it with.
    Index(String),
}

/// How a server is asked. The usual one asks as Koha does.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Manner {
    /// Only where to search is said, and not how to compare.
    pub(crate) plain: bool,
    /// The fields whose words are looked for in any field.
    pub(crate) in_any: BTreeSet<DraftField>,
}

impl Manner {
    /// A simpler way to ask for `fields` of a server that does not know `unknown`; `None`
    /// when there is none. `index` is the name the server's own index of a field has, which
    /// its refusal may repeat, and `None` when the field has none to give up.
    ///
    /// When the refusal names no index of the search, all of them are given up but the one
    /// for any field.
    pub(crate) fn simpler(
        &self,
        unknown: &Unknown,
        fields: &[(DraftField, &str)],
        index: impl Fn(DraftField) -> Option<String>,
    ) -> Option<Self> {
        let mut simpler = self.clone();
        match unknown {
            Unknown::Comparison => simpler.plain = true,
            Unknown::Index(said) => {
                let given: Vec<(DraftField, String)> = fields
                    .iter()
                    .filter(|(field, _)| !self.in_any.contains(field))
                    .filter_map(|(field, _)| Some((*field, index(*field)?)))
                    .collect();
                let named = |name: &str| {
                    said.split(|c: char| !(c.is_alphanumeric() || "._-".contains(c)))
                        .any(|word| word.eq_ignore_ascii_case(name))
                };
                let mut refused: Vec<DraftField> = given
                    .iter()
                    .filter(|(_, name)| named(name))
                    .map(|(field, _)| *field)
                    .collect();
                if refused.is_empty() {
                    refused = given.iter().map(|(field, _)| *field).collect();
                    refused.retain(|field| *field != DraftField::Any);
                }
                simpler.in_any.extend(refused);
            }
        }
        (simpler != *self).then_some(simpler)
    }

    /// The `fields` of a search whose words are looked for in any field.
    pub(crate) fn loosened(&self, fields: &[(DraftField, &str)]) -> Vec<DraftField> {
        fields
            .iter()
            .map(|(field, _)| *field)
            .filter(|field| *field != DraftField::Any && self.in_any.contains(field))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIELDS: [(DraftField, &str); 3] = [
        (DraftField::Isbn, "9788535902771"),
        (DraftField::Any, "Capitu"),
        (DraftField::Title, "Dom Casmurro"),
    ];

    fn index(field: DraftField) -> Option<String> {
        match field {
            DraftField::Isbn => Some("bath.isbn".to_owned()),
            DraftField::Title => Some("dc.title".to_owned()),
            _ => None,
        }
    }

    fn unknown(said: &str) -> Unknown {
        Unknown::Index(said.to_owned())
    }

    #[test]
    fn a_refused_index_is_given_up_and_the_others_stay() {
        let usual = Manner::default();
        let asked = usual
            .simpler(&unknown("Unsupported index: BATH.ISBN"), &FIELDS, index)
            .unwrap();
        assert_eq!(asked.loosened(&FIELDS), [DraftField::Isbn]);
        // Another one after it, and then there is nothing left to give up.
        let asked = asked
            .simpler(&unknown("Unsupported index: dc.title"), &FIELDS, index)
            .unwrap();
        assert_eq!(
            asked.loosened(&FIELDS),
            [DraftField::Isbn, DraftField::Title]
        );
        assert_eq!(asked.simpler(&unknown("dc.title"), &FIELDS, index), None);
    }

    #[test]
    fn a_refusal_that_names_no_index_gives_up_all_of_them() {
        let asked = Manner::default()
            .simpler(&unknown("Unsupported index"), &FIELDS, index)
            .unwrap();
        assert_eq!(
            asked.loosened(&FIELDS),
            [DraftField::Isbn, DraftField::Title]
        );
        // A search of any field has nothing simpler.
        let any = [(DraftField::Any, "Capitu")];
        assert_eq!(Manner::default().simpler(&unknown(""), &any, index), None);
    }

    #[test]
    fn how_to_compare_is_given_up_once() {
        let asked = Manner::default()
            .simpler(&Unknown::Comparison, &FIELDS, index)
            .unwrap();
        assert!(asked.plain && asked.in_any.is_empty());
        assert_eq!(asked.simpler(&Unknown::Comparison, &FIELDS, index), None);
    }
}
