// SPDX-License-Identifier: GPL-3.0-or-later
//! The dialog that moves a Work to another Hub or out of its own
//! (docs/specs/catalog/moving.md, item 42).

use askama::Template;

use crate::{I18n, MoveChoice};

/// The body of the dialog.
#[derive(Template)]
#[template(path = "staff_work_move.html")]
pub struct WorkMoveDialog<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The Work.
    pub work: i64,
    /// Its `row_version`, sent back with the command.
    pub version: i64,
    /// Its title.
    pub title: String,
    /// Its main agent.
    pub agent: Option<String>,
    /// The Hub it is in.
    pub from: Option<MoveHubView>,
    /// Where it goes, once chosen.
    pub to: Option<MoveHubTo>,
    /// The listing page that opens the family of the Work after the move.
    pub family: Option<String>,
    /// What was typed for the destination.
    pub query: String,
    /// Why the Work cannot go there.
    pub problem: Option<String>,
    /// What to ask about the Hub the move empties.
    pub emptied: Option<MoveEmptiedHub>,
    /// Hubs found for what was typed, when it names none exactly.
    pub choices: Vec<MoveChoice>,
}

/// A Hub as the dialog names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveHubView {
    /// Its number.
    pub id: i64,
    /// Its title.
    pub title: String,
    /// "Hub N".
    pub number: String,
}

/// Where the Work goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MoveHubTo {
    /// To this Hub.
    Hub(MoveHubView),
    /// To none.
    Out,
}

/// The Hub that the move leaves without Works.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveEmptiedHub {
    /// What becomes of it?
    pub question: String,
    /// Why it can only stay.
    pub kept: Option<String>,
}

impl WorkMoveDialog<'_> {
    /// "Work N".
    #[must_use]
    pub fn work_text(&self) -> String {
        self.t.get_numbers(
            "move-work-number",
            &[("id", u64::try_from(self.work).unwrap_or_default())],
        )
    }

    /// The number of the destination Hub.
    #[must_use]
    pub const fn to_hub(&self) -> Option<i64> {
        match &self.to {
            Some(MoveHubTo::Hub(hub)) => Some(hub.id),
            _ => None,
        }
    }

    /// Whether the Work can still be taken out of its Hub.
    #[must_use]
    pub const fn can_leave(&self) -> bool {
        self.from.is_some() && !matches!(self.to, Some(MoveHubTo::Out))
    }

    /// Whether "Move" can be pressed once the question is answered.
    #[must_use]
    pub const fn ready(&self) -> bool {
        self.to.is_some() && self.problem.is_none()
    }
}
