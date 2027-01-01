// SPDX-License-Identifier: GPL-3.0-or-later
//! Purchase suggestions: what a reader or staff type, the library's form settings, the
//! writes and the reads (docs/specs/acquisitions/suggestions.md, items 1 to 14 and 23).
//!
//! The statuses and the reader's limits are pure rules in
//! [`elzevir_domain::suggestion`]; this module holds the fields and the commands.

use std::collections::BTreeSet;

use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::opac_policy::OpacPolicy;
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use elzevir_domain::suggestion::{FieldUse, LimitRefusal, SuggestionLimits, SuggestionStatus};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::material::ContentKind;
use crate::staff::StaffId;

/// Most characters of the title and of each short text field (item 1).
pub const MAX_TEXT_CHARS: usize = 255;
/// Most characters of an ISBN as typed (Koha `isbn` is `varchar(30)`).
pub const MAX_ISBN_CHARS: usize = 30;
/// Most characters of the reader's note.
pub const MAX_NOTE_CHARS: usize = 2_000;
/// Most characters of a reason's name (item 13).
pub const MAX_REASON_CHARS: usize = 100;
/// The largest year of publication.
pub const MAX_YEAR: u16 = 9_999;
/// The largest quantity.
pub const MAX_QUANTITY: u16 = 999;

/// A stored suggestion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SuggestionId(pub i64);

/// A field of the suggestion form besides the title, which is always shown and required
/// (item 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum SuggestionField {
    /// The title; never hidden, always required.
    Title,
    /// Author.
    Author,
    /// Publisher.
    Publisher,
    /// Place of publication.
    Place,
    /// Series.
    Series,
    /// ISBN as typed.
    Isbn,
    /// Year of publication.
    Year,
    /// How many copies.
    Quantity,
    /// Content category of the official list.
    Format,
    /// The reader's reason, from the library's list.
    Reason,
    /// The reader's note.
    Note,
    /// The branch where the reader wants it.
    Branch,
}

impl SuggestionField {
    /// Every field, in the form's order.
    pub const ALL: [Self; 12] = [
        Self::Title,
        Self::Author,
        Self::Publisher,
        Self::Place,
        Self::Series,
        Self::Isbn,
        Self::Year,
        Self::Quantity,
        Self::Format,
        Self::Reason,
        Self::Note,
        Self::Branch,
    ];

    /// The field's name in forms and in `elzevir.toml`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Author => "author",
            Self::Publisher => "publisher",
            Self::Place => "place",
            Self::Series => "series",
            Self::Isbn => "isbn",
            Self::Year => "year",
            Self::Quantity => "quantity",
            Self::Format => "format",
            Self::Reason => "reason",
            Self::Note => "note",
            Self::Branch => "branch",
        }
    }

    /// The field of a name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|field| field.name() == name)
    }
}

/// What a reader or staff typed, checked by [`checked_fields`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuggestionFields {
    /// Title, required.
    pub title: String,
    /// Author.
    pub author: Option<String>,
    /// Publisher.
    pub publisher: Option<String>,
    /// Place of publication.
    pub place: Option<String>,
    /// Series.
    pub series: Option<String>,
    /// ISBN as typed.
    pub isbn: Option<String>,
    /// Year of publication.
    pub year: Option<u16>,
    /// How many copies.
    pub quantity: Option<u16>,
    /// Content category, by [`ContentKind::name`].
    pub format: Option<String>,
    /// The reader's reason, by name as it was chosen (item 13).
    pub reason: Option<String>,
    /// The reader's note.
    pub note: Option<String>,
    /// Where the reader wants it.
    pub branch: Option<BranchId>,
}

impl SuggestionFields {
    /// Whether `field` has a value.
    #[must_use]
    pub const fn has(&self, field: SuggestionField) -> bool {
        match field {
            SuggestionField::Title => !self.title.is_empty(),
            SuggestionField::Author => self.author.is_some(),
            SuggestionField::Publisher => self.publisher.is_some(),
            SuggestionField::Place => self.place.is_some(),
            SuggestionField::Series => self.series.is_some(),
            SuggestionField::Isbn => self.isbn.is_some(),
            SuggestionField::Year => self.year.is_some(),
            SuggestionField::Quantity => self.quantity.is_some(),
            SuggestionField::Format => self.format.is_some(),
            SuggestionField::Reason => self.reason.is_some(),
            SuggestionField::Note => self.note.is_some(),
            SuggestionField::Branch => self.branch.is_some(),
        }
    }

    /// Empties `field`; the title is never emptied.
    pub fn clear(&mut self, field: SuggestionField) {
        match field {
            SuggestionField::Title => {}
            SuggestionField::Author => self.author = None,
            SuggestionField::Publisher => self.publisher = None,
            SuggestionField::Place => self.place = None,
            SuggestionField::Series => self.series = None,
            SuggestionField::Isbn => self.isbn = None,
            SuggestionField::Year => self.year = None,
            SuggestionField::Quantity => self.quantity = None,
            SuggestionField::Format => self.format = None,
            SuggestionField::Reason => self.reason = None,
            SuggestionField::Note => self.note = None,
            SuggestionField::Branch => self.branch = None,
        }
    }
}

/// The text trimmed, `None` when empty, refused when longer than `max` or with a control
/// character (a line break only in the note).
fn checked_text(
    text: Option<String>,
    max: usize,
    multiline: bool,
    field: SuggestionField,
) -> Result<Option<String>, SuggestionRefusal> {
    let Some(text) = text else {
        return Ok(None);
    };
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let control = text
        .chars()
        .any(|c| c.is_control() && !(multiline && (c == '\n' || c == '\r' || c == '\t')));
    if control || text.chars().count() > max {
        return Err(SuggestionRefusal::BadField(field));
    }
    Ok(Some(text.to_owned()))
}

/// The fields as stored: texts trimmed and bounded, numbers in range, the format one of
/// the official content categories (item 1).
///
/// # Errors
/// [`SuggestionRefusal::BadField`] for the first field that breaks its rule, and for an
/// empty title.
pub fn checked_fields(fields: SuggestionFields) -> Result<SuggestionFields, SuggestionRefusal> {
    use SuggestionField as F;
    let title = checked_text(Some(fields.title), MAX_TEXT_CHARS, false, F::Title)?
        .ok_or(SuggestionRefusal::BadField(F::Title))?;
    let year = match fields.year {
        Some(year) if year == 0 || year > MAX_YEAR => {
            return Err(SuggestionRefusal::BadField(F::Year));
        }
        year => year,
    };
    let quantity = match fields.quantity {
        Some(quantity) if quantity == 0 || quantity > MAX_QUANTITY => {
            return Err(SuggestionRefusal::BadField(F::Quantity));
        }
        quantity => quantity,
    };
    let format = match fields.format {
        Some(name) if ContentKind::from_name(&name).is_none() => {
            return Err(SuggestionRefusal::BadField(F::Format));
        }
        format => format,
    };
    Ok(SuggestionFields {
        title,
        author: checked_text(fields.author, MAX_TEXT_CHARS, false, F::Author)?,
        publisher: checked_text(fields.publisher, MAX_TEXT_CHARS, false, F::Publisher)?,
        place: checked_text(fields.place, MAX_TEXT_CHARS, false, F::Place)?,
        series: checked_text(fields.series, MAX_TEXT_CHARS, false, F::Series)?,
        isbn: checked_text(fields.isbn, MAX_ISBN_CHARS, false, F::Isbn)?,
        year,
        quantity,
        format,
        reason: checked_text(fields.reason, MAX_REASON_CHARS, false, F::Reason)?,
        note: checked_text(fields.note, MAX_NOTE_CHARS, true, F::Note)?,
        branch: fields.branch,
    })
}

/// Whether `existing` answers the same request as `new`: every field `new` has holds the
/// same value in `existing` (item 9, check 4), text ignoring case and accents. Fields `new`
/// leaves empty are not compared.
///
/// Koha: `Koha::Suggestions->search($suggestion)` with the parameters the form sent, which
/// `MySQL` compares under `utf8mb4_unicode_ci` (case and accents aside). On the oracle,
/// Koha's form missed a match whose only difference was an accent, which the collation
/// sets aside; the Elzevir follows the collation.
#[must_use]
pub fn identical(new: &SuggestionFields, existing: &SuggestionFields) -> bool {
    fn same<T: PartialEq>(new: Option<&T>, existing: Option<&T>) -> bool {
        new.is_none_or(|new| existing == Some(new))
    }
    fn same_text(new: Option<&String>, existing: Option<&String>) -> bool {
        new.is_none_or(|new| existing.is_some_and(|existing| plain(new) == plain(existing)))
    }
    same_text(Some(&new.title), Some(&existing.title))
        && same_text(new.author.as_ref(), existing.author.as_ref())
        && same_text(new.publisher.as_ref(), existing.publisher.as_ref())
        && same_text(new.place.as_ref(), existing.place.as_ref())
        && same_text(new.series.as_ref(), existing.series.as_ref())
        && same_text(new.isbn.as_ref(), existing.isbn.as_ref())
        && same(new.year.as_ref(), existing.year.as_ref())
        && same(new.quantity.as_ref(), existing.quantity.as_ref())
        && same(new.format.as_ref(), existing.format.as_ref())
        && same_text(new.reason.as_ref(), existing.reason.as_ref())
        && same_text(new.note.as_ref(), existing.note.as_ref())
        && same(new.branch.as_ref(), existing.branch.as_ref())
}

/// `text` lowercased and without accents, punctuation and spacing kept, as a
/// case- and accent-insensitive collation compares it.
fn plain(text: &str) -> String {
    text.nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect()
}

/// Which fields the reader's form shows and requires (item 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuggestionForm {
    /// Fields the reader must fill; the title always.
    required: BTreeSet<SuggestionField>,
    /// Fields the reader's form leaves out.
    hidden: BTreeSet<SuggestionField>,
}

impl Default for SuggestionForm {
    /// Koha's defaults: only the title is required, nothing is hidden.
    fn default() -> Self {
        Self {
            required: BTreeSet::from([SuggestionField::Title]),
            hidden: BTreeSet::new(),
        }
    }
}

impl SuggestionForm {
    /// The form the library chose: the title always, and each other field as its choice says
    /// (item 4a).
    #[must_use]
    pub fn of(policy: &OpacPolicy) -> Self {
        let mut form = Self::default();
        let fields = SuggestionField::ALL.into_iter().skip(1);
        for (field, chosen) in fields.zip(policy.suggestion_fields()) {
            match chosen.value {
                FieldUse::Optional => false,
                FieldUse::Required => form.required.insert(field),
                FieldUse::Hidden => form.hidden.insert(field),
            };
        }
        form
    }

    /// Whether the reader's form shows `field`.
    #[must_use]
    pub fn shows(&self, field: SuggestionField) -> bool {
        !self.hidden.contains(&field)
    }

    /// Whether the reader's form requires `field`.
    #[must_use]
    pub fn requires(&self, field: SuggestionField) -> bool {
        self.required.contains(&field)
    }

    /// What a reader may send: hidden fields emptied even when a forged form fills them
    /// (item 10), then the required ones checked (item 9, check 1).
    ///
    /// # Errors
    /// [`SuggestionRefusal::Missing`] for the first required field left empty.
    pub fn reader_fields(
        &self,
        mut fields: SuggestionFields,
    ) -> Result<SuggestionFields, SuggestionRefusal> {
        for field in &self.hidden {
            fields.clear(*field);
        }
        if let Some(missing) = self.required.iter().find(|field| !fields.has(**field)) {
            return Err(SuggestionRefusal::Missing(*missing));
        }
        Ok(fields)
    }
}

/// What the library chose for the reader's form (items 4 and 4a).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SuggestionSettings {
    /// What the form shows and requires.
    pub form: SuggestionForm,
    /// The reader's limits.
    pub limits: SuggestionLimits,
}

impl SuggestionSettings {
    /// The settings in force under `policy`.
    #[must_use]
    pub fn of(policy: &OpacPolicy) -> Self {
        Self {
            form: SuggestionForm::of(policy),
            limits: policy.suggestion_limits(),
        }
    }
}

/// What the reader's pages need to know of the signed-in patron (items 5 and 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReaderStanding {
    /// The patron's category.
    pub category: PatronCategoryId,
    /// The patron's branch, the form's default.
    pub branch: BranchId,
    /// Whether patrons of the category suggest, as the library marked it; `None` where it
    /// marked nothing and the server's file decides.
    pub may_suggest: Option<bool>,
}

impl ReaderStanding {
    /// Whether the patron may suggest, given the categories the server's file leaves out
    /// (item 5).
    ///
    /// Koha: `Koha::Patron::Category::can_make_suggestions`.
    #[must_use]
    pub fn admitted(&self, left_out: &BTreeSet<PatronCategoryId>) -> bool {
        self.may_suggest
            .unwrap_or_else(|| !left_out.contains(&self.category))
    }
}

/// The patron a staff member names by card number on the staff form (item 12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardHolder {
    /// The patron.
    pub patron: PatronId,
    /// The surname.
    pub surname: String,
    /// The first name, when the record has one.
    pub first_name: Option<String>,
    /// The patron's branch, the form's default.
    pub branch: BranchId,
}

/// Which of the two reason lists (item 13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ReasonList {
    /// Offered on the reader's form. Koha: `OPAC_SUG`.
    Reader,
    /// Offered when staff change a status. Koha: `SUGGEST`.
    Staff,
}

impl ReasonList {
    /// The name stored in the database and used in forms.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Reader => "reader",
            Self::Staff => "staff",
        }
    }

    /// The list of a name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Reader, Self::Staff]
            .into_iter()
            .find(|list| list.as_str() == name)
    }
}

/// A reason of one of the lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ReasonId(pub i64);

/// A reason as the library named it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reason {
    /// Which reason.
    pub id: ReasonId,
    /// Its list.
    pub list: ReasonList,
    /// Its name.
    pub name: String,
}

/// A change to a reason list (item 13).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReasonChange {
    /// A new reason in a list.
    Add {
        /// The list.
        list: ReasonList,
        /// Its name.
        name: String,
    },
    /// Another name for a reason.
    Rename {
        /// The reason.
        id: ReasonId,
        /// Its new name.
        name: String,
    },
    /// The reason is no longer offered; suggestions keep its name.
    Remove {
        /// The reason.
        id: ReasonId,
    },
}

impl ReasonChange {
    /// The change with its name trimmed.
    ///
    /// # Errors
    /// [`SuggestionRefusal::BadReasonName`] for an empty or too long name.
    pub fn checked(self) -> Result<Self, SuggestionRefusal> {
        let name_of = |name: &str| {
            let name = name.trim();
            if name.is_empty()
                || name.chars().count() > MAX_REASON_CHARS
                || name.chars().any(char::is_control)
            {
                Err(SuggestionRefusal::BadReasonName)
            } else {
                Ok(name.to_owned())
            }
        };
        Ok(match self {
            Self::Add { list, name } => Self::Add {
                list,
                name: name_of(&name)?,
            },
            Self::Rename { id, name } => Self::Rename {
                id,
                name: name_of(&name)?,
            },
            remove @ Self::Remove { .. } => remove,
        })
    }
}

/// A new suggestion, from a reader on the OPAC or from staff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewSuggestion {
    /// The patron who suggests it; `None` for staff suggesting for the library itself
    /// (item 12).
    pub patron: Option<PatronId>,
    /// The fields, already through [`checked_fields`] and, for a reader,
    /// [`SuggestionForm::reader_fields`].
    pub fields: SuggestionFields,
    /// The Instance it was suggested from (item 8).
    pub instance: Option<InstanceId>,
    /// Today, in the library's time zone.
    pub today: Date,
    /// The reader's limits; `None` when staff suggest, as Koha applies them only on the
    /// OPAC (item 12).
    pub limits: Option<SuggestionLimits>,
    /// The fund and price staff give it (budgets.md, item 21); empty from the OPAC, whose
    /// form has no cost fields.
    #[serde(default)]
    pub cost: crate::suggestion_cost::SuggestionCost,
}

/// A write on purchase suggestions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SuggestionCommand {
    /// Stores a pending suggestion (items 9, 10 and 12).
    Create(Box<NewSuggestion>),
    /// Deletes a suggestion: the reader's own while pending (item 11), or any by staff
    /// (item 20).
    Delete {
        /// The suggestion.
        id: SuggestionId,
        /// The reader deleting their own; `None` for staff.
        reader: Option<PatronId>,
    },
    /// Adds, renames or removes a reason (item 13).
    ChangeReason(ReasonChange),
    /// Changes the selected rows of the worklist (items 17, 19 and 20).
    Batch(crate::suggestion_worklist::SuggestionBatch),
    /// Saves a suggestion from its staff page (item 18).
    Update(Box<crate::suggestion_record::SuggestionUpdate>),
    /// Brings Koha's suggestions and reasons with the switch (item 29).
    MigrateKoha(Box<crate::koha_migration::KohaSuggestionsBatch>),
    /// The library was told of a new suggestion, or its mail server refused to tell (item
    /// 24b).
    Told(SuggestionId),
}

impl SuggestionCommand {
    /// Short, stable name for the audit log (item 3).
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Create(_) => "suggestions.create",
            Self::Delete { .. } => "suggestions.delete",
            Self::ChangeReason(_) => "suggestions.change_reason",
            Self::Batch(batch) => batch.change.kind(),
            Self::Update(_) => "suggestions.update",
            Self::MigrateKoha(_) => "suggestions.migrate_koha",
            Self::Told(_) => "suggestions.told",
        }
    }
}

/// What a suggestion write did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuggestionOutput {
    /// The suggestion is stored, pending.
    Created(SuggestionId),
    /// The suggestion is gone.
    Deleted(SuggestionId),
    /// A reason list changed.
    ReasonChanged,
    /// The library is not told of the suggestion again.
    Told(SuggestionId),
    /// The selected rows changed; how many.
    Changed(usize),
    /// The suggestion was saved from its page.
    Updated(SuggestionId),
    /// The switch brought Koha's suggestions (item 29).
    KohaMigrated(crate::koha_migration::KohaSuggestionsMigrated),
}

/// Why a suggestion write was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SuggestionRefusal {
    /// Someone else changed it since the form was opened.
    #[error("someone else changed it since it was read")]
    Stale,
    /// A field breaks its rule (item 1).
    #[error("the field `{}` is not valid", .0.name())]
    BadField(SuggestionField),
    /// A required field is empty (item 9, check 1).
    #[error("the field `{}` is required", .0.name())]
    Missing(SuggestionField),
    /// The reader reached a limit (item 9, checks 2 and 3).
    #[error(transparent)]
    Limit(#[from] LimitRefusal),
    /// The reader already made this suggestion (item 9, check 4).
    #[error("the reader already suggested this as suggestion {}", .0.0)]
    Identical(SuggestionId),
    /// Who has no account sent as many suggestions today as the library hears in a day (item
    /// 5a).
    #[error("visitors already made {limit} suggestions today")]
    VisitorsReachedLimit {
        /// How many a day.
        limit: u32,
    },
    /// No such patron, or the patron is anonymized.
    #[error("no such patron")]
    UnknownPatron,
    /// No such branch.
    #[error("no such branch")]
    UnknownBranch,
    /// No such Instance.
    #[error("no such record")]
    UnknownInstance,
    /// No such suggestion, or not the reader's own.
    #[error("no such suggestion")]
    UnknownSuggestion,
    /// The reader may delete only a pending suggestion (item 11).
    #[error("only a pending suggestion can be deleted by its reader")]
    NotDeletable,
    /// A suggestion with an order line is archived, not deleted (item 20).
    #[error("a suggestion with an order line cannot be deleted")]
    HasOrder,
    /// A reason's name is empty or too long.
    #[error("a reason needs a name of 1 to {MAX_REASON_CHARS} characters")]
    BadReasonName,
    /// Another reason of the list has this name, ignoring case.
    #[error("another reason of the list has this name")]
    ReasonTaken,
    /// No such reason.
    #[error("no such reason")]
    UnknownReason,
    /// The worklist sent no row.
    #[error("no suggestion selected")]
    NothingSelected,
    /// The worklist sent more rows than one change takes.
    #[error("too many suggestions selected")]
    TooManySelected,
    /// Ordered and available come only from the order and the receipt (item 15).
    #[error("only an order or a receipt sets this status")]
    NotSetByStaff,
    /// The manager is no active staff account with the purchase suggestions permission
    /// (item 19; Koha `manager_not_enough_permissions`).
    #[error("this staff account cannot manage purchase suggestions")]
    UnknownManager,
    /// No such fund (docs/specs/acquisitions/budgets.md, item 21).
    #[error("no such fund")]
    UnknownFund,
    /// The staff member may not use this fund (budgets item 12), and the suggestion did
    /// not name it already.
    #[error("this staff account may not use this fund")]
    FundNotYours,
    /// The library has no such currency, or it is archived and the suggestion did not
    /// name it already (budgets item 21).
    #[error("this currency is not offered")]
    UnknownCurrency,
    /// The total passes the largest amount kept (budgets item 21).
    #[error("the total of this price is too large")]
    TotalTooLarge,
    /// It is of a branch where the account does not work, and the library keeps each branch
    /// apart (staff-profiles.md, item 42e).
    #[error("the suggestion belongs to a branch where this account does not work")]
    OtherBranch,
    /// The price is not a number with at most six decimal places, or is too large
    /// (budgets item 21).
    #[error("the price is not a valid amount")]
    BadPrice,
}

impl SuggestionRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::Stale => "form-stale",
            Self::BadField(_) => "suggestion-error-field",
            Self::Missing(_) => "suggestion-error-missing",
            Self::Limit(LimitRefusal::TooManyInPeriod { .. }) => "suggestion-error-period",
            Self::Limit(LimitRefusal::TooManyOpen { .. }) => "suggestion-error-open",
            Self::Identical(_) => "suggestion-error-identical",
            Self::VisitorsReachedLimit { .. } => "suggestion-error-visitors",
            Self::UnknownPatron => "suggestion-error-patron",
            Self::UnknownBranch => "suggestion-error-branch",
            Self::UnknownInstance => "suggestion-error-record",
            Self::UnknownSuggestion => "suggestion-error-unknown",
            Self::NotDeletable => "suggestion-error-not-deletable",
            Self::HasOrder => "suggestion-error-has-order",
            Self::BadReasonName => "suggestion-reason-error-name",
            Self::ReasonTaken => "suggestion-reason-error-taken",
            Self::UnknownReason => "suggestion-reason-error-unknown",
            Self::NothingSelected => "suggestion-error-none-selected",
            Self::TooManySelected => "suggestion-error-too-many",
            Self::NotSetByStaff => "suggestion-error-not-staff-status",
            Self::UnknownManager => "suggestion-error-manager",
            Self::UnknownFund => "suggestion-error-fund",
            Self::FundNotYours => "suggestion-error-fund-not-yours",
            Self::UnknownCurrency => "suggestion-error-currency",
            Self::TotalTooLarge => "suggestion-error-total",
            Self::OtherBranch => "suggestion-error-other-branch",
            Self::BadPrice => "suggestion-error-price",
        }
    }
}

/// A suggestion as the reader's list and the staff read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    /// Which suggestion.
    pub id: SuggestionId,
    /// The patron who suggested it, if any.
    pub patron: Option<PatronId>,
    /// What was typed.
    pub fields: SuggestionFields,
    /// The Instance it was suggested from or ordered for.
    pub instance: Option<InstanceId>,
    /// Where it stands.
    pub status: SuggestionStatus,
    /// The day it was made.
    pub suggested_on: Date,
    /// The staff reason, as it was when chosen.
    pub staff_reason: Option<String>,
    /// Whether staff archived it.
    pub archived: bool,
}

/// Why the suggestions could not be read or written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("purchase suggestions unavailable: {0}")]
pub struct SuggestionsUnavailable(pub String);

/// A new suggestion the library is still to be told of by e-mail (item 24b). It never says who
/// made it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuggestionToTell {
    /// Which suggestion.
    pub id: SuggestionId,
    /// What was typed.
    pub fields: SuggestionFields,
    /// The name of the branch where it is wanted.
    pub library: Option<String>,
    /// The address the library chose; its own when `None`.
    pub to: Option<String>,
}

/// How many suggestions a page of the titles asked for shows (item 6a).
pub const TITLES_ASKED_PER_PAGE: u32 = 40;

/// How many suggestions of people without an account the library hears in a day (item 5a):
/// nobody signs in to send them, so one person or a program could fill the worklist.
pub const VISITOR_SUGGESTIONS_PER_DAY: u32 = 50;

/// Purchase suggestions as the OPAC and the staff pages read and write them.
pub trait PurchaseSuggestions: Send + Sync {
    /// The patron's own suggestions, newest first (item 6).
    ///
    /// # Errors
    /// [`SuggestionsUnavailable`] when storage fails.
    fn own(&self, patron: PatronId) -> Result<Vec<Suggestion>, SuggestionsUnavailable>;

    /// How many suggestions the library has, of anyone, and those of the 1-based `page`,
    /// newest first, [`TITLES_ASKED_PER_PAGE`] to a page (item 6a).
    ///
    /// # Errors
    /// [`SuggestionsUnavailable`] when storage fails.
    fn all(&self, page: u32) -> Result<(u64, Vec<Suggestion>), SuggestionsUnavailable>;

    /// The suggestions made from this Instance or ordered for it, newest first (item 12a).
    ///
    /// # Errors
    /// [`SuggestionsUnavailable`] when storage fails.
    fn of_instance(&self, instance: InstanceId) -> Result<Vec<Suggestion>, SuggestionsUnavailable>;

    /// The patron's category and branch; `None` for an unknown or anonymized patron
    /// (item 5).
    ///
    /// # Errors
    /// [`SuggestionsUnavailable`] when storage fails.
    fn standing(&self, patron: PatronId) -> Result<Option<ReaderStanding>, SuggestionsUnavailable>;

    /// The patron with this card number; `None` for none, an anonymized one or one `actor`
    /// does not see (item 12).
    ///
    /// # Errors
    /// [`SuggestionsUnavailable`] when storage fails.
    fn card_holder(
        &self,
        actor: StaffId,
        card: &str,
    ) -> Result<Option<CardHolder>, SuggestionsUnavailable>;

    /// Stores a suggestion; the reader acts when `staff` is `None`.
    ///
    /// # Errors
    /// [`SuggestionsUnavailable`] when storage fails; the refusal inside when a rule
    /// refuses it.
    fn create(
        &self,
        staff: Option<StaffId>,
        suggestion: NewSuggestion,
    ) -> Result<Result<SuggestionId, SuggestionRefusal>, SuggestionsUnavailable>;

    /// Deletes a suggestion; the reader acts when `staff` is `None`.
    ///
    /// # Errors
    /// As [`Self::create`].
    fn delete(
        &self,
        staff: Option<StaffId>,
        id: SuggestionId,
        reader: Option<PatronId>,
    ) -> Result<Result<(), SuggestionRefusal>, SuggestionsUnavailable>;

    /// Every reason of both lists, by list and name.
    ///
    /// # Errors
    /// [`SuggestionsUnavailable`] when storage fails.
    fn reasons(&self) -> Result<Vec<Reason>, SuggestionsUnavailable>;

    /// The worklist's tab counts and rows (item 16).
    ///
    /// # Errors
    /// [`SuggestionsUnavailable`] when storage fails.
    fn worklist(
        &self,
        query: crate::suggestion_worklist::WorklistQuery,
    ) -> Result<crate::suggestion_worklist::Worklist, SuggestionsUnavailable>;

    /// Changes the selected rows, as `staff` (items 17 and 20).
    ///
    /// # Errors
    /// As [`Self::create`].
    fn change_many(
        &self,
        staff: StaffId,
        batch: crate::suggestion_worklist::SuggestionBatch,
    ) -> Result<Result<usize, SuggestionRefusal>, SuggestionsUnavailable>;

    /// A suggestion with what only the staff see of it (item 18).
    ///
    /// # Errors
    /// [`SuggestionsUnavailable`] when storage fails.
    fn record(
        &self,
        id: SuggestionId,
    ) -> Result<Option<crate::suggestion_record::SuggestionRecord>, SuggestionsUnavailable>;

    /// The active staff accounts that may manage suggestions, by login (item 19).
    ///
    /// # Errors
    /// [`SuggestionsUnavailable`] when storage fails.
    fn managers(
        &self,
    ) -> Result<Vec<crate::suggestion_record::ManagerChoice>, SuggestionsUnavailable>;

    /// The funds and currencies `staff` may give a suggestion, keeping the ones of `kept`
    /// (budgets.md, item 21).
    ///
    /// # Errors
    /// [`SuggestionsUnavailable`] when storage fails.
    fn cost_choices(
        &self,
        staff: StaffId,
        kept: crate::suggestion_cost::SuggestionCost,
    ) -> Result<crate::suggestion_cost::CostChoices, SuggestionsUnavailable>;

    /// Saves a suggestion from its page, as `staff` (item 18).
    ///
    /// # Errors
    /// As [`Self::create`].
    fn update(
        &self,
        staff: StaffId,
        update: crate::suggestion_record::SuggestionUpdate,
    ) -> Result<Result<(), SuggestionRefusal>, SuggestionsUnavailable>;

    /// Changes a reason list, as `staff`.
    ///
    /// # Errors
    /// As [`Self::create`].
    fn change_reason(
        &self,
        staff: StaffId,
        change: ReasonChange,
    ) -> Result<Result<(), SuggestionRefusal>, SuggestionsUnavailable>;
}

#[cfg(test)]
mod tests {
    use elzevir_domain::opac_policy::{OpacFile, OpacRow};

    use super::*;

    fn titled(title: &str) -> SuggestionFields {
        SuggestionFields {
            title: title.to_owned(),
            ..SuggestionFields::default()
        }
    }

    #[test]
    fn fields_are_trimmed_and_bounded() {
        let checked = checked_fields(SuggestionFields {
            title: "  Vidas secas ".to_owned(),
            author: Some("  ".to_owned()),
            isbn: Some(" 978-85-359-0277-1 ".to_owned()),
            note: Some("Para o clube\nde leitura".to_owned()),
            format: Some("text".to_owned()),
            ..SuggestionFields::default()
        })
        .unwrap();
        assert_eq!(checked.title, "Vidas secas");
        assert_eq!(checked.author, None);
        assert_eq!(checked.isbn.as_deref(), Some("978-85-359-0277-1"));
        assert_eq!(checked.note.as_deref(), Some("Para o clube\nde leitura"));
        let bad = |fields| checked_fields(fields).unwrap_err();
        assert_eq!(
            bad(titled(" ")),
            SuggestionRefusal::BadField(SuggestionField::Title)
        );
        assert_eq!(
            bad(titled(&"é".repeat(MAX_TEXT_CHARS + 1))),
            SuggestionRefusal::BadField(SuggestionField::Title)
        );
        assert_eq!(
            bad(SuggestionFields {
                author: Some("Graciliano\nRamos".to_owned()),
                ..titled("x")
            }),
            SuggestionRefusal::BadField(SuggestionField::Author)
        );
        assert_eq!(
            bad(SuggestionFields {
                year: Some(0),
                ..titled("x")
            }),
            SuggestionRefusal::BadField(SuggestionField::Year)
        );
        assert_eq!(
            bad(SuggestionFields {
                quantity: Some(1_000),
                ..titled("x")
            }),
            SuggestionRefusal::BadField(SuggestionField::Quantity)
        );
        assert_eq!(
            bad(SuggestionFields {
                format: Some("BK".to_owned()),
                ..titled("x")
            }),
            SuggestionRefusal::BadField(SuggestionField::Format)
        );
    }

    #[test]
    fn identical_compares_only_what_the_new_one_has() {
        let existing = SuggestionFields {
            author: Some("Graciliano Ramos".to_owned()),
            note: Some("Clube".to_owned()),
            ..titled("Vidas secas")
        };
        let same = SuggestionFields {
            author: Some("Graciliano Ramos".to_owned()),
            ..titled("Vidas secas")
        };
        assert!(identical(&same, &existing));
        assert!(identical(&titled("Vidas secas"), &existing));
        // Edge case 3: a different note is another suggestion.
        let other_note = SuggestionFields {
            note: Some("Escola".to_owned()),
            ..same.clone()
        };
        assert!(!identical(&other_note, &existing));
        assert!(!identical(&titled("Angústia"), &existing));
        // Case and accents aside, as Koha's collation; punctuation still counts.
        assert!(identical(&titled("VIDAS SÉCAS"), &existing));
        assert!(!identical(&titled("Vidas secas!"), &existing));
    }

    #[test]
    fn the_form_hides_then_requires() {
        // The fields in the order of the form, the title apart.
        let chosen: [Option<FieldUse>; 11] =
            std::array::from_fn(|at| match SuggestionField::ALL[at + 1] {
                SuggestionField::Author => Some(FieldUse::Required),
                SuggestionField::Note => Some(FieldUse::Hidden),
                _ => None,
            });
        let form = SuggestionForm::of(&OpacPolicy::resolve(
            &OpacFile::default(),
            &OpacRow {
                suggestion_fields: chosen,
                ..OpacRow::EMPTY
            },
        ));
        assert!(form.requires(SuggestionField::Title));
        assert!(form.requires(SuggestionField::Author));
        assert!(!form.shows(SuggestionField::Note));
        // Edge case 5: a forged hidden field is not stored.
        let sent = SuggestionFields {
            author: Some("Graciliano Ramos".to_owned()),
            note: Some("forged".to_owned()),
            ..titled("Vidas secas")
        };
        assert_eq!(form.reader_fields(sent).unwrap().note, None);
        assert_eq!(
            form.reader_fields(titled("Vidas secas")),
            Err(SuggestionRefusal::Missing(SuggestionField::Author))
        );
        let nothing_chosen = OpacPolicy::resolve(&OpacFile::default(), &OpacRow::EMPTY);
        assert_eq!(
            SuggestionForm::of(&nothing_chosen),
            SuggestionForm::default()
        );
    }

    #[test]
    fn reason_names_are_checked() {
        let add = |name: &str| {
            ReasonChange::Add {
                list: ReasonList::Staff,
                name: name.to_owned(),
            }
            .checked()
        };
        assert_eq!(
            add(" Fora do perfil do acervo "),
            Ok(ReasonChange::Add {
                list: ReasonList::Staff,
                name: "Fora do perfil do acervo".to_owned()
            })
        );
        assert_eq!(add(" "), Err(SuggestionRefusal::BadReasonName));
        assert_eq!(
            add(&"x".repeat(MAX_REASON_CHARS + 1)),
            Err(SuggestionRefusal::BadReasonName)
        );
        assert_eq!(ReasonList::from_name("reader"), Some(ReasonList::Reader));
        for field in SuggestionField::ALL {
            assert_eq!(SuggestionField::from_name(field.name()), Some(field));
        }
    }
}
