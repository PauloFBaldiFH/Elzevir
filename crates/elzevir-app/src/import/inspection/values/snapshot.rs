// SPDX-License-Identifier: GPL-3.0-or-later
//! Inert session bookkeeping of `mysqldump` and `MariaDB` dumps, accepted only at
//! complete statement boundaries by both the inventory and the projection.
use crate::import::{
    koha_sql::{DumpError, DumpProblem},
    sql_lexer::Lexer,
};
use std::io::BufRead;

pub(super) fn directive(
    lex: &mut Lexer<impl BufRead>,
    trailer: &mut bool,
) -> Result<(), DumpError> {
    let start = lex.offset;
    // A refusal names the byte where the line starts, so the operator finds it.
    let unsupported = || DumpError {
        offset: start,
        problem: DumpProblem::Syntax("unsupported mysqldump session line"),
    };
    let raw = lex.snapshot_control(true)?;
    if raw.trim_end() == r"/*M!999999\- enable the sandbox mode" {
        return Ok(());
    }
    let body = raw
        .strip_prefix("/*!")
        .or_else(|| raw.strip_prefix("/*M!"))
        .and_then(|s| s.split_once(char::is_whitespace))
        .filter(|(version, _)| {
            (5..=6).contains(&version.len()) && version.bytes().all(|b| b.is_ascii_digit())
        })
        .map(|(_, command)| {
            command
                .split_ascii_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_ascii_uppercase()
        })
        .ok_or_else(unsupported)?;
    match body.as_str() {
        "SET SQL_MODE=@OLD_SQL_MODE"
        | "SET CHARACTER_SET_CLIENT=@OLD_CHARACTER_SET_CLIENT"
        | "SET CHARACTER_SET_RESULTS=@OLD_CHARACTER_SET_RESULTS"
        | "SET COLLATION_CONNECTION=@OLD_COLLATION_CONNECTION" => *trailer = true,
        "SET TIME_ZONE=@OLD_TIME_ZONE"
        | "SET UNIQUE_CHECKS=@OLD_UNIQUE_CHECKS"
        | "SET FOREIGN_KEY_CHECKS=@OLD_FOREIGN_KEY_CHECKS"
        | "SET NOTE_VERBOSITY=@OLD_NOTE_VERBOSITY" => {}
        "SET @OLD_CHARACTER_SET_CLIENT=@@CHARACTER_SET_CLIENT"
        | "SET @OLD_CHARACTER_SET_RESULTS=@@CHARACTER_SET_RESULTS"
        | "SET @OLD_COLLATION_CONNECTION=@@COLLATION_CONNECTION"
        | "SET NAMES UTF8MB4"
        | "SET @OLD_TIME_ZONE=@@TIME_ZONE"
        | "SET TIME_ZONE='+00:00'"
        | "SET @OLD_UNIQUE_CHECKS=@@UNIQUE_CHECKS, UNIQUE_CHECKS=0"
        | "SET @OLD_FOREIGN_KEY_CHECKS=@@FOREIGN_KEY_CHECKS, FOREIGN_KEY_CHECKS=0"
        | "SET @OLD_SQL_MODE=@@SQL_MODE, SQL_MODE='NO_AUTO_VALUE_ON_ZERO'"
        | "SET @OLD_NOTE_VERBOSITY=@@NOTE_VERBOSITY, NOTE_VERBOSITY=0"
        | "SET @SAVED_CS_CLIENT = @@CHARACTER_SET_CLIENT"
        | "SET CHARACTER_SET_CLIENT = UTF8MB4"
        | "SET CHARACTER_SET_CLIENT = @SAVED_CS_CLIENT"
            if !*trailer => {}
        other if !*trailer && index_toggle(other) => {}
        _ => return Err(unsupported()),
    }
    lex.expect(b';', "expected snapshot directive terminator")
}

fn index_toggle(command: &str) -> bool {
    let words: Vec<_> = command.split_ascii_whitespace().collect();
    let ["ALTER", "TABLE", table, "ENABLE" | "DISABLE", "KEYS"] = words.as_slice() else {
        return false;
    };
    let name = table
        .strip_prefix('`')
        .and_then(|s| s.strip_suffix('`'))
        .unwrap_or(table);
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_$".contains(&b))
}

pub(super) fn session(lex: &mut Lexer<impl BufRead>) -> Result<(), DumpError> {
    // The statement began at `SET`, which the caller has already read.
    let start = lex.statement.unwrap_or(lex.offset);
    match lex
        .snapshot_control(false)?
        .trim()
        .to_ascii_uppercase()
        .as_str()
    {
        "@OLD_AUTOCOMMIT=@@AUTOCOMMIT, @@AUTOCOMMIT=0" | "AUTOCOMMIT=@OLD_AUTOCOMMIT" => Ok(()),
        _ => Err(DumpError {
            offset: start,
            problem: DumpProblem::Syntax("unsupported mysqldump session setting"),
        }),
    }
}

pub(super) fn lock(lex: &mut Lexer<impl BufRead>) -> Result<(), DumpError> {
    lex.word("tables")?;
    loop {
        super::table_name(lex)?;
        lex.word("write")?;
        if !lex.accept(b',')? {
            return Ok(());
        }
    }
}
