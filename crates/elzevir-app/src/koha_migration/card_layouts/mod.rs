// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's library images and patron card layouts for the switch: `creator_images` and the
//! `Patroncards` rows of `creator_layouts` (docs/specs/circulation/patron-cards.md, items
//! 28 and 29).
//!
//! An image item 8 refuses and a layout item 18 refuses are left out and named in the
//! report by Koha number, name and reason. What a layout loses on the way (a column with no
//! part, a patron photo, an image that did not come) is reported with the layout's number,
//! so the library sees what its cards no longer print. Image and layout names and layout
//! texts are not personal data, so the report shows them.

mod xml;

use std::collections::BTreeMap;

use elzevir_domain::card_design::{
    BarcodeElement, CardDesign, CardElement, CardPart, CardRefusal, DateLanguage, ImageElement,
    Position, Side, TextElement,
};
use elzevir_domain::label_design::Across;
use elzevir_domain::length::Length;
use elzevir_domain::print_sheet::SheetKind;
use elzevir_domain::symbology::Symbology;
use serde::{Deserialize, Serialize};

use super::dump::{Row, Table};
use super::label_layouts::{font, scaled};
use super::print_settings::{KohaSheet, KohaUnit, decimal};
use super::{KohaPlan, number, text};
use crate::print_settings::{ImageFile, ImageFileProblem, MAX_LIBRARY_IMAGES, MAX_NAME};
use xml::Node;

/// The card height of the factory sheet "A4, 10 ID-1 cards", used when no Koha card
/// template comes (item 29).
const ID1_HEIGHT: Length = Length::from_micrometres(54_000);

/// Koha's `borrowers` columns and the part each one prints (item 29).
const COLUMNS: [(&str, CardPart); 7] = [
    ("firstname", CardPart::GivenName),
    ("surname", CardPart::Surname),
    ("cardnumber", CardPart::CardNumber),
    ("categorycode", CardPart::Category),
    ("branchcode", CardPart::HomeBranch),
    ("dateenrolled", CardPart::EnrolledOn),
    ("dateexpiry", CardPart::ExpiresOn),
];

/// The characters that make a word mean something else as a Perl pattern.
const PATTERN_CHARACTERS: &[char] = &[
    '\\', '^', '$', '|', '?', '*', '+', '(', ')', '[', ']', '{', '}',
];

/// A row of `creator_images` as the dump has it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaImageRow {
    /// `image_id`, Koha's key.
    pub id: u64,
    /// `image_name`, the name layouts use.
    pub name: Option<String>,
    /// `imagefile`.
    pub file: Vec<u8>,
}

/// A `Patroncards` row of `creator_layouts` as the dump has it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaCardLayoutRow {
    /// `layout_id`, Koha's key.
    pub id: u64,
    /// `layout_name`, the name.
    pub name: Option<String>,
    /// `layout_xml`, the layout itself.
    pub xml: Option<String>,
}

/// A Koha image, ready for the writer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaImage {
    /// Koha's `image_id`, kept at the edge.
    pub koha_id: u64,
    /// The name; the writer adds " (2)" when another image has it.
    pub name: String,
    /// The checked file.
    pub file: ImageFile,
}

/// Why an image is left out (item 28).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageLeftOut {
    /// The file item 8 refuses.
    File(ImageFileProblem),
    /// Past the most images a library keeps.
    TooMany,
}

/// An image left out, with its Koha number and name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageLeftOutRow {
    /// Koha's number.
    pub koha_id: u64,
    /// Its name as Koha has it, if any.
    pub name: Option<String>,
    /// Why.
    pub reason: ImageLeftOut,
}

/// What the switch of images brought or left out (item 28).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImagesRead {
    /// Images left out.
    pub left: Vec<ImageLeftOutRow>,
    /// Images without a name, named "Koha image N", by Koha number.
    pub named: Vec<u64>,
}

/// A Koha card layout, ready for the writer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaCardDesign {
    /// Koha's `layout_id`, kept at the edge.
    pub koha_id: u64,
    /// The name; the writer adds " (2)" when another card design has it.
    pub name: String,
    /// The checked design. Each image element's `image` holds the Koha `image_id` until the
    /// writer puts the library image that Koha image became.
    pub design: CardDesign,
    /// The Koha card template that is its preferred sheet; `None` is the factory sheet
    /// "A4, 10 ID-1 cards".
    pub sheet: Option<u64>,
}

/// Why a card layout is left out (item 29).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CardLayoutLeftOut {
    /// `layout_xml` is missing or not the XML Koha writes.
    Unreadable,
    /// A barcode type Koha does not have.
    Symbology(Option<String>),
    /// A text's font Koha does not have.
    Font(Option<String>),
    /// A length, scale or size that is not a number; Koha's attribute name.
    Number(&'static str),
    /// The design item 18 refuses, such as a text past the card or no element left.
    Design(Vec<CardRefusal>),
}

/// A card layout left out, with its Koha number and name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardLayoutLeftOutRow {
    /// Koha's number.
    pub koha_id: u64,
    /// Its name as Koha has it, if any.
    pub name: Option<String>,
    /// Why.
    pub reason: CardLayoutLeftOut,
}

/// Why an image element of a card layout is left out (item 29).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CardImageLeftOut {
    /// The patron's photo, which Elzevir does not print yet.
    PatronPhoto,
    /// An image that did not come, by the name the layout gives.
    NotBrought(Option<String>),
    /// A source Koha does not have.
    UnknownSource(Option<String>),
}

/// What the switch of card layouts fitted, changed or left out (item 29).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CardLayoutsRead {
    /// Layouts left out.
    pub left: Vec<CardLayoutLeftOutRow>,
    /// Layouts without a name, named "Koha layout N", by Koha number.
    pub named: Vec<u64>,
    /// Columns with no part, left out of their text: Koha number and column.
    pub columns: Vec<(u64, String)>,
    /// Words holding a column that Koha matches as a pattern, read as the whole word:
    /// Koha number and word.
    pub patterns: Vec<(u64, String)>,
    /// Texts aligned `C`, `R` or `J`, which Koha places by a rule of its own: Koha number
    /// and alignment.
    pub aligned: Vec<(u64, String)>,
    /// Layouts whose 2 of 5 barcode arrives as Code 39: Koha number and Koha's type.
    pub two_of_five: Vec<(u64, String)>,
    /// Layouts whose EAN-13 barcode Koha's cards never drew, by Koha number.
    pub ean13: Vec<u64>,
    /// Image elements left out: Koha number and why.
    pub images: Vec<(u64, CardImageLeftOut)>,
    /// Layouts whose unit Koha does not know, read as points as Koha draws them.
    pub points: Vec<u64>,
}

/// Reads `creator_images` into the plan, by Koha number. The `Patroncards` rows of
/// `creator_layouts` are read with the label layouts.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let rows = tables
        .get(&Table::LibraryImages)
        .map_or(&[][..], Vec::as_slice);
    for row in rows {
        let Some(id) = number(text(row, "image_id").as_deref()) else {
            continue;
        };
        let file = row
            .iter()
            .find(|(column, _)| *column == "imagefile")
            .and_then(|(_, value)| value.clone())
            .unwrap_or_default();
        plan.library_images.push(KohaImageRow {
            id,
            name: text(row, "image_name"),
            file,
        });
    }
    plan.library_images.sort_by_key(|row| row.id);
}

/// The name of a Koha row: its own, cut to [`MAX_NAME`], or "Koha `what` N".
fn row_name(name: Option<&str>, what: &str, id: u64, named: &mut Vec<u64>) -> String {
    if let Some(name) = name {
        name.chars().take(MAX_NAME).collect()
    } else {
        named.push(id);
        format!("Koha {what} {id}")
    }
}

/// Whether Perl reads `value` as true: present, not empty and not `0`.
fn truthy(value: Option<&str>) -> bool {
    value.is_some_and(|value| !value.is_empty() && value != "0")
}

/// `length` × the decimal `factor`, rounded half away from zero to the micrometre.
fn times(length: Length, factor: &str) -> Option<Length> {
    let (mantissa, exponent) = decimal(factor)?;
    let product = i128::from(length.micrometres()).checked_mul(mantissa)?;
    let power = 10_i128.checked_pow(exponent.unsigned_abs())?;
    let value = if exponent >= 0 {
        product.checked_mul(power)?
    } else {
        let rounded = product
            .unsigned_abs()
            .checked_add(power.unsigned_abs() / 2)?
            / power.unsigned_abs();
        let rounded = i128::try_from(rounded).ok()?;
        if product < 0 { -rounded } else { rounded }
    };
    i64::try_from(value).ok().map(Length::from_micrometres)
}

/// `top` measured down from the card's top edge, for a length Koha measures up from the
/// bottom edge of a card `height` tall.
fn down_from_top(height: Length, up: Length) -> Length {
    Length::from_micrometres(height.micrometres().saturating_sub(up.micrometres()))
}

/// The first column a word holds, as Koha's `<([A-Za-z0-9_]+)>` finds it.
fn column_in(word: &str) -> Option<&str> {
    let mut rest = word;
    while let Some(start) = rest.find('<') {
        let after = rest.get(start + 1..)?;
        let length = after
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(after.len());
        if length > 0 && after.get(length..)?.starts_with('>') {
            return after.get(..length);
        }
        rest = after;
    }
    None
}

/// The layout being read: its number, unit and card height, and the report.
struct Reading<'a> {
    id: u64,
    unit: KohaUnit,
    height: Length,
    read: &'a mut CardLayoutsRead,
}

impl Reading<'_> {
    /// A length attribute in the layout's unit; Koha reads a missing or empty one as 0.
    fn length(&self, value: Option<&str>, name: &'static str) -> Result<Length, CardLayoutLeftOut> {
        match value {
            None | Some("") => Ok(Length::ZERO),
            Some(value) => self
                .unit
                .length(value)
                .ok_or(CardLayoutLeftOut::Number(name)),
        }
    }

    /// The parts of one text line (item 29, 1): split on single spaces as Perl's
    /// `split(/ /)` does, a word holding a column printing that column alone.
    ///
    /// Koha: `C4::Patroncards::Patroncard::draw_text`
    fn parts(&mut self, line: &str) -> Vec<CardPart> {
        let mut words: Vec<&str> = line.split(' ').collect();
        // Perl's split drops the empty fields at the end.
        while words.last().is_some_and(|word| word.is_empty()) {
            words.pop();
        }
        let mut parts = Vec::new();
        let mut fixed: Vec<&str> = Vec::new();
        let flush = |fixed: &mut Vec<&str>, parts: &mut Vec<CardPart>| {
            let joined = fixed.join(" ");
            if !joined.trim().is_empty() {
                parts.push(CardPart::FixedText(joined.trim().to_owned()));
            }
            fixed.clear();
        };
        for word in words {
            let Some(column) = column_in(word) else {
                fixed.push(word);
                continue;
            };
            flush(&mut fixed, &mut parts);
            if word.contains(PATTERN_CHARACTERS) {
                self.read.patterns.push((self.id, word.to_owned()));
            }
            match COLUMNS.iter().find(|(name, _)| *name == column) {
                Some((_, part)) => parts.push(part.clone()),
                None => self.read.columns.push((self.id, column.to_owned())),
            }
        }
        flush(&mut fixed, &mut parts);
        parts
    }

    /// One text element, from its line and the attributes after it; `None` when nothing
    /// of it prints.
    fn text(&mut self, line: &str, at: &Node) -> Result<Option<TextElement>, CardLayoutLeftOut> {
        let parts = self.parts(line);
        if parts.is_empty() {
            return Ok(None);
        }
        let font_code = at.attribute("font");
        let (font, style) = font_code
            .and_then(font)
            .ok_or_else(|| CardLayoutLeftOut::Font(font_code.map(str::to_owned)))?;
        let size = scaled(at.attribute("font_size").unwrap_or_default(), 1)
            .ok_or(CardLayoutLeftOut::Number("font_size"))?;
        let align = match at.attribute("text_alignment") {
            Some(code @ ("C" | "R" | "J")) => {
                self.read.aligned.push((self.id, code.to_owned()));
                match code {
                    "C" => Across::Centre,
                    "R" => Across::Right,
                    _ => Across::Left,
                }
            }
            _ => Across::Left,
        };
        let up = self.length(at.attribute("lly"), "lly")?;
        Ok(Some(TextElement {
            position: Position {
                across: self.length(at.attribute("llx"), "llx")?,
                down: down_from_top(self.height, up),
            },
            parts,
            font,
            style,
            // A size beyond 255 points is out of item 13's range as 0 is.
            size: u8::try_from(size).unwrap_or(0),
            line_spacing: 120,
            width: None,
            align,
            most_lines: 4,
            ellipsis: false,
        }))
    }

    /// The barcode element (item 29, 2).
    ///
    /// Koha: `C4::Patroncards::Patroncard::draw_barcode`
    fn barcode(&mut self, at: &Node) -> Result<BarcodeElement, CardLayoutLeftOut> {
        let code = at.attribute("type");
        let symbology = match code {
            Some(code @ ("COOP2OF5" | "INDUSTRIAL2OF5")) => {
                self.read.two_of_five.push((self.id, code.to_owned()));
                Symbology::Code39
            }
            code => code
                .and_then(Symbology::from_code)
                .ok_or_else(|| CardLayoutLeftOut::Symbology(code.map(str::to_owned)))?,
        };
        if symbology == Symbology::Ean13 {
            self.read.ean13.push(self.id);
        }
        // Koha reads an empty or zero scale as its default (`|| 0.8`, `|| 0.01`).
        let scale = |name, default| {
            at.attribute(name)
                .filter(|written| truthy(Some(written)))
                .unwrap_or(default)
        };
        let width_scale = scale("width_scale", "0.8");
        let height_scale = scale("height_scale", "0.01");
        let width = scaled(width_scale, 1_000).ok_or(CardLayoutLeftOut::Number("width_scale"))?;
        let bar_height =
            scaled(height_scale, 20_000).ok_or(CardLayoutLeftOut::Number("height_scale"))?;
        // The bars start 29 units of `height_scale` × the card's height above `lly`.
        let above = self
            .height
            .checked_mul(29)
            .and_then(|block| times(block, height_scale))
            .ok_or(CardLayoutLeftOut::Number("height_scale"))?;
        let up = self
            .length(at.attribute("lly"), "lly")?
            .checked_add(above)
            .ok_or(CardLayoutLeftOut::Number("lly"))?;
        Ok(BarcodeElement {
            position: Position {
                across: self.length(at.attribute("llx"), "llx")?,
                down: down_from_top(self.height, up),
            },
            symbology,
            width,
            bar_height,
            number: truthy(at.attribute("text_print")),
        })
    }

    /// One image element (item 29, 3); `None` when it is left out.
    ///
    /// Koha: `C4::Patroncards::Patroncard::draw_image`
    fn image(
        &mut self,
        at: &Node,
        brought: &BTreeMap<String, u64>,
    ) -> Result<Option<ImageElement>, CardLayoutLeftOut> {
        let source = at.child("data_source");
        let name = source.and_then(|source| source.attribute("image_name"));
        let image = match source.and_then(|source| source.attribute("image_source")) {
            Some("none") => return Ok(None),
            Some("creator_images") => brought.get(&name_key(name.unwrap_or_default())),
            Some("patronimages") => {
                self.read
                    .images
                    .push((self.id, CardImageLeftOut::PatronPhoto));
                return Ok(None);
            }
            other => {
                let other = other.map(str::to_owned);
                self.read
                    .images
                    .push((self.id, CardImageLeftOut::UnknownSource(other)));
                return Ok(None);
            }
        };
        let Some(image) = image else {
            let name = name.map(str::to_owned);
            self.read
                .images
                .push((self.id, CardImageLeftOut::NotBrought(name)));
            return Ok(None);
        };
        // Koha draws the image `ceil(Dx)` points tall.
        let points = at
            .attribute("Dx")
            .map_or(Some(0), ceiling)
            .ok_or(CardLayoutLeftOut::Number("Dx"))?;
        let height = KohaUnit::Point
            .length(&points.to_string())
            .ok_or(CardLayoutLeftOut::Number("Dx"))?;
        let up = self
            .length(at.attribute("Ty"), "Ty")?
            .checked_add(height)
            .ok_or(CardLayoutLeftOut::Number("Ty"))?;
        Ok(Some(ImageElement {
            position: Position {
                across: self.length(at.attribute("Tx"), "Tx")?,
                down: down_from_top(self.height, up),
            },
            // The Koha number; the writer puts the library image (see `KohaCardDesign`).
            image: i64::try_from(*image).unwrap_or(i64::MAX),
            height,
        }))
    }
}

/// A decimal rounded up to a whole number, as Perl's `ceil`.
fn ceiling(text: &str) -> Option<i64> {
    let (mantissa, exponent) = decimal(text)?;
    let power = 10_i128.checked_pow(exponent.unsigned_abs())?;
    let whole = if exponent >= 0 {
        mantissa.checked_mul(power)?
    } else {
        let quotient = mantissa.div_euclid(power);
        if mantissa.rem_euclid(power) == 0 {
            quotient
        } else {
            quotient + 1
        }
    };
    i64::try_from(whole).ok()
}

/// How Koha's database compares image names: ignoring case and trailing spaces.
fn name_key(name: &str) -> String {
    name.trim_end().to_lowercase()
}

/// The images of a layout, in Koha's order of their keys (`image_1`, `image_2`).
/// `XMLout` writes each as an `images` element named by a `name` attribute; an `images`
/// element without one holds them as child elements.
fn layout_images(root: &Node) -> Vec<&Node> {
    let mut images: Vec<(&str, &Node)> = Vec::new();
    for node in root.children_named("images") {
        if let Some(key) = node.attribute("name") {
            images.push((key, node));
        } else {
            images.extend(
                node.children
                    .iter()
                    .map(|child| (child.name.as_str(), child)),
            );
        }
    }
    images.sort_by_key(|(key, _)| *key);
    images.into_iter().map(|(_, node)| node).collect()
}

/// The layout's design, or why it is left out; what it loses on the way goes to `read`.
fn layout_design(
    row: &KohaCardLayoutRow,
    height: Length,
    brought: &BTreeMap<String, u64>,
    read: &mut CardLayoutsRead,
) -> Result<CardDesign, CardLayoutLeftOut> {
    let root = row
        .xml
        .as_deref()
        .and_then(xml::parse)
        .ok_or(CardLayoutLeftOut::Unreadable)?;
    let unit = root.attribute("units").and_then(KohaUnit::from_code);
    if unit.is_none() {
        read.points.push(row.id);
    }
    let mut reading = Reading {
        id: row.id,
        unit: unit.unwrap_or(KohaUnit::Point),
        height,
        read,
    };
    let mut elements = Vec::new();
    if let Some(barcode) = root.child("barcode") {
        elements.push(CardElement::Barcode(reading.barcode(barcode)?));
    }
    for image in layout_images(&root) {
        if let Some(image) = reading.image(image, brought)? {
            elements.push(CardElement::Image(image));
        }
    }
    // Koha keeps each text line followed by an element of its attributes.
    let texts: Vec<&Node> = root.children_named("text").collect();
    for pair in texts.chunks(2) {
        if let [line, at] = pair
            && let Some(text) = reading.text(&line.text, at)?
        {
            elements.push(CardElement::Text(text));
        }
    }
    let unit = reading.unit;
    let design = CardDesign {
        side: if root.attribute("page_side") == Some("B") {
            Side::Back
        } else {
            Side::Front
        },
        outlines: truthy(root.attribute("guide_box")),
        grid: truthy(root.attribute("guide_grid")),
        unit: unit.shown(),
        date_language: DateLanguage::Printer,
        elements,
    };
    let refusals = design.refusals();
    if refusals.is_empty() {
        Ok(design)
    } else {
        Err(CardLayoutLeftOut::Design(refusals))
    }
}

impl KohaPlan {
    /// The images that come, checked as an upload is, and what was left out (item 28).
    #[must_use]
    pub fn library_images(&self) -> (Vec<KohaImage>, ImagesRead) {
        let mut read = ImagesRead::default();
        let mut images = Vec::new();
        for row in &self.library_images {
            let reason = if images.len() == MAX_LIBRARY_IMAGES {
                ImageLeftOut::TooMany
            } else {
                match ImageFile::read(row.file.clone()) {
                    Ok(file) => {
                        let name = row_name(row.name.as_deref(), "image", row.id, &mut read.named);
                        images.push(KohaImage {
                            koha_id: row.id,
                            name,
                            file,
                        });
                        continue;
                    }
                    Err(problem) => ImageLeftOut::File(problem),
                }
            };
            read.left.push(ImageLeftOutRow {
                koha_id: row.id,
                name: row.name.clone(),
                reason,
            });
        }
        (images, read)
    }

    /// The card layouts that come, fitted to the rules of card designs, and what was
    /// fitted, changed or left out (item 29). `sheets` are the Koha templates that come,
    /// by Koha number, and `images` the Koha images that come.
    #[must_use]
    pub fn card_designs(
        &self,
        sheets: &[KohaSheet],
        images: &[KohaImage],
    ) -> (Vec<KohaCardDesign>, CardLayoutsRead) {
        let sheet = sheets
            .iter()
            .filter(|sheet| sheet.kind == SheetKind::Cards)
            .min_by_key(|sheet| sheet.koha_id);
        let height = sheet.map_or(ID1_HEIGHT, |sheet| sheet.sheet.geometry().label_height);
        let mut brought = BTreeMap::new();
        for image in images {
            let row = self
                .library_images
                .iter()
                .find(|row| row.id == image.koha_id);
            if let Some(name) = row.and_then(|row| row.name.as_deref()) {
                // The first image of a name wins, as Koha's query takes one row.
                brought.entry(name_key(name)).or_insert(image.koha_id);
            }
        }
        let mut read = CardLayoutsRead::default();
        let mut designs = Vec::new();
        for row in &self.card_layouts {
            match layout_design(row, height, &brought, &mut read) {
                Ok(design) => designs.push(KohaCardDesign {
                    koha_id: row.id,
                    name: row_name(row.name.as_deref(), "layout", row.id, &mut read.named),
                    design,
                    sheet: sheet.map(|sheet| sheet.koha_id),
                }),
                Err(reason) => read.left.push(CardLayoutLeftOutRow {
                    koha_id: row.id,
                    name: row.name.clone(),
                    reason,
                }),
            }
        }
        (designs, read)
    }
}

#[cfg(test)]
mod tests;
