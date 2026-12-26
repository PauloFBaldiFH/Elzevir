// SPDX-License-Identifier: GPL-3.0-or-later
//! What Koha's OPAC told search engines and its link resolver, for the switch
//! (docs/specs/opac/found-by-search-engines.md, item 19, and docs/specs/opac/full-text.md,
//! items 11 and 12, and docs/specs/opac/title-elsewhere.md, items 7 and 8).

use elzevir_domain::discovery::{Discovery, LibraryDescription};
use elzevir_domain::elsewhere::Place;

use crate::full_text::{FullText, Resolver};
use crate::material::ContentKind;

/// What a new Koha says to search engines: to leave its pages out.
const KOHA_ROBOTS: &str = "noindex,nofollow";

/// The preferences read here, each with the column of the appearance that keeps it.
pub(crate) const FIELDS: [(&str, &str); 6] = [
    ("OpacMetaDescription", "description"),
    ("OpacMetaRobots", "search_engines"),
    ("OPACShowOpenURL", "resolver_address"),
    ("OpenURLResolverURL", "resolver_address"),
    ("OpenURLText", "resolver_label"),
    ("OPACSearchForTitleIn", "elsewhere"),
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
    /// The other catalogs Koha's records led to, when not the ones a new library has.
    pub elsewhere: Option<Vec<Place>>,
    /// How many of Koha's links lead to a place that is not on the list.
    pub other_places: usize,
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

    /// Reads the links of `OPACSearchForTitleIn`, HTML that the library wrote; `None` when
    /// the dump lacks it.
    #[must_use]
    pub fn with_elsewhere(mut self, html: Option<&str>) -> Self {
        let Some(html) = html else {
            return self;
        };
        let mut places = Vec::new();
        for link in html.split("href=").skip(1) {
            let address = (link.trim_start_matches(['"', '\'', ' ']))
                .split(['"', '\'', ' ', '>'])
                .next()
                .unwrap_or_default()
                .to_lowercase();
            match Place::ALL
                .into_iter()
                .find(|place| address.contains(place.site()))
            {
                Some(place) if places.contains(&place) => {}
                Some(place) => places.push(place),
                None => self.other_places += 1,
            }
        }
        places.sort_by_key(|place| Place::ALL.iter().position(|known| known == place));
        self.elsewhere = (places != Place::START).then_some(places);
        self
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
        if let Some(places) = &self.elsewhere {
            let names: Vec<&str> = places.iter().map(|place| place.name()).collect();
            text.push_str("appearance: records lead to the same title in ");
            text.push_str(&if names.is_empty() {
                "no other catalog".to_owned()
            } else {
                names.join(", ")
            });
            text.push_str(", from OPACSearchForTitleIn\n");
        }
        if self.other_places > 0 {
            text.push_str("appearance: ");
            text.push_str(&self.other_places.to_string());
            text.push_str(
                " links of OPACSearchForTitleIn lead to places that are not on the list, left out\n",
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

    #[test]
    fn the_links_koha_had_become_places_of_the_list() {
        let read = |html| KohaPublicPages::default().with_elsewhere(html);
        let start = r#"<a href="https://worldcat.org/search?q={TITLE}">W</a>
            <a href="https://scholar.google.com/scholar?q={TITLE}">G</a>
            <a href="https://www.bookfinder.com/search/?title={TITLE}">B</a>
            <a href="https://openlibrary.org/search?title=({TITLE})">O</a>"#;
        assert_eq!(read(Some(start)), KohaPublicPages::default());
        assert_eq!(read(None), KohaPublicPages::default());
        assert_eq!(read(Some("")).elsewhere, Some(Vec::new()));
        let own = read(Some(
            "<a href='https://loja.example/?t={TITLE}'>worldcat.org</a> \
             <a href='https://books.google.com.br/books?q={TITLE}'>Livros</a>",
        ));
        assert_eq!(own.elsewhere, Some(vec![Place::GoogleBooks]));
        assert_eq!(own.other_places, 1);
        assert!(!own.report().contains("loja"));
    }
}
