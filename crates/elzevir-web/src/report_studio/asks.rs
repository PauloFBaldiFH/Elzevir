// SPDX-License-Identifier: GPL-3.0-or-later
//! How the author of a statement writes the questions it asks
//! (docs/specs/operations/reports.md, "Questions in SQL").

use elzevir_app::reports::compiler::Published;
use elzevir_app::reports::definition::MAX_QUESTIONS;
use elzevir_app::reports::sql::{BadQuestion, Listed, Query, Question, Takes, Wrong, lists};
use elzevir_web_templates::{I18n, SqlAsk};

use super::questions::{Typed, values};

/// The answers that are typed: the value of the form, what it is, and its words.
const TYPED: [(&str, Takes, &str); 4] = [
    ("text", Takes::Text, "studio-sql-ask-text"),
    ("number", Takes::Number, "studio-sql-ask-number"),
    ("day", Takes::Day, "studio-sql-ask-day"),
    ("amount", Takes::Amount, "studio-sql-ask-amount"),
];

/// The questions of the form, in their order. A row with no name asks nothing.
pub(super) fn read(typed: &Typed) -> Vec<Question> {
    let [titles, answers, many] =
        ["ask.title", "ask.answer", "ask.many"].map(|field| values(typed, field));
    (values(typed, "ask.name").zip(titles))
        .zip(answers.zip(many))
        .map(|((name, title), (answer, many))| Question {
            name: name.trim().to_owned(),
            title: Some(title.trim().to_owned()).filter(|title| !title.is_empty()),
            answer: (TYPED.iter())
                .find(|(value, ..)| *value == answer)
                .map_or_else(
                    || Takes::Choice(answer.to_owned()),
                    |(_, takes, _)| takes.clone(),
                ),
            several: many == "true",
        })
        .filter(|question| !question.name.is_empty() || question.title.is_some())
        .collect()
}

fn value(takes: &Takes) -> &str {
    match takes {
        Takes::Choice(column) => column,
        typed => (TYPED.iter())
            .find(|(_, takes, _)| takes == typed)
            .map_or("text", |(value, ..)| value),
    }
}

/// A row for each question, and one more to fill in while another fits.
pub(super) fn rows(questions: &[Question]) -> Vec<SqlAsk> {
    let blank = (questions.len() < MAX_QUESTIONS).then(|| SqlAsk {
        name: String::new(),
        title: String::new(),
        answer: "text".into(),
        several: false,
    });
    (questions.iter())
        .map(|question| SqlAsk {
            name: question.name.clone(),
            title: question.title.clone().unwrap_or_default(),
            answer: value(&question.answer).to_owned(),
            several: question.several,
        })
        .chain(blank)
        .collect()
}

/// What an answer that is typed can be.
pub(super) fn typed(t: &I18n) -> Vec<(&'static str, String)> {
    TYPED
        .iter()
        .map(|&(value, _, words)| (value, t.get(words)))
        .collect()
}

/// The lists of the columns this account can read, each by one column, and those the questions
/// have already.
pub(super) fn offered(
    t: &I18n,
    published: &[Published],
    questions: &[Question],
) -> Vec<(String, String)> {
    let asked = |listed: &Listed| {
        let column = listed.column();
        (questions.iter()).any(|question| value(&question.answer) == column)
    };
    let open = |listed: &Listed| {
        (published.iter()).any(|relation| {
            relation.entity == listed.entity && relation.columns.contains(&listed.field.name)
        })
    };
    let mut kept: Vec<Listed> = lists().filter(asked).collect();
    for listed in lists().filter(open) {
        if kept.iter().all(|earlier| earlier.choice != listed.choice) {
            kept.push(listed);
        }
    }
    let mut lists: Vec<_> = (kept.iter())
        .map(|listed| (listed.column(), words(t, listed)))
        .collect();
    lists.sort_by_cached_key(|(_, words)| elzevir_app::reports::search_text(words));
    lists
}

/// What the values of a list are.
fn words(t: &I18n, listed: &Listed) -> String {
    let entity = t.get(listed.entity.entity().label);
    // A branch is picked by its name, although its number is what the statement reads.
    if listed.field.name == "id" {
        return entity;
    }
    format!("{entity} · {}", t.get(listed.field.label))
}

/// Each question as the History shows it: how the statement writes it, its words, and what it
/// takes.
pub(super) fn described(t: &I18n, query: &Query) -> Vec<(String, Option<String>, String)> {
    let takes = |question: &Question| {
        let answer = match &question.answer {
            Takes::Choice(column) => lists()
                .find(|listed| listed.column() == *column)
                .map_or_else(|| column.clone(), |listed| words(t, &listed)),
            typed => (TYPED.iter())
                .find(|(_, takes, _)| takes == typed)
                .map_or_else(String::new, |(_, _, words)| t.get(words)),
        };
        if question.several {
            format!("{answer} · {}", t.get("studio-sql-ask-several"))
        } else {
            answer
        }
    };
    (query.questions.iter())
        .map(|question| {
            let name = if question.several {
                question.name.clone()
            } else {
                format!(":{}", question.name)
            };
            (name, question.title.clone(), takes(question))
        })
        .collect()
}

/// What is wrong with a question as its author wrote it.
pub(super) fn mistake(t: &I18n, wrong: &BadQuestion) -> String {
    match wrong {
        BadQuestion::TooMany => {
            let most = u64::try_from(MAX_QUESTIONS).unwrap_or(u64::MAX);
            t.get_numbers("studio-sql-ask-too-many", &[("most", most)])
        }
        BadQuestion::Name(name) if name.is_empty() => t.get("studio-sql-ask-no-name"),
        BadQuestion::Name(name) => t.get_with("studio-sql-ask-bad-name", "name", name),
        BadQuestion::Taken(name) => t.get_with("studio-sql-ask-taken", "name", name),
        BadQuestion::Repeated(name) => t.get_with("studio-sql-ask-repeated", "name", name),
        BadQuestion::Title(_) => t.get("studio-sql-ask-bad-title"),
        BadQuestion::List(column) => t.get_with("studio-sql-ask-no-list", "name", column),
    }
}

/// When a statement is wrong for how it writes a question, what to change. One that nothing
/// asks yet is added to the questions.
pub(super) fn explain(t: &I18n, query: &mut Query, what: &Wrong) -> Option<String> {
    let several = |name: &str| {
        (query.questions.iter())
            .find(|question| question.name == name)
            .map(|question| question.several)
    };
    let (key, name) = match what {
        Wrong::Parameter(parameter) => {
            let name = parameter.strip_prefix(':')?;
            match several(name) {
                Some(_) => ("studio-sql-ask-is-several", name),
                None => ("studio-sql-ask-added", name),
            }
        }
        Wrong::Relation(name) if several(name) == Some(false) => ("studio-sql-ask-is-one", &**name),
        _ => return None,
    };
    if key == "studio-sql-ask-added" {
        let mut asking = query.clone();
        asking.questions.push(Question {
            name: name.to_owned(),
            title: None,
            answer: Takes::Text,
            several: false,
        });
        // A name that no question can have is refused as it is.
        asking.check().ok()?;
        *query = asking;
    }
    Some(t.get_with(key, "name", name))
}
