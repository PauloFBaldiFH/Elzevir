// SPDX-License-Identifier: GPL-3.0-or-later
//! The fonts every document may use: Typst's own and Liberation 2.1.5 (SIL Open Font
//! License, `fonts/OFL.txt`), bundled so a label prints the same on every server
//! (docs/specs/catalog/labels.md, item 32.4), and the measure that plans label lines with
//! their advance widths (item 47).

use elzevir_domain::label_design::{Face, FontFamily, Measure, Style};
use elzevir_domain::length::Length;
use typst::foundations::Bytes;
use typst::text::{Font, FontBook, FontStretch, FontStyle, FontVariant, FontWeight};
use typst::utils::LazyHash;

/// Liberation Serif, Sans and Mono in their four styles.
const LIBERATION: [&[u8]; 12] = [
    include_bytes!("../fonts/LiberationSerif-Regular.ttf"),
    include_bytes!("../fonts/LiberationSerif-Bold.ttf"),
    include_bytes!("../fonts/LiberationSerif-Italic.ttf"),
    include_bytes!("../fonts/LiberationSerif-BoldItalic.ttf"),
    include_bytes!("../fonts/LiberationSans-Regular.ttf"),
    include_bytes!("../fonts/LiberationSans-Bold.ttf"),
    include_bytes!("../fonts/LiberationSans-Italic.ttf"),
    include_bytes!("../fonts/LiberationSans-BoldItalic.ttf"),
    include_bytes!("../fonts/LiberationMono-Regular.ttf"),
    include_bytes!("../fonts/LiberationMono-Bold.ttf"),
    include_bytes!("../fonts/LiberationMono-Italic.ttf"),
    include_bytes!("../fonts/LiberationMono-BoldItalic.ttf"),
];

/// Micrometres in one inch, of which a point is 1/72.
const INCH: i64 = 25_400;

/// The fonts built into Typst and Liberation, read once.
pub(crate) struct Fonts {
    pub(crate) book: LazyHash<FontBook>,
    pub(crate) fonts: Vec<Font>,
}

impl Fonts {
    /// Typst's fonts, then Liberation's.
    pub(crate) fn embedded() -> Self {
        let fonts: Vec<Font> = typst_assets::fonts()
            .chain(LIBERATION)
            .flat_map(|data| Font::iter(Bytes::new(data)))
            .collect();
        Self {
            book: LazyHash::new(FontBook::from_fonts(&fonts)),
            fonts,
        }
    }

    /// The tables of the font of `face`.
    fn tables(&self, face: Face) -> Option<ttf_parser::Face<'_>> {
        let font = self.font(face)?;
        ttf_parser::Face::parse(font.data().as_slice(), font.index()).ok()
    }

    /// The font of `face`.
    pub(crate) fn font(&self, face: Face) -> Option<&Font> {
        let variant = FontVariant {
            style: match face.style {
                Style::Regular | Style::Bold => FontStyle::Normal,
                Style::Italic | Style::BoldItalic => FontStyle::Italic,
            },
            weight: match face.style {
                Style::Regular | Style::Italic => FontWeight::REGULAR,
                Style::Bold | Style::BoldItalic => FontWeight::BOLD,
            },
            stretch: FontStretch::NORMAL,
        };
        let index = self
            .book
            .select(&family_name(face.family).to_lowercase(), variant)?;
        self.fonts.get(index)
    }
}

/// The name Typst knows `family` by.
pub(crate) const fn family_name(family: FontFamily) -> &'static str {
    match family {
        FontFamily::Serif => "Liberation Serif",
        FontFamily::Sans => "Liberation Sans",
        FontFamily::Mono => "Liberation Mono",
        FontFamily::DejaVuSansMono => "DejaVu Sans Mono",
    }
}

/// `units` font units at `size` points, in micrometres, rounded half away from zero.
fn scaled(units: i64, size: u8, units_per_em: u16) -> Length {
    let numerator = units * i64::from(size) * INCH;
    let denominator = 72 * i64::from(units_per_em.max(1));
    let half = denominator / 2;
    let value = if numerator >= 0 {
        (numerator + half) / denominator
    } else {
        (numerator - half) / denominator
    };
    Length::from_micrometres(value)
}

impl Measure for Fonts {
    /// The sum of the characters' advance widths, without kerning; a character the font
    /// lacks counts as its missing-glyph box, as the PDF draws it.
    fn width(&self, face: Face, size: u8, text: &str) -> Length {
        let Some(ttf) = self.tables(face) else {
            return Length::ZERO;
        };
        let units: i64 = text
            .chars()
            .map(|character| {
                let glyph = ttf.glyph_index(character).unwrap_or_default();
                i64::from(ttf.glyph_hor_advance(glyph).unwrap_or(0))
            })
            .sum();
        scaled(units, size, ttf.units_per_em())
    }

    fn ascent(&self, face: Face, size: u8) -> Length {
        self.tables(face).map_or(Length::ZERO, |ttf| {
            scaled(i64::from(ttf.ascender()), size, ttf.units_per_em())
        })
    }

    fn descent(&self, face: Face, size: u8) -> Length {
        self.tables(face).map_or(Length::ZERO, |ttf| {
            scaled(-i64::from(ttf.descender()), size, ttf.units_per_em())
        })
    }
}
