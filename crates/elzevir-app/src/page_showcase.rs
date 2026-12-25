// SPDX-License-Identifier: GPL-3.0-or-later
//! The Showcase block: a strip of covers from the catalog, the carousel of task 9.12
//! placed in a page or area (docs/specs/interface/page-builder.md, item 33).

use crate::carousel::{CarouselCount, CarouselSettings, CarouselSource};
use crate::page_document::{BlockFieldError, DocumentProblem, ShortField, TypedBlock, short_text};
use crate::popular::{Use, UsePeriod};
use crate::record_lists::ListId;
use crate::repository::DigitalCollectionId;
use crate::saved_searches::SavedSearchId;

/// Where a Showcase takes its titles from (item 33).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShowcaseSource {
    /// The new titles, as the carousel of task 9.12 reads them.
    NewTitles,
    /// A public list of the library, in its own order.
    List(ListId),
    /// The published deposits of a digital collection, newest first (task 9.11).
    Collection(DigitalCollectionId),
    /// A saved search of the staff, in its own sort, as the OPAC reads it (task 9.10c).
    Search(SavedSearchId),
    /// The most borrowed or most held titles of a period, over everyone
    /// (docs/specs/opac/showcases-of-use.md).
    Popular(Use, UsePeriod),
}

impl ShowcaseSource {
    /// Its value in the form's `<select>`: `new-titles`, `list-{id}`,
    /// `collection-{32 hexadecimal digits}`, `search-{id}`, or `borrowed-{months}` and
    /// `held-{months}`.
    #[must_use]
    pub fn value(self) -> String {
        match self {
            Self::NewTitles => NEW_TITLES.to_owned(),
            Self::List(list) => format!("{LIST}{}", list.0),
            Self::Collection(collection) => format!("{COLLECTION}{:032x}", collection.0),
            Self::Search(search) => format!("{SEARCH}{}", search.0),
            Self::Popular(what, period) => format!("{}-{}", what.as_str(), period.months()),
        }
    }

    /// The source whose form value is `value`.
    #[must_use]
    pub fn from_value(value: &str) -> Option<Self> {
        if value == NEW_TITLES {
            return Some(Self::NewTitles);
        }
        if let Some(id) = value.strip_prefix(COLLECTION) {
            // The 32 digits the form writes, as the repository names a collection.
            return (id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit()))
                .then(|| u128::from_str_radix(id, 16).ok())
                .flatten()
                .map(|id| Self::Collection(DigitalCollectionId(id)));
        }
        if let Some(id) = value.strip_prefix(SEARCH) {
            return positive(id).map(|id| Self::Search(SavedSearchId(id)));
        }
        if let Some(id) = value.strip_prefix(LIST) {
            return positive(id).map(|id| Self::List(ListId(id)));
        }
        // Only what the form writes: `borrowed-3`, never `borrowed-03`.
        Use::ALL
            .into_iter()
            .flat_map(|what| UsePeriod::ALL.map(|period| Self::Popular(what, period)))
            .find(|source| source.value() == value)
    }
}

/// The number written in `id`: only the digits the form writes, no sign, no spaces, and
/// above zero.
fn positive(id: &str) -> Option<i64> {
    if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    id.parse().ok().filter(|id| *id > 0)
}

const NEW_TITLES: &str = "new-titles";
const LIST: &str = "list-";
const COLLECTION: &str = "collection-";
const SEARCH: &str = "search-";

/// A checked Showcase block (item 33).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Showcase {
    /// Its heading, 1 to 120 characters.
    pub heading: String,
    /// Where its titles come from.
    pub source: ShowcaseSource,
    /// How many titles at most, 4 to 24.
    pub count: CarouselCount,
}

impl Showcase {
    /// The Showcase typed in `block`.
    ///
    /// # Errors
    /// The problem: a heading empty or too long, a source the form does not offer, or a
    /// count outside 4 to 24.
    pub fn typed(block: &TypedBlock) -> Result<Self, (Option<usize>, DocumentProblem)> {
        let whole = |problem| (None, problem);
        let heading = short_text(&block.heading, ShortField::Title, true)
            .map_err(|error| whole(DocumentProblem::Block(error)))?;
        let source = ShowcaseSource::from_value(block.source.trim())
            .ok_or_else(|| whole(DocumentProblem::UnknownChoice))?;
        let count = block
            .count
            .trim()
            .parse()
            .ok()
            .and_then(CarouselCount::new)
            .ok_or_else(|| whole(DocumentProblem::Block(BlockFieldError::ShowcaseCount)))?;
        Ok(Self {
            heading,
            source,
            count,
        })
    }

    /// What the carousel reads for it, when its source is one the home carousel also
    /// has: the new titles or a list; `None` for a digital collection or a saved search,
    /// which are read as searches ([`crate::carousel::Carousel::showcase_matching`]), and
    /// for the most used titles, which are counted.
    #[must_use]
    pub const fn settings(&self) -> Option<CarouselSettings> {
        let source = match self.source {
            ShowcaseSource::NewTitles => CarouselSource::NewTitles,
            ShowcaseSource::List(list) => CarouselSource::List(list),
            ShowcaseSource::Collection(_)
            | ShowcaseSource::Search(_)
            | ShowcaseSource::Popular(..) => return None,
        };
        Some(CarouselSettings {
            source,
            count: self.count,
        })
    }
}

impl From<&Showcase> for TypedBlock {
    fn from(showcase: &Showcase) -> Self {
        Self {
            kind: crate::page_document::BlockType::Showcase
                .as_str()
                .to_owned(),
            heading: showcase.heading.clone(),
            source: showcase.source.value(),
            count: showcase.count.get().to_string(),
            ..Self::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page_document::{BlockType, ShortProblem};

    fn typed(heading: &str, source: &str, count: &str) -> TypedBlock {
        TypedBlock {
            heading: heading.to_owned(),
            source: source.to_owned(),
            count: count.to_owned(),
            ..TypedBlock::empty(BlockType::Showcase)
        }
    }

    #[test]
    fn a_showcase_takes_a_heading_a_source_and_a_count() {
        let showcase = Showcase::typed(&typed(" Novidades ", "list-7", "8")).unwrap();
        assert_eq!(showcase.heading, "Novidades");
        assert_eq!(showcase.source, ShowcaseSource::List(ListId(7)));
        assert_eq!(showcase.count.get(), 8);
        assert_eq!(
            TypedBlock::from(&showcase),
            typed("Novidades", "list-7", "8")
        );
        let new = Showcase::typed(&typed("New", "new-titles", "12")).unwrap();
        assert_eq!(new.settings().unwrap().source, CarouselSource::NewTitles);
    }

    #[test]
    fn a_showcase_is_stored_with_its_source_and_read_back() {
        use crate::page_document::PageDocument;
        let document = PageDocument::typed(&[typed("Novidades", "list-7", "8")]).unwrap();
        let json = document.to_json();
        assert!(
            json.contains(r#""source":{"kind":"list","list":7},"count":8"#),
            "{json}"
        );
        assert_eq!(PageDocument::from_json(&json).unwrap(), document);
        for broken in [
            json.replace("\"list\":7", "\"list\":0"),
            json.replace("\"count\":8", "\"count\":30"),
            json.replace("\"kind\":\"list\",\"list\":7", "\"kind\":\"shelf\""),
        ] {
            assert!(PageDocument::from_json(&broken).is_err(), "{broken}");
        }
        let new = PageDocument::typed(&[typed("New", "new-titles", "12")]).unwrap();
        assert!(
            new.to_json().contains(r#""source":{"kind":"new_titles"}"#),
            "{}",
            new.to_json()
        );
        assert_eq!(new.words(), ["New"]);
        let hex = "0123456789abcdef0123456789abcdef";
        let collection =
            PageDocument::typed(&[typed("Teses", &format!("collection-{hex}"), "6")]).unwrap();
        let json = collection.to_json();
        assert!(
            json.contains(&format!(
                r#""source":{{"kind":"collection","collection":"{hex}"}}"#
            )),
            "{json}"
        );
        assert_eq!(PageDocument::from_json(&json).unwrap(), collection);
        assert!(PageDocument::from_json(&json.replace(hex, "0123")).is_err());
        let search = PageDocument::typed(&[typed("Poesia", "search-3", "12")]).unwrap();
        let json = search.to_json();
        assert!(
            json.contains(r#""source":{"kind":"search","search":3}"#),
            "{json}"
        );
        assert_eq!(PageDocument::from_json(&json).unwrap(), search);
        assert!(PageDocument::from_json(&json.replace("\"search\":3", "\"search\":-3")).is_err());
    }

    #[test]
    fn a_collection_and_a_saved_search_are_sources_the_form_offers() {
        let hex = "0000000000000000000000000000002a";
        assert_eq!(
            ShowcaseSource::from_value(&format!("collection-{hex}")),
            Some(ShowcaseSource::Collection(DigitalCollectionId(42)))
        );
        assert_eq!(
            ShowcaseSource::Collection(DigitalCollectionId(42)).value(),
            format!("collection-{hex}")
        );
        assert_eq!(
            ShowcaseSource::from_value("search-9"),
            Some(ShowcaseSource::Search(SavedSearchId(9)))
        );
        assert_eq!(ShowcaseSource::Search(SavedSearchId(9)).value(), "search-9");
        let showcase = Showcase::typed(&typed("A", "search-9", "4")).unwrap();
        assert_eq!(showcase.settings(), None);
    }

    #[test]
    fn the_most_used_titles_are_a_source_and_are_stored_by_use_and_months() {
        use crate::page_document::PageDocument;
        for what in Use::ALL {
            for period in UsePeriod::ALL {
                let source = ShowcaseSource::Popular(what, period);
                assert_eq!(ShowcaseSource::from_value(&source.value()), Some(source));
            }
        }
        let popular = PageDocument::typed(&[typed("Mais lidos", "borrowed-3", "12")]).unwrap();
        let json = popular.to_json();
        assert!(
            json.contains(r#""source":{"kind":"borrowed","months":3}"#),
            "{json}"
        );
        assert_eq!(PageDocument::from_json(&json).unwrap(), popular);
        assert!(PageDocument::from_json(&json.replace("\"months\":3", "\"months\":2")).is_err());
    }

    #[test]
    fn an_empty_block_starts_with_the_new_titles_and_twelve() {
        let empty = TypedBlock::empty(BlockType::Showcase);
        assert_eq!(empty.source, "new-titles");
        assert_eq!(empty.count, "12");
    }

    #[test]
    fn a_showcase_refuses_what_the_form_does_not_offer() {
        let problem = |block: &TypedBlock| Showcase::typed(block).unwrap_err().1;
        assert_eq!(
            problem(&typed(" ", "new-titles", "12")),
            DocumentProblem::Block(BlockFieldError::Short(
                ShortField::Title,
                ShortProblem::Empty
            ))
        );
        assert_eq!(
            problem(&typed(&"a".repeat(121), "new-titles", "12")),
            DocumentProblem::Block(BlockFieldError::Short(
                ShortField::Title,
                ShortProblem::TooLong
            ))
        );
        for source in [
            "",
            "list-",
            "list-0",
            "list--3",
            "list-+3",
            "list- 3",
            "lists-3",
            "saved",
            "search-0",
            "search-x",
            "collection-2a",
            "collection-+123456789abcdef0123456789abcdef",
            "collection-0123456789abcdef0123456789abcdeg",
            "borrowed",
            "borrowed-2",
            "borrowed-03",
            "held-",
        ] {
            assert_eq!(
                problem(&typed("A", source, "12")),
                DocumentProblem::UnknownChoice,
                "{source}"
            );
        }
        for count in ["3", "25", "", "doze", "-4"] {
            assert_eq!(
                problem(&typed("A", "new-titles", count)),
                DocumentProblem::Block(BlockFieldError::ShowcaseCount),
                "{count}"
            );
        }
    }
}
