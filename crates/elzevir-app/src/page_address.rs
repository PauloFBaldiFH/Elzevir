// SPDX-License-Identifier: GPL-3.0-or-later
//! The address name of a page, as in `/page/horario-de-funcionamento`
//! (docs/specs/interface/page-builder.md, items 1 and 2).

use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::contents::{ContentFieldError, ContentId};

/// Most characters of an address name (spec, item 1).
pub const MAX_SLUG_CHARS: usize = 80;

/// An address name: 1 to [`MAX_SLUG_CHARS`] characters among `a` to `z`, `0` to `9` and
/// `-`, not starting or ending with `-`, without `--`, and not digits only, so that
/// `/page/12` is always a page number.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PageSlug(String);

impl PageSlug {
    /// Checks `typed` as an address name, with spaces at the ends trimmed.
    ///
    /// # Errors
    /// [`ContentFieldError`] naming the rule it breaks.
    pub fn new(typed: &str) -> Result<Self, ContentFieldError> {
        let slug = typed.trim();
        if slug.chars().count() > MAX_SLUG_CHARS {
            return Err(ContentFieldError::SlugTooLong);
        }
        let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        if slug.is_empty()
            || !slug.chars().all(allowed)
            || slug.starts_with('-')
            || slug.ends_with('-')
            || slug.contains("--")
        {
            return Err(ContentFieldError::SlugCharacters);
        }
        if slug.chars().all(|c| c.is_ascii_digit()) {
            return Err(ContentFieldError::SlugDigits);
        }
        Ok(Self(slug.to_owned()))
    }

    /// The name a title gives (spec, item 1): accents dropped by Unicode decomposition,
    /// letters lowered, every other run of characters one `-`, cut at a word under
    /// [`MAX_SLUG_CHARS`]. `None` when nothing usable is left, or only digits.
    #[must_use]
    pub fn from_title(title: &str) -> Option<Self> {
        let mut words = String::with_capacity(title.len());
        let mut pending_dash = false;
        for c in title.nfd().filter(|c| !is_combining_mark(*c)) {
            let c = c.to_ascii_lowercase();
            if c.is_ascii_lowercase() || c.is_ascii_digit() {
                if pending_dash && !words.is_empty() {
                    words.push('-');
                }
                pending_dash = false;
                words.push(c);
            } else {
                pending_dash = true;
            }
        }
        Self::new(&cut(&words, MAX_SLUG_CHARS)).ok()
    }

    /// `page-{id}`, the name of a page whose title gives none.
    #[must_use]
    pub fn numbered(id: ContentId) -> Self {
        Self(format!("page-{}", id.0))
    }

    /// The name followed by `-{number}`, cut so that the whole stays within
    /// [`MAX_SLUG_CHARS`], for a name another page already has.
    #[must_use]
    pub fn with_suffix(&self, number: usize) -> Self {
        let suffix = format!("-{number}");
        let room = MAX_SLUG_CHARS.saturating_sub(suffix.len());
        let base = cut(&self.0, room);
        Self(format!("{base}{suffix}"))
    }

    /// The name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// `words` (ASCII, joined by single `-`) cut at a `-` so it has at most `room` characters.
fn cut(words: &str, room: usize) -> String {
    if words.len() <= room {
        return words.to_owned();
    }
    // The words are ASCII, so a byte is a character and any index is a boundary.
    let head = words.get(..room).unwrap_or(words);
    let at_word = match words.as_bytes().get(room) {
        Some(b'-') => head,
        _ => head.rsplit_once('-').map_or(head, |(before, _)| before),
    };
    at_word.trim_end_matches('-').to_owned()
}

/// The page number an address stands for, when it is digits only (spec, item 2).
#[must_use]
pub fn page_number(address: &str) -> Option<ContentId> {
    if address.is_empty() || !address.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    address.parse().ok().map(ContentId)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_gives_its_name_without_accents() {
        let name = |title: &str| PageSlug::from_title(title).map(|slug| slug.0);
        assert_eq!(
            name("Horário de funcionamento").as_deref(),
            Some("horario-de-funcionamento")
        );
        assert_eq!(name("Ação Cultural!!").as_deref(), Some("acao-cultural"));
        assert_eq!(name("  Regras — 2026 ").as_deref(), Some("regras-2026"));
        assert_eq!(name("ÇÃO çÃo").as_deref(), Some("cao-cao"));
        assert_eq!(name("2026"), None);
        assert_eq!(name("!!!"), None);
        assert_eq!(name("Ελληνικά"), None);
    }

    #[test]
    fn a_long_title_is_cut_at_a_word() {
        let title = "palavra ".repeat(20);
        let slug = PageSlug::from_title(&title).unwrap();
        assert!(slug.as_str().len() <= MAX_SLUG_CHARS, "{}", slug.as_str());
        assert!(slug.as_str().ends_with("palavra"), "{}", slug.as_str());
        let one_word = "a".repeat(100);
        assert_eq!(
            PageSlug::from_title(&one_word).unwrap().as_str().len(),
            MAX_SLUG_CHARS
        );
    }

    #[test]
    fn typed_names_follow_the_rules() {
        assert_eq!(PageSlug::new(" regras-2 ").unwrap().as_str(), "regras-2");
        for (typed, error) in [
            ("Horário", ContentFieldError::SlugCharacters),
            ("Regras", ContentFieldError::SlugCharacters),
            ("-a", ContentFieldError::SlugCharacters),
            ("a-", ContentFieldError::SlugCharacters),
            ("a--b", ContentFieldError::SlugCharacters),
            ("a b", ContentFieldError::SlugCharacters),
            ("a/b", ContentFieldError::SlugCharacters),
            ("", ContentFieldError::SlugCharacters),
            ("123", ContentFieldError::SlugDigits),
        ] {
            assert_eq!(PageSlug::new(typed), Err(error), "{typed}");
        }
        assert_eq!(
            PageSlug::new(&"a".repeat(81)),
            Err(ContentFieldError::SlugTooLong)
        );
        assert!(PageSlug::new(&"a".repeat(80)).is_ok());
    }

    #[test]
    fn a_suffix_keeps_the_name_within_its_limit() {
        let slug = PageSlug::new("regras").unwrap();
        assert_eq!(slug.with_suffix(2).as_str(), "regras-2");
        let long = PageSlug::new(&format!("{}-fim", "b".repeat(76))).unwrap();
        let numbered = long.with_suffix(12);
        assert!(numbered.as_str().len() <= MAX_SLUG_CHARS);
        assert!(
            PageSlug::new(numbered.as_str()).is_ok(),
            "{}",
            numbered.as_str()
        );
        assert_eq!(PageSlug::numbered(ContentId(7)).as_str(), "page-7");
    }

    #[test]
    fn digits_only_are_a_page_number() {
        assert_eq!(page_number("12"), Some(ContentId(12)));
        assert_eq!(page_number("regras"), None);
        assert_eq!(page_number("12a"), None);
        assert_eq!(page_number(""), None);
        assert_eq!(page_number("+12"), None);
        assert_eq!(page_number("99999999999999999999"), None);
    }
}
