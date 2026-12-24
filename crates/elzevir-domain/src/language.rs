// SPDX-License-Identifier: GPL-3.0-or-later
//! The languages of the interface, and the one an OPAC visitor reads
//! (docs/specs/opac/language.md).

/// Most ranges read from an `Accept-Language` header: a browser sends a handful, and what
/// comes after this many is not worth the time.
const MOST_RANGES: usize = 32;

/// The highest quality of a range, in thousandths.
const WHOLE: u16 = 1000;

/// A language the interface is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Language {
    /// English.
    English,
    /// Brazilian Portuguese.
    Portuguese,
}

impl Language {
    /// Every language the interface is written in.
    pub const ALL: [Self; 2] = [Self::English, Self::Portuguese];

    /// The BCP 47 tag, as `<html lang>` and `elzevir.toml` write it.
    #[must_use]
    pub const fn tag(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Portuguese => "pt-BR",
        }
    }

    /// The language of a tag exactly as [`Self::tag`] writes it.
    #[must_use]
    pub fn from_tag(tag: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|language| language.tag() == tag)
    }

    /// The part of the tag before the region: `pt` for every Portuguese.
    fn primary(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Portuguese => "pt",
        }
    }
}

/// The languages the OPAC offers, each once, the library's preferred first: that one
/// answers whoever asks for none of them (language.md, item 1). Never empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpacLanguages {
    first: Language,
    others: Vec<Language>,
}

impl OpacLanguages {
    /// An OPAC in one language.
    #[must_use]
    pub const fn only(language: Language) -> Self {
        Self {
            first: language,
            others: Vec::new(),
        }
    }

    /// The languages of `list` in its order, a repeated one once; `None` for an empty list.
    #[must_use]
    pub fn of(list: &[Language]) -> Option<Self> {
        let (first, rest) = list.split_first()?;
        let mut languages = Self::only(*first);
        for language in rest {
            if !languages.offers(*language) {
                languages.others.push(*language);
            }
        }
        Some(languages)
    }

    /// The language of whoever asks for none of the offered ones.
    #[must_use]
    pub const fn first(&self) -> Language {
        self.first
    }

    /// Every language offered, the preferred first.
    pub fn iter(&self) -> impl Iterator<Item = Language> + '_ {
        std::iter::once(self.first).chain(self.others.iter().copied())
    }

    /// Whether `language` is offered.
    #[must_use]
    pub fn offers(&self, language: Language) -> bool {
        self.first == language || self.others.contains(&language)
    }

    /// Whether visitors may read the OPAC in more than one language.
    #[must_use]
    pub const fn several(&self) -> bool {
        !self.others.is_empty()
    }

    /// The offered language a browser asks for in `accept_language`, or the library's
    /// preferred one (language.md, items 2 to 4). A region never keeps a reader from their
    /// language: `pt-PT` and `pt` read Brazilian Portuguese.
    ///
    /// Koha: `C4::Languages::accept_language`, whose differences are in the specification.
    #[must_use]
    pub fn for_browser(&self, accept_language: Option<&str>) -> Language {
        if !self.several() {
            return self.first;
        }
        let ranges: Vec<Range<'_>> = accept_language
            .unwrap_or_default()
            .split(',')
            .take(MOST_RANGES)
            .filter_map(Range::read)
            .collect();
        let any = ranges
            .iter()
            .enumerate()
            .find(|(_, range)| range.primary == "*")
            .map(|(place, range)| (range.quality, place));
        // The preferred language comes first here, so it wins a tie no order decides, as
        // between two languages that only `*` names.
        let mut best = (self.first, 0_u16, usize::MAX);
        for language in self.iter() {
            let named = ranges
                .iter()
                .enumerate()
                .filter(|(_, range)| range.primary.eq_ignore_ascii_case(language.primary()))
                .map(|(place, range)| (range.quality, place))
                .min_by_key(|(quality, place)| (std::cmp::Reverse(*quality), *place));
            let Some((quality, place)) = named.or(any) else {
                continue;
            };
            // Quality zero means "not this one".
            let (_, best_quality, best_place) = best;
            if quality == 0 {
                continue;
            }
            if quality > best_quality || (quality == best_quality && place < best_place) {
                best = (language, quality, place);
            }
        }
        best.0
    }
}

/// One range of an `Accept-Language` header.
struct Range<'a> {
    /// The language without its region, or `*`.
    primary: &'a str,
    quality: u16,
}

impl<'a> Range<'a> {
    /// Reads `pt-BR;q=0.8`; `None` for what is not a range.
    fn read(text: &'a str) -> Option<Self> {
        let mut parts = text.split(';').map(str::trim);
        let primary = parts.next()?.split('-').next()?;
        if primary.is_empty() {
            return None;
        }
        let quality = match parts.next() {
            None => WHOLE,
            Some(parameter) => {
                let (name, value) = parameter.split_once('=')?;
                if !name.trim().eq_ignore_ascii_case("q") {
                    return None;
                }
                thousandths(value.trim())?
            }
        };
        Some(Self { primary, quality })
    }
}

/// A quality between `0` and `1`, with at most three decimals, in thousandths.
fn thousandths(text: &str) -> Option<u16> {
    let (whole, decimals) = text.split_once('.').unwrap_or((text, ""));
    if decimals.len() > 3 || !decimals.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let decimals: u16 = format!("{decimals:0<3}").parse().ok()?;
    match whole {
        "0" => Some(decimals),
        "1" if decimals == 0 => Some(WHOLE),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const PORTUGUESE_FIRST: [Language; 2] = [Language::Portuguese, Language::English];
    const ENGLISH_FIRST: [Language; 2] = [Language::English, Language::Portuguese];

    fn read(list: &[Language], header: &str) -> &'static str {
        OpacLanguages::of(list)
            .unwrap()
            .for_browser(Some(header))
            .tag()
    }

    #[test]
    fn tags_round_trip_and_others_are_no_language() {
        for language in Language::ALL {
            assert_eq!(Language::from_tag(language.tag()), Some(language));
        }
        for tag in ["", "pt", "PT-BR", "fr", "en-US"] {
            assert_eq!(Language::from_tag(tag), None, "{tag}");
        }
    }

    #[test]
    fn the_browser_s_preferred_language_answers_whatever_its_region() {
        for list in [&PORTUGUESE_FIRST, &ENGLISH_FIRST] {
            for (header, expected) in [
                ("pt-BR,pt;q=0.9,en-US;q=0.8,en;q=0.7", "pt-BR"),
                ("en-US,en;q=0.9,pt-BR;q=0.8", "en"),
                ("en", "en"),
                ("PT-br", "pt-BR"),
                // Another region of an offered language is that language, and it comes
                // before a second choice named exactly.
                ("pt-PT, en;q=0.5", "pt-BR"),
                ("en-GB;q=0.9,pt-BR;q=0.2", "en"),
                // A language nobody wrote the interface in gives way to the next.
                ("fr-FR,fr;q=0.9,en;q=0.5", "en"),
                ("es;q=1.000, pt;q=0.001", "pt-BR"),
                // The order of the header decides a tie.
                ("en,pt", "en"),
                ("pt,en", "pt-BR"),
                // Quality zero refuses a language.
                ("pt;q=0, *;q=0.1", "en"),
                ("en;q=0, *", "pt-BR"),
            ] {
                assert_eq!(read(list, header), expected, "{header} of {list:?}");
            }
        }
    }

    #[test]
    fn the_library_s_language_answers_whoever_asks_for_none() {
        for header in [
            "",
            "fr,de;q=0.5",
            "*",
            "*;q=0.3",
            ",,;q=1",
            "en;q=2",
            "en;q=0.1234",
            "en;q=x",
            "en;quality=1",
            "en;q",
            "pt;q=0,en;q=0",
        ] {
            assert_eq!(read(&PORTUGUESE_FIRST, header), "pt-BR", "{header}");
            assert_eq!(read(&ENGLISH_FIRST, header), "en", "{header}");
        }
        let languages = OpacLanguages::of(&PORTUGUESE_FIRST).unwrap();
        assert_eq!(languages.for_browser(None), Language::Portuguese);
    }

    #[test]
    fn an_opac_in_one_language_ignores_the_browser() {
        let languages = OpacLanguages::only(Language::Portuguese);
        assert!(!languages.several());
        assert_eq!(languages.for_browser(Some("en")), Language::Portuguese);
    }

    #[test]
    fn a_list_keeps_its_order_and_each_language_once() {
        assert_eq!(OpacLanguages::of(&[]), None);
        let languages = OpacLanguages::of(&[
            Language::Portuguese,
            Language::Portuguese,
            Language::English,
            Language::Portuguese,
        ])
        .unwrap();
        assert_eq!(languages.first(), Language::Portuguese);
        assert_eq!(languages.iter().collect::<Vec<_>>(), PORTUGUESE_FIRST);
        assert!(languages.several());
    }

    #[test]
    fn only_the_start_of_a_very_long_header_is_read() {
        let header = format!("{}en", "fr,".repeat(MOST_RANGES));
        assert_eq!(read(&PORTUGUESE_FIRST, &header), "pt-BR");
    }

    proptest! {
        #[test]
        fn any_header_gives_an_offered_language(header in "\\PC{0,60}", only in any::<bool>()) {
            let languages = if only {
                OpacLanguages::only(Language::English)
            } else {
                OpacLanguages::of(&PORTUGUESE_FIRST).unwrap()
            };
            prop_assert!(languages.offers(languages.for_browser(Some(&header))));
        }
    }
}
