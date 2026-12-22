// SPDX-License-Identifier: GPL-3.0-or-later
//! Resolve local filing choices independently of the Work's access points.

use super::reason::{EntryIssue, EntrySource, Form};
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
        .ok_or(EntryIssue::Heading)?;
    let first = c
        .heading
        .get(..byte)
        .ok_or(EntryIssue::Heading)?
        .trim_end_matches([' ', ',', '.', ':', ';']);
    if first.is_empty() {
        return Err(EntryIssue::Heading.into());
    }
    Ok(first)
}

impl Profile {
    pub(super) fn filing<'a>(
        &self,
        record: &'a NewRecord,
        adjustment: &'a Adjustment,
    ) -> Result<(MainEntry<'a>, EntrySource, Option<Form>), Issue> {
        let selected = match adjustment.source.as_str() {
            "local" => {
                let name = adjustment.local.trim();
                if name.is_empty()
                    || name.chars().count() > 256
                    || name.chars().any(char::is_control)
                {
                    return Err(EntryIssue::Local.into());
                }
                return Ok((MainEntry::Filing(name), EntrySource::Local, None));
            }
            "title" => return Ok((MainEntry::Title, EntrySource::ChosenTitle, None)),
            "" if self.method == Method::Title => {
                return Ok((MainEntry::Title, EntrySource::ProfileTitle, None));
            }
            "" => None,
            value => Some(value.strip_prefix("agent:").ok_or(EntryIssue::Gone)?),
        };
        let mut candidates = record
            .contributions
            .iter()
            .filter(|c| selected.map_or(c.primary, |name| c.heading == name));
        let Some(c) = candidates.next() else {
            return if selected.is_none() {
                Ok((MainEntry::Title, EntrySource::NoMain, None))
            } else {
                Err(EntryIssue::Gone.into())
            };
        };
        if candidates.next().is_some() {
            return Err(EntryIssue::Several.into());
        }
        let source = if selected.is_some() {
            EntrySource::ChosenAgent
        } else {
            EntrySource::Main
        };
        // A rule that stops at the first element has nothing to stop at without elements.
        let element = if c.name_parts.is_empty() {
            Form::Unstructured
        } else {
            Form::Element
        };
        if matches!(c.kind, AgentKind::Person | AgentKind::Family) {
            let (name, form) = match self.personal {
                Personal::Recorded => (c.heading.as_str(), Form::Whole),
                Personal::Base => (base(c)?, element),
                Personal::Surname => (
                    base(c)?
                        .split(',')
                        .next()
                        .ok_or(EntryIssue::Heading)?
                        .trim(),
                    Form::Surname,
                ),
            };
            return Ok((MainEntry::Person(name), source, Some(form)));
        }
        let (entry, form) = match self.corporate {
            Corporate::First => (MainEntry::Corporate(&c.heading), Form::FirstWord),
            Corporate::Base => (MainEntry::Filing(base(c)?), element),
            Corporate::Full => (MainEntry::Filing(&c.heading), Form::Whole),
        };
        Ok((entry, source, Some(form)))
    }
}
