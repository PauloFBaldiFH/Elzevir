// SPDX-License-Identifier: GPL-3.0-or-later
//! What a public record tells the programs that read it: search engines, the previews of a
//! shared link and reference managers (docs/specs/opac/found-by-search-engines.md, items 1
//! to 9), all from the same view of the Instance that the page shows.

use elzevir_domain::catalog::{AgentKind, IdentifierKind, SubjectKind};
use serde_json::{Map, Value, json};

use crate::catalog::{Contributor, InstanceView};
use crate::material::ContentKind;

/// The most characters of a description (item 5): what a search engine shows of it.
const MAX_DESCRIPTION: usize = 160;

/// The description of `instance` in the words of `schema.org`, as JSON-LD without the
/// addresses, which depend on how the library is reached (items 1 to 4).
#[must_use]
pub fn schema_org(instance: &InstanceView) -> Map<String, Value> {
    let kind = kind(instance);
    let mut said = Map::new();
    let mut say = |name: &str, value: Value| {
        said.insert(name.to_owned(), value);
    };
    say("@context", json!("https://schema.org"));
    say("@type", json!(kind));
    say("name", json!(instance.title));
    if !instance.other_titles.is_empty() {
        say("alternateName", json!(instance.other_titles));
    }
    let agents: Vec<Value> = instance
        .contributors
        .iter()
        .map(|Contributor { kind, name, .. }| {
            let class = match kind {
                AgentKind::Person | AgentKind::Family => "Person",
                AgentKind::Organization | AgentKind::Meeting => "Organization",
            };
            json!({"@type": class, "name": name})
        })
        .collect();
    // The first contributor is the main one; the page does not say what each other did.
    if let Some((author, others)) = agents.split_first() {
        say("author", author.clone());
        if !others.is_empty() {
            say("contributor", json!(others));
        }
    }
    if let Some(publisher) = &instance.publisher {
        say(
            "publisher",
            json!({"@type": "Organization", "name": publisher}),
        );
    }
    if let Some(year) = instance.date.as_deref().and_then(year) {
        say("datePublished", json!(year));
    }
    if let Some(edition) = instance.edition.as_ref().filter(|_| kind == "Book") {
        say("bookEdition", json!(edition));
    }
    let numbers = |wanted: IdentifierKind| -> Vec<&str> {
        (instance.identifiers.iter())
            .filter(|(kind, _)| *kind == wanted)
            .map(|(_, number)| number.as_str())
            .collect()
    };
    let of_books = numbers(IdentifierKind::Isbn);
    if kind == "Book" && !of_books.is_empty() {
        say("isbn", json!(of_books));
    }
    let of_serials = numbers(IdentifierKind::Issn);
    if kind == "Periodical" && !of_serials.is_empty() {
        say("issn", json!(of_serials));
    }
    let languages: Vec<&str> = (instance.languages.iter())
        .filter_map(|code| language_tag(code))
        .collect();
    if !languages.is_empty() {
        say("inLanguage", json!(languages));
    }
    if !instance.genres.is_empty() {
        say("genre", json!(instance.genres));
    }
    if !instance.subjects.is_empty() {
        let about: Vec<Value> = (instance.subjects.iter())
            .map(|(kind, term)| {
                let class = match kind {
                    SubjectKind::Person => "Person",
                    SubjectKind::Organization => "Organization",
                    SubjectKind::Place => "Place",
                    _ => "Thing",
                };
                json!({"@type": class, "name": term})
            })
            .collect();
        say("about", json!(about));
    }
    if let Some(series) = instance.series_titles.first().or(instance.series.as_ref()) {
        say(
            "isPartOf",
            json!({"@type": "CreativeWorkSeries", "name": series}),
        );
    }
    if let Some(summary) = &instance.summary {
        say("description", json!(summary));
    }
    said
}

/// The class of `schema.org` of what `instance` holds (item 2). What no class says well is
/// a work, never a wrong class.
fn kind(instance: &InstanceView) -> &'static str {
    match instance.material.content {
        Some(ContentKind::Text | ContentKind::Tactile) => "Book",
        Some(ContentKind::Serial) => "Periodical",
        Some(ContentKind::NotatedMusic) => "SheetMusic",
        Some(ContentKind::MovingImage) => "Movie",
        Some(ContentKind::StillImage) => "VisualArtwork",
        Some(ContentKind::Cartography) => "Map",
        Some(ContentKind::Dataset) => "Dataset",
        _ => "CreativeWork",
    }
}

/// The first year written in a date of publication: `2009` in `c2009.` and `[2009?]`.
fn year(date: &str) -> Option<&str> {
    date.split(|c: char| !c.is_ascii_digit())
        .find(|digits| digits.len() == 4)
}

/// The tag a web page uses for a language of the catalog, for the languages most libraries
/// hold; any other is left out rather than told wrong.
fn language_tag(code: &str) -> Option<&'static str> {
    Some(match code {
        "por" => "pt",
        "eng" => "en",
        "spa" => "es",
        "fre" => "fr",
        "ger" => "de",
        "ita" => "it",
        "lat" => "la",
        "jpn" => "ja",
        "chi" => "zh",
        "rus" => "ru",
        "ara" => "ar",
        "heb" => "he",
        "dut" => "nl",
        "gre" => "el",
        "pol" => "pl",
        "cat" => "ca",
        "glg" => "gl",
        "grn" => "gn",
        _ => return None,
    })
}

/// One or two sentences about `instance`, for whoever sees a link to it: its first
/// contributor, its publication, and its summary up to [`MAX_DESCRIPTION`] characters
/// (item 5).
#[must_use]
pub fn description(instance: &InstanceView) -> String {
    let publication = [&instance.publisher, &instance.date]
        .into_iter()
        .flatten()
        .map(|part| part.trim_end_matches(['.', ',', ' ']))
        .collect::<Vec<_>>()
        .join(", ");
    let author = instance.contributors.first().map(|main| main.name.clone());
    let said = [author, Some(publication), instance.summary.clone()]
        .into_iter()
        .flatten()
        .map(|part| part.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|part| !part.is_empty())
        .map(|part| {
            if part.ends_with(['.', '!', '?']) {
                part
            } else {
                format!("{part}.")
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    shortened(&said)
}

/// `text` up to [`MAX_DESCRIPTION`] characters, cut between words.
fn shortened(text: &str) -> String {
    if text.chars().count() <= MAX_DESCRIPTION {
        return text.to_owned();
    }
    let mut kept = String::new();
    let mut length = 0;
    for word in text.split(' ') {
        // The space before the word, and the sign of what was cut.
        let more = word.chars().count() + 1;
        if length + more >= MAX_DESCRIPTION {
            break;
        }
        if !kept.is_empty() {
            kept.push(' ');
        }
        kept.push_str(word);
        length += more;
    }
    if kept.is_empty() {
        kept = text.chars().take(MAX_DESCRIPTION - 1).collect();
    }
    format!("{}…", kept.trim_end_matches([',', ';', ':', '.', ' ']))
}

/// The keys and values of a book or serial for a reference manager (item 7), as `COinS`
/// (`OpenURL`, ANSI/NISO Z39.88) names them. The page puts them in one attribute.
#[must_use]
pub fn coins(cited: &Cited<'_>) -> Vec<(&'static str, String)> {
    let mut keys = vec![
        ("ctx_ver", "Z39.88-2004".to_owned()),
        ("rft_val_fmt", "info:ofi/fmt:kev:mtx:book".to_owned()),
        ("rft.genre", "book".to_owned()),
        ("rft.btitle", cited.title.to_owned()),
    ];
    if cited.serial {
        keys = vec![
            ("ctx_ver", "Z39.88-2004".to_owned()),
            ("rft_val_fmt", "info:ofi/fmt:kev:mtx:journal".to_owned()),
            ("rft.genre", "journal".to_owned()),
            ("rft.jtitle", cited.title.to_owned()),
        ];
    }
    let mut add = |key, value: Option<&str>| {
        keys.extend(value.map(|value| (key, value.to_owned())));
    };
    add("rft.au", cited.author);
    add("rft.date", cited.date.and_then(year));
    add("rft.pub", cited.publisher);
    add("rft.place", cited.place);
    add("rft.isbn", cited.isbn);
    add("rft.issn", cited.issn);
    keys
}

/// What [`coins`] says of one title.
#[derive(Debug, Clone, Copy, Default)]
pub struct Cited<'a> {
    /// Whether it is a serial.
    pub serial: bool,
    /// Its title.
    pub title: &'a str,
    /// Its first contributor.
    pub author: Option<&'a str>,
    /// Its date of publication, as recorded.
    pub date: Option<&'a str>,
    /// Its publisher.
    pub publisher: Option<&'a str>,
    /// Its place of publication.
    pub place: Option<&'a str>,
    /// Its first ISBN.
    pub isbn: Option<&'a str>,
    /// Its first ISSN.
    pub issn: Option<&'a str>,
}

impl<'a> Cited<'a> {
    /// What the page of `instance` says of it.
    #[must_use]
    pub fn of(instance: &'a InstanceView) -> Self {
        let number = |wanted: IdentifierKind| {
            (instance.identifiers.iter())
                .find(|(kind, _)| *kind == wanted)
                .map(|(_, number)| number.as_str())
        };
        Self {
            serial: instance.material.content == Some(ContentKind::Serial),
            title: &instance.title,
            author: (instance.contributors.first()).map(|main| main.name.as_str()),
            date: instance.date.as_deref(),
            publisher: instance.publisher.as_deref(),
            place: instance.place.as_deref(),
            isbn: number(IdentifierKind::Isbn),
            issn: number(IdentifierKind::Issn),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::material::Material;

    fn of(content: ContentKind) -> InstanceView {
        let mut view = crate::catalog::tests_support::plain_instance();
        view.material = Material {
            content: Some(content),
            carrier: None,
        };
        view.title = "Livro de teste: um exemplo".to_owned();
        view.contributors = vec![
            Contributor::new(AgentKind::Person, "Fictícia, Autora".to_owned()),
            Contributor::new(AgentKind::Organization, "Editora Exemplo".to_owned()),
        ];
        view.publisher = Some("Editora Exemplo".to_owned());
        view.place = Some("Cidade".to_owned());
        view.date = Some("[2009?]".to_owned());
        view.identifiers = vec![
            (IdentifierKind::Isbn, "9788535914849".to_owned()),
            (IdentifierKind::Issn, "0034-723X".to_owned()),
        ];
        view.languages = vec!["por".to_owned(), "zzz".to_owned()];
        view.subjects = vec![
            (SubjectKind::Topic, "Democracia".to_owned()),
            (SubjectKind::Place, "Paraná".to_owned()),
        ];
        view
    }

    #[test]
    fn a_book_is_described_in_the_words_of_schema_org() {
        assert_eq!(
            Value::Object(schema_org(&of(ContentKind::Text))),
            json!({
                "@context": "https://schema.org",
                "@type": "Book",
                "name": "Livro de teste: um exemplo",
                "author": {"@type": "Person", "name": "Fictícia, Autora"},
                "contributor": [{"@type": "Organization", "name": "Editora Exemplo"}],
                "publisher": {"@type": "Organization", "name": "Editora Exemplo"},
                "datePublished": "2009",
                "isbn": ["9788535914849"],
                "inLanguage": ["pt"],
                "about": [
                    {"@type": "Thing", "name": "Democracia"},
                    {"@type": "Place", "name": "Paraná"},
                ],
            })
        );
    }

    #[test]
    fn a_serial_gives_its_issn_and_what_has_no_class_is_a_work() {
        let serial = schema_org(&of(ContentKind::Serial));
        assert_eq!(serial["@type"], "Periodical");
        assert_eq!(serial["issn"], json!(["0034-723X"]));
        assert!(!serial.contains_key("isbn"));
        let toy = schema_org(&of(ContentKind::Object));
        assert_eq!(toy["@type"], "CreativeWork");
        let mut bare = crate::catalog::tests_support::plain_instance();
        bare.title = "Só o título".to_owned();
        assert_eq!(
            Value::Object(schema_org(&bare)),
            json!({
                "@context": "https://schema.org",
                "@type": "CreativeWork",
                "name": "Só o título",
            })
        );
        assert_eq!(description(&bare), "");
    }

    #[test]
    fn the_description_is_cut_between_words() {
        let mut book = of(ContentKind::Text);
        assert_eq!(
            description(&book),
            "Fictícia, Autora. Editora Exemplo, [2009?]."
        );
        book.summary = Some("Um resumo\n  com  espaços. ".to_owned() + &"palavra ".repeat(60));
        let said = description(&book);
        assert!(
            said.starts_with("Fictícia, Autora. Editora Exemplo, [2009?]. Um resumo com espaços."),
            "{said}"
        );
        assert!(said.ends_with(" palavra…"), "{said}");
        assert!(said.chars().count() <= MAX_DESCRIPTION, "{said}");
        // One word longer than all the room.
        book.contributors.clear();
        book.publisher = None;
        book.date = None;
        book.summary = Some("x".repeat(400));
        assert!(description(&book).chars().count() <= MAX_DESCRIPTION);
    }

    #[test]
    fn a_reference_manager_reads_a_book_and_a_serial() {
        let book = of(ContentKind::Text);
        assert_eq!(
            coins(&Cited::of(&book)),
            [
                ("ctx_ver", "Z39.88-2004"),
                ("rft_val_fmt", "info:ofi/fmt:kev:mtx:book"),
                ("rft.genre", "book"),
                ("rft.btitle", "Livro de teste: um exemplo"),
                ("rft.au", "Fictícia, Autora"),
                ("rft.date", "2009"),
                ("rft.pub", "Editora Exemplo"),
                ("rft.place", "Cidade"),
                ("rft.isbn", "9788535914849"),
                ("rft.issn", "0034-723X"),
            ]
            .map(|(key, value)| (key, value.to_owned()))
        );
        let serial = coins(&Cited::of(&of(ContentKind::Serial)));
        assert!(serial.contains(&("rft.jtitle", "Livro de teste: um exemplo".to_owned())));
        assert!(serial.contains(&("rft.genre", "journal".to_owned())));
    }
}
