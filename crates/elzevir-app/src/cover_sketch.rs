// SPDX-License-Identifier: GPL-3.0-or-later
//! The sketch of a cover: its colours on a small grid, kept with the cover so a page can
//! draw a blurred likeness at once, before the picture loads or when it cannot
//! (docs/specs/catalog/covers.md, item 29).

use image::DynamicImage;
use image::imageops::FilterType;
use serde::{Deserialize, Serialize};

/// Columns of the grid.
pub const SKETCH_COLUMNS: u32 = 6;

/// Rows of the grid.
pub const SKETCH_ROWS: u32 = 9;

/// Hexadecimal digits of one cell: red, green and blue, four bits each.
const CELL_DIGITS: usize = 3;

/// Length of a sketch's text.
pub const SKETCH_LENGTH: usize = (SKETCH_COLUMNS * SKETCH_ROWS) as usize * CELL_DIGITS;

/// The colours of a cover on a [`SKETCH_COLUMNS`] by [`SKETCH_ROWS`] grid, row by row,
/// each cell three lowercase hexadecimal digits (`#rgb`). The text is checked when it is
/// made, so a page can write it into an SVG as it is.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct CoverSketch(String);

impl CoverSketch {
    /// The sketch of `picture`: each cell is the average of the pixels it covers, with
    /// transparent pixels taken over white, as a page shows them.
    #[must_use]
    pub fn of(picture: &DynamicImage) -> Self {
        let grid = picture
            .resize_exact(SKETCH_COLUMNS, SKETCH_ROWS, FilterType::Triangle)
            .to_rgba8();
        let mut text = String::with_capacity(SKETCH_LENGTH);
        for pixel in grid.pixels() {
            let [red, green, blue, alpha] = pixel.0;
            for channel in [red, green, blue] {
                text.push(hex_digit(nibble(over_white(channel, alpha))));
            }
        }
        Self(text)
    }

    /// The sketch a database or a form kept, checked again: `None` unless it is
    /// [`SKETCH_LENGTH`] lowercase hexadecimal digits.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let valid = text.len() == SKETCH_LENGTH
            && text
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
        valid.then(|| Self(text.to_owned()))
    }

    /// The text as kept.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for CoverSketch {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text).ok_or("not a cover sketch")
    }
}

impl From<CoverSketch> for String {
    fn from(sketch: CoverSketch) -> Self {
        sketch.0
    }
}

/// `channel` laid over white with `alpha`.
fn over_white(channel: u8, alpha: u8) -> u8 {
    let shown = (u16::from(channel) * u16::from(alpha) + 255 * (255 - u16::from(alpha))) / 255;
    // At most (255 * a + 255 * (255 - a)) / 255 = 255.
    u8::try_from(shown).unwrap_or(u8::MAX)
}

/// The four bits nearest to `channel`'s eight.
fn nibble(channel: u8) -> u8 {
    let rounded = (u16::from(channel) * 15 + 127) / 255;
    // At most (255 * 15 + 127) / 255 = 15.
    u8::try_from(rounded).unwrap_or(15)
}

/// The lowercase hexadecimal digit of `value`, which is at most 15.
fn hex_digit(value: u8) -> char {
    char::from_digit(u32::from(value), 16).unwrap_or('f')
}

#[cfg(test)]
mod tests {
    use image::{Rgba, RgbaImage};

    use super::*;

    fn halves(top: [u8; 4], bottom: [u8; 4]) -> DynamicImage {
        DynamicImage::ImageRgba8(RgbaImage::from_fn(60, 90, |_, y| {
            Rgba(if y < 45 { top } else { bottom })
        }))
    }

    #[test]
    fn a_sketch_keeps_where_the_colours_are() {
        let sketch = CoverSketch::of(&halves([255, 0, 0, 255], [0, 0, 255, 255]));
        let cells: Vec<&str> = sketch
            .as_str()
            .as_bytes()
            .chunks(CELL_DIGITS)
            .map(|cell| std::str::from_utf8(cell).unwrap())
            .collect();
        assert_eq!(cells.len(), 54);
        assert!(cells[..24].iter().all(|cell| *cell == "f00"), "{cells:?}");
        assert!(cells[30..].iter().all(|cell| *cell == "00f"), "{cells:?}");
    }

    #[test]
    fn transparent_pixels_are_taken_over_white() {
        let sketch = CoverSketch::of(&halves([0, 0, 0, 0], [0, 0, 0, 0]));
        assert_eq!(sketch.as_str(), "f".repeat(SKETCH_LENGTH));
    }

    #[test]
    fn only_a_grid_of_lowercase_digits_parses() {
        let good = "0a9".repeat(54);
        assert_eq!(CoverSketch::parse(&good).unwrap().as_str(), good);
        assert!(CoverSketch::parse(&"0A9".repeat(54)).is_none());
        assert!(CoverSketch::parse(&"0a9".repeat(53)).is_none());
        assert!(CoverSketch::parse(&format!("{}\"/>", "0a9".repeat(53))).is_none());
        assert!(serde_json::from_str::<CoverSketch>("\"zz\"").is_err());
    }
}
