// SPDX-License-Identifier: GPL-3.0-or-later
//! A search as an RSS feed (docs/specs/opac/search-feed.md).

use askama::Template;

/// A title of a feed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedItem {
    /// Its title.
    pub title: String,
    /// The first contributor and the date.
    pub about: String,
    /// The address of its record, which also names it to a reader of feeds.
    pub address: String,
}

/// `GET /search/rss`: the titles of a search, the last catalogued first.
#[derive(Template)]
#[template(path = "search_feed.xml")]
pub struct SearchFeed<'a> {
    /// The library and what was searched.
    pub title: String,
    /// What the feed is.
    pub description: String,
    /// The language of its words, as a tag.
    pub language: &'a str,
    /// Its own address.
    pub this: String,
    /// The page of the search.
    pub search: String,
    /// The titles.
    pub items: Vec<FeedItem>,
}

impl SearchFeed<'_> {
    /// The address of the feed of the search at `search`, an address of `/search`.
    #[must_use]
    pub fn address_of(search: &str) -> String {
        search.replacen("/search", "/search/rss", 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_title_says_is_escaped() {
        let address = SearchFeed::address_of("/search?q=a&f=language:por");
        assert_eq!(address, "/search/rss?q=a&f=language:por");
        let text = SearchFeed {
            title: "Biblioteca: a & b".to_owned(),
            description: "Novos".to_owned(),
            language: "pt-BR",
            this: format!("https://b.example{address}"),
            search: "https://b.example/search?q=a".to_owned(),
            items: vec![FeedItem {
                title: "<Contos> & fábulas".to_owned(),
                about: "Fictícia, Ana · 2020".to_owned(),
                address: "https://b.example/record/1".to_owned(),
            }],
        }
        .render()
        .unwrap();
        assert!(!text.contains("<Contos>"), "{text}");
        assert!(!text.contains("a & b"), "{text}");
        assert!(!text.contains("q=a&f"), "{text}");
        assert!(text.contains("isPermaLink=\"true\">https://b.example/record/1</guid>"));
    }
}
