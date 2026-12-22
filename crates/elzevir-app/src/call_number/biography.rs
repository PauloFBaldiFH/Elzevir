// SPDX-License-Identifier: GPL-3.0-or-later
//! Biographies under the person they are about (call-number.md, section 27). The library
//! chooses the rule per profile, and only what the record says makes a biography.

use elzevir_domain::catalog::SubjectKind;
use serde::{Deserialize, Serialize};

use super::criticism::{CriticismUsed, is_criticism};
use super::{Adjustment, Method, NewRecord, Profile};
use crate::catalog::{NewContribution, NewSubject};

/// What separates a subject's name from its subdivisions.
const SUBDIVISION: &str = " -- ";

/// Who a biography stands under.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BiographyRule {
    /// The main entry, as any other book.
    #[default]
    Writer,
    /// The person it is about, with the initial of the writer as the mark.
    Subject,
}

impl BiographyRule {
    /// Whether a saved profile may leave the rule out, as profiles from before it do.
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde's skip_serializing_if passes a reference"
    )]
    pub(super) fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// What the preview says about a biography.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BiographyUsed {
    /// It stands under this person, and the mark comes from the writer or, without one,
    /// from the title.
    Subject {
        /// The name of the person, without subdivisions.
        person: String,
        /// The heading of the writer the mark comes from.
        writer: Option<String>,
    },
    /// An autobiography stands under its writer without a mark, before the biographies.
    Own,
    /// The record has these people as subjects, so the main entry was used.
    Several(Vec<String>),
    /// The record has no person as subject, so the main entry was used.
    NoPerson,
}

/// How one book is filed.
pub(super) enum Life<'a> {
    /// As any other book, with nothing to say or with the reason.
    Usual(Option<BiographyUsed>),
    /// Under a person who is its subject.
    Of(&'a NewSubject, Option<&'a NewContribution>),
    /// Under its writer, who is also its subject.
    Own,
    /// Criticism, under the author it is about, with a `Z`.
    Critic(&'a NewSubject, Option<&'a NewContribution>),
    /// Criticism whose author is not clear, as any other book.
    Unclear(CriticismUsed),
}

/// The name of a subject, without its subdivisions.
pub(super) fn name(subject: &NewSubject) -> &str {
    subject
        .heading
        .split_once(SUBDIVISION)
        .map_or(subject.heading.as_str(), |(name, _)| name)
        .trim()
}

/// The people the Work is about, each once, in order. A term taken from no list may be
/// written in any order, so it is not a name to file by.
fn people(record: &NewRecord) -> Vec<&NewSubject> {
    let mut found: Vec<&NewSubject> = Vec::new();
    for subject in &record.subjects {
        if subject.kind == SubjectKind::Person
            && !subject.uncontrolled
            && found.iter().all(|other| name(other) != name(subject))
        {
            found.push(subject);
        }
    }
    found
}

fn is_biography(term: &str) -> bool {
    matches!(
        term.trim().to_lowercase().as_str(),
        "biography" | "biographies" | "biografia" | "biografias"
    )
}

fn is_autobiography(term: &str) -> bool {
    matches!(
        term.trim().to_lowercase().as_str(),
        "autobiography" | "autobiographies" | "autobiografia" | "autobiografias"
    )
}

/// The one contribution that is the main entry.
fn writer(record: &NewRecord) -> Option<&NewContribution> {
    let mut primary = record.contributions.iter().filter(|c| c.primary);
    primary.next().filter(|_| primary.next().is_none())
}

/// The people a book is about, when its form, or a subdivision of a person, `says` what
/// kind of book it is. A subdivision also tells the person among others.
fn told(record: &NewRecord, says: fn(&str) -> bool) -> Option<Vec<&NewSubject>> {
    // `Einstein, Albert -- Biografia` says both the form and the person.
    let named: Vec<&str> = record
        .subjects
        .iter()
        .filter(|subject| {
            let mut divisions = subject.heading.split(SUBDIVISION).skip(1);
            subject.kind == SubjectKind::Person && divisions.any(says)
        })
        .map(name)
        .collect();
    let mut people = people(record);
    if named.is_empty() {
        return is_form(record, says).then_some(people);
    }
    people.retain(|subject| named.contains(&name(subject)));
    Some(people)
}

/// Whether a form of the Work, from the official list or the library's own, `says` so.
fn is_form(record: &NewRecord, says: fn(&str) -> bool) -> bool {
    let genres = crate::description::genres(&record.work_description);
    let mut own = record.subjects.iter();
    genres.iter().any(|term| says(term))
        || own.any(|subject| subject.kind == SubjectKind::GenreForm && says(&subject.heading))
}

fn names(people: &[&NewSubject]) -> Vec<String> {
    let names = people.iter().map(|subject| name(subject).to_owned());
    names.collect()
}

impl Profile {
    /// How `record` is filed: by the choice made for this preview, else by the profile. A
    /// biography that is also criticism follows the rule of biographies.
    pub(super) fn life<'a>(&self, record: &'a NewRecord, adjustment: &Adjustment) -> Life<'a> {
        let chosen = adjustment.source.strip_prefix("subject:");
        if chosen.is_none() && (self.method == Method::Title || !adjustment.source.is_empty()) {
            return Life::Usual(None);
        }
        let life = !self.biography.is_default();
        let own = life && is_form(record, is_autobiography);
        let biography = life.then(|| told(record, is_biography)).flatten();
        let criticism = if self.criticism.is_default() || own || biography.is_some() {
            None
        } else {
            told(record, is_criticism)
        };
        if let Some(chosen) = chosen {
            let mut people = people(record).into_iter();
            return match people.find(|subject| name(subject) == chosen) {
                Some(of) if criticism.is_some() => Life::Critic(of, writer(record)),
                Some(of) => Life::Of(of, writer(record)),
                None => Life::Usual(None),
            };
        }
        if own {
            // Without a main entry the title files, as in any other book.
            return writer(record).map_or(Life::Usual(None), |_| Life::Own);
        }
        match (biography.as_deref(), criticism.as_deref()) {
            (Some([one]), _) => Life::Of(one, writer(record)),
            (Some([]), _) => Life::Usual(Some(BiographyUsed::NoPerson)),
            (Some(several), _) => Life::Usual(Some(BiographyUsed::Several(names(several)))),
            (None, Some([one])) => Life::Critic(one, writer(record)),
            (None, Some([])) => Life::Unclear(CriticismUsed::NoPerson),
            (None, Some(several)) => Life::Unclear(CriticismUsed::Several(names(several))),
            (None, None) => Life::Usual(None),
        }
    }
}

impl<'a> Life<'a> {
    /// The heading the mark comes from, when it is not the title.
    pub(super) fn marked(&self) -> Option<&'a str> {
        match self {
            Self::Of(_, Some(writer)) | Self::Critic(_, Some(writer)) => Some(&writer.heading),
            _ => None,
        }
    }

    /// Whether the book has no letters of the title or of the writer unless a person asks.
    pub(super) fn unmarked(&self) -> bool {
        matches!(self, Self::Own | Self::Critic(..))
    }

    /// What the preview says, when the letters of the mark come from `writer`.
    pub(super) fn said(
        self,
        writer: Option<String>,
    ) -> (Option<BiographyUsed>, Option<CriticismUsed>) {
        match self {
            Self::Usual(used) => (used, None),
            Self::Own => (Some(BiographyUsed::Own), None),
            Self::Of(subject, _) => {
                let person = name(subject).to_owned();
                (Some(BiographyUsed::Subject { person, writer }), None)
            }
            Self::Critic(subject, _) => {
                let person = name(subject).to_owned();
                let critic = writer;
                (None, Some(CriticismUsed::Author { person, critic }))
            }
            Self::Unclear(used) => (None, Some(used)),
        }
    }
}

/// The people a preview can file `record` under, by name.
#[must_use]
pub fn subject_people(record: &NewRecord) -> Vec<String> {
    let people = people(record).into_iter();
    people.map(|subject| name(subject).to_owned()).collect()
}

#[cfg(test)]
pub(super) mod tests {
    use elzevir_domain::catalog::AgentKind;
    use elzevir_domain::statement::{Statement, Value};

    use super::super::tests::{agent, record};
    use super::super::{EntryIssue, EntrySource, Issue, Mark, Personal, Reasons};
    use super::*;

    pub(in super::super) fn subject(kind: SubjectKind, heading: &str) -> NewSubject {
        NewSubject {
            kind,
            heading: heading.into(),
            thesaurus: None,
            uncontrolled: false,
            subdivisions: Vec::new(),
            name_parts: Vec::new(),
            identifiers: Vec::new(),
            authority: None,
        }
    }

    /// A book by `Brown, Harvey`, with these people as subjects and this form.
    fn book(people: &[&str], form: &str) -> NewRecord {
        let mut book = record(vec![agent(AgentKind::Person, "Brown, Harvey", true)], None);
        book.instance.title = "O pensamento vivo".into();
        book.languages = vec!["por".into()];
        let people = people.iter().map(|name| subject(SubjectKind::Person, name));
        book.subjects = people.collect();
        if !form.is_empty() {
            book.subjects.push(subject(SubjectKind::GenreForm, form));
        }
        book
    }

    fn profile() -> Profile {
        Profile {
            method: Method::Letters,
            biography: BiographyRule::Subject,
            layout: "{notation}".into(),
            ..Profile::default()
        }
    }

    fn run(p: &Profile, book: &NewRecord, adjustment: &Adjustment) -> (String, Reasons) {
        let base = p.adjusted(book, None, "", adjustment).unwrap();
        (base.compose("", "", "").unwrap(), base.reasons.unwrap())
    }

    const EINSTEIN: &str = "Einstein, Albert, 1879-1955";

    #[test]
    fn a_biography_stands_under_its_subject_with_the_initial_of_the_writer() {
        let none = Adjustment::default();
        let mut one = book(&[EINSTEIN], "Biografia");
        let (number, reasons) = run(&profile(), &one, &none);
        assert_eq!(number, "EINb");
        assert_eq!(reasons.source, EntrySource::Subject);
        assert_eq!((reasons.title, reasons.article), (None, None));
        let used = BiographyUsed::Subject {
            person: EINSTEIN.into(),
            writer: Some("Brown, Harvey".into()),
        };
        assert_eq!(reasons.biography, Some(used));
        // The rule of names applies to the person as to an author.
        let surname = Profile {
            personal: Personal::Surname,
            ..profile()
        };
        let base = surname.adjusted(&one, None, "", &none).unwrap();
        assert_eq!(base.filing, "Einstein");
        // Without a writer as main entry the title gives the mark, without its article.
        one.contributions.clear();
        let (number, reasons) = run(&profile(), &one, &none);
        assert_eq!(number, "EINp");
        assert!(reasons.article.is_some());
        // Without the rule it is any other book.
        let usual = Profile {
            biography: BiographyRule::Writer,
            ..profile()
        };
        let (number, reasons) = run(&usual, &book(&[EINSTEIN], "Biografia"), &none);
        assert_eq!((number.as_str(), reasons.biography), ("BROp", None));
    }

    #[test]
    fn the_record_says_it_by_the_form_the_official_term_or_the_subdivision() {
        let none = Adjustment::default();
        let number = |book: &NewRecord| run(&profile(), book, &none).0;
        for form in ["Biography", "biografias", "Biographies"] {
            assert_eq!(number(&book(&[EINSTEIN], form)), "EINb", "{form}");
        }
        // A person as subject is not enough: the book may be about a work or a theory.
        for form in ["", "Romance", "Biographical fiction"] {
            assert_eq!(number(&book(&[EINSTEIN], form)), "BROp", "{form}");
        }
        let mut official = book(&[EINSTEIN], "");
        official.work_description.statements.push(Statement {
            property: "genreForm".into(),
            value: Value::Iri("http://id.loc.gov/authorities/genreForms/gf2014026049".into()),
        });
        assert_eq!(number(&official), "EINb");
        // The subdivision names the person among others, who may be there twice.
        let several = [
            "Bohr, Niels",
            "Einstein, Albert -- Biografia",
            "Einstein, Albert -- Amigos e companheiros",
        ];
        assert_eq!(number(&book(&several, "")), "EINb");
        assert_eq!(number(&book(&several, "Biografia")), "EINb");
    }

    #[test]
    fn an_unclear_person_keeps_the_main_entry_until_somebody_chooses() {
        let none = Adjustment::default();
        let two = book(&["Bohr, Niels", EINSTEIN], "Biografia");
        let (number, reasons) = run(&profile(), &two, &none);
        assert_eq!(
            (number.as_str(), reasons.source),
            ("BROp", EntrySource::Main)
        );
        let names = vec!["Bohr, Niels".to_owned(), EINSTEIN.to_owned()];
        assert_eq!(
            reasons.biography,
            Some(BiographyUsed::Several(names.clone()))
        );
        assert_eq!(subject_people(&two), names);
        let mut nobody = book(&[], "Biografia");
        nobody.subjects.push(subject(SubjectKind::Topic, "Física"));
        let mut loose = subject(SubjectKind::Person, "Albert Einstein");
        loose.uncontrolled = true;
        nobody.subjects.push(loose);
        let (number, reasons) = run(&profile(), &nobody, &none);
        assert_eq!(number, "BROp");
        assert_eq!(reasons.biography, Some(BiographyUsed::NoPerson));
        // A choice for one preview wins, whatever the profile or the form says.
        let choose = |source: &str| Adjustment {
            source: source.into(),
            ..Adjustment::default()
        };
        let person = choose(&format!("subject:{EINSTEIN}"));
        assert_eq!(run(&profile(), &two, &person).0, "EINb");
        assert_eq!(
            run(
                &Profile {
                    biography: BiographyRule::Writer,
                    ..profile()
                },
                &two,
                &person
            )
            .0,
            "EINb"
        );
        let one = book(&[EINSTEIN], "Biografia");
        assert_eq!(
            run(&profile(), &one, &choose("agent:Brown, Harvey")).0,
            "BROp"
        );
        assert_eq!(run(&profile(), &one, &choose("title")).0, "PEN");
        let gone = profile()
            .adjusted(&one, None, "", &choose("subject:Bohr, Niels"))
            .err();
        assert_eq!(gone, Some(Issue::Entry(EntryIssue::Gone)));
    }

    #[test]
    fn an_autobiography_comes_before_the_biographies() {
        let mut own = book(&[EINSTEIN], "Autobiografia");
        own.contributions = vec![agent(AgentKind::Person, EINSTEIN, true)];
        let (number, reasons) = run(&profile(), &own, &Adjustment::default());
        assert_eq!(
            (number.as_str(), reasons.source),
            ("EIN", EntrySource::Main)
        );
        assert_eq!(reasons.biography, Some(BiographyUsed::Own));
        // A mark asked for one preview is the title's.
        let marked = Adjustment {
            mark: Some(Mark::One),
            ..Adjustment::default()
        };
        assert_eq!(run(&profile(), &own, &marked).0, "EINp");
    }

    #[test]
    fn a_profile_without_the_rule_is_saved_as_before() {
        let saved = serde_json::to_string(&Profile::default()).unwrap();
        assert!(!saved.contains("biography"));
        let saved = serde_json::to_string(&profile()).unwrap();
        assert_eq!(serde_json::from_str::<Profile>(&saved).unwrap(), profile());
    }
}
