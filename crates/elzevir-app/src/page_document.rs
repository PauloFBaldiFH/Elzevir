// SPDX-License-Identifier: GPL-3.0-or-later
//! A page written as blocks: an ordered list of typed blocks kept as one JSON document
//! (docs/specs/interface/page-builder.md, items 10, 11, 14 and 18; ADR 0011).

use serde::{Deserialize, Serialize};

use crate::contents::{ContentFieldError, ContentText, MAX_TEXT_CHARS};

/// The only version of the document (spec, item 10).
pub const DOCUMENT_VERSION: u8 = 1;

/// Most blocks of a document (spec, item 11).
pub const MAX_BLOCKS: usize = 40;

/// The types of block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BlockType {
    /// One Markdown text (spec, item 14).
    Text,
}

impl BlockType {
    /// Every type, in the order "Add block" offers them.
    pub const ALL: [Self; 1] = [Self::Text];

    /// Its name in the document and in the form.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
        }
    }

    /// The type named `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == name)
    }
}

/// One block of a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageBlock {
    /// A Markdown text.
    Text(ContentText),
}

impl PageBlock {
    /// Its type.
    #[must_use]
    pub const fn kind(&self) -> BlockType {
        match self {
            Self::Text(_) => BlockType::Text,
        }
    }

    /// Characters of Markdown it holds, counted against the document's limit.
    fn markdown_chars(&self) -> usize {
        match self {
            Self::Text(text) => text.as_str().chars().count(),
        }
    }
}

/// A block as typed in the form, before it is checked: its type's name and its fields.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TypedBlock {
    /// The type's name.
    pub kind: String,
    /// The Markdown text of a Text block.
    pub text: String,
}

impl TypedBlock {
    /// An empty block of `kind`, as "Add block" puts it.
    #[must_use]
    pub fn empty(kind: BlockType) -> Self {
        Self {
            kind: kind.as_str().to_owned(),
            text: String::new(),
        }
    }
}

impl From<&PageBlock> for TypedBlock {
    fn from(block: &PageBlock) -> Self {
        match block {
            PageBlock::Text(text) => Self {
                kind: BlockType::Text.as_str().to_owned(),
                text: text.as_str().to_owned(),
            },
        }
    }
}

/// Why a document was refused: which block, if one, and what is wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{problem}")]
pub struct DocumentRefusal {
    /// The block, counted from 1, and its type; `None` for the whole document.
    pub block: Option<(usize, BlockType)>,
    /// What is wrong.
    pub problem: DocumentProblem,
}

/// What is wrong with a document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DocumentProblem {
    /// It has no block.
    #[error("the document has no block")]
    NoBlocks,
    /// It has more than [`MAX_BLOCKS`] blocks.
    #[error("the document has more than {MAX_BLOCKS} blocks")]
    TooManyBlocks,
    /// Its texts together pass [`MAX_TEXT_CHARS`].
    #[error("the texts together are longer than {MAX_TEXT_CHARS} characters")]
    TooLong,
    /// A block's type is unknown.
    #[error("unknown block type")]
    UnknownType,
    /// A field breaks its rule.
    #[error("{0}")]
    Field(ContentFieldError),
}

/// A checked document: 1 to [`MAX_BLOCKS`] blocks whose Markdown together has at most
/// [`MAX_TEXT_CHARS`] characters (spec, item 11). It is written and read in its stored
/// shape, so a document that breaks a rule is never read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Wire", into = "Wire")]
pub struct PageDocument {
    blocks: Vec<PageBlock>,
}

impl PageDocument {
    /// Checks `blocks` as a document.
    ///
    /// # Errors
    /// [`DocumentRefusal`] when there is no block, too many, or too much text.
    pub fn new(blocks: Vec<PageBlock>) -> Result<Self, DocumentRefusal> {
        let whole = |problem| DocumentRefusal {
            block: None,
            problem,
        };
        if blocks.is_empty() {
            return Err(whole(DocumentProblem::NoBlocks));
        }
        if blocks.len() > MAX_BLOCKS {
            return Err(whole(DocumentProblem::TooManyBlocks));
        }
        if blocks.iter().map(PageBlock::markdown_chars).sum::<usize>() > MAX_TEXT_CHARS {
            return Err(whole(DocumentProblem::TooLong));
        }
        Ok(Self { blocks })
    }

    /// Checks the blocks typed in the form, naming the first one that breaks a rule.
    ///
    /// # Errors
    /// [`DocumentRefusal`] for the first block refused, or for the whole document.
    pub fn typed(typed: &[TypedBlock]) -> Result<Self, DocumentRefusal> {
        if typed.len() > MAX_BLOCKS {
            return Err(DocumentRefusal {
                block: None,
                problem: DocumentProblem::TooManyBlocks,
            });
        }
        let blocks = typed
            .iter()
            .enumerate()
            .map(|(index, block)| checked(index + 1, block))
            .collect::<Result<Vec<_>, _>>()?;
        Self::new(blocks)
    }

    /// One Text block with `text`: "Convert to blocks" (spec, item 17).
    #[must_use]
    pub fn from_markdown(text: ContentText) -> Self {
        Self {
            blocks: vec![PageBlock::Text(text)],
        }
    }

    /// Its blocks, in order.
    #[must_use]
    pub fn blocks(&self) -> &[PageBlock] {
        &self.blocks
    }

    /// The document as stored: `{"v": 1, "blocks": [...]}`.
    #[must_use]
    pub fn to_json(&self) -> String {
        // Serializing strings and numbers into JSON cannot fail.
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Reads a stored document, refusing an unknown field, type or version.
    ///
    /// # Errors
    /// A description of what is wrong.
    pub fn from_json(json: &str) -> Result<Self, String> {
        serde_json::from_str(json).map_err(|error| error.to_string())
    }
}

impl TryFrom<Wire> for PageDocument {
    type Error = String;

    fn try_from(wire: Wire) -> Result<Self, Self::Error> {
        if wire.v != DOCUMENT_VERSION {
            return Err(format!("unknown document version {}", wire.v));
        }
        let typed: Vec<TypedBlock> = wire.blocks.into_iter().map(TypedBlock::from).collect();
        Self::typed(&typed).map_err(|refusal| refusal.to_string())
    }
}

impl From<PageDocument> for Wire {
    fn from(document: PageDocument) -> Self {
        Self {
            v: DOCUMENT_VERSION,
            blocks: document.blocks.iter().map(WireBlock::from).collect(),
        }
    }
}

/// The block typed as block `number`, checked.
fn checked(number: usize, typed: &TypedBlock) -> Result<PageBlock, DocumentRefusal> {
    let Some(kind) = BlockType::from_name(&typed.kind) else {
        return Err(DocumentRefusal {
            block: None,
            problem: DocumentProblem::UnknownType,
        });
    };
    let refused = |error| DocumentRefusal {
        block: Some((number, kind)),
        problem: DocumentProblem::Field(error),
    };
    match kind {
        BlockType::Text => ContentText::new(&typed.text)
            .map(PageBlock::Text)
            .map_err(refused),
    }
}

/// The stored shape of a document.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Wire {
    v: u8,
    blocks: Vec<WireBlock>,
}

/// The stored shape of a block, named by its `type`.
#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum WireBlock {
    Text { text: String },
}

impl From<&PageBlock> for WireBlock {
    fn from(block: &PageBlock) -> Self {
        match block {
            PageBlock::Text(text) => Self::Text {
                text: text.as_str().to_owned(),
            },
        }
    }
}

impl From<WireBlock> for TypedBlock {
    fn from(block: WireBlock) -> Self {
        match block {
            WireBlock::Text { text } => Self {
                kind: BlockType::Text.as_str().to_owned(),
                text,
            },
        }
    }
}

/// What a button of the editor without scripts does to the blocks typed (spec, item 18).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockMove {
    /// Block `n` (from 1) goes up one place.
    Up(usize),
    /// Block `n` goes down one place.
    Down(usize),
    /// A copy of block `n` goes right after it.
    Duplicate(usize),
    /// Block `n` goes.
    Remove(usize),
    /// An empty block of a type goes after block `n`; 0 puts it first.
    Add(usize, BlockType),
}

impl BlockMove {
    /// Applies the move to `blocks`. A move with no effect, such as the first block up,
    /// changes nothing (spec, edge case 14).
    ///
    /// # Errors
    /// [`DocumentProblem::TooManyBlocks`] when a block would be one too many.
    pub fn apply(self, blocks: &mut Vec<TypedBlock>) -> Result<(), DocumentProblem> {
        let count = blocks.len();
        match self {
            Self::Up(number) if (2..=count).contains(&number) => {
                blocks.swap(number - 1, number - 2);
            }
            Self::Down(number) if (1..count).contains(&number) => blocks.swap(number - 1, number),
            Self::Duplicate(number) | Self::Add(number, _) if count >= MAX_BLOCKS => {
                // Only a move that names a block or a gap that exists is refused.
                if number <= count {
                    return Err(DocumentProblem::TooManyBlocks);
                }
            }
            Self::Duplicate(number) if (1..=count).contains(&number) => {
                if let Some(copy) = blocks.get(number - 1).cloned() {
                    blocks.insert(number, copy);
                }
            }
            Self::Remove(number) if (1..=count).contains(&number) => {
                blocks.remove(number - 1);
            }
            Self::Add(after, kind) if after <= count => {
                blocks.insert(after, TypedBlock::empty(kind));
            }
            Self::Up(_) | Self::Down(_) | Self::Duplicate(_) | Self::Remove(_) | Self::Add(..) => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> TypedBlock {
        TypedBlock {
            kind: "text".to_owned(),
            text: text.to_owned(),
        }
    }

    fn texts(blocks: &[TypedBlock]) -> Vec<&str> {
        blocks.iter().map(|block| block.text.as_str()).collect()
    }

    #[test]
    fn a_document_round_trips_through_its_json() {
        let document =
            PageDocument::typed(&[text("## Horário"), text("Segunda a sexta.")]).unwrap();
        let json = document.to_json();
        assert_eq!(
            json,
            r###"{"v":1,"blocks":[{"type":"text","text":"## Horário"},{"type":"text","text":"Segunda a sexta."}]}"###
        );
        assert_eq!(PageDocument::from_json(&json).unwrap(), document);
    }

    #[test]
    fn a_stored_document_with_anything_unknown_is_refused() {
        for json in [
            r#"{"v":2,"blocks":[{"type":"text","text":"x"}]}"#,
            r#"{"v":1,"blocks":[{"type":"text","text":"x","style":"x"}]}"#,
            r#"{"v":1,"blocks":[{"type":"slider","text":"x"}]}"#,
            r#"{"v":1,"blocks":[{"type":"text","text":"x"}],"theme":"x"}"#,
            r#"{"v":1,"blocks":[]}"#,
            r#"{"v":1,"blocks":[{"type":"text","text":"  "}]}"#,
            "<p>x</p>",
        ] {
            assert!(PageDocument::from_json(json).is_err(), "{json}");
        }
    }

    #[test]
    fn the_limits_name_the_block_that_breaks_them() {
        let refusal = PageDocument::typed(&[text("a"), text(" ")]).unwrap_err();
        assert_eq!(refusal.block, Some((2, BlockType::Text)));
        assert_eq!(
            refusal.problem,
            DocumentProblem::Field(ContentFieldError::TextEmpty)
        );
        let many = vec![text("a"); MAX_BLOCKS + 1];
        assert_eq!(
            PageDocument::typed(&many).unwrap_err().problem,
            DocumentProblem::TooManyBlocks
        );
        assert!(PageDocument::typed(&vec![text("a"); MAX_BLOCKS]).is_ok());
        // Each text fits, but not together.
        let half = "a".repeat(MAX_TEXT_CHARS / 2 + 1);
        assert_eq!(
            PageDocument::typed(&[text(&half), text(&half)])
                .unwrap_err()
                .problem,
            DocumentProblem::TooLong
        );
        assert_eq!(
            PageDocument::typed(&[]).unwrap_err().problem,
            DocumentProblem::NoBlocks
        );
        let unknown = TypedBlock {
            kind: "slider".to_owned(),
            text: "x".to_owned(),
        };
        assert_eq!(
            PageDocument::typed(&[unknown]).unwrap_err().problem,
            DocumentProblem::UnknownType
        );
    }

    #[test]
    fn moves_change_the_order_and_a_move_past_an_end_does_nothing() {
        let mut blocks = vec![text("1"), text("2"), text("3"), text("4")];
        BlockMove::Down(2).apply(&mut blocks).unwrap();
        assert_eq!(texts(&blocks), ["1", "3", "2", "4"]);
        BlockMove::Up(3).apply(&mut blocks).unwrap();
        assert_eq!(texts(&blocks), ["1", "2", "3", "4"]);
        for nothing in [
            BlockMove::Up(1),
            BlockMove::Down(4),
            BlockMove::Up(9),
            BlockMove::Remove(0),
            BlockMove::Duplicate(5),
            BlockMove::Add(5, BlockType::Text),
        ] {
            nothing.apply(&mut blocks).unwrap();
            assert_eq!(texts(&blocks), ["1", "2", "3", "4"], "{nothing:?}");
        }
        BlockMove::Duplicate(2).apply(&mut blocks).unwrap();
        assert_eq!(texts(&blocks), ["1", "2", "2", "3", "4"]);
        BlockMove::Remove(1).apply(&mut blocks).unwrap();
        assert_eq!(texts(&blocks), ["2", "2", "3", "4"]);
        BlockMove::Add(0, BlockType::Text)
            .apply(&mut blocks)
            .unwrap();
        assert_eq!(texts(&blocks), ["", "2", "2", "3", "4"]);
        BlockMove::Add(5, BlockType::Text)
            .apply(&mut blocks)
            .unwrap();
        assert_eq!(texts(&blocks), ["", "2", "2", "3", "4", ""]);
    }

    #[test]
    fn no_move_makes_a_block_past_the_limit() {
        let mut blocks = vec![text("a"); MAX_BLOCKS];
        assert_eq!(
            BlockMove::Duplicate(1).apply(&mut blocks),
            Err(DocumentProblem::TooManyBlocks)
        );
        assert_eq!(
            BlockMove::Add(MAX_BLOCKS, BlockType::Text).apply(&mut blocks),
            Err(DocumentProblem::TooManyBlocks)
        );
        assert_eq!(blocks.len(), MAX_BLOCKS);
        BlockMove::Remove(1).apply(&mut blocks).unwrap();
        BlockMove::Add(0, BlockType::Text)
            .apply(&mut blocks)
            .unwrap();
        assert_eq!(blocks.len(), MAX_BLOCKS);
    }

    #[test]
    fn convert_to_blocks_keeps_the_whole_text() {
        let markdown = ContentText::new(&"x".repeat(MAX_TEXT_CHARS)).unwrap();
        let document = PageDocument::from_markdown(markdown.clone());
        assert_eq!(document.blocks(), [PageBlock::Text(markdown)]);
        assert!(PageDocument::from_json(&document.to_json()).is_ok());
    }
}
