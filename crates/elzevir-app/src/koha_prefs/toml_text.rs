// SPDX-License-Identifier: GPL-3.0-or-later
//! The text of the sections and of what is left for review, as TOML
//! (docs/specs/migration/koha-preferences.md).

use std::fmt::Write as _;

use elzevir_data::KohaSyspref;

use super::{Off, Section, Setting};

// Writing to a `String` cannot fail, hence the ignored `fmt::Result`s below.
pub(super) fn legacy_entry(out: &mut String, syspref: &KohaSyspref, value: &str) {
    let field = syspref.field.map_or(String::new(), |field| {
        format!("; its field, {field}, does not take this value")
    });
    let _written = writeln!(
        out,
        "# Koha default: {}{field}\n{} = {}",
        string(syspref.default),
        key(syspref.name),
        string(value)
    );
}

pub(super) fn legacy_secret(out: &mut String, name: &str) {
    let _written = writeln!(out, "# {}: a password or a key, not copied", key(name));
}

pub(super) fn legacy_unknown(out: &mut String, name: &str, value: &str) {
    let _written = writeln!(
        out,
        "# Not a Koha 26.05 preference\n{} = {}",
        key(name),
        string(value)
    );
}

/// The text of one setting's value.
fn setting(value: &Setting) -> String {
    match value {
        Setting::Integer(number) => number.to_string(),
        Setting::Boolean(on) => on.to_string(),
        Setting::Text(text) => string(text),
        Setting::Integers(numbers) => {
            let numbers: Vec<String> = numbers.iter().map(i64::to_string).collect();
            format!("[{}]", numbers.join(", "))
        }
        Setting::Texts(texts) => {
            let texts: Vec<String> = texts.iter().map(|text| string(text)).collect();
            format!("[{}]", texts.join(", "))
        }
    }
}

pub(super) fn toml_text(sections: &[Section], legacy: &str) -> String {
    let mut out = String::from(
        "# Written by `elzevir import-koha-prefs` from Koha's system preferences\n\
         # (docs/specs/migration/koha-preferences.md).\n",
    );
    for section in sections {
        out.push('\n');
        if let Some(note) = section.note {
            let _written = writeln!(out, "# {note}");
        }
        // With nothing on, the table itself is a comment: some are on for being there.
        let mark = if section.settings.is_empty() && section.off.is_some() {
            "# "
        } else {
            ""
        };
        if let (false, Some(off)) = (mark.is_empty(), &section.off) {
            let _written = writeln!(out, "# {}", off.why);
        }
        let _written = writeln!(out, "{mark}[{}]", section.name);
        for (name, value) in &section.settings {
            let _written = writeln!(out, "{name} = {}", setting(value));
        }
        if let Some(Off { why, settings }) = &section.off {
            if mark.is_empty() {
                let _written = writeln!(out, "# {why}");
            }
            for (name, value) in settings {
                let _written = writeln!(out, "# {name} = {}", setting(value));
            }
        }
    }
    if !legacy.is_empty() {
        out.push_str(
            "\n# Koha preferences that differ from Koha's default and have no field here, for\n\
             # review; docs/specs/migration/koha-sysprefs.md says where each one goes. The\n\
             # server does not read this section.\n[koha_legacy]\n",
        );
        out.push_str(legacy);
    }
    out
}

/// A TOML key: bare when it can be, quoted otherwise.
pub(super) fn key(name: &str) -> String {
    let bare = !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'));
    if bare { name.to_owned() } else { string(name) }
}

/// A TOML basic string, on one line.
pub(super) fn string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {
                let _written = write!(out, "\\u{:04X}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
