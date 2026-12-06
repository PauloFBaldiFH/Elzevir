// SPDX-License-Identifier: GPL-3.0-or-later
//! The drawn cover: a pattern made from an Instance's title, shown
//! at once where a cover goes, under a picture that may still be loading
//! (docs/specs/catalog/covers.md, item 29).
//!
//! The drawing is made only of numbers derived from a hash, never of the text itself, so
//! it is safe to write into the page as it is.

use std::fmt::Write as _;

/// Background and pattern colors, each dark enough for white lettering in both themes.
const PALETTE: [(&str, &str); 8] = [
    ("#7f1d1d", "#ef4444"),
    ("#1e3a8a", "#3b82f6"),
    ("#14532d", "#22c55e"),
    ("#581c87", "#a855f7"),
    ("#7c2d12", "#f97316"),
    ("#134e4a", "#14b8a6"),
    ("#831843", "#ec4899"),
    ("#1f2937", "#94a3b8"),
];

/// The drawing's own size; the page scales it to the box.
const WIDTH: u32 = 60;
const HEIGHT: u32 = 90;

/// The 64-bit FNV-1a hash of `parts`, each folded to lowercase and ended by a separator,
/// so "ab" + "c" and "a" + "bc" differ. Stable across versions and machines.
fn hash(parts: &[&str]) -> u64 {
    let mut state: u64 = 0xcbf2_9ce4_8422_2325;
    for part in parts {
        for byte in part
            .trim()
            .chars()
            .flat_map(char::to_lowercase)
            .collect::<String>()
            .bytes()
            .chain([0x1f])
        {
            state ^= u64::from(byte);
            state = state.wrapping_mul(0x0100_0000_01b3);
        }
    }
    state
}

/// Numbers drawn one after another from the hash (xorshift64), never zero.
struct Numbers(u64);

impl Numbers {
    fn next(&mut self) -> u64 {
        let mut value = self.0;
        value ^= value << 13;
        value ^= value >> 7;
        value ^= value << 17;
        self.0 = value;
        value
    }

    /// A number from `0` to `below - 1`.
    fn below(&mut self, below: u32) -> u32 {
        u32::try_from(self.next() % u64::from(below.max(1))).unwrap_or(0)
    }
}

/// The drawn cover of a book titled `title`, as an inline SVG element: the same title
/// always gives the same drawing, on every page that shows it (spec, item 29 and edge
/// case 21).
#[must_use]
pub fn drawn_cover(title: &str) -> String {
    let seed = hash(&[title]);
    let mut numbers = Numbers(seed | 1);
    let (background, accent) = PALETTE
        .get(usize::try_from(numbers.below(8)).unwrap_or(0))
        .copied()
        .unwrap_or(("#1f2937", "#4b5563"));
    let mut svg = format!(
        "<svg class=\"drawn-cover\" viewBox=\"0 0 {WIDTH} {HEIGHT}\" \
         preserveAspectRatio=\"xMidYMid slice\" aria-hidden=\"true\" focusable=\"false\">\
         <rect width=\"{WIDTH}\" height=\"{HEIGHT}\" fill=\"{background}\"/>"
    );
    match numbers.below(4) {
        0 => stripes(&mut svg, &mut numbers, accent),
        1 => circles(&mut svg, &mut numbers, accent),
        2 => rings(&mut svg, &mut numbers, accent),
        _ => blocks(&mut svg, &mut numbers, accent),
    }
    // A darker foot, as a cover's spine label, keeps the lettering above it readable.
    let _written = write!(
        svg,
        "<rect y=\"{}\" width=\"{WIDTH}\" height=\"{}\" fill=\"#000\" opacity=\"0.22\"/></svg>",
        HEIGHT * 3 / 4,
        HEIGHT / 4
    );
    svg
}

// Writing to a `String` cannot fail, hence the ignored `fmt::Result`s below.

/// Three to five diagonal bands.
fn stripes(svg: &mut String, numbers: &mut Numbers, color: &str) {
    for _ in 0..3 + numbers.below(3) {
        let start = numbers.below(WIDTH + HEIGHT);
        let width = 4 + numbers.below(10);
        let _written = write!(
            svg,
            "<polygon points=\"{start},0 {},0 {},{HEIGHT} {},{HEIGHT}\" fill=\"{color}\" \
             opacity=\"0.45\"/>",
            start + width,
            i64::from(start + width) - i64::from(HEIGHT),
            i64::from(start) - i64::from(HEIGHT)
        );
    }
}

/// Two to four discs.
fn circles(svg: &mut String, numbers: &mut Numbers, color: &str) {
    for _ in 0..2 + numbers.below(3) {
        let _written = write!(
            svg,
            "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"{color}\" opacity=\"0.45\"/>",
            numbers.below(WIDTH),
            numbers.below(HEIGHT),
            8 + numbers.below(22)
        );
    }
}

/// Rings around one point.
fn rings(svg: &mut String, numbers: &mut Numbers, color: &str) {
    let (x, y) = (numbers.below(WIDTH), numbers.below(HEIGHT));
    let step = 6 + numbers.below(6);
    for ring in 1..=5 {
        let _written = write!(
            svg,
            "<circle cx=\"{x}\" cy=\"{y}\" r=\"{}\" fill=\"none\" stroke=\"{color}\" \
             stroke-width=\"3\" opacity=\"0.5\"/>",
            ring * step
        );
    }
}

/// A grid of 3 × 4 blocks, some filled.
fn blocks(svg: &mut String, numbers: &mut Numbers, color: &str) {
    let (side_x, side_y) = (WIDTH / 3, HEIGHT / 4);
    let filled = numbers.next();
    for cell in 0..12_u32 {
        if filled >> cell & 1 == 1 {
            let _written = write!(
                svg,
                "<rect x=\"{}\" y=\"{}\" width=\"{side_x}\" height=\"{side_y}\" \
                 fill=\"{color}\" opacity=\"0.45\"/>",
                cell % 3 * side_x,
                cell / 3 * side_y
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_book_always_gets_the_same_drawing() {
        let drawing = drawn_cover("A fictional novel");
        assert_eq!(drawing, drawn_cover("A fictional novel"));
        // Case and surrounding spaces do not change the book.
        assert_eq!(drawing, drawn_cover("  a FICTIONAL novel "));
        // Edge case 21: another title draws another cover.
        assert_ne!(drawing, drawn_cover("A fictional atlas"));
        assert_ne!(hash(&["ab", "c"]), hash(&["a", "bc"]));
    }

    #[test]
    fn the_drawing_carries_no_text_of_the_record() {
        let drawing = drawn_cover("<script>\"x\"</script> &amp;");
        assert!(drawing.starts_with("<svg class=\"drawn-cover\""));
        assert!(drawing.ends_with("</svg>"));
        assert!(!drawing.contains("script"));
        assert!(!drawing.contains("&amp;"));
        assert!(drawing.contains("aria-hidden=\"true\""));
    }

    #[test]
    fn many_titles_use_every_color_and_every_pattern() {
        let mut colors: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
        let mut patterns = std::collections::BTreeSet::new();
        for number in 0..200 {
            let drawing = drawn_cover(&format!("Fictional title {number}"));
            colors.extend(
                PALETTE
                    .iter()
                    .map(|(background, _)| *background)
                    .filter(|background| drawing.contains(background)),
            );
            patterns.insert(if drawing.contains("polygon") {
                "stripes"
            } else if drawing.contains("fill=\"none\"") {
                "rings"
            } else if drawing.contains("<circle") {
                "circles"
            } else {
                "blocks"
            });
        }
        assert_eq!(colors.len(), PALETTE.len());
        assert_eq!(patterns.len(), 4);
    }
}
