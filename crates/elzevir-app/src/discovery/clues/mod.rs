// SPDX-License-Identifier: GPL-3.0-or-later
//! Literal clues for a public catalog search. Index hits only nominate records.

/// Local catalog dialogue and follow-up validation.
pub mod chat;

use crate::catalog::{CatalogReadError, CatalogReader, InstanceView};
use crate::search::{SearchError, SearchIndex, SearchQuery, SearchScope};
use elzevir_domain::catalog::{InstanceId, WorkId};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

const TITLE_LIMIT: usize = 256;
const CREDIT_LIMIT: usize = 128;
const MAX_CLUES: usize = 6;
const MAX_CHOICES: usize = 3;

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

impl Candidate {
    /// A distinguishing title word, or a first-credit word for matching titles.
    /// The caller still needs a fresh authorized search after the operator edits.
    #[must_use]
    pub fn refinement(&self, text: &str, choices: &[Self]) -> Option<&str> {
        // A title at the display limit may end inside a word.
        if !(2..=MAX_CHOICES).contains(&choices.len())
            || choices
                .iter()
                .any(|c| c.title.chars().count() >= TITLE_LIMIT)
        {
            return None;
        }
        let original = terms(text).ok()?;
        if original.len() == MAX_CLUES {
            return None;
        }
        let mut others: Vec<_> = choices
            .iter()
            .filter(|c| c.work != self.work)
            .map(|c| plain(&c.title))
            .collect();
        let source = if others.contains(&plain(&self.title)) {
            // A tied title is already in others. Exclude words from all the other
            // displayed names too, but never inspect additional contributors.
            let credit = self.contributor.as_deref()?;
            if !plain_credit(credit)
                || choices
                    .iter()
                    .filter_map(|c| c.contributor.as_deref())
                    .any(|name| name.chars().count() >= CREDIT_LIMIT)
            {
                return None;
            }
            credit
        } else if plain_title(&self.title) {
            &self.title
        } else {
            return None;
        };
        // A title word can also find another Work through its contributor.
        others.extend(
            choices
                .iter()
                .filter(|c| c.work != self.work)
                .filter_map(|c| c.contributor.as_deref())
                .map(plain),
        );
        let mut best = None;
        let mut longest = 0;
        for word in source.split(|c: char| !c.is_alphanumeric() && !is_combining_mark(c)) {
            let word = word.trim_start_matches(is_combining_mark);
            let length = word.chars().filter(|c| c.is_alphabetic()).count();
            if length <= longest || !(4..=32).contains(&length) {
                continue;
            }
            let key = plain(word);
            if original.contains(&key) || others.iter().any(|label| contains_word(label, &key)) {
                continue;
            }
            // Check the actual next request with the same grammar and input budget.
            let Ok(mut next) = terms(&format!("{text} {word}")) else {
                continue;
            };
            if next.pop().as_ref() == Some(&key) && next == original {
                best = Some(word);
                longest = length;
            }
        }
        best
    }
}

// Check the whole label before splitting it. Splitting first would turn
// addresses and markup into ordinary words we could offer as new clues.
fn plain_title(title: &str) -> bool {
    title.split(' ').all(|part| {
        part.trim_end_matches('.').chars().all(|c| {
            c.is_alphanumeric() || is_combining_mark(c) || ",'’‘“”\"-–—:;!?()[]«»…".contains(c)
        })
    })
}

// Treat a credit as literal words only. Do not turn pieces of addresses,
// markup or identifiers into additional clues. Allow initials such as "J.".
fn plain_credit(name: &str) -> bool {
    name.split(' ').all(|part| {
        part.strip_suffix('.').unwrap_or(part).chars().all(|c| {
            c.is_alphabetic() || is_combining_mark(c) || matches!(c, ',' | '-' | '’' | '\'')
        })
    })
}

fn contains_word(normalized: &str, word: &str) -> bool {
    normalized
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| w == word)
}

/// The first failed rule, with no operator text or record data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClueProblem {
    /// More than 256 characters in the request.
    RequestLength,
    /// No words after the optional introduction.
    Empty,
    /// A conjunction without a word on each side.
    Conjunction,
    /// A choice between words in an all-words search.
    Alternative,
    /// A reserved filter or exclusion marker.
    Operator,
    /// A control character or a word containing nonletters.
    NonLetters,
    /// More than 32 letters in a normalized word.
    WordLength,
    /// More than six required words.
    WordCount,
}

/// A refused request or an incomplete search. Neither is a negative answer.
#[derive(Debug, thiserror::Error)]
pub enum ClueError {
    /// Outside the literal clue grammar.
    #[error("unsupported clues")]
    Unsupported(ClueProblem),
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
    verified(index, catalog, text, |_| {})
}

// Let chat project additional fields from the same read that verified each
// public match, without retaining entire records or reading an ID twice.
fn verified(
    index: &dyn SearchIndex,
    catalog: &dyn CatalogReader,
    text: &str,
    mut inspect: impl FnMut(&InstanceView),
) -> Result<Vec<Candidate>, ClueError> {
    let words = terms(text).map_err(ClueError::Unsupported)?;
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
        inspect(&view);
        found.push(Candidate {
            work: view.work,
            instance: view.id,
            title: view.title.chars().take(TITLE_LIMIT).collect(),
            contributor: view
                .contributors
                .first()
                .map(|(_, name)| name.chars().take(CREDIT_LIMIT).collect()),
            evidence,
        });
        if found.len() == MAX_CHOICES {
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

fn terms(text: &str) -> Result<Vec<String>, ClueProblem> {
    const RESERVED: &[&str] = &[
        "not", "nao", "without", "sem", "except", "exceto", "by", "por", "de", "about", "sobre",
        "titled", "titulo", "between", "entre", "in", "em",
    ];
    if text.chars().count() > 256 {
        return Err(ClueProblem::RequestLength);
    }
    if text.chars().any(char::is_control) {
        return Err(ClueProblem::NonLetters);
    }
    // Keep commas as tokens so empty list entries cannot disappear.
    let text = plain(text).replace(',', " , ");
    let mut words = Vec::new();
    let mut pending = None;
    let input: Vec<_> = text.split_whitespace().collect();
    let rest = match input.as_slice() {
        ["a", "story", "about", rest @ ..] | ["uma", "historia", "sobre", rest @ ..] => rest,
        all => all,
    };
    for &word in rest {
        if word == "," {
            if words.is_empty() || pending.is_some() {
                return Err(ClueProblem::NonLetters);
            }
            pending = Some(ClueProblem::NonLetters);
            continue;
        }
        if matches!(word, "and" | "e") {
            // A conjunction can follow a comma but never another conjunction.
            if pending == Some(ClueProblem::Conjunction) || words.is_empty() {
                return Err(ClueProblem::Conjunction);
            }
            pending = Some(ClueProblem::Conjunction);
            continue;
        }
        if !word.chars().all(char::is_alphabetic) {
            return Err(ClueProblem::NonLetters);
        }
        if word.chars().count() > 32 {
            return Err(ClueProblem::WordLength);
        }
        if words.len() == MAX_CLUES {
            return Err(ClueProblem::WordCount);
        }
        if matches!(word, "or" | "ou") {
            return Err(ClueProblem::Alternative);
        }
        if RESERVED.contains(&word) {
            return Err(ClueProblem::Operator);
        }
        pending = None;
        words.push(word.to_owned());
    }
    if let Some(reason) = pending {
        return Err(reason);
    }
    if words.is_empty() {
        return Err(ClueProblem::Empty);
    }
    Ok(words)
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
            if slot.is_none() && contains_word(&normalized, word) {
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

    fn credited(id: i64, title: &str, name: &str) -> Candidate {
        Candidate {
            contributor: Some(name.to_owned()),
            ..choice(id, title)
        }
    }

    #[test]
    fn discovery_clues_skip_suspect_title_sources_but_keep_other_choices() {
        for title in [
            "Serra contato@example.invalid",
            "Serra https://example.invalid/arquivo",
            "Serra example.invalid",
            "Serra <em>arquivo</em>",
            "Serra &lt;arquivo&gt;",
            "Serra \u{202e}arquivo",
            "Serra arquivo\nextra",
        ] {
            let choices = [choice(1, title), choice(2, "Serra: ‘Águas’ — vol. 2")];
            assert_eq!(choices[0].refinement("serra", &choices), None, "{title}");
            assert_eq!(choices[1].refinement("serra", &choices), Some("Águas"));
        }
    }

    #[test]
    fn discovery_clues_skip_title_words_shared_with_other_first_credits() {
        let choices = [
            credited(1, "Serra de Cristal Azul", "Azul"),
            credited(2, "Serra de Vidro", "Campos"),
            credited(3, "Serra", "CRÍSTAL, Ana"),
        ];
        assert_eq!(choices[0].refinement("serra", &choices), Some("Azul"));
        assert_eq!(choices[1].refinement("serra", &choices), Some("Vidro"));
        assert_eq!(choices[0].refinement("serra azul", &choices), None);
    }

    #[test]
    fn discovery_clues_use_displayed_credits_only_for_a_title_tie() {
        let choices = [
            credited(1, "Céu de inverno", "Marés, Ângela"),
            credited(2, "CEU DE INVERNO", "Mares, Renato"),
            credited(3, "Céu de verão", "Dourado, Renato"),
        ];
        let query = "uma história sobre céu";
        assert_eq!(choices[0].refinement(query, &choices), Some("Ângela"));
        assert_eq!(choices[0].refinement("céu angela", &choices), None);
        // Both words in the second name occur in other displayed names.
        assert_eq!(choices[1].refinement(query, &choices), None);
        assert_eq!(choices[2].refinement(query, &choices), Some("verão"));
        let others = [
            credited(1, "Céu", "Dourado"),
            credited(2, "Céu azul", "Silva"),
        ];
        assert_eq!(others[0].refinement(query, &others), None);
    }

    #[test]
    fn discovery_clues_never_use_unsafe_or_ambiguous_name_fragments() {
        let mut choices = [
            credited(1, "Inverno", "Holanda"),
            credited(2, "Inverno", "Campos"),
            credited(3, "Verão em Holanda", "Lima"),
        ];
        assert_eq!(choices[0].refinement("inverno", &choices), None);
        for name in [
            "Inverno",
            "Except",
            "Sol",
            "A123",
            "nome@example.invalid",
            "example.invalid",
            "<img>Silva",
            "https://example.invalid",
            "Silva\nCampos",
        ] {
            choices[0].contributor = Some(name.into());
            assert_eq!(choices[0].refinement("inverno", &choices), None, "{name}");
        }
        choices[0].contributor = None;
        assert_eq!(choices[0].refinement("inverno", &choices), None);
        choices[0].contributor = Some("a".repeat(128));
        assert_eq!(choices[1].refinement("inverno", &choices), None);
        choices[0].contributor = Some("a".repeat(127));
        assert_eq!(choices[1].refinement("inverno", &choices), Some("Campos"));
        assert_eq!(
            choices[1].refinement("inverno sol lua mar luz flor", &choices),
            None
        );
        assert_eq!(
            choices[1].refinement(&format!("{:250}", "inverno"), &choices),
            None
        );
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

    proptest::proptest! {
        #[test]
        fn discovery_clues_preserve_the_request_and_use_only_title_evidence(
            left in ".{0,80}", right in ".{0,80}",
        ) {
            let choices = [
                choice(1, &format!("Serra {left} Águas")),
                choice(2, &format!("Serra {right} Brisa")),
            ];
            for (item, other) in [(&choices[0], &choices[1]), (&choices[1], &choices[0])] {
                if let Some(word) = item.refinement("uma história sobre serra", &choices) {
                    let key = plain(word);
                    assert!(item.title.contains(word));
                    assert!(contains_word(&plain(&item.title), &key));
                    assert!(!contains_word(&plain(&other.title), &key));
                    assert_ne!(key, "serra");
                    let next = terms(&format!("uma história sobre serra {word}")).unwrap();
                    assert_eq!(next, ["serra", &key]);
                }
            }
        }
    }

    #[test]
    fn discovery_clues_explain_the_first_failed_rule() {
        use ClueProblem::{
            Alternative, Conjunction, Empty, NonLetters, Operator, RequestLength, WordCount,
            WordLength,
        };
        for (text, reason) in [
            ("  ", Empty),
            ("Uma história sobre", Empty),
            ("and rain", Conjunction),
            ("mar e", Conjunction),
            ("sol e and mar", Conjunction),
            ("vento OU sol", Alternative),
            ("sea or sky", Alternative),
            ("não vento", Operator),
            ("by Alice", Operator),
            ("vento 2001", NonLetters),
            ("<img>", NonLetters),
            ("sol\nlua", NonLetters),
            (&"á".repeat(33), WordLength),
            (
                "uma história sobre sol mar lua e serra nuvem chuva ilha",
                WordCount,
            ),
            (&format!("ou {:254}", "sol"), RequestLength),
            ("a or b 2001", Alternative),
        ] {
            assert_eq!(terms(text), Err(reason), "{text}");
        }
        assert!(terms(&format!("{:256}", "sol")).is_ok());
        assert!(terms(&"á".repeat(32)).is_ok());
    }

    #[test]
    fn discovery_clues_keep_all_list_words_and_the_original_request() {
        for text in [
            "serra,mar,água",
            "Uma história sobre SERRA, mar e água",
            "a story about serra , mar, and agua",
        ] {
            assert_eq!(terms(text), terms("serra mar agua"));
            let choices = [choice(1, "Serra de vidro"), choice(2, "Serra azul")];
            assert_eq!(choices[0].refinement(text, &choices), Some("vidro"));
        }
        assert_eq!(terms("serra,serra"), terms("serra serra"));
        assert_eq!(terms("a,b,c,d,f,g").unwrap().len(), MAX_CLUES);
        assert_eq!(terms(&format!("{:252},mar", "sol")), terms("sol mar"));
    }

    #[test]
    fn discovery_clues_refuse_missing_list_words_and_preserve_diagnostics() {
        for text in [
            ",sea",
            "sea,",
            "sea, ,wind",
            "a story about, rain",
            "sol e, lua",
            "a,,b",
        ] {
            assert_eq!(terms(text), Err(ClueProblem::NonLetters), "{text}");
        }
        for (text, reason) in [
            ("sol,ou,lua", ClueProblem::Alternative),
            ("sea,not wind", ClueProblem::Operator),
            ("sea, and", ClueProblem::Conjunction),
            ("a,b,c,d,f,g,h", ClueProblem::WordCount),
            ("sea,2001", ClueProblem::NonLetters),
            ("sea,-wind", ClueProblem::NonLetters),
            ("sea,wind;rain", ClueProblem::NonLetters),
            ("sea or wind,,", ClueProblem::Alternative),
            (&format!("sea,{}", "a".repeat(33)), ClueProblem::WordLength),
            (&format!("{:253},mar", "sol"), ClueProblem::RequestLength),
        ] {
            assert_eq!(terms(text), Err(reason), "{text}");
        }
    }

    #[test]
    fn discovery_clues_are_bounded_and_all_required() {
        assert_eq!(terms("one two three four five and six").unwrap().len(), 6);
        assert_eq!(
            terms("Uma história sobre MARE\u{301}S e Serra"),
            Ok(vec!["mares".into(), "serra".into()])
        );
        assert_eq!(
            terms("a story about BLUE and Wind"),
            Ok(vec!["blue".into(), "wind".into()])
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
            assert!(terms(text).is_err(), "{text}");
        }
    }
}
