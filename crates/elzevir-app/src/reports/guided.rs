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
