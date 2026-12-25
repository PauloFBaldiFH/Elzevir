// SPDX-License-Identifier: GPL-3.0-or-later
//! The primary and foreign keys that a dump declares (ADR 0047, decision 6;
//! spec `universal-import-v4.md`, "Declared keys").
//!
//! Only these two are read, and only in the forms `pg_dump` and `mysqldump`
//! write. Anything else about a constraint says nothing here: a key that
//! cannot be read is not declared, and never refuses a dump.
use serde::{Deserialize, Serialize};

/// The keys one table declares, by name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct DeclaredKeys {
    /// Columns of the primary key.
    #[serde(rename = "primary_key", skip_serializing_if = "Option::is_none")]
    pub primary: Option<Vec<String>>,
    /// References to a key of another table, or of this one.
    #[serde(rename = "foreign_keys", skip_serializing_if = "Vec::is_empty")]
    pub foreign: Vec<DeclaredReference>,
}

/// One foreign key, by name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DeclaredReference {
    /// Referring columns.
    pub columns: Vec<String>,
    /// Referenced table, as the dump's listing names it.
    pub table: String,
    /// Referenced columns, aligned with `columns`.
    pub key: Vec<String>,
}

/// One foreign key between the members of a set, by position.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberReference {
    /// One-based referring columns.
    pub columns: Vec<usize>,
    /// One-based referenced member.
    pub member: usize,
    /// One-based referenced columns, aligned with `columns`.
    pub key: Vec<usize>,
}

/// A key read from one constraint.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Key {
    Primary(Vec<String>),
    Foreign(DeclaredReference),
}

impl DeclaredKeys {
    pub(super) fn add(&mut self, key: Key) {
        match key {
            Key::Primary(columns) => self.primary = Some(columns),
            Key::Foreign(reference) if !self.foreign.contains(&reference) => {
                self.foreign.push(reference);
            }
            Key::Foreign(_) => {}
        }
    }
}

/// How a system of databases reads names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Names {
    /// Unquoted names are lower case, quoted ones exact.
    Postgres,
    /// Columns have no case and are listed in lower case; tables are exact.
    MySql,
}

impl Names {
    fn table(self, (name, quoted): (&str, bool)) -> String {
        match self {
            Self::Postgres if !quoted => name.to_ascii_lowercase(),
            _ => name.to_owned(),
        }
    }

    fn column(self, (name, quoted): (&str, bool)) -> String {
        match self {
            Self::Postgres if quoted => name.to_owned(),
            _ => name.to_ascii_lowercase(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Token<'t> {
    /// A word or a quoted name, and whether it was quoted.
    Name(&'t str, bool),
    Mark(u8),
}

/// Splits a definition into names and marks. A literal is a mark, its quote.
fn tokens(text: &str) -> Vec<Token<'_>> {
    let mut tokens = Vec::new();
    let mut rest = text;
    while let Some(first) = rest.bytes().next() {
        let word = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$');
        let (token, length) = if word(first) {
            let end = rest.bytes().position(|b| !word(b)).unwrap_or(rest.len());
            (rest.get(..end).map(|name| Token::Name(name, false)), end)
        } else if matches!(first, b'"' | b'`' | b'\'') {
            let quote = char::from(first);
            let inside = rest.get(1..).unwrap_or_default();
            let end = inside.find(quote).unwrap_or(inside.len());
            let token = match (first, inside.get(..end)) {
                (b'\'', _) | (_, None) => Token::Mark(first),
                (_, Some(name)) => Token::Name(name, true),
            };
            (Some(token), end + 2)
        } else {
            let token = (!first.is_ascii_whitespace()).then_some(Token::Mark(first));
            (token, rest.chars().next().map_or(1, char::len_utf8))
        };
        tokens.extend(token);
        rest = rest.get(length..).unwrap_or_default();
    }
    tokens
}

/// What is left of a definition while it is read.
struct Reader<'t> {
    tokens: std::iter::Peekable<std::vec::IntoIter<Token<'t>>>,
    names: Names,
}

impl<'t> Reader<'t> {
    fn new(text: &'t str, names: Names) -> Self {
        Self {
            tokens: tokens(text).into_iter().peekable(),
            names,
        }
    }

    fn word(&mut self, word: &str) -> bool {
        self.tokens
            .next_if(|token| matches!(token, Token::Name(name, false) if name.eq_ignore_ascii_case(word)))
            .is_some()
    }

    fn mark(&mut self, mark: u8) -> bool {
        self.tokens.next_if_eq(&Token::Mark(mark)).is_some()
    }

    fn name(&mut self) -> Option<(&'t str, bool)> {
        match self.tokens.next()? {
            Token::Name(name, quoted) => Some((name, quoted)),
            Token::Mark(_) => None,
        }
    }

    fn table(&mut self) -> Option<String> {
        let first = self.name()?;
        let first = self.names.table(first);
        if !self.mark(b'.') {
            return Some(first);
        }
        let second = self.name()?;
        Some(format!("{first}.{}", self.names.table(second)))
    }

    /// `(a, b(10), c ASC)`
    fn columns(&mut self) -> Option<Vec<String>> {
        if !self.mark(b'(') {
            return None;
        }
        let mut columns = Vec::new();
        loop {
            let column = self.name()?;
            columns.push(self.names.column(column));
            if self.mark(b'(') {
                self.name()?;
                if !self.mark(b')') {
                    return None;
                }
            }
            let _direction = self.word("asc") || self.word("desc");
            if self.mark(b')') {
                return Some(columns);
            }
            if !self.mark(b',') {
                return None;
            }
        }
    }

    /// Goes to the word `KEY` of a primary or foreign key outside
    /// parentheses, and says whether it is the primary one.
    fn key(&mut self) -> Option<bool> {
        let mut depth = 0_usize;
        loop {
            if depth == 0 {
                let primary = self.word("primary");
                if primary || self.word("foreign") {
                    if self.word("key") {
                        return Some(primary);
                    }
                    continue;
                }
            }
            match self.tokens.next()? {
                Token::Mark(b'(') => depth += 1,
                Token::Mark(b')') => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
    }

    /// The key of a constraint.
    fn constraint(&mut self) -> Option<Key> {
        let primary = self.key()?;
        // A name for its index, and how the index is kept.
        while self
            .tokens
            .next_if(|token| matches!(token, Token::Name(..)))
            .is_some()
        {}
        let columns = self.columns()?;
        if primary {
            return Some(Key::Primary(columns));
        }
        if !self.word("references") {
            return None;
        }
        let table = self.table()?;
        let key = self.columns()?;
        (key.len() == columns.len()).then_some(Key::Foreign(DeclaredReference {
            columns,
            table,
            key,
        }))
    }
}

/// The key of a table constraint, such as `PRIMARY KEY (id)`.
pub(super) fn constraint(definition: &str, names: Names) -> Option<Key> {
    Reader::new(definition, names).constraint()
}

/// Whether a column's own definition makes it the primary key.
pub(super) fn is_primary(definition: &str) -> bool {
    Reader::new(definition, Names::MySql).key() == Some(true)
}

/// The table and the key of `ALTER TABLE ... ADD CONSTRAINT ...`.
pub(super) fn altered(sql: &str) -> Option<(String, Key)> {
    let mut reader = Reader::new(sql, Names::Postgres);
    if !(reader.word("alter") && reader.word("table")) {
        return None;
    }
    if reader.word("if") && !reader.word("exists") {
        return None;
    }
    reader.word("only");
    let table = reader.table()?;
    if !reader.word("add") {
        return None;
    }
    Some((table, reader.constraint()?))
}

#[cfg(test)]
mod tests {
    use super::{DeclaredReference, Key, Names, altered, constraint, is_primary};

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|&name| name.to_owned()).collect()
    }

    fn reference(columns: &[&str], table: &str, key: &[&str]) -> Key {
        Key::Foreign(DeclaredReference {
            columns: names(columns),
            table: table.to_owned(),
            key: names(key),
        })
    }

    #[test]
    fn keys_are_read_as_pg_dump_writes_them() {
        let read =
            |action: &str| altered(&format!("ALTER TABLE ONLY lab.\"Copies\"\n    {action}"));
        let table = || "lab.Copies".to_owned();
        assert_eq!(
            read("ADD CONSTRAINT \"PRIMARY KEY (x)\" PRIMARY KEY (Lang, \"Key\") INCLUDE (z);"),
            Some((table(), Key::Primary(names(&["lang", "Key"]))))
        );
        assert_eq!(
            read(
                "ADD CONSTRAINT c FOREIGN KEY (a, b) REFERENCES other(x, \"Y\") ON DELETE CASCADE NOT VALID;"
            ),
            Some((table(), reference(&["a", "b"], "other", &["x", "Y"])))
        );
        for other in [
            "ADD CONSTRAINT u UNIQUE (a);",
            "ADD CONSTRAINT c CHECK ((primary_key > 0));",
            "ADD CONSTRAINT c FOREIGN KEY (a, b) REFERENCES other(x);",
            "ADD CONSTRAINT c FOREIGN KEY (a) REFERENCES other;",
            "ALTER COLUMN a SET DEFAULT 'PRIMARY KEY (a)'::text;",
            "OWNER TO postgres;",
        ] {
            assert_eq!(read(other), None, "{other}");
        }
    }

    #[test]
    fn keys_are_read_as_mysqldump_writes_them() {
        let read = |text: &str| constraint(text, Names::MySql);
        assert_eq!(
            read("PRIMARY KEY  (`Id`,`nome`(20) DESC) USING BTREE"),
            Some(Key::Primary(names(&["id", "nome"])))
        );
        assert_eq!(
            read(
                "CONSTRAINT `f` FOREIGN KEY `i` (`Obra`) REFERENCES `Obras` (`Id`) ON DELETE SET NULL"
            ),
            Some(reference(&["obra"], "Obras", &["id"]))
        );
        assert_eq!(
            read("PRIMARY KEY USING BTREE (id)"),
            Some(Key::Primary(names(&["id"])))
        );
        assert!(read("CONSTRAINT `c` CHECK (`a` > 0)").is_none());
        assert!(is_primary(
            "(11) NOT NULL AUTO_INCREMENT PRIMARY KEY COMMENT ''"
        ));
        assert!(!is_primary(
            "(11) COMMENT 'PRIMARY KEY' CHECK (primary key)"
        ));
    }
}
