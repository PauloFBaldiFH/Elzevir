// SPDX-License-Identifier: GPL-3.0-or-later
//! One public lookup per accepted turn. See docs/specs/interface/contextual-help.md.

use super::{
    Candidate, CatalogReader, InstanceId, MAX_CHOICES, SearchIndex, WorkId, candidates, plain,
    terms,
};

#[derive(Debug, PartialEq, Eq)]
struct Turn {
    clues: String,
    selection: Option<usize>,
}

fn interpret(message: &str, context: &str) -> Option<Turn> {
    if message.chars().count() > 256 || message.chars().any(char::is_control) {
        return None;
    }
    let normalized = plain(message.trim().trim_end_matches('?'));
    let words: Vec<_> = normalized.split_whitespace().collect();
    let selection = match words.as_slice() {
        ["o", "primeiro"] | ["a", "primeira"] | ["the", "first", "one"] => Some(0),
        ["o", "segundo"] | ["a", "segunda"] | ["the", "second", "one"] => Some(1),
        ["o", "terceiro"] | ["a", "terceira"] | ["the", "third", "one"] => Some(2),
        _ => None,
    };
    let clues = if context.is_empty() {
        let query = match words.as_slice() {
            ["tem", "livros", "sobre", rest @ ..]
            | ["procuro", "um", "livro", "sobre", rest @ ..]
            | ["do", "you", "have", "books", "about", rest @ ..]
            | ["find", "books", "about", rest @ ..] => rest,
            _ if selection.is_some() => return None,
            other => other,
        };
        terms(&query.join(" ")).ok()?.join(" ")
    } else {
        // Context is supplied by the tab. Never trust it to bypass the clue grammar.
        let previous = terms(context).ok()?;
        if previous.join(" ") != context {
            return None;
        }
        if selection.is_some() {
            context.to_owned()
        } else {
            let more = match words.as_slice() {
                ["e", "tambem", rest @ ..]
                | ["and", "also", rest @ ..]
                | ["and" | "e", rest @ ..] => rest,
                _ => return None,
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
    Some(Turn { clues, selection })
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
    if previous.len() > MAX_CHOICES || (context.is_empty() && !previous.is_empty()) {
        return Err(ChatError::Invalid);
    }
    let turn = interpret(message, context).ok_or(ChatError::Invalid)?;
    if turn
        .selection
        .is_some_and(|position| position >= previous.len())
    {
        return Err(ChatError::Invalid);
    }
    let mut found = candidates(index, catalog, &turn.clues).map_err(|_| ChatError::Unavailable)?;
    if let Some(position) = turn.selection {
        // Positions are claims to verify, never a way to read a supplied ID.
        if !found
            .iter()
            .map(|c| (c.work, c.instance))
            .eq(previous.iter().copied())
        {
            return Err(ChatError::Changed);
        }
        found = vec![found.into_iter().nth(position).ok_or(ChatError::Changed)?];
    }
    Ok((turn.clues, found))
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
                assert_eq!(choice.selection, Some(1));
                assert_eq!(choice.clues, next.clues);
            }
        }
    }

    #[test]
    fn catalog_chat_never_drops_constraints_or_guesses_context() {
        for (message, context) in [
            ("o segundo", ""),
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
