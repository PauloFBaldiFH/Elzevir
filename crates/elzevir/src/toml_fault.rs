// SPDX-License-Identifier: GPL-3.0-or-later
//! What is wrong with a TOML file, for whoever wrote it: where, which key, and what the key
//! takes. Never the line or the value, because a key may hold a secret by mistake
//! (docs/specs/operations/configuration.md, item 3).

/// A fault of a file.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Fault {
    /// Its line, from 1.
    pub(crate) line: usize,
    /// Its column, from 1.
    pub(crate) column: usize,
    /// The section and the key of the line, such as `[opac] self_registration`.
    key: Option<String>,
    /// What is wrong, in words of the reader's own or of the format's.
    what: String,
    /// The field the file does not take, by its name.
    unknown: Option<String>,
}

impl std::fmt::Display for Fault {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.key {
            Some(key) if self.unknown.is_none() => write!(formatter, "{key}: {}", self.what),
            _ => formatter.write_str(&self.what),
        }
    }
}

/// How people write yes and no, which the format takes for a text without quotes.
const YES_AND_NO: [&str; 8] = ["sim", "não", "nao", "yes", "no", "on", "off", "s"];

/// A name a message may repeat: a key of the file, never a value.
fn is_name(text: &str) -> bool {
    (1..=64).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// The section the last header before `line` opens, when it is made of names.
fn section(before: &str) -> Option<&str> {
    let header = before
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| line.starts_with('['))?;
    let inside = header.trim_start_matches('[').split(']').next()?.trim();
    inside.split('.').all(is_name).then_some(inside)
}

impl Fault {
    /// The fault `error` found in `text`; `elsewhere` says of a field this file does not take
    /// where it goes, when it is of another file.
    pub(crate) fn of(
        text: &str,
        error: &toml::de::Error,
        elsewhere: impl Fn(&str) -> Option<&'static str>,
    ) -> Self {
        let offset = error.span().map_or(0, |span| span.start);
        let before = text.get(..offset).unwrap_or_default();
        let start = before.rfind('\n').map_or(0, |end| end + 1);
        let whole = text.get(start..).unwrap_or_default();
        let whole = whole.lines().next().unwrap_or_default();
        let written = whole
            .split_once('=')
            .map(|(key, value)| (key.trim(), value.trim()))
            .filter(|(key, _)| is_name(key));
        let message = error.message();
        let named = |kind: &str| {
            let name = message.strip_prefix(kind)?.split('`').next()?;
            is_name(name).then(|| name.to_owned())
        };
        let unknown = named("unknown field `");
        let what = if let Some(name) = &unknown {
            elsewhere(name).map_or_else(
                || format!("unknown field {name}"),
                |place| format!("unknown field {name}: it goes in {place}"),
            )
        } else if let Some(name) = named("missing field `") {
            format!("missing field {name}")
        } else if written.is_some_and(|(_, value)| {
            let word = value.split('#').next().unwrap_or_default();
            YES_AND_NO.contains(&word.trim().to_lowercase().as_str())
        }) {
            "write true for yes or false for no, without quotes".to_owned()
        } else {
            // What the key takes comes from the program, not from the file.
            match message.rsplit_once(", expected ") {
                Some((_, "a boolean")) => "expected true or false, without quotes".to_owned(),
                Some((_, expected)) => {
                    let expected = expected.lines().next().unwrap_or_default();
                    format!("expected {expected}")
                }
                None => "invalid configuration".to_owned(),
            }
        };
        let key = written.map(|(key, _)| {
            section(before).map_or_else(|| key.to_owned(), |section| format!("[{section}] {key}"))
        });
        Self {
            line: 1 + before.bytes().filter(|byte| *byte == b'\n').count(),
            column: 1 + before.get(start..).unwrap_or_default().chars().count(),
            key,
            what,
            unknown,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;

    #[derive(Deserialize)]
    #[serde(rename_all = "lowercase")]
    enum Base {
        Now,
        Expiry,
    }

    #[derive(Deserialize)]
    #[serde(default, deny_unknown_fields)]
    #[derive(Default)]
    struct Opac {
        #[serde(rename = "self_registration")]
        _on: bool,
        #[serde(rename = "days")]
        _days: u32,
        #[serde(rename = "base")]
        _base: Option<Base>,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct File {
        #[serde(default, rename = "opac")]
        _opac: Opac,
    }

    fn told(text: &str) -> String {
        let error = toml::from_str::<File>(text).err().unwrap();
        let elsewhere = |name: &str| (name == "server").then_some("the other file");
        let fault = Fault::of(text, &error, elsewhere);
        format!("{}:{}: {fault}", fault.line, fault.column)
    }

    #[test]
    fn a_fault_names_the_key_and_what_it_takes_and_never_the_value() {
        for (text, said) in [
            (
                "[opac]\nself_registration = \"segredo\"\n",
                "2:21: [opac] self_registration: expected true or false, without quotes",
            ),
            (
                "[opac]\nself_registration = sim\n",
                "2:21: [opac] self_registration: write true for yes or false for no, without quotes",
            ),
            (
                "[opac]\ndays = \"segredo, expected nothing\"\n",
                "2:8: [opac] days: expected u32",
            ),
            (
                "[opac]\nbase = \"segredo\"\n",
                "2:8: [opac] base: expected `now` or `expiry`",
            ),
            ("[opac]\ndaysx = 1\n", "2:1: unknown field daysx"),
            (
                "\n[server]\nlisten = 1\n",
                "2:2: unknown field server: it goes in the other file",
            ),
        ] {
            let read = told(text);
            assert_eq!(read, said);
            assert!(!read.contains("segredo"));
        }
    }
}
