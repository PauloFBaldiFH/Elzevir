// SPDX-License-Identifier: GPL-3.0-or-later
#![no_main]

use elzevir_app::advanced_search::{MAX_ROWS, Mode, Operator, RowField, Rows};
use elzevir_app::discovery::interpret;
use elzevir_app::search::YearRange;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    if let Some(plan) = interpret(text) {
        // The public search must retain every accepted row and year bound.
        let mut fields = Vec::new();
        let mut parts = text.split(['"', '“', '”']);
        assert_eq!(plan.rows.first.operator, Operator::And);
        for row in std::iter::once(&plan.rows.first).chain(&plan.rows.later) {
            assert!(fields.len() < MAX_ROWS);
            assert!(!row.field.is_staff_only());
            // Derive polarity from the input between quotes, independently of the plan.
            let prefix = parts.next().unwrap().to_lowercase();
            let mut words = prefix.split_whitespace();
            let operator = match (words.next(), words.next()) {
                (Some("except" | "exceto"), _)
                | (Some("and"), Some("not"))
                | (Some("e"), Some("não" | "nao")) => Operator::Not,
                _ => Operator::And,
            };
            assert_eq!(row.operator, operator);
            assert_eq!(parts.next().unwrap().trim(), row.text);
            let exact = prefix
                .split_whitespace()
                .any(|word| matches!(word, "exact" | "exactly" | "exato" | "exata"));
            assert_eq!(row.mode == Mode::Exact, exact);
            match row.mode {
                Mode::All => {}
                Mode::Exact => assert!(row.field.has_exact()),
                Mode::Start | Mode::Phrase => assert_eq!(row.field, RowField::Title),
                _ => panic!("unsupported guided mode"),
            }
            assert!(!fields.contains(&row.field));
            fields.push(row.field);
        }
        let mut pairs = plan.rows.pairs();
        pairs.push(("q".into(), plan.rows.first.text.clone()));
        assert_eq!(Rows::from_pairs(&pairs, false), plan.rows);
        if let Some(years) = plan.years {
            let from = years.from.map(|year| year.to_string());
            let to = years.to.map(|year| year.to_string());
            assert_eq!(
                YearRange::parse(from.as_deref(), to.as_deref()),
                Some(years)
            );
        }
    }
});
