// SPDX-License-Identifier: GPL-3.0-or-later
//! The preview of a label design: one page of a sheet filled with fictional sample Items,
//! planned by the domain and drawn by Typst as SVG (docs/specs/catalog/labels.md, items
//! 47 and 49).

use std::sync::Arc;

use elzevir_app::print_settings::{StoredAdjustment, StoredSheet};
use elzevir_app::printing::LabelPrinter;
use elzevir_domain::label_design::{Design, LabelValues, PlanWarning, plan};
use elzevir_domain::print_sheet::{Adjustment, Sheet};
use elzevir_web_templates::I18n;

use crate::label_design_form::read_parts;

/// How many sample Items the messages describe; the page repeats them.
const SAMPLES: usize = 3;

/// The sample Items in the reader's language: `label-sample-N-PART`, where a later sample
/// without a message takes the first sample's value (item 49).
pub(crate) fn samples(t: &I18n) -> Vec<LabelValues> {
    (1..=SAMPLES)
        .map(|number| {
            LabelValues(
                read_parts()
                    .filter_map(|(code, part)| {
                        let own = format!("label-sample-{number}-{code}");
                        let first = format!("label-sample-1-{code}");
                        let key = if t.has(&own) { own } else { first };
                        t.has(&key).then(|| (part, t.get(&key)))
                    })
                    .collect(),
            )
        })
        .collect()
}

/// What the preview shows: the drawing, or none when the design or the sheet does not
/// read, and the plan's warnings in words.
#[derive(Debug, Default)]
pub(crate) struct Drawn {
    pub(crate) svg: Option<String>,
    pub(crate) warnings: Vec<String>,
}

/// The plan's warnings in words, each kind once.
fn warning_texts(t: &I18n, warnings: &[PlanWarning]) -> Vec<String> {
    let mut keys: Vec<&str> = Vec::new();
    for warning in warnings {
        let key = match warning {
            PlanWarning::Barcode { .. } => "label-design-warning-barcode",
            PlanWarning::Cut { .. } => "label-design-warning-cut",
            PlanWarning::BarcodeTooTall => "label-design-warning-too-tall",
            PlanWarning::NarrowBars => "label-design-warning-narrow",
        };
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys.into_iter().map(|key| t.get(key)).collect()
}

/// One page of `sheet`, with its default adjustment, printed with `design` (item 49).
pub(crate) async fn draw(
    t: &I18n,
    printer: Option<Arc<dyn LabelPrinter>>,
    design: Option<Design>,
    sheet: Option<&StoredSheet>,
    adjustments: &[StoredAdjustment],
) -> Drawn {
    let (Some(printer), Some(design), Some(stored)) = (printer, design, sheet) else {
        return Drawn::default();
    };
    let Ok(sheet) = Sheet::new(stored.fields.geometry) else {
        return Drawn::default();
    };
    let adjustment = stored
        .fields
        .adjustment
        .and_then(|id| adjustments.iter().find(|each| each.id == id))
        .and_then(|each| each.fields.adjustment().ok())
        .unwrap_or(Adjustment::NONE);
    let samples = samples(t);
    let values: Vec<LabelValues> = samples
        .iter()
        .cycle()
        .take(usize::from(sheet.positions()))
        .cloned()
        .collect();
    let drawn = tokio::task::spawn_blocking(move || {
        // Position 1 is on every sheet, so the plan always has its first page.
        let planned = plan(&sheet, &adjustment, &design, 1, &values, printer.measure()).ok()?;
        let svg = printer.label_svg(&planned).ok()?;
        Some((svg, planned.warnings))
    })
    .await;
    match drawn {
        Ok(Some((svg, warnings))) => Drawn {
            svg: Some(svg),
            warnings: warning_texts(t, &warnings),
        },
        // A program that fails to draw shows no preview; saving does not depend on it.
        Ok(None) | Err(_) => Drawn::default(),
    }
}

#[cfg(test)]
mod tests {
    use elzevir_domain::label_design::Part;

    use super::*;

    #[test]
    fn later_samples_take_the_first_ones_values_they_lack() {
        let t = I18n::english().unwrap();
        let samples = samples(&t);
        assert_eq!(samples.len(), SAMPLES);
        let value = |sample: usize, part: Part| samples[sample].value(&part);
        assert_eq!(
            value(0, Part::Title).as_deref(),
            Some("The Garden of Slow Hours")
        );
        assert_eq!(value(1, Part::Branch).as_deref(), Some("Central Library"));
        assert_eq!(value(1, Part::Barcode).as_deref(), Some("200000000024"));
        // An empty message leaves the part without a value on that sample.
        assert_eq!(value(2, Part::Subtitle).as_deref(), Some(""));
        assert!(samples.iter().all(|sample| sample.0.len() == 23));
    }

    #[test]
    fn warnings_are_named_once_each() {
        let t = I18n::english().unwrap();
        let texts = warning_texts(
            &t,
            &[
                PlanWarning::Cut { label: 0 },
                PlanWarning::Cut { label: 4 },
                PlanWarning::NarrowBars,
            ],
        );
        assert_eq!(texts.len(), 2);
        assert!(texts[0].starts_with("Some text does not fit"), "{texts:?}");
    }
}
