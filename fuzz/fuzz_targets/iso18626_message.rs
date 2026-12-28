// SPDX-License-Identifier: GPL-3.0-or-later
#![no_main]

use elzevir_app::interlibrary::partner_answers::{MAX_LABEL_CHARS, MAX_PARTNER_NOTE_CHARS};
use elzevir_sources::iso18626::{Arrived, arrived, confirm, confirmation};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = confirmation(data);
    match arrived(data, &TimeZone::UTC) {
        Arrived::Answer(header, says) => {
            assert!(says.note.chars().count() <= MAX_PARTNER_NOTE_CHARS);
            assert!(says.label.chars().count() <= MAX_LABEL_CHARS);
            // What goes back can be read by the same reader.
            let answer = confirm(&header, Ok(()), Timestamp::UNIX_EPOCH);
            assert_ne!(arrived(answer.as_bytes(), &TimeZone::UTC), Arrived::Unreadable);
        }
        Arrived::Other(header) => {
            let _written = confirm(&header, Ok(()), Timestamp::UNIX_EPOCH);
        }
        Arrived::Unreadable => {}
    }
});
