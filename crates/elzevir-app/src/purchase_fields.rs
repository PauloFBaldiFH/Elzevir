// SPDX-License-Identifier: GPL-3.0-or-later
//! The fields a library creates for its baskets and invoices, and what fills them
//! (docs/specs/acquisitions/purchase-fields.md). Koha: `additional_fields` of `aqbasket`
//! and `aqinvoices`.

use std::collections::BTreeMap;

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::patron_fields::{MAX_OPTIONS, MAX_TEXT_VALUE, MAX_VALUES_PER_FIELD};
use crate::patrons::MAX_NAME;
use crate::purchase_files::PurchaseOwner;
use crate::staff::{Permission, StaffId};

/// Most fields of one place (item 1).
pub const MAX_PURCHASE_FIELDS: usize = 50;

/// Number of a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PurchaseFieldId(pub i64);

/// Number of an option of a list field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PurchaseOptionId(pub i64);

/// What a field belongs to (item 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum FieldPlace {
    /// Baskets of orders.
    Basket,
    /// Vendors' invoices.
    Invoice,
}

impl FieldPlace {
    /// Both places, in the order the page shows them.
    pub const ALL: [Self; 2] = [Self::Basket, Self::Invoice];

    /// Its name in the store and in forms.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Basket => "basket",
            Self::Invoice => "invoice",
        }
    }

    /// The place named `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|place| place.as_str() == name)
    }

    /// The place of `owner`.
    #[must_use]
    pub const fn of(owner: PurchaseOwner) -> Self {
        match owner {
            PurchaseOwner::Basket(_) => Self::Basket,
            PurchaseOwner::Invoice(_) => Self::Invoice,
        }
    }
}

/// One option of a list: an existing one keeps its number, so a new label renames it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PurchaseOption {
    /// The option, `None` for a new one.
    pub id: Option<PurchaseOptionId>,
    /// Its label.
    pub label: String,
}

/// What a field holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PurchaseFieldKind {
    /// Free text.
    Text,
    /// A date.
    Date,
    /// One of the options, in the library's order.
    List(Vec<PurchaseOption>),
}

impl PurchaseFieldKind {
    /// Its name in the store and in forms.
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Date => "date",
            Self::List(_) => "list",
        }
    }
}

/// A field as the library sets it (items 1 and 2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PurchaseField {
    /// What it belongs to, which never changes.
    pub place: FieldPlace,
    /// Its name, unique in its place.
    pub name: String,
    /// What it holds.
    pub kind: PurchaseFieldKind,
    /// Whether a purchase may have more than one value.
    pub repeatable: bool,
    /// Whether purchases are found by it.
    pub searchable: bool,
}

impl PurchaseField {
    /// The field as it is stored, its name and labels trimmed.
    ///
    /// # Errors
    /// [`PurchaseFieldRefusal::BadName`] or [`PurchaseFieldRefusal::BadOptions`].
    pub fn checked(self) -> Result<Self, PurchaseFieldRefusal> {
        let name = trimmed(&self.name).ok_or(PurchaseFieldRefusal::BadName)?;
        let kind = match self.kind {
            PurchaseFieldKind::List(options) => {
                if options.is_empty() || options.len() > MAX_OPTIONS {
                    return Err(PurchaseFieldRefusal::BadOptions);
                }
                let mut checked: Vec<PurchaseOption> = Vec::with_capacity(options.len());
                for PurchaseOption { id, label } in options {
                    let label = trimmed(&label).ok_or(PurchaseFieldRefusal::BadOptions)?;
                    if checked.iter().any(|seen| seen.label == label) {
                        return Err(PurchaseFieldRefusal::BadOptions);
                    }
                    checked.push(PurchaseOption { id, label });
                }
                PurchaseFieldKind::List(checked)
            }
            other => other,
        };
        Ok(Self { name, kind, ..self })
    }
}

/// `text` trimmed, when it is a name of 1 to [`MAX_NAME`] characters in one line.
fn trimmed(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty() && text.chars().count() <= MAX_NAME && !text.chars().any(char::is_control))
        .then(|| text.to_owned())
}

/// A field with its number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredPurchaseField {
    /// Its number.
    pub id: PurchaseFieldId,
    /// The field, its options with their numbers.
    pub field: PurchaseField,
    /// How many baskets or invoices fill it.
    pub used: u32,
    /// Its version, which a change names.
    pub row_version: i64,
}

/// A value of a field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum HeldValue {
    /// Of a text field.
    Text(String),
    /// Of a date field.
    Date(Date),
    /// Of a list.
    Option(PurchaseOptionId),
}

/// What fills one field of a purchase.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldValue {
    /// The field.
    pub field: PurchaseFieldId,
    /// Its value.
    pub value: HeldValue,
}

/// The values that fill the fields of `place`, from those typed: texts trimmed, empty ones
/// and repetitions left out (item 8).
///
/// # Errors
/// [`PurchaseFieldRefusal`] naming the first field that does not take what was typed.
pub fn checked_values(
    fields: &[StoredPurchaseField],
    place: FieldPlace,
    typed: Vec<FieldValue>,
) -> Result<Vec<FieldValue>, PurchaseFieldRefusal> {
    let mut kept: Vec<FieldValue> = Vec::with_capacity(typed.len());
    let mut counts: BTreeMap<PurchaseFieldId, usize> = BTreeMap::new();
    for FieldValue { field, value } in typed {
        let stored = fields
            .iter()
            .find(|stored| stored.id == field && stored.field.place == place)
            .ok_or(PurchaseFieldRefusal::Unknown)?;
        let value = match (&stored.field.kind, value) {
            (PurchaseFieldKind::Text, HeldValue::Text(text)) => match text.trim() {
                "" => continue,
                text if text.chars().count() > MAX_TEXT_VALUE
                    || text.chars().any(char::is_control) =>
                {
                    return Err(PurchaseFieldRefusal::BadValue(field));
                }
                text => HeldValue::Text(text.to_owned()),
            },
            (PurchaseFieldKind::Date, value @ HeldValue::Date(_)) => value,
            (PurchaseFieldKind::List(options), HeldValue::Option(id))
                if options.iter().any(|option| option.id == Some(id)) =>
            {
                HeldValue::Option(id)
            }
            _ => return Err(PurchaseFieldRefusal::BadValue(field)),
        };
        let value = FieldValue { field, value };
        if kept.contains(&value) {
            continue;
        }
        let count = counts.entry(field).or_default();
        *count += 1;
        if *count > 1 && !stored.field.repeatable {
            return Err(PurchaseFieldRefusal::OneValue(field));
        }
        if *count > MAX_VALUES_PER_FIELD {
            return Err(PurchaseFieldRefusal::TooManyValues(field));
        }
        kept.push(value);
    }
    Ok(kept)
}

/// The words the index finds a value by: the value, and the letters and digits of it
/// joined when something else is between them (item 14).
#[must_use]
pub fn searched_texts(value: &str) -> Vec<String> {
    let joined: String = value.chars().filter(|c| c.is_alphanumeric()).collect();
    if joined.is_empty() || joined == value {
        vec![value.to_owned()]
    } else {
        vec![value.to_owned(), joined]
    }
}

/// A field of Koha's and the values it has, with the purchases as Elzevir numbers them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BroughtField {
    /// The field, its options without numbers.
    pub field: PurchaseField,
    /// Each purchase with its values in words, an option by its label.
    pub values: Vec<(PurchaseOwner, Vec<String>)>,
}

/// A change to the fields or to what fills them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PurchaseFieldCommand {
    /// Creates a field.
    Add(PurchaseField),
    /// Replaces a field's settings; an option left out is deleted.
    Edit {
        /// The field.
        id: PurchaseFieldId,
        /// The version read.
        row_version: i64,
        /// Its settings.
        field: PurchaseField,
    },
    /// Deletes a field that nothing fills.
    Delete {
        /// The field.
        id: PurchaseFieldId,
        /// Its place.
        place: FieldPlace,
        /// The version read.
        row_version: i64,
    },
    /// Replaces everything that fills the fields of a purchase (item 9; Koha:
    /// `Koha::Object::Mixin::AdditionalFields::set_additional_fields`).
    Fill {
        /// The basket or invoice.
        owner: PurchaseOwner,
        /// The basket's or invoice's version read.
        row_version: i64,
        /// The values.
        values: Vec<FieldValue>,
    },
    /// Brings a field of Koha's (items 16 and 17).
    BringKoha(BroughtField),
}

impl PurchaseFieldCommand {
    /// The place it changes, when it says which.
    #[must_use]
    pub const fn place(&self) -> Option<FieldPlace> {
        match self {
            Self::Add(field) | Self::Edit { field, .. } => Some(field.place),
            Self::Delete { place, .. } => Some(*place),
            Self::Fill { owner, .. } => Some(FieldPlace::of(*owner)),
            Self::BringKoha(_) => None,
        }
    }

    /// Who works with the baskets or the invoices keeps their fields (purchase-fields.md,
    /// items 3 and 6). Koha: `manage_additional_fields` with `order_manage` or
    /// `edit_invoices`.
    #[must_use]
    pub const fn permission(&self) -> Permission {
        match self.place() {
            Some(FieldPlace::Invoice) => Permission::Invoices,
            Some(FieldPlace::Basket) | None => Permission::Orders,
        }
    }

    /// Its name in the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Add(_) => "acquisitions.add_field",
            Self::Edit { .. } => "acquisitions.edit_field",
            Self::Delete { .. } => "acquisitions.delete_field",
            Self::Fill { .. } => "acquisitions.fill_fields",
            Self::BringKoha(_) => "acquisitions.migrate_koha_fields",
        }
    }
}

/// What bringing a field of Koha's did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BroughtCounts {
    /// Whether the field is new here.
    pub created: bool,
    /// Values given to purchases.
    pub values: usize,
    /// Values of purchases that had something in the field already.
    pub kept: usize,
    /// Values the field that was here does not take.
    pub unfit: usize,
}

/// What a change did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PurchaseFieldOutput {
    /// The field or the values are stored.
    Changed,
    /// A field of Koha's came.
    Brought(BroughtCounts),
}

/// Why a field or a value is not stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PurchaseFieldRefusal {
    /// No basket or invoice has this number.
    #[error("there is no such basket or invoice")]
    UnknownOwner,
    /// The staff member may not manage the basket (orders.md, item 4).
    #[error("the basket is managed by others")]
    NotYours,
    /// Someone changed the field, the basket or the invoice since it was read.
    #[error("it changed since it was read")]
    Stale,
    /// The place has no such field.
    #[error("there is no such field")]
    Unknown,
    /// The name is empty, over [`MAX_NAME`] characters or not in one line.
    #[error("a field's name takes 1 to {MAX_NAME} characters")]
    BadName,
    /// Another field of the place has the name.
    #[error("another field has this name")]
    NameTaken,
    /// The place has [`MAX_PURCHASE_FIELDS`] fields.
    #[error("there are {MAX_PURCHASE_FIELDS} fields already")]
    TooManyFields,
    /// The list has no option or too many, or a label is empty, long or repeated.
    #[error("a list takes 1 to {MAX_OPTIONS} different options")]
    BadOptions,
    /// The kind of a field that purchases fill does not change.
    #[error("the field is filled, so its kind stays")]
    KindInUse,
    /// A purchase has two values of the field.
    #[error("a purchase has two values of this field")]
    HasRepeats,
    /// A purchase has the option taken out.
    #[error("an option taken out is in use")]
    OptionInUse,
    /// Purchases fill the field, so it is not deleted; how many.
    #[error("{0} purchases fill this field")]
    InUse(u32),
    /// The value is too long, not a date, or not an option of the field.
    #[error("the field does not take this value")]
    BadValue(PurchaseFieldId),
    /// The field takes one value.
    #[error("the field takes one value")]
    OneValue(PurchaseFieldId),
    /// The field has over [`MAX_VALUES_PER_FIELD`] values.
    #[error("a field takes at most {MAX_VALUES_PER_FIELD} values")]
    TooManyValues(PurchaseFieldId),
}

impl PurchaseFieldRefusal {
    /// The Fluent key that explains it.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::UnknownOwner => "purchase-files-error-owner",
            Self::NotYours => "basket-error-not-yours",
            Self::Stale => "purchase-field-error-stale",
            Self::Unknown => "purchase-field-error-unknown",
            Self::BadName => "purchase-field-error-name",
            Self::NameTaken => "purchase-field-error-name-taken",
            Self::TooManyFields => "purchase-field-error-too-many",
            Self::BadOptions => "purchase-field-error-options",
            Self::KindInUse => "purchase-field-error-kind-in-use",
            Self::HasRepeats => "purchase-field-error-has-repeats",
            Self::OptionInUse => "purchase-field-error-option-in-use",
            Self::InUse(_) => "purchase-field-error-in-use",
            Self::BadValue(_) => "purchase-field-error-value",
            Self::OneValue(_) => "purchase-field-error-one-value",
            Self::TooManyValues(_) => "purchase-field-error-too-many-values",
        }
    }

    /// The field whose value is refused.
    #[must_use]
    pub const fn field(self) -> Option<PurchaseFieldId> {
        match self {
            Self::BadValue(id) | Self::OneValue(id) | Self::TooManyValues(id) => Some(id),
            _ => None,
        }
    }
}

/// A refusal, or a failure of storage.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PurchaseFieldsError {
    /// The change was refused.
    #[error(transparent)]
    Refused(#[from] PurchaseFieldRefusal),
    /// Storage failed or is busy.
    #[error("the fields are unavailable: {0}")]
    Unavailable(String),
}

/// The library's fields and what fills them.
pub trait PurchaseFields: Send + Sync {
    /// The fields of both places, by place and name.
    ///
    /// # Errors
    /// [`PurchaseFieldsError::Unavailable`] when storage fails.
    fn purchase_fields(&self) -> Result<Vec<StoredPurchaseField>, PurchaseFieldsError>;

    /// What fills the fields of `owner`, in the order it was typed.
    ///
    /// # Errors
    /// [`PurchaseFieldsError::Unavailable`] when storage fails.
    fn field_values(&self, owner: PurchaseOwner) -> Result<Vec<FieldValue>, PurchaseFieldsError>;

    /// Applies `command` as `actor`, waiting for the writer; the switch from Koha has none.
    ///
    /// # Errors
    /// [`PurchaseFieldsError`] when it is refused or storage fails.
    fn change_fields(
        &self,
        actor: Option<StaffId>,
        command: PurchaseFieldCommand,
    ) -> Result<PurchaseFieldOutput, PurchaseFieldsError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn option(id: Option<i64>, label: &str) -> PurchaseOption {
        PurchaseOption {
            id: id.map(PurchaseOptionId),
            label: label.to_owned(),
        }
    }

    fn field(kind: PurchaseFieldKind) -> PurchaseField {
        PurchaseField {
            place: FieldPlace::Basket,
            name: " Processo ".to_owned(),
            kind,
            repeatable: false,
            searchable: true,
        }
    }

    fn stored(id: i64, kind: PurchaseFieldKind, repeatable: bool) -> StoredPurchaseField {
        StoredPurchaseField {
            id: PurchaseFieldId(id),
            field: PurchaseField {
                repeatable,
                ..field(kind)
            },
            used: 0,
            row_version: 1,
        }
    }

    fn typed(field: i64, value: HeldValue) -> FieldValue {
        FieldValue {
            field: PurchaseFieldId(field),
            value,
        }
    }

    fn text(value: &str) -> HeldValue {
        HeldValue::Text(value.to_owned())
    }

    #[test]
    fn a_field_is_trimmed_and_its_list_bounded() {
        let list = |options| field(PurchaseFieldKind::List(options)).checked();
        let checked = list(vec![option(None, " Pregão ")]).unwrap();
        assert_eq!(checked.name, "Processo");
        assert_eq!(
            checked.kind,
            PurchaseFieldKind::List(vec![option(None, "Pregão")])
        );
        let refused = Err(PurchaseFieldRefusal::BadOptions);
        assert_eq!(list(Vec::new()), refused);
        assert_eq!(list(vec![option(None, "A"), option(None, "A ")]), refused);
        assert_eq!(list(vec![option(None, "  ")]), refused);
        let many = (0..=MAX_OPTIONS).map(|n| option(None, &n.to_string()));
        assert_eq!(list(many.collect()), refused);
        for name in [String::new(), "a\nb".to_owned(), "x".repeat(MAX_NAME + 1)] {
            let named = PurchaseField {
                name,
                ..field(PurchaseFieldKind::Text)
            };
            assert_eq!(named.checked(), Err(PurchaseFieldRefusal::BadName));
        }
    }

    #[test]
    fn values_are_trimmed_and_checked_against_their_field() {
        let fields = [
            stored(1, PurchaseFieldKind::Text, false),
            stored(2, PurchaseFieldKind::Date, false),
            stored(
                3,
                PurchaseFieldKind::List(vec![option(Some(7), "Pregão")]),
                true,
            ),
            stored(4, PurchaseFieldKind::Text, true),
        ];
        let check = |values| checked_values(&fields, FieldPlace::Basket, values);
        let day = HeldValue::Date(jiff::civil::date(2026, 11, 3));
        let kept = check(vec![
            typed(1, text(" 23000.1/2026 ")),
            typed(1, text("  ")),
            typed(2, day.clone()),
            typed(3, HeldValue::Option(PurchaseOptionId(7))),
            typed(4, text("a")),
            typed(4, text("a")),
            typed(4, text("b")),
        ])
        .unwrap();
        assert_eq!(kept.len(), 5);
        assert_eq!(kept.first(), Some(&typed(1, text("23000.1/2026"))));
        let bad = |field| Err(PurchaseFieldRefusal::BadValue(PurchaseFieldId(field)));
        assert_eq!(
            check(vec![typed(1, text(&"x".repeat(MAX_TEXT_VALUE + 1)))]),
            bad(1)
        );
        assert_eq!(check(vec![typed(1, day)]), bad(1));
        assert_eq!(
            check(vec![typed(3, HeldValue::Option(PurchaseOptionId(8)))]),
            bad(3)
        );
        assert_eq!(
            check(vec![typed(1, text("a")), typed(1, text("b"))]),
            Err(PurchaseFieldRefusal::OneValue(PurchaseFieldId(1)))
        );
        let many = (0..=MAX_VALUES_PER_FIELD).map(|n| typed(4, text(&n.to_string())));
        assert_eq!(
            check(many.collect()),
            Err(PurchaseFieldRefusal::TooManyValues(PurchaseFieldId(4)))
        );
        // A field of the other place is no field of this one.
        assert_eq!(
            checked_values(&fields, FieldPlace::Invoice, vec![typed(1, text("a"))]),
            Err(PurchaseFieldRefusal::Unknown)
        );
    }

    #[test]
    fn a_number_is_searched_with_and_without_its_punctuation() {
        assert_eq!(
            searched_texts("23000.012345/2026-11"),
            ["23000.012345/2026-11", "23000012345202611"]
        );
        assert_eq!(searched_texts("2026NE000123"), ["2026NE000123"]);
        assert_eq!(searched_texts("--"), ["--"]);
    }
}
