// SPDX-License-Identifier: GPL-3.0-or-later
//! The fields of the message preferences, the same on the patron's form, the OPAC account
//! and each category of the notices screen (docs/specs/circulation/due-notices.md, items 1
//! to 3; docs/specs/circulation/message-preferences.md, item 6).

/// A language the library's messages may come in
/// (docs/specs/circulation/notice-language.md, item 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticeLanguageChoice {
    /// The value the form sends: the language's tag, empty for the library's.
    pub value: &'static str,
    /// The tag, for `lang`.
    pub tag: &'static str,
    /// Its name in itself.
    pub name: &'static str,
    /// Whether it is the patron's.
    pub chosen: bool,
}

/// Whether a message is wanted by e-mail, and as a digest.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DueNoticeChoice {
    /// The notice is wanted.
    pub chosen: bool,
    /// One notice for all the loans due that day.
    pub digest: bool,
    /// Wanted by message to the phone.
    pub mobile: bool,
}

/// What the fields show.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag shows the boxes of one message, on its own"
)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueNoticesForm {
    /// Added to each field's name: empty, or `.` and the category's id.
    pub suffix: String,
    /// Whether the boxes of the messages to the phone are shown: only when the library has
    /// a channel (message-preferences.md, item 22).
    pub mobile: bool,
    /// Whether the purchase suggestion message is shown: only while the library takes
    /// suggestions (docs/specs/acquisitions/suggestions.md, item 24).
    pub suggestions: bool,
    /// Whether the new serial issue message is shown: only with serials
    /// (docs/specs/serials/history-and-alerts.md, item 28).
    pub serials: bool,
    /// Whether the message of an enrolment about to end is shown: only while the library
    /// tells it (docs/specs/circulation/expiry-notices.md, item 2).
    pub expiries: bool,
    /// Whether the reminder of a hold waiting is shown: only while the library sends it
    /// (docs/specs/circulation/hold-reminder.md, item 2).
    pub hold_reminders: bool,
    /// Whether the checkout message also tells of renewals: only while the library sends
    /// their notice (docs/specs/circulation/renewal-and-hold-placed-notices.md, item 3).
    pub renewals: bool,
    /// Whether the message of a request to another library is shown: only while the library
    /// has them (docs/specs/circulation/interlibrary-loan.md, item 60).
    pub requests: bool,
    /// Whether the box of the loans asked back shows.
    pub recalls: bool,
    /// The notice before the due date.
    pub advance: DueNoticeChoice,
    /// Its days before the due date.
    pub days: u8,
    /// The notice on the due date.
    pub due: DueNoticeChoice,
    /// The result notice of the automatic renewals.
    pub renewal: DueNoticeChoice,
    /// A hold waiting for pickup.
    pub hold: DueNoticeChoice,
    /// A checkout; no digest.
    pub checkout: DueNoticeChoice,
    /// A check-in; no digest.
    pub checkin: DueNoticeChoice,
    /// The library's answer to a purchase suggestion; no digest.
    pub suggestion: DueNoticeChoice,
    /// The alert of a new serial issue; no digest.
    pub serial: DueNoticeChoice,
    /// The enrolment is about to end; no digest.
    pub expiry: DueNoticeChoice,
    /// The reminder of a hold waiting for pickup; no digest.
    pub hold_reminder: DueNoticeChoice,
    /// What becomes of a request to another library; no digest.
    pub request: DueNoticeChoice,
    /// The message that a loan was asked back.
    pub recall: DueNoticeChoice,
    /// The languages the messages may come in, the library's first; none while the library
    /// offers one language, and in the fields of a category.
    pub languages: Vec<NoticeLanguageChoice>,
}

/// The part of a page that sets a patron's notices before and on the due date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueNoticesSection {
    /// Where its form posts.
    pub action: String,
    /// The fields.
    pub form: DueNoticesForm,
    /// The mark of what the fields showed, which the form sends back.
    pub read: String,
    /// Whether the patron has no e-mail address, so no notice goes out.
    pub no_email: bool,
    /// The patron has an e-mail address, but not the one the library sends notices to.
    pub other_email: bool,
    /// Where the automatic renewal form posts, and whether it is on.
    pub auto_renew: (String, bool),
    /// Message key of what the last change did.
    pub notice: Option<&'static str>,
    /// Message key of why the last change was refused.
    pub error: Option<&'static str>,
}
