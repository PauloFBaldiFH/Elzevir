// SPDX-License-Identifier: GPL-3.0-or-later
//! What the library chooses about search engines
//! (docs/specs/opac/found-by-search-engines.md, items 10 to 12).

use serde::{Deserialize, Serialize};

/// The most characters of the library's description.
pub const MAX_DESCRIPTION_CHARS: usize = 300;

/// The library described in a sentence or two, for whoever finds it in a search engine
/// (Koha: `OpacMetaDescription`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryDescription(String);

impl LibraryDescription {
    /// Checks a description, on one line whatever its line breaks; an empty one is none.
    ///
    /// # Errors
    /// [`DescriptionTooLong`] past [`MAX_DESCRIPTION_CHARS`].
    pub fn new(value: &str) -> Result<Option<Self>, DescriptionTooLong> {
        let line = value
            .split(|c: char| c.is_whitespace() || c.is_control())
            .filter(|word| !word.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if line.chars().count() > MAX_DESCRIPTION_CHARS {
            return Err(DescriptionTooLong);
        }
        Ok((!line.is_empty()).then_some(Self(line)))
    }

    /// The text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The description is longer than [`MAX_DESCRIPTION_CHARS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the description is longer than {MAX_DESCRIPTION_CHARS} characters")]
pub struct DescriptionTooLong;

/// What the library tells search engines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Discovery {
    /// Whether search engines may show the OPAC's pages (Koha: `OpacMetaRobots`).
    pub engines: bool,
    /// How the library describes itself to them.
    pub description: Option<LibraryDescription>,
}

impl Default for Discovery {
    /// Found, and without a description: a public catalogue nobody finds serves nobody.
    fn default() -> Self {
        Self {
            engines: true,
            description: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_description_is_one_line_within_its_limit() {
        let text = |value: &str| {
            LibraryDescription::new(value).map(|found| found.map(|text| text.as_str().to_owned()))
        };
        assert_eq!(text(" \r\n\t"), Ok(None));
        assert_eq!(
            text("  Biblioteca  do bairro.\r\nAberta\tà noite. "),
            Ok(Some("Biblioteca do bairro. Aberta à noite.".to_owned()))
        );
        assert!(text(&"é".repeat(MAX_DESCRIPTION_CHARS)).is_ok());
        assert_eq!(
            text(&"é".repeat(MAX_DESCRIPTION_CHARS + 1)),
            Err(DescriptionTooLong)
        );
    }
}
