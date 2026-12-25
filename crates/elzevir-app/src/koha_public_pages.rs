// SPDX-License-Identifier: GPL-3.0-or-later
//! What Koha's OPAC told search engines and its link resolver, for the switch
//! (docs/specs/opac/found-by-search-engines.md, item 19, and docs/specs/opac/full-text.md,
//! items 11 and 12).

use elzevir_domain::discovery::{Discovery, LibraryDescription};

use crate::full_text::{FullText, Resolver};
use crate::material::ContentKind;

/// What a new Koha says to search engines: to leave its pages out.
const KOHA_ROBOTS: &str = "noindex,nofollow";

/// The preferences read here, each with the column of the appearance that keeps it.
pub(crate) const FIELDS: [(&str, &str); 5] = [
    ("OpacMetaDescription", "description"),
    ("OpacMetaRobots", "search_engines"),
    ("OPACShowOpenURL", "resolver_address"),
    ("OpenURLResolverURL", "resolver_address"),
    ("OpenURLText", "resolver_label"),
];

/// The column that does not take `value` for the preference `name`, if it is one of these.
pub(crate) fn refused_by(name: &str, value: &str) -> Option<&'static str> {
    let (known, field) = FIELDS
        .iter()
        .find(|(known, _)| known.eq_ignore_ascii_case(name))?;
    let refused = *known == "OpenURLResolverURL"
        && Resolver::typed(value, "", ContentKind::all().to_vec()).is_err();
    refused.then_some(*field)
}

/// What the switch brings of them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaPublicPages {
    /// What search engines are told, when Koha's library had chosen something.
    pub discovery: Option<Discovery>,
    /// The description was longer than Elzevir's, and was cut.
    pub description_cut: bool,
    /// The ways to the full text, when Koha showed the resolver.
    pub full_text: Option<FullText>,
    /// Koha showed a resolver whose address is not of the web.
    pub resolver_refused: bool,
}

impl KohaPublicPages {
    /// Reads the preferences; `value` gives the text of one, empty when the dump lacks it.
    #[must_use]
    pub fn read<'a>(value: impl Fn(&str) -> &'a str) -> Self {
        let mut pages = Self::default();
        let written = value("OpacMetaDescription");
        let description = LibraryDescription::new(written).unwrap_or_else(|_| {
            pages.description_cut = true;
            let start: String = (written.split_whitespace().collect::<Vec<_>>().join(" "))
                .chars()
                .take(elzevir_domain::discovery::MAX_DESCRIPTION_CHARS)
                .collect();
            LibraryDescription::new(&start).ok().flatten()
        });
        // Koha starts by telling search engines to go away, and few libraries know it: only
        // a text that the library wrote is its choice.
        let robots = value("OpacMetaRobots").to_lowercase().replace(' ', "");
        let chosen = !robots.is_empty() && robots != KOHA_ROBOTS;
        let engines = !chosen
            || !robots
                .split(',')
                .any(|word| matches!(word, "noindex" | "none"));
        if chosen || description.is_some() {
            pages.discovery = Some(Discovery {
                engines,
                description,
            });
        }
        if value("OPACShowOpenURL").trim() == "1" {
            let label = value("OpenURLText");
            let typed = |label| {
                Resolver::typed(
                    value("OpenURLResolverURL"),
                    label,
                    ContentKind::all().to_vec(),
                )
            };
            // Words too long for the link are left out before the resolver is.
            match typed(label).or_else(|_| typed("")) {
                Ok(Some(resolver)) => {
                    pages.full_text = Some(FullText {
                        proxy: None,
                        resolver: Some(resolver),
                    });
                }
                Ok(None) => {}
                Err(_) => pages.resolver_refused = true,
            }
        }
        pages
    }

    /// The lines of the switch's report, without what the library wrote.
    #[must_use]
    pub fn report(&self) -> String {
        let mut text = String::new();
        if let Some(discovery) = &self.discovery {
            text.push_str(if discovery.engines {
                "appearance: search engines may show the OPAC\n"
            } else {
                "appearance: search engines are asked to leave the OPAC out, from OpacMetaRobots\n"
            });
            if discovery.description.is_some() {
                text.push_str(if self.description_cut {
                    "appearance: the description for search engines came from OpacMetaDescription, cut at 300 characters\n"
                } else {
                    "appearance: the description for search engines came from OpacMetaDescription\n"
                });
            }
        }
        if self.full_text.is_some() {
            text.push_str(
                "appearance: the link resolver came from OpenURLResolverURL, for every kind of title; choose the kinds on the Appearance page\n",
            );
        }
        if self.resolver_refused {
            text.push_str(
                "appearance: the address in OpenURLResolverURL is not a web address, left out\n",
            );
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(preferences: &[(&str, &'static str)]) -> KohaPublicPages {
        KohaPublicPages::read(|name| {
            preferences
                .iter()
                .find(|(known, _)| *known == name)
                .map_or("", |(_, value)| value)
        })
    }

    #[test]
    fn a_koha_nobody_changed_brings_nothing() {
        let start = [
            ("OpacMetaRobots", "noindex,nofollow"),
            ("OPACShowOpenURL", "0"),
            ("OpenURLResolverURL", "https://r.example/"),
        ];
        assert_eq!(read(&start), KohaPublicPages::default());
        assert_eq!(read(&start).report(), "");
        assert_eq!(read(&[]), KohaPublicPages::default());
    }

    #[test]
    fn what_the_library_chose_about_search_engines_comes() {
        let engines = |robots: &'static str| {
            read(&[("OpacMetaRobots", robots)])
                .discovery
                .map(|discovery| discovery.engines)
        };
        assert_eq!(engines("noindex"), Some(false));
        assert_eq!(engines("none"), Some(false));
        assert_eq!(engines("index, follow"), Some(true));
        assert_eq!(engines("noindex, nofollow"), None);
        let described = read(&[("OpacMetaDescription", "A biblioteca\r\ndo bairro.")]);
        let discovery = described.discovery.as_ref().unwrap();
        assert!(discovery.engines);
        assert_eq!(
            discovery.description.as_ref().unwrap().as_str(),
            "A biblioteca do bairro."
        );
        assert!(!described.report().contains("bairro"));
        let long: &'static str = Box::leak("é".repeat(400).into_boxed_str());
        let cut = read(&[("OpacMetaDescription", long)]);
        assert!(cut.description_cut && cut.discovery.is_some());
    }

    #[test]
    fn the_resolver_koha_showed_comes_for_every_title() {
        let shown = |address: &'static str, label: &'static str| {
            read(&[
                ("OPACShowOpenURL", "1"),
                ("OpenURLResolverURL", address),
                ("OpenURLText", label),
            ])
        };
        let label = |pages: KohaPublicPages| {
            let resolver = pages.full_text.unwrap().resolver.unwrap();
            resolver.label().map(str::to_owned)
        };
        let address = "https://r.example/find";
        assert_eq!(label(shown(address, "Texto")).as_deref(), Some("Texto"));
        let long: &'static str = Box::leak("x".repeat(61).into_boxed_str());
        assert_eq!(label(shown(address, long)), None);
        assert!(shown("r.example", "").resolver_refused);
        assert_eq!(shown("", "Texto"), KohaPublicPages::default());
    }
}
