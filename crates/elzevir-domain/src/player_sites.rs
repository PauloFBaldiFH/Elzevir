// SPDX-License-Identifier: GPL-3.0-or-later
//! The sites of the library whose recordings play on the record
//! (docs/specs/repository/deposit.md, "Audio and video on the record", item 6).

/// How many sites a library names at most.
const MOST: usize = 5;

/// The longest name of a site (RFC 1035, 2.3.4).
const LONGEST: usize = 253;

/// Sites the library keeps recordings in, each by the name of its server. No site when the
/// library named none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlayerSites(Vec<String>);

impl PlayerSites {
    /// The sites `text` names, separated by spaces or commas, each with or without the
    /// `https://` in front. `None` when one of them is no name of a server, or past the most.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let mut sites = Vec::new();
        for written in text
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|written| !written.is_empty())
        {
            let written = written.to_ascii_lowercase();
            let name = written.strip_prefix("https://").unwrap_or(&written);
            let name = name.strip_suffix('/').unwrap_or(name);
            if !is_server(name) {
                return None;
            }
            if !sites.iter().any(|kept| kept == name) {
                sites.push(name.to_owned());
            }
        }
        (sites.len() <= MOST).then_some(Self(sites))
    }

    /// The site of `address`, when it is one of these and is reached by `https`: another way
    /// in would have the browser of a page served by `https` refuse it.
    #[must_use]
    pub fn of(&self, address: &str) -> Option<&str> {
        let rest = strip_https(address)?;
        let server = rest.split(['/', '?', '#', '\\']).next().unwrap_or_default();
        self.0
            .iter()
            .find(|site| site.eq_ignore_ascii_case(server))
            .map(String::as_str)
    }
}

impl std::fmt::Display for PlayerSites {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0.join(" "))
    }
}

/// What follows `https://`, in any case.
fn strip_https(address: &str) -> Option<&str> {
    let (scheme, rest) = address.trim().split_once("://")?;
    scheme.eq_ignore_ascii_case("https").then_some(rest)
}

/// Whether `name` is the full name of a server: labels of letters, digits, and hyphens, two
/// at least.
fn is_server(name: &str) -> bool {
    let label = |label: &str| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    };
    name.len() <= LONGEST && name.contains('.') && name.split('.').all(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sites_are_names_of_servers_written_one_way() {
        let read = |text: &str| PlayerSites::parse(text).map(|sites| sites.to_string());
        for (typed, kept) in [
            ("", Some("")),
            ("  ", Some("")),
            ("Media.Library.example", Some("media.library.example")),
            (
                "https://media.library.example/",
                Some("media.library.example"),
            ),
            (
                "a.example, b.example\na.example",
                Some("a.example b.example"),
            ),
            ("http://a.example", None),
            ("a.example/audio", None),
            ("a.example:8443", None),
            ("user@a.example", None),
            ("*.example", None),
            ("localhost", None),
            ("a..example", None),
            ("-a.example", None),
            ("a.example;", None),
            ("'self'", None),
            ("a.b c.d e.f g.h i.j", Some("a.b c.d e.f g.h i.j")),
            ("a.b c.d e.f g.h i.j k.l", None),
        ] {
            assert_eq!(read(typed).as_deref(), kept, "{typed}");
        }
    }

    #[test]
    fn an_address_is_of_a_site_only_by_https_and_its_whole_name() {
        let sites = PlayerSites::parse("media.example").unwrap();
        for (address, of_it) in [
            ("https://media.example/a.mp3", true),
            ("HTTPS://Media.Example/a.mp3", true),
            ("https://media.example?a.mp3", true),
            ("http://media.example/a.mp3", false),
            ("https://media.example.other.example/a.mp3", false),
            ("https://other.example/media.example/a.mp3", false),
            ("https://media.example@other.example/a.mp3", false),
            ("https://user@media.example/a.mp3", false),
            ("https://media.example:8443/a.mp3", false),
            ("//media.example/a.mp3", false),
            ("media.example/a.mp3", false),
        ] {
            assert_eq!(sites.of(address).is_some(), of_it, "{address}");
        }
        assert_eq!(
            PlayerSites::default().of("https://media.example/a.mp3"),
            None
        );
    }
}
