// SPDX-License-Identifier: GPL-3.0-or-later
//! One purchase suggestion as the staff open and edit it, and the staff who may manage it
//! (docs/specs/acquisitions/suggestions.md, items 18 and 19).

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::purchase_suggestions::{
    MAX_NOTE_CHARS, Suggestion, SuggestionField, SuggestionFields, SuggestionId, SuggestionRefusal,
    checked_fields,
};
use crate::read_mark::ReadMark;
use crate::staff::StaffId;
use crate::suggestion_cost::{CostRead, SuggestionCost};
use crate::suggestion_worklist::WorklistPatron;

/// A suggestion as the staff save it from its page (item 18).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuggestionUpdate {
    /// Which suggestion.
    pub id: SuggestionId,
    /// Every field of item 1, through [`checked_fields`].
    pub fields: SuggestionFields,
    /// The staff note; emptied when `None`.
    pub staff_note: Option<String>,
    /// The manager; none when `None`.
    pub manager: Option<StaffId>,
    /// The fund and price (budgets item 21), which the writer computes the total of;
    /// `None` leaves the stored ones as they are.
    pub cost: Option<SuggestionCost>,
    /// Today in the library time zone, the day of the last change.
    pub today: Date,
    /// What the form had read, so that someone else's change is not undone.
    #[serde(default)]
    pub read: Option<ReadMark>,
}

impl SuggestionUpdate {
    /// The update when it may go to the writer: the fields through [`checked_fields`] and
    /// a staff note, trimmed, of at most [`MAX_NOTE_CHARS`] characters.
    ///
    /// # Errors
    /// The refusal of the first rule broken.
    pub fn checked(
        id: SuggestionId,
        fields: SuggestionFields,
        staff_note: Option<String>,
        manager: Option<StaffId>,
        cost: Option<SuggestionCost>,
        today: Date,
    ) -> Result<Self, SuggestionRefusal> {
        let fields = checked_fields(fields)?;
        let staff_note = staff_note
            .map(|note| note.trim().to_owned())
            .filter(|note| !note.is_empty());
        if staff_note
            .as_ref()
            .is_some_and(|note| note.chars().count() > MAX_NOTE_CHARS)
        {
            return Err(SuggestionRefusal::BadField(SuggestionField::Note));
        }
        Ok(Self {
            id,
            fields,
            staff_note,
            manager,
            cost,
            today,
            read: None,
        })
    }

    /// The same update, refused when the suggestion is not as `read` any more.
    #[must_use]
    pub fn reading(self, read: Option<ReadMark>) -> Self {
        Self { read, ..self }
    }
}

/// A day and the staff account that marked it, by login; `None` once the account is gone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaffMark {
    /// The day.
    pub on: Date,
    /// The account's login.
    pub by: Option<String>,
}

/// A suggestion with what only the staff see of it (item 18).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuggestionRecord {
    /// The suggestion as the reader made it and where it stands.
    pub suggestion: Suggestion,
    /// The patron who suggested it, if any.
    pub patron: Option<WorklistPatron>,
    /// The login of the staff account that typed it, for a staff suggestion.
    pub created_by: Option<String>,
    /// The last status change (Koha `manageddate`, `managedby`).
    pub managed: Option<StaffMark>,
    /// When it was accepted (Koha `accepteddate`, `acceptedby`).
    pub accepted: Option<StaffMark>,
    /// When it was rejected (Koha `rejecteddate`, `rejectedby`).
    pub rejected: Option<StaffMark>,
    /// The last edit (Koha `lastmodificationdate`, `lastmodificationby`).
    pub changed: Option<StaffMark>,
    /// The manager (item 19).
    pub manager: Option<StaffId>,
    /// The staff note.
    pub staff_note: Option<String>,
    /// The fund, price and total (budgets item 21).
    pub cost: CostRead,
}

impl SuggestionRecord {
    /// The mark of what its form shows. The status has a form of its own.
    #[must_use]
    pub fn mark(&self) -> ReadMark {
        ReadMark::of(&(
            &self.suggestion.fields,
            &self.staff_note,
            self.manager,
            self.cost.cost,
        ))
    }
}

/// A staff account that may manage suggestions (item 19).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagerChoice {
    /// The account.
    pub id: StaffId,
    /// Its login.
    pub login: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn an_update_checks_the_fields_and_the_staff_note() {
        let today = date(2026, 12, 6);
        let fields = SuggestionFields {
            title: "  Um livro ".to_owned(),
            ..SuggestionFields::default()
        };
        let update = SuggestionUpdate::checked(
            SuggestionId(1),
            fields.clone(),
            Some("   ".to_owned()),
            None,
            None,
            today,
        )
        .unwrap();
        assert_eq!(update.fields.title, "Um livro");
        assert_eq!(update.staff_note, None);
        assert_eq!(
            SuggestionUpdate::checked(
                SuggestionId(1),
                fields.clone(),
                Some("x".repeat(MAX_NOTE_CHARS + 1)),
                None,
                None,
                today,
            ),
            Err(SuggestionRefusal::BadField(SuggestionField::Note))
        );
        assert_eq!(
            SuggestionUpdate::checked(
                SuggestionId(1),
                SuggestionFields::default(),
                None,
                None,
                None,
                today
            ),
            Err(SuggestionRefusal::BadField(SuggestionField::Title))
        );
    }
}
