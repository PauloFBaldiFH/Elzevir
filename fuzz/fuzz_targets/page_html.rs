// SPDX-License-Identifier: GPL-3.0-or-later
//! A piece of HTML the library writes (docs/specs/interface/page-builder.md, item 38): what
//! passes is only what the closed list has, and passes again the same.
#![no_main]

use elzevir_app::page_html::PageHtml;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|source: &str| {
    let html = PageHtml::new(source);
    let clean = html.clean();
    let lower = clean.to_ascii_lowercase();
    for never in ["<script", "<style", "<iframe", "<form", "<svg", "=\"javascript:", "=\"data:"] {
        assert!(!lower.contains(never));
    }
    assert_eq!(PageHtml::new(clean).clean(), clean);
});
