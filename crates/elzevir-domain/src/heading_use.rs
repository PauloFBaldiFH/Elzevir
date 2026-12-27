// SPDX-License-Identifier: GPL-3.0-or-later
//! The uses an authority record says its heading is appropriate for
//! (docs/specs/catalog/authorities.md, items 81 to 84).

/// Where the heading of an authority record may be used, as its cataloging agency says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HeadingUse {
    /// As the name of who contributes to a Work.
    pub name: bool,
    /// As what a Work is about.
    pub subject: bool,
    /// As a series.
    pub series: bool,
}

const NAME: u8 = 1;
const SUBJECT: u8 = 2;
const SERIES: u8 = 4;

impl HeadingUse {
    /// The three codes of a record, one for each use: `a` is appropriate, and any other,
    /// "no attempt to code" included, is not.
    ///
    /// Koha: `C4::Heading::_search`, which asks for an `a` in the use the field needs.
    #[must_use]
    pub const fn read([name, subject, series]: [u8; 3]) -> Self {
        Self {
            name: name == b'a',
            subject: subject == b'a',
            series: series == b'a',
        }
    }

    /// The number it is stored as.
    #[must_use]
    pub const fn code(self) -> u8 {
        (if self.name { NAME } else { 0 })
            | (if self.subject { SUBJECT } else { 0 })
            | (if self.series { SERIES } else { 0 })
    }

    /// The uses a stored number means.
    #[must_use]
    pub const fn from_code(code: u8) -> Self {
        Self {
            name: code & NAME != 0,
            subject: code & SUBJECT != 0,
            series: code & SERIES != 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_a_says_that_a_use_is_appropriate() {
        for (codes, name, subject, series) in [
            (*b"aaa", true, true, true),
            (*b"aab", true, true, false),
            (*b"bab", false, true, false),
            (*b"|a ", false, true, false),
            (*b"||a", false, false, true),
            (*b"nnn", false, false, false),
        ] {
            let read = HeadingUse::read(codes);
            assert_eq!(
                (read.name, read.subject, read.series),
                (name, subject, series)
            );
            assert_eq!(HeadingUse::from_code(read.code()), read);
        }
    }
}
