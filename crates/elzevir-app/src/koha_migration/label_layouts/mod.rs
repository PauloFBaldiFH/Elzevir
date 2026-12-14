// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's label layouts for the switch: the `Labels` rows of `creator_layouts` read and
//! fitted to the rules of label designs (docs/specs/catalog/labels.md, items 50 to 52).
//!
//! A layout the rules refuse is left out and named in the report by Koha number, name and
//! reason. A format string token with no part is left out of its element and reported, so
//! the library sees what its labels no longer print. Names and format strings are not
//! personal data, so the report shows them.

use std::collections::BTreeMap;

use elzevir_domain::label_design::{
    Across, Arrangement, CallNumberSplit, Design, DesignRefusal, Down, Element, FontFamily, Part,
    Style,
};
use elzevir_domain::symbology::Symbology;
use serde::{Deserialize, Serialize};

use super::card_layouts::KohaCardLayoutRow;
use super::dump::{Row, Table};
use super::print_settings::decimal;
use super::transfer_limits::preference;
use super::{KohaPlan, number, text};
use crate::print_settings::MAX_NAME;

/// Koha's tokens and the part each one reads (item 51).
const TOKENS: [(&str, Part); 45] = [
    ("branchname", Part::Branch),
    ("homebranch_description", Part::Branch),
    ("title", Part::Title),
    ("245a", Part::Title),
    ("subtitle", Part::Subtitle),
    ("245b", Part::Subtitle),
    ("author", Part::MainContributor),
    ("100a", Part::MainContributor),
    ("110a", Part::MainContributor),
    ("100d", Part::ContributorDates),
    ("itemcallnumber", Part::CallNumber),
    ("callnumber", Part::CallNumber),
    ("952o", Part::CallNumber),
    ("seriestitle", Part::SeriesTitle),
    ("490a", Part::SeriesTitle),
    ("volume", Part::SeriesNumbering),
    ("490v", Part::SeriesNumbering),
    ("place", Part::PlaceOfPublication),
    ("260a", Part::PlaceOfPublication),
    ("264a", Part::PlaceOfPublication),
    ("publishercode", Part::Publisher),
    ("260b", Part::Publisher),
    ("264b", Part::Publisher),
    ("publicationyear", Part::DateOfPublication),
    ("copyrightdate", Part::DateOfPublication),
    ("260c", Part::DateOfPublication),
    ("264c", Part::DateOfPublication),
    ("pages", Part::Extent),
    ("300a", Part::Extent),
    ("illus", Part::OtherPhysicalDetails),
    ("300b", Part::OtherPhysicalDetails),
    ("size", Part::Dimensions),
    ("300c", Part::Dimensions),
    ("isbn", Part::Isbn),
    ("020a", Part::Isbn),
    ("issn", Part::Issn),
    ("022a", Part::Issn),
    ("650a", Part::Subject),
    ("itemtype", Part::ItemType),
    ("itype", Part::ItemType),
    ("location", Part::Location),
    ("location_description", Part::Location),
    ("permanent_location_description", Part::Location),
    ("ccode", Part::Collection),
    ("ccode_description", Part::Collection),
];

/// Tokens of the Item itself, after the 45 above.
const ITEM_TOKENS: [(&str, Part); 3] = [
    ("copynumber", Part::CopyNumber),
    ("stocknumber", Part::AccessionNumber),
    ("barcode", Part::Barcode),
];

/// The part a Koha token reads, if any (item 51).
#[must_use]
pub fn koha_token_part(token: &str) -> Option<Part> {
    TOKENS
        .iter()
        .chain(&ITEM_TOKENS)
        .find(|(each, _)| *each == token)
        .map(|(_, part)| part.clone())
}

/// A `Labels` row of `creator_layouts` as the dump has it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaLayoutRow {
    /// `layout_id`, Koha's key.
    pub id: u64,
    /// `layout_name`, the name.
    pub name: Option<String>,
    /// `printing_type`.
    pub printing_type: Option<String>,
    /// `barcode_type`.
    pub barcode_type: Option<String>,
    /// `scale_width`, as written.
    pub scale_width: Option<String>,
    /// `scale_height`, as written.
    pub scale_height: Option<String>,
    /// `font`, such as `TR`.
    pub font: Option<String>,
    /// `font_size`.
    pub font_size: Option<String>,
    /// `text_justify`: `L`, `C` or `R`.
    pub text_justify: Option<String>,
    /// `guidebox`: 1 draws the label outlines.
    pub guidebox: bool,
    /// `oblique_title`: 1 makes the title italic.
    pub oblique_title: bool,
    /// `callnum_split`: 1 splits the call number for the spine.
    pub callnum_split: bool,
    /// `format_string`.
    pub format_string: Option<String>,
}

/// A Koha label layout, ready for the writer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaDesign {
    /// Koha's `layout_id`, kept at the edge.
    pub koha_id: u64,
    /// The name; the writer adds " (2)" when another design has it (item 29).
    pub name: String,
    /// The checked design.
    pub design: Design,
}

/// Why a layout is left out (item 51).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayoutLeftOut {
    /// A printing type Koha does not have.
    Arrangement(Option<String>),
    /// A barcode type Koha does not have.
    Symbology(Option<String>),
    /// A font Koha does not have.
    Font(Option<String>),
    /// `scale_width`, `scale_height` or `font_size` is not a number.
    Number(&'static str),
    /// The design item 35 refuses, such as a size out of range or no element left.
    Design(Vec<DesignRefusal>),
}

/// A layout left out, with its Koha number and name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutLeftOutRow {
    /// Koha's number.
    pub koha_id: u64,
    /// Its name as Koha has it, if any.
    pub name: Option<String>,
    /// Why.
    pub reason: LayoutLeftOut,
}

/// What decides how Koha splits call numbers on labels (item 77): the default
/// classification source, the split rule of each source and the routine of each rule, and
/// the sources the Items name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaSplitSources {
    /// `DefaultClassificationSource`, such as `ddc`.
    pub default_source: Option<String>,
    /// Each `class_sources` row's `class_split_rule`, by `cn_source`.
    pub rules: BTreeMap<String, String>,
    /// Each `class_split_rules` row's `split_routine`, by `class_split_rule`.
    pub routines: BTreeMap<String, String>,
    /// How many Items name each `cn_source`, the empty one left out.
    pub item_sources: BTreeMap<String, u64>,
}

/// Koha's mandatory classification sources and split rules (installer
/// `class_sources.yml`), for a dump that leaves those tables out: every Koha has them.
const MANDATORY_ROUTINES: [(&str, &str); 6] = [
    ("ddc", "Dewey"),
    ("lcc", "LCC"),
    ("udc", "Generic"),
    ("sudocs", "Generic"),
    ("anscr", "Generic"),
    ("z", "Generic"),
];

/// `DefaultClassificationSource` as Koha installs it.
const DEFAULT_SOURCE: &str = "ddc";

impl KohaSplitSources {
    /// The split routine Koha uses for `source`: its rule's, or the source itself when no
    /// `class_sources` row has it.
    ///
    /// Koha: `C4::Labels::Label::draw_label_text`
    fn routine(&self, source: &str) -> String {
        if self.rules.is_empty() {
            return MANDATORY_ROUTINES
                .iter()
                .find(|(each, _)| *each == source)
                .map_or(source, |(_, routine)| routine)
                .to_owned();
        }
        match self.rules.get(source) {
            Some(rule) => self.routines.get(rule).cloned().unwrap_or_default(),
            None => source.to_owned(),
        }
    }
}

/// The split a Koha split routine gives (item 77): `LCC` and `nlm` split by Library of
/// Congress, `Dewey` by Dewey, and a regular expression rule by Dewey, since Elzevir has no
/// such rule; any other routine (`Generic`) prints the call number unsplit in Koha too.
#[must_use]
pub fn routine_split(routine: &str) -> Option<CallNumberSplit> {
    match routine {
        "LCC" | "nlm" => Some(CallNumberSplit::LibraryOfCongress),
        "Dewey" | "RegEx" => Some(CallNumberSplit::Dewey),
        _ => None,
    }
}

/// How the switched layouts that split the call number split it (item 77).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitRead {
    /// `DefaultClassificationSource`, if set.
    pub source: Option<String>,
    /// Its split routine.
    pub routine: String,
    /// The split the layouts take.
    pub split: Option<CallNumberSplit>,
    /// The Items whose own source Koha splits another way.
    pub other_items: u64,
}

/// What the switch of label layouts fitted, changed or left out (items 50 and 51).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LayoutsRead {
    /// Layouts left out.
    pub left: Vec<LayoutLeftOutRow>,
    /// Layouts without a name, named "Koha layout N", by Koha number.
    pub named: Vec<u64>,
    /// Tokens with no part, left out of their element: Koha number, layout name, token.
    pub tokens: Vec<(u64, Option<String>, String)>,
    /// Format strings Koha itself cannot parse: Koha number, layout name, format string.
    pub unparsed: Vec<(u64, Option<String>, String)>,
    /// How the layouts that split the call number split it, when one does (item 77).
    pub split: Option<SplitRead>,
}

/// Reads the `creator_layouts` rows into the plan, by Koha number: the label layouts here,
/// the card layouts for [`super::card_layouts`].
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let rows = tables
        .get(&Table::LabelLayouts)
        .map_or(&[][..], Vec::as_slice);
    let flag = |row: &Row, column: &str| number(text(row, column).as_deref()) == Some(1);
    for row in rows {
        let Some(id) = number(text(row, "layout_id").as_deref()) else {
            continue;
        };
        // Koha's column defaults to `Labels`.
        if text(row, "creator").is_some_and(|creator| creator != "Labels") {
            plan.card_layouts.push(KohaCardLayoutRow {
                id,
                name: text(row, "layout_name"),
                xml: text(row, "layout_xml"),
            });
            continue;
        }
        plan.label_layouts.push(KohaLayoutRow {
            id,
            name: text(row, "layout_name"),
            printing_type: text(row, "printing_type"),
            barcode_type: text(row, "barcode_type"),
            scale_width: text(row, "scale_width"),
            scale_height: text(row, "scale_height"),
            font: text(row, "font"),
            font_size: text(row, "font_size"),
            text_justify: text(row, "text_justify"),
            guidebox: flag(row, "guidebox"),
            oblique_title: flag(row, "oblique_title"),
            callnum_split: flag(row, "callnum_split"),
            format_string: text(row, "format_string"),
        });
    }
    plan.label_layouts.sort_by_key(|row| row.id);
    plan.card_layouts.sort_by_key(|row| row.id);
    plan.split_sources = split_sources(tables);
}

/// The classification sources, split rules and the sources the Items name (item 77).
fn split_sources(tables: &BTreeMap<Table, Vec<Row>>) -> KohaSplitSources {
    let rows = |table: Table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    let pairs = |table: Table, key: &str, value: &str| {
        rows(table)
            .iter()
            .filter_map(|row| Some((text(row, key)?, text(row, value).unwrap_or_default())))
            .collect::<BTreeMap<_, _>>()
    };
    let mut item_sources = BTreeMap::new();
    for source in rows(Table::Items)
        .iter()
        .filter_map(|row| text(row, "cn_source"))
        .filter(|source| !source.is_empty())
    {
        *item_sources.entry(source).or_insert(0) += 1;
    }
    KohaSplitSources {
        default_source: preference(tables, "DefaultClassificationSource"),
        rules: pairs(Table::ClassSources, "cn_source", "class_split_rule"),
        routines: pairs(Table::ClassSplitRules, "class_split_rule", "split_routine"),
        item_sources,
    }
}

impl KohaSplitSources {
    /// How the layouts that split the call number split it, and the Items whose own
    /// source Koha splits another way (item 77).
    #[must_use]
    pub fn read(&self) -> SplitRead {
        let routine = self.routine(self.default_source.as_deref().unwrap_or(DEFAULT_SOURCE));
        let split = routine_split(&routine);
        let other_items = self
            .item_sources
            .iter()
            .filter(|(source, _)| routine_split(&self.routine(source)) != split)
            .map(|(_, count)| count)
            .sum();
        SplitRead {
            source: self.default_source.clone(),
            routine,
            split,
            other_items,
        }
    }
}

/// `text` × `factor`, rounded half away from zero; `None` when it is not a number or does
/// not fit.
pub(super) fn scaled(text: &str, factor: i128) -> Option<u16> {
    let (mantissa, exponent) = decimal(text)?;
    let power = 10_i128.checked_pow(exponent.unsigned_abs())?;
    let product = mantissa.checked_mul(factor)?;
    let value = if exponent >= 0 {
        product.checked_mul(power)?
    } else {
        let half = power / 2;
        if product >= 0 {
            product.checked_add(half)? / power
        } else {
            -((-product).checked_add(half)? / power)
        }
    };
    // A value beyond u16 is refused by item 35's range anyway.
    Some(u16::try_from(value.clamp(0, i128::from(u16::MAX))).unwrap_or(u16::MAX))
}

/// The family and style of Koha's font code (item 50).
pub(super) fn font(code: &str) -> Option<(FontFamily, Style)> {
    let family = match code {
        "TR" | "TB" | "TI" | "TBI" => FontFamily::Serif,
        "H" | "HB" | "HO" | "HBO" => FontFamily::Sans,
        "C" | "CB" | "CO" | "CBO" => FontFamily::Mono,
        _ => return None,
    };
    let bold = code.len() > 1 && code.contains('B');
    let italic = code.ends_with('I') || code.ends_with('O');
    let style = match (bold, italic) {
        (false, false) => Style::Regular,
        (true, false) => Style::Bold,
        (false, true) => Style::Italic,
        (true, true) => Style::BoldItalic,
    };
    Some((family, style))
}

/// The italic of `style`, as Koha's oblique title makes it.
const fn italic(style: Style) -> Style {
    match style {
        Style::Regular | Style::Italic => Style::Italic,
        Style::Bold | Style::BoldItalic => Style::BoldItalic,
    }
}

/// One field of a format string: its parts and the tokens with no part.
#[derive(Debug, Default, PartialEq, Eq)]
struct Field {
    parts: Vec<Part>,
    unknown: Vec<String>,
    /// Whether the field is the `title` token alone, which Koha gives two lines.
    title: bool,
}

/// The fields of a format string, read as Koha's `Text::CSV_XS` does: separated by commas,
/// spaces around a field ignored, a field in double quotes kept whole with `""` for a quote;
/// `None` when a quote is left open.
///
/// Koha: `C4::Labels::Label::_get_text_fields`
fn csv_fields(format: &str) -> Option<Vec<String>> {
    let mut fields = Vec::new();
    let mut chars = format.chars().peekable();
    loop {
        while chars.next_if(|c| *c == ' ' || *c == '\t').is_some() {}
        let mut field = String::new();
        if chars.next_if_eq(&'"').is_some() {
            loop {
                match chars.next()? {
                    '"' if chars.next_if_eq(&'"').is_some() => field.push('"'),
                    '"' => break,
                    c => field.push(c),
                }
            }
            while chars.next_if(|c| *c == ' ' || *c == '\t').is_some() {}
        } else {
            while let Some(c) = chars.next_if(|c| *c != ',') {
                field.push(c);
            }
            field.truncate(field.trim_end().len());
        }
        fields.push(field);
        match chars.next() {
            Some(',') => {}
            None => return Some(fields),
            // Text after a closing quote is not CSV.
            Some(_) => return None,
        }
    }
}

/// Whether `word` is a MARC token: a three-digit tag and a subfield code, such as `245a`.
fn is_marc_token(word: &str) -> bool {
    let bytes = word.as_bytes();
    bytes.len() == 4
        && bytes.iter().take(3).all(u8::is_ascii_digit)
        && bytes.get(3).is_some_and(u8::is_ascii_alphanumeric)
}

/// The parts of one field (item 51), read as Koha reads it: a text in single quotes is a
/// fixed text up to the last quote, and what follows it is dropped; MARC tokens are read one
/// by one; a column name and every word after it are read as column names.
///
/// Koha: `C4::Labels::Label::_get_barcode_data`
fn field_parts(field: &str) -> Field {
    let mut read = Field {
        title: field == "title",
        ..Field::default()
    };
    let push = |read: &mut Field, word: &str| match koha_token_part(word) {
        Some(part) => read.parts.push(part),
        None => read.unknown.push(word.to_owned()),
    };
    let mut rest = field.trim();
    while !rest.is_empty() {
        if let Some(quoted) = rest.strip_prefix('\'')
            && let Some(end) = quoted.rfind('\'')
        {
            let text = quoted.get(..end).unwrap_or_default().trim();
            if !text.is_empty() {
                read.parts.push(Part::FixedText(text.to_owned()));
            }
            break;
        }
        let (word, after) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        if !is_marc_token(word) {
            for word in rest.split_whitespace() {
                push(&mut read, word);
            }
            break;
        }
        push(&mut read, word);
        rest = after.trim_start();
    }
    read
}

/// The layout's design, or why it is left out; the tokens with no part and whether the
/// format string parsed are reported through `read`.
fn layout_design(
    row: &KohaLayoutRow,
    split: Option<CallNumberSplit>,
    read: &mut LayoutsRead,
) -> Result<Design, LayoutLeftOut> {
    let arrangement = row
        .printing_type
        .as_deref()
        .and_then(Arrangement::from_code)
        .ok_or_else(|| LayoutLeftOut::Arrangement(row.printing_type.clone()))?;
    let symbology = row
        .barcode_type
        .as_deref()
        .and_then(Symbology::from_code)
        .ok_or_else(|| LayoutLeftOut::Symbology(row.barcode_type.clone()))?;
    let (family, style) = row
        .font
        .as_deref()
        .and_then(font)
        .ok_or_else(|| LayoutLeftOut::Font(row.font.clone()))?;
    // Koha's columns are NOT NULL with these defaults.
    let number = |written: &Option<String>, default: &str, factor, column| {
        scaled(written.as_deref().unwrap_or(default), factor).ok_or(LayoutLeftOut::Number(column))
    };
    let barcode_width = number(&row.scale_width, "0.8", 1_000, "scale_width")?;
    let bar_height = number(&row.scale_height, "0.01", 20_000, "scale_height")?;
    let size = number(&row.font_size, "10", 1, "font_size")?;
    let across = match row.text_justify.as_deref() {
        Some("C") => Across::Centre,
        Some("R") => Across::Right,
        _ => Across::Left,
    };
    let format = row
        .format_string
        .clone()
        .unwrap_or_else(|| "barcode".to_owned());
    let fields = csv_fields(&format).unwrap_or_else(|| {
        read.unparsed
            .push((row.id, row.name.clone(), format.clone()));
        Vec::new()
    });
    let mut elements = Vec::new();
    for field in fields {
        let field = field_parts(&field);
        for token in field.unknown {
            read.tokens.push((row.id, row.name.clone(), token));
        }
        if field.parts.is_empty() {
            continue;
        }
        let element = Element {
            style: if field.title && row.oblique_title {
                italic(style)
            } else {
                style
            },
            most_lines: if field.title { 2 } else { 1 },
            ellipsis: false,
            split: None,
            parts: field.parts,
        };
        let split = split.filter(|_| row.callnum_split && element.is_call_number());
        elements.push(Element { split, ..element });
    }
    let design = Design {
        arrangement,
        symbology,
        barcode_width,
        bar_height,
        font: family,
        // A size beyond 255 points is out of item 32's range as 0 is.
        size: u8::try_from(size).unwrap_or(0),
        line_spacing: 100,
        across,
        down: Down::Top,
        outlines: row.guidebox,
        elements,
    };
    let refusals = design.refusals();
    if refusals.is_empty() {
        Ok(design)
    } else {
        Err(LayoutLeftOut::Design(refusals))
    }
}

impl KohaPlan {
    /// The label layouts that come, fitted to the rules of label designs, and what was
    /// fitted, changed or left out (items 50 and 51).
    #[must_use]
    pub fn label_designs(&self) -> (Vec<KohaDesign>, LayoutsRead) {
        let split = self.split_sources.read();
        let mut read = LayoutsRead {
            split: self
                .label_layouts
                .iter()
                .any(|row| row.callnum_split)
                .then(|| split.clone()),
            ..LayoutsRead::default()
        };
        let mut designs = Vec::new();
        for row in &self.label_layouts {
            match layout_design(row, split.split, &mut read) {
                Ok(design) => {
                    let name = if let Some(name) = row.name.as_deref() {
                        name.chars().take(MAX_NAME).collect()
                    } else {
                        read.named.push(row.id);
                        format!("Koha layout {}", row.id)
                    };
                    designs.push(KohaDesign {
                        koha_id: row.id,
                        name,
                        design,
                    });
                }
                Err(reason) => read.left.push(LayoutLeftOutRow {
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
