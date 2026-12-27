// SPDX-License-Identifier: GPL-3.0-or-later
//! The code a library signs its records with (docs/specs/catalog/authority-export.md, item
//! 4a).

/// The longest code kept. The registered ones are far shorter.
const LONGEST: usize = 40;

/// The MARC organization code of the library, or nothing when it has none. Held in place, so
/// that the policy it is part of stays a plain value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OrganizationCode {
    bytes: [u8; LONGEST],
    length: usize,
}

impl OrganizationCode {
    /// No code.
    pub const NONE: Self = Self {
        bytes: [0; LONGEST],
        length: 0,
    };

    /// What a new Koha has: a filler, which no organization has as its code.
    pub const KOHA_DEFAULT: Self = {
        let mut bytes = [0; LONGEST];
        bytes[0] = b'O';
        bytes[1] = b'S';
        bytes[2] = b't';
        Self { bytes, length: 3 }
    };

    /// The code `text` writes, without the blanks around it; `None` when it is too long or
    /// has parentheses, which a `$0` puts around it, or control characters.
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        let text = text.trim();
        if text.contains(['(', ')']) || text.chars().any(char::is_control) {
            return None;
        }
        let mut bytes = [0; LONGEST];
        bytes
            .get_mut(..text.len())?
            .copy_from_slice(text.as_bytes());
        Some(Self {
            bytes,
            length: text.len(),
        })
    }

    /// The code as written; empty when there is none.
    #[must_use]
    pub fn as_str(&self) -> &str {
        // Always a whole text: `read` is the only way in.
        let written = self.bytes.get(..self.length).unwrap_or_default();
        std::str::from_utf8(written).unwrap_or_default()
    }

    /// The code, or `None` when the library has none.
    #[must_use]
    pub fn known(&self) -> Option<&str> {
        Some(self.as_str()).filter(|code| !code.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_is_read_whole_or_not_at_all() {
        let read = |text: &str| OrganizationCode::read(text).map(|code| code.as_str().to_owned());
        assert_eq!(read(" BR-FiC "), Some("BR-FiC".to_owned()));
        assert_eq!(read("Fic\u{ed}cia"), Some("Fic\u{ed}cia".to_owned()));
        assert_eq!(read(""), Some(String::new()));
        assert_eq!(OrganizationCode::read(" "), Some(OrganizationCode::NONE));
        assert_eq!(OrganizationCode::NONE.known(), None);
        assert_eq!(OrganizationCode::KOHA_DEFAULT.as_str(), "OSt");
        assert_eq!(read(&"x".repeat(LONGEST)), Some("x".repeat(LONGEST)));
        for wrong in ["(BR)", "BR\u{7}F", &"x".repeat(LONGEST + 1)] {
            assert_eq!(read(wrong), None, "{wrong}");
        }
    }
}
