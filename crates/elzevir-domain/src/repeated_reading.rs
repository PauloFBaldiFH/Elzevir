// SPDX-License-Identifier: GPL-3.0-or-later
//! The same reading made twice at the desk (docs/specs/catalog/barcode-scan.md, item 30).

use jiff::{SignedDuration, Zoned};

/// For how long a second reading of the same Item is taken for the first one repeated.
///
/// Long enough for a reader that beeped twice, a form sent again or a book read again
/// from the pile; short enough that an Item truly used again is not mistaken for it.
pub const REPEATED_WITHIN: SignedDuration = SignedDuration::from_mins(5);

/// Whether a reading at `now` repeats what was done at `done`.
#[must_use]
pub fn repeats(done: &Zoned, now: &Zoned) -> bool {
    let since = done.duration_until(now);
    !since.is_negative() && since <= REPEATED_WITHIN
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Zoned {
        text.parse().unwrap()
    }

    #[test]
    fn a_reading_repeats_what_was_done_up_to_five_minutes_before() {
        let done = at("2026-12-22T10:00:00-03:00[America/Sao_Paulo]");
        assert!(repeats(&done, &done));
        assert!(repeats(
            &done,
            &at("2026-12-22T10:05:00-03:00[America/Sao_Paulo]")
        ));
        assert!(!repeats(
            &done,
            &at("2026-12-22T10:05:01-03:00[America/Sao_Paulo]")
        ));
        // A clock set back never makes a later operation a repetition of itself.
        assert!(!repeats(
            &done,
            &at("2026-12-22T09:59:59-03:00[America/Sao_Paulo]")
        ));
    }
}
