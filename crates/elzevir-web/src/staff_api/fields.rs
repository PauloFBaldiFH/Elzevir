// SPDX-License-Identifier: GPL-3.0-or-later
//! The fields of a patron as another system sends them, over the ones of the record
//! (docs/specs/operations/staff-api.md, items 21 and 21a). What is not sent stays; `null`
//! empties what may be empty.

#![expect(
    clippy::option_option,
    reason = "a field left out and one sent as null say different things"
)]

use axum::http::StatusCode;
use axum::response::Response;
use elzevir_app::patron_fields::{
    ExtraProblem, ExtraValue, FieldKind, PatronExtra, PatronFieldLine,
};
use elzevir_app::patrons::{
    PatronCategory, PatronField, PatronFields, PatronRefusal, ReadingHistory,
};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::mobile_number::{MobileNumber, NumberDefaults};
use elzevir_domain::patron::{Cpf, PatronCategoryId, PatronFieldId};
use jiff::civil::Date;
use serde::{Deserialize, Deserializer};

use super::refusals::{of_additional, refused, unknown_field};
use crate::AppState;
use crate::api::error;

/// A field that was sent, `null` included; absent, it is not read at all.
fn sent<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    from: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::deserialize(from).map(Some)
}

/// Why two people alike are not one.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct NotTheSame {
    pub(super) reason: String,
}

/// The contacts sent.
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Contacts {
    #[serde(deserialize_with = "sent")]
    email: Option<Option<String>>,
    #[serde(deserialize_with = "sent")]
    second_email: Option<Option<String>>,
    #[serde(deserialize_with = "sent")]
    phone: Option<Option<String>>,
    #[serde(deserialize_with = "sent")]
    mobile_number: Option<Option<String>>,
    #[serde(deserialize_with = "sent")]
    address: Option<Option<String>>,
}

/// A value of an additional field, named as the library named it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Extra {
    name: String,
    /// The text, the day, or the label of the option; `null` empties the field.
    value: Option<String>,
}

/// The body of a registration and of a change.
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Sent {
    card: Option<String>,
    #[serde(deserialize_with = "sent")]
    external_id: Option<Option<String>>,
    #[serde(deserialize_with = "sent")]
    id_number: Option<Option<String>>,
    surname: Option<String>,
    #[serde(deserialize_with = "sent")]
    first_name: Option<Option<String>>,
    #[serde(deserialize_with = "sent")]
    preferred_name: Option<Option<String>>,
    #[serde(deserialize_with = "sent")]
    date_of_birth: Option<Option<Date>>,
    branch_id: Option<i64>,
    branch: Option<String>,
    category_id: Option<i64>,
    category: Option<String>,
    expires: Option<Date>,
    contacts: Contacts,
    fields: Vec<Extra>,
    /// Only a registration has it.
    pub(super) accept_duplicate: Option<NotTheSame>,
}

/// What was sent and cannot be the field of a record.
pub(super) enum Problem {
    /// One thing said in two ways.
    Twice,
    Refused(PatronRefusal),
    /// The library has no additional field with this name.
    UnknownField(String),
    /// The field is of sensitive data and has a value, which only the desk changes.
    Covered(String),
}

impl Problem {
    pub(super) fn answer(self, lists: &Lists) -> Response {
        match self {
            Self::Twice => error(StatusCode::BAD_REQUEST, "bad_request"),
            Self::Refused(refusal) => refused(refusal, lists),
            Self::UnknownField(name) => unknown_field(&name),
            Self::Covered(name) => of_additional("covered", &name),
        }
    }
}

const fn bad(field: PatronField) -> Problem {
    Problem::Refused(PatronRefusal::BadField(field))
}

/// What the names in a body are of.
pub(super) struct Lists {
    branches: Vec<elzevir_app::catalog::Named<BranchId>>,
    categories: Vec<PatronCategory>,
    fields: Vec<PatronFieldLine>,
}

impl Lists {
    pub(super) async fn read(state: &AppState) -> Result<Self, ()> {
        let catalog = std::sync::Arc::clone(&state.inner.opac.catalog);
        let desk = state.patrons.clone().ok_or(())?;
        tokio::task::spawn_blocking(move || {
            Ok(Self {
                branches: catalog.codes().map_err(drop)?.branches,
                categories: desk.categories().map_err(drop)?,
                fields: desk.fields().map_err(drop)?,
            })
        })
        .await
        .map_err(drop)?
    }

    pub(super) fn field_name(&self, id: PatronFieldId) -> Option<&str> {
        let line = self.fields.iter().find(|line| line.id == id)?;
        Some(&line.spec.name)
    }

    /// The branch with the number or the name sent; `None` when neither was.
    pub(super) fn branch(
        &self,
        id: Option<i64>,
        name: Option<&str>,
    ) -> Result<Option<BranchId>, Problem> {
        let known = self.branches.iter().map(|one| (one.id, one.name.clone()));
        let asked = (id.map(BranchId), name);
        named(asked, known, PatronRefusal::UnknownBranch)
    }

    fn field(&self, name: &str) -> Result<&PatronFieldLine, Problem> {
        (self.fields.iter())
            .find(|line| line.spec.name == name.trim())
            .ok_or_else(|| Problem::UnknownField(name.to_owned()))
    }
}

/// The number, or the one of the row with the name; `None` when neither was sent.
fn named<T: Copy>(
    (number, name): (Option<T>, Option<&str>),
    rows: impl IntoIterator<Item = (T, String)>,
    unknown: PatronRefusal,
) -> Result<Option<T>, Problem> {
    match (number, name) {
        (Some(_), Some(_)) => Err(Problem::Twice),
        // The writer refuses a number that is of nothing.
        (Some(number), None) => Ok(Some(number)),
        (None, None) => Ok(None),
        (None, Some(name)) => (rows.into_iter())
            .find(|(_, known)| known == name.trim())
            .map(|(number, _)| Some(number))
            .ok_or(Problem::Refused(unknown)),
    }
}

fn set<T: Clone>(field: &mut Option<T>, sent: Option<&Option<T>>) {
    if let Some(sent) = sent {
        field.clone_from(sent);
    }
}

fn value_of(line: &PatronFieldLine, text: &str) -> Result<ExtraValue, Problem> {
    let text = text.trim();
    let value = match &line.spec.kind {
        FieldKind::Text(_) => (!text.is_empty()).then(|| ExtraValue::Text(text.to_owned())),
        FieldKind::Date(_) => text.parse().ok().map(ExtraValue::Date),
        FieldKind::List(options) => (options.iter())
            .find(|option| option.label == text)
            .and_then(|option| option.id)
            .map(ExtraValue::Option),
    };
    let invalid = PatronRefusal::BadExtra(line.id, ExtraProblem::Invalid);
    value.ok_or(Problem::Refused(invalid))
}

impl Sent {
    /// A patron who enrols on `today` with what was sent. What a record cannot be without is
    /// refused by the writer, as from the form.
    pub(super) fn new_patron(
        &self,
        today: Date,
        lists: &Lists,
        numbers: &NumberDefaults,
    ) -> Result<PatronFields, Problem> {
        let empty = PatronFields {
            cardnumber: String::new(),
            surname: String::new(),
            first_name: None,
            preferred_name: None,
            cpf: None,
            external_id: None,
            date_of_birth: None,
            email: None,
            second_email: None,
            phone: None,
            mobile_number: None,
            address: None,
            branch: BranchId(0),
            category: PatronCategoryId(0),
            enrolled: today,
            expires: None,
            staff_note: None,
            // As the form of the desk starts: keeping it is a choice of the person.
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        };
        self.over(&empty, lists, numbers)
    }

    /// `stored` with what was sent in its place.
    pub(super) fn over(
        &self,
        stored: &PatronFields,
        lists: &Lists,
        numbers: &NumberDefaults,
    ) -> Result<PatronFields, Problem> {
        let mut fields = stored.clone();
        if let Some(card) = &self.card {
            fields.cardnumber.clone_from(card);
        }
        if let Some(surname) = &self.surname {
            fields.surname.clone_from(surname);
        }
        set(&mut fields.external_id, self.external_id.as_ref());
        set(&mut fields.first_name, self.first_name.as_ref());
        set(&mut fields.preferred_name, self.preferred_name.as_ref());
        set(&mut fields.date_of_birth, self.date_of_birth.as_ref());
        if let Some(number) = &self.id_number {
            let number = number.as_deref().map(Cpf::parse).transpose();
            fields.cpf = number.map_err(|_| bad(PatronField::Cpf))?;
        }
        if self.expires.is_some() {
            fields.expires = self.expires;
        }
        let contacts = &self.contacts;
        set(&mut fields.email, contacts.email.as_ref());
        set(&mut fields.second_email, contacts.second_email.as_ref());
        set(&mut fields.phone, contacts.phone.as_ref());
        set(&mut fields.address, contacts.address.as_ref());
        if let Some(number) = &contacts.mobile_number {
            let number = (number.as_deref())
                .map(|typed| MobileNumber::read(typed, numbers))
                .transpose()
                .map_err(|_| bad(PatronField::MobileNumber))?;
            fields.mobile_number = number.map(|(number, _)| number);
        }
        if let Some(branch) = lists.branch(self.branch_id, self.branch.as_deref())? {
            fields.branch = branch;
        }
        let known = (lists.categories.iter()).map(|one| (one.id, one.name.clone()));
        let category = (
            self.category_id.map(PatronCategoryId),
            self.category.as_deref(),
        );
        if let Some(category) = named(category, known, PatronRefusal::UnknownCategory)? {
            fields.category = category;
        }
        self.extra_over(&mut fields.extra, lists)?;
        Ok(fields)
    }

    /// Puts the values sent of each additional field in place of all it had.
    fn extra_over(&self, extra: &mut Vec<PatronExtra>, lists: &Lists) -> Result<(), Problem> {
        let mut values = Vec::new();
        for one in &self.fields {
            let line = lists.field(&one.name)?;
            extra.retain(|held| held.field != line.id);
            if let Some(text) = &one.value {
                values.push(PatronExtra {
                    field: line.id,
                    value: value_of(line, text)?,
                });
            }
        }
        extra.extend(values);
        Ok(())
    }

    /// Refuses to write over what is covered: a system does not know what is there
    /// (patron-attributes.md, item 29).
    pub(super) fn leaves_covered(
        &self,
        covered: &[PatronFieldId],
        lists: &Lists,
    ) -> Result<(), Problem> {
        for one in &self.fields {
            if covered.contains(&lists.field(&one.name)?.id) {
                return Err(Problem::Covered(one.name.trim().to_owned()));
            }
        }
        Ok(())
    }

    /// The additional fields that were only emptied.
    pub(super) fn erased(&self, lists: &Lists) -> Vec<PatronFieldId> {
        let filled = |name: &str| {
            (self.fields.iter()).any(|other| other.name.trim() == name && other.value.is_some())
        };
        (lists.fields.iter())
            .filter(|line| {
                let name = line.spec.name.as_str();
                (self.fields.iter()).any(|one| one.name.trim() == name) && !filled(name)
            })
            .map(|line| line.id)
            .collect()
    }
}
