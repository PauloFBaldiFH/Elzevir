// SPDX-License-Identifier: GPL-3.0-or-later
//! A card plan as the data of the built-in program that draws it
//! (docs/specs/circulation/patron-cards.md, item 19), and the image files it reads.

use std::io::Cursor;

use base64::Engine;
use elzevir_app::print_settings::{LibraryImageId, LibraryImageType, ServedImage};
use elzevir_domain::card_design::{CardPlan, Drawn, Grid, PlannedCard, PlannedImage, PlannedQr};
use elzevir_domain::length::Length;
use serde_json::{Value, json};

use crate::label_plan::{barcode, line};

/// The program that draws card plans, built into the binary.
pub const CARD_PLAN: &str = include_str!("../templates/card-plan.typ");

/// A file the program reads by its path, as an image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ImageFile {
    pub(crate) path: String,
    pub(crate) bytes: Vec<u8>,
}

/// The path the program reads library image `id` of `kind` from; the extension tells
/// Typst its format.
fn path_of(id: LibraryImageId, kind: LibraryImageType) -> String {
    let extension = match kind {
        LibraryImageType::Png => "png",
        LibraryImageType::Jpeg => "jpg",
    };
    format!("/images/{}.{extension}", id.0)
}

/// The image files of a PDF: each library image's own bytes.
pub(crate) fn files(images: &[(LibraryImageId, ServedImage)]) -> Vec<ImageFile> {
    images
        .iter()
        .map(|(id, image)| ImageFile {
            path: path_of(*id, image.kind),
            bytes: image.bytes.clone(),
        })
        .collect()
}

/// A stand-in for library image `id` in the preview: a PNG of one pixel whose colour is
/// the number, so each image has its own bytes and the SVG's embedded copy can be found
/// and replaced by a link. `None` for a number beyond 32 bits.
fn stand_in(id: LibraryImageId) -> Option<ImageFile> {
    let pixel = u32::try_from(id.0).ok()?.to_be_bytes();
    let mut bytes = Vec::new();
    image::write_buffer_with_format(
        &mut Cursor::new(&mut bytes),
        &pixel,
        1,
        1,
        image::ExtendedColorType::Rgba8,
        image::ImageFormat::Png,
    )
    .ok()?;
    Some(ImageFile {
        path: path_of(id, LibraryImageType::Png),
        bytes,
    })
}

/// The stand-ins of the preview's images, each with the link that replaces it.
pub(crate) fn stand_ins(urls: &[(LibraryImageId, String)]) -> Vec<(ImageFile, String)> {
    urls.iter()
        .filter_map(|(id, url)| Some((stand_in(*id)?, url.clone())))
        .collect()
}

/// `svg` with each stand-in's embedded copy replaced by its link.
pub(crate) fn linked(svg: String, stand_ins: &[(ImageFile, String)]) -> String {
    stand_ins.iter().fold(svg, |svg, (file, url)| {
        let embedded = format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(&file.bytes)
        );
        let url = url
            .replace('&', "&amp;")
            .replace('"', "&quot;")
            .replace('<', "&lt;");
        svg.replace(&embedded, &url)
    })
}

/// The JSON the program reads: lengths in micrometres, each card's lines, bars and
/// images relative to its top-left corner, in drawing order; each card's edge and grid are
/// drawn as its design asks, and `outlines` draws every edge. `path` names an image's file,
/// and an image without one is left out; `separator` writes the card's size in the grid's
/// corners.
pub(crate) fn data(
    plan: &CardPlan,
    outlines: bool,
    path: &impl Fn(i64) -> Option<String>,
    separator: char,
) -> Value {
    let cards: Vec<Value> = plan
        .cards
        .iter()
        .map(|card| entry(card, outlines || card.outline, card.grid, path, separator))
        .collect();
    json!({
        "width": plan.page_width.micrometres(),
        "height": plan.page_height.micrometres(),
        "pages": plan.pages,
        "cards": cards,
    })
}

fn entry(
    card: &PlannedCard,
    outlines: bool,
    grid: Option<Grid>,
    path: &impl Fn(i64) -> Option<String>,
    separator: char,
) -> Value {
    let (left, top) = (card.frame.x.micrometres(), card.frame.y.micrometres());
    let drawn: Vec<Value> = card
        .drawn
        .iter()
        .filter_map(|drawn| match drawn {
            Drawn::Line(each) => Some(json!({ "line": line(each, left, top) })),
            Drawn::Barcode(code) => Some(json!({ "barcode": barcode(code, left, top) })),
            Drawn::Image(image) => Some(json!({ "image": placed(image, left, top, path)? })),
            Drawn::Qr(qr) => Some(json!({ "qr": square(qr, left, top) })),
        })
        .collect();
    json!({
        "page": card.page,
        "x": left,
        "y": top,
        "width": card.frame.width.micrometres(),
        "height": card.frame.height.micrometres(),
        "outline": outlines,
        "grid": grid.map(|grid| json!({
            "step": grid.step.micrometres(),
            "size": card_size(card, grid, separator),
        })),
        "drawn": drawn,
    })
}

fn placed(
    image: &PlannedImage,
    left: i64,
    top: i64,
    path: &impl Fn(i64) -> Option<String>,
) -> Option<Value> {
    Some(json!({
        "path": path(image.image)?,
        "x": image.x.micrometres() - left,
        "y": image.y.micrometres() - top,
        "width": image.width.micrometres(),
        "height": image.height.micrometres(),
    }))
}

/// A QR code's square relative to the card, its side in modules and the dark runs, each
/// `[row, column, length]` in modules from the square's corner (item 51).
fn square(qr: &PlannedQr, left: i64, top: i64) -> Value {
    json!({
        "x": qr.x.micrometres() - left,
        "y": qr.y.micrometres() - top,
        "size": qr.size.micrometres(),
        "modules": qr.modules,
        "runs": qr.runs.iter().map(|(row, column, length)| [row, column, length]).collect::<Vec<_>>(),
    })
}

/// The card's size in the grid's unit, such as `85.6 × 54 mm` (item 11.3).
fn card_size(card: &PlannedCard, grid: Grid, separator: char) -> String {
    let written = |length: Length| length.format(grid.unit, separator);
    format!(
        "{} × {} {}",
        written(card.frame.width),
        written(card.frame.height),
        grid.unit.code()
    )
}

#[cfg(test)]
mod tests {
    use elzevir_app::printing::{CardArt, LabelPrinter};
    use elzevir_domain::card_design::{
        CardDesign, CardElement, CardPart, CardValues, ImageElement, ImageSize, Position, card_plan,
    };
    use elzevir_domain::print_sheet::{Adjustment, Sheet, SheetDraft};

    use super::*;
    use crate::TypstPrinter;

    fn mm(micrometres: i64) -> Length {
        Length::from_micrometres(micrometres)
    }

    /// A4 with two columns of five ID-1 cards.
    fn sheet() -> Sheet {
        Sheet::new(SheetDraft {
            page_width: mm(210_000),
            page_height: mm(297_000),
            label_width: mm(85_600),
            label_height: mm(54_000),
            top_margin: mm(13_500),
            left_margin: mm(15_000),
            top_padding: Length::ZERO,
            left_padding: Length::ZERO,
            columns: 2,
            rows: 5,
            column_gap: mm(8_800),
            row_gap: Length::ZERO,
        })
        .unwrap()
    }

    /// The factory card with image 7 in its top-right corner and the guide grid.
    fn plan(printer: &TypstPrinter) -> CardPlan {
        let mut design = CardDesign::factory_card();
        design.grid = true;
        design.elements.push(CardElement::Image(ImageElement {
            position: Position::micrometres(70_000, 3_000),
            image: 7,
            height: mm(10_000),
        }));
        let card = CardValues(vec![
            (CardPart::FullName, "Bia Fictícia".to_owned()),
            (CardPart::CardNumber, "900001".to_owned()),
            (CardPart::Category, "Adulto".to_owned()),
            (CardPart::HomeBranch, "Biblioteca Central".to_owned()),
            (CardPart::ExpiresOn, "12/03/2027".to_owned()),
        ]);
        let size = |image| {
            (image == 7).then_some(ImageSize {
                width: 2,
                height: 1,
            })
        };
        card_plan(
            &sheet(),
            &Adjustment::NONE,
            &design,
            1,
            &vec![card; 10],
            &size,
            printer.measure(),
        )
        .unwrap()
    }

    fn png() -> Vec<u8> {
        let mut bytes = Vec::new();
        image::write_buffer_with_format(
            &mut Cursor::new(&mut bytes),
            &[200; 2 * 3],
            2,
            1,
            image::ExtendedColorType::Rgb8,
            image::ImageFormat::Png,
        )
        .unwrap();
        bytes
    }

    #[test]
    fn a_card_plan_prints_with_its_images_and_grid() {
        let printer = TypstPrinter::default();
        let plan = plan(&printer);
        let images = [(
            LibraryImageId(7),
            ServedImage {
                kind: LibraryImageType::Png,
                bytes: png(),
            },
        )];
        let art = CardArt {
            images: &images,
            separator: ',',
        };
        let pdf = printer.card_pdf(&plan, &art).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        assert!(String::from_utf8_lossy(&pdf).contains("/Count 1"));
        // An image without its file is left out rather than failing the print.
        let bare = CardArt {
            images: &[],
            separator: '.',
        };
        assert!(printer.card_pdf(&plan, &bare).is_ok());
    }

    #[test]
    fn the_preview_links_each_image_instead_of_embedding_it() {
        let printer = TypstPrinter::default();
        let url = "/equipe/etiquetas/imagens/7/arquivo";
        let svg = printer
            .card_svg(&plan(&printer), &[(LibraryImageId(7), url.to_owned())], ',')
            .unwrap();
        assert_eq!(svg.matches(url).count(), 10, "one per card");
        assert!(!svg.contains("data:image"));
        // The grid writes the card's size with the reader's separator.
        let data = data(&plan(&printer), true, &|_| None, ',');
        assert_eq!(data["cards"][0]["grid"]["size"], "85,6 × 54 mm");
        assert_eq!(data["cards"][0]["grid"]["step"], 1_000);
    }

    #[test]
    fn each_image_has_its_own_stand_in() {
        let first = stand_in(LibraryImageId(1)).unwrap();
        let other = stand_in(LibraryImageId(256)).unwrap();
        assert_ne!(first.bytes, other.bytes);
        assert_eq!(first.path, "/images/1.png");
        assert_eq!(stand_in(LibraryImageId(i64::from(u32::MAX) + 1)), None);
        let linked = linked(
            format!(
                "<image xlink:href=\"data:image/png;base64,{}\"/>",
                base64::engine::general_purpose::STANDARD.encode(&first.bytes)
            ),
            &[(first, "/a?b&c".to_owned())],
        );
        assert_eq!(linked, "<image xlink:href=\"/a?b&amp;c\"/>");
    }
}
