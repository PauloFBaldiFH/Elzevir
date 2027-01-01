// SPDX-License-Identifier: GPL-3.0-or-later
//! A piece of HTML the library writes, as one more block of a page
//! (docs/specs/interface/page-builder.md, "The HTML block"; ADR 0046, item 8).
//!
//! The text typed is kept as typed, and never reaches a page. What reaches it is written here,
//! tag by tag, from html5ever's tokens: only the tags and the attributes of a closed list, each
//! tag closed by the one who opened it, and every text and value escaped again.

use std::cell::RefCell;

use html5ever::tendril::StrTendril;
use html5ever::tokenizer::states::RawKind;
use html5ever::tokenizer::{
    BufferQueue, Tag, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts,
};

use crate::content_images::ImageId;
use crate::page_destination::kept_address;

/// Deepest nesting of tags kept; a deeper tag leaves only its text.
const MAX_DEPTH: usize = 32;
/// Most lines of the report of what was left out; the others are only counted.
pub const MAX_LEFT_OUT: usize = 50;
/// Characters of a name shown in the report.
const MAX_NAME: usize = 40;

/// Why a tag or an attribute was left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HtmlReason {
    /// It runs or loads something, or asks for something typed: it goes with what is inside.
    Unsafe,
    /// The tag is not on the list: its text stays.
    Tag,
    /// The tag is where it does not fit, such as a cell outside a table: its text stays.
    Misplaced,
    /// The attribute is not on the list, or its value is not one it takes.
    Attribute,
    /// The link's address is none a page may open: its text stays.
    Link,
    /// The image is not one the server keeps: its description stays.
    Image,
}

/// One thing left out of a piece of HTML.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HtmlLeftOut {
    /// The line of the text typed, from 1.
    pub line: u64,
    /// The tag or the attribute, as `iframe` or `onclick`.
    pub name: String,
    /// Why.
    pub reason: HtmlReason,
}

/// A piece of HTML of the library: what was typed, and what of it a page shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageHtml {
    source: String,
    clean: String,
    text: String,
    images: Vec<ImageId>,
    left_out: Vec<HtmlLeftOut>,
    more_left_out: usize,
}

impl PageHtml {
    /// Reads `source`.
    #[must_use]
    pub fn new(source: &str) -> Self {
        let source = source.replace("\r\n", "\n");
        let input = BufferQueue::default();
        input.push_back(StrTendril::from_slice(&source));
        let tokenizer = Tokenizer::new(Sink(RefCell::default()), TokenizerOpts::default());
        // The sink never answers `Script`, so one feed reads the whole input.
        let _done = tokenizer.feed(&input);
        tokenizer.end();
        let mut writer = tokenizer.sink.0.into_inner();
        writer.close_to(0);
        Self {
            source,
            clean: writer.out,
            text: writer.text.split_whitespace().collect::<Vec<_>>().join(" "),
            images: writer.images,
            left_out: writer.left_out,
            more_left_out: writer.more_left_out,
        }
    }

    /// What was typed.
    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }

    /// The HTML a page shows: only what the closed list has, whole and balanced.
    #[must_use]
    pub fn clean(&self) -> &str {
        &self.clean
    }

    /// The words a visitor reads in it, for the search of the pages.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The images it shows, in order.
    #[must_use]
    pub fn images(&self) -> &[ImageId] {
        &self.images
    }

    /// The first [`MAX_LEFT_OUT`] things left out, in order.
    #[must_use]
    pub fn left_out(&self) -> &[HtmlLeftOut] {
        &self.left_out
    }

    /// How many things more were left out.
    #[must_use]
    pub const fn more_left_out(&self) -> usize {
        self.more_left_out
    }

    /// Whether a page shows nothing of it.
    #[must_use]
    pub fn shows_nothing(&self) -> bool {
        self.text.is_empty() && self.images.is_empty()
    }
}

/// The tags kept, each with the one written in its place.
const TAGS: [(&str, &str); 48] = [
    ("a", "a"),
    ("abbr", "abbr"),
    ("b", "b"),
    ("blockquote", "blockquote"),
    ("br", "br"),
    ("caption", "caption"),
    ("cite", "cite"),
    ("code", "code"),
    ("dd", "dd"),
    ("details", "details"),
    ("div", "div"),
    ("dl", "dl"),
    ("dt", "dt"),
    ("em", "em"),
    ("figcaption", "figcaption"),
    ("figure", "figure"),
    // The page's own title is the only first level.
    ("h1", "h2"),
    ("h2", "h2"),
    ("h3", "h3"),
    ("h4", "h4"),
    ("h5", "h5"),
    ("h6", "h6"),
    ("hr", "hr"),
    ("i", "i"),
    ("img", "img"),
    ("kbd", "kbd"),
    ("li", "li"),
    ("mark", "mark"),
    ("ol", "ol"),
    ("p", "p"),
    ("pre", "pre"),
    ("q", "q"),
    ("s", "s"),
    ("small", "small"),
    ("span", "span"),
    ("strong", "strong"),
    ("sub", "sub"),
    ("summary", "summary"),
    ("sup", "sup"),
    ("table", "table"),
    ("tbody", "tbody"),
    ("td", "td"),
    ("tfoot", "tfoot"),
    ("th", "th"),
    ("thead", "thead"),
    ("tr", "tr"),
    ("u", "u"),
    ("ul", "ul"),
];

const HEADINGS: [&str; 5] = ["h2", "h3", "h4", "h5", "h6"];
const CELLS: [&str; 2] = ["td", "th"];
const ROW_GROUPS: [&str; 3] = ["thead", "tbody", "tfoot"];
/// Tags that begin a block, and so end an open paragraph.
const BLOCKS: [&str; 16] = [
    "blockquote",
    "details",
    "div",
    "dl",
    "figcaption",
    "figure",
    "hr",
    "ol",
    "p",
    "pre",
    "summary",
    "table",
    "ul",
    "li",
    "dt",
    "dd",
];

/// A tag that goes with all it has.
struct UnsafeTag {
    /// How the tokenizer reads what is inside; `None` for other tags and text.
    raw: Option<RawKind>,
}

fn unsafe_tag(name: &str) -> Option<UnsafeTag> {
    let raw = match name {
        "script" => Some(RawKind::ScriptData),
        "style" | "iframe" | "noscript" | "noembed" | "noframes" | "xmp" => Some(RawKind::Rawtext),
        "textarea" | "title" => Some(RawKind::Rcdata),
        "form" | "button" | "select" | "input" | "object" | "embed" | "applet" | "frame"
        | "frameset" | "svg" | "math" | "template" | "head" | "link" | "meta" | "base" => None,
        _ => return None,
    };
    Some(UnsafeTag { raw })
}

/// Tags with nothing inside.
fn is_void(name: &str) -> bool {
    matches!(
        name,
        "br" | "hr" | "img" | "input" | "embed" | "frame" | "link" | "meta" | "base"
    )
}

/// Whether `name` fits inside `parent`, the innermost open tag.
fn fits(parent: Option<&str>, name: &str) -> bool {
    match parent {
        Some("table") => name == "caption" || name == "tr" || ROW_GROUPS.contains(&name),
        Some("thead" | "tbody" | "tfoot") => name == "tr",
        Some("tr") => CELLS.contains(&name),
        Some("ul" | "ol") => name == "li",
        Some("dl") => matches!(name, "dt" | "dd"),
        _ => {
            !matches!(name, "caption" | "tr" | "li" | "dt" | "dd")
                && !CELLS.contains(&name)
                && !ROW_GROUPS.contains(&name)
                && (name != "summary" || parent == Some("details"))
                && (name != "figcaption" || parent == Some("figure"))
        }
    }
}

struct Sink(RefCell<Writer>);

impl TokenSink for Sink {
    type Handle = ();

    fn process_token(&self, token: Token, line: u64) -> TokenSinkResult<()> {
        let mut writer = self.0.borrow_mut();
        match token {
            Token::TagToken(tag) => writer.tag(&tag, line),
            Token::CharacterTokens(text) => {
                writer.words(&text);
                TokenSinkResult::Continue
            }
            Token::DoctypeToken(_)
            | Token::CommentToken(_)
            | Token::NullCharacterToken
            | Token::EOFToken
            | Token::ParseError(_) => TokenSinkResult::Continue,
        }
    }
}

#[derive(Default)]
struct Writer {
    out: String,
    text: String,
    images: Vec<ImageId>,
    /// The tags open, the outermost first.
    open: Vec<&'static str>,
    /// The tag being left out with what is inside, and how deep it nests in itself.
    skipping: Option<(String, usize)>,
    left_out: Vec<HtmlLeftOut>,
    more_left_out: usize,
}

impl Writer {
    fn leave_out(&mut self, line: u64, name: &str, reason: HtmlReason) {
        if self.left_out.len() == MAX_LEFT_OUT {
            self.more_left_out += 1;
            return;
        }
        self.left_out.push(HtmlLeftOut {
            line,
            name: name.chars().take(MAX_NAME).collect(),
            reason,
        });
    }

    fn words(&mut self, words: &str) {
        if self.skipping.is_none() {
            self.text.push_str(words);
            escape(words, &mut self.out);
        }
    }

    fn tag(&mut self, tag: &Tag, line: u64) -> TokenSinkResult<()> {
        let name: &str = &tag.name;
        if let Some((skipped, depth)) = &mut self.skipping {
            if skipped == name {
                match tag.kind {
                    TagKind::StartTag => *depth += 1,
                    TagKind::EndTag if *depth == 0 => self.skipping = None,
                    TagKind::EndTag => *depth -= 1,
                }
            }
            return TokenSinkResult::Continue;
        }
        if tag.kind == TagKind::EndTag {
            self.end(name);
            return TokenSinkResult::Continue;
        }
        if let Some(UnsafeTag { raw }) = unsafe_tag(name) {
            self.leave_out(line, name, HtmlReason::Unsafe);
            if raw.is_some() || !(is_void(name) || tag.self_closing) {
                self.skipping = Some((name.to_owned(), 0));
            }
            return raw.map_or(TokenSinkResult::Continue, TokenSinkResult::RawData);
        }
        self.start(tag, line);
        TokenSinkResult::Continue
    }

    fn start(&mut self, tag: &Tag, line: u64) {
        let typed: &str = &tag.name;
        let Some(name) = TAGS
            .iter()
            .find_map(|(from, to)| (*from == typed).then_some(*to))
        else {
            return self.leave_out(line, typed, HtmlReason::Tag);
        };
        self.close_implied(name);
        let parent = self.open.last().copied();
        if CELLS.contains(&name)
            && parent.is_some_and(|open| open == "table" || ROW_GROUPS.contains(&open))
        {
            self.write_open("tr", "");
        }
        let nested_link = name == "a" && self.open.contains(&"a");
        if !fits(self.open.last().copied(), name) || nested_link || self.open.len() >= MAX_DEPTH {
            return self.leave_out(line, typed, HtmlReason::Misplaced);
        }
        if name == "img" {
            return self.image(tag, line);
        }
        let attributes = self.attributes(name, tag, line);
        if name == "a" && attributes.is_empty() {
            return self.leave_out(line, typed, HtmlReason::Link);
        }
        if name != "span" && !is_inline(name) {
            self.text.push(' ');
        }
        if is_void(name) {
            self.out.extend(["<", name, ">"]);
        } else {
            self.write_open(name, &attributes);
        }
    }

    fn write_open(&mut self, name: &'static str, attributes: &str) {
        self.out.extend(["<", name, attributes, ">"]);
        self.open.push(name);
    }

    /// The attributes kept of a tag written as `name`, each after a space.
    fn attributes(&mut self, name: &str, tag: &Tag, line: u64) -> String {
        let mut kept = String::new();
        for attribute in &tag.attrs {
            let key: &str = &attribute.name.local;
            let value = attribute.value.trim();
            let takes = match (name, key) {
                ("a", "href") => {
                    if !kept_address(value) {
                        // The caller says that the link was left out.
                        continue;
                    }
                    true
                }
                (_, "lang") => {
                    (1..=35).contains(&value.len())
                        && value
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                }
                ("abbr", "title") => !value.is_empty(),
                ("td" | "th", "colspan" | "rowspan") => within(value, 1, 50),
                ("th", "scope") => matches!(value, "col" | "row"),
                ("ol", "start") => within(value, 0, 9_999),
                _ => false,
            };
            if takes {
                kept.extend([" ", key, "=\""]);
                escape(value, &mut kept);
                kept.push('"');
            } else {
                self.leave_out(line, key, HtmlReason::Attribute);
            }
        }
        if name == "a" && !kept.contains(" href=") {
            kept.clear();
        }
        kept
    }

    fn image(&mut self, tag: &Tag, line: u64) {
        let value = |name: &str| {
            tag.attrs
                .iter()
                .find(|attribute| &*attribute.name.local == name)
                .map(|attribute| attribute.value.trim())
        };
        let described = value("alt").unwrap_or_default();
        let kept = value("src").and_then(ImageId::from_url);
        for attribute in &tag.attrs {
            let key: &str = &attribute.name.local;
            if !matches!(key, "src" | "alt") {
                self.leave_out(line, key, HtmlReason::Attribute);
            }
        }
        let Some(image) = kept else {
            self.leave_out(line, "img", HtmlReason::Image);
            return self.words(described);
        };
        self.out.extend(["<img src=\"", &image.url(), "\" alt=\""]);
        escape(described, &mut self.out);
        self.out.push_str("\">");
        self.images.push(image);
    }

    /// The closes HTML implies before a tag: a block ends the paragraph open, an item the item
    /// before it, a cell the cell before it.
    fn close_implied(&mut self, name: &str) {
        let (closes, stops): (&[&str], &[&str]) = match name {
            "li" => (&["li"], &["ul", "ol"]),
            "dt" | "dd" => (&["dt", "dd"], &["dl"]),
            "td" | "th" => (&CELLS, &["tr", "table"]),
            "tr" => (&["tr", "caption"], &["table"]),
            "thead" | "tbody" | "tfoot" => {
                (&["thead", "tbody", "tfoot", "tr", "caption"], &["table"])
            }
            heading if HEADINGS.contains(&heading) => (
                &["p", "h2", "h3", "h4", "h5", "h6"],
                &["td", "th", "caption"],
            ),
            block if BLOCKS.contains(&block) => (&["p"], &["td", "th", "caption"]),
            _ => return,
        };
        let from = self
            .open
            .iter()
            .rposition(|open| stops.contains(open))
            .map_or(0, |stop| stop + 1);
        let found = self
            .open
            .iter()
            .skip(from)
            .position(|open| closes.contains(open));
        if let Some(at) = found {
            self.close_to(from + at);
        }
    }

    fn end(&mut self, name: &str) {
        let name = if name == "h1" { "h2" } else { name };
        if name == "br" {
            // `</br>` is read as `<br>`, as browsers do, where a `<br>` fits.
            if fits(self.open.last().copied(), name) {
                self.out.push_str("<br>");
                self.text.push(' ');
            }
            return;
        }
        // What is inside a cell does not close what is around its table.
        let of_table = matches!(name, "table" | "tr" | "caption")
            || CELLS.contains(&name)
            || ROW_GROUPS.contains(&name);
        let from = if of_table {
            self.open
                .iter()
                .rposition(|open| *open == "table")
                .unwrap_or(0)
        } else {
            self.open
                .iter()
                .rposition(|open| CELLS.contains(open) || *open == "caption")
                .map_or(0, |cell| cell + 1)
        };
        let found = self.open.iter().skip(from).rposition(|open| *open == name);
        if let Some(at) = found {
            self.close_to(from + at);
        }
    }

    /// Closes every tag open from `at` on, the innermost first.
    fn close_to(&mut self, at: usize) {
        while self.open.len() > at {
            if let Some(name) = self.open.pop() {
                self.out.extend(["</", name, ">"]);
                if !is_inline(name) {
                    self.text.push(' ');
                }
            }
        }
    }
}

/// Whether the words before and after the tag can be one word.
fn is_inline(name: &str) -> bool {
    !(BLOCKS.contains(&name)
        || HEADINGS.contains(&name)
        || CELLS.contains(&name)
        || ROW_GROUPS.contains(&name)
        || matches!(name, "br" | "tr" | "caption"))
}

/// Whether `value` is a number from `least` to `most`.
fn within(value: &str, least: u32, most: u32) -> bool {
    value.bytes().all(|b| b.is_ascii_digit())
        && value
            .parse::<u32>()
            .is_ok_and(|number| (least..=most).contains(&number))
}

/// `text` as text of a page, or as a value between double quotes.
fn escape(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
}

#[cfg(test)]
#[path = "page_html/tests.rs"]
mod tests;
