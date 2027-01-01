// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's own style: the page that writes it and the sample it is seen on
//! (docs/specs/interface/library-style.md, items 11 to 15).

use askama::Template;

use crate::I18n;

/// `GET /equipe/admin/estilo`.
#[derive(Template)]
#[template(path = "staff_library_style.html")]
pub struct StaffLibraryStyle<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The version the form edits.
    pub row_version: i64,
    /// The style as it is being written.
    pub source: String,
    /// Whether the public pages have a style now.
    pub shown: bool,
    /// What of it does not enter.
    pub left_out: Vec<StyleLeftOut>,
    /// How many more there are than those listed.
    pub more_left_out: Option<String>,
    /// The parts that would be hard to read, each in a sentence.
    pub faint: Vec<String>,
    /// The address of the sample, which takes the theme after it.
    pub sample: String,
    /// The parts a style may name.
    pub parts: Vec<StylePart>,
    /// The kinds of property, each with the names of its own.
    pub properties: Vec<(String, &'static str)>,
    /// The styles published before, the latest first.
    pub former: Vec<StyleFormer>,
    /// What the last change did.
    pub notice: Option<String>,
    /// Why the last change was refused.
    pub refused: Option<String>,
}

/// One piece of a style that did not enter.
pub struct StyleLeftOut {
    /// Its line.
    pub line: u32,
    /// What was written.
    pub piece: String,
    /// Why, in words.
    pub why: String,
}

/// One part of the pages.
pub struct StylePart {
    /// The name a style writes.
    pub name: &'static str,
    /// What it is.
    pub is: String,
    /// The kinds of property it takes.
    pub takes: String,
}

/// One style published before.
pub struct StyleFormer {
    /// When, and by whom.
    pub said: String,
    /// The address that opens it in the form.
    pub address: String,
}

/// `GET /equipe/admin/estilo/amostra`: every part, with invented texts.
#[derive(Template)]
#[template(path = "library_style_sample.html")]
pub struct LibraryStyleSample<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// `light` or `dark`.
    pub theme: &'static str,
    /// The address of the style being written.
    pub sheet: String,
}
