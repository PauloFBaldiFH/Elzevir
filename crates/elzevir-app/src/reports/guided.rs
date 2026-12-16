// SPDX-License-Identifier: GPL-3.0-or-later
//! Local requests for editable branch comparisons (docs/specs/operations/reports.md).

use super::Period;
use super::catalog::{BranchSource, Field};
use super::studio::Definition;
use jiff::civil::Date;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// A new Studio draft and its separate, unsaved date parameters.
#[derive(Debug)]
pub struct Comparison {
    /// Only the assigned-branch source and explicitly requested counts.
    pub blocks: Definition,
    /// Inclusive local dates for this run.
    pub period: Period,
}

/// Interpret the entire request or refuse it. No arbitrary identifiers or SQL
/// can enter the definition. Authorization and execution belong to Studio.
#[must_use]
pub fn interpret(text: &str) -> Option<Comparison> {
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
    let (measures, dates, conjunction, separator) =
        if let Some((measures, dates)) = request.split_once(" by branch from ") {
            (measures, dates, " and ", " to ")
        } else {
            let (measures, dates) = request.split_once(" por unidade de ")?;
            (measures, dates, " e ", " a ")
        };
    let (from, to) = dates.split_once(separator)?;
    let period = Period::new(day(from)?, day(to)?)?;
    if !period.fits_studio_circulation() {
        return None;
    }
    let mut columns = vec![Field::BranchName];
    for name in measures.replace(conjunction, ",").split(',') {
        let field = match (conjunction, name.trim()) {
            (" and ", "checkouts") | (" e ", "emprestimos") => Field::Checkouts,
            (" and ", "returns") | (" e ", "devolucoes") => Field::Returns,
            (" and ", "in-house uses") | (" e ", "usos locais") => Field::LocalUses,
            _ => return None,
        };
        if columns.contains(&field) {
            return None;
        }
        columns.push(field);
    }
    let blocks = Definition {
        version: BranchSource::Circulation as u8,
        columns,
        filter: None,
    };
    blocks.branch_sql()?;
    Some(Comparison { blocks, period })
}

fn day(text: &str) -> Option<Date> {
    let date = Date::strptime("%Y-%m-%d", text).ok()?;
    (date.to_string() == text).then_some(date)
}

#[cfg(test)]
mod tests {
    use super::*;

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
