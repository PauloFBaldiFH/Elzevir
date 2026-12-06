// SPDX-License-Identifier: GPL-3.0-or-later
//! The Links block: a row of buttons, a grid of tiles like the staff home's modules, or a
//! list, each item going to a destination (docs/specs/interface/page-builder.md, items 12,
//! 27 and 29).

use crate::page_document::{BlockFieldError, DocumentProblem, ShortField, TypedBlock, short_text};
use crate::page_hero::PageButton;

/// Most items of a Links block (spec, item 27).
pub const MAX_LINK_ITEMS: usize = 12;

/// How a Links block is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LinkStyle {
    /// A row of buttons that wraps.
    Buttons,
    /// A grid of tiles with icon, label and description, like the staff home's modules.
    Tiles,
    /// One item per line, with its description.
    List,
}

impl LinkStyle {
    /// Every style, in the order the form offers them.
    pub const ALL: [Self; 3] = [Self::Buttons, Self::Tiles, Self::List];

    /// Its name in the document, the form and the class `pb-links-{name}`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Buttons => "buttons",
            Self::Tiles => "tiles",
            Self::List => "list",
        }
    }

    /// The style named `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|style| style.as_str() == name)
    }
}

/// An icon of the fixed list (spec, item 29); never an upload.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PageIcon {
    /// A book.
    Book,
    /// A calendar.
    Calendar,
    /// A clock.
    Clock,
    /// News.
    News,
    /// Lists.
    Lists,
    /// The digital repository.
    Repository,
    /// A search.
    Search,
    /// Patrons.
    Patrons,
    /// A place.
    Place,
    /// A phone.
    Phone,
    /// E-mail.
    Email,
    /// A wireless network.
    Wireless,
    /// A computer.
    Computer,
    /// A form.
    Form,
    /// Accessibility.
    Accessibility,
    /// Children.
    Children,
}

impl PageIcon {
    /// Every icon, in the order the form offers them.
    pub const ALL: [Self; 16] = [
        Self::Book,
        Self::Calendar,
        Self::Clock,
        Self::News,
        Self::Lists,
        Self::Repository,
        Self::Search,
        Self::Patrons,
        Self::Place,
        Self::Phone,
        Self::Email,
        Self::Wireless,
        Self::Computer,
        Self::Form,
        Self::Accessibility,
        Self::Children,
    ];

    /// Its name in the document and the form.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Book => "book",
            Self::Calendar => "calendar",
            Self::Clock => "clock",
            Self::News => "news",
            Self::Lists => "lists",
            Self::Repository => "repository",
            Self::Search => "search",
            Self::Patrons => "patrons",
            Self::Place => "place",
            Self::Phone => "phone",
            Self::Email => "email",
            Self::Wireless => "wireless",
            Self::Computer => "computer",
            Self::Form => "form",
            Self::Accessibility => "accessibility",
            Self::Children => "children",
        }
    }

    /// The icon named `name`; an empty name is none.
    ///
    /// # Errors
    /// [`DocumentProblem::UnknownChoice`] for a name of no icon.
    pub fn typed(name: &str) -> Result<Option<Self>, DocumentProblem> {
        if name.is_empty() {
            return Ok(None);
        }
        Self::ALL
            .into_iter()
            .find(|icon| icon.as_str() == name)
            .map(Some)
            .ok_or(DocumentProblem::UnknownChoice)
    }
}

/// One item of a Links block: a button with an optional description and icon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkItem {
    /// Its label, where it goes and how it opens.
    pub button: PageButton,
    /// Its description, 0 to 160 characters, shown by the tiles and the list.
    pub description: String,
    /// Its icon, if any.
    pub icon: Option<PageIcon>,
}

/// A checked Links block (spec, item 27).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Links {
    /// Its heading, 0 to 120 characters; empty for none.
    pub heading: String,
    /// How it is drawn.
    pub style: LinkStyle,
    /// 1 to [`MAX_LINK_ITEMS`] items.
    pub items: Vec<LinkItem>,
}

impl Links {
    /// The Links block typed in `block`. An item slot left wholly empty is no item.
    ///
    /// # Errors
    /// The item, counted from 1 among the slots, if the problem is in one, and the problem.
    pub fn typed(block: &TypedBlock) -> Result<Self, (Option<usize>, DocumentProblem)> {
        let whole = |problem| (None, problem);
        let heading = short_text(&block.heading, ShortField::Title, false)
            .map_err(|error| whole(DocumentProblem::Block(error)))?;
        let style =
            LinkStyle::from_name(&block.style).ok_or(whole(DocumentProblem::UnknownChoice))?;
        let mut items = Vec::new();
        for (index, typed) in block.buttons.iter().enumerate() {
            if typed.is_empty() {
                continue;
            }
            let item = |problem| (Some(index + 1), problem);
            if items.len() == MAX_LINK_ITEMS {
                return Err(item(DocumentProblem::Block(BlockFieldError::TooManyItems)));
            }
            let button = PageButton::typed(typed, ShortField::ItemLabel).map_err(item)?;
            let description = short_text(&typed.description, ShortField::Description, false)
                .map_err(|error| item(DocumentProblem::Block(error)))?;
            let icon = PageIcon::typed(&typed.icon).map_err(item)?;
            items.push(LinkItem {
                button,
                description,
                icon,
            });
        }
        if items.is_empty() {
            return Err(whole(DocumentProblem::Block(BlockFieldError::NoItems)));
        }
        Ok(Self {
            heading,
            style,
            items,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page_document::{BlockType, PageDocument, ShortProblem, TypedButton};

    fn item(label: &str, icon: &str) -> TypedButton {
        TypedButton {
            label: label.to_owned(),
            kind: "news".to_owned(),
            icon: icon.to_owned(),
            ..TypedButton::default()
        }
    }

    fn links(style: &str, items: Vec<TypedButton>) -> TypedBlock {
        TypedBlock {
            style: style.to_owned(),
            buttons: items,
            ..TypedBlock::empty(BlockType::Links)
        }
    }

    #[test]
    fn links_keep_their_items_and_round_trip() {
        let mut typed = links(
            "tiles",
            vec![item("Notícias", "news"), TypedButton::default()],
        );
        typed.heading = "Serviços".to_owned();
        typed.buttons[0].description = "O que há de novo".to_owned();
        let document = PageDocument::typed(&[typed]).unwrap();
        let json = document.to_json();
        assert_eq!(
            json,
            r#"{"v":1,"blocks":[{"type":"links","heading":"Serviços","style":"tiles","items":[{"label":"Notícias","description":"O que há de novo","icon":"news","to":{"kind":"news"}}]}]}"#
        );
        assert_eq!(PageDocument::from_json(&json).unwrap(), document);
        for odd in [
            r#"{"v":1,"blocks":[{"type":"links","style":"tiles","items":[{"label":"a","to":{"kind":"news"},"color":"red"}]}]}"#,
            r#"{"v":1,"blocks":[{"type":"links","style":"tiles","items":[]}]}"#,
            r#"{"v":1,"blocks":[{"type":"links","style":"slides","items":[{"label":"a","to":{"kind":"news"}}]}]}"#,
            r#"{"v":1,"blocks":[{"type":"links","style":"list","items":[{"label":"a","icon":"rocket","to":{"kind":"news"}}]}]}"#,
        ] {
            assert!(PageDocument::from_json(odd).is_err(), "{odd}");
        }
    }

    #[test]
    fn links_name_the_item_they_refuse() {
        let twelve = vec![item("Um", ""); MAX_LINK_ITEMS];
        assert!(Links::typed(&links("buttons", twelve.clone())).is_ok());
        let mut thirteen = twelve;
        thirteen.push(item("Treze", ""));
        assert_eq!(
            Links::typed(&links("buttons", thirteen)).unwrap_err(),
            (
                Some(13),
                DocumentProblem::Block(BlockFieldError::TooManyItems)
            )
        );
        assert_eq!(
            Links::typed(&links("list", vec![TypedButton::default()])).unwrap_err(),
            (None, DocumentProblem::Block(BlockFieldError::NoItems))
        );
        let mut long = item(&"a".repeat(61), "");
        assert_eq!(
            Links::typed(&links("list", vec![long.clone()])).unwrap_err(),
            (
                Some(1),
                DocumentProblem::Block(BlockFieldError::Short(
                    ShortField::ItemLabel,
                    ShortProblem::TooLong
                ))
            )
        );
        long.label = "Ok".to_owned();
        long.description = "d".repeat(161);
        assert_eq!(
            Links::typed(&links("list", vec![long])).unwrap_err().1,
            DocumentProblem::Block(BlockFieldError::Short(
                ShortField::Description,
                ShortProblem::TooLong
            ))
        );
        assert_eq!(
            Links::typed(&links("list", vec![item("Ok", "rocket")])).unwrap_err(),
            (Some(1), DocumentProblem::UnknownChoice)
        );
        assert_eq!(
            Links::typed(&links("slides", vec![item("Ok", "")])).unwrap_err(),
            (None, DocumentProblem::UnknownChoice)
        );
    }
}
