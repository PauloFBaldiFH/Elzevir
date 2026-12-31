// SPDX-License-Identifier: GPL-3.0-or-later
//! How a moment kept as text is read back.

use jiff::Zoned;
use jiff::fmt::temporal::DateTimeParser;
use jiff::tz::OffsetConflict;

static STORED: DateTimeParser = DateTimeParser::new().offset_conflict(OffsetConflict::PreferOffset);

/// The moment `text` keeps, written by an earlier `Zoned::to_string`.
///
/// The text has the local time, the offset it had when it was written and the time zone. When
/// the law of the zone changed since, as when daylight saving time comes back, the offset of a
/// later day is no longer the zone's, and jiff refuses the text by default. The local time is
/// the promise made to the patron ("due on the 3rd at 23:59"), so it is what holds then. An
/// offset the zone still has keeps telling the two hours of a clock set back apart.
///
/// Koha keeps `issues.date_due` as a local time without an offset, with the same effect.
///
/// # Errors
///
/// The one of jiff for a text that is no moment.
pub fn stored(text: &str) -> Result<Zoned, jiff::Error> {
    STORED.parse_zoned(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_local_time_holds_when_the_law_of_the_zone_changed() {
        // The zone has -03:00 on this day; the text was written when the law said otherwise.
        let due = stored("2026-12-03T23:59:00-02:00[America/Sao_Paulo]").unwrap();
        assert_eq!(
            due.to_string(),
            "2026-12-03T23:59:00-03:00[America/Sao_Paulo]"
        );
        assert!(
            "2026-12-03T23:59:00-02:00[America/Sao_Paulo]"
                .parse::<Zoned>()
                .is_err()
        );
    }

    #[test]
    fn a_moment_the_zone_agrees_with_is_read_as_written() {
        // The last hour of daylight saving time in New York happens twice.
        for text in [
            "2026-11-01T01:30:00-04:00[America/New_York]",
            "2026-11-01T01:30:00-05:00[America/New_York]",
            "2026-12-03T23:59:00-03:00[America/Sao_Paulo]",
        ] {
            assert_eq!(stored(text).unwrap().to_string(), text);
        }
        assert!(stored("soon").is_err());
        assert!(stored("2026-12-03T23:59:00-03:00").is_err());
    }
}
