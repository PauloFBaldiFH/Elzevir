// SPDX-License-Identifier: GPL-3.0-or-later
#![no_main]

use elzevir_app::reports::sql::{Query, place_of, reads_clock, reads_sample};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    // What the library holds reads back as itself.
    if let Ok(query) = Query::read(text) {
        let kept = query.write().expect("a query is text");
        assert_eq!(Query::read(&kept).expect("what was written reads"), query);
        reads_clock(&query.statement);
        // One with questions reads the relations, never the sample.
        assert!(query.questions.is_empty() || !reads_sample(&kept));
    }
    for name in ["patron", "loan"] {
        if let Some(at) = place_of(text, name) {
            assert!(text[at..].to_ascii_lowercase().starts_with(name));
        }
    }
});
