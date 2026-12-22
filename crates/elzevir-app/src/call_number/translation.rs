// SPDX-License-Identifier: GPL-3.0-or-later
//! The language letters that keep a translation next to its original on the shelf
//! (call-number.md, section 25). Cutter's tenth instruction: "the initial of the language,
//! a capital letter added to the author-mark".

use std::collections::BTreeMap;

use elzevir_domain::call_number::name_key;
use elzevir_domain::catalog::WorkRelationKind;
use serde::{Deserialize, Serialize};

use super::{Adjustment, NewRecord, Profile};
use crate::catalog::HubLink;
use crate::description::original_languages;

/// The longest list of letters a profile keeps, in characters.
const MAX_LIST: usize = 1024;
/// The most letters one language has.
const MAX_LETTERS: usize = 4;

/// Whether a translation gets the letters of its language, and what stands before them.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LanguageMark {
    /// No letters: a translation is numbered as any other book.
    #[default]
    None,
    /// Against the title mark, `G599fE`, as in Cutter's own examples.
    Joined,
    /// After a point, `S544s.P`, as most Brazilian libraries write it.
    Point,
    /// After a colon, `Al25c:E`.
    Colon,
}

impl LanguageMark {
    /// Whether a saved profile may leave the rule out, as profiles from before it do.
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde's skip_serializing_if passes a reference"
    )]
    pub(super) fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// The letters as this rule writes them after the author portion. Letters typed for one
    /// preview of a profile without the rule follow a point, the most widespread form.
    fn written(self, letters: &str) -> String {
        let sign = match self {
            Self::Joined => "",
            Self::Colon => ":",
            Self::None | Self::Point => ".",
        };
        format!("{sign}{letters}")
    }
}

/// Whether the initial of the translator follows the language, as Cutter's eleventh
/// instruction does to tell apart several translations into one language.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TranslatorMark {
    /// Only as a way out of a shared number.
    #[default]
    Never,
    /// In every translation with a recorded translator.
    Always,
}

impl TranslatorMark {
    /// Whether a saved profile may leave the rule out, as profiles from before it do.
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde's skip_serializing_if passes a reference"
    )]
    pub(super) fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// What the preview says about the translator.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TranslatorUsed {
    /// The letters of this translator, the first one recorded.
    Marked {
        /// The heading.
        heading: String,
        /// The letters.
        letters: String,
    },
    /// The profile asks for the initial, and the record has no translator with a name in
    /// letters from A to Z.
    Missing,
}

/// A choice about the language letters made for one preview.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LanguageChoice {
    /// No letters.
    LeftOut,
    /// These letters.
    Typed(String),
}

/// What the preview says about the language letters.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LanguageUsed {
    /// The letters of this language, because the record says the book is a translation.
    Marked {
        /// The code of the language, as the record has it.
        code: String,
        /// The letters.
        letters: String,
    },
    /// The letters typed for this preview.
    Typed(String),
    /// None, by a choice made for this preview.
    LeftOut,
    /// None: the book has a uniform title that differs from its own, and the record does not
    /// say whether that makes it a translation.
    Unsaid,
}

/// Why the language letters of a translation cannot be given. A person decides.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum TranslationIssue {
    /// The record says the book is a translation and has no language.
    #[error("the translation has no language")]
    NoLanguage,
    /// The book is in more than one language besides the original.
    #[error("the translation has several languages")]
    Several(Vec<String>),
    /// The profile's list has no letters for this language.
    #[error("no letters for the language {0:?}")]
    NoLetters(String),
    /// The typed letters are empty, too many or not letters.
    #[error("the typed language letters are not usable")]
    Typed,
}

/// One form for the languages that have two codes, `fra` and `fre`.
fn canonical(code: &str) -> &str {
    match code {
        "sqi" => "alb",
        "hye" => "arm",
        "eus" => "baq",
        "mya" => "bur",
        "zho" => "chi",
        "ces" => "cze",
        "nld" => "dut",
        "fra" => "fre",
        "kat" => "geo",
        "deu" => "ger",
        "ell" => "gre",
        "isl" => "ice",
        "mkd" => "mac",
        "mri" => "mao",
        "msa" => "may",
        "fas" => "per",
        "ron" => "rum",
        "slk" => "slo",
        "bod" => "tib",
        "cym" => "wel",
        other => other,
    }
}

/// `letters`, when they can stand in a call number.
fn usable(letters: &str) -> Option<&str> {
    let letters = letters.trim();
    (!letters.is_empty()
        && letters.len() <= MAX_LETTERS
        && letters.bytes().all(|b| b.is_ascii_alphabetic()))
    .then_some(letters)
}

/// Reads a list such as `por P; eng I`, or `None` when it has a malformed or repeated
/// language.
fn letters_by_language(list: &str) -> Option<BTreeMap<&str, &str>> {
    if list.chars().count() > MAX_LIST {
        return None;
    }
    let mut found = BTreeMap::new();
    for entry in list.split(';').map(str::trim).filter(|e| !e.is_empty()) {
        let (code, letters) = entry.split_once(char::is_whitespace)?;
        if code.len() != 3 || !code.bytes().all(|b| b.is_ascii_lowercase()) {
            return None;
        }
        if found.insert(canonical(code), usable(letters)?).is_some() {
            return None;
        }
    }
    Some(found)
}

/// The first `count` letters of the first translator of `record`, with the heading.
fn translator(record: &NewRecord, count: usize) -> Option<(&str, String)> {
    const TERMS: [&str; 7] = [
        "trad",
        "translator",
        "tradutor",
        "tradutora",
        "tradutor(a)",
        "traductor",
        "traductora",
    ];
    let is_translator = |c: &&crate::catalog::NewContribution| {
        [&c.role, &c.role_term].into_iter().flatten().any(|role| {
            let role = role.trim().trim_end_matches('.').to_lowercase();
            role == "trl" || TERMS.contains(&role.as_str())
        })
    };
    let heading = record
        .contributions
        .iter()
        .find(is_translator)?
        .heading
        .as_str();
    let letters: String = name_key(heading)
        .chars()
        .filter(char::is_ascii_alphabetic)
        .take(count)
        .collect();
    (!letters.is_empty()).then_some((heading, letters))
}

/// The title proper: the subtitle follows ` : ` and the statement ` / `.
fn proper(title: &str) -> &str {
    title.split([':', '/']).next().unwrap_or_default()
}

/// Whether the record says that the Work is a translation. A title in another language
/// proves nothing, so only the language of the original or the relation counts.
fn is_translation(record: &NewRecord, originals: &[String]) -> bool {
    let differs = |code: &String| {
        originals
            .iter()
            .all(|original| canonical(original) != canonical(code))
    };
    let related = record
        .relations
        .iter()
        .any(|relation| relation.kind == WorkRelationKind::TranslationOf);
    related
        || (!originals.is_empty()
            && (record.languages.is_empty() || record.languages.iter().any(differs)))
}

impl Profile {
    /// Whether the rule and its list can be used together.
    #[must_use]
    pub fn valid_languages(&self) -> bool {
        letters_by_language(&self.language_letters)
            .is_some_and(|list| self.translation.is_default() || !list.is_empty())
    }

    /// The letters after the language ones and what to say about them, both empty when the
    /// number has no language or nothing asks for the translator.
    pub(super) fn translator_mark(
        &self,
        record: &NewRecord,
        adjustment: &Adjustment,
        language: Option<&LanguageUsed>,
    ) -> (String, Option<TranslatorUsed>) {
        let marked = matches!(
            language,
            Some(LanguageUsed::Marked { .. } | LanguageUsed::Typed(_))
        );
        let always = usize::from(!self.translator.is_default());
        let count = adjustment.translator.unwrap_or(always);
        if !marked || count == 0 {
            return (String::new(), None);
        }
        match translator(record, count) {
            Some((heading, letters)) => {
                let heading = heading.to_owned();
                let used = TranslatorUsed::Marked {
                    heading,
                    letters: letters.clone(),
                };
                (letters, Some(used))
            }
            None => (String::new(), Some(TranslatorUsed::Missing)),
        }
    }

    /// What stands after the author portion of `record`, empty for none, and what to say
    /// about it.
    pub(super) fn language_mark(
        &self,
        record: &NewRecord,
        adjustment: &Adjustment,
    ) -> Result<(String, Option<LanguageUsed>), TranslationIssue> {
        match &adjustment.language {
            None => {}
            Some(LanguageChoice::LeftOut) => {
                return Ok((String::new(), Some(LanguageUsed::LeftOut)));
            }
            Some(LanguageChoice::Typed(typed)) => {
                let letters = usable(typed).ok_or(TranslationIssue::Typed)?;
                return Ok((
                    self.translation.written(letters),
                    Some(LanguageUsed::Typed(letters.to_owned())),
                ));
            }
        }
        if self.translation.is_default() {
            return Ok((String::new(), None));
        }
        let originals = original_languages(&record.work_description);
        if !is_translation(record, &originals) {
            let unsaid = originals.is_empty()
                && matches!(&record.hub, Some(HubLink::Titled(title))
                    if name_key(proper(title)) != name_key(proper(&record.work_title)));
            return Ok((String::new(), unsaid.then_some(LanguageUsed::Unsaid)));
        }
        let mut languages: Vec<&String> = Vec::new();
        for code in &record.languages {
            if originals.iter().all(|o| canonical(o) != canonical(code))
                && !languages.contains(&code)
            {
                languages.push(code);
            }
        }
        let code = match languages.as_slice() {
            [] => return Err(TranslationIssue::NoLanguage),
            [code] => *code,
            several => {
                let several = several.iter().map(|code| (*code).clone()).collect();
                return Err(TranslationIssue::Several(several));
            }
        };
        let letters = letters_by_language(&self.language_letters)
            .and_then(|list| list.get(canonical(code)).copied())
            .ok_or_else(|| TranslationIssue::NoLetters(code.clone()))?;
        Ok((
            self.translation.written(letters),
            Some(LanguageUsed::Marked {
                code: code.clone(),
                letters: letters.to_owned(),
            }),
        ))
    }
}

#[cfg(test)]
mod tests {
    use elzevir_domain::catalog::{AgentKind, WorkId};
    use elzevir_domain::statement::{Resource, Statement, Value};

    use super::super::tests::{agent, record};
    use super::super::{Issue, Mark, Method, TitleRule};
    use super::*;
    use crate::catalog::NewWorkRelation;

    /// A Work in `languages`, translated from `originals`.
    fn book(languages: &[&str], originals: &[&str]) -> NewRecord {
        let main = agent(AgentKind::Person, "Sheldon, Sidney", true);
        let mut book = record(vec![main], None);
        book.work_title = "As areias do tempo".into();
        book.instance.title = "As areias do tempo".into();
        book.languages = languages.iter().map(|&code| code.into()).collect();
        let literal = |property: &str, text: &str| Statement {
            property: property.into(),
            value: Value::Literal {
                text: text.into(),
                language: None,
            },
        };
        book.work_description.statements = originals
            .iter()
            .map(|code| Statement {
                property: "language".into(),
                value: Value::Resource(Resource {
                    class: "Language".into(),
                    label: None,
                    statements: vec![literal("code", code), literal("part", "original")],
                }),
            })
            .collect();
        book
    }

    fn profile(translation: LanguageMark) -> Profile {
        Profile {
            method: Method::Letters,
            title: TitleRule::Preferred,
            translation,
            language_letters: "por P; eng I; fre F".into(),
            layout: "{notation}".into(),
            ..Profile::default()
        }
    }

    type Shown = Result<(String, Option<LanguageUsed>), Issue>;

    fn run(p: &Profile, book: &NewRecord, language: Option<LanguageChoice>) -> Shown {
        let adjustment = Adjustment {
            language,
            ..Adjustment::default()
        };
        let base = p.adjusted(book, None, "", &adjustment)?;
        let used = base.reasons.as_ref().and_then(|r| r.language.clone());
        Ok((base.compose("", "", "")?, used))
    }

    fn marked(code: &str, letters: &str) -> LanguageUsed {
        LanguageUsed::Marked {
            code: code.into(),
            letters: letters.into(),
        }
    }

    #[test]
    fn a_translation_stands_beside_its_original_with_the_letters_of_its_language() {
        let mut translation = book(&["por"], &["eng"]);
        translation.hub = Some(HubLink::Titled("Sands of time".into()));
        for (rule, number) in [
            (LanguageMark::Joined, "SHEsP"),
            (LanguageMark::Point, "SHEs.P"),
            (LanguageMark::Colon, "SHEs:P"),
        ] {
            assert_eq!(
                run(&profile(rule), &translation, None).unwrap(),
                (number.into(), Some(marked("por", "P")))
            );
        }
        // Without the rule nothing changes, and nothing is said.
        let none = profile(LanguageMark::None);
        assert_eq!(
            run(&none, &translation, None).unwrap(),
            ("SHEs".into(), None)
        );
        // A profile without a title mark has the letters after the author number.
        let unmarked = Profile {
            mark: Mark::None,
            ..profile(LanguageMark::Point)
        };
        assert_eq!(run(&unmarked, &translation, None).unwrap().0, "SHE.P");
    }

    #[test]
    fn only_what_the_record_says_makes_a_translation() {
        let p = profile(LanguageMark::Point);
        let number = |book: &NewRecord| run(&p, book, None).unwrap();
        // The original itself, and a book whose record says nothing.
        assert_eq!(number(&book(&["eng"], &["eng"])).1, None);
        assert_eq!(number(&book(&["por"], &[])), ("SHEa".into(), None));
        // The two codes of one language are one language.
        assert_eq!(number(&book(&["fra"], &["fre"])).1, None);
        assert_eq!(
            number(&book(&["fra"], &["eng"])).1,
            Some(marked("fra", "F"))
        );
        // A bilingual edition has the letters of the language that is not the original's.
        let both = number(&book(&["eng", "por"], &["eng"]));
        assert_eq!(both.1, Some(marked("por", "P")));
        // The relation says it too, without the language of the original.
        let mut related = book(&["por"], &[]);
        related.relations.push(NewWorkRelation {
            kind: WorkRelationKind::TranslationOf,
            work: WorkId(7),
        });
        assert_eq!(number(&related).1, Some(marked("por", "P")));
        // A uniform title is a hint, never a proof.
        let mut hinted = book(&["por"], &[]);
        hinted.hub = Some(HubLink::Titled("Sands of time".into()));
        assert_eq!(number(&hinted), ("SHEs".into(), Some(LanguageUsed::Unsaid)));
        hinted.hub = Some(HubLink::Titled("As areias do tempo".into()));
        hinted.work_title = "As areias do tempo : romance".into();
        assert_eq!(number(&hinted).1, None);
    }

    #[test]
    fn a_translation_without_one_known_language_waits_for_a_person() {
        let p = profile(LanguageMark::Point);
        let two = || vec!["por".to_owned(), "fre".to_owned()];
        for (languages, issue) in [
            (vec![], TranslationIssue::NoLanguage),
            (vec!["por", "fre"], TranslationIssue::Several(two())),
            (vec!["dan"], TranslationIssue::NoLetters("dan".into())),
        ] {
            let book = book(&languages, &["eng"]);
            assert_eq!(run(&p, &book, None), Err(issue.into()), "{languages:?}");
            let typed = LanguageChoice::Typed("Di".into());
            assert_eq!(
                run(&p, &book, Some(typed)).unwrap(),
                ("SHEa.Di".into(), Some(LanguageUsed::Typed("Di".into())))
            );
            assert_eq!(
                run(&p, &book, Some(LanguageChoice::LeftOut)).unwrap(),
                ("SHEa".into(), Some(LanguageUsed::LeftOut))
            );
        }
        for bad in ["", " ", "P1", "É", "Portu", "P;"] {
            let typed = Some(LanguageChoice::Typed(bad.into()));
            let refused = run(&p, &book(&["por"], &["eng"]), typed);
            assert_eq!(refused, Err(TranslationIssue::Typed.into()), "{bad}");
        }
        // Letters typed for a profile without the rule follow a point.
        let typed = Some(LanguageChoice::Typed("P".into()));
        let none = profile(LanguageMark::None);
        let shown = run(&none, &book(&["por"], &[]), typed).unwrap();
        assert_eq!(shown.0, "SHEa.P");
    }

    #[test]
    fn the_translator_follows_the_language_when_the_profile_asks() {
        let p = Profile {
            translator: TranslatorMark::Always,
            ..profile(LanguageMark::Point)
        };
        let by = |p: &Profile, book: &NewRecord, count| {
            let adjustment = Adjustment {
                translator: count,
                ..Adjustment::default()
            };
            let base = p.adjusted(book, None, "", &adjustment).unwrap();
            let used = base.reasons.as_ref().and_then(|r| r.translator.clone());
            (base.compose("", "", "").unwrap(), used)
        };
        let marked = |heading: &str, letters: &str| {
            Some(TranslatorUsed::Marked {
                heading: heading.into(),
                letters: letters.into(),
            })
        };
        let mut book = book(&["por"], &["eng"]);
        assert_eq!(
            by(&p, &book, None),
            ("SHEa.P".into(), Some(TranslatorUsed::Missing))
        );
        let lemos = "Lemos, A. B. Pinheiro de";
        for role in ["trl", "tradutor", "Tradutora", "translator", "trad."] {
            let mut translator = agent(AgentKind::Person, lemos, false);
            translator.role = Some(role.into());
            book.contributions.truncate(1);
            book.contributions.push(translator);
            assert_eq!(
                by(&p, &book, None),
                ("SHEa.Pl".into(), marked(lemos, "l")),
                "{role}"
            );
        }
        // The first translator recorded counts, and another role never does.
        let mut second = agent(AgentKind::Person, "Abreu, Rui", false);
        second.role = Some("trl".into());
        book.contributions.push(second);
        assert_eq!(by(&p, &book, None).1, marked(lemos, "l"));
        for contribution in &mut book.contributions {
            contribution.role = Some("edt".into());
        }
        assert_eq!(by(&p, &book, None).1, Some(TranslatorUsed::Missing));
        book.contributions[1].role_term = Some("Tradutor".into());
        assert_eq!(
            by(&p, &book, Some(3)),
            ("SHEa.Plem".into(), marked(lemos, "lem"))
        );
        // Without the rule only a way out of a shared number asks for it.
        let never = profile(LanguageMark::Point);
        assert_eq!(by(&never, &book, None), ("SHEa.P".into(), None));
        assert_eq!(by(&never, &book, Some(1)).0, "SHEa.Pl");
        // A number without a language has no translator either.
        book.work_description.statements.clear();
        assert_eq!(by(&p, &book, Some(1)), ("SHEa".into(), None));
    }

    #[test]
    fn a_list_with_a_mistake_is_not_saved() {
        let mut p = profile(LanguageMark::Point);
        for (list, valid) in [
            ("por P", true),
            (" por P ; eng In ; ", true),
            ("", false),
            ("por", false),
            ("pt P", false),
            ("Por P", false),
            ("por P2", false),
            ("por P eng I", false),
            ("por Portu", false),
            ("por P; por Q", false),
            ("fre F; fra R", false),
        ] {
            p.language_letters = list.into();
            assert_eq!(p.valid(), valid, "{list}");
        }
        p.language_letters = "por P;".repeat(300);
        assert!(!p.valid());
        // Without the rule an empty list is what every older profile has.
        assert!(Profile::default().valid());
        let saved = serde_json::to_string(&Profile::default()).unwrap();
        assert!(!saved.contains("language") && !saved.contains("translation"));
        let p = profile(LanguageMark::Colon);
        let saved = serde_json::to_string(&p).unwrap();
        assert_eq!(serde_json::from_str::<Profile>(&saved).unwrap(), p);
    }
}
