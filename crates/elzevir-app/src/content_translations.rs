// SPDX-License-Identifier: GPL-3.0-or-later
//! The texts of a news item, page or area entry in other languages
//! (docs/specs/opac/language.md, items 16 to 21).
//!
//! A content keeps its own text, the one the library wrote first, and may have one more for
//! each other language. Only the title and the text change with the language: the days, the
//! branch, the audience, the position and the address are the content's.

use elzevir_domain::language::Language;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::contents::{Content, ContentBody, ContentTitle};

/// What a content says in one language.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContentTranslation {
    /// Its title there.
    pub title: ContentTitle,
    /// Its text there: Markdown, or blocks where the content takes them.
    pub body: ContentBody,
}

/// A stored translation, for its editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredTranslation {
    /// The language it is in.
    pub language: Language,
    /// What it says.
    pub said: ContentTranslation,
    /// The login of who wrote it last, if that account still exists.
    pub author: Option<String>,
    /// When it was written last.
    pub updated_at: Timestamp,
    /// Its version, for an edit.
    pub row_version: i64,
}

impl StoredTranslation {
    /// Whether the content's own text was saved after this one was, so this one may no
    /// longer say the same.
    #[must_use]
    pub fn behind(&self, content: &Content) -> bool {
        content.updated_at > self.updated_at
    }
}

/// A language a content is written in besides its own, for the staff list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WrittenLanguage {
    /// The language.
    pub language: Language,
    /// Whether the content's own text was saved after that one was.
    pub behind: bool,
}

impl Content {
    /// The content as `translation`, in `language`, says it. A text the content no longer
    /// takes where it now shows (blocks in an area that has only Markdown) is left aside, and
    /// the content keeps its own.
    pub fn say_in(&mut self, language: Language, translation: ContentTranslation) {
        if translation.body.takes(&self.draft.dates).is_err() {
            return;
        }
        self.draft.title = translation.title;
        self.draft.body = translation.body;
        self.language = Some(language);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contents::{
        BlockPlace, ContentAudience, ContentDates, ContentDraft, ContentId, ContentText,
    };
    use crate::page_document::{PageDocument, TypedBlock};

    fn content(dates: ContentDates) -> Content {
        Content {
            id: ContentId(1),
            draft: ContentDraft {
                dates,
                title: ContentTitle::new("Horário").unwrap(),
                body: ContentBody::Markdown(ContentText::new("Das 8 às 18.").unwrap()),
                audience: ContentAudience::Opac,
                branch: None,
                position: None,
            },
            language: None,
            slug: None,
            author: None,
            updated_at: Timestamp::from_second(100).unwrap(),
            row_version: 3,
        }
    }

    fn blocks() -> ContentBody {
        ContentBody::Blocks(
            PageDocument::typed(&[TypedBlock {
                kind: "text".to_owned(),
                text: "From 8 to 18.".to_owned(),
                ..TypedBlock::default()
            }])
            .unwrap(),
        )
    }

    fn said(body: ContentBody) -> ContentTranslation {
        ContentTranslation {
            title: ContentTitle::new("Opening hours").unwrap(),
            body,
        }
    }

    #[test]
    fn a_translation_changes_the_words_and_nothing_else() {
        let mut page = content(ContentDates::listed_page());
        let before = page.clone();
        page.say_in(Language::English, said(blocks()));
        assert_eq!(page.draft.title.as_str(), "Opening hours");
        assert_eq!(page.draft.body, blocks());
        assert_eq!(page.language, Some(Language::English));
        assert_eq!(page.draft.dates, before.draft.dates);
        assert_eq!(page.slug, before.slug);
    }

    #[test]
    fn a_text_the_place_does_not_take_leaves_the_content_with_its_own() {
        let mut entry = content(ContentDates::Block(BlockPlace::OpacSignIn));
        let before = entry.clone();
        entry.say_in(Language::English, said(blocks()));
        assert_eq!(entry, before);
    }

    #[test]
    fn a_translation_is_behind_once_the_own_text_is_saved_after_it() {
        let page = content(ContentDates::listed_page());
        let at = |second| StoredTranslation {
            language: Language::English,
            said: said(blocks()),
            author: None,
            updated_at: Timestamp::from_second(second).unwrap(),
            row_version: 1,
        };
        assert!(at(99).behind(&page));
        assert!(!at(100).behind(&page));
        assert!(!at(101).behind(&page));
    }
}
