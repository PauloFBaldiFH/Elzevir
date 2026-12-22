// SPDX-License-Identifier: GPL-3.0-or-later
//! Criticism under the author it is about (call-number.md, section 28): the author's own
//! number with a capital `Z`, which stands after all the author's books.

use serde::{Deserialize, Serialize};

/// Who criticism of an author's work stands under.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CriticismRule {
    /// The main entry, as any other book.
    #[default]
    Critic,
    /// The author it is about, with a `Z` in place of the mark.
    Author,
}

impl CriticismRule {
    /// Whether a saved profile may leave the rule out, as profiles from before it do.
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde's skip_serializing_if passes a reference"
    )]
    pub(super) fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// What the preview says about a book of criticism.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CriticismUsed {
    /// It stands under this author, with a `Z`.
    Author {
        /// The name of the author, without subdivisions.
        person: String,
        /// The heading of the critic the letters after the `Z` come from, if there are any.
        critic: Option<String>,
    },
    /// The record has these people as subjects, so the main entry was used.
    Several(Vec<String>),
    /// The record has no person as subject, so the main entry was used.
    NoPerson,
}

/// Whether a form, or a subdivision of a person, says the book is criticism.
pub(super) fn is_criticism(term: &str) -> bool {
    matches!(
        term.trim().to_lowercase().as_str(),
        "criticism and interpretation"
            | "crítica e interpretação"
            | "critica e interpretacao"
            | "literary criticism"
            | "crítica literária"
            | "critica literaria"
    )
}

#[cfg(test)]
mod tests {
    use elzevir_domain::catalog::{AgentKind, SubjectKind};

    use super::super::tests::{agent, record};
    use super::super::{
        Adjustment, BiographyRule, EntrySource, Mark, Method, Profile, Reasons, biography,
    };
    use super::*;
    use crate::catalog::NewRecord;

    fn book(subjects: &[(SubjectKind, &str)]) -> NewRecord {
        let mut book = record(vec![agent(AgentKind::Person, "Sousa, Rui", true)], None);
        book.instance.title = "Tensões do tempo".into();
        book.languages = vec!["por".into()];
        let subjects = subjects.iter();
        book.subjects = subjects
            .map(|(kind, heading)| biography::tests::subject(*kind, heading))
            .collect();
        book
    }

    fn profile() -> Profile {
        Profile {
            method: Method::Letters,
            criticism: CriticismRule::Author,
            layout: "{notation}".into(),
            ..Profile::default()
        }
    }

    fn run(p: &Profile, book: &NewRecord, adjustment: &Adjustment) -> (String, Reasons) {
        let base = p.adjusted(book, None, "", adjustment).unwrap();
        (base.compose("", "", "").unwrap(), base.reasons.unwrap())
    }

    const STUDY: &str = "Amado, Jorge -- Crítica e interpretação";

    #[test]
    fn criticism_stands_after_the_books_of_its_author() {
        use SubjectKind::{GenreForm, Person, Topic};
        let none = Adjustment::default();
        let study = book(&[(Person, STUDY), (Topic, "Cacau")]);
        let (number, reasons) = run(&profile(), &study, &none);
        assert_eq!(
            (number.as_str(), reasons.source),
            ("AMAZ", EntrySource::Subject)
        );
        assert_eq!((reasons.title, reasons.biography), (None, None));
        let used = |critic: Option<&str>| {
            Some(CriticismUsed::Author {
                person: "Amado, Jorge".into(),
                critic: critic.map(str::to_owned),
            })
        };
        assert_eq!(reasons.criticism, used(None));
        // Letters asked for one preview are the critic's.
        let marked = Adjustment {
            mark: Some(Mark::One),
            ..Adjustment::default()
        };
        let (number, reasons) = run(&profile(), &study, &marked);
        assert_eq!(number, "AMAZs");
        assert_eq!(reasons.criticism, used(Some("Sousa, Rui")));
        // The form says it too, with a person as subject.
        let by_form = book(&[(Person, "Amado, Jorge"), (GenreForm, "Literary criticism")]);
        assert_eq!(run(&profile(), &by_form, &none).0, "AMAZ");
        // A person as subject alone, or a profile without the rule, changes nothing.
        let alone = book(&[(Person, "Amado, Jorge")]);
        assert_eq!(run(&profile(), &alone, &none).0, "SOUt");
        let usual = Profile {
            criticism: CriticismRule::Critic,
            ..profile()
        };
        assert_eq!(run(&usual, &study, &none).0, "SOUt");
    }

    #[test]
    fn an_unclear_author_keeps_the_main_entry_until_somebody_chooses() {
        use SubjectKind::{GenreForm, Person};
        let none = Adjustment::default();
        let form = (GenreForm, "Crítica literária");
        let two = book(&[(Person, "Amado, Jorge"), (Person, "Lins, Osman"), form]);
        let (number, reasons) = run(&profile(), &two, &none);
        assert_eq!(number, "SOUt");
        let names = vec!["Amado, Jorge".to_owned(), "Lins, Osman".to_owned()];
        assert_eq!(reasons.criticism, Some(CriticismUsed::Several(names)));
        let (number, reasons) = run(&profile(), &book(&[form]), &none);
        assert_eq!(number, "SOUt");
        assert_eq!(reasons.criticism, Some(CriticismUsed::NoPerson));
        let chosen = Adjustment {
            source: "subject:Lins, Osman".into(),
            ..Adjustment::default()
        };
        assert_eq!(run(&profile(), &two, &chosen).0, "LINZ");
        let critic = Adjustment {
            source: "agent:Sousa, Rui".into(),
            ..Adjustment::default()
        };
        assert_eq!(run(&profile(), &two, &critic).0, "SOUt");
    }

    #[test]
    fn a_biography_that_is_also_criticism_follows_the_rule_of_biographies() {
        use SubjectKind::Person;
        let none = Adjustment::default();
        let both = book(&[(Person, "Amado, Jorge -- Biografia"), (Person, STUDY)]);
        let rules = Profile {
            biography: BiographyRule::Subject,
            ..profile()
        };
        let (number, reasons) = run(&rules, &both, &none);
        assert_eq!((number.as_str(), reasons.criticism), ("AMAs", None));
        // With no rule for biographies, the one for criticism still counts.
        assert_eq!(run(&profile(), &both, &none).0, "AMAZ");
    }

    #[test]
    fn a_profile_without_the_rule_is_saved_as_before() {
        let saved = serde_json::to_string(&Profile::default()).unwrap();
        assert!(!saved.contains("criticism"));
        let saved = serde_json::to_string(&profile()).unwrap();
        assert_eq!(serde_json::from_str::<Profile>(&saved).unwrap(), profile());
    }
}
