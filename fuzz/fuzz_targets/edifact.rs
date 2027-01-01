// SPDX-License-Identifier: GPL-3.0-or-later
//! Fuzz target: a file from a vendor must be read or refused, never crash, and what is read
//! stays within the limits (docs/specs/acquisitions/edifact.md, items 1 to 7).
#![no_main]

use elzevir_edifact::{MAX_SEGMENTS, read};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(interchanges) = read(data) {
        let lines: usize = (interchanges.iter().flat_map(|one| &one.messages))
            .map(|message| message.lines.len())
            .sum();
        assert!(lines <= MAX_SEGMENTS);
    }
});
