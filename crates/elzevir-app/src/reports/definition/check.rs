// SPDX-License-Identifier: GPL-3.0-or-later
//! What makes a written definition a report that can be compiled.

use super::{
    Column, Condition, Definition, Filter, MAX_TEXT, Operand, Order, Path, Question, Reach, Test,
};
use crate::reports::model::{EntityId, Kind};

const MAX_COLUMNS: usize = 64;
const MAX_QUESTIONS: usize = 16;
const MAX_ORDER: usize = 8;
/// Twice the parts of a version 1 filter, which gains some when it is converted.
const MAX_FILTER_PARTS: usize = 64;
const MAX_FILTER_DEPTH: usize = 12;
/// The longest way through the model is three; a relation can lead back to its own entity.
const MAX_STEPS: usize = 6;
const MAX_TITLE: usize = 100;
const MAX_QUESTION_NAME: usize = 40;

/// Why a text is not a report.
#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    /// Over [`MAX_TEXT`].
    #[error("a definition has at most {MAX_TEXT} characters")]
    TooLong,
    /// Not the format.
    #[error("not a definition of format version 2: {0}")]
    Unreadable(#[from] serde_json::Error),
    /// The format, with a mistake its author can mend.
    #[error(transparent)]
    Flawed(#[from] Flaw),
}

/// A mistake in a definition, with the place its author has to look at.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Flaw {
    /// Nothing to show.
    #[error("the report has no columns")]
    NoColumns,
    /// Over the limit of one part of the report.
    #[error("too many {part:?}: at most {limit}")]
    TooMany {
        /// The part over its limit.
        part: Part,
        /// The most it can have.
        limit: usize,
    },
    /// The report model has no field there.
    #[error("no field at {0}")]
    UnknownField(String),
    /// Two columns, or two levels of sorting, on one field.
    #[error("{0} is repeated")]
    Repeated(String),
    /// A heading or a question that is blank, too long, or has control characters.
    #[error("not a title: {0:?}")]
    BadTitle(String),
    /// A question name that is not a plain word.
    #[error("not a question name: {0:?}")]
    BadQuestionName(String),
    /// Two questions of one name.
    #[error("two questions named {0}")]
    RepeatedQuestion(String),
    /// Asked, and compared with nothing.
    #[error("no filter uses the question {0}")]
    UnusedQuestion(String),
    /// Used, and not asked.
    #[error("no question is named {0}")]
    UnknownQuestion(String),
    /// Compared with fields that take different answers.
    #[error("the question {0} would need two kinds of answer")]
    AmbiguousQuestion(String),
    /// A group of conditions, or a list of values, with nothing in it.
    #[error("an empty group or list in the filter")]
    EmptyGroup,
    /// A field compared with a value of another type.
    #[error("{field} is compared with {expected:?} only")]
    WrongValue {
        /// The field as written.
        field: String,
        /// What it can be compared with.
        expected: Answer,
    },
    /// Text has no "less" and "more" yet: the order of the shelf comes with `RS1-07`.
    #[error("{0} can only be equal or different")]
    NoRange(String),
    /// "Missing" or "present" on a field that always has a value.
    #[error("{0} always has a value")]
    NeverMissing(String),
    /// "Yes" or "no" on a field that is neither.
    #[error("{0} is not a yes or no")]
    NotYesNo(String),
}

/// A part of a report that has a limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// Columns.
    Columns,
    /// Questions.
    Questions,
    /// Levels of sorting.
    Order,
    /// Conditions and groups of the filter.
    Conditions,
    /// Groups inside groups.
    Depth,
}

/// What a field can be compared with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// Text.
    Text,
    /// A whole number, which is also how coded values and yes (1) or no (0) are compared.
    Number,
    /// A calendar day.
    Day,
    /// An amount in cents.
    Amount,
}

impl Kind {
    /// What a field of this type can be compared with.
    #[must_use]
    pub const fn answer(self) -> Answer {
        match self {
            Self::Text => Answer::Text,
            Self::Date => Answer::Day,
            Self::Money => Answer::Amount,
            Self::Identifier | Self::YesNo | Self::Coded(_) | Self::Fixed(_) => Answer::Number,
        }
    }
}

/// What a question takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Asked {
    /// The type of each answer.
    pub answer: Answer,
    /// Whether it takes several.
    pub several: bool,
}

/// A definition whose every name is a declaration of the report model and whose every value
/// fits the field it is compared with. Only [`Definition::check`] makes one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    definition: Definition<Reach>,
    asked: Vec<Asked>,
}

impl Checked {
    /// The report, with its fields found.
    #[must_use]
    pub const fn definition(&self) -> &Definition<Reach> {
        &self.definition
    }

    /// Each question with what it takes, in the order they are asked.
    pub fn questions(&self) -> impl Iterator<Item = (&Question, Asked)> {
        self.definition
            .questions
            .iter()
            .zip(self.asked.iter().copied())
    }
}

impl Definition {
    /// Reads and checks a definition from the library, a file, or a form.
    ///
    /// # Errors
    /// Returns why the text is not a report.
    pub fn read(text: &str) -> Result<Checked, ReadError> {
        // Counted as the library counts, before anything is built from it.
        if text.chars().nth(MAX_TEXT).is_some() {
            return Err(ReadError::TooLong);
        }
        Ok(serde_json::from_str::<Self>(text)?.check()?)
    }

    /// Finds every field in the model and checks every value against its field.
    ///
    /// # Errors
    /// Returns the first mistake, in the order questions, columns, filter, and sorting.
    pub fn check(self) -> Result<Checked, Flaw> {
        let Self {
            version,
            entity,
            questions,
            columns,
            filter,
            order,
            limit,
        } = self;
        within(Part::Questions, questions.len(), MAX_QUESTIONS)?;
        within(Part::Columns, columns.len(), MAX_COLUMNS)?;
        within(Part::Order, order.len(), MAX_ORDER)?;
        let mut check = Check {
            entity,
            questions: named(&questions)?,
            parts: 0,
        };
        if columns.is_empty() {
            return Err(Flaw::NoColumns);
        }
        distinct(columns.iter().map(|column| &column.field))?;
        distinct(order.iter().map(|level| &level.by))?;
        let columns = columns
            .into_iter()
            .map(|Column { field, title }| {
                titled(title.as_deref())?;
                let field = check.reach(&field)?;
                Ok(Column { field, title })
            })
            .collect::<Result<_, Flaw>>()?;
        let filter = filter.map(|filter| check.filter(filter, 1)).transpose()?;
        let order = order
            .into_iter()
            .map(|Order { by, descending }| {
                let by = check.reach(&by)?;
                Ok(Order { by, descending })
            })
            .collect::<Result<_, Flaw>>()?;
        let asked = check
            .questions
            .into_iter()
            .map(|(name, asked)| asked.ok_or(Flaw::UnusedQuestion(name)))
            .collect::<Result<_, _>>()?;
        Ok(Checked {
            definition: Definition {
                version,
                entity,
                questions,
                columns,
                filter,
                order,
                limit,
            },
            asked,
        })
    }
}

struct Check {
    entity: EntityId,
    /// Each question, with what the fields seen so far ask of it.
    questions: Vec<(String, Option<Asked>)>,
    parts: usize,
}

impl Check {
    fn reach(&self, path: &Path) -> Result<Reach, Flaw> {
        find(self.entity, &path.0).ok_or_else(|| Flaw::UnknownField(path.0.clone()))
    }

    fn filter(&mut self, filter: Filter, depth: usize) -> Result<Filter<Reach>, Flaw> {
        within(Part::Depth, depth, MAX_FILTER_DEPTH)?;
        self.parts += 1;
        within(Part::Conditions, self.parts, MAX_FILTER_PARTS)?;
        Ok(match filter {
            Filter::All(parts) => Filter::All(self.group(parts, depth)?),
            Filter::Any(parts) => Filter::Any(self.group(parts, depth)?),
            Filter::Not(part) => Filter::Not(Box::new(self.filter(*part, depth + 1)?)),
            Filter::Where(Condition { field: path, is }) => {
                let field = self.reach(&path)?;
                self.test(path, &field, &is)?;
                Filter::Where(Condition { field, is })
            }
        })
    }

    fn group(&mut self, parts: Vec<Filter>, depth: usize) -> Result<Vec<Filter<Reach>>, Flaw> {
        if parts.is_empty() {
            return Err(Flaw::EmptyGroup);
        }
        parts
            .into_iter()
            .map(|part| self.filter(part, depth + 1))
            .collect()
    }

    fn test(&mut self, path: Path, reach: &Reach, test: &Test) -> Result<(), Flaw> {
        let expected = reach.field.kind.answer();
        match test {
            Test::Equal(operand) | Test::NotEqual(operand) => self.operand(path, expected, operand),
            Test::Less(operand)
            | Test::AtMost(operand)
            | Test::More(operand)
            | Test::AtLeast(operand) => {
                if expected == Answer::Text {
                    return Err(Flaw::NoRange(path.0));
                }
                self.operand(path, expected, operand)
            }
            Test::OneOf(operands) => {
                if operands.is_empty() {
                    return Err(Flaw::EmptyGroup);
                }
                operands
                    .iter()
                    .try_for_each(|operand| self.operand(path.clone(), expected, operand))
            }
            Test::OneOfAnswers(name) => self.ask(
                name,
                Asked {
                    answer: expected,
                    several: true,
                },
            ),
            Test::Missing | Test::Present if reach.optional() => Ok(()),
            Test::Missing | Test::Present => Err(Flaw::NeverMissing(path.0)),
            Test::Yes | Test::No if reach.field.kind == Kind::YesNo => Ok(()),
            Test::Yes | Test::No => Err(Flaw::NotYesNo(path.0)),
        }
    }

    fn operand(&mut self, path: Path, expected: Answer, operand: &Operand) -> Result<(), Flaw> {
        let given = match operand {
            Operand::Question(name) => {
                return self.ask(
                    name,
                    Asked {
                        answer: expected,
                        several: false,
                    },
                );
            }
            Operand::Text(_) => Answer::Text,
            Operand::Number(_) => Answer::Number,
            Operand::Day(_) => Answer::Day,
            Operand::Amount(_) => Answer::Amount,
        };
        if given == expected {
            Ok(())
        } else {
            Err(Flaw::WrongValue {
                field: path.0,
                expected,
            })
        }
    }

    fn ask(&mut self, name: &str, needed: Asked) -> Result<(), Flaw> {
        let (_, asked) = self
            .questions
            .iter_mut()
            .find(|(declared, _)| declared == name)
            .ok_or_else(|| Flaw::UnknownQuestion(name.to_owned()))?;
        if *asked.get_or_insert(needed) == needed {
            Ok(())
        } else {
            Err(Flaw::AmbiguousQuestion(name.to_owned()))
        }
    }
}

/// The field at a path, following declared relations only.
fn find(mut entity: EntityId, path: &str) -> Option<Reach> {
    let mut names = path.split('.');
    let field = names.next_back()?;
    let mut steps = Vec::new();
    for name in names {
        let relation = entity.entity().relation(name)?;
        if steps.len() == MAX_STEPS {
            return None;
        }
        steps.push(relation);
        entity = relation.target;
    }
    let field = entity.entity().field(field)?;
    Some(Reach { steps, field })
}

fn within(part: Part, count: usize, limit: usize) -> Result<(), Flaw> {
    if count > limit {
        return Err(Flaw::TooMany { part, limit });
    }
    Ok(())
}

fn distinct<'a>(paths: impl Iterator<Item = &'a Path>) -> Result<(), Flaw> {
    let mut seen = Vec::new();
    for path in paths {
        if seen.contains(&path) {
            return Err(Flaw::Repeated(path.0.clone()));
        }
        seen.push(path);
    }
    Ok(())
}

fn titled(title: Option<&str>) -> Result<(), Flaw> {
    match title {
        Some(title)
            if title.trim().is_empty()
                || title.chars().count() > MAX_TITLE
                || title.chars().any(char::is_control) =>
        {
            Err(Flaw::BadTitle(title.to_owned()))
        }
        _ => Ok(()),
    }
}

fn named(questions: &[Question]) -> Result<Vec<(String, Option<Asked>)>, Flaw> {
    let mut names: Vec<(String, Option<Asked>)> = Vec::new();
    for Question { name, title } in questions {
        let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_';
        if name.is_empty() || name.len() > MAX_QUESTION_NAME || !name.bytes().all(plain) {
            return Err(Flaw::BadQuestionName(name.clone()));
        }
        if names.iter().any(|(earlier, _)| earlier == name) {
            return Err(Flaw::RepeatedQuestion(name.clone()));
        }
        titled(title.as_deref())?;
        names.push((name.clone(), None));
    }
    Ok(names)
}
