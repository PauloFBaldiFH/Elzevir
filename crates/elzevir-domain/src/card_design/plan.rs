// SPDX-License-Identifier: GPL-3.0-or-later
//! The card plan (docs/specs/circulation/patron-cards.md, item 19): every card's page and
//! box, and each element's lines, bars or image, from the cards sheet, its adjustment, the
//! design, the starting position and each card's values.

use super::{CardDesign, CardElement, CardPart, ImageElement, TextElement};
use crate::label_design::{
    Across, BARCODE_TEXT, Face, Measure, NARROWEST_BAR, NoSuchPosition, PlannedBarcode,
    PlannedLine, Wrapping, lay_bars, rounded, share, wrap,
};
use crate::length::{Length, LengthUnit};
use crate::print_sheet::{Adjustment, LabelBox, Sheet};
use crate::symbology::SymbolRefusal;

/// Micrometres in one inch, of which a point is 1/72.
const INCH: i64 = 25_400;

/// The values of one card's parts, as the patron record gives them (dates already written
/// in the design's language).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CardValues(pub Vec<(CardPart, String)>);

impl CardValues {
    /// The value of `part`: a fixed text is its own.
    #[must_use]
    pub fn value(&self, part: &CardPart) -> Option<String> {
        if let CardPart::FixedText(text) = part {
            return Some(text.clone());
        }
        self.0
            .iter()
            .find(|(key, _)| key == part)
            .map(|(_, text)| text.clone())
    }

    /// The parts of a text element with a value, each on one line, joined with a space
    /// (item 13.1).
    #[must_use]
    pub fn text(&self, parts: &[CardPart]) -> String {
        let mut values = Vec::with_capacity(parts.len());
        for part in parts {
            let Some(text) = self.value(part) else {
                continue;
            };
            let text = text.replace(['\r', '\n'], " ");
            let text = text.trim();
            if !text.is_empty() {
                values.push(text.to_owned());
            }
        }
        values.join(" ")
    }
}

/// A library image's size in pixels, which gives its proportions (item 17).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageSize {
    /// Pixels across.
    pub width: u32,
    /// Pixels down.
    pub height: u32,
}

/// An image placed on a card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlannedImage {
    /// The library image's number.
    pub image: i64,
    /// Its left edge, across the page.
    pub x: Length,
    /// Its top edge, down the page.
    pub y: Length,
    /// Its width, from its height and proportions.
    pub width: Length,
    /// Its height.
    pub height: Length,
}

/// One thing drawn on a card, in the design's order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Drawn {
    /// A line of text.
    Line(PlannedLine),
    /// The barcode.
    Barcode(PlannedBarcode),
    /// An image.
    Image(PlannedImage),
}

/// One card of the plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedCard {
    /// The page, counted from 0.
    pub page: usize,
    /// Its box on the page; everything drawn is clipped to it.
    pub frame: LabelBox,
    /// What is drawn on it, in order: a later item over an earlier one.
    pub drawn: Vec<Drawn>,
}

/// The guide grid (item 11.3): a line every `step`, stronger every fifth and tenth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Grid {
    /// The distance between two lines.
    pub step: Length,
    /// The unit the card's size is written in, in its corners.
    pub unit: LengthUnit,
}

impl Grid {
    /// The grid of a design shown in `unit`: every millimetre, or every tenth of an inch
    /// for inches and points.
    #[must_use]
    pub const fn for_unit(unit: LengthUnit) -> Self {
        let step = match unit {
            LengthUnit::Millimetre | LengthUnit::Centimetre => 1_000,
            LengthUnit::Inch | LengthUnit::Point => INCH / 10,
        };
        Self {
            step: Length::from_micrometres(step),
            unit,
        }
    }
}

/// Something the preview and the print report show (item 19).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CardWarning {
    /// The card number of the card at `card` cannot be printed in the symbology.
    Barcode {
        /// The card, counted from 0 among the values given.
        card: usize,
        /// Why.
        refusal: SymbolRefusal,
    },
    /// A text element of the card at `card` did not fit in its most lines.
    Cut {
        /// The card, counted from 0 among the values given.
        card: usize,
        /// The element, counted from 0.
        element: usize,
    },
    /// An element stands wholly outside the card.
    Outside {
        /// The element, counted from 0.
        element: usize,
    },
    /// An image element names an image whose size is not known.
    NoImage {
        /// The element, counted from 0.
        element: usize,
    },
    /// A narrow bar is under [`NARROWEST_BAR`].
    NarrowBars,
}

/// A print of cards laid out on pages.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CardPlan {
    /// The page's width.
    pub page_width: Length,
    /// The page's height.
    pub page_height: Length,
    /// Whether the PDF draws each card's edge.
    pub outlines: bool,
    /// The guide grid, when the design asks for it.
    pub grid: Option<Grid>,
    /// Every card, in print order.
    pub cards: Vec<PlannedCard>,
    /// How many pages it takes.
    pub pages: usize,
    /// Warnings, each once except per-card ones.
    pub warnings: Vec<CardWarning>,
}

/// The plan of `cards` printed with `design` on `sheet` after `adjustment`, from position
/// `start` of the first page (item 19). `images` gives a library image's size in pixels.
///
/// # Errors
///
/// [`NoSuchPosition`] when `start` is not a position of the sheet.
pub fn plan(
    sheet: &Sheet,
    adjustment: &Adjustment,
    design: &CardDesign,
    start: u16,
    cards: &[CardValues],
    images: &impl Fn(i64) -> Option<ImageSize>,
    measure: &(impl Measure + ?Sized),
) -> Result<CardPlan, NoSuchPosition> {
    let positions = sheet.positions();
    if start == 0 || start > positions {
        return Err(NoSuchPosition(start));
    }
    let mut plan = CardPlan {
        page_width: sheet.geometry().page_width,
        page_height: sheet.geometry().page_height,
        outlines: design.outlines,
        grid: design.grid.then(|| Grid::for_unit(design.unit)),
        ..CardPlan::default()
    };
    let per_page = usize::from(positions);
    for (index, values) in cards.iter().enumerate() {
        let slot = usize::from(start - 1) + index;
        let position = u16::try_from(slot % per_page + 1).unwrap_or(1);
        let Some(frame) = sheet.label_box(adjustment, position) else {
            continue;
        };
        let card = Card {
            frame,
            index,
            measure,
        };
        let mut drawn = Vec::new();
        let mut warnings = Vec::new();
        for (element, entry) in design.elements.iter().enumerate() {
            // Every card has the same size, so an element off one is off all: it is
            // reported once and drawn on none.
            if card.outside(entry, images) {
                if index == 0 {
                    warnings.push(CardWarning::Outside { element });
                }
                continue;
            }
            card.draw(element, entry, values, images, &mut drawn, &mut warnings);
        }
        plan.cards.push(PlannedCard {
            page: slot / per_page,
            frame,
            drawn,
        });
        for warning in warnings {
            let per_card = matches!(
                warning,
                CardWarning::Barcode { .. } | CardWarning::Cut { .. }
            );
            if per_card || !plan.warnings.contains(&warning) {
                plan.warnings.push(warning);
            }
        }
        plan.pages = slot / per_page + 1;
    }
    Ok(plan)
}

/// One card being drawn.
struct Card<'a, M: ?Sized> {
    frame: LabelBox,
    index: usize,
    measure: &'a M,
}

impl<M: Measure + ?Sized> Card<'_, M> {
    fn draw(
        &self,
        element: usize,
        entry: &CardElement,
        values: &CardValues,
        images: &impl Fn(i64) -> Option<ImageSize>,
        drawn: &mut Vec<Drawn>,
        warnings: &mut Vec<CardWarning>,
    ) {
        match entry {
            CardElement::Text(text) => {
                let (lines, cut) = self.lines(text, values);
                if cut {
                    warnings.push(CardWarning::Cut {
                        card: self.index,
                        element,
                    });
                }
                drawn.extend(lines.into_iter().map(Drawn::Line));
            }
            CardElement::Barcode(barcode) => {
                let data = values.value(&CardPart::CardNumber).unwrap_or_default();
                let symbol = match barcode.symbology.encode(data.trim()) {
                    Ok(symbol) => symbol,
                    Err(refusal) => {
                        warnings.push(CardWarning::Barcode {
                            card: self.index,
                            refusal,
                        });
                        return;
                    }
                };
                let x = self.frame.x.micrometres() + barcode.position.across.micrometres();
                let top = self.frame.y.micrometres() + barcode.position.down.micrometres();
                let width = share(self.frame.width.micrometres(), barcode.width);
                let height = share(self.frame.height.micrometres(), barcode.bar_height);
                if width < NARROWEST_BAR.micrometres() * i64::from(symbol.modules()) {
                    warnings.push(CardWarning::NarrowBars);
                }
                // The ascent at 72 points is one inch of size; scaled to the text's size.
                let ascent = rounded(
                    self.measure.ascent(BARCODE_TEXT, 72).micrometres() * (height / 2),
                    INCH,
                );
                drawn.push(Drawn::Barcode(PlannedBarcode {
                    bars: lay_bars(&symbol, x, width),
                    top: Length::from_micrometres(top),
                    height: Length::from_micrometres(height),
                    text: if barcode.number {
                        symbol.text
                    } else {
                        String::new()
                    },
                    x: Length::from_micrometres(x),
                    width: Length::from_micrometres(width),
                    text_size: Length::from_micrometres(height / 2),
                    text_baseline: Length::from_micrometres(top + height + ascent),
                }));
            }
            CardElement::Image(image) => match self.image(image, images) {
                Some(placed) => drawn.push(Drawn::Image(placed)),
                None if self.index == 0 => warnings.push(CardWarning::NoImage { element }),
                None => {}
            },
        }
    }

    /// The lines of `text` on this card, and whether some of it was cut (item 13).
    fn lines(&self, text: &TextElement, values: &CardValues) -> (Vec<PlannedLine>, bool) {
        let content = values.text(&text.parts);
        if content.is_empty() {
            return (Vec::new(), false);
        }
        let face = Face {
            family: text.font,
            style: text.style,
        };
        let left = self.frame.x.micrometres() + text.position.across.micrometres();
        let width = self.text_width(text);
        let wrapping = Wrapping {
            most_lines: text.most_lines,
            ellipsis: text.ellipsis,
            face,
            size: text.size,
            width: Length::from_micrometres(width),
        };
        let wrapped = wrap(&content, &wrapping, self.measure);
        let spacing = rounded(
            i64::from(text.size) * i64::from(text.line_spacing) * INCH,
            7_200,
        );
        let first = self.frame.y.micrometres() + text.position.down.micrometres();
        let lines = wrapped
            .lines
            .into_iter()
            .zip(0..)
            .map(|(line, row)| {
                let measured = self.measure.width(face, text.size, &line).micrometres();
                let x = match text.align {
                    Across::Left => left,
                    Across::Centre => left + (width - measured) / 2,
                    Across::Right => left + width - measured,
                };
                PlannedLine {
                    face,
                    size: text.size,
                    x: Length::from_micrometres(x),
                    baseline: Length::from_micrometres(first + row * spacing),
                    text: line,
                }
            })
            .collect();
        (lines, wrapped.cut)
    }

    /// The width a text's lines may take: its own, or up to the card's right edge.
    fn text_width(&self, text: &TextElement) -> i64 {
        text.width.map_or_else(
            || self.frame.width.micrometres() - text.position.across.micrometres(),
            Length::micrometres,
        )
    }

    /// `image` placed by its top-left corner, its width from its proportions.
    fn image(
        &self,
        image: &ImageElement,
        images: &impl Fn(i64) -> Option<ImageSize>,
    ) -> Option<PlannedImage> {
        let size = images(image.image).filter(|size| size.width > 0 && size.height > 0)?;
        let height = image.height.micrometres();
        let width = rounded(height * i64::from(size.width), i64::from(size.height));
        Some(PlannedImage {
            image: image.image,
            x: Length::from_micrometres(
                self.frame.x.micrometres() + image.position.across.micrometres(),
            ),
            y: Length::from_micrometres(
                self.frame.y.micrometres() + image.position.down.micrometres(),
            ),
            width: Length::from_micrometres(width),
            height: image.height,
        })
    }

    /// Whether `entry`'s rectangle misses the card entirely (item 19): a text's from its
    /// ascent to its descent across its width, a barcode's with its number, an image's.
    fn outside(&self, entry: &CardElement, images: &impl Fn(i64) -> Option<ImageSize>) -> bool {
        let position = entry.position();
        let (across, down) = (position.across.micrometres(), position.down.micrometres());
        let (top, width, height) = match entry {
            CardElement::Text(text) => {
                let face = Face {
                    family: text.font,
                    style: text.style,
                };
                let ascent = self.measure.ascent(face, text.size).micrometres();
                let descent = self.measure.descent(face, text.size).micrometres();
                (down - ascent, self.text_width(text), ascent + descent)
            }
            CardElement::Barcode(barcode) => {
                let bars = share(self.frame.height.micrometres(), barcode.bar_height);
                (
                    down,
                    share(self.frame.width.micrometres(), barcode.width),
                    bars + bars / 2,
                )
            }
            CardElement::Image(image) => {
                // An image whose size is unknown is reported as such when drawn.
                let Some(placed) = self.image(image, images) else {
                    return false;
                };
                (down, placed.width.micrometres(), image.height.micrometres())
            }
        };
        let (card_width, card_height) = (
            self.frame.width.micrometres(),
            self.frame.height.micrometres(),
        );
        width <= 0
            || height <= 0
            || across >= card_width
            || across + width <= 0
            || top >= card_height
            || top + height <= 0
    }
}
