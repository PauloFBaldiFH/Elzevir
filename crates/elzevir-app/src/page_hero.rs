// SPDX-License-Identifier: GPL-3.0-or-later
//! The Hero block: a banner with a title, a subtitle and up to two buttons
//! (docs/specs/interface/page-builder.md, items 12 and 15).

use crate::page_destination::{Destination, DestinationError};
use crate::page_document::{
    BlockFieldError, DocumentProblem, ShortField, TypedBlock, TypedButton, short_text,
};

/// Most buttons of a Hero.
pub const MAX_HERO_BUTTONS: usize = 2;

/// The layer of the library's checked colors under a Hero's text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HeroTone {
    /// The library's accent.
    Accent,
    /// A dark layer.
    Dark,
    /// A light layer.
    Light,
}

impl HeroTone {
    /// Every tone, in the order the form offers them.
    pub const ALL: [Self; 3] = [Self::Accent, Self::Dark, Self::Light];

    /// Its name in the document, the form and the class `pb-tone-{name}`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Accent => "accent",
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }

    /// The tone named `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tone| tone.as_str() == name)
    }
}

/// How tall a Hero is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HeroHeight {
    /// Just its text and buttons.
    Compact,
    /// A tall banner.
    Tall,
}

impl HeroHeight {
    /// Every height, in the order the form offers them.
    pub const ALL: [Self; 2] = [Self::Compact, Self::Tall];

    /// Its name in the document, the form and the class `pb-height-{name}`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Tall => "tall",
        }
    }

    /// The height named `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|height| height.as_str() == name)
    }
}

/// A button of a block: its label, where it goes, and whether it opens in a new tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageButton {
    /// Its label, 1 to the label field's limit.
    pub label: String,
    /// Where it goes.
    pub destination: Destination,
    /// Whether it opens in a new tab (Paulo, 2026-12-06).
    pub new_tab: bool,
}

impl PageButton {
    /// The button typed, with its label checked against `label`'s limit.
    ///
    /// # Errors
    /// [`DocumentProblem`] for the field that breaks its rule; an unknown destination
    /// kind, which no form sends, is [`DocumentProblem::UnknownChoice`].
    pub fn typed(typed: &TypedButton, label: ShortField) -> Result<Self, DocumentProblem> {
        let label = short_text(&typed.label, label, true).map_err(DocumentProblem::Block)?;
        let destination = Destination::typed(&typed.kind, &typed.page, &typed.text).map_err(
            |error| match error {
                DestinationError::UnknownKind => DocumentProblem::UnknownChoice,
                error => DocumentProblem::Block(BlockFieldError::Destination(error)),
            },
        )?;
        Ok(Self {
            label,
            destination,
            new_tab: typed.new_tab,
        })
    }
}

impl From<&PageButton> for TypedButton {
    fn from(button: &PageButton) -> Self {
        Self {
            label: button.label.clone(),
            kind: button.destination.kind().as_str().to_owned(),
            page: match button.destination {
                Destination::Page(page) => page.0.to_string(),
                _ => String::new(),
            },
            text: button.destination.text().to_owned(),
            new_tab: button.new_tab,
        }
    }
}

/// A checked Hero (spec, item 15).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hero {
    /// Its title, 1 to 120 characters on one line.
    pub title: String,
    /// Its subtitle, 0 to 240 characters on one line.
    pub subtitle: String,
    /// The layer under its text.
    pub tone: HeroTone,
    /// How tall it is drawn.
    pub height: HeroHeight,
    /// 0 to [`MAX_HERO_BUTTONS`] buttons; the first is the main one.
    pub buttons: Vec<PageButton>,
}

impl Hero {
    /// The Hero typed in `block`. A button slot left wholly empty is no button.
    ///
    /// # Errors
    /// The button, counted from 1 among the slots, if the problem is in one, and the
    /// problem.
    pub fn typed(block: &TypedBlock) -> Result<Self, (Option<usize>, DocumentProblem)> {
        let whole = |problem| (None, problem);
        let title = short_text(&block.title, ShortField::Title, true)
            .map_err(|error| whole(DocumentProblem::Block(error)))?;
        let subtitle = short_text(&block.subtitle, ShortField::Subtitle, false)
            .map_err(|error| whole(DocumentProblem::Block(error)))?;
        let tone = HeroTone::from_name(&block.tone).ok_or(whole(DocumentProblem::UnknownChoice))?;
        let height =
            HeroHeight::from_name(&block.height).ok_or(whole(DocumentProblem::UnknownChoice))?;
        let mut buttons = Vec::new();
        for (index, typed) in block.buttons.iter().enumerate() {
            if typed.is_empty() {
                continue;
            }
            if buttons.len() == MAX_HERO_BUTTONS {
                return Err((
                    Some(index + 1),
                    DocumentProblem::Block(BlockFieldError::TooManyButtons),
                ));
            }
            let button = PageButton::typed(typed, ShortField::Label)
                .map_err(|problem| (Some(index + 1), problem))?;
            buttons.push(button);
        }
        Ok(Self {
            title,
            subtitle,
            tone,
            height,
            buttons,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contents::ContentId;
    use crate::page_document::ShortProblem;

    fn button(label: &str, kind: &str, text: &str) -> TypedButton {
        TypedButton {
            label: label.to_owned(),
            kind: kind.to_owned(),
            text: text.to_owned(),
            ..TypedButton::default()
        }
    }

    fn hero(title: &str, buttons: Vec<TypedButton>) -> TypedBlock {
        TypedBlock {
            title: title.to_owned(),
            buttons,
            ..TypedBlock::empty(crate::page_document::BlockType::Hero)
        }
    }

    #[test]
    fn a_hero_keeps_its_buttons_in_order_and_skips_empty_slots() {
        let typed = hero(
            " Clube de leitura ",
            vec![
                TypedButton::default(),
                TypedButton {
                    page: "7".to_owned(),
                    new_tab: true,
                    ..button("Inscreva-se", "page", "")
                },
            ],
        );
        let hero = Hero::typed(&typed).unwrap();
        assert_eq!(hero.title, "Clube de leitura");
        assert_eq!(hero.tone, HeroTone::Accent);
        assert_eq!(hero.height, HeroHeight::Compact);
        assert_eq!(
            hero.buttons,
            [PageButton {
                label: "Inscreva-se".to_owned(),
                destination: Destination::Page(ContentId(7)),
                new_tab: true,
            }]
        );
        let back = TypedButton::from(&hero.buttons[0]);
        assert_eq!(back.page, "7");
        assert!(back.new_tab);
    }

    #[test]
    fn a_hero_names_the_field_and_button_it_refuses() {
        assert_eq!(
            Hero::typed(&hero(" ", vec![])),
            Err((
                None,
                DocumentProblem::Block(BlockFieldError::Short(
                    ShortField::Title,
                    ShortProblem::Empty
                ))
            ))
        );
        assert_eq!(
            Hero::typed(&hero(&"a".repeat(121), vec![])).unwrap_err().1,
            DocumentProblem::Block(BlockFieldError::Short(
                ShortField::Title,
                ShortProblem::TooLong
            ))
        );
        let unsafe_button = button("Ver", "outside", "javascript:alert(1)");
        assert_eq!(
            Hero::typed(&hero(
                "Agenda",
                vec![button("Ok", "news", ""), unsafe_button]
            )),
            Err((
                Some(2),
                DocumentProblem::Block(BlockFieldError::Destination(DestinationError::NotSafe))
            ))
        );
        assert_eq!(
            Hero::typed(&hero("Agenda", vec![button("", "path", "/news")])).unwrap_err(),
            (
                Some(1),
                DocumentProblem::Block(BlockFieldError::Short(
                    ShortField::Label,
                    ShortProblem::Empty
                ))
            )
        );
        let three = vec![button("Um", "news", ""); 3];
        assert_eq!(
            Hero::typed(&hero("Agenda", three)).unwrap_err(),
            (
                Some(3),
                DocumentProblem::Block(BlockFieldError::TooManyButtons)
            )
        );
        for (tone, height, kind) in [("pink", "compact", "news"), ("dark", "huge", "news")] {
            let mut typed = hero("Agenda", vec![button("Um", kind, "")]);
            typed.tone = tone.to_owned();
            typed.height = height.to_owned();
            assert_eq!(
                Hero::typed(&typed).unwrap_err().1,
                DocumentProblem::UnknownChoice
            );
        }
        assert_eq!(
            Hero::typed(&hero("Agenda", vec![button("Um", "slider", "")]))
                .unwrap_err()
                .1,
            DocumentProblem::UnknownChoice
        );
    }
}
