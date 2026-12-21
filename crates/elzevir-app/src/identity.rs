// SPDX-License-Identifier: GPL-3.0-or-later
//! The identity port: every sign-in asks it who a person is, whatever the proof
//! (docs/specs/operations/identity.md).

use std::fmt;
use std::sync::Arc;

use crate::patron_account::{self, PatronAccounts, PatronIdentity, PatronLoginRefused};
use crate::staff::{self, LoginRefused, StaffDirectory, StaffIdentity};

/// What a person presents to prove who they are.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Proof<'a> {
    /// A name and the password kept by the Elzevir.
    Password {
        /// The staff login, or the patron's card number.
        name: &'a str,
        /// The password as typed.
        password: &'a str,
    },
}

impl fmt::Debug for Proof<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            // Not the name either: a password is sometimes typed into the wrong field.
            Self::Password { .. } => f.debug_struct("Password").finish_non_exhaustive(),
        }
    }
}

/// Port: who the person behind a proof is.
pub trait IdentityProvider: Send + Sync {
    /// The staff member behind `proof`. A provider answers through
    /// [`staff::StaffAccount::admitted`], so the library's own refusals hold for every
    /// proof (spec, item 4).
    ///
    /// # Errors
    ///
    /// See [`LoginRefused`].
    fn staff(&self, proof: Proof<'_>) -> Result<StaffIdentity, LoginRefused>;

    /// The patron behind `proof`.
    ///
    /// # Errors
    ///
    /// See [`PatronLoginRefused`].
    fn patron(&self, proof: Proof<'_>) -> Result<PatronIdentity, PatronLoginRefused>;
}

/// The local provider: the accounts and passwords the Elzevir keeps (spec, item 3).
#[derive(Clone)]
pub struct LocalIdentities {
    staff: Arc<dyn StaffDirectory>,
    patrons: Option<Arc<dyn PatronAccounts>>,
}

impl LocalIdentities {
    /// The identities of `staff` and, where the institution has patron accounts, of
    /// `patrons`.
    #[must_use]
    pub fn new(staff: Arc<dyn StaffDirectory>, patrons: Option<Arc<dyn PatronAccounts>>) -> Self {
        Self { staff, patrons }
    }
}

impl IdentityProvider for LocalIdentities {
    fn staff(&self, proof: Proof<'_>) -> Result<StaffIdentity, LoginRefused> {
        let Proof::Password { name, password } = proof;
        staff::log_in(self.staff.as_ref(), name, password)
    }

    fn patron(&self, proof: Proof<'_>) -> Result<PatronIdentity, PatronLoginRefused> {
        let Proof::Password { name, password } = proof;
        let Some(patrons) = &self.patrons else {
            return Err(PatronLoginRefused::InvalidCredentials);
        };
        patron_account::log_in(patrons.as_ref(), name, password)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::staff::{Permission, StaffAccount, StaffDirectoryError, StaffId, hash_password};

    /// `ana` may enter; `ivo` is disabled; `eva` has no staff interface.
    struct Accounts;

    impl StaffDirectory for Accounts {
        fn by_login(&self, login: &str) -> Result<Option<StaffAccount>, StaffDirectoryError> {
            if login == "down" {
                return Err(StaffDirectoryError("closed".to_owned()));
            }
            Ok(["ana", "ivo", "eva"]
                .contains(&login)
                .then(|| StaffAccount {
                    id: StaffId(7),
                    login: login.to_owned(),
                    password_hash: hash_password("estante-azul").unwrap(),
                    permissions: (login != "eva")
                        .then_some(Permission::StaffInterface)
                        .into_iter()
                        .collect(),
                    active: login != "ivo",
                }))
        }
    }

    fn staff(name: &str, password: &str) -> Result<StaffId, LoginRefused> {
        LocalIdentities::new(Arc::new(Accounts), None)
            .staff(Proof::Password { name, password })
            .map(|identity| identity.id)
    }

    #[test]
    fn the_local_provider_proves_first_and_admits_after() {
        assert_eq!(staff("ana", "estante-azul"), Ok(StaffId(7)));
        assert_eq!(staff("ivo", "estante-azul"), Err(LoginRefused::Disabled));
        assert_eq!(staff("eva", "estante-azul"), Err(LoginRefused::NotStaff));
        // A closed door is not told to who did not prove who they are.
        for name in ["ana", "ivo", "eva", "nobody"] {
            assert_eq!(staff(name, "errada"), Err(LoginRefused::InvalidCredentials));
        }
        assert!(matches!(
            staff("down", "estante-azul"),
            Err(LoginRefused::Unavailable(_))
        ));
    }

    #[test]
    fn without_patron_accounts_no_patron_proof_is_accepted() {
        let local = LocalIdentities::new(Arc::new(Accounts), None);
        let proof = Proof::Password {
            name: "0042",
            password: "estante-azul",
        };
        assert_eq!(
            local.patron(proof),
            Err(PatronLoginRefused::InvalidCredentials)
        );
    }

    #[test]
    fn a_proof_never_shows_what_was_typed() {
        let shown = format!(
            "{:?}",
            Proof::Password {
                name: "ana",
                password: "estante-azul",
            }
        );
        assert!(
            !shown.contains("ana") && !shown.contains("estante"),
            "{shown}"
        );
    }
}
