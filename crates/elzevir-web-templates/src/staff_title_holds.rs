// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of holds on the titles selected, for one patron
//! (docs/specs/circulation/holds.md, items 62 to 66).

use askama::Template;

use crate::{DeskOption, HoldItemChoice, HoldTitle, HoldVolumeChoice, I18n, Notice};

/// What the catalog and the library lists offer for holds on their titles.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TitleHolding {
    /// Nothing: the person does not place holds.
    #[default]
    Hidden,
    /// A hold on one title.
    One,
    /// A hold on each title selected, too.
    Several,
}

impl TitleHolding {
    /// Whether one title offers a hold.
    #[must_use]
    pub const fn one(self) -> bool {
        !matches!(self, Self::Hidden)
    }

    /// Whether a selection does.
    #[must_use]
    pub const fn several(self) -> bool {
        matches!(self, Self::Several)
    }
}

/// One of the patrons the typed words found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatronPick {
    /// The patron.
    pub id: i64,
    /// Their name.
    pub name: String,
    /// What tells them apart: the card number and the category.
    pub detail: String,
    /// Whether they are picked already.
    pub chosen: bool,
}

/// `GET /equipe/circulacao/reservar`.
#[derive(Template)]
#[template(path = "staff_title_holds.html")]
pub struct StaffTitleHolds<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's CSRF token.
    pub csrf: &'a str,
    /// Names this sending of the form, so that one sent twice is done once.
    pub send: String,
    /// The Items of the only title, to hold some of them instead of the next available
    /// (item 67); empty with several titles.
    pub items: Vec<HoldItemChoice>,
    /// The volumes of the only title, one of which the hold asks for.
    pub volumes: Vec<HoldVolumeChoice>,
    /// Whether several Items may be chosen.
    pub several_items: bool,
    /// The titles still to hold.
    pub titles: Vec<HoldTitle>,
    /// What was done or refused.
    pub notices: Vec<Notice>,
    /// The record of the patron whose holds were placed.
    pub record_url: Option<String>,
    /// The words the patrons shown were found by.
    pub found_by: String,
    /// The card number, CPF or name typed.
    pub patron: String,
    /// The patrons to pick from.
    pub picks: Vec<PatronPick>,
    /// The choice of the Item's own branch, where the library starts from it.
    pub pickup_of_item: Option<(&'static str, String)>,
    /// Whether that choice is the one selected.
    pub from_item: bool,
    /// The branches where a hold may be picked up.
    pub pickups: Vec<DeskOption>,
    /// Whether the hold may enter the queue on a later day.
    pub may_start_later: bool,
    /// The first day typed.
    pub first_day: String,
    /// The last day typed.
    pub last_day: String,
    /// The note typed.
    pub note: String,
}

impl StaffTitleHolds<'_> {
    /// Whether no Item is chosen, and so the next one available is.
    #[must_use]
    pub fn none_chosen(&self) -> bool {
        !self.items.iter().any(|item| item.chosen)
    }
}
