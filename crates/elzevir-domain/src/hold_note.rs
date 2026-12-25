// SPDX-License-Identifier: GPL-3.0-or-later
//! The note of a hold: who may write one, and how long it may be
//! (docs/specs/circulation/holds.md, item 7a).

/// How many characters a note takes.
pub const MAX_NOTE: usize = 1000;

/// Why the note of a hold was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum HoldNoteRefusal {
    /// The library takes no note from its patrons.
    #[error("patrons write no note on a hold")]
    NotAllowed,
    /// It has more than [`MAX_NOTE`] characters.
    #[error("the note has {0} characters")]
    TooLong(usize),
}

/// The note to keep with a hold, without the blanks around it; none when nothing is left.
///
/// Koha: `opac-reserve.pl`, which offers the field under `OpacHoldNotes` and keeps whatever
/// is sent, also when the field was not offered.
///
/// # Errors
/// The first [`HoldNoteRefusal`] that applies. An empty note is refused to nobody.
pub fn check_note(may_write: bool, typed: Option<&str>) -> Result<Option<String>, HoldNoteRefusal> {
    let Some(typed) = typed.map(str::trim).filter(|typed| !typed.is_empty()) else {
        return Ok(None);
    };
    if !may_write {
        return Err(HoldNoteRefusal::NotAllowed);
    }
    // A browser sends the end of a line as two characters and counts it as one.
    let note = typed.replace("\r\n", "\n");
    match note.chars().count() {
        length if length > MAX_NOTE => Err(HoldNoteRefusal::TooLong(length)),
        _ => Ok(Some(note)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_loses_the_blanks_around_it_and_an_empty_one_is_none() {
        for may_write in [false, true] {
            assert_eq!(check_note(may_write, None), Ok(None));
            assert_eq!(check_note(may_write, Some(" \r\n ")), Ok(None));
        }
        assert_eq!(
            check_note(true, Some("  large print,\r\nif there is one ")),
            Ok(Some("large print,\nif there is one".to_owned()))
        );
    }

    #[test]
    fn a_note_is_refused_where_none_is_taken_or_when_it_is_too_long() {
        assert_eq!(
            check_note(false, Some("please")),
            Err(HoldNoteRefusal::NotAllowed)
        );
        let longest = "ã".repeat(MAX_NOTE);
        assert_eq!(check_note(true, Some(&longest)), Ok(Some(longest.clone())));
        assert_eq!(
            check_note(true, Some(&format!("{longest}o"))),
            Err(HoldNoteRefusal::TooLong(MAX_NOTE + 1))
        );
    }
}
