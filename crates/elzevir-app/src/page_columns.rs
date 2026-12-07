// SPDX-License-Identifier: GPL-3.0-or-later
//! The Columns block: two cells side by side, each a Markdown text or an image with its
//! description, in a ratio the librarian picks; on a narrow screen the cells stack, left
//! first (docs/specs/interface/page-builder.md, item 30).

use crate::content_images::ImageId;
use crate::page_document::{BlockFieldError, DocumentProblem, ShortField, TypedBlock, short_text};
use crate::page_hero::typed_image;

/// The cells of a Columns block (spec, item 30).
pub const COLUMN_CELLS: usize = 2;

/// Most characters of a text cell (spec, item 30).
pub const MAX_CELL_TEXT: usize = 20_000;

/// How the width is shared between the two cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ColumnRatio {
    /// Half and half.
    Even,
    /// The left cell twice as wide.
    WideLeft,
    /// The right cell twice as wide.
    WideRight,
}

impl ColumnRatio {
    /// Every ratio, in the order the form offers them.
    pub const ALL: [Self; 3] = [Self::Even, Self::WideLeft, Self::WideRight];

    /// Its name in the document and the form.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Even => "even",
            Self::WideLeft => "wide-left",
            Self::WideRight => "wide-right",
        }
    }

    /// The ratio named `name`; an empty name is half and half.
    ///
    /// # Errors
    /// [`DocumentProblem::UnknownChoice`] for any other name.
    pub fn typed(name: &str) -> Result<Self, DocumentProblem> {
        if name.trim().is_empty() {
            return Ok(Self::Even);
        }
        Self::ALL
            .into_iter()
            .find(|ratio| ratio.as_str() == name.trim())
            .ok_or(DocumentProblem::UnknownChoice)
    }
}

/// What a cell holds, as named in the document and the form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CellKind {
    /// A Markdown text.
    Text,
    /// An image with its description.
    Image,
}

impl CellKind {
    /// Both kinds, in the order the form offers them.
    pub const ALL: [Self; 2] = [Self::Text, Self::Image];

    /// Its name in the document and the form.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Image => "image",
        }
    }
}

/// A cell as typed in the form, before it is checked.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TypedCell {
    /// The kind's name; empty is a text.
    pub kind: String,
    /// The Markdown text of a text cell.
    pub text: String,
    /// The image's address `/media/{id}` of an image cell.
    pub image: String,
    /// The image's description, its text alternative.
    pub description: String,
    /// The image's caption, shown under it.
    pub caption: String,
}

/// One checked cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cell {
    /// A Markdown text, 1 to [`MAX_CELL_TEXT`] characters.
    Text(String),
    /// An image the server keeps.
    Image(CellImage),
}

/// An image cell: the image, what it shows for those who cannot see it, and a caption.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CellImage {
    /// The image.
    pub image: ImageId,
    /// Its text alternative, 1 to 250 characters.
    pub description: String,
    /// Its caption, 0 to 250 characters; empty for none.
    pub caption: String,
}

/// A checked Columns block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Columns {
    /// How the width is shared.
    pub ratio: ColumnRatio,
    /// The left and right cells.
    pub cells: [Cell; COLUMN_CELLS],
}

impl Columns {
    /// The Columns block typed in `block`.
    ///
    /// # Errors
    /// The cell, counted from 1, if the problem is in one, and the problem.
    pub fn typed(block: &TypedBlock) -> Result<Self, (Option<usize>, DocumentProblem)> {
        let ratio = ColumnRatio::typed(&block.ratio).map_err(|problem| (None, problem))?;
        if block.cells.len() != COLUMN_CELLS {
            return Err((None, DocumentProblem::Block(BlockFieldError::Cells)));
        }
        let mut cells =
            block.cells.iter().enumerate().map(|(index, cell)| {
                Cell::typed(cell).map_err(|problem| (Some(index + 1), problem))
            });
        match (cells.next(), cells.next()) {
            (Some(left), Some(right)) => Ok(Self {
                ratio,
                cells: [left?, right?],
            }),
            _ => Err((None, DocumentProblem::Block(BlockFieldError::Cells))),
        }
    }

    /// Characters of Markdown its cells hold, counted against the document's limit.
    #[must_use]
    pub fn markdown_chars(&self) -> usize {
        self.cells
            .iter()
            .map(|cell| match cell {
                Cell::Text(text) => text.chars().count(),
                Cell::Image(_) => 0,
            })
            .sum()
    }

    /// The images its cells show, left first.
    pub fn images(&self) -> impl Iterator<Item = ImageId> + '_ {
        self.cells.iter().filter_map(|cell| match cell {
            Cell::Image(image) => Some(image.image),
            Cell::Text(_) => None,
        })
    }
}

impl Cell {
    /// The cell typed in the form.
    ///
    /// # Errors
    /// What is wrong with it.
    fn typed(typed: &TypedCell) -> Result<Self, DocumentProblem> {
        match typed.kind.trim() {
            "" | "text" => {
                let text = typed.text.trim();
                if text.is_empty() {
                    return Err(DocumentProblem::Block(BlockFieldError::CellTextEmpty));
                }
                if text.chars().count() > MAX_CELL_TEXT {
                    return Err(DocumentProblem::Block(BlockFieldError::CellTextTooLong));
                }
                Ok(Self::Text(text.to_owned()))
            }
            "image" => {
                let image = typed_image(&typed.image)
                    .map_err(DocumentProblem::Block)?
                    .ok_or(DocumentProblem::Block(BlockFieldError::NoImage))?;
                Ok(Self::Image(CellImage {
                    image,
                    description: short_text(&typed.description, ShortField::ImageDescription, true)
                        .map_err(DocumentProblem::Block)?,
                    caption: short_text(&typed.caption, ShortField::Caption, false)
                        .map_err(DocumentProblem::Block)?,
                }))
            }
            _ => Err(DocumentProblem::UnknownChoice),
        }
    }
}

impl From<&Cell> for TypedCell {
    fn from(cell: &Cell) -> Self {
        match cell {
            Cell::Text(text) => Self {
                kind: CellKind::Text.as_str().to_owned(),
                text: text.clone(),
                ..Self::default()
            },
            Cell::Image(image) => Self {
                kind: CellKind::Image.as_str().to_owned(),
                image: image.image.url(),
                description: image.description.clone(),
                caption: image.caption.clone(),
                ..Self::default()
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page_document::{BlockType, PageDocument, ShortProblem};

    fn text(words: &str) -> TypedCell {
        TypedCell {
            kind: "text".to_owned(),
            text: words.to_owned(),
            ..TypedCell::default()
        }
    }

    fn image(address: &str, description: &str) -> TypedCell {
        TypedCell {
            kind: "image".to_owned(),
            image: address.to_owned(),
            description: description.to_owned(),
            ..TypedCell::default()
        }
    }

    fn columns(cells: Vec<TypedCell>) -> TypedBlock {
        TypedBlock {
            cells,
            ..TypedBlock::empty(BlockType::Columns)
        }
    }

    fn refusal(block: TypedBlock) -> (Option<usize>, DocumentProblem) {
        let refused = PageDocument::typed(&[block]).unwrap_err();
        (refused.item, refused.problem)
    }

    #[test]
    fn columns_keep_a_text_and_an_image_and_round_trip() {
        let mut right = image(" /media/7 ", "Sala de leitura com mesas e janelas");
        right.caption = "A sala do primeiro andar".to_owned();
        let mut typed = columns(vec![text("## Estudo\n\nAberta das 8h às 20h."), right]);
        typed.ratio = "wide-left".to_owned();
        let document = PageDocument::typed(&[typed]).unwrap();
        let json = document.to_json();
        assert_eq!(
            json,
            r###"{"v":1,"blocks":[{"type":"columns","ratio":"wide-left","cells":[{"kind":"text","text":"## Estudo\n\nAberta das 8h às 20h."},{"kind":"image","image":"/media/7","description":"Sala de leitura com mesas e janelas","caption":"A sala do primeiro andar"}]}]}"###
        );
        assert_eq!(PageDocument::from_json(&json).unwrap(), document);
        assert_eq!(document.images(), vec![(1, ImageId(7))]);
        // An empty ratio is half and half.
        let even = PageDocument::typed(&[columns(vec![text("a"), text("b")])]).unwrap();
        assert!(even.to_json().contains(r#""ratio":"even""#));
    }

    #[test]
    fn a_stored_columns_block_with_anything_odd_is_refused() {
        for odd in [
            r#"{"v":1,"blocks":[{"type":"columns","ratio":"even","cells":[{"kind":"text","text":"a"}]}]}"#,
            r#"{"v":1,"blocks":[{"type":"columns","ratio":"even","cells":[{"kind":"text","text":"a"},{"kind":"text","text":"b"},{"kind":"text","text":"c"}]}]}"#,
            r#"{"v":1,"blocks":[{"type":"columns","ratio":"thirds","cells":[{"kind":"text","text":"a"},{"kind":"text","text":"b"}]}]}"#,
            r#"{"v":1,"blocks":[{"type":"columns","ratio":"even","cells":[{"kind":"text","text":"a","style":"x"},{"kind":"text","text":"b"}]}]}"#,
            r#"{"v":1,"blocks":[{"type":"columns","ratio":"even","cells":[{"kind":"columns","text":"a"},{"kind":"text","text":"b"}]}]}"#,
            r#"{"v":1,"blocks":[{"type":"columns","ratio":"even","cells":[{"kind":"image","image":"https://example.org/a.png","description":"a"},{"kind":"text","text":"b"}]}]}"#,
            r#"{"v":1,"blocks":[{"type":"columns","ratio":"even","cells":[{"kind":"text","text":"a"},{"kind":"text","text":"b"}],"blocks":[]}]}"#,
        ] {
            assert!(PageDocument::from_json(odd).is_err(), "{odd}");
        }
    }

    #[test]
    fn each_cell_keeps_its_limits() {
        let long = "x".repeat(MAX_CELL_TEXT + 1);
        assert_eq!(
            refusal(columns(vec![text("a"), text(&long)])),
            (
                Some(2),
                DocumentProblem::Block(BlockFieldError::CellTextTooLong)
            )
        );
        assert!(
            PageDocument::typed(&[columns(vec![text(&"x".repeat(MAX_CELL_TEXT)), text("b")])])
                .is_ok()
        );
        assert_eq!(
            refusal(columns(vec![text("  "), text("b")])),
            (
                Some(1),
                DocumentProblem::Block(BlockFieldError::CellTextEmpty)
            )
        );
        assert_eq!(
            refusal(columns(vec![image("/media/3", ""), text("b")])),
            (
                Some(1),
                DocumentProblem::Block(BlockFieldError::Short(
                    ShortField::ImageDescription,
                    ShortProblem::Empty
                ))
            )
        );
        let mut captioned = image("/media/3", "a");
        captioned.caption = "c".repeat(251);
        assert_eq!(
            refusal(columns(vec![text("a"), captioned])),
            (
                Some(2),
                DocumentProblem::Block(BlockFieldError::Short(
                    ShortField::Caption,
                    ShortProblem::TooLong
                ))
            )
        );
        assert_eq!(
            refusal(columns(vec![image("", "a"), text("b")])),
            (Some(1), DocumentProblem::Block(BlockFieldError::NoImage))
        );
        assert_eq!(
            refusal(columns(vec![image("/static/x.png", "a"), text("b")])),
            (Some(1), DocumentProblem::Block(BlockFieldError::Image))
        );
        assert_eq!(
            refusal(columns(vec![text("a")])),
            (None, DocumentProblem::Block(BlockFieldError::Cells))
        );
        let mut odd = columns(vec![text("a"), text("b")]);
        odd.ratio = "thirds".to_owned();
        assert_eq!(refusal(odd), (None, DocumentProblem::UnknownChoice));
    }
}
