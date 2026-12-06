// SPDX-License-Identifier: GPL-3.0-or-later
//! The sketch of a cover drawn as an inline SVG: the colours the server kept with the
//! cover, one square each on a 6 by 9 grid, which the page blurs into a likeness of the
//! picture until it loads, or for good when it cannot (docs/specs/catalog/covers.md,
//! item 29).

use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Columns and rows of the grid, as the server keeps it.
const COLUMNS: usize = 6;
const ROWS: usize = 9;

/// Hexadecimal digits of one cell.
const CELL: usize = 3;

/// The SVG of the sketch `text`, or `None` when it is not [`COLUMNS`] × [`ROWS`] cells of
/// three lowercase hexadecimal digits, so nothing but those digits reaches the page.
#[must_use]
pub fn sketched_cover(text: &str) -> Option<String> {
    let valid = text.len() == COLUMNS * ROWS * CELL
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
    if !valid {
        return None;
    }
    // Cells of one colour share a path, which keeps the drawing near 1 KB.
    let mut shapes: BTreeMap<&str, String> = BTreeMap::new();
    for (index, colour) in text.as_bytes().chunks(CELL).enumerate() {
        let colour = std::str::from_utf8(colour).ok()?;
        let (column, row) = (index % COLUMNS, index / COLUMNS);
        // Writing to a `String` cannot fail.
        let _written = write!(shapes.entry(colour).or_default(), "M{column} {row}h1v1h-1z");
    }
    let mut svg = format!(
        "<svg class=\"cover-sketch\" viewBox=\"0 0 {COLUMNS} {ROWS}\" \
         preserveAspectRatio=\"none\" aria-hidden=\"true\" focusable=\"false\">"
    );
    for (colour, path) in shapes {
        let _written = write!(svg, "<path fill=\"#{colour}\" d=\"{path}\"/>");
    }
    svg.push_str("</svg>");
    Some(svg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_colour_is_one_path_over_its_cells() {
        let text = format!("{}{}", "f00".repeat(27), "00f".repeat(27));
        let svg = sketched_cover(&text).unwrap();
        assert!(svg.starts_with("<svg class=\"cover-sketch\" viewBox=\"0 0 6 9\""));
        assert_eq!(svg.matches("<path ").count(), 2);
        assert!(svg.contains("<path fill=\"#00f\" d=\"M3 4h1v1h-1z"));
        assert!(svg.contains("M5 8h1v1h-1z\"/>"));
        assert!(svg.len() < 1200, "{}", svg.len());
    }

    #[test]
    fn anything_but_the_grid_draws_nothing() {
        assert_eq!(sketched_cover(""), None);
        assert_eq!(sketched_cover(&"f00".repeat(53)), None);
        assert_eq!(sketched_cover(&format!("{}\"/>", "f00".repeat(53))), None);
        assert_eq!(sketched_cover(&"F00".repeat(54)), None);
    }
}
