// SPDX-License-Identifier: GPL-3.0-or-later
//! The properties a library's style sets and the values each takes. A value is read into
//! what it means and written again from it, so no text of the style reaches the page
//! (docs/specs/interface/library-style.md, items 7 to 10).

#![expect(
    clippy::float_arithmetic,
    reason = "colors and lengths of a style are fractions by their standard, and never money"
)]

use cssparser::{BasicParseError, ParseError, Parser, Token};

use super::Why;
use super::parts::Takes;
use crate::content_images::ImageId;

/// How reading a value ends.
pub(super) type Read<T> = Result<T, ParseError<Why>>;

/// A color with nothing seen through it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub(super) fn css(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }

    /// Its contrast with `other` (WCAG 2.2, "contrast ratio").
    #[must_use]
    pub fn contrast(self, other: Self) -> f64 {
        let (one, two) = (self.luminance(), other.luminance());
        (one.max(two) + 0.05) / (one.min(two) + 0.05)
    }

    fn luminance(self) -> f64 {
        let channel = |value: u8| {
            let share = f64::from(value) / 255.0;
            if share <= 0.040_45 {
                share / 12.92
            } else {
                ((share + 0.055) / 1.055).powf(2.4)
            }
        };
        0.0722f64.mul_add(
            channel(self.2),
            0.2126f64.mul_add(channel(self.0), 0.7152 * channel(self.1)),
        )
    }
}

/// One property set, as the page gets it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Set {
    pub(super) property: &'static str,
    pub(super) value: String,
    /// What it means to the reading of the page.
    pub(super) means: Means,
}

/// What a property set changes in how a text is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Means {
    TextColor(Rgb),
    GroundColor(Rgb),
    GroundImage(ImageId),
    Nothing,
}

/// A property by its name in the style, and what kind it is.
pub(super) fn kind_of(name: &str) -> Option<Takes> {
    Some(match name {
        "color" | "font-family" | "font-size" | "font-style" | "font-weight" | "letter-spacing"
        | "line-height" | "text-align" | "text-decoration" | "text-transform" => Takes::Text,
        "background"
        | "background-color"
        | "background-image"
        | "background-position"
        | "background-repeat"
        | "background-size" => Takes::Ground,
        "border" | "border-top" | "border-right" | "border-bottom" | "border-left"
        | "border-radius" | "box-shadow" => Takes::Edge,
        "margin" | "margin-top" | "margin-bottom" | "padding" | "padding-top" | "padding-right"
        | "padding-bottom" | "padding-left" => Takes::Space,
        _ => return None,
    })
}

/// The value of the property `name`, one of [`kind_of`].
pub(super) fn read(name: &str, input: &mut Parser<'_>) -> Read<Set> {
    let plain = |property, value| {
        Ok(Set {
            property,
            value,
            means: Means::Nothing,
        })
    };
    match name {
        "color" => {
            let color = solid(input)?;
            Ok(Set {
                property: "color",
                value: color.css(),
                means: Means::TextColor(color),
            })
        }
        "background" | "background-color" => {
            let color = solid(input)?;
            Ok(Set {
                property: "background-color",
                value: color.css(),
                means: Means::GroundColor(color),
            })
        }
        "background-image" => image(input),
        "background-position" => plain(
            "background-position",
            words(input, &["top", "center", "bottom", "left", "right"], 2)?,
        ),
        "background-repeat" => plain(
            "background-repeat",
            words(input, &["repeat", "repeat-x", "repeat-y", "no-repeat"], 1)?,
        ),
        "background-size" => plain(
            "background-size",
            words(input, &["auto", "cover", "contain"], 1)?,
        ),
        "font-family" => plain("font-family", families(input)?),
        "font-size" => plain("font-size", length(input, FONT_SIZE)?),
        "font-style" => plain("font-style", words(input, &["normal", "italic"], 1)?),
        "font-weight" => plain("font-weight", weight(input)?),
        "letter-spacing" => plain("letter-spacing", length(input, LETTERS)?),
        "line-height" => plain("line-height", number(input, 1.2, 2.5)?),
        "text-align" => plain(
            "text-align",
            words(
                input,
                &["start", "end", "left", "right", "center", "justify"],
                1,
            )?,
        ),
        "text-decoration" => plain(
            "text-decoration",
            words(input, &["none", "underline", "dotted", "dashed", "wavy"], 2)?,
        ),
        "text-transform" => plain(
            "text-transform",
            words(input, &["none", "uppercase", "lowercase", "capitalize"], 1)?,
        ),
        "box-shadow" => plain("box-shadow", shadow(input)?),
        "border-radius" => plain("border-radius", sides(input, CORNER)?),
        "margin" => plain("margin", sides(input, SPACE)?),
        "padding" => plain("padding", sides(input, SPACE)?),
        _ => side(name, input),
    }
}

/// The properties of one side, which are written as they are read.
fn side(name: &str, input: &mut Parser<'_>) -> Read<Set> {
    const EDGES: [&str; 5] = [
        "border",
        "border-top",
        "border-right",
        "border-bottom",
        "border-left",
    ];
    const SPACES: [&str; 6] = [
        "margin-top",
        "margin-bottom",
        "padding-top",
        "padding-right",
        "padding-bottom",
        "padding-left",
    ];
    let find = |names: &[&'static str]| names.iter().copied().find(|one| *one == name);
    let (property, value) = if let Some(property) = find(&EDGES) {
        (property, edge(input)?)
    } else if let Some(property) = find(&SPACES) {
        (property, length(input, SPACE)?)
    } else {
        return Err(refused(Why::Property));
    };
    Ok(Set {
        property,
        value,
        means: Means::Nothing,
    })
}

/// The least and the most of a length, in `rem`; and in `em`, when it takes one.
#[derive(Clone, Copy)]
struct Range {
    rem: (f32, f32),
    em: Option<(f32, f32)>,
}

/// From 12 to 64 pixels: under it a text cannot be read, and hiding is not styling.
const FONT_SIZE: Range = Range {
    rem: (0.75, 4.0),
    em: None,
};
const LETTERS: Range = Range {
    rem: (0.0, 0.2),
    em: Some((0.0, 0.2)),
};
const SPACE: Range = Range {
    rem: (0.0, 4.0),
    em: Some((0.0, 4.0)),
};
const CORNER: Range = Range {
    rem: (0.0, 3.0),
    em: None,
};
const LINE: Range = Range {
    rem: (0.0, 0.5),
    em: None,
};
const SHIFT: Range = Range {
    rem: (-1.0, 1.0),
    em: None,
};
const BLUR: Range = Range {
    rem: (0.0, 2.0),
    em: None,
};

pub(super) fn refused(why: Why) -> ParseError<Why> {
    ParseError::custom(why)
}

fn broken(_: BasicParseError) -> ParseError<Why> {
    refused(Why::Value)
}

/// A length of `range`, with its unit.
fn length(input: &mut Parser<'_>, range: Range) -> Read<String> {
    let within = |value: f32, (least, most): (f32, f32)| value >= least && value <= most;
    let written = match input.next().map_err(broken)? {
        Token::Number { value, .. } if *value == 0.0 && within(0.0, range.rem) => {
            Some("0".to_owned())
        }
        Token::Dimension { value, unit, .. } => {
            let value = *value;
            if unit.eq_ignore_ascii_case("rem") && within(value, range.rem) {
                Some(format!("{value}rem"))
            } else if unit.eq_ignore_ascii_case("px") && within(value / 16.0, range.rem) {
                Some(format!("{value}px"))
            } else if unit.eq_ignore_ascii_case("em")
                && range.em.is_some_and(|limits| within(value, limits))
            {
                Some(format!("{value}em"))
            } else {
                None
            }
        }
        _ => None,
    };
    written.ok_or_else(|| refused(Why::Value))
}

/// One to four lengths.
fn sides(input: &mut Parser<'_>, range: Range) -> Read<String> {
    let mut written = length(input, range)?;
    for _ in 1..4 {
        if input.is_exhausted() {
            break;
        }
        written.push(' ');
        written.push_str(&length(input, range)?);
    }
    Ok(written)
}

/// One to `most` different words of `known`, separated by spaces.
fn words(input: &mut Parser<'_>, known: &[&'static str], most: usize) -> Read<String> {
    let mut written: Vec<&str> = Vec::new();
    while written.len() < most && !input.is_exhausted() {
        let word = input.expect_ident().map_err(broken)?;
        let word = known.iter().find(|one| word.eq_ignore_ascii_case(one));
        match word {
            Some(word) if !written.contains(word) => written.push(word),
            _ => return Err(refused(Why::Value)),
        }
    }
    if written.is_empty() {
        return Err(refused(Why::Value));
    }
    Ok(written.join(" "))
}

fn number(input: &mut Parser<'_>, least: f32, most: f32) -> Read<String> {
    let value = input.expect_number().map_err(broken)?;
    if value < least || value > most {
        return Err(refused(Why::Value));
    }
    Ok(value.to_string())
}

fn weight(input: &mut Parser<'_>) -> Read<String> {
    if let Ok(word) = input.try_parse(|input| words(input, &["normal", "bold"], 1)) {
        return Ok(word);
    }
    let value = input.expect_integer().map_err(broken)?;
    if !(300..=900).contains(&value) || value % 100 != 0 {
        return Err(refused(Why::Value));
    }
    Ok(value.to_string())
}

/// The families of a font, by name: what the reader's computer has, since no font comes from
/// outside. The last one is always one every browser has.
fn families(input: &mut Parser<'_>) -> Read<String> {
    const EVERYWHERE: [&str; 5] = ["serif", "sans-serif", "monospace", "cursive", "system-ui"];
    let mut written = Vec::new();
    loop {
        let quoted = input.try_parse(Parser::expect_string_cloned);
        let name = if let Ok(name) = quoted {
            name.to_string()
        } else {
            let mut name = input.expect_ident_cloned().map_err(broken)?.to_string();
            while let Ok(word) = input.try_parse(Parser::expect_ident_cloned) {
                name.push(' ');
                name.push_str(&word);
            }
            name
        };
        let safe = |c: char| c.is_ascii_alphanumeric() || c == ' ' || c == '-';
        if name.is_empty() || name.len() > 60 || !name.chars().all(safe) || written.len() == 8 {
            return Err(refused(Why::Value));
        }
        let everywhere = EVERYWHERE.contains(&name.as_str());
        written.push(if everywhere {
            name
        } else {
            format!("\"{name}\"")
        });
        if input.try_parse(Parser::expect_comma).is_err() {
            if !everywhere {
                written.push("sans-serif".to_owned());
            }
            break;
        }
    }
    Ok(written.join(", "))
}

/// The line of a border: its width, its style, and its color; or `none`.
fn edge(input: &mut Parser<'_>) -> Read<String> {
    if input
        .try_parse(|input| input.expect_ident_matching("none"))
        .is_ok()
    {
        return Ok("none".to_owned());
    }
    let width = length(input, LINE)?;
    let style = words(input, &["solid", "dashed", "dotted", "double"], 1)?;
    let color = solid(input)?;
    Ok(format!("{width} {style} {}", color.css()))
}

/// A shadow close to what casts it, so that it covers no other part; or `none`.
fn shadow(input: &mut Parser<'_>) -> Read<String> {
    if input
        .try_parse(|input| input.expect_ident_matching("none"))
        .is_ok()
    {
        return Ok("none".to_owned());
    }
    let (right, down) = (length(input, SHIFT)?, length(input, SHIFT)?);
    let blur = input
        .try_parse(|input| length(input, BLUR))
        .unwrap_or_else(|_| "0".to_owned());
    let (color, share) = color(input)?;
    Ok(format!(
        "{right} {down} {blur} rgba({}, {}, {}, {share})",
        color.0, color.1, color.2
    ))
}

/// An image the server keeps, or `none`.
fn image(input: &mut Parser<'_>) -> Read<Set> {
    let set = |value, means| {
        Ok(Set {
            property: "background-image",
            value,
            means,
        })
    };
    if input
        .try_parse(|input| input.expect_ident_matching("none"))
        .is_ok()
    {
        return set("none".to_owned(), Means::Nothing);
    }
    let address = input.expect_url().map_err(broken)?;
    let kept = ImageId::from_url(&address).ok_or_else(|| refused(Why::Address))?;
    set(format!("url(\"{}\")", kept.url()), Means::GroundImage(kept))
}

/// A color that nothing shows through.
fn solid(input: &mut Parser<'_>) -> Read<Rgb> {
    match color(input)? {
        (color, share) if share >= 1.0 => Ok(color),
        _ => Err(refused(Why::SeeThrough)),
    }
}

/// A contrast with one decimal, cut and not rounded: 4.46 is under the least, and must not
/// read as 4.5.
#[must_use]
pub fn said_contrast(contrast: f64) -> String {
    format!("{:.1}", (contrast * 10.0).floor() / 10.0)
}

/// A color and how much of it is there, from 0 to 1.
fn color(input: &mut Parser<'_>) -> Read<(Rgb, f32)> {
    let written = match input.next().map_err(broken)?.clone() {
        Token::Hash(hex) | Token::IDHash(hex) => {
            cssparser::color::parse_hash_color(hex.as_bytes()).ok()
        }
        Token::Ident(name) if name.eq_ignore_ascii_case("transparent") => Some((0, 0, 0, 0.0)),
        Token::Ident(name) => cssparser::color::parse_named_color(&name)
            .ok()
            .map(|(red, green, blue)| (red, green, blue, 1.0)),
        Token::Function(name) => {
            let hue = name.eq_ignore_ascii_case("hsl") || name.eq_ignore_ascii_case("hsla");
            if !hue && !name.eq_ignore_ascii_case("rgb") && !name.eq_ignore_ascii_case("rgba") {
                return Err(refused(Why::Value));
            }
            Some(input.parse_nested_block(|input| channels(input, hue))?)
        }
        _ => None,
    };
    let (red, green, blue, share) = written.ok_or_else(|| refused(Why::Value))?;
    Ok((Rgb(red, green, blue), share))
}

/// The inside of `rgb()` or `hsl()`, with commas or with spaces and a slash.
fn channels(input: &mut Parser<'_>, hue: bool) -> Read<(u8, u8, u8, f32)> {
    let mut channels = [0.0_f32; 3];
    for (index, channel) in channels.iter_mut().enumerate() {
        if index > 0 {
            drop(input.try_parse(Parser::expect_comma));
        }
        *channel = match input.next().map_err(broken)? {
            Token::Percentage { unit_value, .. } if !hue => unit_value * 255.0,
            Token::Percentage { unit_value, .. } if index > 0 => *unit_value,
            Token::Number { value, .. } if !hue || index == 0 => *value,
            Token::Dimension { value, unit, .. }
                if hue && index == 0 && unit.eq_ignore_ascii_case("deg") =>
            {
                *value
            }
            _ => return Err(refused(Why::Value)),
        };
    }
    let more = input
        .try_parse(Parser::expect_comma)
        .or_else(|_| input.try_parse(|input| input.expect_delim('/')));
    let share = if more.is_ok() {
        match input.next().map_err(broken)? {
            Token::Percentage { unit_value, .. } => unit_value.clamp(0.0, 1.0),
            Token::Number { value, .. } => value.clamp(0.0, 1.0),
            _ => return Err(refused(Why::Value)),
        }
    } else {
        1.0
    };
    let [one, two, three] = channels;
    let (red, green, blue) = if hue {
        from_hue(one, two.clamp(0.0, 1.0), three.clamp(0.0, 1.0))
    } else {
        let whole = cssparser::color::clamp_floor_256_f32;
        (whole(one), whole(two), whole(three))
    };
    Ok((red, green, blue, share))
}

/// A color by hue in degrees, saturation, and lightness (CSS Color 4, "HSL to sRGB").
fn from_hue(hue: f32, saturation: f32, lightness: f32) -> (u8, u8, u8) {
    let reach = saturation * lightness.min(1.0 - lightness);
    let channel = |shift: f32| {
        let step = (shift + hue / 30.0).rem_euclid(12.0);
        cssparser::color::clamp_unit_f32(
            reach.mul_add(-(step - 3.0).min(9.0 - step).clamp(-1.0, 1.0), lightness),
        )
    };
    (channel(0.0), channel(8.0), channel(4.0))
}
