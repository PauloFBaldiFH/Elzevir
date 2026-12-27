// SPDX-License-Identifier: GPL-3.0-or-later
//! Telling the library by e-mail that people registered themselves
//! (docs/specs/opac/patron-account.md, item 40e).

use elzevir_app::patrons::PatronDeskError;
use elzevir_app::self_registration::RegistrationsToTell;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::opac_policy::{OpacFile, OpacPolicy};
use elzevir_domain::registration_mail::RegistrationMail;
use rusqlite::{Connection, params};

use crate::ElzevirStore;
use crate::hold_placed_notices::given;

/// The policy of the OPAC; these choices have no key in the file.
pub(crate) fn policy(connection: &Connection) -> rusqlite::Result<OpacPolicy> {
    let row = crate::policy::opac_row(connection)?;
    Ok(OpacPolicy::resolve(&OpacFile::default(), &row))
}

/// Notes that the library is to be told of one more person who registered at `branch`, when
/// it asks to be.
///
/// Koha: `Koha::Patron::notify_library_of_registration`, one message for each person, with
/// their data.
pub(crate) fn queue(connection: &Connection, branch: BranchId) -> rusqlite::Result<()> {
    if policy(connection)?.registration_mail().value == RegistrationMail::Nobody {
        return Ok(());
    }
    connection
        .execute(
            "INSERT INTO registration_mails (branch_id, people) VALUES (?1, 1)
             ON CONFLICT (branch_id) DO UPDATE SET people = people + 1",
            [branch.0],
        )
        .map(drop)
}

/// The library was told of `people` who registered at `branch`: those who came while the
/// message went are told in the next one.
pub(crate) fn told(connection: &Connection, branch: BranchId, people: u32) -> rusqlite::Result<()> {
    connection.execute(
        "DELETE FROM registration_mails WHERE branch_id = ?1 AND people <= ?2",
        params![branch.0, people],
    )?;
    connection
        .execute(
            "UPDATE registration_mails SET people = people - ?2 WHERE branch_id = ?1",
            params![branch.0, people],
        )
        .map(drop)
}

impl ElzevirStore {
    /// How many people registered themselves at each branch and the library was not told of,
    /// with where to tell it. None once it asks not to be told.
    ///
    /// # Errors
    ///
    /// [`PatronDeskError`] when storage fails.
    pub fn registrations_to_tell(&self) -> Result<Vec<RegistrationsToTell>, PatronDeskError> {
        self.readers()
            .read(to_tell)
            .map_err(|error: rusqlite::Error| PatronDeskError::Unavailable(error.to_string()))
    }
}

fn to_tell(connection: &Connection) -> rusqlite::Result<Vec<RegistrationsToTell>> {
    let policy = policy(connection)?;
    let mail = policy.registration_mail().value;
    if mail == RegistrationMail::Nobody {
        return Ok(Vec::new());
    }
    let chosen = given(Some(&policy.registration_mail_address().value)).map(ToOwned::to_owned);
    connection
        .prepare_cached(
            "SELECT b.id, b.name, b.email, m.people FROM registration_mails m
             JOIN branches b ON b.id = m.branch_id ORDER BY b.id",
        )?
        .query_map([], |row| {
            let email: Option<String> = row.get(2)?;
            Ok(RegistrationsToTell {
                branch: BranchId(row.get(0)?),
                library: row.get(1)?,
                people: row.get(3)?,
                to: match mail {
                    RegistrationMail::Branch => given(email.as_deref()).map(ToOwned::to_owned),
                    RegistrationMail::Address => chosen.clone(),
                    RegistrationMail::Library | RegistrationMail::Nobody => None,
                },
            })
        })?
        .collect()
}
