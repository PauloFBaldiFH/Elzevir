// SPDX-License-Identifier: GPL-3.0-or-later
//! What a field is in a statement: its value, when it has one, and what is shown.

use elzevir_domain::catalog::{IdentifierKind, WorkRelationKind};

use super::charges::CENT;
use super::joins::{Builder, From, Reached, rows};
use super::text::{MAIN_CLASS, TextOrder, YEAR};
use super::{Statement, described};
use crate::reports::definition::Reach;
use crate::reports::model::{
    AnswerOf, CodeList, DayPart, EntryOf, Exposure, Field, FixedList, Kind, Pick, Rows, Source,
    Stored,
};

/// A field as expressions. An expression is NULL when the row is not there.
pub(super) struct FieldSql {
    /// What is compared: text, a day, or a number.
    pub(super) value: String,
    /// True when the row has a value.
    pub(super) present: String,
    /// What must hold for `value` to be one, when being NULL does not say it already.
    pub(super) guard: Option<String>,
    /// How its values are ordered, when they are texts.
    pub(super) text: Option<TextOrder>,
    /// What it is compared by, when that is not its value: the day of a moment, the cents of a
    /// price.
    pub(super) beside: Option<String>,
    /// The name shown for a coded value.
    name: Option<String>,
    /// What is read of a day.
    pub(super) part: Option<DayPart>,
}

impl FieldSql {
    pub(super) fn plain(value: String) -> Self {
        Self {
            present: format!("{value} IS NOT NULL"),
            value,
            guard: None,
            text: None,
            name: None,
            beside: None,
            part: None,
        }
    }

    /// An amount in millionths, compared to the cent, as it is shown.
    pub(super) fn price(value: String) -> Self {
        Self {
            beside: Some(format!("CAST(round({value} / {CENT}.0) AS INTEGER)")),
            ..Self::plain(value)
        }
    }

    /// A text that is never empty: it is there or it is not.
    fn text(value: String) -> Self {
        Self {
            text: Some(TextOrder::Filed),
            ..Self::plain(value)
        }
    }

    /// A value that is one only when `guard` holds.
    fn guarded(value: String, guard: String) -> Self {
        Self {
            value,
            present: guard.clone(),
            guard: Some(guard),
            text: None,
            name: None,
            beside: None,
            part: None,
        }
    }

    /// A value worked out for a row, which would answer for one that is not there as well.
    fn of_row(value: String, row: &Reached) -> Self {
        if row.optional {
            Self::guarded(value, format!("{} IS NOT NULL", row.key()))
        } else {
            Self::plain(value)
        }
    }

    /// The value when there is one: what puts rows in the same group, and what is counted.
    pub(super) fn held(&self) -> String {
        self.when(&self.present, &self.value)
    }

    /// The value when it can be compared: what is added up, or is the least.
    pub(super) fn compared(&self) -> String {
        self.when(self.guard.as_ref().unwrap_or(&self.present), &self.value)
    }

    /// The cell of a column.
    pub(super) fn shown(&self) -> String {
        self.when(&self.present, self.name.as_ref().unwrap_or(&self.value))
    }

    /// What sorts the cells of a column.
    pub(super) fn sorted(&self) -> String {
        let order = match &self.name {
            Some(_) => Some(TextOrder::Filed),
            None => self.text,
        };
        order.map_or_else(
            || self.shown(),
            |order| {
                let shown = self.name.as_ref().unwrap_or(&self.value);
                self.when(&self.present, &order.of(shown))
            },
        )
    }

    /// A part of this day. A text that is no day of the calendar has none.
    fn part(&self, part: DayPart) -> Self {
        let day = self.compared();
        let number = |sign: &str| format!("CAST(strftime('{sign}', {day}) AS INTEGER)");
        Self {
            part: Some(part),
            ..Self::plain(match part {
                DayPart::Year => number("%Y"),
                DayPart::Month => format!("date({day}, 'start of month')"),
                // The first Sunday from six days before is the last one up to the day.
                DayPart::Week => format!("date({day}, '-6 days', 'weekday 0')"),
                DayPart::MonthOfYear => number("%m"),
                DayPart::DayOfMonth => number("%d"),
                DayPart::Weekday => number("%w"),
            })
        }
    }

    /// This value, or that of `next` for a row that has none. Both are of one type.
    fn or(self, next: &Self) -> Self {
        let present = &self.present;
        let either =
            |this: &str, next: &str| format!("CASE WHEN {present} THEN {this} ELSE {next} END");
        let guard = match (&self.guard, &next.guard) {
            (None, None) => None,
            (Some(this), Some(other)) if this == present && *other == next.present => {
                Some(format!("({this} OR {other})"))
            }
            (this, other) => {
                let holds =
                    |guard: &Option<String>| guard.clone().unwrap_or_else(|| "1".to_owned());
                Some(either(&holds(this), &holds(other)))
            }
        };
        Self {
            value: either(&self.value, &next.value),
            present: format!("({present} OR {})", next.present),
            guard,
            text: self.text,
            beside: (self.beside.as_ref())
                .zip(next.beside.as_ref())
                .map(|(this, next)| either(this, next)),
            name: self
                .name
                .as_ref()
                .zip(next.name.as_ref())
                .map(|(this, next)| either(this, next)),
            part: self.part,
        }
    }

    fn when(&self, condition: &str, what: &str) -> String {
        if self.guard.is_some() {
            format!("CASE WHEN {condition} THEN {what} END")
        } else {
            what.to_owned()
        }
    }
}

impl Builder<'_> {
    /// The field, or what is read instead of it in a row with no value there.
    pub(super) fn field(&mut self, from: &mut From, reach: &Reach) -> FieldSql {
        let mut field = self.one(from, reach);
        if let Some(part) = reach.part {
            field = field.part(part);
        }
        match &reach.fallback {
            Some(next) => field.or(&self.field(from, next)),
            None => field,
        }
    }

    fn one(&mut self, from: &mut From, reach: &Reach) -> FieldSql {
        self.expose(reach.field);
        let row = self.follow(from, &reach.steps);
        self.trace(from, &row, reach.field);
        self.of_row(&row, reach.field)
    }

    /// A field of the entity these rows are of.
    pub(super) fn plain_field(&mut self, from: &mut From, field: &'static Field) -> FieldSql {
        self.expose(field);
        let row = self.follow(from, &[]);
        self.of_row(&row, field)
    }

    fn of_row(&mut self, row: &Reached, field: &'static Field) -> FieldSql {
        let kind = field.kind;
        let of = |column: &str| format!("{}.{column}", row.alias);
        let column = match field.source {
            Source::Column(column) => of(column),
            Source::Name(surname, preferred, first) => person([surname, preferred, first].map(of)),
            Source::Answer(answer) => self.answer(row, answer),
            Source::Set(column) => {
                let value = format!("({} IS NOT NULL)", of(column));
                return FieldSql::of_row(value, row);
            }
            Source::Rows(rows) => {
                let value = self.rows(row, rows, kind);
                return FieldSql::of_row(value, row);
            }
            Source::First => return FieldSql::plain(self.first(row)),
            Source::Year(column) => {
                let (year, _) = YEAR;
                return FieldSql::plain(format!("{year}({}.{column})", row.alias));
            }
            Source::MainClass(column) => {
                let (class, _) = MAIN_CLASS;
                return FieldSql::plain(format!("{class}({}.{column})", row.alias));
            }
            Source::Clock(column) => return clock(&format!("{}.{column}", row.alias), kind),
            Source::Entry(entry) => return FieldSql::text(self.entry(row, entry)),
            Source::Content => return FieldSql::plain(described::content(row)),
            Source::Carrier => return FieldSql::plain(described::carrier(row)),
            Source::Thesis => {
                let value = described::thesis(&row.key());
                return FieldSql::of_row(value, row);
            }
            Source::Note(of) => return FieldSql::text(described::note(row, of)),
            Source::Charged(charge) => {
                let value = self.charged(row, charge);
                return if row.optional {
                    let known = format!("{} IS NOT NULL", row.key());
                    FieldSql {
                        beside: FieldSql::price(value.clone()).beside,
                        ..FieldSql::guarded(value, known)
                    }
                } else {
                    FieldSql::price(value)
                };
            }
            Source::Granted => {
                let value = self.granted(&row.key());
                return FieldSql::of_row(value, row);
            }
            Source::Overdue => {
                let value = self.overdue(row, kind);
                return FieldSql::of_row(value, row);
            }
        };
        // Whatever the anonymization left in the column, such as the number that took the place
        // of the card, is not data of the person.
        let column = match (field.exposure, row.entity.erased) {
            (Exposure::Personal(_), Some(erased)) => {
                format!("CASE WHEN {} IS NULL THEN {column} END", of(erased))
            }
            _ => column,
        };
        match kind {
            Kind::Identifier | Kind::Number | Kind::Money | Kind::Moment => FieldSql::plain(column),
            Kind::Price => FieldSql::price(column),
            Kind::YesNo => FieldSql::plain(format!("({column} <> 0)")),
            Kind::Text | Kind::CallNumber => {
                let filled = format!("{column} <> ''");
                FieldSql {
                    text: Some(if kind == Kind::Text {
                        TextOrder::Filed
                    } else {
                        TextOrder::Shelf
                    }),
                    ..FieldSql::guarded(column, filled)
                }
            }
            // Shown as it is written, and compared only when it is a day of the calendar.
            Kind::Date => FieldSql {
                present: format!("{column} <> ''"),
                guard: Some(format!("date({column}) = {column}")),
                value: column,
                text: None,
                name: None,
                beside: None,
                part: None,
            },
            Kind::Coded(list) => self.coded(column, list),
            Kind::Fixed(list) => match terms(list) {
                Some(known) => {
                    let known = format!("{column} IN ({known})");
                    FieldSql::guarded(column, known)
                }
                None => FieldSql::plain(column),
            },
        }
    }

    /// What was typed, or the name of what was picked.
    fn answer(&mut self, row: &Reached, answer: AnswerOf) -> String {
        let choice = self.alias();
        format!(
            "coalesce({row}.{}, (SELECT {choice}.{} FROM {} {choice} WHERE {choice}.id = {row}.{}))",
            answer.typed,
            answer.label,
            answer.table,
            answer.picked,
            row = row.alias,
        )
    }

    /// Whether a loan is overdue on the day of the run, or by how many days it is or was.
    fn overdue(&mut self, row: &Reached, kind: Kind) -> String {
        let alias = &row.alias;
        let today = self.day_of_run();
        let due = format!("substr({alias}.due, 1, 10)");
        if kind == Kind::YesNo {
            // First whether it is out, so that the history is not read for what it cannot have.
            return format!("({alias}.open <> 0 AND {due} < {today})");
        }
        let back = format!("coalesce(substr({alias}.returned_at, 1, 10), {today})");
        format!("max(CAST(julianday({back}) - julianday({due}) AS INTEGER), 0)")
    }

    /// Whether no entry of the same list comes before this one.
    fn first(&mut self, row: &Reached) -> String {
        let earlier = self.alias();
        let Reached { entity, alias, .. } = row;
        let same: Vec<_> = entity
            .key
            .iter()
            .enumerate()
            .map(|(at, column)| {
                let with = if at + 1 == entity.key.len() { "<" } else { "=" };
                format!("{earlier}.{column} {with} {alias}.{column}")
            })
            .collect();
        let same: Vec<_> = same
            .into_iter()
            .chain(self.scope(entity, &earlier))
            .collect();
        format!(
            "(NOT EXISTS (SELECT 1 FROM {} {earlier} WHERE {}))",
            rows(entity, None),
            same.join(" AND ")
        )
    }

    fn coded(&mut self, column: String, list: CodeList) -> FieldSql {
        let names = self.alias();
        let CodeList {
            table, key, label, ..
        } = list;
        let only = only(list, &names).map_or_else(String::new, |only| format!(" AND {only}"));
        let name = format!(
            "SELECT {names}.{label} FROM {table} {names} WHERE {names}.{key} = {column}{only}"
        );
        if let Some(pattern) = list.like {
            let name = format!("({name} AND {names}.{label} GLOB '{pattern}')");
            return FieldSql {
                present: format!("{name} IS NOT NULL"),
                guard: Some(format!("{name} IS NOT NULL")),
                value: column,
                text: None,
                name: Some(name),
                beside: None,
                part: None,
            };
        }
        // A number the library has not named yet is shown as itself, not as nothing.
        let name = Some(format!("coalesce(({name}), {column})"));
        if list.zero_is_missing {
            let set = format!("{column} <> 0");
            FieldSql {
                name,
                ..FieldSql::guarded(column, set)
            }
        } else {
            FieldSql {
                name,
                ..FieldSql::plain(column)
            }
        }
    }

    /// What the first entry of its kind in a list of this row says.
    fn entry(&mut self, row: &Reached, entry: EntryOf) -> String {
        let EntryOf {
            list,
            kind,
            is,
            value,
        } = entry;
        // The test of the model finds the list and both fields.
        let Some(many) = row.entity.many(list) else {
            return "NULL".to_owned();
        };
        let list = many.target.entity();
        let alias = self.alias();
        let scope =
            (self.scope(list, &alias)).map_or_else(String::new, |scope| format!(" AND {scope}"));
        let order: Vec<_> = (list.key.iter())
            .map(|column| format!("{alias}.{column}"))
            .collect();
        format!(
            "nullif((SELECT {alias}.{value} FROM {} {alias} WHERE {alias}.{} = {} \
             AND {alias}.{kind} = {is}{scope} ORDER BY {} LIMIT 1), '')",
            rows(list, None),
            many.column,
            row.key(),
            order.join(", ")
        )
    }

    /// The rows of another entity that belong to this one: how many, or whether there is any.
    fn rows(&mut self, row: &Reached, rows: Rows, kind: Kind) -> String {
        let mut tables = Vec::new();
        let mut links = Vec::new();
        let mut entity = row.entity;
        let mut last = row.key();
        for name in rows.through {
            // The test of the model follows every declared count to its end.
            let Some(many) = entity.many(name) else { break };
            entity = many.target.entity();
            let table = match entity.stored {
                Stored::Table(table) => table,
                Stored::Arms(arms) => {
                    let counted: Vec<_> = arms
                        .iter()
                        // One that has none of the rows that count is not read.
                        .filter(|arm| rows.only.is_none_or(|only| arm.column(only) != Some("0")))
                        .map(|arm| {
                            let alias = self.alias();
                            let mut tables = tables.clone();
                            let mut links = links.clone();
                            tables.push(format!("{} {alias}", arm.table));
                            links.push(format!("{alias}.{} = {last}", many.column));
                            counted(kind, &tables, &links)
                        })
                        .collect();
                    let with = if kind == Kind::YesNo { " OR " } else { " + " };
                    return format!("({})", counted.join(with));
                }
            };
            let alias = self.alias();
            tables.push(format!("{table} {alias}"));
            links.push(format!("{alias}.{} = {last}", many.column));
            if !rows.whole {
                links.extend(self.scope(entity, &alias));
            }
            last = format!("{alias}.{}", entity.identifier());
            if let (Some(only), true) = (rows.only, rows.through.last() == Some(name))
                && let Some(Source::Column(column)) = entity.field(only).map(|field| field.source)
            {
                links.push(format!("{alias}.{column} <> 0"));
            }
        }
        counted(kind, &tables, &links)
    }
}

/// The name of a person, from the surname, the name they prefer, and the first name.
fn person([surname, preferred, first]: [String; 3]) -> String {
    format!("{surname} || coalesce(', ' || nullif(coalesce({preferred}, {first}), ''), '')")
}

/// How many rows of these tables are linked so, or whether there is any.
fn counted(kind: Kind, tables: &[String], links: &[String]) -> String {
    let (tables, belongs) = (tables.join(" JOIN "), links.join(" AND "));
    if kind == Kind::YesNo {
        format!("(EXISTS (SELECT 1 FROM {tables} WHERE {belongs}))")
    } else {
        format!("(SELECT count(*) FROM {tables} WHERE {belongs})")
    }
}

/// What a column that holds a moment says: its day, its hour, or both to the second. It is
/// written with the offset of the library's clock then, so its own digits are the time there.
fn clock(column: &str, kind: Kind) -> FieldSql {
    let day = format!("substr({column}, 1, 10)");
    match kind {
        Kind::Moment => FieldSql {
            beside: Some(day),
            ..FieldSql::plain(format!("substr({column}, 1, 19)"))
        },
        Kind::Number => FieldSql::plain(format!("CAST(substr({column}, 12, 2) AS INTEGER)")),
        _ => FieldSql::plain(day),
    }
}

/// Every value of a list of the library with its name, but a name a field shows as missing.
#[must_use]
pub fn names(list: CodeList) -> Statement {
    let CodeList {
        table, key, label, ..
    } = list;
    let conditions: Vec<_> = only(list, "n")
        .into_iter()
        .chain((list.like).map(|pattern| format!("n.{label} GLOB '{pattern}'")))
        .collect();
    let mut sql = format!("SELECT n.{key}, n.{label} FROM {table} n");
    if !conditions.is_empty() {
        sql = format!("{sql} WHERE {}", conditions.join(" AND "));
    }
    Statement {
        sql,
        values: Vec::new(),
    }
}

/// What picks this list out of its table, read as `names`.
fn only(list: CodeList, names: &str) -> Option<String> {
    list.only.map(|(which, value)| match value {
        Pick::Text(value) => format!("{names}.{which} = '{value}'"),
        Pick::Number(value) => format!("{names}.{which} = {value}"),
    })
}

/// The numbers of a list that have a term of BIBFRAME, for the lists that show it.
fn terms(list: FixedList) -> Option<String> {
    let known: fn(u8) -> bool = match list {
        FixedList::IdentifierClass => |code| IdentifierKind::from_code(code).is_some(),
        FixedList::WorkRelationProperty => |code| WorkRelationKind::from_code(code).is_some(),
        FixedList::AgentKind
        | FixedList::SubjectKind
        | FixedList::IdentifierKind
        | FixedList::WorkRelationKind
        | FixedList::ContentKind
        | FixedList::CarrierKind
        | FixedList::MovementKind
        | FixedList::RenewalChannel
        | FixedList::HoldStanding
        | FixedList::HoldChannel
        | FixedList::AccountLineKind
        | FixedList::TransferWhy
        | FixedList::NoticeKind
        | FixedList::NoticeChannel
        | FixedList::NoticeState
        | FixedList::IssueState
        | FixedList::LineStatus
        | FixedList::SuggestionStatus
        | FixedList::RequestDirection
        | FixedList::RequestKind
        | FixedList::RequestState
        | FixedList::CopyState
        | FixedList::CopyFormat
        | FixedList::Weekday
        | FixedList::MonthOfYear
        | FixedList::MainClass => return None,
    };
    let codes = (0..=u8::MAX).filter(|&code| known(code));
    Some(
        codes
            .map(|code| code.to_string())
            .collect::<Vec<_>>()
            .join(", "),
    )
}
