// SPDX-License-Identifier: GPL-3.0-or-later
//! Guarantors: who answers for a patron, and the rules of a category
//! (docs/specs/circulation/guarantors.md, items 1 to 5).

use serde::{Deserialize, Serialize};

use crate::catalog::Money;
use crate::patron::PatronId;

/// Most guarantors of one patron.
pub const MAX_GUARANTORS: usize = 5;
/// Most relationships in the library's list.
pub const MAX_RELATIONSHIPS: usize = 50;
/// Most characters of a relationship.
pub const MAX_RELATIONSHIP: usize = 100;
/// Most characters of the name of a guarantor outside the library.
pub const MAX_NAME: usize = 256;

/// Whether the patrons of a category have guarantors.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum GuaranteeRule {
    /// They have none.
    #[default]
    Never,
    /// They may have some (Koha: `can_be_guarantee`).
    Allowed,
    /// They must have one (Koha: `ChildNeedsGuarantor`).
    Required,
}

impl GuaranteeRule {
    /// Its stored number.
    #[must_use]
    pub const fn number(self) -> i64 {
        match self {
            Self::Never => 0,
            Self::Allowed => 1,
            Self::Required => 2,
        }
    }

    /// The rule of a stored number; an unknown number is the default.
    #[must_use]
    pub const fn from_number(number: i64) -> Self {
        match number {
            1 => Self::Allowed,
            2 => Self::Required,
            _ => Self::Never,
        }
    }
}

/// A category's limits on what a patron's family owes before the patron cannot borrow
/// (docs/specs/circulation/guarantors.md, item 10); none is off.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuaranteeLimits {
    /// What the patron's guarantees may owe (Koha: `noissueschargeguarantees`).
    pub guarantees: Option<Money>,
    /// What the patron's family may owe (Koha: `noissueschargeguarantorswithguarantees`).
    pub family: Option<Money>,
}

/// What a guarantee lets their guarantors see on the OPAC
/// (docs/specs/circulation/guarantors.md, item 13); nothing for a new patron.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuarantorView {
    /// Their current loans (Koha: `privacy_guarantor_checkouts`).
    pub checkouts: bool,
    /// Their fines and charges (Koha: `privacy_guarantor_fines`).
    pub fines: bool,
}

/// A field a dependent's form may copy from the guarantor's record
/// (docs/specs/circulation/guarantors.md, item 17).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SharedField {
    /// Surname.
    Surname,
    /// E-mail address.
    Email,
    /// Phone number.
    Phone,
    /// Postal address.
    Address,
}

impl SharedField {
    /// Every field, in the order of the form.
    pub const ALL: [Self; 4] = [Self::Surname, Self::Email, Self::Phone, Self::Address];

    /// The field's name in the choice registry and in the institution row.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Surname => "surname",
            Self::Email => "email",
            Self::Phone => "phone",
            Self::Address => "address",
        }
    }

    const fn bit(self) -> u8 {
        match self {
            Self::Surname => 1,
            Self::Email => 2,
            Self::Phone => 4,
            Self::Address => 8,
        }
    }
}

/// The fields copied into a dependent's form: a set, so that the policy stays `Copy`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SharedFields(u8);

impl SharedFields {
    /// What a new Koha copies: the e-mail, the phone and the address (`PrefillGuaranteeField`).
    pub const KOHA_DEFAULT: Self =
        Self(SharedField::Email.bit() | SharedField::Phone.bit() | SharedField::Address.bit());

    /// Whether `field` is copied.
    #[must_use]
    pub const fn contains(self, field: SharedField) -> bool {
        self.0 & field.bit() != 0
    }

    /// The fields copied, in the order of the form.
    pub fn iter(self) -> impl Iterator<Item = SharedField> {
        SharedField::ALL
            .into_iter()
            .filter(move |field| self.contains(*field))
    }

    /// The set of the names joined by commas, as the institution row keeps them; a name
    /// that is no field is left out.
    #[must_use]
    pub fn from_names(names: &str) -> Self {
        let bits = names
            .split(',')
            .filter_map(|name| SharedField::ALL.into_iter().find(|f| f.name() == name))
            .fold(0, |bits, field| bits | field.bit());
        Self(bits)
    }
}

/// Who answers for a patron.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Guarantor {
    /// A patron of the library.
    Patron {
        /// The guarantor.
        patron: PatronId,
        /// From the library's list; empty when the list is.
        relationship: String,
    },
    /// A person outside the library (Koha: `contactname` and `relationship`).
    Outside {
        /// Their name.
        name: String,
        /// From the library's list; empty when the list is.
        relationship: String,
    },
}

impl Guarantor {
    /// The relationship.
    #[must_use]
    pub fn relationship(&self) -> &str {
        match self {
            Self::Patron { relationship, .. } | Self::Outside { relationship, .. } => relationship,
        }
    }
}

/// What the rules need to know of a patron named as guarantor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuarantorFacts {
    /// Whether they have guarantors of their own.
    pub is_guarantee: bool,
    /// Whether their category lets its patrons be guarantors.
    pub may_guarantee: bool,
}

/// Why guarantors were refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum GuarantorRefusal {
    /// The patron's category says never.
    #[error("the category has no guarantors")]
    NotAllowed,
    /// The patron's category requires one, and none is left.
    #[error("the category requires a guarantor")]
    Required,
    /// A guarantor is the patron.
    #[error("a patron cannot guarantee themselves")]
    Itself,
    /// A guarantor is not a patron.
    #[error("no such guarantor")]
    UnknownGuarantor,
    /// A guarantor comes twice, or more than one person is outside the library.
    #[error("a guarantor comes twice")]
    Repeated,
    /// A guarantor has guarantors of their own (Koha: `invalid_guarantor`).
    #[error("the guarantor is a guarantee")]
    GuarantorIsGuarantee,
    /// A guarantor's category does not let its patrons be guarantors (Koha:
    /// `child_guarantor`).
    #[error("the guarantor's category cannot guarantee")]
    GuarantorIsMinor,
    /// The patron is a guarantor of someone (Koha: `guarantor_cant_have_guarantors`).
    #[error("a guarantor cannot have guarantors")]
    PatronIsGuarantor,
    /// A relationship is not in the library's list.
    #[error("the relationship is not in the list")]
    BadRelationship,
    /// More than [`MAX_GUARANTORS`], or a name empty or too long.
    #[error("the guarantors are not valid")]
    BadGuarantors,
}

/// Whether `guarantors` may answer for `patron`, of a category with `rule`, who is a
/// guarantor of someone when `is_guarantor`; `facts` tells of each patron named, `None`
/// for one who is not a patron.
///
/// Koha: `Koha::Patron::can_be_guaranteed_by` and `Koha::Patron::Relationship::store`.
///
/// # Errors
///
/// The first rule `guarantors` break.
pub fn check_guarantors(
    (patron, rule, is_guarantor): (PatronId, GuaranteeRule, bool),
    guarantors: &[Guarantor],
    relationships: &[String],
    facts: impl Fn(PatronId) -> Option<GuarantorFacts>,
) -> Result<(), GuarantorRefusal> {
    match rule {
        GuaranteeRule::Never if !guarantors.is_empty() => {
            return Err(GuarantorRefusal::NotAllowed);
        }
        GuaranteeRule::Required if guarantors.is_empty() => {
            return Err(GuarantorRefusal::Required);
        }
        _ => {}
    }
    if guarantors.len() > MAX_GUARANTORS {
        return Err(GuarantorRefusal::BadGuarantors);
    }
    if is_guarantor && !guarantors.is_empty() {
        return Err(GuarantorRefusal::PatronIsGuarantor);
    }
    let mut seen = Vec::with_capacity(guarantors.len());
    let mut outside = 0;
    for guarantor in guarantors {
        let relationship = guarantor.relationship();
        let listed = if relationships.is_empty() {
            relationship.is_empty()
        } else {
            relationships.iter().any(|name| name == relationship)
        };
        if !listed {
            return Err(GuarantorRefusal::BadRelationship);
        }
        match guarantor {
            Guarantor::Outside { name, .. } => {
                let length = name.trim().chars().count();
                if length == 0 || length > MAX_NAME {
                    return Err(GuarantorRefusal::BadGuarantors);
                }
                outside += 1;
                if outside > 1 {
                    return Err(GuarantorRefusal::Repeated);
                }
            }
            Guarantor::Patron { patron: other, .. } => {
                if *other == patron {
                    return Err(GuarantorRefusal::Itself);
                }
                if seen.contains(other) {
                    return Err(GuarantorRefusal::Repeated);
                }
                seen.push(*other);
                let known = facts(*other).ok_or(GuarantorRefusal::UnknownGuarantor)?;
                if known.is_guarantee {
                    return Err(GuarantorRefusal::GuarantorIsGuarantee);
                }
                if !known.may_guarantee {
                    return Err(GuarantorRefusal::GuarantorIsMinor);
                }
            }
        }
    }
    Ok(())
}

/// The library's list of relationships from `text`, one per line, or why it is not one.
///
/// # Errors
///
/// [`GuarantorRefusal::BadRelationship`] for a name too long, a repeated name or too many.
pub fn read_relationships(text: &str) -> Result<Vec<String>, GuarantorRefusal> {
    let mut names: Vec<String> = Vec::new();
    for line in text.lines() {
        let name = line.trim();
        if name.is_empty() {
            continue;
        }
        if name.chars().count() > MAX_RELATIONSHIP || names.iter().any(|seen| seen == name) {
            return Err(GuarantorRefusal::BadRelationship);
        }
        names.push(name.to_owned());
    }
    if names.len() > MAX_RELATIONSHIPS {
        return Err(GuarantorRefusal::BadRelationship);
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_copied_fields_keep_their_order_and_drop_unknown_names() {
        let named = |names: &str| {
            SharedFields::from_names(names)
                .iter()
                .map(SharedField::name)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            named("address,surname,city,surname"),
            ["surname", "address"]
        );
        assert_eq!(named(""), [""; 0]);
        assert_eq!(
            SharedFields::from_names("email,phone,address"),
            SharedFields::KOHA_DEFAULT
        );
    }

    const ME: PatronId = PatronId(1);

    fn parent(id: i64) -> Guarantor {
        Guarantor::Patron {
            patron: PatronId(id),
            relationship: "mother".to_owned(),
        }
    }

    fn outside(name: &str) -> Guarantor {
        Guarantor::Outside {
            name: name.to_owned(),
            relationship: "mother".to_owned(),
        }
    }

    /// Patron 2 is an adult, 3 a guarantee, 4 a minor; 9 does not exist.
    fn facts(id: PatronId) -> Option<GuarantorFacts> {
        match id.0 {
            2 => Some(GuarantorFacts {
                is_guarantee: false,
                may_guarantee: true,
            }),
            3 => Some(GuarantorFacts {
                is_guarantee: true,
                may_guarantee: true,
            }),
            4 => Some(GuarantorFacts {
                is_guarantee: false,
                may_guarantee: false,
            }),
            _ => None,
        }
    }

    fn check(
        rule: GuaranteeRule,
        is_guarantor: bool,
        list: &[Guarantor],
    ) -> Result<(), GuarantorRefusal> {
        let relationships = ["mother".to_owned(), "father".to_owned()];
        check_guarantors((ME, rule, is_guarantor), list, &relationships, facts)
    }

    #[test]
    fn the_category_decides_whether_there_are_guarantors() {
        assert_eq!(
            check(GuaranteeRule::Never, false, &[parent(2)]),
            Err(GuarantorRefusal::NotAllowed)
        );
        assert_eq!(check(GuaranteeRule::Never, false, &[]), Ok(()));
        assert_eq!(
            check(GuaranteeRule::Required, false, &[]),
            Err(GuarantorRefusal::Required)
        );
        assert_eq!(
            check(GuaranteeRule::Required, false, &[parent(2), outside("Ana")]),
            Ok(())
        );
        assert_eq!(check(GuaranteeRule::Allowed, false, &[]), Ok(()));
    }

    #[test]
    fn a_guarantor_must_be_an_adult_patron_without_guarantors() {
        use GuarantorRefusal as R;
        for (list, refusal) in [
            (vec![parent(1)], R::Itself),
            (vec![parent(9)], R::UnknownGuarantor),
            (vec![parent(3)], R::GuarantorIsGuarantee),
            (vec![parent(4)], R::GuarantorIsMinor),
            (vec![parent(2), parent(2)], R::Repeated),
            (vec![outside("Ana"), outside("Rui")], R::Repeated),
            (vec![outside("  ")], R::BadGuarantors),
            (
                vec![Guarantor::Patron {
                    patron: PatronId(2),
                    relationship: "aunt".to_owned(),
                }],
                R::BadRelationship,
            ),
        ] {
            assert_eq!(
                check(GuaranteeRule::Allowed, false, &list),
                Err(refusal),
                "{list:?}"
            );
        }
        assert_eq!(
            check(GuaranteeRule::Allowed, true, &[parent(2)]),
            Err(R::PatronIsGuarantor)
        );
        // A guarantor may leave a patron who guarantees others.
        assert_eq!(check(GuaranteeRule::Allowed, true, &[]), Ok(()));
    }

    #[test]
    fn an_empty_list_leaves_the_relationship_empty() {
        let blank = Guarantor::Outside {
            name: "Ana".to_owned(),
            relationship: String::new(),
        };
        assert_eq!(
            check_guarantors((ME, GuaranteeRule::Allowed, false), &[blank], &[], facts),
            Ok(())
        );
        assert_eq!(
            check_guarantors(
                (ME, GuaranteeRule::Allowed, false),
                &[outside("Ana")],
                &[],
                facts
            ),
            Err(GuarantorRefusal::BadRelationship)
        );
    }

    #[test]
    fn the_list_is_one_name_per_line() {
        assert_eq!(
            read_relationships(" mother \n\nfather\n"),
            Ok(vec!["mother".to_owned(), "father".to_owned()])
        );
        assert_eq!(
            read_relationships("mother\nmother"),
            Err(GuarantorRefusal::BadRelationship)
        );
        assert_eq!(
            read_relationships(&"x".repeat(101)),
            Err(GuarantorRefusal::BadRelationship)
        );
        assert_eq!(read_relationships(""), Ok(Vec::new()));
    }
}
