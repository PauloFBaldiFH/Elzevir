// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of the system's health (docs/specs/operations/system-health.md, items 1 to 13).

use askama::Template;

use crate::I18n;

/// Every part of the system.
#[derive(Template)]
#[template(path = "staff_health.html")]
pub struct StaffHealth<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// How many parts need attention.
    pub troubled: u64,
    /// The parts.
    pub parts: Vec<HealthPart>,
}

/// One part of the system, in words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthPart {
    /// Its name.
    pub name: String,
    /// What it is for.
    pub about: String,
    /// How it is now.
    pub now: Vec<String>,
    /// What is wrong, and what to do about each.
    pub troubles: Vec<String>,
    /// Where to see more: the address and its text.
    pub link: Option<(String, String)>,
}
