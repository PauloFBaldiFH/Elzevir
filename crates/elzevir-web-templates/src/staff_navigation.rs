// SPDX-License-Identifier: GPL-3.0-or-later
//! The page where a staff account chooses what its navigation puts first
//! (docs/specs/interface/personal-navigation.md).

use askama::Template;

use crate::I18n;

/// `/equipe/navegacao`: pinned screens, their letters and the order of the modules.
#[derive(Template)]
#[template(path = "staff_navigation.html")]
pub struct StaffNavigation<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token.
    pub csrf: &'a str,
    /// The revision the form is drawn from.
    pub revision: i64,
    /// What was just done.
    pub notice: Option<String>,
    /// Why the choices were not saved.
    pub refused: Option<String>,
    /// How many stored screens are not listed, because the account may not open them now.
    pub left_out: Option<String>,
    /// One line per screen that may be pinned, in order.
    pub rows: Vec<PinRow>,
    /// The screens this account may pin, by hub.
    pub groups: Vec<PinGroup>,
    /// The letters it may give.
    pub letters: Vec<char>,
    /// The hubs this account opens, each with its place.
    pub hubs: Vec<HubPlace>,
}

/// One line of the pinned screens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinRow {
    /// Its number, from 1.
    pub number: usize,
    /// The route chosen; empty for none.
    pub screen: String,
    /// The letter chosen.
    pub letter: Option<char>,
}

/// The screens of one hub, for the lists of the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinGroup {
    /// The hub's name.
    pub name: String,
    /// Route and name of each screen.
    pub screens: Vec<(&'static str, String)>,
}

/// A hub and its place among the modules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HubPlace {
    /// The hub's key.
    pub key: &'static str,
    /// The hub's name.
    pub name: String,
    /// Its place, from 1.
    pub place: usize,
}
