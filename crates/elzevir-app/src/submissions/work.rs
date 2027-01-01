// SPDX-License-Identifier: GPL-3.0-or-later
//! What an author writes about a work
//! (docs/specs/repository/academic-output.md, item 16).

use jiff::Span;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::SendRules;
use crate::repository::{EmbargoReason, EmbargoWords, Licence};

/// Most characters of a line: a title, a name, a keyword.
pub const MAX_LINE: usize = 500;

/// Most characters of the abstract.
pub const MAX_SUMMARY: usize = 10_000;

/// Most authors.
pub(super) const MAX_AUTHORS: usize = 20;

/// Most advisors.
pub(super) const MAX_ADVISORS: usize = 5;

/// Most keywords.
pub(super) const MAX_KEYWORDS: usize = 20;

/// The last year a work may be of: a work of next year is sent this one.
pub const MAX_YEAR: i16 = 9999;

/// The embargo an author asks for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskedEmbargo {
    /// The last day the work waits.
    pub last_day: Date,
    /// The stable code of the reason.
    reason: String,
    /// What was written beside it, or nothing.
    words: String,
}

impl AskedEmbargo {
    /// One until `last_day`, because of `reason`.
    #[must_use]
    pub fn new(last_day: Date, reason: &EmbargoReason) -> Self {
        Self {
            last_day,
            reason: reason.code().to_owned(),
            words: reason
                .words()
                .map_or_else(String::new, |words| words.as_str().to_owned()),
        }
    }

    /// Why; `None` for a stored one that nobody reads any more.
    #[must_use]
    pub fn reason(&self) -> Option<EmbargoReason> {
        let words = EmbargoWords::parse(&self.words).ok()?;
        EmbargoReason::read(&self.reason, words).ok()
    }

    /// The stable code of the reason.
    #[must_use]
    pub fn reason_code(&self) -> &str {
        &self.reason
    }

    /// What was written beside it.
    #[must_use]
    pub fn words(&self) -> &str {
        &self.words
    }
}

/// What a work says of itself, whole or not. Every text is without the spaces around it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SentWork {
    /// The kind, in the words of the library.
    pub kind: String,
    /// The title.
    pub title: String,
    /// The authors, by name, in order.
    pub authors: Vec<String>,
    /// The advisors, by name, in order.
    pub advisors: Vec<String>,
    /// The degree it was presented for, in the words of the author, or nothing.
    #[serde(default)]
    pub degree: String,
    /// The institution that grants it, or nothing.
    #[serde(default)]
    pub institution: String,
    /// The abstract.
    pub summary: String,
    /// The keywords.
    pub keywords: Vec<String>,
    /// The code of the language, such as `por`.
    pub language: String,
    /// The year.
    pub year: Option<i16>,
    /// The stable code of the licence.
    #[serde(default)]
    pub(super) licence: String,
    /// The embargo asked for.
    pub embargo: Option<AskedEmbargo>,
}

/// A form as it was typed. The names and the keywords come one in each line.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct WorkForm {
    /// The kind.
    pub kind: String,
    /// The title.
    pub title: String,
    /// The authors.
    pub authors: String,
    /// The advisors.
    pub advisors: String,
    /// The degree.
    pub degree: String,
    /// The institution that grants it.
    pub institution: String,
    /// The abstract.
    pub summary: String,
    /// The keywords.
    pub keywords: String,
    /// The code of the language.
    pub language: String,
    /// The year.
    pub year: String,
    /// The code of the licence.
    pub licence: String,
    /// The last day of the embargo, `YYYY-MM-DD`, or nothing for none.
    pub embargo_until: String,
    /// The code of its reason.
    pub embargo_reason: String,
    /// What is written beside it.
    pub embargo_words: String,
}

/// What does not go as it is, and the field it is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkProblem {
    /// The field `.0` is empty, and the library needs it.
    Missing(&'static str),
    /// The field `.0`, or a line of it, is over `.1` characters.
    TooLong(&'static str, usize),
    /// The field `.0` has more than `.1` lines.
    TooMany(&'static str, usize),
    /// The year is not one.
    Year,
    /// The language is not a code of three letters.
    Language,
    /// The library has no such kind now.
    Kind,
    /// The licence is not one of the list.
    Licence,
    /// The last day of the embargo is not a day.
    EmbargoDay,
    /// The embargo would be over already.
    EmbargoPast,
    /// The library lets authors ask for up to `months`, whose last day is `until`.
    EmbargoTooLong {
        /// The months.
        months: u32,
        /// The last day of them.
        until: Date,
    },
    /// The library does not let authors ask for an embargo.
    EmbargoNotAsked,
    /// The embargo has no reason, or another one was not said.
    EmbargoReason,
}

impl WorkProblem {
    /// The field it is about, by its name in the form.
    #[must_use]
    pub const fn field(self) -> &'static str {
        match self {
            Self::Missing(field) | Self::TooLong(field, _) | Self::TooMany(field, _) => field,
            Self::Year => "year",
            Self::Language => "language",
            Self::Kind => "kind",
            Self::Licence => "licence",
            Self::EmbargoDay
            | Self::EmbargoPast
            | Self::EmbargoTooLong { .. }
            | Self::EmbargoNotAsked => "embargo_until",
            Self::EmbargoReason => "embargo_reason",
        }
    }
}

/// The lines of `text`, without the empty ones.
fn lines(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Whether `text` is at most `most` characters.
fn within(text: &str, most: usize) -> bool {
    text.chars().count() <= most
}

impl WorkForm {
    /// What was typed, or everything in it that cannot be kept, not even to go on later.
    ///
    /// # Errors
    /// Every field that is too long, or is not what its field takes.
    pub fn read(&self) -> Result<SentWork, Vec<WorkProblem>> {
        let mut wrong = Vec::new();
        let mut line = |field, text: &str| {
            let text = text.trim();
            if !within(text, MAX_LINE) {
                wrong.push(WorkProblem::TooLong(field, MAX_LINE));
            }
            text.split_whitespace().collect::<Vec<_>>().join(" ")
        };
        let (kind, title) = (line("kind", &self.kind), line("title", &self.title));
        let degree = line("degree", &self.degree);
        let institution = line("institution", &self.institution);
        let summary = self.summary.trim().replace("\r\n", "\n");
        if !within(&summary, MAX_SUMMARY) {
            wrong.push(WorkProblem::TooLong("summary", MAX_SUMMARY));
        }
        let mut several = |field, text: &str, most| {
            let found = lines(text);
            if found.len() > most {
                wrong.push(WorkProblem::TooMany(field, most));
            }
            if found.iter().any(|line| !within(line, MAX_LINE)) {
                wrong.push(WorkProblem::TooLong(field, MAX_LINE));
            }
            found
        };
        let authors = several("authors", &self.authors, MAX_AUTHORS);
        let advisors = several("advisors", &self.advisors, MAX_ADVISORS);
        let keywords = several("keywords", &self.keywords, MAX_KEYWORDS);
        let year = match self.year.trim() {
            "" => None,
            typed => {
                let year = typed
                    .parse()
                    .ok()
                    .filter(|year| (1..=MAX_YEAR).contains(year));
                if year.is_none() {
                    wrong.push(WorkProblem::Year);
                }
                year
            }
        };
        let language = self.language.trim().to_owned();
        if !language.is_empty() && !crate::editing::is_language_code(&language) {
            wrong.push(WorkProblem::Language);
        }
        let licence = self.licence.trim().to_owned();
        if !licence.is_empty() && Licence::read(&licence).is_none() {
            wrong.push(WorkProblem::Licence);
        }
        let embargo = match self.embargo() {
            Ok(embargo) => embargo,
            Err(problem) => {
                wrong.push(problem);
                None
            }
        };
        if wrong.is_empty() {
            Ok(SentWork {
                kind,
                title,
                authors,
                advisors,
                degree,
                institution,
                summary,
                keywords,
                language,
                year,
                licence,
                embargo,
            })
        } else {
            Err(wrong)
        }
    }

    /// The embargo the form asks for.
    fn embargo(&self) -> Result<Option<AskedEmbargo>, WorkProblem> {
        let day = self.embargo_until.trim();
        if day.is_empty() {
            return Ok(None);
        }
        let last_day = day.parse().map_err(|_| WorkProblem::EmbargoDay)?;
        let words = EmbargoWords::parse(&self.embargo_words)
            .map_err(|_| WorkProblem::TooLong("embargo_words", crate::repository::MAX_WORDS))?;
        let reason = EmbargoReason::read(self.embargo_reason.trim(), words)
            .map_err(|_| WorkProblem::EmbargoReason)?;
        Ok(Some(AskedEmbargo::new(last_day, &reason)))
    }
}

impl SentWork {
    /// The form that writes this again.
    #[must_use]
    pub fn form(&self) -> WorkForm {
        let embargo = self.embargo.as_ref();
        WorkForm {
            kind: self.kind.clone(),
            title: self.title.clone(),
            authors: self.authors.join("\n"),
            advisors: self.advisors.join("\n"),
            degree: self.degree.clone(),
            institution: self.institution.clone(),
            summary: self.summary.clone(),
            keywords: self.keywords.join("\n"),
            language: self.language.clone(),
            year: self.year.map_or_else(String::new, |year| year.to_string()),
            licence: self.licence.clone(),
            embargo_until: embargo.map_or_else(String::new, |one| one.last_day.to_string()),
            embargo_reason: embargo.map_or_else(String::new, |one| one.reason.clone()),
            embargo_words: embargo.map_or_else(String::new, |one| one.words.clone()),
        }
    }

    /// What the author lets others do with it.
    #[must_use]
    pub fn licence(&self) -> Option<Licence> {
        Licence::read(&self.licence)
    }

    /// Everything that keeps it from being sent on `today` by the `rules` of the library.
    #[must_use]
    pub fn problems(&self, rules: &SendRules, today: Date) -> Vec<WorkProblem> {
        let mut wrong = Vec::new();
        for (field, empty) in [
            ("kind", self.kind.is_empty()),
            ("title", self.title.is_empty()),
            ("authors", self.authors.is_empty()),
            ("summary", self.summary.is_empty()),
            ("language", self.language.is_empty()),
            ("year", self.year.is_none()),
            ("licence", self.licence.is_empty()),
        ] {
            if empty {
                wrong.push(WorkProblem::Missing(field));
            }
        }
        if !self.kind.is_empty() && !rules.kinds.contains(&self.kind) {
            wrong.push(WorkProblem::Kind);
        }
        if let Some(embargo) = &self.embargo {
            wrong.extend(embargo_problem(embargo, rules.embargo_months, today));
        }
        wrong
    }
}

/// Why the library does not take `embargo`, when it lets authors ask for up to `months`.
fn embargo_problem(embargo: &AskedEmbargo, months: u32, today: Date) -> Option<WorkProblem> {
    if months == 0 {
        return Some(WorkProblem::EmbargoNotAsked);
    }
    if embargo.last_day < today {
        return Some(WorkProblem::EmbargoPast);
    }
    // A limit past the calendar is no limit.
    let until = Span::new()
        .try_months(i64::from(months))
        .and_then(|months| today.checked_add(months))
        .ok()?;
    (embargo.last_day > until).then_some(WorkProblem::EmbargoTooLong { months, until })
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    fn rules() -> SendRules {
        SendRules {
            kinds: vec!["Tese".to_owned(), "Artigo".to_owned()],
            embargo_months: 24,
            file_megabytes: 100,
            only_pdf: true,
            declaration: "Declaro.".to_owned(),
        }
    }

    fn form() -> WorkForm {
        WorkForm {
            kind: "Tese".to_owned(),
            title: "  Um  título\n inventado ".to_owned(),
            authors: "Autora Fictícia\r\n\r\n Outro Autor ".to_owned(),
            summary: "Primeira linha.\r\nSegunda.".to_owned(),
            keywords: "peixes\nrios".to_owned(),
            degree: " Doutorado em  Nada ".to_owned(),
            institution: "Universidade Inventada".to_owned(),
            language: "por".to_owned(),
            year: "2026".to_owned(),
            licence: "CC BY 4.0".to_owned(),
            ..WorkForm::default()
        }
    }

    #[test]
    fn a_whole_form_goes_and_comes_back() {
        let work = form().read().unwrap();
        assert_eq!(work.title, "Um título inventado");
        assert_eq!(work.authors, ["Autora Fictícia", "Outro Autor"]);
        assert_eq!(work.summary, "Primeira linha.\nSegunda.");
        assert_eq!(work.degree, "Doutorado em Nada");
        assert_eq!(work.problems(&rules(), date(2027, 1, 4)), []);
        assert_eq!(work.form().read().unwrap(), work);
        let kept = serde_json::to_string(&work).unwrap();
        assert_eq!(serde_json::from_str::<SentWork>(&kept).unwrap(), work);
    }

    #[test]
    fn a_draft_from_before_the_degree_is_read() {
        let mut kept = serde_json::to_value(form().read().unwrap()).unwrap();
        let fields = kept.as_object_mut().unwrap();
        fields.remove("degree").unwrap();
        fields.remove("institution").unwrap();
        let work: SentWork = serde_json::from_value(kept).unwrap();
        assert!(work.degree.is_empty() && work.institution.is_empty());
        assert_eq!(work.problems(&rules(), date(2027, 1, 4)), []);
    }

    #[test]
    fn an_empty_form_is_kept_and_not_sent() {
        let work = WorkForm::default().read().unwrap();
        let missing: Vec<_> = work
            .problems(&rules(), date(2027, 1, 4))
            .into_iter()
            .map(WorkProblem::field)
            .collect();
        assert_eq!(
            missing,
            [
                "kind", "title", "authors", "summary", "language", "year", "licence"
            ]
        );
    }

    #[test]
    fn what_is_not_of_its_field_is_not_kept() {
        let typed = WorkForm {
            title: "a".repeat(MAX_LINE + 1),
            authors: "Nome\n".repeat(MAX_AUTHORS + 1),
            year: "dois mil".to_owned(),
            language: "português".to_owned(),
            licence: "minha".to_owned(),
            institution: "a".repeat(MAX_LINE + 1),
            embargo_until: "logo".to_owned(),
            ..form()
        };
        assert_eq!(
            typed.read().unwrap_err(),
            [
                WorkProblem::TooLong("title", MAX_LINE),
                WorkProblem::TooLong("institution", MAX_LINE),
                WorkProblem::TooMany("authors", MAX_AUTHORS),
                WorkProblem::Year,
                WorkProblem::Language,
                WorkProblem::Licence,
                WorkProblem::EmbargoDay,
            ]
        );
    }

    #[test]
    fn an_embargo_has_a_reason_and_fits_the_months_of_the_library() {
        let today = date(2027, 1, 31);
        let asks = |until: &str, reason: &str, words: &str| WorkForm {
            embargo_until: until.to_owned(),
            embargo_reason: reason.to_owned(),
            embargo_words: words.to_owned(),
            ..form()
        };
        assert_eq!(
            asks("2028-01-01", "other", " ").read(),
            Err(vec![WorkProblem::EmbargoReason])
        );
        let of = |until, months| {
            let work = asks(until, "patent", "").read().unwrap();
            let rules = SendRules {
                embargo_months: months,
                ..rules()
            };
            work.problems(&rules, today)
        };
        assert_eq!(of("2027-01-31", 1), []);
        assert_eq!(of("2027-02-28", 1), []);
        // So many months that no calendar has them.
        assert_eq!(of("2099-01-31", u32::MAX), []);
        assert_eq!(
            of("2027-03-01", 1),
            [WorkProblem::EmbargoTooLong {
                months: 1,
                until: date(2027, 2, 28)
            }]
        );
        assert_eq!(of("2027-01-30", 1), [WorkProblem::EmbargoPast]);
        assert_eq!(of("2027-02-01", 0), [WorkProblem::EmbargoNotAsked]);
    }
}
