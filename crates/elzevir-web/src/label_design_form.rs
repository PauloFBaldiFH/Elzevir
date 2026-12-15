// SPDX-License-Identifier: GPL-3.0-or-later
//! The label design form as posted, and the form a page shows (docs/specs/catalog/labels.md,
//! items 32 to 35 and 49). Element buttons work on what was typed, so a value that does not
//! read yet survives a move or a removal.

use std::collections::BTreeMap;

use elzevir_app::print_settings::{DesignFields, SheetId, StoredDesign};
use elzevir_domain::label_design::{
    Across, Arrangement, CallNumberSplit, Design, DesignNumber, Down, Element, FontFamily,
    MAX_ELEMENTS, MAX_PARTS, Part, Style,
};
use elzevir_domain::symbology::Symbology;
use elzevir_web_templates::I18n;

/// The form field of each part, and of the fixed text (item 34).
const PART_CODES: [(&str, Option<Part>); 24] = [
    ("title", Some(Part::Title)),
    ("subtitle", Some(Part::Subtitle)),
    ("main-contributor", Some(Part::MainContributor)),
    ("contributor-dates", Some(Part::ContributorDates)),
    ("call-number", Some(Part::CallNumber)),
    ("branch", Some(Part::Branch)),
    ("series-title", Some(Part::SeriesTitle)),
    ("series-numbering", Some(Part::SeriesNumbering)),
    ("place-of-publication", Some(Part::PlaceOfPublication)),
    ("publisher", Some(Part::Publisher)),
    ("date-of-publication", Some(Part::DateOfPublication)),
    ("extent", Some(Part::Extent)),
    ("other-physical-details", Some(Part::OtherPhysicalDetails)),
    ("dimensions", Some(Part::Dimensions)),
    ("isbn", Some(Part::Isbn)),
    ("issn", Some(Part::Issn)),
    ("subject", Some(Part::Subject)),
    ("item-type", Some(Part::ItemType)),
    ("location", Some(Part::Location)),
    ("collection", Some(Part::Collection)),
    ("copy-number", Some(Part::CopyNumber)),
    ("accession-number", Some(Part::AccessionNumber)),
    ("barcode", Some(Part::Barcode)),
    (FIXED, None),
];

/// The code of the fixed text part.
const FIXED: &str = "fixed";

/// The codes of the part slots offered, in order.
pub(crate) fn part_codes() -> impl Iterator<Item = &'static str> {
    PART_CODES.into_iter().map(|(code, _)| code)
}

/// The parts read from the catalog with their form codes.
pub(crate) fn read_parts() -> impl Iterator<Item = (&'static str, Part)> {
    PART_CODES
        .into_iter()
        .filter_map(|(code, part)| Some((code, part?)))
}

/// A part's form code and, for a fixed text, its text.
fn part_code(part: &Part) -> (&'static str, String) {
    match part {
        Part::FixedText(text) => (FIXED, text.clone()),
        read => PART_CODES
            .into_iter()
            .find(|(_, each)| each.as_ref() == Some(read))
            .map_or((FIXED, String::new()), |(code, _)| (code, String::new())),
    }
}

pub(crate) const fn font_code(font: FontFamily) -> &'static str {
    match font {
        FontFamily::Serif => "serif",
        FontFamily::Sans => "sans",
        FontFamily::Mono => "mono",
        FontFamily::DejaVuSansMono => "dejavu-sans-mono",
    }
}

pub(crate) const fn style_code(style: Style) -> &'static str {
    match style {
        Style::Regular => "regular",
        Style::Bold => "bold",
        Style::Italic => "italic",
        Style::BoldItalic => "bold-italic",
    }
}

pub(crate) const fn across_code(across: Across) -> &'static str {
    match across {
        Across::Left => "left",
        Across::Centre => "centre",
        Across::Right => "right",
    }
}

pub(crate) const fn down_code(down: Down) -> &'static str {
    match down {
        Down::Top => "top",
        Down::Middle => "middle",
        Down::Bottom => "bottom",
    }
}

/// The alignments across, in the order a form offers them.
pub(crate) const ACROSS: [Across; 3] = [Across::Left, Across::Centre, Across::Right];
/// The alignments down, in the order a form offers them.
pub(crate) const DOWN: [Down; 3] = [Down::Top, Down::Middle, Down::Bottom];

/// The Fluent key of an arrangement, such as `label-arrangement-barbib`.
pub(crate) fn arrangement_key(arrangement: Arrangement) -> String {
    format!(
        "label-arrangement-{}",
        arrangement.code().to_ascii_lowercase()
    )
}

/// The Fluent key of a symbology, such as `label-symbology-code39mod10`.
pub(crate) fn symbology_key(symbology: Symbology) -> String {
    format!("label-symbology-{}", symbology.code().to_ascii_lowercase())
}

/// The whole numbers of a design: field, which number, label key, by group (item 49).
pub(crate) const BARCODE_NUMBERS: [(&str, DesignNumber); 2] = [
    ("barcode_width", DesignNumber::BarcodeWidth),
    ("bar_height", DesignNumber::BarHeight),
];
pub(crate) const TEXT_NUMBERS: [(&str, DesignNumber); 2] = [
    ("size", DesignNumber::Size),
    ("line_spacing", DesignNumber::LineSpacing),
];

/// The form field of a number.
pub(crate) const fn number_field(number: DesignNumber) -> &'static str {
    match number {
        DesignNumber::BarcodeWidth => "barcode_width",
        DesignNumber::BarHeight => "bar_height",
        DesignNumber::Size => "size",
        DesignNumber::LineSpacing => "line_spacing",
    }
}

/// One element as posted: four part slots with their fixed texts, style, most lines and
/// options.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct PostedElement {
    pub(crate) parts: [String; MAX_PARTS],
    pub(crate) texts: [String; MAX_PARTS],
    pub(crate) style: String,
    pub(crate) lines: String,
    pub(crate) ellipsis: bool,
    pub(crate) split: bool,
    /// The split method's code; empty for Dewey, as forms before part f post (item 75).
    pub(crate) split_method: String,
}

impl PostedElement {
    /// A new element: no part chosen yet, regular, one line.
    pub(crate) fn blank() -> Self {
        Self {
            style: style_code(Style::Regular).to_owned(),
            lines: "1".to_owned(),
            ..Self::default()
        }
    }

    fn of(element: &Element) -> Self {
        let mut posted = Self {
            style: style_code(element.style).to_owned(),
            lines: element.most_lines.to_string(),
            ellipsis: element.ellipsis,
            split: element.split.is_some(),
            split_method: element
                .split
                .unwrap_or(CallNumberSplit::Dewey)
                .code()
                .to_owned(),
            ..Self::default()
        };
        for ((slot, text), part) in posted
            .parts
            .iter_mut()
            .zip(posted.texts.iter_mut())
            .zip(&element.parts)
        {
            let (code, fixed) = part_code(part);
            code.clone_into(slot);
            *text = fixed;
        }
        posted
    }

    /// The element, `None` for a code no page sends; `Err` when the most lines is not a
    /// whole number.
    fn element(&self) -> Option<Result<Element, ()>> {
        let style = Style::ALL
            .into_iter()
            .find(|style| style_code(*style) == self.style)?;
        let mut parts = Vec::new();
        for (code, text) in self.parts.iter().zip(&self.texts) {
            match code.as_str() {
                "" => {}
                FIXED => parts.push(Part::FixedText(text.trim().to_owned())),
                code => parts.push(
                    PART_CODES
                        .into_iter()
                        .find(|(each, _)| *each == code)
                        .and_then(|(_, part)| part)?,
                ),
            }
        }
        let method = match self.split_method.as_str() {
            "" => CallNumberSplit::Dewey,
            code => CallNumberSplit::from_code(code)?,
        };
        let Ok(most_lines) = self.lines.trim().parse() else {
            return Some(Err(()));
        };
        Some(Ok(Element {
            parts,
            style,
            most_lines,
            ellipsis: self.ellipsis,
            split: self.split.then_some(method),
        }))
    }
}

/// The design form as posted (items 32 and 49).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Posted {
    pub(crate) csrf: String,
    pub(crate) row_version: Option<i64>,
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) sheet: String,
    pub(crate) arrangement: String,
    pub(crate) symbology: String,
    pub(crate) barcode_width: String,
    pub(crate) bar_height: String,
    pub(crate) font: String,
    pub(crate) size: String,
    pub(crate) line_spacing: String,
    pub(crate) across: String,
    pub(crate) down: String,
    pub(crate) outlines: bool,
    pub(crate) elements: Vec<PostedElement>,
    pub(crate) preview_sheet: String,
    pub(crate) action: Option<String>,
}

/// What a form describes, or the fields that are not whole numbers (an element's most
/// lines as `element-N-lines`).
pub(crate) type Read = Result<DesignFields, Vec<String>>;

impl Posted {
    /// The form of `design` with its name, description and preferred sheet.
    pub(crate) fn of_design(design: &Design) -> Self {
        Self {
            arrangement: design.arrangement.code().to_owned(),
            symbology: design.symbology.code().to_owned(),
            barcode_width: design.barcode_width.to_string(),
            bar_height: design.bar_height.to_string(),
            font: font_code(design.font).to_owned(),
            size: design.size.to_string(),
            line_spacing: design.line_spacing.to_string(),
            across: across_code(design.across).to_owned(),
            down: down_code(design.down).to_owned(),
            outlines: design.outlines,
            elements: design.elements.iter().map(PostedElement::of).collect(),
            ..Self::default()
        }
    }

    /// The form of a stored design.
    pub(crate) fn of(stored: &StoredDesign) -> Self {
        let fields = &stored.fields;
        Self {
            row_version: Some(stored.row_version),
            name: fields.name.clone().unwrap_or_default(),
            description: fields.description.clone().unwrap_or_default(),
            sheet: fields.sheet.map(|id| id.0.to_string()).unwrap_or_default(),
            ..Self::of_design(&fields.design)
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
                let element = elements.entry(index).or_default();
                posted_element_field(element, field, value)?;
                continue;
            }
            let field = match key.as_str() {
                "csrf" => &mut posted.csrf,
                "row_version" => {
                    posted.row_version = Some(value.parse().ok()?);
                    continue;
                }
                "outlines" => {
                    posted.outlines = true;
                    continue;
                }
                "action" => {
                    posted.action = Some(value);
                    continue;
                }
                "name" => &mut posted.name,
                "description" => &mut posted.description,
                "sheet" => &mut posted.sheet,
                "arrangement" => &mut posted.arrangement,
                "symbology" => &mut posted.symbology,
                "barcode_width" => &mut posted.barcode_width,
                "bar_height" => &mut posted.bar_height,
                "font" => &mut posted.font,
                "size" => &mut posted.size,
                "line_spacing" => &mut posted.line_spacing,
                "across" => &mut posted.across,
                "down" => &mut posted.down,
                "preview_sheet" => &mut posted.preview_sheet,
                _ => continue,
            };
            *field = value;
        }
        posted.elements = elements.into_values().collect();
        Some(posted)
    }

    /// The preferred sheet chosen, `None` for none.
    ///
    /// # Errors
    ///
    /// A value no page sends.
    fn sheet(&self) -> Result<Option<SheetId>, std::num::ParseIntError> {
        if self.sheet.is_empty() {
            return Ok(None);
        }
        self.sheet.parse().map(|id| Some(SheetId(id)))
    }

    /// The fields the form describes, or the fields that are not whole numbers; `None`
    /// for a code no page sends.
    pub(crate) fn fields(&self) -> Option<Read> {
        let sheet = self.sheet().ok()?;
        let arrangement = Arrangement::from_code(&self.arrangement)?;
        let symbology = Symbology::from_code(&self.symbology)?;
        let font = FontFamily::ALL
            .into_iter()
            .find(|font| font_code(*font) == self.font)?;
        let across = ACROSS
            .into_iter()
            .find(|each| across_code(*each) == self.across)?;
        let down = DOWN
            .into_iter()
            .find(|each| down_code(*each) == self.down)?;
        let mut bad = Vec::new();
        let mut number = |field: &str, text: &str| {
            text.trim().parse::<u16>().unwrap_or_else(|_| {
                bad.push(field.to_owned());
                0
            })
        };
        let barcode_width = number("barcode_width", &self.barcode_width);
        let bar_height = number("bar_height", &self.bar_height);
        let line_spacing = number("line_spacing", &self.line_spacing);
        let size = u8::try_from(number("size", &self.size)).unwrap_or_else(|_| {
            bad.push("size".to_owned());
            0
        });
        let mut elements = Vec::new();
        for (index, posted) in self.elements.iter().enumerate() {
            match posted.element()? {
                Ok(element) => elements.push(element),
                Err(()) => bad.push(format!("element-{index}-lines")),
            }
        }
        if !bad.is_empty() {
            return Some(Err(bad));
        }
        Some(Ok(DesignFields {
            name: Some(self.name.clone()),
            description: Some(self.description.clone()),
            sheet,
            design: Design {
                arrangement,
                symbology,
                barcode_width,
                bar_height,
                font,
                size,
                line_spacing,
                across,
                down,
                outlines: self.outlines,
                elements,
            },
        }))
    }

    /// The form after an element button (item 49): `add`, `remove-N`, `up-N` or `down-N`;
    /// `None` for an action that is none of them.
    pub(crate) fn rearranged(&self, action: &str) -> Option<Self> {
        let mut elements = self.elements.clone();
        if action == "add" {
            if elements.len() >= MAX_ELEMENTS {
                return None;
            }
            elements.push(PostedElement::blank());
        } else {
            let (verb, index) = action.split_once('-')?;
            let index: usize = index.parse().ok()?;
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
fn posted_element_field(element: &mut PostedElement, field: &str, value: String) -> Option<()> {
    let slot = |prefix: &str| -> Option<usize> {
        let index = field.strip_prefix(prefix)?.parse().ok()?;
        (index < MAX_PARTS).then_some(index)
    };
    match field {
        "" => {}
        "style" => element.style = value,
        "lines" => element.lines = value,
        "ellipsis" => element.ellipsis = true,
        "split" => element.split = true,
        "split_method" => element.split_method = value,
        _ => {
            if let Some(index) = slot("part-") {
                *element.parts.get_mut(index)? = value;
            } else {
                *element.texts.get_mut(slot("text-")?)? = value;
            }
        }
    }
    Some(())
}

/// The label of a part code in the reader's language.
pub(crate) fn part_label(t: &I18n, code: &str) -> String {
    t.get(&format!("label-part-{code}"))
}

/// The name of `part` in the reader's language; a fixed text is its own (item 64).
pub(crate) fn part_name(t: &I18n, part: &Part) -> String {
    match part_code(part) {
        (_, text) if matches!(part, Part::FixedText(_)) => text,
        (code, _) => part_label(t, code),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn a_design_reads_back_from_its_own_form() {
        for design in [Design::new_default(), Design::factory_spine()] {
            let posted = Posted::of_design(&design);
            let Some(Ok(fields)) = posted.fields() else {
                panic!("expected fields")
            };
            assert_eq!(fields.design, design);
        }
    }

    #[test]
    fn elements_come_in_index_order_with_their_parts_and_texts() {
        let Some(posted) = Posted::from_pairs(pairs(&[
            ("element-1", "1"),
            ("element-1-part-0", "fixed"),
            ("element-1-text-0", " Doação "),
            ("element-1-style", "italic"),
            ("element-1-lines", "1"),
            ("element-0", "1"),
            ("element-0-part-0", "title"),
            ("element-0-part-2", "subtitle"),
            ("element-0-style", "regular"),
            ("element-0-lines", "2"),
            ("element-0-ellipsis", "1"),
        ])) else {
            panic!("expected a form")
        };
        let elements: Vec<_> = posted
            .elements
            .iter()
            .map(|each| each.element().unwrap().unwrap())
            .collect();
        assert_eq!(elements[0].parts, [Part::Title, Part::Subtitle]);
        assert!(elements[0].ellipsis);
        assert_eq!(elements[0].most_lines, 2);
        assert_eq!(elements[1].parts, [Part::FixedText("Doação".to_owned())]);
        assert_eq!(elements[1].style, Style::Italic);
    }

    #[test]
    fn fields_no_page_sends_are_refused() {
        for list in [
            [("element-20", "1")],
            [("element-x", "1")],
            [("element-0-part-4", "title")],
            [("element-0-colour", "red")],
            [("row_version", "new")],
        ] {
            assert_eq!(Posted::from_pairs(pairs(&list)), None, "{list:?}");
        }
        let unknown_part = Posted {
            elements: vec![PostedElement {
                parts: [
                    "shelf".to_owned(),
                    String::new(),
                    String::new(),
                    String::new(),
                ],
                ..PostedElement::blank()
            }],
            ..Posted::of_design(&Design::new_default())
        };
        assert_eq!(unknown_part.fields(), None);
    }

    #[test]
    fn numbers_that_are_not_whole_are_named() {
        let mut posted = Posted::of_design(&Design::new_default());
        posted.size = "300".to_owned();
        posted.bar_height = "0,2".to_owned();
        posted.elements[1].lines = "dois".to_owned();
        assert_eq!(
            posted.fields(),
            Some(Err(vec![
                "bar_height".to_owned(),
                "size".to_owned(),
                "element-1-lines".to_owned()
            ]))
        );
    }

    #[test]
    fn element_buttons_move_remove_and_add_what_was_typed() {
        let mut posted = Posted::of_design(&Design::new_default());
        posted.elements[0].lines = "typed".to_owned();
        let down = posted.rearranged("down-0").unwrap();
        assert_eq!(down.elements[1].lines, "typed");
        assert_eq!(down.elements[0], posted.elements[1]);
        let up = down.rearranged("up-1").unwrap();
        assert_eq!(up.elements, posted.elements);
        let removed = posted.rearranged("remove-0").unwrap();
        assert_eq!(removed.elements.len(), 6);
        let added = posted.rearranged("add").unwrap();
        assert_eq!(added.elements.last(), Some(&PostedElement::blank()));
        for action in ["up-0", "down-6", "remove-7", "left-1", "remove-x"] {
            assert_eq!(posted.rearranged(action), None, "{action}");
        }
        let full = Posted {
            elements: vec![PostedElement::blank(); MAX_ELEMENTS],
            ..posted
        };
        assert_eq!(full.rearranged("add"), None);
    }
}
