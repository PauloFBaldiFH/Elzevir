// SPDX-License-Identifier: GPL-3.0-or-later
//! A subscription's history as staff edit it: its dates, its received and missing lists
//! and its two notes (docs/specs/serials/history-and-alerts.md, items 1 to 5).

use jiff::civil::Date;

use super::receiving::HistoryLists;
use super::subscription::MAX_NOTE_CHARS;

/// Most characters of a received or missing list (item 4).
pub const MAX_LIST_CHARS: usize = 100_000;

/// Most issues each view shows, for the settings and a subscription's own counts
/// (item 5).
pub const MAX_ISSUE_COUNT: u8 = 100;

/// How many of the latest issues a view shows: 1 to [`MAX_ISSUE_COUNT`] (item 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IssueCount(u8);

impl IssueCount {
    /// The count of a view without a setting (Koha's `StaffSerialIssueDisplayCount` and
    /// `OPACSerialIssueDisplayCount` defaults).
    pub const DEFAULT: Self = Self(3);

    /// `count`, or none when it is not 1 to [`MAX_ISSUE_COUNT`].
    #[must_use]
    pub const fn new(count: u8) -> Option<Self> {
        if count >= 1 && count <= MAX_ISSUE_COUNT {
            Some(Self(count))
        } else {
            None
        }
    }

    /// The count a library typed, or none when it is not 1 to [`MAX_ISSUE_COUNT`].
    #[must_use]
    pub fn typed(count: u32) -> Option<Self> {
        u8::try_from(count).ok().and_then(Self::new)
    }

    /// The number of issues.
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }

    /// The subscription's own count when it has one, else this one (item 5).
    #[must_use]
    pub fn or_own(self, own: Option<u8>) -> Self {
        own.and_then(Self::new).unwrap_or(self)
    }
}

impl Default for IssueCount {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// A subscription's history (item 1; Koha: `subscriptionhistory`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct History {
    /// When the subscription started for the library; none only for a history read
    /// from Koha without one.
    pub start: Option<Date>,
    /// When it ended for the library.
    pub end: Option<Date>,
    /// The received and missing lists, as kept.
    pub lists: HistoryLists,
    /// What the library still has of the received list (receiving.md, item 9.6).
    pub held: String,
    /// The note for staff (Koha: `librariannote`).
    pub staff_note: Option<String>,
    /// The note for the public (Koha: `opacnote`).
    pub public_note: Option<String>,
}

/// The history as the form sends it, before its rules (item 4).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct HistoryForm {
    /// The start date.
    pub start: Option<Date>,
    /// The end date.
    pub end: Option<Date>,
    /// The received list as typed.
    pub received: String,
    /// The missing list as typed.
    pub missing: String,
    /// The staff note as typed.
    pub staff_note: String,
    /// The public note as typed.
    pub public_note: String,
}

/// Why a history is refused (item 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HistoryRefusal {
    /// There is no start date.
    NoStart,
    /// The end date comes before the start date.
    EndBeforeStart,
    /// The received list is over [`MAX_LIST_CHARS`].
    ReceivedTooLong,
    /// The missing list is over [`MAX_LIST_CHARS`].
    MissingTooLong,
    /// The staff note is over the notes' limit.
    StaffNoteTooLong,
    /// The public note is over the notes' limit.
    PublicNoteTooLong,
}

impl HistoryRefusal {
    /// The Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::NoStart => "history-error-no-start",
            Self::EndBeforeStart => "history-error-end-before-start",
            Self::ReceivedTooLong => "history-error-received-too-long",
            Self::MissingTooLong => "history-error-missing-too-long",
            Self::StaffNoteTooLong => "history-error-staff-note-too-long",
            Self::PublicNoteTooLong => "history-error-public-note-too-long",
        }
    }
}

impl HistoryForm {
    /// The history the form makes, or every reason to refuse it. A leading `; ` goes
    /// from each list and from the public note, as Koha strips them; an empty note is
    /// none.
    ///
    /// Koha: `C4::Serials::ModSubscriptionHistory`
    ///
    /// # Errors
    /// Every [`HistoryRefusal`] that applies, in the order of the form.
    pub fn checked(self) -> Result<History, Vec<HistoryRefusal>> {
        let mut refusals = Vec::new();
        match (self.start, self.end) {
            (None, _) => refusals.push(HistoryRefusal::NoStart),
            (Some(start), Some(end)) if end < start => {
                refusals.push(HistoryRefusal::EndBeforeStart);
            }
            _ => {}
        }
        let received = without_leading_separator(&self.received);
        let missing = without_leading_separator(&self.missing);
        if received.chars().count() > MAX_LIST_CHARS {
            refusals.push(HistoryRefusal::ReceivedTooLong);
        }
        if missing.chars().count() > MAX_LIST_CHARS {
            refusals.push(HistoryRefusal::MissingTooLong);
        }
        let staff_note = note(&self.staff_note);
        let public_note = note(without_leading_separator(&self.public_note));
        if too_long(staff_note.as_deref()) {
            refusals.push(HistoryRefusal::StaffNoteTooLong);
        }
        if too_long(public_note.as_deref()) {
            refusals.push(HistoryRefusal::PublicNoteTooLong);
        }
        if !refusals.is_empty() {
            return Err(refusals);
        }
        Ok(History {
            start: self.start,
            end: self.end,
            held: received.to_owned(),
            lists: HistoryLists {
                received: received.to_owned(),
                missing: missing.to_owned(),
            },
            staff_note,
            public_note,
        })
    }
}

/// `text` without one leading `; `, as Koha's `s/^; //`.
fn without_leading_separator(text: &str) -> &str {
    text.strip_prefix("; ").unwrap_or(text)
}

/// A note as stored: trimmed, none when empty.
fn note(text: &str) -> Option<String> {
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn too_long(note: Option<&str>) -> bool {
    note.is_some_and(|note| note.chars().count() > MAX_NOTE_CHARS)
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    fn form() -> HistoryForm {
        HistoryForm {
            start: Some(date(2025, 1, 15)),
            end: None,
            received: "; No. 1; No. 2".to_owned(),
            missing: "not issued No. 3".to_owned(),
            staff_note: "  ".to_owned(),
            public_note: "; Coleção completa desde 2025".to_owned(),
        }
    }

    #[test]
    fn a_count_is_one_to_a_hundred_and_a_subscription_may_set_its_own() {
        assert_eq!(IssueCount::new(0), None);
        assert_eq!(IssueCount::new(101), None);
        assert_eq!(IssueCount::new(100).map(IssueCount::get), Some(100));
        assert_eq!(IssueCount::default().get(), 3);
        assert_eq!(IssueCount::DEFAULT.or_own(Some(7)).get(), 7);
        // A stored count out of range reads as none.
        assert_eq!(IssueCount::DEFAULT.or_own(Some(0)).get(), 3);
        assert_eq!(IssueCount::DEFAULT.or_own(None).get(), 3);
    }

    #[test]
    fn a_leading_separator_goes_from_the_lists_and_the_public_note() {
        let history = form().checked().unwrap();
        assert_eq!(history.lists.received, "No. 1; No. 2");
        assert_eq!(history.lists.missing, "not issued No. 3");
        assert_eq!(
            history.public_note.as_deref(),
            Some("Coleção completa desde 2025")
        );
        assert_eq!(history.staff_note, None);
    }

    #[test]
    fn the_dates_and_limits_refuse_together() {
        let refused = HistoryForm {
            start: Some(date(2025, 1, 15)),
            end: Some(date(2024, 12, 31)),
            received: "x".repeat(MAX_LIST_CHARS + 1),
            staff_note: "y".repeat(MAX_NOTE_CHARS + 1),
            ..form()
        }
        .checked();
        assert_eq!(
            refused,
            Err(vec![
                HistoryRefusal::EndBeforeStart,
                HistoryRefusal::ReceivedTooLong,
                HistoryRefusal::StaffNoteTooLong,
            ])
        );
        let no_start = HistoryForm {
            start: None,
            ..form()
        }
        .checked();
        assert_eq!(no_start, Err(vec![HistoryRefusal::NoStart]));
    }

    #[test]
    fn the_same_day_may_start_and_end_it() {
        let day = date(2025, 6, 1);
        let history = HistoryForm {
            start: Some(day),
            end: Some(day),
            ..form()
        }
        .checked()
        .unwrap();
        assert_eq!(history.end, Some(day));
    }
}
