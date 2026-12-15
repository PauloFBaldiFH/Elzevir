// SPDX-License-Identifier: GPL-3.0-or-later
//! The card plan (docs/specs/circulation/patron-cards.md, item 19): every card's page and
//! box, and each element's lines, bars or image, from the cards sheet, its adjustment, the
//! design, the starting position and each card's values.

use super::{
    CardDesign, CardElement, CardPart, ImageElement, NARROWEST_MODULE, QR_QUIET_ZONE, QrElement,
    QrRefusal, Side, TextElement, qr_symbol,
};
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

    /// The parts of a QR code with a value, each on one line and trimmed, joined with
    /// nothing between them (item 50).
    #[must_use]
    pub fn joined(&self, parts: &[CardPart]) -> String {
        parts
            .iter()
            .filter_map(|part| self.value(part))
            .map(|text| text.replace(['\r', '\n'], "").trim().to_owned())
            .collect()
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

/// A QR code placed on a card (item 51).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedQr {
    /// The left edge of its square, quiet zone included, across the page.
    pub x: Length,
    /// The top edge of its square, down the page.
    pub y: Length,
    /// The square's side, quiet zone included.
    pub size: Length,
    /// The square's side in modules, the quiet zone of [`QR_QUIET_ZONE`] on each side
    /// included: a module is `size` divided by it.
    pub modules: u32,
    /// The dark modules as runs along each row, counted inside the quiet zone: the row,
    /// the first column and how many modules.
    pub runs: Vec<(u32, u32, u32)>,
    /// The text it holds.
    pub text: String,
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
    /// A QR code.
    Qr(PlannedQr),
}

/// One card of the plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedCard {
    /// The page, counted from 0.
    pub page: usize,
    /// Its box on the page; everything drawn is clipped to it.
    pub frame: LabelBox,
    /// Whether the PDF draws its edge, as its design asks.
    pub outline: bool,
    /// The guide grid, when its design asks for it.
    pub grid: Option<Grid>,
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
        /// Whether it is the back design's barcode.
        back: bool,
        /// Why.
        refusal: SymbolRefusal,
    },
    /// A text element of the card at `card` did not fit in its most lines.
    Cut {
        /// The card, counted from 0 among the values given.
        card: usize,
        /// Whether the element is the back design's.
        back: bool,
        /// The element, counted from 0.
        element: usize,
    },
    /// An element stands wholly outside the card.
    Outside {
        /// Whether the element is the back design's.
        back: bool,
        /// The element, counted from 0.
        element: usize,
    },
    /// An image element names an image whose size is not known.
    NoImage {
        /// Whether the element is the back design's.
        back: bool,
        /// The element, counted from 0.
        element: usize,
    },
    /// A narrow bar is under [`NARROWEST_BAR`].
    NarrowBars,
    /// The QR code of the card at `card` prints nothing (item 51).
    Qr {
        /// The card, counted from 0 among the values given.
        card: usize,
        /// Whether it is the back design's QR code.
        back: bool,
        /// Why.
        refusal: QrRefusal,
    },
    /// A QR code's module is under [`NARROWEST_MODULE`] (item 51).
    NarrowModules,
}

/// A print of cards laid out on pages.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CardPlan {
    /// The page's width.
    pub page_width: Length,
    /// The page's height.
    pub page_height: Length,
    /// Every card, in print order: with a back design, each card's front then its back.
    pub cards: Vec<PlannedCard>,
    /// How many pages it takes.
    pub pages: usize,
    /// Warnings, each once except per-card ones.
    pub warnings: Vec<CardWarning>,
}

/// The plan of `cards` printed with `design` on `sheet` after `adjustment`, from position
/// `start` of the first page (item 19): a print with no back design. A design whose side is
/// back is laid out reflected, as item 41 says. `images` gives a library image's size in
/// pixels.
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
    let print = CardPrint {
        sheet,
        adjustment,
        front: design,
        back: None,
        start,
    };
    print_plan(&print, cards, images, measure)
}

/// What a print lays out besides the cards' values (items 40 and 41).
#[derive(Debug, Clone, Copy)]
pub struct CardPrint<'a> {
    /// The cards sheet.
    pub sheet: &'a Sheet,
    /// The printer adjustment.
    pub adjustment: &'a Adjustment,
    /// The design printed first, on the front pages.
    pub front: &'a CardDesign,
    /// The design of the backs, printed on a page of its own after each page of fronts.
    pub back: Option<&'a CardDesign>,
    /// The first position used on the first page.
    pub start: u16,
}

/// The plan of `cards` printed as `print` says (items 19, 40 and 41): each page of fronts
/// from position `start`, and with a back design a page of the same cards' backs after it,
/// each back on its front's box reflected across the page's vertical centre line
/// ([`Sheet::reflected_box`]). A front design whose side is back is reflected too.
///
/// Koha: `patroncards/create-pdf.pl`, which alternates pages card by card instead and swaps
/// neighbouring cards for a back layout printed alone (section 7).
///
/// # Errors
///
/// [`NoSuchPosition`] when `start` is not a position of the sheet.
pub fn print_plan(
    print: &CardPrint<'_>,
    cards: &[CardValues],
    images: &impl Fn(i64) -> Option<ImageSize>,
    measure: &(impl Measure + ?Sized),
) -> Result<CardPlan, NoSuchPosition> {
    let positions = print.sheet.positions();
    if print.start == 0 || print.start > positions {
        return Err(NoSuchPosition(print.start));
    }
    let mut plan = CardPlan {
        page_width: print.sheet.geometry().page_width,
        page_height: print.sheet.geometry().page_height,
        ..CardPlan::default()
    };
    let per_page = usize::from(positions);
    let designs: Vec<(&CardDesign, bool)> = std::iter::once((print.front, false))
        .chain(print.back.map(|back| (back, true)))
        .collect();
    let sides = designs.len();
    for (index, values) in cards.iter().enumerate() {
        let slot = usize::from(print.start - 1) + index;
        let position = u16::try_from(slot % per_page + 1).unwrap_or(1);
        for (side, &(design, back)) in designs.iter().enumerate() {
            let reflected = back || design.side == Side::Back;
            let frame = if reflected {
                print.sheet.reflected_box(print.adjustment, position)
            } else {
                print.sheet.label_box(print.adjustment, position)
            };
            let Some(frame) = frame else {
                continue;
            };
            let card = Card {
                frame,
                index,
                back,
                measure,
            };
            let mut warnings = Vec::new();
            let drawn = card.all(design, values, images, &mut warnings);
            plan.cards.push(PlannedCard {
                page: slot / per_page * sides + side,
                frame,
                outline: design.outlines,
                grid: design.grid.then(|| Grid::for_unit(design.unit)),
                drawn,
            });
            for warning in warnings {
                let per_card = matches!(
                    warning,
                    CardWarning::Barcode { .. } | CardWarning::Cut { .. } | CardWarning::Qr { .. }
                );
                if per_card || !plan.warnings.contains(&warning) {
                    plan.warnings.push(warning);
                }
            }
        }
        plan.pages = (slot / per_page + 1) * sides;
    }
    Ok(plan)
}

/// One card being drawn.
struct Card<'a, M: ?Sized> {
    frame: LabelBox,
    index: usize,
    back: bool,
    measure: &'a M,
}

impl<M: Measure + ?Sized> Card<'_, M> {
    /// Everything `design` draws on this card, in order.
    fn all(
        &self,
        design: &CardDesign,
        values: &CardValues,
        images: &impl Fn(i64) -> Option<ImageSize>,
        warnings: &mut Vec<CardWarning>,
    ) -> Vec<Drawn> {
        let mut drawn = Vec::new();
        for (element, entry) in design.elements.iter().enumerate() {
            // Every card has the same size, so an element off one is off all: it is
            // reported once and drawn on none.
            if self.outside(entry, images) {
                if self.index == 0 {
                    warnings.push(CardWarning::Outside {
                        back: self.back,
                        element,
                    });
                }
                continue;
            }
            self.draw(element, entry, values, images, &mut drawn, warnings);
        }
        drawn
    }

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
                        back: self.back,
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
                            back: self.back,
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
            CardElement::Qr(qr) => match self.qr(qr, values) {
                Ok((placed, narrow)) => {
                    if narrow {
                        warnings.push(CardWarning::NarrowModules);
                    }
                    drawn.push(Drawn::Qr(placed));
                }
                Err(refusal) => warnings.push(CardWarning::Qr {
                    card: self.index,
                    back: self.back,
                    refusal,
                }),
            },
            CardElement::Image(image) => match self.image(image, images) {
                Some(placed) => drawn.push(Drawn::Image(placed)),
                None if self.index == 0 => warnings.push(CardWarning::NoImage {
                    back: self.back,
                    element,
                }),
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

    /// `qr` placed by its top-left corner with this card's text, and whether its module is
    /// under [`NARROWEST_MODULE`] (item 51).
    fn qr(&self, qr: &QrElement, values: &CardValues) -> Result<(PlannedQr, bool), QrRefusal> {
        let text = values.joined(&qr.parts);
        let symbol = qr_symbol(&text)?;
        let modules = symbol.side + 2 * QR_QUIET_ZONE;
        let narrow = qr.size.micrometres() < NARROWEST_MODULE.micrometres() * i64::from(modules);
        let placed = PlannedQr {
            x: Length::from_micrometres(
                self.frame.x.micrometres() + qr.position.across.micrometres(),
            ),
            y: Length::from_micrometres(
                self.frame.y.micrometres() + qr.position.down.micrometres(),
            ),
            size: qr.size,
            modules,
            runs: symbol
                .runs()
                .into_iter()
                .map(|(row, column, length)| (row + QR_QUIET_ZONE, column + QR_QUIET_ZONE, length))
                .collect(),
            text,
        };
        Ok((placed, narrow))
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

    /// The rectangle `entry` takes on the card, from the card's top-left corner (items 19
    /// and 52): a text's from its ascent to its descent across its width, a barcode's with
    /// its number, a QR code's square, an image's; `None` for an image whose size is not
    /// known.
    fn footprint(
        &self,
        entry: &CardElement,
        images: &impl Fn(i64) -> Option<ImageSize>,
    ) -> Option<Footprint> {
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
            CardElement::Qr(qr) => (down, qr.size.micrometres(), qr.size.micrometres()),
            CardElement::Image(image) => {
                let placed = self.image(image, images)?;
                (down, placed.width.micrometres(), image.height.micrometres())
            }
        };
        Some(Footprint {
            left: Length::from_micrometres(across),
            top: Length::from_micrometres(top),
            width: Length::from_micrometres(width),
            height: Length::from_micrometres(height),
        })
    }

    /// Whether `entry`'s rectangle misses the card entirely (item 19).
    fn outside(&self, entry: &CardElement, images: &impl Fn(i64) -> Option<ImageSize>) -> bool {
        // An image whose size is unknown is reported as such when drawn.
        let Some(footprint) = self.footprint(entry, images) else {
            return false;
        };
        let (left, top) = (footprint.left.micrometres(), footprint.top.micrometres());
        let (width, height) = (
            footprint.width.micrometres(),
            footprint.height.micrometres(),
        );
        let (card_width, card_height) = (
            self.frame.width.micrometres(),
            self.frame.height.micrometres(),
        );
        width <= 0
            || height <= 0
            || left >= card_width
            || left + width <= 0
            || top >= card_height
            || top + height <= 0
    }
}

/// The rectangle an element takes on a card, from the card's top-left corner (item 52).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Footprint {
    /// Its left edge, across the card.
    pub left: Length,
    /// Its top edge, down the card.
    pub top: Length,
    /// Its width.
    pub width: Length,
    /// Its height.
    pub height: Length,
}

/// The rectangle each element of `design` takes on a card the size of `frame`, in the
/// design's order, for the editor to place a handle over it (item 52). An image whose size
/// is not known takes a square as tall as it.
pub fn footprints<M: Measure + ?Sized>(
    design: &CardDesign,
    frame: LabelBox,
    images: &impl Fn(i64) -> Option<ImageSize>,
    measure: &M,
) -> Vec<Footprint> {
    let card = Card {
        frame,
        index: 0,
        back: false,
        measure,
    };
    design
        .elements
        .iter()
        .map(|entry| {
            card.footprint(entry, images).unwrap_or_else(|| {
                let position = entry.position();
                let side = match entry {
                    CardElement::Image(image) => image.height,
                    _ => Length::from_micrometres(0),
                };
                Footprint {
                    left: position.across,
                    top: position.down,
                    width: side,
                    height: side,
                }
            })
        })
        .collect()
}
