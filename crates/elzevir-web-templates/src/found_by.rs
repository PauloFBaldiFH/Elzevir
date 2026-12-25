// SPDX-License-Identifier: GPL-3.0-or-later
//! What the OPAC answers to search engines and browsers, and the group of the appearance
//! page that decides it (docs/specs/opac/found-by-search-engines.md, items 10 to 17).

use askama::Template;

/// The "Search engines" group of the appearance page (item 12).
pub struct DiscoveryGroup {
    /// Whether search engines may show the OPAC's pages.
    pub engines: bool,
    /// The library's description, as typed or stored.
    pub description: String,
    /// The most characters it takes.
    pub most: usize,
}

/// `GET /sitemap.xml`: the blocks of records (item 14).
#[derive(Template)]
#[template(path = "sitemap_index.xml")]
pub struct SiteMapIndex<'a> {
    /// The address the visitor reached the library at.
    pub origin: &'a str,
    /// The number of each block.
    pub blocks: Vec<i64>,
}

/// A record of a block.
pub struct SiteMapRecord {
    /// The Instance.
    pub id: i64,
    /// When it last changed, as the protocol writes it.
    pub changed: String,
}

/// `GET /sitemap/{block}`: the records of a block that everyone sees (item 15).
#[derive(Template)]
#[template(path = "sitemap.xml")]
pub struct SiteMap<'a> {
    /// The address the visitor reached the library at.
    pub origin: &'a str,
    /// The records, by number.
    pub records: Vec<SiteMapRecord>,
}

/// `GET /opensearch.xml`: how a browser searches the catalogue (item 17).
#[derive(Template)]
#[template(path = "opensearch.xml")]
pub struct OpenSearch<'a> {
    /// The address the visitor reached the library at.
    pub origin: &'a str,
    /// The library's name, within the 16 characters the format takes.
    pub short_name: String,
    /// The library's whole name.
    pub long_name: String,
    /// What the search does.
    pub description: String,
}
