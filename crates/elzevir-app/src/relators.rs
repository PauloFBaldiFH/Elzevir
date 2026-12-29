// SPDX-License-Identifier: GPL-3.0-or-later
//! What a relator term means when it is an abbreviation (docs/specs/catalog/
//! marc21-mapping.md, "An abbreviated role"; audit of rules, BIB-8).
//!
//! `$e org.` is the Portuguese "organizador", and the Library of Congress has a code `org`
//! that means "originator". A term is a word, and never a code because it looks like one:
//! only `$4` gives a code.
use elzevir_data::vocabulary;

use crate::listing::sort_key;

/// What an abbreviated term says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Abbreviated {
    /// A role of the relators of the Library of Congress, by its code.
    Code(&'static str),
    /// A word that the list does not have, in the language of the abbreviation.
    Word(&'static str),
}

/// The abbreviations of the Brazilian records, without the period.
const PORTUGUESE: [(&str, Abbreviated); 17] = [
    ("adapt", Abbreviated::Code("adp")),
    ("col", Abbreviated::Word("colaborador")),
    ("colab", Abbreviated::Word("colaborador")),
    ("coord", Abbreviated::Word("coordenador")),
    ("coords", Abbreviated::Word("coordenador")),
    ("dir", Abbreviated::Word("diretor")),
    ("ed", Abbreviated::Code("edt")),
    ("eds", Abbreviated::Code("edt")),
    ("fot", Abbreviated::Code("pht")),
    ("il", Abbreviated::Code("ill")),
    ("ilust", Abbreviated::Code("ill")),
    ("narr", Abbreviated::Code("nrt")),
    ("org", Abbreviated::Word("organizador")),
    ("orgs", Abbreviated::Word("organizador")),
    ("pref", Abbreviated::Word("prefaciador")),
    ("rev", Abbreviated::Word("revisor")),
    ("trad", Abbreviated::Code("trl")),
];

/// The meaning of `term` when it is an abbreviation: a Portuguese one first, then a code of
/// the Library of Congress written as a term (`$e ill.`), as many records do.
#[must_use]
pub fn abbreviated(term: &str) -> Option<Abbreviated> {
    let key = sort_key(term);
    if let Some((_, meaning)) = PORTUGUESE.iter().find(|(written, _)| *written == key) {
        return Some(*meaning);
    }
    vocabulary::scheme("relators")
        .and_then(|scheme| scheme.concept(&key))
        .map(|concept| Abbreviated::Code(concept.code))
}

/// The term of a contribution when its `role` is only that term, with no code: the model
/// keeps the term in small letters as the role of a field without `$4`.
#[must_use]
pub fn term_alone<'a>(role: Option<&str>, term: Option<&'a str>) -> Option<&'a str> {
    term.filter(|term| role.is_none_or(|role| role == term.to_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_portuguese_abbreviation_is_never_the_code_it_looks_like() {
        for term in ["org", "org.", "Org."] {
            assert_eq!(abbreviated(term), Some(Abbreviated::Word("organizador")));
        }
        assert_eq!(abbreviated("rev."), Some(Abbreviated::Word("revisor")));
        assert_eq!(abbreviated("col."), Some(Abbreviated::Word("colaborador")));
        assert_eq!(abbreviated("trad."), Some(Abbreviated::Code("trl")));
        assert_eq!(abbreviated("il."), Some(Abbreviated::Code("ill")));
        assert_eq!(abbreviated("ill."), Some(Abbreviated::Code("ill")));
        assert_eq!(abbreviated("autor"), None);
        assert_eq!(abbreviated("posfácio de"), None);
    }

    #[test]
    fn every_code_of_the_table_is_on_the_list() {
        for (written, meaning) in PORTUGUESE {
            if let Abbreviated::Code(code) = meaning {
                let list = vocabulary::scheme("relators").unwrap();
                assert!(list.concept(code).is_some(), "{written}");
            }
        }
    }

    #[test]
    fn a_role_with_a_code_is_not_the_term_alone() {
        assert_eq!(term_alone(Some("org"), Some("org")), Some("org"));
        assert_eq!(term_alone(Some("autor"), Some("Autor")), Some("Autor"));
        assert_eq!(term_alone(None, Some("autor")), Some("autor"));
        assert_eq!(term_alone(Some("edt"), Some("org")), None);
        assert_eq!(term_alone(Some("edt"), None), None);
    }
}
