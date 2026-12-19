// SPDX-License-Identifier: GPL-3.0-or-later
//! Literal clues for a public catalog search. Index hits only nominate records.

use crate::catalog::{CatalogReadError, CatalogReader, InstanceView};
use crate::search::{SearchError, SearchIndex, SearchQuery, SearchScope};
use elzevir_domain::catalog::{InstanceId, WorkId};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// Public record fields that can substantiate a clue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    /// Instance title.
    Title,
    /// Name of a contributor.
    Contributor,
    /// Subject heading.
    Subject,
    /// Work summary.
    Summary,
}

/// One currently visible edition of a possible Work.
#[derive(Debug)]
pub struct Candidate {
    /// Work grouping the editions.
    pub work: WorkId,
    /// Target of the ordinary OPAC link.
    pub instance: InstanceId,
    /// Current title, never copied from the index.
    pub title: String,
    /// First credited name, when available.
    pub contributor: Option<String>,
    /// First supporting field for each required word in input order.
    pub evidence: Vec<(Field, String)>,
}

/// A refused request or an incomplete search. Neither is a negative answer.
#[derive(Debug, thiserror::Error)]
pub enum ClueError {
    /// Outside the literal clue grammar.
    #[error("unsupported clues")]
    Unsupported,
    /// The public search failed.
    #[error(transparent)]
    Search(#[from] SearchError),
    /// A candidate could not be checked.
    #[error(transparent)]
    Catalog(#[from] CatalogReadError),
}

/// Verify up to three distinct Works from the first twelve public hits.
///
/// # Errors
/// Returns a refusal for unsupported input and propagates read failures without partial results.
pub fn candidates(
    index: &dyn SearchIndex,
    catalog: &dyn CatalogReader,
    text: &str,
) -> Result<Vec<Candidate>, ClueError> {
    let words = terms(text).ok_or(ClueError::Unsupported)?;
    let query = words.join(" ");
    let hits = index.search(&SearchQuery::words(&query), SearchScope::Public, 0, 12)?;
    let mut found = Vec::<Candidate>::new();
    for hit in hits.hits.into_iter().take(12) {
        if found.iter().any(|c| c.work == hit.work) {
            continue;
        }
        let Some(view) = catalog.instance(hit.instance)? else {
            continue;
        };
        if view.opac_hidden
            || view.id != hit.instance
            || view.work != hit.work
            || view.title.trim().is_empty()
        {
            continue;
        }
        let Some(evidence) = evidence(&view, &words) else {
            continue;
        };
        found.push(Candidate {
            work: view.work,
            instance: view.id,
            title: view.title.chars().take(256).collect(),
            contributor: view
                .contributors
                .first()
                .map(|(_, name)| name.chars().take(128).collect()),
            evidence,
        });
        if found.len() == 3 {
            break;
        }
    }
    Ok(found)
}

fn plain(text: &str) -> String {
    text.nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect()
}

fn terms(text: &str) -> Option<Vec<String>> {
    const RESERVED: &[&str] = &[
        "or", "ou", "not", "nao", "without", "sem", "except", "exceto", "by", "por", "de", "about",
        "sobre", "titled", "titulo", "between", "entre", "in", "em",
    ];
    if text.chars().count() > 256 || text.chars().any(char::is_control) {
        return None;
    }
    let text = plain(text);
    let mut words = Vec::new();
    let mut conjunction = false;
    let input: Vec<_> = text.split_whitespace().collect();
    let rest = match input.as_slice() {
        ["a", "story", "about", rest @ ..] | ["uma", "historia", "sobre", rest @ ..] => rest,
        all => all,
    };
    for &word in rest {
        if matches!(word, "and" | "e") {
            if conjunction || words.is_empty() {
                return None;
            }
            conjunction = true;
            continue;
        }
        if !word.chars().all(char::is_alphabetic)
            || word.chars().count() > 32
            || words.len() == 6
            || RESERVED.contains(&word)
        {
            return None;
        }
        conjunction = false;
        words.push(word.to_owned());
    }
    (!conjunction && !words.is_empty()).then_some(words)
}

fn evidence(view: &InstanceView, words: &[String]) -> Option<Vec<(Field, String)>> {
    let mut fields = vec![None; words.len()];
    let sources = std::iter::once((Field::Title, &view.title))
        .chain(
            view.contributors
                .iter()
                .take(16)
                .map(|(_, s)| (Field::Contributor, s)),
        )
        .chain(
            view.subjects
                .iter()
                .take(16)
                .map(|(_, s)| (Field::Subject, s)),
        )
        .chain(view.summary.iter().map(|s| (Field::Summary, s)));
    for (field, value) in sources {
        // Skip oversized fields rather than invent a word at a truncation boundary.
        if value.len() > 16_384 {
            continue;
        }
        let normalized = plain(value);
        for (slot, word) in fields.iter_mut().zip(words) {
            if slot.is_none()
                && normalized
                    .split(|c: char| !c.is_alphanumeric())
                    .any(|w| w == word)
            {
                *slot = Some(field);
            }
        }
        if fields.iter().all(Option::is_some) {
            break;
        }
    }
    fields
        .into_iter()
        .zip(words)
        .map(|(f, word)| Some((f?, word.clone())))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice(id: i64, title: &str) -> Candidate {
        Candidate {
            work: WorkId(id),
            instance: InstanceId(id),
            title: title.to_owned(),
            contributor: Some("Other evidence".into()),
            evidence: vec![(Field::Title, "serra".into())],
        }
    }

    #[test]
    fn discovery_clues_distinguish_only_visible_title_words() {
        let choices = [
            choice(1, "Serra, ÁGUAS e Marés"),
            choice(2, "Serra das águas de vidro"),
            choice(3, "Serra Azul"),
        ];
        for (item, word) in choices.iter().zip(["Marés", "vidro", "Azul"]) {
            let text = "Uma história sobre SERRA";
            assert_eq!(item.refinement(text, &choices), Some(word));
            assert_eq!(
                terms(&format!("{text} {word}")).unwrap(),
                ["serra", &plain(word)]
            );
        }
        assert_eq!(choices[0].refinement("serra mares", &choices), None);
        assert_eq!(choices[0].refinement("serra", &choices[..1]), None);
        let tied = [choice(1, "Serra Marés Vento azul"), choice(2, "Serra")];
        assert_eq!(tied[0].refinement("serra", &tied), Some("Marés"));
        assert_eq!(tied[1].refinement("serra", &tied), None);
    }

    #[test]
    fn discovery_clues_cannot_add_an_invalid_or_truncated_word() {
        let choices = [choice(1, "Serra azul"), choice(2, "Serra verde")];
        for text in ["serra sol lua mar luz flor", "serra ou lua", "serra e"] {
            assert_eq!(choices[0].refinement(text, &choices), None);
        }
        assert_eq!(
            choices[0].refinement(&format!("{:251}", "serra"), &choices),
            Some("azul")
        );
        assert_eq!(
            choices[0].refinement(&format!("{:252}", "serra"), &choices),
            None
        );
        let long = format!("Serra {}", "x".repeat(250));
        let clipped = [choice(1, &long), choice(2, "Serra azul")];
        assert_eq!(clipped[1].refinement("serra", &clipped), None);
        let invalid = [
            choice(
                1,
                &format!("Serra except about 1234 azul123 {}", "a".repeat(33)),
            ),
            choice(2, "Serra"),
        ];
        assert_eq!(invalid[0].refinement("serra", &invalid), None);
    }

    #[test]
    fn discovery_clues_are_bounded_and_all_required() {
        assert_eq!(terms("one two three four five and six").unwrap().len(), 6);
        assert_eq!(
            terms("Uma história sobre MARE\u{301}S e Serra"),
            Some(vec!["mares".into(), "serra".into()])
        );
        assert_eq!(
            terms("a story about BLUE and Wind"),
            Some(vec!["blue".into(), "wind".into()])
        );
        for text in [
            "",
            "a story about",
            "e",
            "a and",
            "a e e b",
            "a or b",
            "sem lua",
            "not blue",
            "blue -sea",
            "by Mira",
            "title:blue",
            "lua*",
            "“lua”",
            "vento 2001",
            "one two three four five six seven",
            "lua\nsol",
            &"a".repeat(33),
            &"b ".repeat(129),
        ] {
            assert_eq!(terms(text), None, "{text}");
        }
    }
}
