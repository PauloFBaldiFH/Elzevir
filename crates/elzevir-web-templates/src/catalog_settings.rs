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
    /// The kinds of library a new profile can start from.
    pub starters: Vec<StarterChoice>,
    /// Inspection of the loaded snapshot, independent of profile edits.
    pub inspection: Option<TableInspection>,
    /// Installed named sections.
    pub table_names: Vec<String>,
    /// What the last change did, as shown.
    pub notice: Option<String>,
    /// Why the last change was refused, as shown.
    pub refused: Option<String>,
}

/// A kind of library a new call number profile can start from.
pub struct StarterChoice {
    /// Its name in the address.
    pub code: &'static str,
    /// Its name as read.
    pub label: String,
    /// A fictional call number it gives.
    pub example: String,
    /// Whether the new form shows it.
    pub selected: bool,
}

impl StaffCatalogSettings<'_> {
    /// Whether a kind of library was chosen, so the new form opens.
    fn started(&self) -> bool {
        self.starters.iter().any(|starter| starter.selected)
    }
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
    /// Why the number rule does not fit the declared system of the section it reads.
    pub misfit: Option<String>,
    /// Personal and family filing.
    pub personal: &'static str,
    /// Organization and meeting filing.
    pub corporate: &'static str,
    /// Which title files.
    pub title: &'static str,
    /// Whether a translation gets the letters of its language.
    pub translation: &'static str,
    /// Who a biography stands under.
    pub biography: &'static str,
    /// Who criticism of an author's work stands under.
    pub criticism: &'static str,
    /// Where a collection stands when its main entry only organized it.
    pub compiled: &'static str,
    /// What tells apart the papers of the editions of one event.
    pub event: &'static str,
    /// Whether the translator's initial follows the language.
    pub translator: &'static str,
    /// The letters of each language.
    pub language_letters: String,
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

/// Bounded view of a single author table section.
#[derive(Default)]
pub struct TableInspection {
    /// Whether this request opened the inspector.
    pub open: bool,
    /// Installed identifiers and counts.
    pub sections: Vec<(String, usize)>,
    /// Requested identifier.
    pub selected: String,
    /// Missing section in a stale request.
    pub missing: bool,
    /// The selected managed version failed verification.
    pub unverified: bool,
    /// Where generation reads the selected section, one sentence per line.
    pub origin: Vec<String>,
    /// Profiles using the selected table.
    pub users: Vec<String>,
    /// Which of those profiles have a number rule made for another system.
    pub misfit: Option<String>,
    /// Typed heading.
    pub heading: String,
    /// Filing key.
    pub key: String,
    /// Match explanation.
    pub reason: String,
    /// Matched heading, number and file line.
    pub result: Option<(String, String, usize)>,
    /// Localized issue names and source line lists.
    pub diagnostics: Vec<(String, String)>,
    /// Line, heading, digits and match flag.
    pub rows: Vec<(usize, String, String, bool)>,
    /// One-based current page.
    pub page: usize,
    /// Last page.
    pub pages: usize,
    /// Saved versions of the selected managed section, newest first.
    pub versions: Vec<VersionRow>,
    /// Latest revision of the selected section, which a rollback names.
    pub revision: i64,
    /// Fingerprint of the profiles that use the selected section, which a rollback names.
    pub impact: String,
}

/// One saved version in the version list of a managed section.
pub struct VersionRow {
    /// Creation revision, zero for the startup file captured at takeover.
    pub version: i64,
    /// Declared source.
    pub source: String,
    /// Declared edition.
    pub edition: String,
    /// Declared notation system in words, or that none was declared.
    pub system: String,
    /// Profiles whose number rule would not fit this version, for the rollback question.
    pub misfit: Option<String>,
    /// The start of the content digest, to tell versions apart.
    pub digest: String,
    /// Whether generation reads this version now.
    pub selected: bool,
}
