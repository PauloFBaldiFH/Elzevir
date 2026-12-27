// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's news and pages, written as HTML by its editor, turned into the Markdown the
//! Elzevir keeps (docs/specs/interface/news-and-pages.md, item 22).
//!
//! The HTML is read by html5ever's tokenizer, so entities and broken markup are read as
//! a browser reads them, and a small tree is built here with the few implicit closes
//! Koha's editor relies on. Only what item 22 lists becomes Markdown; anything else
//! keeps its text, and what could run or load something is dropped and counted.

use std::cell::RefCell;
use std::collections::BTreeMap;

use base64::Engine as _;
use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig};
use base64::engine::{DecodePaddingMode, general_purpose};
use html5ever::tendril::StrTendril;
use html5ever::tokenizer::states::RawKind;
use html5ever::tokenizer::{
    BufferQueue, Tag, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts,
};

use serde::{Deserialize, Serialize};

use crate::content_images::ImageBytes;

/// Deepest nesting of elements kept; deeper ones keep only their content.
pub const MAX_HTML_DEPTH: usize = 64;

/// Marks where an image the server keeps goes, until its address is known.
const IMAGE_START: char = '\u{E000}';
/// Ends an image mark.
const IMAGE_END: char = '\u{E001}';

/// What the switch drops from Koha's HTML, counted for the report (item 22).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum HtmlDropped {
    /// `script` and `noscript`, with their content.
    Script,
    /// `style` elements, with their content.
    Style,
    /// `iframe`, `frame` and `frameset`.
    Frame,
    /// `object`, `embed` and `applet`.
    Object,
    /// `form` and its controls.
    Form,
    /// `svg`, `math`, `template` and the document's `head`.
    Other,
    /// Elements with an event attribute (`onclick` and the like).
    EventAttribute,
    /// Elements with a `style` attribute: their colors and sizes.
    StyleAttribute,
    /// Links whose address is not `http`, `https`, `mailto`, `tel` or a path: their text
    /// stays.
    Link,
    /// Images that were neither written into the HTML as a PNG, JPEG, GIF or WebP of up
    /// to 5 MiB nor at an `http` or `https` address: their description stays.
    Image,
}

/// One Koha text turned into Markdown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaHtml {
    /// The Markdown, with a mark for each image of [`Self::images`].
    marked: String,
    /// The images written into the HTML (`data:`), for the server to keep, in order.
    pub images: Vec<ImageBytes>,
    /// What was dropped, by kind.
    pub dropped: BTreeMap<HtmlDropped, usize>,
    /// The text alone, its spaces collapsed, for a title the row lacks (item 23).
    pub plain: String,
}

impl KohaHtml {
    /// The Markdown, with each image at the address the server gave it: `urls[i]` is
    /// the address of `images[i]`.
    #[must_use]
    pub fn markdown(&self, urls: &[String]) -> String {
        let mut text = String::with_capacity(self.marked.len());
        let mut rest = self.marked.as_str();
        while let Some(start) = rest.find(IMAGE_START) {
            text.push_str(rest.get(..start).unwrap_or_default());
            let after = rest
                .get(start + IMAGE_START.len_utf8()..)
                .unwrap_or_default();
            let Some(end) = after.find(IMAGE_END) else {
                rest = after;
                continue;
            };
            let url = after
                .get(..end)
                .and_then(|index| index.parse::<usize>().ok())
                .and_then(|index| urls.get(index));
            text.push_str(url.map_or("", String::as_str));
            rest = after.get(end + IMAGE_END.len_utf8()..).unwrap_or_default();
        }
        text.push_str(rest);
        text
    }
}

/// Turns Koha's HTML into Markdown (item 22).
#[must_use]
pub fn html_to_markdown(html: &str) -> KohaHtml {
    let (nodes, mut dropped) = nodes_of(html);
    let mut writer = Writer {
        images: Vec::new(),
        dropped: &mut dropped,
        in_link: false,
        bold: false,
        italic: false,
    };
    let marked = join_blocks(&writer.blocks(&nodes));
    let images = writer.images;
    let mut plain = String::new();
    plain_text(&nodes, &mut plain);
    KohaHtml {
        marked,
        images,
        dropped,
        plain: collapse(&plain).trim().to_owned(),
    }
}

/// The nodes of the HTML, and what reading it dropped.
fn nodes_of(html: &str) -> (Vec<Node>, BTreeMap<HtmlDropped, usize>) {
    let sink = Sink {
        builder: RefCell::new(Builder {
            stack: vec![Element {
                name: "#root".to_owned(),
                attributes: Vec::new(),
                children: Vec::new(),
            }],
            ..Builder::default()
        }),
    };
    let input = BufferQueue::default();
    input.push_back(StrTendril::from_slice(html));
    let tokenizer = Tokenizer::new(sink, TokenizerOpts::default());
    // The sink never answers `Script`, so one feed reads the whole input.
    let _done = tokenizer.feed(&input);
    tokenizer.end();
    let Builder { stack, dropped, .. } = tokenizer.sink.builder.into_inner();
    (close_all(stack), dropped)
}

/// A node of the small tree.
#[derive(Debug)]
enum Node {
    Text(String),
    Element(Element),
}

#[derive(Debug)]
struct Element {
    name: String,
    /// `href`, `src`, `alt` and `start`: the only attributes read.
    attributes: Vec<(String, String)>,
    children: Vec<Node>,
}

impl Element {
    fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

/// Elements that never have content.
fn is_void(name: &str) -> bool {
    matches!(
        name,
        "area"
            | "base"
            | "br"
            | "col"
            | "hr"
            | "img"
            | "link"
            | "meta"
            | "source"
            | "track"
            | "wbr"
            | "param"
            | "embed"
            | "input"
    )
}

/// What a dropped element is counted as, and how the tokenizer reads its content.
fn dropped_kind(name: &str) -> Option<(HtmlDropped, Option<RawKind>)> {
    Some(match name {
        "script" => (HtmlDropped::Script, Some(RawKind::ScriptData)),
        "noscript" => (HtmlDropped::Script, Some(RawKind::Rawtext)),
        "style" => (HtmlDropped::Style, Some(RawKind::Rawtext)),
        "iframe" => (HtmlDropped::Frame, Some(RawKind::Rawtext)),
        "frame" | "frameset" => (HtmlDropped::Frame, None),
        "object" | "embed" | "applet" => (HtmlDropped::Object, None),
        "textarea" => (HtmlDropped::Form, Some(RawKind::Rcdata)),
        "form" | "input" | "button" | "select" => (HtmlDropped::Form, None),
        "title" => (HtmlDropped::Other, Some(RawKind::Rcdata)),
        "noembed" | "noframes" | "xmp" => (HtmlDropped::Other, Some(RawKind::Rawtext)),
        "svg" | "math" | "template" | "head" => (HtmlDropped::Other, None),
        _ => return None,
    })
}

/// Elements that start a block, closing an open paragraph.
fn is_block(name: &str) -> bool {
    matches!(
        name,
        "p" | "div"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "ul"
            | "ol"
            | "li"
            | "dl"
            | "dt"
            | "dd"
            | "table"
            | "blockquote"
            | "hr"
            | "pre"
            | "details"
            | "summary"
            | "section"
            | "article"
            | "aside"
            | "header"
            | "footer"
            | "main"
            | "nav"
            | "figure"
            | "figcaption"
            | "address"
            | "center"
            | "body"
            | "html"
    )
}

struct Sink {
    builder: RefCell<Builder>,
}

#[derive(Default)]
struct Builder {
    /// The open elements, the document's root first: it is never closed.
    stack: Vec<Element>,
    /// The dropped element being skipped, and how deep it nests in itself.
    skipping: Option<(String, usize)>,
    dropped: BTreeMap<HtmlDropped, usize>,
}

impl TokenSink for Sink {
    type Handle = ();

    fn process_token(&self, token: Token, _line: u64) -> TokenSinkResult<()> {
        let mut builder = self.builder.borrow_mut();
        match token {
            Token::TagToken(tag) => builder.tag(&tag),
            Token::CharacterTokens(text) => {
                builder.text(&text);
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

impl Builder {
    fn tag(&mut self, tag: &Tag) -> TokenSinkResult<()> {
        let name = tag.name.to_string();
        if let Some((skipped, depth)) = &mut self.skipping {
            if *skipped == name {
                match tag.kind {
                    TagKind::StartTag => *depth += 1,
                    TagKind::EndTag if *depth == 0 => self.skipping = None,
                    TagKind::EndTag => *depth -= 1,
                }
            }
            return TokenSinkResult::Continue;
        }
        match tag.kind {
            TagKind::StartTag => self.start(name, tag),
            TagKind::EndTag if name == "br" => {
                // `</br>` is read as `<br>`, as browsers do.
                self.push(Node::Element(Element {
                    name,
                    attributes: Vec::new(),
                    children: Vec::new(),
                }));
                TokenSinkResult::Continue
            }
            TagKind::EndTag => {
                self.end(&name);
                TokenSinkResult::Continue
            }
        }
    }

    fn start(&mut self, name: String, tag: &Tag) -> TokenSinkResult<()> {
        if let Some((kind, raw)) = dropped_kind(&name) {
            *self.dropped.entry(kind).or_default() += 1;
            if !is_void(&name) && !tag.self_closing {
                self.skipping = Some((name, 0));
            }
            return raw.map_or(TokenSinkResult::Continue, TokenSinkResult::RawData);
        }
        let mut attributes = Vec::new();
        let (mut events, mut style) = (false, false);
        for attribute in &tag.attrs {
            let key = attribute.name.local.to_string();
            events |= key.starts_with("on");
            style |= key == "style";
            if matches!(key.as_str(), "href" | "src" | "alt" | "start") {
                attributes.push((key, attribute.value.to_string()));
            }
        }
        if events {
            *self.dropped.entry(HtmlDropped::EventAttribute).or_default() += 1;
        }
        if style {
            *self.dropped.entry(HtmlDropped::StyleAttribute).or_default() += 1;
        }
        self.close_implied(&name);
        let element = Element {
            name,
            attributes,
            children: Vec::new(),
        };
        if is_void(&element.name) || tag.self_closing {
            self.push(Node::Element(element));
        } else if self.stack.len() < MAX_HTML_DEPTH {
            self.stack.push(element);
        }
        TokenSinkResult::Continue
    }

    /// The closes HTML implies: a block closes an open paragraph, an item the item
    /// before it, a cell the cell before it and a row the row before it.
    fn close_implied(&mut self, name: &str) {
        let (closes, stops): (&[&str], &[&str]) = match name {
            "li" => (&["li"], &["ul", "ol", "table"]),
            "dt" | "dd" => (&["dt", "dd"], &["dl", "table"]),
            "td" | "th" => (&["td", "th"], &["tr", "table"]),
            "tr" => (&["tr"], &["table"]),
            block if is_block(block) => (&["p"], &["table", "td", "th", "li", "button"]),
            _ => return,
        };
        let found = self
            .stack
            .iter()
            .rposition(|open| closes.contains(&open.name.as_str()));
        let stopped = self
            .stack
            .iter()
            .rposition(|open| stops.contains(&open.name.as_str()));
        if let Some(at) = found
            && stopped.is_none_or(|stop| stop < at)
        {
            self.close_to(at);
        }
    }

    fn end(&mut self, name: &str) {
        if let Some(at) = self.stack.iter().rposition(|open| open.name == name)
            && at > 0
        {
            self.close_to(at);
        }
    }

    /// Closes the elements open from `at` up, each into its parent; never the root.
    fn close_to(&mut self, at: usize) {
        while self.stack.len() > at.max(1) {
            let Some(element) = self.stack.pop() else {
                return;
            };
            self.push(Node::Element(element));
        }
    }

    fn push(&mut self, node: Node) {
        // The root is never closed, so there is always an open element.
        if let Some(open) = self.stack.last_mut() {
            open.children.push(node);
        }
    }

    fn text(&mut self, text: &str) {
        if self.skipping.is_some() {
            return;
        }
        if let Some(children) = self.stack.last_mut().map(|open| &mut open.children) {
            match children.last_mut() {
                Some(Node::Text(last)) => last.push_str(text),
                _ => children.push(Node::Text(text.to_owned())),
            }
        }
    }
}

/// The tree once every open element is closed.
fn close_all(mut stack: Vec<Element>) -> Vec<Node> {
    while stack.len() > 1 {
        if let Some(element) = stack.pop()
            && let Some(parent) = stack.last_mut()
        {
            parent.children.push(Node::Element(element));
        }
    }
    stack.pop().map(|root| root.children).unwrap_or_default()
}

/// The text alone of Koha's HTML, one line for each paragraph or break, with the address of
/// each link after what it says.
#[must_use]
pub(super) fn html_to_lines(html: &str) -> String {
    let mut text = String::new();
    lines_of(&nodes_of(html).0, &mut text);
    let lines: Vec<String> = (text.split('\n'))
        .map(|line| collapse(line).trim().to_owned())
        .filter(|line| !line.is_empty())
        .collect();
    lines.join("\n")
}

fn lines_of(nodes: &[Node], text: &mut String) {
    for node in nodes {
        match node {
            // A line end of the HTML is a space.
            Node::Text(words) => text.push_str(&words.replace(['\n', '\r'], " ")),
            Node::Element(element) => {
                let block = matches!(
                    element.name.as_str(),
                    "p" | "div"
                        | "br"
                        | "li"
                        | "ul"
                        | "ol"
                        | "tr"
                        | "table"
                        | "blockquote"
                        | "hr"
                        | "h1"
                        | "h2"
                        | "h3"
                        | "h4"
                        | "h5"
                        | "h6"
                );
                if block {
                    text.push('\n');
                }
                lines_of(&element.children, text);
                let address = element.attribute("href").map(str::trim);
                if let Some(address) = address.filter(|href| kept_address(href, true))
                    && !text.ends_with(address)
                {
                    text.push_str(" (");
                    text.push_str(address);
                    text.push(')');
                }
                if block {
                    text.push('\n');
                }
            }
        }
    }
}

fn plain_text(nodes: &[Node], text: &mut String) {
    for node in nodes {
        match node {
            Node::Text(words) => text.push_str(words),
            Node::Element(element) => {
                text.push(' ');
                plain_text(&element.children, text);
                text.push(' ');
            }
        }
    }
}

/// Collapses runs of spaces, line ends and no-break spaces into one space.
fn collapse(text: &str) -> String {
    let mut collapsed = String::with_capacity(text.len());
    let mut space = false;
    for character in text.chars() {
        if character.is_whitespace() {
            space = true;
        } else {
            if space {
                collapsed.push(' ');
            }
            space = false;
            collapsed.push(character);
        }
    }
    if space {
        collapsed.push(' ');
    }
    collapsed
}

/// A block of Markdown, and whether it is a list, which joins its item tightly.
struct Block {
    text: String,
    list: bool,
}

fn join_blocks(blocks: &[Block]) -> String {
    let mut text = String::new();
    for block in blocks {
        if !text.is_empty() {
            text.push_str("\n\n");
        }
        text.push_str(&block.text);
    }
    text
}

struct Writer<'a> {
    images: Vec<ImageBytes>,
    dropped: &'a mut BTreeMap<HtmlDropped, usize>,
    in_link: bool,
    bold: bool,
    italic: bool,
}

impl Writer<'_> {
    fn count(&mut self, kind: HtmlDropped) {
        *self.dropped.entry(kind).or_default() += 1;
    }

    /// The blocks of `nodes`; runs of inline nodes become paragraphs.
    fn blocks(&mut self, nodes: &[Node]) -> Vec<Block> {
        let mut blocks = Vec::new();
        let mut run: Vec<&Node> = Vec::new();
        for node in nodes {
            match node {
                Node::Element(element) if is_block(&element.name) => {
                    self.paragraphs(&run, &mut blocks);
                    run.clear();
                    self.block(element, &mut blocks);
                }
                inline => run.push(inline),
            }
        }
        self.paragraphs(&run, &mut blocks);
        blocks
    }

    fn block(&mut self, element: &Element, blocks: &mut Vec<Block>) {
        let plain = |text: String| Block { text, list: false };
        match element.name.as_str() {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let level = element
                    .name
                    .get(1..)
                    .and_then(|n| n.parse().ok())
                    .unwrap_or(1);
                let text = one_line(&self.inline(&element.children));
                if !text.is_empty() {
                    let text = match text.strip_suffix('#') {
                        Some(start) => format!("{start}\\#"),
                        None => text,
                    };
                    blocks.push(plain(format!(
                        "{} {}",
                        "#".repeat(level),
                        line_start(&text)
                    )));
                }
            }
            "blockquote" => {
                let inner = join_blocks(&self.blocks(&element.children));
                if !inner.is_empty() {
                    let quoted: Vec<String> = inner
                        .lines()
                        .map(|line| {
                            if line.is_empty() {
                                ">".to_owned()
                            } else {
                                format!("> {line}")
                            }
                        })
                        .collect();
                    blocks.push(plain(quoted.join("\n")));
                }
            }
            "ul" | "ol" => {
                if let Some(list) = self.list(element) {
                    blocks.push(Block {
                        text: list,
                        list: true,
                    });
                }
            }
            "hr" => blocks.push(plain("---".to_owned())),
            "table" => {
                if let Some(table) = self.table(element) {
                    blocks.push(plain(table));
                }
            }
            "pre" => {
                let mut raw = String::new();
                plain_text(&element.children, &mut raw);
                let lines: Vec<String> = raw
                    .lines()
                    .map(|line| line_start(escape(&collapse(line)).trim()))
                    .collect();
                let text = lines.join("\\\n");
                if !text.trim().is_empty() {
                    blocks.push(plain(text.trim_matches(['\\', '\n']).to_owned()));
                }
            }
            _ => blocks.extend(self.blocks(&element.children)),
        }
    }

    fn list(&mut self, element: &Element) -> Option<String> {
        let ordered = element.name == "ol";
        let mut number: u64 = element
            .attribute("start")
            .and_then(|start| start.trim().parse().ok())
            .unwrap_or(1);
        let mut items = Vec::new();
        let mut loose = false;
        for child in &element.children {
            let Node::Element(item) = child else {
                continue;
            };
            let blocks = if item.name == "li" {
                self.blocks(&item.children)
            } else {
                self.blocks(std::slice::from_ref(child))
            };
            let mut text = String::new();
            for (index, block) in blocks.iter().enumerate() {
                if index > 0 {
                    let tight = block.list;
                    loose |= !tight;
                    text.push_str(if tight { "\n" } else { "\n\n" });
                }
                text.push_str(&block.text);
            }
            if text.is_empty() {
                continue;
            }
            let marker = if ordered {
                format!("{number}.")
            } else {
                "-".to_owned()
            };
            number = number.saturating_add(1);
            let indent = " ".repeat(marker.len() + 1);
            let mut lines = text.lines();
            let mut written = format!("{marker} {}", lines.next().unwrap_or_default());
            for line in lines {
                written.push('\n');
                if !line.is_empty() {
                    written.push_str(&indent);
                    written.push_str(line);
                }
            }
            items.push(written);
        }
        (!items.is_empty()).then(|| items.join(if loose { "\n\n" } else { "\n" }))
    }

    fn table(&mut self, element: &Element) -> Option<String> {
        let mut rows = Vec::new();
        collect_rows(&element.children, &mut rows);
        let rows: Vec<Vec<String>> = rows
            .into_iter()
            .map(|row| {
                row.children
                    .iter()
                    .filter_map(|cell| match cell {
                        Node::Element(cell) if matches!(cell.name.as_str(), "td" | "th") => {
                            let text = join_blocks(&self.blocks(&cell.children));
                            Some(one_line(&text.replace("\\\n", " ")))
                        }
                        _ => None,
                    })
                    .collect()
            })
            .filter(|row: &Vec<String>| !row.is_empty())
            .collect();
        let columns = rows.iter().map(Vec::len).max()?;
        let mut lines = Vec::with_capacity(rows.len() + 1);
        for (index, row) in rows.iter().enumerate() {
            let mut cells = row.clone();
            cells.resize(columns, String::new());
            lines.push(format!("| {} |", cells.join(" | ")));
            if index == 0 {
                lines.push(format!("|{}", " --- |".repeat(columns)));
            }
        }
        Some(lines.join("\n"))
    }

    /// The paragraphs of a run of inline nodes: a blank line in it splits them.
    fn paragraphs(&mut self, run: &[&Node], blocks: &mut Vec<Block>) {
        if run.is_empty() {
            return;
        }
        let text = self.inline_refs(run);
        let mut lines: Vec<String> = Vec::new();
        for line in text
            .split('\n')
            .map(|line| collapse(line).trim().to_owned())
        {
            if line.is_empty() {
                if !lines.is_empty() {
                    blocks.push(Block {
                        text: lines.join("\\\n"),
                        list: false,
                    });
                    lines.clear();
                }
            } else {
                lines.push(line_start(&line));
            }
        }
        if !lines.is_empty() {
            blocks.push(Block {
                text: lines.join("\\\n"),
                list: false,
            });
        }
    }

    fn inline(&mut self, nodes: &[Node]) -> String {
        let refs: Vec<&Node> = nodes.iter().collect();
        self.inline_refs(&refs)
    }

    /// Inline Markdown, where `\n` is a line break and a blank line a new paragraph.
    fn inline_refs(&mut self, nodes: &[&Node]) -> String {
        let mut text = String::new();
        for node in nodes {
            match node {
                Node::Text(words) => text.push_str(&escape(&collapse(words))),
                Node::Element(element) => self.element(element, &mut text),
            }
        }
        text
    }

    fn element(&mut self, element: &Element, text: &mut String) {
        match element.name.as_str() {
            "br" => text.push('\n'),
            "strong" | "b" if !self.bold => {
                self.bold = true;
                let inner = self.inline(&element.children);
                self.bold = false;
                text.push_str(&wrap(&inner, "**"));
            }
            "em" | "i" if !self.italic => {
                self.italic = true;
                let inner = self.inline(&element.children);
                self.italic = false;
                text.push_str(&wrap(&inner, "*"));
            }
            "a" => self.link(element, text),
            "img" => self.image(element, text),
            name if is_block(name) => {
                // A block inside an inline element keeps its own lines.
                text.push('\n');
                text.push_str(&self.inline(&element.children));
                text.push('\n');
            }
            _ => text.push_str(&self.inline(&element.children)),
        }
    }

    fn link(&mut self, element: &Element, text: &mut String) {
        let href = element.attribute("href").map(str::trim);
        let address = href.filter(|href| kept_address(href, true));
        if href.is_some() && address.is_none() {
            self.count(HtmlDropped::Link);
        }
        let (Some(address), false) = (address, self.in_link) else {
            text.push_str(&self.inline(&element.children));
            return;
        };
        self.in_link = true;
        let inner = one_line(&self.inline(&element.children));
        self.in_link = false;
        let label = if inner.is_empty() {
            escape(address)
        } else {
            inner
        };
        text.push_str(&markdown_link(&label, address));
    }

    fn image(&mut self, element: &Element, text: &mut String) {
        let alt = escape(collapse(element.attribute("alt").unwrap_or_default()).trim());
        let src = element.attribute("src").map(str::trim).unwrap_or_default();
        if let Some(data) = src.strip_prefix("data:") {
            if let Some(image) = data_image(data) {
                let index = self.images.len();
                self.images.push(image);
                text.push_str(&kept_image(&alt, index));
            } else {
                self.count(HtmlDropped::Image);
                text.push_str(&alt);
            }
        } else if kept_address(src, false) && !self.in_link {
            // The page loads no image from elsewhere (item 9): it becomes a link.
            let label = if alt.is_empty() { escape(src) } else { alt };
            text.push_str(&markdown_link(&label, src));
        } else {
            if !kept_address(src, false) {
                self.count(HtmlDropped::Image);
            }
            text.push_str(&alt);
        }
    }
}

/// A Markdown link.
fn markdown_link(label: &str, address: &str) -> String {
    format!("[{label}]({})", destination(address))
}

/// A Markdown image marked for the address the server will give it.
fn kept_image(alt: &str, index: usize) -> String {
    format!("![{alt}]({IMAGE_START}{index}{IMAGE_END})")
}

fn collect_rows<'a>(nodes: &'a [Node], rows: &mut Vec<&'a Element>) {
    for node in nodes {
        if let Node::Element(element) = node {
            match element.name.as_str() {
                "tr" => rows.push(element),
                "thead" | "tbody" | "tfoot" => collect_rows(&element.children, rows),
                _ => {}
            }
        }
    }
}

/// An image written into the HTML: base64, then a kind the server keeps.
fn data_image(data: &str) -> Option<ImageBytes> {
    const LENIENT: GeneralPurpose = GeneralPurpose::new(
        &base64::alphabet::STANDARD,
        GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
    );
    let (header, payload) = data.split_once(',')?;
    if !header.ends_with(";base64") {
        return None;
    }
    let payload: String = payload.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = LENIENT
        .decode(&payload)
        .or_else(|_| general_purpose::URL_SAFE.decode(&payload))
        .ok()?;
    ImageBytes::new(bytes).ok()
}

/// Whether an address is kept: `http` and `https` always, `mailto` and `tel` for links,
/// and a path of the same site (item 9).
fn kept_address(address: &str, link: bool) -> bool {
    let lower = address.to_ascii_lowercase();
    lower.starts_with("http://")
        || lower.starts_with("https://")
        || (link && (lower.starts_with("mailto:") || lower.starts_with("tel:")))
        || (address.starts_with('/') && !address.starts_with("//"))
}

/// A link destination with the characters Markdown would read differently encoded.
fn destination(address: &str) -> String {
    let mut encoded = String::with_capacity(address.len());
    for character in address.chars() {
        match character {
            ' ' => encoded.push_str("%20"),
            '(' => encoded.push_str("%28"),
            ')' => encoded.push_str("%29"),
            '<' => encoded.push_str("%3C"),
            '>' => encoded.push_str("%3E"),
            '\\' => encoded.push_str("%5C"),
            IMAGE_START | IMAGE_END => {}
            control if control.is_control() => {}
            other => encoded.push(other),
        }
    }
    encoded
}

/// Text with the characters Markdown reads as marks escaped.
fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '|' | '~' => {
                escaped.push('\\');
                escaped.push(character);
            }
            '&' if characters
                .peek()
                .is_some_and(|next| next.is_ascii_alphanumeric() || *next == '#') =>
            {
                escaped.push_str("\\&");
            }
            IMAGE_START | IMAGE_END => escaped.push(char::REPLACEMENT_CHARACTER),
            other => escaped.push(other),
        }
    }
    escaped
}

/// A line that would start a heading, list, rule or quote has its first mark escaped.
fn line_start(line: &str) -> String {
    // A mark starts a block only when a space or the line's end follows it.
    let ends_mark = |rest: &str| rest.is_empty() || rest.starts_with(' ');
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    if (1..=9).contains(&digits)
        && let Some(mark @ ('.' | ')')) = line.chars().nth(digits)
        && ends_mark(line.get(digits + 1..).unwrap_or_default())
    {
        return format!(
            "{}\\{mark}{}",
            line.get(..digits).unwrap_or_default(),
            line.get(digits + 1..).unwrap_or_default()
        );
    }
    let only = |mark: char| line.chars().all(|c| c == mark || c == ' ');
    let hashes = line.chars().take_while(|c| *c == '#').count();
    let starts_block = match line.chars().next() {
        Some('>') => true,
        Some('#') => hashes <= 6 && ends_mark(line.get(hashes..).unwrap_or_default()),
        Some('+') => ends_mark(line.get(1..).unwrap_or_default()),
        Some('-') => ends_mark(line.get(1..).unwrap_or_default()) || only('-'),
        Some('=') => only('='),
        _ => false,
    };
    if starts_block {
        format!("\\{line}")
    } else {
        line.to_owned()
    }
}

/// Inline Markdown on one line: breaks become spaces.
fn one_line(text: &str) -> String {
    collapse(&text.replace('\n', " ")).trim().to_owned()
}

/// Wraps each line of `inner` in `mark`, with its spaces outside the marks, so that
/// emphasis never starts or ends next to a space and never spans a paragraph.
fn wrap(inner: &str, mark: &str) -> String {
    inner
        .split('\n')
        .map(|line| {
            let core = line.trim();
            if core.is_empty() {
                return line.to_owned();
            }
            let start = line.len() - line.trim_start().len();
            let lead = line.get(..start).unwrap_or_default();
            let trail = line.get(start + core.len()..).unwrap_or_default();
            format!("{lead}{mark}{core}{mark}{trail}")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests;
