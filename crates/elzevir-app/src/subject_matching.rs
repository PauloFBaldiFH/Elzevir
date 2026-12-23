// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's own subjects for headings that a model suggested
//! (docs/specs/catalog/ai-proposals.md, "Subjects from a photograph", items 3 to 5).

use std::collections::BTreeSet;

use elzevir_domain::catalog::SubjectId;

use crate::authority_duplicates::folded;
use crate::catalog::{CatalogReadError, NewSubject};
use crate::suggestions::{
    AuthoritySuggestions, SUGGESTION_LIMIT, SubjectSuggestion, lookup_prefix,
};

/// Most subjects of the library shown for one heading.
pub const MAX_MATCHES: usize = 5;

/// A subject of the library that a suggested heading found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    /// The subject.
    pub subject: SubjectSuggestion,
    /// Whether the Work already has it.
    pub present: bool,
}

/// Suggested headings beside what the library has.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MatchedTerms {
    /// The headings with subjects of the library, each subject once.
    pub found: Vec<(String, Vec<Match>)>,
    /// The headings with none: text to check, never a link.
    pub unknown: Vec<String>,
}

/// What comes before the first subdivision of a heading, when it has one.
fn before_subdivision(term: &str) -> Option<&str> {
    ["--", " - ", " \u{2013} ", " \u{2014} "]
        .iter()
        .filter_map(|dash| term.split_once(dash))
        .map(|(main, _)| main.trim())
        .min_by_key(|main| main.len())
        .filter(|main| !main.is_empty())
}

/// Whether `subject` is the one that a row of a Work names.
fn names(row: &NewSubject, subject: &SubjectSuggestion) -> bool {
    row.authority == Some(subject.id)
        || (row.kind, &row.heading, &row.thesaurus)
            == (subject.kind, &subject.heading, &subject.thesaurus)
}

/// Looks up each heading among the library's subjects, for a Work that has `present`.
///
/// # Errors
///
/// When storage fails.
pub fn match_terms(
    terms: &[String],
    present: &[NewSubject],
    suggestions: &dyn AuthoritySuggestions,
) -> Result<MatchedTerms, CatalogReadError> {
    let look_up = |text: &str| match lookup_prefix(text) {
        Some(text) => suggestions.subjects(text, SUGGESTION_LIMIT),
        None => Ok(Vec::new()),
    };
    let mut matched = MatchedTerms::default();
    let mut read: BTreeSet<String> = BTreeSet::new();
    let mut shown: BTreeSet<SubjectId> = BTreeSet::new();
    for term in terms {
        let plain = folded(term);
        if !read.insert(plain.clone()) {
            continue;
        }
        let mut found = look_up(term)?;
        if found.is_empty()
            && let Some(main) = before_subdivision(term)
        {
            found = look_up(main)?;
        }
        if found.is_empty() {
            matched.unknown.push(term.clone());
            continue;
        }
        // A stable sort: the lookup's own order says which of the others come first.
        found.sort_by_key(|one| folded(&one.heading) != plain);
        found.retain(|one| !shown.contains(&one.id));
        found.truncate(MAX_MATCHES);
        shown.extend(found.iter().map(|one| one.id));
        if !found.is_empty() {
            let choices = found
                .into_iter()
                .map(|subject| Match {
                    present: present.iter().any(|row| names(row, &subject)),
                    subject,
                })
                .collect();
            matched.found.push((term.clone(), choices));
        }
    }
    Ok(matched)
}

#[cfg(test)]
mod tests {
    use elzevir_domain::catalog::SubjectKind;

    use super::*;
    use crate::suggestions::AgentSuggestion;

    /// Every heading that has the words, in the order given.
    struct Library(Vec<(i64, &'static str)>);

    fn subject(id: i64, heading: &str) -> SubjectSuggestion {
        SubjectSuggestion {
            id: SubjectId(id),
            heading: heading.into(),
            kind: SubjectKind::Topic,
            thesaurus: None,
            subdivisions: Vec::new(),
            links: Vec::new(),
            works: 1,
        }
    }

    impl AuthoritySuggestions for Library {
        fn agents(&self, _: &str, _: usize) -> Result<Vec<AgentSuggestion>, CatalogReadError> {
            Err(CatalogReadError("only subjects are looked up".into()))
        }

        fn subjects(
            &self,
            text: &str,
            limit: usize,
        ) -> Result<Vec<SubjectSuggestion>, CatalogReadError> {
            let text = folded(text);
            let all = self.0.iter();
            Ok(all
                .filter(|(_, heading)| text.split(' ').all(|word| folded(heading).contains(word)))
                .take(limit)
                .map(|(id, heading)| subject(*id, heading))
                .collect())
        }
    }

    fn terms(names: &[&str]) -> Vec<String> {
        names.iter().map(|&name| name.to_owned()).collect()
    }

    #[test]
    fn the_same_name_comes_first_and_a_subject_is_shown_once() {
        let library = Library(vec![
            (1, "Marés -- Bahia"),
            (2, "Marés"),
            (3, "Marés vermelhas"),
        ]);
        let present = [NewSubject {
            heading: "Marés".into(),
            kind: SubjectKind::Topic,
            thesaurus: None,
            uncontrolled: false,
            subdivisions: Vec::new(),
            name_parts: Vec::new(),
            identifiers: Vec::new(),
            authority: None,
        }];
        let asked = terms(&["MARES", "marés", "Marés vermelhas", "Navios"]);
        let matched = match_terms(&asked, &present, &library).unwrap();
        // The third heading found nothing new, and what the library lacks is only text.
        assert_eq!(matched.unknown, ["Navios"]);
        assert_eq!(matched.found.len(), 1);
        let (term, found) = &matched.found[0];
        assert_eq!(term, "MARES");
        let ids: Vec<_> = found.iter().map(|m| (m.subject.id.0, m.present)).collect();
        assert_eq!(ids, [(2, true), (1, false), (3, false)]);
    }

    #[test]
    fn a_subdivision_is_dropped_only_when_the_whole_heading_finds_nothing() {
        let library = Library(vec![(1, "Navegação"), (2, "Pesca -- História")]);
        let asked = terms(&[
            "Navegação -- Portugal",
            "Pesca -- História",
            "A",
            "Sal - Uso",
        ]);
        let matched = match_terms(&asked, &[], &library).unwrap();
        let ids: Vec<_> = matched
            .found
            .iter()
            .map(|(_, found)| found[0].subject.id.0)
            .collect();
        assert_eq!(ids, [1, 2]);
        // One letter is too short to look up.
        assert_eq!(matched.unknown, ["A", "Sal - Uso"]);
    }

    #[test]
    fn five_subjects_of_a_heading_are_enough() {
        let library = Library((0..9).map(|id| (id, "Sal")).collect());
        let matched = match_terms(&terms(&["Sal"]), &[], &library).unwrap();
        assert_eq!(matched.found[0].1.len(), MAX_MATCHES);
    }
}
