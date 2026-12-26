// SPDX-License-Identifier: GPL-3.0-or-later
//! "Cite" in the OPAC (docs/specs/catalog/citation-and-interchange.md, items 13 to 18).

use askama::Template;

use crate::I18n;

/// One reference, in the parts that let its title be set in bold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CitedReference {
    /// Up to the title in bold.
    pub before: String,
    /// The title in bold; empty when the reference starts with it.
    pub title: String,
    /// After the title.
    pub after: String,
}

/// The address of a record as a QR code
/// (docs/specs/catalog/citation-and-interchange.md, item 19).
pub struct AddressCode {
    /// Modules on each side, the quiet zone included.
    pub side: u32,
    /// The dark modules, as the path of an SVG with one unit for each.
    pub path: String,
    /// The address it says.
    pub address: String,
}

/// The page with the reference of a record, or with those of a list.
#[derive(Template)]
#[template(path = "opac_cite.html")]
pub struct OpacCite<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The page of the record or of the list.
    pub back: String,
    /// The address of the files for reference managers, without the format, when it has
    /// them.
    pub files: Option<String>,
    /// The list's name; `None` for one record.
    pub list: Option<String>,
    /// The references, in the order shown.
    pub references: Vec<CitedReference>,
    /// The code that takes the record to a telephone.
    pub code: Option<AddressCode>,
    /// How many titles of the list have no reference.
    pub left_out: usize,
}

impl OpacCite<'_> {
    /// How many titles were left out, in words; `None` when none was.
    fn left_out_text(&self) -> Option<String> {
        let count = u64::try_from(self.left_out).unwrap_or(u64::MAX);
        (count > 0).then(|| {
            self.t
                .get_numbers("opac-cite-left-out", &[("count", count)])
        })
    }
}
