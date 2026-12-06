// SPDX-License-Identifier: GPL-3.0-or-later
//! `[covers]` of `elzevir.toml`: the outside sources of covers and the contact the
//! requests name (docs/specs/catalog/covers.md, item 18).

use elzevir_app::cover_lookup::OutsideSource;
use serde::Deserialize;

/// The longest contact, which goes into a request header.
const MAX_CONTACT: usize = 200;

/// `[covers]` as written.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CoversSection {
    sources: Option<Vec<String>>,
    contact: Option<String>,
}

/// The sources in the order they are tried, and the contact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CoverSettings {
    /// The sources; empty turns lookups off.
    pub(crate) sources: Vec<OutsideSource>,
    /// The address the requests name.
    pub(crate) contact: Option<String>,
}

impl CoversSection {
    /// The settings, or what is wrong with them.
    pub(crate) fn settings(&self) -> Result<CoverSettings, String> {
        let sources = match &self.sources {
            None => OutsideSource::ALL.to_vec(),
            Some(names) => {
                let mut sources = Vec::with_capacity(names.len());
                for name in names {
                    let source = OutsideSource::from_name(name).ok_or_else(|| {
                        format!("sources: `{name}` is not open_library, google or amazon")
                    })?;
                    if sources.contains(&source) {
                        return Err(format!("sources: `{name}` is named twice"));
                    }
                    sources.push(source);
                }
                sources
            }
        };
        let contact = match &self.contact {
            Some(contact)
                if contact.is_empty()
                    || contact.len() > MAX_CONTACT
                    || !contact.bytes().all(|byte| byte.is_ascii_graphic()) =>
            {
                return Err(format!(
                    "contact is an address of 1 to {MAX_CONTACT} characters without spaces"
                ));
            }
            other => other.clone(),
        };
        Ok(CoverSettings { sources, contact })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(toml: &str) -> Result<CoverSettings, String> {
        toml::from_str::<CoversSection>(toml).unwrap().settings()
    }

    #[test]
    fn all_three_sources_by_default_and_none_when_empty() {
        assert_eq!(read("").unwrap().sources, OutsideSource::ALL);
        assert!(read("sources = []").unwrap().sources.is_empty());
        let chosen =
            read("sources = [\"google\", \"open_library\"]\ncontact = \"bib@example.org\"")
                .unwrap();
        assert_eq!(
            chosen.sources,
            [OutsideSource::Google, OutsideSource::OpenLibrary]
        );
        assert_eq!(chosen.contact.as_deref(), Some("bib@example.org"));
    }

    #[test]
    fn unknown_or_repeated_sources_and_odd_contacts_are_refused() {
        assert!(
            read("sources = [\"syndetics\"]")
                .unwrap_err()
                .contains("syndetics")
        );
        assert!(
            read("sources = [\"google\", \"google\"]")
                .unwrap_err()
                .contains("twice")
        );
        assert!(read("contact = \"a b\"").is_err());
        assert!(read("contact = \"\"").is_err());
    }
}
