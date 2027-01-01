// SPDX-License-Identifier: GPL-3.0-or-later
//! What a provider does with a person of the institution who has no record at the library, and
//! what it brings of who has one (docs/specs/operations/institutional-login.md, section 7).

use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronCategoryId;
use serde::{Deserialize, Serialize};

use super::{Arrival, Person};
use crate::patron_details::{DetailChanges, changes};
use crate::patrons::PatronFields;

/// What happens to a person whose record is not found (item 39).
///
/// Koha: `auto_register_opac`, `default_library_id` and `default_category_id` of
/// `identity_provider_domains`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Newcomers {
    /// Nobody enters, and the page says to ask at the desk.
    #[default]
    Refuse,
    /// The record waits, with those of whoever registers alone, for the staff to confirm it.
    Ask {
        /// Where it is made.
        branch: BranchId,
    },
    /// The record is made whole.
    Register {
        /// Where.
        branch: BranchId,
        /// In which category.
        category: PatronCategoryId,
    },
}

impl Newcomers {
    /// Its stable name, stored and in forms.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Refuse => "refuse",
            Self::Ask { .. } => "ask",
            Self::Register { .. } => "register",
        }
    }

    /// The branch where records are made.
    #[must_use]
    pub const fn branch(self) -> Option<BranchId> {
        match self {
            Self::Refuse => None,
            Self::Ask { branch } | Self::Register { branch, .. } => Some(branch),
        }
    }

    /// The category they are made in, when it is chosen here.
    #[must_use]
    pub const fn category(self) -> Option<PatronCategoryId> {
        match self {
            Self::Refuse | Self::Ask { .. } => None,
            Self::Register { category, .. } => Some(category),
        }
    }

    /// The choice of this stable name, with the places chosen; `None` when one is missing or
    /// there is no such name.
    #[must_use]
    pub fn of(
        name: &str,
        branch: Option<BranchId>,
        category: Option<PatronCategoryId>,
    ) -> Option<Self> {
        match name {
            "refuse" => Some(Self::Refuse),
            "ask" => Some(Self::Ask { branch: branch? }),
            "register" => Some(Self::Register {
                branch: branch?,
                category: category?,
            }),
            _ => None,
        }
    }
}

/// What each sign-in brings to the record of who is linked (item 43).
///
/// Koha: `update_on_auth` of `identity_provider_domains`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Brings {
    /// The surname and the given name.
    pub names: bool,
    /// The e-mail that the provider says it verified.
    pub email: bool,
}

/// What a person is called.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Names {
    /// As the provider parts them.
    Apart {
        /// Surname.
        surname: String,
        /// Given name.
        first_name: String,
    },
    /// The whole name, which nobody parted.
    Whole(String),
}

impl Names {
    /// The names of `person`; `None` when the provider told none.
    #[must_use]
    pub fn of(person: &Person) -> Option<Self> {
        match (&person.family_name, &person.given_name) {
            (Some(surname), Some(first_name)) => Some(Self::Apart {
                surname: surname.clone(),
                first_name: first_name.clone(),
            }),
            (family, given) => person
                .name
                .as_ref()
                .or(family.as_ref())
                .or(given.as_ref())
                .cloned()
                .map(Self::Whole),
        }
    }

    /// The surname and the given name of a new record: a whole name goes in the first, for
    /// the staff to part (item 41).
    #[must_use]
    pub fn parts(&self) -> (&str, Option<&str>) {
        match self {
            Self::Apart {
                surname,
                first_name,
            } => (surname, Some(first_name)),
            Self::Whole(name) => (name, None),
        }
    }
}

impl Arrival {
    /// What came different from the record of `current`, among what the library lets come
    /// (item 43). What did not come changes nothing.
    #[must_use]
    pub fn brought(&self, current: &PatronFields) -> DetailChanges {
        let mut came = Vec::new();
        if self.offer.brings.names
            && let Some(Names::Apart {
                surname,
                first_name,
            }) = &self.names
        {
            came.push(("surname".to_owned(), surname.clone()));
            came.push(("first_name".to_owned(), first_name.clone()));
        }
        if self.offer.brings.email
            && let Some(email) = &self.verified_email
        {
            came.push(("email".to_owned(), email.clone()));
        }
        came.retain(|(_, text)| !text.trim().is_empty());
        changes(current, &came)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patrons::ReadingHistory;
    use crate::sign_in_providers::{FindBy, NamedProvider, PatronOffer, ProviderId};
    use jiff::civil::date;

    fn person(family: Option<&str>, given: Option<&str>, name: Option<&str>) -> Person {
        let text = |text: Option<&str>| text.map(str::to_owned);
        Person {
            issuer: "https://login.example".to_owned(),
            subject: "f3a1".to_owned(),
            name: text(name),
            family_name: text(family),
            given_name: text(given),
            email: None,
            username: None,
            number: None,
        }
    }

    #[test]
    fn a_choice_needs_the_places_it_makes_records_in() {
        let (branch, category) = (BranchId(2), PatronCategoryId(5));
        let all = [
            Newcomers::Refuse,
            Newcomers::Ask { branch },
            Newcomers::Register { branch, category },
        ];
        for one in all {
            assert_eq!(
                Newcomers::of(one.as_str(), one.branch(), one.category()),
                Some(one)
            );
        }
        assert_eq!(Newcomers::of("ask", None, Some(category)), None);
        assert_eq!(Newcomers::of("register", Some(branch), None), None);
        assert_eq!(Newcomers::of("other", Some(branch), Some(category)), None);
    }

    #[test]
    fn a_name_that_nobody_parted_stays_whole() {
        let names = |family, given, name| Names::of(&person(family, given, name));
        assert_eq!(names(None, None, None), None);
        let whole = names(Some("Fictícia"), None, Some("Ana Fictícia")).unwrap();
        assert_eq!(whole.parts(), ("Ana Fictícia", None));
        let apart = names(Some("Fictícia"), Some("Ana"), Some("Ana F.")).unwrap();
        assert_eq!(apart.parts(), ("Fictícia", Some("Ana")));
    }

    #[test]
    fn only_what_came_different_and_may_come_is_brought() {
        let current = PatronFields {
            cardnumber: "7".to_owned(),
            surname: "Antiga".to_owned(),
            first_name: Some("Ana".to_owned()),
            preferred_name: Some("Aninha".to_owned()),
            external_id: Some("2026001".to_owned()),
            cpf: None,
            date_of_birth: None,
            email: Some("ana@old.example".to_owned()),
            second_email: None,
            phone: None,
            mobile_number: None,
            address: None,
            branch: BranchId(1),
            category: PatronCategoryId(1),
            enrolled: date(2026, 1, 31),
            expires: None,
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        };
        let arrival = |brings, names, email: Option<&str>| Arrival {
            provider: NamedProvider {
                id: ProviderId(1),
                name: "University".to_owned(),
            },
            offer: PatronOffer {
                find_by: FindBy::Email,
                field: None,
                newcomers: Newcomers::Refuse,
                brings,
            },
            subject: "f3a1".to_owned(),
            number: Some("other".to_owned()),
            names,
            verified_email: email.map(str::to_owned),
            at: "2026-12-31T12:00:00Z".parse().unwrap(),
            waiting: Some(PatronCategoryId(9)),
            today: date(2026, 12, 31),
        };
        let apart = Some(Names::Apart {
            surname: "Nova".to_owned(),
            first_name: "Ana".to_owned(),
        });
        let everything = Brings {
            names: true,
            email: true,
        };
        let new = arrival(everything, apart.clone(), Some("ana@new.example"));
        let brought = new.brought(&current);
        let names: Vec<&str> = brought.keys().map(String::as_str).collect();
        assert_eq!(names, ["email", "surname"]);
        assert_eq!(brought["surname"].as_deref(), Some("Nova"));
        assert_eq!(new.place(), None);
        // Off, or not told, or not parted: nothing changes.
        let nothing = [
            arrival(Brings::default(), apart, Some("ana@new.example")),
            arrival(everything, None, None),
            arrival(everything, Some(Names::Whole("Ana Nova".to_owned())), None),
        ];
        for arrival in nothing {
            assert!(arrival.brought(&current).is_empty(), "{arrival:?}");
        }
    }
}
