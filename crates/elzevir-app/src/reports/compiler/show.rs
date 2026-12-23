// SPDX-License-Identifier: GPL-3.0-or-later
//! The lines of a report, of rows or of a summary, and their count.

use super::field::FieldSql;
use super::joins::{Builder, From};
use super::text::TextOrder;
use super::{Bound, CompileError, Statement};
use crate::reports::definition::{
    By, Definition, ListColumn, Measurement, Rank, Ranked, Reach, ReachMany, Read, Rows, Show,
    Shown, Summary,
};

type Report = Definition<Reach, ReachMany>;

type Lines = (Statement, bool, Vec<&'static str>);

impl Builder<'_> {
    /// Every line of the report, in its order, and whether the branches of the account limit
    /// what it reads, and the personal fields it uses.
    pub(super) fn lines(mut self, report: &Report) -> Result<Lines, CompileError> {
        let mut from = self.from(report.entity);
        let sql = match &report.show {
            Show::Rows(rows) => self.of_rows(&mut from, rows, report),
            Show::Summary(summary) => self.of_summary(&mut from, summary, report),
        };
        let (limited, personal) = (self.limited(), self.personal());
        Ok((self.finish(sql)?, limited, personal))
    }

    /// The number of lines. It joins only what decides them.
    pub(super) fn total(
        mut self,
        report: &Report,
        limit: Option<u32>,
    ) -> Result<Statement, CompileError> {
        let mut from = self.from(report.entity);
        let groups = match &report.show {
            Show::Rows(_) => None,
            Show::Summary(summary) => {
                let groups: Vec<_> = (summary.groups.iter())
                    .map(|group| self.field(&mut from, &group.field).held())
                    .collect();
                Some(grouped(&groups) + &self.having(&mut from, summary))
            }
        };
        let counted = match limit {
            Some(limit) => format!("min(count(*), {})", self.bind(Bound::Integer(limit.into()))),
            None => "count(*)".to_owned(),
        };
        let rows = self.passing(&mut from, report);
        let sql = match groups {
            None => format!("SELECT {counted}\n{rows}"),
            Some(groups) => {
                let lines = format!("SELECT count(*)\n{rows}{groups}");
                format!("SELECT {counted} FROM ({lines})")
            }
        };
        self.finish(sql)
    }

    fn of_rows(
        &mut self,
        from: &mut From,
        rows: &Rows<Reach, ReachMany>,
        report: &Report,
    ) -> String {
        let columns: Vec<_> = rows
            .columns
            .iter()
            .map(|column| match column {
                Shown::Field(column) => self.field(from, &column.field).shown(),
                Shown::List(column) => self.of_list(from, column),
            })
            .collect();
        let mut order = Vec::new();
        for by in &rows.order {
            let what = match &by.by {
                By::Field(reach) => {
                    let place = (rows.columns.iter()).position(
                        |column| matches!(column, Shown::Field(column) if column.field == *reach),
                    );
                    in_order(&self.field(from, reach), place)
                }
                // The check found a list there.
                By::Column { column } => match rows.columns.get(column.wrapping_sub(1)) {
                    Some(Shown::List(ListColumn {
                        read: Read::Joined(_),
                        ..
                    })) => columns
                        .get(column.wrapping_sub(1))
                        .map_or_else(|| column.to_string(), |text| TextOrder::Filed.of(text)),
                    _ => column.to_string(),
                },
            };
            order.push(if by.descending { what + " DESC" } else { what });
        }
        order.extend(from.key());
        let rows = self.passing(from, report);
        format!(
            "SELECT {}\n{rows}\nORDER BY {}",
            columns.join(", "),
            order.join(", ")
        )
    }

    fn of_summary(&mut self, from: &mut From, summary: &Summary<Reach>, report: &Report) -> String {
        let groups: Vec<_> = summary
            .groups
            .iter()
            .map(|group| self.field(from, &group.field))
            .collect();
        let mut shown: Vec<_> = groups.iter().map(FieldSql::shown).collect();
        for measure in &summary.measures {
            shown.push(self.measured(from, &measure.of));
        }
        let keys: Vec<_> = groups.iter().map(FieldSql::held).collect();
        let mut order = Vec::new();
        for Rank { by, descending } in &summary.order {
            let what = match by {
                Ranked::Group(reach) => {
                    let at = summary
                        .groups
                        .iter()
                        .position(|group| group.field == *reach);
                    in_order(&self.field(from, reach), at)
                }
                // Sorted by its place, a measure is worked out once.
                Ranked::Measure(of) => {
                    match summary.measures.iter().position(|one| one.of == *of) {
                        Some(at) => (groups.len() + at + 1).to_string(),
                        None => self.measured(from, of),
                    }
                }
            };
            order.push(if *descending { what + " DESC" } else { what });
        }
        let mut ties = Vec::new();
        for (at, (column, group)) in summary.groups.iter().zip(&groups).enumerate() {
            let named =
                |level: &Rank<_>| matches!(&level.by, Ranked::Group(by) if *by == column.field);
            if !summary.order.iter().any(named) {
                order.push(in_order(group, Some(at)));
            }
            if group.sorted() != group.shown() {
                // Two texts, or two names of a list, can stand in the same place.
                ties.push(group.held());
            }
        }
        order.extend(ties);
        let kept = self.having(from, summary);
        let rows = self.passing(from, report);
        let order = if order.is_empty() {
            String::new()
        } else {
            format!("\nORDER BY {}", order.join(", "))
        };
        format!(
            "SELECT {}\n{rows}{}{kept}{order}",
            shown.join(", "),
            grouped(&keys)
        )
    }

    /// Which lines of the summary stay.
    fn having(&mut self, from: &mut From, summary: &Summary<Reach>) -> String {
        summary.keep.as_ref().map_or_else(String::new, |keep| {
            format!("\nHAVING {}", self.kept(from, keep))
        })
    }

    /// What a list of the row comes to. The rows of the list are read apart, so they multiply
    /// nothing.
    fn of_list(&mut self, from: &mut From, column: &ListColumn<Reach, ReachMany>) -> String {
        let ListColumn { list, read, .. } = column;
        let row = self.follow(from, &list.of.steps);
        let mut rows = self.list(list.of.many, &row);
        let value = match read {
            Read::Measure(measure) => {
                let measure = self.measured(&mut rows, measure);
                format!("(SELECT {measure} {})", self.belonging(&mut rows, list))
            }
            Read::Joined(field) => {
                let text = self.field(&mut rows, field).shown();
                let place = rows.key().last().unwrap_or_default();
                let values = format!(
                    "SELECT {text} AS value, min({place}) AS place {} GROUP BY 1",
                    self.belonging(&mut rows, list)
                );
                format!("(SELECT group_concat(value, '; ' ORDER BY place) FROM ({values}))")
            }
        };
        // Counting for a row that is not there would answer zero.
        if row.optional {
            format!("CASE WHEN {} IS NOT NULL THEN {value} END", row.key())
        } else {
            value
        }
    }

    pub(super) fn measured(&mut self, from: &mut From, of: &Measurement<Reach>) -> String {
        match of {
            Measurement::Count(reach) => format!("count({})", self.field(from, reach).held()),
            Measurement::Distinct(reach) => {
                format!("count(DISTINCT {})", self.field(from, reach).held())
            }
            Measurement::Sum(reach) => format!("sum({})", self.field(from, reach).compared()),
            Measurement::Average(reach) => format!("avg({})", self.field(from, reach).compared()),
            Measurement::Least(reach) => format!("min({})", self.field(from, reach).compared()),
            Measurement::Greatest(reach) => format!("max({})", self.field(from, reach).compared()),
        }
    }

    /// The tables of a report and the rows of them that count. It comes last, once every
    /// other part has joined what it needs.
    fn passing(&mut self, from: &mut From, report: &Report) -> String {
        let filter = report
            .filter
            .as_ref()
            .map(|filter| self.filter(from, filter));
        let conditions: Vec<_> = from.within().into_iter().chain(filter).collect();
        if conditions.is_empty() {
            format!("FROM {}", from.sql())
        } else {
            format!("FROM {}\nWHERE {}", from.sql(), conditions.join(" AND "))
        }
    }
}

/// What sorts by a field shown in the column `at`. One sorted by what it shows is so by its
/// place, and worked out once.
fn in_order(field: &FieldSql, at: Option<usize>) -> String {
    match at {
        Some(at) if field.sorted() == field.shown() => (at + 1).to_string(),
        _ => field.sorted(),
    }
}

fn grouped(keys: &[String]) -> String {
    if keys.is_empty() {
        String::new()
    } else {
        format!("\nGROUP BY {}", keys.join(", "))
    }
}
