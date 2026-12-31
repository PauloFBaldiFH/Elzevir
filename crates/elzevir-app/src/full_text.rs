// SPDX-License-Identifier: GPL-3.0-or-later
//! The ways to the full text that the institution's subscriptions open: the proxy that the
//! addresses of some sites go through, and the link resolver
//! (docs/specs/opac/full-text.md).

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::description::is_link_address;
use crate::material::ContentKind;

/// The most characters of the address of the proxy or of the resolver.
pub const MAX_ADDRESS_CHARS: usize = 500;

/// The most sites that go through the proxy.
pub const MAX_SITES: usize = 1_000;

/// The most characters of the words of the resolver's link.
pub const MAX_LABEL_CHARS: usize = 60;

/// Where the encoded address goes in the address of a proxy (item 3).
const PLACE: &str = "{url}";

/// The institution's ways to the full text; neither, in a new library.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FullText {
    /// The proxy.
    pub proxy: Option<Proxy>,
    /// The link resolver.
    pub resolver: Option<Resolver>,
}

/// What is wrong in what was typed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FullTextRefusal {
    /// The address of the proxy is no web address, or is too long.
    #[error("the address of the proxy is not a web address")]
    ProxyAddress,
    /// The proxy has no site to serve.
    #[error("the proxy has no site")]
    NoSite,
    /// Sites and no proxy to take their addresses.
    #[error("there are sites and no proxy")]
    NoProxy,
    /// A line is not the name of a site.
    #[error("{0:?} is not the name of a site")]
    Site(String),
    /// More than [`MAX_SITES`].
    #[error("there are more than {MAX_SITES} sites")]
    TooManySites,
    /// The address of the resolver is no web address, or is too long.
    #[error("the address of the resolver is not a web address")]
    ResolverAddress,
    /// The words are longer than [`MAX_LABEL_CHARS`].
    #[error("the words of the link are longer than {MAX_LABEL_CHARS} characters")]
    Label,
    /// The resolver is offered for no kind of title.
    #[error("the resolver is offered for no kind of title")]
    NoKind,
}

/// The proxy of the institution, such as `EZproxy`, and the sites it serves (items 2 to 5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proxy {
    address: String,
    sites: Vec<String>,
}

impl Proxy {
    /// The proxy at `address` for the `sites`, one to a line; none when both are empty.
    ///
    /// # Errors
    /// What is wrong in them ([`FullTextRefusal`]).
    pub fn typed(address: &str, sites: &str) -> Result<Option<Self>, FullTextRefusal> {
        let mut names: Vec<String> = Vec::new();
        for line in sites.split(|c: char| c.is_whitespace() || c == ',' || c == ';') {
            if line.is_empty() {
                continue;
            }
            let name = site(line).ok_or_else(|| FullTextRefusal::Site(cut(line)))?;
            if !names.contains(&name) {
                names.push(name);
            }
        }
        let address = address.trim();
        if address.is_empty() {
            return if names.is_empty() {
                Ok(None)
            } else {
                Err(FullTextRefusal::NoProxy)
            };
        }
        if !web_address(&address.replace(PLACE, "")) {
            return Err(FullTextRefusal::ProxyAddress);
        }
        if names.is_empty() {
            return Err(FullTextRefusal::NoSite);
        }
        if names.len() > MAX_SITES {
            return Err(FullTextRefusal::TooManySites);
        }
        Ok(Some(Self {
            address: address.to_owned(),
            sites: names,
        }))
    }

    /// The address as typed.
    #[must_use]
    pub fn address(&self) -> &str {
        &self.address
    }

    /// The sites, each by its name.
    #[must_use]
    pub fn sites(&self) -> &[String] {
        &self.sites
    }

    /// The way to `address` through the proxy, when it is of one of its sites or of a part
    /// of one (items 3 and 4).
    #[must_use]
    pub fn through(&self, address: &str) -> Option<String> {
        let host = host(address)?;
        let served = |site: &String| {
            host.strip_suffix(site.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
        };
        if !self.sites.iter().any(served) {
            return None;
        }
        Some(self.way_to(address))
    }

    /// The way to `address` through the proxy, whatever its sites: the platform says that it
    /// goes by it (docs/specs/acquisitions/electronic-resources.md, item 40).
    #[must_use]
    pub fn way_to(&self, address: &str) -> String {
        if self.address.contains(PLACE) {
            self.address.replace(PLACE, &encoded(address))
        } else {
            format!("{}{address}", self.address)
        }
    }
}

/// The link resolver of the institution (items 6 to 9).
///
/// Koha: `OPACShowOpenURL`, `OpenURLResolverURL`, `OpenURLText`, `OPACOpenURLItemTypes`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resolver {
    address: String,
    label: Option<String>,
    kinds: Option<Vec<ContentKind>>,
}

impl Resolver {
    /// The resolver at `address`, offered with the words `label` for the titles of `kinds`,
    /// every one when it has them all; none without an address.
    ///
    /// # Errors
    /// What is wrong in them ([`FullTextRefusal`]).
    pub fn typed(
        address: &str,
        label: &str,
        kinds: Vec<ContentKind>,
    ) -> Result<Option<Self>, FullTextRefusal> {
        let address = address.trim();
        if address.is_empty() {
            return Ok(None);
        }
        if !web_address(address) || address.contains('#') {
            return Err(FullTextRefusal::ResolverAddress);
        }
        let label = label.split_whitespace().collect::<Vec<_>>().join(" ");
        if label.chars().count() > MAX_LABEL_CHARS || label.chars().any(char::is_control) {
            return Err(FullTextRefusal::Label);
        }
        if kinds.is_empty() {
            return Err(FullTextRefusal::NoKind);
        }
        Ok(Some(Self {
            address: address.to_owned(),
            label: (!label.is_empty()).then_some(label),
            kinds: (!ContentKind::all().iter().all(|kind| kinds.contains(kind))).then_some(kinds),
        }))
    }

    /// The address as typed.
    #[must_use]
    pub fn address(&self) -> &str {
        &self.address
    }

    /// The library's own words for the link.
    #[must_use]
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }

    /// The kinds of title it is offered for; every title, of a known kind or not, without
    /// a list.
    #[must_use]
    pub fn kinds(&self) -> Option<&[ContentKind]> {
        self.kinds.as_deref()
    }

    /// The link that asks for a title of `content` with `keys`, the text a reference manager
    /// reads of it ([`crate::found_by::coins`]), already encoded (items 7 and 8).
    #[must_use]
    pub fn link(&self, content: Option<ContentKind>, keys: &str) -> Option<String> {
        if let Some(kinds) = &self.kinds
            && !content.is_some_and(|content| kinds.contains(&content))
        {
            return None;
        }
        let joint = match self.address.split_once('?') {
            None => "?",
            Some((_, query)) if query.is_empty() || query.ends_with('&') => "",
            Some(_) => "&",
        };
        Some(format!("{}{joint}{keys}", self.address))
    }
}

fn web_address(address: &str) -> bool {
    address.chars().count() <= MAX_ADDRESS_CHARS && is_link_address(address)
}

/// The name of the computer that `address` names, in small letters.
fn host(address: &str) -> Option<String> {
    if !is_link_address(address) {
        return None;
    }
    let (_, rest) = address.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let name = authority
        .rsplit_once('@')
        .map_or(authority, |(_, name)| name);
    let name = name.split(':').next()?.trim_end_matches('.');
    (!name.is_empty()).then(|| name.to_lowercase())
}

/// The name of a site from what a person writes for it: `jstor.org`, `*.jstor.org`,
/// `www.jstor.org` or an address copied from the browser (item 4).
fn site(written: &str) -> Option<String> {
    let named = if written.contains("://") {
        host(written)?
    } else {
        host(&format!("https://{}", written.trim_start_matches("*.")))?
    };
    let name = named.strip_prefix("www.").unwrap_or(&named);
    let good = name.len() <= 253
        && name.contains('.')
        && name.split('.').all(|part| {
            !part.is_empty()
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part.chars().all(|c| c.is_alphanumeric() || c == '-')
        });
    good.then(|| name.to_owned())
}

/// The start of what was typed, for a message.
fn cut(text: &str) -> String {
    text.chars().take(60).collect()
}

/// `address` as the value of a key of another address.
fn encoded(address: &str) -> String {
    address.bytes().fold(String::new(), |mut text, byte| {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            text.push(char::from(byte));
        } else {
            // Writing to a `String` never fails.
            let _written = write!(text, "%{byte:02X}");
        }
        text
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proxy(address: &str, sites: &str) -> Proxy {
        Proxy::typed(address, sites).unwrap().unwrap()
    }

    #[test]
    fn only_the_addresses_of_the_sites_go_through_the_proxy() {
        let proxy = proxy(
            "https://proxy.example/login?url=",
            "https://www.JSTOR.example/journals\n*.editora.example, editora.example\r\n",
        );
        assert_eq!(proxy.sites(), ["jstor.example", "editora.example"]);
        let through = |address: &str| proxy.through(address);
        assert_eq!(
            through("http://www.jstor.example/stable/1?a=b&c=d").as_deref(),
            Some("https://proxy.example/login?url=http://www.jstor.example/stable/1?a=b&c=d")
        );
        assert!(through("https://JSTOR.example").is_some());
        assert!(through("https://livros.editora.example:8443/x").is_some());
        for apart in [
            "https://notjstor.example/1",
            "https://jstor.example.evil.example/1",
            "https://aberto.example/?u=jstor.example",
            "https://jstor.example@aberto.example/",
            "javascript:alert(1)//jstor.example",
            "jstor.example/1",
        ] {
            assert_eq!(through(apart), None, "{apart}");
        }
    }

    #[test]
    fn a_proxy_may_want_the_address_encoded() {
        let proxy = proxy("https://go.example/r?url={url}&x=1", "jstor.example");
        assert_eq!(
            proxy.through("https://jstor.example/a?b=ç").as_deref(),
            Some("https://go.example/r?url=https%3A%2F%2Fjstor.example%2Fa%3Fb%3D%C3%A7&x=1")
        );
    }

    #[test]
    fn a_proxy_without_an_address_or_without_sites_is_refused() {
        let typed = |address: &str, sites: &str| Proxy::typed(address, sites);
        assert_eq!(typed(" ", "\n"), Ok(None));
        assert_eq!(typed("", "a.example"), Err(FullTextRefusal::NoProxy));
        assert_eq!(
            typed("https://p.example/", ""),
            Err(FullTextRefusal::NoSite)
        );
        for address in ["p.example/login?url=", "javascript:x", "{url}"] {
            assert_eq!(
                typed(address, "a.example"),
                Err(FullTextRefusal::ProxyAddress),
                "{address}"
            );
        }
        for line in ["jstor", "a..example", "-a.example", "a_b.example"] {
            assert_eq!(
                typed("https://p.example/", line),
                Err(FullTextRefusal::Site(line.to_owned()))
            );
        }
        let many: Vec<String> = (0..=MAX_SITES).map(|n| format!("s{n}.example")).collect();
        assert_eq!(
            typed("https://p.example/", &many.join("\n")),
            Err(FullTextRefusal::TooManySites)
        );
    }

    #[test]
    fn the_resolver_is_asked_about_the_kinds_the_library_chose() {
        let typed = |address: &str, label: &str, kinds: &[ContentKind]| {
            Resolver::typed(address, label, kinds.to_vec())
        };
        let all = typed(
            "https://r.example/find",
            "  Texto \n completo ",
            ContentKind::all(),
        )
        .unwrap()
        .unwrap();
        assert_eq!((all.label(), all.kinds()), (Some("Texto completo"), None));
        assert_eq!(
            all.link(None, "rft.issn=1").as_deref(),
            Some("https://r.example/find?rft.issn=1")
        );
        let serials = typed("https://r.example/?sid=x", "", &[ContentKind::Serial])
            .unwrap()
            .unwrap();
        assert_eq!(serials.label(), None);
        assert_eq!(
            serials.link(Some(ContentKind::Serial), "a=1").as_deref(),
            Some("https://r.example/?sid=x&a=1")
        );
        assert_eq!(serials.link(Some(ContentKind::Text), "a=1"), None);
        assert_eq!(serials.link(None, "a=1"), None);

        assert_eq!(typed("", "Texto", &[]), Ok(None));
        let refused = |address, label, kinds| typed(address, label, kinds).unwrap_err();
        let text = &[ContentKind::Text][..];
        assert_eq!(
            refused("r.example", "", text),
            FullTextRefusal::ResolverAddress
        );
        assert_eq!(
            refused("https://r.example/#x", "", text),
            FullTextRefusal::ResolverAddress
        );
        let long = "é".repeat(61);
        assert_eq!(
            refused("https://r.example/", &long, text),
            FullTextRefusal::Label
        );
        assert_eq!(
            refused("https://r.example/", "", &[]),
            FullTextRefusal::NoKind
        );
    }

    #[test]
    fn each_kind_comes_back_by_its_name() {
        for &kind in ContentKind::all() {
            assert_eq!(ContentKind::from_name(kind.name()), Some(kind));
        }
        assert_eq!(ContentKind::from_name("book"), None);
    }
}
