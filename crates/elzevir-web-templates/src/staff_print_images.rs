// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages of library images, a tab of labels and cards
//! (docs/specs/circulation/patron-cards.md, item 10).

use askama::Template;

use crate::{I18n, Notice, PrintTab};

/// One library image in the list (item 10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageRow {
    /// Where its form opens.
    pub url: String,
    /// Where its file is served, for the thumbnail.
    pub file: String,
    /// Its name.
    pub name: String,
    /// Its type, as shown.
    pub kind: String,
    /// Its size in pixels, as shown.
    pub pixels: String,
    /// Its size in kilobytes, as shown.
    pub size: String,
    /// Whether it is retired.
    pub retired: bool,
    /// How many card designs place it.
    pub uses: String,
}

/// What a stored image's form shows of its file (item 10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageFacts {
    /// Where its file is served.
    pub file: String,
    /// Its type, size in pixels and in kilobytes, as shown.
    pub summary: String,
    /// Whether it is retired.
    pub retired: bool,
    /// How many card designs place it, as shown; deleting is refused while any does.
    pub uses: String,
}

/// The form of one library image (items 8 and 9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageForm {
    /// Where the form posts.
    pub action: String,
    /// The image's version; `None` for a new one.
    pub row_version: Option<i64>,
    /// The name as typed.
    pub name: String,
    /// The refusal of the name, if any.
    pub name_error: Option<String>,
    /// The refusal of the file, if any.
    pub file_error: Option<String>,
    /// The stored file; `None` for a new image.
    pub stored: Option<ImageFacts>,
    /// Whether the second click of a delete is asked for.
    pub confirm_delete: bool,
}

/// The list of library images (item 10).
#[derive(Template)]
#[template(path = "staff_print_images.html")]
pub struct StaffPrintImages<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The tabs of the labels and cards pages.
    pub tabs: Vec<PrintTab>,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// The images, by name.
    pub rows: Vec<ImageRow>,
    /// The limit's text: how many images the library keeps of the most it may.
    pub count: String,
}

/// The page of one library image, new or stored (items 8 to 10).
#[derive(Template)]
#[template(path = "staff_print_image.html")]
pub struct StaffPrintImage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The tabs of the labels and cards pages.
    pub tabs: Vec<PrintTab>,
    /// What the last change did.
    pub notices: Vec<Notice>,
    /// The page's title.
    pub title: String,
    /// The form.
    pub form: ImageForm,
}
