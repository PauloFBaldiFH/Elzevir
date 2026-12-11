// SPDX-License-Identifier: GPL-3.0-or-later
//! The preview of a sheet: the page to scale as SVG, drawn on the server
//! (docs/specs/catalog/labels.md, item 23).
//!
//! Coordinates are the sheet's own micrometres, so the drawing needs no floating point and
//! shows exactly the boxes printing will use.

use elzevir_domain::print_sheet::{Adjustment, Sheet};

/// The SVG of `sheet` after `adjustment`, labelled for screen readers with `label`: the
/// page, its margins, every label box with its padding and position number. Boxes that end
/// past the page are drawn too, marked, and the drawing grows to hold them.
pub(crate) fn sheet_svg(sheet: &Sheet, adjustment: &Adjustment, label: &str) -> String {
    let geometry = sheet.geometry();
    let page_width = geometry.page_width.micrometres();
    let page_height = geometry.page_height.micrometres();
    let boxes = sheet.label_boxes(adjustment);
    let (mut left, mut top, mut right, mut bottom) = (0, 0, page_width, page_height);
    for each in &boxes {
        left = left.min(each.x.micrometres());
        top = top.min(each.y.micrometres());
        right = right.max(each.x.micrometres() + each.width.micrometres());
        bottom = bottom.max(each.y.micrometres() + each.height.micrometres());
    }
    // A thin frame around the drawing keeps the page's edge visible.
    let frame = page_width.max(page_height) / 100;
    let mut svg = Vec::new();
    svg.push(format!(
        "<svg class=\"sheet-preview\" xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{} {} {} {}\" role=\"img\" aria-label=\"{}\">",
        left - frame,
        top - frame,
        right - left + 2 * frame,
        bottom - top + 2 * frame,
        escaped(label),
    ));
    let stroke = frame / 4;
    svg.push(format!(
        "<rect class=\"preview-page\" x=\"0\" y=\"0\" width=\"{page_width}\" height=\"{page_height}\" stroke-width=\"{stroke}\"/>"
    ));
    let margin_x = geometry.left_margin.micrometres();
    let margin_y = geometry.top_margin.micrometres();
    let dash = frame;
    svg.push(format!(
        "<path class=\"preview-margin\" d=\"M{margin_x} 0V{page_height}M0 {margin_y}H{page_width}\" stroke-width=\"{stroke}\" stroke-dasharray=\"{dash} {dash}\"/>"
    ));
    let padding_x = geometry.left_padding.micrometres();
    let padding_y = geometry.top_padding.micrometres();
    for each in &boxes {
        let (x, y) = (each.x.micrometres(), each.y.micrometres());
        let (width, height) = (each.width.micrometres(), each.height.micrometres());
        let off = x < 0 || y < 0 || x + width > page_width || y + height > page_height;
        let class = if off {
            "preview-label preview-off"
        } else {
            "preview-label"
        };
        svg.push(format!(
            "<rect class=\"{class}\" x=\"{x}\" y=\"{y}\" width=\"{width}\" height=\"{height}\" stroke-width=\"{stroke}\"/>"
        ));
        if padding_x > 0 || padding_y > 0 {
            svg.push(format!(
                "<rect class=\"preview-padding\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" stroke-width=\"{}\" stroke-dasharray=\"{dash} {dash}\"/>",
                x + padding_x,
                y + padding_y,
                (width - padding_x).max(0),
                (height - padding_y).max(0),
                stroke / 2,
            ));
        }
        let size = (height / 3).min(width / 3).min(frame * 6);
        svg.push(format!(
            "<text class=\"preview-number\" x=\"{}\" y=\"{}\" font-size=\"{size}\" text-anchor=\"middle\" dominant-baseline=\"central\">{}</text>",
            x + width / 2,
            y + height / 2,
            each.position,
        ));
    }
    svg.push("</svg>".to_owned());
    svg.concat()
}

/// `text` safe inside a double-quoted attribute.
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use elzevir_domain::length::Length;
    use elzevir_domain::print_sheet::SheetDraft;

    use super::*;

    fn um(micrometres: i64) -> Length {
        Length::from_micrometres(micrometres)
    }

    fn sheet(columns: u8, left_margin: i64) -> Sheet {
        Sheet::new(SheetDraft {
            page_width: um(100_000),
            page_height: um(50_000),
            label_width: um(40_000),
            label_height: um(20_000),
            top_margin: um(5_000),
            left_margin: um(left_margin),
            top_padding: um(0),
            left_padding: um(2_000),
            columns,
            rows: 2,
            column_gap: um(5_000),
            row_gap: um(0),
        })
        .unwrap()
    }

    #[test]
    fn every_box_is_drawn_where_printing_puts_it() {
        let svg = sheet_svg(&sheet(2, 5_000), &Adjustment::NONE, "A <sheet>");
        assert!(svg.starts_with("<svg class=\"sheet-preview\""), "{svg}");
        assert!(
            svg.contains("viewBox=\"-1000 -1000 102000 52000\""),
            "{svg}"
        );
        assert!(svg.contains("aria-label=\"A &lt;sheet&gt;\""), "{svg}");
        assert_eq!(svg.matches("class=\"preview-label\"").count(), 4);
        assert!(svg.contains("x=\"50000\" y=\"25000\" width=\"40000\" height=\"20000\""));
        assert!(svg.contains(">4</text>"));
        assert!(
            svg.contains("class=\"preview-padding\" x=\"52000\""),
            "{svg}"
        );
        assert!(!svg.contains("preview-off"));
    }

    #[test]
    fn boxes_past_the_page_are_marked_and_the_drawing_grows() {
        let shifted = Adjustment::new(um(30_000), um(0), um(0), um(0)).unwrap();
        let svg = sheet_svg(&sheet(2, 5_000), &shifted, "");
        assert_eq!(svg.matches("preview-off").count(), 2, "{svg}");
        assert!(
            svg.contains("viewBox=\"-1000 -1000 122000 52000\""),
            "{svg}"
        );
    }
}
