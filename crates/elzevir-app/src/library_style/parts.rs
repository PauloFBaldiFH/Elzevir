// SPDX-License-Identifier: GPL-3.0-or-later
//! The published parts of the public pages that a library's style may name
//! (docs/specs/interface/library-style.md, items 4 to 6).

/// A kind of property a part takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Takes {
    /// The text: color, font, size, alignment.
    Text,
    /// What is behind it: color and image.
    Ground,
    /// Its border, corners, and shadow.
    Edge,
    /// The space inside and around it.
    Space,
}

/// A color of the theme a part has until a style changes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tone {
    /// The color of the text.
    Text,
    /// The color of the text of less weight.
    Muted,
    /// The accent of the library.
    Accent,
}

/// A part of a page.
#[derive(Debug, PartialEq, Eq)]
pub struct Part {
    /// The name a style writes.
    pub name: &'static str,
    /// What finds it in the page. Never sent to who writes the style.
    pub(super) selector: &'static str,
    /// The properties it takes.
    pub takes: &'static [Takes],
    /// The color of its text while the style says nothing.
    pub(super) tone: Tone,
    /// The part it is drawn on, whose background is seen behind it.
    pub(super) on: Option<&'static str>,
}

const TEXT: &[Takes] = &[Takes::Text];
const BLOCK: &[Takes] = &[Takes::Text, Takes::Ground, Takes::Edge, Takes::Space];
/// The header stays over the page while it scrolls, so a style does not make it taller.
const BAR: &[Takes] = &[Takes::Text, Takes::Ground, Takes::Edge];
/// The page itself: what is written on it is of the other parts.
const PAGE: &[Takes] = &[Takes::Ground];

const fn part(
    name: &'static str,
    selector: &'static str,
    takes: &'static [Takes],
    tone: Tone,
    on: Option<&'static str>,
) -> Part {
    Part {
        name,
        selector,
        takes,
        tone,
        on,
    }
}

/// Every part, in the order the editor lists them. A name is a promise: taking one away or
/// changing what it means asks for a note in the release and a way for it to go on working
/// (ADR 0046).
pub const PARTS: &[Part] = &[
    part("page", "body", PAGE, Tone::Text, None),
    part("header", ".opac-bar", BAR, Tone::Text, None),
    part(
        "site-name",
        ".opac-bar .brand",
        TEXT,
        Tone::Text,
        Some("header"),
    ),
    part("footer", ".site-footer", BLOCK, Tone::Muted, Some("page")),
    part(
        "footer-link",
        ".site-footer a",
        TEXT,
        Tone::Accent,
        Some("footer"),
    ),
    part(
        "home-heading",
        ".mural .heading-line .eyebrow, .recent > .eyebrow",
        TEXT,
        Tone::Muted,
        Some("page"),
    ),
    part(
        "home-block",
        ".home-wide-block, .mural .home-block",
        BLOCK,
        Tone::Text,
        Some("page"),
    ),
    part("news-item", ".note-stack .postit", BLOCK, Tone::Text, None),
    part(
        "new-title-card",
        ".recent-card > a",
        BLOCK,
        Tone::Text,
        None,
    ),
    part(
        "results-count",
        ".opac-results-head > p",
        TEXT,
        Tone::Muted,
        Some("page"),
    ),
    part("result-card", ".opac-hit", BLOCK, Tone::Text, None),
    part(
        "result-title",
        ".opac-hit .result-title",
        TEXT,
        Tone::Text,
        Some("result-card"),
    ),
    part(
        "result-details",
        ".opac-hit .result-meta",
        TEXT,
        Tone::Muted,
        Some("result-card"),
    ),
    part(
        "record-title",
        ".opac-canvas h1.record-crumb",
        TEXT,
        Tone::Text,
        Some("page"),
    ),
    part("record-card", ".opac-canvas .card", BLOCK, Tone::Text, None),
    part(
        "record-label",
        ".opac-canvas .field-row:not(.content-warning) > .field-label",
        TEXT,
        Tone::Muted,
        Some("record-card"),
    ),
    part(
        "record-value",
        ".opac-canvas .field-row:not(.content-warning) > .field-value",
        TEXT,
        Tone::Text,
        Some("record-card"),
    ),
    part(
        "record-link",
        ".opac-canvas .field-row:not(.content-warning) > .field-value a:not(.chip)",
        TEXT,
        Tone::Accent,
        Some("record-card"),
    ),
    part("reading", ".content-read", BLOCK, Tone::Text, Some("page")),
    part(
        "reading-title",
        ".content-read .content-title",
        TEXT,
        Tone::Text,
        Some("reading"),
    ),
    part(
        "reading-heading",
        ".content-read h2, .content-read h3",
        TEXT,
        Tone::Text,
        Some("reading"),
    ),
    part(
        "reading-link",
        ".content-read a:not(.tool-btn)",
        TEXT,
        Tone::Accent,
        Some("reading"),
    ),
];

impl Part {
    /// The part named `name`.
    #[must_use]
    pub fn named(name: &str) -> Option<&'static Self> {
        PARTS.iter().find(|part| part.name == name)
    }

    /// Whether the page itself is seen behind it, and not a card.
    pub(super) fn on_the_page(&self) -> bool {
        self.on
            .is_some_and(|on| on == "page" || Self::named(on).is_some_and(Self::on_the_page))
    }
}
