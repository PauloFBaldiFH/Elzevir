// SPDX-License-Identifier: GPL-3.0-or-later
//! The move dialog of an Instance (docs/specs/catalog/moving.md, items 24 to 26).

use askama::Template;

use crate::I18n;

/// The body of the move dialog: the Instance, its Work, the destination Work, what moves
/// with it, and "Remove the Work?" when the move empties its Work.
#[derive(Template)]
#[template(path = "staff_instance_move.html")]
pub struct InstanceMoveDialog<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The Instance.
    pub instance: i64,
    /// Its `row_version`, sent back with the command.
    pub version: i64,
    /// Its title.
    pub title: String,
    /// Place, publisher and date, as one line.
    pub imprint: Option<String>,
    /// Its Items, which move with it.
    pub items: u64,
    /// The Work it belongs to now.
    pub from: MoveWorkView,
    /// The destination, once found.
    pub to: Option<MoveWorkView>,
    /// The listing page that opens the destination's family after the move.
    pub family: Option<String>,
    /// What was typed for the destination.
    pub query: String,
    /// Why the destination cannot take the Instance, as a Fluent key.
    pub problem: Option<&'static str>,
    /// Whether the move empties the source Work, so the dialog asks whether to remove it.
    pub last: bool,
    /// Whether another Work relates to the source Work, which then cannot be removed.
    pub related: bool,
    /// Works found for what was typed, when it names none exactly.
    pub choices: Vec<crate::MoveChoice>,
}

/// A Work as the dialog names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveWorkView {
    /// Work id.
    pub id: i64,
    /// Title.
    pub title: String,
    /// Main agent.
    pub agent: Option<String>,
}

impl InstanceMoveDialog<'_> {
    /// "N Items move with it".
    #[must_use]
    pub fn items_text(&self) -> String {
        self.t
            .get_numbers("move-instance-items", &[("count", self.items)])
    }

    /// "Record N".
    #[must_use]
    pub fn record_text(&self) -> String {
        self.t.get_numbers(
            "move-record",
            &[("id", u64::try_from(self.instance).unwrap_or_default())],
        )
    }

    /// "Work N".
    #[must_use]
    pub fn work_text(&self, work: &MoveWorkView) -> String {
        self.t.get_numbers(
            "move-work-number",
            &[("id", u64::try_from(work.id).unwrap_or_default())],
        )
    }

    /// Whether "Move" can be pressed once "Remove the Work?" is answered.
    #[must_use]
    pub fn ready(&self) -> bool {
        self.to.is_some() && self.problem.is_none()
    }
}
