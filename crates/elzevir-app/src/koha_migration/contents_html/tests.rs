// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's HTML into Markdown (news-and-pages.md, item 22). Each case is checked on the
//! HTML that `CommonMark` renders from the Markdown, so escaping mistakes show.

use base64::Engine as _;
use proptest::prelude::*;
use pulldown_cmark::{Event, Options, Parser, html};

use super::*;
use crate::content_images::ImageType;

/// The Markdown as the reader's page renders it: tables and strikethrough on.
fn rendered(markdown: &str) -> String {
    let mut page = String::new();
    html::push_html(
        &mut page,
        Parser::new_ext(
            markdown,
            Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH,
        ),
    );
    page.trim().to_owned()
}

fn markdown(html: &str) -> String {
    html_to_markdown(html).markdown(&[])
}

fn page(html: &str) -> String {
    rendered(&markdown(html))
}

fn png() -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend_from_slice(&[0; 32]);
    bytes
}

#[test]
fn paragraphs_breaks_bold_and_italics_become_markdown() {
    let html = "<p dir=\"ltr\" style=\"color:red\"><span>Hor&aacute;rio:&nbsp;<strong> \
                segunda a sexta </strong></span><br>das 8h &agrave;s 17h &ndash; <em>exceto \
                feriados</em></p><p>&nbsp;</p><p>Outro par&aacute;grafo</p>";
    assert_eq!(
        markdown(html),
        "Horário: **segunda a sexta**\\\ndas 8h às 17h – *exceto feriados*\n\nOutro parágrafo"
    );
    assert_eq!(
        page(html),
        "<p>Horário: <strong>segunda a sexta</strong><br />\ndas 8h às 17h – <em>exceto \
         feriados</em></p>\n<p>Outro parágrafo</p>"
    );
}

#[test]
fn two_breaks_split_a_paragraph_and_end_breaks_go() {
    assert_eq!(markdown("<p><br>um<br><br>dois<br></p>"), "um\n\ndois");
}

#[test]
fn headings_start_at_the_first_level_and_keep_one_line() {
    assert_eq!(
        markdown("<h1>Regras<br>de uso</h1><h3>Prazo #</h3><h2> </h2>"),
        "# Regras de uso\n\n### Prazo \\#"
    );
}

#[test]
fn lists_nest_and_keep_their_numbers() {
    let html = "<ul><li>Livros<ul><li>7 dias</li><li>2 renovações</li></ul></li>\
                <li><strong>Revistas</strong></li><li></li></ul><ol start=\"3\"><li>três</li>\
                <li>quatro</li></ol>";
    assert_eq!(
        markdown(html),
        "- Livros\n  - 7 dias\n  - 2 renovações\n- **Revistas**\n\n3. três\n4. quatro"
    );
    assert_eq!(
        page(html),
        "<ul>\n<li>Livros\n<ul>\n<li>7 dias</li>\n<li>2 renovações</li>\n</ul>\n</li>\n\
         <li><strong>Revistas</strong></li>\n</ul>\n<ol start=\"3\">\n<li>três</li>\n\
         <li>quatro</li>\n</ol>"
    );
}

#[test]
fn an_item_with_two_paragraphs_makes_a_loose_list() {
    assert_eq!(
        markdown("<ol><li><p>um</p><p>mais</p></li><li>dois</li></ol>"),
        "1. um\n\n   mais\n\n2. dois"
    );
}

#[test]
fn links_keep_only_addresses_the_page_accepts() {
    let converted = html_to_markdown(
        "<p><a href=\"https://example.org/a b(1)\" target=\"_blank\">site</a> \
         <a href=\"mailto:biblioteca@example.org\">e-mail</a> <a href=\"/news\"></a> \
         <a href=\"javascript:alert(1)\">clique</a> <a href=\"#topo\">topo</a> \
         <a id=\"marca\">marca</a></p>",
    );
    assert_eq!(
        converted.markdown(&[]),
        "[site](https://example.org/a%20b%281%29) [e-mail](mailto:biblioteca@example.org) \
         [/news](/news) clique topo marca"
    );
    assert_eq!(converted.dropped.get(&HtmlDropped::Link), Some(&2));
}

#[test]
fn an_image_written_into_the_html_is_kept_by_the_server() {
    let data = general_purpose::STANDARD.encode(png());
    let converted = html_to_markdown(&format!(
        "<p>Fachada: <img src=\"data:image/png;base64,{data}\" alt=\"Prédio [novo]\" \
         width=\"300\"></p><p><img src=\"data:image/svg+xml;base64,PHN2Zz4=\" alt=\"logo\"></p>"
    ));
    assert_eq!(converted.images.len(), 1);
    assert_eq!(converted.images[0].kind(), ImageType::Png);
    assert_eq!(
        converted.markdown(&["/media/7".to_owned()]),
        "Fachada: ![Prédio \\[novo\\]](/media/7)\n\nlogo"
    );
    assert_eq!(converted.dropped.get(&HtmlDropped::Image), Some(&1));
}

#[test]
fn an_outside_image_becomes_a_link() {
    let converted = html_to_markdown(
        "<p><img src=\"https://example.org/capa.jpg\" alt=\"Capa\"> \
         <img src=\"https://example.org/sem.jpg\"> <img src=\"ftp://x/y.png\" alt=\"ftp\"></p>",
    );
    assert_eq!(
        converted.markdown(&[]),
        "[Capa](https://example.org/capa.jpg) \
         [https://example.org/sem.jpg](https://example.org/sem.jpg) ftp"
    );
    assert_eq!(converted.dropped.get(&HtmlDropped::Image), Some(&1));
}

#[test]
fn scripts_styles_frames_and_forms_go_with_their_content() {
    let converted = html_to_markdown(
        "<style>p { color: red }</style><p onclick=\"x()\">Texto</p>\
         <script>document.write('<b>oi</b>')</script>\
         <iframe src=\"https://maps.example.org\"><p>mapa</p></iframe>\
         <form><input name=\"q\"><button>Buscar</button></form><object>obj</object>\
         <div onmouseover=\"a()\" onmouseout=\"b()\" style=\"x\">Fim</div>",
    );
    assert_eq!(converted.markdown(&[]), "Texto\n\nFim");
    let count = |kind| converted.dropped.get(&kind).copied().unwrap_or(0);
    assert_eq!(count(HtmlDropped::Style), 1);
    assert_eq!(count(HtmlDropped::Script), 1);
    assert_eq!(count(HtmlDropped::Frame), 1);
    assert_eq!(count(HtmlDropped::Form), 1);
    assert_eq!(count(HtmlDropped::Object), 1);
    assert_eq!(count(HtmlDropped::EventAttribute), 2);
    assert_eq!(count(HtmlDropped::StyleAttribute), 1);
    assert_eq!(converted.plain, "Texto Fim");
}

#[test]
fn tables_become_pipe_tables() {
    let html = "<table border=\"1\"><tbody><tr><td><strong>Material</strong></td>\
                <td>Prazo</td></tr><tr><td>Livro | geral</td><td><p>7</p><p>dias</p></td>\
                </tr><tr><td>DVD</td></tr></tbody></table>";
    assert_eq!(
        markdown(html),
        "| **Material** | Prazo |\n| --- | --- |\n| Livro \\| geral | 7 dias |\n| DVD |  |"
    );
    assert!(page(html).starts_with("<table>"));
}

#[test]
fn text_that_looks_like_markdown_stays_text() {
    let html = "<p>2026. Ano</p><p># não é título</p><p>- nem lista</p>\
                <p>*a* _b_ [c](d) `e` ~f~ &lt;b&gt;g&lt;/b&gt; &amp;copy; 5 &gt; 3 a\\b</p>";
    assert_eq!(
        page(html),
        "<p>2026. Ano</p>\n<p># não é título</p>\n<p>- nem lista</p>\n\
         <p>*a* _b_ [c](d) `e` ~f~ &lt;b&gt;g&lt;/b&gt; &amp;copy; 5 &gt; 3 a\\b</p>"
    );
}

#[test]
fn only_marks_that_would_start_a_block_are_escaped() {
    assert_eq!(
        markdown(
            "<p>1.1) Pesquisa<br>2) Livros<br>#5 e #<br>-1 grau<br>---<br>==<br>&gt; citação<br>5 &gt; 3</p>"
        ),
        "1.1) Pesquisa\\\n2\\) Livros\\\n#5 e #\\\n-1 grau\\\n\\---\\\n\\==\\\n\\> citação\\\n5 > 3"
    );
}

#[test]
fn quotes_rules_and_details_keep_their_shape() {
    let html = "<blockquote><p>um</p><p>dois</p></blockquote><hr>\
                <details><summary>Mais</summary><p>Conteúdo</p></details>";
    assert_eq!(markdown(html), "> um\n>\n> dois\n\n---\n\nMais\n\nConteúdo");
}

#[test]
fn broken_markup_is_read_as_a_browser_reads_it() {
    assert_eq!(
        markdown("<p>um<p>dois<div>três</div>"),
        "um\n\ndois\n\ntrês"
    );
    assert_eq!(markdown("<strong>sem fim"), "**sem fim**");
    assert_eq!(markdown("texto</p></div></br>mais"), "texto\\\nmais");
    assert_eq!(markdown("<b>a <b>b</b></b>"), "**a b**");
}

#[test]
fn deep_nesting_keeps_its_text() {
    let html = format!("{}fundo{}", "<div>".repeat(500), "</div>".repeat(500));
    assert_eq!(markdown(&html), "fundo");
}

#[test]
fn an_empty_text_gives_empty_markdown() {
    let converted = html_to_markdown("<p>&nbsp;</p><p> </p>");
    assert_eq!(converted.markdown(&[]), "");
    assert_eq!(converted.plain, "");
}

proptest! {
    /// Whatever Koha holds, the Markdown never carries HTML for the page to pass on.
    #[test]
    fn the_markdown_never_carries_html(html in "(<[a-z]{1,6}( [a-z]+=\"[^\"]{0,8}\")?>|</[a-z]{1,6}>|[^<]{0,12}|&[a-z]{2,6};){0,40}") {
        let markdown = html_to_markdown(&html).markdown(&[]);
        let parser = Parser::new_ext(&markdown, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH);
        for event in parser {
            prop_assert!(!matches!(event, Event::Html(_) | Event::InlineHtml(_)), "{markdown:?}");
        }
    }
}
