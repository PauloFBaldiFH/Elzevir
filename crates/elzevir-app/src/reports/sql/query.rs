// SPDX-License-Identifier: GPL-3.0-or-later
//! A statement with the questions it asks when it runs
//! (docs/specs/operations/reports.md, "Questions in SQL").

use serde::{Deserialize, Serialize};

use super::TODAY;
use crate::reports::catalog::InventorySource;
use crate::reports::compiler::{CompileError, Given};
use crate::reports::definition::{Answer, Choice, MAX_QUESTIONS, is_question_name, is_title};
use crate::reports::model::{EntityId, Field};

/// What an operator wrote: one statement, and what it asks whoever runs it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Query {
    /// The text of the statement.
    pub statement: String,
    /// What it asks, in this order.
    pub questions: Vec<Question>,
}

/// What a statement asks when it runs.
///
/// The statement reads one answer as the parameter `:name`, and several as the relation
/// `name`, whose only column is [`VALUE`]. No answer is ever part of its text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Question {
    /// How the statement refers to it.
    pub name: String,
    /// What the person who runs the report reads. Absent for the name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// What an answer is.
    pub answer: Takes,
    /// Whether it takes several.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub several: bool,
}

/// What an answer to a question of a statement is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Takes {
    /// A text, as typed.
    Text,
    /// A whole number.
    Number,
    /// A calendar day.
    Day,
    /// An amount, which the statement reads in cents.
    Amount,
    /// One of the values this column can hold, as `item.policy`.
    Choice(String),
}

/// The column of the relation that holds several answers.
pub const VALUE: &str = "value";

/// What is wrong with the questions of a statement.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BadQuestion {
    /// Over the limit.
    #[error("over {MAX_QUESTIONS} questions")]
    TooMany,
    /// It does not start with a letter, or has what a name cannot.
    #[error("not a name for a question: {0:?}")]
    Name(String),
    /// The name is of something the statement can read already.
    #[error("{0} is taken")]
    Taken(String),
    /// Two of one name.
    #[error("two questions named {0}")]
    Repeated(String),
    /// Its words are blank, too long, or have control characters.
    #[error("not the words of a question: {0:?}")]
    Title(String),
    /// No column with a list of the library has this name.
    #[error("no list of values at {0}")]
    List(String),
}

/// Why the text of the library is no query.
#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    /// It has questions that are not written as they should be.
    #[error("the questions cannot be read: {0}")]
    Unreadable(#[from] serde_json::Error),
    /// A question is wrong.
    #[error(transparent)]
    Bad(#[from] BadQuestion),
}

impl Query {
    /// A statement that asks nothing.
    #[must_use]
    pub fn plain(statement: impl Into<String>) -> Self {
        Self {
            statement: statement.into(),
            questions: Vec::new(),
        }
    }

    /// The query a text of the library holds: the statement itself, or an object with the
    /// statement and its questions, which no statement can be taken for.
    ///
    /// # Errors
    /// Returns what is wrong with the questions. The statement is for the store to prepare.
    pub fn read(text: &str) -> Result<Self, ReadError> {
        if !has_questions(text) {
            return Ok(Self::plain(text));
        }
        let query: Self = serde_json::from_str(text)?;
        query.check()?;
        Ok(query)
    }

    /// The text the library keeps, which [`Self::read`] reads.
    ///
    /// # Errors
    /// Never in practice: every part of it is text.
    pub fn write(&self) -> Result<String, serde_json::Error> {
        if self.questions.is_empty() {
            return Ok(self.statement.clone());
        }
        serde_json::to_string(self)
    }

    /// Whether the questions can be asked.
    ///
    /// # Errors
    /// Returns the first mistake.
    pub fn check(&self) -> Result<(), BadQuestion> {
        if self.questions.len() > MAX_QUESTIONS {
            return Err(BadQuestion::TooMany);
        }
        for (at, question) in self.questions.iter().enumerate() {
            let name = &question.name;
            if !is_question_name(name) || !name.starts_with(|c: char| c.is_ascii_lowercase()) {
                return Err(BadQuestion::Name(name.clone()));
            }
            // The database keeps the names with this start for itself.
            let is_relation = EntityId::ALL.iter().any(|id| id.entity().name == name)
                || InventorySource::from_name(name).is_some()
                || name.starts_with("sqlite_");
            if Some(name.as_str()) == TODAY.strip_prefix(':') || (question.several && is_relation) {
                return Err(BadQuestion::Taken(name.clone()));
            }
            if self.questions.iter().take(at).any(|one| one.name == *name) {
                return Err(BadQuestion::Repeated(name.clone()));
            }
            if let Some(title) = question.title.as_deref().filter(|title| !is_title(title)) {
                return Err(BadQuestion::Title(title.to_owned()));
            }
            if let Takes::Choice(column) = &question.answer
                && question.choice().is_none()
            {
                return Err(BadQuestion::List(column.clone()));
            }
        }
        Ok(())
    }

    /// Whether these answers are of these questions.
    ///
    /// # Errors
    /// Returns which one does not fit.
    pub fn fits(&self, answers: &[Vec<Given>]) -> Result<(), CompileError> {
        if self.questions.len() != answers.len() {
            return Err(CompileError::Answers {
                asked: self.questions.len(),
                given: answers.len(),
            });
        }
        let fits = |question: &Question, given: &[Given]| {
            let expected = match &question.answer {
                Takes::Choice(column) if column != BRANCH => Answer::Text,
                _ => question.typed(),
            };
            (question.several || given.len() == 1)
                && given.iter().all(|given| given.answer() == expected)
        };
        match (self.questions.iter().zip(answers)).find(|(asked, given)| !fits(asked, given)) {
            Some((wrong, _)) => Err(CompileError::WrongAnswer(wrong.name.clone())),
            None => Ok(()),
        }
    }
}

impl Question {
    /// What is typed or picked for each answer. A choice is picked by its number.
    #[must_use]
    pub const fn typed(&self) -> Answer {
        match self.answer {
            Takes::Text => Answer::Text,
            Takes::Number | Takes::Choice(_) => Answer::Number,
            Takes::Day => Answer::Day,
            Takes::Amount => Answer::Amount,
        }
    }

    /// The list an answer is picked from.
    #[must_use]
    pub fn choice(&self) -> Option<Choice> {
        self.listed().map(|list| list.choice)
    }

    /// The column whose list an answer is picked from.
    #[must_use]
    pub fn listed(&self) -> Option<Listed> {
        let Takes::Choice(column) = &self.answer else {
            return None;
        };
        lists().find(|list| list.column() == *column)
    }

    /// The value the statement reads for the one that was picked, by its number and its name:
    /// the same the column holds.
    #[must_use]
    pub fn picked(&self, number: i64, name: &str) -> Given {
        match &self.answer {
            Takes::Choice(column) if column != BRANCH => Given::Text(name.to_owned()),
            _ => Given::Number(number),
        }
    }
}

/// The column with the key of a branch, which every relation that leads to one holds.
const BRANCH: &str = "branch.id";

/// A column with a list of the library to pick from.
#[derive(Debug, Clone, Copy)]
pub struct Listed {
    /// Its relation.
    pub entity: EntityId,
    /// The column.
    pub field: &'static Field,
    /// The list.
    pub choice: Choice,
}

impl Listed {
    /// How a question names it.
    #[must_use]
    pub fn column(&self) -> String {
        format!("{}.{}", self.entity.entity().name, self.field.name)
    }
}

/// Every column of the model with a list of the library to pick from. Several can have the
/// same list.
pub fn lists() -> impl Iterator<Item = Listed> {
    EntityId::ALL.into_iter().flat_map(|entity| {
        (entity.entity().fields.iter()).filter_map(move |field| {
            match Choice::of(entity, field.kind)? {
                choice @ Choice::Named(_) => Some(Listed {
                    entity,
                    field,
                    choice,
                }),
                Choice::Fixed(_) | Choice::YesNo => None,
            }
        })
    })
}

/// Whether a text of the library is a statement with questions.
pub(super) fn has_questions(text: &str) -> bool {
    text.trim_start().starts_with('{')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asks(name: &str, answer: Takes, several: bool) -> Question {
        Question {
            name: name.into(),
            title: None,
            answer,
            several,
        }
    }

    fn checked(questions: &[Question]) -> Result<(), BadQuestion> {
        let query = Query {
            statement: "SELECT id FROM item".into(),
            questions: questions.to_vec(),
        };
        query.check()
    }

    #[test]
    fn a_statement_alone_is_kept_as_it_is_and_one_with_questions_comes_back_whole() {
        let plain = Query::plain("SELECT '{' FROM item");
        assert_eq!(plain.write().unwrap(), "SELECT '{' FROM item");
        assert_eq!(Query::read("SELECT '{' FROM item").unwrap(), plain);

        let mut query = Query::plain("SELECT id\nFROM item WHERE barcode IN codes");
        query.questions = vec![
            asks("codes", Takes::Text, true),
            Question {
                title: Some("Which type?".into()),
                ..asks("kind", Takes::Choice("item.policy".into()), false)
            },
        ];
        let text = query.write().unwrap();
        assert_eq!(Query::read(&text).unwrap(), query);
        assert!(text.contains(r#"{"name":"codes","answer":"text","several":true}"#));
        assert!(text.contains(r#""answer":{"choice":"item.policy"}"#));
        for wrong in [
            "{",
            r#"{"statement":"SELECT 1"}"#,
            r#"{"statement":"SELECT 1","questions":[],"more":1}"#,
            r#"{"statement":"SELECT 1","questions":[{"name":"a","answer":"colour"}]}"#,
            r#"{"statement":"SELECT 1","questions":[{"name":"A","answer":"text"}]}"#,
        ] {
            assert!(Query::read(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_question_has_a_name_of_its_own() {
        let text = |name: &str| asks(name, Takes::Text, false);
        assert_eq!(checked(&[text("since"), text("until_2")]), Ok(()));
        for bad in ["", "Since", "2nd", "_a", "a b", "a\"", "é"] {
            assert_eq!(checked(&[text(bad)]), Err(BadQuestion::Name(bad.into())));
        }
        assert_eq!(
            checked(&[text("since"), text("since")]),
            Err(BadQuestion::Repeated("since".into()))
        );
        assert_eq!(
            checked(&[text("today")]),
            Err(BadQuestion::Taken("today".into()))
        );
        // One answer is a parameter, which no relation can be taken for.
        assert_eq!(checked(&[text("branch")]), Ok(()));
        for taken in ["branch", "inventory_v1", "sqlite_master"] {
            let several = asks(taken, Takes::Number, true);
            assert_eq!(checked(&[several]), Err(BadQuestion::Taken(taken.into())));
        }
        let many: Vec<_> = (0..=MAX_QUESTIONS)
            .map(|n| text(&format!("q{n}")))
            .collect();
        assert_eq!(checked(&many), Err(BadQuestion::TooMany));
        let blank = Question {
            title: Some(" ".into()),
            ..text("since")
        };
        assert_eq!(checked(&[blank]), Err(BadQuestion::Title(" ".into())));
    }

    #[test]
    fn a_choice_is_of_a_column_with_a_list_and_answers_with_what_the_column_holds() {
        let columns: Vec<_> = lists().map(|list| list.column()).collect();
        for known in ["item.policy", BRANCH] {
            assert!(columns.iter().any(|column| column == known), "{columns:?}");
            assert_eq!(
                checked(&[asks("one", Takes::Choice(known.into()), false)]),
                Ok(())
            );
        }
        for unknown in ["item.barcode", "item.colour", "item_type", ""] {
            assert_eq!(
                checked(&[asks("one", Takes::Choice(unknown.into()), false)]),
                Err(BadQuestion::List(unknown.into()))
            );
        }
        let branch = asks("one", Takes::Choice(BRANCH.into()), false);
        assert_eq!(branch.picked(3, "Central"), Given::Number(3));
        let item_type = asks("one", Takes::Choice("item.policy".into()), false);
        assert_eq!(item_type.picked(3, "Book"), Given::Text("Book".into()));
    }

    #[test]
    fn answers_fit_the_questions() {
        let mut query = Query::plain("");
        query.questions = vec![
            asks("since", Takes::Day, false),
            asks("kinds", Takes::Choice("item.policy".into()), true),
        ];
        let day = || Given::Day(jiff::civil::date(2026, 1, 31));
        let text = || Given::Text("Book".into());
        assert_eq!(query.fits(&[vec![day()], vec![text(), text()]]), Ok(()));
        assert!(matches!(
            query.fits(&[vec![day()]]),
            Err(CompileError::Answers { asked: 2, given: 1 })
        ));
        for wrong in [
            [vec![text()], vec![text()]],
            [vec![day(), day()], vec![text()]],
            [vec![], vec![text()]],
            [vec![day()], vec![Given::Number(1)]],
        ] {
            assert!(matches!(
                query.fits(&wrong),
                Err(CompileError::WrongAnswer(_))
            ));
        }
    }
}
