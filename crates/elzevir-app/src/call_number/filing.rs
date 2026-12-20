// SPDX-License-Identifier: GPL-3.0-or-later
//! Resolve local filing choices independently of the Work's access points.

use super::{AgentKind, Issue, MainEntry, Mark, Method, NewRecord, Profile};
use crate::catalog::NewContribution;
use serde::{Deserialize, Serialize};

/// Personal and family headings are already in catalog order.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Personal {
    /// All recorded elements.
    #[default]
    Recorded,
    /// Stop at the first structured addition.
    Base,
    /// Keep the entire leading surname in inverted headings.
    Surname,
}

/// Institutional and meeting headings.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Corporate {
    /// Existing first-word lookup for tables.
    #[default]
    First,
    /// Stop before a structured addition such as a subordinate unit.
    Base,
    /// All recorded elements.
    Full,
}

/// Explicit, unsaved choices for one grid preview.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Adjustment {
    /// Empty for the profile, title, local, or agent: followed by a saved heading.
    pub source: String,
    /// Filing text for the local option.
    pub local: String,
    /// None keeps the profile's setting.
    pub mark: Option<Mark>,
}

fn base(c: &NewContribution) -> Result<&str, Issue> {
    let Some(part) = c.name_parts.first() else {
        return Ok(c.heading.trim());
    };
    let (byte, _) = c
        .heading
        .char_indices()
        .nth(part.start)
        .ok_or(Issue::Entry)?;
    let first = c
        .heading
        .get(..byte)
        .ok_or(Issue::Entry)?
        .trim_end_matches([' ', ',', '.', ':', ';']);
    if first.is_empty() {
        return Err(Issue::Entry);
    }
    Ok(first)
}

impl Profile {
    pub(super) fn filing<'a>(
        &self,
        record: &'a NewRecord,
        adjustment: &'a Adjustment,
    ) -> Result<MainEntry<'a>, Issue> {
        let selected = match adjustment.source.as_str() {
            "local" => {
                let name = adjustment.local.trim();
                if name.is_empty()
                    || name.chars().count() > 256
                    || name.chars().any(char::is_control)
                {
                    return Err(Issue::Entry);
                }
                return Ok(MainEntry::Filing(name));
            }
            "title" => return Ok(MainEntry::Title),
            "" if self.method == Method::Title => return Ok(MainEntry::Title),
            "" => None,
            value => Some(value.strip_prefix("agent:").ok_or(Issue::Entry)?),
        };
        let mut candidates = record
            .contributions
            .iter()
            .filter(|c| selected.map_or(c.primary, |name| c.heading == name));
        let Some(c) = candidates.next() else {
            return if selected.is_none() {
                Ok(MainEntry::Title)
            } else {
                Err(Issue::Entry)
            };
        };
        if candidates.next().is_some() {
            return Err(Issue::Entry);
        }
        if matches!(c.kind, AgentKind::Person | AgentKind::Family) {
            let name = match self.personal {
                Personal::Recorded => &c.heading,
                Personal::Base => base(c)?,
                Personal::Surname => base(c)?.split(',').next().ok_or(Issue::Entry)?.trim(),
            };
            return Ok(MainEntry::Person(name));
        }
        Ok(match self.corporate {
            Corporate::First => MainEntry::Corporate(&c.heading),
            Corporate::Base => MainEntry::Filing(base(c)?),
            Corporate::Full => MainEntry::Filing(&c.heading),
        })
    }
}
