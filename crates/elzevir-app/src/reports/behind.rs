// SPDX-License-Identifier: GPL-3.0-or-later
//! From a number of a summary to the rows that make it (docs/specs/operations/reports.md,
//! "From a number to its rows"). The rows are a report too: the same filter, with what the
//! line and the column of the number have in common.

use std::collections::BTreeSet;

use elzevir_domain::catalog::Money;

use super::compiler::{Bound, Given};
use super::definition::{
    By, Checked, Column, Condition, Definition, Filter, Flaw, Measure, Measurement, Operand, Order,
    Path, Question, Reach, ReadError, Rows, Show, Shown, Summary, Test,
};
use super::model::{EntityId, Exposure, Kind};
use crate::staff::Permission;

/// The value each group of a summary has in one of its lines, as it is stored.
pub type Key = Vec<Option<Bound>>;

/// One number of a summary.
#[derive(Debug, Clone, Copy)]
pub struct Number<'a> {
    /// The lines it is over: one, or for a total those it adds up. Empty for a total of every
    /// row the filter of the report lets in.
    pub lines: &'a [Key],
    /// The value of the field across it is under, unless it is of the whole line.
    pub across: Option<&'a Option<Bound>>,
    /// Which measure it is, from 0.
    pub measure: usize,
}

/// The report of the rows behind a number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Behind {
    /// The report. It asks what the summary asked of its rows, and then the personal values
    /// of a patron that tell its rows apart, so that none is written in it.
    pub definition: Definition,
    /// The answers to those last questions, by the name of each.
    pub answers: Vec<(String, Vec<Given>)>,
}

/// Why a number opens no report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Unlisted {
    /// It is of no line or measure of this summary.
    #[error("no such number in the report")]
    NoSuchNumber,
    /// Its line is of one instant or of a part of a cent, and a report is asked for days and
    /// cents.
    #[error("a line finer than a day or a cent cannot be asked for")]
    TooFine,
    /// Its line has a text where a day goes.
    #[error("a line of a text that is no day cannot be asked for")]
    NoDay,
    /// What tells its rows apart does not fit in a report.
    #[error("what tells the rows apart does not fit in a report")]
    TooMuch,
}

/// Whether the numbers of this summary can open their rows: not when its lines or columns are
/// of an instant each, or of an amount kept finer than the cent a report is asked for.
#[must_use]
pub fn opens(report: &Checked) -> bool {
    match &report.definition().show {
        Show::Rows(_) => false,
        Show::Summary(Summary { groups, across, .. }) => (groups.iter())
            .map(|group| &group.field)
            .chain(across)
            .all(|field| !matches!(field.kind(), Kind::Moment | Kind::Price)),
    }
}

/// The rows a number of this summary is made of, with the columns this account may see.
///
/// # Errors
/// Returns why there is no such report, or that `text` is none.
pub fn behind(
    text: &str,
    number: Number<'_>,
    may: &BTreeSet<Permission>,
) -> Result<Result<Behind, Unlisted>, ReadError> {
    let checked = Definition::read(text)?;
    let written: Definition = serde_json::from_str(text)?;
    Ok(rows_of(written, &checked, number, may))
}

fn rows_of(
    written: Definition,
    checked: &Checked,
    number: Number<'_>,
    may: &BTreeSet<Permission>,
) -> Result<Behind, Unlisted> {
    let (Show::Summary(summary), Show::Summary(found)) = (written.show, &checked.definition().show)
    else {
        return Err(Unlisted::NoSuchNumber);
    };
    let measured = (summary.measures.into_iter().zip(&found.measures))
        .nth(number.measure)
        .ok_or(Unlisted::NoSuchNumber)?;
    let mut asking = Asking {
        questions: written.questions,
        answers: Vec::new(),
    };
    let groups: Vec<_> = (summary.groups.iter())
        .map(|group| &group.field)
        .zip(found.groups.iter().map(|group| &group.field))
        .collect();
    let mut parts = match written.filter {
        Some(Filter::All(parts)) => parts,
        other => other.into_iter().collect(),
    };
    parts.extend(asking.lines(&groups, number.lines)?);
    if let Some(value) = number.across {
        let field =
            (summary.across.as_ref().zip(found.across.as_ref())).ok_or(Unlisted::NoSuchNumber)?;
        parts.push(asking.value(field, &[value])?);
    }
    let (Measure { of, .. }, Measure { of: read, .. }) = measured;
    if read.field().optional() {
        parts.push(is(of.field().clone(), Test::Present));
    }
    // What tells the rows apart, when they are not of one line or one column.
    let mut apart = Vec::new();
    if number.lines.len() != 1 {
        apart.extend(summary.groups);
    }
    if number.across.is_none() {
        apart.extend(summary.across.map(plain));
    }
    let mut definition = Definition {
        version: written.version,
        entity: written.entity,
        questions: asking.questions,
        show: shown(written.entity, apart, of, read, may),
        filter: match parts.len() {
            0 | 1 => parts.pop(),
            _ => Some(Filter::All(parts)),
        },
        limit: None,
    };
    // A question about the lines of the summary is not one about its rows.
    while let Err(flaw) = definition.clone().check() {
        let Flaw::UnusedQuestion(name) = flaw else {
            return Err(Unlisted::TooMuch);
        };
        definition
            .questions
            .retain(|question| question.name != name);
    }
    let text = serde_json::to_string(&definition).map_err(|_| Unlisted::TooMuch)?;
    if Definition::read(&text).is_err() {
        return Err(Unlisted::TooMuch);
    }
    Ok(Behind {
        definition,
        answers: asking.answers,
    })
}

/// What is asked by the report of the rows.
struct Asking {
    questions: Vec<Question>,
    answers: Vec<(String, Vec<Given>)>,
}

impl Asking {
    /// What the rows of these lines, and no others, have in their groups.
    fn lines(
        &mut self,
        groups: &[(&Path, &Reach)],
        lines: &[Key],
    ) -> Result<Vec<Filter>, Unlisted> {
        if lines.iter().any(|line| line.len() != groups.len()) {
            return Err(Unlisted::NoSuchNumber);
        }
        let one = |asking: &mut Self, line: &Key| {
            (groups.iter().zip(line))
                .map(|(group, value)| asking.value(*group, &[value]))
                .collect::<Result<Vec<_>, _>>()
        };
        match (groups, lines) {
            (_, []) | ([], _) => Ok(Vec::new()),
            (_, [line]) => one(self, line),
            ([group], lines) => {
                let values: Vec<_> = lines.iter().flatten().collect();
                Ok(vec![self.value(*group, &values)?])
            }
            (_, lines) => {
                let lines = (lines.iter())
                    .map(|line| Ok(Filter::All(one(self, line)?)))
                    .collect::<Result<_, _>>()?;
                Ok(vec![Filter::Any(lines)])
            }
        }
    }

    /// That a field has one of these values, or none where one of them is nothing.
    fn value(
        &mut self,
        (path, field): (&Path, &Reach),
        values: &[&Option<Bound>],
    ) -> Result<Filter, Unlisted> {
        let there: Vec<_> = values.iter().filter_map(|value| value.as_ref()).collect();
        let missing = || is(path.clone(), Test::Missing);
        if there.is_empty() {
            return Ok(missing());
        }
        let test = if field.each().any(|one| personal(one.field.exposure)) {
            let given = (there.iter())
                .map(|value| given(field.kind(), value))
                .collect::<Result<Vec<_>, _>>()?;
            let several = given.len() > 1;
            let name = self.ask(given);
            if several {
                Test::OneOfAnswers(name)
            } else {
                Test::Equal(Operand::Question(name))
            }
        } else {
            match (field.kind(), there.as_slice()) {
                (Kind::YesNo, [Bound::Integer(0)]) => Test::No,
                (Kind::YesNo, [_]) => Test::Yes,
                (kind, [value]) => Test::Equal(operand(given(kind, value)?)),
                (kind, values) => Test::OneOf(
                    (values.iter())
                        .map(|value| Ok(operand(given(kind, value)?)))
                        .collect::<Result<_, _>>()?,
                ),
            }
        };
        let test = is(path.clone(), test);
        Ok(if there.len() == values.len() {
            test
        } else {
            Filter::Any(vec![test, missing()])
        })
    }

    /// A question of its own for these values, and its name.
    fn ask(&mut self, given: Vec<Given>) -> String {
        let taken = |name: &String| self.questions.iter().any(|asked| asked.name == *name);
        let mut number = self.answers.len() + 1;
        let mut name = format!("row{number}");
        while taken(&name) {
            number += 1;
            name = format!("row{number}");
        }
        self.questions.push(Question {
            name: name.clone(),
            title: None,
        });
        self.answers.push((name.clone(), given));
        name
    }
}

const fn personal(exposure: Exposure) -> bool {
    matches!(exposure, Exposure::Personal(_))
}

const fn is(field: Path, is: Test) -> Filter {
    Filter::Where(Condition { field, is })
}

const fn plain(field: Path) -> Column {
    Column { field, title: None }
}

/// A value of a field of this type, as a person would give it.
fn given(kind: Kind, value: &Bound) -> Result<Given, Unlisted> {
    match (kind, value) {
        (Kind::Moment | Kind::Price, _) => Err(Unlisted::TooFine),
        (Kind::Date, Bound::Text(day)) => {
            (day.parse()).map(Given::Day).map_err(|_| Unlisted::NoDay)
        }
        (Kind::Text | Kind::CallNumber, Bound::Text(text)) => Ok(Given::Text(text.clone())),
        (Kind::Money, Bound::Integer(cents)) => Ok(Given::Amount(Money(*cents))),
        (
            Kind::Identifier | Kind::Number | Kind::YesNo | Kind::Coded(_) | Kind::Fixed(_),
            Bound::Integer(number),
        ) => Ok(Given::Number(*number)),
        _ => Err(Unlisted::NoSuchNumber),
    }
}

fn operand(given: Given) -> Operand {
    match given {
        Given::Text(text) => Operand::Text(text),
        Given::Number(number) => Operand::Number(number),
        Given::Day(day) => Operand::Day(day),
        Given::Amount(amount) => Operand::Amount(amount),
    }
}

/// One line for each row the number counts, adds up, or compares. A number of different values
/// has one line for each of them.
fn shown(
    entity: EntityId,
    mut columns: Vec<Column>,
    of: Measurement,
    read: &Measurement<Reach>,
    may: &BTreeSet<Permission>,
) -> Show {
    let measured = of.field().clone();
    let known = |of: EntityId, through: &str| {
        (known_by(of).iter())
            .map(|path| plain(Path(format!("{through}{path}"))))
            .filter(|column| sees(entity, &column.field, may))
            .collect::<Vec<_>>()
    };
    let add = |columns: &mut Vec<Column>, more: Vec<Column>| {
        for column in more {
            if !columns.iter().any(|one| one.field == column.field) {
                columns.push(column);
            }
        }
    };
    let own = measured.0 == "id";
    if let (Measurement::Distinct(_), false) = (&of, own) {
        let mut groups = vec![plain(measured.clone())];
        // The number of a row says little without its name, which has one line all the same.
        if let (Some(through), Some(row)) = (measured.0.strip_suffix("id"), read.field().row()) {
            add(&mut groups, known(row, through));
        }
        return Show::Summary(Summary {
            groups,
            across: None,
            measures: vec![Measure {
                of: Measurement::Count(measured),
                share: false,
                title: None,
            }],
            order: Vec::new(),
            keep: None,
            totals: false,
            chart: None,
        });
    }
    add(&mut columns, known(entity, ""));
    if !own {
        add(&mut columns, vec![plain(measured.clone())]);
    }
    let place = columns.iter().position(|column| column.field == measured);
    let order = match of {
        Measurement::Least(field) => vec![(field, false)],
        Measurement::Greatest(field) => vec![(field, true)],
        _ => Vec::new(),
    };
    Show::Rows(Rows {
        totals: match read {
            Measurement::Sum(_) => place.map(|at| at + 1).into_iter().collect(),
            _ => Vec::new(),
        },
        columns: columns.into_iter().map(Shown::Field).collect(),
        order: (order.into_iter())
            .map(|(field, descending)| Order {
                by: By::Field(field),
                descending,
            })
            .collect(),
    })
}

impl Reach {
    /// The entity this is the number of a row of, when it is one that a relation leads to.
    fn row(&self) -> Option<EntityId> {
        let last = self.steps.last()?;
        (self.fallback.is_none() && self.field.kind == Kind::Identifier).then_some(last.target)
    }
}

/// Whether the account may have this column.
fn sees(entity: EntityId, path: &Path, may: &BTreeSet<Permission>) -> bool {
    let mut at = entity;
    let mut names = path.0.split('.').peekable();
    while let Some(name) = names.next() {
        if names.peek().is_none() {
            let field = at.entity().field(name);
            return field.is_some_and(|field| match field.exposure {
                Exposure::Open => true,
                Exposure::Restricted(needed) | Exposure::Personal(needed) => may.contains(&needed),
            });
        }
        let Some(relation) = at.entity().relation(name) else {
            return false;
        };
        at = relation.target;
        let needs = at.entity().needs;
        if !needs.is_empty() && !needs.iter().any(|one| may.contains(one)) {
            return false;
        }
    }
    false
}

/// What a checkout, a return, a renewal, or an in-house use is known by.
const MOVEMENT: &[&str] = &[
    "kind",
    "happened_at",
    "item.barcode",
    "item.instance.title",
    "patron.name",
    "branch.name",
];

/// What an exception of the desk is known by.
const DESK_EXCEPTION: &[&str] = &[
    "kind",
    "opened_at",
    "reason",
    "item.barcode",
    "item.instance.title",
    "branch.name",
];

/// What a loan is known by.
const LOAN: &[&str] = &[
    "patron.name",
    "item.barcode",
    "item.instance.title",
    "issued_on",
    "due_on",
    "returned_on",
    "branch.name",
];

/// What an Item set aside for a course is known by.
const COURSE_ITEM: &[&str] = &[
    "item.barcode",
    "item.instance.title",
    "period.course",
    "period.term",
    "policy",
    "location",
];

/// What a request between libraries is known by.
const INTERLIBRARY_REQUEST: &[&str] = &[
    "id",
    "direction",
    "title",
    "partner.name",
    "state",
    "asked_on",
    "branch.name",
];

/// What the asking of one partner is known by.
const INTERLIBRARY_ASK: &[&str] = &[
    "request.id",
    "request.title",
    "partner.name",
    "asked_on",
    "answered_on",
    "accepted",
];

/// What a copy of an article is known by.
const ARTICLE_COPY: &[&str] = &[
    "id",
    "record",
    "title",
    "state",
    "format",
    "asked_on",
    "branch.name",
];

/// What a person knows a row by, in the order it is shown.
const fn known_by(entity: EntityId) -> &'static [&'static str] {
    match entity {
        EntityId::Item => &[
            "barcode",
            "instance.title",
            "call_number",
            "home_branch.name",
            "location",
        ],
        EntityId::Instance => &[
            "title",
            "work.primary_agent.heading",
            "publisher",
            "publication_date",
            "isbn",
        ],
        EntityId::Work => &["title", "primary_agent.heading", "classification"],
        EntityId::Hub => &["title", "work_count"],
        EntityId::Agent | EntityId::Subject => &["heading", "kind"],
        EntityId::Contribution => &["work.title", "agent.heading", "role"],
        EntityId::WorkSubject => &["work.title", "subject.heading"],
        EntityId::WorkLanguage => &["work.title", "language"],
        EntityId::WorkRelation => &["work.title", "kind", "related_work.title"],
        EntityId::Identifier => &["instance.title", "kind", "value"],
        EntityId::Branch | EntityId::PatronCategory => &["name"],
        EntityId::Loan => LOAN,
        EntityId::Patron => &["name", "card_number", "category", "branch.name"],
        EntityId::Hold => &[
            "patron.name",
            "instance.title",
            "item.barcode",
            "standing",
            "placed_on",
            "pickup_branch.name",
        ],
        EntityId::AccountLine => &[
            "patron.name",
            "kind",
            "amount",
            "outstanding",
            "created_on",
            "item.barcode",
        ],
        EntityId::Transfer => &[
            "item.barcode",
            "item.instance.title",
            "from_branch.name",
            "to_branch.name",
            "sent_on",
            "arrived_on",
        ],
        EntityId::Notice => &[
            "patron.name",
            "kind",
            "channel",
            "state",
            "queued_on",
            "sent_on",
        ],
        EntityId::Subscription => &[
            "instance.title",
            "branch.name",
            "starts_on",
            "ends_on",
            "closed",
        ],
        EntityId::SerialIssue => &[
            "subscription.instance.title",
            "planned_on",
            "published_on",
            "state",
            "subscription.branch.name",
        ],
        EntityId::Vendor => &["name", "active"],
        EntityId::Budget => &["description", "first_day", "last_day", "total"],
        EntityId::Fund => &["code", "name", "budget.description", "allocated_amount"],
        EntityId::Basket => &["name", "vendor.name", "created_on", "closed_on"],
        EntityId::OrderLine => &[
            "instance.title",
            "basket.name",
            "basket.vendor.name",
            "status",
            "quantity",
            "fund.name",
        ],
        EntityId::Invoice => &["number", "vendor.name", "billed_on", "closed"],
        EntityId::Suggestion => &["title", "author", "status", "suggested_on", "branch.name"],
        EntityId::CoursePeriod => &["course", "number", "term", "first_day", "last_day"],
        EntityId::CourseItem => COURSE_ITEM,
        EntityId::CourseEntry => &["title", "period.course", "period.term", "complementary"],
        EntityId::InterlibraryRequest => INTERLIBRARY_REQUEST,
        EntityId::InterlibraryAsk => INTERLIBRARY_ASK,
        EntityId::PartnerLibrary => &["name", "code", "in_use"],
        EntityId::ArticleCopy => ARTICLE_COPY,
        EntityId::Movement => MOVEMENT,
        EntityId::DeskException => DESK_EXCEPTION,
        EntityId::OpacSignIns => &["day", "branch.name", "category", "sign_ins"],
        EntityId::PatronFieldValue | EntityId::PatronSensitiveValue => {
            &["patron.name", "field", "value"]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_row_is_known_by_is_in_the_model() {
        for entity in EntityId::ALL {
            let may = BTreeSet::from(Permission::ALL);
            for path in known_by(entity) {
                assert!(sees(entity, &Path((*path).into()), &may), "{path}");
            }
        }
    }

    #[test]
    fn a_patron_is_named_only_to_who_may_see_one() {
        let text = r#"{"version":2,"entity":"loan","show":{"summary":{
            "groups":[{"field":"branch.id"}],"measures":[{"of":{"count":"id"}}]}}}"#;
        let line = [vec![Some(Bound::Integer(3))]];
        let number = Number {
            lines: &line,
            across: None,
            measure: 0,
        };
        let written = |may: &BTreeSet<Permission>| {
            let behind = behind(text, number, may).unwrap().unwrap();
            serde_json::to_string(&behind.definition).unwrap()
        };
        assert!(!written(&BTreeSet::from([Permission::OperateDesk])).contains("patron"));
        assert!(written(&BTreeSet::from(Permission::ALL)).contains("patron.name"));
    }

    #[test]
    fn the_name_of_a_patron_is_an_answer_and_not_in_the_report() {
        let text = r#"{"version":2,"entity":"loan","questions":[{"name":"least"}],
            "show":{"summary":{"groups":[{"field":"patron.name"}],
                "measures":[{"of":{"count":"id"}}],
                "keep":{"where":{"field":{"count":"id"},"is":{"at_least":{"question":"least"}}}}}}}"#;
        let line = [vec![Some(Bound::Text("Lovelace, Ada".into()))]];
        let number = Number {
            lines: &line,
            across: None,
            measure: 0,
        };
        let may = BTreeSet::from(Permission::ALL);
        let behind = behind(text, number, &may).unwrap().unwrap();
        let written = serde_json::to_string(&behind.definition).unwrap();
        assert!(!written.contains("Lovelace") && !written.contains("least"));
        let given = vec![Given::Text("Lovelace, Ada".into())];
        assert_eq!(behind.answers, [("row1".to_owned(), given)]);
    }
}
