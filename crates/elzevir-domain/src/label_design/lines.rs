// SPDX-License-Identifier: GPL-3.0-or-later
//! The lines an element takes on one label (docs/specs/catalog/labels.md, item 33): parts
//! joined, the call number split for the spine, other text wrapped between words at the
//! text area's width with the font's advance widths.

use std::collections::VecDeque;

use super::{Element, FontFamily, Part, Style};
use crate::labels::split_dewey_call_number;
use crate::length::Length;

/// A font family in one style: what a line is measured and drawn in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Face {
    /// The family.
    pub family: FontFamily,
    /// The style.
    pub style: Style,
}

/// Measures text the way the PDF will set it (item 47): the domain receives it, and
/// `elzevir-print` implements it from the bundled fonts' advance widths.
pub trait Measure {
    /// The width of `text` in `face` at `size` points.
    fn width(&self, face: Face, size: u8, text: &str) -> Length;

    /// How far the font of `face` rises above the baseline at `size` points.
    fn ascent(&self, face: Face, size: u8) -> Length;

    /// How far it falls below the baseline at `size` points.
    fn descent(&self, face: Face, size: u8) -> Length;
}

/// What ends a line cut short when the element asks for it.
const ELLIPSIS: char = '…';

/// The lines `element` takes on a label whose text area is `width` wide, its parts read by
/// `value`; no line when every part is empty.
pub fn element_lines(
    element: &Element,
    value: impl Fn(&Part) -> Option<String>,
    face: Face,
    size: u8,
    width: Length,
    measure: &(impl Measure + ?Sized),
) -> Vec<String> {
    let text = element_text(element, value);
    if text.is_empty() {
        return Vec::new();
    }
    if element.split && element.is_call_number() {
        return split_dewey_call_number(&text);
    }
    let wrapping = Wrapping {
        most_lines: element.most_lines,
        ellipsis: element.ellipsis,
        face,
        size,
        width,
    };
    wrap(&text, &wrapping, measure).lines
}

/// How a text is wrapped: in which face and size, how wide, and how many lines at most.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wrapping {
    /// The most lines, from 1.
    pub most_lines: u8,
    /// Whether a cut last line ends with "…".
    pub ellipsis: bool,
    /// The face it is set in.
    pub face: Face,
    /// The size in points.
    pub size: u8,
    /// The width of a line.
    pub width: Length,
}

/// A text set in lines, and whether some of it did not fit in them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Wrapped {
    /// The lines, top to bottom.
    pub lines: Vec<String>,
    /// Whether words were left over after the last line.
    pub cut: bool,
}

/// `text` wrapped between words at `wrapping.width`, measured with the font's advance
/// widths; a word longer than a line is broken where it reaches the edge, and text past
/// the last line is dropped (docs/specs/catalog/labels.md, item 33.3, and
/// docs/specs/circulation/patron-cards.md, item 13.3).
pub fn wrap(text: &str, wrapping: &Wrapping, measure: &(impl Measure + ?Sized)) -> Wrapped {
    let fits = |line: &str| measure.width(wrapping.face, wrapping.size, line) <= wrapping.width;
    let mut lines = Vec::new();
    let mut rest: VecDeque<String> = text.split_whitespace().map(str::to_owned).collect();
    while !rest.is_empty() && lines.len() < usize::from(wrapping.most_lines) {
        lines.push(take_line(&mut rest, &fits));
    }
    let cut = !rest.is_empty();
    if let Some(last) = lines.last_mut().filter(|_| cut && wrapping.ellipsis) {
        *last = with_ellipsis(last, &fits);
    }
    Wrapped { lines, cut }
}

/// The parts of `element` with a value, joined with a space on one line; a trailing slash
/// is removed from every value but the call number (item 33). The CSV writes this text
/// (item 64).
pub fn element_text(element: &Element, value: impl Fn(&Part) -> Option<String>) -> String {
    let mut values = Vec::with_capacity(element.parts.len());
    for part in &element.parts {
        let Some(text) = value(part) else { continue };
        let text = text.replace(['\r', '\n'], " ");
        let mut text = text.trim();
        if *part != Part::CallNumber {
            text = text.trim_end_matches(|c: char| c == '/' || c.is_whitespace());
        }
        if !text.is_empty() {
            values.push(text.to_owned());
        }
    }
    values.join(" ")
}

/// The next line, taken from the front of `rest`: whole words while they fit; a word too
/// long for any line is broken where it reaches the edge, and its rest stays in front.
fn take_line(rest: &mut VecDeque<String>, fits: &impl Fn(&str) -> bool) -> String {
    let mut line = String::new();
    while let Some(word) = rest.front() {
        let candidate = if line.is_empty() {
            word.clone()
        } else {
            format!("{line} {word}")
        };
        if fits(&candidate) {
            line = candidate;
            rest.pop_front();
        } else if line.is_empty() {
            let prefix = longest_fitting_prefix(word, fits);
            let tail: String = word.chars().skip(prefix.chars().count()).collect();
            if tail.is_empty() {
                rest.pop_front();
            } else if let Some(front) = rest.front_mut() {
                *front = tail;
            }
            return prefix;
        } else {
            break;
        }
    }
    line
}

/// The longest start of `word` that fits, at least one character so wrapping always ends.
fn longest_fitting_prefix(word: &str, fits: &impl Fn(&str) -> bool) -> String {
    let mut prefix = String::new();
    for character in word.chars() {
        prefix.push(character);
        if !fits(&prefix) && prefix.chars().count() > 1 {
            prefix.pop();
            break;
        }
    }
    prefix
}

/// `line` shortened from its end until it fits with "…" after it.
fn with_ellipsis(line: &str, fits: &impl Fn(&str) -> bool) -> String {
    let mut kept: String = line.to_owned();
    loop {
        let candidate = format!("{}{ELLIPSIS}", kept.trim_end());
        if fits(&candidate) || kept.is_empty() {
            return candidate;
        }
        kept.pop();
    }
}
