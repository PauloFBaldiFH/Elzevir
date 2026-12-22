// SPDX-License-Identifier: GPL-3.0-or-later
//! Collections that a person only organized (call-number.md, section 29). The catalog rules
//! give them no main entry, but many records still name the organizer as one.

use serde::{Deserialize, Serialize};

use crate::catalog::NewContribution;

/// Where a collection stands when its main entry only organized it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompiledRule {
    /// Under the main entry, as the record says.
    #[default]
    Organizer,
    /// Under the title, as a collection without a main entry.
    Title,
}

impl CompiledRule {
    /// Whether a saved profile may leave the rule out, as profiles from before it do.
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde's skip_serializing_if passes a reference"
    )]
    pub(super) fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// Whether `role` is one of those that put a collection together: the relator code or its
/// term in Portuguese, English or Spanish. `org` is the code of an originator in the
/// official list, and the usual abbreviation of `organizador` in Brazilian records.
fn organizes(role: &str) -> bool {
    let role = role.to_lowercase();
    let role = role.trim_matches(|c: char| c.is_whitespace() || matches!(c, '.' | ',' | '(' | ')'));
    matches!(
        role,
        "edt"
            | "ed"
            | "editor"
            | "editora"
            | "com"
            | "comp"
            | "compiler"
            | "compilador"
            | "compiladora"
            | "org"
            | "organizer"
            | "organizador"
            | "organizadora"
            | "coord"
            | "coordinator"
            | "coordenador"
            | "coordenadora"
            | "coordinador"
            | "coordinadora"
    )
}

/// Whether the record says that this contributor organized the Work and nothing else.
pub(super) fn only_organized(record: &[NewContribution], main: &NewContribution) -> bool {
    let mut roles = record
        .iter()
        .filter(|c| c.kind == main.kind && c.heading == main.heading)
        .map(|c| (c.role.as_deref(), c.role_term.as_deref()));
    roles.all(|(role, term)| {
        // The term is what the record wrote; the code alone may be `org`, an originator.
        role.or(term).is_some() && role.is_none_or(organizes) && term.is_none_or(organizes)
    })
}

#[cfg(test)]
mod tests {
    use elzevir_domain::catalog::AgentKind;

    use super::super::tests::{agent, record};
    use super::super::{Adjustment, EntrySource, Method, Profile};
    use super::*;
    use crate::catalog::NewRecord;

    fn book(role: Option<&str>) -> NewRecord {
        let mut marques = agent(AgentKind::Person, "Marques, Rafael", true);
        marques.role = role.map(str::to_owned);
        let mut book = record(vec![marques], None);
        book.instance.title = "O direito ambiental".into();
        book.languages = vec!["por".into()];
        book
    }

    fn profile() -> Profile {
        Profile {
            method: Method::Letters,
            compiled: CompiledRule::Title,
            layout: "{notation}".into(),
            ..Profile::default()
        }
    }

    fn run(p: &Profile, book: &NewRecord, source: &str) -> (String, EntrySource) {
        let adjustment = Adjustment {
            source: source.into(),
            ..Adjustment::default()
        };
        let base = p.adjusted(book, None, "", &adjustment).unwrap();
        let source = base.reasons.as_ref().unwrap().source;
        (base.compose("", "", "").unwrap(), source)
    }

    #[test]
    fn a_collection_stands_under_its_title_and_not_under_who_organized_it() {
        let by_title = ("DIR".to_owned(), EntrySource::Compiled);
        for role in [
            "edt",
            "com",
            "org.",
            "Organizador",
            "coord.",
            "(comp.)",
            "ed.",
        ] {
            assert_eq!(run(&profile(), &book(Some(role)), ""), by_title, "{role}");
        }
        let by_name = ("MARd".to_owned(), EntrySource::Main);
        // An author, or a record that does not say, keeps the main entry.
        for role in [None, Some("aut"), Some("autor"), Some("trl"), Some("")] {
            assert_eq!(run(&profile(), &book(role), ""), by_name, "{role:?}");
        }
        // So does who wrote and organized, in one contribution or in two.
        let mut both = book(Some("edt"));
        let mut author = both.contributions[0].clone();
        author.role = Some("aut".into());
        author.primary = false;
        both.contributions.push(author);
        assert_eq!(run(&profile(), &both, ""), by_name);
        let mut term = book(Some("edt"));
        term.contributions[0].role_term = Some("autor".into());
        assert_eq!(run(&profile(), &term, ""), by_name);
        // Without the rule nothing changes, and a person may choose the name.
        let usual = Profile {
            compiled: CompiledRule::Organizer,
            ..profile()
        };
        assert_eq!(run(&usual, &book(Some("edt")), ""), by_name);
        let chosen = run(&profile(), &book(Some("edt")), "agent:Marques, Rafael");
        assert_eq!(chosen, ("MARd".to_owned(), EntrySource::ChosenAgent));
    }

    #[test]
    fn a_profile_without_the_rule_is_saved_as_before() {
        let saved = serde_json::to_string(&Profile::default()).unwrap();
        assert!(!saved.contains("compiled"));
        let saved = serde_json::to_string(&profile()).unwrap();
        assert_eq!(serde_json::from_str::<Profile>(&saved).unwrap(), profile());
    }
}
