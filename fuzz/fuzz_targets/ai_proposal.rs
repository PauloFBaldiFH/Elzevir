// SPDX-License-Identifier: GPL-3.0-or-later
#![no_main]

use elzevir_ai::provider::Protocol;
use elzevir_ai::subjects::{MAX_SUBJECTS, validate_subjects};
use elzevir_ai::{MAX_PROPOSAL_BYTES, validate_proposal};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    for protocol in [Protocol::ChatCompletions, Protocol::AnthropicMessages] {
        if let Ok(reply) = protocol.text_reply(200, bytes) {
            assert!(!reply.text.trim().is_empty());
            let _proposal = validate_proposal(reply.text.as_bytes());
        }
    }
    if let Ok(terms) = validate_subjects(bytes) {
        assert!((1..=MAX_SUBJECTS).contains(&terms.as_slice().len()));
        assert!(terms.as_slice().iter().all(|term| !term.is_empty()));
    }
    if let Ok(proposal) = validate_proposal(bytes) {
        assert!(bytes.len() <= MAX_PROPOSAL_BYTES);
        assert!(
            proposal.work_title().is_some()
                || !proposal.contributions().is_empty()
                || !proposal.isbns().is_empty()
                || !proposal.stated().is_empty()
                || !proposal.languages().is_empty()
        );
        for isbn in proposal.isbns() {
            assert!(isbn.len() == 13 && isbn.bytes().all(|byte| byte.is_ascii_digit()));
        }
    }
});
