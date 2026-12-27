// SPDX-License-Identifier: GPL-3.0-or-later
//! How the library is configured (docs/specs/operations/library-configuration.md).

use askama::Template;

use crate::I18n;

/// Every choice and every key of the server's file, or those a search finds.
#[derive(Template)]
#[template(path = "staff_configuration.html")]
pub struct StaffConfiguration<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What was searched for; empty shows everything.
    pub query: String,
    /// How many lines are shown, or that there is none.
    pub status: String,
    /// The pages found: address and name.
    pub screens: Vec<(&'static str, String)>,
    /// The library's choices, in the groups of their page.
    pub groups: Vec<ConfigurationGroup>,
    /// The keys of the server's file that are not choices.
    pub file: Vec<ConfigurationLine>,
}

/// Choices about one subject.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigurationGroup {
    /// The subject.
    pub name: String,
    /// Its choices.
    pub lines: Vec<ConfigurationLine>,
}

/// One value of the configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigurationLine {
    /// What it sets.
    pub what: String,
    /// Its name in the file, for a key of the file.
    pub key: Option<&'static str>,
    /// The value in force and where it comes from.
    pub value: String,
    /// The page where it is changed, and the words of the link.
    pub link: Option<(String, String)>,
    /// Why it is not changed on a page, or by whom.
    pub note: Option<String>,
}
