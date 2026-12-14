// SPDX-License-Identifier: GPL-3.0-or-later
//! The card design form as posted (docs/specs/circulation/patron-cards.md, items 11 to 18
//! and 26). Element buttons work on what was typed, so a value that does not read yet
//! survives a move or a removal; lengths are read in the unit they were typed in and
//! written again in the display unit.

use std::collections::BTreeMap;

use elzevir_app::print_settings::{CardDesignFields, SheetId, StoredCardDesign};
use elzevir_domain::card_design::{
    BarcodeElement, CardDesign, CardElement, CardLanguage, CardPart, DateLanguage, ElementKind,
    ImageElement, MAX_BARCODES, MAX_ELEMENTS, MAX_IMAGES, MAX_PARTS, MAX_QR_CODES, MAX_TEXTS,
    Position, QrElement, Side, TextElement,
};
use elzevir_domain::label_design::{FontFamily, Style};
use elzevir_domain::length::{Length, LengthUnit};
use elzevir_domain::symbology::Symbology;

use crate::label_design_form::{ACROSS, across_code, font_code, style_code};

/// The form codes of the parts read from the patron (item 14), in the order offered.
const PART_CODES: [(&str, CardPart); 8] = [
    ("full-name", CardPart::FullName),
    ("given-name", CardPart::GivenName),
    ("surname", CardPart::Surname),
    ("card-number", CardPart::CardNumber),
    ("category", CardPart::Category),
    ("home-branch", CardPart::HomeBranch),
    ("enrolled-on", CardPart::EnrolledOn),
    ("expires-on", CardPart::ExpiresOn),
];

/// The code of the fixed text part.
pub(crate) const FIXED: &str = "fixed";

/// The prefix of an additional field's code, followed by its number.
const FIELD: &str = "field-";

/// The codes of the parts read from the patron, in the order offered.
pub(crate) fn part_codes() -> impl Iterator<Item = &'static str> {
    PART_CODES.into_iter().map(|(code, _)| code)
}

/// The form code of an additional field.
pub(crate) fn field_code(field: i64) -> String {
    format!("{FIELD}{field}")
}

/// A part's form code and, for a fixed text, its text.
fn part_code(part: &CardPart) -> (String, String) {
    match part {
        CardPart::FixedText(text) => (FIXED.to_owned(), text.clone()),
        CardPart::AdditionalField(field) => (field_code(*field), String::new()),
        read => PART_CODES
            .into_iter()
            .find(|(_, each)| each == read)
            .map_or((FIXED.to_owned(), String::new()), |(code, _)| {
                (code.to_owned(), String::new())
            }),
    }
}

/// The part a code names; `None` for a code no page sends.
fn part_of(code: &str, text: &str) -> Option<CardPart> {
    if code == FIXED {
        return Some(CardPart::FixedText(text.trim().to_owned()));
    }
    if let Some(number) = code.strip_prefix(FIELD) {
        return number.parse().ok().map(CardPart::AdditionalField);
    }
    PART_CODES
        .into_iter()
        .find(|(each, _)| *each == code)
        .map(|(_, part)| part)
}

/// The form code of an element kind.
pub(crate) const fn kind_code(kind: ElementKind) -> &'static str {
    match kind {
        ElementKind::Text => "text",
        ElementKind::Barcode => "barcode",
        ElementKind::Image => "image",
        ElementKind::Qr => "qr",
    }
}

/// The element kinds, in the order the form offers them, with their most.
pub(crate) const KINDS: [(ElementKind, usize); 4] = [
    (ElementKind::Text, MAX_TEXTS),
    (ElementKind::Barcode, MAX_BARCODES),
    (ElementKind::Image, MAX_IMAGES),
    (ElementKind::Qr, MAX_QR_CODES),
];

/// The form code of a side.
pub(crate) const fn side_code(side: Side) -> &'static str {
    match side {
        Side::Front => "front",
        Side::Back => "back",
    }
}

/// The date languages, in the order the form offers them, with their codes (item 11.4).
pub(crate) const DATE_LANGUAGES: [(&str, DateLanguage); 3] = [
    ("printer", DateLanguage::Printer),
    ("en", DateLanguage::Fixed(CardLanguage::English)),
    ("pt-BR", DateLanguage::Fixed(CardLanguage::PortugueseBrazil)),
];

fn date_language_code(language: DateLanguage) -> &'static str {
    DATE_LANGUAGES
        .into_iter()
        .find(|(_, each)| *each == language)
        .map_or("printer", |(code, _)| code)
}

/// One element as posted: the settings of every kind, of which its kind's are read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct PostedElement {
    pub(crate) kind: String,
    pub(crate) across: String,
    pub(crate) down: String,
    pub(crate) parts: [String; MAX_PARTS],
    pub(crate) texts: [String; MAX_PARTS],
    pub(crate) font: String,
    pub(crate) style: String,
    pub(crate) size: String,
    pub(crate) line_spacing: String,
    pub(crate) width: String,
    pub(crate) align: String,
    pub(crate) lines: String,
    pub(crate) ellipsis: bool,
    pub(crate) symbology: String,
    pub(crate) barcode_width: String,
    pub(crate) bar_height: String,
    pub(crate) number: bool,
    pub(crate) image: String,
    pub(crate) height: String,
    pub(crate) qr_size: String,
}

/// How lengths are written: the unit and the decimal separator.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Writing {
    pub(crate) unit: LengthUnit,
    pub(crate) separator: char,
}

impl Writing {
    fn length(self, length: Length) -> String {
        length.format(self.unit, self.separator)
    }
}

impl PostedElement {
    /// A new element of `kind` (item 26): a text with no part chosen yet, the barcode of a
    /// new design, an image not chosen yet, or a 20 mm QR code of the card number, 3 mm in
    /// from the card's corner.
    pub(crate) fn blank(kind: ElementKind, writing: Writing) -> Self {
        let corner = Position::micrometres(3_000, 3_000);
        let element = match kind {
            ElementKind::Text => CardElement::Text(TextElement {
                parts: Vec::new(),
                position: Position::micrometres(3_000, 6_000),
                ..elzevir_domain::card_design::text(CardPart::FullName, 10, corner)
            }),
            ElementKind::Barcode => CardElement::Barcode(BarcodeElement {
                position: corner,
                symbology: Symbology::Code39,
                width: 800,
                bar_height: 200,
                number: true,
            }),
            ElementKind::Image => CardElement::Image(ImageElement {
                position: corner,
                image: 0,
                height: Length::from_millimetres(10),
            }),
            ElementKind::Qr => CardElement::Qr(QrElement {
                position: corner,
                parts: vec![CardPart::CardNumber],
                size: Length::from_millimetres(20),
            }),
        };
        let mut posted = Self::of(&element, writing);
        posted.image.clear();
        posted
    }

    /// The form of `element`, its lengths written as `writing` says.
    pub(crate) fn of(element: &CardElement, writing: Writing) -> Self {
        let position = element.position();
        let base = Self {
            across: writing.length(position.across),
            down: writing.length(position.down),
            ..Self::default()
        };
        match element {
            CardElement::Text(text) => {
                let (parts, texts) = slots(&text.parts);
                Self {
                    kind: kind_code(ElementKind::Text).to_owned(),
                    parts,
                    texts,
                    font: font_code(text.font).to_owned(),
                    style: style_code(text.style).to_owned(),
                    size: text.size.to_string(),
                    line_spacing: text.line_spacing.to_string(),
                    width: text
                        .width
                        .map(|width| writing.length(width))
                        .unwrap_or_default(),
                    align: across_code(text.align).to_owned(),
                    lines: text.most_lines.to_string(),
                    ellipsis: text.ellipsis,
                    ..base
                }
            }
            CardElement::Barcode(barcode) => Self {
                kind: kind_code(ElementKind::Barcode).to_owned(),
                symbology: barcode.symbology.code().to_owned(),
                barcode_width: barcode.width.to_string(),
                bar_height: barcode.bar_height.to_string(),
                number: barcode.number,
                ..base
            },
            CardElement::Image(image) => Self {
                kind: kind_code(ElementKind::Image).to_owned(),
                image: image.image.to_string(),
                height: writing.length(image.height),
                ..base
            },
            CardElement::Qr(qr) => {
                let (parts, texts) = slots(&qr.parts);
                Self {
                    kind: kind_code(ElementKind::Qr).to_owned(),
                    parts,
                    texts,
                    qr_size: writing.length(qr.size),
                    ..base
                }
            }
        }
    }

    /// The parts posted, in their slots; `None` for a code no page sends.
    fn posted_parts(&self) -> Option<Vec<CardPart>> {
        let mut parts = Vec::new();
        for (code, text) in self.parts.iter().zip(&self.texts) {
            if !code.is_empty() {
                parts.push(part_of(code, text)?);
            }
        }
        Some(parts)
    }

    /// The element kind posted; `None` for a kind no page sends.
    pub(crate) fn kind(&self) -> Option<ElementKind> {
        KINDS
            .into_iter()
            .map(|(kind, _)| kind)
            .find(|kind| kind_code(*kind) == self.kind)
    }

    /// The element, `None` for a code no page sends; the fields of element `index` that do
    /// not read are added to `bad` as `element-N-field`.
    fn element(
        &self,
        index: usize,
        typed_in: LengthUnit,
        bad: &mut Vec<String>,
    ) -> Option<CardElement> {
        let mut reader = Reader {
            index,
            typed_in,
            bad,
        };
        let position = Position {
            across: reader.length("across", &self.across),
            down: reader.length("down", &self.down),
        };
        Some(match self.kind()? {
            ElementKind::Text => CardElement::Text(TextElement {
                position,
                parts: self.posted_parts()?,
                font: FontFamily::ALL
                    .into_iter()
                    .find(|font| font_code(*font) == self.font)?,
                style: Style::ALL
                    .into_iter()
                    .find(|style| style_code(*style) == self.style)?,
                size: reader.number("size", &self.size),
                line_spacing: reader.number("line_spacing", &self.line_spacing),
                width: if self.width.trim().is_empty() {
                    None
                } else {
                    Some(reader.length("width", &self.width))
                },
                align: ACROSS
                    .into_iter()
                    .find(|each| across_code(*each) == self.align)?,
                most_lines: reader.number("lines", &self.lines),
                ellipsis: self.ellipsis,
            }),
            ElementKind::Barcode => CardElement::Barcode(BarcodeElement {
                position,
                symbology: Symbology::from_code(&self.symbology)?,
                width: reader.number("barcode_width", &self.barcode_width),
                bar_height: reader.number("bar_height", &self.bar_height),
                number: self.number,
            }),
            ElementKind::Image => CardElement::Image(ImageElement {
                position,
                image: reader.number("image", &self.image),
                height: reader.length("height", &self.height),
            }),
            ElementKind::Qr => CardElement::Qr(QrElement {
                position,
                parts: self.posted_parts()?,
                size: reader.length("qr_size", &self.qr_size),
            }),
        })
    }
}

/// The form slots of `parts`: each part's code and, for a fixed text, its text.
fn slots(parts: &[CardPart]) -> ([String; MAX_PARTS], [String; MAX_PARTS]) {
    let mut codes: [String; MAX_PARTS] = Default::default();
    let mut texts: [String; MAX_PARTS] = Default::default();
    for ((slot, typed), part) in codes.iter_mut().zip(texts.iter_mut()).zip(parts) {
        (*slot, *typed) = part_code(part);
    }
    (codes, texts)
}

/// Reads one element's typed values, naming those that do not read.
struct Reader<'a> {
    index: usize,
    typed_in: LengthUnit,
    bad: &'a mut Vec<String>,
}

impl Reader<'_> {
    fn mark(&mut self, field: &str) {
        self.bad.push(format!("element-{}-{field}", self.index));
    }

    fn length(&mut self, field: &str, text: &str) -> Length {
        Length::parse(text, self.typed_in).unwrap_or_else(|_| {
            self.mark(field);
            Length::ZERO
        })
    }

    fn number<N: std::str::FromStr + Default>(&mut self, field: &str, text: &str) -> N {
        text.trim().parse().unwrap_or_else(|_| {
            self.mark(field);
            N::default()
        })
    }
}

/// The card design form as posted (items 11 and 26).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Posted {
    pub(crate) csrf: String,
    pub(crate) row_version: Option<i64>,
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) sheet: String,
    pub(crate) side: String,
    pub(crate) outlines: bool,
    pub(crate) grid: bool,
    pub(crate) unit: String,
    pub(crate) typed_in: String,
    pub(crate) date_language: String,
    pub(crate) elements: Vec<PostedElement>,
    pub(crate) preview_sheet: String,
    pub(crate) action: Option<String>,
}

/// What a form describes, or the fields that do not read (an element's as
/// `element-N-field`).
pub(crate) type Read = Result<CardDesignFields, Vec<String>>;

impl Posted {
    /// The form of `design`, its lengths written with `separator`.
    pub(crate) fn of_design(design: &CardDesign, separator: char) -> Self {
        let writing = Writing {
            unit: design.unit,
            separator,
        };
        Self {
            side: side_code(design.side).to_owned(),
            outlines: design.outlines,
            grid: design.grid,
            unit: design.unit.code().to_owned(),
            typed_in: design.unit.code().to_owned(),
            date_language: date_language_code(design.date_language).to_owned(),
            elements: design
                .elements
                .iter()
                .map(|element| PostedElement::of(element, writing))
                .collect(),
            ..Self::default()
        }
    }

    /// The form of a stored design.
    pub(crate) fn of(stored: &StoredCardDesign, separator: char) -> Self {
        let fields = &stored.fields;
        Self {
            row_version: Some(stored.row_version),
            name: fields.name.clone().unwrap_or_default(),
            description: fields.description.clone().unwrap_or_default(),
            sheet: fields.sheet.map(|id| id.0.to_string()).unwrap_or_default(),
            ..Self::of_design(&fields.design, separator)
        }
    }

    /// The form from its fields in the order posted; `None` for a field no page sends,
    /// such as an element beyond the most a design has.
    pub(crate) fn from_pairs(pairs: Vec<(String, String)>) -> Option<Self> {
        let mut posted = Self::default();
        let mut elements: BTreeMap<usize, PostedElement> = BTreeMap::new();
        for (key, value) in pairs {
            if let Some(rest) = key.strip_prefix("element-") {
                let (index, field) = rest.split_once('-').unwrap_or((rest, ""));
                let index: usize = index.parse().ok()?;
                if index >= MAX_ELEMENTS {
                    return None;
                }
                element_field(elements.entry(index).or_default(), field, value)?;
                continue;
            }
            let field = match key.as_str() {
                "row_version" => {
                    posted.row_version = Some(value.parse().ok()?);
                    continue;
                }
                "outlines" => {
                    posted.outlines = true;
                    continue;
                }
                "grid" => {
                    posted.grid = true;
                    continue;
                }
                "action" => {
                    posted.action = Some(value);
                    continue;
                }
                "csrf" => &mut posted.csrf,
                "name" => &mut posted.name,
                "description" => &mut posted.description,
                "sheet" => &mut posted.sheet,
                "side" => &mut posted.side,
                "unit" => &mut posted.unit,
                "typed_in" => &mut posted.typed_in,
                "date_language" => &mut posted.date_language,
                "preview_sheet" => &mut posted.preview_sheet,
                _ => continue,
            };
            *field = value;
        }
        posted.elements = elements.into_values().collect();
        Some(posted)
    }

    /// The display unit and the unit the lengths were typed in (item 11); `None` for a
    /// unit no page sends.
    pub(crate) fn units(&self) -> Option<(LengthUnit, LengthUnit)> {
        let unit = LengthUnit::from_code(&self.unit)?;
        let typed_in = if self.typed_in.is_empty() {
            unit
        } else {
            LengthUnit::from_code(&self.typed_in)?
        };
        Some((unit, typed_in))
    }

    /// The fields the form describes, or the fields that do not read; `None` for a code
    /// no page sends.
    pub(crate) fn fields(&self) -> Option<Read> {
        let sheet = if self.sheet.is_empty() {
            None
        } else {
            Some(SheetId(self.sheet.parse().ok()?))
        };
        let (unit, typed_in) = self.units()?;
        let side = [Side::Front, Side::Back]
            .into_iter()
            .find(|side| side_code(*side) == self.side)?;
        let date_language = DATE_LANGUAGES
            .into_iter()
            .find(|(code, _)| *code == self.date_language)
            .map(|(_, language)| language)?;
        let mut bad = Vec::new();
        let mut elements = Vec::with_capacity(self.elements.len());
        for (index, posted) in self.elements.iter().enumerate() {
            elements.push(posted.element(index, typed_in, &mut bad)?);
        }
        if !bad.is_empty() {
            return Some(Err(bad));
        }
        Some(Ok(CardDesignFields {
            name: Some(self.name.clone()),
            description: Some(self.description.clone()),
            sheet,
            design: CardDesign {
                side,
                outlines: self.outlines,
                grid: self.grid,
                unit,
                date_language,
                elements,
            },
        }))
    }

    /// The form written again in its display unit, once every length reads: a page after
    /// a change of unit shows the lengths converted (item 26). A form that does not read
    /// stays as typed.
    pub(crate) fn converted(&self, separator: char) -> Self {
        let Some((unit, typed_in)) = self.units() else {
            return self.clone();
        };
        let writing = Writing { unit, separator };
        let mut elements = Vec::with_capacity(self.elements.len());
        for (index, posted) in self.elements.iter().enumerate() {
            let mut bad = Vec::new();
            let converted = posted
                .element(index, typed_in, &mut bad)
                .filter(|_| bad.is_empty())
                .map(|element| PostedElement::of(&element, writing));
            let Some(converted) = converted else {
                return self.clone();
            };
            // Only the lengths are written again; every other value stays as typed.
            elements.push(PostedElement {
                across: converted.across,
                down: converted.down,
                width: converted.width,
                height: if posted.kind() == Some(ElementKind::Image) {
                    converted.height
                } else {
                    posted.height.clone()
                },
                qr_size: if posted.kind() == Some(ElementKind::Qr) {
                    converted.qr_size
                } else {
                    posted.qr_size.clone()
                },
                ..posted.clone()
            });
        }
        Self {
            typed_in: unit.code().to_owned(),
            elements,
            ..self.clone()
        }
    }

    /// How many elements of `kind` the form has.
    pub(crate) fn count(&self, kind: ElementKind) -> usize {
        self.elements
            .iter()
            .filter(|element| element.kind() == Some(kind))
            .count()
    }

    /// Whether another element of `kind` may be added (item 12).
    pub(crate) fn can_add(&self, kind: ElementKind) -> bool {
        let most = KINDS
            .into_iter()
            .find(|(each, _)| *each == kind)
            .map_or(0, |(_, most)| most);
        self.elements.len() < MAX_ELEMENTS && self.count(kind) < most
    }

    /// The form after an element button (item 26): `add-KIND`, `remove-N`, `up-N` or
    /// `down-N`; `None` for an action that is none of them or not allowed.
    pub(crate) fn rearranged(&self, action: &str, separator: char) -> Option<Self> {
        let mut elements = self.elements.clone();
        let (verb, rest) = action.split_once('-')?;
        if verb == "add" {
            let (kind, _) = KINDS
                .into_iter()
                .find(|(kind, _)| kind_code(*kind) == rest)?;
            if !self.can_add(kind) {
                return None;
            }
            let (_, typed_in) = self.units()?;
            elements.push(PostedElement::blank(
                kind,
                Writing {
                    unit: typed_in,
                    separator,
                },
            ));
        } else {
            let index: usize = rest.parse().ok()?;
            if index >= elements.len() {
                return None;
            }
            match verb {
                "remove" => {
                    elements.remove(index);
                }
                "up" if index > 0 => elements.swap(index - 1, index),
                "down" if index + 1 < elements.len() => elements.swap(index, index + 1),
                _ => return None,
            }
        }
        Some(Self {
            elements,
            ..self.clone()
        })
    }
}

/// Sets one field of a posted element; `None` for a field no page sends.
fn element_field(element: &mut PostedElement, field: &str, value: String) -> Option<()> {
    let slot = |prefix: &str| -> Option<usize> {
        let index = field.strip_prefix(prefix)?.parse().ok()?;
        (index < MAX_PARTS).then_some(index)
    };
    let text = match field {
        "" => return Some(()),
        "ellipsis" => {
            element.ellipsis = true;
            return Some(());
        }
        "number" => {
            element.number = true;
            return Some(());
        }
        "kind" => &mut element.kind,
        "across" => &mut element.across,
        "down" => &mut element.down,
        "font" => &mut element.font,
        "style" => &mut element.style,
        "size" => &mut element.size,
        "line_spacing" => &mut element.line_spacing,
        "width" => &mut element.width,
        "align" => &mut element.align,
        "lines" => &mut element.lines,
        "symbology" => &mut element.symbology,
        "barcode_width" => &mut element.barcode_width,
        "bar_height" => &mut element.bar_height,
        "image" => &mut element.image,
        "height" => &mut element.height,
        "qr_size" => &mut element.qr_size,
        _ => {
            if let Some(index) = slot("part-") {
                element.parts.get_mut(index)?
            } else {
                element.texts.get_mut(slot("text-")?)?
            }
        }
    };
    *text = value;
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    fn read(posted: &Posted) -> CardDesign {
        let Some(Ok(fields)) = posted.fields() else {
            panic!("expected fields")
        };
        fields.design
    }

    #[test]
    fn a_design_reads_back_from_its_own_form() {
        let mut fixed = CardDesign::new_default();
        fixed.unit = LengthUnit::Point;
        fixed.date_language = DateLanguage::Fixed(CardLanguage::English);
        fixed.elements.push(CardElement::Text(TextElement {
            parts: vec![
                CardPart::FixedText("Válido até".to_owned()),
                CardPart::ExpiresOn,
                CardPart::AdditionalField(4),
            ],
            ..elzevir_domain::card_design::text(
                CardPart::Surname,
                9,
                Position::micrometres(1_234, 50_000),
            )
        }));
        fixed.elements.push(CardElement::Image(ImageElement {
            position: Position::micrometres(60_000, 2_000),
            image: 3,
            height: Length::from_micrometres(12_700),
        }));
        for design in [CardDesign::new_default(), CardDesign::factory_card(), fixed] {
            for separator in ['.', ','] {
                let posted = Posted::of_design(&design, separator);
                assert_eq!(read(&posted), design, "{separator}");
            }
        }
    }

    #[test]
    fn elements_come_in_index_order_with_their_kinds() {
        let posted = Posted::from_pairs(pairs(&[
            ("side", "back"),
            ("unit", "cm"),
            ("date_language", "pt-BR"),
            ("grid", "1"),
            ("element-1-kind", "image"),
            ("element-1-across", "1,5"),
            ("element-1-down", "0"),
            ("element-1-image", "9"),
            ("element-1-height", "2"),
            ("element-0-kind", "barcode"),
            ("element-0-across", "0.3"),
            ("element-0-down", "4"),
            ("element-0-symbology", "CODE39"),
            ("element-0-barcode_width", "700"),
            ("element-0-bar_height", "150"),
        ]))
        .unwrap();
        let design = read(&posted);
        assert_eq!(design.side, Side::Back);
        assert!(design.grid && !design.outlines);
        assert_eq!(
            design.elements,
            [
                CardElement::Barcode(BarcodeElement {
                    position: Position::micrometres(3_000, 40_000),
                    symbology: Symbology::Code39,
                    width: 700,
                    bar_height: 150,
                    number: false,
                }),
                CardElement::Image(ImageElement {
                    position: Position::micrometres(15_000, 0),
                    image: 9,
                    height: Length::from_millimetres(20),
                }),
            ]
        );
    }

    #[test]
    fn fields_no_page_sends_are_refused() {
        for list in [
            [("element-20-kind", "text")],
            [("element-x-kind", "text")],
            [("element-0-part-6", "surname")],
            [("element-0-colour", "red")],
            [("row_version", "new")],
        ] {
            assert_eq!(Posted::from_pairs(pairs(&list)), None, "{list:?}");
        }
        let mut posted = Posted::of_design(&CardDesign::new_default(), '.');
        posted.elements[0].parts[1] = "cpf".to_owned();
        assert_eq!(posted.fields(), None);
        let mut posted = Posted::of_design(&CardDesign::new_default(), '.');
        posted.elements[2].kind = "photo".to_owned();
        assert_eq!(posted.fields(), None);
    }

    #[test]
    fn values_that_do_not_read_are_named() {
        let mut posted = Posted::of_design(&CardDesign::new_default(), '.');
        posted.elements[0].size = "dez".to_owned();
        posted.elements[1].down = "11 mm".to_owned();
        posted.elements[2].bar_height = "0,2".to_owned();
        posted.elements.push(PostedElement::blank(
            ElementKind::Image,
            Writing {
                unit: LengthUnit::Millimetre,
                separator: '.',
            },
        ));
        assert_eq!(
            posted.fields(),
            Some(Err(vec![
                "element-0-size".to_owned(),
                "element-1-down".to_owned(),
                "element-2-bar_height".to_owned(),
                "element-3-image".to_owned(),
            ]))
        );
    }

    #[test]
    fn a_change_of_unit_converts_the_lengths_shown() {
        let mut posted = Posted::of_design(&CardDesign::factory_card(), ',');
        posted.unit = "cm".to_owned();
        let converted = posted.converted(',');
        assert_eq!(converted.typed_in, "cm");
        assert_eq!(converted.elements[0].across, "0,4");
        assert_eq!(converted.elements[0].width, "7,76");
        assert_eq!(converted.elements[0].size, "8");
        assert_eq!(read(&converted), read(&posted));
        // A form with a length that does not read stays as typed.
        posted.elements[1].down = "x".to_owned();
        assert_eq!(posted.converted(','), posted);
    }

    #[test]
    fn element_buttons_move_remove_and_add_within_the_limits() {
        let posted = Posted::of_design(&CardDesign::new_default(), '.');
        let down = posted.rearranged("down-0", '.').unwrap();
        assert_eq!(down.elements[1], posted.elements[0]);
        assert_eq!(down.rearranged("up-1", '.').unwrap(), posted);
        assert_eq!(
            posted.rearranged("remove-2", '.').unwrap().elements.len(),
            2
        );
        let added = posted.rearranged("add-image", '.').unwrap();
        assert_eq!(added.elements[3].kind(), Some(ElementKind::Image));
        assert_eq!(added.elements[3].image, "");
        for action in [
            "up-0",
            "down-2",
            "remove-3",
            "add-barcode",
            "add-photo",
            "left-1",
        ] {
            assert_eq!(posted.rearranged(action, '.'), None, "{action}");
        }
        let mut full = posted;
        while full.can_add(ElementKind::Text) {
            full = full.rearranged("add-text", '.').unwrap();
        }
        assert_eq!(full.count(ElementKind::Text), MAX_TEXTS);
        assert_eq!(full.rearranged("add-text", '.'), None);
    }
}
