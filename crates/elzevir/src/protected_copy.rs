// SPDX-License-Identifier: GPL-3.0-or-later
//! The password of a copy of a backup that leaves the computer. The backups the library keeps
//! have none, so that nobody loses them with it.

use age::secrecy::SecretString;
use serde::{Deserialize, Serialize};
use std::{
    io::{IsTerminal as _, Read, Write},
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;

/// How an age file that a password opens begins.
pub(crate) const HEADER: &[u8] = b"age-encryption.org/v1\n-> scrypt ";
/// What the name of a protected copy adds to the name of the backup.
pub(crate) const SUFFIX: &str = ".age";
/// Work to try one password: 2^17 rounds, 128 MiB of memory, under a second on an old computer.
/// It is fixed, so a copy made on a fast computer opens on a slow one.
const WORK: u8 = 17;
/// The most work a copy may ask of this computer, so that a forged file does not exhaust it.
const MOST_WORK: u8 = 20;

/// What opens a backup that is not plain.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Unlock {
    /// The file with the key of the older encrypted format. Empty when there is none.
    Key(PathBuf),
    /// The password chosen when the copy was exported.
    Password(Zeroizing<String>),
}

impl std::fmt::Debug for Unlock {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Key(_) => "Key",
            Self::Password(_) => "Password",
        })
    }
}

impl Unlock {
    /// What the person typed beside `input` in the panel: its password when the file has one,
    /// or else the path of the older key.
    pub(crate) fn typed(input: &Path, typed: &str) -> Result<Self, String> {
        Ok(if is_protected(input) {
            Self::Password(Zeroizing::new(typed.to_owned()))
        } else if typed.is_empty() {
            Self::Key(PathBuf::new())
        } else {
            Self::Key(crate::installation::absolute(Path::new(typed))?)
        })
    }
}

impl From<&Path> for Unlock {
    fn from(path: &Path) -> Self {
        Self::Key(path.to_owned())
    }
}

impl From<&PathBuf> for Unlock {
    fn from(path: &PathBuf) -> Self {
        Self::Key(path.clone())
    }
}

impl From<&Self> for Unlock {
    fn from(unlock: &Self) -> Self {
        unlock.clone()
    }
}

/// Whether the file at `path` is a copy that a password opens.
pub(crate) fn is_protected(path: &Path) -> bool {
    let mut start = Vec::with_capacity(HEADER.len());
    let limit = u64::try_from(HEADER.len()).unwrap_or(u64::MAX);
    std::fs::File::open(path)
        .and_then(|file| file.take(limit).read_to_end(&mut start))
        .is_ok_and(|_| start == HEADER)
}

fn secret(password: &Zeroizing<String>) -> SecretString {
    SecretString::from(password.as_str().to_owned())
}

/// What tries `password` on a copy.
pub(crate) fn identity(password: &Zeroizing<String>) -> age::scrypt::Identity {
    let mut identity = age::scrypt::Identity::new(secret(password));
    identity.set_max_work_factor(MOST_WORK);
    identity
}

/// Copies `input` to `output`, which only `password` opens.
pub(crate) fn write(
    input: &mut impl Read,
    output: impl Write,
    password: &Zeroizing<String>,
) -> Result<(), String> {
    if password.chars().count() < elzevir_panel::COPY_PASSWORD_LENGTH {
        return Err(format!(
            "the password needs at least {} characters",
            elzevir_panel::COPY_PASSWORD_LENGTH
        ));
    }
    let mut recipient = age::scrypt::Recipient::new(secret(password));
    recipient.set_work_factor(WORK);
    let encryptor =
        age::Encryptor::with_recipients(std::iter::once(&recipient as &dyn age::Recipient))
            .map_err(|_| "cannot protect the copy")?;
    let mut writer = encryptor
        .wrap_output(output)
        .map_err(|_| "cannot protect the copy")?;
    std::io::copy(input, &mut writer).map_err(|_| "cannot copy artifact")?;
    writer
        .finish()
        .and_then(|mut file| file.flush())
        .map_err(|_| "cannot finish the protected copy".to_owned())
}

/// Asks for a new password twice, at a terminal.
pub(crate) fn choose() -> Result<Zeroizing<String>, String> {
    let first = prompt("New password of the copy: ")?;
    if prompt("The same password again: ")? != first {
        return Err("password confirmation does not match".to_owned());
    }
    Ok(first)
}

/// Asks for the password of a copy, at a terminal.
pub(crate) fn ask() -> Result<Zeroizing<String>, String> {
    prompt("Password of the copy: ")
}

fn prompt(question: &str) -> Result<Zeroizing<String>, String> {
    if !std::io::stdin().is_terminal() {
        return Err("this copy needs a password: use --password-stdin outside a terminal".into());
    }
    rpassword::prompt_password(question)
        .map(Zeroizing::new)
        .map_err(|_| "cannot read password from terminal".to_owned())
}

/// Reads a password from the first line of the standard input.
pub(crate) fn read() -> Result<Zeroizing<String>, String> {
    crate::init::read_password_line(std::io::stdin().lock()).map(Zeroizing::new)
}

#[cfg(test)]
#[path = "protected_copy_tests.rs"]
mod tests;
