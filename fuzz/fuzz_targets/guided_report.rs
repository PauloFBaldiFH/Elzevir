// SPDX-License-Identifier: GPL-3.0-or-later
#![no_main]

use elzevir_app::reports::catalog::{BranchSource, Field};
use elzevir_app::reports::guided::interpret;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    if let Some(plan) = interpret(text) {
        assert!(plan.period.fits_studio_circulation());
        let blocks = plan.blocks;
        assert_eq!(blocks.version, BranchSource::Circulation as u8);
        assert_eq!(blocks.columns.first(), Some(&Field::BranchName));
        assert!((2..=4).contains(&blocks.columns.len()));
        assert!(blocks.filter.is_none());
        assert!(blocks.branch_sql().is_some());
        assert!(blocks.sql().is_none() && blocks.fund_sql().is_none());
    }
});
