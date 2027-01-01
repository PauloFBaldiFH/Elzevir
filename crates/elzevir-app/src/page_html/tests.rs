// SPDX-License-Identifier: GPL-3.0-or-later
//! What a piece of HTML of the library keeps, and what never passes.
use proptest::prelude::*;

use super::*;

fn clean(source: &str) -> String {
    PageHtml::new(source).clean().to_owned()
}

fn left(source: &str) -> Vec<(u64, String, HtmlReason)> {
    PageHtml::new(source)
        .left_out()
        .iter()
        .map(|left| (left.line, left.name.clone(), left.reason))
        .collect()
}

#[test]
fn what_is_on_the_list_passes_as_written() {
    for source in [
        "<h2>Horário</h2><p>De <strong>8h</strong> às <em>20h</em>.</p>",
        "<table><caption>Salas</caption><thead><tr><th scope=\"col\">Sala</th></tr></thead>\
         <tbody><tr><td colspan=\"2\">Infantil</td></tr></tbody></table>",
        "<details><summary>Como chegar</summary><ul><li>Metrô</li><li>Ônibus</li></ul></details>",
        "<p><a href=\"https://biblioteca.example/a?b=1&amp;c=2\">Agenda</a> \
         <a href=\"/page/horario\">Aqui</a> <a href=\"mailto:a@biblioteca.example\">Escreva</a></p>",
        "<figure><img src=\"/media/3\" alt=\"A &quot;fachada&quot;\"><figcaption>Sede</figcaption></figure>",
        "<ol start=\"3\"><li><span lang=\"en\">Open</span></li></ol>",
    ] {
        assert_eq!(clean(source), source);
        assert_eq!(left(source), []);
    }
}

#[test]
fn nothing_that_runs_or_loads_passes() {
    for source in [
        "<script>alert(1)</script>",
        "<SCRIPT SRC=//evil.example/x.js></SCRIPT>",
        "<script/>alert(1)</script>",
        "<style>body{display:none}</style>",
        "<iframe src=\"/conta\"></iframe>",
        "<form action=\"/x\"><input name=senha><button>Entrar</button></form>",
        "<svg onload=alert(1)><a xlink:href=\"javascript:alert(1)\"><text>x</text></a></svg>",
        "<math><mi xlink:href=\"data:x,<script>alert(1)</script>\">x</mi></math>",
        "<object data=\"x.swf\"><embed src=\"x\"></object>",
        "<base href=\"https://evil.example/\">",
        "<meta http-equiv=refresh content=\"0;url=https://evil.example\">",
        "<link rel=stylesheet href=//evil.example/x.css>",
        "<template><script>alert(1)</script></template>",
        "<noscript><p title=\"</noscript><script>alert(1)</script>\"></noscript>",
        "<textarea></textarea",
    ] {
        let html = PageHtml::new(source);
        assert!(!html.clean().contains('<'), "{source}: {}", html.clean());
        assert_eq!(html.left_out()[0].reason, HtmlReason::Unsafe, "{source}");
    }
}

#[test]
fn an_address_in_disguise_leaves_only_the_words() {
    for address in [
        "javascript:alert(1)",
        "JaVaScRiPt:alert(1)",
        "java&#10;script:alert(1)",
        "&#106;avascript:alert(1)",
        " javascript:alert(1)",
        "data:text/html,<script>alert(1)</script>",
        "vbscript:x",
        "//evil.example",
        "/\\evil.example",
        "https:evil.example",
        "file:///etc/passwd",
        "#top",
        "",
    ] {
        let source = format!("<a href=\"{address}\">aqui</a>");
        assert_eq!(clean(&source), "aqui", "{address}");
        assert_eq!(left(&source), [(1, "a".to_owned(), HtmlReason::Link)]);
    }
    for image in [
        "https://evil.example/a.png",
        "data:image/png;base64,AA",
        "/media/x",
        "",
    ] {
        let source = format!("<img src=\"{image}\" alt=\"A <b>sede</b>\">");
        assert_eq!(clean(&source), "A &lt;b&gt;sede&lt;/b&gt;", "{image}");
        assert_eq!(left(&source), [(1, "img".to_owned(), HtmlReason::Image)]);
    }
}

#[test]
fn attributes_outside_the_list_are_left_out_with_their_line() {
    let source = "<p class=\"alerta\"\n onclick=\"x()\">Oi</p>\n<h1 style=\"position:fixed\" id=a>B</h1>\
                  <td colspan=99>c</td><blink>d</blink>";
    assert_eq!(clean(source), "<p>Oi</p>\n<h2>B</h2>cd");
    let named = |line, name: &str, reason| (line, name.to_owned(), reason);
    assert_eq!(
        left(source),
        [
            named(2, "class", HtmlReason::Attribute),
            named(2, "onclick", HtmlReason::Attribute),
            named(3, "style", HtmlReason::Attribute),
            named(3, "id", HtmlReason::Attribute),
            named(3, "td", HtmlReason::Misplaced),
            named(3, "blink", HtmlReason::Tag),
        ]
    );
    let many = PageHtml::new(&"<blink>".repeat(MAX_LEFT_OUT + 7));
    assert_eq!(
        (many.left_out().len(), many.more_left_out()),
        (MAX_LEFT_OUT, 7)
    );
    assert!(many.shows_nothing());
}

#[test]
fn what_is_open_is_closed_and_what_was_not_opened_closes_nothing() {
    for (source, shown) in [
        ("<div><p>um<p>dois", "<div><p>um</p><p>dois</p></div>"),
        ("</div></section>fim</main>", "fim"),
        ("<b><i>x</b>y</i>", "<b><i>x</i></b>y"),
        ("<ul><li>a<li>b</ul>", "<ul><li>a</li><li>b</li></ul>"),
        (
            "<table><td>a<td>b</table>",
            "<table><tr><td>a</td><td>b</td></tr></table>",
        ),
        (
            "<div><table><tr><td></div>x</table>",
            "<div><table><tr><td>x</td></tr></table></div>",
        ),
        (
            "<a href=\"/a\">x<a href=\"/b\">y</a>",
            "<a href=\"/a\">xy</a>",
        ),
        ("a<!-- x --><br/>b</br>&lt;c", "a<br>b<br>&lt;c"),
        // Where a `<br>` does not fit, `</br>` writes none.
        ("<dl></br></dl>", "<dl></dl>"),
    ] {
        assert_eq!(clean(source), shown, "{source}");
    }
    let deep = clean(&"<div>".repeat(500));
    assert_eq!(deep.matches("<div>").count(), MAX_DEPTH);
}

#[test]
fn the_words_are_what_a_visitor_reads() {
    let html = PageHtml::new(
        "<h2>Ho<b>rá</b>rio</h2><p>8h</p><script>x</script><table><td>a<td>b</table>",
    );
    assert_eq!(html.text(), "Horário 8h a b");
}

/// Every tag of `html` closed by the one who opened it.
fn balanced(html: &str) -> bool {
    let mut open: Vec<&str> = Vec::new();
    for piece in html.split('<').skip(1) {
        let Some((tag, _)) = piece.split_once('>') else {
            return false;
        };
        let name = tag.split(' ').next().unwrap_or_default();
        if let Some(name) = name.strip_prefix('/') {
            if open.pop() != Some(name) {
                return false;
            }
        } else if !matches!(name, "br" | "hr" | "img") {
            open.push(name);
        }
    }
    open.is_empty()
}

proptest! {
    #[test]
    fn what_passes_is_balanced_and_passes_again_the_same(
        pieces in proptest::collection::vec(
            prop_oneof![
                proptest::sample::select(TAGS.to_vec()).prop_map(|(tag, _)| format!("<{tag}>")),
                proptest::sample::select(TAGS.to_vec()).prop_map(|(tag, _)| format!("</{tag}>")),
                Just("<a href=\"/x?a=1&b\">".to_owned()),
                Just("<img src=/media/1 onerror=x>".to_owned()),
                Just("<script>".to_owned()),
                Just("</script>".to_owned()),
                "[a-z<>&\"'=/ !-]{0,12}",
            ],
            0..40,
        )
    ) {
        let first = clean(&pieces.concat());
        prop_assert!(balanced(&first), "{first}");
        prop_assert!(!first.contains("<script") && !first.contains("onerror=x>"));
        prop_assert_eq!(clean(&first), first);
    }
}
