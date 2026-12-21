// SPDX-License-Identifier: GPL-3.0-or-later
//! One public lookup per accepted turn. See docs/specs/interface/contextual-help.md.

use super::{
    Candidate, CatalogReader, InstanceId, InstanceView, MAX_CHOICES, SearchIndex, WorkId, plain,
    terms, verified,
};

#[derive(Debug, PartialEq, Eq)]
struct Turn {
    clues: String,
    action: Action,
}

#[derive(Debug, PartialEq, Eq)]
enum Action {
    Search,
    Select(usize),
    Describe(&'static [Detail]),
}

/// Public catalog fields available for a selected edition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detail {
    /// Recorded summary of the Work.
    Summary,
    /// Public subject headings in display order.
    Subjects,
    /// Publisher of this Instance.
    Publisher,
    /// Publication date as recorded, without interpretation.
    Date,
}

impl Detail {
    fn value(self, view: &InstanceView) -> Option<String> {
        match self {
            Self::Summary => excerpt(view.summary.as_deref()?.chars(), 480),
            Self::Publisher => excerpt(view.publisher.as_deref()?.chars(), 160),
            Self::Date => excerpt(view.date.as_deref()?.chars(), 160),
            Self::Subjects => {
                let headings = view
                    .subjects
                    .iter()
                    .map(|(_, s)| s.trim())
                    .filter(|s| !s.is_empty());
                excerpt(
                    headings.enumerate().flat_map(|(i, heading)| {
                        let separator = if i == 0 { "" } else { " · " };
                        separator.chars().chain(heading.chars())
                    }),
                    160,
                )
            }
        }
    }
}

fn excerpt(mut chars: impl Iterator<Item = char>, limit: usize) -> Option<String> {
    let mut text: String = chars.by_ref().take(limit).collect();
    if chars.next().is_some() {
        text.push('…');
    }
    (!text.trim().is_empty()).then_some(text)
}

/// Latest verified results. A missing field is distinct from a failed lookup.
#[derive(Debug)]
pub struct Answer {
    /// Normalized words for the next turn.
    pub context: String,
    /// The current public shortlist or one selected edition.
    pub choices: Vec<Candidate>,
    /// Requested fields only, in display order.
    pub details: Vec<(Detail, Option<String>)>,
}

fn interpret(message: &str, context: &str) -> Option<Turn> {
    if message.chars().count() > 256 || message.chars().any(char::is_control) {
        return None;
    }
    let normalized = plain(message.trim().trim_end_matches('?'));
    let words: Vec<_> = normalized.split_whitespace().collect();
    let action = match words.as_slice() {
        ["o", "primeiro"] | ["a", "primeira"] | ["the", "first", "one"] => Action::Select(0),
        ["o", "segundo"] | ["a", "segunda"] | ["the", "second", "one"] => Action::Select(1),
        ["o", "terceiro"] | ["a", "terceira"] | ["the", "third", "one"] => Action::Select(2),
        ["tell", "me", "more"] | ["fale", "mais"] => Action::Describe(&[
            Detail::Summary,
            Detail::Subjects,
            Detail::Publisher,
            Detail::Date,
        ]),
        ["what", "is", "the", "summary"] | ["qual", "e", "o", "resumo"] => {
            Action::Describe(&[Detail::Summary])
        }
        ["what", "are", "the", "subjects"] | ["quais", "sao", "os", "assuntos"] => {
            Action::Describe(&[Detail::Subjects])
        }
        ["who", "published", "it"] | ["quem", "publicou"] => Action::Describe(&[Detail::Publisher]),
        ["when", "was", "it", "published"] | ["quando", "foi", "publicado" | "publicada"] => {
            Action::Describe(&[Detail::Date])
        }
        _ => Action::Search,
    };
    let clues = if context.is_empty() {
        let query = match words.as_slice() {
            ["tem", "livros", "sobre", rest @ ..]
            | ["procuro", "um", "livro", "sobre", rest @ ..]
            | ["do", "you", "have", "books", "about", rest @ ..]
            | ["find", "books", "about", rest @ ..] => rest,
            _ if action != Action::Search => return None,
            other => other,
        };
        terms(&query.join(" ")).ok()?.join(" ")
    } else {
        // Context is supplied by the tab. Never trust it to bypass the clue grammar.
        let previous = terms(context).ok()?;
        if previous.join(" ") != context {
            return None;
        }
        if action != Action::Search {
            context.to_owned()
        } else {
            let (["e", "tambem", more @ ..]
            | ["and", "also", more @ ..]
            | ["and" | "e", more @ ..]) = words.as_slice()
            else {
                return None;
            };
            let extra = terms(&more.join(" ")).ok()?;
            if extra.iter().any(|word| previous.contains(word)) {
                return None;
            }
            terms(&format!("{context} {}", extra.join(" ")))
                .ok()?
                .join(" ")
        }
    };
    Some(Turn { clues, action })
}

/// A failed turn never supplies partial matches.
#[derive(Debug, thiserror::Error)]
pub enum ChatError {
    /// Missing or unsupported clues or position.
    #[error("invalid catalog turn")]
    Invalid,
    /// The public result list no longer supports this reference.
    #[error("catalog choices changed")]
    Changed,
    /// A catalog or index read failed.
    #[error("catalog unavailable")]
    Unavailable,
}

/// Resolve a question or continuation against today's visible catalog.
/// Returns the normalized clues and up to three verified Works.
///
/// # Errors
/// Rejects invalid messages, stale references and incomplete reads.
pub fn reply(
    index: &dyn SearchIndex,
    catalog: &dyn CatalogReader,
    message: &str,
    context: &str,
    previous: &[(WorkId, InstanceId)],
) -> Result<(String, Vec<Candidate>), ChatError> {
    let answer = respond(index, catalog, message, context, previous)?;
    Ok((answer.context, answer.choices))
}

/// Resolve one turn including requested fields from the current public edition.
///
/// # Errors
/// Refuses missing context, changed references and incomplete reads.
pub fn respond(
    index: &dyn SearchIndex,
    catalog: &dyn CatalogReader,
    message: &str,
    context: &str,
    previous: &[(WorkId, InstanceId)],
) -> Result<Answer, ChatError> {
    if previous.len() > MAX_CHOICES || (context.is_empty() && !previous.is_empty()) {
        return Err(ChatError::Invalid);
    }
    let turn = interpret(message, context).ok_or(ChatError::Invalid)?;
    let mut details = Vec::new();
    let position = match turn.action {
        Action::Select(i) if i >= previous.len() => return Err(ChatError::Invalid),
        Action::Describe(_) if previous.is_empty() => return Err(ChatError::Invalid),
        Action::Select(i) => Some(i),
        _ => None,
    };
    let mut choices = verified(index, catalog, &turn.clues, |view| {
        if let Action::Describe(fields) = turn.action
            && previous == [(view.work, view.id)]
        {
            details.extend(fields.iter().map(|&field| (field, field.value(view))));
        }
    })
    .map_err(|_| ChatError::Unavailable)?;

    // A selection collapses the list to one pair. Its position can change,
    // but no other edition can stand in for it, even for the same Work.
    if matches!(turn.action, Action::Describe(_)) && previous.len() == 1 {
        choices.retain(|c| (c.work, c.instance) == previous[0]);
        if choices.is_empty() {
            return Err(ChatError::Changed);
        }
    } else if turn.action != Action::Search {
        if !choices
            .iter()
            .map(|c| (c.work, c.instance))
            .eq(previous.iter().copied())
        {
            return Err(ChatError::Changed);
        }
        if let Some(i) = position {
            choices = vec![choices.swap_remove(i)];
        }
    }
    Ok(Answer {
        context: turn.clues,
        choices,
        details,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_chat_builds_one_public_query_across_turns() {
        for ask in [
            "Tem livros sobre inverno?",
            "Do you have books about inverno?",
            "inverno",
        ] {
            let first = interpret(ask, "").unwrap();
            assert_eq!(first.clues, "inverno");
            let next = interpret("E também água?", &first.clues).unwrap();
            assert_eq!(next.clues, "inverno agua");
            assert_eq!(
                interpret("and water", "winter").unwrap().clues,
                "winter water"
            );
            for reply in ["o segundo", "a segunda?", "the second one"] {
                let choice = interpret(reply, &next.clues).unwrap();
                assert_eq!(choice.action, Action::Select(1));
                assert_eq!(choice.clues, next.clues);
            }
        }
    }

    #[test]
    fn catalog_chat_excerpts_mark_only_actual_truncation() {
        assert_eq!(excerpt("  ".chars(), 160), None);
        assert_eq!(excerpt("雪à".chars(), 2).as_deref(), Some("雪à"));
        assert_eq!(excerpt("雪à!".chars(), 2).as_deref(), Some("雪à…"));
    }

    #[test]
    fn catalog_chat_never_drops_constraints_or_guesses_context() {
        for (message, context) in [
            ("o segundo", ""),
            ("Fale mais", ""),
            ("Who published it?", ""),
            ("Fale mais 2", "winter"),
            ("Fale mais", "winter OR wind"),
            ("and wind", ""),
            ("o quarto", "vento"),
            ("e chuva", "mar ou sol"),
            ("e noite", "a b c d f g"),
            ("e vento", "vento"),
            ("e sem chuva", "vento"),
            ("e", "vento"),
            ("e chuva\n", "vento"),
            ("find <script>", ""),
            ("e 2020", "vento"),
            ("e frio", "vento  chuva"),
            ("ou sol", "vento"),
            ("wind", "winter"),
        ] {
            assert_eq!(interpret(message, context), None, "{message} / {context}");
        }
        assert!(interpret(&format!("{}wind", " ".repeat(256)), "").is_none());
    }
}
