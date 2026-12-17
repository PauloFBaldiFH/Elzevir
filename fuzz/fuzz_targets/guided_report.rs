// SPDX-License-Identifier: GPL-3.0-or-later
#![no_main]

use elzevir_app::reports::catalog::{BranchSource, Field};
use elzevir_app::reports::guided::{interpret, interpret_on};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    let today = "2024-03-01".parse().unwrap();
    let resolved = interpret_on(text, today);
    if let Some(explicit) = interpret(text) {
        let plan = resolved.as_ref().unwrap();
        assert_eq!(explicit.period, plan.period);
        assert_eq!(explicit.blocks.branch_sql(), plan.blocks.branch_sql());
        assert_eq!(explicit.value, plan.value);
    } else if let Some(plan) = &resolved {
        assert!(plan.period.to <= today);
    }
    if let Some(plan) = resolved {
        assert!(plan.period.fits_studio_circulation());
        if plan.blocks.filter.is_some() {
            let (field, op) = plan.count_filter().unwrap();
            assert!(plan.blocks.columns.contains(&field));
            assert!(matches!(
                op.block,
                "equal" | "greater" | "less" | "greater_or_equal" | "less_or_equal"
            ));
            assert!(u32::try_from(plan.value).is_ok());
        } else {
            assert_eq!(plan.value, 0);
        }
        let blocks = plan.blocks;
        assert_eq!(blocks.version, BranchSource::Circulation as u8);
        assert_eq!(blocks.columns.first(), Some(&Field::BranchName));
        assert!((2..=4).contains(&blocks.columns.len()));
        assert!(blocks.branch_sql().is_some());
        assert!(blocks.sql().is_none() && blocks.fund_sql().is_none());
    }
});
