// SPDX-License-Identifier: GPL-3.0-or-later
//! Where a button of a page goes, and whether it opens in a new tab
//! (docs/specs/interface/page-builder.md, item 12).

use crate::contents::ContentId;

/// Most characters of a destination's search words.
pub const MAX_SEARCH_CHARS: usize = 256;

/// Most characters of a path of this site or an outside address.
pub const MAX_ADDRESS_CHARS: usize = 2_000;

/// The kinds of destination, in the order the form offers them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DestinationKind {
    /// A page, by its number.
    Page,
    /// The news list.
    News,
    /// A catalog search.
    Search,
    /// The patron's account.
    Account,
    /// A path of this site.
    Path,
    /// An address outside the site.
    Outside,
}

impl DestinationKind {
    /// Every kind, in the order the form offers them.
    pub const ALL: [Self; 6] = [
        Self::Page,
        Self::News,
        Self::Search,
        Self::Account,
        Self::Path,
        Self::Outside,
    ];

    /// Its name in the document and in the form.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Page => "page",
            Self::News => "news",
            Self::Search => "search",
            Self::Account => "account",
            Self::Path => "path",
            Self::Outside => "outside",
        }
    }

    /// The kind named `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == name)
    }
}

/// Where a button goes. Every value holds its rule: a path is of this site, and an
/// outside address has a scheme that runs no script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Destination {
    /// A page, drawn at its current address when the reader may see it.
    Page(ContentId),
    /// `/news`.
    News,
    /// `/search?q=` with these words.
    Search(String),
    /// `/conta`.
    Account,
    /// A path that starts with one `/`.
    Path(String),
    /// An `https`, `http`, `mailto` or `tel` address.
    Outside(String),
}

/// Why a destination was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DestinationError {
    /// The kind is none of [`DestinationKind::ALL`], which no form sends.
    #[error("unknown destination kind")]
    UnknownKind,
    /// A page destination names no page.
    #[error("no page was chosen")]
    NoPage,
    /// The search words are nothing but spaces.
    #[error("the search words are empty")]
    SearchEmpty,
    /// The search words pass [`MAX_SEARCH_CHARS`] or hold a control character.
    #[error("the search words are longer than {MAX_SEARCH_CHARS} characters or hold a line break")]
    SearchTooLong,
    /// The path does not start with one `/`, or has a space or a control character.
    #[error("the path must start with one /")]
    NotSameSite,
    /// The address is not `https`, `http` (with a host), `mailto` or `tel`, or has a
    /// space or a control character.
    #[error("the address must start with https://, http://, mailto: or tel:")]
    NotSafe,
    /// The path or address passes [`MAX_ADDRESS_CHARS`].
    #[error("the address is longer than {MAX_ADDRESS_CHARS} characters")]
    AddressTooLong,
}

impl Destination {
    /// The destination typed in a form: its kind's name, the page number chosen for a page,
    /// and the words, path or address typed for the others.
    ///
    /// # Errors
    /// [`DestinationError`] for the rule the typed values break.
    pub fn typed(kind: &str, page: &str, text: &str) -> Result<Self, DestinationError> {
        let kind = DestinationKind::from_name(kind).ok_or(DestinationError::UnknownKind)?;
        let text = text.trim();
        match kind {
            DestinationKind::Page => page
                .trim()
                .parse()
                .ok()
                .filter(|number| *number > 0)
                .map(|number| Self::Page(ContentId(number)))
                .ok_or(DestinationError::NoPage),
            DestinationKind::News => Ok(Self::News),
            DestinationKind::Account => Ok(Self::Account),
            DestinationKind::Search => {
                if text.is_empty() {
                    Err(DestinationError::SearchEmpty)
                } else if text.chars().count() > MAX_SEARCH_CHARS || !plain_words(text) {
                    Err(DestinationError::SearchTooLong)
                } else {
                    Ok(Self::Search(text.to_owned()))
                }
            }
            DestinationKind::Path => address(text, same_site, DestinationError::NotSameSite)
                .map(|path| Self::Path(path.to_owned())),
            DestinationKind::Outside => address(text, outside, DestinationError::NotSafe)
                .map(|address| Self::Outside(address.to_owned())),
        }
    }

    /// Its kind.
    #[must_use]
    pub const fn kind(&self) -> DestinationKind {
        match self {
            Self::Page(_) => DestinationKind::Page,
            Self::News => DestinationKind::News,
            Self::Search(_) => DestinationKind::Search,
            Self::Account => DestinationKind::Account,
            Self::Path(_) => DestinationKind::Path,
            Self::Outside(_) => DestinationKind::Outside,
        }
    }

    /// The words, path or address it holds, as the form shows them; empty for the others.
    #[must_use]
    pub fn text(&self) -> &str {
        match self {
            Self::Search(text) | Self::Path(text) | Self::Outside(text) => text,
            Self::Page(_) | Self::News | Self::Account => "",
        }
    }
}

/// `text` when it fits [`MAX_ADDRESS_CHARS`] and `rule`; `broken` otherwise.
fn address(
    text: &str,
    rule: fn(&str) -> bool,
    broken: DestinationError,
) -> Result<&str, DestinationError> {
    if text.chars().count() > MAX_ADDRESS_CHARS {
        return Err(DestinationError::AddressTooLong);
    }
    if !rule(text) {
        return Err(broken);
    }
    Ok(text)
}

/// Words with no control character, such as a line break.
fn plain_words(text: &str) -> bool {
    !text.chars().any(char::is_control)
}

/// Whether a link the library writes by hand may open `address`: a path of this site or an
/// outside address, by the rules of every destination.
pub(crate) fn kept_address(address: &str) -> bool {
    same_site(address) || outside(address)
}

/// An address with no space and no control character.
fn plain(address: &str) -> bool {
    !address.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// A path of this site: one `/` first, never `//` or `/\`, which browsers take as another
/// host (news-and-pages.md, item 9).
fn same_site(address: &str) -> bool {
    plain(address)
        && address.starts_with('/')
        && !address.starts_with("//")
        && !address.starts_with("/\\")
}

/// An outside address: `mailto:` or `tel:` with something after it, or `https://` or
/// `http://` with a host.
fn outside(address: &str) -> bool {
    if !plain(address) {
        return false;
    }
    let lowered = address.to_ascii_lowercase();
    let after = |scheme: &str| lowered.strip_prefix(scheme).map(str::to_owned);
    if let Some(rest) = after("https://").or_else(|| after("http://")) {
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        return !host.is_empty() && !host.contains('\\');
    }
    after("mailto:")
        .or_else(|| after("tel:"))
        .is_some_and(|rest| !rest.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_keeps_what_it_needs() {
        assert_eq!(
            Destination::typed("page", " 12 ", "ignored"),
            Ok(Destination::Page(ContentId(12)))
        );
        assert_eq!(Destination::typed("news", "", "x"), Ok(Destination::News));
        assert_eq!(
            Destination::typed("account", "", ""),
            Ok(Destination::Account)
        );
        assert_eq!(
            Destination::typed("search", "", "  clube de leitura "),
            Ok(Destination::Search("clube de leitura".to_owned()))
        );
        assert_eq!(
            Destination::typed("path", "", "/page/horario?x=1#fim"),
            Ok(Destination::Path("/page/horario?x=1#fim".to_owned()))
        );
        for address in [
            "https://biblioteca.example/agenda",
            "HTTP://biblioteca.example",
            "mailto:contato@biblioteca.example",
            "tel:+5511900000000",
        ] {
            assert_eq!(
                Destination::typed("outside", "", address),
                Ok(Destination::Outside(address.to_owned()))
            );
        }
    }

    #[test]
    fn an_unsafe_or_empty_destination_is_refused() {
        for (kind, page, text, error) in [
            ("slider", "", "", DestinationError::UnknownKind),
            ("page", "", "", DestinationError::NoPage),
            ("page", "abc", "", DestinationError::NoPage),
            ("page", "0", "", DestinationError::NoPage),
            ("search", "", "  ", DestinationError::SearchEmpty),
            ("search", "", "a\nb", DestinationError::SearchTooLong),
            ("path", "", "page/x", DestinationError::NotSameSite),
            ("path", "", "//outro.example", DestinationError::NotSameSite),
            (
                "path",
                "",
                "/\\outro.example",
                DestinationError::NotSameSite,
            ),
            ("path", "", "/a b", DestinationError::NotSameSite),
            (
                "outside",
                "",
                "javascript:alert(1)",
                DestinationError::NotSafe,
            ),
            ("outside", "", "data:text/html,x", DestinationError::NotSafe),
            ("outside", "", "//outro.example", DestinationError::NotSafe),
            ("outside", "", "https://", DestinationError::NotSafe),
            ("outside", "", "https:///caminho", DestinationError::NotSafe),
            (
                "outside",
                "",
                "https://a\tb.example",
                DestinationError::NotSafe,
            ),
            ("outside", "", "mailto:", DestinationError::NotSafe),
            ("outside", "", "/page/x", DestinationError::NotSafe),
        ] {
            assert_eq!(
                Destination::typed(kind, page, text),
                Err(error),
                "{kind} {page} {text:?}"
            );
        }
        let long = format!("/{}", "a".repeat(MAX_ADDRESS_CHARS));
        assert_eq!(
            Destination::typed("path", "", &long),
            Err(DestinationError::AddressTooLong)
        );
        let longest = format!("/{}", "a".repeat(MAX_ADDRESS_CHARS - 1));
        assert!(Destination::typed("path", "", &longest).is_ok());
        assert_eq!(
            Destination::typed("search", "", &"a".repeat(MAX_SEARCH_CHARS + 1)),
            Err(DestinationError::SearchTooLong)
        );
    }
}
