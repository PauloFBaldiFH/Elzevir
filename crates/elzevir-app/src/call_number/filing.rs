// SPDX-License-Identifier: GPL-3.0-or-later
//! Resolve local filing choices independently of the Work's access points.

use super::reason::{EntryIssue, EntrySource, Form, TitleUsed};
use super::{AgentKind, Issue, MainEntry, Mark, Method, NewRecord, Profile};
use crate::catalog::{HubLink, NewContribution};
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

/// Which title files, for a title entry and for the title mark.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TitleRule {
    /// The Instance's title, as on the item in hand.
    #[default]
    Instance,
    /// The uniform title of the Work's Hub, else the Work's preferred title.
    Preferred,
}

impl TitleRule {
    /// Whether a saved profile may leave the rule out, as profiles from before it do.
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde's skip_serializing_if passes a reference"
    )]
    pub(super) fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// The title that files, its language when the record states one, and what to say
    /// about it. A uniform title is in the language of the original, which the languages
    /// of a translation do not tell.
    pub(super) fn choose(
        self,
        record: &NewRecord,
    ) -> Result<(&str, Option<&str>, Option<TitleUsed>), Issue> {
        let language = record.languages.first().map(String::as_str);
        match (self, &record.hub) {
            (Self::Instance, _) => Ok((&record.instance.title, language, None)),
            (Self::Preferred, None) => Ok((
                &record.work_title,
                language,
                Some(TitleUsed::Work(record.work_title.clone())),
            )),
            (Self::Preferred, Some(HubLink::Titled(title))) => {
                Ok((title, None, Some(TitleUsed::Uniform(title.clone()))))
            }
            // Filing the Work's title in its place would hide that the Hub was not read.
            (Self::Preferred, Some(HubLink::Stored(_))) => Err(EntryIssue::Uniform.into()),
        }
    }
}

/// Explicit, unsaved choices for one grid preview.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Adjustment {
    /// Empty for the profile, title, local, or agent: followed by a saved heading.
    pub source: String,
    /// Filing text for the local option.
    pub local: String,
    /// None keeps the profile's setting.
    pub mark: Option<Mark>,
    /// None keeps the profile's setting.
    pub title: Option<TitleRule>,
    /// The title as it is read, typed in place of any recorded title.
    pub typed_title: Option<String>,
    /// The language letters of a translation. None keeps the profile's rule.
    pub language: Option<super::LanguageChoice>,
    /// How many letters of the translator's name follow the language. Only the ways out of
    /// a shared number set it.
    #[serde(skip)]
    pub translator: Option<usize>,
}

/// Filing text a person typed, unless it is empty, too long or has control characters.
pub(super) fn typed(text: &str) -> Option<&str> {
    let text = text.trim();
    (!text.is_empty() && text.chars().count() <= 256 && !text.chars().any(char::is_control))
        .then_some(text)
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
                let name = typed(&adjustment.local).ok_or(EntryIssue::Local)?;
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
