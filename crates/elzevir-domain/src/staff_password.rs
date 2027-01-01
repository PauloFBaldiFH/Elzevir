// SPDX-License-Identifier: GPL-3.0-or-later
//! What a new staff password may be (docs/specs/operations/staff-profiles.md, item 26b).
//!
//! The rule refuses what anybody tries first and asks for no symbol or capital letter, which
//! makes people write passwords down. A password that already exists keeps working.

/// Fewest characters of a staff password.
pub const MIN_CHARS: usize = 8;
/// Most bytes of a staff password.
pub const MAX_BYTES: usize = 1024;

/// Words that are the whole of a password, alone or with digits after them, in the languages
/// of the interface. All in lower case and without accents.
const COMMON: &[&str] = &[
    "abc",
    "abcd",
    "acesso",
    "adm",
    "admin",
    "administrador",
    "administrator",
    "amor",
    "biblio",
    "biblioteca",
    "bibliotecaria",
    "bibliotecario",
    "brasil",
    "changeme",
    "elzevir",
    "escola",
    "iloveyou",
    "jesus",
    "koha",
    "letmein",
    "librarian",
    "library",
    "livro",
    "livros",
    "login",
    "mudar",
    "mudarsenha",
    "novasenha",
    "pass",
    "password",
    "senha",
    "senhanova",
    "teste",
    "trocar",
    "trocarsenha",
    "usuario",
    "user",
    "welcome",
];

/// Rows a hand runs over: a password that is a piece of one, in either direction.
const RUNS: &[&str] = &[
    "01234567890123456789",
    "abcdefghijklmnopqrstuvwxyz",
    "qwertyuiopasdfghjklzxcvbnm",
    "asdfghjkl",
    "zxcvbnm",
    "1q2w3e4r5t6y7u8i9o0p",
];

/// Why a new staff password was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum StaffPasswordRefusal {
    /// Shorter than [`MIN_CHARS`] or longer than [`MAX_BYTES`].
    #[error("the password must have at least 8 characters and at most 1024 bytes")]
    Length,
    /// The login, alone or with digits after it.
    #[error("the password is the login itself; choose one that nobody would guess")]
    Login,
    /// The name of the library, alone or with digits after it.
    #[error("the password is the name of the library; choose one that nobody would guess")]
    Library,
    /// A common word, one repeated character or a run of the keyboard.
    #[error("the password is one of the first that anybody tries; put a few words together")]
    Common,
}

/// `text` in lower case, with only its letters and digits, and Portuguese accents left out.
fn plain(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .filter(|c| c.is_alphanumeric())
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            other => other,
        })
        .collect()
}

fn is_run(password: &str) -> bool {
    let backwards: String = password.chars().rev().collect();
    let mut characters = password.chars();
    let first = characters.next();
    characters.all(|c| Some(c) == first)
        || RUNS
            .iter()
            .any(|run| run.contains(password) || run.contains(&backwards))
}

/// Checks a new password of the account `login`, in the library called `library`.
///
/// # Errors
///
/// The first rule that the password breaks.
pub fn check(password: &str, login: &str, library: &str) -> Result<(), StaffPasswordRefusal> {
    if password.chars().count() < MIN_CHARS || password.len() > MAX_BYTES {
        return Err(StaffPasswordRefusal::Length);
    }
    let whole = plain(password);
    let word = whole.trim_end_matches(|c: char| c.is_ascii_digit());
    // A name that is all digits, or that ends in them, is compared whole too.
    let is = |name: &str| {
        let name = plain(name);
        !name.is_empty() && (whole == name || word == name)
    };
    if is(login) {
        return Err(StaffPasswordRefusal::Login);
    }
    if is(library) {
        return Err(StaffPasswordRefusal::Library);
    }
    if COMMON.contains(&word) || is_run(&whole) {
        return Err(StaffPasswordRefusal::Common);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(password: &str) -> Option<StaffPasswordRefusal> {
        check(password, "ana.souza", "Biblioteca São João").err()
    }

    #[test]
    fn what_anybody_tries_first_is_refused_with_its_reason() {
        use StaffPasswordRefusal::{Common, Length, Library, Login};
        for (password, reason) in [
            ("curta", Length),
            ("áéíóúçã", Length),
            ("ana.souza", Login),
            ("Ana Souza", Login),
            ("anasouza2026", Login),
            ("Biblioteca São João", Library),
            ("bibliotecasaojoao1", Library),
            ("12345678", Common),
            ("1234567890", Common),
            ("87654321", Common),
            ("00000000", Common),
            ("aaaaaaaaaa", Common),
            ("senha123", Common),
            ("Senha@2026", Common),
            ("password", Common),
            ("Biblioteca1", Common),
            ("elzevir123", Common),
            ("qwertyui", Common),
            ("1q2w3e4r", Common),
            ("--------", Common),
        ] {
            assert_eq!(refused(password), Some(reason), "{password}");
        }
        assert_eq!(refused(&"a b".repeat(400)), Some(Length));
    }

    #[test]
    fn a_password_of_ones_own_needs_no_symbol() {
        for password in [
            "girassol na janela",
            "cafe com pao",
            "senha da minha avo",
            "bibliotecadobairro",
            "31129071",
            "fictional-password-1",
        ] {
            assert_eq!(refused(password), None, "{password}");
        }
        // Nothing to compare with yet.
        assert_eq!(check("girassol amarelo", "", ""), Ok(()));
    }
}
