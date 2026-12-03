// SPDX-License-Identifier: GPL-3.0-or-later
#![no_main]

use elzevir_ai::{MAX_PROPOSAL_BYTES, validate_proposal};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    if let Ok(proposal) = validate_proposal(bytes) {
        assert!(bytes.len() <= MAX_PROPOSAL_BYTES);
        assert!(
            proposal.work_title().is_some()
                || !proposal.contributions().is_empty()
                || !proposal.isbns().is_empty()
        );
        for isbn in proposal.isbns() {
            assert!(isbn.len() == 13 && isbn.bytes().all(|byte| byte.is_ascii_digit()));
        }
    }
});
