// SPDX-License-Identifier: GPL-3.0-or-later
//! The Markdown of news and pages turned into HTML that can carry no script, no style
//! and no outside image (docs/specs/interface/news-and-pages.md, item 9).

use pulldown_cmark::{CowStr, Event, HeadingLevel, Options, Parser, Tag, TagEnd, html};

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
/// and headings start at the second level.
#[must_use]
pub fn markdown_html(text: &str) -> String {
    let parser = Parser::new_ext(text, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH);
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
        Event::InlineMath(math) | Event::DisplayMath(math) => {
            Some(Event::Text(CowStr::from(math.into_string())))
        }
        other => Some(other),
    });
    let mut out = String::with_capacity(text.len().saturating_mul(2));
    html::push_html(&mut out, events);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_becomes_html_with_headings_one_level_down() {
        assert_eq!(
            markdown_html("# Horário\n\nDe **segunda** a *sexta*.\n\n- um\n- dois"),
            "<h2>Horário</h2>\n<p>De <strong>segunda</strong> a <em>sexta</em>.</p>\n\
             <ul>\n<li>um</li>\n<li>dois</li>\n</ul>\n"
        );
        assert!(markdown_html("###### six").starts_with("<h6>"));
        assert!(markdown_html("| a | b |\n|---|---|\n| 1 | 2 |").contains("<table>"));
        assert!(markdown_html("~~old~~").contains("<del>old</del>"));
    }

    #[test]
    fn html_in_the_text_is_text() {
        let shown = markdown_html("<script>alert(1)</script>\n\nok <b onclick=\"x\">b</b>");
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
            markdown_html("[site](https://example.org/a?b=1&c=2)"),
            "<p><a href=\"https://example.org/a?b=1&amp;c=2\">site</a></p>\n"
        );
        assert!(markdown_html("[mail](mailto:a@b.org)").contains("href=\"mailto:a@b.org\""));
        assert!(markdown_html("[rules](/page/3)").contains("href=\"/page/3\""));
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
            let shown = markdown_html(unsafe_link);
            assert!(!shown.contains("<a"), "{unsafe_link}: {shown}");
        }
        assert_eq!(markdown_html("[x](javascript:alert(1))"), "<p>x</p>\n");
    }

    #[test]
    fn images_show_only_from_the_server() {
        assert_eq!(
            markdown_html("![Fachada](/media/7)"),
            "<p><img src=\"/media/7\" alt=\"Fachada\" /></p>\n"
        );
        assert_eq!(
            markdown_html("![Logo](https://example.org/logo.png)"),
            "<p><a href=\"https://example.org/logo.png\">Logo</a></p>\n"
        );
        assert_eq!(
            markdown_html("![Pixel](data:image/png;base64,AAAA)"),
            "<p>Pixel</p>\n"
        );
    }
}
