// SPDX-License-Identifier: GPL-3.0-or-later
//! One public lookup per accepted turn. See docs/specs/interface/contextual-help.md.

use super::terms;

#[derive(Debug, PartialEq, Eq)]
struct Turn {
    clues: String,
    selection: Option<usize>,
}

fn interpret(message: &str, _context: &str) -> Option<Turn> {
    Some(Turn {
        clues: terms(message).ok()?.join(" "),
        selection: None,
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
