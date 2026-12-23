// SPDX-License-Identifier: GPL-3.0-or-later
//! A signed-in patron changing their own OPAC password
//! (docs/specs/opac/patron-account.md, items 59 to 63 and 87).
//!
//! Koha: `opac/opac-passwd.pl`.

use elzevir_domain::patron::{Cpf, PatronId};

use crate::patron_account::{PatronAccountError, password_matches};
use crate::patrons::{PasswordRefusal, check_password_of};
use crate::staff::{DECOY_HASH, hash_password, verify_password};

/// What a change compares: the patron's card number and CPF for the rule of item 3, and
/// the stored hash for the current password.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnPassword {
    /// Library card number; the attempt limit of item 7 counts by it.
    pub cardnumber: String,
    /// The patron's CPF.
    pub cpf: Option<Cpf>,
    /// The Argon2id hash, or Koha's bcrypt hash; `None` when the staff removed it.
    pub password_hash: Option<String>,
    /// Whether the staff set the password and the library asks for another one before the
    /// account opens (item 84).
    pub must_change: bool,
}

/// The passwords as the OPAC reads and writes them for a signed-in patron.
pub trait OwnPasswords: Send + Sync {
    /// The patron's password data; `None` when the patron is gone or anonymized.
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails.
    fn own_password(&self, id: PatronId) -> Result<Option<OwnPassword>, PatronAccountError>;

    /// Stores the new hash through `patrons.change_own_password` while the stored hash is
    /// still `replaces`; no staff member acts. `false` when the password changed meanwhile
    /// or the patron is gone.
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails.
    fn change_own_password(
        &self,
        id: PatronId,
        password_hash: String,
        replaces: String,
    ) -> Result<bool, PatronAccountError>;
}

/// The three fields of the form.
#[derive(Debug, Clone, Copy)]
pub struct PasswordChange<'a> {
    /// The password the patron signs in with now.
    pub current: &'a str,
    /// The new password.
    pub new: &'a str,
    /// The new password typed again.
    pub repeated: &'a str,
}

/// Why a change was refused, in the order the checks run (item 61).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ChangeRefused {
    /// The current password does not match, or the patron has none.
    #[error("the current password is not right")]
    WrongCurrent,
    /// The two new passwords differ.
    #[error("the two passwords are not the same")]
    Mismatch,
    /// The password the staff set, typed again as the new one (item 87).
    #[error("the new password is the current one")]
    Unchanged,
    /// The new password breaks the rule of item 3.
    #[error(transparent)]
    Rule(#[from] PasswordRefusal),
    /// Storage failed.
    #[error(transparent)]
    Unavailable(#[from] PatronAccountError),
}

/// Whether `current` is the patron's password. A patron without one costs one hash check
/// all the same, as at sign-in (item 6).
fn current_matches(current: &str, hash: Option<&str>) -> bool {
    if let Some(hash) = hash {
        return password_matches(current, hash);
    }
    if let Some(decoy) = DECOY_HASH.as_deref() {
        // Spend the same effort as a real check; the result is irrelevant.
        let _same_cost = verify_password(current, decoy);
    }
    false
}

/// Whether `typed` is the password of the patron read as `own`, as the Privacy page asks
/// before the download (docs/specs/opac/patron-account.md, item 68); a patron without one
/// costs one hash check all the same.
#[must_use]
pub fn confirms(own: &OwnPassword, typed: &str) -> bool {
    current_matches(typed, own.password_hash.as_deref())
}

/// Checks the form against `own` and returns the Argon2id hash to store (item 61).
///
/// Koha: `opac-passwd.pl`, which checks the current password, then the two new ones, then
/// `Koha::Patron::set_password`'s rule.
///
/// # Errors
/// The first [`ChangeRefused`] the form meets.
pub fn new_hash(own: &OwnPassword, form: PasswordChange<'_>) -> Result<String, ChangeRefused> {
    if !current_matches(form.current, own.password_hash.as_deref()) {
        return Err(ChangeRefused::WrongCurrent);
    }
    if form.new != form.repeated {
        return Err(ChangeRefused::Mismatch);
    }
    // Koha: `opac-reset-password.pl`, `no_change`.
    if own.must_change && form.new == form.current {
        return Err(ChangeRefused::Unchanged);
    }
    check_password_of(form.new, &own.cardnumber, own.cpf.as_ref())?;
    hash_password(form.new).map_err(|error| PatronAccountError(error.to_string()).into())
}

/// Changes the password of the signed-in patron `id`, read as `own` (items 61 and 62).
/// The write replaces only the hash the current password matched.
///
/// # Errors
/// The first [`ChangeRefused`] the form meets; [`ChangeRefused::WrongCurrent`] too when
/// the password changed between the read and the write.
pub fn change(
    passwords: &dyn OwnPasswords,
    id: PatronId,
    own: &OwnPassword,
    form: PasswordChange<'_>,
) -> Result<(), ChangeRefused> {
    let hash = new_hash(own, form)?;
    let replaces = own.password_hash.clone().unwrap_or_default();
    if passwords.change_own_password(id, hash, replaces)? {
        Ok(())
    } else {
        // The password the patron typed is no longer the current one.
        Err(ChangeRefused::WrongCurrent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn own(password: Option<&str>) -> OwnPassword {
        OwnPassword {
            cardnumber: "Z0001234".to_owned(),
            cpf: Cpf::parse("529.982.247-25").ok(),
            password_hash: password.map(|p| hash_password(p).unwrap()),
            must_change: false,
        }
    }

    fn form<'a>(current: &'a str, new: &'a str, repeated: &'a str) -> PasswordChange<'a> {
        PasswordChange {
            current,
            new,
            repeated,
        }
    }

    #[test]
    fn the_checks_run_in_koha_order() {
        let own = own(Some("old secret"));
        assert_eq!(
            new_hash(&own, form("wrong", "x", "y")),
            Err(ChangeRefused::WrongCurrent)
        );
        assert_eq!(
            new_hash(&own, form("old secret", "new secret", "new secreT")),
            Err(ChangeRefused::Mismatch)
        );
        assert_eq!(
            new_hash(&own, form("old secret", "short", "short")),
            Err(ChangeRefused::Rule(PasswordRefusal::TooShort))
        );
        assert_eq!(
            new_hash(&own, form("old secret", "Z0001234", "Z0001234")),
            Err(ChangeRefused::Rule(PasswordRefusal::Guessable))
        );
        assert_eq!(
            new_hash(&own, form("old secret", "52998224725", "52998224725")),
            Err(ChangeRefused::Rule(PasswordRefusal::Guessable))
        );
        let hash = new_hash(&own, form("old secret", "new secret", "new secret")).unwrap();
        assert!(verify_password("new secret", &hash));
    }

    /// Item 87: the password the staff set does not count as the patron's new one; who
    /// changes a password of their own may keep it, as in Koha.
    #[test]
    fn the_password_the_staff_set_is_not_the_new_one() {
        let mut own = own(Some("old secret"));
        let same = form("old secret", "old secret", "old secret");
        assert!(new_hash(&own, same).is_ok());
        own.must_change = true;
        assert_eq!(new_hash(&own, same), Err(ChangeRefused::Unchanged));
        assert_eq!(
            new_hash(&own, form("old secret", "old secret", "new secret")),
            Err(ChangeRefused::Mismatch)
        );
        assert!(new_hash(&own, form("old secret", "new secret", "new secret")).is_ok());
    }

    #[test]
    fn a_patron_without_a_password_cannot_change_it() {
        assert_eq!(
            new_hash(&own(None), form("", "new secret", "new secret")),
            Err(ChangeRefused::WrongCurrent)
        );
    }
}
