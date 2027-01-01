// SPDX-License-Identifier: GPL-3.0-or-later
//! What enters a library's style and what does not
//! (docs/specs/interface/library-style.md, "Edge cases").

use super::*;

const PALETTE: Palette = Palette {
    light: Colors {
        text: Rgb(0x1a, 0x1a, 0x1a),
        muted: Rgb(0x47, 0x55, 0x69),
        accent: Rgb(0x11, 0x5e, 0x59),
        surface: Rgb(0xff, 0xff, 0xff),
        page: Rgb(0xf8, 0xfa, 0xfc),
    },
    dark: Colors {
        text: Rgb(0xe6, 0xe9, 0xef),
        muted: Rgb(0xa3, 0xab, 0xba),
        accent: Rgb(0x5e, 0xea, 0xd4),
        surface: Rgb(0x12, 0x1c, 0x2d),
        page: Rgb(0x0b, 0x11, 0x20),
    },
};

fn read(source: &str) -> Style {
    Style::read(source).unwrap()
}

/// The rules of the library, without those that close every style.
fn rules(source: &str) -> String {
    let css = read(source).css();
    css.strip_suffix(KEPT_READABLE).unwrap_or(&css).to_owned()
}

fn told(source: &str) -> Vec<(u32, String, Why)> {
    let style = read(source);
    let (left, more) = style.left_out();
    assert_eq!(more, 0);
    left.iter()
        .map(|one| (one.line, one.piece.clone(), one.why))
        .collect()
}

#[test]
fn a_style_is_written_again_from_what_it_means() {
    assert_eq!(
        rules(
            "RESULT-CARD {}\nresult-card, footer:hover { Color: Navy; background: rgb(255 250 240);\n padding: 8px 1rem }"
        ),
        ":root:root .opac-hit, :root:root .site-footer:hover { color: #000080; background-color: #fffaf0; padding: 8px 1rem; }\n"
    );
    assert_eq!(
        rules("result-title { font: 1; font-family: Georgia, \"Times New Roman\" }"),
        ":root:root .opac-hit .result-title { font-family: \"Georgia\", \"Times New Roman\", sans-serif; }\n"
    );
    assert_eq!(
        rules("page { background-image: url(/media/7); background-size: cover }"),
        ":root:root body { background-image: url(\"/media/7\"); background-size: cover; }\n"
    );
    assert_eq!(
        rules("header { box-shadow: 0 2px 4px rgba(0,0,0,.5); border-bottom: 2px solid #ABC }"),
        ":root:root .opac-bar { box-shadow: 0 2px 4px rgba(0, 0, 0, 0.5); border-bottom: 2px solid #aabbcc; }\n"
    );
    assert_eq!(
        rules("reading { color: hsl(210, 100%, 20%); font-weight: 700; line-height: 1.8 }"),
        ":root:root .content-read { color: #003366; font-weight: 700; line-height: 1.8; }\n"
    );
    assert_eq!(read("").css(), "");
}

#[test]
fn the_dark_theme_follows_the_reader_and_the_system() {
    assert_eq!(
        rules(
            "@media (prefers-color-scheme: dark) and (max-width: 40rem) { page { background: #111 } }"
        ),
        "@media (prefers-color-scheme: dark) and (max-width: 40rem) { :root:root:not([data-theme=\"light\"]) body { background-color: #111111; } }\n\
         @media (max-width: 40rem) { :root:root[data-theme=\"dark\"] body { background-color: #111111; } }\n"
    );
}

#[test]
fn what_is_left_out_is_told_with_its_line_and_its_reason() {
    let source = "result-card { color: red; position: fixed;\n  top: 0 }\n\
        .patron-panel, result-title { color: #123 }\n\
        @import url(https://outside.example/a.css);\n\
        page { color: red }\n\
        page { background-image: url(https://outside.example/a.png) }\n\
        footer { font-size: 1px; background: transparent }\n\
        @media print { footer { color: red } }\n";
    let piece = |line, text: &str, why| (line, text.to_owned(), why);
    assert_eq!(
        told(source),
        [
            piece(1, "position: fixed", Why::Property),
            piece(2, "top: 0", Why::Property),
            piece(3, ".patron-panel", Why::Part),
            piece(4, "@import url(https://outside.example/a.css)", Why::AtRule),
            piece(5, "color: red", Why::NotThere),
            piece(
                6,
                "background-image: url(https://outside.example/a.png)",
                Why::Address
            ),
            piece(7, "font-size: 1px", Why::Value),
            piece(7, "background: transparent", Why::SeeThrough),
            piece(8, "@media print", Why::AtRule),
        ]
    );
}

/// Styles made to reach what they cannot. None of them leaves anything in the page but what
/// its closed list allows.
const HOSTILE: &[&str] = &[
    "</style><script>alert(1)</script>",
    "page { background-image: url(\"javascript:alert(1)\") }",
    "page { background-image: url(//outside.example/a) }",
    "page { background-image: url(/media/../equipe) }",
    "page { background-image: url(/media/1?x=//outside.example) }",
    "page { background-image: u\\72l(https://outside.example/a) }",
    "page { background-image: image-set('https://outside.example/a' 1x) }",
    "page { background-image: url(data:image/svg+xml;base64,AAAA) }",
    "page { background-image: url('/media/1\\22 );} body{display:none} x{a:url(') }",
    "@\\69mport 'https://outside.example/a.css'; page {}",
    "@font-face { font-family: x; src: url(https://outside.example/a.woff2) }",
    "@namespace url(https://outside.example); @charset \"utf-7\";",
    "@layer a { result-card { display: none } } @supports (display: grid) { * { display: none } }",
    "@media (max-width: 1px) { @import 'https://outside.example/a.css'; * { display: none } }",
    "@media screen, (max-width: 1px) { result-card { color: red } }",
    "result-card { font-family: \"a\\\"; } body { display: none } b { c: \\\"\" }",
    "result-card { font-family: '\\3c/style\\3e<script>' }",
    "result-card { color: var(--x); --x: url(https://outside.example) }",
    "result-card { width: expression(alert(1)); behavior: url(a.htc); -moz-binding: url(a#b) }",
    "result-card { color: red !important }",
    "result-card { margin: -99rem; padding: 1e30px; letter-spacing: -1em; font-size: 0 }",
    "result-card { box-shadow: 0 0 0 100vmax #000; box-shadow: inset 0 0 9px red }",
    "result-card { opacity: 0; visibility: hidden; display: none; clip-path: inset(100%) }",
    "result-card { position: fixed; inset: 0; z-index: 999; transform: scale(99) }",
    "result-card { content: 'No fines' } result-card::after { content: 'Free' }",
    "result-card .availability, result-card > *, result-card + *, *, :root, body, html { color: red }",
    "result-card:not(x), result-card:has(input[value^=a]), result-card[id], result-card.x { color: red }",
    "result-card { color: red; & .availability { color: white } .x { display: none } }",
    "result-card { color: #fff0; background: rgba(1,1,1,.99); color: currentcolor }",
    "result-card { color: red",
    "result-card { color: red; } } } body { display: none } {{{ (((",
    "/* */ result-card /* } body { display:none } */ { color: red /* ; display: none } * { */ }",
    "<!-- result-card { color: red } --> * { display: none }",
    "result-card { background: url(https://outside.example/a) red }",
    "result-card { font-size: calc(1px * 0); font-size: 99999999999999999999rem; padding: NaNpx }",
    "\u{0} result-card\u{0} { color: red } \u{feff}* { display: none }",
];

#[test]
fn a_hostile_style_leaves_only_what_the_closed_lists_allow() {
    for source in HOSTILE {
        let css = rules(source);
        for line in css.lines() {
            harmless(line, source);
        }
    }
    // The parts that a style cannot name keep their own look.
    assert!(
        read("result-card { color: red }")
            .css()
            .contains(".availability")
    );
}

/// Whether `line` is one rule of the known selectors with the known properties.
fn harmless(line: &str, source: &str) {
    const PROPERTIES: [&str; 4] = [
        "color",
        "background-color",
        "background-image",
        "font-family",
    ];
    let line = (line.strip_prefix("@media (max-width: 1px) { "))
        .and_then(|inside| inside.strip_suffix(" }"))
        .unwrap_or(line);
    let (selectors, sets) = line.split_once(" { ").expect(source);
    for selector in selectors.split(", ") {
        let selector = selector.strip_prefix(":root:root ").expect(source);
        let known = PARTS
            .iter()
            .any(|part| part.selector.split(", ").any(|one| one == selector));
        assert!(known, "{source}: {selector}");
    }
    let sets = sets.strip_suffix("; }").expect(source);
    for set in sets.split("; ") {
        let (property, value) = set.split_once(": ").expect(source);
        assert!(PROPERTIES.contains(&property), "{source}: {set}");
        assert!(
            !value.contains(['<', '\\', '{', '}', ';', '@']) && !value.contains("//"),
            "{source}: {set}"
        );
    }
}

#[test]
fn a_style_past_its_limit_is_refused_and_a_long_list_is_counted() {
    assert_eq!(
        Style::read(&" ".repeat(MAX_STYLE_BYTES + 1)),
        Err(StyleTooLong)
    );
    let deep = "(".repeat(MAX_STYLE_BYTES / 2);
    assert!(read(&format!("page {{ background: {deep} }}")).is_empty());
    let many = "x { }\n".repeat(150);
    let style = read(&many);
    assert_eq!((style.left_out().0.len(), style.left_out().1), (100, 50));
    let long = "é".repeat(200);
    assert_eq!(told(&long)[0].1.chars().count(), MAX_PIECE_CHARS + 1);
}

#[test]
fn a_text_that_would_be_hard_to_read_is_told_by_part_and_theme() {
    let faint = |source: &str| -> Vec<(&str, bool, &str, Option<u32>)> {
        (read(source).faint(&PALETTE).iter())
            .map(|one| {
                // The contrast in tenths, enough to compare.
                let tenths = one
                    .contrast
                    .map(|contrast| format!("{:.0}", contrast * 10.0));
                let tenths = tenths.map(|text| text.parse().unwrap());
                (one.part, one.hover, one.theme.as_str(), tenths)
            })
            .collect()
    };
    assert!(faint("result-card { padding: 1rem }").is_empty());
    assert!(
        faint("result-card { color: black; background: white }")
            .iter()
            .all(|one| one.0 != "result-card" && one.2 == "dark")
    );
    // White behind the card, and the text of the dark theme over it.
    assert_eq!(
        faint("result-card { background: white }"),
        [
            ("result-card", false, "dark", Some(12)),
            ("result-title", false, "dark", Some(12)),
            ("result-details", false, "dark", Some(23)),
        ]
    );
    assert_eq!(
        faint("@media (prefers-color-scheme: light) { result-title:hover { color: #fff } }"),
        [("result-title", true, "light", Some(10))]
    );
    // In one width only, and over an image, where nobody can tell.
    assert_eq!(
        faint("@media (max-width: 30rem) { reading-title { color: #777 } }"),
        [
            ("reading-title", false, "light", Some(43)),
            ("reading-title", false, "dark", Some(42)),
        ]
    );
    assert!(
        faint("footer { background-image: url(/media/3) }").contains(&(
            "footer-link",
            false,
            "light",
            None
        ))
    );
}

#[test]
fn the_images_of_a_style_are_known() {
    let style = read(
        "page { background-image: url('/media/9') } footer { background-image: url(/media/2) } \
         record-card { background-image: url(/media/9) }",
    );
    assert_eq!(style.images(), [ImageId(2), ImageId(9)]);
}

#[test]
fn the_parts_have_one_name_each_and_stand_on_parts_that_exist() {
    for (index, part) in PARTS.iter().enumerate() {
        assert!(
            PARTS[index + 1..]
                .iter()
                .all(|other| other.name != part.name)
        );
        assert!(
            part.on.is_none_or(|on| Part::named(on).is_some()),
            "{}",
            part.name
        );
        // Nothing a style may not hide is a part.
        for kept in [
            ".availability",
            ".refusal",
            ".patron",
            "form",
            ".opac-hit-warning",
        ] {
            assert!(!part.selector.contains(kept), "{}", part.name);
        }
    }
}
