// SPDX-License-Identifier: GPL-3.0-or-later
//! What `elzevir.toml` says for each of its keys, for the page that shows how the library is
//! configured (docs/specs/operations/library-configuration.md, items 5 to 8).

use elzevir_app::file_keys::{FILE_KEYS, FileKey, FileSays, FileValue, Kept, Why, shown_text};
use toml::{Table, Value};

/// What `text`, already accepted as the configuration, says for each key it sets.
pub(super) fn said(text: &str) -> FileSays {
    let Ok(table) = text.parse::<Table>() else {
        return FileSays::default();
    };
    FileSays(
        FILE_KEYS
            .iter()
            .filter_map(|key| {
                let value = found(&table, key.path)?;
                Some((*key, shown(key, value)))
            })
            .collect(),
    )
}

/// The value at `path`, whose names are parted by dots.
fn found<'a>(table: &'a Table, path: &str) -> Option<&'a Value> {
    let mut names = path.split('.');
    let mut value = table.get(names.next()?)?;
    for name in names {
        value = value.get(name)?;
    }
    Some(value)
}

/// `value` as it may be shown: of a secret, only that it is there.
fn shown(key: &FileKey, value: &Value) -> FileValue {
    if key.kept == Kept::Server(Why::Secret) {
        return FileValue::Configured;
    }
    match value {
        Value::Boolean(on) => FileValue::On(*on),
        Value::String(text) => FileValue::Said(shown_text(text)),
        Value::Integer(_) | Value::Float(_) | Value::Datetime(_) => {
            FileValue::Said(value.to_string())
        }
        Value::Array(values) if values.iter().any(Value::is_table) => {
            FileValue::Entries(values.len())
        }
        Value::Array(values) => FileValue::Said(
            values
                .iter()
                .map(|value| value.as_str().map_or_else(|| value.to_string(), shown_text))
                .collect::<Vec<_>>()
                .join(", "),
        ),
        Value::Table(table) => FileValue::Entries(table.len()),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    /// The names a section takes, from the message that refuses one it does not know.
    fn names(section: &str) -> Vec<String> {
        let text = if section.is_empty() {
            "not_a_name = 1".to_owned()
        } else {
            format!("[{section}]\nnot_a_name = 1")
        };
        let message = toml::from_str::<super::super::Config>(&text)
            .unwrap_err()
            .message()
            .to_owned();
        let (_, expected) = message
            .split_once("expected ")
            .unwrap_or_else(|| panic!("[{section}] refused with: {message}"));
        expected
            .split('`')
            .skip(1)
            .step_by(2)
            .map(str::to_owned)
            .collect()
    }

    /// Every name the file takes is a listed key or a section whose names are, so a key added
    /// to the file and not to the page fails here.
    #[test]
    fn every_name_the_file_takes_is_on_the_page() {
        let listed: BTreeSet<&str> = FILE_KEYS.iter().map(|key| key.path).collect();
        let mut taken = BTreeSet::new();
        let mut missing = Vec::new();
        let mut sections = vec![String::new()];
        while let Some(section) = sections.pop() {
            for name in names(&section) {
                let path = if section.is_empty() {
                    name
                } else {
                    format!("{section}.{name}")
                };
                if listed.contains(path.as_str()) {
                    taken.insert(path);
                } else {
                    let inside = format!("{path}.");
                    if listed.iter().any(|key| key.starts_with(&inside)) {
                        sections.push(path);
                    } else {
                        missing.push(path);
                    }
                }
            }
        }
        assert!(missing.is_empty(), "FILE_KEYS lacks {missing:?}");
        let gone: Vec<_> = listed.iter().filter(|key| !taken.contains(**key)).collect();
        assert!(gone.is_empty(), "the file does not take {gone:?}");
    }

    #[test]
    fn a_secret_is_only_told_to_be_there() {
        let says = said(
            "[notices.sms]\nurl = \"https://me:hush@sms.example.org/send?key=hush\"\n\
             token_env = \"HUSH\"\n\
             [notices.email]\nfrom = \"a@example.org\"\nhost = \"mail.example.org\"\n\
             user = \"hush\"\npassword_env = \"HUSH\"\n\
             [covers]\nsources = [\"open_library\", \"google\"]\n\
             [search]\ncomplete_words = false\n\
             [[sip2.terminals]]\nlogin = \"hush\"\nunit = \"hush\"\n",
        );
        let of = |path: &str| {
            let key = FILE_KEYS.iter().find(|key| key.path == path).unwrap();
            says.of(key).cloned()
        };
        assert_eq!(
            of("notices.sms.url"),
            Some(FileValue::Said("https://sms.example.org/send".to_owned()))
        );
        assert_eq!(of("notices.sms.token_env"), Some(FileValue::Configured));
        assert_eq!(of("notices.email.user"), Some(FileValue::Configured));
        assert_eq!(
            of("covers.sources"),
            Some(FileValue::Said("open_library, google".to_owned()))
        );
        assert_eq!(of("search.complete_words"), Some(FileValue::On(false)));
        assert_eq!(of("sip2.terminals"), Some(FileValue::Entries(1)));
        assert_eq!(of("sip2.listen"), None);
        assert!(!format!("{says:?}").to_lowercase().contains("hush"));
    }
}
