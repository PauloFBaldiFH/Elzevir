// SPDX-License-Identifier: GPL-3.0-or-later
//! The Markdown of news and pages turned into HTML that can carry no script, no style
//! and no outside image (docs/specs/interface/news-and-pages.md, item 9), with the
//! notices of GitHub Flavored Markdown (page-builder.md, item 31).

use crate::I18n;
use pulldown_cmark::{
    BlockQuoteKind, CowStr, Event, HeadingLevel, Options, Parser, Tag, TagEnd, html,
};

/// The Markdown read in news and pages: `CommonMark` with tables, strikethrough and the
/// GFM notices (`> [!NOTE]` and the like).
const READ: Options = Options::ENABLE_TABLES
    .union(Options::ENABLE_STRIKETHROUGH)
    .union(Options::ENABLE_GFM);

/// What became of an image of the text.
#[derive(Clone, Copy)]
enum ImageAs {
    /// An image of the server itself, shown.
    Shown,
    /// An outside image, shown as a link to it with its description.
    Link,
    /// An address that is no link at all: the description alone.
    Text,
}

/// `text` as HTML, under the rules of item 9 of the specification: HTML written in the
/// text is text, a link keeps only a safe address, an image shows only from the server,
/// and headings start at the second level. A GFM notice is a box with its kind's label
/// in the interface language of `t`.
#[must_use]
pub fn markdown_html(t: &I18n, text: &str) -> String {
    let parser = Parser::new_ext(text, READ);
    // Whether each open link kept its address; links do not nest, images neither.
    let mut links: Vec<bool> = Vec::new();
    let mut images: Vec<ImageAs> = Vec::new();
    let events = parser.filter_map(|event| match event {
        Event::Html(markup) | Event::InlineHtml(markup) => Some(Event::Text(markup)),
        Event::Start(Tag::HtmlBlock) => Some(Event::Start(Tag::Paragraph)),
        Event::End(TagEnd::HtmlBlock) => Some(Event::End(TagEnd::Paragraph)),
        Event::Start(Tag::Heading {
            level,
            id,
            classes,
            attrs,
        }) => Some(Event::Start(Tag::Heading {
            level: lower(level),
            id,
            classes,
            attrs,
        })),
        Event::End(TagEnd::Heading(level)) => Some(Event::End(TagEnd::Heading(lower(level)))),
        Event::Start(Tag::Link {
            link_type,
            dest_url,
            title,
            id,
        }) => {
            let kept = safe_link(&dest_url);
            links.push(kept);
            kept.then_some(Event::Start(Tag::Link {
                link_type,
                dest_url,
                title,
                id,
            }))
        }
        Event::End(TagEnd::Link) => links.pop().unwrap_or(false).then_some(event),
        Event::Start(Tag::Image {
            link_type,
            dest_url,
            title,
            id,
        }) => {
            let shown = if same_site(&dest_url) {
                ImageAs::Shown
            } else if safe_link(&dest_url) {
                ImageAs::Link
            } else {
                ImageAs::Text
            };
            images.push(shown);
            match shown {
                ImageAs::Shown => Some(Event::Start(Tag::Image {
                    link_type,
                    dest_url,
                    title,
                    id,
                })),
                ImageAs::Link => Some(Event::Start(Tag::Link {
                    link_type,
                    dest_url,
                    title,
                    id,
                })),
                ImageAs::Text => None,
            }
        }
        Event::End(TagEnd::Image) => match images.pop() {
            Some(ImageAs::Shown) => Some(event),
            Some(ImageAs::Link) => Some(Event::End(TagEnd::Link)),
            Some(ImageAs::Text) | None => None,
        },
        Event::Start(Tag::BlockQuote(Some(kind))) => {
            Some(Event::Html(CowStr::from(notice_start(t, kind))))
        }
        Event::End(TagEnd::BlockQuote(Some(_))) => Some(Event::Html(CowStr::from("</div>\n"))),
        Event::InlineMath(math) | Event::DisplayMath(math) => {
            Some(Event::Text(CowStr::from(math.into_string())))
        }
        other => Some(other),
    });
    let mut out = String::with_capacity(text.len().saturating_mul(2));
    html::push_html(&mut out, events);
    out
}

/// `html`, from [`markdown_html`], with `words` in every place of `{words}`
/// (docs/specs/opac/searches-without-result.md, item 24): in an address as part of it, and
/// anywhere else as text, so what the public typed is never markup nor an address.
#[must_use]
pub fn with_words(html: &str, words: &str) -> String {
    // The address of a link has the mark percent-encoded.
    html.replace("%7Bwords%7D", &crate::url_encode(words))
        .replace("{words}", &escaped(words))
}

/// The opening of a notice box: its kind as a class and its label, which a reader
/// sees and hears before the text (the kind is not told by colour alone).
fn notice_start(t: &I18n, kind: BlockQuoteKind) -> String {
    let name = match kind {
        BlockQuoteKind::Note => "note",
        BlockQuoteKind::Tip => "tip",
        BlockQuoteKind::Important => "important",
        BlockQuoteKind::Warning => "warning",
        BlockQuoteKind::Caution => "caution",
    };
    let label = escaped(&t.get(&format!("markdown-notice-{name}")));
    format!(
        "<div class=\"md-notice md-notice-{name}\" role=\"note\">\n<p class=\"md-notice-label\">{label}</p>\n"
    )
}

/// `text` safe inside an element.
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            other => out.push(other),
        }
    }
    out
}

/// The heading one level down, since the page's own title is the first level.
const fn lower(level: HeadingLevel) -> HeadingLevel {
    match level {
        HeadingLevel::H1 => HeadingLevel::H2,
        HeadingLevel::H2 => HeadingLevel::H3,
        HeadingLevel::H3 => HeadingLevel::H4,
        HeadingLevel::H4 => HeadingLevel::H5,
        HeadingLevel::H5 | HeadingLevel::H6 => HeadingLevel::H6,
    }
}

/// Whether `url` has no space or control character, which browsers drop from an
/// address and which could turn `/\t/host` into another site's address.
fn plain(url: &str) -> bool {
    !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// A path of this server: one `/` and then anything but another `/` or `\`.
fn same_site(url: &str) -> bool {
    plain(url) && url.starts_with('/') && !url.starts_with("//") && !url.starts_with("/\\")
}

/// A link address the page may keep: `http`, `https`, `mailto`, `tel`, or a path of this
/// server.
fn safe_link(url: &str) -> bool {
    same_site(url)
        || plain(url)
            && ["http://", "https://", "mailto:", "tel:"]
                .iter()
                .any(|scheme| {
                    url.get(..scheme.len())
                        .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
                })
}

/// The first words of `text` as plain text, up to `max_chars` characters, for a news
/// item on the board (spec, item 11): Markdown marks go, links and images leave their
/// text, blocks run on with a space, and a cut text ends at a word with "…".
#[must_use]
pub fn markdown_excerpt(text: &str, max_chars: usize) -> String {
    let mut plain = String::new();
    for event in Parser::new_ext(text, READ) {
        match event {
            Event::Text(words)
            | Event::Code(words)
            | Event::Html(words)
            | Event::InlineHtml(words)
            | Event::InlineMath(words)
            | Event::DisplayMath(words) => plain.push_str(&words),
            Event::SoftBreak
            | Event::HardBreak
            | Event::Rule
            | Event::End(
                TagEnd::Paragraph
                | TagEnd::Heading(_)
                | TagEnd::Item
                | TagEnd::BlockQuote(_)
                | TagEnd::CodeBlock
                | TagEnd::HtmlBlock
                | TagEnd::List(_)
                | TagEnd::TableHead
                | TagEnd::TableRow
                | TagEnd::TableCell,
            ) => plain.push(' '),
            _ => {}
        }
    }
    let words: Vec<&str> = plain.split_whitespace().collect();
    let whole = words.join(" ");
    if whole.chars().count() <= max_chars {
        return whole;
    }
    // Room for the "…" that marks the cut.
    let room = max_chars.saturating_sub(1);
    let mut cut = String::new();
    for word in words {
        let needed = cut.chars().count() + usize::from(!cut.is_empty()) + word.chars().count();
        if needed > room {
            break;
        }
        if !cut.is_empty() {
            cut.push(' ');
        }
        cut.push_str(word);
    }
    if cut.is_empty() {
        // One word longer than the room: cut inside it.
        cut = whole.chars().take(room).collect();
    }
    let cut = cut.trim_end_matches([',', ';', ':', '.', '-']);
    format!("{cut}…")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn md(text: &str) -> String {
        markdown_html(&I18n::english().unwrap(), text)
    }

    #[test]
    fn a_gfm_notice_is_a_box_with_its_label() {
        for (marker, name, label) in [
            ("NOTE", "note", "Note"),
            ("TIP", "tip", "Tip"),
            ("IMPORTANT", "important", "Important"),
            ("WARNING", "warning", "Warning"),
            ("CAUTION", "caution", "Caution"),
        ] {
            assert_eq!(
                md(&format!("> [!{marker}]\n> Closed on **Monday**.")),
                format!(
                    "<div class=\"md-notice md-notice-{name}\" role=\"note\">\n\
                     <p class=\"md-notice-label\">{label}</p>\n\
                     <p>Closed on <strong>Monday</strong>.</p>\n</div>\n"
                )
            );
        }
        // Any other quote stays a quote, and HTML inside a notice is still text.
        assert_eq!(
            md("> [!OTHER]\n> x"),
            "<blockquote>\n<p>[!OTHER]\nx</p>\n</blockquote>\n"
        );
        assert_eq!(md("> plain"), "<blockquote>\n<p>plain</p>\n</blockquote>\n");
        assert!(md("> [!NOTE]\n> <script>x</script>").contains("&lt;script&gt;"));
        // The label speaks the reader's language.
        let portuguese = I18n::portuguese().unwrap();
        assert!(
            markdown_html(&portuguese, "> [!WARNING]\n> x")
                .contains("<p class=\"md-notice-label\">Aviso</p>")
        );
        // The board's excerpt keeps the words, not the marker.
        assert_eq!(
            markdown_excerpt("> [!TIP]\n> Bring a bag.", 80),
            "Bring a bag."
        );
    }

    #[test]
    fn markdown_becomes_html_with_headings_one_level_down() {
        assert_eq!(
            md("# Horário\n\nDe **segunda** a *sexta*.\n\n- um\n- dois"),
            "<h2>Horário</h2>\n<p>De <strong>segunda</strong> a <em>sexta</em>.</p>\n\
             <ul>\n<li>um</li>\n<li>dois</li>\n</ul>\n"
        );
        assert!(md("###### six").starts_with("<h6>"));
        assert!(md("| a | b |\n|---|---|\n| 1 | 2 |").contains("<table>"));
        assert!(md("~~old~~").contains("<del>old</del>"));
    }

    #[test]
    fn the_words_searched_are_text_and_part_of_an_address() {
        let html = md(
            "Nada para {words}? [WorldCat](https://example.org/search?q={words} \"{words}\") \
             ou [isto]({words})",
        );
        let shown = with_words(&html, "a\"><script>&b {words}");
        assert_eq!(
            shown,
            "<p>Nada para a&quot;&gt;&lt;script&gt;&amp;b {words}? \
             <a href=\"https://example.org/search?q=a%22%3E%3Cscript%3E%26b%20%7Bwords%7D\" \
             title=\"a&quot;&gt;&lt;script&gt;&amp;b {words}\">WorldCat</a> \
             ou isto</p>\n"
        );
        // Words that look like an address do not become one.
        let shown = with_words(&md("[isto]({words})"), "javascript:alert(1)");
        assert!(!shown.contains("javascript:"), "{shown}");
    }

    #[test]
    fn html_in_the_text_is_text() {
        let shown = md("<script>alert(1)</script>\n\nok <b onclick=\"x\">b</b>");
        assert!(!shown.contains("<script"), "{shown}");
        assert!(!shown.contains("<b "), "{shown}");
        assert!(
            shown.contains("&lt;script&gt;alert(1)&lt;/script&gt;"),
            "{shown}"
        );
        assert!(
            shown.contains("&lt;b onclick=\"x\"&gt;b&lt;/b&gt;"),
            "{shown}"
        );
    }

    #[test]
    fn only_safe_links_keep_their_address() {
        assert_eq!(
            md("[site](https://example.org/a?b=1&c=2)"),
            "<p><a href=\"https://example.org/a?b=1&amp;c=2\">site</a></p>\n"
        );
        assert!(md("[mail](mailto:a@b.org)").contains("href=\"mailto:a@b.org\""));
        assert!(md("[rules](/page/3)").contains("href=\"/page/3\""));
        for unsafe_link in [
            "[x](javascript:alert(1))",
            "[x](JaVaScRiPt:alert(1))",
            "[x](data:text/html;base64,PHNjcmlwdD4=)",
            "[x](//evil.example)",
            "[x](/\\evil.example)",
            "[x](</\t/evil.example>)",
            "[x](relative.html)",
            "<javascript:alert(1)>",
        ] {
            let shown = md(unsafe_link);
            assert!(!shown.contains("<a"), "{unsafe_link}: {shown}");
        }
        assert_eq!(md("[x](javascript:alert(1))"), "<p>x</p>\n");
    }

    #[test]
    fn images_show_only_from_the_server() {
        assert_eq!(
            md("![Fachada](/media/7)"),
            "<p><img src=\"/media/7\" alt=\"Fachada\" /></p>\n"
        );
        assert_eq!(
            md("![Logo](https://example.org/logo.png)"),
            "<p><a href=\"https://example.org/logo.png\">Logo</a></p>\n"
        );
        assert_eq!(md("![Pixel](data:image/png;base64,AAAA)"), "<p>Pixel</p>\n");
    }

    #[test]
    fn an_excerpt_is_plain_text_cut_at_a_word() {
        assert_eq!(
            markdown_excerpt("## Prazos\n\n- **14** dias\n- [Regras](/page/1) e `x`", 280),
            "Prazos 14 dias Regras e x"
        );
        assert_eq!(markdown_excerpt("<b>oi</b>", 280), "<b>oi</b>");
        assert_eq!(
            markdown_excerpt("**Fechados**, *hoje*.", 280),
            "Fechados, hoje."
        );
        let long = "palavra ".repeat(100);
        let cut = markdown_excerpt(&long, 280);
        assert!(cut.chars().count() <= 280, "{cut}");
        assert!(cut.ends_with("palavra…"), "{cut}");
        assert_eq!(markdown_excerpt("um, dois, três", 10), "um, dois…");
        assert_eq!(
            markdown_excerpt(&"a".repeat(20), 10),
            format!("{}…", "a".repeat(9))
        );
        assert_eq!(markdown_excerpt("", 280), "");
    }
}
