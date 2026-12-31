// SPDX-License-Identifier: GPL-3.0-or-later
//! The page editor without scripts (docs/specs/interface/page-builder.md, items 11, 17
//! and 18): the blocks a form sends, and the buttons that move them before saving.

use std::collections::BTreeMap;

use axum::http::StatusCode;
use elzevir_app::catalog::Named;
use elzevir_app::page_cards::MAX_CARDS;
use elzevir_app::page_columns::{COLUMN_CELLS, CellKind, ColumnRatio, TypedCell};
use elzevir_app::page_destination::{DestinationError, DestinationKind};
use elzevir_app::page_document::{
    BlockFieldError, BlockMove, BlockType, DocumentProblem, DocumentRefusal, MAX_BLOCKS,
    ShortField, ShortProblem, TypedBlock, TypedButton,
};
use elzevir_app::page_hero::{HeroFocus, HeroHeight, HeroTone, MAX_HERO_BUTTONS};
use elzevir_app::page_html::{HtmlReason, PageHtml};
use elzevir_app::page_links::{LinkStyle, MAX_LINK_ITEMS, PageIcon};
use elzevir_app::page_showcase::ShowcaseSource;
use elzevir_app::popular::{Use, UsePeriod};
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{
    BlockForm, BlockKind, ButtonForm, CellForm, ContentChoice, EditorTexts, I18n,
};
use serde::de::DeserializeOwned;

/// Most bytes of a content form (spec, item 11).
pub(crate) const FORM_BYTES: usize = 1 << 20;

/// Most fields of a content form (spec, item 11).
pub(crate) const FORM_FIELDS: usize = 4_000;

/// A content form as posted: its plain fields, the blocks typed, in their numbers' order,
/// and the type picked beside each "Add block".
pub(crate) struct Posted<T> {
    pub(crate) fields: T,
    pub(crate) blocks: Vec<TypedBlock>,
    pub(crate) adding: BTreeMap<usize, String>,
}

/// Reads a posted content form, whose blocks are fields named `block-{n}-{field}`, their
/// buttons `block-{n}-button-{k}-{field}` and their cells `block-{n}-cell-{k}-{field}`
/// (spec, items 18 and 30).
///
/// # Errors
/// 413 past the limits of size or fields, 400 for a form no page sends.
pub(crate) fn posted<T: DeserializeOwned>(body: &[u8]) -> Result<Posted<T>, StatusCode> {
    if body.len() > FORM_BYTES {
        return Err(StatusCode::PAYLOAD_TOO_LARGE);
    }
    let pairs: Vec<(String, String)> =
        serde_urlencoded::from_bytes(body).map_err(|_| StatusCode::BAD_REQUEST)?;
    if pairs.len() > FORM_FIELDS {
        return Err(StatusCode::PAYLOAD_TOO_LARGE);
    }
    let fields = serde_urlencoded::from_bytes(body).map_err(|_| StatusCode::BAD_REQUEST)?;
    let mut blocks: BTreeMap<usize, Slots> = BTreeMap::new();
    let mut adding = BTreeMap::new();
    for (name, value) in pairs {
        if let Some(gap) = name.strip_prefix("add-type-") {
            adding.insert(number(gap)?, value);
        } else if let Some(rest) = name.strip_prefix("block-") {
            let (number_part, field) = rest.split_once('-').ok_or(StatusCode::BAD_REQUEST)?;
            let (block, buttons, cells) = blocks.entry(number(number_part)?).or_default();
            if let Some(button) = field.strip_prefix("button-") {
                let (slot, field) = button.split_once('-').ok_or(StatusCode::BAD_REQUEST)?;
                button_field(buttons.entry(number(slot)?).or_default(), field, value)?;
            } else if let Some(cell) = field.strip_prefix("cell-") {
                let (slot, field) = cell.split_once('-').ok_or(StatusCode::BAD_REQUEST)?;
                cell_field(cells.entry(number(slot)?).or_default(), field, value)?;
            } else {
                block_field(block, field, value)?;
            }
        }
    }
    let blocks = blocks
        .into_values()
        .map(|(mut block, buttons, cells)| {
            block.buttons = buttons.into_values().collect();
            block.cells = cells.into_values().collect();
            block
        })
        .collect();
    Ok(Posted {
        fields,
        blocks,
        adding,
    })
}

/// A block as posted, with its button and cell slots by number.
type Slots = (
    TypedBlock,
    BTreeMap<usize, TypedButton>,
    BTreeMap<usize, TypedCell>,
);

/// Puts the value of a cell's `field` in `cell`.
fn cell_field(cell: &mut TypedCell, field: &str, value: String) -> Result<(), StatusCode> {
    let slot = match field {
        "kind" => &mut cell.kind,
        "text" => &mut cell.text,
        "image" => &mut cell.image,
        "description" => &mut cell.description,
        "caption" => &mut cell.caption,
        _ => return Err(StatusCode::BAD_REQUEST),
    };
    *slot = value;
    Ok(())
}

/// Puts the value of a block's `field` in `block`.
fn block_field(block: &mut TypedBlock, field: &str, value: String) -> Result<(), StatusCode> {
    let slot = match field {
        "type" => &mut block.kind,
        "text" => &mut block.text,
        "title" => &mut block.title,
        "subtitle" => &mut block.subtitle,
        "tone" => &mut block.tone,
        "height" => &mut block.height,
        "image" => &mut block.image,
        "heading" => &mut block.heading,
        "style" => &mut block.style,
        "focus" => &mut block.focus,
        "ratio" => &mut block.ratio,
        "source" => &mut block.source,
        "count" => &mut block.count,
        _ => return Err(StatusCode::BAD_REQUEST),
    };
    *slot = value;
    Ok(())
}

/// Puts the value of a button's `field` in `button`.
fn button_field(button: &mut TypedButton, field: &str, value: String) -> Result<(), StatusCode> {
    let slot = match field {
        "label" => &mut button.label,
        "kind" => &mut button.kind,
        "page" => &mut button.page,
        "text" => &mut button.text,
        "description" => &mut button.description,
        "icon" => &mut button.icon,
        "title" => &mut button.title,
        "body" => &mut button.body,
        "branch" => &mut button.branch,
        "newtab" => {
            button.new_tab = value == "1";
            return Ok(());
        }
        _ => return Err(StatusCode::BAD_REQUEST),
    };
    *slot = value;
    Ok(())
}

/// A block or gap number of the form.
fn number(typed: &str) -> Result<usize, StatusCode> {
    typed.parse().map_err(|_| StatusCode::BAD_REQUEST)
}

/// What a button of the editor asks, other than saving.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Edit {
    /// "Convert to blocks" (spec, item 17).
    Convert,
    /// A block moved, copied, removed or added (spec, item 18).
    Move(BlockMove),
}

/// The edit the button `op` asks; `None` when the form was sent to be saved.
///
/// # Errors
/// 400 for a button no page has.
pub(crate) fn edit(op: &str, adding: &BTreeMap<usize, String>) -> Result<Option<Edit>, StatusCode> {
    if op.is_empty() {
        return Ok(None);
    }
    if op == "convert" {
        return Ok(Some(Edit::Convert));
    }
    let (verb, place) = op.rsplit_once('-').ok_or(StatusCode::BAD_REQUEST)?;
    let place = number(place)?;
    let moved = match verb {
        "up" => BlockMove::Up(place),
        "down" => BlockMove::Down(place),
        "duplicate" => BlockMove::Duplicate(place),
        "remove" => BlockMove::Remove(place),
        "add" => {
            let kind = adding
                .get(&place)
                .map_or(Some(BlockType::Text), |name| BlockType::from_name(name))
                .ok_or(StatusCode::BAD_REQUEST)?;
            BlockMove::Add(place, kind)
        }
        _ => return Err(StatusCode::BAD_REQUEST),
    };
    Ok(Some(Edit::Move(moved)))
}

/// The Fluent key of a block type's name.
pub(crate) const fn type_key(kind: BlockType) -> &'static str {
    match kind {
        BlockType::Text => "contents-block-type-text",
        BlockType::Hero => "contents-block-type-hero",
        BlockType::Links => "contents-block-type-links",
        BlockType::Cards => "contents-block-type-cards",
        BlockType::Columns => "contents-block-type-columns",
        BlockType::Showcase => "contents-block-type-showcase",
        BlockType::Html => "contents-block-type-html",
    }
}

/// The Fluent key of a destination kind's name.
const fn destination_key(kind: DestinationKind) -> &'static str {
    match kind {
        DestinationKind::Page => "contents-destination-page",
        DestinationKind::News => "contents-destination-news",
        DestinationKind::Search => "contents-destination-search",
        DestinationKind::Account => "contents-destination-account",
        DestinationKind::Path => "contents-destination-path",
        DestinationKind::Outside => "contents-destination-outside",
    }
}

/// A page a button may go to, as the editor offers it.
pub(crate) struct PageChoice {
    /// Its number.
    pub(crate) id: i64,
    /// Its title.
    pub(crate) title: String,
    /// Whether the readers of the page being edited see it now (spec, item 12).
    pub(crate) shown: bool,
}

/// `values` as the options of a `<select>`, `typed` chosen.
fn choices<const N: usize>(
    values: [(&'static str, &'static str); N],
    typed: &str,
    t: &I18n,
) -> Vec<ContentChoice> {
    values
        .into_iter()
        .map(|(value, key)| ContentChoice {
            value: value.to_owned(),
            label: t.get(key),
            selected: value == typed,
        })
        .collect()
}

/// What a page does not show of a piece of HTML, one line for each thing, for its editor and
/// its preview (spec, item 38).
pub(crate) fn left_out(t: &I18n, html: &PageHtml) -> Vec<String> {
    let mut lines: Vec<String> = html
        .left_out()
        .iter()
        .map(|left| {
            t.get_texts(
                match left.reason {
                    HtmlReason::Unsafe => "contents-html-left-unsafe",
                    HtmlReason::Tag => "contents-html-left-tag",
                    HtmlReason::Misplaced => "contents-html-left-misplaced",
                    HtmlReason::Attribute => "contents-html-left-attribute",
                    HtmlReason::Link => "contents-html-left-link",
                    HtmlReason::Image => "contents-html-left-image",
                },
                &[("line", &left.line.to_string()), ("name", &left.name)],
            )
        })
        .collect();
    if html.more_left_out() > 0 {
        let more = html.more_left_out().to_string();
        lines.push(t.get_with("contents-html-left-more", "count", &more));
    }
    lines
}

/// The blocks typed, as the form draws them, with the pages their buttons may go to,
/// the branches a contact card may show and the sources a Showcase may show.
pub(crate) fn block_forms(
    t: &I18n,
    blocks: &[TypedBlock],
    pages: &[PageChoice],
    branches: &[Named<BranchId>],
    offers: &[ShowcaseOffer],
) -> Vec<BlockForm> {
    blocks
        .iter()
        .enumerate()
        .map(|(index, block)| {
            let kind = BlockType::from_name(&block.kind).unwrap_or(BlockType::Text);
            let number = index + 1;
            // A Links or Cards block offers one empty slot past its items or cards, and at
            // least three or two, so one is added without scripts (spec, item 18).
            let (slots, legend) = match kind {
                BlockType::Text | BlockType::Columns | BlockType::Showcase | BlockType::Html => {
                    (0, "contents-button-legend")
                }
                BlockType::Hero => (
                    MAX_HERO_BUTTONS.max(block.buttons.len()),
                    "contents-button-legend",
                ),
                BlockType::Links => (
                    (block.buttons.len() + 1).clamp(3, MAX_LINK_ITEMS.max(block.buttons.len())),
                    "contents-item-legend",
                ),
                BlockType::Cards => (
                    (block.buttons.len() + 1).clamp(2, MAX_CARDS.max(block.buttons.len())),
                    "contents-card-legend",
                ),
            };
            let empty = TypedButton::default();
            let heading = t.get_texts(
                "contents-block-number",
                &[
                    ("number", &number.to_string()),
                    ("type", &t.get(type_key(kind))),
                ],
            );
            BlockForm {
                number,
                kind: kind.as_str(),
                type_name: t.get(type_key(kind)),
                drag_label: t.get_with("contents-block-drag", "block", &heading),
                heading,
                text: block.text.clone(),
                title: block.title.clone(),
                subtitle: block.subtitle.clone(),
                tones: choices(
                    HeroTone::ALL.map(|tone| (tone.as_str(), tone_key(tone))),
                    &block.tone,
                    t,
                ),
                heights: choices(
                    HeroHeight::ALL.map(|height| (height.as_str(), height_key(height))),
                    &block.height,
                    t,
                ),
                image: block.image.clone(),
                links_heading: block.heading.clone(),
                styles: choices(
                    LinkStyle::ALL.map(|style| (style.as_str(), style_key(style))),
                    &block.style,
                    t,
                ),
                focuses: choices(
                    HeroFocus::ALL.map(|focus| (focus.as_str(), focus_key(focus))),
                    &block.focus,
                    t,
                ),
                ratios: choices(
                    ColumnRatio::ALL.map(|ratio| (ratio.as_str(), ratio_key(ratio))),
                    &block.ratio,
                    t,
                ),
                cells: if kind == BlockType::Columns {
                    cell_forms(t, &block.cells)
                } else {
                    Vec::new()
                },
                sources: if kind == BlockType::Showcase {
                    showcase_sources(t, &block.source, offers)
                } else {
                    Vec::new()
                },
                count: block.count.clone(),
                left_out: if kind == BlockType::Html {
                    left_out(t, &PageHtml::new(&block.text))
                } else {
                    Vec::new()
                },
                buttons: (0..slots)
                    .map(|slot| {
                        let mut form = button_form(
                            t,
                            slot + 1,
                            block.buttons.get(slot).unwrap_or(&empty),
                            pages,
                            branches,
                        );
                        form.legend = t.get_with(legend, "number", &(slot + 1).to_string());
                        form
                    })
                    .collect(),
            }
        })
        .collect()
}

/// A source a Showcase may show besides the new titles, with its name
/// (page-builder.md, item 33): a public list, a digital collection or a saved search.
pub(crate) struct ShowcaseOffer {
    /// The source.
    pub(crate) source: ShowcaseSource,
    /// Its name.
    pub(crate) name: String,
}

/// The sources a Showcase offers, `typed` chosen: the new titles, the most borrowed and
/// most held ones, then the public lists,
/// the digital collections and the saved searches. A source chosen before that is no
/// longer offered (a list made private, a collection or search deleted) stays chosen,
/// named as such, so saving the page keeps it; readers see nothing from it (edge case
/// 18).
fn showcase_sources(t: &I18n, typed: &str, offers: &[ShowcaseOffer]) -> Vec<ContentChoice> {
    let mut sources = vec![ContentChoice {
        value: ShowcaseSource::NewTitles.value(),
        label: t.get("contents-showcase-new-titles"),
        selected: false,
    }];
    sources.extend(Use::ALL.into_iter().flat_map(|what| {
        UsePeriod::ALL.map(|period| ContentChoice {
            value: ShowcaseSource::Popular(what, period).value(),
            label: crate::popular::source_text(t, what, period),
            selected: false,
        })
    }));
    sources.extend(offers.iter().filter_map(|offer| {
        let key = match offer.source {
            ShowcaseSource::NewTitles | ShowcaseSource::Popular(..) => return None,
            ShowcaseSource::List(_) => "contents-showcase-list",
            ShowcaseSource::Collection(_) => "contents-showcase-collection",
            ShowcaseSource::Search(_) => "contents-showcase-search",
        };
        Some(ContentChoice {
            value: offer.source.value(),
            label: t.get_with(key, "name", &offer.name),
            selected: false,
        })
    }));
    if let Some(source) = sources.iter_mut().find(|source| source.value == typed) {
        source.selected = true;
        return sources;
    }
    let gone = match ShowcaseSource::from_value(typed) {
        Some(ShowcaseSource::List(_)) => "contents-showcase-list-gone",
        Some(ShowcaseSource::Collection(_)) => "contents-showcase-collection-gone",
        Some(ShowcaseSource::Search(_)) => "contents-showcase-search-gone",
        Some(ShowcaseSource::NewTitles | ShowcaseSource::Popular(..)) | None => return sources,
    };
    sources.push(ContentChoice {
        value: typed.to_owned(),
        label: t.get(gone),
        selected: true,
    });
    sources
}

/// The two cells of a Columns block as the form draws them; a cell missing from a
/// hand-made form is drawn empty.
fn cell_forms(t: &I18n, cells: &[TypedCell]) -> Vec<CellForm> {
    let empty = TypedCell::default();
    (0..COLUMN_CELLS)
        .map(|index| {
            let cell = cells.get(index).unwrap_or(&empty);
            let kind = if cell.kind.is_empty() {
                CellKind::Text.as_str()
            } else {
                cell.kind.as_str()
            };
            CellForm {
                number: index + 1,
                legend: t.get(if index == 0 {
                    "contents-cell-left"
                } else {
                    "contents-cell-right"
                }),
                kinds: choices(
                    CellKind::ALL.map(|kind| (kind.as_str(), cell_kind_key(kind))),
                    kind,
                    t,
                ),
                is_image: kind == CellKind::Image.as_str(),
                text: cell.text.clone(),
                image: cell.image.clone(),
                description: cell.description.clone(),
                caption: cell.caption.clone(),
            }
        })
        .collect()
}

const fn ratio_key(ratio: ColumnRatio) -> &'static str {
    match ratio {
        ColumnRatio::Even => "contents-ratio-even",
        ColumnRatio::WideLeft => "contents-ratio-wide-left",
        ColumnRatio::WideRight => "contents-ratio-wide-right",
    }
}

const fn cell_kind_key(kind: CellKind) -> &'static str {
    match kind {
        CellKind::Text => "contents-cell-text",
        CellKind::Image => "contents-cell-image",
    }
}

const fn style_key(style: LinkStyle) -> &'static str {
    match style {
        LinkStyle::Buttons => "contents-style-buttons",
        LinkStyle::Tiles => "contents-style-tiles",
        LinkStyle::List => "contents-style-list",
    }
}

/// The Fluent key of an icon's name (spec, item 29).
pub(crate) const fn icon_key(icon: PageIcon) -> &'static str {
    match icon {
        PageIcon::Book => "contents-icon-book",
        PageIcon::Calendar => "contents-icon-calendar",
        PageIcon::Clock => "contents-icon-clock",
        PageIcon::News => "contents-icon-news",
        PageIcon::Lists => "contents-icon-lists",
        PageIcon::Repository => "contents-icon-repository",
        PageIcon::Search => "contents-icon-search",
        PageIcon::Patrons => "contents-icon-patrons",
        PageIcon::Place => "contents-icon-place",
        PageIcon::Phone => "contents-icon-phone",
        PageIcon::Email => "contents-icon-email",
        PageIcon::Wireless => "contents-icon-wireless",
        PageIcon::Computer => "contents-icon-computer",
        PageIcon::Form => "contents-icon-form",
        PageIcon::Accessibility => "contents-icon-accessibility",
        PageIcon::Children => "contents-icon-children",
    }
}

const fn tone_key(tone: HeroTone) -> &'static str {
    match tone {
        HeroTone::Accent => "contents-tone-accent",
        HeroTone::Dark => "contents-tone-dark",
        HeroTone::Light => "contents-tone-light",
    }
}

const fn focus_key(focus: HeroFocus) -> &'static str {
    match focus {
        HeroFocus::Top => "contents-focus-top",
        HeroFocus::Center => "contents-focus-center",
        HeroFocus::Bottom => "contents-focus-bottom",
    }
}

const fn height_key(height: HeroHeight) -> &'static str {
    match height {
        HeroHeight::Compact => "contents-height-compact",
        HeroHeight::Tall => "contents-height-tall",
    }
}

/// Button slot `number` as the form draws it. A page readers do not see now is marked
/// "destination unavailable" (spec, item 12).
fn button_form(
    t: &I18n,
    number: usize,
    button: &TypedButton,
    pages: &[PageChoice],
    branches: &[Named<BranchId>],
) -> ButtonForm {
    let page = button.page.trim();
    let mut page_choices = vec![ContentChoice {
        value: String::new(),
        label: t.get("contents-button-no-page"),
        selected: page.is_empty(),
    }];
    page_choices.extend(pages.iter().map(|choice| ContentChoice {
        value: choice.id.to_string(),
        label: if choice.shown {
            choice.title.clone()
        } else {
            t.get_with("contents-button-page-draft", "title", &choice.title)
        },
        selected: choice.id.to_string() == page,
    }));
    let unavailable = button.kind == DestinationKind::Page.as_str()
        && !page.is_empty()
        && !pages
            .iter()
            .any(|choice| choice.shown && choice.id.to_string() == page);
    ButtonForm {
        number,
        legend: t.get_with("contents-button-legend", "number", &number.to_string()),
        label: button.label.clone(),
        kinds: choices(
            DestinationKind::ALL.map(|kind| (kind.as_str(), destination_key(kind))),
            if button.kind.is_empty() {
                DestinationKind::Page.as_str()
            } else {
                &button.kind
            },
            t,
        ),
        pages: page_choices,
        text: button.text.clone(),
        description: button.description.clone(),
        title: button.title.clone(),
        body: button.body.clone(),
        branches: {
            let chosen = button.branch.trim();
            let mut choices = vec![ContentChoice {
                value: String::new(),
                label: t.get("contents-card-written"),
                selected: chosen.is_empty(),
            }];
            choices.extend(branches.iter().map(|branch| ContentChoice {
                value: branch.id.0.to_string(),
                label: t.get_with("contents-card-branch", "branch", &branch.name),
                selected: branch.id.0.to_string() == chosen,
            }));
            choices
        },
        icons: {
            let mut icons = vec![ContentChoice {
                value: String::new(),
                label: t.get("contents-icon-none"),
                selected: button.icon.is_empty(),
            }];
            icons.extend(PageIcon::ALL.into_iter().map(|icon| ContentChoice {
                value: icon.as_str().to_owned(),
                label: t.get(icon_key(icon)),
                selected: icon.as_str() == button.icon,
            }));
            icons
        },
        new_tab: button.new_tab,
        unavailable: unavailable.then(|| t.get("contents-destination-unavailable")),
    }
}

/// The texts the editor's script fills in (page-builder.md, items 20 and 21).
pub(crate) fn editor_texts(t: &I18n, open: Option<usize>) -> EditorTexts {
    EditorTexts {
        open: open.unwrap_or(1),
        label: t.get_texts(
            "contents-block-number",
            &[("number", "{number}"), ("type", "{type}")],
        ),
        moved: t.get_texts(
            "contents-block-moved",
            &[
                ("type", "{type}"),
                ("position", "{position}"),
                ("count", "{count}"),
            ],
        ),
        removed: t.get_with("contents-block-removed", "type", "{type}"),
        drag: t.get_with("contents-block-drag", "block", "{block}"),
        added: t.get_texts(
            "contents-block-added",
            &[
                ("type", "{type}"),
                ("position", "{position}"),
                ("count", "{count}"),
            ],
        ),
        max: MAX_BLOCKS,
    }
}

/// The block to open after `moved` changed the blocks, now `count` of them: the block
/// moved, copied or added; none after a removal (page-builder.md, item 20).
pub(crate) const fn opened(moved: BlockMove, count: usize) -> Option<usize> {
    let number = match moved {
        BlockMove::Up(number) => number.saturating_sub(1),
        BlockMove::Down(number) | BlockMove::Duplicate(number) | BlockMove::Add(number, _) => {
            number + 1
        }
        BlockMove::Remove(_) => return None,
    };
    if number == 0 || number > count {
        // A move past an end changed nothing: the block stays where it was.
        return match moved {
            BlockMove::Up(number) | BlockMove::Down(number) if number <= count => Some(number),
            _ => None,
        };
    }
    Some(number)
}

/// The types of the editor's "Add block" menu, those `taken` where the content shows, each
/// with what it is for (spec, items 22 and 32).
pub(crate) fn block_kinds(t: &I18n, taken: &[BlockType]) -> Vec<BlockKind> {
    taken
        .iter()
        .copied()
        .map(|kind| BlockKind {
            value: kind.as_str(),
            label: t.get(type_key(kind)),
            about: t.get(about_key(kind)),
        })
        .collect()
}

/// The Fluent key of the line that says what a block type is for.
const fn about_key(kind: BlockType) -> &'static str {
    match kind {
        BlockType::Text => "contents-block-about-text",
        BlockType::Hero => "contents-block-about-hero",
        BlockType::Links => "contents-block-about-links",
        BlockType::Cards => "contents-block-about-cards",
        BlockType::Columns => "contents-block-about-columns",
        BlockType::Showcase => "contents-block-about-showcase",
        BlockType::Html => "contents-block-about-html",
    }
}

/// One empty block of each type `taken`, numbered 0, which the editor's script copies when "Add
/// block" is chosen; it numbers the copy by its place (spec, items 20 and 22).
pub(crate) fn new_blocks(
    t: &I18n,
    taken: &[BlockType],
    pages: &[PageChoice],
    branches: &[Named<BranchId>],
    offers: &[ShowcaseOffer],
) -> Vec<BlockForm> {
    let empty: Vec<TypedBlock> = taken.iter().copied().map(TypedBlock::empty).collect();
    block_forms(t, &empty, pages, branches, offers)
        .into_iter()
        .map(|block| BlockForm { number: 0, ..block })
        .collect()
}

pub(crate) fn block_types(t: &I18n, taken: &[BlockType]) -> Vec<ContentChoice> {
    taken
        .iter()
        .copied()
        .map(|kind| ContentChoice {
            value: kind.as_str().to_owned(),
            label: t.get(type_key(kind)),
            selected: kind == BlockType::Text,
        })
        .collect()
}

/// Why a document is refused, naming the block, its type and the button (spec, item
/// 11); `None` for an unknown type or choice, which no page sends.
pub(crate) fn refusal_text(
    t: &I18n,
    refusal: DocumentRefusal,
    field_text: impl Fn(elzevir_app::contents::ContentFieldError) -> String,
) -> Option<String> {
    let problem = match refusal.problem {
        DocumentProblem::NoBlocks => t.get("contents-error-no-blocks"),
        DocumentProblem::TooManyBlocks => t.get("contents-error-many-blocks"),
        DocumentProblem::TooLong => t.get("contents-error-blocks-long"),
        DocumentProblem::UnknownType | DocumentProblem::UnknownChoice => return None,
        DocumentProblem::Field(error) => field_text(error),
        DocumentProblem::Block(error) => t.get(block_error_key(error)),
    };
    let Some((number, kind)) = refusal.block else {
        return Some(problem);
    };
    let number = number.to_string();
    let kind = t.get(type_key(kind));
    let in_item = match refusal.block {
        Some((_, BlockType::Links)) => "contents-error-in-item",
        Some((_, BlockType::Cards)) => "contents-error-in-card",
        Some((_, BlockType::Columns)) => "contents-error-in-cell",
        _ => "contents-error-in-button",
    };
    Some(match refusal.item {
        Some(button) => t.get_texts(
            in_item,
            &[
                ("number", &number),
                ("type", &kind),
                ("button", &button.to_string()),
                ("problem", &problem),
            ],
        ),
        None => t.get_texts(
            "contents-error-in-block",
            &[("number", &number), ("type", &kind), ("problem", &problem)],
        ),
    })
}

/// The Fluent key of what is wrong with a block's field.
const fn block_error_key(error: BlockFieldError) -> &'static str {
    match error {
        BlockFieldError::Short(field, problem) => match (field, problem) {
            (ShortField::Title, ShortProblem::Empty) => "contents-error-block-title-empty",
            (ShortField::Title, ShortProblem::TooLong) => "contents-error-block-title-long",
            (ShortField::Title, ShortProblem::Control) => "contents-error-block-title-control",
            (ShortField::Subtitle, ShortProblem::Empty) => "contents-error-subtitle-empty",
            (ShortField::Subtitle, ShortProblem::TooLong) => "contents-error-subtitle-long",
            (ShortField::Subtitle, ShortProblem::Control) => "contents-error-subtitle-control",
            (ShortField::Label | ShortField::ItemLabel, ShortProblem::Empty) => {
                "contents-error-label-empty"
            }
            (ShortField::Label | ShortField::ItemLabel, ShortProblem::Control) => {
                "contents-error-label-control"
            }
            (ShortField::Label, ShortProblem::TooLong) => "contents-error-label-long",
            (ShortField::ItemLabel, ShortProblem::TooLong) => "contents-error-item-label-long",
            (ShortField::Description, ShortProblem::Empty) => "contents-error-description-empty",
            (ShortField::Description, ShortProblem::TooLong) => "contents-error-description-long",
            (ShortField::Description, ShortProblem::Control) => {
                "contents-error-description-control"
            }
            (ShortField::CardTitle, ShortProblem::Empty) => "contents-error-card-title-empty",
            (ShortField::CardTitle, ShortProblem::TooLong) => "contents-error-card-title-long",
            (ShortField::CardTitle, ShortProblem::Control) => "contents-error-card-title-control",
            (ShortField::ImageDescription, ShortProblem::Empty) => {
                "contents-error-image-description-empty"
            }
            (ShortField::ImageDescription, ShortProblem::TooLong) => {
                "contents-error-image-description-long"
            }
            (ShortField::ImageDescription | ShortField::Caption, ShortProblem::Control) => {
                "contents-error-image-text-control"
            }
            // A caption is never required, so it is never refused as empty.
            (ShortField::Caption, ShortProblem::Empty | ShortProblem::TooLong) => {
                "contents-error-caption-long"
            }
        },
        BlockFieldError::TooManyButtons => "contents-error-many-buttons",
        BlockFieldError::TooManyItems => "contents-error-many-items",
        BlockFieldError::NoItems => "contents-error-no-items",
        BlockFieldError::TooManyCards => "contents-error-many-cards",
        BlockFieldError::NoCards => "contents-error-no-cards",
        BlockFieldError::CardTextTooLong => "contents-error-card-text-long",
        BlockFieldError::BranchCardWritten => "contents-error-branch-card-written",
        BlockFieldError::Image => "contents-error-hero-image",
        BlockFieldError::Cells => "contents-error-cells",
        BlockFieldError::CellTextEmpty => "contents-error-cell-text-empty",
        BlockFieldError::CellTextTooLong => "contents-error-cell-text-long",
        BlockFieldError::NoImage => "contents-error-cell-no-image",
        BlockFieldError::HtmlEmpty => "contents-error-html-empty",
        BlockFieldError::HtmlNotAllowed => "contents-error-html-not-allowed",
        BlockFieldError::ShowcaseCount => "contents-error-showcase-count",
        BlockFieldError::Destination(error) => match error {
            // No form sends an unknown kind; it is refused before it is named.
            DestinationError::UnknownKind | DestinationError::NoPage => "contents-error-no-page",
            DestinationError::SearchEmpty => "contents-error-search-empty",
            DestinationError::SearchTooLong => "contents-error-search-long",
            DestinationError::NotSameSite => "contents-error-path",
            DestinationError::NotSafe => "contents-error-unsafe",
            DestinationError::AddressTooLong => "contents-error-address-long",
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(serde::Deserialize)]
    struct Title {
        #[serde(default)]
        title: String,
    }

    #[test]
    fn the_blocks_are_read_in_their_numbers_order() {
        let body = b"title=P%C3%A1gina&block-2-type=text&block-2-text=Dois&block-1-type=text&block-1-text=Um&block-10-type=text&block-10-text=Dez&add-type-3=text";
        let posted: Posted<Title> = posted(body).unwrap();
        assert_eq!(posted.fields.title, "Página");
        let texts: Vec<&str> = posted
            .blocks
            .iter()
            .map(|block| block.text.as_str())
            .collect();
        assert_eq!(texts, ["Um", "Dois", "Dez"]);
        assert_eq!(posted.adding.get(&3).map(String::as_str), Some("text"));
    }

    #[test]
    fn a_hero_and_its_button_slots_are_read() {
        let body = b"block-1-type=hero&block-1-title=Clube&block-1-tone=dark&block-1-height=tall&block-1-button-2-label=Agenda&block-1-button-2-kind=search&block-1-button-2-text=clube+de+leitura&block-1-button-2-newtab=1&block-1-button-1-label=&block-1-button-1-kind=page&block-1-button-1-page=";
        let posted: Posted<Title> = posted(body).unwrap();
        assert_eq!(posted.blocks.len(), 1);
        let hero = &posted.blocks[0];
        assert_eq!((hero.kind.as_str(), hero.title.as_str()), ("hero", "Clube"));
        assert_eq!((hero.tone.as_str(), hero.height.as_str()), ("dark", "tall"));
        assert_eq!(hero.buttons.len(), 2);
        assert!(hero.buttons[0].is_empty());
        assert_eq!(hero.buttons[1].text, "clube de leitura");
        assert!(hero.buttons[1].new_tab);
        assert!(!hero.buttons[0].new_tab);
    }

    #[test]
    fn a_page_readers_do_not_see_is_an_unavailable_destination() {
        let t = I18n::english().unwrap();
        let pages = [
            PageChoice {
                id: 3,
                title: "Horário".to_owned(),
                shown: true,
            },
            PageChoice {
                id: 4,
                title: "Rascunho".to_owned(),
                shown: false,
            },
        ];
        let to = |page: &str| TypedButton {
            label: "Ir".to_owned(),
            kind: "page".to_owned(),
            page: page.to_owned(),
            ..TypedButton::default()
        };
        let hero = TypedBlock {
            buttons: vec![to("3"), to("4")],
            ..TypedBlock::empty(BlockType::Hero)
        };
        let forms = block_forms(
            &t,
            &[hero, TypedBlock::empty(BlockType::Hero)],
            &pages,
            &[],
            &[],
        );
        let form = &forms[0];
        assert_eq!(forms[1].buttons.len(), MAX_HERO_BUTTONS);
        assert!(form.buttons[0].unavailable.is_none());
        assert!(form.buttons[1].unavailable.is_some());
        assert!(form.buttons[1].pages[2].label.contains("not shown"));
        assert!(form.buttons[1].pages[2].selected);
        assert!(form.tones[0].selected);
    }

    #[test]
    fn a_form_past_its_limits_or_with_unknown_block_fields_is_refused() {
        let many = "a=1&".repeat(FORM_FIELDS + 1);
        assert_eq!(
            posted::<Title>(many.as_bytes()).err(),
            Some(StatusCode::PAYLOAD_TOO_LARGE)
        );
        let big = format!("title={}", "a".repeat(FORM_BYTES));
        assert_eq!(
            posted::<Title>(big.as_bytes()).err(),
            Some(StatusCode::PAYLOAD_TOO_LARGE)
        );
        for body in [
            "block-1-color=x",
            "block-x-text=a",
            "block-1=a",
            "add-type-a=text",
            "block-1-button-1-href=x",
            "block-1-button-x-label=a",
            "block-1-button-1=a",
        ] {
            assert_eq!(
                posted::<Title>(body.as_bytes()).err(),
                Some(StatusCode::BAD_REQUEST),
                "{body}"
            );
        }
    }

    #[test]
    fn every_choice_of_the_block_editor_is_translated() {
        for lang in [I18n::english().unwrap(), I18n::portuguese().unwrap()] {
            for kind in BlockType::ALL {
                assert!(lang.has(type_key(kind)));
            }
            for kind in DestinationKind::ALL {
                assert!(lang.has(destination_key(kind)));
            }
            for tone in HeroTone::ALL {
                assert!(lang.has(tone_key(tone)));
            }
            for height in HeroHeight::ALL {
                assert!(lang.has(height_key(height)));
            }
            for focus in HeroFocus::ALL {
                assert!(lang.has(focus_key(focus)));
            }
            for style in LinkStyle::ALL {
                assert!(lang.has(style_key(style)));
            }
            for icon in PageIcon::ALL {
                assert!(lang.has(icon_key(icon)));
            }
        }
    }

    #[test]
    fn every_key_the_block_editor_uses_is_translated() {
        for lang in [I18n::english().unwrap(), I18n::portuguese().unwrap()] {
            let fields = [
                ShortField::Title,
                ShortField::Subtitle,
                ShortField::Label,
                ShortField::ItemLabel,
                ShortField::Description,
                ShortField::CardTitle,
            ];
            let problems = [
                ShortProblem::Empty,
                ShortProblem::TooLong,
                ShortProblem::Control,
            ];
            let destinations = [
                DestinationError::NoPage,
                DestinationError::SearchEmpty,
                DestinationError::SearchTooLong,
                DestinationError::NotSameSite,
                DestinationError::NotSafe,
                DestinationError::AddressTooLong,
            ];
            let errors = fields
                .into_iter()
                .flat_map(|field| problems.map(|problem| BlockFieldError::Short(field, problem)))
                .chain(destinations.map(BlockFieldError::Destination))
                .chain([
                    BlockFieldError::TooManyButtons,
                    BlockFieldError::Image,
                    BlockFieldError::TooManyItems,
                    BlockFieldError::NoItems,
                    BlockFieldError::TooManyCards,
                    BlockFieldError::NoCards,
                    BlockFieldError::CardTextTooLong,
                    BlockFieldError::BranchCardWritten,
                ]);
            for error in errors {
                assert!(lang.has(block_error_key(error)), "{error:?}");
            }
        }
    }

    #[test]
    fn every_label_of_the_block_editor_is_translated() {
        for lang in [I18n::english().unwrap(), I18n::portuguese().unwrap()] {
            for key in [
                "contents-blocks-legend",
                "contents-blocks-hint",
                "contents-block-number",
                "contents-block-up",
                "contents-block-down",
                "contents-block-duplicate",
                "contents-block-remove",
                "contents-block-more",
                "contents-block-drag",
                "contents-block-drag-hint",
                "contents-block-moved",
                "contents-block-removed",
                "contents-block-undo",
                "contents-block-add",
                "contents-block-add-type",
                "contents-convert",
                "contents-convert-hint",
                "contents-error-in-block",
                "contents-error-no-blocks",
                "contents-error-many-blocks",
                "contents-error-blocks-long",
                "contents-error-blocks-here",
                "contents-error-in-button",
                "contents-hero-title",
                "contents-hero-subtitle",
                "contents-hero-tone",
                "contents-hero-height",
                "contents-hero-image",
                "contents-item-legend",
                "contents-links-heading",
                "contents-links-style",
                "contents-links-hint",
                "contents-item-description",
                "contents-item-icon",
                "contents-icon-none",
                "contents-error-in-item",
                "contents-card-legend",
                "contents-cards-heading",
                "contents-cards-hint",
                "contents-card-title",
                "contents-card-text",
                "contents-card-icon",
                "contents-card-link-label",
                "contents-error-in-card",
                "contents-card-shows",
                "contents-card-written",
                "contents-card-address",
                "contents-card-phone",
                "contents-card-email",
                "contents-card-site",
                "contents-hero-image-hint",
                "contents-hero-focus",
                "contents-button-legend",
                "contents-button-label",
                "contents-button-destination",
                "contents-button-page",
                "contents-button-no-page",
                "contents-button-page-draft",
                "contents-button-text",
                "contents-button-hint",
                "contents-button-new-tab",
                "contents-destination-unavailable",
                "contents-link-new-tab",
                "contents-link-outside",
                "contents-link-outside-new-tab",
            ] {
                assert!(lang.has(key), "{key}");
            }
        }
    }

    #[test]
    fn each_button_names_its_edit() {
        let adding = BTreeMap::from([(2, "text".to_owned()), (3, "slider".to_owned())]);
        assert_eq!(edit("", &adding), Ok(None));
        assert_eq!(edit("convert", &adding), Ok(Some(Edit::Convert)));
        assert_eq!(
            edit("up-2", &adding),
            Ok(Some(Edit::Move(BlockMove::Up(2))))
        );
        assert_eq!(
            edit("add-2", &adding),
            Ok(Some(Edit::Move(BlockMove::Add(2, BlockType::Text))))
        );
        for op in ["add-3", "jump-1", "up", "up-x"] {
            assert_eq!(edit(op, &adding), Err(StatusCode::BAD_REQUEST), "{op}");
        }
    }

    #[test]
    fn a_showcase_offers_its_sources_by_kind_and_keeps_one_gone() {
        // page-builder.md, item 33 and edge case 18.
        use elzevir_app::record_lists::ListId;
        use elzevir_app::repository::DigitalCollectionId;
        use elzevir_app::saved_searches::SavedSearchId;
        let t = I18n::english().unwrap();
        let offers = [
            ShowcaseOffer {
                source: ShowcaseSource::List(ListId(3)),
                name: "Verão".to_owned(),
            },
            ShowcaseOffer {
                source: ShowcaseSource::Collection(DigitalCollectionId(0x2a)),
                name: "Teses".to_owned(),
            },
            ShowcaseOffer {
                source: ShowcaseSource::Search(SavedSearchId(5)),
                name: "Poesia".to_owned(),
            },
        ];
        let labels = |typed: &str| -> Vec<(String, bool)> {
            showcase_sources(&t, typed, &offers)
                .into_iter()
                .map(|choice| (choice.label, choice.selected))
                .collect()
        };
        let popular: Vec<(String, bool)> = [
            ("Most borrowed", [1, 3, 6, 12]),
            ("Most held", [1, 3, 6, 12]),
        ]
        .into_iter()
        .flat_map(|(what, months)| {
            months.map(|months| match months {
                1 => (format!("{what}, last month"), false),
                _ => (format!("{what}, last {months} months"), false),
            })
        })
        .collect();
        let after = |typed: &str| -> Vec<(String, bool)> {
            let mut all = labels(typed);
            assert_eq!(all.drain(1..9).collect::<Vec<_>>(), popular);
            all
        };
        assert_eq!(
            after("search-5"),
            [
                ("New titles".to_owned(), false),
                ("List: Verão".to_owned(), false),
                ("Digital collection: Teses".to_owned(), false),
                ("Saved search: Poesia".to_owned(), true),
            ]
        );
        assert_eq!(
            labels("search-6").last().unwrap(),
            &("A saved search that no longer exists".to_owned(), true)
        );
        assert_eq!(
            labels("collection-0000000000000000000000000000002b")
                .last()
                .unwrap(),
            &(
                "A digital collection that no longer exists".to_owned(),
                true
            )
        );
        assert_eq!(after("shelf-1").len(), 4, "no source is not kept");
    }
}
