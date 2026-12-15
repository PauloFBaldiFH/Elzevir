// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages of label designs, the Designs tab of labels and cards
//! (docs/specs/catalog/labels.md, items 48 and 49).

use askama::Template;

use crate::{CardDesignRow, I18n, Notice, PrintChoice, PrintTab};

/// One row of the list of designs (item 48).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesignRow {
    /// The design's page.
    pub url: String,
    /// The library's name, or the factory one in the reader's language.
    pub name: String,
    /// The arrangement, in words.
    pub arrangement: String,
    /// The symbology, in words, or empty when the arrangement prints no barcode.
    pub symbology: String,
    /// "Serif, 10 pt", or empty when the arrangement prints no text.
    pub font: String,
    /// Whether it is retired.
    pub retired: bool,
    /// How many things name it.
    pub uses: String,
}

/// A whole number of the design (item 32.3 and 32.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumberInput {
    /// The form field.
    pub name: &'static str,
    /// Its label.
    pub label: String,
    /// The sentence under it, with its range.
    pub hint: String,
    /// What was typed or stored.
    pub value: String,
    /// Why it was refused.
    pub error: Option<String>,
}

/// One part of an element: what it reads, or the fixed text typed (item 34).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartSlot {
    /// The select's field.
    pub name: String,
    /// The fixed text's field.
    pub text_name: String,
    /// The parts offered, the chosen one selected.
    pub choices: Vec<PrintChoice>,
    /// The fixed text typed.
    pub text: String,
}

/// One element of the design, a row of the editor (item 49).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElementRow {
    /// Its position, counted from 0, in the field names.
    pub index: usize,
    /// "Element 2".
    pub legend: String,
    /// Its four part slots.
    pub parts: Vec<PartSlot>,
    /// The styles offered.
    pub styles: Vec<PrintChoice>,
    /// The most lines typed.
    pub lines: String,
    /// Whether a cut last line ends with "…".
    pub ellipsis: bool,
    /// Whether the call number is split for the spine.
    pub split: bool,
    /// The split methods offered, the chosen one selected (item 75).
    pub split_methods: Vec<PrintChoice>,
    /// Why the element was refused.
    pub errors: Vec<String>,
}

/// The design form (items 32 to 35 and 49).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesignForm {
    /// Where the form posts.
    pub action: String,
    /// The version read, for a stored design.
    pub row_version: Option<i64>,
    /// The name typed.
    pub name: String,
    /// The factory name, shown as the placeholder of a factory design.
    pub factory_name: Option<String>,
    /// Why the name was refused.
    pub name_error: Option<String>,
    /// The description typed.
    pub description: String,
    /// Why the description was refused.
    pub description_error: Option<String>,
    /// The preferred sheets offered.
    pub sheets: Vec<PrintChoice>,
    /// Why the preferred sheet was refused.
    pub sheet_error: Option<String>,
    /// The arrangements offered.
    pub arrangements: Vec<PrintChoice>,
    /// The symbologies offered.
    pub symbologies: Vec<PrintChoice>,
    /// Barcode width and bar height.
    pub barcode_numbers: Vec<NumberInput>,
    /// Whether the label outlines are drawn.
    pub outlines: bool,
    /// The font families offered.
    pub fonts: Vec<PrintChoice>,
    /// Size and line spacing.
    pub text_numbers: Vec<NumberInput>,
    /// The alignments across offered.
    pub across: Vec<PrintChoice>,
    /// The alignments down offered.
    pub down: Vec<PrintChoice>,
    /// The elements, in order.
    pub elements: Vec<ElementRow>,
    /// Why the list of elements was refused.
    pub elements_error: Option<String>,
    /// Whether another element fits.
    pub can_add: bool,
    /// For a stored design, whether it is retired.
    pub retired: Option<bool>,
    /// For a stored design, how many things name it.
    pub uses: Option<String>,
    /// Whether the first delete click asks for the second.
    pub confirm_delete: bool,
    /// The labels sheets the preview offers, the one shown selected.
    pub preview_sheets: Vec<PrintChoice>,
    /// "One page of A4, 65 labels, with sample Items".
    pub preview_note: Option<String>,
    /// The preview as SVG, drawn by Typst; `None` while the form does not read.
    pub preview: Option<String>,
    /// The plan's warnings in words.
    pub warnings: Vec<String>,
}

/// `GET /equipe/etiquetas/desenhos` (item 48).
#[derive(Template)]
#[template(path = "staff_label_designs.html")]
pub struct StaffLabelDesigns<'a> {
    /// Messages.
    pub t: &'a I18n,
    /// The tabs of labels and cards.
    pub tabs: Vec<PrintTab>,
    /// What the last action did.
    pub notices: Vec<Notice>,
    /// The designs.
    pub rows: Vec<DesignRow>,
    /// The card designs (patron-cards.md, item 25).
    pub card_rows: Vec<CardDesignRow>,
}

/// One design's page (item 49).
#[derive(Template)]
#[template(path = "staff_label_design.html")]
pub struct StaffLabelDesign<'a> {
    /// Messages.
    pub t: &'a I18n,
    /// The form's token.
    pub csrf: &'a str,
    /// The tabs of labels and cards.
    pub tabs: Vec<PrintTab>,
    /// What the last action did, or why it was refused.
    pub notices: Vec<Notice>,
    /// The page's heading.
    pub title: String,
    /// The form.
    pub form: DesignForm,
}
