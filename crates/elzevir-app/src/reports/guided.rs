// SPDX-License-Identifier: GPL-3.0-or-later
//! Local requests for editable branch comparisons (docs/specs/operations/reports.md).

use super::Period;
use super::catalog::{BlockSource, BranchSource, Field, FieldComparison};
use super::studio::{Definition, Predicate};
use crate::staff::{Permission, StaffAccount, StaffIdentity};
use jiff::civil::Date;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// Shared account check for the guided form and its local procedures.
/// The caller must also check current branch assignments.
#[must_use]
pub fn allowed(operator: &StaffIdentity, account: &StaffAccount) -> bool {
    account.active
        && operator.id == account.id
        && operator.login == account.login
        && [
            Permission::StaffInterface,
            Permission::ReportStudio,
            Permission::Circulation,
        ]
        .into_iter()
        .all(|right| operator.can(right) && account.permissions.contains(&right))
}

/// A new Studio draft and its separate, unsaved runtime parameters.
#[derive(Debug)]
pub struct Comparison {
    /// Only the assigned-branch source and explicitly requested counts.
    pub blocks: Definition,
    /// Inclusive local dates for this run.
    pub period: Period,
    /// Studio's integer parameter. Unfiltered requests use the editor default.
    pub value: i64,
}

impl Comparison {
    /// Return a single executed comparison for the preview. Never reduce a
    /// Boolean expression to one of its operands.
    #[must_use]
    pub fn count_filter(&self) -> Option<(Field, FieldComparison)> {
        let (field, op) = match *self.blocks.filter.as_ref()? {
            Predicate::Equal(f) => (f, FieldComparison::EQ),
            Predicate::Greater(f) => (f, FieldComparison::GT),
            Predicate::Less(f) => (f, FieldComparison::LT),
            Predicate::GreaterOrEqual(f) => (f, FieldComparison::GE),
            Predicate::LessOrEqual(f) => (f, FieldComparison::LE),
            Predicate::NotEqual(f) => (f, FieldComparison::NE),
            _ => return None,
        };
        op.accepts(BlockSource::Assigned(BranchSource::Circulation), field)
            .then_some((field, op))
    }
}

struct Grammar {
    grouping: &'static str,
    from: &'static str,
    today: &'static str,
    yesterday: &'static str,
    this_month: &'static str,
    last_month: &'static str,
    rolling: (&'static str, &'static str),
    to: &'static str,
    and: &'static str,
    with: &'static str,
    measures: [(&'static str, &'static str, Field); 3],
    operators: [(&'static str, FieldComparison); 5],
}

const ENGLISH: Grammar = Grammar {
    grouping: " by branch ",
    from: "from ",
    today: "today",
    yesterday: "yesterday",
    this_month: "this month",
    last_month: "last month",
    rolling: ("in the last ", " days"),
    to: " to ",
    and: " and ",
    with: " with ",
    measures: [
        ("checkouts", "checkout", Field::Checkouts),
        ("returns", "return", Field::Returns),
        ("in-house uses", "in-house use", Field::LocalUses),
    ],
    operators: [
        ("at least ", FieldComparison::GE),
        ("more than ", FieldComparison::GT),
        ("at most ", FieldComparison::LE),
        ("fewer than ", FieldComparison::LT),
        ("exactly ", FieldComparison::EQ),
    ],
};

const PORTUGUESE: Grammar = Grammar {
    grouping: " por unidade ",
    from: "de ",
    today: "hoje",
    yesterday: "ontem",
    this_month: "neste mes",
    last_month: "no mes passado",
    rolling: ("nos ultimos ", " dias"),
    to: " a ",
    and: " e ",
    with: " com ",
    measures: [
        ("emprestimos", "emprestimo", Field::Checkouts),
        ("devolucoes", "devolucao", Field::Returns),
        ("usos locais", "uso local", Field::LocalUses),
    ],
    operators: [
        ("pelo menos ", FieldComparison::GE),
        ("mais de ", FieldComparison::GT),
        ("no maximo ", FieldComparison::LE),
        ("menos de ", FieldComparison::LT),
        ("exatamente ", FieldComparison::EQ),
    ],
};

impl Grammar {
    fn period(&self, text: &str, today: Option<Date>) -> Option<Period> {
        use jiff::ToSpan;
        if let Some(dates) = text.strip_prefix(self.from) {
            let (from, to) = dates.split_once(self.to)?;
            return Period::new(day(from)?, day(to)?);
        }
        let today = today?;
        if text == self.today {
            Period::new(today, today)
        } else if text == self.yesterday {
            let day = today.yesterday().ok()?;
            Period::new(day, day)
        } else if text == self.this_month {
            Period::new(today.first_of_month(), today)
        } else if text == self.last_month {
            let last = today.first_of_month().yesterday().ok()?;
            Period::new(last.first_of_month(), last)
        } else {
            let (prefix, suffix) = self.rolling;
            let number = text.strip_prefix(prefix)?.strip_suffix(suffix)?;
            let days = number.parse::<u16>().ok()?;
            if days < 2 || days.to_string() != number {
                return None;
            }
            // Count today once, and leave the maximum to Studio's period check.
            let from = today.checked_sub(i32::from(days - 1).days()).ok()?;
            Period::new(from, today)
        }
    }

    fn measure(&self, name: &str, allow_singular: bool) -> Option<Field> {
        self.measures.iter().find_map(|&(plural, singular, field)| {
            (name == plural || (allow_singular && name == singular)).then_some(field)
        })
    }

    fn condition(&self, text: &str, columns: &[Field]) -> Option<(Predicate, i64)> {
        let (op, rest) = self
            .operators
            .iter()
            .find_map(|&(prefix, op)| text.strip_prefix(prefix).map(|rest| (op, rest)))?;
        let (number, name) = rest.split_once(' ')?;
        let count = number.parse::<u32>().ok()?;
        if count.to_string() != number {
            return None;
        }
        let field = self.measure(name, count == 1)?;
        columns
            .contains(&field)
            .then(|| ((op.build)(field), i64::from(count)))
    }
}

/// Interpret an explicit date range without a clock. No arbitrary identifiers or SQL
/// can enter the definition. Authorization and execution belong to Studio.
#[must_use]
pub fn interpret(text: &str) -> Option<Comparison> {
    parse(text, None)
}

/// Resolve a request at the library's local submission date. Only absolute
/// dates reach the editor so later previews cannot shift the requested window.
#[must_use]
pub fn interpret_on(text: &str, today: Date) -> Option<Comparison> {
    parse(text, Some(today))
}

fn parse(text: &str, today: Option<Date>) -> Option<Comparison> {
    if text.len() > 1024 || text.chars().count() > 256 || text.chars().any(char::is_control) {
        return None;
    }
    let folded: String = text
        .nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect();
    let words = folded.split_whitespace().collect::<Vec<_>>().join(" ");
    let request = words.strip_prefix("compare ").unwrap_or(&words);
    let (grammar, (measures, range)) = [&ENGLISH, &PORTUGUESE].into_iter().find_map(|grammar| {
        request
            .split_once(grammar.grouping)
            .map(|parts| (grammar, parts))
    })?;
    let (dates, condition) = range
        .split_once(grammar.with)
        .map_or((range, None), |(dates, text)| (dates, Some(text)));
    let period = grammar.period(dates, today)?;
    if !period.fits_studio_circulation() {
        return None;
    }
    let mut columns = vec![Field::BranchName];
    for name in measures.replace(grammar.and, ",").split(',') {
        let field = grammar.measure(name.trim(), false)?;
        if columns.contains(&field) {
            return None;
        }
        columns.push(field);
    }
    let (filter, value) = match condition {
        Some(text) => {
            let (predicate, value) = grammar.condition(text, &columns)?;
            (Some(predicate), value)
        }
        None => (None, 0),
    };
    let blocks = Definition {
        count: None,
        group_by: Vec::new(),
        version: BranchSource::Circulation as u8,
        columns,
        filter,
    };
    blocks.branch_sql()?;
    Some(Comparison {
        blocks,
        period,
        value,
    })
}

fn day(text: &str) -> Option<Date> {
    let date = Date::strptime("%Y-%m-%d", text).ok()?;
    (date.to_string() == text).then_some(date)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guided_periods_resolve_to_the_same_explicit_draft_in_both_languages() {
        let today = jiff::civil::date(2024, 3, 1);
        for (en, pt, from, to) in [
            ("today", "hoje", "2024-03-01", "2024-03-01"),
            ("yesterday", "ontem", "2024-02-29", "2024-02-29"),
            ("this month", "neste mês", "2024-03-01", "2024-03-01"),
            ("last month", "no mês passado", "2024-02-01", "2024-02-29"),
            (
                "in the last 2 days",
                "nos últimos 2 dias",
                "2024-02-29",
                "2024-03-01",
            ),
            (
                "in the last 366 days",
                "NOS ÚLTIMOS 366 DIAS",
                "2023-03-02",
                "2024-03-01",
            ),
        ] {
            let explicit = format!("returns by branch from {from} to {to} with at least 3 returns");
            let expected = interpret(&explicit).unwrap();
            let requests = [
                format!("returns by branch {en} with at least 3 returns"),
                format!("devoluções por unidade {pt} com pelo menos 3 devoluções"),
            ];
            for text in &requests {
                assert!(interpret(text).is_none());
            }
            for text in requests.into_iter().chain([explicit]) {
                let result = interpret_on(&text, today).unwrap();
                assert_eq!(result.period, expected.period);
                assert_eq!(result.value, expected.value);
                assert_eq!(result.blocks.branch_sql(), expected.blocks.branch_sql());
            }
        }
    }

    #[test]
    fn guided_months_follow_calendar_boundaries() {
        use jiff::civil::date;
        let january = date(2026, 1, 17);
        let plan = |when, today| {
            interpret_on(&format!("checkouts by branch {when}"), today)
                .unwrap()
                .period
        };
        assert_eq!(
            plan("last month", january),
            Period {
                from: date(2025, 12, 1),
                to: date(2025, 12, 31)
            }
        );
        assert_eq!(
            plan("this month", january),
            Period {
                from: date(2026, 1, 1),
                to: january
            }
        );
        assert_eq!(plan("last month", date(2025, 3, 31)).to, date(2025, 2, 28));
        assert_eq!(
            plan("in the last 30 days", january).from,
            date(2025, 12, 19)
        );
    }

    #[test]
    fn guided_periods_refuse_invalid_or_ambiguous_requests_in_full() {
        let today = jiff::civil::date(2026, 3, 15);
        for period in [
            "last month or today",
            "today from 2026-03-01 to 2026-03-02",
            "from yesterday to today",
            "today with at least 2 patrons",
            "ontem",
            "today with exactly 0 returns; SELECT 1",
            "tomorrow",
            "last year",
            "in the last 0 days",
            "in the last 1 days",
            "in the last 367 days",
            "in the last 03 days",
            "in the last +3 days",
            "in the last -2 days",
            "in the last 2.5 days",
            "in the last 99999999999999999 days",
        ] {
            assert!(
                interpret_on(&format!("returns by branch {period}"), today).is_none(),
                "{period}"
            );
        }
        for start in [Date::MIN, jiff::civil::date(1, 1, 1)] {
            assert!(interpret_on("returns by branch yesterday", start).is_none());
            assert!(interpret_on("returns by branch last month", start).is_none());
            assert!(interpret_on("returns by branch in the last 2 days", start).is_none());
        }
    }

    #[test]
    fn guided_report_keeps_measure_order_and_runtime_dates() {
        let en = interpret(
            "Compare returns, checkouts and in-house uses by branch from 2024-01-01 to 2024-12-31",
        )
        .unwrap();
        let pt = interpret(
            "DEVOLUÇÕES, empréstimos e usos locais por unidade de 2024-01-01 a 2024-12-31",
        )
        .unwrap();
        assert_eq!(en.period, pt.period);
        assert_eq!(en.period.from.to_string(), "2024-01-01");
        assert_eq!(en.period.to.to_string(), "2024-12-31");
        assert_eq!(
            en.blocks.columns,
            [
                Field::BranchName,
                Field::Returns,
                Field::Checkouts,
                Field::LocalUses
            ]
        );
        assert_eq!(pt.blocks.columns, en.blocks.columns);
        assert!(pt.blocks.sql().is_none() && pt.blocks.fund_sql().is_none());
        assert_eq!(en.blocks.branch_sql(), pt.blocks.branch_sql());
    }

    #[test]
    fn guided_report_compiles_the_exact_branch_condition_in_both_languages() {
        for (en, pt, op) in [
            ("at least", "pelo menos", "greater_or_equal"),
            ("at most", "no máximo", "less_or_equal"),
            ("more than", "mais de", "greater"),
            ("fewer than", "menos de", "less"),
            ("exactly", "exatamente", "equal"),
        ] {
            for text in [
                format!(
                    "returns and checkouts by branch from 2026-01-01 to 2026-01-31 with {en} 10 checkouts"
                ),
                format!(
                    "devoluções e empréstimos por unidade de 2026-01-01 a 2026-01-31 com {pt} 10 EMPRÉSTIMOS"
                ),
            ] {
                let plan = interpret(&text).unwrap();
                assert_eq!(plan.value, 10);
                assert_eq!(plan.count_filter().unwrap().1.block, op);
                assert_eq!(
                    plan.blocks.columns,
                    [Field::BranchName, Field::Returns, Field::Checkouts]
                );
                assert_eq!(
                    serde_json::to_value(&plan.blocks.filter).unwrap(),
                    serde_json::json!({(op): "checkouts"})
                );
            }
        }
    }

    #[test]
    fn guided_report_parameters_stay_out_of_the_saved_blocks() {
        let base = "usos locais por unidade de 2026-01-01 a 2026-01-01";
        let unfiltered = interpret(base).unwrap();
        assert!(unfiltered.blocks.filter.is_none());
        assert_eq!(unfiltered.value, 0);
        let mut definitions = Vec::new();
        for (value, name) in [
            (0, "usos locais"),
            (1, "uso local"),
            (u32::MAX, "usos locais"),
        ] {
            let text = format!("{base} com exatamente {value} {name}");
            let mut plan = interpret(&text).unwrap();
            assert_eq!(plan.value, i64::from(value));
            definitions.push(serde_json::to_string(&plan.blocks).unwrap());
            let filter = plan.blocks.filter.take().unwrap();
            plan.blocks.filter = Some(Predicate::Not(Box::new(filter)));
            assert!(plan.count_filter().is_none());
        }
        definitions.dedup();
        assert_eq!(definitions.len(), 1);
    }

    #[test]
    fn guided_report_rejects_an_entire_unsupported_filter() {
        let parse = |suffix: &str| {
            interpret(&format!(
                "returns by branch from 2026-01-01 to 2026-01-31 {suffix}"
            ))
        };
        for bad in [
            "with at least 5 checkouts",
            "with more than 2 patrons",
            "with at least",
            "with exactly 2 returns or 1 checkout",
            "with exactly 2 returns with at most 3 returns",
            "with exactly 2 returns; SELECT 1",
            "with at most 1 devolução",
            "com exatamente 2 devoluções",
            "with exactly 2 return",
            "with exactly 1",
            "with at least 0 returns <script>",
        ] {
            assert!(parse(bad).is_none(), "{bad}");
        }
        for bad in [
            "-1",
            "+1",
            "05",
            "1.5",
            "2,000",
            "4e2",
            "4294967296",
            "١",
            "1-3",
        ] {
            assert!(
                parse(&format!("with at least {bad} returns")).is_none(),
                "{bad}"
            );
        }
    }

    #[test]
    fn guided_report_never_drops_an_unsupported_condition() {
        let valid = "returns by branch from 2026-01-01 to 2026-01-01";
        assert!(interpret(&format!("{valid:256}")).is_some());
        assert!(interpret(&format!("{valid:257}")).is_none());
        for bad in [
            "patron names",
            "returns, returns",
            "returns or checkouts",
            "checkouts,,returns",
            "returns and",
            "returns\n",
            "SELECT *",
            "returns per item",
        ] {
            assert!(interpret(&valid.replace("returns", bad)).is_none(), "{bad}");
        }
        for end in [
            "2025-12-31",
            "2026-02-29",
            "2027-01-02",
            "2026-1-1",
            "2026-01-02 for branch A",
            "2026-03-01; DROP TABLE loans",
        ] {
            assert!(interpret(&format!("returns by branch from 2026-01-01 to {end}")).is_none());
        }
    }
}
