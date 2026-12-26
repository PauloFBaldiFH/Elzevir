// SPDX-License-Identifier: GPL-3.0-or-later
//! The self-check terminals of Koha's `SIPconfig.xml` (docs/specs/circulation/sip2.md,
//! item 42), read from what a person pasted: the whole file, or only its `<login>` lines.
//! The password of a terminal is in the same line, and is never kept or told.
//!
//! Koha: `C4::SIP::Sip::Configuration::get_configuration`.

use std::collections::BTreeSet;

use quick_xml::events::{BytesStart, Event};

use crate::sip_terminals::{Encoding, MAX_TERMINALS, TerminalWays, Terminator, is_payment_type};

/// Most bytes read. Koha's sample file, comments included, has 9 KiB.
pub const MAX_CONFIG_BYTES: usize = 256 * 1024;
/// Most characters of a login or an institution.
const MAX_NAME: usize = 255;

/// A `<login>` of the file, without its password.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfiguredTerminal {
    /// The login of its account (`id`).
    pub login: String,
    /// The branch it names (`institution`), by Koha's code.
    pub institution: String,
    /// How it is answered.
    pub ways: TerminalWays,
    /// The names of what else it asks for and Elzevir does not have, in order.
    pub unused: BTreeSet<String>,
}

/// Why the text could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ConfigUnreadable {
    /// It is longer than [`MAX_CONFIG_BYTES`].
    #[error("the text is too long")]
    TooLong,
    /// It is not XML, or it was cut.
    #[error("the text is not a whole piece of XML")]
    Broken,
    /// It names no terminal.
    #[error("the text names no terminal")]
    NoTerminals,
    /// It names more than the library may keep.
    #[error("the text names more than {MAX_TERMINALS} terminals")]
    TooMany,
}

/// The terminals `text` names, in its order. Of two with one login the last holds, as in Koha.
///
/// # Errors
///
/// [`ConfigUnreadable`], and nothing of the text is told.
pub fn read(text: &str) -> Result<Vec<ConfiguredTerminal>, ConfigUnreadable> {
    if text.len() > MAX_CONFIG_BYTES {
        return Err(ConfigUnreadable::TooLong);
    }
    let mut reader = quick_xml::Reader::from_str(text.trim_start_matches('\u{feff}'));
    let mut found: Vec<ConfiguredTerminal> = Vec::new();
    // The open elements, and whether the last terminal is one of them.
    let (mut depth, mut inside) = (0_usize, None);
    loop {
        let event = reader.read_event().map_err(|_| ConfigUnreadable::Broken)?;
        match event {
            Event::Start(ref start) | Event::Empty(ref start) => {
                let opens = matches!(event, Event::Start(_));
                if start.name().as_ref() == b"login" {
                    let terminal = terminal(start)?;
                    found.retain(|seen| seen.login != terminal.login);
                    if found.len() == MAX_TERMINALS {
                        return Err(ConfigUnreadable::TooMany);
                    }
                    found.push(terminal);
                    inside = opens.then_some(depth);
                } else if inside.is_some_and(|at| depth == at + 1)
                    && let Some(terminal) = found.last_mut()
                {
                    let name = String::from_utf8_lossy(start.name().as_ref()).into_owned();
                    terminal.unused.insert(name);
                }
                depth += usize::from(opens);
            }
            Event::End(_) => {
                depth = depth.checked_sub(1).ok_or(ConfigUnreadable::Broken)?;
                inside = inside.filter(|at| depth > *at);
            }
            Event::DocType(_) => return Err(ConfigUnreadable::Broken),
            Event::Eof if depth > 0 => return Err(ConfigUnreadable::Broken),
            Event::Eof if found.is_empty() => return Err(ConfigUnreadable::NoTerminals),
            Event::Eof => return Ok(found),
            _ => {}
        }
    }
}

fn terminal(start: &BytesStart<'_>) -> Result<ConfiguredTerminal, ConfigUnreadable> {
    let mut terminal = ConfiguredTerminal {
        login: String::new(),
        institution: String::new(),
        ways: TerminalWays::default(),
        unused: BTreeSet::new(),
    };
    for attribute in start.attributes() {
        let attribute = attribute.map_err(|_| ConfigUnreadable::Broken)?;
        let name = attribute.key.as_ref();
        if name == b"password" {
            continue;
        }
        let value = attribute
            .normalized_value(quick_xml::XmlVersion::Explicit1_0)
            .map_err(|_| ConfigUnreadable::Broken)?;
        // Perl's idea of false: what is turned off asks for nothing.
        let on = !matches!(value.as_ref(), "" | "0");
        let understood = match name {
            b"id" => {
                value.trim().clone_into(&mut terminal.login);
                true
            }
            b"institution" => {
                value.trim().clone_into(&mut terminal.institution);
                true
            }
            b"terminator" => {
                if value.as_ref() == "CR" {
                    terminal.ways.terminator = Terminator::Cr;
                }
                true
            }
            b"encoding" => encoding(&value).is_some_and(|encoding| {
                terminal.ways.encoding = encoding;
                true
            }),
            b"disallow_overpayment" => {
                terminal.ways.keeps_excess = !on;
                true
            }
            b"payment_type_writeoff" if is_payment_type(&value) => {
                terminal.ways.writeoff_type = Some(value.into_owned());
                true
            }
            // The frame has its own check of errors, and `|` is the only delimiter.
            b"error-detect" => true,
            b"delimiter" => value.as_ref() == "|",
            _ => !on,
        };
        if !understood {
            let name = String::from_utf8_lossy(name).into_owned();
            terminal.unused.insert(name);
        }
    }
    let whole = |name: &str| {
        !name.is_empty() && name.chars().count() <= MAX_NAME && !name.chars().any(char::is_control)
    };
    if whole(&terminal.login) && (terminal.institution.is_empty() || whole(&terminal.institution)) {
        Ok(terminal)
    } else {
        Err(ConfigUnreadable::Broken)
    }
}

/// The encoding a terminal of Koha names; `None` for one Elzevir does not write.
fn encoding(name: &str) -> Option<Encoding> {
    match name.to_ascii_lowercase().as_str() {
        "utf8" | "utf-8" => Some(Encoding::Utf8),
        "" | "ascii" | "us-ascii" | "latin1" | "latin-1" | "iso-8859-1" => Some(Encoding::Latin1),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shape of Koha's sample file, with invented names.
    const SAMPLE: &str = r#"<acsconfig xmlns="http://openncip.org/acs-config/1.0/">
  <listeners><service port="127.0.0.1:6001/tcp/IPv4" transport="RAW"/></listeners>
  <!-- <login id="old" password="old-secret" institution="X"/> -->
  <accounts>
    <login id="door" password="secret&amp;1" delimiter="|" error-detect="enabled"
           institution="NORTH" encoding="utf8" checked_in_ok="1" payment_type_writeoff="06"
           disallow_overpayment="1" register_id="" holds_block_checkin="0"/>
    <login id="desk" password="secret2" institution="SOUTH" terminator="CR" encoding="cp850">
      <sort_bin_mapping mapping="NORTH:itype:eq:BK:1"/>
      <sort_bin_mapping mapping="NORTH:itype:eq:DVD:2"/>
      <syspref_overrides><AllFinesNeedOverride>0</AllFinesNeedOverride></syspref_overrides>
    </login>
  </accounts>
  <institutions><institution id="NORTH"><policy checkin="true"/></institution></institutions>
</acsconfig>"#;

    #[test]
    fn the_terminals_of_the_file_are_read_without_their_passwords() {
        let read = read(SAMPLE).unwrap();
        let [door, desk] = read.as_slice() else {
            panic!("{read:?}");
        };
        assert_eq!(
            (door.login.as_str(), door.institution.as_str()),
            ("door", "NORTH")
        );
        assert_eq!(
            door.ways,
            TerminalWays {
                terminator: Terminator::CrLf,
                encoding: Encoding::Utf8,
                keeps_excess: false,
                writeoff_type: Some("06".to_owned()),
            }
        );
        assert_eq!(door.unused, BTreeSet::from(["checked_in_ok".to_owned()]));
        assert_eq!(desk.ways.terminator, Terminator::Cr);
        assert_eq!(desk.ways.encoding, Encoding::Latin1);
        assert!(desk.ways.keeps_excess);
        assert_eq!(
            desk.unused.iter().map(String::as_str).collect::<Vec<_>>(),
            ["encoding", "sort_bin_mapping", "syspref_overrides"]
        );
        assert!(!format!("{read:?}").contains("secret"));
    }

    #[test]
    fn some_lines_of_the_file_are_enough_and_the_last_of_a_login_holds() {
        let lines = "<login id='a' institution='N'/>\n<login id='b' institution='N'/>\n\
                     <login id='a' institution='S'></login>";
        let read = read(lines).unwrap();
        let named: Vec<_> = read
            .iter()
            .map(|one| (one.login.as_str(), one.institution.as_str()))
            .collect();
        assert_eq!(named, [("b", "N"), ("a", "S")]);
    }

    #[test]
    fn what_is_not_the_file_is_refused() {
        let many = (0..=MAX_TERMINALS)
            .map(|n| format!("<login id='t{n}' institution='N'/>"))
            .collect::<Vec<_>>()
            .concat();
        for (text, why) in [
            ("", ConfigUnreadable::NoTerminals),
            ("door secret", ConfigUnreadable::NoTerminals),
            ("<accounts></accounts>", ConfigUnreadable::NoTerminals),
            ("<accounts><login id='a'/>", ConfigUnreadable::Broken),
            ("<login id='a' institution='N'", ConfigUnreadable::Broken),
            ("<login id=''/>", ConfigUnreadable::Broken),
            ("</accounts>", ConfigUnreadable::Broken),
            (
                "<!DOCTYPE a [<!ENTITY x 'y'>]><login id='&x;'/>",
                ConfigUnreadable::Broken,
            ),
            (many.as_str(), ConfigUnreadable::TooMany),
            (
                " ".repeat(MAX_CONFIG_BYTES + 1).as_str(),
                ConfigUnreadable::TooLong,
            ),
        ] {
            assert_eq!(
                read(text),
                Err(why),
                "{}",
                text.chars().take(60).collect::<String>()
            );
        }
    }
}
