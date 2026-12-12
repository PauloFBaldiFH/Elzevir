// SPDX-License-Identifier: GPL-3.0-or-later
//! A label plan as the data of the built-in program that draws it
//! (docs/specs/catalog/labels.md, item 47).

use elzevir_domain::label_design::{Plan, PlannedBarcode, PlannedLabel, PlannedLine, Style};
use serde_json::{Value, json};

use crate::fonts::family_name;

/// The program that draws label plans, built into the binary.
pub const LABEL_PLAN: &str = include_str!("../templates/label-plan.typ");

/// The JSON the program reads: lengths in micrometres, each label's lines and bars
/// relative to its top-left corner; `outlines` draws each label's edge.
pub(crate) fn data(plan: &Plan, outlines: bool) -> Value {
    let labels: Vec<Value> = plan
        .labels
        .iter()
        .map(|label| entry(label, outlines))
        .collect();
    json!({
        "width": plan.page_width.micrometres(),
        "height": plan.page_height.micrometres(),
        "pages": plan.pages,
        "labels": labels,
    })
}

fn entry(label: &PlannedLabel, outlines: bool) -> Value {
    let (left, top) = (label.frame.x.micrometres(), label.frame.y.micrometres());
    let lines: Vec<Value> = label
        .lines
        .iter()
        .map(|each| line(each, left, top))
        .collect();
    json!({
        "page": label.page,
        "x": left,
        "y": top,
        "width": label.frame.width.micrometres(),
        "height": label.frame.height.micrometres(),
        "outline": outlines,
        "lines": lines,
        "barcode": label.barcode.as_ref().map(|code| barcode(code, left, top)),
    })
}

/// A line relative to the corner at `left` and `top`, placed by its baseline.
pub(crate) fn line(line: &PlannedLine, left: i64, top: i64) -> Value {
    json!({
        "font": family_name(line.face.family),
        "bold": matches!(line.face.style, Style::Bold | Style::BoldItalic),
        "italic": matches!(line.face.style, Style::Italic | Style::BoldItalic),
        "size": line.size,
        "x": line.x.micrometres() - left,
        "y": line.baseline.micrometres() - top,
        "text": line.text,
    })
}

/// A barcode's bars and number relative to the corner at `left` and `top`.
pub(crate) fn barcode(code: &PlannedBarcode, left: i64, top: i64) -> Value {
    let bars: Vec<[i64; 2]> = code
        .bars
        .iter()
        .map(|(x, width)| [x.micrometres() - left, width.micrometres()])
        .collect();
    json!({
        "bars": bars,
        "top": code.top.micrometres() - top,
        "height": code.height.micrometres(),
        "text": code.text,
        "x": code.x.micrometres() - left,
        "width": code.width.micrometres(),
        "size": code.text_size.micrometres(),
        "baseline": code.text_baseline.micrometres() - top,
    })
}
