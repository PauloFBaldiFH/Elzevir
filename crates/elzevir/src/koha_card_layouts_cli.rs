// SPDX-License-Identifier: GPL-3.0-or-later
//! The report lines of Koha's images and card layouts in `migrate-koha` and
//! `switch-from-koha` (docs/specs/circulation/patron-cards.md, items 28 and 29). Image and
//! layout names and layout texts hold no personal data.

use std::fmt::Write as _;

use elzevir_app::koha_migration::{
    CardImageLeftOut, CardLayoutLeftOut, CardLayoutsRead, ImageLeftOut, ImagesRead,
};
use elzevir_app::print_settings::{ImageFileProblem, PrintSwitched};
use elzevir_domain::card_design::{CardNumber, CardRefusal, ElementKind};

/// Why an image was left out.
fn image_reason(reason: ImageLeftOut) -> String {
    match reason {
        ImageLeftOut::File(ImageFileProblem::Missing) => "imagefile is empty".to_owned(),
        ImageLeftOut::File(ImageFileProblem::TooBig) => "imagefile is larger than 1 MiB".to_owned(),
        ImageLeftOut::File(ImageFileProblem::NotAnImage) => {
            "imagefile is not a PNG or JPEG image".to_owned()
        }
        ImageLeftOut::File(ImageFileProblem::TooManyPixels { width, height }) => {
            format!("the image is {width} × {height} pixels, more than 4,000 either way")
        }
        ImageLeftOut::TooMany => "Koha has more than 50 images".to_owned(),
    }
}

const fn kind_name(kind: ElementKind) -> &'static str {
    match kind {
        ElementKind::Text => "texts",
        ElementKind::Barcode => "barcodes",
        ElementKind::Image => "images",
        ElementKind::Qr => "QR codes",
    }
}

const fn number_name(number: CardNumber) -> &'static str {
    match number {
        CardNumber::Size => "font_size is not 2 to 72",
        CardNumber::LineSpacing => "the line spacing is out of range",
        CardNumber::MostLines => "the most lines are out of range",
        CardNumber::BarcodeWidth => "width_scale is not 0.1 to 1",
        CardNumber::BarHeight => "height_scale is not 0.001 to 0.05",
    }
}

/// A card design refusal; elements are counted from 1 in the order Elzevir draws them
/// (barcode, images, texts).
fn refusal_reason(refusal: &CardRefusal) -> String {
    match refusal {
        CardRefusal::NoElements => "layout_xml prints nothing Elzevir reads".to_owned(),
        CardRefusal::TooManyElements => "more than 20 elements".to_owned(),
        CardRefusal::TooManyOfKind { kind } => format!("too many {}", kind_name(*kind)),
        CardRefusal::OutOfRange { element, number } => {
            format!("element {}: {}", element + 1, number_name(*number))
        }
        CardRefusal::Length { element } => {
            format!("element {} lies outside the card", element + 1)
        }
        CardRefusal::NoParts { element } => format!("element {} is empty", element + 1),
        CardRefusal::TooManyParts { element } => {
            format!("element {} has more than 6 words and columns", element + 1)
        }
        CardRefusal::FixedText { element } => {
            format!(
                "element {} has a text longer than 200 characters",
                element + 1
            )
        }
        // Koha's card layouts have no QR code (item 51).
        CardRefusal::QrPart { element } | CardRefusal::QrSize { element } => {
            format!("element {} is a QR code Koha cannot have", element + 1)
        }
    }
}

/// Why a card layout was left out.
fn layout_reason(reason: &CardLayoutLeftOut) -> String {
    let code = |code: &Option<String>| code.clone().unwrap_or_else(|| "(empty)".to_owned());
    match reason {
        CardLayoutLeftOut::Unreadable => "layout_xml cannot be read".to_owned(),
        CardLayoutLeftOut::Symbology(found) => {
            format!("barcode type {} is not one Koha knows", code(found))
        }
        CardLayoutLeftOut::Font(found) => format!("font {} is not one Koha knows", code(found)),
        CardLayoutLeftOut::Number(name) => format!("{name} is not a number"),
        CardLayoutLeftOut::Design(refusals) => refusals
            .iter()
            .map(refusal_reason)
            .collect::<Vec<_>>()
            .join("; "),
    }
}

fn image_left(reason: &CardImageLeftOut) -> String {
    match reason {
        CardImageLeftOut::PatronPhoto => {
            "the patron's photo is left out (Elzevir does not print it yet)".to_owned()
        }
        CardImageLeftOut::NotBrought(name) => format!(
            "image \"{}\" did not come, left out",
            name.as_deref().unwrap_or_default()
        ),
        CardImageLeftOut::UnknownSource(source) => format!(
            "image source {} is not one Koha knows, left out",
            source.as_deref().unwrap_or("(empty)")
        ),
    }
}

/// The lines of what was read: images and layouts left out or named, and what layouts
/// lose or change on the way.
fn read_lines(text: &mut String, images: &ImagesRead, cards: &CardLayoutsRead) {
    let name = |name: &Option<String>| name.clone().unwrap_or_default();
    // Writing to a String cannot fail.
    for row in &images.left {
        let (id, reason) = (row.koha_id, image_reason(row.reason));
        writeln!(
            text,
            "image {id} \"{}\" left out: {reason}",
            name(&row.name)
        )
        .unwrap_or_default();
    }
    for id in &images.named {
        writeln!(text, "image {id} has no name: named \"Koha image {id}\"").unwrap_or_default();
    }
    for row in &cards.left {
        let (id, reason) = (row.koha_id, layout_reason(&row.reason));
        writeln!(
            text,
            "card layout {id} \"{}\" left out: {reason}",
            name(&row.name)
        )
        .unwrap_or_default();
    }
    for id in &cards.named {
        writeln!(
            text,
            "card layout {id} has no name: named \"Koha layout {id}\""
        )
        .unwrap_or_default();
    }
    for (id, column) in &cards.columns {
        writeln!(
            text,
            "card layout {id}: <{column}> prints nothing in Elzevir, left out"
        )
        .unwrap_or_default();
    }
    for (id, word) in &cards.patterns {
        writeln!(
            text,
            "card layout {id}: Koha reads {word} as a pattern; it prints the column alone"
        )
        .unwrap_or_default();
    }
    for (id, code) in &cards.aligned {
        writeln!(
            text,
            "card layout {id}: a text aligned {code} is placed in its width, not by Koha's rule"
        )
        .unwrap_or_default();
    }
    for id in &cards.ean13 {
        writeln!(
            text,
            "card layout {id}: its EAN-13 barcode prints bars, which Koha's cards never drew"
        )
        .unwrap_or_default();
    }
    for (id, reason) in &cards.images {
        writeln!(text, "card layout {id}: {}", image_left(reason)).unwrap_or_default();
    }
    for id in &cards.points {
        writeln!(
            text,
            "card layout {id}: unit unknown to Koha, read as points"
        )
        .unwrap_or_default();
    }
}

/// The report of images and card layouts: counts, what was read, then what the writer left
/// out.
pub(crate) fn report(done: &PrintSwitched, images: &ImagesRead, cards: &CardLayoutsRead) -> String {
    let counts = |what: &str, counts: elzevir_app::print_settings::SwitchCounts| {
        format!(
            "{what}: {} brought, {} updated, {} already here\n",
            counts.added, counts.updated, counts.unchanged
        )
    };
    let mut text = counts("card images", done.images);
    text.push_str(&counts("card layouts", done.card_designs));
    read_lines(&mut text, images, cards);
    // Writing to a String cannot fail.
    for id in &done.images_past_limit {
        writeln!(
            text,
            "image {id} left out: the library keeps 50 images already"
        )
        .unwrap_or_default();
    }
    for (layout, image) in &done.images_not_placed {
        writeln!(
            text,
            "card layout {layout}: image {image} did not come, left out"
        )
        .unwrap_or_default();
    }
    for id in &done.card_designs_emptied {
        writeln!(
            text,
            "card layout {id} left out: nothing left once its images were left out"
        )
        .unwrap_or_default();
    }
    text
}

#[cfg(test)]
mod tests {
    use elzevir_app::koha_migration::{CardLayoutLeftOutRow, ImageLeftOutRow};
    use elzevir_app::print_settings::SwitchCounts;

    use super::*;

    #[test]
    fn the_report_names_images_and_layouts_by_number_and_reason() {
        let done = PrintSwitched {
            images: SwitchCounts {
                added: 2,
                updated: 0,
                unchanged: 0,
            },
            card_designs: SwitchCounts {
                added: 1,
                updated: 0,
                unchanged: 0,
            },
            images_past_limit: vec![9],
            images_not_placed: vec![(1, 9)],
            card_designs_emptied: vec![2],
            ..PrintSwitched::default()
        };
        let images = ImagesRead {
            left: vec![ImageLeftOutRow {
                koha_id: 4,
                name: Some("Quebrada".to_owned()),
                reason: ImageLeftOut::File(ImageFileProblem::NotAnImage),
            }],
            named: vec![3],
        };
        let cards = CardLayoutsRead {
            left: vec![CardLayoutLeftOutRow {
                koha_id: 6,
                name: Some("Fora".to_owned()),
                reason: CardLayoutLeftOut::Design(vec![CardRefusal::Length { element: 1 }]),
            }],
            columns: vec![(1, "email".to_owned())],
            images: vec![(1, CardImageLeftOut::PatronPhoto)],
            ean13: vec![5],
            ..CardLayoutsRead::default()
        };
        let text = report(&done, &images, &cards);
        assert_eq!(
            text,
            "card images: 2 brought, 0 updated, 0 already here
card layouts: 1 brought, 0 updated, 0 already here
image 4 \"Quebrada\" left out: imagefile is not a PNG or JPEG image
image 3 has no name: named \"Koha image 3\"
card layout 6 \"Fora\" left out: element 2 lies outside the card
card layout 1: <email> prints nothing in Elzevir, left out
card layout 5: its EAN-13 barcode prints bars, which Koha's cards never drew
card layout 1: the patron's photo is left out (Elzevir does not print it yet)
image 9 left out: the library keeps 50 images already
card layout 1: image 9 did not come, left out
card layout 2 left out: nothing left once its images were left out
"
        );
    }
}
