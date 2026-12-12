// SPDX-License-Identifier: GPL-3.0-or-later
//! The Showcase block: a strip of covers from the catalog, the carousel of task 9.12
//! placed in a page or area (docs/specs/interface/page-builder.md, item 33).

use crate::carousel::{CarouselCount, CarouselSettings, CarouselSource};
use crate::page_document::{BlockFieldError, DocumentProblem, ShortField, TypedBlock, short_text};
use crate::record_lists::ListId;

/// Where a Showcase takes its titles from (item 33).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShowcaseSource {
    /// The new titles, as the carousel of task 9.12 reads them.
    NewTitles,
    /// A public list of the library, in its own order.
    List(ListId),
}

impl ShowcaseSource {
    /// Its value in the form's `<select>`: `new-titles` or `list-{id}`.
    #[must_use]
    pub fn value(self) -> String {
        match self {
            Self::NewTitles => NEW_TITLES.to_owned(),
            Self::List(list) => format!("{LIST}{}", list.0),
        }
    }

    /// The source whose form value is `value`.
    #[must_use]
    pub fn from_value(value: &str) -> Option<Self> {
        if value == NEW_TITLES {
            return Some(Self::NewTitles);
        }
        let id = value.strip_prefix(LIST)?;
        // Only the digits the form writes: no sign, no spaces.
        if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        id.parse()
            .ok()
            .filter(|id| *id > 0)
            .map(|id| Self::List(ListId(id)))
    }
}

const NEW_TITLES: &str = "new-titles";
const LIST: &str = "list-";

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

    /// What the carousel reads for it.
    #[must_use]
    pub const fn settings(&self) -> CarouselSettings {
        CarouselSettings {
            source: match self.source {
                ShowcaseSource::NewTitles => CarouselSource::NewTitles,
                ShowcaseSource::List(list) => CarouselSource::List(list),
            },
            count: self.count,
        }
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
        assert_eq!(new.settings().source, CarouselSource::NewTitles);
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
            "", "list-", "list-0", "list--3", "list-+3", "list- 3", "lists-3", "saved",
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
