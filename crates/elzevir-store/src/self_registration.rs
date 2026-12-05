// SPDX-License-Identifier: GPL-3.0-or-later
//! A person enrolling themselves from the OPAC, on SQLite: the writer chooses the card
//! number (docs/specs/opac/patron-account.md, items 35 to 40).

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::patron_account::PatronAccountError;
use elzevir_app::patrons::{PatronCommand, PatronOutput, PatronRefusal};
use elzevir_app::self_registration::{
    Known, Registered, RegistrationOffer, SelfRegistration, SelfRegistrations, may_be,
    next_cardnumber,
};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronCategoryId;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, params};

use crate::patrons::refused;
use crate::{CommandFailed, ElzevirStore, StoreError};

type Failed = CommandFailed<WriteRefusal>;

/// Enrols the person inside the writer's transaction (items 37 and 38).
pub(crate) fn apply(
    connection: &Connection,
    registration: &SelfRegistration,
) -> Result<PatronOutput, Failed> {
    if possible_duplicate(connection, registration).map_err(StoreError::from)? {
        return Err(refused(PatronRefusal::PossibleDuplicate));
    }
    let largest: Option<i64> = connection
        .query_row(
            "SELECT max(CAST(cardnumber AS INTEGER)) FROM patrons
             WHERE cardnumber <> '' AND cardnumber NOT GLOB '*[^0-9]*'",
            [],
            |row| row.get(0),
        )
        .map_err(StoreError::from)?;
    // A digits-only number past `i64::MAX` reads as `i64::MAX`, which has no successor.
    let Some(cardnumber) = next_cardnumber(largest) else {
        return Err(refused(PatronRefusal::NoCardnumber));
    };
    let PatronOutput::Added(patron) =
        crate::patrons::add(connection, &registration.fields(cardnumber.clone()))?
    else {
        return Err(refused(PatronRefusal::UnknownPatron));
    };
    connection
        .execute(
            "UPDATE patrons SET password_hash = ?1 WHERE id = ?2",
            params![registration.password_hash, patron.0],
        )
        .map_err(StoreError::from)?;
    Ok(PatronOutput::SelfRegistered(Registered {
        patron,
        cardnumber,
    }))
}

/// Whether a patron on file may be the person (item 37). Names are compared in Rust, since
/// SQLite folds the case of ASCII letters only.
fn possible_duplicate(
    connection: &Connection,
    registration: &SelfRegistration,
) -> rusqlite::Result<bool> {
    let mut statement = connection.prepare(
        "SELECT surname, first_name, date_of_birth FROM patrons WHERE anonymized_at IS NULL",
    )?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let surname: String = row.get(0)?;
        let first_name: Option<String> = row.get(1)?;
        let born: Option<String> = row.get(2)?;
        let known = Known {
            surname: &surname,
            first_name: first_name.as_deref(),
            date_of_birth: born.and_then(|text| text.parse::<Date>().ok()),
        };
        if may_be(known, registration) {
            return Ok(true);
        }
    }
    Ok(false)
}

impl ElzevirStore {
    /// The waiting category and the branches offered, by name (item 35); the error names
    /// what is not found.
    ///
    /// # Errors
    /// The reason, for a name that is not a category or a branch, or when storage fails.
    pub fn registration_offer(
        &self,
        category: &str,
        branches: &[String],
    ) -> Result<RegistrationOffer, String> {
        let (found, all) = self
            .readers()
            .read(|c| {
                let found: Option<i64> = c
                    .query_row(
                        "SELECT id FROM patron_categories WHERE name = ?1",
                        [category],
                        |row| row.get(0),
                    )
                    .optional()?;
                let mut statement = c.prepare("SELECT id, name FROM branches ORDER BY name")?;
                let all = statement
                    .query_map([], |row| Ok((BranchId(row.get(0)?), row.get(1)?)))?
                    .collect::<rusqlite::Result<Vec<(BranchId, String)>>>()?;
                Ok((found, all))
            })
            .map_err(|error: rusqlite::Error| error.to_string())?;
        let category = found.map(PatronCategoryId).ok_or_else(|| {
            format!("self_registration_category: no patron category {category:?}")
        })?;
        if let Some(missing) = branches
            .iter()
            .find(|name| !all.iter().any(|(_, branch)| branch == *name))
        {
            return Err(format!("self_registration_branches: no branch {missing:?}"));
        }
        let branches = all
            .into_iter()
            .filter(|(_, name)| branches.is_empty() || branches.contains(name))
            .collect::<Vec<_>>();
        if branches.is_empty() {
            return Err("self_registration: there is no branch to offer".to_owned());
        }
        Ok(RegistrationOffer { category, branches })
    }
}

impl SelfRegistrations for ElzevirStore {
    fn register(
        &self,
        registration: SelfRegistration,
    ) -> Result<Result<Registered, PatronRefusal>, PatronAccountError> {
        let unavailable = |error: &dyn std::fmt::Display| PatronAccountError(error.to_string());
        // The person acts, not a staff member (item 38).
        let pending = self
            .submit(WriteCommand::Patrons(PatronCommand::SelfRegister(
                Box::new(registration),
            )))
            .map_err(|error| unavailable(&error))?;
        match pending.wait() {
            Ok(WriteOutput::Patrons(PatronOutput::SelfRegistered(registered))) => {
                Ok(Ok(registered))
            }
            Ok(_) => Err(unavailable(&"unexpected answer")),
            Err(CommandFailed::Rejected(WriteRefusal::Patrons(refusal))) => Ok(Err(refusal)),
            Err(failure) => Err(unavailable(&failure)),
        }
    }
}
