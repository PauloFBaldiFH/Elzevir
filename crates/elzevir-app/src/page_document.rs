// SPDX-License-Identifier: GPL-3.0-or-later
//! A page written as blocks: an ordered list of typed blocks kept as one JSON document
//! (docs/specs/interface/page-builder.md, items 10 to 12, 14, 15 and 18; ADR 0011).

use elzevir_domain::catalog::BranchId;
use serde::{Deserialize, Serialize};

use crate::content_images::ImageId;
use crate::contents::{ContentFieldError, ContentText, MAX_TEXT_CHARS};
use crate::page_cards::{Card, Cards, WrittenCard};
use crate::page_columns::{Cell, CellKind, ColumnRatio, Columns, TypedCell};
use crate::page_destination::{Destination, DestinationError, DestinationKind};
use crate::page_hero::{Hero, PageButton};
use crate::page_html::PageHtml;
use crate::page_links::{LinkItem, Links};
use crate::page_showcase::{Showcase, ShowcaseSource};
use crate::popular::Use;

/// The only version of the document (spec, item 10).
pub const DOCUMENT_VERSION: u8 = 1;

/// Most blocks of a document (spec, item 11).
pub const MAX_BLOCKS: usize = 40;

/// The types of block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BlockType {
    /// One Markdown text (spec, item 14).
    Text,
    /// A banner with a title and buttons (spec, item 15).
    Hero,
    /// Service buttons, tiles or a list of links (spec, item 27).
    Links,
    /// Information cards (spec, item 28).
    Cards,
    /// Two cells side by side (spec, item 30).
    Columns,
    /// A strip of covers from the catalog (spec, item 33).
    Showcase,
    /// A piece of HTML of the library, cleaned (spec, item 38).
    Html,
}

impl BlockType {
    /// Every type, in the order "Add block" offers them.
    pub const ALL: [Self; 7] = [
        Self::Text,
        Self::Hero,
        Self::Links,
        Self::Cards,
        Self::Columns,
        Self::Showcase,
        Self::Html,
    ];

    /// Its name in the document and in the form.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Hero => "hero",
            Self::Links => "links",
            Self::Cards => "cards",
            Self::Columns => "columns",
            Self::Showcase => "showcase",
            Self::Html => "html",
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
    /// A banner.
    Hero(Hero),
    /// Links.
    Links(Links),
    /// Cards.
    Cards(Cards),
    /// Two cells side by side.
    Columns(Columns),
    /// A strip of covers.
    Showcase(Showcase),
    /// A piece of HTML.
    Html(PageHtml),
}

impl PageBlock {
    /// Its type.
    #[must_use]
    pub const fn kind(&self) -> BlockType {
        match self {
            Self::Text(_) => BlockType::Text,
            Self::Hero(_) => BlockType::Hero,
            Self::Links(_) => BlockType::Links,
            Self::Cards(_) => BlockType::Cards,
            Self::Columns(_) => BlockType::Columns,
            Self::Showcase(_) => BlockType::Showcase,
            Self::Html(_) => BlockType::Html,
        }
    }

    /// Characters of Markdown or HTML it holds, counted against the document's limit.
    fn markdown_chars(&self) -> usize {
        match self {
            Self::Text(text) => text.as_str().chars().count(),
            Self::Html(html) => html.source().chars().count(),
            Self::Cards(cards) => cards.markdown_chars(),
            Self::Columns(columns) => columns.markdown_chars(),
            Self::Hero(_) | Self::Links(_) | Self::Showcase(_) => 0,
        }
    }
}

/// A block as typed in the form, before it is checked: its type's name and its fields.
/// Each type reads only its own fields.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TypedBlock {
    /// The type's name.
    pub kind: String,
    /// The Markdown text of a Text block, or the HTML of an HTML block.
    pub text: String,
    /// The title of a Hero.
    pub title: String,
    /// The subtitle of a Hero.
    pub subtitle: String,
    /// The tone's name of a Hero.
    pub tone: String,
    /// The height's name of a Hero.
    pub height: String,
    /// The background image's address of a Hero, `/media/{id}`, or empty.
    pub image: String,
    /// The image focus's name of a Hero.
    pub focus: String,
    /// The heading of a Links or Cards block.
    pub heading: String,
    /// The style's name of a Links block.
    pub style: String,
    /// The button slots of a Hero, the item slots of a Links block, or the card slots of
    /// a Cards block, in order; a wholly empty slot is no button, item or card.
    pub buttons: Vec<TypedButton>,
    /// The ratio's name of a Columns block.
    pub ratio: String,
    /// The cells of a Columns block, left first.
    pub cells: Vec<TypedCell>,
    /// The source's value of a Showcase (`page_showcase::ShowcaseSource::value`).
    pub source: String,
    /// The count of titles of a Showcase.
    pub count: String,
}

impl TypedBlock {
    /// An empty block of `kind`, as "Add block" puts it.
    #[must_use]
    pub fn empty(kind: BlockType) -> Self {
        let mut block = Self {
            kind: kind.as_str().to_owned(),
            ..Self::default()
        };
        if kind == BlockType::Hero {
            crate::page_hero::HeroTone::Accent
                .as_str()
                .clone_into(&mut block.tone);
            crate::page_hero::HeroHeight::Compact
                .as_str()
                .clone_into(&mut block.height);
            crate::page_hero::HeroFocus::Center
                .as_str()
                .clone_into(&mut block.focus);
        }
        if kind == BlockType::Links {
            crate::page_links::LinkStyle::Buttons
                .as_str()
                .clone_into(&mut block.style);
        }
        if kind == BlockType::Columns {
            ColumnRatio::Even.as_str().clone_into(&mut block.ratio);
            let cell = TypedCell {
                kind: CellKind::Text.as_str().to_owned(),
                ..TypedCell::default()
            };
            block.cells = vec![cell.clone(), cell];
        }
        if kind == BlockType::Showcase {
            block.source = ShowcaseSource::NewTitles.value();
            block.count = crate::carousel::CarouselCount::default().get().to_string();
        }
        block
    }
}

impl From<&PageBlock> for TypedBlock {
    fn from(block: &PageBlock) -> Self {
        match block {
            PageBlock::Text(text) => Self {
                kind: BlockType::Text.as_str().to_owned(),
                text: text.as_str().to_owned(),
                ..Self::default()
            },
            PageBlock::Hero(hero) => Self {
                kind: BlockType::Hero.as_str().to_owned(),
                title: hero.title.clone(),
                subtitle: hero.subtitle.clone(),
                tone: hero.tone.as_str().to_owned(),
                height: hero.height.as_str().to_owned(),
                image: hero.image.map(ImageId::url).unwrap_or_default(),
                focus: hero.focus.as_str().to_owned(),
                buttons: hero.buttons.iter().map(TypedButton::from).collect(),
                ..Self::default()
            },
            PageBlock::Links(links) => Self {
                kind: BlockType::Links.as_str().to_owned(),
                heading: links.heading.clone(),
                style: links.style.as_str().to_owned(),
                buttons: links.items.iter().map(TypedButton::from).collect(),
                ..Self::default()
            },
            PageBlock::Cards(cards) => Self {
                kind: BlockType::Cards.as_str().to_owned(),
                heading: cards.heading.clone(),
                buttons: cards.cards.iter().map(TypedButton::from).collect(),
                ..Self::default()
            },
            PageBlock::Columns(columns) => Self {
                kind: BlockType::Columns.as_str().to_owned(),
                ratio: columns.ratio.as_str().to_owned(),
                cells: columns.cells.iter().map(TypedCell::from).collect(),
                ..Self::default()
            },
            PageBlock::Showcase(showcase) => Self::from(showcase),
            PageBlock::Html(html) => Self {
                kind: BlockType::Html.as_str().to_owned(),
                text: html.source().to_owned(),
                ..Self::default()
            },
        }
    }
}

impl From<&LinkItem> for TypedButton {
    fn from(item: &LinkItem) -> Self {
        Self {
            description: item.description.clone(),
            icon: item
                .icon
                .map(|icon| icon.as_str().to_owned())
                .unwrap_or_default(),
            ..Self::from(&item.button)
        }
    }
}

impl From<&Card> for TypedButton {
    fn from(card: &Card) -> Self {
        match card {
            Card::Written(card) => Self::from(card),
            Card::Branch(branch) => Self {
                branch: branch.0.to_string(),
                ..Self::default()
            },
        }
    }
}

impl From<&WrittenCard> for TypedButton {
    fn from(card: &WrittenCard) -> Self {
        let link = card.link.as_ref().map(Self::from).unwrap_or_default();
        Self {
            title: card.title.clone(),
            body: card.text.clone(),
            icon: card
                .icon
                .map(|icon| icon.as_str().to_owned())
                .unwrap_or_default(),
            ..link
        }
    }
}

/// A button as typed in the form: its label, its destination's kind, the page chosen,
/// the words, path or address typed, and whether it opens in a new tab.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TypedButton {
    /// Its label.
    pub label: String,
    /// The destination kind's name.
    pub kind: String,
    /// The page's number, for a page.
    pub page: String,
    /// The search words, path or outside address.
    pub text: String,
    /// Whether it opens in a new tab.
    pub new_tab: bool,
    /// The description of a Links item.
    pub description: String,
    /// The icon's name of a Links item or a card; empty for none.
    pub icon: String,
    /// The title of a card.
    pub title: String,
    /// The Markdown text of a card.
    pub body: String,
    /// The branch's number of a contact card; empty for a written card.
    pub branch: String,
}

impl TypedButton {
    /// Whether nothing was typed in it, so it is no button.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.title.trim().is_empty()
            && self.body.trim().is_empty()
            && self.branch.trim().is_empty()
            && self.description.trim().is_empty()
            && !self.has_link()
    }

    /// Whether a label, page or address was typed, so a card has a link.
    #[must_use]
    pub fn has_link(&self) -> bool {
        [&self.label, &self.page, &self.text]
            .iter()
            .any(|typed| !typed.trim().is_empty())
    }
}

/// A one-line text field of a block, with its own limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShortField {
    /// A block's title.
    Title,
    /// A Hero's subtitle.
    Subtitle,
    /// A button's label.
    Label,
    /// A Links item's label.
    ItemLabel,
    /// A Links item's description.
    Description,
    /// A card's title.
    CardTitle,
    /// An image's description, its text alternative.
    ImageDescription,
    /// An image's caption.
    Caption,
}

impl ShortField {
    /// Most characters it takes (spec, item 15).
    #[must_use]
    pub const fn max(self) -> usize {
        match self {
            Self::Title => 120,
            Self::Subtitle => 240,
            Self::Label => 40,
            Self::ItemLabel => 60,
            Self::Description => 160,
            Self::CardTitle => 80,
            Self::ImageDescription | Self::Caption => 250,
        }
    }
}

/// What is wrong with a one-line text field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShortProblem {
    /// It is nothing but spaces, and is required.
    Empty,
    /// It passes its limit.
    TooLong,
    /// It has a control character, such as a line break.
    Control,
}

/// A field of a block that breaks its rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BlockFieldError {
    /// A one-line text field.
    #[error("{0:?} {1:?}")]
    Short(ShortField, ShortProblem),
    /// More buttons than the block takes.
    #[error("too many buttons")]
    TooManyButtons,
    /// A button's destination.
    #[error("{0}")]
    Destination(DestinationError),
    /// More items than a Links block takes.
    #[error("too many items")]
    TooManyItems,
    /// A Links block without an item.
    #[error("no item")]
    NoItems,
    /// More cards than a Cards block takes.
    #[error("too many cards")]
    TooManyCards,
    /// A Cards block without a card.
    #[error("no card")]
    NoCards,
    /// A card's text passes its limit.
    #[error("the card's text is too long")]
    CardTextTooLong,
    /// A branch's contact card with a title, text, icon or link typed in it.
    #[error("a branch's contact card takes nothing written")]
    BranchCardWritten,
    /// An image that is no address `/media/{id}` of the server.
    #[error("the image is not one the server keeps")]
    Image,
    /// A Columns block without exactly two cells.
    #[error("a Columns block has two cells")]
    Cells,
    /// A text cell with nothing written.
    #[error("the cell's text is empty")]
    CellTextEmpty,
    /// A text cell past its limit.
    #[error("the cell's text is too long")]
    CellTextTooLong,
    /// An image cell without an image.
    #[error("the cell has no image")]
    NoImage,
    /// A piece of HTML new or changed by who may not write one.
    #[error("writing HTML needs its own permission")]
    HtmlNotAllowed,
    /// An HTML block of which a page would show nothing.
    #[error("nothing of the HTML would show")]
    HtmlEmpty,
    /// A Showcase's count outside 4 to 24.
    #[error("a Showcase shows 4 to 24 titles")]
    ShowcaseCount,
}

/// `typed`, trimmed, when it fits `field`'s rule; an empty one is refused only when
/// `required`.
///
/// # Errors
/// [`BlockFieldError::Short`] with what is wrong.
pub fn short_text(
    typed: &str,
    field: ShortField,
    required: bool,
) -> Result<String, BlockFieldError> {
    let text = typed.trim();
    let refused = |problem| Err(BlockFieldError::Short(field, problem));
    if text.is_empty() && required {
        return refused(ShortProblem::Empty);
    }
    if text.chars().count() > field.max() {
        return refused(ShortProblem::TooLong);
    }
    if text.chars().any(char::is_control) {
        return refused(ShortProblem::Control);
    }
    Ok(text.to_owned())
}

/// Why a document was refused: which block, if one, which of its buttons or items, if
/// one, and what is wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{problem}")]
pub struct DocumentRefusal {
    /// The block, counted from 1, and its type; `None` for the whole document.
    pub block: Option<(usize, BlockType)>,
    /// The button or item of the block, counted from 1, when the problem is in one.
    pub item: Option<usize>,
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
    /// A choice of a block, such as its tone or a destination's kind, is none of those
    /// the form offers.
    #[error("unknown choice")]
    UnknownChoice,
    /// A field breaks its rule.
    #[error("{0}")]
    Field(ContentFieldError),
    /// A field of a block breaks its rule.
    #[error("{0}")]
    Block(BlockFieldError),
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
            item: None,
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
                item: None,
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

    /// The images its blocks show, each with its block's number from 1, in order; the
    /// store refuses a document whose image is not kept (spec, item 13).
    #[must_use]
    pub fn images(&self) -> Vec<(usize, ImageId)> {
        self.blocks
            .iter()
            .enumerate()
            .flat_map(|(index, block)| {
                let images: Vec<ImageId> = match block {
                    PageBlock::Hero(hero) => hero.image.into_iter().collect(),
                    PageBlock::Columns(columns) => columns.images().collect(),
                    PageBlock::Html(html) => html.images().to_vec(),
                    PageBlock::Text(_)
                    | PageBlock::Links(_)
                    | PageBlock::Cards(_)
                    | PageBlock::Showcase(_) => Vec::new(),
                };
                images.into_iter().map(move |image| (index + 1, image))
            })
            .collect()
    }

    /// The branches its contact cards show, each with its block's number from 1, in
    /// order; the store refuses a document whose branch does not exist (spec, item 28).
    #[must_use]
    pub fn branches(&self) -> Vec<(usize, BranchId)> {
        self.blocks
            .iter()
            .enumerate()
            .flat_map(|(index, block)| {
                let branches: Vec<BranchId> = match block {
                    PageBlock::Cards(cards) => cards.branches().collect(),
                    PageBlock::Text(_)
                    | PageBlock::Hero(_)
                    | PageBlock::Links(_)
                    | PageBlock::Columns(_)
                    | PageBlock::Html(_)
                    | PageBlock::Showcase(_) => Vec::new(),
                };
                branches.into_iter().map(move |branch| (index + 1, branch))
            })
            .collect()
    }

    /// The texts readers see in its blocks, in order, for the pages' search index
    /// (spec, item 34): Markdown as written, headings, labels, descriptions and captions;
    /// never an address, an icon or an image's description, which readers do not see.
    #[must_use]
    pub fn words(&self) -> Vec<&str> {
        let mut words = Vec::new();
        for block in &self.blocks {
            match block {
                PageBlock::Text(text) => words.push(text.as_str()),
                PageBlock::Hero(hero) => {
                    words.extend([hero.title.as_str(), hero.subtitle.as_str()]);
                    words.extend(hero.buttons.iter().map(|button| button.label.as_str()));
                }
                PageBlock::Links(links) => {
                    words.push(links.heading.as_str());
                    for item in &links.items {
                        words.extend([item.button.label.as_str(), item.description.as_str()]);
                    }
                }
                PageBlock::Cards(cards) => {
                    words.push(cards.heading.as_str());
                    for card in &cards.cards {
                        if let Card::Written(card) = card {
                            words.extend([card.title.as_str(), card.text.as_str()]);
                            words.extend(card.link.iter().map(|link| link.label.as_str()));
                        }
                    }
                }
                PageBlock::Showcase(showcase) => words.push(showcase.heading.as_str()),
                PageBlock::Html(html) => words.push(html.text()),
                PageBlock::Columns(columns) => {
                    for cell in &columns.cells {
                        match cell {
                            Cell::Text(text) => words.push(text.as_str()),
                            Cell::Image(image) => {
                                words.push(image.caption.as_str());
                            }
                        }
                    }
                }
            }
        }
        words.retain(|word| !word.is_empty());
        words
    }

    /// The pieces of HTML its blocks hold, each with its block's number from 1, in order.
    fn html(&self) -> impl Iterator<Item = (usize, &str)> {
        self.blocks
            .iter()
            .enumerate()
            .filter_map(|(index, block)| match block {
                PageBlock::Html(html) => Some((index + 1, html.source())),
                _ => None,
            })
    }

    /// Refuses the first piece of HTML that none of `kept`, the texts already stored for the
    /// same content, has as it is: who may not write HTML moves and removes the pieces of
    /// others, and does not change them (spec, item 38).
    ///
    /// # Errors
    /// [`DocumentRefusal`] naming the block.
    pub fn without_new_html(&self, kept: &[&Self]) -> Result<(), DocumentRefusal> {
        let new = self.html().find(|(_, typed)| {
            !kept
                .iter()
                .any(|document| document.html().any(|(_, source)| source == *typed))
        });
        match new {
            Some((number, _)) => Err(DocumentRefusal {
                block: Some((number, BlockType::Html)),
                item: None,
                problem: DocumentProblem::Block(BlockFieldError::HtmlNotAllowed),
            }),
            None => Ok(()),
        }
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
            item: None,
            problem: DocumentProblem::UnknownType,
        });
    };
    let refused = |item, problem| DocumentRefusal {
        block: Some((number, kind)),
        item,
        problem,
    };
    match kind {
        BlockType::Text => ContentText::new(&typed.text)
            .map(PageBlock::Text)
            .map_err(|error| refused(None, DocumentProblem::Field(error))),
        BlockType::Hero => Hero::typed(typed)
            .map(PageBlock::Hero)
            .map_err(|(item, problem)| refused(item, problem)),
        BlockType::Links => Links::typed(typed)
            .map(PageBlock::Links)
            .map_err(|(item, problem)| refused(item, problem)),
        BlockType::Cards => Cards::typed(typed)
            .map(PageBlock::Cards)
            .map_err(|(item, problem)| refused(item, problem)),
        BlockType::Columns => Columns::typed(typed)
            .map(PageBlock::Columns)
            .map_err(|(item, problem)| refused(item, problem)),
        BlockType::Showcase => Showcase::typed(typed)
            .map(PageBlock::Showcase)
            .map_err(|(item, problem)| refused(item, problem)),
        BlockType::Html => {
            let html = PageHtml::new(&typed.text);
            if html.shows_nothing() {
                let problem = BlockFieldError::HtmlEmpty;
                return Err(refused(None, DocumentProblem::Block(problem)));
            }
            Ok(PageBlock::Html(html))
        }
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
    Text {
        text: String,
    },
    Hero {
        title: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        subtitle: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        image: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        focus: String,
        tone: String,
        height: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        buttons: Vec<WireButton>,
    },
    Links {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        heading: String,
        style: String,
        items: Vec<WireItem>,
    },
    Cards {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        heading: String,
        cards: Vec<WireCard>,
    },
    Columns {
        ratio: String,
        cells: Vec<WireCell>,
    },
    Showcase {
        heading: String,
        source: WireSource,
        count: u8,
    },
    /// The HTML as typed: it is cleaned again each time it is read.
    Html {
        text: String,
    },
}

/// The stored shape of a Showcase's source, named by its `kind`.
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum WireSource {
    NewTitles {},
    List {
        list: i64,
    },
    /// The collection's 32 hexadecimal digits, as the repository names it.
    Collection {
        collection: String,
    },
    Search {
        search: i64,
    },
    /// The most borrowed titles of the last months.
    Borrowed {
        months: u8,
    },
    /// The most held titles of the last months.
    Held {
        months: u8,
    },
}

/// The stored shape of a Columns cell, named by its `kind`.
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum WireCell {
    Text {
        text: String,
    },
    Image {
        image: String,
        description: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        caption: String,
    },
}

impl From<&Cell> for WireCell {
    fn from(cell: &Cell) -> Self {
        match cell {
            Cell::Text(text) => Self::Text { text: text.clone() },
            Cell::Image(image) => Self::Image {
                image: image.image.url(),
                description: image.description.clone(),
                caption: image.caption.clone(),
            },
        }
    }
}

impl From<WireCell> for TypedCell {
    fn from(cell: WireCell) -> Self {
        match cell {
            WireCell::Text { text } => Self {
                kind: CellKind::Text.as_str().to_owned(),
                text,
                ..Self::default()
            },
            WireCell::Image {
                image,
                description,
                caption,
            } => Self {
                kind: CellKind::Image.as_str().to_owned(),
                image,
                description,
                caption,
                ..Self::default()
            },
        }
    }
}

/// The stored shape of a card, named by its `kind`.
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum WireCard {
    Written {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        icon: String,
        title: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        link: Option<WireButton>,
    },
    Branch {
        branch: i64,
    },
}

impl From<&Card> for WireCard {
    fn from(card: &Card) -> Self {
        match card {
            Card::Written(card) => Self::from(card),
            Card::Branch(branch) => Self::Branch { branch: branch.0 },
        }
    }
}

impl From<&WrittenCard> for WireCard {
    fn from(card: &WrittenCard) -> Self {
        Self::Written {
            icon: card
                .icon
                .map(|icon| icon.as_str().to_owned())
                .unwrap_or_default(),
            title: card.title.clone(),
            text: card.text.clone(),
            link: card.link.as_ref().map(WireButton::from),
        }
    }
}

impl From<WireCard> for TypedButton {
    fn from(card: WireCard) -> Self {
        match card {
            WireCard::Written {
                icon,
                title,
                text,
                link,
            } => Self {
                icon,
                title,
                body: text,
                ..link.map(Self::from).unwrap_or_default()
            },
            WireCard::Branch { branch } => Self {
                branch: branch.to_string(),
                ..Self::default()
            },
        }
    }
}

/// The stored shape of a Links item.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireItem {
    label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    icon: String,
    to: WireDestination,
    #[serde(default, skip_serializing_if = "is_false")]
    new_tab: bool,
}

impl From<&LinkItem> for WireItem {
    fn from(item: &LinkItem) -> Self {
        let WireButton { label, to, new_tab } = WireButton::from(&item.button);
        Self {
            label,
            description: item.description.clone(),
            icon: item
                .icon
                .map(|icon| icon.as_str().to_owned())
                .unwrap_or_default(),
            to,
            new_tab,
        }
    }
}

impl From<WireItem> for TypedButton {
    fn from(item: WireItem) -> Self {
        let WireItem {
            label,
            description,
            icon,
            to,
            new_tab,
        } = item;
        Self {
            description,
            icon,
            ..Self::from(WireButton { label, to, new_tab })
        }
    }
}

/// The stored shape of a button.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireButton {
    label: String,
    to: WireDestination,
    #[serde(default, skip_serializing_if = "is_false")]
    new_tab: bool,
}

/// The stored shape of a destination, named by its `kind`.
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
// News and Account are empty struct variants, not unit variants: serde lets a unit
// variant of a tagged enum carry unknown fields, which the document must refuse.
enum WireDestination {
    Page { page: i64 },
    News {},
    Search { words: String },
    Account {},
    Path { path: String },
    Outside { address: String },
}

/// Whether `value` is false, so the stored button leaves `new_tab` out.
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's `skip_serializing_if` passes a reference"
)]
const fn is_false(value: &bool) -> bool {
    !*value
}

impl From<&PageBlock> for WireBlock {
    fn from(block: &PageBlock) -> Self {
        match block {
            PageBlock::Text(text) => Self::Text {
                text: text.as_str().to_owned(),
            },
            PageBlock::Hero(hero) => Self::Hero {
                title: hero.title.clone(),
                subtitle: hero.subtitle.clone(),
                image: hero.image.map(ImageId::url).unwrap_or_default(),
                // A Hero without image has no focus to keep.
                focus: if hero.image.is_some() {
                    hero.focus.as_str().to_owned()
                } else {
                    String::new()
                },
                tone: hero.tone.as_str().to_owned(),
                height: hero.height.as_str().to_owned(),
                buttons: hero.buttons.iter().map(WireButton::from).collect(),
            },
            PageBlock::Links(links) => Self::Links {
                heading: links.heading.clone(),
                style: links.style.as_str().to_owned(),
                items: links.items.iter().map(WireItem::from).collect(),
            },
            PageBlock::Cards(cards) => Self::Cards {
                heading: cards.heading.clone(),
                cards: cards.cards.iter().map(WireCard::from).collect(),
            },
            PageBlock::Columns(columns) => Self::Columns {
                ratio: columns.ratio.as_str().to_owned(),
                cells: columns.cells.iter().map(WireCell::from).collect(),
            },
            PageBlock::Html(html) => Self::Html {
                text: html.source().to_owned(),
            },
            PageBlock::Showcase(showcase) => Self::Showcase {
                heading: showcase.heading.clone(),
                source: match showcase.source {
                    ShowcaseSource::NewTitles => WireSource::NewTitles {},
                    ShowcaseSource::List(list) => WireSource::List { list: list.0 },
                    ShowcaseSource::Collection(collection) => WireSource::Collection {
                        collection: format!("{:032x}", collection.0),
                    },
                    ShowcaseSource::Search(search) => WireSource::Search { search: search.0 },
                    ShowcaseSource::Popular(Use::Borrowed, period) => WireSource::Borrowed {
                        months: period.months(),
                    },
                    ShowcaseSource::Popular(Use::Held, period) => WireSource::Held {
                        months: period.months(),
                    },
                },
                count: showcase.count.get(),
            },
        }
    }
}

impl From<&PageButton> for WireButton {
    fn from(button: &PageButton) -> Self {
        let to = match &button.destination {
            Destination::Page(page) => WireDestination::Page { page: page.0 },
            Destination::News => WireDestination::News {},
            Destination::Search(words) => WireDestination::Search {
                words: words.clone(),
            },
            Destination::Account => WireDestination::Account {},
            Destination::Path(path) => WireDestination::Path { path: path.clone() },
            Destination::Outside(address) => WireDestination::Outside {
                address: address.clone(),
            },
        };
        Self {
            label: button.label.clone(),
            to,
            new_tab: button.new_tab,
        }
    }
}

impl From<WireButton> for TypedButton {
    fn from(button: WireButton) -> Self {
        let none = String::new;
        let (kind, page, text) = match button.to {
            WireDestination::Page { page } => (DestinationKind::Page, page.to_string(), none()),
            WireDestination::News {} => (DestinationKind::News, none(), none()),
            WireDestination::Search { words } => (DestinationKind::Search, none(), words),
            WireDestination::Account {} => (DestinationKind::Account, none(), none()),
            WireDestination::Path { path } => (DestinationKind::Path, none(), path),
            WireDestination::Outside { address } => (DestinationKind::Outside, none(), address),
        };
        Self {
            label: button.label,
            kind: kind.as_str().to_owned(),
            page,
            text,
            new_tab: button.new_tab,
            ..Self::default()
        }
    }
}

impl From<WireBlock> for TypedBlock {
    fn from(block: WireBlock) -> Self {
        match block {
            WireBlock::Text { text } => Self {
                kind: BlockType::Text.as_str().to_owned(),
                text,
                ..Self::default()
            },
            WireBlock::Hero {
                title,
                subtitle,
                image,
                focus,
                tone,
                height,
                buttons,
            } => Self {
                kind: BlockType::Hero.as_str().to_owned(),
                title,
                subtitle,
                image,
                focus,
                tone,
                height,
                buttons: buttons.into_iter().map(TypedButton::from).collect(),
                ..Self::default()
            },
            WireBlock::Links {
                heading,
                style,
                items,
            } => Self {
                kind: BlockType::Links.as_str().to_owned(),
                heading,
                style,
                buttons: items.into_iter().map(TypedButton::from).collect(),
                ..Self::default()
            },
            WireBlock::Cards { heading, cards } => Self {
                kind: BlockType::Cards.as_str().to_owned(),
                heading,
                buttons: cards.into_iter().map(TypedButton::from).collect(),
                ..Self::default()
            },
            WireBlock::Columns { ratio, cells } => Self {
                kind: BlockType::Columns.as_str().to_owned(),
                ratio,
                cells: cells.into_iter().map(TypedCell::from).collect(),
                ..Self::default()
            },
            WireBlock::Html { text } => Self {
                kind: BlockType::Html.as_str().to_owned(),
                text,
                ..Self::default()
            },
            WireBlock::Showcase {
                heading,
                source,
                count,
            } => Self {
                kind: BlockType::Showcase.as_str().to_owned(),
                heading,
                // A stored number that is not positive, or a collection that is not 32
                // hexadecimal digits, is read as no source the form offers, so the
                // document is refused, as a hand-made one would be.
                source: match source {
                    WireSource::NewTitles {} => ShowcaseSource::NewTitles.value(),
                    WireSource::List { list } => format!("list-{list}"),
                    WireSource::Collection { collection } => format!("collection-{collection}"),
                    WireSource::Search { search } => format!("search-{search}"),
                    WireSource::Borrowed { months } => format!("borrowed-{months}"),
                    WireSource::Held { months } => format!("held-{months}"),
                },
                count: count.to_string(),
                ..Self::default()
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
            ..TypedBlock::default()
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
    fn a_hero_round_trips_and_its_stored_shape_is_strict() {
        let hero = TypedBlock {
            title: "Clube de leitura".to_owned(),
            subtitle: "Toda terça".to_owned(),
            buttons: vec![
                TypedButton {
                    label: "Ver livros".to_owned(),
                    kind: "search".to_owned(),
                    text: "clube".to_owned(),
                    new_tab: true,
                    ..TypedButton::default()
                },
                TypedButton {
                    label: "Notícias".to_owned(),
                    kind: "news".to_owned(),
                    ..TypedButton::default()
                },
            ],
            ..TypedBlock::empty(BlockType::Hero)
        };
        let document = PageDocument::typed(&[hero, text("x")]).unwrap();
        let json = document.to_json();
        assert_eq!(
            json,
            r#"{"v":1,"blocks":[{"type":"hero","title":"Clube de leitura","subtitle":"Toda terça","tone":"accent","height":"compact","buttons":[{"label":"Ver livros","to":{"kind":"search","words":"clube"},"new_tab":true},{"label":"Notícias","to":{"kind":"news"}}]},{"type":"text","text":"x"}]}"#
        );
        assert_eq!(PageDocument::from_json(&json).unwrap(), document);
        let hero = |rest: &str| {
            format!(
                r#"{{"v":1,"blocks":[{{"type":"hero","title":"T","tone":"dark","height":"tall"{rest}}}]}}"#
            )
        };
        assert!(PageDocument::from_json(&hero("")).is_ok());
        let pictured =
            PageDocument::from_json(&hero(r#","image":"/media/7","focus":"bottom""#)).unwrap();
        assert_eq!(pictured.images(), [(1, ImageId(7))]);
        assert!(
            pictured
                .to_json()
                .contains(r#""image":"/media/7","focus":"bottom""#)
        );
        for rest in [
            r#","style":"x""#,
            r#","buttons":[{"label":"a","to":{"kind":"news"},"class":"x"}]"#,
            r#","buttons":[{"label":"a","to":{"kind":"news","href":"x"}}]"#,
            r#","buttons":[{"label":"a","to":{"kind":"outside","address":"javascript:x"}}]"#,
            r#","buttons":[{"label":"a","to":{"kind":"script"}}]"#,
            r#","buttons":[{"label":"a","to":{"kind":"news"}},{"label":"b","to":{"kind":"news"}},{"label":"c","to":{"kind":"news"}}]"#,
            r#","subtitle":"a\nb""#,
            r#","image":"https://outro.example/a.png""#,
            r#","image":"/media/7","focus":"left""#,
        ] {
            assert!(PageDocument::from_json(&hero(rest)).is_err(), "{rest}");
        }
        let pink = hero("").replace("dark", "pink");
        assert!(PageDocument::from_json(&pink).is_err());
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
            ..TypedBlock::default()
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

    #[test]
    fn a_piece_of_html_is_kept_as_typed_and_only_who_may_changes_it() {
        let block = |text: &str| TypedBlock {
            text: text.to_owned(),
            ..TypedBlock::empty(BlockType::Html)
        };
        let typed = "<p onclick=x>Horário <img src=\"/media/4\" alt=Sede>";
        let page = PageDocument::typed(&[block(typed)]).unwrap();
        let read = PageDocument::from_json(&page.to_json()).unwrap();
        assert_eq!(read, page);
        assert_eq!(TypedBlock::from(&read.blocks()[0]).text, typed);
        assert_eq!(read.images(), [(1, ImageId(4))]);
        assert_eq!(read.words(), ["Horário"]);

        let empty = PageDocument::typed(&[block("<script>x</script>")]).unwrap_err();
        let problem = DocumentProblem::Block(BlockFieldError::HtmlEmpty);
        assert_eq!(
            (empty.block, empty.problem),
            (Some((1, BlockType::Html)), problem)
        );

        let text = TypedBlock {
            text: "Aviso".to_owned(),
            ..TypedBlock::empty(BlockType::Text)
        };
        let moved = PageDocument::typed(&[text, block(typed)]).unwrap();
        assert_eq!(moved.without_new_html(&[&page]), Ok(()));
        let changed = PageDocument::typed(&[block(typed), block("<p>Novo")]).unwrap();
        let refusal = changed.without_new_html(&[&page]).unwrap_err();
        assert_eq!(refusal.block, Some((2, BlockType::Html)));
    }
}
