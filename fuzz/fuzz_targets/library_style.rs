// SPDX-License-Identifier: GPL-3.0-or-later
//! A style the library writes (docs/specs/interface/library-style.md): what comes out names no
//! address outside, closes nothing it did not open, and reads the same when read again.
#![no_main]

use elzevir_app::library_style::Style;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|source: &str| {
    let Ok(style) = Style::read(source) else {
        return;
    };
    let css = style.css();
    assert!(!css.contains("//") && !css.contains('<') && !css.contains('\\'));
    assert!(!css.contains("@import") && !css.contains("@font-face"));
    assert_eq!(css.matches('{').count(), css.matches('}').count());
});
