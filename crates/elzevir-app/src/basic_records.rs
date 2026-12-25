// SPDX-License-Identifier: GPL-3.0-or-later
//! The last resort for a book that no server of the list has: what the Brazilian Book
//! Chamber, Open Library or Crossref say of its ISBN, a basic record that no library
//! catalogued (docs/specs/catalog/copy-cataloging.md, items 35 to 35e). The answers are read here; who
//! asks for them is the [`crate::drafts::DraftSource`].

use std::collections::BTreeMap;

use elzevir_domain::catalog::{AgentKind, IdentifierKind, isbn13};
use elzevir_domain::statement::Description;
use serde::Deserialize;

use crate::catalog::{
    NewContribution, NewIdentifier, NewInstance, NewRecord, RecordItems, TitleCounts,
};
use crate::drafts::{Draft, DraftSummary, FoundRecord};
use crate::rdf::ForeignRecord;
use crate::record_address::AtAddress;

/// Most characters taken of each text.
const MOST_CHARS: usize = 1_000;
/// Most contributors taken.
const MOST_NAMES: usize = 20;
/// What the origin of a basic record starts with.
const ORIGIN: &str = "basic:";

/// The start of the ISBNs that the agency of Brazil gives.
const OF_BRAZIL: [&str; 2] = ["97865", "97885"];

/// Who is asked, in this order: each one only when those before have nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BasicSource {
    /// The Brazilian Book Chamber, the ISBN agency of Brazil, where the publisher registers
    /// the book. It is read through `BrasilAPI`, which is open and asks for no key.
    BrazilianBookChamber,
    /// Open Library, which anyone may edit.
    OpenLibrary,
    /// Crossref, where publishers register books that have a DOI.
    Crossref,
}

impl BasicSource {
    /// All of them, in the order they are asked.
    pub const ALL: [Self; 3] = [
        Self::BrazilianBookChamber,
        Self::OpenLibrary,
        Self::Crossref,
    ];

    /// Whether it can know `isbn`: an agency has only the ISBNs it gave.
    #[must_use]
    pub fn may_know(self, isbn: &BasicIsbn) -> bool {
        match self {
            Self::BrazilianBookChamber => OF_BRAZIL.iter().any(|start| isbn.0.starts_with(start)),
            Self::OpenLibrary | Self::Crossref => true,
        }
    }

    /// Its name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::BrazilianBookChamber => "Câmara Brasileira do Livro",
            Self::OpenLibrary => "Open Library",
            Self::Crossref => "Crossref",
        }
    }

    /// Where it answers what it knows of `isbn`.
    #[must_use]
    pub fn address(self, isbn: &BasicIsbn) -> String {
        let isbn = &isbn.0;
        match self {
            Self::BrazilianBookChamber => {
                format!("https://brasilapi.com.br/api/isbn/v1/{isbn}?providers=cbl")
            }
            Self::OpenLibrary => crate::cover_lookup::open_library_books_url(&[isbn]),
            // A chapter carries the ISBN of its book, so only the kinds that are books.
            Self::Crossref => format!(
                "https://api.crossref.org/works?rows=1&filter=isbn:{isbn},type:book,\
                 type:monograph,type:edited-book,type:reference-book"
            ),
        }
    }

    /// The draft in its answer to [`Self::address`]; `None` when it knows no such book, or
    /// says no title.
    #[must_use]
    pub fn draft(self, isbn: &BasicIsbn, answer: &[u8]) -> Option<Draft> {
        let book = match self {
            Self::BrazilianBookChamber => brazilian_book_chamber(answer)?,
            Self::OpenLibrary => open_library(answer)?,
            Self::Crossref => crossref(answer)?,
        };
        let record = FoundRecord::Bibframe(Box::new(book.record(isbn)?));
        Some(Draft {
            origin: format!("{ORIGIN}{}", self.name()),
            summary: DraftSummary::of(&record)?,
            record,
            original: None,
        })
    }
}

/// Whether a record with this `origin` is a basic one.
#[must_use]
pub fn is_basic(origin: &str) -> bool {
    origin.starts_with(ORIGIN)
}

/// A valid ISBN, as its 13 digits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BasicIsbn(String);

impl BasicIsbn {
    /// The ISBN `typed` is, if it is one.
    #[must_use]
    pub fn new(typed: &str) -> Option<Self> {
        isbn13(typed).map(Self)
    }
}

/// What each service asked answered.
pub type BasicAnswers = Vec<(BasicSource, AtAddress)>;

/// What a service says of a book.
#[derive(Default)]
struct Book {
    title: String,
    subtitle: Option<String>,
    /// Name, and its relator code when the service says what the person did.
    names: Vec<(AgentKind, String, Option<&'static str>)>,
    publisher: Option<String>,
    place: Option<String>,
    date: Option<String>,
    pages: Option<u32>,
    doi: Option<String>,
}

impl Book {
    fn record(self, isbn: &BasicIsbn) -> Option<ForeignRecord> {
        let title = text(&self.title)?;
        let full = match self.subtitle.as_deref().and_then(text) {
            Some(subtitle) => format!("{title} : {subtitle}"),
            None => title.clone(),
        };
        let identifier = |kind, value| NewIdentifier {
            kind,
            value,
            qualifier: None,
        };
        let mut identifiers = vec![identifier(IdentifierKind::Isbn, isbn.0.clone())];
        identifiers.extend(self.doi.map(|doi| identifier(IdentifierKind::Doi, doi)));
        let contributions = self
            .names
            .into_iter()
            .filter_map(|(kind, name, role)| Some((kind, text(&name)?, role)))
            .take(MOST_NAMES)
            .enumerate()
            .map(|(index, (kind, heading, role))| NewContribution {
                kind,
                heading,
                role: role.map(str::to_owned),
                role_term: None,
                primary: index == 0 && role == Some("aut"),
                name_parts: Vec::new(),
                identifiers: Vec::new(),
                authority: None,
            })
            .collect();
        let of = |value: Option<String>| value.as_deref().and_then(text);
        let record = NewRecord {
            work_title: title,
            work_description: Description::default(),
            hub: None,
            relations: Vec::new(),
            classification: None,
            classification_scheme: None,
            summary: None,
            audience: None,
            languages: Vec::new(),
            contributions,
            subjects: Vec::new(),
            instance: NewInstance {
                title: full,
                nonsort: TitleCounts::default(),
                place: of(self.place),
                publisher: of(self.publisher),
                date: of(self.date),
                extent: self.pages.map(|pages| format!("{pages} p.")),
                identifiers,
                ..NewInstance::default()
            },
            items: RecordItems::default(),
            source: None,
        };
        Some(ForeignRecord {
            record,
            work: None,
            control: None,
            says_its_rules: false,
            left_out: Vec::new(),
        })
    }
}

/// `value` in one line, cut at [`MOST_CHARS`]; `None` when it says nothing.
fn text(value: &str) -> Option<String> {
    let line = value.split_whitespace().collect::<Vec<_>>().join(" ");
    let line: String = line.chars().take(MOST_CHARS).collect();
    (!line.is_empty()).then_some(line)
}

/// A name of a list, in the answers of Open Library.
#[derive(Deserialize)]
struct Named {
    name: Option<String>,
}

fn first_name(names: Vec<Named>) -> Option<String> {
    names.into_iter().find_map(|named| named.name)
}

/// The book of an answer of `BrasilAPI`. Its names are of authors, translators and others, and
/// nothing says who did what. The subjects and the synopsis are the publisher's, so they are
/// not brought.
fn brazilian_book_chamber(answer: &[u8]) -> Option<Book> {
    #[derive(Deserialize)]
    struct Answer {
        title: Option<String>,
        subtitle: Option<String>,
        authors: Option<Vec<String>>,
        publisher: Option<String>,
        year: Option<i32>,
        page_count: Option<u32>,
        location: Option<String>,
    }
    let book: Answer = serde_json::from_slice(answer).ok()?;
    let names = book.authors.unwrap_or_default().into_iter();
    Some(Book {
        title: book.title?,
        subtitle: book.subtitle,
        names: names.map(|name| (AgentKind::Person, name, None)).collect(),
        publisher: book.publisher,
        place: book.location,
        date: book
            .year
            .filter(|year| *year > 0)
            .map(|year| year.to_string()),
        pages: book.page_count.filter(|pages| *pages > 0),
        doi: None,
    })
}

/// The first book of a Books API answer. Its subjects are words that any person adds, so
/// they are not brought.
fn open_library(answer: &[u8]) -> Option<Book> {
    #[derive(Deserialize)]
    struct Edition {
        title: Option<String>,
        subtitle: Option<String>,
        #[serde(default)]
        authors: Vec<Named>,
        #[serde(default)]
        publishers: Vec<Named>,
        #[serde(default)]
        publish_places: Vec<Named>,
        publish_date: Option<String>,
        number_of_pages: Option<u32>,
    }
    let books: BTreeMap<String, Edition> = serde_json::from_slice(answer).ok()?;
    let edition = books.into_values().next()?;
    let names = edition.authors.into_iter().filter_map(|author| author.name);
    Some(Book {
        title: edition.title?,
        subtitle: edition.subtitle,
        names: names
            .map(|name| (AgentKind::Person, name, Some("aut")))
            .collect(),
        publisher: first_name(edition.publishers),
        place: first_name(edition.publish_places),
        date: edition.publish_date,
        pages: edition.number_of_pages.filter(|pages| *pages > 0),
        doi: None,
    })
}

/// The first book of a Crossref answer.
fn crossref(answer: &[u8]) -> Option<Book> {
    #[derive(Deserialize)]
    struct Answer {
        message: Message,
    }
    #[derive(Deserialize)]
    struct Message {
        items: Vec<Item>,
    }
    #[derive(Deserialize)]
    struct Item {
        #[serde(default)]
        title: Vec<String>,
        #[serde(default)]
        subtitle: Vec<String>,
        #[serde(default)]
        author: Vec<Person>,
        #[serde(default)]
        editor: Vec<Person>,
        publisher: Option<String>,
        #[serde(rename = "publisher-location")]
        place: Option<String>,
        issued: Option<Issued>,
        #[serde(rename = "DOI")]
        doi: Option<String>,
    }
    #[derive(Deserialize)]
    struct Person {
        given: Option<String>,
        family: Option<String>,
        /// An organization has a name alone.
        name: Option<String>,
    }
    #[derive(Deserialize)]
    struct Issued {
        #[serde(rename = "date-parts", default)]
        parts: Vec<Vec<Option<i32>>>,
    }
    let answer: Answer = serde_json::from_slice(answer).ok()?;
    let item = answer.message.items.into_iter().next()?;
    let named = |person: Person, role: &'static str| match (person.family, person.given) {
        (Some(family), Some(given)) => {
            Some((AgentKind::Person, format!("{family}, {given}"), Some(role)))
        }
        (Some(name), None) => Some((AgentKind::Person, name, Some(role))),
        _ => Some((AgentKind::Organization, person.name?, Some(role))),
    };
    let authors = item.author.into_iter().filter_map(|one| named(one, "aut"));
    let editors = item.editor.into_iter().filter_map(|one| named(one, "edt"));
    let year = item.issued.and_then(|issued| {
        let first = issued.parts.into_iter().next()?;
        first.into_iter().next().flatten()
    });
    Some(Book {
        title: item.title.into_iter().next()?,
        subtitle: item.subtitle.into_iter().next(),
        names: authors.chain(editors).collect(),
        publisher: item.publisher,
        place: item.place,
        date: year.map(|year| year.to_string()),
        pages: None,
        doi: item.doi,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drafts::approved;

    fn isbn() -> BasicIsbn {
        BasicIsbn::new("0-00-000000-0").unwrap()
    }

    #[test]
    fn the_isbn_is_asked_for_by_its_thirteen_digits() {
        assert_eq!(BasicIsbn::new("O rio"), None);
        assert_eq!(BasicIsbn::new("9780000000003"), None);
        let [chamber, open_library, crossref] =
            BasicSource::ALL.map(|source| source.address(&isbn()));
        assert_eq!(
            chamber,
            "https://brasilapi.com.br/api/isbn/v1/9780000000002?providers=cbl"
        );
        assert!(
            open_library.contains("ISBN:9780000000002&"),
            "{open_library}"
        );
        assert!(
            crossref.contains("filter=isbn:9780000000002,type:book,"),
            "{crossref}"
        );
    }

    #[test]
    fn the_brazilian_chamber_knows_only_the_isbns_of_brazil() {
        let knows = |typed: &str| {
            BasicSource::BrazilianBookChamber.may_know(&BasicIsbn::new(typed).unwrap())
        };
        assert!(knows("978-85-00-00000-3") && knows("85-00-00000-7"));
        assert!(knows("978-65-00-00000-9"));
        assert!(!knows("9780000000002"));
        assert!(BasicSource::OpenLibrary.may_know(&isbn()));
    }

    #[test]
    fn what_the_brazilian_chamber_says_becomes_a_basic_draft() {
        let answer = r#"{"isbn": "9780000000002", "title": "O rio das águas claras",
            "subtitle": null, "authors": ["LIA PRADO", "RUI SALES"], "publisher": "Margem",
            "synopsis": "Um rio.", "dimensions": {"width": 17.5, "height": 25.7,
            "unit": "CENTIMETER"}, "year": 2017, "format": "PHYSICAL", "page_count": 364,
            "subjects": ["rio"], "location": "RECIFE, PE", "retail_price": null,
            "cover_url": null, "provider": "cbl"}"#;
        let draft = BasicSource::BrazilianBookChamber
            .draft(&isbn(), answer.as_bytes())
            .unwrap();
        let new = approved(&draft).unwrap();
        assert_eq!(new.instance.title, "O rio das águas claras");
        assert_eq!(
            new.instance.origin.as_deref(),
            Some("basic:Câmara Brasileira do Livro")
        );
        assert_eq!(new.instance.place.as_deref(), Some("RECIFE, PE"));
        assert_eq!(new.instance.date.as_deref(), Some("2017"));
        assert_eq!(new.instance.extent.as_deref(), Some("364 p."));
        // Nothing says who wrote and who translated.
        let names: Vec<_> = new
            .contributions
            .iter()
            .map(|one| (one.heading.as_str(), one.role.as_deref(), one.primary))
            .collect();
        assert_eq!(
            names,
            [("LIA PRADO", None, false), ("RUI SALES", None, false)]
        );
        assert_eq!((new.subjects, new.summary), (Vec::new(), None));
    }

    #[test]
    fn what_open_library_says_becomes_a_basic_draft() {
        let answer = r#"{"ISBN:9780000000002": {
            "title": "O rio  das águas claras", "subtitle": "romance",
            "authors": [{"name": "Lia Prado", "url": "https://openlibrary.org/authors/OL0A"}],
            "publishers": [{"name": "Margem"}], "publish_places": [{"name": "Recife"}],
            "publish_date": "2020", "number_of_pages": 210,
            "subjects": [{"name": "Staff picks", "url": ""}]}}"#;
        let draft = BasicSource::OpenLibrary
            .draft(&isbn(), answer.as_bytes())
            .unwrap();
        assert!(is_basic(&draft.origin) && !is_basic("sru:Example"));
        let new = approved(&draft).unwrap();
        assert_eq!(new.work_title, "O rio das águas claras");
        assert_eq!(new.instance.title, "O rio das águas claras : romance");
        assert_eq!(new.instance.origin.as_deref(), Some("basic:Open Library"));
        assert_eq!(new.instance.extent.as_deref(), Some("210 p."));
        assert_eq!(new.instance.place.as_deref(), Some("Recife"));
        assert_eq!(new.instance.identifiers.len(), 1);
        let [author] = new.contributions.as_slice() else {
            panic!("one contributor: {new:?}");
        };
        assert_eq!(
            (author.heading.as_str(), author.primary),
            ("Lia Prado", true)
        );
        assert_eq!(new.subjects, []);
    }

    #[test]
    fn what_crossref_says_becomes_a_basic_draft() {
        let answer = r#"{"status": "ok", "message": {"total-results": 1, "items": [{
            "DOI": "10.5555/12345678", "type": "edited-book", "title": ["The river"],
            "editor": [{"given": "Lia", "family": "Prado", "sequence": "first"},
                       {"name": "River Society"}],
            "publisher": "Margem", "issued": {"date-parts": [[2020, 5]]}}]}}"#;
        let draft = BasicSource::Crossref
            .draft(&isbn(), answer.as_bytes())
            .unwrap();
        let new = approved(&draft).unwrap();
        let names: Vec<_> = new
            .contributions
            .iter()
            .map(|one| (one.kind, one.heading.as_str(), one.primary))
            .collect();
        // An editor is no main entry.
        assert_eq!(
            names,
            [
                (AgentKind::Person, "Prado, Lia", false),
                (AgentKind::Organization, "River Society", false)
            ]
        );
        assert_eq!(new.instance.date.as_deref(), Some("2020"));
        let doi = new.instance.identifiers.last().unwrap();
        assert_eq!(
            (doi.kind, doi.value.as_str()),
            (IdentifierKind::Doi, "10.5555/12345678")
        );
    }

    #[test]
    fn an_answer_with_no_book_is_no_draft() {
        for (source, answer) in [
            (
                BasicSource::BrazilianBookChamber,
                r#"{"message": "ISBN não encontrado", "type": "not_found"}"#,
            ),
            (BasicSource::OpenLibrary, "{}"),
            (
                BasicSource::OpenLibrary,
                r#"{"ISBN:9780000000002": {"title": " "}}"#,
            ),
            (BasicSource::OpenLibrary, "<html>"),
            (BasicSource::Crossref, r#"{"message": {"items": []}}"#),
            (
                BasicSource::Crossref,
                r#"{"message": {"items": [{"title": []}]}}"#,
            ),
        ] {
            assert_eq!(source.draft(&isbn(), answer.as_bytes()), None, "{answer}");
        }
        let undated =
            r#"{"message": {"items": [{"title": ["A"], "issued": {"date-parts": [[null]]}}]}}"#;
        let draft = BasicSource::Crossref.draft(&isbn(), undated.as_bytes());
        assert_eq!(approved(&draft.unwrap()).unwrap().instance.date, None);
    }
}
