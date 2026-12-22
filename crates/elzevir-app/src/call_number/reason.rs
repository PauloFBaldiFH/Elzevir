// SPDX-License-Identifier: GPL-3.0-or-later
//! Why a preview filed the entry and the title the way it did (CN-08). The reasons are
//! facts of one preview for a person to check, never stored and never a new rule.

/// Where the entry comes from.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EntrySource {
    /// The contribution recorded as the Work's main entry.
    Main,
    /// The title, because the Work has no main entry.
    NoMain,
    /// The title, because the profile always enters by title.
    ProfileTitle,
    /// The title, chosen for this preview.
    ChosenTitle,
    /// A saved contributor, chosen for this preview.
    ChosenAgent,
    /// Filing text typed for this preview.
    Local,
}

/// How much of the chosen heading was filed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Form {
    /// The whole heading.
    Whole,
    /// The first structured name element.
    Element,
    /// The whole heading, since it has no structured elements to stop at.
    Unstructured,
    /// The part before the first comma.
    Surname,
    /// The first word only.
    FirstWord,
}

/// What happened to a possible article at the start of the title.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Article {
    /// Left out, by the rule of the recorded language.
    Skipped(String),
    /// Counted as a word: it is an article in some language, but the record has no
    /// language with an article rule.
    Unsure(String),
}

/// The title that filed in place of the Instance's.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TitleUsed {
    /// The uniform title of the Work's Hub.
    Uniform(String),
    /// The Work's own preferred title, because the Work has no uniform title.
    Work(String),
    /// The title as it is read, typed for this preview.
    Typed(String),
}

/// Everything a person needs to check one entry.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Reasons {
    /// Where the entry comes from.
    pub source: EntrySource,
    /// How much of the heading was filed; absent for a title or typed text.
    pub form: Option<Form>,
    /// The title's first word, when the title took part and the word matters.
    pub article: Option<Article>,
    /// The title used, when it took part and is not the Instance's.
    pub title: Option<TitleUsed>,
}

/// Languages with a rule for initial articles, by one of their codes.
const RULED: [&str; 5] = ["por", "eng", "fra", "spa", "deu"];

/// Why a heading or title gives no safe entry. Each one needs a person's decision, so a
/// preview never guesses past it.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum EntryIssue {
    /// The contributor chosen for the preview is not in the saved record.
    #[error("the chosen contributor is no longer in the record")]
    Gone,
    /// More than one contribution is the main entry, or has the chosen heading.
    #[error("more than one contributor fits")]
    Several,
    /// The local heading is empty, too long or has control characters.
    #[error("the local heading is empty or too long")]
    Local,
    /// The typed title is empty, too long or has control characters.
    #[error("the typed title is empty or too long")]
    TypedTitle,
    /// The recorded name elements leave no first element.
    #[error("the name elements of the heading give no filing text")]
    Heading,
    /// The uniform title of the Work's Hub could not be read.
    #[error("the uniform title could not be read")]
    Uniform,
    /// The filing text starts with a digit, a symbol or another script.
    #[error("{0:?} does not start with a letter from A to Z")]
    NoLetter(String),
    /// The table has no entry for the initial of the filing text.
    #[error("the table has no entry for the initial of {0:?}")]
    NoRow(String),
    /// The title gives no letter for the title mark.
    #[error("{0:?} gives no title mark")]
    NoMark(String),
}

/// The initial articles of `language`, or `None` for a language without a rule here.
fn articles(language: &str) -> Option<&'static [&'static str]> {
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
fn split<'a>(title: &'a str, articles: &[&str]) -> Option<(&'a str, &'a str)> {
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

/// The title as it files, without an initial article of its recorded language, and what
/// to say about its first word.
pub(super) fn filed_title<'a>(
    title: &'a str,
    language: Option<&str>,
) -> (&'a str, Option<Article>) {
    let title = title.trim_start_matches(|c: char| c.is_whitespace() || "“‘«\"".contains(c));
    if let Some(articles) = language.and_then(articles) {
        return match split(title, articles) {
            Some((article, rest)) => (rest, Some(Article::Skipped(article.to_owned()))),
            None => (title, None),
        };
    }
    let doubt = RULED
        .iter()
        .find_map(|language| split(title, articles(language)?));
    (
        title,
        doubt.map(|(article, _)| Article::Unsure(article.to_owned())),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_article_is_skipped_by_the_recorded_language_only() {
        let skipped = |word: &str| Some(Article::Skipped(word.into()));
        let unsure = |word: &str| Some(Article::Unsure(word.into()));
        for (title, language, filed, article) in [
            ("O livro", Some("por"), "livro", skipped("O")),
            ("“A casa", Some("pt-BR"), "casa", skipped("A")),
            ("L’amour", Some("fre"), "amour", skipped("L")),
            ("Die Hard", Some("eng"), "Die Hard", None),
            ("Die Welt", Some("ger"), "Welt", skipped("Die")),
            // One word alone is the title, never an article.
            ("As", Some("por"), "As", None),
            // Without a language rule the word is counted, and a person is told.
            ("O livro", None, "O livro", unsure("O")),
            ("The book", Some("lat"), "The book", unsure("The")),
            ("L'amour", None, "L'amour", unsure("L")),
            ("Dom Casmurro", None, "Dom Casmurro", None),
            ("1984", None, "1984", None),
        ] {
            assert_eq!(filed_title(title, language), (filed, article), "{title}");
        }
    }
}
