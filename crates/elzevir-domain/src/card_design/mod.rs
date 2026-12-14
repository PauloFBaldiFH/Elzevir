// SPDX-License-Identifier: GPL-3.0-or-later
//! Card designs: what a patron card shows and where (docs/specs/circulation/patron-cards.md,
//! items 11 to 18, 20, 21 and 50), and the dates a card writes (item 14).

mod order;
mod plan;
mod qr;

#[cfg(test)]
mod tests;

pub use order::{CardOrder, OrderKey, ordered};
pub use plan::{
    CardPlan, CardPrint, CardValues, CardWarning, Drawn, Footprint, Grid, ImageSize, PlannedCard,
    PlannedImage, PlannedQr, footprints, plan as card_plan, print_plan as card_print_plan,
};
pub use qr::{
    LARGEST_QR, MAX_QR_CODES, MAX_QR_PARTS, NARROWEST_MODULE, QR_QUIET_ZONE, QrElement, QrRefusal,
    QrSymbol, SMALLEST_QR, qr_symbol,
};

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::label_design::{Across, FontFamily, Style};
use crate::length::{Length, LengthUnit};
use crate::print_sheet::MAX_LENGTH;
use crate::symbology::Symbology;

/// The most elements a design has (item 12).
pub const MAX_ELEMENTS: usize = 20;
/// The most text elements (item 12; Koha allows 3).
pub const MAX_TEXTS: usize = 12;
/// The most barcodes (item 12).
pub const MAX_BARCODES: usize = 1;
/// The most images (item 12; Koha allows 2).
pub const MAX_IMAGES: usize = 4;
/// The most parts a text element joins (item 13.1).
pub const MAX_PARTS: usize = 6;
/// The most lines a text element takes (item 13.5).
pub const MAX_LINES: u8 = 4;
/// The longest fixed text, in characters (item 14).
pub const MAX_FIXED_TEXT: usize = 200;

/// Which side of the card a design prints (item 11.1; Koha's `page_side`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Side {
    /// The front (Koha `F`).
    Front,
    /// The back (Koha `B`).
    Back,
}

/// A language a card writes its dates in (item 14).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CardLanguage {
    /// Month, day and year: `3/12/2027`.
    English,
    /// Day, month and year with two-digit day and month: `12/03/2027`.
    PortugueseBrazil,
}

impl CardLanguage {
    /// `date` as a card in this language writes it.
    #[must_use]
    pub fn format(self, date: Date) -> String {
        match self {
            Self::English => format!("{}/{}/{}", date.month(), date.day(), date.year()),
            Self::PortugueseBrazil => {
                format!("{:02}/{:02}/{}", date.day(), date.month(), date.year())
            }
        }
    }
}

/// The language a design writes dates in (item 11.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DateLanguage {
    /// The language of whoever prints (the default).
    Printer,
    /// Always this one.
    Fixed(CardLanguage),
}

impl DateLanguage {
    /// The language dates are written in when `printer` prints.
    #[must_use]
    pub const fn resolve(self, printer: CardLanguage) -> CardLanguage {
        match self {
            Self::Printer => printer,
            Self::Fixed(language) => language,
        }
    }
}

/// Where a text part's value comes from (item 14). Nothing here reads the CPF, the address,
/// the contacts or the date of birth.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CardPart {
    /// The patron's given name.
    GivenName,
    /// The patron's surname.
    Surname,
    /// Given name and surname.
    FullName,
    /// The card number.
    CardNumber,
    /// The name of the patron's category.
    Category,
    /// The name of the patron's home branch.
    HomeBranch,
    /// The date of the last enrolment.
    EnrolledOn,
    /// The date of expiry.
    ExpiresOn,
    /// The value of an additional patron field printed on cards, by the field's number.
    AdditionalField(i64),
    /// Text typed in the design.
    FixedText(String),
}

impl CardPart {
    /// Every part read from the patron but additional fields, in the order a form offers
    /// them.
    pub const READ: [Self; 8] = [
        Self::FullName,
        Self::GivenName,
        Self::Surname,
        Self::CardNumber,
        Self::Category,
        Self::HomeBranch,
        Self::EnrolledOn,
        Self::ExpiresOn,
    ];
}

/// Where an element stands: from the card's top-left corner across to its left edge, and
/// down to its top (a text's first baseline, the top of the bars) (item 12).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Position {
    /// Across, from the card's left edge.
    pub across: Length,
    /// Down, from the card's top edge.
    pub down: Length,
}

impl Position {
    /// A position in whole micrometres, for designs written in code.
    #[must_use]
    pub const fn micrometres(across: i64, down: i64) -> Self {
        Self {
            across: Length::from_micrometres(across),
            down: Length::from_micrometres(down),
        }
    }
}

/// One or more lines of text read from the patron (item 13).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextElement {
    /// Where its first line's baseline starts.
    pub position: Position,
    /// The parts joined with a space.
    pub parts: Vec<CardPart>,
    /// The font family.
    pub font: FontFamily,
    /// The style.
    pub style: Style,
    /// The size in whole points.
    pub size: u8,
    /// Baseline to baseline, in percent of the size.
    pub line_spacing: u16,
    /// How wide its lines may be; `None` reaches the card's right edge.
    pub width: Option<Length>,
    /// Alignment within that width.
    pub align: Across,
    /// The most lines.
    pub most_lines: u8,
    /// Whether a cut last line ends with "…".
    pub ellipsis: bool,
}

/// The card number as a barcode (item 16).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BarcodeElement {
    /// Where the top-left corner of the bars stands.
    pub position: Position,
    /// The symbology.
    pub symbology: Symbology,
    /// Its width in thousandths of the card's width.
    pub width: u16,
    /// The bars' height in thousandths of the card's height.
    pub bar_height: u16,
    /// Whether the number prints under the bars.
    pub number: bool,
}

/// A library image (item 17).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageElement {
    /// Where its top-left corner stands.
    pub position: Position,
    /// The library image's number.
    pub image: i64,
    /// Its height; the width follows the image's proportions.
    pub height: Length,
}

/// One element of a card design, drawn in order (item 12).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CardElement {
    /// Lines of text.
    Text(TextElement),
    /// The card number's barcode.
    Barcode(BarcodeElement),
    /// A library image.
    Image(ImageElement),
    /// A QR code (item 50).
    Qr(QrElement),
}

impl CardElement {
    /// Where it stands.
    #[must_use]
    pub const fn position(&self) -> Position {
        match self {
            Self::Text(text) => text.position,
            Self::Barcode(barcode) => barcode.position,
            Self::Image(image) => image.position,
            Self::Qr(qr) => qr.position,
        }
    }
}

/// The settings of a card design, as a form or the switch proposes them (item 11); the
/// name, the description and the preferred sheet are checked where the other designs and
/// the sheets are known.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardDesign {
    /// Front or back.
    pub side: Side,
    /// Whether the PDF draws each card's edge.
    pub outlines: bool,
    /// Whether the PDF draws the guide grid.
    pub grid: bool,
    /// The unit lengths are shown in, which also sets the grid's step.
    pub unit: LengthUnit,
    /// The language dates are written in.
    pub date_language: DateLanguage,
    /// The elements, in drawing order.
    pub elements: Vec<CardElement>,
}

/// One number of a card design with a range (items 13 and 16).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CardNumber {
    /// Whole points, 2 to 72.
    Size,
    /// Percent of the size, 80 to 300.
    LineSpacing,
    /// Lines, 1 to [`MAX_LINES`].
    MostLines,
    /// Thousandths of the card's width, 100 to 1,000.
    BarcodeWidth,
    /// Thousandths of the card's height, 20 to 1,000.
    BarHeight,
}

impl CardNumber {
    /// The lowest and highest value allowed.
    #[must_use]
    pub const fn range(self) -> (u16, u16) {
        match self {
            Self::Size => (2, 72),
            Self::LineSpacing => (80, 300),
            Self::MostLines => (1, 4),
            Self::BarcodeWidth => (100, 1_000),
            Self::BarHeight => (20, 1_000),
        }
    }
}

/// A kind of element, for the counts of item 12.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ElementKind {
    /// Text elements, at most [`MAX_TEXTS`].
    Text,
    /// Barcodes, at most [`MAX_BARCODES`].
    Barcode,
    /// Images, at most [`MAX_IMAGES`].
    Image,
    /// QR codes, at most [`MAX_QR_CODES`].
    Qr,
}

/// Why a card design cannot be saved (item 18), as far as the design alone tells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CardRefusal {
    /// The design has no element.
    NoElements,
    /// More than [`MAX_ELEMENTS`] elements.
    TooManyElements,
    /// More elements of a kind than item 12 allows.
    TooManyOfKind {
        /// Which kind.
        kind: ElementKind,
    },
    /// A number is outside its range.
    OutOfRange {
        /// The element, counted from 0.
        element: usize,
        /// Which number.
        number: CardNumber,
    },
    /// A length is negative or above one metre, or a width or height is zero.
    Length {
        /// The element, counted from 0.
        element: usize,
    },
    /// A text element has no part.
    NoParts {
        /// The element, counted from 0.
        element: usize,
    },
    /// A text element has more than [`MAX_PARTS`] parts.
    TooManyParts {
        /// The element, counted from 0.
        element: usize,
    },
    /// A fixed text is empty or longer than [`MAX_FIXED_TEXT`] characters, or a QR code's
    /// fixed texts are longer together.
    FixedText {
        /// The element, counted from 0.
        element: usize,
    },
    /// A QR code joins a part other than the card number and fixed texts (item 50).
    QrPart {
        /// The element, counted from 0.
        element: usize,
    },
    /// A QR code's size is outside [`SMALLEST_QR`] to [`LARGEST_QR`] (item 50).
    QrSize {
        /// The element, counted from 0.
        element: usize,
    },
}

impl CardDesign {
    /// The refusals of item 18 this design meets, none when it can be saved.
    #[must_use]
    pub fn refusals(&self) -> Vec<CardRefusal> {
        let mut refusals = Vec::new();
        if self.elements.is_empty() {
            refusals.push(CardRefusal::NoElements);
        }
        if self.elements.len() > MAX_ELEMENTS {
            refusals.push(CardRefusal::TooManyElements);
        }
        let counts = [
            (ElementKind::Text, MAX_TEXTS),
            (ElementKind::Barcode, MAX_BARCODES),
            (ElementKind::Image, MAX_IMAGES),
            (ElementKind::Qr, MAX_QR_CODES),
        ];
        for (kind, most) in counts {
            if self.count(kind) > most {
                refusals.push(CardRefusal::TooManyOfKind { kind });
            }
        }
        for (element, entry) in self.elements.iter().enumerate() {
            refusals.extend(element_refusals(element, entry));
        }
        refusals
    }

    /// How many elements of `kind` the design has.
    #[must_use]
    pub fn count(&self, kind: ElementKind) -> usize {
        self.elements
            .iter()
            .filter(|element| {
                kind == match element {
                    CardElement::Text(_) => ElementKind::Text,
                    CardElement::Barcode(_) => ElementKind::Barcode,
                    CardElement::Image(_) => ElementKind::Image,
                    CardElement::Qr(_) => ElementKind::Qr,
                }
            })
            .count()
    }

    /// The library images the design places, each once, in drawing order.
    #[must_use]
    pub fn images(&self) -> Vec<i64> {
        let mut images: Vec<i64> = Vec::new();
        for element in &self.elements {
            if let CardElement::Image(image) = element
                && !images.contains(&image.image)
            {
                images.push(image.image);
            }
        }
        images
    }

    /// The additional patron fields the design prints, each once.
    #[must_use]
    pub fn additional_fields(&self) -> Vec<i64> {
        let mut fields: Vec<i64> = Vec::new();
        for element in &self.elements {
            let CardElement::Text(text) = element else {
                continue;
            };
            for part in &text.parts {
                if let CardPart::AdditionalField(field) = part
                    && !fields.contains(field)
                {
                    fields.push(*field);
                }
            }
        }
        fields
    }

    /// A new design (item 21): the full name, the card number and its barcode.
    #[must_use]
    pub fn new_default() -> Self {
        Self {
            side: Side::Front,
            outlines: false,
            grid: false,
            unit: LengthUnit::Millimetre,
            date_language: DateLanguage::Printer,
            elements: vec![
                CardElement::Text(TextElement {
                    style: Style::Bold,
                    ..text(CardPart::FullName, 10, Position::micrometres(3_000, 6_000))
                }),
                CardElement::Text(text(
                    CardPart::CardNumber,
                    8,
                    Position::micrometres(3_000, 11_000),
                )),
                CardElement::Barcode(BarcodeElement {
                    position: Position::micrometres(3_000, 14_000),
                    symbology: Symbology::Code39,
                    width: 800,
                    bar_height: 200,
                    number: true,
                }),
            ],
        }
    }

    /// The factory design "Patron card", today's card placed as elements (item 20) on an
    /// ID-1 card of 85.6 × 54 mm with 4 mm around the content.
    #[must_use]
    pub fn factory_card() -> Self {
        let content = Some(Length::from_micrometres(77_600));
        let line = |part, size, down| TextElement {
            width: content,
            ellipsis: true,
            ..text(part, size, Position::micrometres(4_000, down))
        };
        Self {
            outlines: true,
            elements: vec![
                CardElement::Text(TextElement {
                    style: Style::Bold,
                    ..line(CardPart::HomeBranch, 8, 7_000)
                }),
                CardElement::Text(TextElement {
                    style: Style::Bold,
                    most_lines: 2,
                    ..line(CardPart::FullName, 13, 13_500)
                }),
                CardElement::Text(line(CardPart::Category, 9, 25_500)),
                CardElement::Text(TextElement {
                    align: Across::Right,
                    ..line(CardPart::ExpiresOn, 9, 25_500)
                }),
                CardElement::Barcode(BarcodeElement {
                    position: Position::micrometres(12_840, 36_000),
                    symbology: Symbology::Code39,
                    width: 700,
                    bar_height: 160,
                    number: true,
                }),
            ],
            ..Self::new_default()
        }
    }
}

/// A text element of one part on one line, Serif regular, left aligned up to the card's
/// right edge, at Koha's line spacing of 120 percent.
#[must_use]
pub fn text(part: CardPart, size: u8, position: Position) -> TextElement {
    TextElement {
        position,
        parts: vec![part],
        font: FontFamily::Serif,
        style: Style::Regular,
        size,
        line_spacing: 120,
        width: None,
        align: Across::Left,
        most_lines: 1,
        ellipsis: false,
    }
}

/// The refusals of item 18 that `entry`, element number `element`, meets.
fn element_refusals(element: usize, entry: &CardElement) -> Vec<CardRefusal> {
    let mut refusals = Vec::new();
    let position = entry.position();
    let mut lengths = vec![position.across, position.down];
    let mut numbers = Vec::new();
    match entry {
        CardElement::Text(text) => {
            numbers.extend([
                (CardNumber::Size, u16::from(text.size)),
                (CardNumber::LineSpacing, text.line_spacing),
                (CardNumber::MostLines, u16::from(text.most_lines)),
            ]);
            if let Some(width) = text.width {
                lengths.push(width);
                if width == Length::ZERO {
                    refusals.push(CardRefusal::Length { element });
                }
            }
            refusals.extend(part_refusals(element, &text.parts));
        }
        CardElement::Barcode(barcode) => numbers.extend([
            (CardNumber::BarcodeWidth, barcode.width),
            (CardNumber::BarHeight, barcode.bar_height),
        ]),
        CardElement::Image(image) => {
            lengths.push(image.height);
            if image.height == Length::ZERO {
                refusals.push(CardRefusal::Length { element });
            }
        }
        CardElement::Qr(qr) => refusals.extend(qr_refusals(element, qr)),
    }
    for (number, value) in numbers {
        let (low, high) = number.range();
        if !(low..=high).contains(&value) {
            refusals.push(CardRefusal::OutOfRange { element, number });
        }
    }
    let wrong = |length: &Length| *length < Length::ZERO || *length > MAX_LENGTH;
    if lengths.iter().any(wrong) && !refusals.contains(&CardRefusal::Length { element }) {
        refusals.push(CardRefusal::Length { element });
    }
    refusals
}

/// The refusals of item 51 that a QR code meets besides its position's.
fn qr_refusals(element: usize, qr: &QrElement) -> Vec<CardRefusal> {
    let mut refusals = Vec::new();
    if !(SMALLEST_QR..=LARGEST_QR).contains(&qr.size) {
        refusals.push(CardRefusal::QrSize { element });
    }
    if qr.parts.is_empty() {
        refusals.push(CardRefusal::NoParts { element });
    }
    if qr.parts.len() > MAX_QR_PARTS {
        refusals.push(CardRefusal::TooManyParts { element });
    }
    if !qr.parts.iter().all(QrElement::takes) {
        refusals.push(CardRefusal::QrPart { element });
    }
    let empty =
        |part: &CardPart| matches!(part, CardPart::FixedText(text) if text.trim().is_empty());
    if qr.parts.iter().any(empty) || !qr.fixed_texts_fit() {
        refusals.push(CardRefusal::FixedText { element });
    }
    refusals
}

/// The refusals of item 18 that a text element's `parts` meet.
fn part_refusals(element: usize, parts: &[CardPart]) -> Vec<CardRefusal> {
    let mut refusals = Vec::new();
    if parts.is_empty() {
        refusals.push(CardRefusal::NoParts { element });
    }
    if parts.len() > MAX_PARTS {
        refusals.push(CardRefusal::TooManyParts { element });
    }
    let bad_text = |part: &CardPart| match part {
        CardPart::FixedText(text) => {
            text.trim().is_empty() || text.chars().count() > MAX_FIXED_TEXT
        }
        _ => false,
    };
    if parts.iter().any(bad_text) {
        refusals.push(CardRefusal::FixedText { element });
    }
    refusals
}
