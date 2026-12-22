// SPDX-License-Identifier: GPL-3.0-or-later
//! The articles a title may begin with, by language, and the title as it files without
//! one (docs/specs/catalog/title-order.md). The only place these words are listed.

/// Languages with a rule for initial articles, by one of their codes.
pub const RULED: [&str; 5] = ["por", "eng", "fra", "spa", "deu"];

/// The articles the suggested call number leaves out, whatever the language of the Work.
/// Numbers were given with this list, so it does not follow [`articles`].
pub(crate) const ANY_LANGUAGE: [&str; 26] = [
    "o", "a", "os", "as", "um", "uma", "uns", "umas", "the", "an", "el", "la", "los", "las", "lo",
    "le", "les", "un", "une", "il", "gli", "der", "die", "das", "ein", "eine",
];

/// The initial articles of `language`, or `None` for a language without a rule here.
#[must_use]
pub fn articles(language: &str) -> Option<&'static [&'static str]> {
    Some(match language {
        "por" | "pt" | "pt-BR" => &["o", "a", "os", "as", "um", "uma", "uns", "umas"],
        "eng" | "en" => &["a", "an", "the"],
        "fra" | "fre" | "fr" => &["l'", "le", "la", "les", "un", "une", "des"],
        "spa" | "es" => &["el", "la", "los", "las", "un", "una", "unos", "unas"],
        "deu" | "ger" | "de" => &["der", "die", "das", "ein", "eine"],
        _ => return None,
    })
}

/// The article `title` starts with, as written, and the title after it.
#[must_use]
pub fn split<'a>(title: &'a str, articles: &[&str]) -> Option<(&'a str, &'a str)> {
    if articles.contains(&"l'")
        && let Some((start, rest)) = title.split_once(['\'', '’'])
        && start.eq_ignore_ascii_case("l")
    {
        return Some((start, rest.trim_start()));
    }
    title
        .split_once(char::is_whitespace)
        .filter(|(first, _)| articles.contains(&first.to_lowercase().as_str()))
        .map(|(first, rest)| (first, rest.trim_start()))
}

/// `title` from the first character that counts when titles are put in order
/// (title-order.md, items 2 to 7).
///
/// `nonsort` is how many characters somebody said to ignore, `0` for none; `None` when
/// nobody did, and then the articles of the first of `languages` that has a list decide. A
/// count that ends inside a word, or that leaves nothing of the title, is nobody's word.
#[must_use]
pub fn filed<'a, L: AsRef<str>>(title: &'a str, nonsort: Option<u8>, languages: &[L]) -> &'a str {
    if let Some(count) = nonsort
        && let Some(rest) = after_count(title, count)
    {
        return rest;
    }
    languages
        .iter()
        .find_map(|language| articles(&language.as_ref().to_ascii_lowercase()))
        .and_then(|articles| after_article(title, articles))
        .unwrap_or(title)
}

/// How many characters of `title` do not count when titles are put in order, read as
/// [`filed`] reads them; `None` when every one of them counts.
#[must_use]
pub fn skipped<L: AsRef<str>>(title: &str, nonsort: Option<u8>, languages: &[L]) -> Option<u8> {
    let before = title.strip_suffix(filed(title, nonsort, languages))?;
    u8::try_from(before.chars().count())
        .ok()
        .filter(|count| *count > 0)
}

/// Where the order of `title` can start: at each of its first words, up to `limit`, as how
/// many characters come before it and the title from there (title-order.md, item 17).
#[must_use]
pub fn starts(title: &str, limit: usize) -> Vec<(u8, &str)> {
    let mut found: Vec<(u8, &str)> = Vec::new();
    for count in 0..=u8::MAX {
        if found.len() == limit {
            break;
        }
        let Some(rest) = after_count(title, count) else {
            continue;
        };
        // A quote before a word starts no other word.
        let word = |text: &str| text.trim_start_matches(|c| OPENING.contains(c)).len();
        if found
            .last()
            .is_none_or(|(_, last)| word(last) != word(rest))
        {
            found.push((count, rest));
        }
    }
    found
}

/// Whether the order of `title` can start after `count` characters: at a word of it.
#[must_use]
pub fn is_start(title: &str, count: u8) -> bool {
    after_count(title, count).is_some()
}

/// The title after `count` characters, when they end where a word begins.
fn after_count(title: &str, count: u8) -> Option<&str> {
    if count == 0 {
        return Some(title);
    }
    let (at, _) = title.char_indices().nth(usize::from(count))?;
    let (before, rest) = title.split_at_checked(at)?;
    let ends_a_word = !before.ends_with(char::is_alphanumeric);
    // An opening quote or bracket may stand between the article and the word.
    let begins_one = rest
        .chars()
        .find(|c| !OPENING.contains(*c))
        .is_some_and(char::is_alphanumeric);
    (ends_a_word && begins_one).then_some(rest)
}

/// Quotes and brackets that may open a title or a word of it.
const OPENING: &str = "\"'“”‘’«„[(¿¡";

/// The title after its initial article, looking past the quotes and brackets around it.
fn after_article<'a>(title: &'a str, articles: &[&str]) -> Option<&'a str> {
    let title = title.trim_start_matches(|c: char| c.is_whitespace() || OPENING.contains(c));
    // `[O] cortiço`: the cataloguer supplied the article.
    let supplied = title
        .split_once(']')
        .filter(|(first, _)| articles.contains(&first.to_lowercase().as_str()))
        .map(|(_, rest)| rest.trim_start());
    supplied
        .or_else(|| split(title, articles).map(|(_, rest)| rest))
        .filter(|rest| rest.contains(char::is_alphanumeric))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn by_language<'a>(title: &'a str, language: &str) -> &'a str {
        filed(title, None, &[language])
    }

    #[test]
    fn the_articles_of_the_language_do_not_count() {
        for (language, title, files) in [
            ("por", "O cortiço", "cortiço"),
            ("por", "As aves", "aves"),
            ("Por", "UMA vida", "vida"),
            ("eng", "The garden", "garden"),
            ("spa", "El jardín", "jardín"),
            ("fre", "L'été", "été"),
            ("fra", "L’été", "été"),
            ("ger", "Das Boot", "Boot"),
            // Another language's article is a word.
            ("eng", "O pioneers!", "O pioneers!"),
            ("por", "The garden", "The garden"),
            ("ita", "Il nome della rosa", "Il nome della rosa"),
            // Part of a longer word, or of a list of letters.
            ("por", "Aves", "Aves"),
            ("eng", "A, B, C", "A, B, C"),
            ("eng", "A-Z of gardens", "A-Z of gardens"),
        ] {
            assert_eq!(by_language(title, language), files, "{language}: {title}");
        }
    }

    #[test]
    fn the_order_can_start_at_each_of_the_first_words() {
        assert_eq!(
            starts("“O cortiço” e outras histórias", 4),
            [
                (0, "“O cortiço” e outras histórias"),
                (3, "cortiço” e outras histórias"),
                (12, "e outras histórias"),
                (14, "outras histórias"),
            ]
        );
        assert_eq!(starts("L'été", 4), [(0, "L'été"), (2, "été")]);
        assert_eq!(starts("Hamlet", 4), [(0, "Hamlet")]);
        assert!(is_start("O cortiço", 2) && !is_start("O cortiço", 3));
        assert!(!is_start("O", 1) && !is_start("O", 200));
    }

    #[test]
    fn quotes_and_brackets_do_not_hide_the_article() {
        for title in ["“O cortiço”", "[O] cortiço", "[O cortiço]", "  O  cortiço"] {
            assert!(by_language(title, "por").starts_with("cortiço"), "{title}");
        }
    }

    #[test]
    fn a_title_that_is_only_an_article_keeps_it() {
        for title in ["O", "The", "A ...", "[O]", ""] {
            assert_eq!(filed(title, None, &["por", "eng"]), title);
            assert_eq!(filed(title, Some(2), &["eng"]), title);
        }
    }

    #[test]
    fn the_first_language_with_a_list_decides() {
        assert_eq!(filed("A garden", None, &["ita", "eng"]), "garden");
        assert_eq!(filed("The garden", None, &["por", "eng"]), "The garden");
        assert_eq!(filed::<&str>("The garden", None, &[]), "The garden");
    }

    #[test]
    fn what_somebody_said_comes_first() {
        assert_eq!(
            filed("Il nome della rosa", Some(3), &["ita"]),
            "nome della rosa"
        );
        // "A" is a letter here, and the cataloguer said so.
        assert_eq!(filed("A to Z", Some(0), &["eng"]), "A to Z");
        assert_eq!(filed("L'été", Some(2), &["eng"]), "été");
        assert_eq!(filed("The “garden”", Some(4), &["eng"]), "“garden”");
    }

    #[test]
    fn a_count_that_cannot_be_is_not_used() {
        for (title, count, files) in [
            // Inside a word.
            ("Seminário de crédito", 3, "Seminário de crédito"),
            ("O cortiço", 3, "cortiço"),
            // As long as the title, or longer.
            ("O cortiço", 9, "cortiço"),
            ("Ar", 9, "Ar"),
            // Before the space.
            ("O cortiço", 1, "cortiço"),
        ] {
            assert_eq!(
                filed(title, Some(count), &["por"]),
                files,
                "{title} {count}"
            );
        }
    }

    #[test]
    fn what_was_skipped_is_a_count_that_can_be_said_again() {
        for (title, language, count) in [
            ("O cortiço", "por", Some(2)),
            ("“O cortiço”", "por", Some(3)),
            ("[O] cortiço", "por", Some(4)),
            ("L'été", "fra", Some(2)),
            ("Cortiço", "por", None),
            ("O pioneers!", "eng", None),
            ("", "por", None),
        ] {
            let skipped = skipped(title, None, &[language]);
            assert_eq!(skipped, count, "{title}");
            assert_eq!(
                filed::<&str>(title, skipped, &[]),
                by_language(title, language),
                "{title}"
            );
        }
    }

    #[test]
    fn every_language_with_a_rule_has_a_list() {
        assert!(RULED.iter().all(|language| articles(language).is_some()));
    }
}
