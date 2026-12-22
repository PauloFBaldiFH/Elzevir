// SPDX-License-Identifier: GPL-3.0-or-later
//! The lines of a report as a person reads them (docs/specs/operations/reports.md, "Report
//! questions", item 9). The query already names the coded values of the library; what is left
//! is the names of the product, amounts, and days.

use elzevir_app::reports::definition::{Checked, Column, Measure, Measurement, Reach, Show};
use elzevir_app::reports::model::{Field, FixedList, Kind, Relation};
use elzevir_app::reports::run::ReportPage;
use elzevir_app::reports::studio::Cell;
use elzevir_domain::catalog::{AgentKind, IdentifierKind, Money, SubjectKind, WorkRelationKind};
use elzevir_web_templates::{I18n, ReportRunLines};

use crate::circulation::money;
use crate::record_fields::{agent_key, identifier_key, relation_key, subject_key};

/// Every value of a list of the product with its name.
pub(super) fn fixed(t: &I18n, list: FixedList) -> Vec<(i64, String)> {
    fn all<T: Copy>(
        kinds: &[T],
        code: fn(T) -> u8,
        name: impl Fn(T) -> String,
    ) -> Vec<(i64, String)> {
        kinds
            .iter()
            .map(|&kind| (code(kind).into(), name(kind)))
            .collect()
    }
    match list {
        FixedList::AgentKind => all(AgentKind::ALL, AgentKind::code, |kind| {
            t.get(agent_key(kind))
        }),
        FixedList::SubjectKind => all(SubjectKind::ALL, SubjectKind::code, |kind| {
            t.get(subject_key(kind))
        }),
        FixedList::IdentifierKind => all(IdentifierKind::ALL, IdentifierKind::code, |kind| {
            t.get(identifier_key(kind))
        }),
        FixedList::WorkRelationKind => all(WorkRelationKind::ALL, WorkRelationKind::code, |kind| {
            t.get(relation_key(kind))
        }),
        // Terms of the ontology, the same in every language.
        FixedList::IdentifierClass => all(IdentifierKind::ALL, IdentifierKind::code, |kind| {
            kind.bibframe_class().to_owned()
        }),
        FixedList::WorkRelationProperty => {
            all(WorkRelationKind::ALL, WorkRelationKind::code, |kind| {
                kind.bibframe_property().to_owned()
            })
        }
    }
}

/// The name of a field, after the relation that leads to it: an Item has two branches.
pub(super) fn heading(t: &I18n, through: Option<&Relation>, field: &Field) -> String {
    let name = t.get(field.label);
    match through {
        Some(relation) => format!("{} · {name}", t.get(relation.label)),
        None => name,
    }
}

/// What a column holds, which decides how its cells are written.
enum Holds {
    AsIs,
    Money,
    Mean,
    Day,
    YesNo,
    Named(Vec<(i64, String)>),
}

struct Heading {
    text: String,
    holds: Holds,
}

pub(super) fn shown(t: &I18n, report: &Checked, page: ReportPage) -> ReportRunLines {
    let headings: Vec<_> = match &report.definition().show {
        Show::Rows(rows) => rows.columns.iter().map(|column| field(t, column)).collect(),
        Show::Summary(summary) => (summary.groups.iter().map(|group| field(t, group)))
            .chain(summary.measures.iter().map(|of| measure(t, of)))
            .collect(),
    };
    let shown = page.lines.len() as u64;
    let count = match page.total {
        0 => t.get("studio-run-none"),
        total if total == shown => t.get_numbers("studio-run-all-lines", &[("total", total)]),
        total => t.get_numbers(
            "studio-run-first-lines",
            &[("shown", shown), ("total", total)],
        ),
    };
    let lines = page.lines.into_iter().map(|line| {
        line.into_iter()
            .zip(&headings)
            .map(|(cell, heading)| {
                cell.map_or_else(String::new, |cell| heading.holds.write(t, cell))
            })
            .collect()
    });
    ReportRunLines {
        count,
        lines: lines.collect(),
        headings: headings.into_iter().map(|heading| heading.text).collect(),
    }
}

fn field(t: &I18n, column: &Column<Reach>) -> Heading {
    let Column { field, title } = column;
    Heading {
        text: (title.clone())
            .unwrap_or_else(|| heading(t, field.steps.last().copied(), field.field)),
        holds: holds(t, field.field.kind),
    }
}

fn holds(t: &I18n, kind: Kind) -> Holds {
    match kind {
        // The query wrote the name of a coded value.
        Kind::Identifier | Kind::Number | Kind::Text | Kind::Coded(_) => Holds::AsIs,
        Kind::Money => Holds::Money,
        Kind::Date => Holds::Day,
        Kind::YesNo => Holds::YesNo,
        Kind::Fixed(list) => Holds::Named(fixed(t, list)),
    }
}

fn measure(t: &I18n, measure: &Measure<Reach>) -> Heading {
    let of = measure.of.field();
    let kind = of.field.kind;
    let (key, holds) = match measure.of {
        Measurement::Count(_) => ("studio-measure-count", Holds::AsIs),
        Measurement::Distinct(_) => ("studio-measure-distinct", Holds::AsIs),
        Measurement::Sum(_) => ("studio-measure-sum", holds(t, kind)),
        Measurement::Average(_) if kind == Kind::Money => ("studio-measure-mean", Holds::Money),
        Measurement::Average(_) => ("studio-measure-mean", Holds::Mean),
        Measurement::Least(_) => ("studio-measure-least", holds(t, kind)),
        Measurement::Greatest(_) => ("studio-measure-greatest", holds(t, kind)),
    };
    let text = measure.title.clone().unwrap_or_else(|| {
        let field = heading(t, of.steps.last().copied(), of.field);
        t.get_with(key, "field", &field)
    });
    Heading { text, holds }
}

fn decimal(t: &I18n, number: f64) -> String {
    format!("{number:.2}").replace('.', &t.get("money-decimal-separator"))
}

impl Holds {
    fn write(&self, t: &I18n, cell: Cell) -> String {
        match (self, cell) {
            (Self::Money, Cell::Integer(cents)) => money(t, Money(cents)),
            // The mean of amounts, to the cent.
            (Self::Money, Cell::Real(cents)) => match format!("{cents:.0}").parse() {
                Ok(cents) => money(t, Money(cents)),
                Err(_) => cents.to_string(),
            },
            (Self::Mean, Cell::Real(mean)) => decimal(t, mean),
            (Self::YesNo, Cell::Integer(0)) => t.get("choice-no"),
            (Self::YesNo, Cell::Integer(_)) => t.get("choice-yes"),
            (Self::Named(names), Cell::Integer(number)) => names
                .iter()
                .find(|(known, _)| *known == number)
                .map_or_else(|| number.to_string(), |(_, name)| name.clone()),
            // A day that is not one of the calendar is shown as it is written.
            (Self::Day, Cell::Text(day)) => match day.parse() {
                Ok(date) => crate::patrons::shown(t, date),
                Err(_) => day,
            },
            (_, cell) => cell.to_string(),
        }
    }
}
