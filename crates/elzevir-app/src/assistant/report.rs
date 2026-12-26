// SPDX-License-Identifier: GPL-3.0-or-later
//! `find_report` and `open_report`: the reports of the Report Studio, by their names and by
//! what they ask (docs/specs/interface/assistant.md, sections 5.16 and 5.17). Neither runs
//! a report or reads a line of one.

use std::collections::BTreeSet;

use elzevir_domain::acquisitions::amount::DecimalMark;
use jiff::civil::Date;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::guide::{MAX_TEXT, Place, Wanted, best, checked};
use super::new_report::ReportRows;
use super::tools::{Outcome, Refused, Stopped, Toolbox};
use super::{References, Shown};
use crate::authority_duplicates::folded;
use crate::reports::ReportError;
use crate::reports::compiler::Given;
use crate::reports::definition::{Answer, Asked, Checked};
use crate::reports::model::EntityId;
use crate::reports::questions::{Mistake, read};
use crate::reports::ready::Ready;
use crate::staff::Permission;

/// Reports a call returns.
const REPORTS: usize = 6;
/// Values of a list the model reads beside its question.
pub(super) const CHOICES: usize = 20;
/// Values of a list the model reads when a name is not in it.
pub(super) const CHOICES_REFUSED: usize = 40;
/// Values of one answer.
const MAX_ANSWERS: usize = 50;

pub(super) const FIND: &str = "Finds saved reports by name: those of this person, those shared with them and the ready ones. For each, it says what it lists and what it asks. Use it when the person wants a report or a list with numbers of the library. Give a few key words, without articles. Without text, or when nothing matches, it returns every name: choose by meaning and call again with that name. It runs nothing and gives no lines of a report.";

pub(super) const OPEN: &str = "Puts on the screen a card with a button that opens a report found by find_report, with the answers the person gave already filled in. Give only answers that the person said or that follow from what they said, such as the first and last day of a month they named. Leave out the others: the person fills them in. It does not run the report, and you never see its lines.";

/// The reports of one operator, as the Studio lists them.
#[derive(Clone, Copy)]
pub struct ReportSide<'a> {
    /// The reports.
    pub shelf: &'a dyn ReportShelf,
    /// The day in the library.
    pub today: Date,
    /// What the operator is permitted.
    pub permissions: &'a BTreeSet<Permission>,
}

/// Port: the reports the operator may open. Whoever has the Studio's words implements it.
pub trait ReportShelf {
    /// Every one, by name.
    ///
    /// # Errors
    /// On a storage failure.
    fn reports(&self) -> Result<Vec<ReportEntry>, ReportError>;

    /// What one shows and asks, or nothing when it is no longer there.
    ///
    /// # Errors
    /// On a storage failure.
    fn look(&self, report: ReportId) -> Result<Option<ReportLook>, ReportError>;

    /// Whether the library has the module this kind of row belongs to.
    fn has(&self, entity: EntityId) -> bool;

    /// What a kind of row is made of, as far as the operator may read it.
    ///
    /// # Errors
    /// On a storage failure.
    fn rows(&self, entity: EntityId) -> Result<ReportRows, ReportError>;

    /// What a report that is not saved shows and asks.
    ///
    /// # Errors
    /// On a storage failure.
    fn shape(&self, report: &Checked) -> Result<ReportShape, ReportError>;
}

/// Which report.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReportId {
    /// One of the operator's library.
    Own(i64),
    /// A revision shared with them.
    Received {
        /// The report.
        id: i64,
        /// Its revision.
        revision: i64,
    },
    /// One the product brings.
    Ready(&'static Ready),
}

impl ReportId {
    const fn whose(self) -> &'static str {
        match self {
            Self::Own(_) => "own",
            Self::Received { .. } => "received",
            Self::Ready(_) => "ready",
        }
    }
}

/// A report by its name.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReportEntry {
    /// Which one.
    pub id: ReportId,
    /// Its name and where it opens.
    pub place: Place,
}

/// What a report is, without any of its lines.
#[derive(Clone, Debug)]
pub enum ReportLook {
    /// The page that asks its questions opens it.
    Asks(ReportShape),
    /// It opens in a page of its own, which nothing can be filled in from here.
    OwnPage,
}

/// What a report shows and asks, in the names of the report model.
#[derive(Clone, Debug)]
pub struct ReportShape {
    /// What its rows are.
    pub rows: String,
    /// Whether each line adds up several of them.
    pub adds_up: bool,
    /// What it shows.
    pub fields: Vec<String>,
    /// What it asks, in order.
    pub questions: Vec<ReportAsk>,
}

/// One question of a report.
#[derive(Clone, Debug)]
pub struct ReportAsk {
    /// Its field in the form.
    pub field: String,
    /// The words of its author, or the name of what it is compared with. For the screen only.
    pub title: String,
    /// The name of what it is compared with.
    pub about: String,
    /// What it takes.
    pub asked: Asked,
    /// What it is picked from, when it is not typed.
    pub offered: Option<Vec<(i64, String)>>,
}

/// A report for the person to open, with what is filled in.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReportShown {
    /// Which one.
    pub id: ReportId,
    /// Its name and where it opens.
    pub place: Place,
    /// Its questions, in order.
    pub questions: Vec<ReportFilled>,
}

/// A question with its answer, if there is one.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReportFilled {
    /// Its field in the form.
    pub field: String,
    /// Its words.
    pub title: String,
    /// The values, each with its name when it is picked from a list. None is no answer.
    pub values: Vec<(Given, Option<String>)>,
}

pub(super) fn find_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": { "text": { "type": "string", "maxLength": MAX_TEXT } },
    })
}

pub(super) fn open_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["report"],
        "properties": {
            "report": { "type": "string", "description": "A reference from this conversation, such as b1." },
            "answers": {
                "type": "array",
                "maxItems": 16,
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["question", "values"],
                    "properties": {
                        "question": { "type": "integer", "description": "The number of the question." },
                        "values": {
                            "type": "array",
                            "minItems": 1,
                            "maxItems": MAX_ANSWERS,
                            "items": { "type": "string" },
                            "description": "A day as YYYY-MM-DD, an amount as 12.50, a choice by its name.",
                        },
                    },
                },
            },
        },
    })
}

/// What the model asked to open.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Opening {
    report: String,
    #[serde(default)]
    answers: Vec<Answered>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Answered {
    question: usize,
    values: Vec<String>,
}

pub(super) fn side<'a>(tools: &Toolbox<'a>) -> Result<ReportSide<'a>, Stopped> {
    (tools.reports)
        .ok_or_else(|| Refused::because("this library does not use the Report Studio").into())
}

pub(super) fn find(tools: &Toolbox<'_>, references: &mut References, asked: &Wanted) -> Outcome {
    let text = checked(&asked.text)?;
    let ReportSide { shelf, today, .. } = side(tools)?;
    let entries = shelf.reports().map_err(|_| Stopped::Unavailable)?;
    let every: Vec<_> = entries.iter().map(|one| one.place.name.clone()).collect();
    let found = best(text, entries, REPORTS, |one| &one.place.name, |_| &[]);
    if found.is_empty() {
        let told = json!({ "today": today.to_string(), "reports": [], "every_name": every });
        return Ok((told, None));
    }
    let mut reports = Vec::with_capacity(found.len());
    for entry in found {
        // One that went away since the list was read is not there.
        if let Some(look) = shelf.look(entry.id).map_err(|_| Stopped::Unavailable)? {
            reports.push(told(references, entry, &look));
        }
    }
    let told = json!({ "today": today.to_string(), "reports": reports });
    Ok((told, None))
}

fn told(references: &mut References, entry: ReportEntry, look: &ReportLook) -> Value {
    let mut fields = Map::new();
    fields.insert("name".to_owned(), json!(entry.place.name));
    fields.insert("whose".to_owned(), json!(entry.id.whose()));
    fields.insert("report".to_owned(), json!(references.of_report(entry)));
    match look {
        ReportLook::OwnPage => {
            fields.insert("opens_in".to_owned(), json!("its own page"));
        }
        ReportLook::Asks(shape) => {
            let rows = if shape.adds_up { "adds_up" } else { "lists" };
            fields.insert(rows.to_owned(), json!(shape.rows));
            fields.insert("shows".to_owned(), json!(shape.fields));
            let asks: Vec<_> = (shape.questions.iter().enumerate())
                .map(|(at, ask)| ask.told(at + 1))
                .collect();
            fields.insert("asks".to_owned(), json!(asks));
        }
    }
    Value::Object(fields)
}

impl ReportAsk {
    fn told(&self, number: usize) -> Value {
        let answer = match (&self.offered, self.asked.answer) {
            (Some(_), _) => "choice",
            (None, Answer::Text) => "text",
            (None, Answer::Number) => "whole number",
            (None, Answer::Day) => "day",
            (None, Answer::Amount) => "amount",
        };
        let mut told = json!({
            "question": number,
            "about": self.about,
            "answer": answer,
            "several": self.asked.several,
        });
        if let (Some(offered), Some(fields)) = (&self.offered, told.as_object_mut()) {
            if offered.len() <= CHOICES {
                fields.insert("choices".to_owned(), json!(names(offered, CHOICES)));
            } else {
                fields.insert("choices_in_the_list".to_owned(), json!(offered.len()));
            }
        }
        told
    }

    /// The answer as the page of the report would take it, or why it would not.
    fn fill(&self, values: &[String]) -> Result<Vec<(Given, Option<String>)>, Value> {
        let Some(offered) = &self.offered else {
            let typed: Vec<&str> = values.iter().map(String::as_str).collect();
            let given = read(
                (self.asked.answer, self.asked.several),
                &typed,
                None,
                DecimalMark::Point,
            )
            .map_err(explain)?;
            return Ok(given.into_iter().map(|one| (one, None)).collect());
        };
        if values.len() > 1 && !self.asked.several {
            return Err(explain(Mistake::Several));
        }
        let mut picked: Vec<(Given, Option<String>)> = Vec::new();
        for value in values {
            let wanted = folded(value);
            let named = offered.iter().find(|(_, name)| folded(name) == wanted);
            let Some((number, name)) = named else {
                return Err(json!({
                    "problem": "not in the list",
                    "choices": names(offered, CHOICES_REFUSED),
                    "choices_in_the_list": offered.len(),
                }));
            };
            let one = (Given::Number(*number), Some(name.clone()));
            if !picked.contains(&one) {
                picked.push(one);
            }
        }
        if picked.is_empty() {
            return Err(explain(Mistake::Missing));
        }
        Ok(picked)
    }
}

pub(super) fn names(offered: &[(i64, String)], most: usize) -> Vec<&str> {
    let names = offered.iter().take(most);
    names.map(|(_, name)| name.as_str()).collect()
}

fn explain(mistake: Mistake) -> Value {
    let why = match mistake {
        Mistake::Missing => "no value",
        Mistake::Several => "it takes only one value",
        Mistake::TooMany { .. } => "too many values",
        Mistake::NotOffered => "not in the list",
        Mistake::NotOne { expected, .. } => match expected {
            Answer::Text => "not a text",
            Answer::Number => "not a whole number",
            Answer::Day => "not a day of the calendar as YYYY-MM-DD",
            Answer::Amount => "not an amount such as 12.50",
        },
    };
    json!({ "problem": why })
}

pub(super) fn open(tools: &Toolbox<'_>, references: &mut References, asked: &Opening) -> Outcome {
    let ReportSide { shelf, today, .. } = side(tools)?;
    let reference = asked.report.trim();
    let entry = references
        .report(reference)
        .ok_or_else(|| Refused::because("no report of this conversation has this reference"))?
        .clone();
    let look = shelf.look(entry.id).map_err(|_| Stopped::Unavailable)?;
    let questions = match look {
        None => return Err(Refused::because("this report is no longer there").into()),
        Some(ReportLook::OwnPage) if !asked.answers.is_empty() => {
            let why = "this report opens in its own page, where nothing can be filled in from here: open it without answers";
            return Err(Refused::because(why).into());
        }
        Some(ReportLook::OwnPage) => Vec::new(),
        Some(ReportLook::Asks(shape)) => filled(shape.questions, &asked.answers)?,
    };
    let numbered = |answered: bool| -> Vec<usize> {
        (questions.iter().enumerate())
            .filter(|(_, one)| one.values.is_empty() != answered)
            .map(|(at, _)| at + 1)
            .collect()
    };
    let told = json!({
        "report": reference,
        "name": entry.place.name,
        "today": today.to_string(),
        "questions_answered": numbered(true),
        "questions_the_person_answers": numbered(false),
        "next_step": "the person presses the button of the card, checks the answers and runs the report",
        "was_run": false,
    });
    let shown = ReportShown {
        id: entry.id,
        place: entry.place,
        questions,
    };
    Ok((told, Some(Shown::Report(Box::new(shown)))))
}

/// The questions with the answers given, or everything that is wrong with these.
fn filled(questions: Vec<ReportAsk>, answers: &[Answered]) -> Result<Vec<ReportFilled>, Refused> {
    let mut wrong = Vec::new();
    let mut values = vec![Vec::new(); questions.len()];
    for answer in answers {
        let at = answer.question.checked_sub(1);
        let place = at.and_then(|at| questions.get(at).zip(values.get_mut(at)));
        let done = match place {
            None => Err(json!({ "problem": "the report has no such question" })),
            Some((_, place)) if !place.is_empty() => {
                Err(json!({ "problem": "answered twice: give all its values at once" }))
            }
            Some(_) if answer.values.len() > MAX_ANSWERS => Err(explain(Mistake::TooMany {
                given: answer.values.len(),
            })),
            Some((ask, place)) => ask.fill(&answer.values).map(|given| *place = given),
        };
        if let Err(mut why) = done {
            if let Some(fields) = why.as_object_mut() {
                fields.insert("question".to_owned(), json!(answer.question));
            }
            wrong.push(why);
        }
    }
    if !wrong.is_empty() {
        return Err(Refused(json!({ "error": "answers", "wrong": wrong })));
    }
    let filled = questions.into_iter().zip(values);
    Ok(filled
        .map(|(ask, values)| ReportFilled {
            field: ask.field,
            title: ask.title,
            values,
        })
        .collect())
}
