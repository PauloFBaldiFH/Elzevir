// SPDX-License-Identifier: GPL-3.0-or-later
//! The questions of a report, whatever it is written in: what each offers, how the page shows
//! it, and what was answered (docs/specs/operations/reports.md, "Report questions").

use std::collections::BTreeSet;

use elzevir_app::reports::compiler::Given;
use elzevir_app::reports::definition::{Answer, Asked, Checked, Choice, Question};
use elzevir_app::reports::model::CodeList;
use elzevir_app::reports::questions::{MAX_VALUES, Mistake, read};
use elzevir_app::reports::{ReportError, ReportReader, sql};
use elzevir_app::staff::Permission;
use elzevir_domain::acquisitions::amount::DecimalMark;
use elzevir_web_templates::{I18n, ReportAnswer, ReportQuestion};

use super::super::lines;
use super::{Offer, Runs, Typed, values};
use crate::budgets::decimal_mark;

/// The questions of a report, in the order they are asked.
#[derive(Default)]
pub(in super::super) struct Questions(Vec<Asking>);

/// One question.
struct Asking {
    name: String,
    label: String,
    answer: Answer,
    several: bool,
    /// The values to pick from, when it has a list.
    offered: Option<Offer>,
    /// The question of a statement, which reads what a column holds and not a number.
    of: Option<sql::Question>,
}

impl Questions {
    /// Those of this report, with the lists of the library as they are now, of those an account
    /// with these permissions sees.
    pub(in super::super) fn load(
        t: &I18n,
        reader: &dyn ReportReader,
        report: &Runs,
        permissions: &BTreeSet<Permission>,
    ) -> Result<Self, ReportError> {
        let questions = match report {
            Runs::Blocks(report) => return Self::of(t, reader, report, permissions),
            Runs::Sql(query) => {
                let choices = || (query.questions.iter()).map(|asks| picks(asks, permissions));
                let offered = offering(t, choices(), choices_of(reader, named(choices()))?);
                (query.questions.iter().zip(offered))
                    .map(|(question, offered)| Asking {
                        name: question.name.clone(),
                        label: (question.title.clone()).unwrap_or_else(|| question.name.clone()),
                        answer: question.typed(),
                        several: question.several,
                        offered,
                        of: Some(question.clone()),
                    })
                    .collect()
            }
        };
        Ok(Self(questions))
    }

    /// The same, of a report of blocks.
    pub(super) fn of(
        t: &I18n,
        reader: &dyn ReportReader,
        report: &Checked,
        permissions: &BTreeSet<Permission>,
    ) -> Result<Self, ReportError> {
        let lists = choices_of(reader, lists_of(report, permissions))?;
        let offered = offers(t, report, lists, permissions);
        let questions = (report.questions().zip(offered))
            .map(|((question, asked), offered)| Asking {
                name: question.name.clone(),
                label: (question.title.clone()).unwrap_or_else(|| label(t, asked)),
                answer: asked.answer,
                several: asked.several,
                offered,
                of: None,
            })
            .collect();
        Ok(Self(questions))
    }

    /// The field of the form with the answers of each.
    pub(super) fn fields(&self) -> impl Iterator<Item = String> {
        self.0.iter().map(|asking| field(&asking.name))
    }

    pub(in super::super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Every answer, or what is wrong with each one that is.
    pub(in super::super) fn read(
        &self,
        t: &I18n,
        typed: &Typed,
    ) -> Result<Vec<Vec<Given>>, Vec<Option<Mistake>>> {
        self.read_marked(decimal_mark(t), typed)
    }

    /// The same, with the decimal mark told apart from the language.
    pub(super) fn read_marked(
        &self,
        mark: DecimalMark,
        typed: &Typed,
    ) -> Result<Vec<Vec<Given>>, Vec<Option<Mistake>>> {
        let read: Vec<_> = (self.0.iter())
            .map(|asking| asking.read(mark, typed))
            .collect();
        if read.iter().all(Result::is_ok) {
            Ok(read.into_iter().flatten().collect())
        } else {
            Err(read.into_iter().map(Result::err).collect())
        }
    }

    /// Each as the page shows it, with what was answered so far and what is wrong with it. The
    /// focus goes to the first mistake, or to the first question when there is none.
    pub(in super::super) fn shown(
        &self,
        t: &I18n,
        typed: &Typed,
        mistakes: &[Option<Mistake>],
        focus: bool,
    ) -> Vec<ReportQuestion> {
        let first = mistakes.iter().position(Option::is_some).unwrap_or(0);
        (self.0.iter().enumerate())
            .map(|(at, asking)| ReportQuestion {
                name: asking.name.clone(),
                label: asking.label.clone(),
                input: asking.input(t, typed),
                mistake: (mistakes.get(at).copied().flatten()).map(|wrong| explain(t, wrong)),
                focus: focus && first == at,
            })
            .collect()
    }

    /// What each asks and what was answered, in the words of the page.
    pub(super) fn answered(&self, typed: &Typed) -> Vec<(String, Vec<String>)> {
        (self.0.iter())
            .map(|asking| {
                let answers = values(typed, &field(&asking.name))
                    .map(|value| asking.in_words(value))
                    .collect();
                (asking.label.clone(), answers)
            })
            .collect()
    }
}

impl Asking {
    /// The name of what was picked, or what was typed.
    fn in_words(&self, value: &str) -> String {
        let picked = (self.offered.iter().flatten())
            .find(|(number, _)| number.to_string() == value)
            .map(|(_, name)| name.clone());
        picked.unwrap_or_else(|| value.trim().to_owned())
    }

    fn read(&self, mark: DecimalMark, typed: &Typed) -> Result<Vec<Given>, Mistake> {
        let field = field(&self.name);
        let typed: Vec<_> = values(typed, &field).collect();
        let offered = self.offered.as_deref();
        let numbers: Option<Vec<_>> =
            offered.map(|offered| offered.iter().map(|(number, _)| *number).collect());
        let takes = (self.answer, self.several);
        let given = read(takes, &typed, numbers.as_deref(), mark)?;
        let (Some(question), Some(offered)) = (&self.of, offered) else {
            return Ok(given);
        };
        let picked = |given| match given {
            Given::Number(number) => (offered.iter())
                .find(|(one, _)| *one == number)
                .map_or(Given::Number(number), |(_, name)| {
                    question.picked(number, name)
                }),
            other => other,
        };
        Ok(given.into_iter().map(picked).collect())
    }

    fn input(&self, t: &I18n, typed: &Typed) -> ReportAnswer {
        let field = field(&self.name);
        if let Some(offered) = &self.offered {
            let picked: Vec<_> = values(typed, &field).collect();
            let options = offered
                .iter()
                .map(|(number, name)| {
                    let is_picked = picked.contains(&number.to_string().as_str());
                    (*number, name.clone(), is_picked)
                })
                .collect();
            return if self.several {
                ReportAnswer::Any(options)
            } else {
                ReportAnswer::One(options)
            };
        }
        let value = values(typed, &field).next().unwrap_or_default().to_owned();
        if self.several {
            let hint = match self.answer {
                Answer::Day => "studio-ask-list-days",
                Answer::Text | Answer::Number | Answer::Amount => "studio-ask-list",
            };
            return ReportAnswer::List {
                value,
                hint: t.get(hint),
            };
        }
        let keyboard = match self.answer {
            Answer::Day => return ReportAnswer::Day(value),
            Answer::Text => "text",
            Answer::Number => "numeric",
            Answer::Amount => "decimal",
        };
        ReportAnswer::Line { value, keyboard }
    }
}

/// What a question picks from, and whether an account sees the names in it.
type Picks = Option<(Choice, bool)>;

/// The lists of the library that the questions of a report of blocks pick from, in order, of
/// those the account sees.
pub(in super::super) fn lists_of(
    report: &Checked,
    permissions: &BTreeSet<Permission>,
) -> Vec<CodeList> {
    named((report.questions()).map(|(_, asked)| of_blocks(&asked, permissions)))
}

/// What each question offers to pick from, with what the lists of [`lists_of`] have.
pub(in super::super) fn offers(
    t: &I18n,
    report: &Checked,
    lists: Vec<Offer>,
    permissions: &BTreeSet<Permission>,
) -> Vec<Option<Offer>> {
    let choices = (report.questions()).map(|(_, asked)| of_blocks(&asked, permissions));
    offering(t, choices, lists)
}

/// Where the field is not for an account, its list is not shown to it, and the report is
/// refused when it runs.
fn of_blocks(asked: &Asked, permissions: &BTreeSet<Permission>) -> Picks {
    let seen = asked.field.exposure.open_to(permissions);
    asked.choice.map(|choice| (choice, seen))
}

/// The same for a question of a statement, whose column it names.
fn picks(question: &sql::Question, permissions: &BTreeSet<Permission>) -> Picks {
    (question.listed()).map(|list| (list.choice, list.field.exposure.open_to(permissions)))
}

/// What the library has in these lists.
fn choices_of(reader: &dyn ReportReader, lists: Vec<CodeList>) -> Result<Vec<Offer>, ReportError> {
    if lists.is_empty() {
        Ok(Vec::new())
    } else {
        reader.list_choices(lists)
    }
}

fn named(choices: impl Iterator<Item = Picks>) -> Vec<CodeList> {
    choices
        .filter_map(|choice| match choice {
            Some((Choice::Named(list), true)) => Some(list),
            _ => None,
        })
        .collect()
}

fn offering(
    t: &I18n,
    choices: impl Iterator<Item = Picks>,
    lists: Vec<Offer>,
) -> Vec<Option<Offer>> {
    let mut lists = lists.into_iter();
    choices
        .map(|choice| match choice? {
            (Choice::Named(_), true) => lists.next(),
            (Choice::Named(_), false) => None,
            (Choice::Fixed(list), _) => Some(lines::fixed(t, list)),
            (Choice::YesNo, _) => Some(lines::yes_or_no(t)),
        })
        .collect()
}

/// The field of the form with the answers of a question.
pub(in super::super) fn field_of(question: &Question) -> String {
    field(&question.name)
}

fn field(name: &str) -> String {
    format!("q.{name}")
}

/// The words of a question whose author gave none.
pub(in super::super) fn label(t: &I18n, asked: Asked) -> String {
    match (asked.choice, asked.through) {
        // A branch is asked for by what it is to the Item, not by its number.
        (Some(Choice::Named(_)), Some(relation)) if asked.field.name == "id" => {
            t.get(relation.label)
        }
        (_, through) => {
            let name = lines::heading(t, through, asked.field, asked.part);
            match asked.measure {
                Some(of) => lines::measuring(t, &of, &name),
                None => name,
            }
        }
    }
}

fn explain(t: &I18n, mistake: Mistake) -> String {
    match mistake {
        Mistake::Missing => t.get("studio-ask-missing"),
        Mistake::NotOffered => t.get("studio-ask-not-offered"),
        Mistake::Several => t.get("studio-ask-several"),
        Mistake::TooMany { given } => t.get_numbers(
            "studio-ask-too-many",
            &[("given", given as u64), ("most", MAX_VALUES as u64)],
        ),
        Mistake::NotOne { expected, line } => {
            let why = t.get(match expected {
                Answer::Text => "studio-ask-missing",
                Answer::Number => "studio-ask-number",
                Answer::Day => "studio-ask-day",
                Answer::Amount => "studio-ask-amount",
            });
            match line {
                Some(line) => t.get_count_and_texts(
                    "studio-ask-line",
                    ("line", line as u64),
                    &[("why", &why)],
                ),
                None => why,
            }
        }
    }
}
