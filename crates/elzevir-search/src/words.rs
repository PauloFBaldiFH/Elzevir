// SPDX-License-Identifier: GPL-3.0-or-later
//! How every index of the search splits text into words
//! (docs/specs/catalog/search.md, item 2a).

use std::borrow::Cow;

use tantivy::tokenizer::{SimpleTokenStream, SimpleTokenizer, Tokenizer};
use unicode_normalization::char::is_combining_mark;
use unicode_normalization::{UnicodeNormalization, is_nfc};

/// `text` with each accent in one character with its letter, whichever way it came: `ã` may
/// be one character, or an `a` followed by a tilde, which look the same and which the old
/// character sets of libraries write apart. An accent that no single character has with its
/// letter goes away, as the index keeps no accents. Signs that are letters by themselves, such as
/// the vowels of Devanagari, stay.
pub(crate) fn joined(text: &str) -> Cow<'_, str> {
    let apart = |c: char| is_combining_mark(c) && !c.is_alphanumeric();
    if text.is_ascii() || (is_nfc(text) && !text.contains(apart)) {
        return Cow::Borrowed(text);
    }
    Cow::Owned(text.nfc().filter(|c| !apart(*c)).collect())
}

/// Tantivy's plain tokenizer, over the [`joined`] text: alone it cuts a word at an accent
/// that is apart from its letter, and `educação` becomes four words.
#[derive(Clone, Default)]
pub(crate) struct Words {
    words: SimpleTokenizer,
    text: String,
}

impl Tokenizer for Words {
    type TokenStream<'a> = SimpleTokenStream<'a>;

    fn token_stream<'a>(&'a mut self, text: &'a str) -> SimpleTokenStream<'a> {
        match joined(text) {
            Cow::Borrowed(text) => self.words.token_stream(text),
            Cow::Owned(joined) => {
                self.text = joined;
                self.words.token_stream(&self.text)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use tantivy::tokenizer::TokenStream as _;

    use super::*;

    fn words(text: &str) -> Vec<String> {
        let mut tokenizer = Words::default();
        let mut stream = tokenizer.token_stream(text);
        let mut found = Vec::new();
        while let Some(token) = stream.next() {
            found.push(token.text.clone());
        }
        found
    }

    #[test]
    fn accents_apart_and_together_give_the_same_words() {
        for text in [
            "Educação ambiental: coração",
            "Antônio Gonçalves Araújo",
            "Čapek, Karel",
            "Tiếng Việt",
        ] {
            let apart: String = text.nfd().collect();
            assert_ne!(apart, text);
            assert_eq!(words(&apart), words(text), "{text}");
        }
    }

    #[test]
    fn an_accent_with_no_letter_of_its_own_does_not_cut_the_word() {
        // Guarani writes a `g` with a tilde, which no single character has.
        assert_eq!(words("g\u{303}uahe\u{303}"), ["guahẽ"]);
        assert_eq!(words("हिन्दी").concat().chars().count(), 5);
        assert!(matches!(joined("São Tomé"), Cow::Borrowed(_)));
    }
}
