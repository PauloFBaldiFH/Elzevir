// SPDX-License-Identifier: GPL-3.0-or-later
//! The lines of a report, of rows or of a summary, and their count.

use super::field::FieldSql;
use super::joins::{Builder, From};
use super::text::TextOrder;
use super::{Across, Bound, CompileError, MAX_ACROSS, Patrons, Statement};
use crate::reports::definition::{
    By, Definition, ListColumn, Measure, Measurement, Rank, Ranked, Reach, ReachMany, Read,
    Related, Rows, Show, Shown, Summary,
};

type Report = Definition<Reach, ReachMany>;

/// The statement of the lines, whether the branches limit it, the personal fields it reads, and
/// where the values of the groups are.
pub(super) struct Compiled {
    pub(super) lines: Statement,
    pub(super) of_branches: bool,
    pub(super) of_funds: bool,
    pub(super) personal: Vec<&'static str>,
    pub(super) patrons: Patrons,
    /// The columns that are the report's own. What follows them is for its keys.
    pub(super) width: usize,
    /// The place of the stored value of each group, from 0.
    pub(super) keys: Vec<usize>,
}

/// The rows of a report with their value of the field across.
const ACROSS: &str = "across";

/// What each percentage of a report with values across is of.
const WHOLE: &str = "whole";

/// The parts of the statement that reads the lines.
struct Lines {
    /// What comes before `SELECT`.
    with: String,
    columns: Vec<String>,
    /// From `FROM` on, without the order.
    rows: String,
    order: Vec<String>,
    /// The sum and the count each mean of a summary is made of, for its total.
    parts: Vec<String>,
    /// The patrons behind the personal fields of each line, a number or a list of them.
    patrons: Vec<String>,
    /// The value of each group as it is stored, where it is not what the group shows.
    stored: Vec<Option<String>>,
}

impl Lines {
    fn sql(&self) -> String {
        let Self {
            with,
            columns,
            rows,
            order,
            patrons,
            ..
        } = self;
        let columns: Vec<_> = columns.iter().chain(patrons).map(String::as_str).collect();
        let columns = columns.join(", ");
        if order.is_empty() {
            format!("{with}SELECT {columns}\n{rows}")
        } else {
            format!(
                "{with}SELECT {columns}\n{rows}\nORDER BY {}",
                order.join(", ")
            )
        }
    }
}

impl Builder<'_> {
    /// Every line of the report, in its order, and whether the branches of the account limit
    /// what it reads, and the personal fields it uses.
    pub(super) fn lines(
        mut self,
        report: &Report,
        heads: &[Option<Bound>],
    ) -> Result<Compiled, CompileError> {
        let mut from = self.from(report.entity);
        let mut lines = match &report.show {
            Show::Rows(rows) => self.of_rows(&mut from, rows, report),
            Show::Summary(summary) => self.of_summary(&mut from, summary, report, heads),
        };
        let width = lines.columns.len();
        let stored = std::mem::take(&mut lines.stored);
        let mut keys = Vec::new();
        // What is kept opens no rows, and has its patrons right after its own columns.
        for (at, stored) in stored.into_iter().enumerate().filter(|_| !self.traces) {
            keys.push(match stored {
                None => at,
                Some(value) => {
                    lines.columns.push(value);
                    lines.columns.len() - 1
                }
            });
        }
        let patrons = Patrons {
            columns: lines.patrons.len(),
            anyone: self.untraced(),
        };
        let (of_branches, of_funds) = (self.limited(), self.limited_to_funds());
        let personal = self.personal();
        Ok(Compiled {
            lines: self.finish(&lines.sql())?,
            of_branches,
            of_funds,
            personal,
            patrons,
            width,
            keys,
        })
    }

    /// The number of lines and what their columns come to. It reads the very lines of the
    /// report, so a total is of what is shown, first lines and lines kept included.
    pub(super) fn totals(
        mut self,
        report: &Report,
        limit: Option<u32>,
        heads: &[Option<Bound>],
    ) -> Result<Statement, CompileError> {
        // Only the first lines need an order. Any other is left out before it is compiled, so
        // that no value is bound for it.
        let mut show = report.show.clone();
        if limit.is_none() {
            match &mut show {
                Show::Rows(rows) => rows.order.clear(),
                Show::Summary(summary) => summary.order.clear(),
            }
        }
        let mut from = self.from(report.entity);
        let (mut lines, totals) = match &show {
            Show::Rows(rows) => {
                let lines = self.of_rows(&mut from, rows, report);
                let totals = (1..=lines.columns.len())
                    .map(|place| {
                        if rows.totals.contains(&place) {
                            format!("sum(c{place})")
                        } else {
                            "NULL".to_owned()
                        }
                    })
                    .collect::<Vec<_>>();
                (lines, totals)
            }
            Show::Summary(summary) => {
                let mut lines = self.of_summary(&mut from, summary, report, heads);
                let mut totals = vec!["NULL".to_owned(); summary.groups.len()];
                let mut parts = lines.columns.len();
                for _ in 0..=heads.len() {
                    for measure in &summary.measures {
                        let place = totals.len() + 1;
                        totals.push(match &measure.of {
                            Measurement::Count(_) | Measurement::Sum(_) => format!("sum(c{place})"),
                            Measurement::Least(_) => format!("min(c{place})"),
                            Measurement::Greatest(_) => format!("max(c{place})"),
                            // A value in two lines would count twice.
                            Measurement::Distinct(_) => "NULL".to_owned(),
                            // The mean of the whole is not that of the means: it takes what
                            // they are made of.
                            Measurement::Average(_) => {
                                parts += 2;
                                format!("1.0 * sum(c{}) / sum(c{parts})", parts - 1)
                            }
                        });
                    }
                }
                lines.columns.append(&mut lines.parts);
                (lines, totals)
            }
        };
        let last = if let Some(limit) = limit {
            format!("\nLIMIT {}", self.bind(Bound::Integer(limit.into())))
        } else {
            lines.order.clear();
            String::new()
        };
        let columns: Vec<_> = (1..=lines.columns.len())
            .map(|place| format!("c{place}"))
            .collect();
        self.finish(&format!(
            "WITH line({}) AS ({}{last})\nSELECT count(*), {} FROM line",
            columns.join(", "),
            lines.sql(),
            totals.join(", ")
        ))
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
        self.finish(&sql)
    }

    fn of_rows(
        &mut self,
        from: &mut From,
        rows: &Rows<Reach, ReachMany>,
        report: &Report,
    ) -> Lines {
        let mut patrons = Vec::new();
        let columns: Vec<_> = rows
            .columns
            .iter()
            .map(|column| match column {
                Shown::Field(column) => self.field(from, &column.field).shown(),
                Shown::List(column) => self.column_of_list(from, column, &mut patrons),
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
        patrons.extend_from_slice(from.patrons());
        Lines {
            with: String::new(),
            columns,
            rows,
            order,
            parts: Vec::new(),
            patrons: if self.traces { patrons } else { Vec::new() },
            stored: Vec::new(),
        }
    }

    fn of_summary(
        &mut self,
        from: &mut From,
        summary: &Summary<Reach>,
        report: &Report,
        heads: &[Option<Bound>],
    ) -> Lines {
        let groups: Vec<_> = summary
            .groups
            .iter()
            .map(|group| self.field(from, &group.field))
            .collect();
        let mut shown: Vec<_> = groups.iter().map(FieldSql::shown).collect();
        let mut parts = Vec::new();
        let mut wholes: Vec<_> = (summary.measures.iter())
            .map(|measure| measure.share.then(|| self.whole(&measure.of, report)))
            .collect();
        // With many columns, what a percentage is of is still read once.
        let mut set_down = Vec::new();
        if !heads.is_empty() {
            for whole in wholes.iter_mut().flatten() {
                let place = set_down.len() + 1;
                set_down.push(std::mem::replace(
                    whole,
                    format!("(SELECT w{place} FROM {WHOLE})"),
                ));
            }
        }
        // The whole line first, and then the rows of it with each value.
        let every = heads.iter().map(|head| {
            Some(match head {
                Some(value) => format!("{ACROSS}.value = {}", self.bind(value.clone())),
                None => format!("{ACROSS}.value IS NULL"),
            })
        });
        let every: Vec<_> = std::iter::once(None).chain(every).collect();
        let measures = || summary.measures.iter().zip(&wholes);
        for (only, (Measure { of, .. }, whole)) in
            (every.iter()).flat_map(|only| measures().map(move |measure| (only, measure)))
        {
            let value = self.measured_when(from, of, only.as_deref());
            shown.push(match whole {
                Some(whole) => format!("100.0 * {value} / {whole}"),
                None => value,
            });
            if let Measurement::Average(reach) = of {
                for part in [
                    Measurement::Sum(reach.clone()),
                    Measurement::Count(reach.clone()),
                ] {
                    parts.push(self.measured_when(from, &part, only.as_deref()));
                }
            }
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
        // The report uses this field also when no row has a value of it.
        let mut across = summary.across.as_ref();
        while let Some(reach) = across {
            self.expose(reach.field);
            across = reach.fallback.as_deref();
        }
        let (with, rows) = match &summary.across {
            Some(across) if !heads.is_empty() => self.with_across(from, across, report, &set_down),
            _ => (String::new(), self.passing(from, report)),
        };
        let patrons = (from.patrons().iter())
            .filter(|_| self.traces)
            .map(|patron| of_rows(patron));
        Lines {
            with,
            columns: shown,
            rows: format!("{rows}{}{kept}", grouped(&keys)),
            order,
            parts,
            patrons: patrons.collect(),
            stored: groups.iter().map(held_apart).collect(),
        }
    }

    /// The rows that pass, each with its value of the field across. They are set down first,
    /// so what that field takes to work out is done once for a row and not for each column.
    fn with_across(
        &mut self,
        from: &mut From,
        across: &Reach,
        report: &Report,
        wholes: &[String],
    ) -> (String, String) {
        let mut rows = self.from(report.entity);
        let value = self.field(&mut rows, across).held();
        let passing = self.passing(&mut rows, report);
        let mut columns: Vec<_> = std::iter::once(value).chain(rows.key()).collect();
        let mut names: Vec<_> = (1..columns.len()).map(|key| format!("k{key}")).collect();
        if self.traces {
            columns.extend_from_slice(rows.patrons());
            names.extend((1..=rows.patrons().len()).map(|at| format!("p{at}")));
            from.patrons_from(&rows, ACROSS);
        }
        let mut set_down = vec![format!(
            "{ACROSS}(value, {}) AS MATERIALIZED (SELECT {} {passing})",
            names.join(", "),
            columns.join(", "),
        )];
        if !wholes.is_empty() {
            let names: Vec<_> = (1..=wholes.len()).map(|at| format!("w{at}")).collect();
            set_down.push(format!(
                "{WHOLE}({}) AS MATERIALIZED (SELECT {})",
                names.join(", "),
                wholes.join(", ")
            ));
        }
        let with = format!("WITH {}\n", set_down.join(",\n"));
        from.led_by(ACROSS);
        let within = from
            .within()
            .map_or_else(String::new, |within| format!("\nWHERE {within}"));
        (with, format!("FROM {}{within}", from.sql()))
    }

    /// The values of the field across, in its order, over the rows that pass.
    pub(super) fn across(mut self, report: &Report) -> Result<Option<Across>, CompileError> {
        let Show::Summary(Summary {
            across: Some(across),
            measures,
            ..
        }) = &report.show
        else {
            return Ok(None);
        };
        let mut from = self.from(report.entity);
        let field = self.field(&mut from, across);
        let rows = self.passing(&mut from, report);
        let most = MAX_ACROSS / measures.len().max(1);
        let sql = format!(
            "SELECT {held}, {}\n{rows}\nGROUP BY {held}\nORDER BY {}, {held}\nLIMIT {}",
            field.shown(),
            field.sorted(),
            most + 1,
            held = field.held(),
        );
        let heads = self.finish(&sql)?;
        Ok(Some(Across { heads, most }))
    }

    /// A measure of every row that passes the filter, read apart, before any line is left out.
    fn whole(&mut self, of: &Measurement<Reach>, report: &Report) -> String {
        let mut from = self.from(report.entity);
        let value = self.measured(&mut from, of);
        format!("(SELECT {value} {})", self.passing(&mut from, report))
    }

    /// Which lines of the summary stay.
    fn having(&mut self, from: &mut From, summary: &Summary<Reach>) -> String {
        summary.keep.as_ref().map_or_else(String::new, |keep| {
            format!("\nHAVING {}", self.kept(from, keep))
        })
    }

    /// What a list of the row comes to. The rows of the list are read apart, so they multiply
    /// nothing.
    fn column_of_list(
        &mut self,
        from: &mut From,
        column: &ListColumn<Reach, ReachMany>,
        patrons: &mut Vec<String>,
    ) -> String {
        let ListColumn { list, read, .. } = column;
        let field = match read {
            Read::Measure(measure) => return self.of_list(from, list, measure),
            Read::Joined(field) => field,
        };
        let row = self.follow(from, &list.of.steps);
        let mut rows = self.list(list.of.many, &row);
        let text = self.field(&mut rows, field).shown();
        let place = rows.key().last().unwrap_or_default();
        let belonging = self.belonging(&mut rows, list);
        let read = rows.patrons().iter();
        patrons.extend(read.map(|patron| format!("(SELECT {} {belonging})", of_rows(patron))));
        let values =
            format!("SELECT {text} AS value, min({place}) AS place {belonging} GROUP BY 1");
        format!("(SELECT group_concat(value, '; ' ORDER BY place) FROM ({values}))")
    }

    /// A measure of a list of the row.
    pub(super) fn of_list(
        &mut self,
        from: &mut From,
        list: &Related<Reach, ReachMany>,
        measure: &Measurement<Reach>,
    ) -> String {
        let row = self.follow(from, &list.of.steps);
        let mut rows = self.list(list.of.many, &row);
        let measure = self.measured(&mut rows, measure);
        let value = format!("(SELECT {measure} {})", self.belonging(&mut rows, list));
        self.lose(&rows);
        // Counting for a row that is not there would answer zero.
        if row.optional {
            format!("(CASE WHEN {} IS NOT NULL THEN {value} END)", row.key())
        } else {
            value
        }
    }

    pub(super) fn measured(&mut self, from: &mut From, of: &Measurement<Reach>) -> String {
        self.measured_when(from, of, None)
    }

    /// The measure of the rows `only` is true for, or of all.
    fn measured_when(
        &mut self,
        from: &mut From,
        of: &Measurement<Reach>,
        only: Option<&str>,
    ) -> String {
        let field = self.field(from, of.field());
        let value = match of {
            Measurement::Count(_) | Measurement::Distinct(_) => field.held(),
            Measurement::Sum(_)
            | Measurement::Average(_)
            | Measurement::Least(_)
            | Measurement::Greatest(_) => field.compared(),
        };
        let value = match only {
            Some(only) => format!("CASE WHEN {only} THEN {value} END"),
            None => value,
        };
        match of {
            Measurement::Count(_) => format!("count({value})"),
            Measurement::Distinct(_) => format!("count(DISTINCT {value})"),
            Measurement::Sum(_) => format!("sum({value})"),
            Measurement::Average(_) => format!("avg({value})"),
            Measurement::Least(_) => format!("min({value})"),
            Measurement::Greatest(_) => format!("max({value})"),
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

/// The value of a group as it is stored, where it is not what the group shows.
fn held_apart(group: &FieldSql) -> Option<String> {
    Some(group.held()).filter(|held| *held != group.shown())
}

/// The patrons of several rows in one cell.
fn of_rows(patron: &str) -> String {
    format!("json_group_array(DISTINCT {patron})")
}

fn grouped(keys: &[String]) -> String {
    if keys.is_empty() {
        String::new()
    } else {
        format!("\nGROUP BY {}", keys.join(", "))
    }
}
