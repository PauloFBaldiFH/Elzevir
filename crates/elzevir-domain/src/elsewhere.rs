// SPDX-License-Identifier: GPL-3.0-or-later
//! The other catalogs where a visitor may look for the same title
//! (docs/specs/opac/title-elsewhere.md).

use serde::{Deserialize, Serialize};

/// A place on the internet that takes a search in its address. A closed list: the library
/// chooses among them, and writes no address and no HTML.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Place {
    /// Other libraries of the world.
    WorldCat,
    /// Articles and theses.
    GoogleScholar,
    /// Shops of new and used books.
    BookFinder,
    /// The open catalog of the Internet Archive.
    OpenLibrary,
    /// Books by their inside.
    GoogleBooks,
    /// Digitized books, sound and film.
    InternetArchive,
}

/// Where the words of a title go in the address of a place.
enum Words {
    /// All together in one key.
    Together(&'static str),
    /// The author and the title, each in a key of its own.
    Apart {
        author: &'static str,
        title: &'static str,
    },
}

impl Place {
    /// Every place, in the order they show.
    pub const ALL: [Self; 6] = [
        Self::WorldCat,
        Self::GoogleScholar,
        Self::BookFinder,
        Self::OpenLibrary,
        Self::GoogleBooks,
        Self::InternetArchive,
    ];

    /// The ones a new library starts with, as a new Koha.
    pub const START: [Self; 4] = [
        Self::WorldCat,
        Self::GoogleScholar,
        Self::BookFinder,
        Self::OpenLibrary,
    ];

    /// Its value in a form and in the database.
    #[must_use]
    pub const fn value(self) -> &'static str {
        match self {
            Self::WorldCat => "worldcat",
            Self::GoogleScholar => "google-scholar",
            Self::BookFinder => "bookfinder",
            Self::OpenLibrary => "open-library",
            Self::GoogleBooks => "google-books",
            Self::InternetArchive => "internet-archive",
        }
    }

    /// The place with this value.
    #[must_use]
    pub fn from_value(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|place| place.value() == value)
    }

    /// Its own name, the same in every language.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::WorldCat => "WorldCat",
            Self::GoogleScholar => "Google Scholar",
            Self::BookFinder => "BookFinder",
            Self::OpenLibrary => "Open Library",
            Self::GoogleBooks => "Google Books",
            Self::InternetArchive => "Internet Archive",
        }
    }

    /// The name of its site, by which Koha's links are known.
    #[must_use]
    pub const fn site(self) -> &'static str {
        match self {
            Self::WorldCat => "worldcat.org",
            Self::GoogleScholar => "scholar.google.",
            Self::BookFinder => "bookfinder.com",
            Self::OpenLibrary => "openlibrary.org",
            Self::GoogleBooks => "books.google.",
            Self::InternetArchive => "archive.org",
        }
    }

    const fn search(self) -> (&'static str, Words) {
        match self {
            Self::WorldCat => ("https://search.worldcat.org/search?", Words::Together("q")),
            Self::GoogleScholar => ("https://scholar.google.com/scholar?", Words::Together("q")),
            Self::BookFinder => (
                "https://www.bookfinder.com/search/?st=xl&ac=qr&",
                Words::Apart {
                    author: "author",
                    title: "title",
                },
            ),
            Self::OpenLibrary => (
                "https://openlibrary.org/search?",
                Words::Apart {
                    author: "author",
                    title: "title",
                },
            ),
            Self::GoogleBooks => ("https://books.google.com/books?", Words::Together("q")),
            Self::InternetArchive => ("https://archive.org/search?", Words::Together("query")),
        }
    }

    /// The address that looks for `title` by `author` there; `encode` writes a text as the
    /// value of a key.
    #[must_use]
    pub fn address(
        self,
        title: &str,
        author: Option<&str>,
        encode: impl Fn(&str) -> String,
    ) -> String {
        let (start, words) = self.search();
        match words {
            Words::Together(key) => {
                let words: Vec<&str> = [Some(title), author].into_iter().flatten().collect();
                format!("{start}{key}={}", encode(&words.join(" ")))
            }
            Words::Apart {
                author: key,
                title: of_title,
            } => {
                let author = author
                    .map(|author| format!("{key}={}&", encode(author)))
                    .unwrap_or_default();
                format!("{start}{author}{of_title}={}", encode(title))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_place_takes_the_title_and_the_author_encoded() {
        let encode = |text: &str| text.replace(' ', "+").replace('&', "%26");
        let title = "Livro & prova";
        for place in Place::ALL {
            let address = place.address(title, Some("Ana Fictícia"), encode);
            assert!(address.starts_with("https://"), "{address}");
            assert!(address.contains("Livro+%26+prova"), "{address}");
            assert!(address.contains("Ana+Fictícia"), "{address}");
            assert!(address.contains(place.site()), "{address}");
            assert_eq!(Place::from_value(place.value()), Some(place));
        }
        assert_eq!(
            Place::OpenLibrary.address("Sem autor", None, encode),
            "https://openlibrary.org/search?title=Sem+autor"
        );
        assert_eq!(
            Place::WorldCat.address("Sem autor", None, encode),
            "https://search.worldcat.org/search?q=Sem+autor"
        );
    }
}
