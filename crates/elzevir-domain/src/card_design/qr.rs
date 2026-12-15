// SPDX-License-Identifier: GPL-3.0-or-later
//! QR codes on cards (docs/specs/circulation/patron-cards.md, items 50 and 51): the element,
//! its rules and its modules. Koha's card creator has no QR code.

use qrcode::bits::Bits;
use qrcode::{Color, EcLevel, QrCode, Version};
use serde::{Deserialize, Serialize};

use super::{CardPart, MAX_FIXED_TEXT, Position};
use crate::length::Length;

/// The most QR code elements a design has (item 50).
pub const MAX_QR_CODES: usize = 2;
/// The most parts a QR code joins (item 50).
pub const MAX_QR_PARTS: usize = 3;
/// The smallest side of a QR code, quiet zone included (item 50).
pub const SMALLEST_QR: Length = Length::from_micrometres(10_000);
/// The largest side of a QR code, quiet zone included (item 50).
pub const LARGEST_QR: Length = Length::from_micrometres(100_000);
/// The quiet zone on each side, in modules (item 50).
pub const QR_QUIET_ZONE: u32 = 4;
/// The smallest module a phone camera reads at arm's length (item 51).
pub const NARROWEST_MODULE: Length = Length::from_micrometres(250);
/// The highest QR version tried: version 40 holds 2,331 bytes at level M, more than the
/// longest text a QR element makes.
const HIGHEST_VERSION: i16 = 40;
/// The ECI designator of UTF-8, which tells a reader how to read bytes beyond ASCII.
const UTF8_ECI: u32 = 26;

/// A QR code of the card number, fixed texts or both (item 50).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QrElement {
    /// Where the top-left corner of the square stands, quiet zone included.
    pub position: Position,
    /// The parts, joined with nothing between them: the card number and fixed texts.
    pub parts: Vec<CardPart>,
    /// The square's side, quiet zone included.
    pub size: Length,
}

impl QrElement {
    /// Whether `part` may be in a QR code: the card number or a fixed text (item 50).
    #[must_use]
    pub const fn takes(part: &CardPart) -> bool {
        matches!(part, CardPart::CardNumber | CardPart::FixedText(_))
    }

    /// How many characters its fixed texts take together, at most [`MAX_FIXED_TEXT`].
    #[must_use]
    pub fn fixed_characters(&self) -> usize {
        self.parts
            .iter()
            .map(|part| match part {
                CardPart::FixedText(text) => text.chars().count(),
                _ => 0,
            })
            .sum()
    }

    /// Whether its fixed texts are within the limit of item 50.
    #[must_use]
    pub fn fixed_texts_fit(&self) -> bool {
        self.fixed_characters() <= MAX_FIXED_TEXT
    }
}

/// Why a card's QR code prints nothing (item 51).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum QrRefusal {
    /// Its text is empty, as for a card without a card number.
    Empty,
    /// Its text is longer than the largest QR code holds.
    TooLong,
}

/// The modules of a QR code, quiet zone left out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QrSymbol {
    /// Modules on each side.
    pub side: u32,
    /// Whether each module is dark, row by row from the top-left corner.
    pub dark: Vec<bool>,
}

impl QrSymbol {
    /// The dark modules as runs along each row: the row, the first column and how many
    /// modules, so a printer draws one rectangle a run.
    #[must_use]
    pub fn runs(&self) -> Vec<(u32, u32, u32)> {
        let mut runs = Vec::new();
        let side = usize::try_from(self.side).unwrap_or(0);
        if side == 0 {
            return runs;
        }
        for (row, modules) in (0..).zip(self.dark.chunks(side)) {
            let mut column = 0;
            for dark in modules.chunk_by(|left, right| left == right) {
                let length = u32::try_from(dark.len()).unwrap_or(0);
                if dark.first() == Some(&true) {
                    runs.push((row, column, length));
                }
                column += length;
            }
        }
        runs
    }
}

/// `text` as a QR code (item 50): its UTF-8 bytes in byte mode, error correction level M,
/// in the smallest version that holds them. A text beyond ASCII starts with the UTF-8 ECI
/// designator, without which readers guess another character set.
///
/// # Errors
///
/// A [`QrRefusal`] when `text` is empty or no version holds it.
pub fn qr_symbol(text: &str) -> Result<QrSymbol, QrRefusal> {
    if text.is_empty() {
        return Err(QrRefusal::Empty);
    }
    for version in 1..=HIGHEST_VERSION {
        let mut bits = Bits::new(Version::Normal(version));
        let eci = text.is_ascii() || bits.push_eci_designator(UTF8_ECI).is_ok();
        let fits = eci
            && bits.push_byte_data(text.as_bytes()).is_ok()
            && bits.push_terminator(EcLevel::M).is_ok();
        if !fits {
            continue;
        }
        let Ok(code) = QrCode::with_bits(bits, EcLevel::M) else {
            continue;
        };
        return Ok(QrSymbol {
            side: u32::try_from(code.width()).map_err(|_| QrRefusal::TooLong)?,
            dark: code
                .to_colors()
                .into_iter()
                .map(|color| color == Color::Dark)
                .collect(),
        });
    }
    Err(QrRefusal::TooLong)
}
