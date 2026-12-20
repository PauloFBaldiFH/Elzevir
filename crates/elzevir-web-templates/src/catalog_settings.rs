// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff page of the catalog settings (docs/specs/catalog/automatic-barcodes.md,
//! item 17).

use askama::Template;

use crate::I18n;

/// `GET /equipe/admin/catalogo`: the automatic barcode format.
#[derive(Template)]
#[template(path = "staff_catalog_settings.html")]
pub struct StaffCatalogSettings<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The formats, with the chosen one selected.
    pub formats: Vec<BarcodeFormatChoice>,
    /// The version the form edits.
    pub row_version: i64,
    /// Says that `elzevir.toml` gives the format until the page saves one.
    pub from_file: Option<String>,
    /// Editable layouts and an empty form.
    pub profiles: Vec<ProfileForm>,
    /// Automatic destinations, in registry order.
    pub scopes: &'a [(String, String)],
    /// Whether the installation provides an author table.
    pub table_available: bool,
    /// Installed named sections.
    pub table_names: Vec<String>,
    /// What the last change did, as shown.
    pub notice: Option<String>,
    /// Why the last change was refused, as shown.
    pub refused: Option<String>,
}

/// One automatic barcode format on the catalog settings page.
pub struct BarcodeFormatChoice {
    /// The value sent: the format's name.
    pub value: &'static str,
    /// Its name as read.
    pub label: String,
    /// How it counts.
    pub hint: String,
    /// What it would give a new Item now, or why it gives none.
    pub next: String,
    /// Whether the next line names a problem, such as a branch without a prefix.
    pub warns: bool,
    /// The text of a link to the branches, where a prefix is typed, when the format
    /// needs one and no branch has it.
    pub branches_link: Option<String>,
    /// Whether it is chosen.
    pub selected: bool,
}

/// Form values of one named layout.
pub struct ProfileForm {
    /// Empty for the new profile.
    pub name: String,
    /// Primary or the classification source.
    pub scheme: String,
    /// Area for advisory shelf checks.
    pub shelf: &'static str,
    /// How the profile displays a local table number.
    pub digits: &'static str,
    /// Personal and family filing.
    pub personal: &'static str,
    /// Organization and meeting filing.
    pub corporate: &'static str,
    /// Automatic destination.
    pub scope: String,
    /// Empty selects the original table.
    pub table_name: String,
    /// Author notation method.
    pub method: &'static str,
    /// Title mark length.
    pub mark: &'static str,
    /// Edition frequency.
    pub edition: &'static str,
    /// Copy frequency.
    pub copy: &'static str,
    /// Component layout.
    pub layout: String,
    /// Separator between present parts.
    pub separator: String,
}
