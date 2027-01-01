// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's patron form: the fields it requires, the ones it leaves out and the ones
//! it folds
//! (docs/specs/circulation/patron-form.md).

/// A field of the patron record that the library may require or leave out of the form.
/// Card number, surname, branch and category are always asked and always required.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FormField {
    /// First name.
    FirstName,
    /// The name the person uses, when it is not the first name (patrons.md, item 68).
    PreferredName,
    /// The ID number (CPF).
    Cpf,
    /// The number another institution gave the person (patrons.md, item 47).
    ExternalId,
    /// Date of birth.
    DateOfBirth,
    /// E-mail address.
    Email,
    /// The second e-mail address.
    SecondEmail,
    /// Phone number.
    Phone,
    /// Postal address.
    Address,
    /// Note only the staff sees.
    StaffNote,
}

impl FormField {
    /// Every field, in the order of the form.
    pub const ALL: [Self; 10] = [
        Self::FirstName,
        Self::PreferredName,
        Self::Cpf,
        Self::ExternalId,
        Self::DateOfBirth,
        Self::Email,
        Self::SecondEmail,
        Self::Phone,
        Self::Address,
        Self::StaffNote,
    ];

    /// The field's name in the choice registry and in the institution row.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::FirstName => "first_name",
            Self::PreferredName => "preferred_name",
            Self::Cpf => "cpf",
            Self::ExternalId => "external_id",
            Self::DateOfBirth => "date_of_birth",
            Self::Email => "email",
            Self::SecondEmail => "second_email",
            Self::Phone => "phone",
            Self::Address => "address",
            Self::StaffNote => "staff_note",
        }
    }

    const fn bit(self) -> u16 {
        match self {
            Self::FirstName => 1,
            Self::Cpf => 2,
            Self::DateOfBirth => 4,
            Self::Email => 8,
            Self::Phone => 16,
            Self::Address => 32,
            Self::StaffNote => 64,
            Self::ExternalId => 128,
            Self::PreferredName => 256,
            Self::SecondEmail => 512,
        }
    }
}

/// Some of the fields: a set, so that the policy stays `Copy`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FormFields(u16);

impl FormFields {
    /// No field.
    pub const NONE: Self = Self(0);

    /// The set with `field` added.
    #[must_use]
    pub const fn with(self, field: FormField) -> Self {
        Self(self.0 | field.bit())
    }

    /// Whether `field` is in the set.
    #[must_use]
    pub const fn contains(self, field: FormField) -> bool {
        self.0 & field.bit() != 0
    }

    /// The fields of the set, in the order of the form.
    pub fn iter(self) -> impl Iterator<Item = FormField> {
        FormField::ALL
            .into_iter()
            .filter(move |field| self.contains(*field))
    }

    /// The set of the names joined by commas, as the institution row keeps them; a name
    /// that is no field is left out.
    #[must_use]
    pub fn from_names(names: &str) -> Self {
        names
            .split(',')
            .filter_map(|name| {
                FormField::ALL
                    .into_iter()
                    .find(|field| field.name() == name)
            })
            .collect()
    }
}

impl FromIterator<FormField> for FormFields {
    fn from_iter<I: IntoIterator<Item = FormField>>(fields: I) -> Self {
        fields.into_iter().fold(Self::NONE, Self::with)
    }
}

/// How much a field is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum FieldDemand {
    /// It may not be empty.
    Required,
    /// It shows, and may be empty.
    Optional,
    /// It shows under "More fields", and may be empty.
    Folded,
    /// The form does not have it.
    LeftOut,
}

impl FieldDemand {
    /// Every demand, from the most asked.
    pub const ALL: [Self; 4] = [Self::Required, Self::Optional, Self::Folded, Self::LeftOut];

    /// The name the forms post and the store keeps.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Required => "required",
            Self::Optional => "optional",
            Self::Folded => "folded",
            Self::LeftOut => "hidden",
        }
    }

    /// The demand called `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|demand| demand.name() == name)
    }

    /// Whether the library may ask this much for `field`: the preferred name is never
    /// required.
    #[must_use]
    pub fn fits(self, field: FormField) -> bool {
        self != Self::Required || field != FormField::PreferredName
    }
}

/// The library's patron form, read by the desk form, the portal and the spreadsheet, so
/// the three never disagree.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PatronForm {
    /// The fields the library requires.
    pub required: FormFields,
    /// The fields the library leaves out.
    pub hidden: FormFields,
    /// The fields the desk form keeps folded under "More fields".
    pub folded: FormFields,
}

impl PatronForm {
    /// How much the form asks for `field`.
    #[must_use]
    pub const fn demand(self, field: FormField) -> FieldDemand {
        if self.requires(field) {
            FieldDemand::Required
        } else if !self.shows(field) {
            FieldDemand::LeftOut
        } else if self.folds(field) {
            FieldDemand::Folded
        } else {
            FieldDemand::Optional
        }
    }

    /// The form that asks `demand` for each field where `of` gives one, and what this one
    /// asks for the others, which stay in the sets they are in.
    #[must_use]
    pub fn with(self, of: impl Fn(FormField) -> Option<FieldDemand>) -> Self {
        let set = |kept: FormFields, demand: FieldDemand| -> FormFields {
            FormField::ALL
                .into_iter()
                .filter(|field| match of(*field) {
                    Some(asked) => asked == demand,
                    None => kept.contains(*field),
                })
                .collect()
        };
        Self {
            required: set(self.required, FieldDemand::Required),
            hidden: set(self.hidden, FieldDemand::LeftOut),
            folded: set(self.folded, FieldDemand::Folded),
        }
    }

    /// Whether the form shows `field`.
    #[must_use]
    pub const fn shows(self, field: FormField) -> bool {
        !self.hidden.contains(field)
    }

    /// Whether `field` may not be empty. The preferred name always may: who has none is called
    /// by the first name (Koha: `Koha::Patron::store` fills it in). A field left out is never required: nobody could
    /// fill it in (Koha: the form has no `mandatory` input for a column it does not draw).
    #[must_use]
    pub const fn requires(self, field: FormField) -> bool {
        !matches!(field, FormField::PreferredName)
            && self.required.contains(field)
            && self.shows(field)
    }

    /// Whether the desk form keeps `field` folded. A required field never is: who registers a
    /// patron must see what is missing (Koha: the quick add form always draws the mandatory
    /// fields).
    #[must_use]
    pub const fn folds(self, field: FormField) -> bool {
        self.folded.contains(field) && self.shows(field) && !self.requires(field)
    }

    /// The first required field that `filled` says is empty, in the order of the form.
    #[must_use]
    pub fn missing(self, filled: impl Fn(FormField) -> bool) -> Option<FormField> {
        FormField::ALL
            .into_iter()
            .find(|field| self.requires(*field) && !filled(*field))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_left_out_is_never_required() {
        let both = PatronForm {
            required: FormFields::from_names("email,phone"),
            hidden: FormFields::from_names("email"),
            folded: FormFields::NONE,
        };
        assert!(!both.requires(FormField::Email));
        assert!(!both.shows(FormField::Email));
        assert_eq!(both.missing(|_| false), Some(FormField::Phone));
        assert_eq!(both.missing(|field| field == FormField::Phone), None);
    }

    #[test]
    fn a_set_keeps_the_form_order_and_drops_unknown_names() {
        let set = FormFields::from_names("staff_note,surname,cpf,cpf");
        assert_eq!(
            set.iter().map(FormField::name).collect::<Vec<_>>(),
            ["cpf", "staff_note"]
        );
        assert_eq!(FormFields::from_names(""), FormFields::NONE);
        assert_eq!(PatronForm::default().missing(|_| false), None);
    }

    #[test]
    fn a_required_field_or_one_left_out_is_never_folded() {
        let form = PatronForm {
            required: FormFields::from_names("email"),
            hidden: FormFields::from_names("phone"),
            folded: FormFields::from_names("email,phone,address"),
        };
        assert!(!form.folds(FormField::Email));
        assert!(!form.folds(FormField::Phone));
        assert!(form.folds(FormField::Address));
        assert!(!form.folds(FormField::Cpf));
    }

    #[test]
    fn a_form_asks_otherwise_only_where_it_is_told() {
        let standard = PatronForm {
            required: FormFields::from_names("email,cpf"),
            hidden: FormFields::from_names("email"),
            folded: FormFields::from_names("phone"),
        };
        assert_eq!(standard.with(|_| None), standard);
        let school = standard.with(|field| match field {
            FormField::DateOfBirth | FormField::Email => Some(FieldDemand::Required),
            FormField::Phone => Some(FieldDemand::LeftOut),
            _ => None,
        });
        for (field, demand) in [
            (FormField::DateOfBirth, FieldDemand::Required),
            (FormField::Email, FieldDemand::Required),
            (FormField::Phone, FieldDemand::LeftOut),
            (FormField::Cpf, FieldDemand::Required),
            (FormField::Address, FieldDemand::Optional),
        ] {
            assert_eq!(school.demand(field), demand, "{field:?}");
        }
        for demand in FieldDemand::ALL {
            assert_eq!(FieldDemand::from_name(demand.name()), Some(demand));
        }
    }

    #[test]
    fn the_preferred_name_is_never_required() {
        let form = PatronForm {
            required: FormFields::from_names("preferred_name,first_name"),
            hidden: FormFields::NONE,
            folded: FormFields::NONE,
        };
        assert!(!form.requires(FormField::PreferredName));
        assert_eq!(form.missing(|field| field == FormField::FirstName), None);
    }
}
