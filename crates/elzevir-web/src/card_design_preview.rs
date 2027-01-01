// SPDX-License-Identifier: GPL-3.0-or-later
//! The preview of a card design: one page of a cards sheet filled with fictional sample
//! patrons, planned by the domain and drawn by Typst as SVG, with the guide grid always
//! drawn (docs/specs/circulation/patron-cards.md, item 26).

use std::sync::Arc;

use elzevir_app::patron_fields::{FieldKind, PatronFieldLine};
use elzevir_app::print_settings::{LibraryImageId, StoredAdjustment, StoredImage, StoredSheet};
use elzevir_app::printing::LabelPrinter;
use elzevir_domain::card_design::{
    CardDesign, CardLanguage, CardPart, CardValues, CardWarning, Footprint, ImageSize, card_plan,
    footprints,
};
use elzevir_domain::print_sheet::LabelBox;
use elzevir_domain::print_sheet::{Adjustment, Sheet};
use elzevir_web_templates::I18n;
use jiff::civil::date;

use crate::print_adjustments::separator;

/// How many sample patrons the messages describe; the page repeats them.
const SAMPLES: usize = 3;

/// The parts each sample patron's messages give, by code.
const SAMPLE_PARTS: [(&str, CardPart); 5] = [
    ("given-name", CardPart::GivenName),
    ("surname", CardPart::Surname),
    ("card-number", CardPart::CardNumber),
    ("category", CardPart::Category),
    ("home-branch", CardPart::HomeBranch),
];

/// The language a card writes dates in when the reader prints it (item 14).
pub(crate) fn printer_language(t: &I18n) -> CardLanguage {
    if t.lang().starts_with("pt") {
        CardLanguage::PortugueseBrazil
    } else {
        CardLanguage::English
    }
}

/// The sample patrons in the reader's language: `card-sample-N-PART`, the full name made
/// of the given name and surname, fixed dates written in `language`, and a sample value
/// for each additional field printed on cards (item 26).
pub(crate) fn samples(
    t: &I18n,
    fields: &[PatronFieldLine],
    language: CardLanguage,
) -> Vec<CardValues> {
    let enrolled = language.format(date(2026, 2, 2));
    let expires = language.format(date(2027, 3, 12));
    let field_values: Vec<(CardPart, String)> = fields
        .iter()
        .filter(|field| field.spec.printed_on_cards)
        .map(|field| {
            let value = match &field.spec.kind {
                FieldKind::List(options) => options
                    .first()
                    .map_or_else(|| t.get("card-sample-field"), |option| option.label.clone()),
                FieldKind::Date(_) => enrolled.clone(),
                FieldKind::Text(_) => t.get("card-sample-field"),
            };
            (CardPart::AdditionalField(field.id.0), value)
        })
        .collect();
    (1..=SAMPLES)
        .map(|number| {
            let mut values: Vec<(CardPart, String)> = SAMPLE_PARTS
                .into_iter()
                .map(|(code, part)| (part, t.get(&format!("card-sample-{number}-{code}"))))
                .collect();
            let full = [CardPart::GivenName, CardPart::Surname]
                .iter()
                .filter_map(|part| {
                    values
                        .iter()
                        .find(|(each, _)| each == part)
                        .map(|(_, text)| text.clone())
                })
                .collect::<Vec<_>>()
                .join(" ");
            values.push((CardPart::FullName, full));
            values.push((CardPart::EnrolledOn, enrolled.clone()));
            values.push((CardPart::ExpiresOn, expires.clone()));
            values.extend(field_values.iter().cloned());
            CardValues(values)
        })
        .collect()
}

/// What the preview shows: the drawing, or none when the design or the sheet does not
/// read, the plan's warnings in words, and where the script places a handle over each
/// element of the first card (item 52).
#[derive(Debug, Default)]
pub(crate) struct Drawn {
    pub(crate) svg: Option<String>,
    pub(crate) warnings: Vec<String>,
    pub(crate) handles: Option<Handles>,
}

/// The rectangles, in micrometres, the script needs to drag the elements of the first
/// card on the preview (item 52), written as numbers apart by spaces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Handles {
    /// The page's width and height.
    pub(crate) page: String,
    /// The first card's left, top, width and height on the page.
    pub(crate) card: String,
    /// Each element's left, top, width and height on the card, apart by `;`.
    pub(crate) elements: String,
}

impl Handles {
    fn of(page: (i64, i64), card: &LabelBox, elements: &[Footprint]) -> Self {
        let numbers = |values: [i64; 4]| {
            values
                .iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join(" ")
        };
        Self {
            page: format!("{} {}", page.0, page.1),
            card: numbers([
                card.x.micrometres(),
                card.y.micrometres(),
                card.width.micrometres(),
                card.height.micrometres(),
            ]),
            elements: elements
                .iter()
                .map(|each| {
                    numbers([
                        each.left.micrometres(),
                        each.top.micrometres(),
                        each.width.micrometres(),
                        each.height.micrometres(),
                    ])
                })
                .collect::<Vec<_>>()
                .join(";"),
        }
    }
}

/// The plan's warnings in words, each kind once.
fn warning_texts(t: &I18n, warnings: &[CardWarning]) -> Vec<String> {
    let mut keys: Vec<&str> = Vec::new();
    for warning in warnings {
        let key = match warning {
            CardWarning::Barcode { .. } => "card-design-warning-barcode",
            CardWarning::Cut { .. } => "card-design-warning-cut",
            CardWarning::Outside { .. } => "card-design-warning-outside",
            CardWarning::NoImage { .. } => "card-design-warning-no-image",
            CardWarning::NarrowBars => "label-design-warning-narrow",
            CardWarning::Qr { .. } => "card-design-warning-qr",
            CardWarning::NarrowModules => "card-design-warning-qr-narrow",
        };
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys.into_iter().map(|key| t.get(key)).collect()
}

/// What the preview draws from: the design, the sheet, the adjustments, the images and
/// the additional fields.
pub(crate) struct Preview<'a> {
    pub(crate) design: Option<CardDesign>,
    pub(crate) sheet: Option<&'a StoredSheet>,
    pub(crate) adjustments: &'a [StoredAdjustment],
    pub(crate) images: &'a [StoredImage],
    pub(crate) fields: &'a [PatronFieldLine],
}

/// One page of the sheet, with its default adjustment, printed with the design, the grid
/// always drawn and each image linked from its file route (item 26).
pub(crate) async fn draw(
    t: &I18n,
    printer: Option<Arc<dyn LabelPrinter>>,
    preview: Preview<'_>,
) -> Drawn {
    let (Some(printer), Some(mut design), Some(stored)) = (printer, preview.design, preview.sheet)
    else {
        return Drawn::default();
    };
    let Ok(sheet) = Sheet::new(stored.fields.geometry) else {
        return Drawn::default();
    };
    let adjustment = stored
        .fields
        .adjustment
        .and_then(|id| preview.adjustments.iter().find(|each| each.id == id))
        .and_then(|each| each.fields.adjustment().ok())
        .unwrap_or(Adjustment::NONE);
    design.grid = true;
    let language = design.date_language.resolve(printer_language(t));
    let samples = samples(t, preview.fields, language);
    let values: Vec<CardValues> = samples
        .iter()
        .cycle()
        .take(usize::from(sheet.positions()))
        .cloned()
        .collect();
    let sizes: Vec<(i64, ImageSize)> = preview
        .images
        .iter()
        .map(|image| {
            (
                image.id.0,
                ImageSize {
                    width: image.width,
                    height: image.height,
                },
            )
        })
        .collect();
    let urls: Vec<(LibraryImageId, String)> = design
        .images()
        .into_iter()
        .filter(|id| sizes.iter().any(|(each, _)| each == id))
        .map(|id| {
            (
                LibraryImageId(id),
                format!("{}/{id}/arquivo", crate::print_images::LIST),
            )
        })
        .collect();
    let separator = separator(t);
    let drawn = tokio::task::spawn_blocking(move || {
        let size = |image: i64| {
            sizes
                .iter()
                .find(|(each, _)| *each == image)
                .map(|(_, size)| *size)
        };
        // Position 1 is on every sheet, so the plan always has its first page.
        let planned = card_plan(
            &sheet,
            &adjustment,
            &design,
            1,
            &values,
            &size,
            printer.measure(),
        )
        .ok()?;
        let svg = printer.card_svg(&planned, &urls, separator).ok()?;
        let handles = planned.cards.first().map(|card| {
            let boxes = footprints(&design, card.frame, &size, printer.measure());
            Handles::of(
                (
                    planned.page_width.micrometres(),
                    planned.page_height.micrometres(),
                ),
                &card.frame,
                &boxes,
            )
        });
        Some((svg, planned.warnings, handles))
    })
    .await;
    match drawn {
        Ok(Some((svg, warnings, handles))) => Drawn {
            svg: Some(svg),
            warnings: warning_texts(t, &warnings),
            handles,
        },
        // A program that fails to draw shows no preview; saving does not depend on it.
        Ok(None) | Err(_) => Drawn::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_have_every_part_and_dates_in_the_language() {
        let t = I18n::english().unwrap();
        let samples = samples(&t, &[], CardLanguage::PortugueseBrazil);
        assert_eq!(samples.len(), SAMPLES);
        let value = |sample: usize, part: CardPart| samples[sample].value(&part);
        assert_eq!(value(0, CardPart::ExpiresOn).as_deref(), Some("12/03/2027"));
        let full = value(1, CardPart::FullName).unwrap();
        let given = value(1, CardPart::GivenName).unwrap();
        assert!(
            full.starts_with(&given) && full.len() > given.len(),
            "{full}"
        );
        assert!(samples.iter().all(|sample| sample.0.len() == 8));
        assert!(
            samples
                .iter()
                .all(|sample| sample.0.iter().all(|(_, text)| !text.starts_with("card-")))
        );
    }

    #[test]
    fn warnings_are_named_once_each() {
        let t = I18n::english().unwrap();
        let texts = warning_texts(
            &t,
            &[
                CardWarning::Cut {
                    card: 0,
                    back: false,
                    element: 1,
                },
                CardWarning::Cut {
                    card: 3,
                    back: false,
                    element: 1,
                },
                CardWarning::Outside {
                    back: false,
                    element: 2,
                },
            ],
        );
        assert_eq!(texts.len(), 2);
    }
}
