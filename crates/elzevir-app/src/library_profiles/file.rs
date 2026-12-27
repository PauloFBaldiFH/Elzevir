// SPDX-License-Identifier: GPL-3.0-or-later
//! The choices of a library as a file another library reads
//! (docs/specs/operations/library-profiles.md, items 33 to 38).
//!
//! The file holds only what fits any library: no text a person wrote, no branch, category
//! or policy. What this program does not know is told apart, never guessed.

use std::collections::BTreeMap;

use elzevir_data::RuleKind;
use elzevir_data::policy_choice::{ChoiceKey, ChoiceType};
use elzevir_domain::circulation_rules::{CirculationRule, RuleScopeKey};
use elzevir_domain::policy::Source;
use serde::{Deserialize, Serialize};

use super::{Proposal, choice_text, choice_value};
use crate::circulation_settings::{Policies, in_force};

/// The form of the file this program writes, and the newest it reads.
pub const FORM: u32 = 1;

/// The most bytes of a file.
pub const MAX_FILE_BYTES: usize = 256 * 1024;

/// The most names of what is not known that are told.
const MAX_TOLD: usize = 50;

/// The file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct File {
    /// Its form; its presence says what the file is.
    elzevir_profile: u32,
    /// The answers to policy choices, by stable key.
    choices: BTreeMap<String, String>,
    /// The circulation rules for any branch, category and policy, by Koha's name.
    rules: BTreeMap<String, String>,
}

/// A library's choices written as a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exported {
    /// The file.
    pub json: String,
    /// The answers that stayed out, because they are texts of this library.
    pub texts: Vec<ChoiceKey>,
    /// How many circulation rules stayed out, because they name a branch, a category or a
    /// policy of this library.
    pub rules: usize,
}

/// Writes what the library answered, on the screen or in the server's file.
#[must_use]
pub fn export(policies: &Policies, rules: &[CirculationRule]) -> Exported {
    let mut choices = BTreeMap::new();
    let mut texts = Vec::new();
    for choice in ChoiceKey::ALL {
        let now = in_force(policies, choice);
        if now.source == Source::KohaDefault {
            continue;
        }
        match choice_text(choice, &now.value) {
            Some(text) => {
                choices.insert(choice.key().to_owned(), text);
            }
            None => texts.push(choice),
        }
    }
    let (general, specific): (Vec<_>, Vec<_>) = rules
        .iter()
        .partition(|rule| rule.scope == RuleScopeKey::default());
    let file = File {
        elzevir_profile: FORM,
        choices,
        rules: general
            .into_iter()
            .map(|rule| (rule.kind.koha_name().to_owned(), rule.value.clone()))
            .collect(),
    };
    Exported {
        json: written(&file),
        texts,
        rules: specific.len(),
    }
}

fn written(file: &File) -> String {
    // A map of texts always becomes JSON.
    let mut json = serde_json::to_string_pretty(file).unwrap_or_default();
    json.push('\n');
    json
}

/// A file read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Imported {
    /// What it proposes.
    pub proposal: Proposal,
    /// The names this program does not take: from a newer one, or of a text.
    pub unknown: Vec<String>,
}

/// Why a file was not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum FileUnread {
    /// It is not a file of choices.
    #[error("not a file of a library's choices")]
    NotOne,
    /// Its form is newer than this program reads.
    #[error("written by a newer program")]
    Newer,
    /// Nothing in it is known.
    #[error("nothing in it is known")]
    Nothing,
}

/// Reads a file of choices.
///
/// # Errors
/// [`FileUnread`] when there is nothing to propose from it.
pub fn import(text: &str) -> Result<Imported, FileUnread> {
    /// Only the form, which a newer file has whatever else it holds.
    #[derive(Deserialize)]
    struct Form {
        elzevir_profile: u32,
    }
    if text.len() > MAX_FILE_BYTES {
        return Err(FileUnread::NotOne);
    }
    let form: Form = serde_json::from_str(text).map_err(|_| FileUnread::NotOne)?;
    if form.elzevir_profile > FORM {
        return Err(FileUnread::Newer);
    }
    let file: File = serde_json::from_str(text).map_err(|_| FileUnread::NotOne)?;
    let mut read = Imported {
        proposal: Proposal::default(),
        unknown: Vec::new(),
    };
    let mut told = |name: &str| {
        if read.unknown.len() < MAX_TOLD {
            read.unknown.push(name.chars().take(80).collect());
        }
    };
    for (key, text) in &file.choices {
        let known = ChoiceKey::ALL
            .into_iter()
            .find(|choice| choice.key() == key)
            .filter(|choice| !matches!(choice.info().value, ChoiceType::Text { .. }));
        match known.and_then(|choice| Some((choice, choice_value(choice, text)?))) {
            Some(answer) => read.proposal.choices.push(answer),
            None => told(key),
        }
    }
    for (name, value) in &file.rules {
        match RuleKind::from_koha_name(name) {
            Some(kind) => {
                let rule = (kind, RuleScopeKey::default(), value.clone());
                read.proposal.rules.push(rule);
            }
            None => told(name),
        }
    }
    if read.proposal == Proposal::default() {
        return Err(FileUnread::Nothing);
    }
    Ok(read)
}

#[cfg(test)]
mod tests {
    use super::*;
    use elzevir_domain::catalog::BranchId;

    fn rule(kind: RuleKind, branch: Option<i64>, value: &str) -> CirculationRule {
        CirculationRule {
            kind,
            scope: RuleScopeKey {
                branch: branch.map(BranchId),
                ..RuleScopeKey::default()
            },
            value: value.to_owned(),
        }
    }

    #[test]
    fn the_file_holds_the_general_rules_and_counts_the_others() {
        let rules = [
            rule(RuleKind::Maxissueqty, None, "7"),
            rule(RuleKind::Maxissueqty, Some(1), "2"),
        ];
        let exported = export(&Policies::koha_defaults(), &rules);
        assert_eq!(exported.rules, 1);
        let read = import(&exported.json).unwrap();
        assert_eq!(read.unknown, Vec::<String>::new());
        assert_eq!(
            read.proposal.rules,
            [(
                RuleKind::Maxissueqty,
                RuleScopeKey::default(),
                "7".to_owned()
            )]
        );
    }

    #[test]
    fn what_a_newer_program_wrote_is_named_and_the_rest_is_read() {
        let read = import(
            r#"{"elzevir_profile": 1,
                "choices": {"circulation.due_date.return_before_expiry": "1", "circulation.moon": "1",
                            "staff.catalog.organization_code": "AB"},
                "rules": {"issuelength": "7", "moonlength": "1"}}"#,
        )
        .unwrap();
        assert_eq!(read.proposal.choices.len(), 1);
        assert_eq!(read.proposal.rules.len(), 1);
        assert_eq!(
            read.unknown,
            [
                "circulation.moon",
                "staff.catalog.organization_code",
                "moonlength"
            ]
        );
    }

    #[test]
    fn a_file_that_is_not_one_says_which_way() {
        assert_eq!(import("{}"), Err(FileUnread::NotOne));
        assert_eq!(import("[1]"), Err(FileUnread::NotOne));
        assert_eq!(
            import(r#"{"elzevir_profile": 2, "answers": []}"#),
            Err(FileUnread::Newer)
        );
        assert_eq!(
            import(r#"{"elzevir_profile": 1, "choices": {"x": "1"}, "rules": {}}"#),
            Err(FileUnread::Nothing)
        );
        let long = format!(
            "{}{}",
            r#"{"elzevir_profile": 1, "choices": {}, "rules": {}}"#,
            " ".repeat(MAX_FILE_BYTES)
        );
        assert_eq!(import(&long), Err(FileUnread::NotOne));
    }

    /// Every value a choice may have is written as it is read back, so nothing changes on
    /// the way from a library to another.
    #[test]
    fn every_default_is_written_as_it_is_read() {
        let policies = Policies::koha_defaults();
        for choice in ChoiceKey::ALL {
            let value = in_force(&policies, choice).value;
            if let Some(text) = choice_text(choice, &value) {
                assert_eq!(choice_value(choice, &text), Some(value), "{}", choice.key());
            }
        }
    }
}
