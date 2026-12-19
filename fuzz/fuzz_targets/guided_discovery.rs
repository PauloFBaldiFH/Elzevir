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
        for row in std::iter::once(&plan.rows.first).chain(&plan.rows.later) {
            assert!(fields.len() < MAX_ROWS);
            assert!(!row.field.is_staff_only());
            assert_eq!(row.operator, Operator::And);
            if row.mode != Mode::All {
                assert_eq!(row.field, RowField::Title);
                assert!(matches!(row.mode, Mode::Exact | Mode::Start | Mode::Phrase));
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
