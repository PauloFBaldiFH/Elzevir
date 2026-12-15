// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages of card designs, on the Designs tab of labels and cards
//! (docs/specs/circulation/patron-cards.md, items 25 and 26).

use askama::Template;

use crate::{I18n, Notice, PartSlot, PrintChoice, PrintTab};

/// One row of the list of card designs (item 25).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardDesignRow {
    /// The design's page.
    pub url: String,
    /// The library's name, or the factory one in the reader's language.
    pub name: String,
    /// Front or back, in words.
    pub side: String,
    /// The preferred sheet's name, or empty.
    pub sheet: String,
    /// "2 texts, 1 barcode, no images".
    pub elements: String,
    /// Whether it is retired.
    pub retired: bool,
}

/// A typed value of an element: its field, what was typed and whether it was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardInput {
    /// The form field.
    pub name: String,
    /// What was typed or stored.
    pub value: String,
    /// Whether it does not read or is out of range.
    pub invalid: bool,
}

/// Where the script places a handle over each element of the preview's first card
/// (item 52): numbers in micrometres apart by spaces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardHandles {
    /// The page's width and height.
    pub page: String,
    /// The first card's left, top, width and height on the page.
    pub card: String,
    /// Each element's left, top, width and height on the card, apart by `;`.
    pub elements: String,
}

/// One element of a card design, a row of the editor (item 26).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardElementRow {
    /// Its position, counted from 0, in the field names.
    pub index: usize,
    /// Its kind's code: `text`, `barcode` or `image`.
    pub kind: &'static str,
    /// "Element 2: text".
    pub legend: String,
    /// Its kind in words, for the legend the editor script writes again.
    pub kind_label: String,
    /// Across, from the card's left edge.
    pub across: CardInput,
    /// Down, from the card's top edge.
    pub down: CardInput,
    /// A text's part slots.
    pub parts: Vec<PartSlot>,
    /// A text's font families offered.
    pub fonts: Vec<PrintChoice>,
    /// A text's styles offered.
    pub styles: Vec<PrintChoice>,
    /// A text's size in points.
    pub size: CardInput,
    /// A text's line spacing in percent.
    pub line_spacing: CardInput,
    /// A text's width, empty for "up to the card's right edge".
    pub width: CardInput,
    /// A text's alignments offered.
    pub aligns: Vec<PrintChoice>,
    /// A text's most lines.
    pub lines: CardInput,
    /// Whether a cut last line ends with "…".
    pub ellipsis: bool,
    /// The barcode's symbologies offered.
    pub symbologies: Vec<PrintChoice>,
    /// The barcode's width in thousandths.
    pub barcode_width: CardInput,
    /// The bar height in thousandths.
    pub bar_height: CardInput,
    /// Whether the number prints under the bars.
    pub number: bool,
    /// The images offered, the chosen one selected.
    pub images: Vec<PrintChoice>,
    /// Whether the image choice was refused.
    pub image_invalid: bool,
    /// The image's height.
    pub height: CardInput,
    /// The QR code's side.
    pub qr_size: CardInput,
    /// Why the element was refused.
    pub errors: Vec<String>,
}

/// A button that adds an element of a kind (item 26).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddButton {
    /// The action posted, such as `add-text`.
    pub action: String,
    /// "Add a text".
    pub label: String,
}

/// The card design form (items 11 to 18 and 26).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardDesignForm {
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
    /// The cards sheets a design may prefer.
    pub sheets: Vec<PrintChoice>,
    /// Why the preferred sheet was refused.
    pub sheet_error: Option<String>,
    /// Front and back.
    pub sides: Vec<PrintChoice>,
    /// Whether the PDF draws each card's edge.
    pub outlines: bool,
    /// Whether the PDF draws the guide grid.
    pub grid: bool,
    /// The display units.
    pub units: Vec<PrintChoice>,
    /// The unit the lengths shown are written in.
    pub typed_in: &'static str,
    /// The date languages offered.
    pub date_languages: Vec<PrintChoice>,
    /// The elements, in order.
    pub elements: Vec<CardElementRow>,
    /// Why the list of elements was refused.
    pub elements_error: Option<String>,
    /// A button for each kind that may still be added.
    pub adds: Vec<AddButton>,
    /// For a stored design, whether it is retired.
    pub retired: Option<bool>,
    /// For a stored design, how many records use it: "One record uses it." (item 45).
    pub uses: Option<String>,
    /// Whether the first delete click asks for the second.
    pub confirm_delete: bool,
    /// The cards sheets the preview offers, the one shown selected.
    pub preview_sheets: Vec<PrintChoice>,
    /// "One page of A4, 10 ID-1 cards, with fictional sample patrons".
    pub preview_note: Option<String>,
    /// The preview as SVG, drawn by Typst; `None` while the form does not read.
    pub preview: Option<String>,
    /// Where the script places the handles that drag the elements (item 52).
    pub handles: Option<CardHandles>,
    /// The plan's warnings in words.
    pub warnings: Vec<String>,
}

/// One card design's page (item 26).
#[derive(Template)]
#[template(path = "staff_card_design.html")]
pub struct StaffCardDesign<'a> {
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
    pub form: CardDesignForm,
}
