// SPDX-License-Identifier: GPL-3.0-or-later
//! The page plan of a label print (docs/specs/catalog/labels.md, items 44 to 47): every
//! label's page, box, lines and barcode, from the sheet, its adjustment, the design, the
//! starting position and each label's values.

use super::{Across, Arrangement, Design, Down, Face, FontFamily, Measure, Part, Style};
use crate::length::Length;
use crate::print_sheet::{Adjustment, LabelBox, Sheet};
use crate::symbology::{QUIET_ZONE, Symbol, SymbolRefusal};

/// The narrowest bar most scanners read, 0.19 mm (item 44).
pub const NARROWEST_BAR: Length = Length::from_micrometres(190);

/// Micrometres in one inch, of which a point is 1/72.
const INCH: i64 = 25_400;

/// The values of one label's parts, as the catalog gives them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LabelValues(pub Vec<(Part, String)>);

impl LabelValues {
    /// The value of `part`: a fixed text is its own.
    #[must_use]
    pub fn value(&self, part: &Part) -> Option<String> {
        if let Part::FixedText(text) = part {
            return Some(text.clone());
        }
        self.0
            .iter()
            .find(|(key, _)| key == part)
            .map(|(_, text)| text.clone())
    }
}

/// One line placed on a label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedLine {
    /// The face it is set in.
    pub face: Face,
    /// The size in points.
    pub size: u8,
    /// Where it starts across the page.
    pub x: Length,
    /// Its baseline, down the page.
    pub baseline: Length,
    /// The text.
    pub text: String,
}

/// A barcode placed on a label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedBarcode {
    /// Each bar's start across the page and width.
    pub bars: Vec<(Length, Length)>,
    /// The top of the bars, down the page.
    pub top: Length,
    /// The bars' height.
    pub height: Length,
    /// The human-readable text, centred under the bars.
    pub text: String,
    /// Where the block starts across the page, to centre the text.
    pub x: Length,
    /// The block's width.
    pub width: Length,
    /// The text's size, half the bars' height.
    pub text_size: Length,
    /// The text's baseline, down the page: the font's ascent under the bars.
    pub text_baseline: Length,
}

/// One label of the plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedLabel {
    /// The page, counted from 0.
    pub page: usize,
    /// Its box on the page.
    pub frame: LabelBox,
    /// Its lines, top to bottom.
    pub lines: Vec<PlannedLine>,
    /// Its barcode, if it prints one.
    pub barcode: Option<PlannedBarcode>,
}

/// Something the preview and the print report show (item 47).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlanWarning {
    /// The barcode of the label at `label` (counted from 0) cannot be printed.
    Barcode {
        /// The label, counted from 0 among the values given.
        label: usize,
        /// Why.
        refusal: SymbolRefusal,
    },
    /// Some lines of the label at `label` pass the bottom of its text area or the label's
    /// own sides.
    Cut {
        /// The label, counted from 0 among the values given.
        label: usize,
    },
    /// The barcode block is taller than the content area.
    BarcodeTooTall,
    /// A narrow bar is under [`NARROWEST_BAR`].
    NarrowBars,
}

/// A print laid out on pages.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Plan {
    /// The page's width.
    pub page_width: Length,
    /// The page's height.
    pub page_height: Length,
    /// Whether the PDF draws each label's edge (the design's outlines).
    pub outlines: bool,
    /// Every label, in print order.
    pub labels: Vec<PlannedLabel>,
    /// How many pages it takes.
    pub pages: usize,
    /// Warnings, each once except per-label ones.
    pub warnings: Vec<PlanWarning>,
}

impl Plan {
    /// The first label by itself, on a page of its own size, for a picture of one label
    /// (item 81).
    #[must_use]
    pub fn first_alone(self) -> Option<Self> {
        let mut label = self.labels.into_iter().next()?;
        let (left, top) = (label.frame.x.micrometres(), label.frame.y.micrometres());
        let across = |at: Length| micrometres(at.micrometres() - left);
        let down = |at: Length| micrometres(at.micrometres() - top);
        label.page = 0;
        label.frame.x = across(label.frame.x);
        label.frame.y = down(label.frame.y);
        for line in &mut label.lines {
            line.x = across(line.x);
            line.baseline = down(line.baseline);
        }
        if let Some(barcode) = &mut label.barcode {
            for (start, _) in &mut barcode.bars {
                *start = across(*start);
            }
            barcode.x = across(barcode.x);
            barcode.top = down(barcode.top);
            barcode.text_baseline = down(barcode.text_baseline);
        }
        Some(Self {
            page_width: label.frame.width,
            page_height: label.frame.height,
            labels: vec![label],
            pages: 1,
            // The edge of the page is already the label's.
            outlines: false,
            ..self
        })
    }
}

/// The starting position is not on the sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the sheet has no position {0}")]
pub struct NoSuchPosition(pub u16);

/// The plan of `labels` printed with `design` on `sheet` after `adjustment`, from position
/// `start` of the first page (item 47).
///
/// # Errors
///
/// [`NoSuchPosition`] when `start` is not a position of the sheet.
pub fn plan(
    sheet: &Sheet,
    adjustment: &Adjustment,
    design: &Design,
    start: u16,
    labels: &[LabelValues],
    measure: &(impl Measure + ?Sized),
) -> Result<Plan, NoSuchPosition> {
    let positions = sheet.positions();
    if start == 0 || start > positions {
        return Err(NoSuchPosition(start));
    }
    let mut plan = Plan {
        page_width: sheet.geometry().page_width,
        page_height: sheet.geometry().page_height,
        outlines: design.outlines,
        ..Plan::default()
    };
    let mut slot = usize::from(start - 1);
    let per_page = usize::from(positions);
    for (index, values) in labels.iter().enumerate() {
        let kinds = match design.arrangement {
            Arrangement::Alternating => vec![Arrangement::TextOnly, Arrangement::BarcodeOnly],
            other => vec![other],
        };
        for kind in kinds {
            let position = u16::try_from(slot % per_page + 1).unwrap_or(1);
            let Some(frame) = sheet.label_box(adjustment, position) else {
                continue;
            };
            let page = slot / per_page;
            let label = Layout::new(sheet, design, kind, frame, measure);
            let (planned, warnings) = label.place(page, index, values);
            plan.labels.push(planned);
            for warning in warnings {
                let per_label = matches!(
                    warning,
                    PlanWarning::Barcode { .. } | PlanWarning::Cut { .. }
                );
                if per_label || !plan.warnings.contains(&warning) {
                    plan.warnings.push(warning);
                }
            }
            plan.pages = page + 1;
            slot += 1;
        }
    }
    Ok(plan)
}

/// The areas of one label and what goes in them.
struct Layout<'a, M: ?Sized> {
    design: &'a Design,
    kind: Arrangement,
    frame: LabelBox,
    measure: &'a M,
    /// The content area: left, top, right, bottom, in micrometres (item 45).
    area: [i64; 4],
}

impl<'a, M: Measure + ?Sized> Layout<'a, M> {
    fn new(
        sheet: &Sheet,
        design: &'a Design,
        kind: Arrangement,
        frame: LabelBox,
        measure: &'a M,
    ) -> Self {
        let geometry = sheet.geometry();
        let (left, top) = (frame.x.micrometres(), frame.y.micrometres());
        let (across, down) = (
            geometry.left_padding.micrometres(),
            geometry.top_padding.micrometres(),
        );
        let right = (left + frame.width.micrometres() - across).max(left + across);
        let bottom = (top + frame.height.micrometres() - down).max(top + down);
        Self {
            design,
            kind,
            frame,
            measure,
            area: [left + across, top + down, right, bottom],
        }
    }

    /// The bars' height and the barcode block's height (1.5 bars with its text, item 44).
    fn barcode_heights(&self) -> (i64, i64) {
        let bars = share(self.frame.height.micrometres(), self.design.bar_height);
        (bars, bars + bars / 2)
    }

    fn place(
        &self,
        page: usize,
        index: usize,
        values: &LabelValues,
    ) -> (PlannedLabel, Vec<PlanWarning>) {
        let mut warnings = Vec::new();
        let [_, top, _, bottom] = self.area;
        let (_, block) = self.barcode_heights();
        let (barcode_top, text_area) = match self.kind {
            Arrangement::TextOnly | Arrangement::Alternating => (None, (top, bottom)),
            Arrangement::BarcodeOnly => (Some(bottom - block), (top, top)),
            Arrangement::TextThenBarcode => (Some(bottom - block), (top, bottom - block)),
            Arrangement::BarcodeThenText => (Some(top), (top + block, bottom)),
        };
        if barcode_top.is_some() && block > bottom - top {
            warnings.push(PlanWarning::BarcodeTooTall);
        }
        let barcode = barcode_top.and_then(|at| self.barcode(at, index, values, &mut warnings));
        let lines = if self.kind.prints_text() {
            self.lines(text_area, index, values, &mut warnings)
        } else {
            Vec::new()
        };
        (
            PlannedLabel {
                page,
                frame: self.frame,
                lines,
                barcode,
            },
            warnings,
        )
    }

    fn barcode(
        &self,
        top: i64,
        index: usize,
        values: &LabelValues,
        warnings: &mut Vec<PlanWarning>,
    ) -> Option<PlannedBarcode> {
        let data = values.value(&Part::Barcode).unwrap_or_default();
        let symbol = match self.design.symbology.encode(data.trim()) {
            Ok(symbol) => symbol,
            Err(refusal) => {
                warnings.push(PlanWarning::Barcode {
                    label: index,
                    refusal,
                });
                return None;
            }
        };
        let [left, _, right, _] = self.area;
        let width = share(self.frame.width.micrometres(), self.design.barcode_width);
        let x = match self.design.across {
            Across::Left => left,
            Across::Centre => left + (right - left - width) / 2,
            Across::Right => right - width,
        };
        if width < NARROWEST_BAR.micrometres() * i64::from(symbol.modules()) {
            warnings.push(PlanWarning::NarrowBars);
        }
        let bars = lay_bars(&symbol, x, width);
        let (height, _) = self.barcode_heights();
        // The ascent at 72 points is one inch of size; scaled to the text's size.
        let ascent = rounded(
            self.measure.ascent(BARCODE_TEXT, 72).micrometres() * (height / 2),
            INCH,
        );
        Some(PlannedBarcode {
            bars,
            top: micrometres(top),
            height: micrometres(height),
            text: symbol.text,
            x: micrometres(x),
            width: micrometres(width),
            text_size: micrometres(height / 2),
            text_baseline: micrometres(top + height + ascent),
        })
    }

    fn lines(
        &self,
        (top, bottom): (i64, i64),
        index: usize,
        values: &LabelValues,
        warnings: &mut Vec<PlanWarning>,
    ) -> Vec<PlannedLine> {
        let design = self.design;
        let [left, _, right, _] = self.area;
        let ceiling = if self.kind == Arrangement::BarcodeThenText {
            top
        } else {
            self.frame.y.micrometres()
        };
        let mut set: Vec<(Face, String)> = Vec::new();
        for element in &design.elements {
            let face = Face {
                family: design.font,
                style: element.style,
            };
            let width = micrometres(right - left);
            let value = |part: &Part| values.value(part);
            for line in super::element_lines(element, value, face, design.size, width, self.measure)
            {
                set.push((face, line));
            }
        }
        let regular = Face {
            family: design.font,
            style: Style::Regular,
        };
        let (ascent, descent) = (
            self.measure.ascent(regular, design.size).micrometres(),
            self.measure.descent(regular, design.size).micrometres(),
        );
        let spacing = rounded(
            i64::from(design.size) * i64::from(design.line_spacing) * INCH,
            7_200,
        );
        let count = i64::try_from(set.len()).unwrap_or(0);
        let block = ascent + (count - 1).max(0) * spacing + descent;
        let first = match design.down {
            // Koha's baseline is on the area's top edge; the letters never rise above the
            // label, nor into a barcode block above the text (item 46).
            Down::Top => top.max(ceiling + ascent),
            Down::Middle => top + (bottom - top - block) / 2 + ascent,
            Down::Bottom => bottom - block + ascent,
        };
        let (edge, end) = (
            self.frame.x.micrometres(),
            self.frame.x.micrometres() + self.frame.width.micrometres(),
        );
        let mut cut = !set.is_empty() && first - ascent + block > bottom;
        let lines = set
            .into_iter()
            .zip(0..)
            .map(|((face, text), row)| {
                let width = self.measure.width(face, design.size, &text).micrometres();
                let x = match design.across {
                    Across::Left => left,
                    Across::Centre => left + (right - left - width) / 2,
                    Across::Right => right - width,
                };
                // A piece of a split call number is never wrapped, so it may be too long.
                cut |= x < edge || x + width > end;
                PlannedLine {
                    face,
                    size: design.size,
                    x: micrometres(x),
                    baseline: micrometres(first + row * spacing),
                    text,
                }
            })
            .collect();
        if cut {
            warnings.push(PlanWarning::Cut { label: index });
        }
        lines
    }
}

/// Each bar of `symbol` in a block `width` wide starting at `x`, quiet zones included:
/// its start across the page and its width, every edge rounded to the micrometre.
pub(crate) fn lay_bars(symbol: &Symbol, x: i64, width: i64) -> Vec<(Length, Length)> {
    let modules = i64::from(symbol.modules());
    let at = |module: i64| x + rounded(width * module, modules);
    let mut bars = Vec::new();
    let mut module = i64::from(QUIET_ZONE);
    for (element, run) in symbol.widths.iter().enumerate() {
        let end = module + i64::from(*run);
        if element % 2 == 0 {
            let start = at(module);
            bars.push((micrometres(start), micrometres(at(end) - start)));
        }
        module = end;
    }
    bars
}

/// `thousandths` of `length`, rounded half away from zero.
pub(crate) fn share(length: i64, thousandths: u16) -> i64 {
    rounded(length * i64::from(thousandths), 1_000)
}

/// `numerator / denominator` rounded half away from zero, for a positive denominator.
pub(crate) fn rounded(numerator: i64, denominator: i64) -> i64 {
    let half = denominator / 2;
    if numerator >= 0 {
        (numerator + half) / denominator
    } else {
        (numerator - half) / denominator
    }
}

/// A plan length.
const fn micrometres(value: i64) -> Length {
    Length::from_micrometres(value)
}

/// A family the plan always knows, for the barcode's text (item 44).
pub const BARCODE_TEXT: Face = Face {
    family: FontFamily::Mono,
    style: Style::Regular,
};
